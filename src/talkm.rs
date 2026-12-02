//! The TALK machines. Each one is a different way of turning a voice into
//! a speaking machine, not a preset of the same one:
//!
//! SPELL   a toy speech chip: 10 poles at a low internal rate, coefficients
//!         from coarse tables, energy in 16 steps, parameters stepping 8 times
//!         per frame, a chirp instead of a pulse, an 8 bit DAC, no output filter.
//! RADIO   a 2400 bit/s military radio codec: 22.5 ms frames, 10 poles coded
//!         into 54 bits, its own pitch (or the carrier), a hard voiced/unvoiced
//!         decision and bit errors on the channel.
//! TALKBOX a tube in the mouth: no coding at all, the mouth shape is followed
//!         smoothly and filters the carrier after it went through a driver and
//!         a plastic tube. Some of the voice leaks into the microphone.
//! CLEAN   (in modules.rs) a high order LPC talker with adjustable crunch.

use crate::dsp::*;
use crate::modules::Ctx;

pub const ORDER: usize = 10;
pub const TB_ORDER: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TalkM {
    Spell,
    Radio,
    Talkbox,
    Clean,
}

impl TalkM {
    pub fn from(m: u8) -> TalkM {
        match m {
            0 => TalkM::Spell,
            1 => TalkM::Radio,
            2 => TalkM::Talkbox,
            _ => TalkM::Clean,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            TalkM::Spell => "SPELL",
            TalkM::Radio => "RADIO",
            TalkM::Talkbox => "TALKBOX",
            TalkM::Clean => "CLEAN",
        }
    }
    pub fn line(self) -> &'static str {
        match self {
            TalkM::Spell => "toy chip, 8 kHz",
            TalkM::Radio => "2400 bit/s",
            TalkM::Talkbox => "tube in mouth",
            TalkM::Clean => "24 poles",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            TalkM::Spell => "SPELL: a toy speech chip from the late 70s. coarse tables, 16 loudness steps, a chirp for each pitch period, 8 bit out",
            TalkM::Radio => "RADIO: a 2400 bit/s radio codec. it guesses your pitch and voicing itself and gets it wrong, bits flip on the way",
            TalkM::Talkbox => "TALKBOX: the carrier goes through a tube into your mouth. no coding, just a rubbery mouth filter and some leak",
            TalkM::Clean => "CLEAN: a high resolution LPC talker. ORDER and BITS go from glossy to broken",
        }
    }
    pub fn params(self) -> [&'static str; 4] {
        match self {
            TalkM::Spell => ["SPEED", "CRUNCH", "CHIRP", "RATE"],
            TalkM::Radio => ["PITCH", "BIT ERR", "V/UV", "BAND"],
            TalkM::Talkbox => ["TUBE", "MOUTH", "LEAK", "DRIVE"],
            TalkM::Clean => ["ORDER", "BITS", "AIR", "FRAME"],
        }
    }
    pub fn param_help(self, i: usize) -> &'static str {
        match (self, i) {
            (TalkM::Spell, 0) => "frame length 12..100 ms: how often the chip gets new mouth data. long = slow toy",
            (TalkM::Spell, 1) => "fewer table steps and fewer DAC bits: from the chip as it was to completely broken",
            (TalkM::Spell, 2) => "excitation: the carrier itself .. the chip's own chirp fired on every carrier period",
            (TalkM::Spell, 3) => "internal sample rate 4..12 kHz. there is no filter after it, so low = aliasing whistles",
            (TalkM::Radio, 0) => "who sings: its own guess of your pitch .. the carrier (MIDI / TRACK)",
            (TalkM::Radio, 1) => "bit errors on the channel, 0..8 %: wrong vowels, jumps in pitch and loudness",
            (TalkM::Radio, 2) => "voiced/unvoiced threshold. low = everything buzzes, high = everything hisses",
            (TalkM::Radio, 3) => "the radio path: wide .. narrow phone band with hiss and clipping",
            (TalkM::Talkbox, 0) => "tube length 0.4..2.5 m: short = bright and nasal, long = dark and hollow",
            (TalkM::Talkbox, 1) => "how fast the mouth follows you: tight .. rubbery and slow",
            (TalkM::Talkbox, 2) => "how much of your real voice reaches the mic next to the tube",
            (TalkM::Talkbox, 3) => "the driver in the box: clean .. overdriven like a guitar amp",
            (TalkM::Clean, 0) => "LPC order: 4 = mushy, 24 = clear",
            (TalkM::Clean, 1) => "bits per reflection coefficient: 16 clean .. 3 broken",
            (TalkM::Clean, 2) => "noise on unvoiced parts, at the top whispering",
            (TalkM::Clean, 3) => "frame rate: how often the vocal tract is measured, slow = steppy robot",
            _ => "",
        }
    }
    /// the starting values when this machine is picked
    pub fn defaults(self) -> [f32; 4] {
        match self {
            TalkM::Spell => [0.33, 0.25, 0.8, 0.5],
            TalkM::Radio => [0.0, 0.15, 0.5, 0.4],
            TalkM::Talkbox => [0.45, 0.4, 0.15, 0.35],
            TalkM::Clean => [1.0, 0.0, 0.4, 0.0],
        }
    }
}

