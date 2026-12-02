//! Agent-friendly note entry: a compact melody string, step-sequencer rows, or raw note arrays.
//!
//! Melody string (tokens separated by spaces):
//!   E2 F#3 Bb1 60        pitch (C4 = 60) or MIDI number; drum names on a drums channel
//!   E2:5 A3:min7         chord built on the root (5 = power chord with octave)
//!   [E2 B2 E3]           explicit chord
//!   r  .  _              rest          ~   tie: extend the previous note/chord
//!   /8 /4. /8t /16       duration as a note value (sticky): 4 = quarter, . dotted, t triplet
//!   =1.5                 duration in beats (sticky)
//!   @100                 velocity 1..127 (sticky); a bare "@100" or "/8" token sets it for what follows
//!   !  ?  *  '           accent, ghost, palm-mute, staccato (this note only)
//!   ^-2  &35  <  >       slide in from 2 semitones below, vibrato 35 cents, crescendo, diminuendo
//!   |                    bar line (checked, never changes timing)
//!   ( ... )x4            repeat a group

use crate::inst::drums;
use crate::project::Note;
use serde_json::{Map, Value};

pub struct Parsed {
    pub notes: Vec<Note>,
    pub beats: f64,
    pub warnings: Vec<String>,
}

const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

pub fn pitch_name(p: i32) -> String {
    format!("{}{}", NAMES[p.rem_euclid(12) as usize], p.div_euclid(12) - 1)
}

/// "C", "F#", "Bb" -> pitch class 0..11 and the number of bytes consumed
pub fn parse_pitch_class(s: &str) -> Option<(i32, usize)> {
    let b = s.as_bytes();
    let base = match b.first()?.to_ascii_uppercase() {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        _ => return None,
    };
    let mut pc = base;
    let mut i = 1;
    while i < b.len() {
        match b[i] {
            b'#' => pc += 1,
            b'b' => pc -= 1,
            _ => break,
        }
        i += 1;
    }
    Some((pc, i))
}

/// "E2", "F#3", "Bb1", "C-1" or a MIDI number
pub fn parse_pitch(s: &str) -> Option<i32> {
    if let Ok(n) = s.parse::<i32>() {
        return (0..=127).contains(&n).then_some(n);
    }
    let (pc, used) = parse_pitch_class(s)?;
    let oct: i32 = s[used..].parse().ok()?;
    let p = (oct + 1) * 12 + pc;
    (0..=127).contains(&p).then_some(p)
}

pub fn chord_intervals(q: &str) -> Option<&'static [i32]> {
    Some(match q {
        "5" => &[0, 7, 12],
        "52" | "p" => &[0, 7],
        "oct" | "8" => &[0, 12],
        "maj" | "M" | "major" => &[0, 4, 7],
        "min" | "m" | "minor" => &[0, 3, 7],
        "dim" => &[0, 3, 6],
        "aug" => &[0, 4, 8],
        "sus2" => &[0, 2, 7],
        "sus4" | "sus" => &[0, 5, 7],
        "7" | "dom7" => &[0, 4, 7, 10],
        "maj7" | "M7" => &[0, 4, 7, 11],
        "min7" | "m7" => &[0, 3, 7, 10],
        "m7b5" => &[0, 3, 6, 10],
        "dim7" => &[0, 3, 6, 9],
        "6" => &[0, 4, 7, 9],
        "m6" | "min6" => &[0, 3, 7, 9],
        "add9" => &[0, 4, 7, 14],
        "madd9" => &[0, 3, 7, 14],
        "9" => &[0, 4, 7, 10, 14],
        "m9" | "min9" => &[0, 3, 7, 10, 14],
        "maj9" => &[0, 4, 7, 11, 14],
        _ => return None,
    })
}

pub const CHORD_NAMES: &str = "5 52 oct maj min dim aug sus2 sus4 7 maj7 min7 m7b5 dim7 6 m6 add9 madd9 9 m9 maj9";

