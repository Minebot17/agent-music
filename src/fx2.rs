//! More effects: modulation, lo-fi, pitch / time, dynamics. Same contract as `fx.rs`:
//! stereo in place, `mix` is a dry/wet crossfade.

use crate::dsp::*;
use crate::fx::Fx;
use crate::params::{c, p, Kind, ParamDef};

pub static KINDS: &[&Kind] = &[
    &PHASER_KIND, &FLANGER_KIND, &TREMOLO_KIND, &AUTOPAN_KIND, &WAH_KIND, &BITCRUSH_KIND, &TAPE_KIND, &VINYL_KIND,
    &PITCH_KIND, &SHIMMER_KIND, &REVERSE_KIND, &STUTTER_KIND, &MULTIBAND_KIND, &TRANSIENT_KIND, &GATE_KIND,
    &EXCITER_KIND, &SIDECHAIN_KIND,
];

pub fn make(kind: &str, sr: f32, bpm: f32) -> Option<Box<dyn Fx>> {
    Some(match kind {
        "phaser" => Box::new(Phaser::new(sr)),
        "flanger" => Box::new(Flanger::new(sr)),
        "tremolo" => Box::new(Tremolo::new(sr)),
        "autopan" => Box::new(AutoPan::new(sr)),
        "wah" => Box::new(Wah::new(sr)),
        "bitcrush" => Box::new(Bitcrush::new(sr)),
        "tape" => Box::new(Tape::new(sr)),
        "vinyl" => Box::new(Vinyl::new(sr)),
        "pitch" => Box::new(PitchShift::new(sr)),
        "shimmer" => Box::new(Shimmer::new(sr, bpm)),
        "reverse" => Box::new(Reverse::new(sr, bpm)),
        "stutter" => Box::new(Stutter::new(sr, bpm)),
        "multiband" => Box::new(Multiband::new(sr)),
        "transient" => Box::new(Transient::new(sr)),
        "gate" => Box::new(Gate::new(sr)),
        "exciter" => Box::new(Exciter::new(sr)),
        "sidechain" => Box::new(Sidechain::new(sr)),
        _ => return None,
    })
}

fn defaults(d: &[ParamDef]) -> Vec<f32> {
    d.iter().map(|x| x.def).collect()
}

/// Fractional read from a ring buffer `delay` samples behind the write index.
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

// ---------------------------------------------------------------- phaser

static PHASER_PARAMS: &[ParamDef] = &[
    p("rate", 0.4, 0.02, 10.0, "sweep rate, Hz"),
    p("depth", 0.7, 0.0, 1.0, "sweep depth"),
    p("feedback", 0.5, 0.0, 0.95, "feedback (resonance of the notches)"),
    p("stages", 6.0, 2.0, 12.0, "number of all-pass stages"),
    p("center", 800.0, 100.0, 5000.0, "centre frequency, Hz"),
    p("mix", 0.5, 0.0, 1.0, "dry/wet"),
    p("spread", 0.25, 0.0, 0.5, "phase offset between left and right"),
];
pub static PHASER_KIND: Kind = Kind { name: "phaser", doc: "Phaser: swept all-pass notches.", params: PHASER_PARAMS, presets: &[("slow", &[("rate", 0.15), ("depth", 0.9)]), ("jet", &[("rate", 0.3), ("feedback", 0.85), ("stages", 8.0)])] };
pub struct Phaser {
    sr: f32,
    v: Vec<f32>,
    ph: f32,
    st: [[f32; 12]; 2],
    fb: [f32; 2],
}
impl Phaser {
    fn new(sr: f32) -> Self {
        Phaser { sr, v: defaults(PHASER_PARAMS), ph: 0.0, st: [[0.0; 12]; 2], fb: [0.0; 2] }
    }
}
impl Fx for Phaser {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let (rate, depth, fb, stages, center, mix, spread) = (self.v[0], self.v[1], self.v[2], self.v[3] as usize, self.v[4], self.v[5], self.v[6]);
        let inc = rate / self.sr;
        for i in 0..l.len() {
            for (ch, x) in [(0usize, &mut l[i]), (1usize, &mut r[i])] {
                let lfo = (TAU * (self.ph + ch as f32 * spread)).sin();
                let f = (center * 2f32.powf(depth * 2.0 * lfo)).clamp(40.0, self.sr * 0.4);
                let t = (PI * f / self.sr).tan();
                let a = (t - 1.0) / (t + 1.0);
                let mut y = *x + self.fb[ch] * fb;
                for s in self.st[ch][..stages.min(12)].iter_mut() {
                    let out = a * y + *s;
                    *s = y - a * out;
                    y = out;
                }
                self.fb[ch] = y;
                *x = *x * (1.0 - mix) + y * mix;
            }
            self.ph += inc;
            if self.ph >= 1.0 {
                self.ph -= 1.0;
            }
        }
    }
}

// ---------------------------------------------------------------- flanger

