//! CODEC: the voice squeezed through a machine that was built to send speech
//! with as little data as possible. Each machine is its own algorithm:
//!
//! SINE  sinewave speech: the voice is thrown away and replaced by three
//!       whistles that follow its first three formants. Still readable, in an
//!       eerie way. HARMONY pulls the whistles onto semitones of the KEY.
//! CVSD  continuously variable slope delta modulation: one bit per sample,
//!       the decoder only knows "up" or "down", the step grows on long runs.
//!       Military radios and old answering machines sound like this.
//! GSM   a mobile phone: 8 kHz, 20 ms frames, a short LPC filter plus a
//!       coarsely quantised residual (every third sample), lost packets get
//!       patched with the previous frame.

use crate::dsp::*;
use crate::modules::Ctx;
use crate::talkm::{lattice, levinson, q_asin, LowRate};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CodecM {
    Sine,
    Cvsd,
    Gsm,
}

impl CodecM {
    pub const ALL: [CodecM; 3] = [CodecM::Sine, CodecM::Cvsd, CodecM::Gsm];
    pub fn from(m: u8) -> CodecM {
        match m {
            0 => CodecM::Sine,
            1 => CodecM::Cvsd,
            _ => CodecM::Gsm,
        }
    }
    pub fn index(self) -> u8 {
        match self {
            CodecM::Sine => 0,
            CodecM::Cvsd => 1,
            CodecM::Gsm => 2,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            CodecM::Sine => "SINE",
            CodecM::Cvsd => "CVSD",
            CodecM::Gsm => "GSM",
        }
    }
    pub fn line(self) -> &'static str {
        match self {
            CodecM::Sine => "3 whistles",
            CodecM::Cvsd => "1 bit delta",
            CodecM::Gsm => "phone, 8 kHz",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            CodecM::Sine => "SINE: sinewave speech. three whistles follow your formants, nothing else is left. HARMONY tunes them to the KEY",
            CodecM::Cvsd => "CVSD: one bit per sample, up or down. the sound of military radios and old answering machines",
            CodecM::Gsm => "GSM: a mobile phone line. 8 kHz, a short filter, a coarse buzz, lost packets patched with the last one",
        }
    }
    pub fn params(self) -> [&'static str; 4] {
        match self {
            CodecM::Sine => ["FORMANT", "GLIDE", "FOLD", "HARMONY"],
            CodecM::Cvsd => ["RATE", "SLOPE", "BIT ERR", "FILTER"],
            CodecM::Gsm => ["QUALITY", "LOSS", "BAND", "WARBLE"],
        }
    }
    pub fn param_help(self, i: usize) -> &'static str {
        match (self, i) {
            (CodecM::Sine, 0) => "moves the three whistles up or down",
            (CodecM::Sine, 1) => "how fast the whistles follow: sliding .. jumping",
            (CodecM::Sine, 2) => "sine .. folded .. square: from whistle to buzz",
            (CodecM::Sine, 3) => "free .. pulled onto semitones of the KEY: speech that sings",
            (CodecM::Cvsd, 0) => "bits per second: 32k almost clean .. 4k gravel",
            (CodecM::Cvsd, 1) => "how quickly the step grows on loud parts: lazy and dull .. nervous and hissy",
            (CodecM::Cvsd, 2) => "bits that flip on the way: crackle",
            (CodecM::Cvsd, 3) => "the radio's output filter: dark .. open",
            (CodecM::Gsm, 0) => "bits for the buzz: clean phone .. robot",
            (CodecM::Gsm, 1) => "lost packets: the last frame repeats and fades",
            (CodecM::Gsm, 2) => "old phone (300 Hz - 3.4 kHz) .. wideband (7 kHz)",
            (CodecM::Gsm, 3) => "bad connection: frames come late or twice, the voice warbles",
            _ => "",
        }
    }
    pub fn defaults(self) -> [f32; 4] {
        match self {
            CodecM::Sine => [0.5, 0.6, 0.1, 0.0],
            CodecM::Cvsd => [0.45, 0.5, 0.05, 0.5],
            CodecM::Gsm => [0.5, 0.1, 0.0, 0.1],
        }
    }
    pub fn show(self, i: usize, v: f32) -> String {
        match (self, i) {
            (CodecM::Sine, 0) => format!("{:+.0}%", (v - 0.5) * 200.0),
            (CodecM::Sine, 1) => format!("{:.0}ms", sine_glide_ms(v)),
            (CodecM::Cvsd, 0) => format!("{:.0}k", cvsd_rate(v) / 1000.0),
            (CodecM::Cvsd, 3) => format!("{:.1}k", cvsd_filter(v) / 1000.0),
            (CodecM::Gsm, 0) => format!("{}b", gsm_bits(v)),
            (CodecM::Gsm, 2) => format!("{:.1}k", gsm_band(v) / 1000.0),
            _ => format!("{:.0}%", v * 100.0),
        }
    }
}

