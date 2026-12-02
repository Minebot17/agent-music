//! Synthesized drum kit. Every piece is built from up to four layers: pitched tone(s) with a
//! pitch sweep, filtered noise, a cluster of inharmonic square oscillators ("metal") and a click.
//! Notes follow the General MIDI drum map; `DRUMS` also gives them names for step patterns.

use super::{Instrument, NoteEv};
use crate::dsp::*;
use crate::params::{p, Kind, ParamDef};

#[derive(Clone, Copy)]
pub struct DrumDef {
    pub name: &'static str,
    pub note: u8,
    /// 0 kick, 1 snare, 2 hat, 3 tom, 4 cymbal, 5 perc
    group: u8,
    f1: f32,
    pamt: f32,
    ptau: f32,
    l1: f32,
    tau1: f32,
    f2: f32,
    l2: f32,
    tau2: f32,
    nl: f32,
    ntau: f32,
    nhp: f32,
    nlp: f32,
    ml: f32,
    mtau: f32,
    mslow: f32,
    mhp: f32,
    mbase: f32,
    click: f32,
    drive: f32,
    pan: f32,
    choke: u8,
    burst: bool,
    gain: f32,
}

const B: DrumDef = DrumDef {
    name: "", note: 0, group: 5, f1: 0.0, pamt: 0.0, ptau: 0.02, l1: 0.0, tau1: 0.1, f2: 0.0, l2: 0.0, tau2: 0.1,
    nl: 0.0, ntau: 0.1, nhp: 200.0, nlp: 16000.0, ml: 0.0, mtau: 0.1, mslow: 1.0, mhp: 6000.0, mbase: 1.0,
    click: 0.0, drive: 1.0, pan: 0.0, choke: 0, burst: false, gain: 1.0,
};

