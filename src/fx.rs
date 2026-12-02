//! Mixer effects. Stereo in place; `mix` is always a dry/wet crossfade (1 = wet only).

use crate::dsp::*;
use crate::params::{c, p, Kind, ParamDef};

pub trait Fx: Send {
    fn set_params(&mut self, v: &[f32]);
    /// `pos` = absolute song position of the first sample
    fn process(&mut self, l: &mut [f32], r: &mut [f32], pos: u64);
    /// true for effects controlled by another channel's signal
    fn wants_key(&self) -> bool {
        false
    }
    /// like `process`, with the key (sidechain) signal of the same span
    fn process_keyed(&mut self, l: &mut [f32], r: &mut [f32], pos: u64, _kl: &[f32], _kr: &[f32]) {
        self.process(l, r, pos)
    }
}

/// Every effect kind: the core set here, more in `fx2`, the convolver in `conv`.
pub fn kinds() -> Vec<&'static Kind> {
    let mut v: Vec<&'static Kind> = KINDS.to_vec();
    v.extend(crate::fx2::KINDS.iter().copied());
    v.push(&crate::conv::KIND);
    v
}

pub static KINDS: &[&Kind] = &[
    &AMP_KIND, &EQ_KIND, &COMP_KIND, &REVERB_KIND, &DELAY_KIND, &CHORUS_KIND, &FILTER_KIND, &DRIVE_KIND,
    &LIMITER_KIND, &STEREO_KIND, &DUCK_KIND,
];

pub fn kind(name: &str) -> Option<&'static Kind> {
    kinds().into_iter().find(|k| k.name.eq_ignore_ascii_case(name))
}

pub fn make(kind: &str, sr: f32, bpm: f32, file: Option<&str>) -> Result<Box<dyn Fx>, String> {
    Ok(match kind.to_ascii_lowercase().as_str() {
        "amp" => Box::new(Amp::new(sr)),
        "eq" => Box::new(Eq::new(sr)),
        "compressor" => Box::new(Compressor::new(sr)),
        "reverb" => Box::new(Reverb::new(sr)),
        "delay" => Box::new(Delay::new(sr, bpm)),
        "chorus" => Box::new(Chorus::new(sr)),
        "filter" => Box::new(Filter::new(sr)),
        "drive" => Box::new(Drive::new(sr)),
        "limiter" => Box::new(Limiter::new(sr)),
        "stereo" => Box::new(Stereo::new(sr)),
        "duck" => Box::new(Duck::new(sr, bpm)),
        "convolver" => Box::new(crate::conv::Convolver::new(sr, file)?),
        other => match crate::fx2::make(other, sr, bpm) {
            Some(f) => f,
            None => return Err(format!("unknown fx '{}'. Effects: {}", other, kinds().iter().map(|k| k.name).collect::<Vec<_>>().join(", "))),
        },
    })
}

// ---------------------------------------------------------------- amp

static AMP_PARAMS: &[ParamDef] = &[
    p("drive", 0.7, 0.0, 1.0, "preamp gain (0 clean .. 1 high gain)"),
    p("bass", 0.0, -1.0, 1.0, "bass tone (+-12 dB)"),
    p("mid", 0.0, -1.0, 1.0, "mid tone (+-12 dB)"),
    p("treble", 0.0, -1.0, 1.0, "treble tone (+-12 dB)"),
    p("presence", 0.0, -1.0, 1.0, "presence (+-9 dB at 4.5 kHz)"),
    p("tight", 110.0, 20.0, 500.0, "low cut before distortion, Hz (higher = tighter chugs)"),
    c("cab", 1, &["off", "4x12", "1x12", "bass"], "speaker cabinet simulation"),
    p("level", -15.0, -60.0, 12.0, "output level, dB"),
    p("gate", -40.0, -90.0, -10.0, "noise gate threshold on the input, dB (-90 = off). Keeps palm mutes and stops tight under high gain"),
];
pub static AMP_KIND: Kind = Kind {
    name: "amp",
    doc: "Guitar/bass amplifier: 2-stage tube-style distortion (4x oversampled), tone stack, cabinet. Left and right are distorted independently.",
    params: AMP_PARAMS,
    presets: &[
        ("clean", &[("drive", 0.12), ("treble", 0.2), ("cab", 2.0), ("level", -8.0), ("gate", -90.0)]),
        ("crunch", &[("drive", 0.45), ("mid", 0.2), ("level", -13.0), ("gate", -55.0)]),
        ("rhythm", &[("drive", 0.72), ("bass", 0.2), ("tight", 90.0), ("level", -14.0), ("gate", -33.0)]),
        ("lead", &[("drive", 0.85), ("mid", 0.35), ("treble", 0.25), ("presence", 0.2), ("tight", 160.0), ("level", -15.0), ("gate", -62.0)]),
        ("bass", &[("drive", 0.3), ("bass", 0.2), ("mid", 0.1), ("tight", 35.0), ("cab", 3.0), ("level", -17.0), ("gate", -60.0)]),
    ],
};

