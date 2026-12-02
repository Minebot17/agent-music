//! SoundFont 2 player: real recorded instruments.
//!
//! The file is never loaded whole. Only the small "hydra" (presets, zones, sample headers) is
//! parsed, and sample data is read from disk for exactly the presets a project uses, then shared
//! between channels and renders. RAM therefore follows the instruments in use, not the bank size.

use super::{Expr, Instrument, NoteEv};
use crate::dsp::*;
use crate::params::{c, p, Kind, ParamDef};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, LazyLock, Mutex};

const BANK: usize = 0;
const PROGRAM: usize = 1;
const TRANSPOSE: usize = 2;
const GAIN: usize = 3;
const RELEASE: usize = 4;
const MUTE_PROGRAM: usize = 5;
const DOUBLE: usize = 6;
const SPREAD: usize = 7;
const TIMING: usize = 8;
const DETUNE: usize = 9;
const VELOCITY: usize = 10;
const TONE: usize = 11;

static PARAMS: &[ParamDef] = &[
    p("bank", 0.0, 0.0, 128.0, "SoundFont bank (128 = drum kits)"),
    p("program", 0.0, 0.0, 127.0, "program number, General MIDI numbering from 0"),
    p("transpose", 0.0, -36.0, 36.0, "transpose, semitones"),
    p("gain", 0.0, -24.0, 24.0, "output gain, dB"),
    p("release", 1.0, 0.1, 10.0, "release time multiplier"),
    p("mute_program", -1.0, -1.0, 127.0, "program played by notes flagged * (palm mute); -1 = the same program"),
    c("double", 0, &["off", "on"], "double tracking: a second, different take panned to the other side"),
    p("spread", 1.0, 0.0, 1.0, "stereo separation of the two takes; on a drum kit: how wide the pieces are placed"),
    p("timing", 9.0, 0.0, 40.0, "random timing offset between takes, ms"),
    p("detune", 5.0, 0.0, 25.0, "detune between takes, cents"),
    p("velocity", 1.0, 0.0, 1.0, "velocity sensitivity (1 = as recorded, 0 = every note at full level)"),
    p("tone", 0.0, -4.0, 2.0, "filter offset, octaves (negative = darker)"),
];

pub static KIND: Kind = Kind {
    name: "soundfont",
    doc: "Recorded instruments from a SoundFont (.sf2) bank. Pick a sound with a preset below, with patch=\"name\" (search by name) or with params bank/program. catalog search=\"guitar\" lists what the bank contains.",
    params: PARAMS,
    presets: &[
        ("piano", &[("program", 0.0)]),
        ("bright_piano", &[("program", 1.0)]),
        ("electric_piano", &[("program", 4.0)]),
        ("organ", &[("program", 18.0)]),
        ("nylon_guitar", &[("program", 24.0)]),
        ("steel_guitar", &[("program", 25.0)]),
        ("jazz_guitar", &[("program", 26.0)]),
        ("clean_guitar", &[("program", 27.0), ("mute_program", 28.0)]),
        ("rock_guitar", &[("program", 27.0), ("mute_program", 28.0), ("double", 1.0), ("velocity", 0.5)]),
        ("lead_guitar", &[("program", 27.0), ("velocity", 0.4)]),
        ("overdrive_guitar", &[("program", 29.0)]),
        ("distortion_guitar", &[("program", 30.0)]),
        ("acoustic_bass", &[("program", 32.0)]),
        ("bass_finger", &[("program", 33.0)]),
        ("bass_pick", &[("program", 34.0)]),
        ("violin", &[("program", 40.0)]),
        ("viola", &[("program", 41.0)]),
        ("cello", &[("program", 42.0)]),
        ("contrabass", &[("program", 43.0)]),
        ("tremolo_strings", &[("program", 44.0)]),
        ("pizzicato", &[("program", 45.0)]),
        ("harp", &[("program", 46.0)]),
        ("timpani", &[("program", 47.0)]),
        ("strings", &[("program", 48.0)]),
        ("slow_strings", &[("program", 49.0)]),
        ("choir", &[("program", 52.0)]),
        ("trumpet", &[("program", 56.0)]),
        ("french_horn", &[("program", 60.0)]),
        ("brass", &[("program", 61.0)]),
        ("flute", &[("program", 73.0)]),
        ("drums", &[("bank", 128.0), ("program", 0.0)]),
        ("room_drums", &[("bank", 128.0), ("program", 8.0)]),
        ("power_drums", &[("bank", 128.0), ("program", 16.0)]),
        ("electronic_drums", &[("bank", 128.0), ("program", 24.0)]),
        ("jazz_drums", &[("bank", 128.0), ("program", 32.0)]),
        ("orchestral_percussion", &[("bank", 128.0), ("program", 48.0)]),
    ],
};

// ---------------------------------------------------------------- file

struct Shdr {
    start: u32,
    end: u32,
    loop_start: u32,
    loop_end: u32,
    rate: u32,
    pitch: u8,
    correction: i8,
}

struct Phdr {
    name: String,
    program: u16,
    bank: u16,
    bag: usize,
}

struct Ihdr {
    bag: usize,
}