pub fn spell_frame_ms(v: f32) -> f32 {
    12.5 * (8.0f32).powf(v)
}
pub fn spell_rate(v: f32) -> f32 {
    4000.0 * (3.0f32).powf(v)
}
pub fn radio_ber(v: f32) -> f32 {
    v * v * 0.08
}
pub fn tube_m(v: f32) -> f32 {
    0.4 + v * 2.1
}
pub fn mouth_ms(v: f32) -> f32 {
    4.0 * (20.0f32).powf(v)
}

/// Levinson-Durbin on an autocorrelation; returns reflection coefficients
/// (k[1..=order]) and the prediction error.
pub fn levinson(r: &[f32], order: usize, k: &mut [f32]) -> f32 {
    let mut a = [0.0f32; 32];
    let mut tmp = [0.0f32; 32];
    let mut e = r[0];
    for i in 1..=order {
        let mut acc = r[i];
        for j in 1..i {
            acc += a[j] * r[i - j];
        }
        let ki = (-acc / e.max(1e-12)).clamp(-0.995, 0.995);
        k[i] = ki;
        tmp[..i].copy_from_slice(&a[..i]);
        for j in 1..i {
            a[j] = tmp[j] + ki * tmp[i - j];
        }
        a[i] = ki;
        e *= 1.0 - ki * ki;
    }
    e.max(0.0)
}

/// Autocorrelation of the last `len` samples of a ring buffer, Hann windowed.
/// Returns the window energy and the zero crossing rate.
fn autocorr(buf: &[f32], w: usize, len: usize, order: usize, r: &mut [f32], fr: &mut [f32]) -> (f32, f32) {
    let n = buf.len();
    let len = len.min(fr.len());
    let mut wsum = 0.0;
    let mut zc = 0usize;
    let mut prev = 0.0f32;
    for i in 0..len {
        let win = 0.5 - 0.5 * (TAU * i as f32 / (len - 1) as f32).cos();
        let raw = buf[(w + n - len + i) % n];
        if (raw > 0.0) != (prev > 0.0) {
            zc += 1;
        }
        prev = raw;
        fr[i] = raw * win;
        wsum += win * win;
    }
    for (lag, v) in r.iter_mut().enumerate().take(order + 1) {
        let mut s = 0.0;
        for i in lag..len {
            s += fr[i] * fr[i - lag];
        }
        *v = s;
    }
    (wsum, zc as f32 / len as f32)
}

pub fn lattice(k: &[f32], st: &mut [f32], order: usize, x: f32) -> f32 {
    let mut f = x;
    for i in (1..=order).rev() {
        f -= k[i] * st[i - 1];
        st[i] = k[i] * f + st[i - 1];
    }
    st[0] = f;
    if !f.is_finite() {
        for s in st.iter_mut() {
            *s = 0.0;
        }
        return 0.0;
    }
    f
}

/// arcsine domain quantiser: finer near +-1 where the ear needs it, like the chip tables
pub fn q_asin(k: f32, levels: f32) -> f32 {
    let a = k.clamp(-0.995, 0.995).asin() / std::f32::consts::FRAC_PI_2;
    let q = (a * levels * 0.5).round() / (levels * 0.5);
    (q.clamp(-0.99, 0.99) * std::f32::consts::FRAC_PI_2).sin()
}

