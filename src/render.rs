//! Offline renderer. The song is processed in chunks; inside a chunk every channel
//! (instrument + its effect chain) is rendered on its own core, then buses, then the master.
//! Memory use is a few chunk-sized buffers per strip, independent of song length.

use crate::dsp::*;
use crate::fx::{self, Fx};
use crate::inst::{self, Instrument, NoteEv};
use crate::params::Kind;
use crate::project::{FxSpec, Project};
use rayon::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Once;

pub const CHUNK: usize = 16384;
const SUB: usize = 256;

pub static THREADS: AtomicUsize = AtomicUsize::new(0);
static POOL: Once = Once::new();

/// The thread pool is created on the first render, so an idle server holds no worker threads.
pub fn init_pool() -> usize {
    POOL.call_once(|| {
        let n = THREADS.load(Ordering::Relaxed);
        let mut b = rayon::ThreadPoolBuilder::new().stack_size(512 * 1024).thread_name(|i| format!("render-{}", i));
        if n > 0 {
            b = b.num_threads(n);
        }
        let _ = b.build_global();
    });
    rayon::current_num_threads()
}

pub struct RenderOpts {
    pub start_beat: f64,
    pub end_beat: Option<f64>,
    pub only: Option<Vec<String>>,
    pub max_tail: f32,
    pub sample_rate: Option<u32>,
}

pub struct ChanStat {
    pub name: String,
    pub peak: f32,
    pub rms: f32,
    pub notes: usize,
    pub audible: bool,
}

pub struct RenderInfo {
    pub song_frames: u64,
    pub chans: Vec<ChanStat>,
    pub elapsed: f64,
    pub threads: usize,
}

struct FxUnit {
    vals: Vec<f32>,
    fx: Box<dyn Fx>,
    bypass: bool,
    keyed: bool,
}

#[derive(Clone, Copy)]
enum Target {
    Vol,
    Pan,
    Inst(usize),
    Fx(usize, usize),
    Send(usize),
}

struct Auto {
    target: Target,
    /// (sample position, value)
    pts: Vec<(f64, f32)>,
}

fn eval(pts: &[(f64, f32)], t: f64) -> f32 {
    if t <= pts[0].0 {
        return pts[0].1;
    }
    let last = pts[pts.len() - 1];
    if t >= last.0 {
        return last.1;
    }
    let i = pts.partition_point(|p| p.0 <= t);
    let (a, b) = (pts[i - 1], pts[i]);
    let f = ((t - a.0) / (b.0 - a.0).max(1e-9)) as f32;
    a.1 + (b.1 - a.1) * f
}

struct Strip {
    fx: Vec<FxUnit>,
    vol_db: f32,
    pan: f32,
    gl: f32,
    gr: f32,
    autos: Vec<Auto>,
    l: Vec<f32>,
    r: Vec<f32>,
    peak: f32,
    sumsq: f64,
    /// channel whose output is the sidechain key of this strip
    key: Option<usize>,
    kl: Vec<f32>,
    kr: Vec<f32>,
    /// automated send levels of a channel, dB (index = position in the channel's send list)
    send_db: Vec<f32>,
}