#[derive(Clone, Default)]
struct AmpSide {
    hp: Biquad,
    pre: Biquad,
    pre_lp: Biquad,
    up: [Biquad; 2],
    dn: [Biquad; 2],
    dc: Biquad,
    tone: [Biquad; 4],
    cab: [Biquad; 6],
    env: f32,
    gg: f32,
}
impl AmpSide {
    #[inline]
    fn tick(&mut self, x: f32, gain: f32, level: f32, n_cab: usize, gate: &[f32; 4]) -> f32 {
        let x = self.hp.tick(x);
        // noise gate (downward expander) before the gain stages
        let a = x.abs();
        self.env = if a > self.env { a } else { a + (self.env - a) * gate[1] };
        let target = if self.env >= gate[0] {
            1.0
        } else {
            let r = self.env / gate[0];
            r * r
        };
        self.gg += (target - self.gg) * if target > self.gg { gate[2] } else { gate[3] };
        let x = self.pre_lp.tick(self.pre.tick(x)) * gain * self.gg;
        let mut y = 0.0;
        for k in 0..4 {
            let u = if k == 0 { x * 4.0 } else { 0.0 };
            let u = self.up[0].tick(u);
            let u = self.up[1].tick(u);
            // stage 1: asymmetric, stage 2: symmetric
            let s1 = fast_tanh(u + 0.18) - 0.1781;
            let s2 = fast_tanh(self.dc.tick(s1) * 2.2);
            let d = self.dn[0].tick(s2);
            y = self.dn[1].tick(d);
        }
        for b in self.tone.iter_mut() {
            y = b.tick(y);
        }
        for b in self.cab[..n_cab].iter_mut() {
            y = b.tick(y);
        }
        y * level
    }
}

pub struct Amp {
    sr: f32,
    side: [AmpSide; 2],
    gain: f32,
    level: f32,
    n_cab: usize,
    gate: [f32; 4],
}
impl Amp {
    fn new(sr: f32) -> Self {
        let mut a = Amp { sr, side: [AmpSide::default(), AmpSide::default()], gain: 1.0, level: 1.0, n_cab: 0, gate: [0.0; 4] };
        a.set_params(&AMP_PARAMS.iter().map(|d| d.def).collect::<Vec<_>>());
        a
    }
}
impl Fx for Amp {
    fn set_params(&mut self, v: &[f32]) {
        let sr = self.sr;
        let os = sr * 4.0;
        self.gain = db_to_lin(v[0] * 54.0);
        self.level = db_to_lin(v[7]);
        self.gate = [
            if v[8] <= -89.0 { 0.0 } else { db_to_lin(v[8]) },
            tau_coef(0.012, sr),
            1.0 - tau_coef(0.0006, sr),
            1.0 - tau_coef(0.015, sr),
        ];
        let cab = v[6] as usize;
        for s in self.side.iter_mut() {
            s.hp.set(Bq::Hp, sr, v[5], 0.7, 0.0);
            s.pre.set(Bq::Peak, sr, 720.0, 0.5, 3.0);
            s.pre_lp.set(Bq::Lp, sr, 7000.0, 0.7, 0.0);
            let fc = (sr * 0.45).min(19000.0);
            s.up[0].set(Bq::Lp, os, fc, 0.541, 0.0);
            s.up[1].set(Bq::Lp, os, fc, 1.307, 0.0);
            s.dn[0].set(Bq::Lp, os, fc, 0.541, 0.0);
            s.dn[1].set(Bq::Lp, os, fc, 1.307, 0.0);
            s.dc.set(Bq::Hp, os, 45.0, 0.7, 0.0);
            s.tone[0].set(Bq::LowShelf, sr, 140.0, 0.7, v[1] * 12.0);
            s.tone[1].set(Bq::Peak, sr, 650.0, 0.8, v[2] * 12.0);
            s.tone[2].set(Bq::HighShelf, sr, 3200.0, 0.7, v[3] * 12.0);
            s.tone[3].set(Bq::Peak, sr, 4500.0, 1.0, v[4] * 9.0);
            match cab {
                1 => {
                    s.cab[0].set(Bq::Hp, sr, 80.0, 0.9, 0.0);
                    s.cab[1].set(Bq::Peak, sr, 135.0, 0.8, 4.0);
                    s.cab[2].set(Bq::HighShelf, sr, 1500.0, 0.6, -4.5);
                    s.cab[3].set(Bq::Peak, sr, 2700.0, 1.3, 4.0);
                    s.cab[4].set(Bq::Lp, sr, 5200.0, 0.541, 0.0);
                    s.cab[5].set(Bq::Lp, sr, 5200.0, 1.307, 0.0);
                }
                2 => {
                    s.cab[0].set(Bq::Hp, sr, 95.0, 0.8, 0.0);
                    s.cab[1].set(Bq::Peak, sr, 180.0, 1.0, 2.0);
                    s.cab[2].set(Bq::HighShelf, sr, 1800.0, 0.6, -4.0);
                    s.cab[3].set(Bq::Peak, sr, 3200.0, 1.2, 3.0);
                    s.cab[4].set(Bq::Lp, sr, 6200.0, 0.541, 0.0);
                    s.cab[5].set(Bq::Lp, sr, 6200.0, 1.307, 0.0);
                }
                3 => {
                    s.cab[0].set(Bq::Hp, sr, 38.0, 0.8, 0.0);
                    s.cab[1].set(Bq::Peak, sr, 80.0, 1.0, 3.0);
                    s.cab[2].set(Bq::Peak, sr, 350.0, 1.0, -3.0);
                    s.cab[3].set(Bq::Peak, sr, 1500.0, 1.0, 2.5);
                    s.cab[4].set(Bq::Lp, sr, 3600.0, 0.541, 0.0);
                    s.cab[5].set(Bq::Lp, sr, 3600.0, 1.307, 0.0);
                }
                _ => {}
            }
        }
        self.n_cab = if cab == 0 { 0 } else { 6 };
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let (g, lv, nc, gate) = (self.gain, self.level, self.n_cab, self.gate);
        let [a, b] = &mut self.side;
        let mut left = move || {
            for x in l.iter_mut() {
                *x = a.tick(*x, g, lv, nc, &gate);
            }
        };
        let mut right = move || {
            for x in r.iter_mut() {
                *x = b.tick(*x, g, lv, nc, &gate);
            }
        };
        // the two sides are independent: inside the render pool they run on two cores
        if rayon::current_thread_index().is_some() && rayon::current_num_threads() > 1 {
            rayon::join(left, right);
        } else {
            left();
            right();
        }
    }
}

