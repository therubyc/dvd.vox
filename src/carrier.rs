//! The carrier: a small polyphonic synth played by MIDI (or by the tracked
//! voice), noise, or the sidechain. Used by VOCODER and TALK.

use crate::dsp::*;
use nih_plug::prelude::Enum;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum CarMode {
    #[name = "midi"]
    Midi,
    #[name = "voice"]
    Track,
    #[name = "side"]
    Side,
    #[name = "self"]
    SelfMod,
}

impl CarMode {
    pub const ALL: [CarMode; 4] = [CarMode::Midi, CarMode::Track, CarMode::Side, CarMode::SelfMod];
    pub fn label(self) -> &'static str {
        match self {
            CarMode::Midi => "midi",
            CarMode::Track => "voice",
            CarMode::Side => "side",
            CarMode::SelfMod => "self",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            CarMode::Midi => "who plays the carrier: your MIDI notes (route a MIDI track to dvd.vox)",
            CarMode::Track => "who plays the carrier: your own voice, snapped to KEY/SCALE. robot without MIDI",
            CarMode::Side => "the sidechain input is the carrier (a synth on another track)",
            CarMode::SelfMod => "the voice is its own carrier: the vocoder turns into a strange filter bank",
        }
    }
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Wave {
    #[name = "saw"]
    Saw,
    #[name = "square"]
    Square,
    #[name = "choir"]
    Choir,
    #[name = "buzz"]
    Buzz,
    #[name = "efm"]
    Efm,
    #[name = "noise"]
    Noise,
}

impl Wave {
    pub const ALL: [Wave; 6] = [Wave::Saw, Wave::Square, Wave::Choir, Wave::Buzz, Wave::Efm, Wave::Noise];
    pub fn label(self) -> &'static str {
        match self {
            Wave::Saw => "saw",
            Wave::Square => "sqr",
            Wave::Choir => "choir",
            Wave::Buzz => "buzz",
            Wave::Efm => "efm",
            Wave::Noise => "noise",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            Wave::Saw => "saw: bright, all harmonics, the classic vocoder carrier",
            Wave::Square => "square: hollow, odd harmonics",
            Wave::Choir => "three detuned saws: wide ensemble",
            Wave::Buzz => "very narrow pulse: buzzy, like an old toy speech chip",
            Wave::Efm => "the disc's own bitstream: pit and land runs (3T..11T) at the note's pitch. DETUNE rescrambles it",
            Wave::Noise => "noise: whisper, wind, broken radio",
        }
    }
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Scale {
    #[name = "chromatic"]
    Chromatic,
    #[name = "minor"]
    Minor,
    #[name = "major"]
    Major,
    #[name = "dorian"]
    Dorian,
    #[name = "phrygian"]
    Phrygian,
    #[name = "minor pent"]
    Pent,
    #[name = "root+5th"]
    Fifth,
    #[name = "root"]
    Root,
}

impl Scale {
    pub fn mask(self) -> u16 {
        // bit n = semitone n above the root is allowed
        match self {
            Scale::Chromatic => 0xFFF,
            Scale::Minor => 0b0101_1010_1101,
            Scale::Major => 0b1010_1011_0101,
            Scale::Dorian => 0b0110_1010_1101,
            Scale::Phrygian => 0b0101_1010_1011,
            Scale::Pent => 0b0100_1010_1001,
            Scale::Fifth => 0b0000_1000_0001,
            Scale::Root => 0b0000_0000_0001,
        }
    }