pub static DRUMS: &[DrumDef] = &[
    DrumDef { name: "kick", note: 36, group: 0, f1: 50.0, pamt: 3.6, ptau: 0.017, l1: 1.0, tau1: 0.085, f2: 0.0,
        nl: 0.6, ntau: 0.009, nhp: 1500.0, nlp: 7500.0, click: 0.45, drive: 1.8, gain: 1.0, ..B },
    DrumDef { name: "snare", note: 38, group: 1, f1: 196.0, pamt: 0.55, ptau: 0.01, l1: 0.7, tau1: 0.05, f2: 318.0, l2: 0.4, tau2: 0.035,
        nl: 1.1, ntau: 0.07, nhp: 900.0, nlp: 9000.0, click: 0.4, drive: 1.6, gain: 0.95, ..B },
    DrumDef { name: "rim", note: 37, group: 1, f1: 480.0, l1: 0.5, tau1: 0.006, f2: 1720.0, l2: 0.6, tau2: 0.005,
        nl: 0.35, ntau: 0.004, nhp: 2500.0, click: 0.4, pan: -0.1, gain: 0.7, ..B },
    DrumDef { name: "clap", note: 39, group: 5, nl: 1.0, ntau: 0.05, nhp: 900.0, nlp: 3800.0, burst: true, gain: 0.8, ..B },
    DrumDef { name: "hat", note: 42, group: 2, ml: 0.5, mtau: 0.016, mhp: 7200.0, nl: 0.45, ntau: 0.014, nhp: 8500.0,
        pan: 0.25, choke: 1, gain: 0.7, ..B },
    DrumDef { name: "pedal", note: 44, group: 2, ml: 0.4, mtau: 0.009, mhp: 6500.0, nl: 0.35, ntau: 0.008, nhp: 7000.0,
        pan: 0.25, choke: 1, gain: 0.4, ..B },
    DrumDef { name: "openhat", note: 46, group: 2, ml: 0.5, mtau: 0.13, mslow: 1.6, mhp: 7000.0, nl: 0.5, ntau: 0.11, nhp: 8000.0,
        pan: 0.25, choke: 1, gain: 0.65, ..B },
    DrumDef { name: "tom_hi", note: 50, group: 3, f1: 205.0, pamt: 0.7, ptau: 0.03, l1: 1.0, tau1: 0.1,
        nl: 0.25, ntau: 0.012, nhp: 900.0, nlp: 6000.0, click: 0.25, drive: 1.3, pan: -0.3, gain: 0.85, ..B },
    DrumDef { name: "tom_mid", note: 47, group: 3, f1: 150.0, pamt: 0.7, ptau: 0.032, l1: 1.0, tau1: 0.12,
        nl: 0.25, ntau: 0.012, nhp: 800.0, nlp: 5500.0, click: 0.25, drive: 1.3, pan: 0.05, gain: 0.9, ..B },
    DrumDef { name: "tom_lo", note: 45, group: 3, f1: 112.0, pamt: 0.7, ptau: 0.035, l1: 1.0, tau1: 0.14,
        nl: 0.25, ntau: 0.014, nhp: 700.0, nlp: 5000.0, click: 0.25, drive: 1.3, pan: 0.3, gain: 0.95, ..B },
    DrumDef { name: "tom_floor", note: 41, group: 3, f1: 82.0, pamt: 0.75, ptau: 0.04, l1: 1.0, tau1: 0.17,
        nl: 0.25, ntau: 0.016, nhp: 600.0, nlp: 4500.0, click: 0.25, drive: 1.4, pan: 0.45, gain: 1.0, ..B },
    DrumDef { name: "crash", note: 49, group: 4, ml: 0.4, mtau: 0.3, mslow: 3.2, mhp: 3800.0, mbase: 0.83,
        nl: 0.55, ntau: 0.42, nhp: 4500.0, nlp: 15000.0, pan: -0.45, gain: 0.75, ..B },
    DrumDef { name: "crash2", note: 57, group: 4, ml: 0.4, mtau: 0.27, mslow: 3.2, mhp: 4300.0, mbase: 0.97,
        nl: 0.55, ntau: 0.38, nhp: 5000.0, nlp: 15000.0, pan: 0.5, gain: 0.75, ..B },
    DrumDef { name: "ride", note: 51, group: 4, f1: 5100.0, l1: 0.06, tau1: 0.1, ml: 0.45, mtau: 0.14, mslow: 3.0, mhp: 5200.0, mbase: 1.31,
        nl: 0.18, ntau: 0.1, nhp: 7000.0, click: 0.15, pan: 0.4, gain: 0.45, ..B },
    DrumDef { name: "bell", note: 53, group: 4, f1: 1040.0, l1: 0.3, tau1: 0.16, f2: 1585.0, l2: 0.22, tau2: 0.12,
        ml: 0.4, mtau: 0.12, mslow: 2.5, mhp: 3000.0, mbase: 1.31, click: 0.2, pan: 0.4, gain: 0.5, ..B },
    DrumDef { name: "china", note: 52, group: 4, ml: 0.55, mtau: 0.16, mslow: 2.4, mhp: 2600.0, mbase: 0.71,
        nl: 0.6, ntau: 0.2, nhp: 3000.0, nlp: 12000.0, drive: 2.2, pan: 0.55, gain: 0.65, ..B },
    DrumDef { name: "splash", note: 55, group: 4, ml: 0.4, mtau: 0.09, mslow: 2.0, mhp: 5500.0, mbase: 1.22,
        nl: 0.5, ntau: 0.1, nhp: 6000.0, pan: -0.2, gain: 0.45, ..B },
    DrumDef { name: "tamb", note: 54, group: 5, ml: 0.3, mtau: 0.03, mslow: 2.0, mhp: 8000.0, mbase: 1.9,
        nl: 0.6, ntau: 0.035, nhp: 7000.0, pan: -0.3, gain: 0.4, ..B },
    DrumDef { name: "cowbell", note: 56, group: 5, f1: 545.0, l1: 0.5, tau1: 0.05, f2: 815.0, l2: 0.5, tau2: 0.04,
        click: 0.2, drive: 2.5, pan: 0.2, gain: 0.45, ..B },
    DrumDef { name: "shaker", note: 70, group: 5, nl: 0.7, ntau: 0.022, nhp: 6500.0, nlp: 14000.0, pan: 0.3, gain: 0.35, ..B },
];

pub fn drum_by_name(name: &str) -> Option<&'static DrumDef> {
    let n = name.to_ascii_lowercase();
    let n = match n.as_str() {
        "bd" | "k" | "bass_drum" => "kick",
        "sd" | "sn" | "s" => "snare",
        "hh" | "chh" | "hihat" | "closed_hat" | "h" => "hat",
        "ohh" | "open_hat" | "oh" => "openhat",
        "phh" | "pedal_hat" => "pedal",
        "rimshot" | "sidestick" | "stick" => "rim",
        "tom1" | "hi_tom" | "tom_high" => "tom_hi",
        "tom2" | "mid_tom" => "tom_mid",
        "tom3" | "low_tom" | "tom_low" => "tom_lo",
        "tom4" | "floor_tom" | "floor" => "tom_floor",
        "crash1" | "cr" => "crash",
        "rd" => "ride",
        "ride_bell" => "bell",
        "tambourine" => "tamb",
        o => o,
    };
    DRUMS.iter().find(|d| d.name == n)
}