pub struct SfFile {
    path: String,
    presets: Vec<Phdr>,
    pbag: Vec<(u16, u16)>,
    pgen: Vec<(u16, i16)>,
    pmod: Vec<Mod>,
    insts: Vec<Ihdr>,
    ibag: Vec<(u16, u16)>,
    igen: Vec<(u16, i16)>,
    imod: Vec<Mod>,
    shdr: Vec<Shdr>,
    smpl_offset: u64,
    smpl_len: u32,
    samples: Mutex<HashMap<usize, Arc<Vec<i16>>>>,
}

static CACHE: LazyLock<Mutex<HashMap<String, Arc<SfFile>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The bank used when a channel names none: $AGENT_MUSIC_SOUNDFONT, else the first .sf2 in
/// ./sounds or in the sounds folder next to the build.
pub fn default_path() -> Option<String> {
    if let Ok(p) = std::env::var("AGENT_MUSIC_SOUNDFONT") {
        if std::path::Path::new(&p).is_file() {
            return Some(p);
        }
    }
    let mut dirs = vec![std::path::PathBuf::from("sounds")];
    if let Ok(exe) = std::env::current_exe() {
        for up in exe.ancestors().skip(1).take(4) {
            dirs.push(up.join("sounds"));
        }
    }
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let mut found: Vec<String> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("sf2")))
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect();
        found.sort();
        if let Some(f) = found.into_iter().next() {
            return Some(f);
        }
    }
    None
}

