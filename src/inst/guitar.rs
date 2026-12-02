//! Plucked string (extended Karplus-Strong) for electric guitar / bass DI.
//! Meant to be followed by the `amp` effect. With `double` on, every note is played by two
//! slightly different takes panned left and right (double tracking); the amp distorts the two
//! sides independently, which is what makes rock rhythm guitars wide.

use super::{Instrument, NoteEv};
use crate::dsp::*;
use crate::params::{c, p, Kind, ParamDef};

const BRIGHT: usize = 0;
const SUSTAIN: usize = 1;
const PICK: usize = 2;
const ATTACK: usize = 3;
const MUTE: usize = 4;
const DOUBLE: usize = 5;
const SPREAD: usize = 6;
const TIMING: usize = 7;
const DETUNE: usize = 8;
const SUB: usize = 9;
const RELEASE: usize = 10;
const TONE: usize = 11;
const ALL_MUTE: usize = 12;
const GAIN: usize = 13;

static PARAMS: &[ParamDef] = &[
    p("brightness", 0.6, 0.0, 1.0, "string brightness (less high-frequency damping)"),
    p("sustain", 5.0, 0.1, 20.0, "decay time of open notes, s"),
    p("pick", 0.13, 0.03, 0.5, "pick position along the string (0.5 = middle, hollow)"),
    p("attack", 0.6, 0.0, 1.0, "pick hardness (brighter attack)"),
    p("mute", 0.7, 0.0, 1.0, "how tight palm-muted notes are (notes flagged with *)"),
    c("double", 0, &["off", "on"], "double tracking: two takes panned L/R"),
    p("spread", 1.0, 0.0, 1.0, "stereo separation of the two takes"),
    p("timing", 8.0, 0.0, 40.0, "random timing offset between takes, ms"),
    p("detune", 4.0, 0.0, 25.0, "detune between takes, cents"),
    p("sub", 0.0, 0.0, 1.0, "sine fundamental reinforcement (for bass)"),
    p("release", 0.06, 0.005, 2.0, "damping time after note end, s"),
    p("tone", 5000.0, 300.0, 16000.0, "pickup tone low-pass, Hz"),
    c("all_mute", 0, &["off", "on"], "palm-mute every note"),
    p("gain", 0.0, -24.0, 24.0, "output gain, dB"),
];

pub static KIND: Kind = Kind {
    name: "guitar",
    doc: "Plucked string (electric guitar / bass DI). Put an `amp` fx after it. Notes flagged * are palm-muted.",
    params: PARAMS,
    presets: &[
        ("rhythm", &[("double", 1.0), ("brightness", 0.62), ("sustain", 6.0), ("attack", 0.7), ("mute", 0.85)]),
        ("lead", &[("brightness", 0.7), ("sustain", 9.0), ("attack", 0.6), ("pick", 0.16)]),
        ("clean", &[("brightness", 0.75), ("sustain", 4.0), ("attack", 0.5), ("pick", 0.2), ("tone", 7000.0)]),
        ("bass_pick", &[("brightness", 0.5), ("sustain", 5.0), ("attack", 0.7), ("pick", 0.12), ("sub", 0.55), ("tone", 2600.0), ("release", 0.05)]),
        ("bass_finger", &[("brightness", 0.3), ("sustain", 4.0), ("attack", 0.3), ("pick", 0.25), ("sub", 0.7), ("tone", 1500.0), ("release", 0.07)]),
        ("acoustic", &[("brightness", 0.85), ("sustain", 3.0), ("attack", 0.75), ("pick", 0.22), ("tone", 9000.0), ("release", 0.15)]),
    ],
};

const MAX_VOICES: usize = 20;
const BUF: usize = 4096;

struct Voice {
    active: bool,
    pitch: i32,
    take: u8,
    buf: Vec<f32>,
    len: usize,
    pos: usize,
    prev: f32,
    apx: f32,
    apy: f32,
    s: f32,
    g: f32,
    g_rel: f32,
    c: f32,
    gate: usize,
    released: bool,
    wait: usize,
    life: usize,
    rel_life: usize,
    pl: f32,
    pr: f32,
    subph: f32,
    subinc: f32,
    subamp: f32,
    subdec: f32,
    subrel: f32,
    born: u64,
}