/// Shared low rate front end: anti-alias filter, decimation by a phase accumulator.
pub struct LowRate {
    aa: [Biquad; 2],
    acc: f32,
    last_rate: f32,
}

impl LowRate {
    pub fn new() -> Self {
        LowRate { aa: [Biquad::default(); 2], acc: 0.0, last_rate: 0.0 }
    }
    /// feed one host sample; true when an internal sample is due
    pub fn tick(&mut self, sr: f32, rate: f32, x: f32) -> (bool, f32) {
        if (rate - self.last_rate).abs() > 1.0 {
            for b in self.aa.iter_mut() {
                b.set_lp(sr, (rate * 0.45).min(sr * 0.45), 0.7);
            }
            self.last_rate = rate;
        }
        let a = self.aa[0].run(x);
        let y = self.aa[1].run(a);
        self.acc += rate / sr;
        if self.acc >= 1.0 {
            self.acc -= 1.0;
            (true, y)
        } else {
            (false, y)
        }
    }
}

const LBUF: usize = 2048;

// ---------------------------------------------------------------- SPELL

const CHIRP_N: usize = 41;

pub struct Spell {
    fr: Vec<f32>,
    lr: LowRate,
    buf: Vec<f32>,
    w: usize,
    pre: f32,
    hop_cnt: usize,
    sub: usize,
    k_from: [f32; ORDER + 1],
    k_to: [f32; ORDER + 1],
    k: [f32; ORDER + 1],
    g_from: f32,
    g_to: f32,
    g: f32,
    st: [f32; ORDER + 1],
    chirp: [f32; CHIRP_N],
    chirp_i: usize,
    car_prev: f32,
    car_hp: f32,
    lfsr: u32,
    out: f32,
    de: f32,
    dc: f32,
    spk: f32,
    pub kv: [f32; ORDER + 1],
}

impl Spell {
    pub fn new() -> Self {
        let mut chirp = [0.0; CHIRP_N];
        for (n, c) in chirp.iter_mut().enumerate() {
            let t = n as f32;
            *c = (TAU * (0.04 * t + 0.011 * t * t)).sin() * (-t / 11.0).exp() * 2.2;
        }
        Spell {
            fr: vec![0.0; LBUF],
            lr: LowRate::new(),
            buf: vec![0.0; LBUF],
            w: 0,
            pre: 0.0,
            hop_cnt: 0,
            sub: 0,
            k_from: [0.0; ORDER + 1],
            k_to: [0.0; ORDER + 1],
            k: [0.0; ORDER + 1],
            g_from: 0.0,
            g_to: 0.0,
            g: 0.0,
            st: [0.0; ORDER + 1],
            chirp,
            chirp_i: CHIRP_N,
            car_prev: 0.0,
            car_hp: 0.0,
            lfsr: 0x1FFF,
            out: 0.0,
            de: 0.0,
            dc: 0.0,
            spk: 0.0,
            kv: [0.0; ORDER + 1],
        }
    }