impl Strip {
    fn new(p: &Project, specs: &[FxSpec], vol_db: f32, pan: f32, sr: f32, bpm: f32, owner: &str) -> Result<Strip, String> {
        let mut units = Vec::new();
        let mut key = None;
        for (i, s) in specs.iter().enumerate() {
            let kind = fx::kind(&s.kind).ok_or_else(|| format!("{}: fx #{} has unknown kind '{}'", owner, i + 1, s.kind))?;
            let vals = kind.resolve(s.preset.as_deref(), &s.params).map_err(|e| format!("{} fx #{}: {}", owner, i + 1, e))?;
            let mut f = fx::make(kind.name, sr, bpm, s.file.as_deref()).map_err(|e| format!("{} fx #{}: {}", owner, i + 1, e))?;
            f.set_params(&vals);
            let keyed = f.wants_key();
            if keyed {
                let src = s.source.as_deref().ok_or_else(|| format!("{} fx #{} ({}): needs `source` = the channel that controls it", owner, i + 1, kind.name))?;
                let ci = p.channels.iter().position(|c| c.name == src).ok_or_else(|| format!("{} fx #{}: source channel '{}' does not exist", owner, i + 1, src))?;
                if key.is_some_and(|k| k != ci) {
                    return Err(format!("{}: all sidechain effects of one strip must use the same source", owner));
                }
                key = Some(ci);
            }
            units.push(FxUnit { vals, fx: f, bypass: s.bypass, keyed });
        }
        let (pl, pr) = pan_gains(pan);
        let g = db_to_lin(vol_db);
        let kn = if key.is_some() { CHUNK } else { 0 };
        Ok(Strip { fx: units, vol_db, pan, gl: pl * g, gr: pr * g, autos: vec![], l: vec![0.0; CHUNK], r: vec![0.0; CHUNK], peak: 0.0, sumsq: 0.0, key, kl: vec![0.0; kn], kr: vec![0.0; kn], send_db: vec![] })
    }

    /// Apply automation for the sub-block starting at `pos`. Returns true if instrument params changed.
    fn automate(&mut self, pos: u64, inst_vals: Option<&mut Vec<f32>>) -> bool {
        if self.autos.is_empty() {
            return false;
        }
        let mut inst_changed = false;
        let mut inst_vals = inst_vals;
        for a in &self.autos {
            let v = eval(&a.pts, pos as f64);
            match a.target {
                Target::Vol => self.vol_db = v,
                Target::Pan => self.pan = v,
                Target::Inst(i) => {
                    if let Some(iv) = inst_vals.as_deref_mut() {
                        if iv[i] != v {
                            iv[i] = v;
                            inst_changed = true;
                        }
                    }
                }
                Target::Fx(f, i) => {
                    let u = &mut self.fx[f];
                    if u.vals[i] != v {
                        u.vals[i] = v;
                        u.fx.set_params(&u.vals);
                    }
                }
                Target::Send(i) => self.send_db[i] = v,
            }
        }
        inst_changed
    }

    /// Effects, fader and pan for `l[off..off+m]`.
    fn finish(&mut self, off: usize, m: usize, pos: u64) {
        let (l, r) = (&mut self.l[off..off + m], &mut self.r[off..off + m]);
        for u in self.fx.iter_mut().filter(|u| !u.bypass) {
            if u.keyed && !self.kl.is_empty() {
                u.fx.process_keyed(l, r, pos, &self.kl[off..off + m], &self.kr[off..off + m]);
            } else {
                u.fx.process(l, r, pos);
            }
        }
        let (pl, pr) = pan_gains(self.pan);
        let g = db_to_lin(self.vol_db);
        let (tl, tr) = (pl * g, pr * g);
        let (dl, dr) = ((tl - self.gl) / m as f32, (tr - self.gr) / m as f32);
        let mut peak = self.peak;
        let mut sq = 0.0f32;
        for i in 0..m {
            self.gl += dl;
            self.gr += dr;
            l[i] *= self.gl;
            r[i] *= self.gr;
            peak = peak.max(l[i].abs()).max(r[i].abs());
            sq += l[i] * l[i] + r[i] * r[i];
        }
        self.gl = tl;
        self.gr = tr;
        self.peak = peak;
        self.sumsq += sq as f64;
    }

    fn process_bus(&mut self, start: u64, n: usize) {
        no_denormals();
        let mut off = 0;
        while off < n {
            let m = (n - off).min(SUB);
            let pos = start + off as u64;
            self.automate(pos, None);
            self.finish(off, m, pos);
            off += m;
        }
    }
}

struct Ev {
    at: u64,
    pitch: i32,
    vel: f32,
    len: usize,
    mute: bool,
    slide: f32,
    vib: f32,
    shape: i8,
}

struct Chan {
    name: String,
    inst: Box<dyn Instrument>,
    vals: Vec<f32>,
    events: Vec<Ev>,
    next: usize,
    strip: Strip,
    sends: Vec<SendTo>,
    /// 0 = master, i + 1 = bus i
    out: usize,
    audible: bool,
    /// rendered even when muted, because another strip is ducked by it (a "ghost" trigger)
    feeds_key: bool,
}