static FLANGER_PARAMS: &[ParamDef] = &[
    p("rate", 0.25, 0.02, 10.0, "sweep rate, Hz"),
    p("depth", 2.0, 0.0, 8.0, "sweep depth, ms"),
    p("delay", 1.5, 0.2, 10.0, "base delay, ms"),
    p("feedback", 0.5, -0.95, 0.95, "feedback (negative = hollow)"),
    p("mix", 0.5, 0.0, 1.0, "dry/wet"),
    p("spread", 0.25, 0.0, 0.5, "phase offset between left and right"),
];
pub static FLANGER_KIND: Kind = Kind { name: "flanger", doc: "Flanger: short swept delay with feedback.", params: FLANGER_PARAMS, presets: &[("jet", &[("feedback", 0.8), ("depth", 3.0), ("rate", 0.12)])] };
pub struct Flanger {
    sr: f32,
    v: Vec<f32>,
    buf: [Vec<f32>; 2],
    wi: usize,
    ph: f32,
}
impl Flanger {
    fn new(sr: f32) -> Self {
        let n = (0.03 * sr) as usize + 8;
        Flanger { sr, v: defaults(FLANGER_PARAMS), buf: [vec![0.0; n], vec![0.0; n]], wi: 0, ph: 0.0 }
    }
}
impl Fx for Flanger {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let ms = self.sr * 0.001;
        let (rate, depth, base, fb, mix, spread) = (self.v[0], self.v[1] * ms, self.v[2] * ms, self.v[3], self.v[4], self.v[5]);
        let inc = rate / self.sr;
        let n = self.buf[0].len();
        for i in 0..l.len() {
            for (ch, x) in [(0usize, &mut l[i]), (1usize, &mut r[i])] {
                let lfo = 0.5 + 0.5 * (TAU * (self.ph + ch as f32 * spread)).sin();
                let d = tap(&self.buf[ch], self.wi, base + depth * lfo);
                self.buf[ch][self.wi] = *x + d * fb;
                *x = *x * (1.0 - mix * 0.5) + d * mix;
            }
            self.wi = (self.wi + 1) % n;
            self.ph += inc;
            if self.ph >= 1.0 {
                self.ph -= 1.0;
            }
        }
    }
}

// ---------------------------------------------------------------- tremolo / autopan

static TREMOLO_PARAMS: &[ParamDef] = &[
    p("rate", 5.0, 0.05, 30.0, "rate, Hz"),
    p("depth", 0.6, 0.0, 1.0, "depth"),
    c("shape", 0, &["sine", "triangle", "square"], "LFO shape"),
];
pub static TREMOLO_KIND: Kind = Kind { name: "tremolo", doc: "Tremolo: periodic volume modulation.", params: TREMOLO_PARAMS, presets: &[("helicopter", &[("shape", 2.0), ("rate", 8.0), ("depth", 1.0)])] };
pub struct Tremolo {
    sr: f32,
    v: Vec<f32>,
    ph: f32,
    g: f32,
}
impl Tremolo {
    fn new(sr: f32) -> Self {
        Tremolo { sr, v: defaults(TREMOLO_PARAMS), ph: 0.0, g: 1.0 }
    }
}
fn lfo_shape(shape: u32, ph: f32) -> f32 {
    match shape {
        0 => 0.5 + 0.5 * (TAU * ph).cos(),
        1 => 1.0 - (2.0 * ph - 1.0).abs(),
        _ => {
            if ph < 0.5 {
                1.0
            } else {
                0.0
            }
        }
    }
}
impl Fx for Tremolo {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let (rate, depth, shape) = (self.v[0], self.v[1], self.v[2] as u32);
        let inc = rate / self.sr;
        let smooth = tau_coef(0.002, self.sr);
        for i in 0..l.len() {
            let target = 1.0 - depth * (1.0 - lfo_shape(shape, self.ph));
            self.g = target + (self.g - target) * smooth;
            l[i] *= self.g;
            r[i] *= self.g;
            self.ph += inc;
            if self.ph >= 1.0 {
                self.ph -= 1.0;
            }
        }
    }
}

static AUTOPAN_PARAMS: &[ParamDef] = &[p("rate", 0.5, 0.02, 20.0, "rate, Hz"), p("depth", 0.8, 0.0, 1.0, "how far the sound travels left and right")];
pub static AUTOPAN_KIND: Kind = Kind { name: "autopan", doc: "Auto-pan: the sound moves between left and right.", params: AUTOPAN_PARAMS, presets: &[] };
pub struct AutoPan {
    sr: f32,
    v: Vec<f32>,
    ph: f32,
}
impl AutoPan {
    fn new(sr: f32) -> Self {
        AutoPan { sr, v: defaults(AUTOPAN_PARAMS), ph: 0.0 }
    }
}
impl Fx for AutoPan {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let inc = self.v[0] / self.sr;
        for i in 0..l.len() {
            let (gl, gr) = pan_gains((TAU * self.ph).sin() * self.v[1]);
            let m = (l[i] + r[i]) * 0.5;
            let s = (l[i] - r[i]) * 0.5;
            l[i] = (m + s) * gl;
            r[i] = (m - s) * gr;
            self.ph += inc;
            if self.ph >= 1.0 {
                self.ph -= 1.0;
            }
        }
    }
}

// ---------------------------------------------------------------- wah / auto-filter