pub fn sine_glide_ms(v: f32) -> f32 {
    80.0 * (0.03f32).powf(v)
}
pub fn cvsd_rate(v: f32) -> f32 {
    4000.0 * (8.0f32).powf(v)
}
pub fn cvsd_filter(v: f32) -> f32 {
    1200.0 * (5.0f32).powf(v)
}
pub fn gsm_bits(v: f32) -> u32 {
    (4.0 - v * 3.0).round().clamp(1.0, 4.0) as u32
}
pub fn gsm_band(v: f32) -> f32 {
    3400.0 + v * 3600.0
}

// ------------------------------------------------------------------ SINE

const SB: usize = 1024;

pub struct SineSpeech {
    buf: Vec<f32>,
    fr: Vec<f32>,
    w: usize,
    cnt: usize,
    pre: f32,
    tf: [f32; 3],
    ta: [f32; 3],
    f: [f32; 3],
    a: [f32; 3],
    ph: [f32; 3],
    env: f32,
    pub formants: [f32; 3],
}

impl SineSpeech {
    pub fn new() -> Self {
        SineSpeech {
            buf: vec![0.0; SB],
            fr: vec![0.0; SB],
            w: 0,
            cnt: 0,
            pre: 0.0,
            tf: [500.0, 1500.0, 2500.0],
            ta: [0.0; 3],
            f: [500.0, 1500.0, 2500.0],
            a: [0.0; 3],
            ph: [0.0; 3],
            env: 0.0,
            formants: [500.0, 1500.0, 2500.0],
        }
    }

    pub fn run(&mut self, p: [f32; 4], x: [f32; 2], c: &Ctx) -> f32 {
        let v = (x[0] + x[1]) * 0.5;
        self.buf[self.w] = v - 0.93 * self.pre;
        self.pre = v;
        self.w = (self.w + 1) % SB;
        let a = v.abs();
        self.env += (a - self.env) * if a > self.env { coef_ms(c.sr, 3.0) } else { coef_ms(c.sr, 30.0) };
        self.cnt += 1;
        if self.cnt >= (c.sr * 0.005) as usize {
            self.cnt = 0;
            formants(&self.buf, self.w, &mut self.fr, c.sr, &mut self.tf, &mut self.ta);
        }
        let k = coef_ms(c.sr, sine_glide_ms(p[1]));
        let ff = (2.0f32).powf((p[0] - 0.5) * 2.0);
        let fold = 1.0 + p[2] * p[2] * 12.0;
        let fnorm = fold.tanh();
        let mut s = 0.0;
        for i in 0..3 {
            self.f[i] += (self.tf[i] - self.f[i]) * k;
            self.a[i] += (self.ta[i] - self.a[i]) * k;
            let mut f = self.f[i] * ff;
            if p[3] > 0.0 {
                // HARMONY: pull towards the nearest semitone above the root
                let m = 12.0 * (f / c.root.max(20.0)).log2();
                let snapped = c.root.max(20.0) * (2.0f32).powf(m.round() / 12.0);
                f = f * (1.0 - p[3]) + snapped * p[3];
            }
            self.formants[i] = f;
            self.ph[i] = (self.ph[i] + f / c.sr).fract();
            let y = (self.ph[i] * TAU).sin();
            s += (y * fold).tanh() / fnorm * self.a[i] * [1.0, 0.7, 0.5][i];
        }
        s * self.env * 1.1
    }
}

/// LPC formant finder shared with nothing else: three peaks, low to high.
fn formants(buf: &[f32], w: usize, fr: &mut [f32], sr: f32, tf: &mut [f32; 3], ta: &mut [f32; 3]) {
    const O: usize = 12;
    let n = buf.len();
    let len = ((sr * 0.025) as usize).min(n);
    let mut r = [0.0f32; O + 1];
    for i in 0..len {
        let win = 0.5 - 0.5 * (TAU * i as f32 / (len - 1) as f32).cos();
        fr[i] = buf[(w + n - len + i) % n] * win;
    }
    for (lag, rv) in r.iter_mut().enumerate() {
        let mut s = 0.0;
        for i in lag..len {
            s += fr[i] * fr[i - lag];
        }
        *rv = s;
    }
    if r[0] < 1e-7 {
        *ta = [0.0; 3];
        return;
    }
    r[0] *= 1.0001;
    let mut a = [0.0f32; O + 1];
    a[0] = 1.0;
    let mut e = r[0];
    for i in 1..=O {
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
            if found > 0 && fq[g] < tf[found - 1] * 1.3 {
                continue;
            }
            tf[found] = fq[g];
            ta[found] = env[g] / top;
            found += 1;
        }
    }
    for v in ta.iter_mut().skip(found) {
        *v *= 0.5;
    }
}

