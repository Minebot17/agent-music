//! Granular synth: plays a cloud of short overlapping grains cut from a sound (a project sample
//! or an audio file). Freezes a moment of a recording into a pad, stretches a hit into a texture,
//! turns any noise into a playable instrument.

use super::{Expr, Instrument, NoteEv};
use crate::dsp::*;
use crate::params::{c, p, Kind, ParamDef};
use crate::samples::SampleBuf;
use std::sync::Arc;

const POSITION: usize = 0;
const SCAN: usize = 1;
const SPREAD: usize = 2;
const GRAIN: usize = 3;
const DENSITY: usize = 4;
const PITCH: usize = 5;
const PITCH_JITTER: usize = 6;
const PITCH_TRACK: usize = 7;
const ROOT: usize = 8;
const PAN_SPREAD: usize = 9;
const REVERSE: usize = 10;
const ATTACK: usize = 11;
const RELEASE: usize = 12;
const VEL_SENS: usize = 13;
const GAIN: usize = 14;

static PARAMS: &[ParamDef] = &[
    p("position", 0.2, 0.0, 1.0, "where in the sound the grains are taken from (automate it to travel through the sound)"),
    p("scan", 0.0, -4.0, 4.0, "how fast the position moves while a note is held: 0 = frozen, 1 = original speed, 0.25 = four times slower, negative = backwards"),
    p("spread", 0.05, 0.0, 1.0, "random scatter of grain positions, fraction of the sound"),
    p("grain", 90.0, 5.0, 1000.0, "grain length, ms (short = buzzy, long = smooth)"),
    p("density", 25.0, 0.5, 200.0, "grains per second"),
    p("pitch", 0.0, -36.0, 36.0, "transpose, semitones"),
    p("pitch_jitter", 5.0, 0.0, 1200.0, "random detune per grain, cents (1200 = octave shimmer)"),
    c("pitch_track", 1, &["off", "on"], "notes change the pitch"),
    p("root", 60.0, 0.0, 127.0, "MIDI note at which the sound plays unpitched"),
    p("pan_spread", 0.7, 0.0, 1.0, "random pan per grain"),
    p("reverse", 0.0, 0.0, 1.0, "probability that a grain plays backwards"),
    p("attack", 0.05, 0.0, 10.0, "attack, s"),
    p("release", 0.4, 0.005, 10.0, "release, s"),
    p("vel_sens", 0.5, 0.0, 1.0, "velocity sensitivity"),
    p("gain", 0.0, -24.0, 24.0, "output gain, dB"),
];

pub static KIND: Kind = Kind {
    name: "granular",
    doc: "Granular synth over a sound (`sample` = a project sample or an audio file): frozen pads, stretched textures, shimmering clouds, glitch stutters.",
    params: PARAMS,
    presets: &[
        ("cloud", &[]),
        ("freeze_pad", &[("scan", 0.0), ("spread", 0.02), ("grain", 180.0), ("density", 40.0), ("pitch_jitter", 4.0), ("attack", 0.5), ("release", 1.5)]),
        ("stretch", &[("position", 0.0), ("scan", 0.25), ("spread", 0.005), ("grain", 80.0), ("density", 50.0), ("pitch_jitter", 0.0), ("pan_spread", 0.2), ("attack", 0.01), ("release", 0.2)]),
        ("shimmer", &[("scan", 0.05), ("spread", 0.1), ("grain", 140.0), ("density", 35.0), ("pitch", 12.0), ("pitch_jitter", 1200.0), ("pan_spread", 1.0), ("attack", 0.8), ("release", 2.0)]),
        ("texture", &[("scan", 0.1), ("spread", 0.5), ("grain", 250.0), ("density", 12.0), ("pitch_jitter", 30.0), ("reverse", 0.5), ("pan_spread", 1.0), ("attack", 1.0), ("release", 2.0)]),
        ("glitch", &[("scan", 0.5), ("spread", 0.3), ("grain", 22.0), ("density", 30.0), ("pitch_jitter", 700.0), ("reverse", 0.3), ("pan_spread", 1.0), ("attack", 0.002), ("release", 0.05)]),
    ],
};

#[derive(Clone, Copy)]
struct Grain {
    pos: f64,
    inc: f64,
    age: u32,
    len: u32,
    gl: f32,
    gr: f32,
}

struct Voice {
    grains: Vec<Grain>,
    /// playhead, fraction of the sound
    head: f64,
    pitch: i32,
    amp: f32,
    env: f32,
    gate: usize,
    released: bool,
    /// samples until the next grain
    wait: f32,
    age: u64,
    expr: Expr,
    ratio: f64,
    xg: f32,
    ctl: u32,
}

pub struct Granular {
    sr: f32,
    v: Vec<f32>,
    buf: Arc<SampleBuf>,
    voices: Vec<Voice>,
    rng: Rng,
    clock: u64,
}

impl Granular {
    pub fn new(sr: f32, seed: u32, buf: Arc<SampleBuf>) -> Self {
        Granular { sr, v: PARAMS.iter().map(|d| d.def).collect(), buf, voices: Vec::new(), rng: Rng::new(seed ^ 0x6A41), clock: 0 }
    }
}