// ---------------------------------------------------------------- eq

static EQ_PARAMS: &[ParamDef] = &[
    p("hp", 0.0, 0.0, 2000.0, "high-pass cutoff, Hz (0 = off)"),
    p("lp", 0.0, 0.0, 22000.0, "low-pass cutoff, Hz (0 = off)"),
    p("low_gain", 0.0, -24.0, 24.0, "low shelf gain, dB"),
    p("low_freq", 120.0, 20.0, 2000.0, "low shelf frequency, Hz"),
    p("mid1_gain", 0.0, -24.0, 24.0, "bell 1 gain, dB"),
    p("mid1_freq", 400.0, 20.0, 20000.0, "bell 1 frequency, Hz"),
    p("mid1_q", 1.0, 0.1, 12.0, "bell 1 Q"),
    p("mid2_gain", 0.0, -24.0, 24.0, "bell 2 gain, dB"),
    p("mid2_freq", 2500.0, 20.0, 20000.0, "bell 2 frequency, Hz"),
    p("mid2_q", 1.0, 0.1, 12.0, "bell 2 Q"),
    p("high_gain", 0.0, -24.0, 24.0, "high shelf gain, dB"),
    p("high_freq", 8000.0, 500.0, 20000.0, "high shelf frequency, Hz"),
];
pub static EQ_KIND: Kind = Kind {
    name: "eq",
    doc: "Parametric EQ: high-pass, low shelf, two bells, high shelf, low-pass.",
    params: EQ_PARAMS,
    presets: &[],
};
pub struct Eq {
    sr: f32,
    l: Vec<Biquad>,
    r: Vec<Biquad>,
}
impl Eq {
    fn new(sr: f32) -> Self {
        Eq { sr, l: vec![], r: vec![] }
    }
}
impl Fx for Eq {
    fn set_params(&mut self, v: &[f32]) {
        let sr = self.sr;
        let mut specs: Vec<(Bq, f32, f32, f32)> = Vec::new();
        if v[0] > 0.0 {
            specs.push((Bq::Hp, v[0], 0.707, 0.0));
        }
        if v[2] != 0.0 {
            specs.push((Bq::LowShelf, v[3], 0.707, v[2]));
        }
        if v[4] != 0.0 {
            specs.push((Bq::Peak, v[5], v[6], v[4]));
        }
        if v[7] != 0.0 {
            specs.push((Bq::Peak, v[8], v[9], v[7]));
        }
        if v[10] != 0.0 {
            specs.push((Bq::HighShelf, v[11], 0.707, v[10]));
        }
        if v[1] > 0.0 {
            specs.push((Bq::Lp, v[1], 0.707, 0.0));
        }
        // keep filter state when only coefficients change (automation)
        if self.l.len() != specs.len() {
            self.l = vec![Biquad::default(); specs.len()];
            self.r = vec![Biquad::default(); specs.len()];
        }
        for (i, (k, f, q, g)) in specs.into_iter().enumerate() {
            self.l[i].set(k, sr, f, q, g);
            self.r[i].set(k, sr, f, q, g);
        }
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        for b in self.l.iter_mut() {
            for x in l.iter_mut() {
                *x = b.tick(*x);
            }
        }
        for b in self.r.iter_mut() {
            for x in r.iter_mut() {
                *x = b.tick(*x);
            }
        }
    }
}

// ---------------------------------------------------------------- compressor