// ------------------------------------------------------------------ CVSD

pub struct Cvsd {
    lr: LowRate,
    est: f32,
    step: f32,
    hist: u8,
    held: f32,
    out_lp: [Biquad; 2],
    last_f: f32,
    rng: Rng,
    /// the last 64 bits, for the window
    pub bits: u64,
}

impl Cvsd {
    pub fn new() -> Self {
        Cvsd { lr: LowRate::new(), est: 0.0, step: 0.01, hist: 0, held: 0.0, out_lp: [Biquad::default(); 2], last_f: 0.0, rng: Rng(0xC5D0_0001), bits: 0 }
    }

    pub fn run(&mut self, p: [f32; 4], x: [f32; 2], c: &Ctx) -> f32 {
        let v = (x[0] + x[1]) * 0.5;
        let rate = cvsd_rate(p[0]).min(c.sr);
        let fc = cvsd_filter(p[3]).min(rate * 0.45);
        if (fc - self.last_f).abs() > 1.0 {
            for b in self.out_lp.iter_mut() {
                b.set_lp(c.sr, fc, 0.7);
            }
            self.last_f = fc;
        }
        let (due, y) = self.lr.tick(c.sr, rate, v);
        if due {
            // encoder and decoder track the same estimate; only the bit travels
            let mut bit = y > self.est;
            if self.rng.uni() < p[2] * p[2] * 0.08 {
                bit = !bit;
            }
            self.hist = ((self.hist << 1) | bit as u8) & 0b111;
            self.bits = (self.bits << 1) | bit as u64;
            // syllabic companding: three equal bits in a row = the step grows
            let grow = 1.15 + p[1] * 0.6;
            if self.hist == 0b111 || self.hist == 0 {
                self.step = (self.step * grow).min(0.3);
            } else {
                self.step = (self.step * (0.97 - p[1] * 0.05)).max(0.0008);
            }
            self.est += if bit { self.step } else { -self.step };
            self.est *= 0.995;
            self.held = self.est;
        }
        let a = self.out_lp[0].run(self.held);
        self.out_lp[1].run(a) * 1.2
    }
}

// ------------------------------------------------------------------ GSM

const GF: usize = 160;
const G_ORDER: usize = 8;

pub struct Gsm {
    lr: LowRate,
    inb: [f32; GF],
    outb: [f32; GF],
    prev_out: [f32; GF],
    ii: usize,
    oi: usize,
    pre: f32,
    de: f32,
    k: [f32; G_ORDER + 1],
    k_prev: [f32; G_ORDER + 1],
    ana: [f32; G_ORDER + 1],
    syn: [f32; G_ORDER + 1],
    held: f32,
    prev_held: f32,
    frac: f32,
    rate_acc: f32,
    out_lp: [Biquad; 2],
    in_hp: Biquad,
    last_band: f32,
    rng: Rng,
    frame_no: u64,
    lost: u32,
    /// frame state for the window: 0 ok, 1 lost, 2 repeated
    pub state: u8,
}

impl Gsm {
    pub fn new() -> Self {
        Gsm {
            lr: LowRate::new(),
            inb: [0.0; GF],
            outb: [0.0; GF],
            prev_out: [0.0; GF],
            ii: 0,
            oi: 0,
            pre: 0.0,
            de: 0.0,
            k: [0.0; G_ORDER + 1],
            k_prev: [0.0; G_ORDER + 1],
            ana: [0.0; G_ORDER + 1],
            syn: [0.0; G_ORDER + 1],
            held: 0.0,
            prev_held: 0.0,
            frac: 0.0,
            rate_acc: 0.0,
            out_lp: [Biquad::default(); 2],
            in_hp: Biquad::default(),
            last_band: 0.0,
            rng: Rng(0x65A1_0007),
            frame_no: 0,
            lost: 0,
            state: 0,
        }
    }