const MAX_GRAINS: usize = 96;
const MAX_VOICES: usize = 12;

impl Instrument for Granular {
    fn set_params(&mut self, v: &[f32]) {
        self.v.copy_from_slice(v);
    }

    fn note_on(&mut self, ev: &NoteEv) {
        let v = &self.v;
        if self.voices.len() >= MAX_VOICES {
            let oldest = self.voices.iter().enumerate().min_by_key(|(_, x)| x.age).map(|(i, _)| i).unwrap();
            self.voices.remove(oldest);
        }
        let expr = Expr::new(ev, self.sr, 32);
        self.voices.push(Voice {
            grains: Vec::with_capacity(16),
            head: v[POSITION] as f64,
            pitch: ev.pitch,
            amp: (1.0 - v[VEL_SENS]) + v[VEL_SENS] * ev.vel,
            env: 0.0,
            gate: ev.len.max(1),
            released: false,
            wait: 0.0,
            age: self.clock,
            xg: if expr.active() { 0.0 } else { 1.0 },
            expr,
            ratio: 1.0,
            ctl: 0,
        });
        self.clock += 1;
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        let v = &self.v;
        let sr = self.sr;
        let (sl, sr_) = (&self.buf.l, &self.buf.r);
        let n = sl.len();
        if n < 64 {
            return;
        }
        let rate = (self.buf.rate / sr) as f64;
        let grain_len = ((v[GRAIN] / 1000.0 * sr) as u32).max(32);
        let interval = sr / v[DENSITY];
        // overlapping grains add up: keep the level independent of density and grain length
        let overlap = (v[GRAIN] / 1000.0 * v[DENSITY]).max(1.0);
        let gain = db_to_lin(v[GAIN]) * 0.9 / overlap.sqrt();
        let a_inc = 1.0 / (v[ATTACK].max(0.001) * sr);
        let rel = tau_coef(v[RELEASE] / 5.0, sr);
        // playhead speed in fractions of the sound per output sample
        let head_inc = v[SCAN] as f64 * rate / n as f64;
        let rng = &mut self.rng;
        self.voices.retain_mut(|vo| {
            for i in 0..l.len() {
                if vo.expr.active() {
                    if vo.ctl == 0 {
                        let (ratio, g) = vo.expr.tick();
                        vo.ratio = ratio;
                        vo.xg = g;
                    }
                    vo.ctl = (vo.ctl + 1) & 31;
                }
                if vo.released {
                    vo.env *= rel;
                    if vo.env < 1e-4 {
                        return false;
                    }
                } else {
                    if vo.env < 1.0 {
                        vo.env = (vo.env + a_inc).min(1.0);
                    }
                    if vo.gate == 0 {
                        vo.released = true;
                    } else {
                        vo.gate -= 1;
                    }
                }
                vo.head = (vo.head + head_inc).rem_euclid(1.0);
                vo.wait -= 1.0;
                if vo.wait <= 0.0 && vo.grains.len() < MAX_GRAINS {
                    vo.wait += interval * (0.6 + 0.8 * rng.uni());
                    let semis = v[PITCH] + if v[PITCH_TRACK] >= 0.5 { vo.pitch as f32 - v[ROOT] } else { 0.0 } + rng.bi() * v[PITCH_JITTER] / 100.0;
                    let mut inc = rate * 2f64.powf(semis as f64 / 12.0) * vo.ratio;
                    let span = inc * grain_len as f64;
                    let centre = (vo.head + (rng.bi() * v[SPREAD] * 0.5) as f64).rem_euclid(1.0) * n as f64;
                    let mut pos = centre.clamp(0.0, (n as f64 - span - 2.0).max(0.0));
                    if rng.uni() < v[REVERSE] {
                        pos = (pos + span).min(n as f64 - 2.0);
                        inc = -inc;
                    }
                    let (pl, pr) = pan_gains(rng.bi() * v[PAN_SPREAD]);
                    vo.grains.push(Grain { pos, inc, age: 0, len: grain_len, gl: pl, gr: pr });
                }
                let (mut ol, mut or) = (0.0f32, 0.0f32);
                let mut k = 0;
                while k < vo.grains.len() {
                    let g = &mut vo.grains[k];
                    let ip = g.pos as usize;
                    if g.age >= g.len || g.pos < 0.0 || ip + 1 >= n {
                        vo.grains.swap_remove(k);
                        continue;
                    }
                    // Hann window
                    let w = 0.5 - 0.5 * (TAU * g.age as f32 / g.len as f32).cos();
                    let f = (g.pos - ip as f64) as f32;
                    ol += (sl[ip] + (sl[ip + 1] - sl[ip]) * f) * w * g.gl;
                    or += (sr_[ip] + (sr_[ip + 1] - sr_[ip]) * f) * w * g.gr;
                    g.pos += g.inc;
                    g.age += 1;
                    k += 1;
                }
                let g = vo.env * vo.amp * gain * vo.xg;
                l[i] += ol * g;
                r[i] += or * g;
            }
            true
        });
    }
}
