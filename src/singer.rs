//! SINGER: dvd.vox makes its own voice. A small formant synthesizer (a buzz
//! through three resonances, noise for s, sh, t, k) sings English syllables
//! and words. There is no text: it picks from a word bank, seeded by the DISC.
//!
//! Where the notes come from: held MIDI notes, else the KEY root (with MELODY
//! it wanders over a pentatonic scale), in VOICE mode the pitch of your voice.
//! When a new syllable starts, the machine decides:
//!   CLOCK  on the grid, always (with MIDI: only while notes are held)
//!   VOICE  every time your voice starts a syllable; its loudness is the singer's
//!   BOTH   like VOICE, but the change waits for the next grid step

use crate::dsp::*;
use std::f32::consts::PI;
use crate::modules::Ctx;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SingM {
    Clock,
    Voice,
    Both,
}

impl SingM {
    pub const ALL: [SingM; 3] = [SingM::Clock, SingM::Voice, SingM::Both];
    pub fn from(m: u8) -> SingM {
        match m {
            1 => SingM::Voice,
            2 => SingM::Both,
            _ => SingM::Clock,
        }
    }
    pub fn index(self) -> u8 {
        self as u8
    }
    pub fn name(self) -> &'static str {
        match self {
            SingM::Clock => "CLOCK",
            SingM::Voice => "VOICE",
            SingM::Both => "BOTH",
        }
    }
    pub fn line(self) -> &'static str {
        match self {
            SingM::Clock => "sings on the grid",
            SingM::Voice => "your voice leads",
            SingM::Both => "voice, on the grid",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            SingM::Clock => "SINGER CLOCK: sings by itself, a new syllable on every grid step. MIDI notes set the pitch (then it only sings while they are held)",
            SingM::Voice => "SINGER VOICE: every syllable you sing or speak makes it sing the next one, as loud as you are, on your pitch or the MIDI notes",
            SingM::Both => "SINGER BOTH: your voice starts the syllables, but each one waits for the next grid step",
        }
    }
    pub const PARAMS: [&'static str; 4] = ["WORDS", "GRID", "MELODY", "ROBOT"];
    pub fn param_help(i: usize) -> &'static str {
        match i {
            0 => "what it sings: open vowels .. syllables (da, ba, loo) .. English words",
            1 => "how long a syllable is: 1/2, 1/4, 1/8 or 1/16",
            2 => "without MIDI: stays on the root .. wanders over a pentatonic scale",
            3 => "human (glides, vibrato) .. robot (steps, straight pitch, hard buzz)",
            _ => "",
        }
    }
    pub const DEFAULTS: [f32; 4] = [0.75, 0.66, 0.4, 0.6];
    pub fn show(i: usize, v: f32) -> String {
        match i {
            0 => ["vowels", "syllables", "words"][bank_of(v)].to_string(),
            1 => ["1/2", "1/4", "1/8", "1/16"][grid_of(v)].to_string(),
            _ => format!("{:.0}%", v * 100.0),
        }
    }
}

pub fn bank_of(v: f32) -> usize {
    ((v * 3.0) as usize).min(2)
}
pub fn grid_of(v: f32) -> usize {
    ((v * 4.0) as usize).min(3)
}
fn grid_beats(v: f32) -> f64 {
    [2.0, 1.0, 0.5, 0.25][grid_of(v)]
}

// ------------------------------------------------------------------ phonemes

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cls {
    Vowel,
    /// m n l r w y: voiced, formant-like
    Sonor,
    /// b d g p t k: closure, then a burst
    Stop,
    /// s sh f z v h: noise
    Fric,
}

#[derive(Clone, Copy, Debug)]
struct Ph {
    cls: Cls,
    f: [f32; 3],
    /// buzz level
    voice: f32,
    /// noise through its own band (fricative) .. or through the formants (h)
    noise: f32,
    nf: f32,
    asp: bool,
}