/// A post-fader send. An automated send records its gain for every sub-block of the chunk.
struct SendTo {
    bus: usize,
    gain: f32,
    automated: bool,
    curve: Vec<f32>,
    prev: f32,
}

impl Chan {
    fn process(&mut self, start: u64, n: usize) {
        if !self.audible && !self.feeds_key {
            return;
        }
        no_denormals();
        self.strip.l[..n].fill(0.0);
        self.strip.r[..n].fill(0.0);
        let mut off = 0;
        while off < n {
            let m = (n - off).min(SUB);
            let pos = start + off as u64;
            if self.strip.automate(pos, Some(&mut self.vals)) {
                self.inst.set_params(&self.vals);
            }
            for (si, s) in self.sends.iter_mut().enumerate().filter(|(_, s)| s.automated) {
                s.curve[off / SUB] = db_to_lin(self.strip.send_db[si]);
            }
            let end = pos + m as u64;
            let mut cur = off;
            while self.next < self.events.len() && self.events[self.next].at < end {
                let e = &self.events[self.next];
                let eo = (e.at.max(pos) - start) as usize;
                if eo > cur {
                    self.inst.render(&mut self.strip.l[cur..eo], &mut self.strip.r[cur..eo]);
                    cur = eo;
                }
                self.inst.note_on(&NoteEv { pitch: e.pitch, vel: e.vel, len: e.len, mute: e.mute, slide: e.slide, vib: e.vib, shape: e.shape });
                self.next += 1;
            }
            if cur < off + m {
                self.inst.render(&mut self.strip.l[cur..off + m], &mut self.strip.r[cur..off + m]);
            }
            self.strip.finish(off, m, pos);
            off += m;
        }
    }
}

/// Render one chunk of every channel in parallel. Channels ducked by another channel wait for it.
fn process_channels(chans: &mut [Chan], pos: u64, n: usize) {
    chans.par_iter_mut().filter(|c| c.strip.key.is_none()).for_each(|c| c.process(pos, n));
    let deps: Vec<(usize, usize)> = chans.iter().enumerate().filter_map(|(i, c)| c.strip.key.map(|k| (i, k))).collect();
    if deps.is_empty() {
        return;
    }
    for &(i, k) in &deps {
        let (kl, kr) = (chans[k].strip.l[..n].to_vec(), chans[k].strip.r[..n].to_vec());
        chans[i].strip.kl[..n].copy_from_slice(&kl);
        chans[i].strip.kr[..n].copy_from_slice(&kr);
    }
    chans.par_iter_mut().filter(|c| c.strip.key.is_some()).for_each(|c| c.process(pos, n));
}