pub fn resolve_path(sample: Option<&str>) -> Result<String, String> {
    match sample {
        Some(s) => Ok(s.to_string()),
        None => default_path().ok_or_else(|| {
            "no SoundFont found: pass sample=<path to .sf2>, set AGENT_MUSIC_SOUNDFONT, or put a .sf2 into ./sounds".to_string()
        }),
    }
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn name20(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len()).min(20);
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

impl SfFile {
    pub fn open(path: &str) -> Result<Arc<SfFile>, String> {
        let key = std::path::absolute(path).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| path.to_string());
        if let Some(f) = CACHE.lock().unwrap().get(&key) {
            return Ok(f.clone());
        }
        let sf = Arc::new(Self::parse(path)?);
        CACHE.lock().unwrap().insert(key, sf.clone());
        Ok(sf)
    }

    fn parse(path: &str) -> Result<SfFile, String> {
        let bad = |what: &str| format!("{}: not a valid SoundFont 2 file ({})", path, what);
        let mut f = File::open(path).map_err(|e| format!("cannot open SoundFont {}: {}", path, e))?;
        let total = f.metadata().map_err(|e| e.to_string())?.len();
        let mut head = [0u8; 12];
        f.read_exact(&mut head).map_err(|_| bad("too short"))?;
        if &head[0..4] != b"RIFF" || &head[8..12] != b"sfbk" {
            return Err(bad("no RIFF/sfbk header; .sf3 and .sfz are not supported"));
        }
        let (mut smpl_offset, mut smpl_len) = (0u64, 0u32);
        let mut pdta: Vec<u8> = Vec::new();
        let mut pos = 12u64;
        while pos + 8 <= total {
            f.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
            let mut h = [0u8; 12];
            if f.read_exact(&mut h).is_err() {
                break;
            }
            let size = u32le(&h, 4) as u64;
            if &h[0..4] == b"LIST" {
                match &h[8..12] {
                    b"sdta" => {
                        // sub-chunks: smpl (16-bit data), optionally sm24
                        let mut sp = pos + 12;
                        while sp + 8 <= pos + 8 + size {
                            f.seek(SeekFrom::Start(sp)).map_err(|e| e.to_string())?;
                            let mut sh = [0u8; 8];
                            f.read_exact(&mut sh).map_err(|_| bad("sdta"))?;
                            let ssz = u32le(&sh, 4) as u64;
                            if &sh[0..4] == b"smpl" {
                                smpl_offset = sp + 8;
                                smpl_len = (ssz / 2) as u32;
                            }
                            sp += 8 + ssz + (ssz & 1);
                        }
                    }
                    b"pdta" => {
                        pdta = vec![0u8; size as usize - 4];
                        f.read_exact(&mut pdta).map_err(|_| bad("pdta"))?;
                    }
                    _ => {}
                }
            }
            pos += 8 + size + (size & 1);
        }
        if smpl_offset == 0 || pdta.is_empty() {
            return Err(bad("missing sample or preset data"));
        }
        let mut chunks: HashMap<[u8; 4], &[u8]> = HashMap::new();
        let mut o = 0usize;
        while o + 8 <= pdta.len() {
            let id = [pdta[o], pdta[o + 1], pdta[o + 2], pdta[o + 3]];
            let sz = u32le(&pdta, o + 4) as usize;
            if o + 8 + sz > pdta.len() {
                break;
            }
            chunks.insert(id, &pdta[o + 8..o + 8 + sz]);
            o += 8 + sz + (sz & 1);
        }
        let get = |id: &[u8; 4]| chunks.get(id).copied().ok_or_else(|| bad("incomplete preset data"));
        let presets = get(b"phdr")?
            .chunks_exact(38)
            .map(|r| Phdr { name: name20(&r[0..20]), program: u16le(r, 20), bank: u16le(r, 22), bag: u16le(r, 24) as usize })
            .collect();
        let pbag = get(b"pbag")?.chunks_exact(4).map(|r| (u16le(r, 0), u16le(r, 2))).collect();
        let mods = |b: &[u8]| b.chunks_exact(10).map(|r| Mod { src: u16le(r, 0), dest: u16le(r, 2), amount: u16le(r, 4) as i16 as f32, asrc: u16le(r, 6) }).collect::<Vec<_>>();
        let pmod = chunks.get(b"pmod").map(|b| mods(b)).unwrap_or_default();
        let imod = chunks.get(b"imod").map(|b| mods(b)).unwrap_or_default();
        let gens = |b: &[u8]| b.chunks_exact(4).map(|r| (u16le(r, 0), u16le(r, 2) as i16)).collect::<Vec<_>>();
        let pgen = gens(get(b"pgen")?);
        let insts = get(b"inst")?.chunks_exact(22).map(|r| Ihdr { bag: u16le(r, 20) as usize }).collect();
        let ibag = get(b"ibag")?.chunks_exact(4).map(|r| (u16le(r, 0), u16le(r, 2))).collect();
        let igen = gens(get(b"igen")?);
        let shdr = get(b"shdr")?
            .chunks_exact(46)
            .map(|r| Shdr {
                start: u32le(r, 20),
                end: u32le(r, 24),
                loop_start: u32le(r, 28),
                loop_end: u32le(r, 32),
                rate: u32le(r, 36).max(1000),
                pitch: r[40],
                correction: r[41] as i8,
            })
            .collect();
        Ok(SfFile { path: path.to_string(), presets, pbag, pgen, pmod, insts, ibag, igen, imod, shdr, smpl_offset, smpl_len, samples: Mutex::new(HashMap::new()) })
    }

    /// "bank:program name" for every preset, sorted.
    pub fn list(&self, search: Option<&str>) -> Vec<String> {
        let q = search.map(|s| s.to_ascii_lowercase());
        let mut v: Vec<(u16, u16, &str)> = self
            .presets
            .iter()
            .take(self.presets.len().saturating_sub(1))
            .filter(|p| q.as_ref().is_none_or(|q| p.name.to_ascii_lowercase().contains(q.as_str())))
            .map(|p| (p.bank, p.program, p.name.as_str()))
            .collect();
        v.sort();
        v.into_iter().map(|(b, pr, n)| format!("{}:{} {}", b, pr, n)).collect()
    }

    /// Find a preset by (part of) its name; exact matches and bank 0 win.
    pub fn find(&self, name: &str) -> Result<(u16, u16, String), String> {
        let q = name.to_ascii_lowercase();
        let mut best: Option<(u32, &Phdr)> = None;
        for p in self.presets.iter().take(self.presets.len().saturating_sub(1)) {
            let n = p.name.to_ascii_lowercase();
            if !n.contains(&q) {
                continue;
            }
            let score = (if n == q { 0 } else { 1000 }) + n.len() as u32 + p.bank as u32 * 4;
            if best.as_ref().is_none_or(|b| score < b.0) {
                best = Some((score, p));
            }
        }
        best.map(|(_, p)| (p.bank, p.program, p.name.clone()))
            .ok_or_else(|| format!("no preset matching '{}' in {}. Try music_channel catalog instrument=soundfont search=<word>", name, self.path))
    }

    pub fn preset_name(&self, bank: u16, program: u16) -> Option<&str> {
        self.presets.iter().take(self.presets.len().saturating_sub(1)).find(|p| p.bank == bank && p.program == program).map(|p| p.name.as_str())
    }

    fn sample(&self, idx: usize) -> Result<Arc<Vec<i16>>, String> {
        if let Some(s) = self.samples.lock().unwrap().get(&idx) {
            return Ok(s.clone());
        }
        let h = &self.shdr[idx];
        let start = h.start.min(self.smpl_len);
        let end = h.end.clamp(start, self.smpl_len);
        let n = (end - start) as usize;
        let mut bytes = vec![0u8; n * 2];
        let mut f = File::open(&self.path).map_err(|e| format!("cannot open {}: {}", self.path, e))?;
        f.seek(SeekFrom::Start(self.smpl_offset + start as u64 * 2)).map_err(|e| e.to_string())?;
        f.read_exact(&mut bytes).map_err(|e| format!("{}: cannot read sample data: {}", self.path, e))?;
        let mut data: Vec<i16> = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        data.extend_from_slice(&[0; 4]);
        let data = Arc::new(data);
        self.samples.lock().unwrap().insert(idx, data.clone());
        Ok(data)
    }

    /// Flatten a preset into playable regions (preset zone x instrument zone).
    fn regions(&self, bank: u16, program: u16) -> Result<Vec<Region>, String> {
        let pi = self
            .presets
            .iter()
            .take(self.presets.len().saturating_sub(1))
            .position(|p| p.bank == bank && p.program == program)
            .ok_or_else(|| {
                let near: Vec<String> = self.list(None).into_iter().filter(|l| l.starts_with(&format!("{}:", bank))).take(40).collect();
                format!(
                    "{} has no preset bank {} program {}. {}",
                    self.path,
                    bank,
                    program,
                    if near.is_empty() { "Use catalog instrument=soundfont to list presets.".to_string() } else { format!("Bank {} has: {}", bank, near.join(", ")) }
                )
            })?;
        let mut out = Vec::new();
        let (b0, b1) = (self.presets[pi].bag, self.presets[pi + 1].bag);
        let mut pglobal: Gens = [None; NGEN];
        let mut pglobal_mods: Vec<Mod> = Vec::new();
        for (zi, bag) in (b0..b1).enumerate() {
            if bag + 1 >= self.pbag.len() {
                break;
            }
            let z = zone_gens(&self.pgen, self.pbag[bag].0, self.pbag[bag + 1].0);
            let zmods = zone_mods(&self.pmod, self.pbag[bag].1, self.pbag[bag + 1].1);
            let Some(inst) = z[41] else {
                if zi == 0 {
                    pglobal = z;
                    pglobal_mods = zmods;
                }
                continue;
            };
            let inst = inst as u16 as usize;
            if inst + 1 >= self.insts.len() {
                continue;
            }
            let pz = merge(&pglobal, &z);
            let mut pmods = pglobal_mods.clone();
            overlay(&mut pmods, &zmods);
            let (i0, i1) = (self.insts[inst].bag, self.insts[inst + 1].bag);
            let mut iglobal: Gens = [None; NGEN];
            let mut iglobal_mods: Vec<Mod> = Vec::new();
            for (izi, ibag) in (i0..i1).enumerate() {
                if ibag + 1 >= self.ibag.len() {
                    break;
                }
                let iz = zone_gens(&self.igen, self.ibag[ibag].0, self.ibag[ibag + 1].0);
                let izmods = zone_mods(&self.imod, self.ibag[ibag].1, self.ibag[ibag + 1].1);
                let Some(sid) = iz[53] else {
                    if izi == 0 {
                        iglobal = iz;
                        iglobal_mods = izmods;
                    }
                    continue;
                };
                let sid = sid as u16 as usize;
                if sid >= self.shdr.len() {
                    continue;
                }
                let iz = merge(&iglobal, &iz);
                // instrument modulators replace the defaults; preset modulators add to the result
                let mut mods = DEFAULT_MODS.to_vec();
                overlay(&mut mods, &iglobal_mods);
                overlay(&mut mods, &izmods);
                mods.extend(pmods.iter().copied());
                mods.retain(|m| m.amount != 0.0);
                if let Some(r) = self.region(&pz, &iz, sid, mods)? {
                    out.push(r);
                }
            }
        }
        if out.is_empty() {
            return Err(format!("{}: preset {}:{} has no playable samples", self.path, bank, program));
        }
        Ok(out)
    }

    fn region(&self, pz: &Gens, iz: &Gens, sid: usize, mods: Vec<Mod>) -> Result<Option<Region>, String> {
        let range = |g: &Gens, i: usize| -> (u8, u8) {
            match g[i] {
                Some(v) => ((v as u16 & 0xFF) as u8, (v as u16 >> 8) as u8),
                None => (0, 127),
            }
        };
        let (ik, pk) = (range(iz, 43), range(pz, 43));
        let (iv, pv) = (range(iz, 44), range(pz, 44));
        let (klo, khi) = (ik.0.max(pk.0), ik.1.min(pk.1));
        let (vlo, vhi) = (iv.0.max(pv.0), iv.1.min(pv.1));
        if klo > khi || vlo > vhi {
            return Ok(None);
        }
        let gi = |i: usize| -> i32 { iz[i].map(|v| v as i32).unwrap_or(DEFAULTS[i] as i32) };
        let h = &self.shdr[sid];
        let len = h.end.saturating_sub(h.start) as i64;
        if len < 8 {
            return Ok(None);
        }
        let start = (gi(0) as i64 + gi(4) as i64 * 32768).clamp(0, len - 2);
        let end = (len + gi(1) as i64 + gi(12) as i64 * 32768).clamp(start + 2, len);
        let ls = (h.loop_start as i64 - h.start as i64 + gi(2) as i64 + gi(45) as i64 * 32768).clamp(start, end - 1);
        let le = (h.loop_end as i64 - h.start as i64 + gi(3) as i64 + gi(50) as i64 * 32768).clamp(ls, end);
        let mut mode = (gi(54) & 3) as u8;
        if mode == 2 || le - ls < 4 {
            mode = 0;
        }
        let root = if gi(58) >= 0 { gi(58) } else { h.pitch as i32 };
        let root = if root > 127 { 60 } else { root };
        // instrument value (or default) + preset offset
        let mut gens = [0.0f32; NGEN];
        for i in 0..NGEN {
            gens[i] = iz[i].map(|v| v as f32).unwrap_or(DEFAULTS[i]) + pz[i].map(|v| v as f32).unwrap_or(0.0);
        }
        // 0.4: the de-facto scaling of the attenuation stored in SoundFont files
        gens[48] *= 0.4;
        Ok(Some(Region {
            klo,
            khi,
            vlo,
            vhi,
            sample: sid,
            start: start as f64,
            end: end as f64,
            ls: ls as f64,
            le: le as f64,
            mode,
            root,
            correction: h.correction as f32,
            rate: h.rate as f32,
            excl: gi(57) as u16,
            fixed_key: gi(46),
            fixed_vel: gi(47),
            gens,
            mods,
        }))
    }
}