pub struct Guitar {
    sr: f32,
    v: Vec<f32>,
    voices: Vec<Voice>,
    rng: Rng,
    tone_l: [f32; 2],
    tone_r: [f32; 2],
    clock: u64,
    scratch: Vec<f32>,
}

impl Guitar {
    pub fn new(sr: f32, seed: u32) -> Self {
        Guitar {
            sr,
            v: PARAMS.iter().map(|d| d.def).collect(),
            voices: Vec::new(),
            rng: Rng::new(seed ^ 0x6717),
            tone_l: [0.0; 2],
            tone_r: [0.0; 2],
            clock: 0,
            scratch: vec![0.0; BUF],
        }
    }

    fn pluck(&mut self, ev: &NoteEv, take: u8, takes: u8) {
        let v = &self.v;
        let sr = self.sr;
        // the same string cannot ring twice: damp the previous note of this pitch
        for o in self.voices.iter_mut().filter(|o| o.active && o.pitch == ev.pitch && o.take == take && !o.released) {
            o.gate = 0;
        }
        let cents = if takes == 2 {
            (if take == 0 { -0.5 } else { 0.5 }) * v[DETUNE] + self.rng.bi() * 1.5
        } else {
            0.0
        };
        let f = midi_to_hz(ev.pitch as f32 + cents / 100.0).clamp(20.0, sr * 0.2);
        let period = sr / f;
        let muted = ev.mute || v[ALL_MUTE] >= 0.5;
        let s = if muted { 0.5 } else { 0.5 - 0.46 * v[BRIGHT] };
        let t60 = if muted {
            0.42 - 0.34 * v[MUTE]
        } else {
            (v[SUSTAIN] * 2f32.powf(-(ev.pitch as f32 - 45.0) / 24.0)).clamp(0.15, 30.0)
        };
        let len = ((period - s - 0.1).floor() as usize).clamp(2, BUF);
        let d = (period - s - len as f32).clamp(0.05, 1.5);
        let idx = match self.voices.iter().position(|x| !x.active) {
            Some(i) => i,
            None if self.voices.len() < MAX_VOICES => {
                self.voices.push(Voice {
                    active: false, pitch: 0, take: 0, buf: vec![0.0; BUF], len: 2, pos: 0, prev: 0.0, apx: 0.0, apy: 0.0,
                    s: 0.0, g: 0.0, g_rel: 0.0, c: 0.0, gate: 0, released: false, wait: 0, life: 0, rel_life: 0,
                    pl: 0.0, pr: 0.0, subph: 0.0, subinc: 0.0, subamp: 0.0, subdec: 0.0, subrel: 0.0, born: 0,
                });
                self.voices.len() - 1
            }
            None => (0..self.voices.len()).min_by_key(|&i| self.voices[i].born).unwrap(),
        };
        // excitation: low-passed noise burst shaped by the pick position
        let k = ((0.05 + 0.42 * v[ATTACK] * (0.4 + 0.6 * ev.vel)) * if muted { 0.6 } else { 1.0 }).min(0.98);
        let noise = &mut self.scratch[..len];
        for x in noise.iter_mut() {
            *x = self.rng.bi();
        }
        let vo = &mut self.voices[idx];
        let (mut y1, mut y2) = (0.0f32, 0.0f32);
        for pass in 0..2 {
            for i in 0..len {
                y1 += k * (noise[i] - y1);
                y2 += k * (y1 - y2);
                if pass == 1 {
                    vo.buf[i] = y2;
                }
            }
        }
        let pd = ((v[PICK] * len as f32).round() as usize).clamp(1, len - 1);
        noise.copy_from_slice(&vo.buf[..len]);
        let (mut mean, mut sq) = (0.0f32, 0.0f32);
        for i in 0..len {
            let x = noise[i] - noise[(i + len - pd) % len];
            vo.buf[i] = x;
            mean += x;
        }
        mean /= len as f32;
        for x in vo.buf[..len].iter_mut() {
            *x -= mean;
            sq += *x * *x;
        }
        let amp = (0.3 + 0.7 * ev.vel) * if muted { 1.15 } else { 1.0 };
        let norm = 0.22 * amp / (sq / len as f32).sqrt().max(1e-6);
        for x in vo.buf[..len].iter_mut() {
            *x *= norm;
        }
        vo.active = true;
        vo.pitch = ev.pitch;
        vo.take = take;
        vo.len = len;
        vo.pos = 0;
        vo.prev = 0.0;
        vo.apx = 0.0;
        vo.apy = 0.0;
        vo.s = s;
        vo.c = (1.0 - d) / (1.0 + d);
        vo.g = 0.001f32.powf(1.0 / (f * t60));
        vo.g_rel = 0.001f32.powf(1.0 / (f * v[RELEASE]));
        vo.gate = ev.len.max(1);
        vo.released = false;
        vo.life = ((t60 * 1.4 + 0.2) * sr) as usize;
        vo.rel_life = (v[RELEASE] * 2.5 * sr) as usize + 64;
        vo.wait = if takes == 2 { (self.rng.uni() * v[TIMING] * 0.001 * sr) as usize } else { 0 };
        let gain = db_to_lin(v[GAIN]);
        if takes == 2 {
            let far = 1.0 - v[SPREAD];
            let (a, b) = if take == 0 { (1.0, far) } else { (far, 1.0) };
            vo.pl = a * gain;
            vo.pr = b * gain;
        } else {
            vo.pl = gain;
            vo.pr = gain;
        }
        vo.subph = 0.0;
        vo.subinc = f / sr;
        vo.subamp = v[SUB] * amp * 0.5;
        vo.subdec = 0.001f32.powf(1.0 / (t60 * 0.6 * sr));
        vo.subrel = 0.001f32.powf(1.0 / (v[RELEASE] * sr));
        vo.born = self.clock;
        self.clock += 1;
    }
}

