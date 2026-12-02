//! Wavetable synth: the oscillator scans through a set of waveforms, so the timbre itself moves
//! (by an envelope, an LFO or automation of `position`). Tables are built from harmonic spectra
//! at several band limits, so high notes do not alias.

use super::{Expr, Instrument, NoteEv};
use crate::dsp::*;
use crate::params::{c, p, Kind, ParamDef};
use std::sync::{Arc, LazyLock, Mutex};

const TABLE: usize = 0;
const POSITION: usize = 1;
const POS_ENV: usize = 2;
const POS_DECAY: usize = 3;
const POS_LFO: usize = 4;
const LFO_RATE: usize = 5;
const UNISON: usize = 6;
const UNI_DETUNE: usize = 7;
const WIDTH: usize = 8;
const SUB: usize = 9;
const CUTOFF: usize = 10;
const RES: usize = 11;
const FENV: usize = 12;
const F_DECAY: usize = 13;
const A: usize = 14;
const D: usize = 15;
const S: usize = 16;
const R: usize = 17;
const VIBRATO: usize = 18;
const VEL_SENS: usize = 19;
const DRIVE: usize = 20;
const GAIN: usize = 21;

const TABLES: &[&str] = &["classic", "pwm", "vocal", "harmonic", "organ", "metal", "digital"];

static PARAMS: &[ParamDef] = &[
    c("table", 0, TABLES, "waveform set: classic (sine>triangle>saw>square), pwm (pulse narrowing), vocal (a-e-i-o-u), harmonic (a peak sweeping up the harmonics), organ (drawbars adding up), metal (sparse inharmonic-like), digital (glitchy spectra)"),
    p("position", 0.0, 0.0, 1.0, "where in the set the oscillator reads (automate it for movement)"),
    p("pos_env", 0.0, -1.0, 1.0, "envelope added to position at the note start, fading over pos_decay"),
    p("pos_decay", 0.5, 0.005, 20.0, "position envelope decay, s"),
    p("pos_lfo", 0.0, 0.0, 1.0, "LFO depth on position"),
    p("lfo_rate", 0.4, 0.01, 30.0, "LFO rate, Hz"),
    p("unison", 1.0, 1.0, 5.0, "unison voices per note (1..5)"),
    p("unison_detune", 14.0, 0.0, 100.0, "unison spread, cents"),
    p("width", 0.8, 0.0, 1.0, "stereo spread of unison voices"),
    p("sub", 0.0, 0.0, 1.0, "sine sub oscillator one octave down"),
    p("cutoff", 20000.0, 20.0, 20000.0, "low-pass cutoff, Hz (20000 = open)"),
    p("resonance", 0.15, 0.0, 1.0, "filter resonance"),
    p("filter_env", 0.0, -8.0, 8.0, "filter envelope amount, octaves"),
    p("f_decay", 0.3, 0.005, 20.0, "filter envelope decay, s"),
    p("attack", 0.005, 0.0, 10.0, "amp attack, s"),
    p("decay", 0.3, 0.001, 20.0, "amp decay, s"),
    p("sustain", 0.8, 0.0, 1.0, "amp sustain"),
    p("release", 0.2, 0.001, 10.0, "amp release, s"),
    p("vibrato", 0.0, 0.0, 100.0, "vibrato depth, cents (5.5 Hz)"),
    p("vel_sens", 0.6, 0.0, 1.0, "velocity sensitivity"),
    p("drive", 0.0, 0.0, 1.0, "saturation"),
    p("gain", 0.0, -24.0, 24.0, "output gain, dB"),
];

