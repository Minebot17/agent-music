//! Tool handlers: everything an agent can do to one project.

use crate::analyze::Analyzer;
use crate::dsp::Rng;
use crate::notation::{self, pitch_name};
use crate::project::*;
use crate::render::{self, RenderOpts};
use crate::wav::WavWriter;
use crate::{fx, inst};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub type Args = Map<String, Value>;

pub struct State {
    pub id: String,
    pub proj: Project,
    pub undo: Vec<Project>,
    pub redo: Vec<Project>,
    pub path: Option<String>,
    pub closed: bool,
}

impl State {
    pub fn new(id: String, proj: Project, path: Option<String>) -> Self {
        State { id, proj, undo: vec![], redo: vec![], path, closed: false }
    }
}

// ---------------------------------------------------------------- argument helpers

fn s<'a>(a: &'a Args, k: &str) -> Option<&'a str> {
    a.get(k).and_then(|v| v.as_str())
}
fn req<'a>(a: &'a Args, k: &str) -> Result<&'a str, String> {
    s(a, k).ok_or_else(|| format!("missing required argument '{}'", k))
}
fn num(a: &Args, k: &str) -> Option<f64> {
    a.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
}
fn flag(a: &Args, k: &str) -> Option<bool> {
    a.get(k).and_then(|v| v.as_bool().or_else(|| v.as_str().map(|s| s == "true" || s == "on")))
}
fn str_list(a: &Args, k: &str) -> Option<Vec<String>> {
    match a.get(k)? {
        Value::String(s) => Some(s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()),
        Value::Array(v) => Some(v.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()),
        _ => None,
    }
}
fn check_name(n: &str, what: &str) -> Result<(), String> {
    if n.is_empty() || n == "master" || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(format!("{} name '{}' is invalid: use letters, digits, _ and - (and not 'master')", what, n));
    }
    Ok(())
}
fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}
fn names<T>(v: &[T], f: impl Fn(&T) -> &str) -> String {
    let l: Vec<&str> = v.iter().map(f).collect();
    if l.is_empty() {
        "(none)".into()
    } else {
        l.join(", ")
    }
}

pub fn parse_time_sig(v: &str) -> Result<(u32, u32), String> {
    let (a, b) = v.split_once('/').ok_or("time_signature must look like '4/4'")?;
    let (a, b): (u32, u32) = (a.trim().parse().map_err(|_| "bad time_signature")?, b.trim().parse().map_err(|_| "bad time_signature")?);
    if a == 0 || a > 32 || !matches!(b, 1 | 2 | 4 | 8 | 16) {
        return Err("time_signature: numerator 1..32, denominator 1, 2, 4, 8 or 16".into());
    }
    Ok((a, b))
}

/// Shared by create and set.
pub fn apply_settings(p: &mut Project, a: &Args) -> Result<(), String> {
    if let Some(n) = s(a, "name") {
        p.name = n.to_string();
    }
    if let Some(b) = num(a, "bpm") {
        if !(20.0..=400.0).contains(&b) {
            return Err("bpm must be 20..400".into());
        }
        p.bpm = b;
    }
    if let Some(ts) = s(a, "time_signature") {
        let (n, d) = parse_time_sig(ts)?;
        p.sig_num = n;
        p.sig_den = d;
    }
    if let Some(sr) = num(a, "sample_rate") {
        let sr = sr as u32;
        if !matches!(sr, 22050 | 32000 | 44100 | 48000 | 88200 | 96000) {
            return Err("sample_rate must be 22050, 32000, 44100, 48000, 88200 or 96000".into());
        }
        p.sample_rate = sr;
    }
    if let Some(v) = a.get("meter_map").or_else(|| a.get("time_signatures")) {
        let pts = v.as_array().ok_or("meter_map must be [[bar, \"3/4\"], ...] (bars are 1-based; [] removes it)")?;
        let mut map: Vec<(u32, u32, u32)> = Vec::new();
        for pt in pts {
            let pair = pt.as_array().filter(|x| x.len() == 2).ok_or("each meter_map point is [bar, \"n/d\"]")?;
            let bar = pair[0].as_f64().filter(|b| *b >= 1.0 && b.fract() == 0.0).ok_or("meter_map: bar must be a whole number, 1-based")? as u32 - 1;
            let (n, d) = parse_time_sig(pair[1].as_str().ok_or("meter_map: the time signature must be a string like \"3/4\"")?)?;
            if map.last().is_some_and(|l| l.0 >= bar) {
                return Err("meter_map points must be in bar order".into());
            }
            map.push((bar, n, d));
        }
        if let Some(&(0, n, d)) = map.first() {
            // a change at bar 1 is the project's time signature
            p.sig_num = n;
            p.sig_den = d;
            map.remove(0);
        }
        p.meter = map;
    }
    if let Some(v) = a.get("tempo_map") {
        let pts = v.as_array().ok_or("tempo_map must be [[bar, bpm], ...] (bars are 1-based, linear between points; [] removes it)")?;
        let mut map: Vec<(f64, f64)> = Vec::new();
        for pt in pts {
            let pair = pt.as_array().filter(|x| x.len() == 2).ok_or("each tempo_map point is [bar, bpm]")?;
            let (bar, bpm) = (pair[0].as_f64().ok_or("bar must be a number")?, pair[1].as_f64().ok_or("bpm must be a number")?);
            if bar < 1.0 || !(20.0..=400.0).contains(&bpm) {
                return Err("tempo_map: bar is 1-based and bpm must be 20..400".into());
            }
            if map.last().is_some_and(|l| p.bar_to_beat(bar - 1.0) < l.0) {
                return Err("tempo_map points must be in bar order (for a sudden change put two points 0.01 bar apart)".into());
            }
            map.push((p.bar_to_beat(bar - 1.0), bpm));
        }
        if let Some(first) = map.first() {
            // tempo-synced effects (delay, duck) follow the first tempo
            p.bpm = first.1;
        }
        p.tempo = map;
    }
    if let Some(sw) = num(a, "swing") {
        if !(0.0..=1.0).contains(&sw) {
            return Err("swing must be 0..1 (1 = full triplet swing on 16ths)".into());
        }
        p.swing = sw as f32;
    }
    Ok(())
}

// ---------------------------------------------------------------- fx specs

fn parse_fx(v: &Value) -> Result<FxSpec, String> {
    let mut spec = FxSpec { kind: String::new(), preset: None, params: BTreeMap::new(), bypass: false, file: None, source: None };
    match v {
        Value::String(st) => {
            let (k, p) = match st.split_once(':') {
                Some((k, p)) => (k, Some(p.to_string())),
                None => (st.as_str(), None),
            };
            spec.kind = k.trim().to_ascii_lowercase();
            spec.preset = p;
        }
        Value::Object(o) => {
            for (k, val) in o {
                match k.as_str() {
                    "kind" | "fx" => {
                        let st = val.as_str().ok_or("fx kind must be a string")?;
                        match st.split_once(':') {
                            Some((k, p)) => {
                                spec.kind = k.trim().to_ascii_lowercase();
                                spec.preset = Some(p.to_string());
                            }
                            None => spec.kind = st.trim().to_ascii_lowercase(),
                        }
                    }
                    "preset" => spec.preset = val.as_str().map(|x| x.to_string()),
                    "bypass" => spec.bypass = val.as_bool().unwrap_or(false),
                    "file" | "ir" => spec.file = val.as_str().map(|x| x.to_string()),
                    "source" | "key" => spec.source = val.as_str().map(|x| x.to_string()),
                    "params" => {
                        for (pk, pv) in val.as_object().ok_or("fx params must be an object")? {
                            spec.params.insert(pk.clone(), pv.clone());
                        }
                    }
                    _ => {
                        spec.params.insert(k.clone(), val.clone());
                    }
                }
            }
        }
        _ => return Err("fx must be \"kind\", \"kind:preset\" or {kind, preset?, <param>: value...}".into()),
    }
    let kind = fx::kind(&spec.kind)
        .ok_or_else(|| format!("unknown fx '{}'. Effects: {}", spec.kind, fx::kinds().iter().map(|k| k.name).collect::<Vec<_>>().join(", ")))?;
    spec.kind = kind.name.to_string();
    kind.resolve(spec.preset.as_deref(), &spec.params)?;
    if kind.name == "convolver" {
        let file = spec.file.as_deref().ok_or("convolver needs file=<impulse response WAV/FLAC> (music_mixer catalog fx=convolver lists installed ones)")?;
        crate::conv::resolve(file)?;
    }
    if kind.name == "sidechain" && spec.source.is_none() {
        return Err("sidechain needs source=<channel name> (the channel that ducks this strip, usually the kick or the drums)".into());
    }
    Ok(spec)
}

pub fn parse_fx_list(v: &Value) -> Result<Vec<FxSpec>, String> {
    match v {
        Value::Array(items) => items.iter().map(parse_fx).collect(),
        other => Ok(vec![parse_fx(other)?]),
    }
}

fn fx_label(f: &FxSpec) -> String {
    let mut st = f.kind.clone();
    if let Some(p) = &f.preset {
        st.push(':');
        st.push_str(p);
    }
    if let Some(x) = &f.file {
        st.push_str(&format!("<{}>", x));
    }
    if let Some(x) = &f.source {
        st.push_str(&format!("<-{}", x));
    }
    if !f.params.is_empty() {
        let kv: Vec<String> = f.params.iter().map(|(k, v)| format!("{}={}", k, v.to_string().trim_matches('"'))).collect();
        st.push_str(&format!("{{{}}}", kv.join(" ")));
    }
    if f.bypass {
        st.push_str(" (bypassed)");
    }
    st
}

fn fx_chain(fxs: &[FxSpec]) -> String {
    fxs.iter().enumerate().map(|(i, f)| format!("{}.{}", i + 1, fx_label(f))).collect::<Vec<_>>().join("  ")
}

fn parse_sends(p: &Project, v: &Value) -> Result<Vec<SendSpec>, String> {
    let o = v.as_object().ok_or("sends must be an object {bus_name: level_dB}")?;
    let mut out = Vec::new();
    for (bus, lvl) in o {
        if !p.buses.iter().any(|b| &b.name == bus) {
            return Err(format!("send: bus '{}' does not exist. Buses: {} (create with music_mixer action=add_bus)", bus, names(&p.buses, |b| &b.name)));
        }
        if lvl.is_null() {
            continue;
        }
        let db = lvl.as_f64().ok_or("send level must be a number in dB")? as f32;
        if !(-90.0..=12.0).contains(&db) {
            return Err("send level must be -90..12 dB".into());
        }
        out.push(SendSpec { bus: bus.clone(), db });
    }
    Ok(out)
}

fn vol_pan(a: &Args, volume: &mut f32, pan: &mut f32) -> Result<(), String> {
    if let Some(v) = num(a, "volume") {
        if !(-90.0..=24.0).contains(&v) {
            return Err("volume is in dB: -90..24 (0 = unity)".into());
        }
        *volume = v as f32;
    }
    if let Some(v) = num(a, "pan") {
        if !(-1.0..=1.0).contains(&v) {
            return Err("pan must be -1 (left) .. 1 (right)".into());
        }
        *pan = v as f32;
    }
    Ok(())
}

// ---------------------------------------------------------------- dispatch