    /// Nearest allowed MIDI note for a (fractional) MIDI pitch.
    pub fn snap(self, root: i32, m: f32) -> f32 {
        let mask = self.mask();
        let base = m.round() as i32;
        let mut best = base;
        let mut bd = f32::MAX;
        for off in -7..=7 {
            let n = base + off;
            let deg = (n - root).rem_euclid(12);
            if mask & (1 << deg) != 0 {
                let d = (n as f32 - m).abs();
                if d < bd {
                    bd = d;
                    best = n;
                }
            }
        }
        best as f32
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    note: i32,
    freq: f32,
    target: f32,
    ph: [f32; 3],
    env: f32,
    gate: bool,
    active: bool,
    age: u64,
    /// seconds since the note started (spin-up wobble)
    t: f32,
    /// EFM: run boundaries of one period (fractions), count, periods left
    runs: [f32; 16],
    n_runs: usize,
    keep: u32,
}

pub struct Synth {
    voices: [Voice; 8],
    clock: u64,
    last_freq: f32,
    rng: Rng,
    drift: f32,
    /// 0..1, set from the SPIN parameter before notes arrive
    pub spin: f32,
    dc: f32,
}

impl Default for Synth {
    fn default() -> Self {
        Synth { voices: [Voice::default(); 8], clock: 0, last_freq: 220.0, rng: Rng(0x0BAD_5EED), drift: 0.0, spin: 0.0, dc: 0.0 }
    }
}

impl Synth {
    pub fn note_on(&mut self, note: i32) {
        self.clock += 1;
        let f = mtof(note as f32);
        // reuse the voice of the same note, else a free one, else the oldest
        let idx = self
            .voices
            .iter()
            .position(|v| v.active && v.note == note)
            .or_else(|| self.voices.iter().position(|v| !v.active))
            .unwrap_or_else(|| {
                let mut o = 0;
                for i in 1..8 {
                    if self.voices[i].age < self.voices[o].age {
                        o = i;
                    }
                }
                o
            });
        let spin = self.spin;
        let v = &mut self.voices[idx];
        if !v.active {
            v.freq = self.last_freq;
            v.env = 0.0;
        }
        v.t = 0.0;
        if spin > 0.0 {
            // the drive spins up: the note starts far below and climbs
            v.freq = f * (2.0f32).powf(-spin * 3.0);
        }
        v.note = note;
        v.target = f;
        v.gate = true;
        v.active = true;
        v.age = self.clock;
        self.last_freq = f;
    }

    pub fn note_off(&mut self, note: i32) {
        for v in self.voices.iter_mut() {
            if v.active && v.note == note {
                v.gate = false;
            }
        }
    }

    pub fn all_off(&mut self) {
        for v in self.voices.iter_mut() {
            v.gate = false;
        }
    }

    /// Track mode: voice 0 follows a frequency; `on` gates it.
    pub fn follow(&mut self, f: f32, on: bool) {
        let v = &mut self.voices[0];
        if on && f > 20.0 {
            if !v.active {
                v.freq = f;
                v.env = 0.0;
            }
            v.target = f;
            v.gate = true;
            v.active = true;
        } else {
            v.gate = false;
        }
        for v in self.voices.iter_mut().skip(1) {
            v.gate = false;
        }
    }

    pub fn reset(&mut self) {
        for v in self.voices.iter_mut() {
            *v = Voice::default();
        }
    }