pub static KIND: Kind = Kind {
    name: "wavetable",
    doc: "Wavetable synth: timbres that move (evolving pads, vocal-like pads, growling and wobbling basses, digital leads, sweeping plucks). Movement = pos_env, pos_lfo or automation of `position`.",
    params: PARAMS,
    presets: &[
        ("evolving_pad", &[("table", 3.0), ("position", 0.2), ("pos_lfo", 0.35), ("lfo_rate", 0.12), ("unison", 5.0), ("unison_detune", 18.0), ("width", 1.0), ("attack", 0.8), ("decay", 1.5), ("sustain", 0.85), ("release", 1.8), ("cutoff", 6000.0), ("vel_sens", 0.3)]),
        ("vocal_pad", &[("table", 2.0), ("position", 0.1), ("pos_lfo", 0.45), ("lfo_rate", 0.08), ("unison", 5.0), ("unison_detune", 12.0), ("width", 1.0), ("attack", 0.5), ("sustain", 0.9), ("release", 1.4), ("cutoff", 5000.0), ("vel_sens", 0.3)]),
        ("wobble_bass", &[("table", 0.0), ("position", 0.55), ("pos_lfo", 0.4), ("lfo_rate", 3.0), ("sub", 0.6), ("cutoff", 1800.0), ("resonance", 0.35), ("sustain", 1.0), ("release", 0.08), ("drive", 0.5), ("width", 0.0)]),
        ("growl_bass", &[("table", 2.0), ("position", 0.2), ("pos_env", 0.7), ("pos_decay", 0.35), ("sub", 0.5), ("cutoff", 2600.0), ("resonance", 0.3), ("sustain", 0.9), ("release", 0.08), ("drive", 0.6), ("width", 0.0)]),
        ("digital_lead", &[("table", 6.0), ("position", 0.3), ("pos_env", 0.4), ("pos_decay", 0.2), ("unison", 3.0), ("unison_detune", 10.0), ("vibrato", 10.0), ("cutoff", 9000.0), ("release", 0.2), ("drive", 0.2)]),
        ("sweep_pluck", &[("table", 0.0), ("position", 0.1), ("pos_env", 0.8), ("pos_decay", 0.12), ("cutoff", 1200.0), ("filter_env", 4.0), ("f_decay", 0.15), ("decay", 0.4), ("sustain", 0.0), ("release", 0.3), ("unison", 3.0)]),
        ("pwm_strings", &[("table", 1.0), ("position", 0.3), ("pos_lfo", 0.3), ("lfo_rate", 0.7), ("unison", 5.0), ("unison_detune", 16.0), ("width", 1.0), ("attack", 0.12), ("sustain", 0.9), ("release", 0.5), ("cutoff", 5200.0), ("vel_sens", 0.4)]),
        ("organ_swell", &[("table", 4.0), ("position", 0.2), ("pos_env", -0.2), ("pos_lfo", 0.1), ("attack", 0.01), ("sustain", 1.0), ("release", 0.08), ("vel_sens", 0.1), ("unison", 2.0), ("unison_detune", 5.0)]),
        ("glass_bells", &[("table", 5.0), ("position", 0.6), ("pos_env", 0.4), ("pos_decay", 1.5), ("decay", 3.0), ("sustain", 0.0), ("release", 2.0), ("unison", 2.0), ("unison_detune", 6.0)]),
    ],
};

const N: usize = 1024;
const FRAMES: usize = 8;
const LEVELS: usize = 9;

/// One waveform set: FRAMES waveforms, each at LEVELS band limits (level L keeps 512 >> L harmonics).
pub struct TableSet {
    data: Vec<f32>,
}

impl TableSet {
    #[inline]
    fn frame(&self, frame: usize, level: usize) -> &[f32] {
        let o = (frame * LEVELS + level) * N;
        &self.data[o..o + N]
    }
}

