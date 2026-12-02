//! The modules that can sit in a slot of the chain. Every slot owns the state of
//! all modules, so switching a slot's module never allocates on the audio thread.
//! Each module reads three values A, B, C (0..1, already modulated).

use crate::dsp::*;
use crate::talkm::{self, Radio, Spell, TalkM, Talkbox};
use crate::vocm::{FftVoc, FormantVoc, VocM};
use crate::chainerr::{ChainErr, ErrGrid, ReadM};
use crate::codec::{CodecM, Cvsd, Gsm, SineSpeech};
use crate::singer::{SingM, Singer};
use nih_plug::prelude::Enum;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Kind {
    #[name = "off"]
    Off,
    #[name = "vocoder"]
    Vocoder,
    #[name = "talk"]
    Talk,
    #[name = "pitch"]
    Pitch,
    #[name = "shift"]
    Shift,
    #[name = "ring"]
    Ring,
    #[name = "drive"]
    Drive,
    #[name = "vowel"]
    Vowel,
    #[name = "comb"]
    Comb,
    #[name = "read"]
    Read,
    #[name = "codec"]
    Codec,
    #[name = "singer"]
    Singer,
}

impl Kind {
    pub const ALL: [Kind; 12] = [
        Kind::Off,
        Kind::Vocoder,
        Kind::Talk,
        Kind::Pitch,
        Kind::Shift,
        Kind::Ring,
        Kind::Drive,
        Kind::Vowel,
        Kind::Comb,
        Kind::Read,
        Kind::Codec,
        Kind::Singer,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Off => "----",
            Kind::Vocoder => "VOCODER",
            Kind::Talk => "TALK",
            Kind::Pitch => "PITCH",
            Kind::Shift => "SHIFT",
            Kind::Ring => "RING",
            Kind::Drive => "DRIVE",
            Kind::Vowel => "VOWEL",
            Kind::Comb => "COMB",
            Kind::Read => "READ",
            Kind::Codec => "CODEC",
            Kind::Singer => "SINGER",
        }
    }

    pub fn params(self) -> [&'static str; 4] {
        match self {
            Kind::Off => ["-", "-", "-", "-"],
            Kind::Vocoder => ["FORMANT", "BAND ERR", "CLARITY", "BRIGHT"],
            Kind::Talk => ["ORDER", "BITS", "AIR", "FRAME"],
            Kind::Pitch => ["SEMI", "GRAIN", "GLITCH", "DETUNE"],
            Kind::Shift => ["HZ", "FEEDBACK", "LOOP DRV", "SPREAD"],
            Kind::Ring => ["FREQ", "SHAPE", "FOLLOW", "BIAS"],
            Kind::Drive => ["DRIVE", "TYPE", "TONE", "BIAS"],
            Kind::Vowel => ["VOWEL", "SIZE", "RESO", "STEREO"],
            Kind::Comb => ["TUNE", "FEEDBACK", "DAMP", "SPREAD"],
            Kind::Read => ReadM::PARAMS,
            Kind::Codec => CodecM::Gsm.params(),
            Kind::Singer => SingM::PARAMS,
        }
    }

    /// One line per parameter for the status bar.
    pub fn param_help(self, i: usize) -> &'static str {
        match (self, i) {
            (Kind::Off, _) => "empty slot",
            (Kind::Vocoder, 0) => "moves the synthesis bands up/down against the analysis: smaller or bigger head",
            (Kind::Vocoder, 1) => "per 1/16 bands misread: freeze, drop out or read another band's address",
            (Kind::Vocoder, 2) => "unvoiced sounds (s, t, sh): noise carrier + high pass of the voice",
            (Kind::Vocoder, 3) => "tilt of the band levels: dark .. bright, more intelligible",
            (Kind::Talk, 0) => "LPC order: 4 = mushy toy, 24 = clear",
            (Kind::Talk, 1) => "bits per reflection coefficient: 16 clean .. 3 broken (LPC-10 crunch)",
            (Kind::Talk, 2) => "noise on unvoiced parts, at the top whispering",
            (Kind::Talk, 3) => "frame rate: how often the vocal tract is measured, slow = steppy robot",
            (Kind::Pitch, 0) => "transpose -24..+24 semitones (snaps when unmodulated). a held MIDI note overrides",
            (Kind::Pitch, 1) => "splice length: short = buzzy, long = smeared and echoey",
            (Kind::Pitch, 2) => "0 = smooth crossfades, 1 = hard splices with wrong grain sizes (old harmonizer glitch)",
            (Kind::Pitch, 3) => "left/right detune, the classic doubling trick",
            (Kind::Shift, 0) => "frequency shift in Hz: harmonics stop being harmonic",
            (Kind::Shift, 1) => "feedback through a 1/32 delay: every pass shifts again (barber pole)",
            (Kind::Shift, 2) => "saturation inside the feedback loop",
            (Kind::Shift, 3) => "right channel shifts the other way",
            (Kind::Ring, 0) => "carrier frequency. with MIDI / FOLLOW: octave ratio to the note",
            (Kind::Ring, 1) => "carrier shape sine > triangle > square > sample & hold",
            (Kind::Ring, 2) => "how much the carrier follows your own pitch (stays in tune)",
            (Kind::Ring, 3) => "ring mod > AM: lets the voice itself through",
            (Kind::Drive, 0) => "input gain into the shaper, 0..42 dB",
            (Kind::Drive, 1) => "tanh > fold > rectify > crush, morphs in between",
            (Kind::Drive, 2) => "low pass after the shaper",
            (Kind::Drive, 3) => "asymmetry: even harmonics, sputtering at the top",
            (Kind::Vowel, 0) => "a > e > i > o > u",
            (Kind::Vowel, 1) => "formant scale: small/child .. big/giant",
            (Kind::Vowel, 2) => "resonance of the formants",
            (Kind::Vowel, 3) => "left and right sit on neighbouring vowels",
            (Kind::Comb, 0) => "pitch of the combs relative to the notes (or the KEY root)",
            (Kind::Comb, 1) => "ring time",
            (Kind::Comb, 2) => "damping in the loop: metallic .. woody",
            (Kind::Comb, 3) => "left/right detune",
            (Kind::Read, k) => ReadM::param_help(k),
            _ => "",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Kind::Off => "empty slot, signal passes",
            Kind::Vocoder => "20 band channel vocoder. carrier = MIDI notes (or your pitch, quantised), see CARRIER",
            Kind::Talk => "LPC talker (old toy speech chips and talker pedals): your vocal tract filters the carrier",
            Kind::Pitch => "splice pitch shifter like an early harmonizer. holds MIDI notes: tunes the voice to them",
            Kind::Shift => "Bode frequency shifter, feedback = barber pole. MIDI note: shifts the voice onto the note",
            Kind::Ring => "ring modulator. follows MIDI notes or your own pitch, so it can stay in tune",
            Kind::Drive => "drive: tanh > wavefold > rectifier > bit crush",
            Kind::Vowel => "three formant filters morphing a-e-i-o-u: talk box on anything",
            Kind::Comb => "resonating combs tuned to the held MIDI notes (or the KEY root)",
            Kind::Read => "READ: the disc misreads in time. on the grid the dice decide, a hit plays the moment again: repeats, rolls, stretches, scratches, jumps",
            Kind::Codec => "speech codecs: sinewave speech, 1 bit delta radio, mobile phone",
            Kind::Singer => "SINGER: dvd.vox sings by itself, English syllables and words, on MIDI notes or the KEY",
        }
    }

    /// Display of a value for the window.
    pub fn show(self, i: usize, v: f32) -> String {
        match (self, i) {
            (Kind::Vocoder, 0) | (Kind::Vowel, 1) => format!("{:+.0}%", (v - 0.5) * 200.0),
            (Kind::Talk, 0) => format!("{}", talk_order(v)),
            (Kind::Talk, 1) => format!("{}b", talk_bits(v)),
            (Kind::Pitch, 0) | (Kind::Comb, 0) => format!("{:+.0}st", pitch_semis(v)),
            (Kind::Pitch, 1) => format!("{:.0}ms", grain_ms(v)),
            (Kind::Shift, 0) => format!("{:+.0}Hz", shift_hz(v)),
            (Kind::Ring, 0) => format!("{:.0}Hz", ring_hz(v)),
            (Kind::Ring, 1) => ["sin", "tri", "sqr", "s&h"][((v * 3.0).round() as usize).min(3)].to_string(),
            (Kind::Drive, 0) => format!("{:.0}dB", v * 42.0),
            (Kind::Drive, 1) => ["tanh", "fold", "rect", "crush"][((v * 3.0).round() as usize).min(3)].to_string(),
            (Kind::Vowel, 0) => ["a", "e", "i", "o", "u"][((v * 4.0).round() as usize).min(4)].to_string(),
            (Kind::Read, k) => ReadM::show(k, v),
            (Kind::Pitch, 3) | (Kind::Comb, 3) => format!("{:.0}ct", v * 50.0),
            (Kind::Talk, 3) => format!("{:.0}ms", talk_frame_ms(v)),
            (Kind::Vocoder, 3) => format!("{:+.0}dB", (v - 0.5) * 36.0),
            _ => format!("{:.0}%", v * 100.0),
        }
    }
}

