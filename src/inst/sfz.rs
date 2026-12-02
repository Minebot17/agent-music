//! SFZ player: deeply sampled instruments (many velocity layers, round robins, several
//! microphones) described by a text `.sfz` file that maps WAV/FLAC recordings to keys.
//!
//! Like the SoundFont player it reads a sample from disk only when a note first needs it and
//! keeps it cached (16-bit) while the server runs. Controllers are static: the values the library
//! sets as defaults are folded into each region when the file is parsed.

use super::{Expr, Instrument, NoteEv};
use crate::dsp::*;
use crate::params::{c, p, Kind, ParamDef};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

const TRANSPOSE: usize = 0;
const GAIN: usize = 1;
const RELEASE: usize = 2;
const VELOCITY: usize = 3;
const DRUMS: usize = 4;
const HUMANIZE: usize = 5;
const WIDTH: usize = 6;
const KEYSWITCH: usize = 7;
const RELEASE_SAMPLES: usize = 8;
const CLOSE: usize = 9;
const OVERHEAD: usize = 10;
const ROOM: usize = 11;
const DOUBLE: usize = 12;
const SPREAD: usize = 13;
const TIMING: usize = 14;
const DETUNE: usize = 15;
const MUTE_KEYSWITCH: usize = 16;
const FORCE: usize = 17;
const MONO: usize = 18;

static PARAMS: &[ParamDef] = &[
    p("transpose", 0.0, -36.0, 36.0, "transpose, semitones"),
    p("gain", 0.0, -36.0, 36.0, "output gain, dB"),
    p("release", 1.0, 0.1, 10.0, "release time multiplier"),
    p("velocity", 1.0, 0.0, 1.0, "how much velocity changes the level (the velocity layer still follows the note)"),
    c("drums", 0, &["off", "on"], "treat the channel as a drum kit: drum names in notation, notes ring out, no transpose"),
    p("humanize", 0.0, 0.0, 1.0, "random level and timing variation per hit (0.3 is a relaxed drummer)"),
    p("width", 1.0, 0.0, 1.5, "stereo width of stereo recordings"),
    p("keyswitch", -1.0, -1.0, 127.0, "articulation keyswitch note (-1 = the library's default)"),
    c("release_samples", 1, &["off", "on"], "play the library's release samples (hammer / damper noise) at note end"),
    p("close", 0.0, -60.0, 12.0, "multi-mic kits: level of the close microphones, dB"),
    p("overhead", 0.0, -60.0, 12.0, "multi-mic kits: level of the overhead microphones, dB"),
    p("room", 0.0, -60.0, 12.0, "multi-mic kits: level of the room / ambience microphones, dB (more room = bigger, less flat)"),
    c("double", 0, &["off", "on"], "double tracking: every note is played twice from different recordings, panned left and right"),
    p("spread", 1.0, 0.0, 1.0, "stereo separation of the two takes"),
    p("timing", 9.0, 0.0, 40.0, "random timing offset between the takes, ms"),
    p("detune", 5.0, 0.0, 25.0, "detune between the takes, cents"),
    p("mute_keyswitch", -1.0, -1.0, 127.0, "keyswitch note of the library's palm-mute articulation, used by notes flagged * (-1 = none)"),
    p("force", 1.0, 0.3, 2.0, "playing force: multiplies note velocity before the library picks its layer and brightness (1.2 = dig in)"),
    c("mono", 0, &["off", "left", "right", "sum"], "use one channel of stereo samples (libraries that record a different take on each side: left = a single take, for leads)"),
];

pub static KIND: Kind = Kind {
    name: "sfz",
    doc: "Deeply sampled instrument from an .sfz library: sample=<path to .sfz>, relative paths are looked up in ./sounds. catalog instrument=sfz lists the installed libraries.",
    params: PARAMS,
    presets: &[
        ("default", &[]),
        ("drum_kit", &[("drums", 1.0), ("humanize", 0.3)]),
        ("big_drum_kit", &[("drums", 1.0), ("humanize", 0.3), ("room", 4.0), ("overhead", 2.0)]),
        ("piano", &[("velocity", 0.9)]),
        ("rhythm_guitar", &[("velocity", 0.5), ("release_samples", 0.0), ("force", 1.2), ("gain", -12.0)]),
        ("lead_guitar", &[("velocity", 0.4), ("force", 1.15), ("mono", 1.0), ("gain", -8.0)]),
        ("bass_guitar", &[("velocity", 0.6), ("force", 1.1), ("gain", -8.0)]),
    ],
};

// ---------------------------------------------------------------- samples

pub struct Smp {
    rate: f32,
    ch: usize,
    frames: usize,
    data: Vec<i16>,
    /// false when only the beginning of the file was loaded
    complete: bool,
}

static SAMPLES: LazyLock<Mutex<HashMap<PathBuf, Arc<Smp>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Load at least the first `need` frames of a sample (usize::MAX = all of it). Long sustained
/// samples (a piano key rings for 20 s) are only read as far as the notes played need them.
fn load_sample(path: &Path, need: usize) -> Result<Arc<Smp>, String> {
    if let Some(s) = SAMPLES.lock().unwrap().get(path) {
        if s.complete || s.frames >= need {
            return Ok(s.clone());
        }
    }
    // read a little more than asked so that slightly longer notes do not reload the file
    let want = if need == usize::MAX { usize::MAX } else { need + need / 2 + 22050 };
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let smp = match ext.as_str() {
        "flac" => {
            let mut rd = claxon::FlacReader::open(path).map_err(|e| format!("{}: {}", path.display(), e))?;
            let info = rd.streaminfo();
            let src_ch = info.channels as usize;
            let ch = src_ch.min(2);
            let shift = info.bits_per_sample as i32 - 16;
            let mut data: Vec<i16> = Vec::with_capacity(info.samples.unwrap_or(0) as usize * ch);
            let mut blocks = rd.blocks();
            let mut buf = Vec::new();
            loop {
                let block = match blocks.read_next_or_eof(buf) {
                    Ok(Some(b)) => b,
                    Ok(None) => break,
                    Err(e) => return Err(format!("{}: {}", path.display(), e)),
                };
                let conv = |v: i32| -> i16 {
                    if shift > 0 {
                        (v >> shift) as i16
                    } else {
                        (v << -shift) as i16
                    }
                };
                for i in 0..block.duration() {
                    data.push(conv(block.sample(0, i)));
                    if ch > 1 {
                        data.push(conv(block.sample(1, i)));
                    }
                }
                buf = block.into_buffer();
                if data.len() / ch >= want {
                    break;
                }
            }
            let total = info.samples.unwrap_or(0) as usize;
            let frames = data.len() / ch;
            Smp { rate: info.sample_rate as f32, ch, frames, data, complete: want == usize::MAX || (total > 0 && frames >= total) }
        }
        "wav" => {
            let (rate, ch, mut data) = crate::wav::read_i16(&path.to_string_lossy())?;
            let total = data.len() / ch;
            if want < total {
                data.truncate(want * ch);
                data.shrink_to_fit();
            }
            Smp { rate: rate as f32, ch, frames: data.len() / ch, data, complete: want >= total }
        }
        other => return Err(format!("{}: unsupported sample format '.{}' (WAV and FLAC are supported)", path.display(), other)),
    };
    if smp.frames < 4 {
        return Err(format!("{}: empty sample", path.display()));
    }
    let smp = Arc::new(smp);
    SAMPLES.lock().unwrap().insert(path.to_path_buf(), smp.clone());
    Ok(smp)
}

