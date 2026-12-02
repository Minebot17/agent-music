//! FM synth: one carrier and two modulators (phase modulation, like the classic DX pianos and bells).
//! Bright attacks that mellow as the modulators decay: electric pianos, bells, mallets, plucked
//! basses, brass stabs, glassy pads.

use super::{Expr, Instrument, NoteEv};
use crate::dsp::*;
use crate::params::{c, p, Kind, ParamDef};

const ALGO: usize = 0;
const RATIO1: usize = 1;
const RATIO2: usize = 2;
const INDEX2: usize = 3;
const DECAY2: usize = 4;
const SUSTAIN2: usize = 5;
const RATIO3: usize = 6;
const INDEX3: usize = 7;
const DECAY3: usize = 8;
const SUSTAIN3: usize = 9;
const FEEDBACK: usize = 10;
const VEL_INDEX: usize = 11;
const KEY_SCALE: usize = 12;
const A: usize = 13;
const D: usize = 14;
const S: usize = 15;
const R: usize = 16;
const DETUNE: usize = 17;
const LFO_RATE: usize = 18;
const VIBRATO: usize = 19;
const TREMOLO: usize = 20;
const VEL_SENS: usize = 21;
const GAIN: usize = 22;

static PARAMS: &[ParamDef] = &[
    c("algorithm", 0, &["stack", "pair", "split", "add"], "stack: 3 modulates 2 modulates 1 | pair: 2 and 3 both modulate 1 | split: 2 modulates 1, 3 is a second voice | add: three sine partials (organ)"),
    p("ratio1", 1.0, 0.25, 16.0, "carrier frequency ratio"),
    p("ratio2", 1.0, 0.25, 24.0, "operator 2 frequency ratio (whole numbers = harmonic, others = bell-like)"),
    p("index2", 1.5, 0.0, 12.0, "operator 2 amount: brightness (in split/add: its level 0..1)"),
    p("decay2", 0.6, 0.005, 20.0, "operator 2 decay, s (how fast the brightness fades)"),
    p("sustain2", 0.2, 0.0, 1.0, "operator 2 level after the decay"),
    p("ratio3", 2.0, 0.25, 24.0, "operator 3 frequency ratio"),
    p("index3", 0.0, 0.0, 12.0, "operator 3 amount (in split/add: its level 0..1)"),
    p("decay3", 0.15, 0.005, 20.0, "operator 3 decay, s"),
    p("sustain3", 0.0, 0.0, 1.0, "operator 3 level after the decay"),
    p("feedback", 0.0, 0.0, 1.0, "self-modulation of the top operator (towards a saw, then noise)"),
    p("vel_index", 0.6, 0.0, 1.0, "velocity makes the sound brighter"),
    p("key_scale", 0.5, 0.0, 1.0, "high notes get less modulation (avoids harshness)"),
    p("attack", 0.002, 0.0, 10.0, "amp attack, s"),
    p("decay", 1.2, 0.001, 20.0, "amp decay, s"),
    p("sustain", 0.0, 0.0, 1.0, "amp sustain"),
    p("release", 0.25, 0.001, 10.0, "amp release, s"),
    p("detune", 4.0, 0.0, 50.0, "left/right detune, cents (0 = mono)"),
    p("lfo_rate", 5.0, 0.01, 30.0, "LFO rate, Hz"),
    p("vibrato", 0.0, 0.0, 100.0, "LFO to pitch, cents"),
    p("tremolo", 0.0, 0.0, 1.0, "LFO to level (electric piano tremolo)"),
    p("vel_sens", 0.7, 0.0, 1.0, "velocity sensitivity of the level"),
    p("gain", 0.0, -24.0, 24.0, "output gain, dB"),
];