/// Values that go both ways from a middle (+/- semitones, Hz, formant):
/// their mod depth is drawn from the centre, all others from the left.
pub fn bipolar(kind: Kind, _m: u8, i: usize) -> bool {
    matches!((kind, i), (Kind::Vocoder, 0) | (Kind::Vocoder, 3) | (Kind::Vowel, 1) | (Kind::Pitch, 0) | (Kind::Comb, 0) | (Kind::Shift, 0))
}

/// Parameter names of a device: TALK depends on the machine.
pub fn names(kind: Kind, m: u8) -> [&'static str; 4] {
    if kind == Kind::Talk {
        TalkM::from(m).params()
    } else if kind == Kind::Vocoder {
        VocM::from(m).params()
    } else if kind == Kind::Codec {
        CodecM::from(m).params()
    } else {
        kind.params()
    }
}
pub fn phelp(kind: Kind, m: u8, i: usize) -> &'static str {
    if kind == Kind::Talk {
        TalkM::from(m).param_help(i)
    } else if kind == Kind::Vocoder {
        VocM::from(m).param_help(i)
    } else if kind == Kind::Codec {
        CodecM::from(m).param_help(i)
    } else if kind == Kind::Singer {
        SingM::param_help(i)
    } else {
        kind.param_help(i)
    }
}
pub fn dhelp(kind: Kind, m: u8) -> &'static str {
    if kind == Kind::Talk {
        TalkM::from(m).help()
    } else if kind == Kind::Vocoder {
        VocM::from(m).help()
    } else if kind == Kind::Codec {
        CodecM::from(m).help()
    } else if kind == Kind::Read {
        ReadM::from(m).help()
    } else if kind == Kind::Singer {
        SingM::from(m).help()
    } else {
        kind.help()
    }
}
pub fn pshow(kind: Kind, m: u8, i: usize, v: f32) -> String {
    if kind == Kind::Vocoder {
        return VocM::from(m).show(i, v);
    }
    if kind == Kind::Codec {
        return CodecM::from(m).show(i, v);
    }
    if kind == Kind::Singer {
        return SingM::show(i, v);
    }
    if kind != Kind::Talk {
        return kind.show(i, v);
    }
    match (TalkM::from(m), i) {
        (TalkM::Spell, 0) => format!("{:.0}ms", talkm::spell_frame_ms(v)),
        (TalkM::Spell, 3) => format!("{:.1}k", talkm::spell_rate(v) / 1000.0),
        (TalkM::Radio, 0) => {
            if v < 0.05 {
                "own".into()
            } else if v > 0.95 {
                "carrier".into()
            } else {
                format!("{:.0}%", v * 100.0)
            }
        }
        (TalkM::Radio, 1) => format!("{:.1}%", talkm::radio_ber(v) * 100.0),
        (TalkM::Talkbox, 0) => format!("{:.1}m", talkm::tube_m(v)),
        (TalkM::Talkbox, 1) => format!("{:.0}ms", talkm::mouth_ms(v)),
        (TalkM::Clean, _) => kind.show(i, v),
        _ => format!("{:.0}%", v * 100.0),
    }
}