pub fn handle(st: &mut State, tool: &str, a: &Args) -> Result<Value, String> {
    let before = st.proj.clone();
    let res = match tool {
        "music_project" => project_tool(st, a),
        "music_channel" => channel_tool(&mut st.proj, a),
        "music_mixer" => mixer_tool(&mut st.proj, a),
        "music_pattern" => pattern_tool(&mut st.proj, a),
        "music_song" => song_tool(&mut st.proj, a),
        "music_automation" => automation_tool(&mut st.proj, a),
        "music_sample" => sample_tool(st, a),
        "music_render" => render_tool(st, a, true),
        "music_analyze" => render_tool(st, a, false),
        other => Err(format!("unknown tool '{}'", other)),
    };
    match res {
        Err(e) => {
            st.proj = before;
            Err(e)
        }
        Ok(v) => {
            let is_history = tool == "music_project" && matches!(s(a, "action"), Some("undo") | Some("redo"));
            if !is_history && serde_json::to_string(&before).ok() != serde_json::to_string(&st.proj).ok() {
                st.undo.push(before);
                if st.undo.len() > 64 {
                    st.undo.remove(0);
                }
                st.redo.clear();
            }
            Ok(v)
        }
    }
}

// ---------------------------------------------------------------- project

pub fn info(st: &State) -> Value {
    let p = &st.proj;
    let beats = p.song_beats();
    let channels: Vec<String> = p
        .channels
        .iter()
        .map(|c| {
            let mut line = format!("{}: {}", c.name, c.instrument);
            if let Some(pr) = &c.preset {
                line.push_str(&format!("/{}", pr));
            }
            if let Some(sm) = c.sample.as_deref().filter(|_| matches!(c.instrument.as_str(), "sampler" | "granular")) {
                line.push_str(&format!("<{}>", sm));
            }
            if !c.kit.is_empty() {
                line.push_str(&format!("<{}>", c.kit.iter().map(|(k, v)| format!("{}={}", k, v.as_str().map(|x| x.to_string()).unwrap_or_else(|| v.to_string()))).collect::<Vec<_>>().join(" ")));
            }
            if !c.params.is_empty() {
                let kv: Vec<String> = c.params.iter().map(|(k, v)| format!("{}={}", k, v.to_string().trim_matches('"'))).collect();
                line.push_str(&format!("{{{}}}", kv.join(" ")));
            }
            line.push_str(&format!("  vol {} dB  pan {}", c.volume, c.pan));
            if c.mute {
                line.push_str("  MUTED");
            }
            if c.solo {
                line.push_str("  SOLO");
            }
            if !c.fx.is_empty() {
                line.push_str(&format!("  fx[{}]", fx_chain(&c.fx)));
            }
            if !c.sends.is_empty() {
                line.push_str(&format!("  sends[{}]", c.sends.iter().map(|x| format!("{} {} dB", x.bus, x.db)).collect::<Vec<_>>().join(", ")));
            }
            line.push_str(&format!("  -> {}", c.output.as_deref().unwrap_or("master")));
            line
        })
        .collect();
    let buses: Vec<String> = p
        .buses
        .iter()
        .map(|b| format!("{}: vol {} dB  pan {}{}  fx[{}]  -> {}", b.name, b.volume, b.pan, if b.mute { "  MUTED" } else { "" }, fx_chain(&b.fx), b.output.as_deref().unwrap_or("master")))
        .collect();
    let patterns: Vec<String> = p
        .patterns
        .iter()
        .map(|pt| {
            let tr: Vec<String> = pt.tracks.iter().map(|(k, v)| format!("{} {}", k, v.len())).collect();
            format!("{}: {} - notes: {}", pt.name, pat_len(p, pt), if tr.is_empty() { "(empty)".into() } else { tr.join(", ") })
        })
        .collect();
    let samples: Vec<String> = p.samples.iter().map(|(k, d)| format!("{}: {}", k, sample_origin(d))).collect();
    json!({
        "project_id": st.id,
        "name": p.name,
        "bpm": p.bpm,
        "tempo_map": p.tempo.iter().map(|(b, v)| format!("bar {}: {} bpm", r2(p.beat_to_bar(*b) + 1.0), v)).collect::<Vec<_>>(),
        "time_signature": format!("{}/{}", p.sig_num, p.sig_den),
        "meter_map": p.meter.iter().map(|(b, n, d)| format!("bar {}: {}/{}", b + 1, n, d)).collect::<Vec<_>>(),
        "samples": samples,
        "sample_rate": p.sample_rate,
        "swing": p.swing,
        "bars": r2(p.beat_to_bar(beats)),
        "length_s": r2(p.seconds(beats)),
        "channels": channels,
        "buses": buses,
        "master": format!("vol {} dB  fx[{}]", p.master.volume, fx_chain(&p.master.fx)),
        "patterns": patterns,
        "song": clip_lines(p),
        "automation": p.automation.iter().map(|l| format!("{} ({} points)", l.target, l.points.len())).collect::<Vec<_>>(),
        "saved_to": st.path,
        "undo_steps": st.undo.len(),
    })
}

fn project_tool(st: &mut State, a: &Args) -> Result<Value, String> {
    match s(a, "action").unwrap_or("info") {
        "info" | "get" | "state" => Ok(info(st)),
        "set" => {
            apply_settings(&mut st.proj, a)?;
            Ok(json!({"ok": true, "bpm": st.proj.bpm, "time_signature": format!("{}/{}", st.proj.sig_num, st.proj.sig_den), "swing": st.proj.swing, "sample_rate": st.proj.sample_rate, "name": st.proj.name}))
        }
        "save" => {
            let path = s(a, "path").map(|x| x.to_string()).or_else(|| st.path.clone()).ok_or("save needs `path` (e.g. song.amusic)")?;
            if let Some(parent) = std::path::Path::new(&path).parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
            }
            let txt = serde_json::to_string(&st.proj).map_err(|e| e.to_string())?;
            std::fs::write(&path, txt).map_err(|e| format!("cannot write {}: {}", path, e))?;
            st.path = Some(path.clone());
            Ok(json!({"saved": abs_path(&path)}))
        }
        "undo" => {
            let prev = st.undo.pop().ok_or("nothing to undo")?;
            st.redo.push(std::mem::replace(&mut st.proj, prev));
            Ok(json!({"ok": true, "undo_steps_left": st.undo.len()}))
        }
        "redo" => {
            let next = st.redo.pop().ok_or("nothing to redo")?;
            st.undo.push(std::mem::replace(&mut st.proj, next));
            Ok(json!({"ok": true, "redo_steps_left": st.redo.len()}))
        }
        "close" => {
            st.closed = true;
            Ok(json!({"closed": st.id}))
        }
        "export_midi" => {
            let path = req(a, "path")?;
            if !path.to_ascii_lowercase().ends_with(".mid") && !path.to_ascii_lowercase().ends_with(".midi") {
                return Err("path must end with .mid".into());
            }
            let (bytes, report) = crate::midi::export(&st.proj);
            if let Some(parent) = std::path::Path::new(path).parent().filter(|x| !x.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(path, bytes).map_err(|e| format!("cannot write {}: {}", path, e))?;
            Ok(json!({"midi": abs_path(path), "tracks": report, "note": "notes, tempo and time signatures; sounds, effects, slides and automation are not part of a MIDI file"}))
        }
        other => Err(format!("music_project: unknown action '{}'. Actions: create, open, import_midi, list, info, set, save, export_midi, undo, redo, close", other)),
    }
}

pub fn abs_path(p: &str) -> String {
    std::path::absolute(p).map(|x| x.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| p.to_string())
}

// ---------------------------------------------------------------- channels

pub fn instrument_catalog(a: &Args) -> Result<Value, String> {
    match s(a, "instrument") {
        Some(n) => {
            let k = inst::kind(n).ok_or_else(|| format!("unknown instrument '{}'", n))?;
            let mut d = k.describe();
            if k.name == "sfz" {
                // which libraries are installed, and what the named one contains
                let libs = inst::sfz::installed();
                d["installed"] = json!(if libs.is_empty() { vec!["(none: put .sfz libraries into ./sounds)".to_string()] } else { libs });
                if let Some(sample) = s(a, "sample") {
                    let path = inst::sfz::resolve_path(Some(sample))?;
                    let f = inst::sfz::SfzFile::open(&path)?;
                    d["library"] = json!(abs_path(&path.to_string_lossy()));
                    d["contents"] = json!(f.summary);
                    let keys = f.keys();
                    if !keys.is_empty() && keys.len() <= 40 {
                        d["single_keys"] = json!(keys
                            .iter()
                            .map(|k| match inst::drums::drum_by_note(*k) {
                                Some(dr) => format!("{} {} ({} on a drums channel)", k, notation::pitch_name(*k), dr.name),
                                None => format!("{} {}", k, notation::pitch_name(*k)),
                            })
                            .collect::<Vec<_>>()
                            .join(", "));
                    }
                } else {
                    d["hint"] = json!("pass sample=<one of installed> to see what a library contains");
                }
            }
            if k.name == "soundfont" {
                // what the bank on disk actually contains
                match inst::soundfont::resolve_path(s(a, "sample")).and_then(|p| inst::soundfont::SfFile::open(&p).map(|f| (p, f))) {
                    Ok((path, sf)) => {
                        let all = sf.list(s(a, "search"));
                        d["bank_file"] = json!(abs_path(&path));
                        d["bank_presets"] = json!(format!("{} presets{} as bank:program name - use patch=\"<name>\" or params bank/program", all.len(), if s(a, "search").is_some() { " matching" } else { "" }));
                        d["bank_list"] = json!(all.join(" | "));
                    }
                    Err(e) => d["bank_file"] = json!(format!("NOT AVAILABLE: {}", e)),
                }
            }
            Ok(json!({ k.name: d }))
        }
        None => {
            let mut m = Map::new();
            for k in inst::KINDS {
                m.insert(k.name.to_string(), json!({"doc": k.doc, "presets": k.presets.iter().map(|p| p.0).collect::<Vec<_>>()}));
            }
            m.insert("_".into(), json!("pass instrument=<name> for the full parameter list"));
            Ok(Value::Object(m))
        }
    }
}

pub fn fx_catalog(a: &Args) -> Result<Value, String> {
    match s(a, "fx").or_else(|| s(a, "kind")) {
        Some(n) => {
            let k = fx::kind(n).ok_or_else(|| format!("unknown fx '{}'", n))?;
            let mut d = k.describe();
            if k.name == "convolver" {
                let irs = crate::conv::installed();
                d["installed_impulses"] = json!(if irs.is_empty() { vec!["(none: put WAV/FLAC impulse responses into sounds/impulses)".to_string()] } else { irs });
            }
            Ok(json!({ k.name: d }))
        }
        None => {
            let mut m = Map::new();
            for k in fx::kinds() {
                m.insert(
                    k.name.to_string(),
                    json!({"doc": k.doc, "presets": k.presets.iter().map(|p| p.0).collect::<Vec<_>>(), "params": k.params.iter().map(|p| p.name).collect::<Vec<_>>().join(" ")}),
                );
            }
            m.insert("_".into(), json!("pass fx=<name> for ranges and defaults"));
            Ok(Value::Object(m))
        }
    }
}