static WAH_PARAMS: &[ParamDef] = &[
    c("mode", 0, &["envelope", "lfo"], "driven by the playing dynamics or by an LFO"),
    p("low", 350.0, 80.0, 2000.0, "lowest frequency, Hz"),
    p("high", 2400.0, 500.0, 8000.0, "highest frequency, Hz"),
    p("resonance", 0.75, 0.0, 0.98, "resonance"),
    p("sensitivity", 0.6, 0.0, 1.0, "envelope mode: how easily playing opens the filter"),
    p("rate", 2.0, 0.05, 15.0, "lfo mode: rate, Hz"),
    p("mix", 1.0, 0.0, 1.0, "dry/wet"),
];
pub static WAH_KIND: Kind = Kind { name: "wah", doc: "Wah / auto-filter: a resonant band-pass that follows the dynamics or an LFO.", params: WAH_PARAMS, presets: &[("auto", &[("mode", 1.0), ("rate", 1.5)]), ("funk", &[("sensitivity", 0.85), ("resonance", 0.85)])] };
pub struct Wah {
    sr: f32,
    v: Vec<f32>,
    env: f32,
    ph: f32,
    f: [Svf; 2],
    pos: f32,
}
impl Wah {
    fn new(sr: f32) -> Self {
        Wah { sr, v: defaults(WAH_PARAMS), env: 0.0, ph: 0.0, f: [Svf::default(); 2], pos: 0.0 }
    }
}
impl Fx for Wah {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let (mode, lo, hi, res, sens, rate, mix) = (self.v[0] as u32, self.v[1], self.v[2], self.v[3], self.v[4], self.v[5], self.v[6]);
        let k = 2.0 - 1.95 * res;
        let (att, rel) = (tau_coef(0.008, self.sr), tau_coef(0.12, self.sr));
        let inc = rate / self.sr;
        let smooth = tau_coef(0.004, self.sr);
        for i in 0..l.len() {
            let target = if mode == 0 {
                let x = l[i].abs().max(r[i].abs());
                let coef = if x > self.env { att } else { rel };
                self.env = x + (self.env - x) * coef;
                (self.env * (2.0 + 28.0 * sens)).min(1.0)
            } else {
                self.ph += inc;
                if self.ph >= 1.0 {
                    self.ph -= 1.0;
                }
                0.5 - 0.5 * (TAU * self.ph).cos()
            };
            self.pos = target + (self.pos - target) * smooth;
            let g = Svf::g(lo * (hi / lo).powf(self.pos), self.sr);
            let (lo1, bp1, _) = self.f[0].tick(l[i], g, k);
            let (lo2, bp2, _) = self.f[1].tick(r[i], g, k);
            l[i] = l[i] * (1.0 - mix) + (bp1 * 1.4 + lo1 * 0.3) * mix;
            r[i] = r[i] * (1.0 - mix) + (bp2 * 1.4 + lo2 * 0.3) * mix;
        }
    }
}

// ---------------------------------------------------------------- bitcrush

static BITCRUSH_PARAMS: &[ParamDef] = &[
    p("bits", 8.0, 1.0, 16.0, "bit depth"),
    p("rate", 11025.0, 200.0, 48000.0, "sample rate the signal is reduced to, Hz"),
    p("mix", 1.0, 0.0, 1.0, "dry/wet"),
];
pub static BITCRUSH_KIND: Kind = Kind { name: "bitcrush", doc: "Bit crusher: fewer bits and a lower sample rate (chiptune, lo-fi grit).", params: BITCRUSH_PARAMS, presets: &[("chip", &[("bits", 5.0), ("rate", 8000.0)]), ("grit", &[("bits", 10.0), ("rate", 16000.0), ("mix", 0.5)])] };
pub struct Bitcrush {
    sr: f32,
    v: Vec<f32>,
    hold: [f32; 2],
    acc: f32,
}
impl Bitcrush {
    fn new(sr: f32) -> Self {
        Bitcrush { sr, v: defaults(BITCRUSH_PARAMS), hold: [0.0; 2], acc: 1.0 }
    }
}
impl Fx for Bitcrush {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let steps = 2f32.powf(self.v[0] - 1.0);
        let inc = (self.v[1] / self.sr).min(1.0);
        let mix = self.v[2];
        for i in 0..l.len() {
            self.acc += inc;
            if self.acc >= 1.0 {
                self.acc -= 1.0;
                self.hold = [(l[i] * steps).round() / steps, (r[i] * steps).round() / steps];
            }
            l[i] = l[i] * (1.0 - mix) + self.hold[0] * mix;
            r[i] = r[i] * (1.0 - mix) + self.hold[1] * mix;
        }
    }
}

// ---------------------------------------------------------------- tape