pub fn drum_by_note(note: i32) -> Option<&'static DrumDef> {
    let n = match note {
        35 => 36,
        40 => 38,
        43 => 41,
        48 => 47,
        59 => 51,
        o => o,
    };
    DRUMS.iter().find(|d| d.note as i32 == n)
}

const KICK_LVL: usize = 0;
const SNARE_LVL: usize = 1;
const HAT_LVL: usize = 2;
const TOM_LVL: usize = 3;
const CYM_LVL: usize = 4;
const PERC_LVL: usize = 5;
const KICK_TUNE: usize = 6;
const KICK_DECAY: usize = 7;
const KICK_CLICK: usize = 8;
const SNARE_TUNE: usize = 9;
const SNARE_DECAY: usize = 10;
const SNARE_SNAP: usize = 11;
const HAT_DECAY: usize = 12;
const CYM_DECAY: usize = 13;
const TOM_TUNE: usize = 14;
const TOM_DECAY: usize = 15;
const WIDTH: usize = 16;
const GAIN: usize = 17;

static PARAMS: &[ParamDef] = &[
    p("kick_level", 0.0, -40.0, 12.0, "kick level, dB"),
    p("snare_level", 0.0, -40.0, 12.0, "snare / rim level, dB"),
    p("hat_level", 0.0, -40.0, 12.0, "hi-hats level, dB"),
    p("tom_level", 0.0, -40.0, 12.0, "toms level, dB"),
    p("cymbal_level", 0.0, -40.0, 12.0, "crash / ride / china level, dB"),
    p("perc_level", 0.0, -40.0, 12.0, "clap / tamb / cowbell / shaker level, dB"),
    p("kick_tune", 0.0, -12.0, 12.0, "kick pitch, semitones"),
    p("kick_decay", 1.0, 0.2, 5.0, "kick decay multiplier"),
    p("kick_click", 1.0, 0.0, 3.0, "kick beater click multiplier"),
    p("snare_tune", 0.0, -12.0, 12.0, "snare pitch, semitones"),
    p("snare_decay", 1.0, 0.2, 5.0, "snare decay multiplier"),
    p("snare_snap", 1.0, 0.0, 2.5, "snare wires (noise) multiplier"),
    p("hat_decay", 1.0, 0.2, 5.0, "hi-hat decay multiplier"),
    p("cymbal_decay", 1.0, 0.2, 5.0, "cymbal decay multiplier"),
    p("tom_tune", 0.0, -12.0, 12.0, "toms pitch, semitones"),
    p("tom_decay", 1.0, 0.2, 5.0, "toms decay multiplier"),
    p("width", 0.7, 0.0, 1.0, "stereo width of the kit"),
    p("gain", 0.0, -24.0, 24.0, "output gain, dB"),
];

pub static KIND: Kind = Kind {
    name: "drums",
    doc: "Synthesized drum kit, GM note map. Pieces: kick snare rim clap hat pedal openhat tom_hi tom_mid tom_lo tom_floor crash crash2 ride bell china splash tamb cowbell shaker.",
    params: PARAMS,
    presets: &[
        ("rock", &[]),
        ("arena", &[("kick_decay", 1.25), ("kick_click", 1.4), ("snare_decay", 1.5), ("snare_tune", -1.0), ("tom_decay", 1.4), ("cymbal_decay", 1.2)]),
        ("tight", &[("kick_decay", 0.7), ("snare_decay", 0.7), ("snare_tune", 2.0), ("hat_decay", 0.7), ("tom_decay", 0.7), ("cymbal_decay", 0.7)]),
        ("electro", &[("kick_tune", -3.0), ("kick_decay", 2.6), ("kick_click", 0.3), ("snare_tune", 1.0), ("snare_snap", 1.4), ("snare_decay", 0.8), ("hat_decay", 0.8)]),
    ],
};

const METAL: [f32; 6] = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];
const MAX_VOICES: usize = 28;