pub static KIND: Kind = Kind {
    name: "fm",
    doc: "FM synth (3 operators): electric pianos, bells, mallets, plucked and growling basses, brass, glassy pads. Brightness = index2/index3, its fade = decay2/decay3.",
    params: PARAMS,
    presets: &[
        ("epiano", &[("algorithm", 1.0), ("ratio2", 1.0), ("index2", 1.6), ("decay2", 1.4), ("sustain2", 0.15), ("ratio3", 14.0), ("index3", 0.9), ("decay3", 0.08), ("decay", 3.5), ("sustain", 0.0), ("release", 0.3), ("tremolo", 0.15), ("lfo_rate", 4.5), ("detune", 5.0)]),
        ("bell", &[("algorithm", 1.0), ("ratio2", 3.5), ("index2", 3.2), ("decay2", 3.0), ("sustain2", 0.0), ("ratio3", 7.07), ("index3", 1.4), ("decay3", 0.8), ("decay", 5.0), ("sustain", 0.0), ("release", 2.5), ("detune", 6.0), ("key_scale", 0.3)]),
        ("marimba", &[("algorithm", 0.0), ("ratio2", 4.0), ("index2", 2.2), ("decay2", 0.06), ("sustain2", 0.0), ("index3", 0.0), ("decay", 0.7), ("sustain", 0.0), ("release", 0.4), ("detune", 0.0)]),
        ("vibes", &[("algorithm", 1.0), ("ratio2", 4.0), ("index2", 1.2), ("decay2", 0.5), ("sustain2", 0.05), ("ratio3", 10.0), ("index3", 0.5), ("decay3", 0.05), ("decay", 4.0), ("release", 1.2), ("tremolo", 0.25), ("lfo_rate", 5.5)]),
        ("fm_bass", &[("algorithm", 0.0), ("ratio2", 1.0), ("index2", 3.5), ("decay2", 0.18), ("sustain2", 0.25), ("ratio3", 2.0), ("index3", 1.0), ("decay3", 0.08), ("feedback", 0.2), ("decay", 0.6), ("sustain", 0.7), ("release", 0.08), ("detune", 0.0), ("key_scale", 0.0)]),
        ("growl_bass", &[("algorithm", 0.0), ("ratio2", 1.0), ("index2", 5.0), ("decay2", 0.5), ("sustain2", 0.7), ("ratio3", 0.5), ("index3", 3.0), ("decay3", 0.6), ("sustain3", 0.6), ("feedback", 0.45), ("decay", 0.5), ("sustain", 0.9), ("release", 0.1), ("detune", 3.0), ("key_scale", 0.0)]),
        ("brass", &[("algorithm", 0.0), ("ratio2", 1.0), ("index2", 3.0), ("decay2", 0.35), ("sustain2", 0.6), ("index3", 0.0), ("feedback", 0.35), ("attack", 0.05), ("decay", 0.3), ("sustain", 0.85), ("release", 0.15), ("vel_index", 0.8), ("detune", 5.0)]),
        ("organ", &[("algorithm", 3.0), ("ratio2", 2.0), ("index2", 0.7), ("sustain2", 1.0), ("ratio3", 3.0), ("index3", 0.45), ("sustain3", 1.0), ("attack", 0.004), ("decay", 0.1), ("sustain", 1.0), ("release", 0.06), ("vel_sens", 0.1), ("vel_index", 0.0), ("vibrato", 4.0), ("lfo_rate", 6.5)]),
        ("glass_pad", &[("algorithm", 1.0), ("ratio2", 2.0), ("index2", 1.2), ("decay2", 4.0), ("sustain2", 0.5), ("ratio3", 5.0), ("index3", 0.6), ("decay3", 3.0), ("sustain3", 0.2), ("attack", 0.6), ("decay", 2.0), ("sustain", 0.8), ("release", 1.8), ("detune", 9.0), ("vibrato", 4.0), ("vel_sens", 0.3)]),
        ("pluck", &[("algorithm", 0.0), ("ratio2", 3.0), ("index2", 2.6), ("decay2", 0.12), ("sustain2", 0.0), ("ratio3", 1.0), ("index3", 0.8), ("decay3", 0.3), ("decay", 0.9), ("sustain", 0.0), ("release", 0.3)]),
        ("clav", &[("algorithm", 0.0), ("ratio2", 3.0), ("index2", 4.0), ("decay2", 0.25), ("sustain2", 0.3), ("feedback", 0.3), ("index3", 0.0), ("decay", 0.8), ("sustain", 0.2), ("release", 0.05), ("detune", 0.0)]),
        ("metallic", &[("algorithm", 1.0), ("ratio2", 1.41), ("index2", 4.0), ("decay2", 1.5), ("sustain2", 0.3), ("ratio3", 3.73), ("index3", 2.5), ("decay3", 0.9), ("sustain3", 0.2), ("feedback", 0.2), ("decay", 2.5), ("sustain", 0.2), ("release", 1.0), ("key_scale", 0.2)]),
    ],
};

const MAX_VOICES: usize = 24;

#[derive(Clone)]
struct Voice {
    active: bool,
    age: u64,
    freq: f32,
    amp: f32,
    idx_scale: f32,
    gate: usize,
    released: bool,
    /// phases of the three operators, left and right copy
    ph: [[f32; 3]; 2],
    fb: [f32; 2],
    e2: f32,
    e3: f32,
    aenv: Adsr,
    lfo: f32,
    pitch_mul: f32,
    trem: f32,
    ctl: u32,
    expr: Expr,
    xg: f32,
}

pub struct Fm {
    sr: f32,
    v: Vec<f32>,
    voices: Vec<Voice>,
    clock: u64,
}

impl Fm {
    pub fn new(sr: f32, _seed: u32) -> Self {
        Fm { sr, v: PARAMS.iter().map(|d| d.def).collect(), voices: Vec::new(), clock: 0 }
    }
}

impl Instrument for Fm {
    fn set_params(&mut self, v: &[f32]) {
        self.v.copy_from_slice(v);
    }