static COMP_PARAMS: &[ParamDef] = &[
    p("threshold", -18.0, -60.0, 0.0, "threshold, dB"),
    p("ratio", 4.0, 1.0, 30.0, "ratio"),
    p("attack", 10.0, 0.05, 300.0, "attack, ms"),
    p("release", 120.0, 5.0, 3000.0, "release, ms"),
    p("knee", 6.0, 0.0, 24.0, "soft knee width, dB"),
    p("makeup", 0.0, -12.0, 36.0, "make-up gain, dB"),
    p("mix", 1.0, 0.0, 1.0, "dry/wet (parallel compression)"),
];
pub static COMP_KIND: Kind = Kind {
    name: "compressor",
    doc: "Stereo-linked feed-forward compressor.",
    params: COMP_PARAMS,
    presets: &[
        ("glue", &[("threshold", -16.0), ("ratio", 2.5), ("attack", 30.0), ("release", 200.0), ("makeup", 2.0)]),
        ("drums", &[("threshold", -14.0), ("ratio", 4.0), ("attack", 12.0), ("release", 90.0), ("makeup", 3.0)]),
        ("bass", &[("threshold", -20.0), ("ratio", 5.0), ("attack", 20.0), ("release", 150.0), ("makeup", 4.0)]),
        ("smash", &[("threshold", -28.0), ("ratio", 10.0), ("attack", 3.0), ("release", 80.0), ("makeup", 10.0), ("mix", 0.5)]),
    ],
};
pub struct Compressor {
    sr: f32,
    v: Vec<f32>,
    att: f32,
    rel: f32,
    gr: f32,
}
impl Compressor {
    fn new(sr: f32) -> Self {
        let mut c = Compressor { sr, v: vec![], att: 0.0, rel: 0.0, gr: 0.0 };
        c.set_params(&COMP_PARAMS.iter().map(|d| d.def).collect::<Vec<_>>());
        c
    }
}
impl Fx for Compressor {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
        self.att = tau_coef(v[2] * 0.001, self.sr);
        self.rel = tau_coef(v[3] * 0.001, self.sr);
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let (thr, ratio, knee, makeup, mix) = (self.v[0], self.v[1], self.v[4], self.v[5], self.v[6]);
        let slope = 1.0 / ratio - 1.0;
        for i in 0..l.len() {
            let x = l[i].abs().max(r[i].abs());
            let over = lin_to_db(x) - thr;
            let target = if 2.0 * over < -knee {
                0.0
            } else if 2.0 * over.abs() <= knee && knee > 0.0 {
                slope * (over + knee * 0.5) * (over + knee * 0.5) / (2.0 * knee)
            } else {
                slope * over
            };
            let coef = if target < self.gr { self.att } else { self.rel };
            self.gr = target + (self.gr - target) * coef;
            let g = db_to_lin(self.gr + makeup);
            let g = 1.0 - mix + mix * g;
            l[i] *= g;
            r[i] *= g;
        }
    }
}

// ---------------------------------------------------------------- reverb

