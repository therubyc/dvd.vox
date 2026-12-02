//! Small DSP building blocks: biquads, the Hilbert pair, fractional delay,
//! a YIN pitch tracker, band-limited oscillators, a tiny RNG.

use std::f32::consts::PI;

pub const TAU: f32 = 2.0 * PI;

#[inline]
pub fn mtof(n: f32) -> f32 {
    440.0 * (2.0f32).powf((n - 69.0) / 12.0)
}

#[inline]
pub fn ftom(f: f32) -> f32 {
    69.0 + 12.0 * (f.max(1.0) / 440.0).log2()
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// xorshift, deterministic per seed.
#[derive(Clone, Copy)]
pub struct Rng(pub u32);

impl Rng {
    #[inline]
    pub fn next(&mut self) -> u32 {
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
        (self.next() >> 8) as f32 / (1u32 << 24) as f32
    }
    /// -1..1
    #[inline]
    pub fn bi(&mut self) -> f32 {
        self.uni() * 2.0 - 1.0
    }
}

/// Stateless hash for "random but repeatable on the timeline" values.
#[inline]
pub fn hash(a: u64) -> u32 {
    let mut x = a ^ 0x9E37_79B9_7F4A_7C15;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (x ^ (x >> 31)) as u32
}

#[inline]
pub fn hash01(a: u64) -> f32 {
    (hash(a) >> 8) as f32 / (1u32 << 24) as f32
}

#[derive(Clone, Copy, Default)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    /// Constant 0 dB peak gain band pass.
    pub fn set_bp(&mut self, sr: f32, f: f32, q: f32) {
        let f = f.clamp(10.0, sr * 0.45);
        let w = TAU * f / sr;
        let alpha = w.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha;
        self.b0 = alpha / a0;
        self.b1 = 0.0;
        self.b2 = -alpha / a0;
        self.a1 = -2.0 * w.cos() / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    pub fn set_lp(&mut self, sr: f32, f: f32, q: f32) {
        let f = f.clamp(10.0, sr * 0.45);
        let w = TAU * f / sr;
        let alpha = w.sin() / (2.0 * q.max(0.1));
        let c = w.cos();
        let a0 = 1.0 + alpha;
        self.b0 = (1.0 - c) * 0.5 / a0;
        self.b1 = (1.0 - c) / a0;
        self.b2 = self.b0;
        self.a1 = -2.0 * c / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    pub fn set_hp(&mut self, sr: f32, f: f32, q: f32) {
        let f = f.clamp(10.0, sr * 0.45);
        let w = TAU * f / sr;
        let alpha = w.sin() / (2.0 * q.max(0.1));
        let c = w.cos();
        let a0 = 1.0 + alpha;
        self.b0 = (1.0 + c) * 0.5 / a0;
        self.b1 = -(1.0 + c) / a0;
        self.b2 = self.b0;
        self.a1 = -2.0 * c / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    #[inline]
    pub fn run(&mut self, x: f32) -> f32 {
        // transposed direct form II
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// One pole low pass, coefficient from a time constant.
#[derive(Clone, Copy, Default)]
pub struct OnePole {
    pub y: f32,
}

impl OnePole {
    #[inline]
    pub fn run(&mut self, x: f32, a: f32) -> f32 {
        self.y += (x - self.y) * a;
        self.y
    }
}

#[inline]
pub fn coef_ms(sr: f32, ms: f32) -> f32 {
    1.0 - (-1.0 / (sr * ms.max(0.01) * 0.001)).exp()
}

#[inline]
pub fn coef_hz(sr: f32, hz: f32) -> f32 {
    1.0 - (-TAU * hz / sr).exp()
}

/// Two allpass chains with ~90 degrees between them over 20 Hz .. 20 kHz
/// (Olli Niemitalo's coefficients). Gives the analytic signal re + j*im.
#[derive(Clone, Copy, Default)]
pub struct Hilbert {
    a: [[f32; 4]; 4],
    b: [[f32; 4]; 4],
    delay: f32,
}

const HA: [f32; 4] = [0.692_387_8, 0.936_065_43, 0.988_229_5, 0.998_748_85];
const HB: [f32; 4] = [0.402_192_12, 0.856_171_1, 0.972_290_95, 0.995_288_5];

impl Hilbert {
    #[inline]
    fn chain(st: &mut [[f32; 4]; 4], c: &[f32; 4], x: f32) -> f32 {
        // each stage: y[n] = c^2 (x[n] + y[n-2]) - x[n-2]
        let mut v = x;
        for (s, k) in st.iter_mut().zip(c.iter()) {
            let k2 = k * k;
            let y = k2 * (v + s[3]) - s[1];
            s[1] = s[0];
            s[0] = v;
            s[3] = s[2];
            s[2] = y;
            v = y;
        }
        v
    }

    /// Returns (re, im).
    #[inline]
    pub fn run(&mut self, x: f32) -> (f32, f32) {
        let re = Self::chain(&mut self.a, &HA, x);
        let im = Self::chain(&mut self.b, &HB, x);
        let re_d = self.delay;
        self.delay = re;
        (re_d, im)
    }
}

/// Circular delay line with fractional read.
#[derive(Clone, Default)]
pub struct Delay {
    pub buf: Vec<f32>,
    pub w: usize,
}

impl Delay {
    pub fn new(len: usize) -> Self {
        Delay { buf: vec![0.0; len.next_power_of_two()], w: 0 }
    }
    #[inline]
    pub fn push(&mut self, x: f32) {
        let m = self.buf.len() - 1;
        self.w = (self.w + 1) & m;
        self.buf[self.w] = x;
    }
    /// `d` samples ago (0 = the sample just pushed).
    #[inline]
    pub fn read(&self, d: f32) -> f32 {
        let m = self.buf.len() - 1;
        let d = d.clamp(0.0, (m - 2) as f32);
        let i = d.floor();
        let fr = d - i;
        let i = i as usize;
        let a = self.buf[(self.w + self.buf.len() - i) & m];
        let b = self.buf[(self.w + self.buf.len() - i - 1) & m];
        a + (b - a) * fr
    }
    pub fn clear(&mut self) {
        self.buf.iter_mut().for_each(|x| *x = 0.0);
    }
}

#[inline]
fn poly_blep(t: f32, dt: f32) -> f32 {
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

#[inline]
pub fn saw(ph: f32, dt: f32) -> f32 {
    2.0 * ph - 1.0 - poly_blep(ph, dt)
}

#[inline]
pub fn pulse(ph: f32, dt: f32, width: f32) -> f32 {
    let mut v = if ph < width { 1.0 } else { -1.0 };
    v += poly_blep(ph, dt);
    let mut p2 = ph - width;
    if p2 < 0.0 {
        p2 += 1.0;
    }
    v -= poly_blep(p2, dt);
    // keep the DC of narrow pulses away
    v - (2.0 * width - 1.0)
}

/// YIN pitch tracker on a 4x decimated copy of the input.
pub struct Pitch {
    sr_d: f32,
    buf: Vec<f32>,
    w: usize,
    acc: f32,
    acc_n: usize,
    hop: usize,
    diff: Vec<f32>,
    lin: Vec<f32>,
    pub freq: f32,
    pub conf: f32,
    pub level: f32,
}

const DEC: usize = 4;
const PBUF: usize = 1024;

impl Pitch {
    pub fn new(sr: f32) -> Self {
        let sr_d = sr / DEC as f32;
        Pitch {
            sr_d,
            buf: vec![0.0; PBUF],
            w: 0,
            acc: 0.0,
            acc_n: 0,
            hop: 0,
            diff: vec![0.0; PBUF],
            lin: vec![0.0; PBUF],
            freq: 0.0,
            conf: 0.0,
            level: 0.0,
        }
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        self.acc += x;
        self.acc_n += 1;
        if self.acc_n < DEC {
            return;
        }
        let v = self.acc / DEC as f32;
        self.acc = 0.0;
        self.acc_n = 0;
        self.buf[self.w % PBUF] = v;
        self.w += 1;
        self.hop += 1;
        if self.hop >= 48 {
            self.hop = 0;
            self.analyse();
        }
    }

    fn analyse(&mut self) {
        let tmin = (self.sr_d / 1100.0) as usize;
        let tmax = ((self.sr_d / 55.0) as usize).min(PBUF / 2 - 2);
        let win = ((self.sr_d * 0.025) as usize).min(PBUF - tmax - 2);
        let start = self.w + PBUF - win - tmax - 1;
        for i in 0..win + tmax + 1 {
            self.lin[i] = self.buf[(start + i) % PBUF];
        }
        let mut e = 0.0;
        for i in tmax..tmax + win {
            e += self.lin[i] * self.lin[i];
        }
        self.level = (e / win as f32).sqrt();
        if self.level < 0.003 {
            self.conf *= 0.5;
            return;
        }
        // difference function, cumulative mean normalised
        let mut run = 0.0;
        self.diff[0] = 1.0;
        let mut best = 0usize;
        for tau in 1..=tmax {
            let mut d = 0.0;
            for i in tmax..tmax + win {
                let a = self.lin[i] - self.lin[i - tau];
                d += a * a;
            }
            run += d;
            self.diff[tau] = if run > 0.0 { d * tau as f32 / run } else { 1.0 };
        }
        for tau in tmin.max(2)..tmax {
            if self.diff[tau] < 0.15 {
                let mut t = tau;
                while t + 1 < tmax && self.diff[t + 1] < self.diff[t] {
                    t += 1;
                }
                best = t;
                break;
            }
        }
        if best == 0 {
            self.conf *= 0.6;
            return;
        }
        let (a, b, c) = (self.diff[best - 1], self.diff[best], self.diff[best + 1]);
        let den = a - 2.0 * b + c;
        let off = if den.abs() > 1e-9 { 0.5 * (a - c) / den } else { 0.0 };
        let f = self.sr_d / (best as f32 + off.clamp(-0.5, 0.5));
        self.freq = f;
        self.conf = (1.0 - b).clamp(0.0, 1.0);
    }

    pub fn voiced(&self) -> bool {
        self.conf > 0.75 && self.freq > 50.0
    }
}
