//! Additive piano: every note is two slightly detuned "strings", each a bank of decaying
//! inharmonic partials (damped two-pole resonators, two multiplies per partial per sample).

use super::{Instrument, NoteEv};
use crate::dsp::*;
use crate::params::{p, Kind, ParamDef};

const BRIGHT: usize = 0;
const DECAY: usize = 1;
const DETUNE: usize = 2;
const HAMMER: usize = 3;
const WIDTH: usize = 4;
const RELEASE: usize = 5;
const GAIN: usize = 6;

static PARAMS: &[ParamDef] = &[
    p("brightness", 0.5, 0.0, 1.0, "tone brightness"),
    p("decay", 1.0, 0.2, 4.0, "decay time multiplier"),
    p("detune", 1.5, 0.0, 12.0, "detune between the two strings, cents"),
    p("hammer", 0.3, 0.0, 1.0, "hammer noise"),
    p("width", 0.6, 0.0, 1.0, "stereo width (low notes left, high notes right)"),
    p("release", 0.25, 0.02, 3.0, "damper time after note end, s"),
    p("gain", 0.0, -24.0, 24.0, "output gain, dB"),
];

pub static KIND: Kind = Kind {
    name: "piano",
    doc: "Additive acoustic piano.",
    params: PARAMS,
    presets: &[
        ("grand", &[]),
        ("bright", &[("brightness", 0.8), ("hammer", 0.45)]),
        ("soft", &[("brightness", 0.2), ("hammer", 0.12), ("decay", 0.8)]),
        ("honky", &[("detune", 9.0), ("brightness", 0.7)]),
    ],
};

const NP: usize = 18;
const MAX_VOICES: usize = 20;

#[derive(Clone)]
struct Voice {
    active: bool,
    n: usize,
    y1: [f32; NP * 2],
    y2: [f32; NP * 2],
    c: [f32; NP * 2],
    r2: [f32; NP * 2],
    gate: usize,
    released: bool,
    rel: f32,
    rel_dec: f32,
    life: usize,
    pl: [f32; 2],
    pr: [f32; 2],
    hn: f32,
    hdec: f32,
    hlp: f32,
    hk: f32,
    rng: Rng,
    born: u64,
}

pub struct Piano {
    sr: f32,
    v: Vec<f32>,
    voices: Vec<Voice>,
    rng: Rng,
    clock: u64,
}

impl Piano {
    pub fn new(sr: f32, seed: u32) -> Self {
        Piano { sr, v: PARAMS.iter().map(|d| d.def).collect(), voices: Vec::new(), rng: Rng::new(seed ^ 0x88), clock: 0 }
    }
}

impl Instrument for Piano {
    fn set_params(&mut self, v: &[f32]) {
        self.v.copy_from_slice(v);
    }

