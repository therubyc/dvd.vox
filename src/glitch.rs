//! GLITCH: a mod device that reads a picture breaking apart.
//!
//! A small grey picture (a disc, test bars, a grid or clouds) gets damaged on
//! every 1/16: rows slip sideways, blocks get overwritten with garbage, pieces
//! get copied from the wrong place (datamosh), bands lose their bits. Now and
//! then a band heals back to the source. A read line sweeps across the picture
//! in time; what it sees becomes two modulation values:
//! GLITCH = how bright the column under the line is (-1..1),
//! JUMPS  = how much the column differs from the one before (0..1).

use crate::dsp::*;
use crate::modsrc::LfoRate;
use nih_plug::prelude::Enum;

pub const GW: usize = 48;
pub const GH: usize = 32;

#[derive(Enum, Debug, PartialEq, Eq, Clone, Copy)]
pub enum GlImg {
    #[name = "disc"]
    Disc,
    #[name = "bars"]
    Bars,
    #[name = "grid"]
    Grid,
    #[name = "clouds"]
    Clouds,
}

impl GlImg {
    pub fn label(self) -> &'static str {
        match self {
            GlImg::Disc => "disc",
            GlImg::Bars => "bars",
            GlImg::Grid => "grid",
            GlImg::Clouds => "clouds",
        }
    }
}

fn source(img: GlImg, x: usize, y: usize, seed: u64) -> u8 {
    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
    let v = match img {
        GlImg::Disc => {
            let (dx, dy) = ((fx - GW as f32 / 2.0) / (GH as f32 / 2.0), (fy - GH as f32 / 2.0) / (GH as f32 / 2.0));
            let r = (dx * dx + dy * dy).sqrt();
            if r > 0.98 {
                0.05
            } else if r < 0.18 {
                0.0
            } else if r < 0.3 {
                0.9
            } else {
                0.45 + 0.4 * (r * 38.0).sin() * (1.0 - r) + 0.25 * (dy.atan2(dx) * 2.0).sin()
            }
        }
        GlImg::Bars => [0.95, 0.8, 0.65, 0.5, 0.35, 0.2, 0.08, 0.6][(x * 8 / GW).min(7)] * if y > GH * 3 / 4 { 0.4 } else { 1.0 },
        GlImg::Grid => {
            let c = ((x / 6) + (y / 4)) % 2;
            let fine = ((x / 2) + (y / 2)) % 2;
            if x < GW / 2 {
                c as f32 * 0.9
            } else {
                0.2 + fine as f32 * 0.6
            }
        }
        GlImg::Clouds => {
            let mut s = 0.0;
            let mut amp = 0.5;
            let mut f = 0.12;
            for o in 0..3 {
                let n = |a: f32, b: f32| hash01(seed ^ (o as u64 * 977) ^ ((a as i64 as u64) << 20) ^ (b as i64 as u64));
                let (ax, ay) = (fx * f, fy * f);
                let (ix, iy) = (ax.floor(), ay.floor());
                let (tx, ty) = (ax - ix, ay - iy);
                let (tx, ty) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
                let v = lerp(lerp(n(ix, iy), n(ix + 1.0, iy), tx), lerp(n(ix, iy + 1.0), n(ix + 1.0, iy + 1.0), tx), ty);
                s += v * amp;
                amp *= 0.5;
                f *= 2.1;
            }
            (s * 1.4 - 0.2).clamp(0.0, 1.0)
        }
    };
    (v.clamp(0.0, 1.0) * 255.0) as u8
}

pub struct Glitch {
    pub img: Vec<u8>,
    tmp: Vec<u8>,
    cur: GlImg,
    tick: i64,
    pub scan: f32,
    pub val: f32,
    pub jumps: f32,
    rng: Rng,
}

impl Default for Glitch {
    fn default() -> Self {
        let mut g = Glitch { img: vec![0; GW * GH], tmp: vec![0; GW * GH], cur: GlImg::Disc, tick: i64::MIN, scan: 0.0, val: 0.0, jumps: 0.0, rng: Rng(0x6117_C4) };
        g.restore(GlImg::Disc, 1);
        g
    }
}

impl Glitch {
    fn restore(&mut self, img: GlImg, seed: u64) {
        for y in 0..GH {
            for x in 0..GW {
                self.img[y * GW + x] = source(img, x, y, seed);
            }
        }
        self.cur = img;
    }

    fn rint(&mut self, n: usize) -> usize {
        (self.rng.next() as usize) % n.max(1)
    }