    /// One sample, roughly unit power.
    pub fn run(&mut self, sr: f32, wave: Wave, oct: f32, detune: f32, glide: f32, retro: bool) -> f32 {
        let att = coef_ms(sr, 3.0);
        let rel = coef_ms(sr, 40.0);
        self.drift += (self.rng.bi() * 0.5 - self.drift) * 0.0002;
        let drift = if retro { 1.0 + self.drift * 0.012 } else { 1.0 };
        let noise = self.rng.bi() * 1.73;
        let cents = if wave == Wave::Choir { (0.25 + detune * 0.75) * 30.0 } else { detune * 14.0 };
        let dm = [1.0, (2.0f32).powf(cents / 1200.0), (2.0f32).powf(-cents / 1200.0)];
        let w3 = match wave {
            Wave::Choir => 1.0,
            Wave::Efm | Wave::Noise => 0.0,
            _ => detune,
        };
        let (width, norm) = match wave {
            Wave::Saw | Wave::Choir => (0.5, 1.7),
            Wave::Square => (0.5, 1.0),
            Wave::Buzz => (0.06, 2.6),
            Wave::Efm => (0.5, 1.0),
            Wave::Noise => (0.5, 1.0),
        };
        let spin = self.spin;
        let spin_k = if spin > 0.0 { coef_ms(sr, 60.0 + spin * 900.0) } else { glide };
        let dt_s = 1.0 / sr;
        let mut s = 0.0;
        let mut n = 0.0;
        for vi in 0..self.voices.len() {
            let v = &mut self.voices[vi];
            if !v.active {
                continue;
            }
            // glide (or spin-up) in log space
            v.freq *= (v.target / v.freq.max(1.0)).powf(spin_k);
            v.t += dt_s;
            v.env += ((if v.gate { 1.0 } else { 0.0 }) - v.env) * if v.gate { att } else { rel };
            if !v.gate && v.env < 1e-4 {
                v.active = false;
                continue;
            }
            let mut f = v.freq * oct * drift;
            if spin > 0.0 {
                // servo hunting while the spindle locks
                f *= 1.0 + spin * 0.03 * (TAU * 5.5 * v.t).sin() * (-v.t * 2.5).exp();
            }
            if wave == Wave::Noise {
                s += noise * v.env;
                n += v.env * v.env;
                continue;
            }
            let mut o = 0.0;
            for k in 0..3 {
                let wk = if k == 0 { 1.0 } else { w3 };
                if wk <= 0.0 {
                    continue;
                }
                let dt = (f * dm[k] / sr).min(0.45);
                v.ph[k] += dt;
                let wrapped = v.ph[k] >= 1.0;
                if wrapped {
                    v.ph[k] -= 1.0;
                }
                let ph = v.ph[k];
                let x = if wave == Wave::Efm {
                    if wrapped || v.n_runs == 0 {
                        if v.keep == 0 || v.n_runs == 0 {
                            // a new stretch of the disc: pit/land runs of 3T..11T
                            let mut lens = [0u32; 16];
                            let mut total = 0;
                            let mut cnt = 0;
                            while total < 32 && cnt < 16 {
                                let l = 3 + self.rng.next() % 9;
                                lens[cnt] = l;
                                total += l;
                                cnt += 1;
                            }
                            let mut acc = 0;
                            for i in 0..cnt {
                                acc += lens[i];
                                v.runs[i] = acc as f32 / total as f32;
                            }
                            v.n_runs = cnt;
                            v.keep = (1.0 + (1.0 - detune) * (1.0 - detune) * 200.0) as u32;
                        }
                        v.keep = v.keep.saturating_sub(1);
                    }
                    let mut i = 0;
                    while i + 1 < v.n_runs && ph >= v.runs[i] {
                        i += 1;
                    }
                    if i % 2 == 0 {
                        1.0
                    } else {
                        -1.0
                    }
                } else {
                    // retro: naive waveforms, they alias like cheap old hardware
                    match (wave, retro) {
                        (Wave::Saw | Wave::Choir, false) => saw(ph, dt),
                        (Wave::Saw | Wave::Choir, true) => 2.0 * ph - 1.0,
                        (_, false) => pulse(ph, dt, width),
                        (_, true) => (if ph < width { 1.0 } else { -1.0 }) - (2.0 * width - 1.0),
                    }
                };
                o += x * wk;
            }
            s += o / (1.0 + 2.0 * w3 * w3).sqrt() * v.env;
            n += v.env * v.env;
        }
        let y = s * norm / n.max(1.0).sqrt();
        if wave == Wave::Efm {
            // the runs are not DC free
            self.dc += (y - self.dc) * 0.002;
            y - self.dc
        } else {
            y
        }
    }

    pub fn active(&self) -> bool {
        self.voices.iter().any(|v| v.active)
    }
}