pub fn talk_order(v: f32) -> usize {
    4 + (v * 20.0).round() as usize
}
pub fn talk_bits(v: f32) -> u32 {
    (16.0 - v * 13.0).round() as u32
}
pub fn talk_frame_ms(v: f32) -> f32 {
    10.0 * (12.0f32).powf(v)
}
/// Bring a ratio into one octave around 1 (0.71 .. 1.41).
pub fn fold_octave(mut r: f32) -> f32 {
    if !r.is_finite() || r <= 0.0 {
        return 1.0;
    }
    while r > 1.414 {
        r *= 0.5;
    }
    while r < 0.707 {
        r *= 2.0;
    }
    r
}

pub fn pitch_semis(v: f32) -> f32 {
    (v - 0.5) * 48.0
}
pub fn grain_ms(v: f32) -> f32 {
    8.0 * (15.0f32).powf(v)
}
pub fn shift_hz(v: f32) -> f32 {
    let b = (v - 0.5) * 2.0;
    b * b.abs() * 2500.0
}
pub fn ring_hz(v: f32) -> f32 {
    20.0 * (256.0f32).powf(v)
}
pub fn burst_ms(v: f32) -> f32 {
    0.2 * (256.0f32).powf(v)
}

/// What every module may read, per sample.
pub struct Ctx {
    pub sr: f32,
    /// carrier, roughly unit power
    pub carrier: f32,
    pub noise: f32,
    /// held notes (Hz), most recent first
    pub notes: [f32; 4],
    pub n_notes: usize,
    pub root: f32,
    pub det_f: f32,
    pub voiced: f32,
    /// a new 1/16 started (read errors, band errors)
    pub tick: bool,
    pub tick_no: i64,
    /// samples since the current 1/16 began, length of a 1/16
    pub in_step: usize,
    pub sixteenth: usize,
    pub seed: u64,
    pub voc: VocSet,
    /// carrier mode SELF: the slot's own input is the carrier
    pub self_carrier: bool,
    /// song position in beats and tempo (READ's error grid)
    pub beat: f64,
    pub tempo: f64,
}

pub const NB: usize = 32;

/// Global vocoder settings (CARRIER panel).
#[derive(Clone, Copy, PartialEq)]
pub struct VocSet {
    pub bands: usize,
    pub q: f32,
    pub att_ms: f32,
    pub rel_ms: f32,
    pub lo: f32,
    pub hi: f32,
    pub retro: bool,
}

impl Default for VocSet {
    fn default() -> Self {
        VocSet { bands: 20, q: 5.0, att_ms: 1.0, rel_ms: 30.0, lo: 120.0, hi: 7200.0, retro: false }
    }
}

#[derive(Clone, Copy, Default)]
struct Band {
    ana: [Biquad; 2],
    syn: [Biquad; 2],
    env: f32,
    env2: f32,
    hold: f32,
    mode: u8,
    from: usize,
    tilt: f32,
}

struct Vocoder {
    bands: [Band; NB],
    sib: Biquad,
    last_ff: f32,
    last_sr: f32,
    last_set: VocSet,
    last_emph: f32,
    norm: f32,
}