static TAPE_PARAMS: &[ParamDef] = &[
    p("drive", 0.4, 0.0, 1.0, "saturation"),
    p("wow", 0.3, 0.0, 1.0, "slow pitch drift"),
    p("flutter", 0.2, 0.0, 1.0, "fast pitch wobble"),
    p("tone", 9000.0, 1500.0, 20000.0, "high-frequency roll-off, Hz"),
    p("hiss", -72.0, -100.0, -30.0, "tape hiss level, dB"),
    p("mix", 1.0, 0.0, 1.0, "dry/wet"),
];
pub static TAPE_KIND: Kind = Kind { name: "tape", doc: "Tape machine: saturation, wow and flutter, dull top end, hiss.", params: TAPE_PARAMS, presets: &[("warm", &[("drive", 0.3), ("wow", 0.1), ("flutter", 0.05), ("tone", 12000.0), ("hiss", -85.0)]), ("worn", &[("drive", 0.6), ("wow", 0.7), ("flutter", 0.5), ("tone", 5000.0), ("hiss", -55.0)])] };
pub struct Tape {
    sr: f32,
    v: Vec<f32>,
    buf: [Vec<f32>; 2],
    wi: usize,
    ph: [f32; 2],
    lp: [f32; 2],
    rng: Rng,
}
impl Tape {
    fn new(sr: f32) -> Self {
        let n = (0.05 * sr) as usize + 8;
        Tape { sr, v: defaults(TAPE_PARAMS), buf: [vec![0.0; n], vec![0.0; n]], wi: 0, ph: [0.0, 0.3], lp: [0.0; 2], rng: Rng::new(77) }
    }
}
impl Fx for Tape {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let ms = self.sr * 0.001;
        let (drive, wow, flutter, tone, hiss, mix) = (self.v[0], self.v[1], self.v[2], self.v[3], db_to_lin(self.v[4]), self.v[5]);
        let g = 1.0 + drive * 5.0;
        let norm = 1.0 / fast_tanh(g).max(0.3) * (1.0 - 0.3 * drive);
        let k = 1.0 - (-TAU * tone / self.sr).exp();
        let n = self.buf[0].len();
        for i in 0..l.len() {
            self.ph[0] += 0.55 / self.sr;
            self.ph[1] += 7.3 / self.sr;
            for p in self.ph.iter_mut() {
                if *p >= 1.0 {
                    *p -= 1.0;
                }
            }
            let d = 8.0 * ms + wow * 2.5 * ms * (0.5 + 0.5 * (TAU * self.ph[0]).sin()) + flutter * 0.25 * ms * (0.5 + 0.5 * (TAU * self.ph[1]).sin());
            for (ch, x) in [(0usize, &mut l[i]), (1usize, &mut r[i])] {
                self.buf[ch][self.wi] = *x;
                let y = fast_tanh(tap(&self.buf[ch], self.wi, d) * g) * norm + self.rng.bi() * hiss;
                self.lp[ch] += k * (y - self.lp[ch]);
                *x = *x * (1.0 - mix) + self.lp[ch] * mix;
            }
            self.wi = (self.wi + 1) % n;
        }
    }
}

// ---------------------------------------------------------------- vinyl

static VINYL_PARAMS: &[ParamDef] = &[
    p("crackle", 0.4, 0.0, 1.0, "clicks and pops"),
    p("dust", -62.0, -100.0, -30.0, "surface noise level, dB"),
    p("wear", 0.4, 0.0, 1.0, "narrows the frequency range like an old record"),
    p("mix", 1.0, 0.0, 1.0, "dry/wet"),
];
pub static VINYL_KIND: Kind = Kind { name: "vinyl", doc: "Vinyl record: crackle, surface noise, narrowed band.", params: VINYL_PARAMS, presets: &[("old", &[("crackle", 0.8), ("dust", -50.0), ("wear", 0.8)])] };
pub struct Vinyl {
    sr: f32,
    v: Vec<f32>,
    rng: Rng,
    pop: f32,
    hp: [Biquad; 2],
    lp: [Biquad; 2],
    nlp: f32,
}
impl Vinyl {
    fn new(sr: f32) -> Self {
        let mut x = Vinyl { sr, v: defaults(VINYL_PARAMS), rng: Rng::new(1881), pop: 0.0, hp: [Biquad::default(); 2], lp: [Biquad::default(); 2], nlp: 0.0 };
        x.set_params(&defaults(VINYL_PARAMS));
        x
    }
}
impl Fx for Vinyl {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
        for ch in 0..2 {
            self.hp[ch].set(Bq::Hp, self.sr, 30.0 + 250.0 * v[2], 0.7, 0.0);
            self.lp[ch].set(Bq::Lp, self.sr, 16000.0 - 11000.0 * v[2], 0.7, 0.0);
        }
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let (crackle, dust, mix) = (self.v[0], db_to_lin(self.v[1]), self.v[3]);
        let prob = crackle * crackle * 30.0 / self.sr;
        for i in 0..l.len() {
            if self.rng.uni() < prob {
                self.pop = self.rng.bi() * (0.05 + 0.25 * self.rng.uni());
            }
            let noise = self.rng.bi();
            self.nlp += 0.25 * (noise - self.nlp);
            let n = self.pop + (noise - self.nlp) * dust;
            self.pop *= 0.6;
            let a = self.lp[0].tick(self.hp[0].tick(l[i])) + n;
            let b = self.lp[1].tick(self.hp[1].tick(r[i])) + n;
            l[i] = l[i] * (1.0 - mix) + a * mix;
            r[i] = r[i] * (1.0 - mix) + b * mix;
        }
    }
}

// ---------------------------------------------------------------- pitch shifter