const NGEN: usize = 59;
type Gens = [Option<i16>; NGEN];

fn merge(global: &Gens, local: &Gens) -> Gens {
    let mut out = *global;
    for i in 0..NGEN {
        if local[i].is_some() {
            out[i] = local[i];
        }
    }
    out
}

/// Generator defaults (SoundFont 2.04, section 8.1.3). Everything not listed is 0.
static DEFAULTS: [f32; NGEN] = {
    let mut d = [0.0f32; NGEN];
    d[8] = 13500.0;
    d[21] = -12000.0;
    d[23] = -12000.0;
    d[25] = -12000.0;
    d[26] = -12000.0;
    d[27] = -12000.0;
    d[28] = -12000.0;
    d[30] = -12000.0;
    d[33] = -12000.0;
    d[34] = -12000.0;
    d[35] = -12000.0;
    d[36] = -12000.0;
    d[38] = -12000.0;
    d[46] = -1.0;
    d[47] = -1.0;
    d[56] = 100.0;
    d[58] = -1.0;
    d
};

fn zone_gens(all: &[(u16, i16)], g0: u16, g1: u16) -> Gens {
    let mut z: Gens = [None; NGEN];
    let (a, b) = ((g0 as usize).min(all.len()), (g1 as usize).min(all.len()));
    if a < b {
        for &(op, val) in &all[a..b] {
            if (op as usize) < NGEN {
                z[op as usize] = Some(val);
            }
        }
    }
    z
}

