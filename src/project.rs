//! Project data model. Plain data, cheap to clone (undo snapshots), saved as JSON.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(v: &i32) -> bool {
    *v == 0
}
fn is_zero_f(v: &f32) -> bool {
    *v == 0.0
}
fn is_zero_i8(v: &i8) -> bool {
    *v == 0
}
fn one() -> u32 {
    1
}

/// A note inside a pattern. `t`/`len` are in beats (quarter notes), `p` is a MIDI pitch
/// (or a GM drum note on a drums channel), `vel` is 0..1.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Note {
    pub t: f64,
    pub p: i32,
    pub len: f64,
    pub vel: f32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mute: bool,
    /// the note starts this many semitones away and glides to pitch (bend / slide in)
    #[serde(default, skip_serializing_if = "is_zero_f")]
    pub slide: f32,
    /// vibrato depth, cents
    #[serde(default, skip_serializing_if = "is_zero_f")]
    pub vib: f32,
    /// 1 = crescendo over the note, -1 = diminuendo
    #[serde(default, skip_serializing_if = "is_zero_i8")]
    pub shape: i8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FxSpec {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default)]
    pub params: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bypass: bool,
    /// impulse response file (convolver)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// channel whose signal controls this effect (sidechain)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SendSpec {
    pub bus: String,
    pub db: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Channel {
    pub name: String,
    pub instrument: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default)]
    pub params: BTreeMap<String, Value>,
    /// library / bank / audio file, or the name of a project sample (sampler, granular)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<String>,
    /// kit instrument: drum name or note -> project sample name, or {sample, gain, pan, tune, choke}
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kit: BTreeMap<String, Value>,
    #[serde(default)]
    pub volume: f32,
    #[serde(default)]
    pub pan: f32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mute: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub solo: bool,
    #[serde(default)]
    pub fx: Vec<FxSpec>,
    #[serde(default)]
    pub sends: Vec<SendSpec>,
    /// bus name; None = master
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bus {
    pub name: String,
    #[serde(default)]
    pub volume: f32,
    #[serde(default)]
    pub pan: f32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mute: bool,
    #[serde(default)]
    pub fx: Vec<FxSpec>,
    /// another bus this bus plays into; None = master
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Master {
    #[serde(default)]
    pub volume: f32,
    #[serde(default)]
    pub fx: Vec<FxSpec>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pattern {
    pub name: String,
    pub beats: f64,
    /// the pattern's own time signature (bar lines, views); None = the project's
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sig: Option<(u32, u32)>,
    #[serde(default)]
    pub tracks: BTreeMap<String, Vec<Note>>,
}

/// A pattern placed on the song timeline (playlist clip).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub pattern: String,
    /// start, in beats from the song start
    pub beat: f64,
    #[serde(default = "one")]
    pub repeat: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub transpose: i32,
    /// play only these channels of the pattern
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Lane {
    pub target: String,
    /// (beat, value), sorted by beat, linear interpolation
    pub points: Vec<(f64, f32)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub bpm: f64,
    pub sig_num: u32,
    pub sig_den: u32,
    pub sample_rate: u32,
    #[serde(default)]
    pub swing: f32,
    /// tempo map: (beat, bpm) points, linear in between (accelerando); empty = constant `bpm`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tempo: Vec<(f64, f64)>,
    /// time-signature changes: (0-based bar, numerator, denominator), sorted by bar
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meter: Vec<(u32, u32, u32)>,
    /// project-only sounds: designed from a recipe, bounced or imported
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub samples: BTreeMap<String, crate::samples::SampleDef>,
    #[serde(default)]
    pub channels: Vec<Channel>,
    #[serde(default)]
    pub buses: Vec<Bus>,
    #[serde(default)]
    pub master: Master,
    #[serde(default)]
    pub patterns: Vec<Pattern>,
    #[serde(default)]
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub automation: Vec<Lane>,
}

impl Channel {
    /// Drum channels use drum names in notation and are never transposed.
    pub fn is_drums(&self) -> bool {
        let on = |v: &serde_json::Value| v.as_str() == Some("on") || v.as_bool() == Some(true) || v.as_f64() == Some(1.0);
        if self.instrument == "sfz" {
            return match self.params.get("drums") {
                Some(v) => on(v),
                None => self.preset.as_deref().is_some_and(|p| p.ends_with("drum_kit")),
            };
        }
        self.instrument == "drums"
            || self.instrument == "kit"
            || (self.instrument == "soundfont" && self.params.get("bank").and_then(|v| v.as_f64()).map(|b| b as i32) == Some(128))
            || (self.instrument == "soundfont" && self.params.get("bank").is_none() && self.preset.as_deref().is_some_and(|p| p.ends_with("drums") || p == "orchestral_percussion"))
    }
}

impl Project {
    pub fn new(name: &str) -> Self {
        Project {
            name: name.to_string(),
            bpm: 120.0,
            sig_num: 4,
            sig_den: 4,
            sample_rate: 44100,
            swing: 0.0,
            tempo: vec![],
            meter: vec![],
            samples: BTreeMap::new(),
            channels: vec![],
            buses: vec![],
            master: Master::default(),
            patterns: vec![],
            clips: vec![],
            automation: vec![],
        }
    }
    pub fn beats_per_bar(&self) -> f64 {
        self.sig_num as f64 * 4.0 / self.sig_den as f64
    }
    /// (first bar, first beat, beats per bar) of every stretch with one time signature
    fn meter_segments(&self) -> Vec<(f64, f64, f64)> {
        let mut segs = vec![(0.0, 0.0, self.beats_per_bar())];
        for &(bar, n, d) in &self.meter {
            let bpb = n as f64 * 4.0 / d as f64;
            let last = *segs.last().unwrap();
            if bar == 0 {
                segs[0] = (0.0, 0.0, bpb);
            } else {
                segs.push((bar as f64, last.1 + (bar as f64 - last.0) * last.2, bpb));
            }
        }
        segs
    }
    /// Beat at which a (0-based, possibly fractional) bar starts.
    pub fn bar_to_beat(&self, bar: f64) -> f64 {
        if self.meter.is_empty() {
            return bar * self.beats_per_bar();
        }
        let segs = self.meter_segments();
        let s = segs.iter().rev().find(|s| s.0 <= bar + 1e-9).unwrap_or(&segs[0]);
        s.1 + (bar - s.0) * s.2
    }
    /// 0-based fractional bar of a beat.
    pub fn beat_to_bar(&self, beat: f64) -> f64 {
        if self.meter.is_empty() {
            return beat / self.beats_per_bar();
        }
        let segs = self.meter_segments();
        let s = segs.iter().rev().find(|s| s.1 <= beat + 1e-9).unwrap_or(&segs[0]);
        s.0 + (beat - s.1) / s.2
    }
    /// (numerator, denominator) in force at a 0-based bar
    pub fn sig_at_bar(&self, bar: u32) -> (u32, u32) {
        let mut sig = (self.sig_num, self.sig_den);
        for &(b, n, d) in &self.meter {
            if b <= bar {
                sig = (n, d);
            }
        }
        sig
    }
    pub fn channel(&self, name: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| c.name == name)
    }
    pub fn pattern(&self, name: &str) -> Option<&Pattern> {
        self.patterns.iter().find(|p| p.name == name)
    }
    /// song length in beats (end of the last clip)
    pub fn song_beats(&self) -> f64 {
        let mut end = 0.0f64;
        for c in &self.clips {
            if let Some(p) = self.pattern(&c.pattern) {
                end = end.max(c.beat + p.beats * c.repeat as f64);
            }
        }
        end
    }
    /// Seconds from the song start to `beat`, following the tempo map.
    pub fn seconds(&self, beat: f64) -> f64 {
        let t = &self.tempo;
        if t.is_empty() {
            return beat * 60.0 / self.bpm;
        }
        // time spent between beats a..b while the tempo moves linearly from va to vb over a..end
        let span = |a: f64, va: f64, end: f64, vb: f64, b: f64| -> f64 {
            if (vb - va).abs() < 1e-9 || end - a < 1e-9 {
                (b - a) * 60.0 / va
            } else {
                let k = (vb - va) / (end - a);
                60.0 / k * ((va + k * (b - a)) / va).ln()
            }
        };
        let mut secs = beat.min(t[0].0) * 60.0 / t[0].1;
        for w in t.windows(2) {
            if beat <= w[0].0 {
                break;
            }
            secs += span(w[0].0, w[0].1, w[1].0, w[1].1, beat.min(w[1].0));
        }
        let last = t[t.len() - 1];
        if beat > last.0 {
            secs += (beat - last.0) * 60.0 / last.1;
        }
        secs
    }
}