static PITCH_PARAMS: &[ParamDef] = &[
    p("semitones", 12.0, -24.0, 24.0, "shift, semitones"),
    p("cents", 0.0, -100.0, 100.0, "fine shift, cents"),
    p("window", 60.0, 15.0, 150.0, "grain size, ms (longer = smoother, more echo)"),
    p("mix", 0.5, 0.0, 1.0, "dry/wet (1 = shifted only, 0.5 = harmony)"),
];
pub static PITCH_KIND: Kind = Kind { name: "pitch", doc: "Pitch shifter / harmonizer / octaver.", params: PITCH_PARAMS, presets: &[("octave_up", &[("semitones", 12.0)]), ("octave_down", &[("semitones", -12.0)]), ("fifth", &[("semitones", 7.0)]), ("detune", &[("semitones", 0.0), ("cents", 12.0)])] };
struct Shifter {
    buf: Vec<f32>,
    wi: usize,
    ph: f32,
}
impl Shifter {
    fn new(sr: f32) -> Self {
        Shifter { buf: vec![0.0; (0.4 * sr) as usize + 8], wi: 0, ph: 0.0 }
    }
    /// two crossfading taps whose delay ramps, which shifts the pitch by `ratio`
    #[inline]
    fn tick(&mut self, x: f32, ratio: f32, win: f32) -> f32 {
        let n = self.buf.len();
        self.buf[self.wi] = x;
        self.ph += (1.0 - ratio) / win;
        self.ph -= self.ph.floor();
        let ph2 = (self.ph + 0.5).fract();
        let a = tap(&self.buf, self.wi, 2.0 + self.ph * win);
        let b = tap(&self.buf, self.wi, 2.0 + ph2 * win);
        let (ga, gb) = (1.0 - (2.0 * self.ph - 1.0).abs(), 1.0 - (2.0 * ph2 - 1.0).abs());
        self.wi = (self.wi + 1) % n;
        a * ga + b * gb
    }
}
pub struct PitchShift {
    sr: f32,
    v: Vec<f32>,
    s: [Shifter; 2],
}
impl PitchShift {
    fn new(sr: f32) -> Self {
        PitchShift { sr, v: defaults(PITCH_PARAMS), s: [Shifter::new(sr), Shifter::new(sr)] }
    }
}
impl Fx for PitchShift {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let ratio = 2f32.powf((self.v[0] + self.v[1] / 100.0) / 12.0);
        let win = self.v[2] * 0.001 * self.sr;
        let mix = self.v[3];
        for i in 0..l.len() {
            l[i] = l[i] * (1.0 - mix) + self.s[0].tick(l[i], ratio, win) * mix;
            r[i] = r[i] * (1.0 - mix) + self.s[1].tick(r[i], ratio, win) * mix;
        }
    }
}

// ---------------------------------------------------------------- shimmer

static SHIMMER_PARAMS: &[ParamDef] = &[
    p("decay", 4.0, 0.5, 20.0, "reverb decay, s"),
    p("shift", 12.0, -12.0, 24.0, "pitch shift inside the feedback loop, semitones"),
    p("feedback", 0.45, 0.0, 0.9, "how much of the tail is shifted and fed back"),
    p("mix", 0.35, 0.0, 1.0, "dry/wet"),
];
pub static SHIMMER_KIND: Kind = Kind { name: "shimmer", doc: "Shimmer reverb: the tail climbs in octaves (ambient, post-rock).", params: SHIMMER_PARAMS, presets: &[] };
pub struct Shimmer {
    sr: f32,
    v: Vec<f32>,
    rev: Box<dyn Fx>,
    s: [Shifter; 2],
    fb: [Vec<f32>; 2],
    wet: [Vec<f32>; 2],
}
impl Shimmer {
    fn new(sr: f32, bpm: f32) -> Self {
        let mut x = Shimmer { sr, v: defaults(SHIMMER_PARAMS), rev: crate::fx::make("reverb", sr, bpm, None).unwrap(), s: [Shifter::new(sr), Shifter::new(sr)], fb: [vec![], vec![]], wet: [vec![], vec![]] };
        x.set_params(&defaults(SHIMMER_PARAMS));
        x
    }
}
impl Fx for Shimmer {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
        // size, decay, damping, predelay, lowcut, mix, width
        self.rev.set_params(&[0.85, v[0], 0.35, 15.0, 250.0, 1.0, 1.0]);
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], pos: u64) {
        let n = l.len();
        let ratio = 2f32.powf(self.v[1] / 12.0);
        let win = 0.07 * self.sr;
        let (fb, mix) = (self.v[2], self.v[3]);
        for ch in 0..2 {
            self.fb[ch].resize(n, 0.0);
            self.wet[ch].resize(n, 0.0);
        }
        // the shifted tail of the previous block feeds this one (a few ms of loop delay)
        for i in 0..n {
            self.wet[0][i] = l[i] + self.fb[0][i] * fb;
            self.wet[1][i] = r[i] + self.fb[1][i] * fb;
        }
        let (a, b) = self.wet.split_at_mut(1);
        self.rev.process(&mut a[0][..n], &mut b[0][..n], pos);
        for i in 0..n {
            self.fb[0][i] = self.s[0].tick(self.wet[0][i], ratio, win);
            self.fb[1][i] = self.s[1].tick(self.wet[1][i], ratio, win);
            l[i] = l[i] * (1.0 - mix) + self.wet[0][i] * mix;
            r[i] = r[i] * (1.0 - mix) + self.wet[1][i] * mix;
        }
    }
}

// ---------------------------------------------------------------- reverse

