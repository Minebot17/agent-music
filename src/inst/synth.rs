//! Subtractive polysynth: 2 oscillators with unison, sub, noise, SVF filter with envelope,
//! amp ADSR, LFO vibrato / filter modulation.

use super::{Expr, Instrument, NoteEv};
use crate::dsp::*;
use crate::params::{c, p, Kind, ParamDef};

const OSC1: usize = 0;
const OSC2: usize = 1;
const OSC2_SEMI: usize = 2;
const OSC2_DETUNE: usize = 3;
const OSC2_LEVEL: usize = 4;
const PW: usize = 5;
const UNISON: usize = 6;
const UNI_DETUNE: usize = 7;
const WIDTH: usize = 8;
const SUB: usize = 9;
const NOISE: usize = 10;
const FILTER: usize = 11;
const CUTOFF: usize = 12;
const RES: usize = 13;
const FENV: usize = 14;
const KEYTRACK: usize = 15;
const F_A: usize = 16;
const F_D: usize = 17;
const F_S: usize = 18;
const F_R: usize = 19;
const A: usize = 20;
const D: usize = 21;
const S: usize = 22;
const R: usize = 23;
const LFO_RATE: usize = 24;
const VIBRATO: usize = 25;
const VIB_DELAY: usize = 26;
const LFO_FILTER: usize = 27;
const VEL_SENS: usize = 28;
const DRIVE: usize = 29;
const GAIN: usize = 30;

static PARAMS: &[ParamDef] = &[
    c("osc1", 0, &["saw", "square", "triangle", "sine", "noise"], "oscillator 1 waveform"),
    c("osc2", 0, &["off", "saw", "square", "triangle", "sine"], "oscillator 2 waveform"),
    p("osc2_semi", 0.0, -24.0, 24.0, "osc2 transpose, semitones"),
    p("osc2_detune", 7.0, -100.0, 100.0, "osc2 fine detune, cents"),
    p("osc2_level", 0.5, 0.0, 1.0, "osc2 level"),
    p("pulse_width", 0.5, 0.05, 0.95, "square pulse width"),
    p("unison", 1.0, 1.0, 7.0, "unison voices per note (1..7)"),
    p("unison_detune", 15.0, 0.0, 100.0, "unison spread, cents"),
    p("width", 0.7, 0.0, 1.0, "stereo spread of unison voices"),
    p("sub", 0.0, 0.0, 1.0, "sine sub oscillator one octave down"),
    p("noise", 0.0, 0.0, 1.0, "white noise level"),
    c("filter", 0, &["lp", "hp", "bp", "off"], "filter type"),
    p("cutoff", 8000.0, 20.0, 20000.0, "filter cutoff, Hz"),
    p("resonance", 0.2, 0.0, 1.0, "filter resonance"),
    p("filter_env", 0.0, -8.0, 8.0, "filter envelope amount, octaves"),
    p("key_track", 0.0, 0.0, 1.0, "cutoff follows pitch"),
    p("f_attack", 0.005, 0.0, 10.0, "filter env attack, s"),
    p("f_decay", 0.2, 0.001, 10.0, "filter env decay, s"),
    p("f_sustain", 0.3, 0.0, 1.0, "filter env sustain"),
    p("f_release", 0.2, 0.001, 10.0, "filter env release, s"),
    p("attack", 0.005, 0.0, 10.0, "amp attack, s"),
    p("decay", 0.2, 0.001, 10.0, "amp decay, s"),
    p("sustain", 0.8, 0.0, 1.0, "amp sustain"),
    p("release", 0.15, 0.001, 10.0, "amp release, s"),
    p("lfo_rate", 5.0, 0.01, 30.0, "LFO rate, Hz"),
    p("vibrato", 0.0, 0.0, 100.0, "LFO to pitch, cents"),
    p("vibrato_delay", 0.2, 0.0, 2.0, "vibrato onset delay, s"),
    p("lfo_filter", 0.0, 0.0, 4.0, "LFO to cutoff, octaves"),
    p("vel_sens", 0.6, 0.0, 1.0, "velocity sensitivity"),
    p("drive", 0.0, 0.0, 1.0, "per-voice saturation"),
    p("gain", 0.0, -24.0, 24.0, "output gain, dB"),
];