impl Vocoder {
    fn new() -> Self {
        Vocoder {
            bands: [Band::default(); NB],
            sib: Biquad::default(),
            last_ff: -1.0,
            last_sr: 0.0,
            last_set: VocSet { bands: 0, ..VocSet::default() },
            last_emph: -1.0,
            norm: 1.0,
        }
    }
    pub fn band_freq(set: &VocSet, k: usize) -> f32 {
        set.lo * (set.hi / set.lo).powf(k as f32 / (set.bands - 1).max(1) as f32)
    }
    fn control(&mut self, p: [f32; 4], c: &Ctx) {
        let set = c.voc;
        let ff = (2.0f32).powf((p[0] - 0.5) * 2.0);
        let new_set = set != self.last_set || c.sr != self.last_sr;
        if new_set || (ff - self.last_ff).abs() > 1e-4 || (p[3] - self.last_emph).abs() > 1e-3 {
            // the bands should just touch: Q follows the spacing, WIDTH scales it
            // (5 = touching, less = overlapping and smoother, more = gaps and whistly)
            let oct = (set.hi / set.lo).log2() / (set.bands - 1).max(1) as f32;
            let q0 = 1.0 / ((2.0f32).powf(oct * 0.5) - (2.0f32).powf(-oct * 0.5));
            let q = q0 * set.q / 5.0;
            // retro: one gentle filter per band instead of two steep ones
            let q = if set.retro { q * 0.6 } else { q };
            for k in 0..set.bands {
                let f = Self::band_freq(&set, k);
                let b = &mut self.bands[k];
                if new_set {
                    b.ana[0].set_bp(c.sr, f, q);
                    b.ana[1].set_bp(c.sr, f, q);
                }
                b.syn[0].set_bp(c.sr, f * ff, q);
                b.syn[1].set_bp(c.sr, f * ff, q);
                let pos = k as f32 / (set.bands - 1).max(1) as f32 - 0.5;
                b.tilt = (10.0f32).powf((p[3] - 0.5) * 36.0 * pos / 20.0);
            }
            if new_set {
                self.sib.set_hp(c.sr, 4000.0, 0.7);
                // narrower or fewer bands pass less energy: make up for it
                let stages = if set.retro { 1.0 } else { 2.0 };
                self.norm = 2.2 * (q / 5.0).powf(0.5 * stages) * (20.0 / set.bands as f32).sqrt() * if set.retro { 0.5 } else { 1.0 };
            }
            self.last_ff = ff;
            self.last_sr = c.sr;
            self.last_set = set;
            self.last_emph = p[3];
        }
        if c.tick {
            // band errors: a band freezes, drops out or reads another band's address
            for (k, b) in self.bands.iter_mut().enumerate().take(set.bands) {
                let h = hash(c.seed ^ (c.tick_no as u64).wrapping_mul(131) ^ (k as u64 * 7919));
                let r = (h >> 8) as f32 / (1u32 << 24) as f32;
                if r < p[1] * 0.7 {
                    b.mode = 1 + (h % 3) as u8;
                    b.hold = b.env2;
                    b.from = (h as usize >> 3) % set.bands;
                } else {
                    b.mode = 0;
                }
            }
        }
    }
    fn run(&mut self, p: [f32; 4], x: [f32; 2], carrier: f32, c: &Ctx, levels: &mut [f32; NB]) -> f32 {
        let set = c.voc;
        let n = set.bands;
        let v = (x[0] + x[1]) * 0.5;
        let att = coef_ms(c.sr, set.att_ms);
        let rel = coef_ms(c.sr, set.rel_ms);
        let air = p[2];
        // CLARITY: on s, t, sh the carrier turns into noise, and the voice's own
        // hiss comes through on top. That is what makes words readable.
        let exc = lerp(carrier, c.noise * 1.4, (0.3 + 0.65 * air) * (1.0 - c.voiced));
        let mut envs = [0.0f32; NB];
        for k in 0..n {
            let b = &mut self.bands[k];
            let a = b.ana[0].run(v);
            let e = if set.retro { a.abs() } else { b.ana[1].run(a).abs() };
            b.env += (e - b.env) * if e > b.env { att } else { rel };
            // second pole smooths the ripple (an analogue follower does it with an RC)
            b.env2 += (b.env - b.env2) * if set.retro { rel * 2.0 } else { att.max(rel * 4.0) }.min(1.0);
            envs[k] = b.env2 * b.tilt;
        }
        let mut s = 0.0;
        for k in 0..n {
            let b = &self.bands[k];
            let mut g = match b.mode {
                1 => b.hold * b.tilt,
                2 => 0.0,
                3 => envs[b.from],
                _ => envs[k],
            };
            if set.retro {
                // a little bleed through every band, like the old boxes
                g += 0.0015;
            }
            levels[k] = levels[k].max(g);
            let b = &mut self.bands[k];
            let y = b.syn[0].run(exc);
            s += if set.retro { y } else { b.syn[1].run(y) } * g;
        }
        let out = s * self.norm * if c.self_carrier { 0.9 } else { 2.8 } + self.sib.run(v) * air * air * 2.5;
        if set.retro {
            (out * 1.2).tanh() * 0.45
        } else {
            out
        }
    }
}

const LPC_MAX: usize = 24;
const LPC_BUF: usize = 8192;

struct Talk {
    buf: Vec<f32>,
    w: usize,
    pre: f32,
    de: f32,
    hop_cnt: usize,
    win: Vec<f32>,
    frame: Vec<f32>,
    k_old: [f32; LPC_MAX + 1],
    k_new: [f32; LPC_MAX + 1],
    g_old: f32,
    g_new: f32,
    t: f32,
    dt: f32,
    st: [f32; LPC_MAX + 1],
    order: usize,
    len: usize,
}

impl Talk {
    fn new() -> Self {
        Talk {
            buf: vec![0.0; LPC_BUF],
            w: 0,
            pre: 0.0,
            de: 0.0,
            hop_cnt: 0,
            win: vec![0.0; 4096],
            frame: vec![0.0; 4096],
            k_old: [0.0; LPC_MAX + 1],
            k_new: [0.0; LPC_MAX + 1],
            g_old: 0.0,
            g_new: 0.0,
            t: 1.0,
            dt: 0.0,
            st: [0.0; LPC_MAX + 1],
            order: 12,
            len: 0,
        }
    }

    fn analyse(&mut self, p: [f32; 4], sr: f32) {
        let len = ((sr * 0.03) as usize).min(4096);
        if len != self.len {
            for i in 0..len {
                self.win[i] = 0.5 - 0.5 * (TAU * i as f32 / (len - 1) as f32).cos();
            }
            self.len = len;
        }
        let order = talk_order(p[0]).min(LPC_MAX);
        let mut wsum = 0.0;
        for i in 0..len {
            let v = self.buf[(self.w + LPC_BUF - len + i) % LPC_BUF] * self.win[i];
            self.frame[i] = v;
            wsum += self.win[i] * self.win[i];
        }
        let mut r = [0.0f32; LPC_MAX + 1];
        for (lag, rv) in r.iter_mut().enumerate().take(order + 1) {
            let mut s = 0.0;
            for i in lag..len {
                s += self.frame[i] * self.frame[i - lag];
            }
            *rv = s;
        }
        // shift both k sets: the old target becomes the start
        self.k_old = self.k_cur();
        self.g_old = lerp(self.g_old, self.g_new, self.t.min(1.0));
        self.t = 0.0;
        if r[0] < 1e-7 {
            self.k_new = [0.0; LPC_MAX + 1];
            self.g_new = 0.0;
            self.order = order;
            return;
        }
        r[0] *= 1.0001;
        // Levinson-Durbin
        let mut a = [0.0f32; LPC_MAX + 1];
        let mut tmp = [0.0f32; LPC_MAX + 1];
        let mut e = r[0];
        let mut k = [0.0f32; LPC_MAX + 1];
        for i in 1..=order {
            let mut acc = r[i];
            for j in 1..i {
                acc += a[j] * r[i - j];
            }
            let ki = (-acc / e).clamp(-0.999, 0.999);
            k[i] = ki;
            tmp[..i].copy_from_slice(&a[..i]);
            for j in 1..i {
                a[j] = tmp[j] + ki * tmp[i - j];
            }
            a[i] = ki;
            e *= 1.0 - ki * ki;
        }
        // LPC-10 style crunch: few bits per reflection coefficient
        let bits = talk_bits(p[1]);
        if bits < 16 {
            let q = (1u32 << (bits - 1)) as f32;
            for ki in k.iter_mut().skip(1) {
                *ki = ((*ki * q).round() / q).clamp(-0.995, 0.995);
            }
        }
        self.k_new = k;
        self.g_new = (e.max(0.0) / wsum.max(1e-6)).sqrt();
        self.order = order;
    }

