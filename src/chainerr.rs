//! ERRORS: the whole chain reads like a scratched disc.
//!
//! On a grid (1/4, 1/8, 1/16) the dice decide if this cell goes wrong. A hit
//! takes fresh audio from that moment and plays pieces of it again in time,
//! with one gesture over the event. The MODE decides which gestures can come:
//! STUTTER (repeats, rolls, fades), GLITCH (stretch, freeze, reverse),
//! SCRATCH (the audio pushed back and forth like a record or a CD scrub),
//! SKIP (the laser jumps back a turn and sticks), or MIX (all of them).
//! There are no gaps and no hard cuts: every slice crossfades into the next
//! one (equal power), and the event crossfades with the live signal.
//! How it behaves: a fresh capture per
//! trigger, slices that are clock fractions, fades that scale with the slice,
//! and random values drawn once per trigger and held. On 1/16 the hits come in
//! bursts of 2..4 cells, because a single 1/16 is too short to hear.

use crate::dsp::*;
use nih_plug::prelude::Enum;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum ErrGrid {
    #[name = "1/4"]
    Quarter,
    #[name = "1/8"]
    Eighth,
    #[name = "1/16"]
    Sixteenth,
}

impl ErrGrid {
    pub fn beats(self) -> f64 {
        match self {
            ErrGrid::Quarter => 1.0,
            ErrGrid::Eighth => 0.5,
            ErrGrid::Sixteenth => 0.25,
        }
    }
    pub fn from_v(v: f32) -> ErrGrid {
        if v < 0.333 {
            ErrGrid::Quarter
        } else if v < 0.667 {
            ErrGrid::Eighth
        } else {
            ErrGrid::Sixteenth
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ErrGrid::Quarter => "1/4",
            ErrGrid::Eighth => "1/8",
            ErrGrid::Sixteenth => "1/16",
        }
    }
}

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum ErrMode {
    #[name = "mix"]
    Mix,
    #[name = "stutter"]
    Stutter,
    #[name = "glitch"]
    Glitch,
    #[name = "scratch"]
    Scratch,
    #[name = "skip"]
    Skip,
}

impl ErrMode {
    pub const ALL: [ErrMode; 5] = [ErrMode::Mix, ErrMode::Stutter, ErrMode::Glitch, ErrMode::Scratch, ErrMode::Skip];
    pub fn label(self) -> &'static str {
        match self {
            ErrMode::Mix => "mix",
            ErrMode::Stutter => "stutter",
            ErrMode::Glitch => "glitch",
            ErrMode::Scratch => "scratch",
            ErrMode::Skip => "skip",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            ErrMode::Mix => "MIX: every kind of misread can happen",
            ErrMode::Stutter => "STUTTER: repeats in time, rolls that get faster, repeats that fade",
            ErrMode::Glitch => "GLITCH: the sound smeared, stretched, frozen into a tone, or played backwards",
            ErrMode::Scratch => "SCRATCH: the audio pushed back and forth like a record or a CD scrub",
            ErrMode::Skip => "SKIP: the laser jumps back one turn and sticks there for a moment",
        }
    }
}

/// The READ device's machines: one ERRORS mode each.
pub struct ReadM;

