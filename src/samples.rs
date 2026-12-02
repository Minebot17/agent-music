//! Project-only samples: sounds that belong to one project.
//!
//! A sample is either *designed* from a recipe (layers of oscillators and noise with pitch, level
//! and filter envelopes, then any effect chain) or *bounced* / imported audio, optionally edited
//! (trim, pitch, reverse, fades). Recipes are stored in the project and rendered on demand, always
//! to the same result; bounced audio lives in a folder next to the project file.

use crate::dsp::*;
use crate::project::{FxSpec, Project};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SampleDef {
    /// design recipe (see `design`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe: Option<Value>,
    /// audio file (bounced or imported)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// edits applied after loading: trim, speed, pitch, reverse, fade, gain, normalize
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub ops: Map<String, Value>,
}

pub struct SampleBuf {
    pub rate: f32,
    pub l: Vec<f32>,
    pub r: Vec<f32>,
}

static CACHE: LazyLock<Mutex<HashMap<String, Arc<SampleBuf>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn fnum(o: &Map<String, Value>, k: &str) -> Option<f32> {
    o.get(k).and_then(|v| v.as_f64()).map(|x| x as f32)
}

/// A frequency given in Hz or as a note name ("A2").
fn freq_of(v: &Value) -> Option<f32> {
    match v {
        Value::Number(n) => n.as_f64().map(|x| x as f32).filter(|x| *x > 0.0),
        Value::String(s) => crate::notation::parse_pitch(s).map(|p| midi_to_hz(p as f32)),
        _ => None,
    }
}

pub const RECIPE_HELP: &str = "recipe = {length: seconds, seed?, layers: [{wave: sine|triangle|saw|square|noise|pink, freq: Hz or \"A2\", pitch_from?: Hz/note (drops or rises to freq within pitch_time), pitch_to?: Hz/note (glides there over pitch_time; risers, lasers), pitch_time?, voices?: 1..9, detune?: cents, fm_ratio?, fm_amount?, fm_decay?, delay?, attack?, hold?, decay?: seconds to -60 dB (omit = sustain), sustain?: 0..1, filter?: lp|hp|bp, cutoff?, cutoff_to?, sweep_time?, resonance?: 0..1, level?: 0..2, pan?: -1..1}], drive?: 0..1, fx?: [effects], fade_in?, fade_out?, reverse?, normalize?: peak dBFS (default -1)}";