/// A SoundFont modulator: `amount * source(src) * source(asrc)` is added to generator `dest`.
#[derive(Clone, Copy)]
struct Mod {
    src: u16,
    dest: u16,
    amount: f32,
    asrc: u16,
}

/// The two default modulators that matter without live controllers:
/// velocity -> attenuation and velocity -> filter cutoff.
static DEFAULT_MODS: [Mod; 2] = [Mod { src: 0x0502, dest: 48, amount: 960.0, asrc: 0 }, Mod { src: 0x0102, dest: 8, amount: -2400.0, asrc: 0 }];

fn zone_mods(all: &[Mod], m0: u16, m1: u16) -> Vec<Mod> {
    let (a, b) = ((m0 as usize).min(all.len()), (m1 as usize).min(all.len()));
    if a >= b {
        return Vec::new();
    }
    // destinations with the top bit set are links to other modulators (not supported)
    all[a..b].iter().copied().filter(|m| m.dest & 0x8000 == 0 && (m.dest as usize) < NGEN).collect()
}

/// A modulator with the same sources and destination replaces the earlier one.
fn overlay(base: &mut Vec<Mod>, add: &[Mod]) {
    for m in add {
        match base.iter_mut().find(|b| b.src == m.src && b.dest == m.dest && b.asrc == m.asrc) {
            Some(b) => b.amount = m.amount,
            None => base.push(*m),
        }
    }
}

fn concave(x: f32) -> f32 {
    if x >= 0.999 {
        1.0
    } else {
        (-(20.0 / 96.0) * ((1.0 - x) * (1.0 - x)).max(1e-9).log10()).clamp(0.0, 1.0)
    }
}

