//! A small pixel canvas: everything graphic is drawn on a 640x412 grid with a
//! fixed palette and shown at 2x without smoothing. Surfaces are never filled
//! flat; they are built from one of four old print/screen methods ("looks").
//! Text is drawn on top at full resolution by the editor.

use serde::{Deserialize, Serialize};

pub const LW: usize = 640;
pub const LH: usize = 426;

// palette (90s text installer: CGA blue desk, grey windows, black ink, CGA red)
pub const DESK: u8 = 0;
pub const WIN: u8 = 1;
pub const INK: u8 = 2;
pub const ACC: u8 = 3;
pub const LBL: u8 = 4;
pub const MID: u8 = 5;
pub const WHITE: u8 = 6;
pub const DLBL: u8 = 7;
pub const PAL: [[u8; 3]; 8] = [[0, 0, 170], [192, 192, 192], [0, 0, 0], [170, 0, 0], [72, 72, 72], [128, 128, 128], [255, 255, 255], [170, 170, 255]];

const BAYER: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];
// 8x8 desktop fill patterns, one byte per row (bit 7 = left)
const PAT: [[u8; 8]; 4] = [
    [0x80, 0x00, 0x08, 0x00, 0x80, 0x00, 0x08, 0x00],
    [0x88, 0x00, 0x22, 0x00, 0x88, 0x00, 0x22, 0x00],
    [0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55],
    [0x77, 0xFF, 0xDD, 0xFF, 0x77, 0xFF, 0xDD, 0xFF],
];

/// How a surface is rendered.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    Lines,
    Pattern,
    Dots,
    Dither,
}

impl Look {
    pub fn next(self) -> Look {
        match self {
            Look::Lines => Look::Pattern,
            Look::Pattern => Look::Dots,
            Look::Dots => Look::Dither,
            Look::Dither => Look::Lines,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Look::Lines => "LINES",
            Look::Pattern => "PATTERN",
            Look::Dots => "DOTS",
            Look::Dither => "DITHER",
        }
    }
}

/// The look of every surface, saved with the project.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Looks {
    pub slots: [Look; 6],
    pub carrier: Look,
    pub lfo: [Look; 2],
    pub env: Look,
    pub steps: Look,
    pub follow: Look,
    #[serde(default = "glitch_look")]
    pub glitch: Look,
}

fn glitch_look() -> Look {
    Look::Dither
}

impl Default for Looks {
    fn default() -> Self {
        Looks { slots: [Look::Lines; 6], carrier: Look::Dither, lfo: [Look::Dots; 2], env: Look::Pattern, steps: Look::Lines, follow: Look::Dots, glitch: Look::Dither }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum F {
    Title,
    Label,
    Mono,
    Small,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Al {
    L,
    R,
    C,
}

pub struct Txt {
    pub x: f32,
    pub y: f32,
    pub s: String,
    pub f: F,
    pub c: u8,
    pub al: Al,
}

pub struct Px {
    pub b: Vec<u8>,
    pub texts: Vec<Txt>,
}

impl Px {
    pub fn new() -> Self {
        Px { b: vec![0; LW * LH], texts: Vec::new() }
    }
    pub fn clear(&mut self, c: u8) {
        self.b.iter_mut().for_each(|p| *p = c);
        self.texts.clear();
    }
    #[inline]
    pub fn set(&mut self, x: i32, y: i32, c: u8) {
        if x >= 0 && y >= 0 && (x as usize) < LW && (y as usize) < LH {
            self.b[y as usize * LW + x as usize] = c;
        }
    }
    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u8) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.set(xx, yy, c);
            }
        }
    }
    pub fn hline(&mut self, x0: i32, x1: i32, y: i32, c: u8) {
        for x in x0.min(x1)..=x0.max(x1) {
            self.set(x, y, c);
        }
    }
    pub fn vline(&mut self, x: i32, y0: i32, y1: i32, c: u8) {
        for y in y0.min(y1)..=y0.max(y1) {
            self.set(x, y, c);
        }
    }
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u8) {
        self.hline(x, x + w - 1, y, c);
        self.hline(x, x + w - 1, y + h - 1, c);
        self.vline(x, y, y + h - 1, c);
        self.vline(x + w - 1, y, y + h - 1, c);
    }
    pub fn line(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, c: u8) {
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.set(x0, y0, c);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }
    pub fn dotted_h(&mut self, x0: i32, x1: i32, y: i32, c: u8) {
        for x in x0..=x1 {
            if x % 3 == 0 {
                self.set(x, y, c);
            }
        }
    }

    /// A surface in one of the looks. `lv` 0..1 is its density (how dark).
    pub fn tone(&mut self, x0: i32, y0: i32, w: i32, h: i32, lv: f32, c: u8, look: Look) {
        if w <= 0 || h <= 0 {
            return;
        }
        let lv = lv.clamp(0.0, 1.0);
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let (ux, uy) = (x.rem_euclid(8) as usize, y.rem_euclid(8) as usize);
                let on = match look {
                    Look::Dither => lv * 64.0 > BAYER[uy][ux] as f32,
                    Look::Dots => {
                        let st = if lv >= 0.55 { 2 } else if lv >= 0.3 { 3 } else { 4 };
                        x.rem_euclid(st) == 0 && y.rem_euclid(st) == 0
                    }
                    Look::Pattern => {
                        let k = if lv >= 0.65 { 3 } else if lv >= 0.4 { 2 } else if lv >= 0.2 { 1 } else { 0 };
                        PAT[k][uy] & (0x80 >> ux) != 0
                    }
                    Look::Lines if h <= 3 && w <= 3 => true,
                    Look::Lines => {
                        let st = if lv >= 0.55 { 2 } else if lv >= 0.3 { 3 } else { 5 };
                        y.rem_euclid(st) == 0 || ((x == x0 || x == x0 + w - 1) && w > 3 && h > 3)
                    }
                };
                if on {
                    self.set(x, y, c);
                }
            }
        }
    }

    pub fn t(&mut self, x: i32, y: i32, s: impl Into<String>, f: F, c: u8, al: Al) {
        self.texts.push(Txt { x: x as f32, y: y as f32, s: s.into(), f, c, al });
    }
    /// drop texts that sit inside a rectangle (something is drawn over them)
    pub fn cover(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let (x0, y0, x1, y1) = (x as f32 - 2.0, y as f32 - 4.0, (x + w) as f32, (y + h) as f32);
        self.texts.retain(|t| {
            // rough text extent, so a word that only reaches into the rectangle goes too
            let cw = match t.f {
                F::Title => 7.0,
                F::Label | F::Mono => 6.0,
                F::Small => 5.0,
            };
            let w = t.s.chars().count() as f32 * cw;
            let (a, b) = match t.al {
                Al::L => (t.x, t.x + w),
                Al::C => (t.x - w / 2.0, t.x + w / 2.0),
                Al::R => (t.x - w, t.x),
            };
            !(b >= x0 && a <= x1 && t.y >= y0 && t.y <= y1)
        });
    }
}