    pub fn run(&mut self, p: [f32; 4], x: [f32; 2], carrier: f32, c: &Ctx) -> f32 {
        let rate = spell_rate(p[3]);
        let v = (x[0] + x[1]) * 0.5;
        // pitch marks from the carrier: upward zero crossings (host rate)
        self.car_hp += (carrier - self.car_hp) * 0.002;
        let cz = carrier - self.car_hp;
        let fire = self.car_prev <= 0.0 && cz > 0.0;
        self.car_prev = cz;
        if fire {
            self.chirp_i = 0;
        }
        let (due, y) = self.lr.tick(c.sr, rate, v);
        if due {
            let pe = y - 0.9375 * self.pre;
            self.pre = y;
            self.buf[self.w % LBUF] = pe;
            self.w = (self.w + 1) % LBUF;
            let hop = ((spell_frame_ms(p[0]) * 0.001 * rate) as usize).max(16);
            let sub_len = (hop / 8).max(1);
            self.hop_cnt += 1;
            if self.hop_cnt >= hop {
                self.hop_cnt = 0;
                self.sub = 0;
                self.analyse(p, rate);
            }
            // the chip steps its parameters 8 times per frame
            if self.hop_cnt % sub_len == 0 {
                self.sub = (self.sub + 1).min(8);
                let t = self.sub as f32 / 8.0;
                for i in 0..=ORDER {
                    self.k[i] = lerp(self.k_from[i], self.k_to[i], t);
                }
                self.g = lerp(self.g_from, self.g_to, t);
            }
            // excitation
            let voiced = c.voiced > 0.5 && self.g > 0.0;
            let e = if voiced {
                let ch = if self.chirp_i < CHIRP_N {
                    let v = self.chirp[self.chirp_i];
                    // the chirp advances at the internal rate
                    self.chirp_i += 1;
                    v
                } else {
                    0.0
                };
                lerp(carrier, ch, p[2])
            } else {
                // 13 bit LFSR like the chip
                let bit = ((self.lfsr >> 12) ^ (self.lfsr >> 3) ^ (self.lfsr >> 2) ^ self.lfsr) & 1;
                self.lfsr = ((self.lfsr << 1) | bit) & 0x1FFF;
                if self.lfsr & 1 == 1 {
                    0.6
                } else {
                    -0.6
                }
            };
            let f = lattice(&self.k, &mut self.st, ORDER, e * self.g);
            self.de = f + 0.9 * self.de;
            // 8 bit DAC (fewer with CRUNCH), hard clipped
            let bits = 8.0 - p[1] * 4.0;
            let q = (2.0f32).powf(bits - 1.0);
            let s = (self.de * 1.0).clamp(-1.0, 1.0);
            self.out = (s * q).round() / q;
            if !self.out.is_finite() {
                self.out = 0.0;
                self.de = 0.0;
            }
        }
        // held between internal samples, no anti-image filter: the toy's aliasing,
        // only the small speaker takes the very top off
        self.spk += (self.out - self.spk) * coef_hz(c.sr, 7000.0);
        self.dc += (self.spk - self.dc) * 0.0015;
        self.spk - self.dc
    }

    fn analyse(&mut self, p: [f32; 4], rate: f32) {
        let len = ((rate * 0.025) as usize).clamp(64, LBUF - 1);
        let mut r = [0.0f32; ORDER + 1];
        let (wsum, _) = autocorr(&self.buf, self.w, len, ORDER, &mut r, &mut self.fr);
        self.k_from = self.k;
        self.g_from = self.g;
        if r[0] < 1e-7 {
            self.k_to = [0.0; ORDER + 1];
            self.g_to = 0.0;
            return;
        }
        r[0] *= 1.0001;
        let mut k = [0.0f32; ORDER + 1];
        let e = levinson(&r, ORDER, &mut k);
        // the chip's table sizes: k1 k2 32, k3..k7 16, k8..k10 8 steps; CRUNCH divides them
        let div = 1.0 + p[1] * 3.0;
        for (i, ki) in k.iter_mut().enumerate().skip(1) {
            let lv = if i <= 2 { 32.0 } else if i <= 7 { 16.0 } else { 8.0 };
            *ki = q_asin(*ki, (lv / div).max(3.0));
        }
        // energy in 16 log steps over ~50 dB
        let g = (e / wsum.max(1e-6)).sqrt();
        let db = 20.0 * g.max(1e-6).log10();
        let step = 50.0 / 15.0;
        let code = ((db + 50.0) / step).round().clamp(0.0, 15.0);
        self.g_to = if code < 1.0 { 0.0 } else { 10f32.powf((code * step - 50.0) / 20.0) };
        self.k_to = k;
        self.kv = k;
    }
}

// ---------------------------------------------------------------- RADIO

const R_RATE: f32 = 8000.0;
const R_HOP: usize = 180;