static REVERSE_PARAMS: &[ParamDef] = &[
    p("time", 1.0, 0.125, 8.0, "length of each reversed slice, beats of the project tempo"),
    p("mix", 1.0, 0.0, 1.0, "dry/wet"),
];
pub static REVERSE_KIND: Kind = Kind { name: "reverse", doc: "Reverse delay: every slice is played backwards one slice later.", params: REVERSE_PARAMS, presets: &[] };
pub struct Reverse {
    sr: f32,
    bpm: f32,
    v: Vec<f32>,
    rec: [Vec<f32>; 2],
    play: [Vec<f32>; 2],
    i: usize,
    n: usize,
}
impl Reverse {
    fn new(sr: f32, bpm: f32) -> Self {
        let mut x = Reverse { sr, bpm, v: defaults(REVERSE_PARAMS), rec: [vec![], vec![]], play: [vec![], vec![]], i: 0, n: 1 };
        x.set_params(&defaults(REVERSE_PARAMS));
        x
    }
}
impl Fx for Reverse {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
        let n = ((v[0] * 60.0 / self.bpm * self.sr) as usize).max(64);
        if n != self.n {
            self.n = n;
            for ch in 0..2 {
                self.rec[ch] = vec![0.0; n];
                self.play[ch] = vec![0.0; n];
            }
            self.i = 0;
        }
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let mix = self.v[1];
        let fade = (0.005 * self.sr) as usize;
        for k in 0..l.len() {
            let j = self.n - 1 - self.i;
            let edge = self.i.min(j).min(fade) as f32 / fade.max(1) as f32;
            let (a, b) = (self.play[0][j] * edge, self.play[1][j] * edge);
            self.rec[0][self.i] = l[k];
            self.rec[1][self.i] = r[k];
            l[k] = l[k] * (1.0 - mix) + a * mix;
            r[k] = r[k] * (1.0 - mix) + b * mix;
            self.i += 1;
            if self.i >= self.n {
                self.i = 0;
                std::mem::swap(&mut self.rec, &mut self.play);
            }
        }
    }
}

// ---------------------------------------------------------------- stutter

static STUTTER_PARAMS: &[ParamDef] = &[
    c("active", 0, &["off", "on"], "while on, the slice captured at the switch-on moment repeats (automate it: 0 -> 1 -> 0)"),
    p("slice", 0.25, 0.03125, 2.0, "slice length, beats of the project tempo"),
    p("decay", 0.0, 0.0, 0.5, "volume lost on every repeat"),
    p("pitch", 0.0, -12.0, 12.0, "pitch change on every repeat, semitones (tape-stop / riser effects)"),
];
pub static STUTTER_KIND: Kind = Kind { name: "stutter", doc: "Stutter / beat repeat: freezes a short slice and repeats it while `active` is on.", params: STUTTER_PARAMS, presets: &[] };
pub struct Stutter {
    sr: f32,
    bpm: f32,
    v: Vec<f32>,
    buf: [Vec<f32>; 2],
    n: usize,
    rec: usize,
    pos: f64,
    rate: f64,
    gain: f32,
    on: bool,
}
impl Stutter {
    fn new(sr: f32, bpm: f32) -> Self {
        Stutter { sr, bpm, v: defaults(STUTTER_PARAMS), buf: [vec![], vec![]], n: 1, rec: 0, pos: 0.0, rate: 1.0, gain: 1.0, on: false }
    }
}
impl Fx for Stutter {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let active = self.v[0] >= 0.5;
        if active && !self.on {
            self.n = ((self.v[1] * 60.0 / self.bpm * self.sr) as usize).max(32);
            for ch in 0..2 {
                self.buf[ch] = vec![0.0; self.n];
            }
            self.rec = 0;
            self.pos = 0.0;
            self.rate = 1.0;
            self.gain = 1.0;
        }
        self.on = active;
        if !active {
            return;
        }
        let fade = (0.003 * self.sr) as usize;
        for k in 0..l.len() {
            if self.rec < self.n {
                // first pass: record while the original plays
                self.buf[0][self.rec] = l[k];
                self.buf[1][self.rec] = r[k];
                self.rec += 1;
                continue;
            }
            let i = (self.pos as usize).min(self.n - 1);
            let edge = (i.min(self.n - 1 - i).min(fade) as f32 / fade.max(1) as f32).min(1.0);
            l[k] = self.buf[0][i] * self.gain * edge;
            r[k] = self.buf[1][i] * self.gain * edge;
            self.pos += self.rate;
            if self.pos >= self.n as f64 {
                self.pos = 0.0;
                self.gain *= 1.0 - self.v[2];
                self.rate *= 2f64.powf(self.v[3] as f64 / 12.0);
            }
        }
    }
}

// ---------------------------------------------------------------- multiband compressor