fn channel_fields(p: &Project, c: &mut Channel, a: &Args) -> Result<(), String> {
    if let Some(i) = s(a, "instrument") {
        let k = inst::kind(i).ok_or_else(|| format!("unknown instrument '{}'. Instruments: {}", i, inst::names()))?;
        if c.instrument != k.name {
            c.instrument = k.name.to_string();
            c.preset = None;
            c.params.clear();
            if k.name != "kit" {
                c.kit.clear();
            }
        }
    }
    if let Some(v) = a.get("preset") {
        c.preset = v.as_str().map(|x| x.to_string());
        // a new preset replaces earlier overrides unless params are given in the same call
        c.params.clear();
    }
    if let Some(v) = a.get("params") {
        for (k, val) in v.as_object().ok_or("params must be an object {name: value}")? {
            if val.is_null() {
                c.params.remove(k);
            } else {
                c.params.insert(k.clone(), val.clone());
            }
        }
    }
    if let Some(v) = s(a, "sample") {
        c.sample = Some(v.to_string());
    }
    let kind = inst::kind(&c.instrument).unwrap();
    if kind.name == "soundfont" {
        let path = inst::soundfont::resolve_path(c.sample.as_deref())?;
        let sf = inst::soundfont::SfFile::open(&path)?;
        if let Some(name) = s(a, "patch") {
            // pick the sound by name
            let (bank, program, _) = sf.find(name)?;
            c.params.insert("bank".into(), json!(bank));
            c.params.insert("program".into(), json!(program));
        }
        let vals = kind.resolve(c.preset.as_deref(), &c.params)?;
        for (what, prog) in [("program", vals[1]), ("mute_program", vals[5])] {
            if prog >= 0.0 && sf.preset_name(vals[0] as u16, prog as u16).is_none() {
                let near = sf.list(None).into_iter().filter(|l| l.starts_with(&format!("{}:", vals[0] as u16))).collect::<Vec<_>>();
                return Err(format!("{} has no preset bank {} {} {}. Bank {} has: {}", path, vals[0], what, prog, vals[0], near.join(" | ")));
            }
        }
    } else if a.contains_key("patch") {
        return Err("patch=<name> selects a SoundFont preset; it needs instrument=soundfont".into());
    }
    if kind.name == "sfz" {
        let path = inst::sfz::resolve_path(c.sample.as_deref())?;
        inst::sfz::SfzFile::open(&path)?;
    }
    kind.resolve(c.preset.as_deref(), &c.params)?;
    if matches!(kind.name, "sampler" | "granular") {
        let name = c.sample.as_deref().ok_or_else(|| format!("{} needs `sample`: the name of a project sample (music_sample) or an audio file", kind.name))?;
        if !p.samples.contains_key(name) {
            crate::samples::find_file(name).map_err(|e| format!("{}. Project samples: {}", e, if p.samples.is_empty() { "(none)".to_string() } else { p.samples.keys().cloned().collect::<Vec<_>>().join(", ") }))?;
        }
    }
    if let Some(v) = a.get("kit") {
        let o = v.as_object().ok_or("kit must be an object {drum name or note: sample name | {sample, gain, pan, tune, choke}}")?;
        if kind.name != "kit" {
            return Err("`kit` needs instrument=kit".into());
        }
        for (k, val) in o {
            if val.is_null() {
                c.kit.remove(k);
            } else {
                c.kit.insert(k.clone(), val.clone());
            }
        }
    }
    if kind.name == "kit" {
        inst::sampler::kit_entries(p, &c.kit)?;
    }
    vol_pan(a, &mut c.volume, &mut c.pan)?;
    if let Some(v) = flag(a, "mute") {
        c.mute = v;
    }
    if let Some(v) = flag(a, "solo") {
        c.solo = v;
    }
    if let Some(v) = a.get("fx") {
        c.fx = parse_fx_list(v)?;
    }
    if let Some(v) = a.get("sends") {
        c.sends = parse_sends(p, v)?;
    }
    if let Some(v) = a.get("output") {
        match v.as_str() {
            None | Some("master") => c.output = None,
            Some(b) => {
                if !p.buses.iter().any(|x| x.name == b) {
                    return Err(format!("output: bus '{}' does not exist. Buses: {}", b, names(&p.buses, |b| &b.name)));
                }
                c.output = Some(b.to_string());
            }
        }
    }
    Ok(())
}

fn channel_tool(p: &mut Project, a: &Args) -> Result<Value, String> {
    match s(a, "action").unwrap_or("list") {
        "add" => {
            let name = req(a, "name")?;
            check_name(name, "channel")?;
            if p.channels.iter().any(|c| c.name == name) || p.buses.iter().any(|b| b.name == name) {
                return Err(format!("a channel or bus named '{}' already exists (use action=set to change it)", name));
            }
            let instrument = req(a, "instrument")?;
            let k = inst::kind(instrument).ok_or_else(|| format!("unknown instrument '{}'. Instruments: {}", instrument, inst::names()))?;
            let mut c = Channel {
                name: name.to_string(), instrument: k.name.to_string(), preset: None, params: BTreeMap::new(), sample: None, kit: BTreeMap::new(),
                volume: 0.0, pan: 0.0, mute: false, solo: false, fx: vec![], sends: vec![], output: None,
            };
            channel_fields(p, &mut c, a)?;
            p.channels.push(c);
            Ok(json!({"added": name, "channels": names(&p.channels, |c| &c.name)}))
        }
        "set" => {
            let name = req(a, "name")?;
            let i = p.channels.iter().position(|c| c.name == name).ok_or_else(|| format!("no channel '{}'. Channels: {}", name, names(&p.channels, |c| &c.name)))?;
            let mut c = p.channels[i].clone();
            channel_fields(p, &mut c, a)?;
            if let Some(nn) = s(a, "new_name") {
                check_name(nn, "channel")?;
                if p.channels.iter().any(|x| x.name == nn) || p.buses.iter().any(|b| b.name == nn) {
                    return Err(format!("name '{}' is taken", nn));
                }
                for pt in p.patterns.iter_mut() {
                    if let Some(t) = pt.tracks.remove(name) {
                        pt.tracks.insert(nn.to_string(), t);
                    }
                }
                for cl in p.clips.iter_mut() {
                    if let Some(chs) = cl.channels.as_mut() {
                        for x in chs.iter_mut().filter(|x| *x == name) {
                            *x = nn.to_string();
                        }
                    }
                }
                let prefix = format!("{}.", name);
                for l in p.automation.iter_mut() {
                    if let Some(rest) = l.target.strip_prefix(&prefix) {
                        l.target = format!("{}.{}", nn, rest);
                    }
                }
                c.name = nn.to_string();
            }
            p.channels[i] = c;
            Ok(json!({"ok": true}))
        }
        "remove" => {
            let name = req(a, "name")?;
            let i = p.channels.iter().position(|c| c.name == name).ok_or_else(|| format!("no channel '{}'", name))?;
            p.channels.remove(i);
            for pt in p.patterns.iter_mut() {
                pt.tracks.remove(name);
            }
            let prefix = format!("{}.", name);
            p.automation.retain(|l| !l.target.starts_with(&prefix));
            Ok(json!({"removed": name}))
        }
        "list" => Ok(json!(p.channels.iter().map(|c| format!("{}: {}{}", c.name, c.instrument, c.preset.as_ref().map(|x| format!("/{}", x)).unwrap_or_default())).collect::<Vec<_>>())),
        "catalog" => instrument_catalog(a),
        other => Err(format!("music_channel: unknown action '{}'. Actions: add, set, remove, list, catalog", other)),
    }
}

// ---------------------------------------------------------------- mixer

enum StripRef {
    Chan(usize),
    Bus(usize),
    Master,
}

fn find_strip(p: &Project, name: &str) -> Result<StripRef, String> {
    if name == "master" {
        return Ok(StripRef::Master);
    }
    if let Some(i) = p.channels.iter().position(|c| c.name == name) {
        return Ok(StripRef::Chan(i));
    }
    if let Some(i) = p.buses.iter().position(|b| b.name == name) {
        return Ok(StripRef::Bus(i));
    }
    Err(format!("no strip '{}'. Channels: {}. Buses: {}. Or 'master'.", name, names(&p.channels, |c| &c.name), names(&p.buses, |b| &b.name)))
}

fn strip_fx<'a>(p: &'a mut Project, r: &StripRef) -> &'a mut Vec<FxSpec> {
    match r {
        StripRef::Chan(i) => &mut p.channels[*i].fx,
        StripRef::Bus(i) => &mut p.buses[*i].fx,
        StripRef::Master => &mut p.master.fx,
    }
}

fn fx_index(fxs: &[FxSpec], a: &Args) -> Result<usize, String> {
    if let Some(i) = num(a, "index") {
        let i = i as usize;
        if i == 0 || i > fxs.len() {
            return Err(format!("fx index {} out of range (strip has {} fx; index is 1-based)", i, fxs.len()));
        }
        return Ok(i - 1);
    }
    let kind = s(a, "fx").or_else(|| s(a, "kind")).ok_or("say which fx: `index` (1-based) or `fx` (kind name)")?;
    let kind = kind.split(':').next().unwrap();
    fxs.iter().position(|f| f.kind.eq_ignore_ascii_case(kind)).ok_or_else(|| format!("strip has no '{}' fx. Chain: {}", kind, fx_chain(fxs)))
}