/// Synthesize a recipe.
pub fn design(recipe: &Value, sr: f32, bpm: f32) -> Result<SampleBuf, String> {
    let o = recipe.as_object().ok_or("recipe must be an object")?;
    let length = fnum(o, "length").unwrap_or(1.0);
    if !(0.01..=60.0).contains(&length) {
        return Err("recipe length must be 0.01..60 seconds".into());
    }
    let n = (length * sr) as usize;
    let layers = o.get("layers").and_then(|v| v.as_array()).ok_or_else(|| format!("recipe needs `layers`. {}", RECIPE_HELP))?;
    if layers.is_empty() || layers.len() > 16 {
        return Err("recipe needs 1..16 layers".into());
    }
    let mut rng = Rng::new(fnum(o, "seed").unwrap_or(1.0) as u32);
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    for (li, lv) in layers.iter().enumerate() {
        let y = lv.as_object().ok_or_else(|| format!("layer {} must be an object", li + 1))?;
        let known = ["wave", "freq", "pitch_from", "pitch_to", "pitch_time", "voices", "detune", "fm_ratio", "fm_amount", "fm_decay", "delay", "attack", "hold", "decay", "sustain", "filter", "cutoff", "cutoff_to", "sweep_time", "resonance", "level", "pan"];
        if let Some(bad) = y.keys().find(|k| !known.contains(&k.as_str())) {
            return Err(format!("layer {}: unknown key '{}'. {}", li + 1, bad, RECIPE_HELP));
        }
        let wave = y.get("wave").and_then(|v| v.as_str()).unwrap_or("sine");
        let wave_id = match wave {
            "sine" => 0,
            "triangle" => 1,
            "saw" => 2,
            "square" => 3,
            "noise" => 4,
            "pink" => 5,
            other => return Err(format!("layer {}: wave '{}' is unknown (sine, triangle, saw, square, noise, pink)", li + 1, other)),
        };
        let f1 = y.get("freq").map(|v| freq_of(v).ok_or_else(|| format!("layer {}: bad freq", li + 1))).transpose()?.unwrap_or(220.0);
        let from = y.get("pitch_from").map(|v| freq_of(v).ok_or_else(|| format!("layer {}: bad pitch_from", li + 1))).transpose()?;
        let to = y.get("pitch_to").map(|v| freq_of(v).ok_or_else(|| format!("layer {}: bad pitch_to", li + 1))).transpose()?;
        let ptime = fnum(y, "pitch_time").unwrap_or(if from.is_some() { 0.05 } else { length }).max(0.001);
        let voices = (fnum(y, "voices").unwrap_or(1.0) as usize).clamp(1, 9);
        let detune = fnum(y, "detune").unwrap_or(0.0);
        let (fm_ratio, fm_amount, fm_decay) = (fnum(y, "fm_ratio").unwrap_or(0.0), fnum(y, "fm_amount").unwrap_or(0.0), fnum(y, "fm_decay").unwrap_or(length));
        let delay = (fnum(y, "delay").unwrap_or(0.0).max(0.0) * sr) as usize;
        let attack = fnum(y, "attack").unwrap_or(0.002).max(0.0002);
        let hold = fnum(y, "hold").unwrap_or(0.0);
        let decay = fnum(y, "decay");
        let sustain = fnum(y, "sustain").unwrap_or(0.0).clamp(0.0, 1.0);
        let ftype = match y.get("filter").and_then(|v| v.as_str()) {
            None => {
                if y.contains_key("cutoff") {
                    1
                } else {
                    0
                }
            }
            Some("lp") => 1,
            Some("hp") => 2,
            Some("bp") => 3,
            Some(other) => return Err(format!("layer {}: filter '{}' is unknown (lp, hp, bp)", li + 1, other)),
        };
        let c0 = fnum(y, "cutoff").unwrap_or(2000.0).clamp(20.0, 20000.0);
        let c1 = fnum(y, "cutoff_to").unwrap_or(c0).clamp(20.0, 20000.0);
        let sweep = fnum(y, "sweep_time").unwrap_or(length).max(0.001);
        let k = 2.0 - 1.9 * fnum(y, "resonance").unwrap_or(0.2).clamp(0.0, 1.0);
        let level = fnum(y, "level").unwrap_or(1.0);
        let (pl, pr) = pan_gains(fnum(y, "pan").unwrap_or(0.0));

        let mut phases: Vec<f32> = (0..voices).map(|v| if v == 0 { 0.0 } else { rng.uni() }).collect();
        let ratios: Vec<f32> = (0..voices).map(|v| if voices == 1 { 1.0 } else { 2f32.powf((v as f32 / (voices - 1) as f32 * 2.0 - 1.0) * detune / 1200.0) }).collect();
        let norm = 1.0 / (voices as f32).sqrt();
        let (mut fm_ph, mut pink) = (0.0f32, [0.0f32; 3]);
        let mut svf = Svf::default();
        let d_coef = decay.map(|d| (-6.9 / (d.max(0.001) * sr)).exp());
        let mut env = 0.0f32;
        let mut g = Svf::g(c0, sr);
        for i in delay..n {
            let t = (i - delay) as f32 / sr;
            // pitch
            let mut f = f1;
            if let Some(fr) = from {
                f *= (fr / f1).powf((-t / (ptime / 3.0)).exp());
            }
            if let Some(tt) = to {
                f *= (tt / f1).powf((t / ptime).min(1.0));
            }
            // level envelope
            if t < attack {
                env = t / attack;
            } else if t < attack + hold {
                env = 1.0;
            } else if let Some(dc) = d_coef {
                env = sustain + (env - sustain) * dc;
            } else {
                env = 1.0;
            }
            let fm = if fm_amount > 0.0 {
                fm_ph = (fm_ph + f * fm_ratio / sr).fract();
                (TAU * fm_ph).sin() * fm_amount * (-3.0 * t / fm_decay.max(0.001)).exp()
            } else {
                0.0
            };
            let mut s = 0.0f32;
            match wave_id {
                4 => s = rng.bi(),
                5 => {
                    // pink-ish noise: three one-pole filters over white noise
                    let w = rng.bi();
                    pink[0] = 0.99765 * pink[0] + w * 0.0990460;
                    pink[1] = 0.96300 * pink[1] + w * 0.2965164;
                    pink[2] = 0.57000 * pink[2] + w * 1.0526913;
                    s = (pink[0] + pink[1] + pink[2] + w * 0.1848) * 0.25;
                }
                _ => {
                    for v in 0..voices {
                        let dt = (f * ratios[v] / sr).min(0.45);
                        let ph = (phases[v] + fm / TAU).rem_euclid(1.0);
                        s += match wave_id {
                            0 => (TAU * ph).sin(),
                            1 => 1.0 - 4.0 * (ph - 0.5).abs(),
                            2 => 2.0 * ph - 1.0 - poly_blep(ph, dt),
                            _ => (if ph < 0.5 { 1.0 } else { -1.0 }) + poly_blep(ph, dt) - poly_blep((ph + 0.5).fract(), dt),
                        };
                        phases[v] = (phases[v] + dt).fract();
                    }
                    s *= norm;
                }
            }
            if ftype != 0 {
                if i % 16 == 0 {
                    g = Svf::g(c0 * (c1 / c0).powf((t / sweep).min(1.0)), sr);
                }
                let (lo, bp, hp) = svf.tick(s, g, k);
                s = match ftype {
                    1 => lo,
                    2 => hp,
                    _ => bp,
                };
            }
            let y = s * env * level;
            l[i] += y * pl;
            r[i] += y * pr;
        }
    }
    let drive = fnum(o, "drive").unwrap_or(0.0).clamp(0.0, 1.0);
    if drive > 0.0 {
        let g = 1.0 + drive * 8.0;
        let norm = 1.0 / fast_tanh(g).max(0.3);
        for x in l.iter_mut().chain(r.iter_mut()) {
            *x = fast_tanh(*x * g) * norm;
        }
    }
    if let Some(fx) = o.get("fx") {
        let specs: Vec<FxSpec> = crate::tools::parse_fx_list(fx)?;
        for s in &specs {
            let kind = crate::fx::kind(&s.kind).ok_or("unknown fx in recipe")?;
            let vals = kind.resolve(s.preset.as_deref(), &s.params)?;
            if kind.name == "sidechain" {
                return Err("a recipe cannot use the sidechain effect".into());
            }
            let mut f = crate::fx::make(kind.name, sr, bpm, s.file.as_deref())?;
            f.set_params(&vals);
            let mut pos = 0usize;
            while pos < n {
                let m = (n - pos).min(256);
                f.process(&mut l[pos..pos + m], &mut r[pos..pos + m], pos as u64);
                pos += m;
            }
        }
    }
    let mut buf = SampleBuf { rate: sr, l, r };
    let mut ops = Map::new();
    let fade_out = fnum(o, "fade_out").unwrap_or((length * 0.05).min(0.03));
    ops.insert("fade".into(), json!([fnum(o, "fade_in").unwrap_or(0.0), fade_out]));
    if o.get("reverse").and_then(|v| v.as_bool()) == Some(true) {
        ops.insert("reverse".into(), json!(true));
    }
    ops.insert("normalize".into(), json!(fnum(o, "normalize").unwrap_or(-1.0)));
    edit(&mut buf, &ops)?;
    Ok(buf)
}

