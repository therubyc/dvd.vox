//! The VOCODER machines. Like TALK, each one is its own algorithm:
//!
//! BANK     the classic: a bank of band filters listens to the voice, a second
//!          bank plays the carrier at those levels (in modules.rs).
//! FFT      a spectral vocoder: 512 point frames, the voice's spectral
//!          envelope (cepstrum, smooth) is laid onto the whitened carrier.
//!          The most readable one; RESOLUTION goes from robot to ghost voice.
//! FORMANT  only three resonators that follow the voice's first three formants
//!          (found by LPC), played by the carrier: a singing speech synthesiser
//!          in the spirit of the early formant machines.

use crate::dsp::*;
use crate::modules::{Ctx, NB};
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VocM {
    Bank,
    Fft,
    Formant,
}

impl VocM {
    pub const ALL: [VocM; 3] = [VocM::Bank, VocM::Fft, VocM::Formant];
    pub fn from(m: u8) -> VocM {
        match m {
            1 => VocM::Fft,
            2 => VocM::Formant,
            _ => VocM::Bank,
        }
    }
    pub fn index(self) -> u8 {
        match self {
            VocM::Bank => 0,
            VocM::Fft => 1,
            VocM::Formant => 2,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            VocM::Bank => "BANK",
            VocM::Fft => "FFT",
            VocM::Formant => "FORMANT",
        }
    }
    pub fn line(self) -> &'static str {
        match self {
            VocM::Bank => "filter bank, analogue",
            VocM::Fft => "spectral, 256 bins",
            VocM::Formant => "3 resonators",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            VocM::Bank => "BANK: the classic vocoder. one filter bank listens, a second one plays the carrier at those levels. BANDS and WIDTH in CARRIER",
            VocM::Fft => "FFT: a spectral vocoder. the outline of your voice laid onto the carrier, very readable. RESOLUTION: robot .. ghost",
            VocM::Formant => "FORMANT: three resonators follow the first three formants of your voice. a singing speech synthesiser",
        }
    }
    pub fn params(self) -> [&'static str; 4] {
        match self {
            VocM::Bank => ["FORMANT", "BAND ERR", "CLARITY", "BRIGHT"],
            VocM::Fft => ["FORMANT", "SMEAR", "CLARITY", "RESOLUTION"],
            VocM::Formant => ["FORMANT", "RESO", "CLARITY", "GLIDE"],
        }
    }
    pub fn param_help(self, i: usize) -> &'static str {
        match (self, i) {
            (_, 0) => "moves the voice outline up or down against the carrier: smaller or bigger head",
            (VocM::Bank, 1) => "per 1/16 bands misread: freeze, drop out or read another band's address",
            (_, 2) => "how readable: s, t, sh become noise and your own hiss comes through. turn up when words get lost",
            (VocM::Bank, 3) => "tilt: dark .. bright. brighter is easier to understand",
            (VocM::Fft, 1) => "how long the outline hangs on: crisp .. smeared .. frozen pads",
            (VocM::Fft, 3) => "how detailed the outline is: coarse robot .. fine, almost your own voice",
            (VocM::Formant, 1) => "how sharp the three resonators ring: soft vowels .. whistling",
            (VocM::Formant, 3) => "how fast the resonators follow: slow sliding vowels .. snappy",
            _ => "",
        }
    }
    pub fn defaults(self) -> [f32; 4] {
        match self {
            VocM::Bank => [0.5, 0.0, 0.5, 0.65],
            VocM::Fft => [0.5, 0.15, 0.5, 0.5],
            VocM::Formant => [0.5, 0.4, 0.5, 0.6],
        }
    }
    pub fn show(self, i: usize, v: f32) -> String {
        match (self, i) {
            (_, 0) => format!("{:+.0}%", (v - 0.5) * 200.0),
            (VocM::Bank, 3) => format!("{:+.0}dB", (v - 0.5) * 36.0),
            (VocM::Fft, 3) => format!("{}", fft_lifter(v)),
            (VocM::Formant, 1) => format!("Q{:.0}", fmt_q(v)),
            (VocM::Formant, 3) => format!("{:.0}ms", fmt_glide_ms(v)),
            _ => format!("{:.0}%", v * 100.0),
        }
    }
}

pub fn fft_lifter(v: f32) -> usize {
    (5.0 + v * v * 55.0) as usize
}
pub fn fmt_q(v: f32) -> f32 {
    3.0 + v * v * 30.0
}
pub fn fmt_glide_ms(v: f32) -> f32 {
    120.0 * (0.02f32).powf(v)
}

// ------------------------------------------------------------------ FFT

const N: usize = 512;
const HOP: usize = 128;