/// Decode a whole WAV/FLAC file to float left/right (mono files give two equal channels).
pub fn read_audio(path: &Path) -> Result<(f32, Vec<f32>, Vec<f32>), String> {
    let s = load_sample(path, usize::MAX)?;
    let k = 1.0 / 32768.0;
    let l: Vec<f32> = (0..s.frames).map(|i| s.data[i * s.ch] as f32 * k).collect();
    let r: Vec<f32> = if s.ch == 2 { (0..s.frames).map(|i| s.data[i * 2 + 1] as f32 * k).collect() } else { l.clone() };
    Ok((s.rate, l, r))
}

// ---------------------------------------------------------------- .sfz parsing

#[derive(Clone)]
struct Region {
    sample: PathBuf,
    lokey: i32,
    hikey: i32,
    lovel: i32,
    hivel: i32,
    keycenter: i32,
    keytrack: f32,
    tune: f32,
    volume: f32,
    pan: f32,
    veltrack: f32,
    velcurve: Vec<(f32, f32)>,
    attack: f32,
    hold: f32,
    decay: f32,
    sustain: f32,
    release: f32,
    one_shot: bool,
    looping: bool,
    loop_range: Option<(f64, f64)>,
    offset: f64,
    end: Option<f64>,
    group: i64,
    off_by: i64,
    off_time: f32,
    polyphony: u32,
    seq_len: u32,
    seq_pos: u32,
    lorand: f32,
    hirand: f32,
    release_trigger: bool,
    rt_decay: f32,
    sw_last: Option<i32>,
    /// 0 close, 1 overhead, 2 room
    mic: u8,
    /// filter: cutoff in Hz (0 = none), velocity tracking in cents, high-pass instead of low-pass
    cutoff: f32,
    fil_veltrack: f32,
    fil_keytrack: f32,
    fil_hp: bool,
    /// filter envelope: depth in cents (0 = none), hold s, decay s, sustain 0..1
    fileg: (f32, f32, f32, f32),
    /// the library's own tone shaping: (frequency, Q, gain dB) bells
    eq: Vec<(f32, f32, f32)>,
    sw_label: Option<String>,
}

pub struct SfzFile {
    regions: Vec<Region>,
    default_switch: Option<i32>,
    pub summary: String,
}

static FILES: LazyLock<Mutex<HashMap<PathBuf, Arc<SfzFile>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The folders that hold sound libraries: ./sounds or `sounds` next to the build.
pub fn sounds_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("sounds")];
    if let Ok(exe) = std::env::current_exe() {
        for up in exe.ancestors().skip(1).take(4) {
            dirs.push(up.join("sounds"));
        }
    }
    dirs.into_iter().filter(|d| d.is_dir()).collect()
}

pub fn resolve_path(sample: Option<&str>) -> Result<PathBuf, String> {
    let s = sample.ok_or("an sfz channel needs sample=<path to an .sfz file> (catalog instrument=sfz lists installed libraries)")?;
    let direct = PathBuf::from(s);
    if direct.is_file() {
        return Ok(direct);
    }
    for d in sounds_dirs() {
        let cand = d.join(s);
        if cand.is_file() {
            return Ok(cand);
        }
    }
    let have = installed();
    Err(format!(
        "sfz file not found: {}. Installed libraries: {}",
        s,
        if have.is_empty() { "(none - put libraries into ./sounds)".to_string() } else { have.join(" | ") }
    ))
}