fn mixer_tool(p: &mut Project, a: &Args) -> Result<Value, String> {
    match s(a, "action").unwrap_or("get") {
        "get" => Ok(json!({
            "channels": p.channels.iter().map(|c| format!("{}: vol {} dB pan {}{}{} fx[{}]{} -> {}", c.name, c.volume, c.pan,
                if c.mute { " MUTED" } else { "" }, if c.solo { " SOLO" } else { "" }, fx_chain(&c.fx),
                if c.sends.is_empty() { String::new() } else { format!(" sends[{}]", c.sends.iter().map(|x| format!("{} {} dB", x.bus, x.db)).collect::<Vec<_>>().join(", ")) },
                c.output.as_deref().unwrap_or("master"))).collect::<Vec<_>>(),
            "buses": p.buses.iter().map(|b| format!("{}: vol {} dB pan {}{} fx[{}] -> {}", b.name, b.volume, b.pan, if b.mute { " MUTED" } else { "" }, fx_chain(&b.fx), b.output.as_deref().unwrap_or("master"))).collect::<Vec<_>>(),
            "master": format!("vol {} dB fx[{}]", p.master.volume, fx_chain(&p.master.fx)),
        })),
        "set" => {
            let strips: Vec<String> = match a.get("strip") {
                Some(Value::Array(_)) | Some(Value::String(_)) => str_list(a, "strip").unwrap(),
                _ => return Err("missing `strip` (channel, bus or 'master'; a list sets several at once)".into()),
            };
            for name in &strips {
                match find_strip(p, name)? {
                    StripRef::Chan(i) => {
                        let mut c = p.channels[i].clone();
                        vol_pan(a, &mut c.volume, &mut c.pan)?;
                        if let Some(v) = flag(a, "mute") {
                            c.mute = v;
                        }
                        if let Some(v) = flag(a, "solo") {
                            c.solo = v;
                        }
                        if let Some(v) = a.get("sends") {
                            // merge: null removes a send
                            let new = parse_sends(p, v)?;
                            let removed: Vec<&String> = v.as_object().unwrap().iter().filter(|(_, l)| l.is_null()).map(|(k, _)| k).collect();
                            c.sends.retain(|x| !removed.contains(&&x.bus) && !new.iter().any(|n| n.bus == x.bus));
                            c.sends.extend(new);
                        }
                        if let Some(v) = a.get("output") {
                            match v.as_str() {
                                None | Some("master") => c.output = None,
                                Some(b) => {
                                    if !p.buses.iter().any(|x| x.name == b) {
                                        return Err(format!("output: bus '{}' does not exist", b));
                                    }
                                    c.output = Some(b.to_string());
                                }
                            }
                        }
                        p.channels[i] = c;
                    }
                    StripRef::Bus(i) => {
                        let out = bus_output(p, a, &p.buses[i].name)?;
                        let b = &mut p.buses[i];
                        vol_pan(a, &mut b.volume, &mut b.pan)?;
                        if let Some(v) = flag(a, "mute") {
                            b.mute = v;
                        }
                        if let Some(o) = out {
                            b.output = o;
                            render::bus_routing(p)?;
                        }
                    }
                    StripRef::Master => {
                        let mut pan = 0.0;
                        vol_pan(a, &mut p.master.volume, &mut pan)?;
                    }
                }
            }
            Ok(json!({"ok": true, "strips": strips}))
        }
        "add_bus" => {
            let name = req(a, "name")?;
            check_name(name, "bus")?;
            if p.channels.iter().any(|c| c.name == name) || p.buses.iter().any(|b| b.name == name) {
                return Err(format!("a channel or bus named '{}' already exists", name));
            }
            let mut b = Bus { name: name.to_string(), volume: 0.0, pan: 0.0, mute: false, fx: vec![], output: None };
            if let Some(o) = bus_output(p, a, name)? {
                b.output = o;
            }
            vol_pan(a, &mut b.volume, &mut b.pan)?;
            if let Some(v) = a.get("fx") {
                b.fx = parse_fx_list(v)?;
            }
            p.buses.push(b);
            Ok(json!({"added_bus": name, "hint": "feed it with music_mixer action=set strip=<channel> sends={<bus>: dB} or channel output=<bus>"}))
        }
        "remove_bus" => {
            let name = req(a, "name")?;
            let i = p.buses.iter().position(|b| b.name == name).ok_or_else(|| format!("no bus '{}'", name))?;
            p.buses.remove(i);
            for c in p.channels.iter_mut() {
                c.sends.retain(|x| x.bus != name);
                if c.output.as_deref() == Some(name) {
                    c.output = None;
                }
            }
            for b in p.buses.iter_mut() {
                if b.output.as_deref() == Some(name) {
                    b.output = None;
                }
            }
            let prefix = format!("{}.", name);
            let send = format!(".send.{}", name);
            p.automation.retain(|l| !l.target.starts_with(&prefix) && !l.target.ends_with(&send));
            Ok(json!({"removed_bus": name}))
        }
        "add_fx" => {
            let r = find_strip(p, req(a, "strip")?)?;
            let spec_v = match a.get("fx") {
                Some(Value::Object(o)) => Value::Object(o.clone()),
                Some(Value::String(k)) => {
                    let mut o = Map::new();
                    o.insert("kind".into(), json!(k));
                    if let Some(pr) = a.get("preset") {
                        o.insert("preset".into(), pr.clone());
                    }
                    if let Some(pp) = a.get("params") {
                        o.insert("params".into(), pp.clone());
                    }
                    Value::Object(o)
                }
                Some(Value::Array(items)) => {
                    let list = items.iter().map(parse_fx).collect::<Result<Vec<_>, _>>()?;
                    let fxs = strip_fx(p, &r);
                    fxs.extend(list);
                    return Ok(json!({"chain": fx_chain(fxs)}));
                }
                _ => return Err("add_fx needs `fx`: \"kind\", \"kind:preset\", {kind, ...params} or a list of those".into()),
            };
            let spec = parse_fx(&spec_v)?;
            let fxs = strip_fx(p, &r);
            let at = match num(a, "index") {
                Some(i) => (i as usize).clamp(1, fxs.len() + 1) - 1,
                None => fxs.len(),
            };
            fxs.insert(at, spec);
            Ok(json!({"chain": fx_chain(fxs)}))
        }
        "set_fx" => {
            let r = find_strip(p, req(a, "strip")?)?;
            let fxs = strip_fx(p, &r);
            let i = fx_index(fxs, a)?;
            let mut f = fxs[i].clone();
            if let Some(pr) = a.get("preset") {
                f.preset = pr.as_str().map(|x| x.to_string());
                f.params.clear();
            }
            if let Some(pp) = a.get("params") {
                for (k, v) in pp.as_object().ok_or("params must be an object")? {
                    if v.is_null() {
                        f.params.remove(k);
                    } else {
                        f.params.insert(k.clone(), v.clone());
                    }
                }
            }
            if let Some(b) = flag(a, "bypass") {
                f.bypass = b;
            }
            fx::kind(&f.kind).unwrap().resolve(f.preset.as_deref(), &f.params)?;
            fxs[i] = f;
            Ok(json!({"chain": fx_chain(fxs)}))
        }
        "remove_fx" => {
            let r = find_strip(p, req(a, "strip")?)?;
            let fxs = strip_fx(p, &r);
            let i = fx_index(fxs, a)?;
            fxs.remove(i);
            Ok(json!({"chain": fx_chain(fxs)}))
        }
        "catalog" => fx_catalog(a),
        other => Err(format!("music_mixer: unknown action '{}'. Actions: get, set, add_bus, remove_bus, add_fx, set_fx, remove_fx, catalog", other)),
    }
}

/// `output` argument of a bus: None = not given, Some(None) = master.
fn bus_output(p: &Project, a: &Args, bus: &str) -> Result<Option<Option<String>>, String> {
    match a.get("output") {
        None => Ok(None),
        Some(v) => match v.as_str() {
            None | Some("master") => Ok(Some(None)),
            Some(o) if o == bus => Err(format!("bus '{}' cannot play into itself", bus)),
            Some(o) => {
                if !p.buses.iter().any(|x| x.name == o) {
                    return Err(format!("output: bus '{}' does not exist. Buses: {}", o, names(&p.buses, |b| &b.name)));
                }
                Ok(Some(Some(o.to_string())))
            }
        },
    }
}

// ---------------------------------------------------------------- patterns

/// Beats per bar inside a pattern (its own time signature, or the project's).
fn pat_bpb(p: &Project, pt: &Pattern) -> f64 {
    match pt.sig {
        Some((n, d)) => n as f64 * 4.0 / d as f64,
        None => p.beats_per_bar(),
    }
}

fn pat_len(p: &Project, pt: &Pattern) -> String {
    match pt.sig {
        Some((n, d)) => format!("{} bars of {}/{}", r2(pt.beats / pat_bpb(p, pt)), n, d),
        None => format!("{} bars", r2(pt.beats / pat_bpb(p, pt))),
    }
}

fn sample_origin(d: &crate::samples::SampleDef) -> String {
    let mut st = match (&d.recipe, &d.file) {
        (Some(r), _) => format!("designed ({} layers, {} s)", r.get("layers").and_then(|l| l.as_array()).map(|l| l.len()).unwrap_or(0), r.get("length").and_then(|l| l.as_f64()).unwrap_or(1.0)),
        (None, Some(f)) => format!("audio {}", f),
        _ => "empty".into(),
    };
    if !d.ops.is_empty() {
        st.push_str(&format!(" + edits {}", Value::Object(d.ops.clone())));
    }
    st
}

fn is_drums(p: &Project, ch: &str) -> bool {
    p.channel(ch).map(|c| c.is_drums()).unwrap_or(false)
}

fn pattern_index(p: &Project, name: &str) -> Result<usize, String> {
    p.patterns.iter().position(|x| x.name == name).ok_or_else(|| format!("no pattern '{}'. Patterns: {}", name, names(&p.patterns, |x| &x.name)))
}

fn pattern_tool(p: &mut Project, a: &Args) -> Result<Value, String> {
    match s(a, "action").unwrap_or("list") {
        "set" | "add" | "write" => {
            let name = req(a, "name")?;
            check_name(name, "pattern")?;
            // the pattern's own time signature: given now, or kept from before
            let new_sig = match a.get("time_signature") {
                Some(Value::String(ts)) => Some(Some(parse_time_sig(ts)?).filter(|sg| *sg != (p.sig_num, p.sig_den))),
                Some(Value::Null) => Some(None),
                Some(_) => return Err("time_signature must be a string like \"3/4\" (null = the project's)".into()),
                None => None,
            };
            let sig = new_sig.unwrap_or_else(|| p.pattern(name).and_then(|x| x.sig));
            let bpb = match sig {
                Some((n, d)) => n as f64 * 4.0 / d as f64,
                None => p.beats_per_bar(),
            };
            let explicit = num(a, "bars").map(|b| b * bpb).or(num(a, "beats"));
            if let Some(b) = explicit {
                if !(b > 0.0 && b <= 4096.0) {
                    return Err("pattern length must be positive".into());
                }
            }
            let add_mode = s(a, "action") == Some("add") || s(a, "mode") == Some("add");
            let existing = p.patterns.iter().position(|x| x.name == name);
            let fill = explicit.or(existing.map(|i| p.patterns[i].beats));
            let empty = Map::new();
            let tracks = match a.get("tracks") {
                Some(Value::Object(o)) => o,
                None => &empty,
                _ => return Err("tracks must be an object {channel: notation}".into()),
            };
            let mut parsed: Vec<(String, Option<notation::Parsed>)> = Vec::new();
            let mut longest = 0.0f64;
            for (ch, spec) in tracks {
                if p.channel(ch).is_none() {
                    return Err(format!("tracks: no channel '{}'. Channels: {}", ch, names(&p.channels, |c| &c.name)));
                }
                let dr = is_drums(p, ch);
                let res = match spec {
                    Value::Null => None,
                    Value::String(src) => Some(notation::parse_melody(src, bpb, dr).map_err(|e| format!("track '{}': {}", ch, e))?),
                    Value::Object(o) => Some(notation::parse_steps(o, fill, dr).map_err(|e| format!("track '{}': {}", ch, e))?),
                    Value::Array(items)
                        if !items.is_empty() && items.iter().all(|x| x.is_string() || x.as_object().is_some_and(|o| !o.contains_key("t") && !o.contains_key("p"))) =>
                    {
                        let mut all = notation::Parsed { notes: vec![], beats: 0.0, warnings: vec![] };
                        for (vi, it) in items.iter().enumerate() {
                            let one = match it {
                                Value::String(src) => notation::parse_melody(src, bpb, dr),
                                Value::Object(o) => notation::parse_steps(o, fill, dr),
                                _ => unreachable!(),
                            }
                            .map_err(|e| format!("track '{}' voice {}: {}", ch, vi + 1, e))?;
                            all.notes.extend(one.notes);
                            all.beats = all.beats.max(one.beats);
                            all.warnings.extend(one.warnings.into_iter().map(|w| format!("voice {}: {}", vi + 1, w)));
                        }
                        Some(all)
                    }
                    Value::Array(items) => Some(notation::parse_raw(items, dr).map_err(|e| format!("track '{}': {}", ch, e))?),
                    _ => return Err(format!("track '{}': expected a melody string, a step object, a list of notes, or null to clear", ch)),
                };
                if let Some(r) = &res {
                    longest = longest.max(r.beats);
                }
                parsed.push((ch.clone(), res));
            }
            let beats = match (explicit, existing) {
                (Some(b), _) => b,
                (None, Some(i)) => p.patterns[i].beats,
                (None, None) => ((longest / bpb - 1e-9).ceil().max(1.0)) * bpb,
            };
            let idx = match existing {
                Some(i) => i,
                None => {
                    p.patterns.push(Pattern { name: name.to_string(), beats, sig, tracks: BTreeMap::new() });
                    p.patterns.len() - 1
                }
            };
            p.patterns[idx].beats = beats;
            p.patterns[idx].sig = sig;
            let mut report = Vec::new();
            let mut warnings = Vec::new();
            for (ch, res) in parsed {
                match res {
                    None => {
                        p.patterns[idx].tracks.remove(&ch);
                        report.push(format!("{}: cleared", ch));
                    }
                    Some(r) => {
                        let late = r.notes.iter().filter(|n| n.t >= beats - 1e-9).count();
                        if late > 0 {
                            warnings.push(format!("{}: {} notes start after the pattern end ({} beats) and will not play - make the pattern longer (bars=) or fix the durations", ch, late, beats));
                        } else if r.beats < beats - 1e-6 && r.beats > 0.0 {
                            warnings.push(format!("{}: notation covers {} of {} beats; the rest of the pattern is silent", ch, r2(r.beats), beats));
                        }
                        warnings.extend(r.warnings.iter().map(|w| format!("{}: {}", ch, w)));
                        report.push(format!("{}: {} notes, {} beats", ch, r.notes.len(), r2(r.beats)));
                        let tr = p.patterns[idx].tracks.entry(ch).or_default();
                        if !add_mode {
                            tr.clear();
                        }
                        tr.extend(r.notes);
                        tr.sort_by(|x, y| x.t.partial_cmp(&y.t).unwrap().then(x.p.cmp(&y.p)));
                    }
                }
            }
            let mut out = json!({"pattern": name, "bars": r2(beats / bpb), "beats": beats, "tracks": report});
            if !warnings.is_empty() {
                out["warnings"] = json!(warnings);
            }
            Ok(out)
        }
        "list" => Ok(json!(p
            .patterns
            .iter()
            .map(|pt| format!("{}: {} - {}", pt.name, pat_len(p, pt), pt.tracks.iter().map(|(k, v)| format!("{} {}", k, v.len())).collect::<Vec<_>>().join(", ")))
            .collect::<Vec<_>>())),
        "get" => {
            let pt = &p.patterns[pattern_index(p, req(a, "name")?)?];
            let only = s(a, "channel");
            let mut tracks = Map::new();
            for (ch, notes) in &pt.tracks {
                if only.is_some_and(|o| o != ch) {
                    continue;
                }
                let dr = is_drums(p, ch);
                let rows: Vec<Value> = notes
                    .iter()
                    .map(|n| {
                        let name = if dr { inst::drums::drum_by_note(n.p).map(|d| d.name.to_string()).unwrap_or(n.p.to_string()) } else { pitch_name(n.p) };
                        let mut row = vec![json!(r2(n.t)), json!(name), json!(r2(n.len)), json!((n.vel * 127.0).round() as i32)];
                        let mut flags = String::new();
                        if n.mute {
                            flags.push('m');
                        }
                        if n.slide != 0.0 {
                            flags.push_str(&format!("^{}", n.slide));
                        }
                        if n.vib != 0.0 {
                            flags.push_str(&format!("&{}", n.vib));
                        }
                        match n.shape {
                            1 => flags.push('<'),
                            -1 => flags.push('>'),
                            _ => {}
                        }
                        if !flags.is_empty() {
                            row.push(json!(flags));
                        }
                        Value::Array(row)
                    })
                    .collect();
                tracks.insert(ch.clone(), Value::Array(rows));
            }
            Ok(json!({"pattern": pt.name, "beats": pt.beats, "format": "[start_beat, pitch, length_beats, velocity, 'm' if palm-muted]", "tracks": tracks}))
        }
        "view" => {
            let pt = &p.patterns[pattern_index(p, req(a, "name")?)?];
            Ok(Value::String(pattern_view(p, pt, s(a, "channel"), num(a, "grid"))))
        }
        "copy" => {
            let i = pattern_index(p, req(a, "name")?)?;
            let to = req(a, "to")?;
            check_name(to, "pattern")?;
            if p.patterns.iter().any(|x| x.name == to) {
                return Err(format!("pattern '{}' already exists", to));
            }
            let mut np = p.patterns[i].clone();
            np.name = to.to_string();
            if let Some(chs) = str_list(a, "channels") {
                np.tracks.retain(|k, _| chs.contains(k));
            }
            p.patterns.push(np);
            let last = p.patterns.len() - 1;
            transform(p, last, a)?;
            Ok(json!({"copied_to": to}))
        }
        "transform" => {
            let i = pattern_index(p, req(a, "name")?)?;
            let n = transform(p, i, a)?;
            Ok(json!({"ok": true, "notes_changed": n, "beats": p.patterns[i].beats}))
        }
        "clear" => {
            let i = pattern_index(p, req(a, "name")?)?;
            match s(a, "channel") {
                Some(ch) => {
                    p.patterns[i].tracks.remove(ch);
                }
                None => p.patterns[i].tracks.clear(),
            }
            Ok(json!({"ok": true}))
        }
        "remove" => {
            let name = req(a, "name")?;
            let i = pattern_index(p, name)?;
            p.patterns.remove(i);
            let before = p.clips.len();
            p.clips.retain(|c| c.pattern != name);
            Ok(json!({"removed": name, "song_clips_removed": before - p.clips.len()}))
        }
        "modifiers" => Ok(json!({"transform": "transpose, shift, velocity, length, stretch, quantize, humanize_timing, humanize_velocity, seed", "modifiers": crate::modify::HELP, "step_rows": "\"E(5,16)\" or \"E(3,8,2)\" writes a Euclidean rhythm (hits, steps, rotation)", "note_flags": "^-2 slide in from 2 semitones below, &35 vibrato in cents, < crescendo, > diminuendo"})),
        other => Err(format!("music_pattern: unknown action '{}'. Actions: set, add, get, view, list, copy, transform, modifiers, clear, remove", other)),
    }
}