pub struct Radio {
    fr: Vec<f32>,
    lr: LowRate,
    buf: Vec<f32>,
    w: usize,
    pre: f32,
    hop_cnt: usize,
    k_from: [f32; ORDER + 1],
    k_to: [f32; ORDER + 1],
    g_from: f32,
    g_to: f32,
    voiced: bool,
    pitch: f32,
    ph: f32,
    st: [f32; ORDER + 1],
    rng: Rng,
    out: f32,
    prev_out: f32,
    up: f32,
    de: f32,
    post: [Biquad; 3],
    last_band: f32,
    last_sr: f32,
    pub kv: [f32; ORDER + 1],
    pub flips: u32,
    key: f32,
}

/// The pulse LPC-10 sends through its filter, instead of a click.
const PULSE: [f32; 25] = [
    8.0, -16.0, 26.0, -48.0, 86.0, -162.0, 294.0, -502.0, 718.0, -728.0, 184.0, 672.0, -610.0, -672.0, 184.0, 728.0, 718.0, 502.0, 294.0, 162.0,
    86.0, 48.0, 26.0, 16.0, 8.0,
];

impl Radio {
    pub fn new() -> Self {
        Radio {
            fr: vec![0.0; LBUF],
            lr: LowRate::new(),
            buf: vec![0.0; LBUF],
            w: 0,
            pre: 0.0,
            hop_cnt: 0,
            k_from: [0.0; ORDER + 1],
            k_to: [0.0; ORDER + 1],
            g_from: 0.0,
            g_to: 0.0,
            voiced: false,
            pitch: 120.0,
            ph: 0.0,
            st: [0.0; ORDER + 1],
            rng: Rng(0x2400_B175),
            out: 0.0,
            prev_out: 0.0,
            up: 0.0,
            de: 0.0,
            post: [Biquad::default(); 3],
            last_band: -1.0,
            last_sr: 0.0,
            kv: [0.0; ORDER + 1],
            flips: 0,
            key: 0.0,
        }
    }

    pub fn run(&mut self, p: [f32; 4], x: [f32; 2], carrier: f32, c: &Ctx) -> f32 {
        let v = (x[0] + x[1]) * 0.5;
        if (p[3] - self.last_band).abs() > 0.01 || c.sr != self.last_sr {
            let lo = 60.0 + p[3] * 300.0;
            let hi = 3800.0 - p[3] * 1100.0;
            self.post[0].set_hp(c.sr, lo, 0.7);
            self.post[1].set_lp(c.sr, hi, 0.9);
            self.post[2].set_lp(c.sr, hi, 0.6);
            self.last_band = p[3];
            self.last_sr = c.sr;
        }
        let (due, y) = self.lr.tick(c.sr, R_RATE, v);
        if due {
            let pe = y - 0.9375 * self.pre;
            self.pre = y;
            self.buf[self.w % LBUF] = pe;
            self.w = (self.w + 1) % LBUF;
            self.hop_cnt += 1;
            if self.hop_cnt >= R_HOP {
                self.hop_cnt = 0;
                self.frame(p, c);
            }
            let t = self.hop_cnt as f32 / R_HOP as f32;
            let mut k = [0.0f32; ORDER + 1];
            for i in 1..=ORDER {
                k[i] = lerp(self.k_from[i], self.k_to[i], t);
            }
            let g = lerp(self.g_from, self.g_to, t);
            let e = if self.voiced {
                // its own pulse at its own (quantised) pitch, or the carrier
                self.ph += self.pitch / R_RATE;
                if self.ph >= 1.0 {
                    self.ph -= 1.0;
                }
                let i = (self.ph * R_RATE / self.pitch.max(50.0)) as usize;
                let own = if i < PULSE.len() { PULSE[i] / 400.0 } else { 0.0 };
                lerp(own * 2.0, carrier, p[0])
            } else {
                self.rng.bi() * 1.2
            };
            let f = lattice(&k, &mut self.st, ORDER, e * g);
            self.de = f + 0.9375 * self.de;
            self.prev_out = self.out;
            self.out = self.de * 0.6;
            if !self.out.is_finite() {
                self.out = 0.0;
                self.de = 0.0;
            }
        }
        // back up to the host rate (linear), through the radio band
        self.up = lerp(self.prev_out, self.out, self.lr.acc.clamp(0.0, 1.0));
        let mut s = self.up;
        // the hiss is only there while the radio is keyed (you are talking)
        let a = v.abs();
        self.key += (a - self.key) * if a > self.key { coef_ms(c.sr, 5.0) } else { coef_ms(c.sr, 400.0) };
        let keyed = (self.key * 30.0).min(1.0);
        let hiss = p[3] * p[3] * 0.02 * self.rng.bi() * keyed;
        s += hiss;
        for b in self.post.iter_mut() {
            s = b.run(s);
        }
        // a narrow radio also clips
        let drive = 1.0 + p[3] * 3.0;
        (s * drive).tanh() / drive.sqrt()
    }