pub struct FftVoc {
    inx: Vec<f32>,
    inc: Vec<f32>,
    ola: Vec<f32>,
    w: usize,
    op: usize,
    cnt: usize,
    win: Vec<f32>,
    fwd: Arc<dyn Fft<f32>>,
    inv: Arc<dyn Fft<f32>>,
    scratch: Vec<Complex<f32>>,
    bx: Vec<Complex<f32>>,
    bc: Vec<Complex<f32>>,
    tmp: Vec<Complex<f32>>,
    envx: Vec<f32>,
    envc: Vec<f32>,
    held: Vec<f32>,
    ex_held: f32,
    sib: Biquad,
    rng: Rng,
    last_sr: f32,
    /// the voice outline on 32 points, for the window
    pub view: [f32; NB],
}

impl FftVoc {
    pub fn new() -> Self {
        let mut pl = FftPlanner::new();
        let fwd = pl.plan_fft_forward(N);
        let inv = pl.plan_fft_inverse(N);
        let sl = fwd.get_inplace_scratch_len().max(inv.get_inplace_scratch_len());
        FftVoc {
            inx: vec![0.0; N],
            inc: vec![0.0; N],
            ola: vec![0.0; N],
            w: 0,
            op: 0,
            cnt: 0,
            win: (0..N).map(|i| 0.5 - 0.5 * (TAU * i as f32 / N as f32).cos()).collect(),
            fwd,
            inv,
            scratch: vec![Complex::new(0.0, 0.0); sl],
            bx: vec![Complex::new(0.0, 0.0); N],
            bc: vec![Complex::new(0.0, 0.0); N],
            tmp: vec![Complex::new(0.0, 0.0); N],
            envx: vec![0.0; N / 2 + 1],
            envc: vec![0.0; N / 2 + 1],
            held: vec![0.0; N / 2 + 1],
            ex_held: 0.0,
            sib: Biquad::default(),
            rng: Rng(0x5EED_F00D),
            last_sr: 0.0,
            view: [0.0; NB],
        }
    }

    /// Smooth spectral envelope by cepstral liftering: keeps `l` coefficients.
    fn envelope(&mut self, which: u8, l: usize) {
        let src = if which == 0 { &self.bx } else { &self.bc };
        for k in 0..N {
            let m = src[k].norm();
            self.tmp[k] = Complex::new((m + 1e-6).ln(), 0.0);
        }
        self.inv.process_with_scratch(&mut self.tmp, &mut self.scratch);
        for q in 0..N {
            let keep = q < l || q > N - l;
            self.tmp[q] = if keep { self.tmp[q] / N as f32 } else { Complex::new(0.0, 0.0) };
        }
        self.fwd.process_with_scratch(&mut self.tmp, &mut self.scratch);
        let dst = if which == 0 { &mut self.envx } else { &mut self.envc };
        for k in 0..=N / 2 {
            dst[k] = self.tmp[k].re.exp();
        }
    }

    pub fn run(&mut self, p: [f32; 4], x: [f32; 2], carrier: f32, c: &Ctx) -> f32 {
        if c.sr != self.last_sr {
            self.sib.set_hp(c.sr, 4000.0, 0.7);
            self.last_sr = c.sr;
        }
        let v = (x[0] + x[1]) * 0.5;
        self.inx[self.w] = v;
        self.inc[self.w] = carrier;
        self.w = (self.w + 1) % N;
        let y = self.ola[self.op];
        self.ola[self.op] = 0.0;
        self.op = (self.op + 1) % N;
        self.cnt += 1;
        if self.cnt >= HOP {
            self.cnt = 0;
            self.frame(p, c);
        }
        let clar = p[2];
        y + self.sib.run(v) * clar * clar * 1.2
    }