impl Instrument for Guitar {
    fn set_params(&mut self, v: &[f32]) {
        self.v.copy_from_slice(v);
    }

    fn note_on(&mut self, ev: &NoteEv) {
        let takes = if self.v[DOUBLE] >= 0.5 { 2 } else { 1 };
        for t in 0..takes {
            self.pluck(ev, t, takes);
        }
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        let has_sub = self.v[SUB] > 0.0;
        for vo in self.voices.iter_mut().filter(|x| x.active) {
            for i in 0..l.len() {
                if vo.wait > 0 {
                    vo.wait -= 1;
                    continue;
                }
                if !vo.released {
                    if vo.gate == 0 {
                        vo.released = true;
                        vo.g = vo.g_rel;
                        vo.life = vo.rel_life;
                        vo.subdec = vo.subrel;
                    } else {
                        vo.gate -= 1;
                    }
                }
                if vo.life == 0 {
                    vo.active = false;
                    break;
                }
                vo.life -= 1;
                let y = vo.buf[vo.pos];
                let f = y + vo.s * (vo.prev - y);
                vo.prev = y;
                let a = vo.c * (f - vo.apy) + vo.apx;
                vo.apx = f;
                vo.apy = a;
                vo.buf[vo.pos] = a * vo.g;
                vo.pos += 1;
                if vo.pos == vo.len {
                    vo.pos = 0;
                }
                let mut o = y;
                if has_sub {
                    o += (TAU * vo.subph).sin() * vo.subamp;
                    vo.subph += vo.subinc;
                    if vo.subph >= 1.0 {
                        vo.subph -= 1.0;
                    }
                    vo.subamp *= vo.subdec;
                }
                l[i] += o * vo.pl;
                r[i] += o * vo.pr;
            }
        }
        // pickup tone: two one-pole low-passes
        let k = 1.0 - (-TAU * self.v[TONE] / self.sr).exp();
        for x in l.iter_mut() {
            self.tone_l[0] += k * (*x - self.tone_l[0]);
            self.tone_l[1] += k * (self.tone_l[0] - self.tone_l[1]);
            *x = self.tone_l[1];
        }
        for x in r.iter_mut() {
            self.tone_r[0] += k * (*x - self.tone_r[0]);
            self.tone_r[1] += k * (self.tone_r[0] - self.tone_r[1]);
            *x = self.tone_r[1];
        }
    }
}