    /// Damage the picture once. `amt` 0..1.
    fn damage(&mut self, amt: f32, img: GlImg, seed: u64) {
        let ops = (amt * 3.0 + self.rng.uni() * 0.99).floor() as usize;
        for _ in 0..ops {
            match self.rint(5) {
                0 => {
                    // a band of rows slips sideways
                    let y0 = self.rint(GH);
                    let h = 1 + self.rint(5);
                    let dx = self.rint(25) as i32 - 12;
                    self.tmp.copy_from_slice(&self.img);
                    for y in y0..(y0 + h).min(GH) {
                        for x in 0..GW {
                            self.img[y * GW + x] = self.tmp[y * GW + ((x as i32 - dx).rem_euclid(GW as i32)) as usize];
                        }
                    }
                }
                1 => {
                    // a block of garbage bytes
                    let (x0, y0) = (self.rint(GW), self.rint(GH));
                    let (w, h) = (2 + self.rint(10), 1 + self.rint(4));
                    let v = (self.rng.next() & 0xFF) as u8;
                    for y in y0..(y0 + h).min(GH) {
                        for x in x0..(x0 + w).min(GW) {
                            let i = y * GW + x;
                            self.img[i] = if self.rng.next() & 1 == 0 { v } else { self.img[i] ^ 0x80 };
                        }
                    }
                }
                2 => {
                    // datamosh: a block copied from the wrong place
                    let (x0, y0) = (self.rint(GW), self.rint(GH));
                    let (w, h) = (4 + self.rint(12), 2 + self.rint(8));
                    let (dx, dy) = (self.rint(17) as i32 - 8, self.rint(9) as i32 - 4);
                    self.tmp.copy_from_slice(&self.img);
                    for y in y0..(y0 + h).min(GH) {
                        for x in x0..(x0 + w).min(GW) {
                            let sx = (x as i32 + dx).rem_euclid(GW as i32) as usize;
                            let sy = (y as i32 + dy).rem_euclid(GH as i32) as usize;
                            self.img[y * GW + x] = self.tmp[sy * GW + sx];
                        }
                    }
                }
                3 => {
                    // a band loses its low bits
                    let y0 = self.rint(GH);
                    let h = 1 + self.rint(6);
                    for y in y0..(y0 + h).min(GH) {
                        for x in 0..GW {
                            let i = y * GW + x;
                            self.img[i] = if self.img[i] > 110 { 230 } else { 20 };
                        }
                    }
                }
                _ => {
                    // a column smears down
                    let x0 = self.rint(GW);
                    let w = 1 + self.rint(4);
                    let y0 = self.rint(GH);
                    for x in x0..(x0 + w).min(GW) {
                        let v = self.img[y0 * GW + x];
                        for y in y0..GH {
                            self.img[y * GW + x] = v;
                        }
                    }
                }
            }
        }
        // healing: a band of rows comes back from the source
        let heal = 1.0 - amt * 0.8;
        if self.rng.uni() < heal {
            let y0 = self.rint(GH);
            let h = 3 + self.rint(10);
            for y in y0..(y0 + h).min(GH) {
                for x in 0..GW {
                    self.img[y * GW + x] = source(img, x, y, seed);
                }
            }
        }
    }

    /// Block rate: step the picture on every 1/16, move the read line.
    pub fn control(&mut self, beat: f64, rate: LfoRate, img: GlImg, amt: f32, seed: u64) {
        if img != self.cur {
            self.restore(img, seed);
        }
        let tick = (beat * 4.0).floor() as i64;
        if tick != self.tick {
            if self.tick == i64::MIN || tick < self.tick {
                // new start or the song jumped back: same picture, same story
                self.restore(img, seed);
                self.rng = Rng(0x6117_C4 ^ (seed as u32).wrapping_mul(0x9E37_79B9) ^ (tick as u32));
            }
            self.tick = tick;
            self.damage(amt, img, seed);
        }
        self.scan = (beat / rate.beats()).rem_euclid(1.0) as f32;
        let x = ((self.scan * GW as f32) as usize).min(GW - 1);
        let px = if x == 0 { GW - 1 } else { x - 1 };
        let mut sum = 0u32;
        let mut diff = 0u32;
        for y in 0..GH {
            let a = self.img[y * GW + x];
            sum += a as u32;
            diff += (a as i32 - self.img[y * GW + px] as i32).unsigned_abs();
        }
        self.val = sum as f32 / (GH as f32 * 255.0) * 2.0 - 1.0;
        self.jumps = (diff as f32 / (GH as f32 * 255.0) * 3.0).min(1.0);
    }
}
