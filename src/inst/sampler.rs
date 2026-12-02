//! Sampler: plays one sound (an audio file or a project sample) pitched by note.
//! Kit: maps drum names or notes to project samples (a custom drum kit / sound-effect board).

use super::{Expr, Instrument, NoteEv};
use crate::dsp::*;
use crate::params::{c, p, Kind, ParamDef};
use crate::project::Project;
use crate::samples::SampleBuf;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

const ROOT: usize = 0;
const TUNE: usize = 1;
const ATTACK: usize = 2;
const RELEASE: usize = 3;
const ONE_SHOT: usize = 4;
const PITCH_TRACK: usize = 5;
const START: usize = 6;
const GAIN: usize = 7;
const LOOP: usize = 8;
const LOOP_START: usize = 9;
const LOOP_END: usize = 10;
const XFADE: usize = 11;
const VEL_SENS: usize = 12;

static PARAMS: &[ParamDef] = &[
    p("root", 60.0, 0.0, 127.0, "MIDI note at which the sample plays unpitched"),
    p("tune", 0.0, -1200.0, 1200.0, "fine tune, cents"),
    p("attack", 0.001, 0.0, 5.0, "attack, s"),
    p("release", 0.05, 0.001, 10.0, "release, s"),
    c("one_shot", 0, &["off", "on"], "ignore note length, always play the whole sample"),
    c("pitch_track", 1, &["off", "on"], "notes change the pitch"),
    p("start", 0.0, 0.0, 0.99, "start offset, fraction of the sample"),
    p("gain", 0.0, -24.0, 24.0, "output gain, dB"),
    c("loop", 0, &["off", "on"], "sustain by looping loop_start..loop_end (pads and tones from a short sample)"),
    p("loop_start", 0.3, 0.0, 0.95, "loop start, fraction of the sample"),
    p("loop_end", 1.0, 0.05, 1.0, "loop end, fraction of the sample"),
    p("loop_xfade", 0.05, 0.0, 1.0, "loop crossfade, s (hides the seam)"),
    p("vel_sens", 1.0, 0.0, 1.0, "velocity sensitivity"),
];

pub static KIND: Kind = Kind {
    name: "sampler",
    doc: "Plays one sound pitched by note: `sample` = a project sample made with music_sample, or an audio file (WAV/FLAC).",
    params: PARAMS,
    presets: &[
        ("default", &[]),
        ("one_shot", &[("one_shot", 1.0), ("pitch_track", 0.0)]),
        ("looped", &[("loop", 1.0), ("attack", 0.02), ("release", 0.3)]),
        ("pad", &[("loop", 1.0), ("attack", 0.4), ("release", 1.2), ("loop_xfade", 0.25), ("vel_sens", 0.4)]),
    ],
};

struct Voice {
    pos: f64,
    inc: f64,
    base_inc: f64,
    amp: f32,
    env: f32,
    a_inc: f32,
    gate: usize,
    released: bool,
    expr: Expr,
    xg: f32,
    ctl: u32,
}

pub struct Sampler {
    sr: f32,
    v: Vec<f32>,
    buf: Arc<SampleBuf>,
    /// audio with the loop crossfade baked in, and its loop points
    looped: Option<(Vec<f32>, Vec<f32>, usize, usize)>,
    built: (f32, f32, f32),
    voices: Vec<Voice>,
}

impl Sampler {
    pub fn new(sr: f32, buf: Arc<SampleBuf>) -> Self {
        Sampler { sr, v: PARAMS.iter().map(|d| d.def).collect(), buf, looped: None, built: (-1.0, -1.0, -1.0), voices: Vec::new() }
    }

    fn build_loop(&mut self) {
        let v = &self.v;
        if v[LOOP] < 0.5 {
            self.looped = None;
            return;
        }
        let key = (v[LOOP_START], v[LOOP_END], v[XFADE]);
        if self.looped.is_some() && key == self.built {
            return;
        }
        self.built = key;
        let n = self.buf.l.len();
        let le = ((v[LOOP_END] * n as f32) as usize).clamp(16, n);
        let ls = ((v[LOOP_START] * n as f32) as usize).min(le.saturating_sub(16));
        let x = ((v[XFADE] * self.buf.rate) as usize).min(ls).min((le - ls) / 2);
        let (mut l, mut r) = (self.buf.l.clone(), self.buf.r.clone());
        // the end of the loop fades into what precedes the loop start, so the jump back is seamless
        for i in 0..x {
            let t = (i + 1) as f32 / (x + 1) as f32;
            let (a, b) = (le - x + i, ls - x + i);
            l[a] = l[a] * (1.0 - t) + self.buf.l[b] * t;
            r[a] = r[a] * (1.0 - t) + self.buf.r[b] * t;
        }
        self.looped = Some((l, r, ls, le));
    }
}

impl Instrument for Sampler {
    fn set_params(&mut self, v: &[f32]) {
        self.v.copy_from_slice(v);
        self.build_loop();
    }