/// Value of a modulator source at note-on (controllers are at their rest positions).
fn source(s: u16, vel: f32, key: i32) -> f32 {
    let idx = s & 0x7f;
    let raw = if s & 0x80 != 0 {
        match idx {
            2 | 11 => 1.0, // breath, expression: fully open
            7 => 100.0 / 127.0,
            10 => 0.5,
            _ => 0.0,
        }
    } else {
        match idx {
            0 => return 1.0,
            2 => vel,
            3 => key as f32 / 127.0,
            14 => 0.5,
            _ => 0.0,
        }
    };
    let x = if s & 0x100 != 0 { 1.0 - raw } else { raw };
    let bipolar = s & 0x200 != 0;
    let shape = |u: f32, kind: u16| -> f32 {
        match kind {
            1 => concave(u),
            2 => 1.0 - concave(1.0 - u),
            3 => {
                if u >= 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
            _ => u,
        }
    };
    let kind = (s >> 10) & 0x3f;
    if bipolar {
        let b = 2.0 * x - 1.0;
        if kind == 3 {
            if b >= 0.0 {
                1.0
            } else {
                -1.0
            }
        } else {
            b.signum() * shape(b.abs(), kind)
        }
    } else {
        shape(x, kind)
    }
}

fn tc_secs(tc: f32) -> f32 {
    if tc <= -11950.0 {
        0.0
    } else {
        2f32.powf(tc.min(8000.0) / 1200.0)
    }
}

#[derive(Clone)]
struct Region {
    klo: u8,
    khi: u8,
    vlo: u8,
    vhi: u8,
    sample: usize,
    start: f64,
    end: f64,
    ls: f64,
    le: f64,
    mode: u8,
    root: i32,
    correction: f32,
    rate: f32,
    excl: u16,
    fixed_key: i32,
    fixed_vel: i32,
    /// instrument + preset generators (attenuation already scaled)
    gens: [f32; NGEN],
    mods: Vec<Mod>,
}

// ---------------------------------------------------------------- voices

struct Voice {
    active: bool,
    data: Arc<Vec<i16>>,
    pos: f64,
    inc: f64,
    end: f64,
    ls: f64,
    le: f64,
    looping: bool,
    until_release: bool,
    gl: f32,
    gr: f32,
    stage: u8,
    count: usize,
    hold: usize,
    env: f32,
    a_inc: f32,
    d_coef: f32,
    sustain: f32,
    r_coef: f32,
    gate: usize,
    wait: usize,
    key: i32,
    excl: u16,
    filter: Option<Biquad>,
    born: u64,
    // filter driven by the modulation envelope
    fc_base: f32,
    fc_env: f32,
    q: f32,
    m_stage: u8,
    m_val: f32,
    m_count: u32,
    m_hold: u32,
    m_attack: f32,
    m_decay: f32,
    m_sustain: f32,
    m_release: f32,
    // vibrato
    vib_cents: f32,
    vib_inc: f32,
    vib_phase: f32,
    vib_delay: u32,
    base_inc: f64,
    ctl: u32,
    expr: Expr,
    xg: f32,
}

const MAX_VOICES: usize = 96;
/// control rate: modulation envelope, filter and vibrato are updated every CTL samples
const CTL: u32 = 32;

impl Voice {
    fn control(&mut self, sr: f32) {
        // modulation envelope: delay, attack, hold, decay to sustain, release (all linear)
        if self.stage == 5 && self.m_stage < 5 {
            self.m_stage = 5;
        }
        match self.m_stage {
            0 => {
                if self.m_count == 0 {
                    self.m_stage = 1;
                } else {
                    self.m_count -= 1;
                }
            }
            1 => {
                self.m_val += self.m_attack;
                if self.m_val >= 1.0 {
                    self.m_val = 1.0;
                    self.m_stage = 2;
                    self.m_count = self.m_hold;
                }
            }
            2 => {
                if self.m_count <= 1 {
                    self.m_stage = 3;
                } else {
                    self.m_count -= 1;
                }
            }
            3 => {
                self.m_val -= self.m_decay;
                if self.m_val <= self.m_sustain {
                    self.m_val = self.m_sustain;
                    self.m_stage = 4;
                }
            }
            4 => {}
            _ => self.m_val = (self.m_val - self.m_release).max(0.0),
        }
        if let Some(f) = self.filter.as_mut() {
            let hz = 8.176 * 2f32.powf((self.fc_base + self.fc_env * self.m_val).clamp(1500.0, 13500.0) / 1200.0);
            f.set(Bq::Lp, sr, hz.min(sr * 0.45), self.q, 0.0);
        }
        let mut inc = self.base_inc;
        if self.vib_cents != 0.0 {
            if self.vib_delay > 0 {
                self.vib_delay -= 1;
            } else {
                self.vib_phase += self.vib_inc;
                if self.vib_phase >= 1.0 {
                    self.vib_phase -= 1.0;
                }
                inc *= 2f64.powf((self.vib_cents * (TAU * self.vib_phase).sin()) as f64 / 1200.0);
            }
        }
        if self.expr.active() {
            let (ratio, g) = self.expr.tick();
            inc *= ratio;
            self.xg = g;
        }
        self.inc = inc;
    }
}

pub struct Soundfont {
    sr: f32,
    v: Vec<f32>,
    sf: Arc<SfFile>,
    regions: Vec<Region>,
    mute_regions: Vec<Region>,
    loaded: (i32, i32, i32),
    voices: Vec<Voice>,
    rng: Rng,
    clock: u64,
    /// expression of the note being started
    expr: Expr,
}

impl Soundfont {
    pub fn new(sr: f32, seed: u32, path: Option<&str>, vals: &[f32]) -> Result<Self, String> {
        let sf = SfFile::open(&resolve_path(path)?)?;
        let mut s = Soundfont {
            sr,
            v: PARAMS.iter().map(|d| d.def).collect(),
            sf,
            regions: vec![],
            mute_regions: vec![],
            loaded: (-1, -1, -2),
            voices: Vec::new(),
            rng: Rng::new(seed ^ 0x5F2),
            clock: 0,
            expr: Expr::default(),
        };
        s.v.copy_from_slice(vals);
        s.load()?;
        Ok(s)
    }

    fn load(&mut self) -> Result<(), String> {
        let want = (self.v[BANK].round() as i32, self.v[PROGRAM].round() as i32, self.v[MUTE_PROGRAM].round() as i32);
        if want == self.loaded {
            return Ok(());
        }
        self.regions = self.sf.regions(want.0 as u16, want.1 as u16)?;
        self.mute_regions = if want.2 >= 0 { self.sf.regions(want.0 as u16, want.2 as u16)? } else { vec![] };
        self.loaded = want;
        Ok(())
    }

    fn is_drums(&self) -> bool {
        self.loaded.0 == 128
    }

    fn start(&mut self, r: &Region, key: i32, vel: f32, len: usize, take: u8, takes: u8) {
        let v = &self.v;
        let sr = self.sr;
        let drums = self.is_drums();
        if r.excl != 0 {
            // exclusive class: a closed hi-hat cuts the open one
            let fast = db_to_lin(-100.0 / (0.012 * sr));
            for o in self.voices.iter_mut().filter(|o| o.active && o.excl == r.excl) {
                o.stage = 5;
                o.r_coef = fast;
            }
        }
        // sample data is read from disk the first time a note needs it
        let Ok(data) = self.sf.sample(r.sample) else { return };
        let play_key = if r.fixed_key >= 0 { r.fixed_key } else { key };
        let vel = if r.fixed_vel > 0 { r.fixed_vel as f32 / 127.0 } else { vel };
        // `velocity` < 1 flattens the dynamics the bank reacts to
        let mvel = 1.0 - v[VELOCITY] * (1.0 - vel);
        let mut g = r.gens;
        for m in &r.mods {
            g[m.dest as usize] += m.amount * source(m.src, mvel, play_key) * source(m.asrc, mvel, play_key);
        }
        let mut cents = (play_key - r.root) as f32 * g[56] + g[51] * 100.0 + g[52] + r.correction;
        let mut pan = (g[17] / 500.0).clamp(-1.0, 1.0);
        let mut wait = 0usize;
        if drums && pan.abs() < 0.01 {
            // mono kits: place the pieces as on a real kit seen from the audience
            pan = v[SPREAD] * 0.75
                * match key {
                    42 | 44 | 46 => 0.3,
                    51 | 53 | 59 => 0.4,
                    49 => -0.45,
                    57 => 0.5,
                    52 => 0.55,
                    55 => -0.3,
                    41 => 0.5,
                    43 => 0.4,
                    45 => 0.2,
                    48 => -0.2,
                    50 => -0.35,
                    54 | 70 => -0.3,
                    56 => 0.25,
                    _ => 0.0,
                };
        }
        if takes == 2 {
            cents += if take == 0 { -0.5 } else { 0.5 } * v[DETUNE] + self.rng.bi() * 1.5;
            pan = (pan * (1.0 - v[SPREAD]) + if take == 0 { -v[SPREAD] } else { v[SPREAD] }).clamp(-1.0, 1.0);
            wait = (self.rng.uni() * v[TIMING] * 0.001 * sr) as usize;
        }
        let inc = 2f64.powf(cents as f64 / 1200.0) * r.rate as f64 / sr as f64;
        let (pl, pr) = pan_gains(pan);
        let gain = 0.6 * db_to_lin(-0.1 * g[48].clamp(0.0, 1440.0)) * db_to_lin(v[GAIN]);
        let kd = (60 - play_key) as f32;
        let hold = tc_secs(g[35] + kd * g[39]);
        let decay = tc_secs(g[36] + kd * g[40]).max(0.001);
        let release = (tc_secs(g[38]) * v[RELEASE]).clamp(0.004, 30.0);
        let fc_base = g[8] + v[TONE] * 1200.0;
        let fc_env = g[11];
        let q = db_to_lin((g[9].clamp(0.0, 960.0) * 0.1 - 3.01).max(-3.01)).max(0.5);
        let ticks = |secs: f32| (secs * sr / CTL as f32).max(1.0);
        let vo = Voice {
            active: true,
            data,
            pos: r.start,
            inc,
            end: r.end,
            ls: r.ls,
            le: r.le,
            looping: r.mode == 1 || r.mode == 3,
            until_release: r.mode == 3,
            gl: gain * pl,
            gr: gain * pr,
            stage: if tc_secs(g[33]) > 0.0 { 0 } else { 1 },
            count: (tc_secs(g[33]) * sr) as usize,
            hold: (hold * sr) as usize,
            env: 0.0,
            a_inc: 1.0 / (tc_secs(g[34]).max(0.0005) * sr),
            d_coef: db_to_lin(-100.0 / (decay * sr)),
            sustain: db_to_lin(-0.1 * g[37].clamp(0.0, 1440.0)),
            r_coef: db_to_lin(-100.0 / (release * sr)),
            gate: if drums { usize::MAX } else { len.max(1) },
            wait,
            key,
            excl: r.excl,
            filter: (fc_env.abs() > 1.0 || fc_base < 13000.0).then(Biquad::default),
            born: self.clock,
            fc_base,
            fc_env,
            q,
            m_stage: if tc_secs(g[25]) > 0.0 { 0 } else { 1 },
            m_val: 0.0,
            m_count: ticks(tc_secs(g[25])) as u32,
            m_hold: ticks(tc_secs(g[27])) as u32,
            m_attack: 1.0 / ticks(tc_secs(g[26])),
            m_decay: 1.0 / ticks(tc_secs(g[28])),
            m_sustain: 1.0 - (g[29] / 1000.0).clamp(0.0, 1.0),
            m_release: 1.0 / ticks(tc_secs(g[30])),
            vib_cents: g[6],
            vib_inc: 8.176 * 2f32.powf(g[24].clamp(-16000.0, 4500.0) / 1200.0) * CTL as f32 / sr,
            vib_phase: 0.0,
            vib_delay: ticks(tc_secs(g[23])) as u32,
            base_inc: inc,
            ctl: 0,
            expr: self.expr,
            xg: 1.0,
        };
        self.clock += 1;
        if let Some(slot) = self.voices.iter_mut().find(|x| !x.active) {
            *slot = vo;
        } else if self.voices.len() < MAX_VOICES {
            self.voices.push(vo);
        } else {
            let oldest = self.voices.iter_mut().min_by_key(|x| x.born).unwrap();
            *oldest = vo;
        }
    }
}

fn pick<'a>(regions: &'a [Region], key: i32, vel: i32) -> impl Iterator<Item = &'a Region> {
    regions.iter().filter(move |r| key >= r.klo as i32 && key <= r.khi as i32 && vel >= r.vlo as i32 && vel <= r.vhi as i32)
}