pub const OPS_HELP: &str = "trim: [start_s, end_s] | speed: x (2 = twice as fast and an octave up) | pitch: semitones (changes the length too) | reverse: true | fade: [in_s, out_s] | gain: dB | normalize: peak dBFS";

/// Apply edits in a fixed order: trim, speed / pitch, reverse, fade, gain, normalize.
pub fn edit(b: &mut SampleBuf, ops: &Map<String, Value>) -> Result<(), String> {
    for k in ops.keys() {
        if !["trim", "speed", "pitch", "reverse", "fade", "gain", "normalize"].contains(&k.as_str()) {
            return Err(format!("unknown edit '{}'. Edits: {}", k, OPS_HELP));
        }
    }
    let pair = |k: &str| -> Option<(f32, f32)> {
        let a = ops.get(k)?.as_array()?;
        Some((a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32))
    };
    if let Some((a, e)) = pair("trim") {
        let (a, e) = (((a.max(0.0) * b.rate) as usize).min(b.l.len()), ((e * b.rate) as usize).min(b.l.len()));
        if e > a + 8 {
            b.l = b.l[a..e].to_vec();
            b.r = b.r[a..e].to_vec();
        } else {
            return Err("trim: end must be after start (seconds)".into());
        }
    }
    let mut ratio = ops.get("speed").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
    if let Some(semis) = ops.get("pitch").and_then(|v| v.as_f64()) {
        ratio *= 2f32.powf(semis as f32 / 12.0);
    }
    if !(0.05..=20.0).contains(&ratio) {
        return Err("speed / pitch out of range".into());
    }
    if (ratio - 1.0).abs() > 1e-4 && b.l.len() > 4 {
        let n = (b.l.len() as f32 / ratio) as usize;
        let rs = |x: &[f32]| -> Vec<f32> {
            (0..n)
                .map(|i| {
                    let p = i as f32 * ratio;
                    let k = (p as usize).min(x.len() - 2);
                    x[k] + (x[k + 1] - x[k]) * (p - k as f32)
                })
                .collect()
        };
        b.l = rs(&b.l);
        b.r = rs(&b.r);
    }
    if ops.get("reverse").and_then(|v| v.as_bool()) == Some(true) {
        b.l.reverse();
        b.r.reverse();
    }
    if let Some((fi, fo)) = pair("fade") {
        let n = b.l.len();
        let (fi, fo) = (((fi.max(0.0) * b.rate) as usize).min(n), ((fo.max(0.0) * b.rate) as usize).min(n));
        for i in 0..fi {
            let g = i as f32 / fi as f32;
            b.l[i] *= g;
            b.r[i] *= g;
        }
        for i in 0..fo {
            let g = i as f32 / fo as f32;
            b.l[n - 1 - i] *= g;
            b.r[n - 1 - i] *= g;
        }
    }
    if let Some(db) = ops.get("gain").and_then(|v| v.as_f64()) {
        let g = db_to_lin(db as f32);
        for x in b.l.iter_mut().chain(b.r.iter_mut()) {
            *x *= g;
        }
    }
    if let Some(db) = ops.get("normalize").and_then(|v| v.as_f64()) {
        let peak = b.l.iter().chain(b.r.iter()).fold(0.0f32, |m, x| m.max(x.abs()));
        if peak > 1e-6 {
            let g = db_to_lin(db as f32) / peak;
            for x in b.l.iter_mut().chain(b.r.iter_mut()) {
                *x *= g;
            }
        }
    }
    Ok(())
}