fn transform(p: &mut Project, idx: usize, a: &Args) -> Result<usize, String> {
    let only = str_list(a, "channels").or_else(|| s(a, "channel").map(|c| vec![c.to_string()]));
    let transpose = num(a, "transpose").unwrap_or(0.0) as i32;
    let shift = num(a, "shift").unwrap_or(0.0);
    let velocity = num(a, "velocity").unwrap_or(1.0) as f32;
    let length = num(a, "length").unwrap_or(1.0);
    let stretch = num(a, "stretch").unwrap_or(1.0);
    let quantize = num(a, "quantize");
    let h_time = num(a, "humanize_timing").unwrap_or(0.0);
    let h_vel = num(a, "humanize_velocity").unwrap_or(0.0) as f32;
    if stretch <= 0.0 || length <= 0.0 {
        return Err("stretch and length must be > 0".into());
    }
    let mut rng = Rng::new(num(a, "seed").unwrap_or(1.0) as u32 + idx as u32);
    let drums: Vec<String> = p.channels.iter().filter(|c| c.is_drums()).map(|c| c.name.clone()).collect();
    let bpb = pat_bpb(p, &p.patterns[idx]);
    let pt = &mut p.patterns[idx];
    if stretch != 1.0 && only.is_none() {
        pt.beats *= stretch;
    }
    let beats = pt.beats;
    let mut changed = 0;
    for (ch, notes) in pt.tracks.iter_mut() {
        if only.as_ref().is_some_and(|o| !o.contains(ch)) {
            continue;
        }
        let dr = drums.contains(ch);
        for n in notes.iter_mut() {
            if !dr {
                n.p = (n.p + transpose).clamp(0, 127);
            }
            n.t = n.t * stretch + shift;
            n.len *= stretch * length;
            if let Some(q) = quantize {
                if q > 0.0 {
                    n.t = (n.t / q).round() * q;
                }
            }
            if h_time > 0.0 {
                n.t += rng.bi() as f64 * h_time;
            }
            n.t = n.t.max(0.0).min((beats - 0.001).max(0.0));
            n.vel = (n.vel * velocity * (1.0 + rng.bi() * h_vel)).clamp(0.02, 1.0);
        }
        crate::modify::apply(notes, a, bpb, beats, &mut rng, dr)?;
        notes.retain(|n| n.t < beats && n.len > 0.0);
        changed += notes.len();
        notes.sort_by(|x, y| x.t.partial_cmp(&y.t).unwrap().then(x.p.cmp(&y.p)));
    }
    Ok(changed)
}

fn pattern_view(p: &Project, pt: &Pattern, only: Option<&str>, grid: Option<f64>) -> String {
    let bpb = pat_bpb(p, pt);
    let mut grid = grid.filter(|g| *g > 0.0).unwrap_or(0.25);
    while pt.beats / grid > 192.0 {
        grid *= 2.0;
    }
    let cols = (pt.beats / grid).round().max(1.0) as usize;
    let per_beat = (1.0 / grid).round().max(1.0) as usize;
    let per_bar = (bpb / grid).round().max(1.0) as usize;
    let mut out = format!("pattern '{}': {} bars ({} beats), 1 column = {} beat\n", pt.name, r2(pt.beats / bpb), pt.beats, grid);
    let framed = |cells: &[char]| -> String {
        let mut st = String::new();
        for (i, c) in cells.iter().enumerate() {
            if i % per_bar == 0 {
                st.push('|');
            }
            st.push(*c);
        }
        st.push('|');
        st
    };
    let mut ruler = vec![' '; cols];
    for c in (0..cols).step_by(per_beat) {
        let beat_in_bar = (c % per_bar) / per_beat + 1;
        ruler[c] = char::from_digit((beat_in_bar % 10) as u32, 10).unwrap();
    }
    for (ch, notes) in &pt.tracks {
        if only.is_some_and(|o| o != ch) {
            continue;
        }
        let dr = is_drums(p, ch);
        out.push_str(&format!("\n[{}] {} notes\n{:>10} {}\n", ch, notes.len(), "beat", framed(&ruler)));
        let mut pitches: Vec<i32> = notes.iter().map(|n| n.p).collect();
        pitches.sort();
        pitches.dedup();
        pitches.reverse();
        for pitch in pitches {
            let mut row = vec!['.'; cols];
            for n in notes.iter().filter(|n| n.p == pitch) {
                let c0 = (n.t / grid + 1e-6).floor() as usize;
                if c0 >= cols {
                    continue;
                }
                if dr {
                    row[c0] = if n.vel > 0.9 { 'X' } else if n.vel < 0.55 { 'o' } else { 'x' };
                } else {
                    let c1 = (((n.t + n.len) / grid - 1e-6).ceil() as usize).clamp(c0 + 1, cols);
                    for c in c0..c1 {
                        row[c] = '=';
                    }
                    row[c0] = if n.mute { 'm' } else { '#' };
                }
            }
            let label = if dr { inst::drums::drum_by_note(pitch).map(|d| d.name.to_string()).unwrap_or(pitch.to_string()) } else { pitch_name(pitch) };
            out.push_str(&format!("{:>10} {}\n", label, framed(&row)));
        }
    }
    out.push_str("\n# note start, m palm-muted start, = sustain; drums: X accent, x hit, o ghost");
    out
}

// ---------------------------------------------------------------- song

fn clip_lines(p: &Project) -> Vec<String> {
    let mut clips: Vec<&Clip> = p.clips.iter().collect();
    clips.sort_by(|x, y| x.beat.partial_cmp(&y.beat).unwrap());
    clips
        .iter()
        .map(|c| {
            let len = p.pattern(&c.pattern).map(|x| x.beats).unwrap_or(0.0) * c.repeat as f64;
            let mut st = format!("bar {}-{}: {}", r2(p.beat_to_bar(c.beat) + 1.0), r2(p.beat_to_bar(c.beat + len)), c.pattern);
            if c.repeat > 1 {
                st.push_str(&format!(" x{}", c.repeat));
            }
            if c.transpose != 0 {
                st.push_str(&format!(" transpose {:+}", c.transpose));
            }
            if let Some(ch) = &c.channels {
                st.push_str(&format!(" only[{}]", ch.join(",")));
            }
            st
        })
        .collect()
}