    fn k_cur(&self) -> [f32; LPC_MAX + 1] {
        let mut k = [0.0; LPC_MAX + 1];
        let t = self.t.min(1.0);
        for i in 0..=LPC_MAX {
            k[i] = lerp(self.k_old[i], self.k_new[i], t);
        }
        k
    }

    fn run(&mut self, p: [f32; 4], x: [f32; 2], carrier: f32, c: &Ctx) -> f32 {
        let v = (x[0] + x[1]) * 0.5;
        let pe = v - 0.9 * self.pre;
        self.pre = v;
        self.buf[self.w % LPC_BUF] = pe;
        self.w = (self.w + 1) % LPC_BUF;
        let hop = ((talk_frame_ms(p[3]) * 0.001 * c.sr) as usize).max(32);
        self.hop_cnt += 1;
        if self.hop_cnt >= hop {
            self.hop_cnt = 0;
            self.analyse(p, c.sr);
            // short frames glide between coefficient sets, long ones step
            self.dt = 1.0 / (hop.min((c.sr * 0.02) as usize)) as f32;
        }
        self.t += self.dt;
        let t = self.t.min(1.0);
        let gain = lerp(self.g_old, self.g_new, t);
        let air = p[2];
        let unv = (1.0 - c.voiced) * air;
        let exc = lerp(carrier, c.noise * 1.7, unv.max(air * 0.25));
        // all-pole lattice: stable as long as |k| < 1
        let mut f = exc * gain;
        let n = self.order;
        for i in (1..=n).rev() {
            let ki = lerp(self.k_old[i], self.k_new[i], t);
            f -= ki * self.st[i - 1];
            self.st[i] = ki * f + self.st[i - 1];
        }
        self.st[0] = f;
        self.de = f + 0.9 * self.de;
        if !self.de.is_finite() {
            self.de = 0.0;
            self.st = [0.0; LPC_MAX + 1];
        }
        self.de * 0.35
    }
}

struct PitchShift {
    d: [Delay; 2],
    ph: [f32; 2],
    win: [[f32; 2]; 2],
    ratio: f32,
    tune: f32,
    rng: Rng,
}

impl PitchShift {
    fn new(sr: f32) -> Self {
        let n = (sr * 0.3) as usize + 4;
        PitchShift { d: [Delay::new(n), Delay::new(n)], ph: [0.0, 0.25], win: [[sr * 0.05; 2]; 2], ratio: 1.0, tune: 1.0, rng: Rng(0x2545F491) }
    }

    fn gain(q: f32, fade: f32) -> f32 {
        // trapezoid: fade in over `fade` of the cycle, out over the last `fade`
        if q < fade {
            (0.5 - 0.5 * (std::f32::consts::PI * q / fade).cos()).max(0.0)
        } else if q > 1.0 - fade {
            (0.5 - 0.5 * (std::f32::consts::PI * (1.0 - q) / fade).cos()).max(0.0)
        } else {
            1.0
        }
    }

    fn run(&mut self, p: [f32; 4], snap: bool, x: [f32; 2], c: &Ctx) -> [f32; 2] {
        let mut semis = pitch_semis(p[0]);
        if snap {
            semis = semis.round();
        }
        if c.n_notes > 0 {
            if c.voiced > 0.5 && c.det_f > 40.0 {
                // the held note wins: tune the voice onto it (Vocalist style),
                // in the octave nearest to the voice so the register stays
                self.tune = fold_octave(c.notes[0] / c.det_f);
            }
        } else {
            self.tune = 1.0;
        }
        let target = ((2.0f32).powf(semis / 12.0) * self.tune).clamp(0.125, 8.0);
        self.ratio += (target - self.ratio) * coef_ms(c.sr, 12.0);
        let glitch = p[2];
        let base_win = grain_ms(p[1]) * 0.001 * c.sr;
        let fade = lerp(0.5, 0.03, glitch);
        let det = (2.0f32).powf(p[3] * 50.0 / 1200.0);
        let mut out = [0.0; 2];
        for ch in 0..2 {
            let r = if ch == 0 { self.ratio / det } else { self.ratio * det };
            let old2 = (self.ph[ch] + 0.5).fract();
            self.ph[ch] += (1.0 - r) / base_win.max(16.0);
            let q1 = self.ph[ch].rem_euclid(1.0);
            let q2 = (q1 + 0.5).fract();
            let maxw = (self.d[0].buf.len() - 8) as f32 / 1.7;
            // each tap takes a new grain size when it wraps (while silent);
            // a glitchy machine picks wrong ones
            if !(0.0..1.0).contains(&self.ph[ch]) {
                self.ph[ch] = q1;
                self.win[ch][0] = (base_win * (1.0 + glitch * self.rng.bi() * 0.6)).min(maxw);
            }
            if (q2 - old2).abs() > 0.5 {
                self.win[ch][1] = (base_win * (1.0 + glitch * self.rng.bi() * 0.6)).min(maxw);
            }
            let (g1, g2) = (Self::gain(q1, fade), Self::gain(q2, fade));
            let norm = 1.0 / (g1 + g2).max(0.5);
            self.d[ch].push(x[ch]);
            out[ch] = (self.d[ch].read(q1 * self.win[ch][0]) * g1 + self.d[ch].read(q2 * self.win[ch][1]) * g2) * norm;
        }
        out
    }
}

