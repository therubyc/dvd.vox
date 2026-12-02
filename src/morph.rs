//! MORPH: four snapshots A B C D on the corners of a pad. The point on the
//! pad mixes them: every device value, mod depth and mix, plus ERRORS and
//! the continuous CARRIER values. The point can sit still, or loop around
//! on a shape (circle, eight, square, wander) or along a drawn path, in time.
//!
//! What morphs: values that slide. What does not: device types, machines,
//! mod sources, switches. Those stay as the knobs have them.

use crate::engine::Settings;
use crate::modsrc::LfoRate;
use crate::{voc_range, SLOTS};
use nih_plug::prelude::Enum;
use serde::{Deserialize, Serialize};

/// values per state: 9 per slot (4 values, 4 depths, mix) + 7 globals
pub const PER_SLOT: usize = 9;
pub const SV: usize = SLOTS * PER_SLOT + 7;
pub const PATH: usize = 64;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum MorphLoop {
    #[name = "still"]
    Off,
    #[name = "circle"]
    Circle,
    #[name = "eight"]
    Eight,
    #[name = "square"]
    Square,
    #[name = "wander"]
    Wander,
    #[name = "path"]
    Path,
}

impl MorphLoop {
    pub const ALL: [MorphLoop; 6] = [MorphLoop::Off, MorphLoop::Circle, MorphLoop::Eight, MorphLoop::Square, MorphLoop::Wander, MorphLoop::Path];
    pub fn help(self) -> &'static str {
        match self {
            MorphLoop::Off => "still: the point stays where you put it",
            MorphLoop::Circle => "circle around the point, one turn per RATE",
            MorphLoop::Eight => "a figure eight around the point",
            MorphLoop::Square => "jumps corner to corner of a square, gliding",
            MorphLoop::Wander => "wanders around the point, never quite the same",
            MorphLoop::Path => "follows the path you draw on the pad (drag to draw)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Morph {
    pub states: Vec<Vec<f32>>,
    pub set: [bool; 4],
    pub path: Vec<[f32; 2]>,
}

impl Default for Morph {
    fn default() -> Self {
        Morph { states: vec![vec![0.0; SV]; 4], set: [false; 4], path: Vec::new() }
    }
}

impl Morph {
    pub fn sanitize(&mut self) {
        self.states.resize(4, vec![0.0; SV]);
        for s in self.states.iter_mut() {
            s.resize(SV, 0.0);
        }
        self.path.truncate(PATH);
    }
}

/// The same, without allocations, for the audio thread.
pub struct MorphLocal {
    pub states: [[f32; SV]; 4],
    pub set: [bool; 4],
    pub path: [[f32; 2]; PATH],
    pub path_len: usize,
}

impl Default for MorphLocal {
    fn default() -> Self {
        MorphLocal { states: [[0.0; SV]; 4], set: [false; 4], path: [[0.5; 2]; PATH], path_len: 0 }
    }
}

impl MorphLocal {
    pub fn copy_from(&mut self, m: &Morph) {
        for (d, s) in self.states.iter_mut().zip(m.states.iter()) {
            if s.len() == SV {
                d.copy_from_slice(s);
            }
        }
        self.set = m.set;
        self.path_len = m.path.len().min(PATH);
        for i in 0..self.path_len {
            self.path[i] = m.path[i];
        }
    }
}

fn range_of(lo: f32) -> f32 {
    ((lo / 240.0).ln() / (0.25f32).ln()).clamp(0.0, 1.0)
}

/// Everything that morphs, read from the settings.
pub fn capture(s: &Settings) -> Vec<f32> {
    let mut v = vec![0.0; SV];
    for (i, sl) in s.slots.iter().enumerate() {
        let o = i * PER_SLOT;
        v[o..o + 4].copy_from_slice(&sl.base);
        v[o + 4..o + 8].copy_from_slice(&sl.amt);
        v[o + 8] = sl.mix;
    }
    let g = SLOTS * PER_SLOT;
    v[g] = s.errors;
    v[g + 1] = s.detune;
    v[g + 2] = s.spin;
    v[g + 3] = s.voc.q;
    v[g + 4] = s.voc.att_ms;
    v[g + 5] = s.voc.rel_ms;
    v[g + 6] = range_of(s.voc.lo);
    v
}

fn current(s: &Settings, j: usize) -> f32 {
    let g = SLOTS * PER_SLOT;
    if j < g {
        let sl = &s.slots[j / PER_SLOT];
        let k = j % PER_SLOT;
        return match k {
            0..=3 => sl.base[k],
            4..=7 => sl.amt[k - 4],
            _ => sl.mix,
        };
    }
    match j - g {
        0 => s.errors,
        1 => s.detune,
        2 => s.spin,
        3 => s.voc.q,
        4 => s.voc.att_ms,
        5 => s.voc.rel_ms,
        _ => range_of(s.voc.lo),
    }
}

/// corner weights for a point: A top left, B top right, C bottom left, D bottom right
pub fn weights(x: f32, y: f32) -> [f32; 4] {
    let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
    [(1.0 - x) * (1.0 - y), x * (1.0 - y), (1.0 - x) * y, x * y]
}

/// Mix the stored states into the settings. Corners without a state use
/// what the knobs say now.
pub fn apply(s: &mut Settings, m: &MorphLocal, x: f32, y: f32) {
    if !m.set.iter().any(|b| *b) {
        return;
    }
    let w = weights(x, y);
    let g = SLOTS * PER_SLOT;
    let mut out = [0.0f32; SV];
    for (j, o) in out.iter_mut().enumerate() {
        let cur = current(s, j);
        // times and Q mix on a log scale
        let geo = j >= g + 3 && j <= g + 5;
        let mut acc = 0.0;
        for c in 0..4 {
            let v = if m.set[c] { m.states[c][j] } else { cur };
            acc += w[c] * if geo { v.max(1e-3).ln() } else { v };
        }
        *o = if geo { acc.exp() } else { acc };
    }
    for (i, sl) in s.slots.iter_mut().enumerate() {
        let o = i * PER_SLOT;
        sl.base.copy_from_slice(&out[o..o + 4]);
        sl.amt.copy_from_slice(&out[o + 4..o + 8]);
        sl.mix = out[o + 8];
    }
    s.errors = out[g];
    s.detune = out[g + 1];
    s.spin = out[g + 2];
    s.voc.q = out[g + 3];
    s.voc.att_ms = out[g + 4];
    s.voc.rel_ms = out[g + 5];
    let (lo, hi) = voc_range(out[g + 6]);
    s.voc.lo = lo;
    s.voc.hi = hi;
}

/// Where the point is: the knob position, or a loop around it in time.
pub fn position(lp: MorphLoop, cx: f32, cy: f32, size: f32, rate: LfoRate, beat: f64, m: &MorphLocal) -> (f32, f32) {
    let ph = (beat / rate.beats()).rem_euclid(1.0) as f32;
    let tau = std::f32::consts::TAU;
    let r = size * 0.5;
    let (dx, dy) = match lp {
        MorphLoop::Off => (0.0, 0.0),
        MorphLoop::Circle => ((ph * tau).cos() * r, (ph * tau).sin() * r),
        MorphLoop::Eight => ((ph * tau).sin() * r, (ph * tau * 2.0).sin() * r * 0.6),
        MorphLoop::Square => {
            // four corners, a quarter each, with a smooth glide between
            let q = (ph * 4.0).floor() as i32;
            let f = ph * 4.0 - q as f32;
            let g = (f * 2.5).min(1.0);
            let g = g * g * (3.0 - 2.0 * g);
            let c = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            let (a, b) = (c[q as usize % 4], c[(q as usize + 1) % 4]);
            ((a.0 + (b.0 - a.0) * g) * r, (a.1 + (b.1 - a.1) * g) * r)
        }
        MorphLoop::Wander => {
            let t = (beat / rate.beats()) as f32 * tau;
            ((t.sin() * 0.6 + (t * 0.37 + 1.3).sin() * 0.4) * r, ((t * 0.71 + 0.4).sin() * 0.6 + (t * 0.23 + 2.1).cos() * 0.4) * r)
        }
        MorphLoop::Path => {
            if m.path_len < 2 {
                (0.0, 0.0)
            } else {
                let p = ph * m.path_len as f32;
                let i = p.floor() as usize % m.path_len;
                let j = (i + 1) % m.path_len;
                let f = p - p.floor();
                let (a, b) = (m.path[i], m.path[j]);
                return ((a[0] + (b[0] - a[0]) * f).clamp(0.0, 1.0), (a[1] + (b[1] - a[1]) * f).clamp(0.0, 1.0));
            }
        }
    };
    ((cx + dx).clamp(0.0, 1.0), (cy + dy).clamp(0.0, 1.0))
}
