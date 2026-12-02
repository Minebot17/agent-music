//! Small DSP building blocks shared by instruments, effects and analysis.

pub const TAU: f32 = std::f32::consts::TAU;
pub const PI: f32 = std::f32::consts::PI;

/// Flush denormals to zero on the calling thread (feedback filters and reverbs get slow otherwise).
#[inline]
pub fn no_denormals() {
    #[cfg(target_arch = "x86_64")]
    #[allow(deprecated)]
    unsafe {
        use std::arch::x86_64::{_mm_getcsr, _mm_setcsr};
        _mm_setcsr(_mm_getcsr() | 0x8040);
    }
}

#[derive(Clone)]
pub struct Rng(u32);
impl Rng {
    pub fn new(seed: u32) -> Self {
        let mut r = Rng(seed.wrapping_mul(2654435761).wrapping_add(0x9E3779B9) | 1);
        r.next_u32();
        r.next_u32();
        r
    }
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    /// 0..1
    #[inline]
    pub fn uni(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16777216.0)
    }
    /// -1..1
    #[inline]
    pub fn bi(&mut self) -> f32 {
        self.uni() * 2.0 - 1.0
    }
}

#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    (db * 0.115_129_25).exp()
}
#[inline]
pub fn lin_to_db(x: f32) -> f32 {
    x.max(1e-10).ln() * 8.685_89
}
#[inline]
pub fn midi_to_hz(n: f32) -> f32 {
    440.0 * 2f32.powf((n - 69.0) / 12.0)
}
/// Cheap, smooth tanh-like saturator (exact at 0, saturates to +-1 at |x| >= 3).
#[inline]
pub fn fast_tanh(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    let x2 = x * x;
    x * (27.0 + x2) / (27.0 + 9.0 * x2)
}
/// Coefficient of a one-pole smoother reaching ~63% in `secs`.
#[inline]
pub fn tau_coef(secs: f32, sr: f32) -> f32 {
    (-1.0 / (secs.max(1e-5) * sr)).exp()
}
/// Constant-power pan, unity at centre. pan in -1..1
#[inline]
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let th = (pan.clamp(-1.0, 1.0) + 1.0) * PI * 0.25;
    (th.cos() * std::f32::consts::SQRT_2, th.sin() * std::f32::consts::SQRT_2)
}

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq)]
pub enum Bq {
    Lp,
    Hp,
    Bp,
    Notch,
    Peak,
    LowShelf,
    HighShelf,
}

/// Biquad, transposed direct form II.
#[derive(Clone, Copy)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}
impl Default for Biquad {
    fn default() -> Self {
        Biquad { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z1: 0.0, z2: 0.0 }
    }
}
impl Biquad {
    pub fn new(kind: Bq, sr: f32, f: f32, q: f32, gain_db: f32) -> Self {
        let mut b = Biquad::default();
        b.set(kind, sr, f, q, gain_db);
        b
    }
    pub fn set(&mut self, kind: Bq, sr: f32, f: f32, q: f32, gain_db: f32) {
        let f = f.clamp(10.0, sr * 0.49);
        let w = TAU * f / sr;
        let (sn, cs) = w.sin_cos();
        let q = q.max(0.05);
        let alpha = sn / (2.0 * q);
        let a = 10f32.powf(gain_db / 40.0);
        let (b0, b1, b2, a0, a1, a2);
        match kind {
            Bq::Lp => {
                b0 = (1.0 - cs) * 0.5;
                b1 = 1.0 - cs;
                b2 = (1.0 - cs) * 0.5;
                a0 = 1.0 + alpha;
                a1 = -2.0 * cs;
                a2 = 1.0 - alpha;
            }
            Bq::Hp => {
                b0 = (1.0 + cs) * 0.5;
                b1 = -(1.0 + cs);
                b2 = (1.0 + cs) * 0.5;
                a0 = 1.0 + alpha;
                a1 = -2.0 * cs;
                a2 = 1.0 - alpha;
            }
            Bq::Bp => {
                b0 = alpha;
                b1 = 0.0;
                b2 = -alpha;
                a0 = 1.0 + alpha;
                a1 = -2.0 * cs;
                a2 = 1.0 - alpha;
            }
            Bq::Notch => {
                b0 = 1.0;
                b1 = -2.0 * cs;
                b2 = 1.0;
                a0 = 1.0 + alpha;
                a1 = -2.0 * cs;
                a2 = 1.0 - alpha;
            }
            Bq::Peak => {
                b0 = 1.0 + alpha * a;
                b1 = -2.0 * cs;
                b2 = 1.0 - alpha * a;
                a0 = 1.0 + alpha / a;
                a1 = -2.0 * cs;
                a2 = 1.0 - alpha / a;
            }
            Bq::LowShelf => {
                let sa = 2.0 * a.sqrt() * alpha;
                b0 = a * ((a + 1.0) - (a - 1.0) * cs + sa);
                b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cs);
                b2 = a * ((a + 1.0) - (a - 1.0) * cs - sa);
                a0 = (a + 1.0) + (a - 1.0) * cs + sa;
                a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cs);
                a2 = (a + 1.0) + (a - 1.0) * cs - sa;
            }
            Bq::HighShelf => {
                let sa = 2.0 * a.sqrt() * alpha;
                b0 = a * ((a + 1.0) + (a - 1.0) * cs + sa);
                b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cs);
                b2 = a * ((a + 1.0) + (a - 1.0) * cs - sa);
                a0 = (a + 1.0) - (a - 1.0) * cs + sa;
                a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cs);
                a2 = (a + 1.0) - (a - 1.0) * cs - sa;
            }
        }
        let inv = 1.0 / a0;
        self.b0 = b0 * inv;
        self.b1 = b1 * inv;
        self.b2 = b2 * inv;
        self.a1 = a1 * inv;
        self.a2 = a2 * inv;
    }
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// TPT state variable filter. `g = tan(pi*f/sr)`, `k = 1/Q`.
#[derive(Clone, Copy, Default)]
pub struct Svf {
    ic1: f32,
    ic2: f32,
}
impl Svf {
    #[inline]
    pub fn g(f: f32, sr: f32) -> f32 {
        (PI * (f.clamp(16.0, sr * 0.45)) / sr).tan()
    }
    /// returns (low, band, high)
    #[inline]
    pub fn tick(&mut self, x: f32, g: f32, k: f32) -> (f32, f32, f32) {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        (v2, v1, x - k * v1 - v2)
    }
}