    fn note_on(&mut self, ev: &NoteEv) {
        let v = &self.v;
        let semis = if v[PITCH_TRACK] >= 0.5 { ev.pitch as f32 - v[ROOT] } else { 0.0 } + v[TUNE] / 100.0;
        if self.voices.len() >= 32 {
            self.voices.remove(0);
        }
        let inc = (self.buf.rate / self.sr) as f64 * 2f64.powf(semis as f64 / 12.0);
        let expr = Expr::new(ev, self.sr, 32);
        self.voices.push(Voice {
            pos: (v[START] * self.buf.l.len() as f32) as f64,
            inc,
            base_inc: inc,
            amp: ((1.0 - v[VEL_SENS]) + v[VEL_SENS] * ev.vel) * db_to_lin(v[GAIN]),
            env: 0.0,
            a_inc: 1.0 / (v[ATTACK].max(0.0005) * self.sr),
            gate: if v[ONE_SHOT] >= 0.5 { usize::MAX } else { ev.len.max(1) },
            released: false,
            xg: if expr.active() { 0.0 } else { 1.0 },
            expr,
            ctl: 0,
        });
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        let rel = tau_coef(self.v[RELEASE] / 5.0, self.sr);
        let (sl, sr_, lp): (&[f32], &[f32], Option<(usize, usize)>) = match &self.looped {
            Some((a, b, ls, le)) => (a, b, Some((*ls, *le))),
            None => (&self.buf.l, &self.buf.r, None),
        };
        let n = sl.len();
        self.voices.retain_mut(|vo| {
            for i in 0..l.len() {
                if vo.expr.active() {
                    if vo.ctl == 0 {
                        let (ratio, g) = vo.expr.tick();
                        vo.inc = vo.base_inc * ratio;
                        vo.xg = g;
                    }
                    vo.ctl = (vo.ctl + 1) & 31;
                }
                if let Some((ls, le)) = lp {
                    if vo.pos >= le as f64 - 1.0 {
                        vo.pos -= (le - ls) as f64;
                    }
                }
                let ip = vo.pos as usize;
                if ip + 1 >= n {
                    return false;
                }
                if vo.released {
                    vo.env *= rel;
                    if vo.env < 1e-4 {
                        return false;
                    }
                } else {
                    if vo.env < 1.0 {
                        vo.env = (vo.env + vo.a_inc).min(1.0);
                    }
                    if vo.gate == 0 {
                        vo.released = true;
                    } else if vo.gate != usize::MAX {
                        vo.gate -= 1;
                    }
                }
                let fr = (vo.pos - ip as f64) as f32;
                let g = vo.env * vo.amp * vo.xg;
                l[i] += (sl[ip] + (sl[ip + 1] - sl[ip]) * fr) * g;
                r[i] += (sr_[ip] + (sr_[ip + 1] - sr_[ip]) * fr) * g;
                vo.pos += vo.inc;
            }
            true
        });
    }
}

// ---------------------------------------------------------------- kit

const K_GAIN: usize = 0;
const K_VEL: usize = 1;
const K_TUNE: usize = 2;
const K_HUMAN: usize = 3;

static KIT_PARAMS: &[ParamDef] = &[
    p("gain", 0.0, -24.0, 24.0, "output gain, dB"),
    p("velocity", 0.8, 0.0, 1.0, "velocity sensitivity"),
    p("tune", 0.0, -24.0, 24.0, "transpose every piece, semitones"),
    p("humanize", 0.15, 0.0, 1.0, "random level and pitch variation per hit"),
];

pub static KIT_KIND: Kind = Kind {
    name: "kit",
    doc: "A kit of project samples: channel field `kit` = {drum name or note: sample name | {sample, gain dB, pan, tune semitones, choke group}}. Played like drums (step rows, drum names); every hit plays its whole sample. Samples are made with music_sample.",
    params: KIT_PARAMS,
    presets: &[("default", &[]), ("tight", &[("humanize", 0.0), ("velocity", 0.5)])],
};

pub struct KitEntry {
    pub pitch: i32,
    pub sample: String,
    pub gain: f32,
    pub pan: f32,
    pub tune: f32,
    pub choke: u8,
}