/// amplitude and phase of harmonic `h` (1-based) in `frame` of a table
fn harmonic(table: usize, frame: usize, h: usize, rng_tab: &[f32]) -> (f32, f32) {
    let f = frame as f32 / (FRAMES - 1) as f32;
    let hf = h as f32;
    let odd = h % 2 == 1;
    match table {
        // sine -> triangle -> saw -> square
        0 => {
            let sine = if h == 1 { 1.0 } else { 0.0 };
            let tri = if odd { 1.0 / (hf * hf) * if (h / 2) % 2 == 0 { 1.0 } else { -1.0 } } else { 0.0 };
            let saw = 0.6 / hf;
            let sq = if odd { 0.8 / hf } else { 0.0 };
            let x = f * 3.0;
            let a = if x < 1.0 {
                sine * (1.0 - x) + tri * x
            } else if x < 2.0 {
                tri * (2.0 - x) + saw * (x - 1.0)
            } else {
                saw * (3.0 - x) + sq * (x - 2.0)
            };
            (a, 0.0)
        }
        // pulse narrowing from 50 % to 4 %
        1 => {
            let w = 0.5 - 0.46 * f;
            ((PI * hf * w).sin() / hf * (0.6 + 0.8 * f), PI * 0.5)
        }
        // vowels a e i o u over a saw source at about 110 Hz
        2 => {
            const V: [[f32; 3]; 5] = [[800.0, 1150.0, 2900.0], [400.0, 1700.0, 2600.0], [300.0, 2300.0, 3000.0], [450.0, 800.0, 2830.0], [325.0, 700.0, 2700.0]];
            let x = f * 4.0;
            let (i, t) = ((x as usize).min(3), x - (x as usize).min(3) as f32);
            let hz = hf * 110.0;
            let mut a = 0.0;
            for k in 0..3 {
                let fc = V[i][k] * (1.0 - t) + V[i + 1][k] * t;
                let bw = 90.0 + 60.0 * k as f32;
                let d = (hz - fc) / bw;
                a += [1.0, 0.6, 0.3][k] / (1.0 + d * d);
            }
            ((a + 0.02) / hf.sqrt(), 0.0)
        }
        // a band of harmonics sweeping upwards
        3 => {
            let centre = 1.0 + f * f * 30.0;
            let d = (hf - centre) / (1.0 + centre * 0.35);
            let a = (-d * d).exp() + if h == 1 { 0.5 } else { 0.0 };
            (a / hf.sqrt(), 0.0)
        }
        // organ drawbars joining one by one
        4 => {
            const BARS: [usize; 9] = [1, 2, 3, 4, 6, 8, 10, 12, 16];
            let on = 1.0 + f * 8.0;
            match BARS.iter().position(|b| *b == h) {
                Some(i) => (((on - i as f32).clamp(0.0, 1.0)) * (0.9 - 0.06 * i as f32), 0.0),
                None => (0.0, 0.0),
            }
        }
        // sparse partials at bell-like positions, more of them in later frames
        5 => {
            const PART: [usize; 10] = [1, 3, 5, 9, 14, 19, 27, 34, 43, 55];
            match PART.iter().position(|b| *b == h) {
                Some(i) => {
                    let on = (1.5 + f * 9.0 - i as f32).clamp(0.0, 1.0);
                    (on / (1.0 + i as f32 * 0.35), rng_tab[h % rng_tab.len()] * TAU)
                }
                None => (0.0, 0.0),
            }
        }
        // random spectra, a different one in every frame
        _ => {
            if h > 64 {
                return (0.0, 0.0);
            }
            let a = rng_tab[(frame * 67 + h * 13) % rng_tab.len()];
            let keep = if a > 0.55 - 0.3 * f { a } else { 0.0 };
            (keep / hf.powf(0.8) + if h == 1 { 0.6 } else { 0.0 }, rng_tab[(frame * 31 + h * 7) % rng_tab.len()] * TAU)
        }
    }
}