/// ADSR: linear attack, exponential decay/release.
#[derive(Clone, Copy, Default)]
pub struct Adsr {
    pub val: f32,
    stage: u8,
    a_inc: f32,
    d_coef: f32,
    sus: f32,
    r_coef: f32,
}
impl Adsr {
    pub fn start(&mut self, sr: f32, a: f32, d: f32, s: f32, r: f32) {
        self.val = 0.0;
        self.stage = 0;
        self.a_inc = 1.0 / (a.max(0.0003) * sr);
        self.d_coef = tau_coef(d.max(0.001) / 4.0, sr);
        self.sus = s;
        self.r_coef = tau_coef(r.max(0.002) / 5.0, sr);
    }
    #[inline]
    pub fn release(&mut self) {
        if self.stage < 2 {
            self.stage = 2;
        }
    }
    #[inline]
    pub fn done(&self) -> bool {
        self.stage == 3
    }
    #[inline]
    pub fn tick(&mut self) -> f32 {
        match self.stage {
            0 => {
                self.val += self.a_inc;
                if self.val >= 1.0 {
                    self.val = 1.0;
                    self.stage = 1;
                }
            }
            1 => self.val = self.sus + (self.val - self.sus) * self.d_coef,
            2 => {
                self.val *= self.r_coef;
                if self.val < 1e-4 {
                    self.val = 0.0;
                    self.stage = 3;
                }
            }
            _ => {}
        }
        self.val
    }
}

#[inline]
pub fn poly_blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let t = t / dt;
        t + t - t * t - 1.0
    } else if t > 1.0 - dt {
        let t = (t - 1.0) / dt;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

/// In-place radix-2 FFT (len must be a power of two).
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        let (wsin, wcos) = ang.sin_cos();
        let mut i = 0;
        while i < n {
            let (mut cr, mut ci) = (1.0f64, 0.0f64);
            for k in 0..len / 2 {
                let a = i + k;
                let b = a + len / 2;
                let tr = re[b] as f64 * cr - im[b] as f64 * ci;
                let ti = re[b] as f64 * ci + im[b] as f64 * cr;
                re[b] = (re[a] as f64 - tr) as f32;
                im[b] = (im[a] as f64 - ti) as f32;
                re[a] = (re[a] as f64 + tr) as f32;
                im[a] = (im[a] as f64 + ti) as f32;
                let ncr = cr * wcos - ci * wsin;
                ci = cr * wsin + ci * wcos;
                cr = ncr;
            }
            i += len;
        }
        len <<= 1;
    }
}