const fn v(f1: f32, f2: f32, f3: f32) -> Ph {
    Ph { cls: Cls::Vowel, f: [f1, f2, f3], voice: 1.0, noise: 0.0, nf: 0.0, asp: false }
}
const fn so(f1: f32, f2: f32, f3: f32, voice: f32) -> Ph {
    Ph { cls: Cls::Sonor, f: [f1, f2, f3], voice, noise: 0.0, nf: 0.0, asp: false }
}
const fn st(f2: f32, burst: f32, voiced: bool) -> Ph {
    Ph { cls: Cls::Stop, f: [250.0, f2, 2600.0], voice: if voiced { 1.0 } else { 0.0 }, noise: 1.0, nf: burst, asp: false }
}
const fn fr(nf: f32, noise: f32, voice: f32) -> Ph {
    Ph { cls: Cls::Fric, f: [300.0, 1500.0, 2500.0], voice, noise, nf, asp: false }
}

/// A phoneme by its ARPAbet-like name.
fn ph(name: &str) -> Ph {
    match name {
        "AA" => v(730.0, 1090.0, 2440.0),
        "AE" => v(660.0, 1720.0, 2410.0),
        "AH" => v(640.0, 1190.0, 2390.0),
        "EH" => v(530.0, 1840.0, 2480.0),
        "ER" => v(490.0, 1350.0, 1690.0),
        "IH" => v(390.0, 1990.0, 2550.0),
        "IY" => v(270.0, 2290.0, 3010.0),
        "OW" => v(570.0, 840.0, 2410.0),
        "UW" => v(300.0, 870.0, 2240.0),
        "UH" => v(440.0, 1020.0, 2240.0),
        "M" => so(280.0, 1000.0, 2200.0, 0.45),
        "N" => so(280.0, 1700.0, 2600.0, 0.45),
        "L" => so(360.0, 1300.0, 2700.0, 0.7),
        "R" => so(420.0, 1300.0, 1600.0, 0.7),
        "W" => so(300.0, 610.0, 2200.0, 0.7),
        "Y" => so(260.0, 2070.0, 3020.0, 0.7),
        "B" => st(1100.0, 900.0, true),
        "D" => st(1700.0, 3500.0, true),
        "G" => st(2000.0, 2200.0, true),
        "P" => st(1100.0, 900.0, false),
        "T" => st(1700.0, 4500.0, false),
        "K" => st(2000.0, 2200.0, false),
        "S" => fr(6500.0, 0.55, 0.0),
        "Z" => fr(6500.0, 0.4, 0.5),
        "SH" => fr(3000.0, 0.6, 0.0),
        "F" => fr(5000.0, 0.25, 0.0),
        "V" => fr(5000.0, 0.15, 0.6),
        "H" => Ph { cls: Cls::Fric, f: [600.0, 1500.0, 2500.0], voice: 0.0, noise: 0.5, nf: 0.0, asp: true },
        _ => v(640.0, 1190.0, 2390.0),
    }
}

/// a syllable: what the window shows, then its phonemes
type Syl = (&'static str, &'static str);
type Word = &'static [Syl];

const VOWELS: &[Word] = &[&[("AH", "AA")], &[("OH", "OW")], &[("OO", "UW")], &[("EE", "IY")], &[("EH", "EH")], &[("AE", "AE")], &[("ER", "ER")]];

const SYLLABLES: &[Word] = &[
    &[("DA", "D AA")],
    &[("BA", "B AA")],
    &[("DOO", "D UW")],
    &[("BOW", "B OW")],
    &[("NA", "N AA")],
    &[("LA", "L AA")],
    &[("LOO", "L UW")],
    &[("MA", "M AA")],
    &[("WOH", "W OW")],
    &[("YEH", "Y EH")],
    &[("DEE", "D IY")],
    &[("TA", "T AA")],
    &[("KEE", "K IY")],
    &[("SHA", "SH AA")],
    &[("HA", "H AA")],
    &[("NEE", "N IY")],
];