static MULTIBAND_PARAMS: &[ParamDef] = &[
    p("low_split", 200.0, 60.0, 1000.0, "low / mid crossover, Hz"),
    p("high_split", 3000.0, 1000.0, 12000.0, "mid / high crossover, Hz"),
    p("low_threshold", -20.0, -60.0, 0.0, "low band threshold, dB"),
    p("mid_threshold", -20.0, -60.0, 0.0, "mid band threshold, dB"),
    p("high_threshold", -24.0, -60.0, 0.0, "high band threshold, dB"),
    p("ratio", 3.0, 1.0, 20.0, "ratio of all bands"),
    p("attack", 15.0, 0.1, 200.0, "attack, ms"),
    p("release", 150.0, 10.0, 2000.0, "release, ms"),
    p("low_gain", 0.0, -12.0, 12.0, "low band make-up, dB"),
    p("mid_gain", 0.0, -12.0, 12.0, "mid band make-up, dB"),
    p("high_gain", 0.0, -12.0, 12.0, "high band make-up, dB"),
];
pub static MULTIBAND_KIND: Kind = Kind { name: "multiband", doc: "Three-band compressor (mastering, taming a boomy low end or harsh top).", params: MULTIBAND_PARAMS, presets: &[("master", &[("low_threshold", -18.0), ("mid_threshold", -18.0), ("high_threshold", -22.0), ("ratio", 2.5), ("low_gain", 1.0), ("mid_gain", 1.0), ("high_gain", 1.5)]), ("tight_low", &[("low_threshold", -26.0), ("mid_threshold", -6.0), ("high_threshold", -6.0), ("ratio", 4.0)])] };
#[derive(Clone, Copy, Default)]
struct Lr4 {
    a: Biquad,
    b: Biquad,
}
impl Lr4 {
    fn set(&mut self, kind: Bq, sr: f32, f: f32) {
        self.a.set(kind, sr, f, 0.7071, 0.0);
        self.b.set(kind, sr, f, 0.7071, 0.0);
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        self.b.tick(self.a.tick(x))
    }
}
#[derive(Clone, Copy, Default)]
struct BandSplit {
    lo1: Lr4,
    hi1: Lr4,
    lo2: Lr4,
    hi2: Lr4,
    ap_lo: Lr4,
    ap_hi: Lr4,
}
pub struct Multiband {
    sr: f32,
    v: Vec<f32>,
    s: [BandSplit; 2],
    gr: [f32; 3],
    att: f32,
    rel: f32,
}
impl Multiband {
    fn new(sr: f32) -> Self {
        let mut x = Multiband { sr, v: vec![], s: [BandSplit::default(); 2], gr: [0.0; 3], att: 0.0, rel: 0.0 };
        x.set_params(&defaults(MULTIBAND_PARAMS));
        x
    }
}
impl Fx for Multiband {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
        for s in self.s.iter_mut() {
            s.lo1.set(Bq::Lp, self.sr, v[0]);
            s.hi1.set(Bq::Hp, self.sr, v[0]);
            s.lo2.set(Bq::Lp, self.sr, v[1]);
            s.hi2.set(Bq::Hp, self.sr, v[1]);
            // the low band passes the second crossover as an all-pass so the bands sum flat
            s.ap_lo.set(Bq::Lp, self.sr, v[1]);
            s.ap_hi.set(Bq::Hp, self.sr, v[1]);
        }
        self.att = tau_coef(v[6] * 0.001, self.sr);
        self.rel = tau_coef(v[7] * 0.001, self.sr);
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let thr = [self.v[2], self.v[3], self.v[4]];
        let slope = 1.0 / self.v[5] - 1.0;
        let makeup = [self.v[8], self.v[9], self.v[10]];
        for i in 0..l.len() {
            let mut bands = [[0.0f32; 3]; 2];
            for (ch, x) in [(0usize, l[i]), (1usize, r[i])] {
                let s = &mut self.s[ch];
                let low = s.lo1.tick(x);
                let rest = s.hi1.tick(x);
                bands[ch] = [s.ap_lo.tick(low) + s.ap_hi.tick(low), s.lo2.tick(rest), s.hi2.tick(rest)];
            }
            let (mut ol, mut or) = (0.0, 0.0);
            for b in 0..3 {
                let level = lin_to_db(bands[0][b].abs().max(bands[1][b].abs()));
                let target = if level > thr[b] { slope * (level - thr[b]) } else { 0.0 };
                let coef = if target < self.gr[b] { self.att } else { self.rel };
                self.gr[b] = target + (self.gr[b] - target) * coef;
                let g = db_to_lin(self.gr[b] + makeup[b]);
                ol += bands[0][b] * g;
                or += bands[1][b] * g;
            }
            l[i] = ol;
            r[i] = or;
        }
    }
}

// ---------------------------------------------------------------- transient shaper

static TRANSIENT_PARAMS: &[ParamDef] = &[
    p("attack", 0.5, -1.0, 1.0, "more (+) or less (-) punch on the hits"),
    p("sustain", 0.0, -1.0, 1.0, "more (+) or less (-) ring between the hits"),
];
pub static TRANSIENT_KIND: Kind = Kind { name: "transient", doc: "Transient shaper: punch and ring of drums and plucked sounds, independent of level.", params: TRANSIENT_PARAMS, presets: &[("punch", &[("attack", 0.7), ("sustain", -0.3)]), ("soft", &[("attack", -0.6), ("sustain", 0.2)])] };
pub struct Transient {
    sr: f32,
    v: Vec<f32>,
    fast: f32,
    slow: f32,
    g: f32,
}
impl Transient {
    fn new(sr: f32) -> Self {
        Transient { sr, v: defaults(TRANSIENT_PARAMS), fast: 0.0, slow: 0.0, g: 1.0 }
    }
}
impl Fx for Transient {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let (fa, fr) = (tau_coef(0.001, self.sr), tau_coef(0.03, self.sr));
        let (sa, srl) = (tau_coef(0.02, self.sr), tau_coef(0.25, self.sr));
        let smooth = tau_coef(0.002, self.sr);
        for i in 0..l.len() {
            let x = l[i].abs().max(r[i].abs());
            self.fast = x + (self.fast - x) * if x > self.fast { fa } else { fr };
            self.slow = x + (self.slow - x) * if x > self.slow { sa } else { srl };
            // positive while a hit rises, negative while it rings out
            let d = (lin_to_db(self.fast + 1e-6) - lin_to_db(self.slow + 1e-6)).clamp(-18.0, 18.0);
            let db = if d > 0.0 { d * self.v[0] } else { -d * self.v[1] };
            let target = db_to_lin(db.clamp(-15.0, 15.0));
            self.g = target + (self.g - target) * smooth;
            l[i] *= self.g;
            r[i] *= self.g;
        }
    }
}

// ---------------------------------------------------------------- gate