pub static KIND: Kind = Kind {
    name: "synth",
    doc: "Subtractive polysynth (leads, pads, strings, basses, plucks, organs).",
    params: PARAMS,
    presets: &[
        ("saw_lead", &[("osc2", 1.0), ("osc2_detune", 9.0), ("cutoff", 5200.0), ("resonance", 0.25), ("filter_env", 1.0), ("vibrato", 12.0), ("release", 0.2), ("drive", 0.3)]),
        ("square_lead", &[("osc1", 1.0), ("osc2", 2.0), ("osc2_semi", 12.0), ("osc2_level", 0.25), ("cutoff", 4200.0), ("vibrato", 10.0), ("pulse_width", 0.4)]),
        ("supersaw", &[("unison", 7.0), ("unison_detune", 28.0), ("osc2", 1.0), ("osc2_semi", 12.0), ("osc2_level", 0.35), ("cutoff", 9000.0), ("release", 0.3), ("width", 1.0)]),
        ("pad", &[("unison", 5.0), ("unison_detune", 18.0), ("osc2", 1.0), ("osc2_semi", -12.0), ("cutoff", 2400.0), ("filter_env", 1.2), ("f_attack", 0.8), ("f_decay", 2.0), ("f_sustain", 0.6), ("attack", 0.5), ("decay", 1.0), ("sustain", 0.85), ("release", 1.2), ("width", 1.0)]),
        ("strings", &[("unison", 5.0), ("unison_detune", 14.0), ("osc2", 1.0), ("osc2_semi", 12.0), ("osc2_level", 0.3), ("cutoff", 4200.0), ("resonance", 0.1), ("key_track", 0.4), ("attack", 0.09), ("decay", 0.4), ("sustain", 0.9), ("release", 0.35), ("vibrato", 7.0), ("lfo_rate", 5.6), ("vibrato_delay", 0.25), ("width", 0.9), ("vel_sens", 0.4)]),
        ("staccato_strings", &[("unison", 5.0), ("unison_detune", 12.0), ("osc2", 1.0), ("osc2_semi", 12.0), ("osc2_level", 0.35), ("cutoff", 3600.0), ("filter_env", 1.4), ("f_decay", 0.12), ("f_sustain", 0.2), ("key_track", 0.4), ("attack", 0.012), ("decay", 0.22), ("sustain", 0.35), ("release", 0.12), ("width", 0.9), ("vel_sens", 0.5)]),
        ("brass", &[("osc2", 1.0), ("osc2_detune", 5.0), ("cutoff", 900.0), ("filter_env", 2.6), ("f_attack", 0.06), ("f_decay", 0.3), ("f_sustain", 0.55), ("attack", 0.04), ("sustain", 0.9), ("release", 0.18), ("unison", 3.0), ("unison_detune", 8.0)]),
        ("synth_bass", &[("osc2", 2.0), ("osc2_semi", -12.0), ("osc2_level", 0.6), ("sub", 0.5), ("cutoff", 420.0), ("resonance", 0.3), ("filter_env", 2.6), ("f_decay", 0.16), ("f_sustain", 0.25), ("decay", 0.3), ("sustain", 0.75), ("release", 0.08), ("drive", 0.4), ("width", 0.0)]),
        ("sub_bass", &[("osc1", 3.0), ("sub", 0.3), ("filter", 3.0), ("attack", 0.008), ("sustain", 1.0), ("release", 0.1), ("drive", 0.2), ("width", 0.0)]),
        ("pluck", &[("osc2", 2.0), ("osc2_semi", 12.0), ("osc2_level", 0.3), ("cutoff", 700.0), ("resonance", 0.3), ("filter_env", 4.0), ("f_decay", 0.14), ("f_sustain", 0.0), ("decay", 0.35), ("sustain", 0.0), ("release", 0.25)]),
        ("organ", &[("osc1", 3.0), ("osc2", 4.0), ("osc2_semi", 12.0), ("osc2_detune", 0.0), ("osc2_level", 0.6), ("sub", 0.5), ("filter", 3.0), ("attack", 0.004), ("sustain", 1.0), ("release", 0.06), ("vel_sens", 0.1)]),
        ("bell", &[("osc1", 3.0), ("osc2", 4.0), ("osc2_semi", 19.0), ("osc2_level", 0.45), ("filter", 3.0), ("decay", 1.6), ("sustain", 0.0), ("release", 1.2)]),
        ("noise_riser", &[("osc1", 4.0), ("filter", 2.0), ("cutoff", 2500.0), ("resonance", 0.5), ("attack", 1.5), ("sustain", 1.0), ("release", 0.05), ("vel_sens", 0.0)]),
    ],
};

const MAX_UNI: usize = 7;
const MAX_VOICES: usize = 24;