static REVERB_PARAMS: &[ParamDef] = &[
    p("size", 0.6, 0.0, 1.0, "room size"),
    p("decay", 1.8, 0.1, 20.0, "decay time (RT60), s"),
    p("damping", 0.5, 0.0, 1.0, "high-frequency damping"),
    p("predelay", 10.0, 0.0, 250.0, "pre-delay, ms"),
    p("lowcut", 180.0, 20.0, 2000.0, "low cut on the reverb input, Hz"),
    p("mix", 0.25, 0.0, 1.0, "dry/wet (use 1 on a send bus)"),
    p("width", 1.0, 0.0, 1.0, "stereo width of the tail"),
];
pub static REVERB_KIND: Kind = Kind {
    name: "reverb",
    doc: "Feedback-delay-network reverb (8 lines).",
    params: REVERB_PARAMS,
    presets: &[
        ("room", &[("size", 0.3), ("decay", 0.6), ("damping", 0.6), ("predelay", 3.0)]),
        ("hall", &[("size", 0.8), ("decay", 2.6), ("damping", 0.45), ("predelay", 20.0)]),
        ("plate", &[("size", 0.5), ("decay", 1.5), ("damping", 0.25), ("predelay", 5.0)]),
        ("arena", &[("size", 1.0), ("decay", 3.8), ("damping", 0.55), ("predelay", 35.0), ("lowcut", 250.0)]),
    ],
};
const RV_BASE: [f32; 8] = [1687.0, 1601.0, 2053.0, 2251.0, 2473.0, 2707.0, 2999.0, 3251.0];
const RV_AP: [f32; 4] = [142.0, 379.0, 107.0, 277.0];
pub struct Reverb {
    sr: f32,
    lines: [Vec<f32>; 8],
    len: [usize; 8],
    idx: [usize; 8],
    lp: [f32; 8],
    g: [f32; 8],
    damp: f32,
    ap: [Vec<f32>; 4],
    api: [usize; 4],
    pre_l: Vec<f32>,
    pre_r: Vec<f32>,
    pre_i: usize,
    pre_n: usize,
    hp: [f32; 2],
    hp_k: f32,
    mix: f32,
    width: f32,
}
impl Reverb {
    fn new(sr: f32) -> Self {
        let scale = sr / 44100.0;
        let max_pre = (0.26 * sr) as usize + 2;
        let mut rv = Reverb {
            sr,
            lines: std::array::from_fn(|i| vec![0.0; (RV_BASE[i] * 1.55 * scale) as usize + 4]),
            len: [1; 8],
            idx: [0; 8],
            lp: [0.0; 8],
            g: [0.0; 8],
            damp: 0.5,
            ap: std::array::from_fn(|i| vec![0.0; (RV_AP[i] * scale) as usize + 1]),
            api: [0; 4],
            pre_l: vec![0.0; max_pre],
            pre_r: vec![0.0; max_pre],
            pre_i: 0,
            pre_n: 1,
            hp: [0.0; 2],
            hp_k: 0.0,
            mix: 0.25,
            width: 1.0,
        };
        rv.set_params(&REVERB_PARAMS.iter().map(|d| d.def).collect::<Vec<_>>());
        rv
    }
}
impl Fx for Reverb {
    fn set_params(&mut self, v: &[f32]) {
        let scale = self.sr / 44100.0;
        for i in 0..8 {
            let n = ((RV_BASE[i] * (0.35 + 1.15 * v[0]) * scale) as usize).clamp(8, self.lines[i].len());
            self.len[i] = n;
            if self.idx[i] >= n {
                self.idx[i] = 0;
            }
            self.g[i] = 10f32.powf(-3.0 * n as f32 / (v[1] * self.sr));
        }
        self.damp = 1.0 - 0.8 * v[2];
        self.pre_n = ((v[3] * 0.001 * self.sr) as usize).clamp(1, self.pre_l.len() - 1);
        self.hp_k = 1.0 - (-TAU * v[4] / self.sr).exp();
        self.mix = v[5];
        self.width = v[6];
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let pn = self.pre_l.len();
        for i in 0..l.len() {
            // pre-delay
            let rd = (self.pre_i + pn - self.pre_n) % pn;
            let (mut il, mut ir) = (self.pre_l[rd], self.pre_r[rd]);
            self.pre_l[self.pre_i] = l[i];
            self.pre_r[self.pre_i] = r[i];
            self.pre_i = (self.pre_i + 1) % pn;
            // low cut
            self.hp[0] += self.hp_k * (il - self.hp[0]);
            self.hp[1] += self.hp_k * (ir - self.hp[1]);
            il -= self.hp[0];
            ir -= self.hp[1];
            // input diffusion
            for k in 0..4 {
                let x = if k < 2 { &mut il } else { &mut ir };
                let buf = &mut self.ap[k];
                let d = buf[self.api[k]];
                let y = d - 0.6 * *x;
                buf[self.api[k]] = *x + 0.6 * y;
                self.api[k] = (self.api[k] + 1) % buf.len();
                *x = y;
            }
            let mut o = [0.0f32; 8];
            let mut sum = 0.0;
            for k in 0..8 {
                let y = self.lines[k][self.idx[k]];
                self.lp[k] += self.damp * (y - self.lp[k]);
                o[k] = self.lp[k] * self.g[k];
                sum += o[k];
            }
            sum *= 0.25;
            for k in 0..8 {
                let inp = if k & 1 == 0 { il } else { ir };
                self.lines[k][self.idx[k]] = o[k] - sum + inp * 0.5;
                self.idx[k] += 1;
                if self.idx[k] >= self.len[k] {
                    self.idx[k] = 0;
                }
            }
            let wl = (o[0] - o[2] + o[4] - o[6]) * 0.42;
            let wr = (o[1] - o[3] + o[5] - o[7]) * 0.42;
            let m = (wl + wr) * 0.5;
            let s = (wl - wr) * 0.5 * self.width;
            l[i] = l[i] * (1.0 - self.mix) + (m + s) * self.mix;
            r[i] = r[i] * (1.0 - self.mix) + (m - s) * self.mix;
        }
    }
}

// ---------------------------------------------------------------- delay

