//! Note modifiers: operations on a written part (arpeggios, strumming, rolls, legato, pedal,
//! expression) applied by `music_pattern transform`.

use crate::dsp::Rng;
use crate::project::Note;
use serde_json::{Map, Value};

fn num(a: &Map<String, Value>, k: &str) -> Option<f64> {
    a.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
}

/// "1/16", "1/8t" or a number of beats
fn beats_of(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return (n > 0.0).then_some(n);
    }
    let s = v.as_str()?.trim();
    let (body, trip) = match s.strip_suffix('t') {
        Some(b) => (b, true),
        None => (s, false),
    };
    let (a, b) = body.split_once('/')?;
    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    (a > 0.0 && b > 0.0).then(|| 4.0 * a / b * if trip { 2.0 / 3.0 } else { 1.0 })
}

/// Group note indices by start time (a chord = notes that start together).
fn chords(notes: &[Note]) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..notes.len()).collect();
    order.sort_by(|&x, &y| notes[x].t.partial_cmp(&notes[y].t).unwrap().then(notes[x].p.cmp(&notes[y].p)));
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in order {
        match groups.last_mut() {
            Some(g) if (notes[g[0]].t - notes[i].t).abs() < 1e-6 => g.push(i),
            _ => groups.push(vec![i]),
        }
    }
    groups
}

pub const HELP: &str = "arp {mode: up|down|updown|random|played, rate: \"1/16\", octaves, gate} | strum (beats between strings, e.g. 0.03) + strum_dir down|up|alt | ratchet n | thin 0..1 (keep probability) | swing 0..1 | legato true | pedal true (ring to the end of the bar) | octave_double +-12 | voicing drop2|spread | velocity_ramp [from, to] | vibrato cents + slide semitones + shape cresc|dim, on notes of at least min_beats";

