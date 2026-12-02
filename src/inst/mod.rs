//! Instruments ("generators"). `soundfont` plays recorded instruments from a .sf2 bank and loads
//! only the samples of the notes that are played; the others are synthesized procedurally and
//! cost kilobytes of RAM.

pub mod drums;
pub mod fm;
pub mod granular;
pub mod guitar;
pub mod piano;
pub mod sampler;
pub mod sfz;
pub mod soundfont;
pub mod synth;
pub mod wavetable;

use crate::params::Kind;
use crate::project::{Channel, Project};

pub struct NoteEv {
    pub pitch: i32,
    pub vel: f32,
    /// gate length in samples
    pub len: usize,
    /// palm mute / muted articulation
    pub mute: bool,
    /// start this many semitones away and glide to pitch
    pub slide: f32,
    /// vibrato depth, cents
    pub vib: f32,
    /// 1 crescendo, -1 diminuendo
    pub shape: i8,
}

/// Per-note expression (slide-in, delayed vibrato, swell), advanced once per control tick.
#[derive(Clone, Copy)]
pub struct Expr {
    slide: f32,
    slide_step: f32,
    vib: f32,
    vib_ph: f32,
    vib_inc: f32,
    vib_wait: u32,
    vib_amt: f32,
    vib_fade: f32,
    gain: f32,
    gain_step: f32,
}

impl Default for Expr {
    fn default() -> Self {
        Expr { slide: 0.0, slide_step: 0.0, vib: 0.0, vib_ph: 0.0, vib_inc: 0.0, vib_wait: 0, vib_amt: 0.0, vib_fade: 0.0, gain: 1.0, gain_step: 0.0 }
    }
}

impl Expr {
    /// `ctl` = samples between two calls of `tick`
    pub fn new(ev: &NoteEv, sr: f32, ctl: usize) -> Expr {
        let tick = ctl as f32 / sr;
        let len = (ev.len as f32 / sr).max(0.02);
        let slide_time = (len * 0.3).clamp(0.04, 0.16);
        let ramp = (len / tick).max(1.0);
        Expr {
            slide: ev.slide,
            slide_step: -ev.slide / (slide_time / tick).max(1.0),
            vib: ev.vib,
            vib_ph: 0.0,
            vib_inc: 5.6 * tick,
            vib_wait: ((len * 0.25).clamp(0.04, 0.25) / tick) as u32,
            vib_amt: 0.0,
            vib_fade: tick / 0.2,
            gain: match ev.shape {
                1 => 0.3,
                _ => 1.0,
            },
            gain_step: match ev.shape {
                1 => 0.7 / ramp,
                -1 => -0.7 / ramp,
                _ => 0.0,
            },
        }
    }
    #[inline]
    pub fn active(&self) -> bool {
        self.slide != 0.0 || self.vib != 0.0 || self.gain_step != 0.0
    }
    /// (pitch ratio, gain) for the next control period
    #[inline]
    pub fn tick(&mut self) -> (f64, f32) {
        if self.slide != 0.0 {
            let next = self.slide + self.slide_step;
            self.slide = if next * self.slide <= 0.0 { 0.0 } else { next };
        }
        let mut cents = self.slide * 100.0;
        if self.vib != 0.0 {
            if self.vib_wait > 0 {
                self.vib_wait -= 1;
            } else {
                self.vib_amt = (self.vib_amt + self.vib_fade).min(1.0);
                self.vib_ph = (self.vib_ph + self.vib_inc).fract();
                cents += self.vib * self.vib_amt * (std::f32::consts::TAU * self.vib_ph).sin();
            }
        }
        if self.gain_step != 0.0 {
            self.gain = (self.gain + self.gain_step).clamp(0.3, 1.0);
        }
        (2f64.powf(cents as f64 / 1200.0), self.gain)
    }
}

pub trait Instrument: Send {
    fn set_params(&mut self, v: &[f32]);
    fn note_on(&mut self, ev: &NoteEv);
    /// ADD the next `l.len()` samples into the (zeroed) buffers.
    fn render(&mut self, l: &mut [f32], r: &mut [f32]);
}

pub static KINDS: &[&Kind] = &[
    &sfz::KIND,
    &soundfont::KIND,
    &synth::KIND,
    &fm::KIND,
    &wavetable::KIND,
    &granular::KIND,
    &sampler::KIND,
    &sampler::KIT_KIND,
    &guitar::KIND,
    &drums::KIND,
    &piano::KIND,
];

pub fn kind(name: &str) -> Option<&'static Kind> {
    KINDS.iter().copied().find(|k| k.name.eq_ignore_ascii_case(name))
}

pub fn names() -> String {
    KINDS.iter().map(|k| k.name).collect::<Vec<_>>().join(", ")
}

/// Build the instrument of a channel. `p` supplies project samples.
pub fn make(kind: &str, sr: f32, seed: u32, c: &Channel, p: &Project, vals: &[f32]) -> Result<Box<dyn Instrument>, String> {
    let sample = c.sample.as_deref();
    let sound = || -> Result<std::sync::Arc<crate::samples::SampleBuf>, String> {
        let name = sample.ok_or_else(|| format!("{} needs `sample`: the name of a project sample (music_sample) or an audio file", kind))?;
        crate::samples::resolve(p, name, sr)
    };
    Ok(match kind.to_ascii_lowercase().as_str() {
        "synth" => Box::new(synth::Synth::new(sr, seed)),
        "fm" => Box::new(fm::Fm::new(sr, seed)),
        "wavetable" => Box::new(wavetable::Wavetable::new(sr, seed)),
        "granular" => Box::new(granular::Granular::new(sr, seed, sound()?)),
        "guitar" => Box::new(guitar::Guitar::new(sr, seed)),
        "drums" => Box::new(drums::Drums::new(sr, seed)),
        "piano" => Box::new(piano::Piano::new(sr, seed)),
        "sampler" => Box::new(sampler::Sampler::new(sr, sound()?)),
        "kit" => Box::new(sampler::Kit::new(p, &c.kit, sr, seed)?),
        "soundfont" => Box::new(soundfont::Soundfont::new(sr, seed, sample, vals)?),
        "sfz" => Box::new(sfz::Sfz::new(sr, seed, sample, vals)?),
        other => return Err(format!("unknown instrument '{}'. Instruments: {}", other, names())),
    })
}