/// Read and check the `kit` field of a channel.
pub fn kit_entries(p: &Project, kit: &BTreeMap<String, Value>) -> Result<Vec<KitEntry>, String> {
    if kit.is_empty() {
        return Err("a kit channel needs `kit`: {\"kick\": \"my_kick\", \"snare\": {\"sample\": \"my_snare\", \"gain\": -3}, ...} - names of project samples made with music_sample".into());
    }
    let mut out = Vec::new();
    for (key, val) in kit {
        let pitch = crate::notation::parse_head(key, true).or_else(|_| crate::notation::parse_head(key, false)).map_err(|_| {
            format!("kit: '{}' is neither a drum name nor a note. Drums: {}", key, super::drums::DRUMS.iter().map(|d| d.name).collect::<Vec<_>>().join(" "))
        })?[0];
        let mut e = KitEntry { pitch, sample: String::new(), gain: 0.0, pan: 0.0, tune: 0.0, choke: if matches!(pitch, 42 | 44 | 46) { 1 } else { 0 } };
        match val {
            Value::String(s) => e.sample = s.clone(),
            Value::Object(o) => {
                for (k, v) in o {
                    let num = || v.as_f64().map(|x| x as f32).ok_or_else(|| format!("kit '{}': {} must be a number", key, k));
                    match k.as_str() {
                        "sample" => e.sample = v.as_str().ok_or_else(|| format!("kit '{}': sample must be a name", key))?.to_string(),
                        "gain" => e.gain = num()?.clamp(-48.0, 24.0),
                        "pan" => e.pan = num()?.clamp(-1.0, 1.0),
                        "tune" => e.tune = num()?.clamp(-48.0, 48.0),
                        "choke" => e.choke = num()?.clamp(0.0, 16.0) as u8,
                        other => return Err(format!("kit '{}': unknown key '{}' (sample, gain, pan, tune, choke)", key, other)),
                    }
                }
            }
            _ => return Err(format!("kit '{}': expected a sample name or {{sample, gain, pan, tune, choke}}", key)),
        }
        if !p.samples.contains_key(&e.sample) {
            return Err(format!(
                "kit '{}': no project sample '{}'. Project samples: {}",
                key,
                e.sample,
                if p.samples.is_empty() { "(none - create them with music_sample)".to_string() } else { p.samples.keys().cloned().collect::<Vec<_>>().join(", ") }
            ));
        }
        out.push(e);
    }
    Ok(out)
}

struct Piece {
    buf: Arc<SampleBuf>,
    gain: f32,
    pl: f32,
    pr: f32,
    ratio: f64,
    choke: u8,
}

struct KVoice {
    piece: usize,
    pos: f64,
    inc: f64,
    gl: f32,
    gr: f32,
    fade: f32,
    choked: bool,
}

pub struct Kit {
    sr: f32,
    v: Vec<f32>,
    pieces: Vec<Option<Piece>>,
    voices: Vec<KVoice>,
    rng: Rng,
}

impl Kit {
    pub fn new(p: &Project, kit: &BTreeMap<String, Value>, sr: f32, seed: u32) -> Result<Self, String> {
        let mut pieces: Vec<Option<Piece>> = (0..128).map(|_| None).collect();
        for e in kit_entries(p, kit)? {
            let buf = crate::samples::get(p, &e.sample, sr)?;
            let (pl, pr) = pan_gains(e.pan);
            // samples are normalised to full scale and several pieces hit together: leave headroom
            let norm = std::f32::consts::SQRT_2 * 0.4;
            pieces[e.pitch as usize] = Some(Piece { ratio: (buf.rate / sr) as f64 * 2f64.powf(e.tune as f64 / 12.0), buf, gain: db_to_lin(e.gain), pl: pl * norm, pr: pr * norm, choke: e.choke });
        }
        Ok(Kit { sr, v: KIT_PARAMS.iter().map(|d| d.def).collect(), pieces, voices: Vec::new(), rng: Rng::new(seed ^ 0x4B17) })
    }
}

impl Instrument for Kit {
    fn set_params(&mut self, v: &[f32]) {
        self.v.copy_from_slice(v);
    }

    fn note_on(&mut self, ev: &NoteEv) {
        let Some(Some(pc)) = self.pieces.get(ev.pitch as usize) else { return };
        let v = &self.v;
        if pc.choke > 0 {
            for vo in self.voices.iter_mut() {
                if self.pieces[vo.piece].as_ref().is_some_and(|o| o.choke == pc.choke) {
                    vo.choked = true;
                }
            }
        }
        let h = v[K_HUMAN];
        let amp = ((1.0 - v[K_VEL]) + v[K_VEL] * ev.vel * ev.vel) * (1.0 + self.rng.bi() * 0.12 * h) * pc.gain * db_to_lin(v[K_GAIN]);
        let cents = self.rng.bi() * 12.0 * h;
        if self.voices.len() >= 48 {
            self.voices.remove(0);
        }
        self.voices.push(KVoice {
            piece: ev.pitch as usize,
            pos: 0.0,
            inc: pc.ratio * 2f64.powf((v[K_TUNE] + cents / 100.0) as f64 / 12.0),
            gl: amp * pc.pl,
            gr: amp * pc.pr,
            fade: 1.0,
            choked: false,
        });
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        let choke = tau_coef(0.012, self.sr);
        let pieces = &self.pieces;
        self.voices.retain_mut(|vo| {
            let Some(pc) = pieces[vo.piece].as_ref() else { return false };
            let (sl, sr_) = (&pc.buf.l, &pc.buf.r);
            let n = sl.len();
            for i in 0..l.len() {
                let ip = vo.pos as usize;
                if ip + 1 >= n {
                    return false;
                }
                if vo.choked {
                    vo.fade *= choke;
                    if vo.fade < 1e-4 {
                        return false;
                    }
                }
                let fr = (vo.pos - ip as f64) as f32;
                l[i] += (sl[ip] + (sl[ip + 1] - sl[ip]) * fr) * vo.gl * vo.fade;
                r[i] += (sr_[ip] + (sr_[ip + 1] - sr_[ip]) * fr) * vo.gr * vo.fade;
                vo.pos += vo.inc;
            }
            true
        });
    }
}