    fn flip(&mut self, code: u32, bits: u32, ber: f32) -> u32 {
        let mut c = code;
        for b in 0..bits {
            if self.rng.uni() < ber {
                c ^= 1 << b;
                self.flips += 1;
            }
        }
        c
    }

    fn frame(&mut self, p: [f32; 4], c: &Ctx) {
        let len = 240usize;
        let mut r = [0.0f32; ORDER + 1];
        let (wsum, zc) = autocorr(&self.buf, self.w, len, ORDER, &mut r, &mut self.fr);
        self.k_from = self.k_to;
        self.g_from = self.g_to;
        let ber = radio_ber(p[1]);
        let mut k = [0.0f32; ORDER + 1];
        let e = if r[0] < 1e-7 {
            0.0
        } else {
            r[0] *= 1.0001;
            levinson(&r, ORDER, &mut k)
        };
        // voicing: zero crossing rate against the threshold (V/UV)
        let thr = 0.6 - p[2] * 0.55;
        let mut voiced = zc < thr && r[0] > 1e-6;
        if p[2] > 0.45 && p[2] < 0.55 {
            // in the middle it also listens to the pitch tracker
            voiced = voiced && c.voiced > 0.5;
        }
        // coding: k1,k2 as log area ratios 5 bit, k3,k4 5 bit, k5..k8 4 bit, k9 3 bit, k10 2 bit
        let bits = [0u32, 5, 5, 5, 5, 4, 4, 4, 4, 3, 2];
        for i in 1..=ORDER {
            let nb = bits[i];
            let levels = (1u32 << nb) as f32;
            let (lo, hi, val) = if i <= 2 {
                let lar = ((1.0 + k[i]) / (1.0 - k[i]).max(1e-4)).ln();
                (-4.0f32, 4.0f32, lar)
            } else {
                (-1.0f32, 1.0f32, k[i])
            };
            let code = (((val - lo) / (hi - lo)).clamp(0.0, 0.9999) * levels) as u32;
            let code = self.flip(code, nb, ber);
            let dq = lo + (code as f32 + 0.5) / levels * (hi - lo);
            k[i] = if i <= 2 {
                let ex = dq.exp();
                ((ex - 1.0) / (ex + 1.0)).clamp(-0.99, 0.99)
            } else {
                dq.clamp(-0.98, 0.98)
            };
        }
        // rms 5 bit (log), pitch 6 bit (log 50..400 Hz), voicing 1 bit
        let g = (e / wsum.max(1e-6)).sqrt();
        let db = (20.0 * g.max(1e-6).log10()).clamp(-60.0, 0.0);
        let gc = (((db + 60.0) / 60.0) * 31.0).round() as u32;
        let gc = self.flip(gc, 5, ber);
        let gdb = gc as f32 / 31.0 * 60.0 - 60.0;
        self.g_to = if gc == 0 { 0.0 } else { 10f32.powf(gdb / 20.0) };
        let f = if c.det_f > 40.0 { c.det_f.clamp(50.0, 400.0) } else { self.pitch };
        let pc = ((f / 50.0).log2() / 3.0 * 63.0).round() as u32;
        let pc = self.flip(pc.min(63), 6, ber);
        self.pitch = 50.0 * (2.0f32).powf(pc as f32 / 63.0 * 3.0);
        let vb = self.flip(voiced as u32, 1, ber);
        self.voiced = vb == 1;
        self.k_to = k;
        self.kv = k;
    }
}

// ---------------------------------------------------------------- TALKBOX