fn song_view(p: &Project) -> String {
    let beats = p.song_beats();
    let bars = (p.beat_to_bar(beats) - 1e-9).ceil().max(0.0) as usize;
    let tempo = match (p.tempo.first(), p.tempo.iter().map(|t| t.1).fold(0.0, f64::max)) {
        (Some(first), max) => format!("{}..{} bpm (tempo map)", p.tempo.iter().map(|t| t.1).fold(first.1, f64::min), max),
        _ => format!("{} bpm", p.bpm),
    };
    let meter = p.meter.iter().map(|(b, n, d)| format!(", {}/{} from bar {}", n, d, b + 1)).collect::<String>();
    let mut out = format!("song '{}': {} bars, {}, {}/{}{}, {} s\n", p.name, bars, tempo, p.sig_num, p.sig_den, meter, r2(p.seconds(beats)));
    if bars == 0 {
        out.push_str("(empty - place patterns with music_song action=set sequence=[...])");
        return out;
    }
    let group = bars.div_ceil(120).max(1);
    let cols = bars.div_ceil(group);
    let mut ruler = vec![' '; cols + 6];
    for c in 0..cols {
        let bar = c * group + 1;
        if c % 4 == 0 {
            for (k, d) in bar.to_string().chars().enumerate() {
                ruler[c + k] = d;
            }
        }
    }
    let ruler: String = ruler.into_iter().collect();
    out.push_str(&format!("{:>14} {}\n", "bar", ruler.trim_end()));
    let width = p.patterns.iter().map(|x| x.name.len()).chain(p.channels.iter().map(|c| c.name.len())).max().unwrap_or(4).min(14);
    out.push_str("patterns\n");
    for pt in &p.patterns {
        let mut row = vec!['.'; cols];
        let mut used = false;
        for c in p.clips.iter().filter(|c| c.pattern == pt.name) {
            used = true;
            let b0 = (p.beat_to_bar(c.beat) + 1e-9).floor() as usize;
            let b1 = (p.beat_to_bar(c.beat + pt.beats * c.repeat as f64) - 1e-9).ceil() as usize;
            for b in b0..b1.min(bars) {
                row[b / group] = '#';
            }
        }
        out.push_str(&format!("{:>14} {}{}\n", &pt.name[..pt.name.len().min(width)], row.iter().collect::<String>(), if used { "" } else { "  (not placed)" }));
    }
    out.push_str("channels (notes per bar:  . 1-2  : 3-6  + 7-12  # 13+)\n");
    for ch in &p.channels {
        let mut count = vec![0usize; cols];
        for c in &p.clips {
            let Some(pt) = p.pattern(&c.pattern) else { continue };
            if c.channels.as_ref().is_some_and(|l| !l.contains(&ch.name)) {
                continue;
            }
            let Some(notes) = pt.tracks.get(&ch.name) else { continue };
            for rep in 0..c.repeat {
                for n in notes.iter().filter(|n| n.t < pt.beats) {
                    let bar = (p.beat_to_bar(c.beat + rep as f64 * pt.beats + n.t) + 1e-9).floor() as usize;
                    if bar < bars {
                        count[bar / group] += 1;
                    }
                }
            }
        }
        let row: String = count
            .iter()
            .map(|&n| match n / group.max(1) {
                0 if n == 0 => ' ',
                0..=2 => '.',
                3..=6 => ':',
                7..=12 => '+',
                _ => '#',
            })
            .collect();
        out.push_str(&format!("{:>14} {}\n", &ch.name[..ch.name.len().min(width)], row));
    }
    if group > 1 {
        out.push_str(&format!("(1 column = {} bars)\n", group));
    }
    out
}

fn parse_clip(p: &Project, o: &Args, default_beat: Option<f64>) -> Result<Vec<Clip>, String> {
    let pats: Vec<String> = match (o.get("pattern"), o.get("patterns")) {
        (Some(Value::String(n)), _) => n.split('+').map(|x| x.trim().to_string()).collect(),
        (_, Some(Value::Array(l))) => l.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect(),
        _ => return Err("clip needs `pattern` (name, or 'a+b' to layer) or `patterns` (list)".into()),
    };
    let beat = match num(o, "bar") {
        Some(b) => {
            if b < 1.0 {
                return Err("bar is 1-based (the song starts at bar 1)".into());
            }
            p.bar_to_beat(b - 1.0)
        }
        None => default_beat.ok_or("clip needs `bar` (1-based start bar)")?,
    };
    let repeat = num(o, "repeat").unwrap_or(1.0);
    if !(1.0..=4096.0).contains(&repeat) {
        return Err("repeat must be >= 1".into());
    }
    let transpose = num(o, "transpose").unwrap_or(0.0) as i32;
    let channels = str_list(o, "channels");
    if let Some(chs) = &channels {
        for c in chs {
            if p.channel(c).is_none() {
                return Err(format!("clip channels: no channel '{}'", c));
            }
        }
    }
    let mut lens = Vec::new();
    for n in &pats {
        lens.push(p.pattern(n).ok_or_else(|| format!("no pattern '{}'. Patterns: {}", n, names(&p.patterns, |x| &x.name)))?.beats);
    }
    let longest = lens.iter().cloned().fold(0.0, f64::max);
    let mut out = Vec::new();
    for (n, len) in pats.iter().zip(lens) {
        // shorter layered patterns loop to fill the longest one
        let fill = ((longest / len) + 1e-6).floor().max(1.0) as u32;
        out.push(Clip { pattern: n.clone(), beat, repeat: fill * repeat as u32, transpose, channels: channels.clone() });
    }
    Ok(out)
}

fn song_tool(p: &mut Project, a: &Args) -> Result<Value, String> {
    let done = |p: &Project| Value::String(song_view(p));
    match s(a, "action").unwrap_or("view") {
        "view" | "get" => Ok(json!({"view": song_view(p), "clips": clip_lines(p)})),
        "set" => {
            let mut clips = Vec::new();
            if let Some(Value::Array(seq)) = a.get("sequence") {
                let mut cursor = num(a, "bar").map(|b| p.bar_to_beat(b - 1.0)).unwrap_or(0.0);
                for item in seq {
                    let obj: Args = match item {
                        Value::String(st) => {
                            let (pat, rep) = match st.rsplit_once('*').or_else(|| st.rsplit_once(" x")) {
                                Some((x, n)) => (x.trim(), n.trim().parse::<f64>().map_err(|_| format!("bad repeat in '{}'", st))?),
                                None => (st.trim(), 1.0),
                            };
                            let mut o = Map::new();
                            o.insert("pattern".into(), json!(pat));
                            o.insert("repeat".into(), json!(rep));
                            o
                        }
                        Value::Object(o) => o.clone(),
                        _ => return Err("sequence items: \"name\", \"name*4\", \"a+b*2\" or {pattern, repeat, transpose, channels}".into()),
                    };
                    let mut o2 = obj.clone();
                    o2.remove("bar");
                    let cs = parse_clip(p, &o2, Some(cursor))?;
                    let end = cs.iter().map(|c| c.beat + p.pattern(&c.pattern).unwrap().beats * c.repeat as f64).fold(cursor, f64::max);
                    clips.extend(cs);
                    cursor = end;
                }
            } else if let Some(Value::Array(list)) = a.get("clips") {
                for item in list {
                    clips.extend(parse_clip(p, item.as_object().ok_or("clips must be objects {pattern, bar, repeat?}")?, None)?);
                }
            } else {
                return Err("music_song set needs `sequence` (patterns played one after another) or `clips` ([{pattern, bar, repeat}])".into());
            }
            p.clips = clips;
            Ok(done(p))
        }
        "add" => {
            if let Some(Value::Array(list)) = a.get("clips") {
                for item in list {
                    let cs = parse_clip(p, item.as_object().ok_or("clips must be objects {pattern, bar, repeat?}")?, None)?;
                    p.clips.extend(cs);
                }
            } else {
                let cs = parse_clip(p, a, None)?;
                p.clips.extend(cs);
            }
            Ok(done(p))
        }
        "remove" => {
            let pat = s(a, "pattern");
            let beat = num(a, "bar").map(|b| p.bar_to_beat(b - 1.0));
            if pat.is_none() && beat.is_none() {
                return Err("remove needs `pattern` and/or `bar`".into());
            }
            let before = p.clips.len();
            p.clips.retain(|c| !(pat.is_none_or(|x| x == c.pattern) && beat.is_none_or(|b| (b - c.beat).abs() < 1e-6)));
            Ok(json!({"removed_clips": before - p.clips.len(), "view": song_view(p)}))
        }
        "clear" => {
            p.clips.clear();
            Ok(json!({"ok": true}))
        }
        other => Err(format!("music_song: unknown action '{}'. Actions: set, add, remove, clear, view", other)),
    }
}

// ---------------------------------------------------------------- automation

fn automation_tool(p: &mut Project, a: &Args) -> Result<Value, String> {
    match s(a, "action").unwrap_or("list") {
        "set" => {
            let target = req(a, "target")?;
            let (_, _, info) = render::resolve_target(p, target)?;
            let pts = a.get("points").and_then(|v| v.as_array()).ok_or("points must be [[bar, value], ...] (bar is 1-based, fractions allowed)")?;
            let mut out: Vec<(f64, f32)> = Vec::new();
            for pt in pts {
                let pair = pt.as_array().filter(|x| x.len() == 2).ok_or("each point is [bar, value]")?;
                let (bar, val) = (pair[0].as_f64().ok_or("bar must be a number")?, pair[1].as_f64().ok_or("value must be a number")? as f32);
                if bar < 1.0 {
                    return Err("bar is 1-based".into());
                }
                if val < info.min || val > info.max {
                    return Err(format!("value {} is out of range {}..{} for '{}'", val, info.min, info.max, target));
                }
                out.push((p.bar_to_beat(bar - 1.0), val));
            }
            if out.is_empty() {
                return Err("points is empty (use action=remove to delete a lane)".into());
            }
            out.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap());
            p.automation.retain(|l| l.target != target);
            p.automation.push(Lane { target: target.to_string(), points: out });
            Ok(json!({"ok": true, "target": target, "range": format!("{}..{}", info.min, info.max), "note": "linear between points; holds the first/last value outside them; overrides the static value for the whole song"}))
        }
        "remove" => {
            let target = req(a, "target")?;
            let before = p.automation.len();
            p.automation.retain(|l| l.target != target);
            Ok(json!({"removed": before - p.automation.len()}))
        }
        "clear" => {
            p.automation.clear();
            Ok(json!({"ok": true}))
        }
        "list" => {
            Ok(json!(p
                .automation
                .iter()
                .map(|l| format!("{}: {}", l.target, l.points.iter().map(|(b, v)| format!("[{}, {}]", r2(p.beat_to_bar(*b) + 1.0), v)).collect::<Vec<_>>().join(" ")))
                .collect::<Vec<_>>()))
        }
        other => Err(format!("music_automation: unknown action '{}'. Actions: set, remove, clear, list", other)),
    }
}

// ---------------------------------------------------------------- render / analyze

/// 0-based index of the bar that contains the (1-based, possibly fractional) start bar.
fn first_bar_index(from_bar: f64) -> usize {
    (from_bar.floor() as usize).saturating_sub(1)
}

/// Render while a second thread consumes the finished audio (analysis, file writing), so the
/// serial output stage does not hold back the render cores.
fn piped_render(
    p: &Project,
    opts: &RenderOpts,
    stems: Option<&mut dyn FnMut(usize, &[f32], &[f32]) -> Result<(), String>>,
    mut consume: impl FnMut(&[f32], &[f32]) -> Result<(), String> + Send,
) -> Result<render::RenderInfo, String> {
    std::thread::scope(|sc| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<(Vec<f32>, Vec<f32>)>(8);
        let consumer = sc.spawn(move || -> Result<(), String> {
            for (l, r) in rx {
                consume(&l, &r)?;
            }
            Ok(())
        });
        let res = render::render(p, opts, &mut |l, r| tx.send((l.to_vec(), r.to_vec())).map_err(|_| "output stage stopped".to_string()), stems);
        drop(tx);
        consumer.join().map_err(|_| "output thread panicked".to_string())??;
        res
    })
}