    fn note_on(&mut self, ev: &NoteEv) {
        let v = &self.v;
        let sr = self.sr;
        let pitch = ev.pitch as f32;
        let vel = ev.vel.clamp(0.0, 1.0);
        let f0 = midi_to_hz(pitch);
        let inharm = 0.00012 * 2f32.powf((pitch - 40.0) / 16.0).clamp(0.5, 30.0);
        let n = (((sr * 0.45) / f0) as usize).clamp(1, NP);
        let slope = 1.95 - 0.8 * v[BRIGHT] - 0.55 * vel;
        let t0 = (v[DECAY] * 11.0 * 2f32.powf(-(pitch - 36.0) / 17.0)).clamp(0.4, 30.0);
        let mut vo = Voice {
            active: true,
            n,
            y1: [0.0; NP * 2],
            y2: [0.0; NP * 2],
            c: [0.0; NP * 2],
            r2: [0.0; NP * 2],
            gate: ev.len.max(1),
            released: false,
            rel: 1.0,
            rel_dec: 1.0,
            life: (t0 * 1.5 * sr) as usize,
            pl: [0.0; 2],
            pr: [0.0; 2],
            hn: v[HAMMER] * vel * 0.12,
            hdec: tau_coef(0.012, sr),
            hlp: 0.0,
            hk: (0.05 + 0.4 * (pitch / 127.0)).min(0.9),
            rng: Rng::new(self.rng.next_u32()),
            born: self.clock,
        };
        self.clock += 1;
        let amp = (0.08 + 0.92 * vel * vel) * 0.2 * db_to_lin(v[GAIN]);
        let key_pan = ((pitch - 60.0) / 40.0).clamp(-1.0, 1.0) * v[WIDTH];
        let mut norm = 0.0;
        for s in 0..2 {
            let cents = (s as f32 - 0.5) * v[DETUNE];
            let fs = f0 * 2f32.powf(cents / 1200.0);
            let (pl, pr) = pan_gains(key_pan + (s as f32 - 0.5) * 0.3 * v[WIDTH]);
            vo.pl[s] = pl * amp;
            vo.pr[s] = pr * amp;
            for k in 0..n {
                let kk = (k + 1) as f32;
                let f = fs * kk * (1.0 + inharm * kk * kk).sqrt();
                if f > sr * 0.47 {
                    continue;
                }
                let hammer = (PI * kk / 7.6).sin().abs() * 0.85 + 0.15;
                let a = hammer / kk.powf(slope);
                let t60 = t0 / (1.0 + 0.22 * (kk - 1.0));
                let rr = 0.001f32.powf(1.0 / (t60 * sr));
                let w = TAU * f / sr;
                let i = s * NP + k;
                vo.c[i] = 2.0 * rr * w.cos();
                vo.r2[i] = rr * rr;
                // random start phase per string keeps the two strings from cancelling
                let ph: f32 = if s == 0 { 0.35 * kk + 2.4 * vo.rng.uni() } else { 6.28 * vo.rng.uni() };
                vo.y1[i] = a * ph.sin();
                vo.y2[i] = a * (ph - w).sin() / rr;
                if s == 0 {
                    norm += a * a;
                }
            }
        }
        let norm = 1.0 / norm.sqrt().max(1e-3);
        for i in 0..NP * 2 {
            vo.y1[i] *= norm;
            vo.y2[i] *= norm;
        }
        if let Some(slot) = self.voices.iter_mut().find(|x| !x.active) {
            *slot = vo;
        } else if self.voices.len() < MAX_VOICES {
            self.voices.push(vo);
        } else {
            let oldest = self.voices.iter_mut().min_by_key(|x| x.born).unwrap();
            *oldest = vo;
        }
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        let rel_coef = tau_coef(self.v[RELEASE] / 5.0, self.sr);
        for vo in self.voices.iter_mut().filter(|x| x.active) {
            let n = vo.n;
            for i in 0..l.len() {
                if !vo.released {
                    if vo.gate == 0 {
                        vo.released = true;
                        vo.rel_dec = rel_coef;
                    } else {
                        vo.gate -= 1;
                    }
                }
                let mut s0 = 0.0f32;
                let mut s1 = 0.0f32;
                for k in 0..n {
                    let y = vo.c[k] * vo.y1[k] - vo.r2[k] * vo.y2[k];
                    vo.y2[k] = vo.y1[k];
                    vo.y1[k] = y;
                    s0 += y;
                    let j = NP + k;
                    let y = vo.c[j] * vo.y1[j] - vo.r2[j] * vo.y2[j];
                    vo.y2[j] = vo.y1[j];
                    vo.y1[j] = y;
                    s1 += y;
                }
                if vo.hn > 1e-5 {
                    vo.hlp += vo.hk * (vo.rng.bi() - vo.hlp);
                    let h = vo.hlp * vo.hn * 6.0;
                    vo.hn *= vo.hdec;
                    s0 += h;
                    s1 += h;
                }
                vo.rel *= vo.rel_dec;
                l[i] += (s0 * vo.pl[0] + s1 * vo.pl[1]) * vo.rel;
                r[i] += (s0 * vo.pr[0] + s1 * vo.pr[1]) * vo.rel;
                if vo.life == 0 || vo.rel < 1e-4 {
                    vo.active = false;
                    break;
                }
                vo.life -= 1;
            }
        }
    }
}