static GATE_PARAMS: &[ParamDef] = &[
    p("threshold", -40.0, -90.0, 0.0, "opens above this level, dB"),
    p("attack", 1.0, 0.05, 50.0, "attack, ms"),
    p("hold", 30.0, 0.0, 500.0, "hold, ms"),
    p("release", 80.0, 5.0, 2000.0, "release, ms"),
    p("range", -60.0, -100.0, 0.0, "attenuation when closed, dB"),
];
pub static GATE_KIND: Kind = Kind { name: "gate", doc: "Noise gate: silences the signal below a threshold (tight drums, chopped pads).", params: GATE_PARAMS, presets: &[] };
pub struct Gate {
    sr: f32,
    v: Vec<f32>,
    g: f32,
    hold: usize,
}
impl Gate {
    fn new(sr: f32) -> Self {
        Gate { sr, v: defaults(GATE_PARAMS), g: 0.0, hold: 0 }
    }
}
impl Fx for Gate {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let thr = db_to_lin(self.v[0]);
        let (att, rel) = (tau_coef(self.v[1] * 0.001, self.sr), tau_coef(self.v[3] * 0.001, self.sr));
        let hold = (self.v[2] * 0.001 * self.sr) as usize;
        let floor = db_to_lin(self.v[4]);
        for i in 0..l.len() {
            let x = l[i].abs().max(r[i].abs());
            let open = if x >= thr {
                self.hold = hold;
                true
            } else if self.hold > 0 {
                self.hold -= 1;
                true
            } else {
                false
            };
            let target = if open { 1.0 } else { floor };
            self.g = target + (self.g - target) * if open { att } else { rel };
            l[i] *= self.g;
            r[i] *= self.g;
        }
    }
}

// ---------------------------------------------------------------- exciter

static EXCITER_PARAMS: &[ParamDef] = &[
    p("freq", 3500.0, 800.0, 12000.0, "harmonics are generated from the content above this frequency, Hz"),
    p("amount", 0.4, 0.0, 1.0, "how much new top end is added"),
];
pub static EXCITER_KIND: Kind = Kind { name: "exciter", doc: "Exciter: adds synthetic high harmonics (air and presence for dull sources).", params: EXCITER_PARAMS, presets: &[] };
pub struct Exciter {
    sr: f32,
    v: Vec<f32>,
    pre: [Biquad; 2],
    post: [Biquad; 2],
}
impl Exciter {
    fn new(sr: f32) -> Self {
        let mut x = Exciter { sr, v: vec![], pre: [Biquad::default(); 2], post: [Biquad::default(); 2] };
        x.set_params(&defaults(EXCITER_PARAMS));
        x
    }
}
impl Fx for Exciter {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
        for ch in 0..2 {
            self.pre[ch].set(Bq::Hp, self.sr, v[0], 0.7, 0.0);
            self.post[ch].set(Bq::Hp, self.sr, v[0] * 1.5, 0.7, 0.0);
        }
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let amt = self.v[1] * 1.5;
        for i in 0..l.len() {
            for (ch, x) in [(0usize, &mut l[i]), (1usize, &mut r[i])] {
                let h = self.pre[ch].tick(*x);
                let sat = fast_tanh(h * 6.0) - h * 6.0 * 0.15;
                *x += self.post[ch].tick(sat) * amt * 0.25;
            }
        }
    }
}

// ---------------------------------------------------------------- sidechain

static SIDECHAIN_PARAMS: &[ParamDef] = &[
    p("threshold", -30.0, -70.0, 0.0, "the key signal ducks this strip above this level, dB"),
    p("ratio", 8.0, 1.0, 30.0, "ratio"),
    p("attack", 3.0, 0.05, 100.0, "attack, ms"),
    p("release", 160.0, 10.0, 2000.0, "release, ms (the length of the pump)"),
    p("range", -18.0, -60.0, 0.0, "maximum gain reduction, dB"),
];
pub static SIDECHAIN_KIND: Kind = Kind {
    name: "sidechain",
    doc: "Sidechain compressor: this strip is ducked by another channel (`source`: channel name, e.g. the kick). Bass and pads breathe with the drums.",
    params: SIDECHAIN_PARAMS,
    presets: &[("pump", &[("threshold", -36.0), ("ratio", 12.0), ("release", 220.0), ("range", -24.0)]), ("subtle", &[("threshold", -26.0), ("ratio", 3.0), ("range", -6.0)])],
};
pub struct Sidechain {
    sr: f32,
    v: Vec<f32>,
    gr: f32,
}
impl Sidechain {
    fn new(sr: f32) -> Self {
        Sidechain { sr, v: defaults(SIDECHAIN_PARAMS), gr: 0.0 }
    }
}
impl Fx for Sidechain {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
    }
    fn process(&mut self, _l: &mut [f32], _r: &mut [f32], _pos: u64) {
        // without a key signal there is nothing to react to
    }
    fn wants_key(&self) -> bool {
        true
    }
    fn process_keyed(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64, kl: &[f32], kr: &[f32]) {
        let (thr, slope, range) = (self.v[0], 1.0 / self.v[1] - 1.0, self.v[4]);
        let (att, rel) = (tau_coef(self.v[2] * 0.001, self.sr), tau_coef(self.v[3] * 0.001, self.sr));
        for i in 0..l.len() {
            let level = lin_to_db(kl[i].abs().max(kr[i].abs()));
            let target = if level > thr { (slope * (level - thr)).max(range) } else { 0.0 };
            self.gr = target + (self.gr - target) * if target < self.gr { att } else { rel };
            let g = db_to_lin(self.gr);
            l[i] *= g;
            r[i] *= g;
        }
    }
}
