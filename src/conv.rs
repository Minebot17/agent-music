//! Convolution with a recorded impulse response: real speaker cabinets and real rooms.
//!
//! Zero latency: the first `B` samples of the response are applied directly, the rest by FFT in
//! blocks of `B` (uniformly partitioned overlap-save), whose result is due exactly one block later.

use crate::dsp::*;
use crate::fx::Fx;
use crate::params::{p, Kind, ParamDef};
use std::collections::VecDeque;
use std::path::PathBuf;

static PARAMS: &[ParamDef] = &[
    p("mix", 1.0, 0.0, 1.0, "dry/wet (1 for a cabinet or a reverb bus, 0.2-0.4 for a room on a channel)"),
    p("gain", 0.0, -36.0, 24.0, "output gain of the wet signal, dB"),
    p("length", 0.0, 0.0, 10.0, "use only the first N seconds of the response (0 = all, at most 6 s)"),
    p("predelay", 0.0, 0.0, 200.0, "delay before the response, ms (rooms)"),
];

pub static KIND: Kind = Kind {
    name: "convolver",
    doc: "Convolution with an impulse response file (`file`: WAV/FLAC; looked up in ./sounds and ./sounds/impulses). A cabinet IR after an `amp` with cab=off gives a recorded speaker; a hall IR on a bus is a real room.",
    params: PARAMS,
    presets: &[("cab", &[("mix", 1.0)]), ("room", &[("mix", 0.25), ("predelay", 10.0)]), ("bus", &[("mix", 1.0), ("predelay", 15.0)])],
};

const B: usize = 1024;

/// Find an impulse response: as given, or under the sounds folders.
pub fn resolve(file: &str) -> Result<PathBuf, String> {
    let direct = PathBuf::from(file);
    if direct.is_file() {
        return Ok(direct);
    }
    for d in crate::inst::sfz::sounds_dirs() {
        for sub in ["", "impulses"] {
            let cand = d.join(sub).join(file);
            if cand.is_file() {
                return Ok(cand);
            }
        }
    }
    Err(format!("impulse response not found: {} (looked in the working directory, ./sounds and ./sounds/impulses)", file))
}