const WORDS: &[Word] = &[
    &[("DEE", "D IY"), ("VEE", "V IY"), ("DEE", "D IY")],
    &[("RO", "R OW"), ("BOT", "B AA T")],
    &[("LOVE", "L AH V")],
    &[("DANCE", "D AE N S")],
    &[("YEAH", "Y EH AH")],
    &[("NOW", "N AA UW")],
    &[("GO", "G OW")],
    &[("BA", "B EH IY"), ("BY", "B IY")],
    &[("MOVE", "M UW V")],
    &[("TALK", "T AA K")],
    &[("FEEL", "F IY L")],
    &[("READ", "R IY D")],
    &[("DISC", "D IH S K")],
    &[("ER", "EH"), ("ROR", "R ER")],
    &[("LA", "L EH IY"), ("SER", "Z ER")],
    &[("SPIN", "S P IH N")],
    &[("MU", "M Y UW"), ("SIC", "Z IH K")],
    &[("ONE", "W AH N")],
    &[("TWO", "T UW")],
    &[("NO", "N OW")],
    &[("SO", "S OW")],
    &[("HEAR", "H IY R")],
    &[("ME", "M IY")],
    &[("SHINE", "SH AA IY N")],
];

pub fn bank(i: usize) -> &'static [Word] {
    match i {
        0 => VOWELS,
        1 => SYLLABLES,
        _ => WORDS,
    }
}

/// The text of a syllable for the window.
pub fn syl_text(b: usize, w: usize, s: usize) -> &'static str {
    let bk = bank(b.min(2));
    bk.get(w).and_then(|wd| wd.get(s)).map(|x| x.0).unwrap_or("")
}

// ------------------------------------------------------------------ filters

/// A state variable filter (TPT), bandpass normalised to 0 dB at the peak.
#[derive(Clone, Copy, Default)]
struct Svf {
    ic1: f32,
    ic2: f32,
    g: f32,
    k: f32,
}

impl Svf {
    fn set(&mut self, sr: f32, f: f32, q: f32) {
        self.g = (PI * (f / sr).clamp(0.0005, 0.45)).tan();
        self.k = 1.0 / q.max(0.3);
    }
    fn bp(&mut self, x: f32) -> f32 {
        let (g, k) = (self.g, self.k);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + g * a1 * v3;
        let v2 = self.ic2 + g * v1;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        v1 * k
    }
}

// ------------------------------------------------------------------ the singer

const MAXP: usize = 8;

pub struct Singer {
    sr: f32,
    rng: Rng,
    // what is sung
    bank: usize,
    word: usize,
    syl: usize,
    count: u64,
    plist: [Ph; MAXP],
    pstart: [usize; MAXP],
    np: usize,
    syl_len: usize,
    syl_t: usize,
    pub active: bool,
    // grid and voice
    cell: i64,
    env_f: f32,
    env_s: f32,
    gate: bool,
    since: usize,
    pending: bool,
    midi_seen: bool,
    // pitch
    f0: f32,
    target_f0: f32,
    note_off: f32,
    phase: f32,
    vib: f32,
    // sound
    fcur: [f32; 3],
    vcur: f32,
    ncur: f32,
    nfcur: f32,
    amp: f32,
    burst: f32,
    burst_idx: usize,
    asp_now: bool,
    form: [Svf; 3],
    fric: Svf,
    tilt: f32,
    ctl: usize,
    /// for the window: bank, word, syllable, and 1 << 31 while it sings
    pub view: u32,
    /// current formants for the window
    pub fview: [f32; 3],
}