/// A head is "E2", "E2:5", "60", or a drum name. Returns the pitches it stands for.
pub fn parse_head(head: &str, drums_ch: bool) -> Result<Vec<i32>, String> {
    let (root, quality) = match head.split_once(':') {
        Some((r, q)) => (r, Some(q)),
        None => (head, None),
    };
    if drums_ch {
        if let Some(d) = drums::drum_by_name(root) {
            return Ok(vec![d.note as i32]);
        }
        if let Ok(n) = root.parse::<i32>() {
            if drums::drum_by_note(n).is_some() {
                return Ok(vec![n]);
            }
        }
        // a note name addresses a key directly (kits with pieces mapped to notes)
        if root.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            if let Some(p) = parse_pitch(root).filter(|p| (0..=127).contains(p)) {
                return Ok(vec![p]);
            }
        }
        return Err(format!(
            "unknown drum '{}'. Drums: {} (or a note name such as C3 for a kit piece mapped to a note)",
            root,
            drums::DRUMS.iter().map(|d| d.name).collect::<Vec<_>>().join(" ")
        ));
    }
    let p = parse_pitch(root).ok_or_else(|| format!("bad pitch '{}' (expected like E2, F#3, Bb1 or a MIDI number)", root))?;
    match quality {
        None => Ok(vec![p]),
        Some(q) => {
            let iv = chord_intervals(q).ok_or_else(|| format!("unknown chord '{}' in '{}'. Chords: {}", q, head, CHORD_NAMES))?;
            Ok(iv.iter().map(|i| p + i).filter(|p| *p <= 127).collect())
        }
    }
}

enum Tok {
    Bar,
    Open,
    Close(u32),
    Item(String),
}

fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
    let ch: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < ch.len() {
        let c = ch[i];
        if c.is_whitespace() || c == ',' {
            i += 1;
        } else if c == '|' {
            out.push(Tok::Bar);
            i += 1;
        } else if c == '(' {
            out.push(Tok::Open);
            i += 1;
        } else if c == ')' {
            i += 1;
            let mut n = 1u32;
            if i < ch.len() && (ch[i] == 'x' || ch[i] == 'X') {
                let st = i + 1;
                let mut j = st;
                while j < ch.len() && ch[j].is_ascii_digit() {
                    j += 1;
                }
                if j > st {
                    n = ch[st..j].iter().collect::<String>().parse().unwrap_or(1);
                    i = j;
                }
            }
            if n == 0 || n > 512 {
                return Err("repeat count must be 1..512".into());
            }
            out.push(Tok::Close(n));
        } else {
            let st = i;
            if c == '[' {
                while i < ch.len() && ch[i] != ']' {
                    i += 1;
                }
                if i >= ch.len() {
                    return Err("unclosed '[' chord".into());
                }
            }
            while i < ch.len() && !ch[i].is_whitespace() && !matches!(ch[i], '|' | '(' | ')' | ',') {
                i += 1;
            }
            out.push(Tok::Item(ch[st..i].iter().collect()));
        }
    }
    Ok(out)
}

struct Melody {
    drums_ch: bool,
    bpb: f64,
    t: f64,
    dur: f64,
    vel: f32,
    notes: Vec<Note>,
    last: Vec<usize>,
    warnings: Vec<String>,
    bars: usize,
}