struct Shift {
    h: [Hilbert; 2],
    fb: [Delay; 2],
    ph: [f64; 2],
    hz: f32,
    tune: f32,
    lc: [f32; 2],
}

impl Shift {
    fn new(sr: f32) -> Self {
        let n = (sr * 0.5) as usize;
        Shift { h: [Hilbert::default(); 2], fb: [Delay::new(n), Delay::new(n)], ph: [0.0; 2], hz: 0.0, tune: 0.0, lc: [0.0; 2] }
    }
    fn run(&mut self, p: [f32; 4], x: [f32; 2], c: &Ctx) -> [f32; 2] {
        if c.n_notes > 0 {
            if c.voiced > 0.5 && c.det_f > 40.0 {
                // shift the fundamental onto the note; the overtones stay off the grid
                self.tune = c.det_f * fold_octave(c.notes[0] / c.det_f) - c.det_f;
            }
        } else {
            self.tune = 0.0;
        }
        let target = shift_hz(p[0]) + self.tune;
        self.hz += (target - self.hz) * coef_ms(c.sr, 20.0);
        let hz_r = self.hz * (1.0 - 2.0 * p[3]);
        self.ph[0] = (self.ph[0] + self.hz as f64 / c.sr as f64).rem_euclid(1.0);
        self.ph[1] = (self.ph[1] + hz_r as f64 / c.sr as f64).rem_euclid(1.0);
        let fb = p[1] * 0.93;
        let drv = 1.0 + p[2] * 12.0;
        let lc = coef_hz(c.sr, 80.0);
        // feedback round trip: 1/32 note
        let dl = (c.sixteenth as f32 * 0.5).clamp(32.0, (self.fb[0].buf.len() - 4) as f32);
        let mut out = [0.0; 2];
        for ch in 0..2 {
            let back = self.fb[ch].read(dl);
            // loop: low cut, then saturation that never adds gain
            self.lc[ch] += (back - self.lc[ch]) * lc;
            let back = ((back - self.lc[ch]) * drv).tanh() / drv;
            let (re, im) = self.h[ch].run(x[ch] + back * fb);
            let (sn, cs) = ((self.ph[ch] as f32) * TAU).sin_cos();
            let y = re * cs - im * sn;
            self.fb[ch].push(y);
            out[ch] = y;
        }
        out
    }
}

struct Ring {
    ph: f32,
    sh: f32,
    rng: Rng,
}

impl Ring {
    fn run(&mut self, p: [f32; 4], x: [f32; 2], c: &Ctx) -> [f32; 2] {
        let fixed = ring_hz(p[0]);
        let ratio = (2.0f32).powf(((p[0] - 0.5) * 4.0).round());
        let f = if c.n_notes > 0 {
            c.notes[0] * ratio
        } else if c.det_f > 40.0 && c.voiced > 0.3 {
            // FOLLOW: glide in log space from fixed to the voice's own pitch
            (fixed.ln() * (1.0 - p[2]) + (c.det_f * ratio).ln() * p[2]).exp()
        } else {
            fixed
        };
        let prev = self.ph;
        self.ph = (self.ph + f / c.sr).fract();
        if self.ph < prev {
            self.sh = self.rng.bi();
        }
        let s = p[1] * 3.0;
        let ph = self.ph;
        let sine = (ph * TAU).sin();
        let tri = 1.0 - 4.0 * (ph - 0.5).abs();
        let sq = if ph < 0.5 { 1.0 } else { -1.0 };
        let car = if s < 1.0 {
            lerp(sine, tri, s)
        } else if s < 2.0 {
            lerp(tri, sq, s - 1.0)
        } else {
            lerp(sq, self.sh, s - 2.0)
        };
        let car = p[3] + (1.0 - p[3]) * car;
        [x[0] * car, x[1] * car]
    }
}

struct Drive {
    lp: [OnePole; 2],
    dc: [f32; 4],
    hold: [f32; 2],
    cnt: u32,
}

impl Drive {
    fn shape(v: f32, t: usize, hold: f32, take: bool) -> f32 {
        match t {
            0 => v.tanh(),
            1 => (v * 0.5).sin(),
            2 => v.tanh().abs() * 1.6 - 0.8,
            _ => {
                if take {
                    let q = 7.0;
                    (v.tanh() * q).round() / q
                } else {
                    hold
                }
            }
        }
    }

    fn run(&mut self, p: [f32; 4], x: [f32; 2], c: &Ctx) -> [f32; 2] {
        let g = (10.0f32).powf(p[0] * 42.0 / 20.0);
        let s = p[1] * 3.0;
        let t0 = (s.floor() as usize).min(3);
        let t1 = (t0 + 1).min(3);
        let fr = s - t0 as f32;
        self.cnt = self.cnt.wrapping_add(1);
        let take = self.cnt % 6 == 0;
        let tone = coef_hz(c.sr, 500.0 * (2.0f32).powf(p[2] * 5.4));
        let mut out = [0.0; 2];
        for ch in 0..2 {
            let v = x[ch] * g + p[3] * 1.5;
            let a = Self::shape(v, t0, self.hold[ch], take);
            let b = Self::shape(v, t1, self.hold[ch], take);
            let y = lerp(a, b, fr);
            if take {
                self.hold[ch] = Self::shape(v, 3, 0.0, true);
            }
            // DC blocker (the rectifier makes a lot of it)
            let d = y - self.dc[ch * 2] + 0.995 * self.dc[ch * 2 + 1];
            self.dc[ch * 2] = y;
            self.dc[ch * 2 + 1] = d;
            out[ch] = self.lp[ch].run(d, tone) * 0.4;
        }
        out
    }
}