pub struct Talkbox {
    fr: Vec<f32>,
    buf: Vec<f32>,
    w: usize,
    pre: f32,
    hop_cnt: usize,
    k_t: [f32; TB_ORDER + 1],
    k: [f32; TB_ORDER + 1],
    g_t: f32,
    g: f32,
    st: [f32; TB_ORDER + 1],
    tube: Delay,
    tube_lp: f32,
    drv_lp: f32,
    de: f32,
    leak_lp: f32,
    hp: f32,
    hp_x: f32,
    pub kv: [f32; TB_ORDER + 1],
}

const TBUF: usize = 4096;

impl Talkbox {
    pub fn new(sr: f32) -> Self {
        Talkbox {
            fr: vec![0.0; TBUF],
            buf: vec![0.0; TBUF],
            w: 0,
            pre: 0.0,
            hop_cnt: 0,
            k_t: [0.0; TB_ORDER + 1],
            k: [0.0; TB_ORDER + 1],
            g_t: 0.0,
            g: 0.0,
            st: [0.0; TB_ORDER + 1],
            tube: Delay::new((sr * 0.02) as usize + 8),
            tube_lp: 0.0,
            drv_lp: 0.0,
            de: 0.0,
            leak_lp: 0.0,
            hp: 0.0,
            hp_x: 0.0,
            kv: [0.0; TB_ORDER + 1],
        }
    }

    pub fn run(&mut self, p: [f32; 4], x: [f32; 2], carrier: f32, c: &Ctx) -> f32 {
        let v = (x[0] + x[1]) * 0.5;
        let pe = v - 0.95 * self.pre;
        self.pre = v;
        self.buf[self.w % TBUF] = pe;
        self.w = (self.w + 1) % TBUF;
        // a new mouth measurement every ~4 ms
        let hop = ((c.sr * 0.004) as usize).max(32);
        self.hop_cnt += 1;
        if self.hop_cnt >= hop {
            self.hop_cnt = 0;
            let len = ((c.sr * 0.02) as usize).min(TBUF - 1);
            let mut r = [0.0f32; TB_ORDER + 1];
            let (wsum, _) = autocorr(&self.buf, self.w, len, TB_ORDER, &mut r, &mut self.fr);
            if r[0] > 1e-8 {
                r[0] *= 1.0002;
                let mut k = [0.0f32; TB_ORDER + 1];
                let e = levinson(&r, TB_ORDER, &mut k);
                self.k_t = k;
                self.g_t = (e / wsum.max(1e-6)).sqrt();
                self.kv = k;
            } else {
                self.g_t = 0.0;
            }
        }
        // the mouth is rubber: smooth movement (reflection coefficients stay stable)
        let a = coef_ms(c.sr, mouth_ms(p[1]));
        for i in 1..=TB_ORDER {
            self.k[i] += (self.k_t[i] - self.k[i]) * a;
        }
        self.g += (self.g_t - self.g) * coef_ms(c.sr, 3.0 + mouth_ms(p[1]) * 0.3);

        // the box: a driver, overdriven if asked
        let drv = 1.0 + p[3] * p[3] * 12.0;
        let d = (carrier * drv).tanh() / drv.tanh();
        self.drv_lp += (d - self.drv_lp) * 0.6;
        // the tube: a round trip with a little loss and a dark end
        let delay = tube_m(p[0]) / 343.0 * c.sr * 0.5;
        let back = self.tube.read(delay.min((self.tube.buf.len() - 4) as f32));
        self.tube_lp += (back - self.tube_lp) * (0.25 + (1.0 - p[0]) * 0.5);
        let into = self.drv_lp + self.tube_lp * 0.45;
        self.tube.push(into);
        let mouth_in = into;

        let f = lattice(&self.k, &mut self.st, TB_ORDER, mouth_in * self.g);
        self.de = f + 0.95 * self.de;
        let mut y = self.de * 0.4;
        // the mic also hears you
        self.leak_lp += (v - self.leak_lp) * 0.3;
        y += self.leak_lp * p[2] * 0.8;
        // radiation from the lips
        let o = y - self.hp_x + 0.995 * self.hp;
        self.hp_x = y;
        self.hp = o;
        if !o.is_finite() {
            self.st = [0.0; TB_ORDER + 1];
            self.de = 0.0;
            self.hp = 0.0;
            return 0.0;
        }
        o
    }
}