impl Melody {
    fn run(&mut self, toks: &[Tok]) -> Result<(), String> {
        let mut i = 0;
        while i < toks.len() {
            match &toks[i] {
                Tok::Bar => {
                    self.bars += 1;
                    let pos = self.t / self.bpb;
                    if (pos - pos.round()).abs() > 1e-6 && self.warnings.len() < 6 {
                        self.warnings.push(format!(
                            "bar line #{} is at beat {:.3}, not on a bar boundary (bar = {} beats)",
                            self.bars, self.t, self.bpb
                        ));
                    }
                }
                Tok::Open => {
                    let mut depth = 1;
                    let mut j = i + 1;
                    while j < toks.len() {
                        match toks[j] {
                            Tok::Open => depth += 1,
                            Tok::Close(_) => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        j += 1;
                    }
                    if j >= toks.len() {
                        return Err("unclosed '('".into());
                    }
                    let Tok::Close(n) = toks[j] else { unreachable!() };
                    for _ in 0..n {
                        self.run(&toks[i + 1..j])?;
                    }
                    i = j;
                }
                Tok::Close(_) => return Err("')' without '('".into()),
                Tok::Item(s) => self.item(s)?,
            }
            i += 1;
        }
        Ok(())
    }

    fn item(&mut self, s: &str) -> Result<(), String> {
        // split head and modifiers
        let (head, mods) = if let Some(rest) = s.strip_prefix('[') {
            let end = rest.find(']').ok_or("unclosed '['")?;
            (&s[..end + 2], &rest[end + 1..])
        } else {
            let mut cut = s.len();
            // a token made only of modifiers ("@64", "/8") just sets the sticky velocity / duration
            let bare = s.starts_with(['/', '=', '@']);
            for (i, c) in s.char_indices() {
                if (i > 0 || bare) && matches!(c, '/' | '=' | '@' | '!' | '?' | '*' | '\'' | '^' | '&' | '<' | '>') {
                    cut = i;
                    break;
                }
            }
            (&s[..cut], &s[cut..])
        };
        let (mut accent, mut ghost, mut mute, mut stacc) = (false, false, false, false);
        let (mut slide, mut vib, mut shape) = (0.0f32, 0.0f32, 0i8);
        let m: Vec<char> = mods.chars().collect();
        // optional signed number after a flag: "^-3", "&50"
        let number = |from: usize| -> (Option<f32>, usize) {
            let mut j = from;
            if j < m.len() && (m[j] == '-' || m[j] == '+') {
                j += 1;
            }
            while j < m.len() && (m[j].is_ascii_digit() || m[j] == '.') {
                j += 1;
            }
            (m[from..j].iter().collect::<String>().parse().ok(), j)
        };
        let mut i = 0;
        while i < m.len() {
            match m[i] {
                '/' => {
                    let st = i + 1;
                    let mut j = st;
                    while j < m.len() && m[j].is_ascii_digit() {
                        j += 1;
                    }
                    let n: f64 = m[st..j].iter().collect::<String>().parse().map_err(|_| format!("bad duration in '{}'", s))?;
                    if n <= 0.0 {
                        return Err(format!("bad duration in '{}'", s));
                    }
                    let mut d = 4.0 / n;
                    let mut add = d * 0.5;
                    while j < m.len() && m[j] == '.' {
                        d += add;
                        add *= 0.5;
                        j += 1;
                    }
                    if j < m.len() && m[j] == 't' {
                        d *= 2.0 / 3.0;
                        j += 1;
                    }
                    self.dur = d;
                    i = j;
                }
                '=' => {
                    let st = i + 1;
                    let mut j = st;
                    while j < m.len() && (m[j].is_ascii_digit() || m[j] == '.') {
                        j += 1;
                    }
                    let d: f64 = m[st..j].iter().collect::<String>().parse().map_err(|_| format!("bad '=beats' in '{}'", s))?;
                    if d <= 0.0 {
                        return Err(format!("bad '=beats' in '{}'", s));
                    }
                    self.dur = d;
                    i = j;
                }
                '@' => {
                    let st = i + 1;
                    let mut j = st;
                    while j < m.len() && m[j].is_ascii_digit() {
                        j += 1;
                    }
                    let v: f32 = m[st..j].iter().collect::<String>().parse().map_err(|_| format!("bad '@velocity' in '{}'", s))?;
                    self.vel = (v / 127.0).clamp(0.01, 1.0);
                    i = j;
                }
                '!' => {
                    accent = true;
                    i += 1;
                }
                '?' => {
                    ghost = true;
                    i += 1;
                }
                '*' => {
                    mute = true;
                    i += 1;
                }
                '\'' => {
                    stacc = true;
                    i += 1;
                }
                '^' => {
                    let (v, j) = number(i + 1);
                    slide = v.unwrap_or(-2.0).clamp(-12.0, 12.0);
                    i = j;
                }
                '&' => {
                    let (v, j) = number(i + 1);
                    vib = v.unwrap_or(35.0).clamp(0.0, 200.0);
                    i = j;
                }
                '<' => {
                    shape = 1;
                    i += 1;
                }
                '>' => {
                    shape = -1;
                    i += 1;
                }
                c => return Err(format!("unexpected '{}' in '{}'", c, s)),
            }
        }
        match head {
            "" => {
                if accent || ghost || mute || stacc || slide != 0.0 || vib != 0.0 || shape != 0 {
                    return Err(format!("'{}': flags need a note in front of them", s));
                }
                return Ok(());
            }
            "r" | "." | "_" | "-" | "R" => {
                self.t += self.dur;
                return Ok(());
            }
            "~" => {
                if self.last.is_empty() {
                    return Err("'~' (tie) has no note before it".into());
                }
                for &k in &self.last {
                    self.notes[k].len += self.dur;
                }
                self.t += self.dur;
                return Ok(());
            }
            _ => {}
        }
        let mut pitches = Vec::new();
        if let Some(inner) = head.strip_prefix('[') {
            for h in inner.trim_end_matches(']').split_whitespace() {
                pitches.extend(parse_head(h, self.drums_ch)?);
            }
            if pitches.is_empty() {
                return Err("empty chord '[]'".into());
            }
        } else {
            pitches = parse_head(head, self.drums_ch)?;
        }
        let mut vel = self.vel;
        if accent {
            vel = (vel * 1.25).min(1.0);
        }
        if ghost {
            vel *= 0.5;
        }
        self.last.clear();
        for p in pitches {
            self.last.push(self.notes.len());
            self.notes.push(Note { t: self.t, p, len: self.dur * if stacc { 0.5 } else { 1.0 }, vel, mute, slide, vib, shape });
        }
        self.t += self.dur;
        Ok(())
    }
}

pub fn parse_melody(src: &str, bpb: f64, drums_ch: bool) -> Result<Parsed, String> {
    let toks = tokenize(src)?;
    let mut m = Melody { drums_ch, bpb, t: 0.0, dur: 1.0, vel: 100.0 / 127.0, notes: vec![], last: vec![], warnings: vec![], bars: 0 };
    m.run(&toks)?;
    Ok(Parsed { notes: m.notes, beats: m.t, warnings: m.warnings })
}

fn parse_step_len(v: &Value) -> Result<f64, String> {
    if let Some(n) = v.as_f64() {
        if n > 0.0 {
            return Ok(n);
        }
    }
    if let Some(s) = v.as_str() {
        let s = s.trim();
        let (body, trip) = match s.strip_suffix('t') {
            Some(b) => (b, true),
            None => (s, false),
        };
        if let Some((a, b)) = body.split_once('/') {
            if let (Ok(a), Ok(b)) = (a.parse::<f64>(), b.parse::<f64>()) {
                if a > 0.0 && b > 0.0 {
                    return Ok(4.0 * a / b * if trip { 2.0 / 3.0 } else { 1.0 });
                }
            }
        }
    }
    Err("step must be a length in beats (0.25) or a note value (\"1/16\", \"1/8t\")".into())
}

/// Step-sequencer rows: {"step":"1/16", "kick":"x---x---", "snare":"----x---", "E2:5":"x~~~----"}
/// x hit, X accent, o ghost, 1-9 velocity, - . _ rest, ~ extend the previous hit, spaces and | ignored.
/// Rows shorter than the pattern are tiled to fill it.
pub fn parse_steps(obj: &Map<String, Value>, fill_beats: Option<f64>, drums_ch: bool) -> Result<Parsed, String> {
    let step = match obj.get("step") {
        Some(v) => parse_step_len(v)?,
        None => 0.25,
    };
    let mut notes: Vec<Note> = Vec::new();
    let mut beats = 0.0f64;
    let mut warnings = Vec::new();
    for (key, val) in obj {
        if key == "step" {
            continue;
        }
        let row = val.as_str().ok_or_else(|| format!("step row '{}' must be a string like \"x---x---\"", key))?;
        // "E(5,16)" = five hits spread evenly over sixteen steps
        let generated = crate::modify::euclid(row);
        let row = generated.as_deref().unwrap_or(row);
        let pitches = parse_head(key, drums_ch)?;
        let cells: Vec<char> = row.chars().filter(|c| !c.is_whitespace() && *c != '|').collect();
        if cells.is_empty() {
            continue;
        }
        let total = match fill_beats {
            Some(fb) => {
                let n = (fb / step).round() as usize;
                if n % cells.len() != 0 && warnings.len() < 6 {
                    warnings.push(format!("row '{}' has {} steps; the pattern has {} - the row is tiled and cut", key, cells.len(), n));
                }
                n.max(1)
            }
            None => cells.len(),
        };
        beats = beats.max(total as f64 * step);
        let mut last: Vec<usize> = Vec::new();
        for i in 0..total {
            let c = cells[i % cells.len()];
            let vel = match c {
                'x' => 0.8,
                'X' => 1.0,
                'o' => 0.45,
                '1'..='9' => (c as u8 - b'0') as f32 / 9.0,
                '-' | '.' | '_' => {
                    last.clear();
                    continue;
                }
                '~' | '=' => {
                    for &k in &last {
                        notes[k].len += step;
                    }
                    continue;
                }
                other => return Err(format!("row '{}': unexpected step '{}' (use x X o 1-9 - ~)", key, other)),
            };
            last.clear();
            for &p in &pitches {
                last.push(notes.len());
                notes.push(Note { t: i as f64 * step, p, len: step, vel, ..Note::default() });
            }
        }
    }
    Ok(Parsed { notes, beats, warnings })
}

/// Raw notes: [[start_beat, pitch, length_beats, velocity?, "m"?], ...] or objects {t,p,len,vel,mute}.
pub fn parse_raw(arr: &[Value], drums_ch: bool) -> Result<Parsed, String> {
    let mut notes = Vec::new();
    let mut beats = 0.0f64;
    let vel_of = |v: Option<&Value>| -> f32 {
        match v.and_then(|x| x.as_f64()) {
            Some(x) if x > 1.0 => (x / 127.0).min(1.0) as f32,
            Some(x) if x > 0.0 => x as f32,
            _ => 100.0 / 127.0,
        }
    };
    let pitches_of = |v: &Value| -> Result<Vec<i32>, String> {
        match v {
            Value::String(s) => parse_head(s, drums_ch),
            Value::Number(n) => {
                let p = n.as_i64().unwrap_or(-1) as i32;
                if (0..=127).contains(&p) {
                    Ok(vec![p])
                } else {
                    Err(format!("pitch {} out of range 0..127", n))
                }
            }
            _ => Err("pitch must be a name or a MIDI number".into()),
        }
    };
    for (i, item) in arr.iter().enumerate() {
        let (t, pv, len, vel, mute) = match item {
            Value::Array(a) if a.len() >= 3 => (
                a[0].as_f64(),
                &a[1],
                a[2].as_f64(),
                vel_of(a.get(3)),
                a.get(4).map(|m| m.as_bool().unwrap_or(m.as_str().is_some())).unwrap_or(false),
            ),
            Value::Object(o) => (
                o.get("t").and_then(|x| x.as_f64()),
                o.get("p").unwrap_or(&Value::Null),
                o.get("len").and_then(|x| x.as_f64()),
                vel_of(o.get("vel")),
                o.get("mute").and_then(|x| x.as_bool()).unwrap_or(false),
            ),
            _ => return Err(format!("note #{}: expected [start_beat, pitch, length_beats, velocity?]", i + 1)),
        };
        let (Some(t), Some(len)) = (t, len) else {
            return Err(format!("note #{}: start and length must be numbers (beats)", i + 1));
        };
        if t < 0.0 || len <= 0.0 {
            return Err(format!("note #{}: start must be >= 0 and length > 0", i + 1));
        }
        for p in pitches_of(pv)? {
            notes.push(Note { t, p, len, vel, mute, ..Note::default() });
        }
        beats = beats.max(t + len);
    }
    Ok(Parsed { notes, beats, warnings: vec![] })
}

// ---------------------------------------------------------------- theory

pub fn scale_intervals(name: &str) -> Option<&'static [i32]> {
    Some(match name.to_ascii_lowercase().as_str() {
        "major" | "ionian" | "maj" => &[0, 2, 4, 5, 7, 9, 11],
        "minor" | "aeolian" | "natural_minor" | "min" => &[0, 2, 3, 5, 7, 8, 10],
        "harmonic_minor" => &[0, 2, 3, 5, 7, 8, 11],
        "melodic_minor" => &[0, 2, 3, 5, 7, 9, 11],
        "dorian" => &[0, 2, 3, 5, 7, 9, 10],
        "phrygian" => &[0, 1, 3, 5, 7, 8, 10],
        "lydian" => &[0, 2, 4, 6, 7, 9, 11],
        "mixolydian" => &[0, 2, 4, 5, 7, 9, 10],
        "locrian" => &[0, 1, 3, 5, 6, 8, 10],
        "pentatonic_major" | "major_pentatonic" => &[0, 2, 4, 7, 9],
        "pentatonic_minor" | "minor_pentatonic" | "pentatonic" => &[0, 3, 5, 7, 10],
        "blues" => &[0, 3, 5, 6, 7, 10],
        "phrygian_dominant" => &[0, 1, 4, 5, 7, 8, 10],
        "chromatic" => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        _ => return None,
    })
}