/// Which strip and parameter an automation target string points at.
/// Targets: "<strip>.volume", "<strip>.pan", "<channel>.<instrument param>",
/// "<strip>.<fx kind>.<param>", "<strip>.fx<N>.<param>" (N is 1-based). strip = channel, bus or "master".
pub fn resolve_target(p: &Project, target: &str) -> Result<(usize, usize, TargetInfo), String> {
    let (strip, rest) = target.split_once('.').ok_or("target must look like 'strip.param' (e.g. 'lead.cutoff', 'master.volume', 'gtr.amp.drive')")?;
    // strip class: 0 channel, 1 bus, 2 master
    let (class, idx, fxs, inst_kind): (usize, usize, &[FxSpec], Option<&'static Kind>) = if strip == "master" {
        (2, 0, &p.master.fx, None)
    } else if let Some(i) = p.channels.iter().position(|c| c.name == strip) {
        (0, i, &p.channels[i].fx, inst::kind(&p.channels[i].instrument))
    } else if let Some(i) = p.buses.iter().position(|b| b.name == strip) {
        (1, i, &p.buses[i].fx, None)
    } else {
        return Err(format!("automation target '{}': no channel or bus named '{}'", target, strip));
    };
    let info = match rest {
        "volume" => TargetInfo { t: T::Vol, min: -90.0, max: 24.0 },
        "pan" => TargetInfo { t: T::Pan, min: -1.0, max: 1.0 },
        _ if rest.starts_with("send.") => {
            let bus = &rest[5..];
            if class != 0 {
                return Err(format!("'{}': only channels have sends", target));
            }
            let si = p.channels[idx].sends.iter().position(|s| s.bus == bus).ok_or_else(|| {
                format!("'{}': channel '{}' has no send to '{}' - add it first (music_mixer set strip={} sends={{\"{}\": -90}})", target, strip, bus, strip, bus)
            })?;
            TargetInfo { t: T::Send(si), min: -90.0, max: 12.0 }
        }
        _ => {
            if let Some((sel, param)) = rest.split_once('.') {
                let fi = if let Some(n) = sel.strip_prefix("fx").and_then(|n| n.parse::<usize>().ok()) {
                    if n == 0 || n > fxs.len() {
                        return Err(format!("'{}': strip '{}' has {} fx", target, strip, fxs.len()));
                    }
                    n - 1
                } else {
                    fxs.iter().position(|f| f.kind.eq_ignore_ascii_case(sel)).ok_or_else(|| format!("'{}': strip '{}' has no '{}' fx", target, strip, sel))?
                };
                let kind = fx::kind(&fxs[fi].kind).ok_or("unknown fx kind")?;
                let pi = kind.index(param).ok_or_else(|| format!("'{}': fx '{}' has no parameter '{}'", target, kind.name, param))?;
                let d = &kind.params[pi];
                TargetInfo { t: T::Fx(fi, pi), min: d.min, max: d.max }
            } else {
                let kind = inst_kind.ok_or_else(|| format!("'{}': '{}' is not volume/pan and '{}' has no instrument", target, rest, strip))?;
                let pi = kind.index(rest).ok_or_else(|| {
                    format!("'{}': instrument '{}' has no parameter '{}' (also valid: volume, pan, <fx>.<param>)", target, kind.name, rest)
                })?;
                let d = &kind.params[pi];
                TargetInfo { t: T::Inst(pi), min: d.min, max: d.max }
            }
        }
    };
    Ok((class, idx, info))
}

pub enum T {
    Vol,
    Pan,
    Inst(usize),
    Fx(usize, usize),
    Send(usize),
}