pub fn apply(notes: &mut Vec<Note>, a: &Map<String, Value>, bpb: f64, pattern_beats: f64, rng: &mut Rng, drums: bool) -> Result<(), String> {
    // ---- chord voicing first, so that arpeggios and strums see the final chord
    if let Some(v) = a.get("voicing").and_then(|v| v.as_str()) {
        if !drums {
            for g in chords(notes) {
                if g.len() < 3 {
                    continue;
                }
                match v {
                    // the second voice from the top goes down an octave
                    "drop2" => notes[g[g.len() - 2]].p -= 12,
                    // every other voice goes up an octave
                    "spread" => {
                        for (k, &i) in g.iter().enumerate() {
                            if k % 2 == 1 {
                                notes[i].p += 12;
                            }
                        }
                    }
                    other => return Err(format!("voicing '{}' is unknown (drop2, spread)", other)),
                }
            }
        }
    }
    if let Some(semis) = num(a, "octave_double") {
        if !drums && semis != 0.0 {
            let extra: Vec<Note> = notes.iter().map(|n| Note { p: (n.p + semis as i32).clamp(0, 127), vel: n.vel * 0.85, ..n.clone() }).collect();
            notes.extend(extra);
        }
    }

    // ---- arpeggio
    if let Some(arp) = a.get("arp") {
        let (mode, rate, octaves, gate) = match arp {
            Value::String(m) => (m.as_str(), 0.25, 1usize, 0.9),
            Value::Object(o) => (
                o.get("mode").and_then(|v| v.as_str()).unwrap_or("up"),
                o.get("rate").and_then(beats_of).unwrap_or(0.25),
                o.get("octaves").and_then(|v| v.as_u64()).unwrap_or(1).clamp(1, 4) as usize,
                o.get("gate").and_then(|v| v.as_f64()).unwrap_or(0.9),
            ),
            _ => return Err("arp must be a mode name or {mode, rate, octaves, gate}".into()),
        };
        if !matches!(mode, "up" | "down" | "updown" | "random" | "played") {
            return Err(format!("arp mode '{}' is unknown (up, down, updown, random, played)", mode));
        }
        let mut out: Vec<Note> = Vec::new();
        for g in chords(notes) {
            if g.len() < 2 {
                out.push(notes[g[0]].clone());
                continue;
            }
            let mut pitches: Vec<i32> = g.iter().map(|&i| notes[i].p).collect();
            if mode != "played" {
                pitches.sort();
            }
            let base = pitches.clone();
            for o in 1..octaves {
                pitches.extend(base.iter().map(|p| p + 12 * o as i32));
            }
            let seq: Vec<i32> = match mode {
                "down" => pitches.iter().rev().copied().collect(),
                "updown" if pitches.len() > 2 => pitches.iter().copied().chain(pitches[1..pitches.len() - 1].iter().rev().copied()).collect(),
                _ => pitches,
            };
            let first = &notes[g[0]];
            let span = g.iter().map(|&i| notes[i].len).fold(0.0, f64::max);
            let steps = (span / rate + 1e-6).floor().max(1.0) as usize;
            for k in 0..steps {
                let p = if mode == "random" { seq[(rng.next_u32() as usize) % seq.len()] } else { seq[k % seq.len()] };
                out.push(Note { t: first.t + k as f64 * rate, p: p.clamp(0, 127), len: rate * gate, ..first.clone() });
            }
        }
        *notes = out;
    }

    // ---- strum: the strings of a chord do not sound at once
    if let Some(step) = num(a, "strum") {
        let dir = a.get("strum_dir").and_then(|v| v.as_str()).unwrap_or("down");
        let mut down = dir != "up";
        for g in chords(notes) {
            if g.len() > 1 {
                for (k, &i) in g.iter().enumerate() {
                    let order = if down { k } else { g.len() - 1 - k };
                    let d = (order as f64 * step).min(notes[i].len * 0.5);
                    notes[i].t += d;
                    notes[i].len -= d;
                }
                if dir == "alt" {
                    down = !down;
                }
            }
        }
    }

    // ---- ratchet: every note becomes n fast repeats (rolls, tremolo picking)
    if let Some(n) = num(a, "ratchet") {
        let n = (n as usize).clamp(1, 32);
        if n > 1 {
            let mut out = Vec::with_capacity(notes.len() * n);
            for note in notes.iter() {
                let step = note.len / n as f64;
                for k in 0..n {
                    out.push(Note { t: note.t + k as f64 * step, len: step * 0.92, vel: note.vel * if k == 0 { 1.0 } else { 0.85 }, ..note.clone() });
                }
            }
            *notes = out;
        }
    }

    if let Some(keep) = num(a, "thin") {
        notes.retain(|_| (rng.uni() as f64) < keep);
    }

    if let Some(sw) = num(a, "swing") {
        for n in notes.iter_mut() {
            let s16 = n.t * 4.0;
            if (s16 - s16.round()).abs() < 0.02 && (s16.round() as i64).rem_euclid(2) == 1 {
                n.t += sw * (1.0 / 12.0);
            }
        }
    }

    if let Some(v) = a.get("velocity_ramp").and_then(|v| v.as_array()) {
        if let (Some(from), Some(to)) = (v.first().and_then(|x| x.as_f64()), v.get(1).and_then(|x| x.as_f64())) {
            for n in notes.iter_mut() {
                let f = (n.t / pattern_beats.max(1e-6)).clamp(0.0, 1.0);
                n.vel = (n.vel * (from + (to - from) * f) as f32).clamp(0.02, 1.0);
            }
        }
    }

    // ---- legato: every note (or chord) lasts until the next one starts
    if a.get("legato").and_then(|v| v.as_bool()) == Some(true) {
        let g = chords(notes);
        for w in 0..g.len() {
            let next = if w + 1 < g.len() { notes[g[w + 1][0]].t } else { pattern_beats };
            for &i in &g[w] {
                notes[i].len = (next - notes[i].t + 0.02).max(0.05);
            }
        }
    }

    // ---- pedal: notes ring until the end of their bar (sustain pedal changed on every bar)
    if a.get("pedal").is_some_and(|v| v.as_bool() == Some(true) || v.as_str().is_some()) {
        for n in notes.iter_mut() {
            let bar_end = ((n.t / bpb + 1e-6).floor() + 1.0) * bpb;
            n.len = n.len.max(bar_end.min(pattern_beats) - n.t);
        }
    }

    // ---- expression on the longer notes: vibrato, slide-in, swell
    let min = num(a, "min_beats").unwrap_or(1.0);
    let (vib, slide) = (num(a, "vibrato"), num(a, "slide"));
    let shape = match a.get("shape").and_then(|v| v.as_str()) {
        None => None,
        Some("cresc") | Some("crescendo") | Some("swell") => Some(1i8),
        Some("dim") | Some("diminuendo") | Some("fade") => Some(-1),
        Some("none") => Some(0),
        Some(o) => return Err(format!("shape '{}' is unknown (cresc, dim, none)", o)),
    };
    if !drums && (vib.is_some() || slide.is_some() || shape.is_some()) {
        for n in notes.iter_mut().filter(|n| n.len >= min - 1e-9) {
            if let Some(v) = vib {
                n.vib = v as f32;
            }
            if let Some(s) = slide {
                n.slide = s as f32;
            }
            if let Some(s) = shape {
                n.shape = s;
            }
        }
    }
    Ok(())
}

/// Euclidean rhythm "E(hits, steps[, rotate])" as a step row: hits spread as evenly as possible.
pub fn euclid(spec: &str) -> Option<String> {
    let inner = spec.trim().strip_prefix(['E', 'e'])?.strip_prefix('(')?.strip_suffix(')')?;
    let parts: Vec<usize> = inner.split(',').map(|x| x.trim().parse().ok()).collect::<Option<Vec<_>>>()?;
    if parts.len() < 2 || parts[1] == 0 || parts[1] > 128 || parts[0] > parts[1] {
        return None;
    }
    let (hits, steps, rot) = (parts[0], parts[1], parts.get(2).copied().unwrap_or(0));
    let cells: Vec<bool> = (0..steps).map(|i| (i * hits) % steps < hits).collect();
    Some((0..steps).map(|i| if cells[(i + rot) % steps] { 'x' } else { '-' }).collect())
}