    fn frame(&mut self, p: [f32; 4]) {
        self.frame_no += 1;
        // packet loss: the decoder repeats the last frame, quieter each time
        let loss = p[1] * p[1] * 0.5;
        if self.rng.uni() < loss {
            self.lost += 1;
            let g = 0.7f32.powi(self.lost as i32);
            for i in 0..GF {
                self.outb[i] = self.prev_out[i] * g;
            }
            self.state = 1;
            return;
        }
        // WARBLE: a late frame plays twice
        if self.rng.uni() < p[3] * p[3] * 0.3 && self.lost == 0 {
            self.outb = self.prev_out;
            self.state = 2;
            self.lost = 0;
            return;
        }
        self.lost = 0;
        self.state = 0;
        // LPC of this frame (autocorrelation, windowed)
        let mut fr = [0.0f32; GF];
        for (i, v) in fr.iter_mut().enumerate() {
            let win = 0.54 - 0.46 * (TAU * i as f32 / (GF - 1) as f32).cos();
            *v = self.inb[i] * win;
        }
        let mut r = [0.0f32; G_ORDER + 1];
        for (lag, rv) in r.iter_mut().enumerate() {
            let mut s = 0.0;
            for i in lag..GF {
                s += fr[i] * fr[i - lag];
            }
            *rv = s;
        }
        let mut kk = [0.0f32; G_ORDER + 1];
        if r[0] > 1e-9 {
            r[0] *= 1.0001;
            levinson(&r, G_ORDER, &mut kk);
        }
        // the reflection coefficients go over the line with 6 bits each
        for i in 1..=G_ORDER {
            kk[i] = q_asin(kk[i], 64.0);
        }
        self.k_prev = self.k;
        self.k = kk;
        // residual: the voice through the inverse filter
        let mut res = [0.0f32; GF];
        for (i, rv) in res.iter_mut().enumerate() {
            let mut f = self.inb[i];
            let mut bc = f;
            for j in 1..=G_ORDER {
                let b_old = self.ana[j - 1];
                let fnew = f + self.k[j] * b_old;
                let bnew = self.k[j] * f + b_old;
                self.ana[j - 1] = bc;
                f = fnew;
                bc = bnew;
            }
            *rv = f;
        }
        // RPE: keep every third sample on the best of three grids, a few bits each
        let bits = gsm_bits(p[0]);
        let mut best = (0usize, -1.0f32);
        for g in 0..3 {
            let e: f32 = (g..GF).step_by(3).map(|i| res[i] * res[i]).sum();
            if e > best.1 {
                best = (g, e);
            }
        }
        let peak = (best.0..GF).step_by(3).fold(1e-9f32, |m, i| m.max(res[i].abs()));
        let lv = ((1u32 << bits) - 1) as f32 / 2.0;
        let mut exc = [0.0f32; GF];
        for i in (best.0..GF).step_by(3) {
            let q = ((res[i] / peak) * lv).round() / lv;
            exc[i] = q * peak * 3.0;
        }
        // decoder: the excitation through the synthesis filter; the filter
        // slides from the last frame's shape over 5 ms, so frames don't click
        let mut ki = [0.0f32; G_ORDER + 1];
        for i in 0..GF {
            let a = (i as f32 / 40.0).min(1.0);
            for j in 1..=G_ORDER {
                ki[j] = self.k_prev[j] + (self.k[j] - self.k_prev[j]) * a;
            }
            self.outb[i] = lattice(&ki, &mut self.syn, G_ORDER, exc[i]);
        }
        self.prev_out = self.outb;
    }

    pub fn run(&mut self, p: [f32; 4], x: [f32; 2], c: &Ctx) -> f32 {
        let v = (x[0] + x[1]) * 0.5;
        let band = gsm_band(p[2]);
        if (band - self.last_band).abs() > 1.0 {
            for b in self.out_lp.iter_mut() {
                b.set_lp(c.sr, band, 0.7);
            }
            self.in_hp.set_hp(c.sr, 300.0 * (1.0 - p[2] * 0.7), 0.7);
            self.last_band = band;
        }
        let rate = if p[2] > 0.5 { 16000.0 } else { 8000.0 };
        let hp = self.in_hp.run(v);
        let (due, y) = self.lr.tick(c.sr, rate, hp);
        if due {
            // pre-emphasis in, de-emphasis out, like the real thing
            let e = y - 0.86 * self.pre;
            self.pre = y;
            self.inb[self.ii] = e;
            self.ii += 1;
            let o = self.outb[self.oi];
            self.oi = (self.oi + 1) % GF;
            self.de = o + 0.86 * self.de;
            self.prev_held = self.held;
            self.held = self.de;
            self.rate_acc = 0.0;
            if self.ii >= GF {
                self.ii = 0;
                self.oi = 0;
                self.frame(p);
            }
        }
        // linear interpolation back to the host rate
        self.rate_acc += rate / c.sr;
        self.frac = self.rate_acc.min(1.0);
        let up = self.prev_held + (self.held - self.prev_held) * self.frac;
        let a = self.out_lp[0].run(up);
        self.out_lp[1].run(a) * 0.7
    }
}