static DELAY_PARAMS: &[ParamDef] = &[
    p("time", 0.5, 0.01, 8.0, "delay time in beats (0.5 = eighth note, 0.75 = dotted eighth)"),
    p("time_ms", 0.0, 0.0, 4000.0, "delay time in ms; overrides `time` when > 0"),
    p("feedback", 0.35, 0.0, 0.95, "feedback"),
    p("mix", 0.25, 0.0, 1.0, "dry/wet"),
    c("ping_pong", 0, &["off", "on"], "echoes alternate left / right"),
    p("tone", 4000.0, 200.0, 20000.0, "low-pass in the feedback path, Hz"),
];
pub static DELAY_KIND: Kind = Kind {
    name: "delay",
    doc: "Tempo-synced stereo delay.",
    params: DELAY_PARAMS,
    presets: &[
        ("eighth", &[("time", 0.5)]),
        ("dotted", &[("time", 0.75), ("feedback", 0.4), ("ping_pong", 1.0)]),
        ("slap", &[("time_ms", 110.0), ("feedback", 0.1), ("mix", 0.2)]),
    ],
};
pub struct Delay {
    sr: f32,
    bpm: f32,
    bl: Vec<f32>,
    br: Vec<f32>,
    i: usize,
    n: usize,
    fb: f32,
    mix: f32,
    pp: bool,
    k: f32,
    lp: [f32; 2],
}
impl Delay {
    fn new(sr: f32, bpm: f32) -> Self {
        let mut d = Delay { sr, bpm, bl: vec![], br: vec![], i: 0, n: 1, fb: 0.0, mix: 0.0, pp: false, k: 1.0, lp: [0.0; 2] };
        d.set_params(&DELAY_PARAMS.iter().map(|d| d.def).collect::<Vec<_>>());
        d
    }
}
impl Fx for Delay {
    fn set_params(&mut self, v: &[f32]) {
        let secs = if v[1] > 0.0 { v[1] * 0.001 } else { v[0] * 60.0 / self.bpm };
        let n = ((secs.min(8.0) * self.sr) as usize).max(1);
        if n != self.n || self.bl.is_empty() {
            self.n = n;
            if self.bl.len() < n {
                self.bl.resize(n, 0.0);
                self.br.resize(n, 0.0);
            }
            if self.i >= n {
                self.i = 0;
            }
        }
        self.fb = v[2];
        self.mix = v[3];
        self.pp = v[4] >= 0.5;
        self.k = 1.0 - (-TAU * v[5] / self.sr).exp();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        for i in 0..l.len() {
            let (dl, dr) = (self.bl[self.i], self.br[self.i]);
            self.lp[0] += self.k * (dl - self.lp[0]);
            self.lp[1] += self.k * (dr - self.lp[1]);
            if self.pp {
                self.bl[self.i] = (l[i] + r[i]) * 0.5 + self.lp[1] * self.fb;
                self.br[self.i] = self.lp[0] * self.fb;
            } else {
                self.bl[self.i] = l[i] + self.lp[0] * self.fb;
                self.br[self.i] = r[i] + self.lp[1] * self.fb;
            }
            self.i += 1;
            if self.i >= self.n {
                self.i = 0;
            }
            l[i] = l[i] * (1.0 - self.mix) + dl * self.mix;
            r[i] = r[i] * (1.0 - self.mix) + dr * self.mix;
        }
    }
}

// ---------------------------------------------------------------- chorus

static CHORUS_PARAMS: &[ParamDef] = &[
    p("rate", 0.8, 0.02, 10.0, "LFO rate, Hz"),
    p("depth", 3.0, 0.0, 15.0, "modulation depth, ms"),
    p("delay", 12.0, 1.0, 40.0, "base delay, ms"),
    p("mix", 0.5, 0.0, 1.0, "dry/wet"),
];
pub static CHORUS_KIND: Kind = Kind {
    name: "chorus",
    doc: "Stereo chorus (two modulated taps per side).",
    params: CHORUS_PARAMS,
    presets: &[("subtle", &[("depth", 1.5), ("mix", 0.3)]), ("wide", &[("depth", 4.5), ("rate", 0.5), ("mix", 0.5)])],
};
pub struct Chorus {
    sr: f32,
    v: Vec<f32>,
    bl: Vec<f32>,
    br: Vec<f32>,
    i: usize,
    ph: f32,
}
impl Chorus {
    fn new(sr: f32) -> Self {
        let n = (0.07 * sr) as usize + 4;
        Chorus { sr, v: CHORUS_PARAMS.iter().map(|d| d.def).collect(), bl: vec![0.0; n], br: vec![0.0; n], i: 0, ph: 0.0 }
    }
}
#[inline]
fn tap(buf: &[f32], wi: usize, delay: f32) -> f32 {
    let n = buf.len();
    let d = delay.clamp(1.0, n as f32 - 2.0);
    let di = d as usize;
    let fr = d - di as f32;
    let a = buf[(wi + n - di) % n];
    let b = buf[(wi + n - di - 1) % n];
    a + (b - a) * fr
}
impl Fx for Chorus {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let (rate, depth, base, mix) = (self.v[0], self.v[1] * 0.001 * self.sr, self.v[2] * 0.001 * self.sr, self.v[3]);
        let inc = rate / self.sr;
        let n = self.bl.len();
        for i in 0..l.len() {
            self.bl[self.i] = l[i];
            self.br[self.i] = r[i];
            let m = |ph: f32| base + depth * (0.5 + 0.5 * (TAU * ph).sin());
            let wl = (tap(&self.bl, self.i, m(self.ph)) + tap(&self.bl, self.i, m(self.ph + 0.33))) * 0.5;
            let wr = (tap(&self.br, self.i, m(self.ph + 0.5)) + tap(&self.br, self.i, m(self.ph + 0.83))) * 0.5;
            self.i = (self.i + 1) % n;
            self.ph += inc;
            if self.ph >= 1.0 {
                self.ph -= 1.0;
            }
            l[i] = l[i] * (1.0 - mix * 0.5) + wl * mix;
            r[i] = r[i] * (1.0 - mix * 0.5) + wr * mix;
        }
    }
}