impl ReadM {
    pub const ALL: [ErrMode; 5] = [ErrMode::Stutter, ErrMode::Glitch, ErrMode::Scratch, ErrMode::Skip, ErrMode::Mix];
    pub fn from(m: u8) -> ErrMode {
        Self::ALL[(m as usize).min(4)]
    }
    pub fn index(e: ErrMode) -> u8 {
        Self::ALL.iter().position(|&x| x == e).unwrap_or(0) as u8
    }
    pub fn name(e: ErrMode) -> &'static str {
        match e {
            ErrMode::Mix => "MIX",
            ErrMode::Stutter => "STUTTER",
            ErrMode::Glitch => "GLITCH",
            ErrMode::Scratch => "SCRATCH",
            ErrMode::Skip => "SKIP",
        }
    }
    pub fn line(e: ErrMode) -> &'static str {
        match e {
            ErrMode::Mix => "all of them",
            ErrMode::Stutter => "repeats, rolls",
            ErrMode::Glitch => "stretch, freeze",
            ErrMode::Scratch => "back and forth",
            ErrMode::Skip => "jumps a turn back",
        }
    }
    pub const PARAMS: [&'static str; 4] = ["ERRORS", "GRID", "LENGTH", "TONE"];
    pub fn param_help(i: usize) -> &'static str {
        match i {
            0 => "how often the disc misreads: on every cell of the grid the dice decide",
            1 => "the grid errors happen on: 1/4, 1/8 or 1/16",
            2 => "how many cells one error lasts: short hiccup .. long hang",
            3 => "the colour of the misread sound: dark tape .. clean and bright",
            _ => "",
        }
    }
    pub const DEFAULTS: [f32; 4] = [0.4, 0.5, 0.0, 0.5];
    pub fn show(i: usize, v: f32) -> String {
        match i {
            1 => ErrGrid::from_v(v).label().to_string(),
            2 => format!("{}x", cells_of(v, ErrGrid::Eighth)),
            3 => {
                if v > 0.95 {
                    "clean".into()
                } else {
                    format!("{:+.0}", (v - 0.5) * 4.0)
                }
            }
            _ => format!("{:.0}%", v * 100.0),
        }
    }
}