/// The audio of a project sample (rendered or loaded once, then cached).
pub fn get(p: &Project, name: &str, sr: f32) -> Result<Arc<SampleBuf>, String> {
    let def = p.samples.get(name).ok_or_else(|| {
        format!(
            "no project sample '{}'. Project samples: {} (create one with music_sample)",
            name,
            if p.samples.is_empty() { "(none)".to_string() } else { p.samples.keys().cloned().collect::<Vec<_>>().join(", ") }
        )
    })?;
    let stamp = def.file.as_ref().and_then(|f| std::fs::metadata(f).ok()).and_then(|m| m.modified().ok()).map(|t| format!("{:?}", t)).unwrap_or_default();
    let key = format!("{}|{}|{}|{}", serde_json::to_string(def).unwrap_or_default(), sr, p.bpm, stamp);
    if let Some(b) = CACHE.lock().unwrap().get(&key) {
        return Ok(b.clone());
    }
    let mut buf = match (&def.recipe, &def.file) {
        (Some(r), _) => design(r, sr, p.bpm as f32)?,
        (None, Some(f)) => {
            let (rate, l, r) = crate::inst::sfz::read_audio(std::path::Path::new(f)).map_err(|e| format!("sample '{}': {}", name, e))?;
            SampleBuf { rate, l, r }
        }
        _ => return Err(format!("sample '{}' has neither a recipe nor a file", name)),
    };
    edit(&mut buf, &def.ops)?;
    if buf.l.len() < 8 {
        return Err(format!("sample '{}' is empty", name));
    }
    let buf = Arc::new(buf);
    let mut cache = CACHE.lock().unwrap();
    if cache.len() > 256 {
        cache.clear();
    }
    cache.insert(key, buf.clone());
    Ok(buf)
}