// ---------------------------------------------------------------- filter

static FILTER_PARAMS: &[ParamDef] = &[
    c("type", 0, &["lp", "hp", "bp", "notch"], "filter type"),
    p("cutoff", 1000.0, 20.0, 20000.0, "cutoff, Hz (automate it for sweeps)"),
    p("resonance", 0.2, 0.0, 1.0, "resonance"),
];
pub static FILTER_KIND: Kind = Kind { name: "filter", doc: "Resonant state-variable filter.", params: FILTER_PARAMS, presets: &[] };
pub struct Filter {
    sr: f32,
    ty: u32,
    g: f32,
    g_target: f32,
    k: f32,
    l: Svf,
    r: Svf,
}
impl Filter {
    fn new(sr: f32) -> Self {
        let g = Svf::g(1000.0, sr);
        Filter { sr, ty: 0, g, g_target: g, k: 1.6, l: Svf::default(), r: Svf::default() }
    }
}
impl Fx for Filter {
    fn set_params(&mut self, v: &[f32]) {
        self.ty = v[0] as u32;
        self.g_target = Svf::g(v[1], self.sr);
        self.k = 2.0 - 1.9 * v[2];
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let step = (self.g_target - self.g) / l.len().max(1) as f32;
        for i in 0..l.len() {
            self.g += step;
            let (lo, bp, hp) = self.l.tick(l[i], self.g, self.k);
            let (lo2, bp2, hp2) = self.r.tick(r[i], self.g, self.k);
            let (a, b) = match self.ty {
                0 => (lo, lo2),
                1 => (hp, hp2),
                2 => (bp, bp2),
                _ => (lo + hp, lo2 + hp2),
            };
            l[i] = a;
            r[i] = b;
        }
        self.g = self.g_target;
    }
}

// ---------------------------------------------------------------- drive

static DRIVE_PARAMS: &[ParamDef] = &[
    p("drive", 12.0, 0.0, 48.0, "input gain into the clipper, dB"),
    c("type", 0, &["soft", "hard", "fold"], "clipping curve"),
    p("tone", 12000.0, 300.0, 20000.0, "low-pass after clipping, Hz"),
    p("mix", 1.0, 0.0, 1.0, "dry/wet"),
    p("level", 0.0, -36.0, 12.0, "output level, dB"),
];
pub static DRIVE_KIND: Kind = Kind {
    name: "drive",
    doc: "Simple saturation / clipper (use `amp` for guitars).",
    params: DRIVE_PARAMS,
    presets: &[("warm", &[("drive", 6.0), ("tone", 9000.0)]), ("fuzz", &[("drive", 36.0), ("type", 1.0), ("tone", 5000.0), ("level", -12.0)])],
};
pub struct Drive {
    sr: f32,
    v: Vec<f32>,
    lp: [f32; 2],
}
impl Drive {
    fn new(sr: f32) -> Self {
        Drive { sr, v: DRIVE_PARAMS.iter().map(|d| d.def).collect(), lp: [0.0; 2] }
    }
}
impl Fx for Drive {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let g = db_to_lin(self.v[0]);
        let ty = self.v[1] as u32;
        let k = 1.0 - (-TAU * self.v[2] / self.sr).exp();
        let mix = self.v[3];
        // partial loudness compensation so that more drive is not just "louder"
        let level = db_to_lin(self.v[4]) / g.powf(0.35);
        let shape = |x: f32| match ty {
            0 => fast_tanh(x),
            1 => x.clamp(-1.0, 1.0),
            _ => (x * 0.5 * PI).sin(),
        };
        for (buf, st) in [(l, 0usize), (r, 1usize)] {
            for x in buf.iter_mut() {
                let y = shape(*x * g);
                self.lp[st] += k * (y - self.lp[st]);
                *x = *x * (1.0 - mix) + self.lp[st] * level * mix;
            }
        }
    }
}

// ---------------------------------------------------------------- limiter