/// For every bus: where it plays into (0 = master, i + 1 = bus i) and its depth in the routing
/// (a bus is processed after all buses that play into it).
pub fn bus_routing(p: &Project) -> Result<(Vec<usize>, Vec<usize>), String> {
    let nb = p.buses.len();
    let mut out = vec![0usize; nb];
    for (i, b) in p.buses.iter().enumerate() {
        if let Some(o) = b.output.as_deref().filter(|o| *o != "master") {
            let j = p.buses.iter().position(|x| x.name == o).ok_or_else(|| format!("bus '{}': output bus '{}' does not exist", b.name, o))?;
            if j == i {
                return Err(format!("bus '{}' cannot play into itself", b.name));
            }
            out[i] = j + 1;
        }
    }
    let mut level = vec![0usize; nb];
    // relax until stable; more than nb rounds means a loop
    for round in 0..=nb {
        let mut changed = false;
        for i in 0..nb {
            if out[i] > 0 && level[out[i] - 1] < level[i] + 1 {
                level[out[i] - 1] = level[i] + 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
        if round == nb {
            return Err("bus routing forms a loop (a bus ends up playing into itself)".into());
        }
    }
    Ok((out, level))
}
pub struct TargetInfo {
    pub t: T,
    pub min: f32,
    pub max: f32,
}

pub fn render(
    p: &Project,
    o: &RenderOpts,
    sink: &mut (dyn FnMut(&[f32], &[f32]) -> Result<(), String> + Send),
    mut stem_sink: Option<&mut dyn FnMut(usize, &[f32], &[f32]) -> Result<(), String>>,
) -> Result<RenderInfo, String> {
    let t0 = std::time::Instant::now();
    let threads = init_pool();
    let sr_u = o.sample_rate.unwrap_or(p.sample_rate);
    let sr = sr_u as f32;
    let bpm = p.bpm as f32;
    // sample position of a beat, following the tempo map
    let t_start = p.seconds(o.start_beat);
    let pos_of = |beat: f64| -> f64 { (p.seconds(beat) - t_start) * sr as f64 };
    let end_beat = o.end_beat.unwrap_or_else(|| p.song_beats());
    if end_beat <= o.start_beat {
        return Err("nothing to render: the song is empty (place patterns with music_song) or the range is empty".into());
    }
    let any_solo = p.channels.iter().any(|c| c.solo);

    let mut buses: Vec<Strip> = Vec::new();
    for b in &p.buses {
        buses.push(Strip::new(p, &b.fx, b.volume, b.pan, sr, bpm, &format!("bus '{}'", b.name))?);
    }
    let mut master = Strip::new(p, &p.master.fx, p.master.volume, 0.0, sr, bpm, "master")?;

    let mut chans: Vec<Chan> = Vec::new();
    for (ci, c) in p.channels.iter().enumerate() {
        let kind = inst::kind(&c.instrument).ok_or_else(|| format!("channel '{}': unknown instrument '{}'", c.name, c.instrument))?;
        let vals = kind.resolve(c.preset.as_deref(), &c.params).map_err(|e| format!("channel '{}': {}", c.name, e))?;
        let audible = match &o.only {
            Some(list) => list.iter().any(|n| n == &c.name),
            None => !c.mute && (!any_solo || c.solo),
        };
        let mut instr = inst::make(kind.name, sr, 1000 + ci as u32 * 7919, c, p, &vals).map_err(|e| format!("channel '{}': {}", c.name, e))?;
        instr.set_params(&vals);
        let mut strip = Strip::new(p, &c.fx, c.volume, c.pan, sr, bpm, &format!("channel '{}'", c.name))?;
        let mut sends = Vec::new();
        for s in &c.sends {
            let bi = p.buses.iter().position(|b| b.name == s.bus).ok_or_else(|| format!("channel '{}': send to unknown bus '{}'", c.name, s.bus))?;
            sends.push(SendTo { bus: bi, gain: db_to_lin(s.db), automated: false, curve: vec![], prev: db_to_lin(s.db) });
            strip.send_db.push(s.db);
        }
        let out = match &c.output {
            None => 0,
            Some(n) if n == "master" => 0,
            Some(n) => p.buses.iter().position(|b| &b.name == n).ok_or_else(|| format!("channel '{}': output bus '{}' does not exist", c.name, n))? + 1,
        };
        chans.push(Chan { name: c.name.clone(), inst: instr, vals, events: vec![], next: 0, strip, sends, out, audible, feeds_key: false });
    }

    // sidechain sources are rendered even when muted; a source must not be ducked itself
    let keys: Vec<usize> = chans.iter().filter_map(|c| c.strip.key).chain(buses.iter().filter_map(|b| b.key)).chain(master.key).collect();
    for k in keys {
        if chans[k].strip.key.is_some() {
            return Err(format!("channel '{}' is a sidechain source and cannot have a sidechain effect itself", chans[k].name));
        }
        chans[k].feeds_key = true;
    }

    // automation lanes
    for lane in &p.automation {
        if lane.points.is_empty() {
            continue;
        }
        let (class, idx, info) = resolve_target(p, &lane.target)?;
        let pts: Vec<(f64, f32)> = lane.points.iter().map(|(b, v)| (pos_of(*b), *v)).collect();
        let target = match info.t {
            T::Vol => Target::Vol,
            T::Pan => Target::Pan,
            T::Inst(i) => Target::Inst(i),
            T::Fx(f, i) => Target::Fx(f, i),
            T::Send(i) => {
                let s = &mut chans[idx].sends[i];
                s.automated = true;
                s.curve = vec![0.0; CHUNK / SUB];
                Target::Send(i)
            }
        };
        let strip = match class {
            0 => &mut chans[idx].strip,
            1 => &mut buses[idx],
            _ => &mut master,
        };
        strip.autos.push(Auto { target, pts });
    }
    // start with automated values in place (no fade from the static value)
    for c in chans.iter_mut() {
        if c.strip.automate(0, Some(&mut c.vals)) {
            c.inst.set_params(&c.vals);
        }
        for (si, s) in c.sends.iter_mut().enumerate().filter(|(_, s)| s.automated) {
            s.prev = db_to_lin(c.strip.send_db[si]);
        }
    }
    let (bus_out, bus_level) = bus_routing(p)?;
    let max_level = bus_level.iter().copied().max().unwrap_or(0);
    for s in buses.iter_mut().chain(std::iter::once(&mut master)) {
        s.automate(0, None);
    }
    for s in chans.iter_mut().map(|c| &mut c.strip).chain(buses.iter_mut()).chain(std::iter::once(&mut master)) {
        let (pl, pr) = pan_gains(s.pan);
        let g = db_to_lin(s.vol_db);
        s.gl = pl * g;
        s.gr = pr * g;
    }

    // schedule notes
    let swing = p.swing as f64;
    for clip in &p.clips {
        let Some(pat) = p.pattern(&clip.pattern) else { continue };
        for rep in 0..clip.repeat {
            let base = clip.beat + rep as f64 * pat.beats;
            for (cname, notes) in &pat.tracks {
                if let Some(only) = &clip.channels {
                    if !only.iter().any(|n| n == cname) {
                        continue;
                    }
                }
                let Some(ci) = p.channels.iter().position(|c| &c.name == cname) else { continue };
                let is_drums = p.channels[ci].is_drums();
                for n in notes {
                    if n.t >= pat.beats - 1e-9 {
                        continue;
                    }
                    let mut t = base + n.t;
                    if swing > 0.0 {
                        let s16 = t * 4.0;
                        if (s16 - s16.round()).abs() < 0.02 && (s16.round() as i64).rem_euclid(2) == 1 {
                            t += swing * (1.0 / 12.0);
                        }
                    }
                    if t < o.start_beat - 1e-9 || t >= end_beat - 1e-9 {
                        continue;
                    }
                    let pitch = if is_drums { n.p } else { n.p + clip.transpose };
                    if !(0..=127).contains(&pitch) {
                        continue;
                    }
                    chans[ci].events.push(Ev {
                        at: pos_of(t).round().max(0.0) as u64,
                        pitch,
                        vel: n.vel,
                        len: ((pos_of(t + n.len) - pos_of(t)) as usize).max(1),
                        mute: n.mute,
                        slide: n.slide,
                        vib: n.vib,
                        shape: n.shape,
                    });
                }
            }
        }
    }
    for c in chans.iter_mut() {
        c.events.sort_by_key(|e| e.at);
    }

    let song_frames = pos_of(end_beat).ceil() as u64;
    let max_total = song_frames + (o.max_tail.max(0.0) as f64 * sr as f64) as u64;
    let quiet = 0.0003f32;
    let mut pos = 0u64;
    let mut n = ((max_total - pos) as usize).min(CHUNK);
    if n > 0 {
        process_channels(&mut chans, pos, n);
    }
    // Two-stage pipeline: while buses + master + output handle chunk k,
    // the channels already render chunk k + 1.
    while n > 0 {
        master.l[..n].fill(0.0);
        master.r[..n].fill(0.0);
        for b in buses.iter_mut() {
            b.l[..n].fill(0.0);
            b.r[..n].fill(0.0);
        }
        // sidechain keys of buses and the master: the source channel's output of this chunk
        for s in buses.iter_mut().chain(std::iter::once(&mut master)) {
            if let Some(k) = s.key {
                s.kl[..n].copy_from_slice(&chans[k].strip.l[..n]);
                s.kr[..n].copy_from_slice(&chans[k].strip.r[..n]);
            }
        }
        for (ci, c) in chans.iter_mut().enumerate() {
            if !c.audible {
                continue;
            }
            let (cl, cr) = (&c.strip.l[..n], &c.strip.r[..n]);
            if let Some(ss) = stem_sink.as_deref_mut() {
                ss(ci, cl, cr)?;
            }
            let dst = if c.out == 0 { &mut master } else { &mut buses[c.out - 1] };
            for i in 0..n {
                dst.l[i] += cl[i];
                dst.r[i] += cr[i];
            }
            for s in c.sends.iter_mut() {
                let b = &mut buses[s.bus];
                if !s.automated {
                    for i in 0..n {
                        b.l[i] += cl[i] * s.gain;
                        b.r[i] += cr[i] * s.gain;
                    }
                    continue;
                }
                // ramp from one sub-block's level to the next
                let mut g = s.prev;
                let mut off = 0;
                while off < n {
                    let m = (n - off).min(SUB);
                    let target = s.curve[off / SUB];
                    let step = (target - g) / m as f32;
                    for i in off..off + m {
                        g += step;
                        b.l[i] += cl[i] * g;
                        b.r[i] += cr[i] * g;
                    }
                    g = target;
                    off += m;
                }
                s.prev = g;
            }
        }
        let next_pos = pos + n as u64;
        let next_n = ((max_total - next_pos) as usize).min(CHUNK);
        let (chans_ref, buses_ref, master_ref, sink_ref) = (&mut chans, &mut buses, &mut master, &mut *sink);
        let (bus_out, bus_level) = (&bus_out, &bus_level);
        let (_, stage2) = rayon::join(
            move || {
                if next_n > 0 {
                    process_channels(chans_ref, next_pos, next_n);
                }
            },
            move || -> Result<f32, String> {
                let (buses, master) = (buses_ref, master_ref);
                // buses that feed other buses first, level by level
                for lv in 0..=max_level {
                    buses.par_iter_mut().enumerate().filter(|(bi, _)| bus_level[*bi] == lv).for_each(|(_, b)| b.process_bus(pos, n));
                    for bi in (0..buses.len()).filter(|bi| bus_level[*bi] == lv && !p.buses[*bi].mute) {
                        let (src, dst): (&Strip, &mut Strip) = match bus_out[bi] {
                            0 => (&buses[bi], &mut *master),
                            o if o - 1 > bi => {
                                let (a, b) = buses.split_at_mut(o - 1);
                                (&a[bi], &mut b[0])
                            }
                            o => {
                                let (a, b) = buses.split_at_mut(bi);
                                (&b[0], &mut a[o - 1])
                            }
                        };
                        for i in 0..n {
                            dst.l[i] += src.l[i];
                            dst.r[i] += src.r[i];
                        }
                    }
                }
                let before = master.peak;
                master.peak = 0.0;
                master.process_bus(pos, n);
                let chunk_peak = master.peak;
                master.peak = before.max(chunk_peak);
                let last_forced = next_pos >= max_total && next_pos > song_frames;
                if last_forced && chunk_peak > quiet {
                    // the tail limit cuts a ringing sound: fade it out instead of clicking
                    let fade_from = (song_frames.saturating_sub(pos) as usize).min(n);
                    let span = (n - fade_from).max(1) as f32;
                    for i in fade_from..n {
                        let g = 1.0 - (i - fade_from) as f32 / span;
                        master.l[i] *= g;
                        master.r[i] *= g;
                    }
                }
                sink_ref(&master.l[..n], &master.r[..n])?;
                Ok(chunk_peak)
            },
        );
        let chunk_peak = stage2?;
        pos = next_pos;
        if pos >= song_frames && chunk_peak < quiet {
            break;
        }
        n = next_n;
    }

    let frames = pos.max(1);
    let stats = chans
        .iter()
        .map(|c| ChanStat {
            name: c.name.clone(),
            peak: c.strip.peak,
            rms: ((c.strip.sumsq / (frames as f64 * 2.0)) as f32).sqrt(),
            notes: c.events.len(),
            audible: c.audible,
        })
        .collect();
    Ok(RenderInfo { song_frames, chans: stats, elapsed: t0.elapsed().as_secs_f64(), threads })
}
