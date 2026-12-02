//! Standard MIDI files: export the arrangement (one track per channel, tempo and meter changes)
//! and import a file as a new project (one channel per track, patterns of a few bars each).

use crate::project::*;
use std::collections::BTreeMap;

const PPQ: u32 = 480;

fn vlq(out: &mut Vec<u8>, mut v: u32) {
    let mut bytes = [0u8; 5];
    let mut n = 0;
    loop {
        bytes[n] = (v & 0x7F) as u8;
        n += 1;
        v >>= 7;
        if v == 0 {
            break;
        }
    }
    for i in (0..n).rev() {
        out.push(bytes[i] | if i > 0 { 0x80 } else { 0 });
    }
}

fn track_chunk(mut events: Vec<(u32, u8, Vec<u8>)>) -> Vec<u8> {
    // at the same tick: note-offs first, then meta / program changes, then note-ons
    events.sort_by_key(|e| (e.0, e.1));
    let mut body = Vec::new();
    let mut last = 0u32;
    for (tick, _, data) in events {
        vlq(&mut body, tick - last);
        body.extend_from_slice(&data);
        last = tick;
    }
    body.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
    let mut out = b"MTrk".to_vec();
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend(body);
    out
}

fn meta(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![0xFF, kind];
    vlq(&mut v, data.len() as u32);
    v.extend_from_slice(data);
    v
}

fn tick(beat: f64) -> u32 {
    (beat * PPQ as f64).round().max(0.0) as u32
}

/// The song as a format-1 MIDI file. Returns the bytes and a line per track.
pub fn export(p: &Project) -> (Vec<u8>, Vec<String>) {
    let mut tracks: Vec<Vec<u8>> = Vec::new();
    let mut report = Vec::new();

    // conductor track: name, time signatures, tempo
    let mut ev: Vec<(u32, u8, Vec<u8>)> = vec![(0, 1, meta(0x03, p.name.as_bytes()))];
    let sig = |n: u32, d: u32| meta(0x58, &[n as u8, d.trailing_zeros() as u8, 24, 8]);
    let first = p.sig_at_bar(0);
    ev.push((0, 1, sig(first.0, first.1)));
    for &(bar, n, d) in p.meter.iter().filter(|m| m.0 > 0) {
        ev.push((tick(p.bar_to_beat(bar as f64)), 1, sig(n, d)));
    }
    let tempo = |bpm: f64| {
        let us = (60_000_000.0 / bpm).round() as u32;
        meta(0x51, &us.to_be_bytes()[1..])
    };
    if p.tempo.is_empty() {
        ev.push((0, 1, tempo(p.bpm)));
    } else {
        ev.push((0, 1, tempo(p.tempo[0].1)));
        for w in p.tempo.windows(2) {
            // a ramp becomes steps of a quarter beat
            if (w[1].1 - w[0].1).abs() < 1e-9 {
                continue;
            }
            let steps = (((w[1].0 - w[0].0) * 4.0).ceil() as usize).clamp(1, 4096);
            for k in 1..=steps {
                let f = k as f64 / steps as f64;
                ev.push((tick(w[0].0 + (w[1].0 - w[0].0) * f), 1, tempo(w[0].1 + (w[1].1 - w[0].1) * f)));
            }
        }
    }
    tracks.push(track_chunk(ev));

    let mut next_ch = 0u8;
    for c in &p.channels {
        let drums = c.is_drums();
        let ch = if drums {
            9
        } else {
            let x = next_ch;
            next_ch = (next_ch + 1) % 16;
            if next_ch == 9 {
                next_ch = 10;
            }
            x
        };
        let mut ev: Vec<(u32, u8, Vec<u8>)> = vec![(0, 1, meta(0x03, c.name.as_bytes()))];
        if !drums {
            let program = c.params.get("program").and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, 127.0) as u8;
            ev.push((0, 1, vec![0xC0 | ch, program]));
        }
        let mut notes = 0usize;
        for clip in &p.clips {
            let Some(pat) = p.pattern(&clip.pattern) else { continue };
            if clip.channels.as_ref().is_some_and(|l| !l.contains(&c.name)) {
                continue;
            }
            let Some(track) = pat.tracks.get(&c.name) else { continue };
            for rep in 0..clip.repeat {
                let base = clip.beat + rep as f64 * pat.beats;
                for n in track.iter().filter(|n| n.t < pat.beats - 1e-9) {
                    let pitch = if drums { n.p } else { n.p + clip.transpose };
                    if !(0..=127).contains(&pitch) {
                        continue;
                    }
                    let (t0, t1) = (tick(base + n.t), tick(base + n.t + n.len).max(tick(base + n.t) + 1));
                    ev.push((t0, 2, vec![0x90 | ch, pitch as u8, ((n.vel * 127.0).round() as u8).clamp(1, 127)]));
                    ev.push((t1, 0, vec![0x80 | ch, pitch as u8, 0]));
                    notes += 1;
                }
            }
        }
        report.push(format!("{}: {} notes, MIDI channel {}{}", c.name, notes, ch + 1, if drums { " (drums)" } else { "" }));
        tracks.push(track_chunk(ev));
    }

    let mut out = b"MThd".to_vec();
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
    out.extend_from_slice(&(PPQ as u16).to_be_bytes());
    for t in tracks {
        out.extend(t);
    }
    (out, report)
}