    fn frame(&mut self, p: [f32; 4], c: &Ctx) {
        for i in 0..N {
            let j = (self.w + i) % N;
            self.bx[i] = Complex::new(self.inx[j] * self.win[i], 0.0);
            self.bc[i] = Complex::new(self.inc[j] * self.win[i], 0.0);
        }
        self.fwd.process_with_scratch(&mut self.bx, &mut self.scratch);
        self.fwd.process_with_scratch(&mut self.bc, &mut self.scratch);
        let l = fft_lifter(p[3]);
        self.envelope(0, l);
        self.envelope(1, 16);
        // SMEAR: the outline hangs on; near the top it becomes a frozen pad
        let smear = p[1] * p[1] * 0.985;
        let ff = (2.0f32).powf((p[0] - 0.5) * 2.0);
        let half = N / 2;
        let mut peak = 1e-9f32;
        for k in 0..=half {
            // formant shift: read the outline at k / ff
            let src = k as f32 / ff;
            let i0 = src.floor() as usize;
            let e = if i0 + 1 <= half {
                let fr = src - i0 as f32;
                self.envx[i0] * (1.0 - fr) + self.envx[i0 + 1] * fr
            } else {
                0.0
            };
            if smear < 0.01 {
                self.held[k] = e;
            } else {
                self.held[k] = self.held[k] * smear + e * (1.0 - smear);
            }
            peak = peak.max(self.held[k]);
        }
        // unvoiced: the carrier turns to noise (CLARITY)
        let u = (0.3 + 0.65 * p[2]) * (1.0 - c.voiced);
        let quiet = self.envc.iter().take(half).fold(0.0f32, |m, v| m.max(*v)) < 1e-4;
        let mut ex = 0.0f32;
        for k in 1..half {
            ex += self.bx[k].norm_sqr();
        }
        let mut ey = 0.0f32;
        for k in 0..=half {
            let cw = if quiet { Complex::new(0.0, 0.0) } else { self.bc[k] / self.envc[k].max(1e-5) };
            let ph = self.rng.uni() * TAU;
            let nz = Complex::new(ph.cos(), ph.sin());
            let z = (cw * (1.0 - u) + nz * u) * self.held[k];
            self.tmp[k] = z;
            if k > 0 && k < half {
                ey += z.norm_sqr();
            }
        }
        // same loudness as the voice in this frame (the smooth outline alone
        // comes out quieter the coarser it is)
        // with SMEAR the loudness hangs on as long as the outline does
        self.ex_held = if smear < 0.01 { ex } else { self.ex_held * smear + ex * (1.0 - smear) };
        let gain = if ey > 1e-12 { (self.ex_held / ey).sqrt().min(6.0) } else { 0.0 };
        for k in 0..=half {
            let z = self.tmp[k] * gain;
            self.tmp[k] = z;
            if k > 0 && k < half {
                self.tmp[N - k] = z.conj();
            }
        }
        self.inv.process_with_scratch(&mut self.tmp, &mut self.scratch);
        // hann in, hann out at 75 % overlap adds up to 1.5
        let g = 1.0 / (N as f32 * 1.5);
        for i in 0..N {
            let j = (self.op + i) % N;
            self.ola[j] += self.tmp[i].re * self.win[i] * g;
        }
        // the outline on 32 log points, 80 Hz .. 10 kHz
        for (b, vv) in self.view.iter_mut().enumerate() {
            let f = 80.0 * (125.0f32).powf(b as f32 / (NB - 1) as f32);
            let k = ((f / c.sr * N as f32) as usize).min(half);
            *vv = (self.held[k] / peak).sqrt();
        }
    }
}

// ------------------------------------------------------------------ FORMANT

const FB: usize = 1024;
const F_ORDER: usize = 12;

pub struct FormantVoc {
    buf: Vec<f32>,
    w: usize,
    cnt: usize,
    pre: f32,
    fr: Vec<f32>,
    /// target and current formants (Hz) and their levels
    tf: [f32; 3],
    ta: [f32; 3],
    f: [f32; 3],
    a: [f32; 3],
    res: [[Biquad; 2]; 3],
    sib: Biquad,
    env: f32,
    upd: usize,
    last_sr: f32,
    pub view: [f32; NB],
    pub formants: [f32; 3],
}

impl FormantVoc {
    pub fn new() -> Self {
        FormantVoc {
            buf: vec![0.0; FB],
            w: 0,
            cnt: 0,
            pre: 0.0,
            fr: vec![0.0; FB],
            tf: [600.0, 1500.0, 2600.0],
            ta: [0.0; 3],
            f: [600.0, 1500.0, 2600.0],
            a: [0.0; 3],
            res: [[Biquad::default(); 2]; 3],
            sib: Biquad::default(),
            env: 0.0,
            upd: 0,
            last_sr: 0.0,
            view: [0.0; NB],
            formants: [600.0, 1500.0, 2600.0],
        }
    }