fn render_tool(st: &mut State, a: &Args, write: bool) -> Result<Value, String> {
    let p = &st.proj;
    let from_bar = num(a, "from_bar").unwrap_or(1.0);
    if from_bar < 1.0 {
        return Err("from_bar is 1-based".into());
    }
    let start_beat = p.bar_to_beat(from_bar - 1.0);
    let end_beat = num(a, "to_bar").map(|b| p.bar_to_beat(b).min(p.song_beats()));
    let reference = match s(a, "reference") {
        Some(path) => Some((path.to_string(), load_reference(path)?)),
        None => None,
    };
    let only = str_list(a, "channels");
    if let Some(list) = &only {
        for c in list {
            if p.channel(c).is_none() {
                return Err(format!("channels: no channel '{}'. Channels: {}", c, names(&p.channels, |c| &c.name)));
            }
        }
    }
    let opts = RenderOpts {
        start_beat,
        end_beat,
        only,
        max_tail: num(a, "tail").unwrap_or(6.0).clamp(0.0, 60.0) as f32,
        sample_rate: num(a, "sample_rate").map(|x| x as u32).filter(|x| (8000..=192000).contains(x)),
    };
    let sr = opts.sample_rate.unwrap_or(p.sample_rate);
    // where every bar starts, in frames from the start of the render (the tempo may change)
    let last_bar = p.beat_to_bar(end_beat.unwrap_or_else(|| p.song_beats())).ceil() as usize + 1;
    let t0 = p.seconds(start_beat);
    let bar_starts: Vec<f64> = (first_bar_index(from_bar)..=last_bar.max(first_bar_index(from_bar) + 1))
        .map(|k| (p.seconds(p.bar_to_beat(k as f64)) - t0) * sr as f64)
        .collect();
    let first_bar = from_bar.floor() as usize;
    let image = match a.get("image") {
        Some(Value::String(path)) => Some(path.clone()),
        Some(Value::Bool(true)) => Some(match s(a, "path") {
            Some(wp) => format!("{}.png", wp.trim_end_matches(".wav")),
            None => std::env::temp_dir().join(format!("agent-music-{}-{}.png", std::process::id(), st.id)).to_string_lossy().to_string(),
        }),
        _ => None,
    };

    if !write {
        let mut an = Analyzer::new(sr, bar_starts, first_bar);
        let info = piped_render(p, &opts, None, |l, r| {
            an.push(l, r, 1.0);
            Ok(())
        })?;
        let mut out = an.report(&info, true);
        if let Some((path, r)) = &reference {
            out["reference"] = an.compare(r, path);
        }
        if let Some(path) = image {
            out["image"] = an.write_png(&path)?;
            out["image"]["path"] = json!(abs_path(&path));
            if flag(a, "inline_image") == Some(true) {
                out["_image_path"] = json!(path);
            }
        }
        return Ok(out);
    }

    let path = req(a, "path")?.to_string();
    if !path.to_ascii_lowercase().ends_with(".wav") {
        return Err("path must end with .wav (add mp3=true to also get an .mp3 next to it)".into());
    }
    let bits = num(a, "bits").unwrap_or(16.0) as u32;
    let mut gain = 1.0f32;
    if let Some(target) = num(a, "normalize") {
        if target > 0.0 {
            return Err("normalize is the target peak in dBFS (e.g. -1)".into());
        }
        // first pass: measure the peak (the engine is deterministic, so pass two is identical)
        let mut peak = 0.0f32;
        render::render(p, &opts, &mut |l, r| {
            for i in 0..l.len() {
                peak = peak.max(l[i].abs()).max(r[i].abs());
            }
            Ok(())
        }, None)?;
        if peak > 1e-6 {
            gain = 10f32.powf(target as f32 / 20.0) / peak;
        }
    }
    let stems = flag(a, "stems") == Some(true);
    let stem_base = path.trim_end_matches(".wav").to_string();
    let mut stem_writers: Vec<Option<WavWriter>> = Vec::new();
    let mut stem_paths = Vec::new();
    if stems {
        for c in &p.channels {
            let sp = format!("{}.{}.wav", stem_base, c.name);
            stem_writers.push(Some(WavWriter::create(&sp, sr, bits)?));
            stem_paths.push(sp);
        }
    }
    let mut w = WavWriter::create(&path, sr, bits)?;
    let mut an = Analyzer::new(sr, bar_starts, first_bar);
    let mut stem_fn = |ci: usize, l: &[f32], r: &[f32]| -> Result<(), String> {
        match stem_writers[ci].as_mut() {
            Some(sw) => sw.write(l, r, 1.0),
            None => Ok(()),
        }
    };
    let info = piped_render(p, &opts, if stems { Some(&mut stem_fn) } else { None }, |l, r| {
        an.push(l, r, gain);
        w.write(l, r, gain)
    })?;
    w.finish()?;
    let mut written_stems = Vec::new();
    for (i, sw) in stem_writers.into_iter().enumerate() {
        if let Some(sw) = sw {
            if info.chans[i].audible {
                sw.finish()?;
                written_stems.push(abs_path(&stem_paths[i]));
            } else {
                drop(sw);
                let _ = std::fs::remove_file(&stem_paths[i]);
            }
        }
    }
    let mut out = an.report(&info, flag(a, "full") == Some(true));
    if let Some((rp, r)) = &reference {
        out["reference"] = an.compare(r, rp);
    }
    out["path"] = json!(abs_path(&path));
    out["format"] = json!(format!("WAV {} Hz, {} bit{}, stereo", sr, bits, if bits == 32 { " float" } else { "" }));
    if gain != 1.0 {
        out["normalize_gain_db"] = json!(r2(20.0 * (gain as f64).log10()));
    }
    if stems {
        out["stems"] = json!(written_stems);
    }
    if let Some(ip) = image {
        out["image"] = an.write_png(&ip)?;
        out["image"]["path"] = json!(abs_path(&ip));
        if flag(a, "inline_image") == Some(true) {
            out["_image_path"] = json!(ip);
        }
    }
    if flag(a, "mp3") == Some(true) {
        let mp3 = format!("{}.mp3", stem_base);
        // ffmpeg builds differ in which encoders work; fall back to AAC (.m4a) when MP3 is unavailable
        let m4a = format!("{}.m4a", stem_base);
        let mut done = false;
        let mut have_ffmpeg = true;
        for (codec, target, key) in [("libmp3lame", &mp3, "mp3"), ("mp3_mf", &mp3, "mp3"), ("aac", &m4a, "m4a")] {
            let res = std::process::Command::new("ffmpeg")
                .args(["-y", "-loglevel", "error", "-i", &path, "-codec:a", codec, "-b:a", "256k", target])
                .stdin(std::process::Stdio::null())
                .output();
            match res {
                Ok(o) if o.status.success() => {
                    out[key] = json!(abs_path(target));
                    if key != "mp3" {
                        out["mp3"] = json!("this ffmpeg has no working MP3 encoder; wrote AAC (.m4a) instead");
                    }
                    done = true;
                    break;
                }
                Ok(_) => {
                    let _ = std::fs::remove_file(target);
                }
                Err(_) => {
                    have_ffmpeg = false;
                    break;
                }
            }
        }
        if !done {
            out["mp3"] = json!(if have_ffmpeg { "ffmpeg could not encode MP3 or AAC; only the WAV was written" } else { "ffmpeg not found on PATH; only the WAV was written" });
        }
    }
    Ok(out)
}

/// Analyse a finished recording (WAV / FLAC; anything else is decoded with ffmpeg) to compare a mix with.
fn load_reference(path: &str) -> Result<Analyzer, String> {
    if !std::path::Path::new(path).is_file() {
        return Err(format!("reference file not found: {}", path));
    }
    let lower = path.to_ascii_lowercase();
    let (rate, l, r) = if lower.ends_with(".wav") || lower.ends_with(".flac") {
        inst::sfz::read_audio(std::path::Path::new(path))?
    } else {
        let tmp = std::env::temp_dir().join(format!("agent-music-ref-{}-{}.wav", std::process::id(), path.len()));
        let res = std::process::Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-i", path, "-ac", "2", "-c:a", "pcm_s16le"])
            .arg(&tmp)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|_| "reference: only WAV and FLAC can be read without ffmpeg on PATH".to_string())?;
        if !res.status.success() {
            return Err(format!("reference: ffmpeg could not decode {}: {}", path, String::from_utf8_lossy(&res.stderr).trim()));
        }
        let out = inst::sfz::read_audio(&tmp);
        let _ = std::fs::remove_file(&tmp);
        out?
    };
    if l.len() < rate as usize {
        return Err("reference is shorter than one second".into());
    }
    let mut an = Analyzer::new(rate as u32, vec![0.0, l.len() as f64 + 1.0], 1);
    for (cl, cr) in l.chunks(8192).zip(r.chunks(8192)) {
        an.push(cl, cr, 1.0);
    }
    Ok(an)
}

// ---------------------------------------------------------------- project samples