struct RawNote {
    start: u64,
    end: u64,
    pitch: u8,
    vel: u8,
}

#[derive(Default)]
struct Part {
    name: String,
    program: u8,
    notes: Vec<RawNote>,
}

pub struct Imported {
    pub project: Project,
    pub report: Vec<String>,
}

/// Read a MIDI file into a new project. `split_bars` = length of the patterns it is cut into (0 = one pattern).
pub fn import(path: &str, split_bars: u32, use_soundfont: bool) -> Result<Imported, String> {
    let d = std::fs::read(path).map_err(|e| format!("cannot read {}: {}", path, e))?;
    if d.len() < 14 || &d[0..4] != b"MThd" {
        return Err(format!("{} is not a standard MIDI file", path));
    }
    let ntracks = u16::from_be_bytes([d[10], d[11]]) as usize;
    let division = u16::from_be_bytes([d[12], d[13]]);
    if division & 0x8000 != 0 || division == 0 {
        return Err("MIDI files with SMPTE time division are not supported".into());
    }
    let ppq = division as f64;
    let mut pos = 8 + u32::from_be_bytes([d[4], d[5], d[6], d[7]]) as usize;

    let mut tempos: Vec<(u64, f64)> = Vec::new();
    let mut sigs: Vec<(u64, u32, u32)> = Vec::new();
    // one part per (track, MIDI channel)
    let mut parts: BTreeMap<(usize, u8), Part> = BTreeMap::new();
    let mut song_name = String::new();
    let mut end_tick = 0u64;

    for ti in 0..ntracks {
        if pos + 8 > d.len() || &d[pos..pos + 4] != b"MTrk" {
            break;
        }
        let len = u32::from_be_bytes([d[pos + 4], d[pos + 5], d[pos + 6], d[pos + 7]]) as usize;
        let body = &d[pos + 8..(pos + 8 + len).min(d.len())];
        pos += 8 + len;
        let mut i = 0usize;
        let mut t = 0u64;
        let mut status = 0u8;
        let mut track_name = String::new();
        let mut open: BTreeMap<(u8, u8), (u64, u8)> = BTreeMap::new();
        let read_vlq = |i: &mut usize| -> u64 {
            let mut v = 0u64;
            while *i < body.len() {
                let b = body[*i];
                *i += 1;
                v = (v << 7) | (b & 0x7F) as u64;
                if b & 0x80 == 0 {
                    break;
                }
            }
            v
        };
        while i < body.len() {
            t += read_vlq(&mut i);
            if i >= body.len() {
                break;
            }
            let mut b = body[i];
            if b & 0x80 != 0 {
                i += 1;
                if b < 0xF0 {
                    status = b;
                }
            } else {
                b = status;
            }
            match b {
                0xFF => {
                    if i >= body.len() {
                        break;
                    }
                    let kind = body[i];
                    i += 1;
                    let l = read_vlq(&mut i) as usize;
                    let data = &body[i.min(body.len())..(i + l).min(body.len())];
                    i += l;
                    match kind {
                        0x03 => {
                            let s = String::from_utf8_lossy(data).trim().to_string();
                            if ti == 0 && song_name.is_empty() {
                                song_name = s.clone();
                            }
                            track_name = s;
                        }
                        0x51 if data.len() == 3 => {
                            let us = u32::from_be_bytes([0, data[0], data[1], data[2]]).max(1);
                            tempos.push((t, ((60_000_000.0 / us as f64) * 1000.0).round().clamp(20_000.0, 400_000.0) / 1000.0));
                        }
                        0x58 if data.len() >= 2 => sigs.push((t, (data[0] as u32).clamp(1, 32), 1u32 << (data[1] as u32).min(4))),
                        _ => {}
                    }
                }
                0xF0 | 0xF7 => {
                    let l = read_vlq(&mut i) as usize;
                    i += l;
                }
                _ => {
                    let (hi, ch) = (b & 0xF0, b & 0x0F);
                    let two = !matches!(hi, 0xC0 | 0xD0);
                    if i + if two { 2 } else { 1 } > body.len() {
                        break;
                    }
                    let (d1, d2) = (body[i], if two { body[i + 1] } else { 0 });
                    i += if two { 2 } else { 1 };
                    let part = parts.entry((ti, ch)).or_default();
                    match hi {
                        0x90 if d2 > 0 => {
                            if let Some((start, vel)) = open.insert((ch, d1), (t, d2)) {
                                part.notes.push(RawNote { start, end: t, pitch: d1, vel });
                            }
                        }
                        0x80 | 0x90 => {
                            if let Some((start, vel)) = open.remove(&(ch, d1)) {
                                part.notes.push(RawNote { start, end: t, pitch: d1, vel });
                            }
                        }
                        0xC0 => part.program = d1,
                        _ => {}
                    }
                }
            }
        }
        for ((ch, pitch), (start, vel)) in open {
            parts.entry((ti, ch)).or_default().notes.push(RawNote { start, end: t.max(start + 1), pitch, vel });
        }
        for ((tk, _), part) in parts.iter_mut() {
            if *tk == ti && part.name.is_empty() {
                part.name = track_name.clone();
            }
        }
        end_tick = end_tick.max(t);
    }
    parts.retain(|_, p| !p.notes.is_empty());
    if parts.is_empty() {
        return Err(format!("{} contains no notes", path));
    }

    let file_stem = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "midi".into());
    let mut p = Project::new(if song_name.is_empty() { &file_stem } else { &song_name });
    tempos.sort_by_key(|t| t.0);
    sigs.sort_by_key(|s| s.0);
    let beat = |t: u64| t as f64 / ppq;
    if let Some(&(_, n, dd)) = sigs.first() {
        p.sig_num = n;
        p.sig_den = dd;
    }
    for &(t, n, dd) in sigs.iter().skip(1) {
        let bar = p.beat_to_bar(beat(t)).round().max(0.0) as u32;
        if bar > 0 && p.sig_at_bar(bar) != (n, dd) {
            p.meter.retain(|m| m.0 != bar);
            p.meter.push((bar, n, dd));
        }
    }
    if let Some(&(_, bpm)) = tempos.first() {
        p.bpm = bpm;
    }
    if tempos.len() > 1 {
        // MIDI tempo changes are sudden: hold each tempo until just before the next one
        let mut map: Vec<(f64, f64)> = Vec::new();
        for (k, &(t, bpm)) in tempos.iter().enumerate() {
            let b = beat(t);
            if k > 0 {
                let prev = tempos[k - 1].1;
                let hold = (b - 0.01).max(map.last().map(|m| m.0).unwrap_or(0.0));
                if (prev - bpm).abs() > 1e-6 {
                    map.push((hold, prev));
                }
            }
            if map.last().is_none_or(|m| b >= m.0) {
                map.push((b.max(0.0), bpm));
            }
        }
        map.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
        if map.len() > 1 {
            p.tempo = map;
        }
    }

    let mut report = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut all: Vec<(String, Vec<Note>)> = Vec::new();
    for ((ti, ch), part) in &parts {
        let drums = *ch == 9;
        let mut name: String = part.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c.to_ascii_lowercase() } else { '_' }).collect();
        name = name.trim_matches('_').chars().take(18).collect();
        if name.is_empty() || name == "master" {
            name = if drums { "drums".into() } else { format!("track{}", ti + 1) };
        }
        let base = name.clone();
        let mut k = 2;
        while names.contains(&name) {
            name = format!("{}_{}", base, k);
            k += 1;
        }
        names.push(name.clone());
        let mut c = Channel {
            name: name.clone(),
            instrument: String::new(),
            preset: None,
            params: BTreeMap::new(),
            sample: None,
            kit: BTreeMap::new(),
            volume: -6.0,
            pan: 0.0,
            mute: false,
            solo: false,
            fx: vec![],
            sends: vec![],
            output: None,
        };
        if use_soundfont {
            c.instrument = "soundfont".into();
            if drums {
                c.preset = Some("drums".into());
            } else {
                c.params.insert("bank".into(), serde_json::json!(0));
                c.params.insert("program".into(), serde_json::json!(part.program));
            }
        } else if drums {
            c.instrument = "drums".into();
        } else {
            c.instrument = "synth".into();
            c.preset = Some("pluck".into());
        }
        let notes: Vec<Note> = part
            .notes
            .iter()
            .map(|n| Note { t: beat(n.start), p: n.pitch as i32, len: (beat(n.end) - beat(n.start)).max(0.02), vel: n.vel as f32 / 127.0, ..Note::default() })
            .collect();
        let (lo, hi) = notes.iter().fold((127, 0), |m, n| (m.0.min(n.p), m.1.max(n.p)));
        report.push(format!(
            "{}: {} notes, {}{}",
            name,
            notes.len(),
            if drums { "drums".to_string() } else { format!("GM program {} ({}..{})", part.program, crate::notation::pitch_name(lo), crate::notation::pitch_name(hi)) },
            if part.name.is_empty() { String::new() } else { format!(" - \"{}\"", part.name) }
        ));
        p.channels.push(c);
        all.push((name, notes));
    }

    // cut into patterns
    let total_beats = all.iter().flat_map(|(_, n)| n.iter()).map(|n| n.t + n.len).fold(beat(end_tick), f64::max);
    let total_bars = (p.beat_to_bar(total_beats) - 1e-6).ceil().max(1.0) as u32;
    let step = if split_bars == 0 { total_bars } else { split_bars };
    let mut bar = 0u32;
    let mut idx = 1;
    while bar < total_bars {
        let end_bar = (bar + step).min(total_bars);
        let (b0, b1) = (p.bar_to_beat(bar as f64), p.bar_to_beat(end_bar as f64));
        let mut tracks: BTreeMap<String, Vec<Note>> = BTreeMap::new();
        for (name, notes) in &all {
            let part: Vec<Note> = notes.iter().filter(|n| n.t >= b0 - 1e-9 && n.t < b1 - 1e-9).map(|n| Note { t: n.t - b0, ..n.clone() }).collect();
            if !part.is_empty() {
                tracks.insert(name.clone(), part);
            }
        }
        let pname = if split_bars == 0 { "midi".to_string() } else { format!("m{:03}", idx) };
        let sig = p.sig_at_bar(bar);
        p.patterns.push(Pattern { name: pname.clone(), beats: b1 - b0, sig: if sig != (p.sig_num, p.sig_den) { Some(sig) } else { None }, tracks });
        p.clips.push(Clip { pattern: pname, beat: b0, repeat: 1, transpose: 0, channels: None });
        bar = end_bar;
        idx += 1;
    }
    Ok(Imported { project: p, report })
}