    fn note_on(&mut self, ev: &NoteEv) {
        let v = &self.v;
        let key = ((ev.pitch as f32 - 60.0) / 12.0).max(0.0);
        let mut vo = Voice {
            active: true,
            age: self.clock,
            freq: midi_to_hz(ev.pitch as f32),
            amp: (1.0 - v[VEL_SENS]) + v[VEL_SENS] * ev.vel * ev.vel,
            idx_scale: ((1.0 - v[VEL_INDEX]) + v[VEL_INDEX] * ev.vel * 1.25) * (1.0 - v[KEY_SCALE] * (key * 0.33).min(0.85)),
            gate: ev.len.max(1),
            released: false,
            ph: [[0.0; 3]; 2],
            fb: [0.0; 2],
            e2: 1.0,
            e3: 1.0,
            aenv: Adsr::default(),
            lfo: 0.0,
            pitch_mul: 1.0,
            trem: 1.0,
            ctl: 0,
            expr: Expr::new(ev, self.sr, 16),
            xg: 1.0,
        };
        self.clock += 1;
        vo.aenv.start(self.sr, v[A], v[D], v[S], v[R]);
        if let Some(slot) = self.voices.iter_mut().find(|x| !x.active) {
            *slot = vo;
        } else if self.voices.len() < MAX_VOICES {
            self.voices.push(vo);
        } else {
            *self.voices.iter_mut().min_by_key(|x| x.age).unwrap() = vo;
        }
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        let v = &self.v;
        let sr = self.sr;
        let algo = v[ALGO] as u32;
        let (r1, r2, r3) = (v[RATIO1], v[RATIO2], v[RATIO3]);
        // per-sample decay of the modulator envelopes towards their sustain level
        let (c2, c3) = ((-6.9 / (v[DECAY2] * sr)).exp(), (-6.9 / (v[DECAY3] * sr)).exp());
        let (s2, s3) = (v[SUSTAIN2], v[SUSTAIN3]);
        let fbk = v[FEEDBACK] * 1.6;
        let stereo = v[DETUNE] > 0.0;
        let det = [2f32.powf(-v[DETUNE] / 2400.0), 2f32.powf(v[DETUNE] / 2400.0)];
        let lfo_inc = 16.0 * v[LFO_RATE] / sr;
        let gain = db_to_lin(v[GAIN]) * 0.32;
        for vo in self.voices.iter_mut().filter(|x| x.active) {
            for i in 0..l.len() {
                if vo.ctl == 0 {
                    let lfo = (TAU * vo.lfo).sin();
                    vo.lfo = (vo.lfo + lfo_inc).fract();
                    vo.pitch_mul = if v[VIBRATO] > 0.0 { 2f32.powf(v[VIBRATO] * lfo / 1200.0) } else { 1.0 };
                    vo.trem = 1.0 - v[TREMOLO] * (0.5 + 0.5 * lfo);
                    if vo.expr.active() {
                        let (ratio, g) = vo.expr.tick();
                        vo.pitch_mul *= ratio as f32;
                        vo.xg = g;
                    }
                }
                vo.ctl = (vo.ctl + 1) & 15;
                if !vo.released {
                    if vo.gate == 0 {
                        vo.released = true;
                        vo.aenv.release();
                    } else {
                        vo.gate -= 1;
                    }
                }
                let a = vo.aenv.tick();
                if vo.aenv.done() {
                    vo.active = false;
                    break;
                }
                vo.e2 = s2 + (vo.e2 - s2) * c2;
                vo.e3 = s3 + (vo.e3 - s3) * c3;
                let (i2, i3) = (v[INDEX2] * vo.e2, v[INDEX3] * vo.e3);
                let dt = vo.freq * vo.pitch_mul / sr;
                let mut out = [0.0f32; 2];
                for (k, o) in out.iter_mut().enumerate().take(if stereo { 2 } else { 1 }) {
                    let d = dt * det[k];
                    let ph = &mut vo.ph[k];
                    let (p1, p2, p3) = (TAU * ph[0], TAU * ph[1], TAU * ph[2]);
                    *o = match algo {
                        0 => {
                            let m3 = (p3 + vo.fb[k] * fbk).sin();
                            vo.fb[k] = m3;
                            let m2 = (p2 + m3 * i3 * vo.idx_scale).sin();
                            (p1 + m2 * i2 * vo.idx_scale).sin()
                        }
                        1 => {
                            let m3 = (p3 + vo.fb[k] * fbk).sin();
                            vo.fb[k] = m3;
                            (p1 + (p2.sin() * i2 + m3 * i3) * vo.idx_scale).sin()
                        }
                        2 => {
                            let m2 = (p2 + vo.fb[k] * fbk).sin();
                            vo.fb[k] = m2;
                            0.7 * (p1 + m2 * i2 * vo.idx_scale).sin() + 0.7 * i3.min(1.0) * p3.sin()
                        }
                        _ => (p1.sin() + i2.min(1.0) * p2.sin() + i3.min(1.0) * p3.sin()) * 0.55,
                    };
                    ph[0] = (ph[0] + d * r1).fract();
                    ph[1] = (ph[1] + d * r2).fract();
                    ph[2] = (ph[2] + d * r3).fract();
                }
                let g = a * vo.amp * gain * vo.trem * vo.xg;
                if stereo {
                    // a little of each side in the other keeps the image from splitting
                    l[i] += (out[0] * 0.8 + out[1] * 0.2) * g;
                    r[i] += (out[1] * 0.8 + out[0] * 0.2) * g;
                } else {
                    l[i] += out[0] * g;
                    r[i] += out[0] * g;
                }
            }
        }
    }
}