struct Voice {
    active: bool,
    choke: u8,
    t: u32,
    dur: u32,
    amp_l: f32,
    amp_r: f32,
    f1: f32,
    f2: f32,
    ph1: f32,
    ph2: f32,
    penv: f32,
    pdec: f32,
    pamt: f32,
    e1: f32,
    d1: f32,
    e2: f32,
    d2: f32,
    en: f32,
    dn: f32,
    em: f32,
    dm: f32,
    em2: f32,
    dm2: f32,
    l1: f32,
    l2: f32,
    nl: f32,
    ml: f32,
    click: f32,
    click_n: u32,
    drive: f32,
    dnorm: f32,
    burst: bool,
    burst_period: u32,
    mph: [f32; 6],
    minc: [f32; 6],
    hp: Biquad,
    lp: Biquad,
    mhp: Biquad,
    mhp2: Biquad,
    fade: f32,
    fade_dec: f32,
    rng: Rng,
}

pub struct Drums {
    sr: f32,
    v: Vec<f32>,
    voices: Vec<Voice>,
    rng: Rng,
}

impl Drums {
    pub fn new(sr: f32, seed: u32) -> Self {
        Drums { sr, v: PARAMS.iter().map(|d| d.def).collect(), voices: Vec::new(), rng: Rng::new(seed ^ 0xD2) }
    }
}

impl Instrument for Drums {
    fn set_params(&mut self, v: &[f32]) {
        self.v.copy_from_slice(v);
    }