/// Impulse responses installed under sounds/impulses.
pub fn installed() -> Vec<String> {
    let mut out = Vec::new();
    fn walk(dir: &std::path::Path, root: &std::path::Path, depth: usize, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.filter_map(|e| e.ok()) {
            let path = e.path();
            if path.is_dir() {
                if depth < 4 {
                    walk(&path, root, depth + 1, out);
                }
            } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav") || x.eq_ignore_ascii_case("flac")) {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    for d in crate::inst::sfz::sounds_dirs() {
        let root = d.join("impulses");
        walk(&root, &root, 0, &mut out);
        if !out.is_empty() {
            break;
        }
    }
    out.sort();
    out
}

fn ifft(re: &mut [f32], im: &mut [f32]) {
    fft(im, re);
    let s = 1.0 / re.len() as f32;
    for x in re.iter_mut() {
        *x *= s;
    }
    for x in im.iter_mut() {
        *x *= s;
    }
}

struct Ch {
    head: Vec<f32>,
    hist: Vec<f32>,
    hpos: usize,
    /// spectra of the tail partitions (bins 0..=B)
    parts: Vec<(Vec<f32>, Vec<f32>)>,
    /// spectra of the most recent input blocks, newest first
    xs: VecDeque<(Vec<f32>, Vec<f32>)>,
    inbuf: Vec<f32>,
    fill: usize,
    out: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Ch {
    fn new(ir: &[f32]) -> Ch {
        let head: Vec<f32> = ir.iter().take(B).copied().collect();
        let mut parts = Vec::new();
        let mut o = B;
        while o < ir.len() {
            let mut re = vec![0.0f32; 2 * B];
            let mut im = vec![0.0f32; 2 * B];
            let end = (o + B).min(ir.len());
            re[..end - o].copy_from_slice(&ir[o..end]);
            fft(&mut re, &mut im);
            re.truncate(B + 1);
            im.truncate(B + 1);
            parts.push((re, im));
            o += B;
        }
        Ch { head, hist: vec![0.0; B], hpos: 0, parts, xs: VecDeque::new(), inbuf: vec![0.0; 2 * B], fill: 0, out: vec![0.0; B], re: vec![0.0; 2 * B], im: vec![0.0; 2 * B] }
    }

    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        // direct part: the newest sample sits at hpos, older ones before it
        self.hist[self.hpos] = x;
        let n = self.head.len();
        let (a, b) = self.hist.split_at(self.hpos + 1);
        // head[0] * x[n] + head[1] * x[n-1] ...
        let mut y = 0.0f32;
        let take = a.len().min(n);
        for (h, s) in self.head[..take].iter().zip(a.iter().rev()) {
            y += h * s;
        }
        if take < n {
            for (h, s) in self.head[take..].iter().zip(b.iter().rev()) {
                y += h * s;
            }
        }
        self.hpos = (self.hpos + 1) % B;
        if self.parts.is_empty() {
            return y;
        }
        // FFT part
        y += self.out[self.fill];
        self.inbuf[B + self.fill] = x;
        self.fill += 1;
        if self.fill == B {
            self.fill = 0;
            self.block();
        }
        y
    }

    fn block(&mut self) {
        let k = self.parts.len();
        let (mut re, mut im) = if self.xs.len() >= k { self.xs.pop_back().unwrap() } else { (vec![0.0; 2 * B], vec![0.0; 2 * B]) };
        re.resize(2 * B, 0.0);
        im.resize(2 * B, 0.0);
        re.copy_from_slice(&self.inbuf);
        im.fill(0.0);
        fft(&mut re, &mut im);
        re.truncate(B + 1);
        im.truncate(B + 1);
        self.xs.push_front((re, im));
        self.inbuf.copy_within(B.., 0);
        // Y = sum over partitions of X[k - j] * H[j]
        self.re[..B + 1].fill(0.0);
        self.im[..B + 1].fill(0.0);
        for (j, (hr, hi)) in self.parts.iter().enumerate() {
            let Some((xr, xi)) = self.xs.get(j) else { break };
            for b in 0..=B {
                self.re[b] += xr[b] * hr[b] - xi[b] * hi[b];
                self.im[b] += xr[b] * hi[b] + xi[b] * hr[b];
            }
        }
        // rebuild the conjugate-symmetric upper half and go back to time
        for b in 1..B {
            self.re[2 * B - b] = self.re[b];
            self.im[2 * B - b] = -self.im[b];
        }
        ifft(&mut self.re, &mut self.im);
        // overlap-save: the second half is valid; it is played during the next block
        self.out.copy_from_slice(&self.re[B..]);
    }
}

pub struct Convolver {
    sr: f32,
    v: Vec<f32>,
    ir: (Vec<f32>, Vec<f32>),
    ch: Option<[Ch; 2]>,
    built_len: usize,
    pre: [Vec<f32>; 2],
    pre_i: usize,
}

impl Convolver {
    pub fn new(sr: f32, file: Option<&str>) -> Result<Self, String> {
        let file = file.ok_or("convolver needs `file`: an impulse response (WAV or FLAC). catalog fx=convolver lists installed ones")?;
        let path = resolve(file)?;
        let (rate, mut l, mut r) = crate::inst::sfz::read_audio(&path)?;
        if l.len() < 8 {
            return Err(format!("{}: impulse response is empty", path.display()));
        }
        if (rate - sr).abs() > 1.0 {
            // linear resampling to the project rate
            let ratio = rate / sr;
            let n = (l.len() as f32 / ratio) as usize;
            let rs = |x: &[f32]| -> Vec<f32> {
                (0..n)
                    .map(|i| {
                        let p = i as f32 * ratio;
                        let k = (p as usize).min(x.len() - 2);
                        x[k] + (x[k + 1] - x[k]) * (p - k as f32)
                    })
                    .collect()
            };
            l = rs(&l);
            r = rs(&r);
        }
        // unit energy: broadband material keeps its loudness
        let energy: f32 = l.iter().chain(r.iter()).map(|x| x * x).sum::<f32>() / 2.0;
        let g = 1.0 / energy.sqrt().max(1e-6);
        for x in l.iter_mut().chain(r.iter_mut()) {
            *x *= g;
        }
        let max_pre = (0.21 * sr) as usize + 2;
        let mut c = Convolver { sr, v: PARAMS.iter().map(|d| d.def).collect(), ir: (l, r), ch: None, built_len: 0, pre: [vec![0.0; max_pre], vec![0.0; max_pre]], pre_i: 0 };
        c.build();
        Ok(c)
    }

    fn build(&mut self) {
        let max = (6.0 * self.sr) as usize;
        let want = if self.v[2] > 0.0 { (self.v[2] * self.sr) as usize } else { max };
        let len = self.ir.0.len().min(want).min(max).max(8);
        if len == self.built_len && self.ch.is_some() {
            return;
        }
        // a short fade at the cut keeps a truncated tail from clicking
        let fade = (len / 8).clamp(1, 2048);
        let cut = |x: &[f32]| -> Vec<f32> {
            let mut v = x[..len].to_vec();
            if len < x.len() {
                for i in 0..fade {
                    v[len - 1 - i] *= i as f32 / fade as f32;
                }
            }
            v
        };
        self.ch = Some([Ch::new(&cut(&self.ir.0)), Ch::new(&cut(&self.ir.1))]);
        self.built_len = len;
    }
}

impl Fx for Convolver {
    fn set_params(&mut self, v: &[f32]) {
        self.v = v.to_vec();
        self.build();
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _pos: u64) {
        let (mix, gain) = (self.v[0], db_to_lin(self.v[1]));
        let pd = ((self.v[3] * 0.001 * self.sr) as usize).min(self.pre[0].len() - 1);
        let n = self.pre[0].len();
        let Some([a, b]) = self.ch.as_mut() else { return };
        for i in 0..l.len() {
            let (mut xl, mut xr) = (l[i], r[i]);
            if pd > 0 {
                self.pre[0][self.pre_i] = xl;
                self.pre[1][self.pre_i] = xr;
                let rd = (self.pre_i + n - pd) % n;
                xl = self.pre[0][rd];
                xr = self.pre[1][rd];
                self.pre_i = (self.pre_i + 1) % n;
            }
            let (wl, wr) = (a.tick(xl) * gain, b.tick(xr) * gain);
            l[i] = l[i] * (1.0 - mix) + wl * mix;
            r[i] = r[i] * (1.0 - mix) + wr * mix;
        }
    }
}