/// Every .sfz under the sounds folder, relative to it.
pub fn installed() -> Vec<String> {
    fn walk(dir: &Path, root: &Path, depth: usize, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.filter_map(|e| e.ok()) {
            let path = e.path();
            if path.is_dir() {
                if depth < 6 {
                    walk(&path, root, depth + 1, out);
                }
            } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("sfz")) {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    let mut out = Vec::new();
    if let Some(d) = sounds_dirs().into_iter().next() {
        walk(&d, &d, 0, &mut out);
    }
    out.sort();
    out
}

fn note_number(v: &str) -> Option<i32> {
    let v = v.trim();
    if let Ok(n) = v.parse::<i32>() {
        return Some(n);
    }
    // sfz note names: c4 = 60
    let (pc, used) = crate::notation::parse_pitch_class(v)?;
    let oct: i32 = v[used..].parse().ok()?;
    Some((oct + 1) * 12 + pc)
}

fn substitute(text: &str, defines: &[(String, String)]) -> String {
    if !text.contains('$') {
        return text.to_string();
    }
    let mut l = text.to_string();
    // names are kept longest first, so $ab is replaced before $a
    for (k, v) in defines {
        if l.contains(k.as_str()) {
            l = l.replace(k.as_str(), v);
        }
    }
    l
}

/// Read a file with #include and #define expanded (several directives may share a line) and
/// comments removed. Includes are resolved against the main file's folder first.
fn read_expanded(path: &Path, root: &Path, defines: &mut Vec<(String, String)>, depth: usize) -> Result<String, String> {
    if depth > 16 {
        return Err("sfz: #include nesting is too deep".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let text = String::from_utf8_lossy(&bytes);
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut out = String::new();
    for line in text.lines() {
        let mut rest = match line.find("//") {
            Some(i) => &line[..i],
            None => line,
        };
        loop {
            let (inc, def) = (rest.find("#include"), rest.find("#define"));
            let at = match (inc, def) {
                (None, None) => {
                    out.push_str(&substitute(rest, defines));
                    break;
                }
                (Some(a), Some(b)) => a.min(b),
                (Some(a), None) | (None, Some(a)) => a,
            };
            out.push_str(&substitute(&rest[..at], defines));
            out.push(' ');
            let after = &rest[at..];
            if after.starts_with("#include") {
                let body = &after[8..];
                let Some(q0) = body.find('"') else { break };
                let Some(q1) = body[q0 + 1..].find('"') else { break };
                let name = substitute(&body[q0 + 1..q0 + 1 + q1], defines).replace('\\', "/");
                let cands = [root.join(&name), dir.join(&name)];
                let file = cands.iter().find(|c| c.is_file()).ok_or_else(|| format!("{}: cannot find #include \"{}\"", path.display(), name))?;
                out.push_str(&read_expanded(file, root, defines, depth + 1)?);
                out.push('\n');
                rest = &body[q0 + q1 + 2..];
            } else {
                let body = after[7..].trim_start();
                let mut it = body.splitn(2, char::is_whitespace);
                let name = it.next().unwrap_or("").to_string();
                let tail = it.next().unwrap_or("").trim_start();
                // the value runs to the next whitespace (or directive)
                let vlen = tail.find(char::is_whitespace).unwrap_or(tail.len());
                let value = if tail.starts_with('#') { "" } else { &tail[..vlen] };
                if name.starts_with('$') {
                    defines.retain(|(k, _)| k != &name);
                    defines.push((name, substitute(value, defines)));
                    defines.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
                }
                rest = if tail.starts_with('#') { tail } else { &tail[vlen..] };
            }
        }
        out.push('\n');
    }
    Ok(out)
}

type Ops = Vec<(String, String)>;

/// Split into (header, opcodes). Opcode values may contain spaces (sample paths, labels).
fn sections(text: &str) -> Vec<(String, Ops)> {
    let mut out: Vec<(String, Ops)> = Vec::new();
    for raw in text.split_whitespace() {
        let mut tok = raw;
        while let Some(rest) = tok.strip_prefix('<') {
            match rest.find('>') {
                Some(i) => {
                    out.push((rest[..i].to_ascii_lowercase(), Vec::new()));
                    tok = &rest[i + 1..];
                }
                None => break,
            }
        }
        if tok.is_empty() {
            continue;
        }
        let Some((_, ops)) = out.last_mut() else { continue };
        match tok.split_once('=') {
            Some((k, v)) if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => ops.push((k.to_ascii_lowercase(), v.to_string())),
            _ => {
                if let Some(last) = ops.last_mut() {
                    last.1.push(' ');
                    last.1.push_str(tok);
                }
            }
        }
    }
    out
}

fn merge_ops(dst: &mut Ops, src: &Ops) {
    for (k, v) in src {
        match dst.iter_mut().find(|(dk, _)| dk == k) {
            Some(e) => e.1 = v.clone(),
            None => dst.push((k.clone(), v.clone())),
        }
    }
}

const NCC: usize = 1024;

impl SfzFile {
    pub fn open(path: &Path) -> Result<Arc<SfzFile>, String> {
        let key = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(f) = FILES.lock().unwrap().get(&key) {
            return Ok(f.clone());
        }
        let f = Arc::new(Self::parse(path)?);
        FILES.lock().unwrap().insert(key, f.clone());
        Ok(f)
    }

    fn parse(path: &Path) -> Result<SfzFile, String> {
        let dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        let mut defines = Vec::new();
        let text = read_expanded(path, &dir, &mut defines, 0)?;
        let secs = sections(&text);
        // pass 1: controller defaults
        let mut note_offset = 0i32;
        let mut cc = vec![0.0f32; NCC];
        cc[7] = 100.0 / 127.0;
        cc[10] = 0.5;
        cc[11] = 1.0;
        for (head, ops) in &secs {
            if head != "control" {
                continue;
            }
            for (k, v) in ops {
                let val = v.trim().parse::<f32>().unwrap_or(0.0);
                if k == "note_offset" {
                    note_offset = val as i32;
                } else if k == "octave_offset" {
                    note_offset += 12 * val as i32;
                } else if let Some(n) = k.strip_prefix("set_hdcc").or(k.strip_prefix("set_realcc")).and_then(|n| n.parse::<usize>().ok()) {
                    if n < NCC {
                        cc[n] = val.clamp(0.0, 1.0);
                    }
                } else if let Some(n) = k.strip_prefix("set_cc").and_then(|n| n.parse::<usize>().ok()) {
                    if n < NCC {
                        cc[n] = (val / 127.0).clamp(0.0, 1.0);
                    }
                }
            }
        }
        // pass 2: regions. A library may switch `default_path` between sections with further
        // <control> headers, so the path follows the file order here.
        let mut default_path = String::new();
        let (mut global, mut master, mut group): (Ops, Ops, Ops) = (vec![], vec![], vec![]);
        let mut regions = Vec::new();
        let mut default_switch: Option<i32> = None;
        let (mut no_sample, mut cc_off) = (0usize, 0usize);
        for (head, ops) in secs {
            match head.as_str() {
                "global" => {
                    global = ops;
                    master.clear();
                    group.clear();
                }
                "master" => {
                    master = ops;
                    group.clear();
                }
                "control" => {
                    if let Some((_, v)) = ops.iter().find(|(k, _)| k == "default_path") {
                        default_path = v.trim().replace('\\', "/");
                    }
                }
                "group" => group = ops,
                "region" => {
                    let mut all: Ops = Vec::new();
                    for src in [&global, &master, &group, &ops] {
                        merge_ops(&mut all, src);
                    }
                    if let Some((_, v)) = all.iter().find(|(k, _)| k == "sw_default") {
                        default_switch = note_number(v);
                    }
                    match build_region(&all, &dir, &default_path, note_offset, &cc) {
                        Ok(r) => regions.push(r),
                        Err(true) => cc_off += 1,
                        Err(false) => no_sample += 1,
                    }
                }
                _ => {}
            }
        }
        if regions.is_empty() {
            return Err(format!("{}: no playable regions found", path.display()));
        }
        if !regions[0].sample.is_file() {
            // a patch written to be #included keeps its sample paths relative to the master file:
            // look for the samples from the folders above
            let rel = regions[0].sample.strip_prefix(&dir).map(|p| p.to_path_buf()).unwrap_or_default();
            let mut up = dir.clone();
            for _ in 0..3 {
                let Some(parent) = up.parent() else { break };
                up = parent.to_path_buf();
                if up.join(&rel).is_file() {
                    for r in regions.iter_mut() {
                        if let Ok(tail) = r.sample.strip_prefix(&dir) {
                            r.sample = up.join(tail);
                        }
                    }
                    break;
                }
            }
        }
        let mut labels: std::collections::BTreeMap<i32, String> = std::collections::BTreeMap::new();
        for r in &regions {
            if let (Some(k), Some(l)) = (r.sw_last, &r.sw_label) {
                labels.entry(k).or_insert_with(|| l.clone());
            }
        }
        if default_switch.is_none() {
            let sus = |needle: &str| labels.iter().find(|(_, l)| l.to_ascii_lowercase().starts_with(needle)).map(|(k, _)| *k);
            default_switch = sus("sus_down").or(sus("sus")).or_else(|| regions.iter().filter_map(|r| r.sw_last).min());
        }
        let mut keys: Vec<i32> = regions.iter().filter(|r| !r.release_trigger).flat_map(|r| [r.lokey, r.hikey]).filter(|k| *k >= 0).collect();
        keys.sort();
        let files: std::collections::HashSet<&PathBuf> = regions.iter().map(|r| &r.sample).collect();
        let switches: std::collections::BTreeSet<i32> = regions.iter().filter_map(|r| r.sw_last).collect();
        let mics = [0u8, 1, 2].map(|m| regions.iter().filter(|r| r.mic == m).count());
        let mut summary = format!(
            "{} regions, {} sample files, keys {}..{}",
            regions.len(),
            files.len(),
            crate::notation::pitch_name(*keys.first().unwrap_or(&0)),
            crate::notation::pitch_name(*keys.last().unwrap_or(&127))
        );
        if mics[1] + mics[2] > 0 {
            summary.push_str(&format!(", microphones: close {} / overhead {} / room {} regions", mics[0], mics[1], mics[2]));
        }
        if !switches.is_empty() {
            let named: Vec<String> = switches.iter().map(|k| match labels.get(k) {
                Some(l) => format!("{} {}", k, l),
                None => k.to_string(),
            }).collect();
            summary.push_str(&format!(", articulations by keyswitch (default {}): {}", default_switch.unwrap_or(-1), named.join(", ")));
        }
        if regions.iter().any(|r| r.release_trigger) {
            summary.push_str(", has release samples");
        }
        if cc_off + no_sample > 0 {
            summary.push_str(&format!(" ({} regions switched off by the library's default controllers, {} without a sample file)", cc_off, no_sample));
        }
        Ok(SfzFile { regions, default_switch, summary })
    }

    /// Notes mapped one-to-one to a sample (for drum kits: which pieces exist).
    pub fn keys(&self) -> Vec<i32> {
        let mut k: Vec<i32> = Vec::new();
        for r in self.regions.iter().filter(|r| !r.release_trigger) {
            if r.hikey - r.lokey <= 1 && r.lokey >= 0 {
                for n in r.lokey..=r.hikey {
                    k.push(n);
                }
            }
        }
        k.sort();
        k.dedup();
        k
    }
}

/// Err(true): switched off by controller defaults; Err(false): nothing to play.
fn build_region(ops: &Ops, dir: &Path, default_path: &str, note_offset: i32, cc: &[f32]) -> Result<Region, bool> {
    let get = |k: &str| ops.iter().find(|(ok, _)| ok == k).map(|(_, v)| v.trim());
    let f = |k: &str, d: f32| get(k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(d);
    let sample = get("sample").ok_or(false)?;
    if sample.starts_with('*') {
        return Err(false); // built-in oscillators (*sine, *silence)
    }
    let rel = format!("{}{}", default_path, sample.replace('\\', "/"));
    let file_name = sample.rsplit(['/', '\\']).next().unwrap_or(sample).to_ascii_lowercase();
    let mic = if file_name.contains("-amb") || file_name.contains("room") {
        2
    } else if file_name.contains("-oh") || file_name.contains("overhead") {
        1
    } else {
        0
    };
    let mut r = Region {
        sample: dir.join(rel),
        lokey: 0,
        hikey: 127,
        lovel: f("lovel", 0.0) as i32,
        hivel: f("hivel", 127.0) as i32,
        keycenter: 60,
        keytrack: f("pitch_keytrack", 100.0),
        tune: f("transpose", 0.0) * 100.0 + f("tune", 0.0) + f("pitch", 0.0),
        volume: f("volume", 0.0),
        pan: f("pan", 0.0),
        veltrack: f("amp_veltrack", 100.0) / 100.0,
        velcurve: Vec::new(),
        attack: f("ampeg_attack", 0.0),
        hold: f("ampeg_hold", 0.0),
        decay: f("ampeg_decay", 0.0),
        sustain: (f("ampeg_sustain", 100.0) / 100.0).clamp(0.0, 1.0),
        release: f("ampeg_release", 0.03),
        one_shot: false,
        looping: false,
        loop_range: None,
        offset: f("offset", 0.0) as f64,
        end: get("end").and_then(|v| v.parse::<f64>().ok()).filter(|e| *e > 0.0),
        group: get("group").and_then(|v| v.parse().ok()).unwrap_or(0),
        off_by: get("off_by").and_then(|v| v.parse().ok()).unwrap_or(0),
        off_time: f("off_time", 0.006),
        polyphony: f("note_polyphony", 0.0) as u32,
        seq_len: f("seq_length", 1.0) as u32,
        seq_pos: f("seq_position", 1.0) as u32,
        lorand: f("lorand", 0.0),
        hirand: f("hirand", 1.0),
        release_trigger: false,
        rt_decay: f("rt_decay", 0.0),
        sw_last: get("sw_last").and_then(note_number),
        mic,
        cutoff: f("cutoff", 0.0),
        fil_veltrack: f("fil_veltrack", 0.0),
        fil_keytrack: f("fil_keytrack", 0.0),
        fil_hp: get("fil_type").is_some_and(|t| t.starts_with("hpf")),
        fileg: (f("fileg_depth", 0.0), f("fileg_hold", 0.0), f("fileg_decay", 0.0), (f("fileg_sustain", 100.0) / 100.0).clamp(0.0, 1.0)),
        eq: Vec::new(),
        sw_label: get("sw_label").map(|l| l.to_string()),
    };
    for band in 1..=3 {
        let freq = f(&format!("eq{}_freq", band), 0.0);
        if freq <= 0.0 {
            continue;
        }
        let mut gain = f(&format!("eq{}_gain", band), 0.0);
        let prefix = [format!("eq{}_gaincc", band), format!("eq{}_gain_oncc", band)];
        for (k, v) in ops {
            if let Some(n) = prefix.iter().find_map(|p| k.strip_prefix(p.as_str())).and_then(|n| n.parse::<usize>().ok()).filter(|n| *n < NCC) {
                gain += cc[n] * v.trim().parse::<f32>().unwrap_or(0.0);
            }
        }
        if gain.abs() > 0.2 {
            // bandwidth in octaves -> Q
            let bw = f(&format!("eq{}_bw", band), 1.0).clamp(0.1, 6.0);
            let q = 1.0 / (2.0 * (std::f32::consts::LN_2 / 2.0 * bw).sinh());
            r.eq.push((freq, q, gain));
        }
    }
    if let Some(k) = get("key").and_then(note_number) {
        r.lokey = k;
        r.hikey = k;
        r.keycenter = k;
    }
    if let Some(k) = get("lokey").and_then(note_number) {
        r.lokey = k;
    }
    if let Some(k) = get("hikey").and_then(note_number) {
        r.hikey = k;
    }
    if let Some(k) = get("pitch_keycenter").and_then(note_number) {
        r.keycenter = k;
    }
    if r.lokey < 0 || r.hikey < 0 {
        return Err(false); // controller-triggered noises (pedals)
    }
    r.lokey += note_offset;
    r.hikey += note_offset;
    r.keycenter += note_offset;
    match get("loop_mode").or(get("loopmode")) {
        Some("one_shot") => r.one_shot = true,
        Some("loop_continuous") | Some("loop_sustain") => r.looping = true,
        _ => {}
    }
    if let (Some(a), Some(b)) = (get("loop_start").or(get("loopstart")), get("loop_end").or(get("loopend"))) {
        if let (Ok(a), Ok(b)) = (a.parse::<f64>(), b.parse::<f64>()) {
            if b > a + 8.0 {
                r.loop_range = Some((a, b));
            }
        }
    }
    match get("trigger") {
        Some("release") | Some("release_key") => r.release_trigger = true,
        Some("first") | Some("legato") => return Err(false),
        _ => {}
    }
    let mut amp = f("amplitude", 100.0) / 100.0;
    // controller value shaped by the opcode's `<name>_curveccN` (built-in curves: 1 bipolar, 2 inverted, 3 bipolar inverted)
    let shaped = |names: &[&str], n: usize| -> f32 {
        let x = cc[n];
        let curve = names.iter().find_map(|nm| get(&format!("{}_curvecc{}", nm, n))).and_then(|c| c.parse::<u32>().ok()).unwrap_or(0);
        match curve {
            1 => 2.0 * x - 1.0,
            2 => 1.0 - x,
            3 => 1.0 - 2.0 * x,
            // 4..6 only bend the scale of a level control; they stay linear so that libraries
            // keep the level they have always had here
            _ => x,
        }
    };
    for (k, v) in ops {
        let val = v.trim().parse::<f32>().unwrap_or(0.0);
        let num = |prefixes: &[&str]| -> Option<usize> { prefixes.iter().find_map(|p| k.strip_prefix(p)).and_then(|n| n.parse::<usize>().ok()).filter(|n| *n < NCC) };
        if k.starts_with("on_locc") || k.starts_with("on_hicc") || k.starts_with("start_locc") {
            return Err(false); // started by moving a controller
        } else if let Some(n) = num(&["locc"]) {
            if cc[n] * 127.0 < val - 0.001 {
                return Err(true);
            }
        } else if let Some(n) = num(&["hicc"]) {
            if cc[n] * 127.0 > val + 0.001 {
                return Err(true);
            }
        } else if let Some(n) = num(&["amplitude_oncc", "amplitude_cc"]) {
            amp *= shaped(&["amplitude"], n) * val / 100.0;
        } else if let Some(n) = num(&["volume_oncc", "gain_oncc", "gain_cc", "volume_cc"]) {
            r.volume += shaped(&["volume", "gain"], n) * val;
        } else if let Some(n) = num(&["pan_oncc", "pan_cc"]) {
            r.pan += shaped(&["pan"], n) * val;
        } else if let Some(n) = num(&["amp_velcurve_"]) {
            r.velcurve.push((n as f32 / 127.0, val));
        } else if let Some(n) = num(&["pitch_oncc", "tune_oncc", "tune_cc"]) {
            r.tune += shaped(&["tune", "pitch"], n) * val;
        } else if let Some(n) = num(&["ampeg_decaycc", "ampeg_decay_oncc"]) {
            r.decay += cc[n] * val;
        } else if let Some(n) = num(&["ampeg_sustaincc", "ampeg_sustain_oncc"]) {
            r.sustain = (r.sustain + cc[n] * val / 100.0).clamp(0.0, 1.0);
        } else if let Some(n) = num(&["ampeg_releasecc", "ampeg_release_oncc"]) {
            r.release += cc[n] * val;
        } else if let Some(n) = num(&["ampeg_attackcc", "ampeg_attack_oncc"]) {
            r.attack += cc[n] * val;
        }
    }
    if amp <= 0.0001 {
        return Err(true);
    }
    r.volume += 20.0 * amp.log10();
    r.pan = (r.pan / 100.0).clamp(-1.0, 1.0);
    r.velcurve.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    Ok(r)
}

// ---------------------------------------------------------------- voices

struct Voice {
    active: bool,
    smp: Arc<Smp>,
    pos: f64,
    inc: f64,
    end: f64,
    loop_range: Option<(f64, f64)>,
    gl: f32,
    gr: f32,
    width: f32,
    stage: u8,
    env: f32,
    a_inc: f32,
    hold: usize,
    d_coef: f32,
    sustain: f32,
    r_coef: f32,
    gate: usize,
    wait: usize,
    key: i32,
    group: i64,
    off_by: i64,
    off_coef: f32,
    hit: u64,
    filter: Option<[Biquad; 2]>,
    /// filter envelope state: base cutoff, depth (cents), hold left (ticks), decay coefficient, sustain, level, tick counter
    fe_base: f32,
    fe_depth: f32,
    fe_hold: u32,
    fe_coef: f32,
    fe_sus: f32,
    fe_env: f32,
    fe_ctl: u32,
    fe_open: bool,
    fe_hp: bool,
    eq: Vec<[Biquad; 2]>,
    mono: u8,
    expr: Expr,
    base_inc: f64,
    xg: f32,
    ctl: u32,
}

const MAX_VOICES: usize = 256;

pub struct Sfz {
    sr: f32,
    v: Vec<f32>,
    file: Arc<SfzFile>,
    voices: Vec<Voice>,
    rng: Rng,
    hit: u64,
    seq: HashMap<i32, u32>,
    /// release samples waiting for their note to end: (samples left, key, velocity, note seconds)
    pending: Vec<(usize, i32, f32, f32)>,
    has_release: bool,
    has_key: [bool; 128],
    /// expression of the note being started
    expr: Expr,
}

impl Sfz {
    pub fn new(sr: f32, seed: u32, path: Option<&str>, vals: &[f32]) -> Result<Self, String> {
        let file = SfzFile::open(&resolve_path(path)?)?;
        let has_release = file.regions.iter().any(|r| r.release_trigger);
        let mut has_key = [false; 128];
        for r in file.regions.iter().filter(|r| !r.release_trigger) {
            for k in r.lokey.max(0)..=r.hikey.min(127) {
                has_key[k as usize] = true;
            }
        }
        Ok(Sfz { sr, v: vals.to_vec(), file, voices: Vec::new(), rng: Rng::new(seed ^ 0x5F7), hit: 0, seq: HashMap::new(), pending: Vec::new(), has_release, has_key, expr: Expr::default() })
    }

    #[allow(clippy::too_many_arguments)]
    fn start(&mut self, r: &Region, key: i32, vel: f32, len: usize, release_secs: Option<f32>, wait: usize, level: f32, side: Option<(f32, f32)>) {
        let v = &self.v;
        let sr = self.sr;
        let drums = v[DRUMS] >= 0.5;
        let is_release = release_secs.is_some();
        let release_time = if is_release { r.release.max(0.3) } else { (r.release * v[RELEASE]).max(0.004) };
        let rings_out = drums || r.one_shot || is_release || r.looping;
        // pitch shift inside a zone is small, so 1.6x the note's duration is always enough
        let need = if rings_out { usize::MAX } else { ((len as f64 + (release_time as f64 + 0.3) * sr as f64) * 1.6) as usize + r.offset as usize };
        let Ok(smp) = load_sample(&r.sample, need) else { return };
        let hit = self.hit;
        // choke groups (closed hi-hat stops the open one) and per-note polyphony (a new kick
        // fades the ring of the previous one)
        let mut same = 0u32;
        for o in self.voices.iter_mut().filter(|o| o.active && o.stage < 5 && o.hit != hit) {
            if r.group != 0 && o.off_by == r.group {
                o.stage = 5;
                o.r_coef = o.off_coef;
            } else if r.polyphony > 0 && o.key == key && o.group == r.group {
                same += 1;
                if same >= r.polyphony {
                    o.stage = 5;
                    o.r_coef = o.off_coef;
                }
            }
        }
        let cents = (key - r.keycenter) as f32 * r.keytrack + r.tune + side.map(|s| s.1).unwrap_or(0.0);
        let inc = 2f64.powf(cents as f64 / 1200.0) * smp.rate as f64 / sr as f64;
        let vgain = if !r.velcurve.is_empty() {
            // explicit velocity curve: linear between the given points, (0,0) and (1,1) implied
            let (mut x0, mut y0) = (0.0f32, 0.0f32);
            let (mut x1, mut y1) = (1.0f32, 1.0f32);
            for &(x, y) in &r.velcurve {
                if x <= vel {
                    (x0, y0) = (x, y);
                } else {
                    (x1, y1) = (x, y);
                    break;
                }
            }
            if vel >= r.velcurve.last().unwrap().0 {
                r.velcurve.last().unwrap().1
            } else {
                y0 + (y1 - y0) * ((vel - x0) / (x1 - x0).max(1e-4))
            }
        } else {
            // standard sfz curve: amplitude follows velocity squared
            let vt = r.veltrack;
            if vt >= 0.0 {
                1.0 - vt + vt * vel * vel
            } else {
                1.0 + vt * vel * vel
            }
        };
        let vgain = 1.0 - v[VELOCITY] + v[VELOCITY] * vgain;
        let mic_db = [v[CLOSE], v[OVERHEAD], v[ROOM]][r.mic as usize];
        let mut db = r.volume + v[GAIN] + mic_db;
        if let Some(secs) = release_secs {
            db -= r.rt_decay * secs;
        }
        let g = db_to_lin(db) * vgain * level;
        let (pl, pr) = pan_gains(match side {
            Some((pan, _)) => (r.pan * (1.0 - pan.abs()) + pan).clamp(-1.0, 1.0),
            None => r.pan,
        });
        let end = r.end.map(|e| e + 1.0).unwrap_or(smp.frames as f64).min(smp.frames as f64 - 1.0).max(1.0);
        let fil_base = r.cutoff * 2f32.powf((r.fil_veltrack * vel + r.fil_keytrack * (key - 60) as f32) / 1200.0);
        // a filter envelope moves the cutoff during the note (bright attack that mellows)
        let has_eg = r.cutoff > 0.0 && r.fileg.0 != 0.0;
        let filter = if has_eg {
            Some([Biquad::new(if r.fil_hp { Bq::Hp } else { Bq::Lp }, sr, fil_base.clamp(40.0, 16000.0), 0.707, 0.0); 2])
        } else {
            (r.cutoff > 0.0)
                .then_some(fil_base)
                .filter(|fc| if r.fil_hp { *fc > 25.0 } else { *fc < 16000.0 && *fc < sr * 0.45 })
                .map(|fc| [Biquad::new(if r.fil_hp { Bq::Hp } else { Bq::Lp }, sr, fc.max(40.0), 0.707, 0.0); 2])
        };
        let vo = Voice {
            active: true,
            expr: if is_release { Expr::default() } else { self.expr },
            base_inc: inc,
            xg: if !is_release && self.expr.active() { 0.0 } else { 1.0 },
            ctl: 0,
            filter,
            fe_base: fil_base,
            fe_depth: if has_eg { r.fileg.0 } else { 0.0 },
            fe_hold: (r.fileg.1 * sr / 64.0) as u32,
            fe_coef: (-4.0 / (r.fileg.2.max(0.005) * sr / 64.0)).exp(),
            fe_sus: r.fileg.3,
            fe_env: 1.0,
            fe_ctl: 0,
            fe_open: false,
            fe_hp: r.fil_hp,
            eq: r.eq.iter().map(|&(freq, q, gain)| [Biquad::new(Bq::Peak, sr, freq, q, gain); 2]).collect(),
            mono: v[MONO] as u8,
            pos: r.offset.min(end - 1.0),
            inc,
            end,
            loop_range: if r.looping { r.loop_range.or(Some((0.0, end))) } else { None },
            gl: g * pl,
            gr: g * pr,
            width: v[WIDTH],
            stage: 1,
            env: if r.attack <= 0.0005 { 1.0 } else { 0.0 },
            a_inc: 1.0 / (r.attack.max(0.0005) * sr),
            hold: (r.hold * sr) as usize,
            d_coef: db_to_lin(-100.0 / (r.decay.max(0.001) * sr)),
            sustain: if r.decay <= 0.0 { 1.0 } else { r.sustain },
            r_coef: db_to_lin(-100.0 / (release_time * sr)),
            gate: if drums || r.one_shot || is_release { usize::MAX } else { len.max(1) },
            wait,
            key,
            group: r.group,
            off_by: r.off_by,
            off_coef: db_to_lin(-100.0 / (r.off_time.clamp(0.004, 5.0) * sr)),
            hit,
            smp,
        };
        if let Some(slot) = self.voices.iter_mut().find(|x| !x.active) {
            *slot = vo;
        } else if self.voices.len() < MAX_VOICES {
            self.voices.push(vo);
        } else {
            let oldest = self.voices.iter_mut().min_by_key(|x| x.hit).unwrap();
            *oldest = vo;
        }
    }

    /// Regions that sound for this key / velocity / round-robin state.
    fn select(&self, key: i32, vel127: i32, count: u32, rnd: f32, release: bool, switch: Option<i32>) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, r) in self.file.regions.iter().enumerate() {
            if r.release_trigger != release || key < r.lokey || key > r.hikey || vel127 < r.lovel || vel127 > r.hivel {
                continue;
            }
            if r.seq_len > 1 && (count % r.seq_len) + 1 != r.seq_pos {
                continue;
            }
            if rnd < r.lorand || (rnd >= r.hirand && r.hirand < 1.0) {
                continue;
            }
            if r.sw_last.is_some() && r.sw_last != switch {
                continue;
            }
            out.push(i);
        }
        out
    }

    fn trigger(&mut self, key: i32, vel: f32, len: usize, release_secs: Option<f32>, muted: bool) {
        let vel127 = ((vel * 127.0).round() as i32).clamp(1, 127);
        let file = self.file.clone();
        let release = release_secs.is_some();
        let switch = if muted && self.v[MUTE_KEYSWITCH] >= 0.0 {
            Some(self.v[MUTE_KEYSWITCH] as i32)
        } else if self.v[KEYSWITCH] >= 0.0 {
            Some(self.v[KEYSWITCH] as i32)
        } else {
            file.default_switch
        };
        let count = if release {
            0
        } else {
            let c = self.seq.entry(key).or_insert(0);
            *c += 1;
            *c - 1
        };
        let rnd = self.rng.uni();
        let hum = self.v[HUMANIZE];
        // one gesture per hit: every microphone of that hit gets the same variation
        let level = if release { 1.0 } else { db_to_lin(self.rng.bi() * 2.0 * hum) };
        let wait = if release { 0 } else { (self.rng.uni() * 0.010 * hum * self.sr) as usize };
        self.hit += 1;
        let first = self.select(key, vel127, count, rnd, release, switch);
        let double = self.v[DOUBLE] >= 0.5 && self.v[DRUMS] < 0.5 && !release;
        if !double {
            for &i in &first {
                self.start(&file.regions[i], key, vel, len, release_secs, wait, level, None);
            }
            return;
        }
        // Double tracking: the second take must be a different recording - the next round robin
        // if the library has one, otherwise the sample of a neighbouring key, retuned.
        let files = |sel: &[usize]| -> Vec<&std::path::PathBuf> { sel.iter().map(|&i| &file.regions[i].sample).collect() };
        let mut second = self.select(key, vel127, count + 1, (rnd + 0.37).fract(), release, switch);
        if second.is_empty() || files(&second) == files(&first) {
            for shift in [1, -1, 2, -2, 3, -3, 4, -4] {
                let alt = self.select(key + shift, vel127, count, rnd, release, switch);
                if !alt.is_empty() && files(&alt) != files(&first) {
                    second = alt;
                    break;
                }
            }
        }
        let (spread, detune) = (self.v[SPREAD], self.v[DETUNE]);
        let late = (self.rng.uni() * self.v[TIMING] * 0.001 * self.sr) as usize;
        let jitter = self.rng.bi() * 1.5;
        for &i in &first {
            self.start(&file.regions[i], key, vel, len, release_secs, wait, level, Some((-spread, -0.5 * detune)));
        }
        self.hit += 1;
        for &i in &second {
            self.start(&file.regions[i], key, vel, len, release_secs, wait + late, level, Some((spread, 0.5 * detune + jitter)));
        }
    }
}

impl Instrument for Sfz {
    fn set_params(&mut self, v: &[f32]) {
        self.v.copy_from_slice(v);
    }

    fn note_on(&mut self, ev: &NoteEv) {
        let drums = self.v[DRUMS] >= 0.5;
        let mut key = if drums { ev.pitch } else { (ev.pitch + self.v[TRANSPOSE].round() as i32).clamp(0, 127) };
        if drums && !self.has_key[key.clamp(0, 127) as usize] {
            // the kit has no such piece: play the nearest equivalent (General MIDI drum notes)
            let alt: &[i32] = match key {
                50 => &[48, 47, 45],
                48 => &[47, 50, 45],
                47 => &[48, 45],
                45 => &[47, 43, 41],
                43 => &[41, 45],
                41 => &[43, 45],
                44 => &[42],
                46 => &[42],
                40 => &[38],
                37 | 39 => &[38],
                35 => &[36],
                36 => &[35],
                57 => &[49, 52],
                49 => &[57],
                55 => &[49, 57],
                52 => &[57, 49],
                53 | 59 => &[51],
                51 => &[59, 53],
                _ => &[],
            };
            if let Some(k) = alt.iter().copied().find(|k| self.has_key[*k as usize]) {
                key = k;
            }
        }
        let mut vel = (ev.vel * self.v[FORCE]).clamp(0.02, 1.0);
        if drums && self.v[HUMANIZE] > 0.0 {
            // a drummer never hits twice with the same force: this also varies the velocity layer
            vel = (vel * (1.0 + self.rng.bi() * 0.10 * self.v[HUMANIZE])).clamp(0.02, 1.0);
        }
        if !drums {
            // a re-struck key damps its previous note
            let fast = db_to_lin(-100.0 / (0.15 * self.sr));
            for o in self.voices.iter_mut().filter(|o| o.active && o.key == key && o.stage < 5 && o.gate != usize::MAX) {
                o.stage = 5;
                o.r_coef = o.r_coef.min(fast);
            }
        }
        self.expr = if drums { Expr::default() } else { Expr::new(ev, self.sr, 32) };
        self.trigger(key, vel, ev.len, None, ev.mute);
        if self.has_release && !drums && self.v[RELEASE_SAMPLES] >= 0.5 {
            self.pending.push((ev.len.max(1), key, vel, ev.len as f32 / self.sr));
        }
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        const S: f32 = 1.0 / 32768.0;
        if !self.pending.is_empty() {
            // release samples start when their note ends
            let n = l.len();
            let mut due: Vec<(i32, f32, f32)> = Vec::new();
            self.pending.retain_mut(|p| {
                if p.0 <= n {
                    due.push((p.1, p.2, p.3));
                    false
                } else {
                    p.0 -= n;
                    true
                }
            });
            for (key, vel, secs) in due {
                self.trigger(key, vel, 0, Some(secs), false);
            }
        }
        let out_sr = self.sr;
        for vo in self.voices.iter_mut().filter(|x| x.active) {
            let smp = vo.smp.clone();
            let d: &[i16] = &smp.data;
            let stereo = smp.ch == 2;
            let last = smp.frames - 2;
            for i in 0..l.len() {
                if vo.wait > 0 {
                    vo.wait -= 1;
                    continue;
                }
                if vo.stage < 5 {
                    if vo.gate == 0 {
                        vo.stage = 5;
                    } else if vo.gate != usize::MAX {
                        vo.gate -= 1;
                    }
                }
                match vo.stage {
                    1 => {
                        vo.env += vo.a_inc;
                        if vo.env >= 1.0 {
                            vo.env = 1.0;
                            vo.stage = 2;
                        }
                    }
                    2 => {
                        if vo.hold == 0 {
                            vo.stage = if vo.sustain >= 1.0 { 4 } else { 3 };
                        } else {
                            vo.hold -= 1;
                        }
                    }
                    3 => {
                        vo.env *= vo.d_coef;
                        if vo.env <= vo.sustain {
                            vo.env = vo.sustain;
                            vo.stage = 4;
                        }
                        if vo.env < 1e-5 {
                            vo.active = false;
                            break;
                        }
                    }
                    4 => {}
                    _ => {
                        vo.env *= vo.r_coef;
                        if vo.env < 1e-5 {
                            vo.active = false;
                            break;
                        }
                    }
                }
                if vo.expr.active() {
                    if vo.ctl == 0 {
                        let (ratio, g) = vo.expr.tick();
                        vo.inc = vo.base_inc * ratio;
                        vo.xg = g;
                    }
                    vo.ctl = (vo.ctl + 1) & 31;
                }
                let ip = (vo.pos as usize).min(last);
                let f = (vo.pos - ip as f64) as f32;
                let (mut sl, mut sr_) = if stereo {
                    let a = d[ip * 2] as f32;
                    let b = d[ip * 2 + 1] as f32;
                    (a + (d[ip * 2 + 2] as f32 - a) * f, b + (d[ip * 2 + 3] as f32 - b) * f)
                } else {
                    let a = d[ip] as f32;
                    let m = a + (d[ip + 1] as f32 - a) * f;
                    (m, m)
                };
                if stereo && vo.mono != 0 {
                    match vo.mono {
                        1 => sr_ = sl,
                        2 => sl = sr_,
                        _ => {
                            sl = (sl + sr_) * 0.5;
                            sr_ = sl;
                        }
                    }
                }
                if let Some(flt) = vo.filter.as_mut() {
                    if vo.fe_depth != 0.0 {
                        if vo.fe_ctl == 0 {
                            let fc = vo.fe_base * 2f32.powf(vo.fe_depth * vo.fe_env / 1200.0);
                            vo.fe_open = if vo.fe_hp { fc < 25.0 } else { fc > 16000.0 || fc > out_sr * 0.45 };
                            if !vo.fe_open {
                                let kind = if vo.fe_hp { Bq::Hp } else { Bq::Lp };
                                flt[0].set(kind, out_sr, fc.max(40.0), 0.707, 0.0);
                                flt[1].set(kind, out_sr, fc.max(40.0), 0.707, 0.0);
                            }
                            if vo.fe_hold > 0 {
                                vo.fe_hold -= 1;
                            } else {
                                vo.fe_env = vo.fe_sus + (vo.fe_env - vo.fe_sus) * vo.fe_coef;
                            }
                        }
                        vo.fe_ctl = (vo.fe_ctl + 1) & 63;
                    }
                    if !vo.fe_open {
                        sl = flt[0].tick(sl);
                        sr_ = if stereo { flt[1].tick(sr_) } else { sl };
                    }
                }
                for band in vo.eq.iter_mut() {
                    sl = band[0].tick(sl);
                    sr_ = if stereo && vo.mono == 0 { band[1].tick(sr_) } else { sl };
                }
                let e = vo.env * S * vo.xg;
                sl *= e;
                sr_ *= e;
                if stereo && vo.width != 1.0 {
                    let (m, s) = ((sl + sr_) * 0.5, (sl - sr_) * 0.5 * vo.width);
                    sl = m + s;
                    sr_ = m - s;
                }
                l[i] += sl * vo.gl;
                r[i] += sr_ * vo.gr;
                vo.pos += vo.inc;
                if let Some((a, b)) = vo.loop_range {
                    if vo.pos >= b && vo.stage < 5 {
                        vo.pos -= b - a;
                    }
                }
                if vo.pos >= vo.end {
                    vo.active = false;
                    break;
                }
            }
        }
    }
}
