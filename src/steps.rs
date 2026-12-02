//! Step rows used as modulation sources (two of them), plus the shared Rate type.
//! Each row has its own length and step rate, so the two run against each other.

use serde::{Deserialize, Serialize};

pub const MAX_STEPS: usize = 16;
pub const NUM_ROWS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rate {
    Quarter,
    Eighth,
    EighthDotted,
    EighthTriplet,
    Sixteenth,
    SixteenthDotted,
    SixteenthTriplet,
    Quintuplet,
    Septuplet,
    ThirtySecond,
}

impl Rate {
    pub const ALL: [Rate; 10] = [
        Rate::Quarter,
        Rate::Eighth,
        Rate::EighthDotted,
        Rate::EighthTriplet,
        Rate::Sixteenth,
        Rate::SixteenthDotted,
        Rate::SixteenthTriplet,
        Rate::Quintuplet,
        Rate::Septuplet,
        Rate::ThirtySecond,
    ];

    pub fn beats(self) -> f64 {
        match self {
            Rate::Quarter => 1.0,
            Rate::Eighth => 0.5,
            Rate::EighthDotted => 0.75,
            Rate::EighthTriplet => 1.0 / 3.0,
            Rate::Sixteenth => 0.25,
            Rate::SixteenthDotted => 0.375,
            Rate::SixteenthTriplet => 1.0 / 6.0,
            Rate::Quintuplet => 0.2,
            Rate::Septuplet => 1.0 / 7.0,
            Rate::ThirtySecond => 0.125,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Rate::Quarter => "1/4",
            Rate::Eighth => "1/8",
            Rate::EighthDotted => "1/8.",
            Rate::EighthTriplet => "1/8t",
            Rate::Sixteenth => "1/16",
            Rate::SixteenthDotted => "1/16.",
            Rate::SixteenthTriplet => "1/16t",
            Rate::Quintuplet => "1/20",
            Rate::Septuplet => "1/28",
            Rate::ThirtySecond => "1/32",
        }
    }

    pub fn step(self, dir: i32) -> Rate {
        let i = Rate::ALL.iter().position(|r| *r == self).unwrap_or(0) as i32;
        let n = Rate::ALL.len() as i32;
        Rate::ALL[((i + dir).rem_euclid(n)) as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub len: usize,
    pub rate: Rate,
    /// -1 .. +1
    pub steps: Vec<f32>,
}

impl Row {
    pub fn new(len: usize, rate: Rate, steps: &[f32]) -> Self {
        let mut s = vec![0.0; MAX_STEPS];
        for (d, v) in s.iter_mut().zip(steps.iter()) {
            *d = *v;
        }
        Row { len, rate, steps: s }
    }

    pub fn sanitize(&mut self) {
        self.steps.resize(MAX_STEPS, 0.0);
        for s in self.steps.iter_mut() {
            *s = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
        }
        self.len = self.len.clamp(1, MAX_STEPS);
    }

    pub fn index_at(&self, beat: f64) -> usize {
        let n = (beat / self.rate.beats()).floor() as i64;
        n.rem_euclid(self.len as i64) as usize
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Steps {
    pub rows: Vec<Row>,
}

impl Default for Steps {
    fn default() -> Self {
        use Rate::*;
        Steps {
            rows: vec![
                Row::new(16, Sixteenth, &[1.0, -0.4, 0.2, -0.4, 0.6, -0.4, 0.2, -1.0, 1.0, -0.4, 0.2, -0.4, 0.6, 0.0, -0.6, 0.3]),
                Row::new(7, Eighth, &[-1.0, -0.5, 0.0, 0.5, 1.0, 0.25, -0.25]),
            ],
        }
    }
}

impl Steps {
    pub fn sanitize(&mut self) {
        let def = Steps::default();
        self.rows.truncate(NUM_ROWS);
        while self.rows.len() < NUM_ROWS {
            self.rows.push(def.rows[self.rows.len()].clone());
        }
        for r in &mut self.rows {
            r.sanitize();
        }
    }

    pub fn copy_from(&mut self, src: &Steps) {
        for (d, s) in self.rows.iter_mut().zip(src.rows.iter()) {
            d.len = s.len;
            d.rate = s.rate;
            if d.steps.len() == s.steps.len() {
                d.steps.copy_from_slice(&s.steps);
            }
        }
    }
}