/// Where an audio file named by a channel or a tool call lives: as given, or under ./sounds.
pub fn find_file(name: &str) -> Result<std::path::PathBuf, String> {
    let direct = std::path::PathBuf::from(name);
    if direct.is_file() {
        return Ok(direct);
    }
    for dir in crate::inst::sfz::sounds_dirs() {
        let p = dir.join(name);
        if p.is_file() {
            return Ok(p);
        }
    }
    Err(format!("'{}' is neither a project sample nor an audio file (WAV / FLAC; relative paths are also looked up in ./sounds)", name))
}

/// A project sample by name, or an audio file.
pub fn resolve(p: &Project, name: &str, sr: f32) -> Result<Arc<SampleBuf>, String> {
    if p.samples.contains_key(name) {
        return get(p, name, sr);
    }
    let path = find_file(name).map_err(|e| {
        if p.samples.is_empty() {
            e
        } else {
            format!("{}. Project samples: {}", e, p.samples.keys().cloned().collect::<Vec<_>>().join(", "))
        }
    })?;
    let stamp = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok()).map(|t| format!("{:?}", t)).unwrap_or_default();
    let key = format!("file|{}|{}", path.display(), stamp);
    if let Some(b) = CACHE.lock().unwrap().get(&key) {
        return Ok(b.clone());
    }
    let (rate, l, r) = crate::inst::sfz::read_audio(&path)?;
    if l.len() < 8 {
        return Err(format!("{} is empty", path.display()));
    }
    let buf = Arc::new(SampleBuf { rate, l, r });
    CACHE.lock().unwrap().insert(key, buf.clone());
    Ok(buf)
}

/// Short description of a sample for the agent: length, level, where its energy sits.
pub fn describe(b: &SampleBuf) -> Value {
    let n = b.l.len().max(1);
    let peak = b.l.iter().chain(b.r.iter()).fold(0.0f32, |m, x| m.max(x.abs()));
    let rms = ((b.l.iter().chain(b.r.iter()).map(|x| x * x).sum::<f32>() / (2 * n) as f32) as f32).sqrt();
    // spectral centroid of the first 0.37 s and the time until 90 % of the energy has passed
    let m = 16384.min(n.next_power_of_two() / 2).max(256);
    let mut re: Vec<f32> = (0..m).map(|i| if i < n { (b.l[i] + b.r[i]) * 0.5 * (0.5 - 0.5 * (TAU * i as f32 / m as f32).cos()) } else { 0.0 }).collect();
    let mut im = vec![0.0f32; m];
    fft(&mut re, &mut im);
    let (mut num, mut den) = (0.0f64, 1e-12f64);
    for k in 1..m / 2 {
        let e = (re[k] * re[k] + im[k] * im[k]) as f64;
        num += e * (k as f64 * b.rate as f64 / m as f64);
        den += e;
    }
    let total: f64 = b.l.iter().zip(b.r.iter()).map(|(a, c)| (a * a + c * c) as f64).sum();
    let mut acc = 0.0f64;
    let mut t90 = n;
    for i in 0..n {
        acc += (b.l[i] * b.l[i] + b.r[i] * b.r[i]) as f64;
        if acc >= total * 0.9 {
            t90 = i;
            break;
        }
    }
    json!({
        "length_s": (n as f64 / b.rate as f64 * 1000.0).round() / 1000.0,
        "peak_db": (lin_to_db(peak) as f64 * 10.0).round() / 10.0,
        "rms_db": (lin_to_db(rms) as f64 * 10.0).round() / 10.0,
        "centroid_hz": (num / den).round(),
        "energy_90pct_at_s": (t90 as f64 / b.rate as f64 * 1000.0).round() / 1000.0,
    })
}