const VOWELS: [[f32; 3]; 5] = [
    [730.0, 1090.0, 2440.0],
    [530.0, 1840.0, 2480.0],
    [270.0, 2290.0, 3010.0],
    [570.0, 840.0, 2410.0],
    [300.0, 870.0, 2240.0],
];

struct Vowel {
    f: [[Biquad; 3]; 2],
}

impl Vowel {
    fn control(&mut self, p: [f32; 4], c: &Ctx) {
        let size = (2.0f32).powf((p[1] - 0.5) * 1.4);
        let q = 3.0 + p[2] * 22.0;
        for ch in 0..2 {
            let s = (p[0] * 4.0 + if ch == 1 { p[3] * 1.5 } else { 0.0 }).min(4.0);
            let i0 = (s.floor() as usize).min(4);
            let i1 = (i0 + 1).min(4);
            let fr = s - i0 as f32;
            for k in 0..3 {
                let f = lerp(VOWELS[i0][k], VOWELS[i1][k], fr) * size;
                self.f[ch][k].set_bp(c.sr, f, q);
            }
        }
    }
    fn run(&mut self, x: [f32; 2]) -> [f32; 2] {
        let mut out = [0.0; 2];
        for ch in 0..2 {
            let f = &mut self.f[ch];
            out[ch] = (f[0].run(x[ch]) + f[1].run(x[ch]) * 0.6 + f[2].run(x[ch]) * 0.35) * 3.4;
        }
        out
    }
}

struct Comb {
    d: [[Delay; 4]; 2],
    lp: [[f32; 4]; 2],
    len: [[f32; 4]; 2],
}

impl Comb {
    fn new(sr: f32) -> Self {
        let n = (sr / 20.0) as usize + 8;
        let mk = || [Delay::new(n), Delay::new(n), Delay::new(n), Delay::new(n)];
        Comb { d: [mk(), mk()], lp: [[0.0; 4]; 2], len: [[100.0; 4]; 2] }
    }
    fn run(&mut self, p: [f32; 4], snap: bool, x: [f32; 2], c: &Ctx) -> [f32; 2] {
        let mut semis = pitch_semis(p[0]);
        if snap {
            semis = semis.round();
        }
        let r = (2.0f32).powf(semis / 12.0);
        let nv = c.n_notes.max(1);
        let det = (2.0f32).powf(p[3] * 50.0 / 1200.0);
        for v in 0..nv {
            let f = if c.n_notes > 0 { c.notes[v] } else { c.root };
            for ch in 0..2 {
                let fr = f * r * if ch == 0 { 1.0 / det } else { det };
                let target = (c.sr / fr.clamp(20.0, 8000.0)).min((self.d[0][0].buf.len() - 4) as f32);
                self.len[ch][v] += (target - self.len[ch][v]) * coef_ms(c.sr, 8.0);
            }
        }
        let fb = p[1] * 0.985;
        let damp = 1.0 - p[2] * 0.9;
        let mut out = [0.0; 2];
        for ch in 0..2 {
            let mut s = 0.0;
            for v in 0..nv {
                let back = self.d[ch][v].read(self.len[ch][v] - 1.0);
                self.lp[ch][v] += (back - self.lp[ch][v]) * damp;
                let y = x[ch] + self.lp[ch][v] * fb;
                self.d[ch][v].push(y);
                s += y;
            }
            out[ch] = s / nv as f32 * (1.0 - fb * 0.85) * 2.2;
        }
        out
    }
}

/// What a slot is doing because the whole chain misread (global ERRORS).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Misread {
    None,
    Skip,
    Loop,
    Drop,
}

pub struct Slot {
    voc: Vocoder,
    fft: FftVoc,
    fmt: FormantVoc,
    sine: SineSpeech,
    cvsd: Cvsd,
    gsm: Gsm,
    pub sing: Singer,
    talk: Talk,
    spell: Spell,
    radio: Radio,
    tbox: Talkbox,
    pitch: PitchShift,
    shift: Shift,
    ring: Ring,
    drive: Drive,
    vowel: Vowel,
    comb: Comb,
    pub read: ChainErr,
    cap: [Delay; 2],
    pub misread: Misread,
    loop_t: usize,
    loop_len: usize,
    g: [f32; 4],
    last_kind: Kind,
    xf: f32,
    pub levels: [f32; NB],
    rms: f32,
}

impl Slot {
    /// The carrier for vocoder/talk; in SELF mode the slot input, levelled.
    fn carrier(&mut self, x: [f32; 2], c: &Ctx) -> f32 {
        if c.self_carrier {
            let v = (x[0] + x[1]) * 0.5;
            self.rms += (v * v - self.rms) * coef_ms(c.sr, 80.0);
            v / self.rms.sqrt().max(0.02)
        } else {
            c.carrier
        }
    }