fn sample_tool(st: &mut State, a: &Args) -> Result<Value, String> {
    let sr = st.proj.sample_rate as f32;
    let action = s(a, "action").unwrap_or("list");
    let described = |p: &Project, name: &str| -> Result<Value, String> {
        let buf = crate::samples::get(p, name, sr)?;
        let mut d = crate::samples::describe(&buf);
        d["sample"] = json!(name);
        d["source"] = json!(sample_origin(&p.samples[name]));
        Ok(d)
    };
    let new_name = |p: &Project, a: &Args, key: &str| -> Result<String, String> {
        let name = req(a, key)?;
        check_name(name, "sample")?;
        if p.channels.iter().any(|c| c.name == name) {
            return Err(format!("'{}' is a channel name; give the sample a different name", name));
        }
        Ok(name.to_string())
    };
    match action {
        "design" | "set" => {
            let name = new_name(&st.proj, a, "name")?;
            let recipe = a.get("recipe").ok_or_else(|| format!("design needs `recipe`. {}", crate::samples::RECIPE_HELP))?.clone();
            crate::samples::design(&recipe, sr, st.proj.bpm as f32)?;
            let ops = st.proj.samples.get(&name).filter(|d| d.recipe.is_some()).map(|d| d.ops.clone()).unwrap_or_default();
            st.proj.samples.insert(name.clone(), crate::samples::SampleDef { recipe: Some(recipe), file: None, ops });
            let mut d = described(&st.proj, &name)?;
            d["use"] = json!("music_channel add instrument=sampler sample=<name> (preset one_shot for hits and effects; root = the note at which it plays as designed), instrument=kit kit={kick: <name>, ...}, or instrument=granular sample=<name>");
            Ok(d)
        }
        "import" => {
            let name = new_name(&st.proj, a, "name")?;
            let file = req(a, "file").or_else(|_| req(a, "path"))?;
            let path = crate::samples::find_file(file)?;
            st.proj.samples.insert(name.clone(), crate::samples::SampleDef { recipe: None, file: Some(abs_path(&path.to_string_lossy())), ops: Map::new() });
            if let Some(o) = a.get("ops").and_then(|v| v.as_object()) {
                st.proj.samples.get_mut(&name).unwrap().ops = o.clone();
            }
            described(&st.proj, &name)
        }
        "bounce" => {
            let name = new_name(&st.proj, a, "name")?;
            let p = &st.proj;
            let from_bar = num(a, "from_bar").unwrap_or(1.0);
            if from_bar < 1.0 {
                return Err("from_bar is 1-based".into());
            }
            let only = str_list(a, "channels");
            if let Some(list) = &only {
                for c in list {
                    if p.channel(c).is_none() {
                        return Err(format!("channels: no channel '{}'. Channels: {}", c, names(&p.channels, |c| &c.name)));
                    }
                }
            }
            let opts = RenderOpts {
                start_beat: p.bar_to_beat(from_bar - 1.0),
                end_beat: num(a, "to_bar").map(|b| p.bar_to_beat(b).min(p.song_beats())),
                only,
                max_tail: num(a, "tail").unwrap_or(4.0).clamp(0.0, 60.0) as f32,
                sample_rate: None,
            };
            // the master chain is left out unless asked for: the sample goes through it again when played
            let mut dry = p.clone();
            if flag(a, "master") != Some(true) {
                dry.master.fx.clear();
                dry.master.volume = 0.0;
            }
            let dir = match &st.path {
                Some(pp) => format!("{}.samples", pp.trim_end_matches(".amusic")),
                None => format!("out/samples/{}-{}", p.name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>(), st.id),
            };
            let file = format!("{}/{}.wav", dir, name);
            let mut w = WavWriter::create(&file, p.sample_rate, 24)?;
            let info = render::render(&dry, &opts, &mut |l, r| w.write(l, r, 1.0), None)?;
            w.finish()?;
            let mut ops = Map::new();
            if let Some(o) = a.get("ops").and_then(|v| v.as_object()) {
                ops = o.clone();
            }
            st.proj.samples.insert(name.clone(), crate::samples::SampleDef { recipe: None, file: Some(abs_path(&file)), ops });
            let mut d = described(&st.proj, &name)?;
            d["file"] = json!(abs_path(&file));
            d["song_s"] = json!(r2(info.song_frames as f64 / sr as f64));
            d["note"] = json!("the audio file is a snapshot: later changes to the song do not change it (bounce again to refresh)");
            Ok(d)
        }
        "edit" => {
            let src = req(a, "name")?;
            if !st.proj.samples.contains_key(src) {
                return Err(format!("no project sample '{}'. Project samples: {}", src, st.proj.samples.keys().cloned().collect::<Vec<_>>().join(", ")));
            }
            let name = match s(a, "to") {
                Some(_) => {
                    let n = new_name(&st.proj, a, "to")?;
                    let d = st.proj.samples[src].clone();
                    st.proj.samples.insert(n.clone(), d);
                    n
                }
                None => src.to_string(),
            };
            let mut ops = st.proj.samples[&name].ops.clone();
            let given: Map<String, Value> = match a.get("ops") {
                Some(Value::Object(o)) => o.clone(),
                Some(_) => return Err(format!("ops must be an object. Edits: {}", crate::samples::OPS_HELP)),
                None => a.iter().filter(|(k, _)| ["trim", "speed", "pitch", "reverse", "fade", "gain", "normalize"].contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect(),
            };
            if given.is_empty() {
                return Err(format!("edit needs at least one of: {}", crate::samples::OPS_HELP));
            }
            for (k, v) in given {
                if v.is_null() || v == json!(false) {
                    ops.remove(&k);
                } else {
                    ops.insert(k, v);
                }
            }
            st.proj.samples.get_mut(&name).unwrap().ops = ops;
            let mut d = described(&st.proj, &name)?;
            d["edits"] = Value::Object(st.proj.samples[&name].ops.clone());
            d["order"] = json!("edits always apply in this order: trim, speed/pitch, reverse, fade, gain, normalize; null removes one");
            Ok(d)
        }
        "get" | "info" => {
            let name = req(a, "name")?;
            let mut d = described(&st.proj, name)?;
            let def = &st.proj.samples[name];
            if let Some(r) = &def.recipe {
                d["recipe"] = r.clone();
            }
            d["used_by"] = json!(st
                .proj
                .channels
                .iter()
                .filter(|c| c.sample.as_deref() == Some(name) || c.kit.values().any(|v| v.as_str() == Some(name) || v.get("sample").and_then(|x| x.as_str()) == Some(name)))
                .map(|c| c.name.clone())
                .collect::<Vec<_>>());
            Ok(d)
        }
        "export" => {
            let name = req(a, "name")?;
            let path = req(a, "path")?;
            if !path.to_ascii_lowercase().ends_with(".wav") {
                return Err("path must end with .wav".into());
            }
            let buf = crate::samples::get(&st.proj, name, sr)?;
            let mut w = WavWriter::create(path, buf.rate as u32, 24)?;
            w.write(&buf.l, &buf.r, 1.0)?;
            w.finish()?;
            Ok(json!({"exported": abs_path(path)}))
        }
        "remove" => {
            let name = req(a, "name")?;
            let users: Vec<&str> = st
                .proj
                .channels
                .iter()
                .filter(|c| c.sample.as_deref() == Some(name) || c.kit.values().any(|v| v.as_str() == Some(name) || v.get("sample").and_then(|x| x.as_str()) == Some(name)))
                .map(|c| c.name.as_str())
                .collect();
            if !users.is_empty() {
                return Err(format!("sample '{}' is used by channel(s) {}; change or remove them first", name, users.join(", ")));
            }
            st.proj.samples.remove(name).ok_or_else(|| format!("no project sample '{}'", name))?;
            Ok(json!({"removed": name}))
        }
        "list" => Ok(json!({
            "samples": st.proj.samples.iter().map(|(k, d)| format!("{}: {}", k, sample_origin(d))).collect::<Vec<_>>(),
            "hint": "action=help shows the recipe format and examples",
        })),
        "help" => Ok(json!({
            "recipe": crate::samples::RECIPE_HELP,
            "edits": crate::samples::OPS_HELP,
            "examples": {
                "kick": {"length": 0.45, "layers": [{"wave": "sine", "freq": 48, "pitch_from": 220, "pitch_time": 0.06, "decay": 0.4}, {"wave": "noise", "filter": "hp", "cutoff": 3000, "decay": 0.015, "level": 0.25}], "drive": 0.3},
                "snare": {"length": 0.35, "layers": [{"wave": "triangle", "freq": 185, "pitch_from": 330, "pitch_time": 0.03, "decay": 0.14}, {"wave": "noise", "filter": "bp", "cutoff": 2600, "resonance": 0.2, "decay": 0.22, "level": 0.8}]},
                "hat": {"length": 0.12, "layers": [{"wave": "noise", "filter": "hp", "cutoff": 8000, "decay": 0.06}, {"wave": "square", "freq": 5400, "fm_ratio": 1.47, "fm_amount": 3, "decay": 0.04, "level": 0.3}]},
                "riser": {"length": 4, "layers": [{"wave": "noise", "filter": "bp", "cutoff": 300, "cutoff_to": 9000, "resonance": 0.6, "attack": 3.6, "level": 0.8}, {"wave": "saw", "freq": "A2", "pitch_to": "A4", "voices": 5, "detune": 30, "attack": 3.8, "level": 0.4}], "fx": [{"kind": "reverb", "mix": 0.3}]},
                "impact": {"length": 3, "layers": [{"wave": "sine", "freq": 38, "pitch_from": 120, "pitch_time": 0.2, "decay": 2.5}, {"wave": "pink", "filter": "lp", "cutoff": 6000, "cutoff_to": 200, "sweep_time": 1.5, "decay": 2.0, "level": 0.7}], "drive": 0.4, "fx": [{"kind": "reverb", "preset": "hall", "mix": 0.4}]},
                "laser": {"length": 0.4, "layers": [{"wave": "square", "freq": 220, "pitch_from": 3000, "pitch_time": 0.25, "decay": 0.35}]},
                "bell_tone": {"length": 2.5, "layers": [{"wave": "sine", "freq": "C5", "fm_ratio": 3.5, "fm_amount": 2.5, "fm_decay": 1.2, "decay": 2.4}]},
                "pad_tone (loop it: sampler preset=pad)": {"length": 3, "layers": [{"wave": "saw", "freq": "C3", "voices": 7, "detune": 25, "filter": "lp", "cutoff": 1800, "attack": 0.05}], "fade_out": 0.0},
            },
            "actions": "design {name, recipe} | import {name, file} | bounce {name, channels?, from_bar?, to_bar?, tail?, master?} (renders part of the song into a sample: resample it, reverse it, chop it) | edit {name, to?, trim/speed/pitch/reverse/fade/gain/normalize} | get {name} | export {name, path} | remove {name} | list",
        })),
        other => Err(format!("music_sample: unknown action '{}'. Actions: design, import, bounce, edit, get, export, remove, list, help", other)),
    }
}

// ---------------------------------------------------------------- theory

pub fn theory_tool(a: &Args) -> Result<Value, String> {
    let octave = num(a, "octave").unwrap_or(3.0) as i32;
    let parse_key = |key: &str| -> Result<(i32, &'static [i32], String), String> {
        let key = key.trim();
        let (pc, used) = notation::parse_pitch_class(key).ok_or_else(|| format!("bad key '{}' (e.g. 'D minor', 'F# major', 'E phrygian')", key))?;
        let rest = key[used..].trim();
        let scale_name = match rest {
            "" => "major",
            "m" => "minor",
            other => other,
        };
        let sc = notation::scale_intervals(&scale_name.replace(' ', "_")).ok_or_else(|| format!("unknown scale '{}'. Scales: {}", scale_name, notation::SCALE_NAMES))?;
        Ok((pc.rem_euclid(12), sc, scale_name.to_string()))
    };
    match s(a, "action").unwrap_or("scale") {
        "scale" => {
            let key = s(a, "key").map(|x| x.to_string()).unwrap_or_else(|| format!("{} {}", s(a, "root").unwrap_or("C"), s(a, "scale").unwrap_or("major")));
            let (pc, sc, name) = parse_key(&key)?;
            let base = (octave + 1) * 12 + pc;
            let notes: Vec<String> = sc.iter().map(|i| pitch_name(base + i)).collect();
            let triads: Vec<String> = (0..sc.len())
                .filter(|_| sc.len() == 7)
                .map(|d| {
                    let third = (sc[(d + 2) % 7] - sc[d]).rem_euclid(12);
                    let fifth = (sc[(d + 4) % 7] - sc[d]).rem_euclid(12);
                    let q = match (third, fifth) {
                        (4, 7) => "maj",
                        (3, 7) => "min",
                        (3, 6) => "dim",
                        (4, 8) => "aug",
                        _ => "?",
                    };
                    format!("{}:{}", pitch_name(base + sc[d]), q)
                })
                .collect();
            Ok(json!({"key": format!("{} {}", pitch_name(pc + 12).trim_end_matches('0'), name), "notes": notes.join(" "), "triads": triads.join(" ")}))
        }
        "chord" => {
            let ch = req(a, "chord")?;
            let pitches = notation::parse_head(ch, false)?;
            Ok(json!({"chord": ch, "notes": pitches.iter().map(|p| pitch_name(*p)).collect::<Vec<_>>().join(" "), "midi": pitches}))
        }
        "progression" => {
            let (pc, sc, name) = parse_key(req(a, "key")?)?;
            let name = format!("{} {}", pitch_name(pc + 12).trim_end_matches('0'), name);
            let base = (octave + 1) * 12 + pc;
            let mut tokens = Vec::new();
            let mut desc = Vec::new();
            for numeral in req(a, "numerals")?.split_whitespace() {
                let (semis, q) = notation::roman(numeral, sc)?;
                // keep roots within one octave above the tonic
                let root = base + semis.rem_euclid(12);
                tokens.push(format!("{}:{}", pitch_name(root), q));
                let iv = notation::chord_intervals(&q).unwrap();
                desc.push(format!("{} = {}", numeral, iv.iter().map(|i| pitch_name(root + i)).collect::<Vec<_>>().join(" ")));
            }
            Ok(json!({"key": name, "tokens": tokens.join(" "), "chords": desc, "hint": "tokens are valid melody-notation chords: add durations, e.g. 'D3:min/1 A#2:maj F3:maj C3:maj'"}))
        }
        other => Err(format!("music_theory: unknown action '{}'. Actions: scale, chord, progression", other)),
    }
}