pub const SCALE_NAMES: &str = "major minor harmonic_minor melodic_minor dorian phrygian lydian mixolydian locrian pentatonic_major pentatonic_minor blues phrygian_dominant chromatic";

/// Roman numeral -> (semitones above the tonic, chord quality). Upper case = major, lower = minor.
pub fn roman(num: &str, scale: &[i32]) -> Result<(i32, String), String> {
    let mut s = num;
    let mut acc = 0;
    while let Some(r) = s.strip_prefix('b') {
        acc -= 1;
        s = r;
    }
    while let Some(r) = s.strip_prefix('#') {
        acc += 1;
        s = r;
    }
    let letters: String = s.chars().take_while(|c| matches!(c, 'i' | 'v' | 'I' | 'V')).collect();
    let rest = &s[letters.len()..];
    let deg = match letters.to_ascii_lowercase().as_str() {
        "i" => 0,
        "ii" => 1,
        "iii" => 2,
        "iv" => 3,
        "v" => 4,
        "vi" => 5,
        "vii" => 6,
        _ => return Err(format!("bad roman numeral '{}'", num)),
    };
    let upper = letters.chars().next().unwrap().is_uppercase();
    let semis = scale.get(deg).copied().ok_or_else(|| format!("scale has no degree {}", deg + 1))? + acc;
    let quality = match rest {
        "" => if upper { "maj" } else { "min" }.to_string(),
        "7" => if upper { "7" } else { "min7" }.to_string(),
        "maj7" | "M7" => "maj7".to_string(),
        "o" | "dim" | "°" => "dim".to_string(),
        "+" | "aug" => "aug".to_string(),
        other => {
            chord_intervals(other).ok_or_else(|| format!("unknown chord suffix '{}' in '{}'", other, num))?;
            other.to_string()
        }
    };
    Ok((semis, quality))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitches() {
        assert_eq!(parse_pitch("C4"), Some(60));
        assert_eq!(parse_pitch("E2"), Some(40));
        assert_eq!(parse_pitch("Bb1"), Some(34));
        assert_eq!(parse_pitch("F#3"), Some(54));
        assert_eq!(pitch_name(40), "E2");
        assert_eq!(parse_pitch("H2"), None);
    }

    #[test]
    fn melody_durations_and_flags() {
        let p = parse_melody("E2/8* E2* G2:5/4 r/8 [C3 E3 G3]/2 | ~/4.", 4.0, false).unwrap();
        // 0.5 + 0.5 + 1 + 0.5 + 2 + 1.5
        assert!((p.beats - 6.0).abs() < 1e-9);
        assert!(p.notes[0].mute && p.notes[1].mute && !p.notes[2].mute);
        assert_eq!(p.notes.iter().filter(|n| n.t == 1.0).count(), 3); // power chord = 3 notes
        let chord: Vec<&Note> = p.notes.iter().filter(|n| n.t == 2.5).collect();
        assert_eq!(chord.len(), 3);
        assert!((chord[0].len - 3.5).abs() < 1e-9); // tie extended it
        assert_eq!(p.warnings.len(), 1); // the bar line is at beat 4.5
    }

    #[test]
    fn groups_triplets_and_velocity() {
        let p = parse_melody("(C4/8t D4 E4)x4 @64 G4/4! A4?", 4.0, false).unwrap();
        assert_eq!(p.notes.len(), 14);
        assert!((p.beats - 6.0).abs() < 1e-9);
        assert!((p.notes[12].vel - 64.0 / 127.0 * 1.25).abs() < 1e-6);
        assert!((p.notes[13].vel - 64.0 / 127.0 * 0.5).abs() < 1e-6);
    }

    #[test]
    fn step_rows_tile() {
        let o: Map<String, Value> = serde_json::from_str(r#"{"kick":"x---", "snare":"----X---", "hat":"x~x-"}"#).unwrap();
        let p = parse_steps(&o, Some(8.0), true).unwrap();
        assert_eq!(p.notes.iter().filter(|n| n.p == 36).count(), 8);
        assert_eq!(p.notes.iter().filter(|n| n.p == 38).count(), 4);
        assert!((p.beats - 8.0).abs() < 1e-9);
        assert!(parse_steps(&o, None, false).is_err()); // drum names are not pitches
    }

    #[test]
    fn roman_numerals() {
        let minor = scale_intervals("minor").unwrap();
        assert_eq!(roman("i", minor).unwrap(), (0, "min".to_string()));
        assert_eq!(roman("VI", minor).unwrap(), (8, "maj".to_string()));
        assert_eq!(roman("bII", minor).unwrap(), (1, "maj".to_string()));
        assert_eq!(roman("V7", minor).unwrap(), (7, "7".to_string()));
    }
}