impl Singer {
    pub fn new(sr: f32) -> Self {
        let a = ph("AH");
        Singer {
            sr,
            rng: Rng(0x5157_1234),
            bank: 2,
            word: 0,
            syl: 0,
            count: 0,
            plist: [a; MAXP],
            pstart: [0; MAXP],
            np: 1,
            syl_len: 1,
            syl_t: usize::MAX / 2,
            active: false,
            cell: i64::MIN,
            env_f: 0.0,
            env_s: 0.0,
            gate: false,
            since: 0,
            pending: false,
            midi_seen: false,
            f0: 130.0,
            target_f0: 130.0,
            note_off: 0.0,
            phase: 0.0,
            vib: 0.0,
            fcur: a.f,
            vcur: 0.0,
            ncur: 0.0,
            nfcur: 3000.0,
            amp: 0.0,
            burst: 0.0,
            burst_idx: usize::MAX,
            asp_now: false,
            form: [Svf::default(); 3],
            fric: Svf::default(),
            tilt: 0.0,
            ctl: 0,
            view: 0,
            fview: a.f,
        }
    }

    /// Start the next syllable (next of the word, or a new word).
    fn next_syllable(&mut self, p: [f32; 4], len: usize, seed: u64) {
        let b = bank_of(p[0]);
        let words = bank(b);
        let h = |k: u64| hash01(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ self.count.wrapping_mul(0xD1B5_4A32_D192_ED03) ^ k);
        if b != self.bank || self.word >= words.len() || self.syl + 1 >= words[self.word].len() {
            self.bank = b;
            self.word = (h(1) * words.len() as f32) as usize % words.len();
            self.syl = 0;
        } else {
            self.syl += 1;
        }
        // melody: a step on a pentatonic scale, held for the syllable
        const PENTA: [f32; 6] = [0.0, 2.0, 4.0, 7.0, 9.0, 12.0];
        self.note_off = if h(2) < p[2] { PENTA[(h(3) * 6.0) as usize % 6] - if h(4) < 0.3 { 12.0 } else { 0.0 } } else { 0.0 };
        self.count += 1;
        // lay out the phonemes over the syllable
        let s = words[self.word][self.syl].1;
        let mut list = [ph("AH"); MAXP];
        let mut n = 0;
        for name in s.split(' ') {
            if n < MAXP {
                list[n] = ph(name);
                n += 1;
            }
        }
        let ms = |m: f32| (m * 0.001 * self.sr) as usize;
        let dur = |x: &Ph| match x.cls {
            Cls::Stop => ms(55.0),
            Cls::Fric => ms(if x.asp { 50.0 } else { 85.0 }),
            Cls::Sonor => ms(55.0),
            Cls::Vowel => 0,
        };
        let first_v = list[..n].iter().position(|x| x.cls == Cls::Vowel).unwrap_or(0);
        let last_v = list[..n].iter().rposition(|x| x.cls == Cls::Vowel).unwrap_or(n - 1);
        let onset: usize = list[..first_v].iter().map(&dur).sum();
        let coda: usize = list[last_v + 1..n].iter().map(&dur).sum();
        // the vowels get what is left, at least 40 ms; short grids squeeze the consonants
        let sq = if onset + coda + ms(40.0) > len { len as f32 / (onset + coda + ms(40.0)) as f32 } else { 1.0 };
        let nv = last_v + 1 - first_v;
        let vlen = (len as f32 * 0.88 - (onset + coda) as f32 * sq).max(ms(40.0) as f32 * sq) / nv as f32;
        let mut t = 0usize;
        for i in 0..n {
            self.pstart[i] = t;
            let d = if list[i].cls == Cls::Vowel { vlen } else { dur(&list[i]) as f32 * sq };
            t += d as usize;
        }
        self.plist = list;
        self.np = n;
        self.syl_len = len.max(t + ms(10.0));
        self.syl_t = 0;
        self.burst_idx = usize::MAX;
        self.active = true;
        self.view = (1 << 31) | ((self.bank as u32) << 16) | ((self.word as u32) << 8) | self.syl as u32;
    }