fn build(table: usize) -> TableSet {
    let sine: Vec<f32> = (0..N).map(|i| (TAU * i as f32 / N as f32).sin()).collect();
    let mut rng = Rng::new(0x7AB1E + table as u32);
    let rng_tab: Vec<f32> = (0..1024).map(|_| rng.uni()).collect();
    let mut data = vec![0.0f32; FRAMES * LEVELS * N];
    for frame in 0..FRAMES {
        // the full-band waveform sets the level; every band-limited copy uses the same gain
        let mut norm = 0.0f32;
        for level in 0..LEVELS {
            let max_h = (N / 2) >> level;
            let o = (frame * LEVELS + level) * N;
            let buf = &mut data[o..o + N];
            for h in 1..max_h {
                let (a, ph) = harmonic(table, frame, h, &rng_tab);
                if a.abs() < 1e-5 {
                    continue;
                }
                let shift = ((ph / TAU).rem_euclid(1.0) * N as f32) as usize;
                for (i, x) in buf.iter_mut().enumerate() {
                    *x += a * sine[(i * h + shift) % N];
                }
            }
            if level == 0 {
                let peak = buf.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                let rms = (buf.iter().map(|x| x * x).sum::<f32>() / N as f32).sqrt();
                // between peak and loudness normalisation, so frames stay comparable in level
                norm = 1.0 / (peak * 0.5 + rms * 1.4).max(1e-4);
            }
            for x in buf.iter_mut() {
                *x *= norm;
            }
        }
    }
    TableSet { data }
}

static CACHE: LazyLock<Mutex<Vec<Option<Arc<TableSet>>>>> = LazyLock::new(|| Mutex::new((0..TABLES.len()).map(|_| None).collect()));

fn table(i: usize) -> Arc<TableSet> {
    let mut c = CACHE.lock().unwrap();
    let i = i.min(TABLES.len() - 1);
    c[i].get_or_insert_with(|| Arc::new(build(i))).clone()
}

const MAX_UNI: usize = 5;
const MAX_VOICES: usize = 20;

#[derive(Clone)]
struct Voice {
    active: bool,
    age: u64,
    freq: f32,
    amp: f32,
    gate: usize,
    released: bool,
    n_uni: usize,
    ph: [f32; MAX_UNI],
    det: [f32; MAX_UNI],
    pl: [f32; MAX_UNI],
    pr: [f32; MAX_UNI],
    subph: f32,
    fl: Svf,
    fr: Svf,
    aenv: Adsr,
    penv: f32,
    fenv: f32,
    lfo: f32,
    vib: f32,
    pos: f32,
    g: f32,
    pitch_mul: f32,
    level: usize,
    ctl: u32,
    expr: Expr,
    xg: f32,
}

pub struct Wavetable {
    sr: f32,
    v: Vec<f32>,
    set: Arc<TableSet>,
    set_id: usize,
    voices: Vec<Voice>,
    rng: Rng,
    clock: u64,
}

impl Wavetable {
    pub fn new(sr: f32, seed: u32) -> Self {
        Wavetable { sr, v: PARAMS.iter().map(|d| d.def).collect(), set: table(0), set_id: 0, voices: Vec::new(), rng: Rng::new(seed), clock: 0 }
    }
}

impl Instrument for Wavetable {
    fn set_params(&mut self, v: &[f32]) {
        self.v.copy_from_slice(v);
        let id = v[TABLE] as usize;
        if id != self.set_id {
            self.set = table(id);
            self.set_id = id;
        }
    }