impl Instrument for Soundfont {
    fn set_params(&mut self, v: &[f32]) {
        self.v.copy_from_slice(v);
        // an automated program change that cannot be loaded keeps the previous sound
        let _ = self.load();
    }

    fn note_on(&mut self, ev: &NoteEv) {
        let drums = self.is_drums();
        self.expr = if drums { Expr::default() } else { Expr::new(ev, self.sr, CTL as usize) };
        let key = if drums { ev.pitch } else { (ev.pitch + self.v[TRANSPOSE].round() as i32).clamp(0, 127) };
        let vel127 = ((ev.vel * 127.0).round() as i32).clamp(1, 127);
        let muted = ev.mute && !self.mute_regions.is_empty();
        let takes: u8 = if self.v[DOUBLE] >= 0.5 && !drums { 2 } else { 1 };
        // the same string cannot ring twice
        if !drums {
            let fast = db_to_lin(-100.0 / (0.06 * self.sr));
            for o in self.voices.iter_mut().filter(|o| o.active && o.key == key && o.stage < 5) {
                o.stage = 5;
                o.r_coef = o.r_coef.min(fast);
            }
        }
        for take in 0..takes {
            let list = if muted { &self.mute_regions } else { &self.regions };
            // the second take uses a different recording: the sample of a neighbouring key, retuned
            let mut zone_key = key;
            if take == 1 {
                let mine: Vec<usize> = pick(list, key, vel127).map(|r| r.sample).collect();
                for s in [1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6, -6, 7, -7] {
                    let other: Vec<usize> = pick(list, key + s, vel127).map(|r| r.sample).collect();
                    if !other.is_empty() && other != mine {
                        zone_key = key + s;
                        break;
                    }
                }
            }
            let chosen: Vec<Region> = pick(list, zone_key, vel127).cloned().collect();
            for r in &chosen {
                self.start(r, key, ev.vel, ev.len, take, takes);
            }
        }
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        const S: f32 = 1.0 / 32768.0;
        let sr = self.sr;
        for vo in self.voices.iter_mut().filter(|x| x.active) {
            let data = vo.data.clone();
            let d: &[i16] = &data;
            let last = d.len() - 3;
            for i in 0..l.len() {
                if vo.wait > 0 {
                    vo.wait -= 1;
                    continue;
                }
                if vo.ctl == 0 {
                    vo.control(sr);
                }
                vo.ctl = (vo.ctl + 1) % CTL;
                if vo.stage < 5 {
                    if vo.gate == 0 {
                        vo.stage = 5;
                    } else if vo.gate != usize::MAX {
                        vo.gate -= 1;
                    }
                }
                match vo.stage {
                    0 => {
                        if vo.count == 0 {
                            vo.stage = 1;
                        } else {
                            vo.count -= 1;
                        }
                        continue;
                    }
                    1 => {
                        vo.env += vo.a_inc;
                        if vo.env >= 1.0 {
                            vo.env = 1.0;
                            vo.stage = 2;
                            vo.count = vo.hold;
                        }
                    }
                    2 => {
                        if vo.count == 0 {
                            vo.stage = 3;
                        } else {
                            vo.count -= 1;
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
                let ip = (vo.pos as usize).min(last);
                let f = (vo.pos - ip as f64) as f32;
                // 4-point Hermite interpolation
                let xm = d[ip.saturating_sub(1)] as f32;
                let x0 = d[ip] as f32;
                let x1 = d[ip + 1] as f32;
                let x2 = d[ip + 2] as f32;
                let c1 = 0.5 * (x1 - xm);
                let c2 = xm - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
                let c3 = 0.5 * (x2 - xm) + 1.5 * (x0 - x1);
                let mut s = (((c3 * f + c2) * f + c1) * f + x0) * S;
                if let Some(flt) = vo.filter.as_mut() {
                    s = flt.tick(s);
                }
                s *= vo.env * vo.xg;
                l[i] += s * vo.gl;
                r[i] += s * vo.gr;
                vo.pos += vo.inc;
                if vo.looping && !(vo.until_release && vo.stage == 5) {
                    if vo.pos >= vo.le {
                        vo.pos -= vo.le - vo.ls;
                    }
                } else if vo.pos >= vo.end {
                    vo.active = false;
                    break;
                }
            }
        }
    }
}