    fn note_on(&mut self, ev: &NoteEv) {
        let Some(d) = drum_by_note(ev.pitch) else { return };
        let v = &self.v;
        let sr = self.sr;
        let (lvl, tune, decay) = match d.group {
            0 => (v[KICK_LVL], v[KICK_TUNE], v[KICK_DECAY]),
            1 => (v[SNARE_LVL], v[SNARE_TUNE], v[SNARE_DECAY]),
            2 => (v[HAT_LVL], 0.0, v[HAT_DECAY]),
            3 => (v[TOM_LVL], v[TOM_TUNE], v[TOM_DECAY]),
            4 => (v[CYM_LVL], 0.0, v[CYM_DECAY]),
            _ => (v[PERC_LVL], 0.0, 1.0),
        };
        if d.choke > 0 {
            let fd = tau_coef(0.004, sr);
            for o in self.voices.iter_mut().filter(|o| o.active && o.choke == d.choke) {
                o.fade_dec = fd;
            }
        }
        let tr = 2f32.powf(tune / 12.0);
        let dec = |tau: f32| tau_coef(tau * decay, sr);
        let vel = ev.vel.clamp(0.0, 1.0);
        let amp = 0.36 * vel.powf(1.4) * d.gain * db_to_lin(lvl + v[GAIN]);
        let (pl, pr) = pan_gains(d.pan * v[WIDTH]);
        let click = d.click * if d.group == 0 { v[KICK_CLICK] } else { 1.0 };
        let mut nl = d.nl;
        if d.group == 1 && d.note == 38 {
            nl *= v[SNARE_SNAP] * (0.75 + 0.25 * vel);
        }
        if d.group == 0 {
            nl *= v[KICK_CLICK];
        }
        // human-ish variation so repeated hits are not identical
        let var = 1.0 + self.rng.bi() * 0.012;
        let longest = d.tau1.max(d.tau2 * (d.l2 > 0.0) as u8 as f32).max(d.ntau).max(d.mtau * d.mslow) * decay;
        let mut minc = [0.0; 6];
        let mut mph = [0.0; 6];
        for k in 0..6 {
            minc[k] = METAL[k] * d.mbase * (1.0 + self.rng.bi() * 0.004) / sr;
            mph[k] = self.rng.uni();
        }
        let vo = Voice {
            active: true,
            choke: d.choke,
            t: 0,
            dur: ((longest * 9.0 + 0.05) * sr) as u32,
            amp_l: amp * pl,
            amp_r: amp * pr,
            f1: d.f1 * tr * var / sr,
            f2: d.f2 * tr * var / sr,
            ph1: 0.0,
            ph2: 0.0,
            penv: 1.0,
            pdec: tau_coef(d.ptau, sr),
            pamt: d.pamt * (0.7 + 0.3 * vel),
            e1: 1.0,
            d1: dec(d.tau1),
            e2: 1.0,
            d2: dec(d.tau2),
            en: 1.0,
            dn: dec(d.ntau),
            em: 1.0,
            dm: dec(d.mtau),
            em2: 1.0,
            dm2: dec(d.mtau * d.mslow),
            l1: d.l1,
            l2: d.l2,
            nl,
            ml: d.ml,
            click,
            click_n: (0.0007 * sr) as u32,
            drive: d.drive,
            dnorm: 1.0 / fast_tanh(d.drive),
            burst: d.burst,
            burst_period: (0.011 * sr) as u32,
            mph,
            minc,
            hp: Biquad::new(Bq::Hp, sr, d.nhp, 0.7, 0.0),
            lp: Biquad::new(Bq::Lp, sr, d.nlp, 0.7, 0.0),
            mhp: Biquad::new(Bq::Hp, sr, d.mhp, 0.8, 0.0),
            mhp2: Biquad::new(Bq::Hp, sr, d.mhp * 0.8, 0.6, 0.0),
            fade: 1.0,
            fade_dec: 1.0,
            rng: Rng::new(self.rng.next_u32()),
        };
        if let Some(slot) = self.voices.iter_mut().find(|x| !x.active) {
            *slot = vo;
        } else if self.voices.len() < MAX_VOICES {
            self.voices.push(vo);
        } else {
            let oldest = self.voices.iter_mut().max_by_key(|x| x.t).unwrap();
            *oldest = vo;
        }
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        for vo in self.voices.iter_mut().filter(|x| x.active) {
            for i in 0..l.len() {
                let mut s = 0.0f32;
                if vo.l1 > 0.0 && (vo.e1 > 1e-4 || vo.e2 > 1e-4) {
                    let sweep = 1.0 + vo.pamt * vo.penv;
                    vo.penv *= vo.pdec;
                    vo.ph1 += vo.f1 * sweep;
                    if vo.ph1 >= 1.0 {
                        vo.ph1 -= 1.0;
                    }
                    s += (TAU * vo.ph1).sin() * vo.e1 * vo.l1;
                    vo.e1 *= vo.d1;
                    if vo.l2 > 0.0 {
                        vo.ph2 += vo.f2 * (1.0 + 0.5 * (sweep - 1.0));
                        if vo.ph2 >= 1.0 {
                            vo.ph2 -= 1.0;
                        }
                        s += (TAU * vo.ph2).sin() * vo.e2 * vo.l2;
                        vo.e2 *= vo.d2;
                    }
                }
                if vo.nl > 0.0 && vo.en > 1e-4 {
                    let n = vo.lp.tick(vo.hp.tick(vo.rng.bi()));
                    let mut e = vo.en;
                    if vo.burst {
                        // clap: three short bursts, then the tail
                        if vo.t < vo.burst_period * 3 {
                            let ph = (vo.t % vo.burst_period) as f32 / vo.burst_period as f32;
                            e = (1.0 - ph) * (1.0 - ph);
                        } else {
                            vo.en *= vo.dn;
                        }
                    } else {
                        vo.en *= vo.dn;
                    }
                    s += n * e * vo.nl;
                }
                if vo.ml > 0.0 && vo.em2 > 1e-4 {
                    let mut m = 0.0;
                    for k in 0..6 {
                        vo.mph[k] += vo.minc[k];
                        if vo.mph[k] >= 1.0 {
                            vo.mph[k] -= 1.0;
                        }
                        m += if vo.mph[k] < 0.5 { 1.0 } else { -1.0 };
                    }
                    let m = vo.mhp2.tick(vo.mhp.tick(m * (1.0 / 6.0)));
                    s += m * (vo.em * 0.6 + vo.em2 * 0.4) * vo.ml * 2.0;
                    vo.em *= vo.dm;
                    vo.em2 *= vo.dm2;
                }
                if vo.t < vo.click_n {
                    s += vo.click * (1.0 - vo.t as f32 / vo.click_n as f32);
                }
                if vo.drive != 1.0 {
                    s = fast_tanh(s * vo.drive) * vo.dnorm;
                }
                s *= vo.fade;
                vo.fade *= vo.fade_dec;
                l[i] += s * vo.amp_l;
                r[i] += s * vo.amp_r;
                vo.t += 1;
                if vo.t >= vo.dur || vo.fade < 1e-4 {
                    vo.active = false;
                    break;
                }
            }
        }
    }
}