#[derive(Clone)]
struct Voice {
    active: bool,
    pitch: i32,
    freq: f32,
    amp: f32,
    gate: usize,
    released: bool,
    age: u64,
    elapsed: u64,
    n_uni: usize,
    ph1: [f32; MAX_UNI],
    ph2: [f32; MAX_UNI],
    det: [f32; MAX_UNI],
    pl: [f32; MAX_UNI],
    pr: [f32; MAX_UNI],
    subph: f32,
    fl: Svf,
    fr: Svf,
    aenv: Adsr,
    fenv: Adsr,
    lfo: f32,
    g: f32,
    pitch_mul: f32,
    ctl: u32,
    rng: Rng,
    expr: Expr,
    xg: f32,
}

pub struct Synth {
    sr: f32,
    v: Vec<f32>,
    voices: Vec<Voice>,
    rng: Rng,
    clock: u64,
}

impl Synth {
    pub fn new(sr: f32, seed: u32) -> Self {
        Synth { sr, v: PARAMS.iter().map(|d| d.def).collect(), voices: Vec::new(), rng: Rng::new(seed), clock: 0 }
    }
}

#[inline]
fn osc(wave: u32, ph: f32, dt: f32, pw: f32, rng: &mut Rng) -> f32 {
    match wave {
        0 => 2.0 * ph - 1.0 - poly_blep(ph, dt),
        1 => {
            let mut s = if ph < pw { 1.0 } else { -1.0 };
            s += poly_blep(ph, dt);
            let mut t2 = ph + 1.0 - pw;
            if t2 >= 1.0 {
                t2 -= 1.0;
            }
            s - poly_blep(t2, dt)
        }
        2 => 1.0 - 4.0 * (ph - 0.5).abs(),
        3 => (TAU * ph).sin(),
        _ => rng.bi(),
    }
}

impl Instrument for Synth {
    fn set_params(&mut self, v: &[f32]) {
        self.v.copy_from_slice(v);
    }