static LIMITER_PARAMS: &[ParamDef] = &[
    p("ceiling", -0.5, -24.0, 0.0, "output ceiling, dBFS"),
    p("gain", 0.0, -12.0, 36.0, "input gain, dB (push into the limiter for loudness)"),
    p("release", 80.0, 5.0, 2000.0, "release, ms"),
];
pub static LIMITER_KIND: Kind = Kind {
    name: "limiter",
    doc: "Look-ahead brickwall limiter. Put it last on the master.",
    params: LIMITER_PARAMS,
    presets: &[("master", &[("gain", 3.0)]), ("loud", &[("gain", 7.0), ("release", 60.0)])],
};
pub struct Limiter {
    sr: f32,
    dl: Vec<f32>,
    dr: Vec<f32>,
    i: usize,
    held: f32,
    hold: usize,
    g: f32,
    ceil: f32,
    gain: f32,
    att: f32,
    rel: f32,
}
impl Limiter {
    fn new(sr: f32) -> Self {
        let n = (0.004 * sr) as usize + 1;
        let mut lm = Limiter { sr, dl: vec![0.0; n], dr: vec![0.0; n], i: 0, held: 1.0, hold: 0, g: 1.0, ceil: 1.0, gain: 1.0, att: 0.0, rel: 0.0 };
        lm.set_params(&LIMITER_PARAMS.iter().map(|d| d.def).collect::<Vec<_>>());
        lm
    }
}
impl Fx for Limiter {
    fn set_params(&mut self, v: &[f32]) {
        self.ceil = db_to_lin(v[0]);
        self.gain = db_to_lin(v[1]);
        self.att = tau_coef(self.dl.len() as f32 / self.sr / 5.0, self.sr);
        self.rel = tau_coef(v[2] * 0.001, self.sr);
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let n = self.dl.len();
        for i in 0..l.len() {
            let (xl, xr) = (l[i] * self.gain, r[i] * self.gain);
            let peak = xl.abs().max(xr.abs());
            let want = if peak > self.ceil { self.ceil / peak } else { 1.0 };
            if want <= self.held {
                self.held = want;
                self.hold = n;
            } else if self.hold > 0 {
                self.hold -= 1;
            } else {
                self.held = want;
            }
            let coef = if self.held < self.g { self.att } else { self.rel };
            self.g = self.held + (self.g - self.held) * coef;
            let (ol, or) = (self.dl[self.i], self.dr[self.i]);
            self.dl[self.i] = xl;
            self.dr[self.i] = xr;
            self.i = (self.i + 1) % n;
            l[i] = (ol * self.g).clamp(-self.ceil, self.ceil);
            r[i] = (or * self.g).clamp(-self.ceil, self.ceil);
        }
    }
}

// ---------------------------------------------------------------- stereo

static STEREO_PARAMS: &[ParamDef] = &[
    p("gain", 0.0, -60.0, 24.0, "gain, dB"),
    p("width", 1.0, 0.0, 2.0, "stereo width (0 mono, 1 unchanged, 2 extra wide)"),
    p("pan", 0.0, -1.0, 1.0, "balance"),
    p("bass_mono", 0.0, 0.0, 400.0, "make everything below this frequency mono, Hz (0 = off)"),
];
pub static STEREO_KIND: Kind = Kind { name: "stereo", doc: "Utility: gain, width, balance, mono bass.", params: STEREO_PARAMS, presets: &[] };
pub struct Stereo {
    sr: f32,
    v: Vec<f32>,
    lp: f32,
}
impl Stereo {
    fn new(sr: f32) -> Self {
        Stereo { sr, v: STEREO_PARAMS.iter().map(|d| d.def).collect(), lp: 0.0 }
    }
}
impl Fx for Stereo {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let g = db_to_lin(self.v[0]);
        let w = self.v[1];
        let (pl, pr) = pan_gains(self.v[2]);
        let bm = self.v[3];
        let k = 1.0 - (-TAU * bm / self.sr).exp();
        for i in 0..l.len() {
            let m = (l[i] + r[i]) * 0.5;
            let mut s = (l[i] - r[i]) * 0.5 * w;
            if bm > 0.0 {
                self.lp += k * (s - self.lp);
                s -= self.lp;
            }
            l[i] = (m + s) * g * pl;
            r[i] = (m - s) * g * pr;
        }
    }
}

// ---------------------------------------------------------------- duck

static DUCK_PARAMS: &[ParamDef] = &[
    p("rate", 1.0, 0.125, 16.0, "pump period, beats"),
    p("depth", 0.6, 0.0, 1.0, "how far the volume drops at the start of each period"),
    p("shape", 0.5, 0.05, 1.0, "recovery: low = fast, high = slow"),
    p("offset", 0.0, 0.0, 16.0, "phase offset, beats"),
];
pub static DUCK_KIND: Kind = Kind {
    name: "duck",
    doc: "Tempo-synced volume pump (sidechain-style ducking without a sidechain).",
    params: DUCK_PARAMS,
    presets: &[],
};
pub struct Duck {
    sr: f32,
    bpm: f32,
    v: Vec<f32>,
    g: f32,
}
impl Duck {
    fn new(sr: f32, bpm: f32) -> Self {
        Duck { sr, bpm, v: DUCK_PARAMS.iter().map(|d| d.def).collect(), g: 1.0 }
    }
}
impl Fx for Duck {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], pos: u64) {
        let spb = self.sr as f64 * 60.0 / self.bpm as f64;
        let (rate, depth, shape, offset) = (self.v[0] as f64, self.v[1], self.v[2], self.v[3] as f64);
        let pw = 1.0 / (shape * 2.0);
        let smooth = tau_coef(0.002, self.sr);
        for i in 0..l.len() {
            let beats = (pos + i as u64) as f64 / spb - offset;
            let ph = (beats / rate).rem_euclid(1.0) as f32;
            let target = 1.0 - depth * (1.0 - ph).powf(pw.max(0.5) * 4.0);
            self.g = target + (self.g - target) * smooth;
            l[i] *= self.g;
            r[i] *= self.g;
        }
    }
}
