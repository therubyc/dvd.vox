//! Modulation sources: two tempo synced LFOs, an ADSR, an envelope follower.
//! (Step rows live in steps.rs; note, velocity and random come from lib.rs.)

use crate::dsp::{hash01, lerp};
use nih_plug::prelude::Enum;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Src {
    #[name = "off"]
    Off,
    #[name = "lfo1"]
    Lfo1,
    #[name = "lfo2"]
    Lfo2,
    #[name = "step1"]
    Step1,
    #[name = "step2"]
    Step2,
    #[name = "adsr"]
    Adsr,
    #[name = "follow"]
    Follow,
    #[name = "note"]
    Note,
    #[name = "velocity"]
    Vel,
    #[name = "random"]
    Rand,
    #[name = "glitch"]
    Glitch,
    #[name = "glitch jumps"]
    Jumps,
}

pub const NUM_SRC: usize = 12;

impl Src {
    pub const ALL: [Src; NUM_SRC] =
        [Src::Off, Src::Lfo1, Src::Lfo2, Src::Step1, Src::Step2, Src::Adsr, Src::Follow, Src::Note, Src::Vel, Src::Rand, Src::Glitch, Src::Jumps];

    pub fn short(self) -> &'static str {
        match self {
            Src::Off => "--",
            Src::Lfo1 => "L1",
            Src::Lfo2 => "L2",
            Src::Step1 => "S1",
            Src::Step2 => "S2",
            Src::Adsr => "EN",
            Src::Follow => "FO",
            Src::Note => "NT",
            Src::Vel => "VL",
            Src::Rand => "RN",
            Src::Glitch => "GL",
            Src::Jumps => "GJ",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Src::Off => "no modulation",
            Src::Lfo1 => "LFO 1 (tempo synced)",
            Src::Lfo2 => "LFO 2 (tempo synced)",
            Src::Step1 => "step row 1",
            Src::Step2 => "step row 2",
            Src::Adsr => "ADSR envelope, triggered by MIDI notes, voice onsets or step row 1",
            Src::Follow => "envelope follower: how loud the input is",
            Src::Note => "pitch of the last note (MIDI, or the tracked voice), C3 = 0",
            Src::Vel => "velocity of the last MIDI note",
            Src::Rand => "new random value every 1/16",
            Src::Glitch => "GLITCH: how bright the picture is under the read line",
            Src::Jumps => "GLITCH jumps: how much the picture changes under the read line (edges, broken rows)",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum LfoRate {
    #[name = "4 bar"]
    B4,
    #[name = "2 bar"]
    B2,
    #[name = "1 bar"]
    B1,
    #[name = "1/2"]
    Half,
    #[name = "1/4."]
    QuarterD,
    #[name = "1/4"]
    Quarter,
    #[name = "1/4t"]
    QuarterT,
    #[name = "1/8."]
    EighthD,
    #[name = "1/8"]
    Eighth,
    #[name = "1/8t"]
    EighthT,
    #[name = "1/16"]
    Sixteenth,
    #[name = "1/16t"]
    SixteenthT,
    #[name = "1/32"]
    ThirtySecond,
}

impl LfoRate {
    pub fn beats(self) -> f64 {
        match self {
            LfoRate::B4 => 16.0,
            LfoRate::B2 => 8.0,
            LfoRate::B1 => 4.0,
            LfoRate::Half => 2.0,
            LfoRate::QuarterD => 1.5,
            LfoRate::Quarter => 1.0,
            LfoRate::QuarterT => 2.0 / 3.0,
            LfoRate::EighthD => 0.75,
            LfoRate::Eighth => 0.5,
            LfoRate::EighthT => 1.0 / 3.0,
            LfoRate::Sixteenth => 0.25,
            LfoRate::SixteenthT => 1.0 / 6.0,
            LfoRate::ThirtySecond => 0.125,
        }
    }
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Shape {
    #[name = "sine"]
    Sine,
    #[name = "tri"]
    Tri,
    #[name = "ramp up"]
    Up,
    #[name = "ramp down"]
    Down,
    #[name = "square"]
    Square,
    #[name = "s&h"]
    Sh,
    #[name = "drift"]
    Drift,
    #[name = "misread"]
    Misread,
}

/// LFO value -1..1 at a beat position. Locked to the song position, so it
/// lands the same way on every playback. `salt` separates LFO 1 and 2.
pub fn lfo(shape: Shape, rate: LfoRate, beat: f64, salt: u64) -> f32 {
    lfo_at(shape, beat / rate.beats(), salt)
}

/// free running LFO rate: 0..1 -> 0.05 .. 20 Hz
pub fn lfo_hz(v: f32) -> f32 {
    0.05 * (400.0f32).powf(v)
}

/// The LFO at a position counted in cycles.
pub fn lfo_at(shape: Shape, pos: f64, salt: u64) -> f32 {
    let cyc = pos.floor() as i64;
    let ph = (pos - pos.floor()) as f32;
    let rnd = |c: i64| hash01((c as u64).wrapping_mul(0x9E37_79B9) ^ salt) * 2.0 - 1.0;
    match shape {
        Shape::Sine => (ph * std::f32::consts::TAU).sin(),
        Shape::Tri => 1.0 - 4.0 * (ph - 0.5).abs(),
        Shape::Up => ph * 2.0 - 1.0,
        Shape::Down => 1.0 - ph * 2.0,
        Shape::Square => {
            if ph < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        Shape::Sh => rnd(cyc),
        Shape::Drift => {
            let t = ph * ph * (3.0 - 2.0 * ph);
            lerp(rnd(cyc), rnd(cyc + 1), t)
        }
        Shape::Misread => {
            // mostly a slow ramp, but some cycles the reader loses its place:
            // it sticks to an old value or jumps somewhere else
            let h = hash01((cyc as u64) ^ salt ^ 0x5151);
            if h < 0.25 {
                rnd(cyc - 3)
            } else if h < 0.4 {
                rnd(cyc) * (ph * 8.0).floor().rem_euclid(2.0)
            } else {
                1.0 - 4.0 * (ph - 0.5).abs()
            }
        }
    }
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Trig {
    #[name = "midi"]
    Midi,
    #[name = "voice"]
    Voice,
    #[name = "step1"]
    Step1,
}

#[derive(Default)]
pub struct Adsr {
    pub v: f32,
    stage: u8, // 0 idle, 1 attack, 2 decay/sustain, 3 release
}

impl Adsr {
    pub fn gate_on(&mut self) {
        self.stage = 1;
    }
    pub fn gate_off(&mut self) {
        if self.stage != 0 {
            self.stage = 3;
        }
    }
    /// Advance by `dt` seconds. Times in ms, sustain 0..1.
    pub fn run(&mut self, dt: f32, a: f32, d: f32, s: f32, r: f32) -> f32 {
        match self.stage {
            1 => {
                self.v += dt / (a.max(0.5) * 0.001);
                if self.v >= 1.0 {
                    self.v = 1.0;
                    self.stage = 2;
                }
            }
            2 => {
                let k = 1.0 - (-dt / (d.max(1.0) * 0.001 / 4.0)).exp();
                self.v += (s - self.v) * k;
            }
            3 => {
                let k = 1.0 - (-dt / (r.max(1.0) * 0.001 / 4.0)).exp();
                self.v -= self.v * k;
                if self.v < 1e-4 {
                    self.v = 0.0;
                    self.stage = 0;
                }
            }
            _ => {}
        }
        self.v
    }
}