    fn note_on(&mut self, ev: &NoteEv) {
        let v = &self.v;
        let n_uni = (v[UNISON].round() as usize).clamp(1, MAX_UNI);
        let mut vo = Voice {
            active: true,
            pitch: ev.pitch,
            freq: midi_to_hz(ev.pitch as f32),
            amp: (1.0 - v[VEL_SENS]) + v[VEL_SENS] * ev.vel * ev.vel,
            gate: ev.len.max(1),
            released: false,
            age: self.clock,
            elapsed: 0,
            n_uni,
            ph1: [0.0; MAX_UNI],
            ph2: [0.0; MAX_UNI],
            det: [1.0; MAX_UNI],
            pl: [1.0; MAX_UNI],
            pr: [1.0; MAX_UNI],
            subph: 0.0,
            fl: Svf::default(),
            fr: Svf::default(),
            aenv: Adsr::default(),
            fenv: Adsr::default(),
            lfo: 0.0,
            g: 0.1,
            pitch_mul: 1.0,
            ctl: 0,
            expr: Expr::new(ev, self.sr, 16),
            xg: 1.0,
            rng: Rng::new(self.rng.next_u32()),
        };
        self.clock += 1;
        let norm = 0.4 / (n_uni as f32).sqrt();
        for u in 0..n_uni {
            let d = if n_uni == 1 { 0.0 } else { u as f32 / (n_uni - 1) as f32 * 2.0 - 1.0 };
            vo.det[u] = 2f32.powf(d * v[UNI_DETUNE] / 1200.0);
            let (pl, pr) = pan_gains(d * v[WIDTH]);
            vo.pl[u] = pl * norm;
            vo.pr[u] = pr * norm;
            if n_uni > 1 {
                vo.ph1[u] = self.rng.uni();
                vo.ph2[u] = self.rng.uni();
            }
        }
        vo.aenv.start(self.sr, v[A], v[D], v[S], v[R]);
        vo.fenv.start(self.sr, v[F_A], v[F_D], v[F_S], v[F_R]);
        if let Some(slot) = self.voices.iter_mut().find(|x| !x.active) {
            *slot = vo;
        } else if self.voices.len() < MAX_VOICES {
            self.voices.push(vo);
        } else {
            let oldest = self.voices.iter_mut().min_by_key(|x| x.age).unwrap();
            *oldest = vo;
        }
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        let v = &self.v;
        let sr = self.sr;
        let w1 = v[OSC1] as u32;
        let has2 = v[OSC2] >= 1.0;
        let w2 = (v[OSC2] as u32).saturating_sub(1);
        let osc2_ratio = 2f32.powf((v[OSC2_SEMI] + v[OSC2_DETUNE] / 100.0) / 12.0);
        let osc2_lvl = v[OSC2_LEVEL];
        let pw = v[PW];
        let ftype = v[FILTER] as u32;
        let k = 2.0 - 1.9 * v[RES];
        let gain = db_to_lin(v[GAIN]);
        let drive = v[DRIVE];
        let dgain = 1.0 + drive * 6.0;
        let dnorm = 1.0 / fast_tanh(dgain).max(0.3) * (1.0 - 0.35 * drive);
        let lfo_inc = 16.0 * v[LFO_RATE] / sr;
        let vib_delay = (v[VIB_DELAY] * sr) as u64;
        for vo in self.voices.iter_mut().filter(|x| x.active) {
            let base_dt = vo.freq / sr;
            let mut t: u64 = 0;
            for i in 0..l.len() {
                if vo.ctl == 0 {
                    let lfo = (TAU * vo.lfo).sin();
                    vo.lfo += lfo_inc;
                    if vo.lfo >= 1.0 {
                        vo.lfo -= 1.0;
                    }
                    vo.pitch_mul = if v[VIBRATO] > 0.0 && vo.aenv_age(t) >= vib_delay {
                        2f32.powf(v[VIBRATO] * lfo / 1200.0)
                    } else {
                        1.0
                    };
                    if vo.expr.active() {
                        let (ratio, g) = vo.expr.tick();
                        vo.pitch_mul *= ratio as f32;
                        vo.xg = g;
                    }
                    if ftype != 3 {
                        let oct = v[FENV] * vo.fenv.val + v[LFO_FILTER] * lfo + v[KEYTRACK] * (vo.pitch as f32 - 60.0) / 12.0;
                        vo.g = Svf::g(v[CUTOFF] * 2f32.powf(oct), sr);
                    }
                }
                vo.ctl = (vo.ctl + 1) & 15;
                t += 1;
                if !vo.released {
                    if vo.gate == 0 {
                        vo.released = true;
                        vo.aenv.release();
                        vo.fenv.release();
                    } else {
                        vo.gate -= 1;
                    }
                }
                let a = vo.aenv.tick();
                vo.fenv.tick();
                if vo.aenv.done() {
                    vo.active = false;
                    break;
                }
                let dt = base_dt * vo.pitch_mul;
                let (mut sl, mut sr_) = (0.0f32, 0.0f32);
                for u in 0..vo.n_uni {
                    let d1 = (dt * vo.det[u]).min(0.45);
                    let mut s = osc(w1, vo.ph1[u], d1, pw, &mut vo.rng);
                    vo.ph1[u] += d1;
                    if vo.ph1[u] >= 1.0 {
                        vo.ph1[u] -= 1.0;
                    }
                    if has2 {
                        let d2 = (d1 * osc2_ratio).min(0.45);
                        s += osc(w2, vo.ph2[u], d2, pw, &mut vo.rng) * osc2_lvl;
                        vo.ph2[u] += d2;
                        if vo.ph2[u] >= 1.0 {
                            vo.ph2[u] -= 1.0;
                        }
                    }
                    sl += s * vo.pl[u];
                    sr_ += s * vo.pr[u];
                }
                let mut c = 0.0;
                if v[SUB] > 0.0 {
                    c += (TAU * vo.subph).sin() * v[SUB] * 0.5;
                    vo.subph += dt * 0.5;
                    if vo.subph >= 1.0 {
                        vo.subph -= 1.0;
                    }
                }
                if v[NOISE] > 0.0 {
                    c += vo.rng.bi() * v[NOISE] * 0.4;
                }
                sl += c;
                sr_ += c;
                if ftype != 3 {
                    let (lo, bp, hp) = vo.fl.tick(sl, vo.g, k);
                    let (lo2, bp2, hp2) = vo.fr.tick(sr_, vo.g, k);
                    match ftype {
                        0 => {
                            sl = lo;
                            sr_ = lo2;
                        }
                        1 => {
                            sl = hp;
                            sr_ = hp2;
                        }
                        _ => {
                            sl = bp;
                            sr_ = bp2;
                        }
                    }
                }
                if drive > 0.0 {
                    sl = fast_tanh(sl * dgain) * dnorm;
                    sr_ = fast_tanh(sr_ * dgain) * dnorm;
                }
                let g = a * vo.amp * gain * vo.xg;
                l[i] += sl * g;
                r[i] += sr_ * g;
            }
            vo.elapsed += t;
        }
    }
}

impl Voice {
    #[inline]
    fn aenv_age(&self, t: u64) -> u64 {
        self.elapsed + t
    }
}