/// cells per error: 1..4, on 1/16 at least 2 (one 1/16 alone is too short to hear)
pub fn cells_of(len: f32, grid: ErrGrid) -> u32 {
    let n = 1 + (len.clamp(0.0, 1.0) * 3.0).round() as u32;
    if grid == ErrGrid::Sixteenth {
        n + 1
    } else {
        n
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gesture {
    Repeat,
    Ratchet,
    Fade,
    PitchDown,
    Reverse,
    Stretch,
    Freeze,
    Scratch,
    Jump,
}

impl Gesture {
    pub fn label(self) -> &'static str {
        match self {
            Gesture::Repeat => "repeat",
            Gesture::Ratchet => "roll",
            Gesture::Fade => "fading repeat",
            Gesture::PitchDown => "pitch drop",
            Gesture::Reverse => "reverse",
            Gesture::Stretch => "stretch",
            Gesture::Freeze => "freeze",
            Gesture::Scratch => "scratch",
            Gesture::Jump => "skip back",
        }
    }
    pub const ALL: [Gesture; 9] = [
        Gesture::Repeat,
        Gesture::Ratchet,
        Gesture::Fade,
        Gesture::PitchDown,
        Gesture::Reverse,
        Gesture::Stretch,
        Gesture::Freeze,
        Gesture::Scratch,
        Gesture::Jump,
    ];
}

const BUF_S: f32 = 4.0;

pub struct ChainErr {
    buf: [Vec<f32>; 2],
    len: usize,
    /// absolute write counter
    w: usize,
    cell: i64,
    burst_left: u32,
    pub active: bool,
    start: usize,
    t: usize,
    ev_len: usize,
    slice: usize,
    min_slice: usize,
    jump: usize,
    pub gest: Gesture,
    acc: f64,
    sr: f32,
    /// 0..1 progress through the current event (for the window)
    pub progress: f32,
    /// slices in the current event (for the window)
    pub slices: u32,
    /// tape colour on the misread sound: a lowpass that closes over the event
    lp: [f32; 2],
    lp2: [f32; 2],
    tone: (f32, f32),
    gain: f32,
    /// roll: the slice it plays now, where that pass began, the slice before
    rat_ss: usize,
    rat_t0: usize,
    rat_prev: usize,
}

impl ChainErr {
    pub fn new(sr: f32) -> Self {
        let len = (sr * BUF_S) as usize;
        ChainErr {
            buf: [vec![0.0; len], vec![0.0; len]],
            len,
            w: len,
            cell: i64::MIN,
            burst_left: 0,
            active: false,
            start: 0,
            t: 0,
            ev_len: 1,
            slice: 1,
            min_slice: 1,
            jump: 0,
            gest: Gesture::Repeat,
            acc: 0.0,
            sr,
            progress: 0.0,
            slices: 1,
            lp: [0.0; 2],
            lp2: [0.0; 2],
            tone: (16000.0, 16000.0),
            gain: 1.0,
            rat_ss: 1,
            rat_t0: 0,
            rat_prev: 0,
        }
    }

    fn rd(&self, ch: usize, pos: f64) -> f32 {
        let p = pos.max(0.0);
        let i = p.floor() as usize;
        let fr = (p - i as f64) as f32;
        let a = self.buf[ch][i % self.len];
        let b = self.buf[ch][(i + 1) % self.len];
        a + (b - a) * fr
    }

    fn rd2(&self, pos: f64) -> [f32; 2] {
        [self.rd(0, pos), self.rd(1, pos)]
    }

    /// A slice of `s` samples looping from `base`, direction `dir` (+1 / -1).
    /// At each new pass the end of the previous pass keeps playing and
    /// crossfades (equal power) into the start, so there is never a dip or a jump.
    fn looped(&self, base: f64, dir: f64, s: usize, t: usize) -> [f32; 2] {
        self.looped_after(base, dir, s, t, 0)
    }

    /// The same, where the pass before this one may have had another length
    /// `prev` (0 = there was none).
    fn looped_after(&self, base: f64, dir: f64, s: usize, t: usize, prev: usize) -> [f32; 2] {
        let p = t % s;
        let a = self.rd2(base + dir * p as f64);
        let f = (s / 3).min((self.sr * 0.025) as usize).max(32);
        if p >= f || (t < s && prev == 0) {
            return a;
        }
        // the previous pass, continued past its end
        let sp = if t < s { prev } else { s };
        let b = self.rd2(base + dir * (sp + p) as f64);
        let g = p as f32 / f as f32 * std::f32::consts::FRAC_PI_2;
        let (gi, go) = (g.sin(), g.cos());
        [a[0] * gi + b[0] * go, a[1] * gi + b[1] * go]
    }

    /// Called on every sample. `amount` 0..1 = how often cells go wrong.
    #[allow(clippy::too_many_arguments)]
    pub fn process(&mut self, x: [f32; 2], beat: f64, tempo: f64, amount: f32, grid: ErrGrid, mode: ErrMode, seed: u64, len: f32, tone: f32) -> [f32; 2] {
        for ch in 0..2 {
            self.buf[ch][self.w % self.len] = x[ch];
        }
        let gb = grid.beats();
        let cell = (beat / gb).floor() as i64;
        let beat_len = (60.0 / tempo.max(30.0)) * self.sr as f64;
        let cell_len = (gb * beat_len) as usize;
        if cell != self.cell {
            self.cell = cell;
            if self.burst_left > 0 {
                self.burst_left -= 1;
            } else if !self.active {
                // never cut a running event: the next one waits for the next cell
                self.min_slice = ((beat_len / 8.0) as usize).max(256);
                self.roll(cell, cell_len.max(256), amount, grid, mode, seed, len);
            }
        }
        let mut y = x;
        if self.active {
            let mut ev = self.read_event();
            // the misread sound gets darker over the event, like a repeat fading on tape:
            // softer than the live voice, so it sits behind it instead of cutting through
            let prog = self.t as f32 / self.ev_len as f32;
            // TONE: 0 = two octaves darker, 0.5 = tape, 1 = clean
            let tm = (2.0f32).powf((tone.clamp(0.0, 1.0) - 0.5) * 4.0);
            let fc = (self.tone.0 * (self.tone.1 / self.tone.0).powf(prog) * tm).min(self.sr * 0.45);
            let k = 1.0 - (-TAU * fc / self.sr).exp();
            for ch in 0..2 {
                self.lp[ch] += (ev[ch] - self.lp[ch]) * k;
                self.lp2[ch] += (self.lp[ch] - self.lp2[ch]) * k;
                ev[ch] = self.lp2[ch] * self.gain;
            }
            // crossfade with the live signal at both ends of the event
            let f = (self.sr * 0.020).max(32.0);
            let gin = (self.t as f32 / f).min(1.0);
            let gout = ((self.ev_len - self.t) as f32 / f).min(1.0);
            // smooth linear crossfade: the event starts from the live signal, so the two are alike
            let g = gin.min(gout);
            let g = g * g * (3.0 - 2.0 * g);
            let (a, b) = (g, 1.0 - g);
            y = [ev[0] * a + x[0] * b, ev[1] * a + x[1] * b];
            self.t += 1;
            if self.t >= self.ev_len {
                self.active = false;
            }
            self.progress = self.t as f32 / self.ev_len as f32;
        }
        self.w += 1;
        y
    }

    #[allow(clippy::too_many_arguments)]
    fn roll(&mut self, cell: i64, cell_len: usize, amount: f32, grid: ErrGrid, mode: ErrMode, seed: u64, len: f32) {
        let h = |k: u64| hash01(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (cell as u64).wrapping_mul(0xD1B5_4A32_D192_ED03) ^ k);
        // amount 1 = most cells, never all: some air stays
        if h(1) >= amount * 0.7 {
            return;
        }
        // LENGTH: cells per error, sometimes one more
        let cells = cells_of(len, grid) + (h(2) < 0.25) as u32;
        self.burst_left = cells - 1;
        self.ev_len = cell_len * cells as usize;
        // slice: a clock fraction of one cell, never shorter than a 1/32 note
        let div = match grid {
            ErrGrid::Quarter => [2usize, 4, 8, 3][(h(3) * 4.0) as usize % 4],
            ErrGrid::Eighth => [2usize, 4, 2, 1][(h(3) * 4.0) as usize % 4],
            ErrGrid::Sixteenth => [1usize, 2, 1, 1][(h(3) * 4.0) as usize % 4],
        };
        self.slice = (cell_len / div).max(self.min_slice).min(self.ev_len);
        let pick = |opts: &[(Gesture, f32)], r: f32| {
            let total: f32 = opts.iter().map(|o| o.1).sum();
            let mut acc = 0.0;
            for (g, w) in opts {
                acc += w / total;
                if r < acc {
                    return *g;
                }
            }
            opts[opts.len() - 1].0
        };
        let r = h(4);
        self.gest = match mode {
            ErrMode::Stutter => pick(&[(Gesture::Repeat, 4.0), (Gesture::Ratchet, 2.0), (Gesture::Fade, 2.0), (Gesture::PitchDown, 1.0)], r),
            ErrMode::Glitch => pick(&[(Gesture::Stretch, 3.0), (Gesture::Freeze, 3.0), (Gesture::Reverse, 2.0), (Gesture::PitchDown, 1.0)], r),
            ErrMode::Scratch => pick(&[(Gesture::Scratch, 4.0), (Gesture::Reverse, 1.0)], r),
            ErrMode::Skip => pick(&[(Gesture::Jump, 4.0), (Gesture::Repeat, 1.0)], r),
            ErrMode::Mix => pick(
                &[
                    (Gesture::Repeat, 3.0),
                    (Gesture::Ratchet, 1.5),
                    (Gesture::Fade, 1.0),
                    (Gesture::PitchDown, 1.0),
                    (Gesture::Reverse, 1.0),
                    (Gesture::Stretch, 1.0),
                    (Gesture::Freeze, 1.0),
                    (Gesture::Scratch, 1.0),
                    (Gesture::Jump, 1.5),
                ],
                r,
            ),
        };
        // a disc turn is not on the grid: 120..290 ms
        self.jump = ((0.12 + h(5) as f32 * 0.17) * self.sr) as usize;
        // the tone each gesture gets: (start Hz, end Hz), and a little lower level
        (self.tone, self.gain) = match self.gest {
            Gesture::Repeat => ((12000.0, 7000.0), 0.92),
            Gesture::Ratchet => ((14000.0, 9000.0), 0.9),
            Gesture::Fade => ((10000.0, 2500.0), 0.9),
            Gesture::PitchDown => ((9000.0, 1800.0), 0.95),
            Gesture::Reverse => ((11000.0, 6000.0), 0.9),
            Gesture::Stretch | Gesture::Freeze => ((8000.0, 4500.0), 0.95),
            Gesture::Scratch => ((7000.0, 5000.0), 1.0),
            Gesture::Jump => ((12000.0, 8000.0), 0.92),
        };
        self.rat_ss = self.slice;
        self.rat_t0 = 0;
        self.rat_prev = 0;
        self.start = self.w;
        self.t = 0;
        self.acc = 0.0;
        self.active = true;
        self.progress = 0.0;
        self.slices = (self.ev_len / self.slice).max(1) as u32;
    }

    fn read_event(&mut self) -> [f32; 2] {
        let t = self.t;
        let s = self.slice;
        let start = self.start as f64;
        let prog = t as f32 / self.ev_len as f32;
        match self.gest {
            Gesture::Repeat => self.looped(start, 1.0, s, t),
            Gesture::Ratchet => {
                // the slice halves every third of the event, never below a 1/32.
                // It only changes where a pass ends, and the old pass fades into
                // the new one: changing it in the middle of a pass was a click.
                let div = 1usize << ((prog * 3.0) as usize).min(2);
                let want = (s / div).max(self.min_slice);
                if want != self.rat_ss && (t - self.rat_t0) % self.rat_ss == 0 {
                    self.rat_prev = self.rat_ss;
                    self.rat_ss = want;
                    self.rat_t0 = t;
                }
                let y = self.looped_after(start, 1.0, self.rat_ss, t - self.rat_t0, if self.rat_t0 > 0 { self.rat_prev } else { 0 });
                let g = 0.6 + 0.4 * prog;
                [y[0] * g, y[1] * g]
            }
            Gesture::Fade => {
                let y = self.looped(start, 1.0, s, t);
                let g = 1.0 - prog * 0.8;
                [y[0] * g, y[1] * g]
            }
            Gesture::PitchDown => {
                // play speed falls from 1 to 0.5 over the event, like the disc slowing
                let speed = 1.0 - 0.5 * prog as f64;
                self.acc += speed;
                let p = self.acc % s as f64;
                let a = self.rd2(start + p);
                let f = (s / 4).min((self.sr * 0.012) as usize).max(32) as f64;
                if self.acc >= s as f64 && p < f {
                    let b = self.rd2(start + s as f64 + p);
                    let g = (p / f) as f32 * std::f32::consts::FRAC_PI_2;
                    [a[0] * g.sin() + b[0] * g.cos(), a[1] * g.sin() + b[1] * g.cos()]
                } else {
                    a
                }
            }
            Gesture::Reverse => self.looped(start - 1.0, -1.0, s, t),
            Gesture::Stretch | Gesture::Freeze => {
                // overlapping grains; stretch crawls at 1/16 speed, freeze stays put
                let gl = ((self.sr * 0.09) as usize).max(256);
                let centre = if self.gest == Gesture::Stretch { start - gl as f64 + t as f64 / 16.0 } else { start - gl as f64 * 1.5 };
                let mut out = [0.0f32; 2];
                for k in 0..4 {
                    let gp = (t + k * gl / 4) % gl;
                    let ph = gp as f32 / gl as f32;
                    // four hann grains add up to 2: halve
                    let win = (0.5 - 0.5 * (TAU * ph).cos()) * 0.5;
                    let n = (t + k * gl / 4) / gl;
                    let jitter = if self.gest == Gesture::Freeze { (hash01(n as u64 * 31 + k as u64) as f64 - 0.5) * gl as f64 * 0.15 } else { 0.0 };
                    let pos = centre + gp as f64 + jitter;
                    let y = self.rd2(pos.min((self.start + t) as f64));
                    out[0] += y[0] * win;
                    out[1] += y[1] * win;
                }
                out
            }
            Gesture::Scratch => {
                // a hand moving the audio back and forth over the last slice
                let period = (s * 2) as f64;
                let ph = t as f64 / period;
                let hand = 0.5 - 0.5 * (std::f64::consts::TAU * ph).cos();
                let depth = s as f64 * 0.9;
                self.rd2(start - depth + hand * depth)
            }
            Gesture::Jump => self.looped(start - self.jump as f64, 1.0, s, t),
        }
    }
}