    fn analyse(&mut self, sr: f32) {
        // 25 ms window, order 12 LPC on the pre-emphasised voice
        let len = ((sr * 0.025) as usize).min(FB);
        let mut r = [0.0f32; F_ORDER + 1];
        for i in 0..len {
            let win = 0.5 - 0.5 * (TAU * i as f32 / (len - 1) as f32).cos();
            self.fr[i] = self.buf[(self.w + FB - len + i) % FB] * win;
        }
        for (lag, rv) in r.iter_mut().enumerate() {
            let mut s = 0.0;
            for i in lag..len {
                s += self.fr[i] * self.fr[i - lag];
            }
            *rv = s;
        }
        if r[0] < 1e-7 {
            self.ta = [0.0; 3];
            return;
        }
        r[0] *= 1.0001;
        // Levinson for the predictor polynomial
        let mut a = [0.0f32; F_ORDER + 1];
        a[0] = 1.0;
        let mut e = r[0];
        for i in 1..=F_ORDER {
            let mut acc = r[i];
            for j in 1..i {
                acc += a[j] * r[i - j];
            }
            let k = (-acc / e.max(1e-12)).clamp(-0.999, 0.999);
            let prev = a;
            for j in 1..i {
                a[j] = prev[j] + k * prev[i - j];
            }
            a[i] = k;
            e *= 1.0 - k * k;
        }
        // envelope on a log grid, peaks from low to high
        const G: usize = 120;
        let mut env = [0.0f32; G];
        let mut fq = [0.0f32; G];
        for (g, ev) in env.iter_mut().enumerate() {
            let f = 180.0 * (25.0f32).powf(g as f32 / (G - 1) as f32);
            fq[g] = f;
            let wv = TAU * f / sr;
            let (mut re, mut im) = (0.0f32, 0.0f32);
            for (j, aj) in a.iter().enumerate() {
                re += aj * (wv * j as f32).cos();
                im -= aj * (wv * j as f32).sin();
            }
            *ev = 1.0 / (re * re + im * im).sqrt().max(1e-6);
        }
        let top = env.iter().fold(0.0f32, |m, v| m.max(*v));
        let mut found = 0;
        for g in 1..G - 1 {
            if found == 3 {
                break;
            }
            if env[g] > env[g - 1] && env[g] >= env[g + 1] && env[g] > top * 0.03 {
                // keep them apart: F2 at least 1.3x F1 and so on
                if found > 0 && fq[g] < self.tf[found - 1] * 1.3 {
                    continue;
                }
                self.tf[found] = fq[g];
                self.ta[found] = env[g] / top;
                found += 1;
            }
        }
        for i in found..3 {
            self.ta[i] *= 0.5;
        }
    }

    pub fn run(&mut self, p: [f32; 4], x: [f32; 2], carrier: f32, c: &Ctx) -> f32 {
        if c.sr != self.last_sr {
            self.sib.set_hp(c.sr, 3500.0, 0.7);
            self.last_sr = c.sr;
        }
        let v = (x[0] + x[1]) * 0.5;
        self.buf[self.w] = v - 0.93 * self.pre;
        self.pre = v;
        self.w = (self.w + 1) % FB;
        let a = v.abs();
        self.env += (a - self.env) * if a > self.env { coef_ms(c.sr, 2.0) } else { coef_ms(c.sr, 25.0) };
        self.cnt += 1;
        let hop = (c.sr * 0.005) as usize;
        if self.cnt >= hop {
            self.cnt = 0;
            self.analyse(c.sr);
        }
        // the resonators slide to the formants (GLIDE)
        let k = coef_ms(c.sr, fmt_glide_ms(p[3]));
        for i in 0..3 {
            self.f[i] += (self.tf[i] - self.f[i]) * k;
            self.a[i] += (self.ta[i] - self.a[i]) * k;
        }
        let ff = (2.0f32).powf((p[0] - 0.5) * 2.0);
        let q = fmt_q(p[1]);
        self.upd += 1;
        if self.upd >= 32 {
            self.upd = 0;
            for i in 0..3 {
                let f = self.f[i] * ff;
                self.res[i][0].set_bp(c.sr, f, q);
                self.res[i][1].set_bp(c.sr, f, q * 0.7);
                self.formants[i] = f;
            }
            // the three resonances on 32 log points for the window
            for (b, vv) in self.view.iter_mut().enumerate() {
                let fb = 80.0 * (125.0f32).powf(b as f32 / (NB - 1) as f32);
                let mut s = 0.0f32;
                for i in 0..3 {
                    let fi = self.f[i] * ff;
                    let d = fb / fi - fi / fb;
                    s = s.max(self.a[i] / (1.0 + q * q * d * d).sqrt());
                }
                *vv = s.sqrt();
            }
        }
        let u = (0.3 + 0.65 * p[2]) * (1.0 - c.voiced);
        let exc = lerp(carrier, c.noise * 1.4, u);
        let mut s = 0.0;
        let tot = (self.a[0] + self.a[1] + self.a[2]).max(0.05);
        for i in 0..3 {
            let y0 = self.res[i][0].run(exc);
            let y = self.res[i][1].run(y0);
            s += y * self.a[i] / tot;
        }
        // q makes the peaks narrower and quieter: make up for it
        let makeup = 4.5 * (q / 3.0).sqrt();
        s * self.env * makeup + self.sib.run(v) * p[2] * p[2] * 1.5
    }
}