    fn note_on(&mut self, ev: &NoteEv) {
        let v = &self.v;
        let n_uni = (v[UNISON].round() as usize).clamp(1, MAX_UNI);
        let mut vo = Voice {
            active: true,
            age: self.clock,
            freq: midi_to_hz(ev.pitch as f32),
            amp: (1.0 - v[VEL_SENS]) + v[VEL_SENS] * ev.vel * ev.vel,
            gate: ev.len.max(1),
            released: false,
            n_uni,
            ph: [0.0; MAX_UNI],
            det: [1.0; MAX_UNI],
            pl: [1.0; MAX_UNI],
            pr: [1.0; MAX_UNI],
            subph: 0.0,
            fl: Svf::default(),
            fr: Svf::default(),
            aenv: Adsr::default(),
            penv: 1.0,
            fenv: 1.0,
            lfo: 0.0,
            vib: 0.0,
            pos: v[POSITION],
            g: 0.5,
            pitch_mul: 1.0,
            level: 0,
            ctl: 0,
            expr: Expr::new(ev, self.sr, 16),
            xg: 1.0,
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
                vo.ph[u] = self.rng.uni();
            }
        }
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
        let set = &self.set;
        let k = 2.0 - 1.9 * v[RES];
        let filter_on = v[CUTOFF] < 19990.0 || v[FENV] != 0.0;
        let (pc, fc) = ((-6.9 / (v[POS_DECAY] * sr / 16.0)).exp(), (-6.9 / (v[F_DECAY] * sr / 16.0)).exp());
        let lfo_inc = 16.0 * v[LFO_RATE] / sr;
        let drive = v[DRIVE];
        let gain = db_to_lin(v[GAIN]) * (0.8 - 0.4 * drive);
        let dgain = 1.0 + drive * 6.0;
        let dnorm = 1.0 / fast_tanh(dgain).max(0.3) * (1.0 - 0.35 * drive);
        for vo in self.voices.iter_mut().filter(|x| x.active) {
            let base_dt = vo.freq / sr;
            for i in 0..l.len() {
                if vo.ctl == 0 {
                    let lfo = (TAU * vo.lfo).sin();
                    vo.lfo = (vo.lfo + lfo_inc).fract();
                    vo.vib = (vo.vib + 16.0 * 5.5 / sr).fract();
                    vo.pitch_mul = if v[VIBRATO] > 0.0 { 2f32.powf(v[VIBRATO] * (TAU * vo.vib).sin() / 1200.0) } else { 1.0 };
                    if vo.expr.active() {
                        let (ratio, g) = vo.expr.tick();
                        vo.pitch_mul *= ratio as f32;
                        vo.xg = g;
                    }
                    vo.pos = (v[POSITION] + v[POS_ENV] * vo.penv + v[POS_LFO] * 0.5 * lfo).clamp(0.0, 1.0);
                    vo.penv *= pc;
                    if filter_on {
                        vo.g = Svf::g((v[CUTOFF] * 2f32.powf(v[FENV] * vo.fenv)).min(20000.0), sr);
                        vo.fenv *= fc;
                    }
                    // band limit: the highest unison voice decides
                    let top = base_dt * vo.pitch_mul * vo.det[vo.n_uni - 1].max(vo.det[0]);
                    let max_h = (0.5 / top.max(1e-6)) as usize;
                    vo.level = (0..LEVELS).find(|lv| ((N / 2) >> lv) <= max_h.max(2)).unwrap_or(LEVELS - 1);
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
                let fpos = vo.pos * (FRAMES - 1) as f32;
                let f0 = (fpos as usize).min(FRAMES - 2);
                let ft = fpos - f0 as f32;
                let (ta, tb) = (set.frame(f0, vo.level), set.frame(f0 + 1, vo.level));
                let dt = base_dt * vo.pitch_mul;
                let (mut sl, mut sr_) = (0.0f32, 0.0f32);
                for u in 0..vo.n_uni {
                    let x = vo.ph[u] * N as f32;
                    let i0 = x as usize & (N - 1);
                    let i1 = (i0 + 1) & (N - 1);
                    let t = x - x.floor();
                    let wa = ta[i0] + (ta[i1] - ta[i0]) * t;
                    let wb = tb[i0] + (tb[i1] - tb[i0]) * t;
                    let s = wa + (wb - wa) * ft;
                    sl += s * vo.pl[u];
                    sr_ += s * vo.pr[u];
                    vo.ph[u] += dt * vo.det[u];
                    if vo.ph[u] >= 1.0 {
                        vo.ph[u] -= 1.0;
                    }
                }
                if v[SUB] > 0.0 {
                    let c = (TAU * vo.subph).sin() * v[SUB] * 0.4;
                    vo.subph = (vo.subph + dt * 0.5).fract();
                    sl += c;
                    sr_ += c;
                }
                if filter_on {
                    sl = vo.fl.tick(sl, vo.g, k).0;
                    sr_ = vo.fr.tick(sr_, vo.g, k).0;
                }
                if drive > 0.0 {
                    sl = fast_tanh(sl * dgain) * dnorm;
                    sr_ = fast_tanh(sr_ * dgain) * dnorm;
                }
                let g = a * vo.amp * gain * vo.xg;
                l[i] += sl * g;
                r[i] += sr_ * g;
            }
        }
    }
}