    pub fn new(sr: f32) -> Self {
        let n = (sr * 1.5) as usize;
        Slot {
            voc: Vocoder::new(),
            fft: FftVoc::new(),
            fmt: FormantVoc::new(),
            sine: SineSpeech::new(),
            cvsd: Cvsd::new(),
            gsm: Gsm::new(),
            sing: Singer::new(sr),
            talk: Talk::new(),
            spell: Spell::new(),
            radio: Radio::new(),
            tbox: Talkbox::new(sr),
            pitch: PitchShift::new(sr),
            shift: Shift::new(sr),
            ring: Ring { ph: 0.0, sh: 0.0, rng: Rng(0xBEEF_1234) },
            drive: Drive { lp: [OnePole::default(); 2], dc: [0.0; 4], hold: [0.0; 2], cnt: 0 },
            vowel: Vowel { f: [[Biquad::default(); 3]; 2] },
            comb: Comb::new(sr),
            read: ChainErr::new(sr),
            cap: [Delay::new(n), Delay::new(n)],
            misread: Misread::None,
            loop_t: 0,
            loop_len: 1,
            g: [1.0, 0.0, 0.0, 0.0],
            last_kind: Kind::Off,
            xf: 1.0,
            levels: [0.0; NB],
            rms: 0.0,
        }
    }

    /// Block rate work.
    pub fn control(&mut self, kind: Kind, mach: u8, p: [f32; 4], c: &Ctx) {
        match kind {
            Kind::Vocoder if VocM::from(mach) == VocM::Bank => self.voc.control(p, c),
            Kind::Vowel => self.vowel.control(p, c),
            _ => {}
        }
    }

    /// Called on every new ERRORS grid cell: a device may get skipped (dry
    /// through) or, when it is busy, drop out. Repeats happen on the whole
    /// chain (chainerr.rs).
    pub fn roll_misread(&mut self, errors: f32, idx: usize, cell: i64, seed: u64) {
        let h = hash(seed ^ (cell as u64).wrapping_mul(0x9E37) ^ (idx as u64 + 1) * 0x51ED);
        let r = (h >> 8) as f32 / (1u32 << 24) as f32;
        self.misread = if r < errors * 0.15 {
            Misread::Skip
        } else {
            Misread::None
        };
    }

    pub fn err(&self, kind: Kind) -> bool {
        self.misread != Misread::None || (kind == Kind::Read && self.read.active)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run(&mut self, kind: Kind, mach: u8, on: bool, p: [f32; 4], snap: [bool; 4], mix: f32, x: [f32; 2], c: &Ctx) -> [f32; 2] {
        if kind != self.last_kind {
            self.last_kind = kind;
            self.xf = 0.0;
        }
        let wet = match kind {
            Kind::Off => x,
            Kind::Vocoder => {
                let car = self.carrier(x, c);
                let v = match VocM::from(mach) {
                    VocM::Bank => self.voc.run(p, x, car, c, &mut self.levels),
                    VocM::Fft => {
                        let y = self.fft.run(p, x, car, c);
                        self.levels = self.fft.view;
                        y
                    }
                    VocM::Formant => {
                        let y = self.fmt.run(p, x, car, c);
                        self.levels = self.fmt.view;
                        y
                    }
                };
                [v, v]
            }
            Kind::Talk => {
                let car = self.carrier(x, c);
                let v = match TalkM::from(mach) {
                    TalkM::Spell => self.spell.run(p, x, car, c),
                    TalkM::Radio => self.radio.run(p, x, car, c),
                    TalkM::Talkbox => self.tbox.run(p, x, car, c),
                    TalkM::Clean => self.talk.run(p, x, car, c),
                };
                [v, v]
            }
            Kind::Pitch => self.pitch.run(p, snap[0], x, c),
            Kind::Shift => self.shift.run(p, x, c),
            Kind::Ring => self.ring.run(p, x, c),
            Kind::Drive => self.drive.run(p, x, c),
            Kind::Vowel => self.vowel.run(x),
            Kind::Comb => self.comb.run(p, snap[0], x, c),
            Kind::Read => self.read.process(x, c.beat, c.tempo, p[0], ErrGrid::from_v(p[1]), ReadM::from(mach), c.seed, p[2], p[3]),
            Kind::Codec => {
                let v = match CodecM::from(mach) {
                    CodecM::Sine => self.sine.run(p, x, c),
                    CodecM::Cvsd => self.cvsd.run(p, x, c),
                    CodecM::Gsm => self.gsm.run(p, x, c),
                };
                [v, v]
            }
            Kind::Singer => {
                let v = self.sing.run(p, SingM::from(mach), x, c);
                [v, v]
            }
        };
        // a short fade in when the module was just switched
        self.xf = (self.xf + 1.0 / 256.0).min(1.0);
        let mut y = [lerp(x[0], wet[0], mix * self.xf), lerp(x[1], wet[1], mix * self.xf)];

        // chain misreads: skip (dry through), loop the last bit, drop out
        for ch in 0..2 {
            self.cap[ch].push(y[ch]);
        }
        let mut lp = [0.0; 2];
        if self.misread == Misread::Loop {
            let l = self.loop_len;
            let e = self.loop_t;
            let d = (l + e - e % l) as f32;
            for ch in 0..2 {
                lp[ch] = self.cap[ch].read(d);
            }
            self.loop_t += 1;
        }
        let target = if !on {
            // switched off: the signal passes, with the same soft crossfade
            [0.0, 1.0, 0.0, 0.0]
        } else {
            match self.misread {
            Misread::None => [1.0, 0.0, 0.0, 0.0],
            Misread::Skip => [0.0, 1.0, 0.0, 0.0],
            Misread::Loop => [0.0, 0.0, 1.0, 0.0],
            Misread::Drop => [0.0, 0.0, 0.0, 1.0],
            }
        };
        let a = coef_ms(c.sr, 8.0);
        for i in 0..4 {
            self.g[i] += (target[i] - self.g[i]) * a;
        }
        for ch in 0..2 {
            y[ch] = y[ch] * self.g[0] + x[ch] * self.g[1] + lp[ch] * self.g[2];
        }
        y
    }
}

