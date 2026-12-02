//! Streaming analysis: what an agent "hears". Loudness (BS.1770 LUFS), peaks, stereo image,
//! spectral balance, a per-bar loudness curve, a per-bar spectrum heatmap in text and a
//! waveform + spectrogram PNG.

use crate::dsp::{fft, lin_to_db};
use crate::render::RenderInfo;
use serde_json::{json, Value};

const FFT: usize = 4096;
const HOP: usize = 2048;
const IMG_BANDS: usize = 96;
const EDGES: [f32; 9] = [20.0, 60.0, 150.0, 400.0, 1000.0, 2500.0, 6000.0, 12000.0, 24000.0];
const BAND_NAMES: [&str; 8] = ["sub", "bass", "low_mid", "mid", "high_mid", "presence", "high", "air"];
const BAND_LABELS: [&str; 8] = ["<60  ", "60   ", "150  ", "400  ", "1k   ", "2.5k ", "6k   ", "12k+ "];

#[derive(Clone, Copy, Default)]
struct Bq64 {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}
impl Bq64 {
    #[inline]
    fn tick(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

fn k_weighting(sr: f64) -> (Bq64, Bq64) {
    let pi = std::f64::consts::PI;
    // stage 1: high shelf
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (pi * f0 / sr).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let s1 = Bq64 {
        b0: (vh + vb * k / q + k * k) / a0,
        b1: 2.0 * (k * k - vh) / a0,
        b2: (vh - vb * k / q + k * k) / a0,
        a1: 2.0 * (k * k - 1.0) / a0,
        a2: (1.0 - k / q + k * k) / a0,
        z1: 0.0,
        z2: 0.0,
    };
    // stage 2: high pass
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (pi * f0 / sr).tan();
    let a0 = 1.0 + k / q + k * k;
    let s2 = Bq64 { b0: 1.0, b1: -2.0, b2: 1.0, a1: 2.0 * (k * k - 1.0) / a0, a2: (1.0 - k / q + k * k) / a0, z1: 0.0, z2: 0.0 };
    (s1, s2)
}

pub struct Analyzer {
    sr: f32,
    /// frame at which each bar starts (index 0 = first rendered bar)
    bar_starts: Vec<f64>,
    first_bar: usize,
    n: u64,
    peak: [f32; 2],
    sum: [f64; 2],
    sum_lr: f64,
    dc: [f64; 2],
    clipped: u64,
    kw: [(Bq64, Bq64); 2],
    blk_acc: f64,
    blk_n: usize,
    blk_len: usize,
    blocks: Vec<f64>,
    bar_sum: Vec<f64>,
    bar_peak: Vec<f32>,
    bar_n: Vec<u32>,
    ring: Vec<f32>,
    fill: usize,
    win: Vec<f32>,
    band_bins: [(usize, usize); 8],
    img_bins: Vec<(usize, usize)>,
    band_tot: [f64; 8],
    bar_band: Vec<[f64; 8]>,
    spec: Vec<[u8; IMG_BANDS]>,
    wave: Vec<(f32, f32)>,
    wmin: f32,
    wmax: f32,
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Analyzer {
    pub fn new(sr: u32, bar_starts: Vec<f64>, first_bar: usize) -> Self {
        let srf = sr as f32;
        let bin = |f: f32| ((f / srf * FFT as f32).round() as usize).clamp(1, FFT / 2);
        let mut band_bins = [(0, 0); 8];
        for b in 0..8 {
            band_bins[b] = (bin(EDGES[b]), bin(EDGES[b + 1]).max(bin(EDGES[b]) + 1));
        }
        let (lo, hi) = (30.0f32, 18000.0f32.min(srf * 0.48));
        let img_bins = (0..IMG_BANDS)
            .map(|i| {
                let f0 = lo * (hi / lo).powf(i as f32 / IMG_BANDS as f32);
                let f1 = lo * (hi / lo).powf((i + 1) as f32 / IMG_BANDS as f32);
                let a = bin(f0);
                (a, bin(f1).max(a + 1))
            })
            .collect();
        let kw = k_weighting(sr as f64);
        Analyzer {
            sr: srf,
            bar_starts,
            first_bar,
            n: 0,
            peak: [0.0; 2],
            sum: [0.0; 2],
            sum_lr: 0.0,
            dc: [0.0; 2],
            clipped: 0,
            kw: [kw, kw],
            blk_acc: 0.0,
            blk_n: 0,
            blk_len: (sr as usize) / 10,
            blocks: Vec::new(),
            bar_sum: Vec::new(),
            bar_peak: Vec::new(),
            bar_n: Vec::new(),
            ring: vec![0.0; FFT],
            fill: 0,
            win: (0..FFT).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos()).collect(),
            band_bins,
            img_bins,
            band_tot: [0.0; 8],
            bar_band: Vec::new(),
            spec: Vec::new(),
            wave: Vec::new(),
            wmin: 0.0,
            wmax: 0.0,
            re: vec![0.0; FFT],
            im: vec![0.0; FFT],
        }
    }

    pub fn push(&mut self, l: &[f32], r: &[f32], gain: f32) {
        for i in 0..l.len() {
            let (a, b) = (l[i] * gain, r[i] * gain);
            self.peak[0] = self.peak[0].max(a.abs());
            self.peak[1] = self.peak[1].max(b.abs());
            if a.abs() >= 0.9999 || b.abs() >= 0.9999 {
                self.clipped += 1;
            }
            self.sum[0] += (a * a) as f64;
            self.sum[1] += (b * b) as f64;
            self.sum_lr += (a * b) as f64;
            self.dc[0] += a as f64;
            self.dc[1] += b as f64;
            // loudness
            let ka = self.kw[0].1.tick(self.kw[0].0.tick(a as f64));
            let kb = self.kw[1].1.tick(self.kw[1].0.tick(b as f64));
            self.blk_acc += ka * ka + kb * kb;
            self.blk_n += 1;
            if self.blk_n == self.blk_len {
                self.blocks.push(self.blk_acc / self.blk_len as f64);
                self.blk_acc = 0.0;
                self.blk_n = 0;
            }
            // per bar
            let bar = self.bar_of(self.n as f64);
            if bar >= self.bar_sum.len() {
                self.bar_sum.resize(bar + 1, 0.0);
                self.bar_peak.resize(bar + 1, 0.0);
                self.bar_n.resize(bar + 1, 0);
                self.bar_band.resize(bar + 1, [0.0; 8]);
            }
            self.bar_sum[bar] += (a * a + b * b) as f64;
            self.bar_peak[bar] = self.bar_peak[bar].max(a.abs()).max(b.abs());
            self.bar_n[bar] += 1;
            // spectrum
            let m = (a + b) * 0.5;
            self.wmin = self.wmin.min(m);
            self.wmax = self.wmax.max(m);
            self.ring[self.fill] = m;
            self.fill += 1;
            self.n += 1;
            if self.fill == FFT {
                self.frame(bar);
                self.ring.copy_within(HOP.., 0);
                self.fill = FFT - HOP;
            }
        }
    }

    /// Index of the bar a frame falls into; after the last known bar start the last bar length repeats.
    fn bar_of(&self, frame: f64) -> usize {
        let s = &self.bar_starts;
        if s.len() < 2 {
            return 0;
        }
        let last = s.len() - 1;
        if frame >= s[last] {
            let len = (s[last] - s[last - 1]).max(1.0);
            return last + ((frame - s[last]) / len) as usize;
        }
        s.partition_point(|b| *b <= frame).saturating_sub(1)
    }

    fn frame(&mut self, bar: usize) {
        for i in 0..FFT {
            self.re[i] = self.ring[i] * self.win[i];
            self.im[i] = 0.0;
        }
        fft(&mut self.re, &mut self.im);
        let pw = |re: &[f32], im: &[f32], a: usize, b: usize| -> f64 {
            let mut s = 0.0f64;
            for k in a..b.min(FFT / 2) {
                s += (re[k] * re[k] + im[k] * im[k]) as f64;
            }
            s
        };
        for b in 0..8 {
            let e = pw(&self.re, &self.im, self.band_bins[b].0, self.band_bins[b].1);
            self.band_tot[b] += e;
            self.bar_band[bar][b] += e;
        }
        let mut col = [0u8; IMG_BANDS];
        let norm = 1.0 / (FFT as f64 * 0.25).powi(2);
        for (i, &(a, b)) in self.img_bins.iter().enumerate() {
            let e = pw(&self.re, &self.im, a, b) / (b - a) as f64 * norm;
            let db = 10.0 * (e + 1e-12).log10();
            col[i] = (((db + 84.0) / 84.0).clamp(0.0, 1.0) * 255.0) as u8;
        }
        self.spec.push(col);
        self.wave.push((self.wmin, self.wmax));
        self.wmin = 0.0;
        self.wmax = 0.0;
    }

    fn lufs(&self) -> f32 {
        // 400 ms blocks, 75% overlap, absolute gate -70 LUFS, relative gate -10 LU
        if self.blocks.len() < 4 {
            let e = self.blocks.iter().sum::<f64>() / self.blocks.len().max(1) as f64;
            return (-0.691 + 10.0 * (e + 1e-12).log10()) as f32;
        }
        let z: Vec<f64> = self.blocks.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect();
        let l = |e: f64| -0.691 + 10.0 * (e + 1e-12).log10();
        let abs: Vec<f64> = z.iter().copied().filter(|&e| l(e) > -70.0).collect();
        if abs.is_empty() {
            return -70.0;
        }
        let rel = l(abs.iter().sum::<f64>() / abs.len() as f64) - 10.0;
        let gated: Vec<f64> = abs.iter().copied().filter(|&e| l(e) > rel).collect();
        if gated.is_empty() {
            return -70.0;
        }
        l(gated.iter().sum::<f64>() / gated.len() as f64) as f32
    }

    /// Loudness range: spread between the quiet and the loud passages (3 s windows), in LU.
    fn lra(&self) -> f32 {
        let l = |e: f64| -0.691 + 10.0 * (e + 1e-12).log10();
        if self.blocks.len() < 40 {
            return 0.0;
        }
        let win: Vec<f64> = self.blocks.windows(30).step_by(10).map(|w| l(w.iter().sum::<f64>() / 30.0)).filter(|x| *x > -70.0).collect();
        if win.len() < 3 {
            return 0.0;
        }
        let mean = win.iter().sum::<f64>() / win.len() as f64;
        let mut kept: Vec<f64> = win.into_iter().filter(|x| *x > mean - 20.0).collect();
        kept.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let q = |f: f64| kept[((kept.len() - 1) as f64 * f).round() as usize];
        (q(0.95) - q(0.10)) as f32
    }

    /// How this mix differs from a reference recording analysed the same way.
    pub fn compare(&self, reference: &Analyzer, name: &str) -> Value {
        let r1 = |x: f32| (x as f64 * 10.0).round() / 10.0;
        let stats = |a: &Analyzer| {
            let n = a.n.max(1) as f64;
            let peak = a.peak[0].max(a.peak[1]);
            let rms = (((a.sum[0] + a.sum[1]) / (2.0 * n)) as f32).sqrt();
            let corr = if a.sum[0] > 0.0 && a.sum[1] > 0.0 { (a.sum_lr / (a.sum[0] * a.sum[1]).sqrt()) as f32 } else { 1.0 };
            let tot: f64 = a.band_tot.iter().sum::<f64>().max(1e-20);
            let share: Vec<f32> = a.band_tot.iter().map(|e| (10.0 * (e / tot + 1e-9).log10()) as f32).collect();
            (a.lufs(), lin_to_db(peak) - lin_to_db(rms), corr, a.lra(), share)
        };
        let (ml, mc, mcorr, mlra, ms) = stats(self);
        let (rl, rc, rcorr, rlra, rs) = stats(reference);
        let mut hints: Vec<String> = Vec::new();
        let mut bands = serde_json::Map::new();
        for b in 0..8 {
            let d = ms[b] - rs[b];
            // the top band is nearly empty in most recordings: small absolute levels, large dB swings
            let audible = ms[b].max(rs[b]) > -45.0;
            bands.insert(BAND_NAMES[b].to_string(), json!(format!("{:+.1} dB (mix {:.0}, reference {:.0})", d, ms[b], rs[b])));
            if audible && d.abs() >= 3.0 {
                hints.push(format!(
                    "{} ({}-{} Hz): the mix has {:.0} dB {} than the reference.",
                    BAND_NAMES[b],
                    EDGES[b],
                    if b == 7 { 20000.0 } else { EDGES[b + 1] },
                    d.abs(),
                    if d > 0.0 { "more" } else { "less" }
                ));
            }
        }
        if (ml - rl).abs() >= 2.0 {
            hints.push(format!("Loudness: the mix is {:.1} LU {} than the reference ({:.1} vs {:.1} LUFS).", (ml - rl).abs(), if ml > rl { "louder" } else { "quieter" }, ml, rl));
        }
        if (mc - rc).abs() >= 3.0 {
            hints.push(if mc > rc {
                format!("Dynamics: peaks stand {:.0} dB further above the average level than in the reference (less compressed; more compression or limiting would match it).", mc - rc)
            } else {
                format!("Dynamics: the mix is {:.0} dB more squashed than the reference (ease the compressor / limiter).", rc - mc)
            });
        }
        if (mlra - rlra).abs() >= 4.0 && mlra > 0.0 && rlra > 0.0 {
            hints.push(format!("Loudness range: {:.0} LU in the mix, {:.0} LU in the reference ({}).", mlra, rlra, if mlra > rlra { "bigger contrast between sections" } else { "sections are closer in level" }));
        }
        if (mcorr - rcorr).abs() >= 0.25 {
            hints.push(format!("Stereo: correlation {:.2} vs {:.2} in the reference (the mix is {}).", mcorr, rcorr, if mcorr < rcorr { "wider" } else { "narrower" }));
        }
        if hints.is_empty() {
            hints.push("Tonal balance, loudness, dynamics and width are all close to the reference.".into());
        }
        json!({
            "file": name,
            "reference_s": r1(reference.n as f32 / reference.sr),
            "lufs": format!("mix {:.1}, reference {:.1}", ml, rl),
            "crest_db": format!("mix {:.1}, reference {:.1}", mc, rc),
            "loudness_range_lu": format!("mix {:.1}, reference {:.1}", mlra, rlra),
            "stereo_correlation": format!("mix {:.2}, reference {:.2}", mcorr, rcorr),
            "spectrum_mix_minus_reference": bands,
            "hints": hints,
            "note": "band values are shares of each recording's own energy, so they compare tone independent of loudness; a reference measures balance, not the quality of the sounds",
        })
    }

    pub fn report(&self, info: &RenderInfo, full: bool) -> Value {
        let n = self.n.max(1) as f64;
        let peak = self.peak[0].max(self.peak[1]);
        let rms = (((self.sum[0] + self.sum[1]) / (2.0 * n)) as f32).sqrt();
        let lufs = self.lufs();
        let corr = if self.sum[0] > 0.0 && self.sum[1] > 0.0 { (self.sum_lr / (self.sum[0] * self.sum[1]).sqrt()) as f32 } else { 1.0 };
        let balance = lin_to_db((self.sum[0] / n).sqrt() as f32) - lin_to_db((self.sum[1] / n).sqrt() as f32);
        let tot: f64 = self.band_tot.iter().sum::<f64>().max(1e-20);
        let share: Vec<f64> = self.band_tot.iter().map(|e| e / tot).collect();
        let r1 = |x: f32| (x as f64 * 10.0).round() / 10.0;

        let mut hints: Vec<String> = Vec::new();
        if self.clipped > 0 {
            hints.push(format!("CLIPPING: {} samples at full scale. Lower the master volume or put a `limiter` last on the master.", self.clipped));
        }
        if lufs < -20.0 {
            hints.push(format!("Quiet: {:.1} LUFS. Rock/pop masters sit around -14..-9 LUFS; raise levels or the limiter gain.", lufs));
        } else if lufs > -7.0 {
            hints.push(format!("Very loud / crushed: {:.1} LUFS. Reduce the limiter gain.", lufs));
        }
        if peak < 0.5 && self.clipped == 0 {
            hints.push(format!("Unused headroom: peak is {:.1} dBFS.", lin_to_db(peak)));
        }
        let low = share[0] + share[1];
        if low > 0.6 {
            hints.push(format!("Low-heavy: {:.0}% of the energy is below 150 Hz. Lower bass/kick or high-pass other channels.", low * 100.0));
        } else if low < 0.06 {
            hints.push(format!("Thin: only {:.0}% of the energy is below 150 Hz. The mix has no weight (kick/bass too quiet?).", low * 100.0));
        }
        if share[2] > 0.5 {
            hints.push(format!("Muddy: {:.0}% of the energy sits at 150-400 Hz. Cut low mids on guitars/pads/keys.", share[2] * 100.0));
        }
        let high = share[6] + share[7];
        if high > 0.25 {
            hints.push(format!("Harsh: {:.0}% of the energy is above 6 kHz (cymbals / hats / bright synths too loud?).", high * 100.0));
        } else if high < 0.002 {
            hints.push("Dull: almost nothing above 6 kHz. Brighten cymbals, add presence, or check low-pass filters.".to_string());
        }
        if corr < -0.15 {
            hints.push(format!("Phase problem: stereo correlation {:.2} (will cancel in mono).", corr));
        }
        if balance.abs() > 2.5 {
            hints.push(format!("Lopsided: left is {:+.1} dB vs right.", balance));
        }
        for c in &info.chans {
            if !c.audible {
                continue;
            }
            if c.notes == 0 {
                hints.push(format!("Channel '{}' plays no notes in this range.", c.name));
            } else if c.rms < 0.0005 {
                hints.push(format!("Channel '{}' has {} notes but is nearly silent ({:.0} dB).", c.name, c.notes, lin_to_db(c.rms)));
            }
        }

        let bars_db: Vec<i32> = (0..self.bar_sum.len())
            .map(|b| lin_to_db(((self.bar_sum[b] / (2.0 * self.bar_n[b].max(1) as f64)) as f32).sqrt()).round().max(-99.0) as i32)
            .collect();
        let mut out = json!({
            "duration_s": r1(self.n as f32 / self.sr),
            "song_s": r1(info.song_frames as f32 / self.sr),
            "peak_db": r1(lin_to_db(peak)),
            "rms_db": r1(lin_to_db(rms)),
            "lufs": r1(lufs),
            "crest_db": r1(lin_to_db(peak) - lin_to_db(rms)),
            "clipped_samples": self.clipped,
            "stereo_correlation": (corr as f64 * 100.0).round() / 100.0,
            "hints": hints,
            "render": format!("{:.2}s on {} threads ({:.0}x realtime)", info.elapsed, info.threads, self.n as f64 / self.sr as f64 / info.elapsed.max(1e-6)),
        });
        if full {
            let o = out.as_object_mut().unwrap();
            let mut bands = serde_json::Map::new();
            for b in 0..8 {
                bands.insert(
                    format!("{} ({}-{} Hz)", BAND_NAMES[b], EDGES[b], if b == 7 { 20000.0 } else { EDGES[b + 1] }),
                    json!(format!("{:.1}% ({:.0} dB)", share[b] * 100.0, 10.0 * (share[b] + 1e-9).log10())),
                );
            }
            o.insert("balance_db_left_minus_right".into(), json!(r1(balance)));
            o.insert("dc_offset".into(), json!((((self.dc[0].abs() + self.dc[1].abs()) / (2.0 * n)) * 10000.0).round() / 10000.0));
            o.insert("spectrum_share".into(), Value::Object(bands));
            o.insert("first_bar".into(), json!(self.first_bar));
            o.insert("bar_rms_db".into(), json!(bars_db));
            o.insert("spectrum_by_bar".into(), json!(self.heatmap()));
            o.insert(
                "channels".into(),
                json!(info
                    .chans
                    .iter()
                    .filter(|c| c.audible)
                    .map(|c| format!("{}: rms {:.1} dB, peak {:.1} dB, {} notes", c.name, lin_to_db(c.rms), lin_to_db(c.peak), c.notes))
                    .collect::<Vec<_>>()),
            );
        }
        out
    }

    /// Rows = frequency bands (top = highest), columns = bars. Darkness is dB below the loudest cell.
    fn heatmap(&self) -> Vec<String> {
        const RAMP: &[u8] = b" .:-=+*#%@";
        let bars = self.bar_band.len();
        let group = bars.div_ceil(100).max(1);
        let cols = bars.div_ceil(group);
        let mut cell = vec![[0.0f64; 8]; cols];
        for b in 0..bars {
            let frames = (self.bar_n[b] as f64 / HOP as f64).max(1.0);
            for k in 0..8 {
                cell[b / group][k] = cell[b / group][k].max(self.bar_band[b][k] / frames);
            }
        }
        let max = cell.iter().flat_map(|c| c.iter()).cloned().fold(1e-20, f64::max);
        let mut rows = Vec::new();
        let mut ruler = String::from("bar   |");
        for c in 0..cols {
            let bar = self.first_bar + c * group;
            ruler.push(if (bar - 1) % 4 == 0 { char::from_digit(((bar / 10) % 10) as u32, 10).unwrap() } else { ' ' });
        }
        ruler.push('|');
        let mut ruler2 = String::from("      |");
        for c in 0..cols {
            let bar = self.first_bar + c * group;
            ruler2.push(if (bar - 1) % 4 == 0 { char::from_digit((bar % 10) as u32, 10).unwrap() } else { ' ' });
        }
        ruler2.push('|');
        rows.push(ruler);
        rows.push(ruler2);
        for k in (0..8).rev() {
            let mut s = format!("{} |", BAND_LABELS[k]);
            for c in cell.iter() {
                let db = 10.0 * (c[k] / max + 1e-12).log10();
                let idx = (((db + 45.0) / 5.0).floor() as i32 + 1).clamp(0, 9) as usize;
                s.push(RAMP[idx] as char);
            }
            s.push('|');
            rows.push(s);
        }
        rows.push(format!("1 column = {} bar(s); ' .:-=+*#%@' = 5 dB steps below the loudest cell", group));
        rows
    }

    /// Waveform (top) + log-frequency spectrogram 30 Hz..18 kHz (bottom), bar lines on both.
    pub fn write_png(&self, path: &str) -> Result<Value, String> {
        let frames = self.spec.len().max(1);
        let w = frames.clamp(800, 1600);
        let (wave_h, band_h) = (96usize, 3usize);
        let spec_h = IMG_BANDS * band_h;
        let h = wave_h + 4 + spec_h;
        let mut img = vec![12u8; w * h * 3];
        let put = |img: &mut Vec<u8>, x: usize, y: usize, c: [u8; 3]| {
            let o = (y * w + x) * 3;
            img[o..o + 3].copy_from_slice(&c);
        };
        let color = |v: u8| -> [u8; 3] {
            const STOPS: [[f32; 3]; 6] = [[4.0, 4.0, 12.0], [50.0, 12.0, 95.0], [140.0, 35.0, 105.0], [225.0, 85.0, 50.0], [250.0, 175.0, 30.0], [252.0, 255.0, 190.0]];
            let t = v as f32 / 255.0 * 5.0;
            let i = (t as usize).min(4);
            let f = t - i as f32;
            std::array::from_fn(|k| (STOPS[i][k] + (STOPS[i + 1][k] - STOPS[i][k]) * f) as u8)
        };
        for x in 0..w {
            let f0 = x * frames / w;
            let f1 = ((x + 1) * frames / w).max(f0 + 1).min(frames);
            // bar lines
            let bar_a = self.bar_of((f0 as f64 + 2.0) * HOP as f64) as i64;
            let bar_b = self.bar_of((f1 as f64 + 2.0) * HOP as f64) as i64;
            let line = bar_b != bar_a || x == 0;
            let strong = line && (bar_b % 4 == 0);
            if line {
                let c = if strong { [70, 70, 80] } else { [32, 32, 40] };
                for y in 0..wave_h {
                    put(&mut img, x, y, c);
                }
            }
            if self.spec.is_empty() {
                continue;
            }
            let (mut mn, mut mx) = (0.0f32, 0.0f32);
            let mut col = [0u8; IMG_BANDS];
            for f in f0..f1 {
                mn = mn.min(self.wave[f].0);
                mx = mx.max(self.wave[f].1);
                for b in 0..IMG_BANDS {
                    col[b] = col[b].max(self.spec[f][b]);
                }
            }
            let mid = wave_h as f32 / 2.0;
            let y0 = (mid - mx.min(1.0) * (mid - 1.0)) as usize;
            let y1 = (mid - mn.max(-1.0) * (mid - 1.0)) as usize;
            for y in y0..=y1.min(wave_h - 1) {
                put(&mut img, x, y, if mx >= 0.999 || mn <= -0.999 { [255, 70, 70] } else { [90, 200, 235] });
            }
            for b in 0..IMG_BANDS {
                let mut c = color(col[b]);
                if strong {
                    c = [c[0].saturating_add(26), c[1].saturating_add(26), c[2].saturating_add(26)];
                }
                for dy in 0..band_h {
                    put(&mut img, x, wave_h + 4 + (IMG_BANDS - 1 - b) * band_h + dy, c);
                }
            }
        }
        if let Some(parent) = std::path::Path::new(path).parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        let file = std::fs::File::create(path).map_err(|e| format!("cannot create {}: {}", path, e))?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(&img).map_err(|e| e.to_string())?;
        Ok(json!({
            "path": path,
            "size": format!("{}x{}", w, h),
            "layout": "top: waveform (red = clipping); bottom: spectrogram, log frequency 30 Hz (bottom) .. 18 kHz (top); vertical lines = bars, brighter every 4 bars",
            "bars": self.bar_sum.len(),
        }))
    }
}