    pub fn run(&mut self, p: [f32; 4], m: SingM, x: [f32; 2], c: &Ctx) -> f32 {
        let sr = self.sr;
        let mono = (x[0] + x[1]) * 0.5;
        if c.n_notes > 0 {
            self.midi_seen = true;
        }
        // the voice: a fast and a slow follower
        let a = mono.abs();
        let kf = if a > self.env_f { 1.0 - (-1.0 / (0.004 * sr)).exp() } else { 1.0 - (-1.0 / (0.05 * sr)).exp() };
        self.env_f += (a - self.env_f) * kf;
        self.env_s += (self.env_f - self.env_s) * (1.0 - (-1.0 / (0.15 * sr)).exp());
        let beat_len = 60.0 / c.tempo.max(30.0) * sr as f64;
        let gb = grid_beats(p[1]);
        let len = (gb * beat_len) as usize;
        let cell = (c.beat / gb).floor() as i64;
        let new_cell = cell != self.cell;
        self.cell = cell;
        self.since += 1;

        // when does a new syllable start
        let mut start = false;
        match m {
            SingM::Clock => {
                let may = !self.midi_seen || c.n_notes > 0;
                if new_cell && may {
                    start = true;
                }
            }
            SingM::Voice | SingM::Both => {
                let on = self.env_f > 0.012 && (self.env_f > self.env_s * 1.5 || !self.gate);
                let min_gap = (0.09 * sr) as usize;
                if on && !self.gate && self.since > min_gap {
                    self.pending = true;
                } else if self.gate && self.env_f > self.env_s * 1.8 && self.since > (len / 2).max(min_gap) {
                    // a new syllable inside running speech
                    self.pending = true;
                }
                self.gate = if self.gate { self.env_f > 0.006 } else { self.env_f > 0.012 };
                if self.pending && (m == SingM::Voice || new_cell) {
                    start = true;
                    self.pending = false;
                }
            }
        }
        if start {
            self.since = 0;
            self.next_syllable(p, len.max(64), c.seed);
        }

        // pitch: MIDI, else your voice (VOICE/BOTH), else the root and the melody
        let robot = p[3];
        let f = if c.n_notes > 0 {
            c.notes[0]
        } else if m != SingM::Clock && c.voiced > 0.5 && c.det_f > 60.0 {
            mtof(ftom(c.det_f).round())
        } else {
            c.root * (2.0f32).powf(self.note_off / 12.0)
        };
        self.target_f0 = f.clamp(50.0, 1200.0);

        // control rate: phoneme targets, glides, filters
        if self.ctl == 0 {
            let dt = 32.0 / sr;
            let t = self.syl_t;
            let mut i = 0;
            while i + 1 < self.np && t >= self.pstart[i + 1] {
                i += 1;
            }
            let cur = self.plist[i];
            let ended = self.syl_t >= self.syl_len || !self.active;
            // consonants: a stop is a closure, then a burst into the next sound
            let (mut vt, mut nt, mut nf, mut ft) = (cur.voice, 0.0, cur.nf, cur.f);
            match cur.cls {
                Cls::Stop => {
                    let into = t - self.pstart[i];
                    let close = (0.035 * sr) as usize;
                    vt = if cur.voice > 0.0 { 0.12 } else { 0.0 };
                    if into >= close {
                        nt = 0.0;
                        if self.burst_idx != i {
                            self.burst = 1.0;
                            self.burst_idx = i;
                            self.nfcur = cur.nf;
                        }
                        // aspiration on p t k
                        if cur.voice == 0.0 {
                            nt = 0.25;
                        }
                    }
                    if let Some(nx) = self.plist[..self.np].get(i + 1) {
                        ft = [cur.f[0], (cur.f[1] + nx.f[1]) * 0.5, nx.f[2]];
                    }
                }
                Cls::Fric => {
                    nt = cur.noise;
                    if cur.asp {
                        if let Some(nx) = self.plist[..self.np].get(i + 1) {
                            ft = nx.f;
                        }
                    }
                }
                _ => {}
            }
            if ended {
                vt = 0.0;
                nt = 0.0;
            }
            self.asp_now = cur.asp && !ended;
            if nf <= 0.0 || cur.cls == Cls::Stop {
                nf = self.nfcur;
            }
            // human glides (25 ms), the robot steps (3 ms) and snaps to a grid
            let glide = 0.003 + 0.022 * (1.0 - robot);
            let k = 1.0 - (-dt / glide).exp();
            for j in 0..3 {
                let tgt = if robot > 0.5 { (ft[j] / 80.0).round() * 80.0 } else { ft[j] };
                self.fcur[j] += (tgt - self.fcur[j]) * k;
            }
            let ka = 1.0 - (-dt / 0.008).exp();
            self.vcur += (vt - self.vcur) * ka;
            self.ncur += (nt - self.ncur) * ka;
            self.nfcur = nf;
            let bw = [70.0, 90.0, 130.0];
            let sharp = 1.0 + robot * 0.8;
            for j in 0..3 {
                self.form[j].set(sr, self.fcur[j], self.fcur[j] / bw[j] * sharp);
            }
            self.fric.set(sr, self.nfcur, 1.6);
            self.fview = self.fcur;
            if ended && self.vcur < 0.01 {
                self.active = false;
                self.view &= !(1 << 31);
            }
        }
        self.ctl = (self.ctl + 1) % 32;
        self.syl_t = self.syl_t.saturating_add(1);

        // amplitude: in VOICE modes it follows you
        let amp_t = match m {
            SingM::Clock => 1.0,
            _ => (self.env_f / 0.08).min(1.3),
        };
        self.amp += (amp_t - self.amp) * (1.0 - (-1.0 / (0.01 * sr)).exp());

        // pitch glide and vibrato (human only)
        let pg = 0.001 + 0.04 * (1.0 - robot);
        self.f0 += (self.target_f0 - self.f0) * (1.0 - (-1.0 / (pg * sr)).exp());
        self.vib += 5.3 / sr;
        if self.vib > 1.0 {
            self.vib -= 1.0;
        }
        let vdepth = (1.0 - robot) * 0.012 * ((self.syl_t as f32 / sr - 0.15) * 4.0).clamp(0.0, 1.0);
        let fnow = self.f0 * (1.0 + vdepth * (TAU * self.vib).sin());

        // the buzz: a band-limited saw, the robot pushes it towards a pulse
        let dtp = fnow / sr;
        self.phase += dtp;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        let blep = |t: f32, dt: f32| {
            if t < dt {
                let t = t / dt;
                t + t - t * t - 1.0
            } else if t > 1.0 - dt {
                let t = (t - 1.0) / dt;
                t * t + t + t + 1.0
            } else {
                0.0
            }
        };
        let saw = 2.0 * self.phase - 1.0 - blep(self.phase, dtp);
        let p2 = (self.phase + 0.5).fract();
        let sq = saw - (2.0 * p2 - 1.0 - blep(p2, dtp));
        let src = lerp(saw, sq * 0.8, robot * 0.6);
        // a gentle glottal tilt
        self.tilt += (src - self.tilt) * 0.35;
        let noise = self.rng.bi();
        let b = self.burst;
        self.burst *= 1.0 - 1.0 / (0.012 * sr);
        // h (and the breath after p t k) goes through the mouth, s sh f through their own band
        let (asp, fr) = if self.asp_now { (self.ncur, 0.0) } else { (self.ncur * 0.3, self.ncur) };
        let exc = self.tilt * self.vcur + noise * (asp + b * 0.3);
        let y1 = self.form[0].bp(exc);
        let y2 = self.form[1].bp(exc);
        let y3 = self.form[2].bp(exc);
        let fric = self.fric.bp(noise) * (fr + b * 0.8);
        let out = (y1 * 1.0 + y2 * 0.55 + y3 * 0.3) * 0.5 + fric * 0.35;
        out * self.amp
    }
}
