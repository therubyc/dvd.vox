//! Little pixel symbols for buttons (a submodule of the editor): where a value
//! is a choice and not something to drag, the button shows what it is.

use crate::carrier::{CarMode, Wave};
use crate::glitch::GlImg;
use crate::modsrc::{Shape, Trig};
use crate::px::Px;

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Src(CarMode),
    Wave(Wave),
    Shape(Shape),
    Trig(Trig),
    Pic(GlImg),
    Sync,
    Free,
    Retro(bool),
}

fn curve(px: &mut Px, x: i32, y: i32, w: i32, h: i32, c: u8, f: impl Fn(f32) -> f32) {
    let mut prev: Option<i32> = None;
    for i in 0..w {
        let v = f(i as f32 / (w - 1).max(1) as f32).clamp(-1.0, 1.0);
        let yy = y + h / 2 - (v * (h / 2) as f32).round() as i32;
        if let Some(p) = prev {
            px.vline(x + i, p, yy, c);
        }
        px.set(x + i, yy, c);
        prev = Some(yy);
    }
}

fn hash(a: u32) -> u32 {
    let mut x = a ^ 0x9E37_79B9;
    x = (x ^ (x >> 16)).wrapping_mul(0x7FEB_352D);
    x ^ (x >> 15)
}

/// Draw a symbol inside the box x,y,w,h.
pub fn draw(px: &mut Px, icon: Icon, x: i32, y: i32, w: i32, h: i32, c: u8) {
    let tau = std::f32::consts::TAU;
    let cx = x + w / 2;
    let cy = y + h / 2;
    match icon {
        Icon::Src(CarMode::Midi) | Icon::Trig(Trig::Midi) => {
            // a piece of keyboard: white keys with black ones on top
            let kw = 3;
            let n = (w / kw).min(5);
            let x0 = cx - n * kw / 2;
            px.rect(x0, y, n * kw + 1, h, c);
            for k in 1..n {
                px.vline(x0 + k * kw, y + h / 2, y + h - 1, c);
            }
            for k in [1, 2, 4] {
                if k < n {
                    px.fill(x0 + k * kw - 1, y, 2, h / 2 + 1, c);
                }
            }
        }
        Icon::Src(CarMode::Track) | Icon::Trig(Trig::Voice) => {
            // a microphone
            px.rect(cx - 2, y, 5, h - 3, c);
            px.hline(cx - 1, cx + 1, y + 2, c);
            px.vline(cx, y + h - 3, y + h - 1, c);
            px.hline(cx - 2, cx + 2, y + h - 1, c);
        }
        Icon::Src(CarMode::Side) => {
            // a plug with a cable
            px.rect(cx - 2, cy - 2, 5, 5, c);
            px.hline(cx + 3, cx + 5, cy - 1, c);
            px.hline(cx + 3, cx + 5, cy + 1, c);
            px.hline(x + 1, cx - 3, cy, c);
        }
        Icon::Src(CarMode::SelfMod) => {
            // a loop with an arrow
            let r = (h / 2 - 1).max(2);
            for a in 0..20 {
                let an = a as f32 / 20.0 * tau * 0.85;
                px.set(cx + (an.cos() * r as f32) as i32, cy + (an.sin() * r as f32) as i32, c);
            }
            px.set(cx + r, cy - 2, c);
            px.set(cx + r - 1, cy - 1, c);
            px.set(cx + r + 1, cy - 1, c);
        }
        Icon::Wave(wv) => {
            let (x0, w0) = (x + 1, w - 2);
            match wv {
                Wave::Saw => curve(px, x0, y, w0, h, c, |f| 1.0 - 2.0 * (f * 2.0).fract()),
                Wave::Square => curve(px, x0, y, w0, h, c, |f| if (f * 2.0).fract() < 0.5 { 0.9 } else { -0.9 }),
                Wave::Choir => {
                    curve(px, x0, y, w0, h, c, |f| (f * tau * 2.0).sin() * 0.5 + (f * tau * 3.0).sin() * 0.4);
                }
                Wave::Buzz => curve(px, x0, y, w0, h, c, |f| if (f * 3.0).fract() < 0.15 { 1.0 } else { -0.4 }),
                Wave::Efm => {
                    // a bit pattern
                    let bits = [1, 0, 0, 1, 1, 1, 0, 1, 0, 0, 1];
                    let bw = (w0 / bits.len() as i32).max(1);
                    for (i, b) in bits.iter().enumerate() {
                        let yy = if *b == 1 { y + 1 } else { y + h - 2 };
                        px.hline(x0 + i as i32 * bw, x0 + (i as i32 + 1) * bw, yy, c);
                        if i > 0 && bits[i - 1] != *b {
                            px.vline(x0 + i as i32 * bw, y + 1, y + h - 2, c);
                        }
                    }
                }
                Wave::Noise => {
                    for i in 0..w0 {
                        let v = (hash(i as u32 * 7) % h as u32) as i32;
                        px.set(x0 + i, y + v, c);
                    }
                }
            }
        }
        Icon::Shape(sh) => {
            let (x0, w0) = (x + 1, w - 2);
            match sh {
                Shape::Sine => curve(px, x0, y, w0, h, c, |f| (f * tau).sin()),
                Shape::Tri => curve(px, x0, y, w0, h, c, |f| 1.0 - 4.0 * (f - 0.5).abs()),
                Shape::Up => curve(px, x0, y, w0, h, c, |f| f * 2.0 - 1.0),
                Shape::Down => curve(px, x0, y, w0, h, c, |f| 1.0 - f * 2.0),
                Shape::Square => curve(px, x0, y, w0, h, c, |f| if f < 0.5 { 1.0 } else { -1.0 }),
                Shape::Sh => curve(px, x0, y, w0, h, c, |f| [0.6, -0.8, 0.2, 0.9, -0.3][((f * 5.0) as usize).min(4)]),
                Shape::Drift => curve(px, x0, y, w0, h, c, |f| (f * 4.3).sin() * 0.6 + (f * 9.1).sin() * 0.3),
                Shape::Misread => curve(px, x0, y, w0, h, c, |f| if f > 0.4 && f < 0.6 { 0.8 } else { 1.0 - 4.0 * (f - 0.5).abs() }),
            }
        }
        Icon::Trig(Trig::Step1) => {
            for i in 0..4 {
                let hh = [h - 1, h / 2, h - 3, h / 3][i as usize];
                px.fill(x + 2 + i * 3, y + h - hh, 2, hh, c);
            }
        }
        Icon::Pic(p) => {
            let s = h.min(w);
            let (x0, y0) = (cx - s / 2, cy - s / 2);
            match p {
                GlImg::Disc => {
                    let r = s / 2;
                    for a in 0..24 {
                        let an = a as f32 / 24.0 * tau;
                        px.set(cx + (an.cos() * r as f32) as i32, cy + (an.sin() * r as f32) as i32, c);
                    }
                    px.set(cx, cy, c);
                }
                GlImg::Bars => {
                    for i in 0..4 {
                        px.fill(x0 + i * (s / 4), y0 + i, (s / 4 - 1).max(1), s - i, c);
                    }
                }
                GlImg::Grid => {
                    for i in 0..s {
                        for j in 0..s {
                            if (i / 2 + j / 2) % 2 == 0 {
                                px.set(x0 + i, y0 + j, c);
                            }
                        }
                    }
                }
                GlImg::Clouds => {
                    curve(px, x0, y0, s, s, c, |f| (f * 9.0).sin() * 0.4 + 0.2);
                    curve(px, x0, y0 + 2, s, s, c, |f| (f * 13.0 + 1.0).sin() * 0.3 - 0.3);
                }
            }
        }
        Icon::Sync => {
            // a grid: the clock
            px.hline(x + 1, x + w - 2, y + h - 1, c);
            for i in (x + 1..x + w - 1).step_by(3) {
                px.vline(i, y + h - 3, y + h - 1, c);
            }
            px.vline(x + 1, y, y + h - 1, c);
            px.vline(x + w - 2, y, y + h - 1, c);
        }
        Icon::Free => curve(px, x + 1, y, w - 2, h, c, |f| (f * tau * 1.3).sin() * 0.8),
        Icon::Retro(on) => {
            if on {
                // stepped, aliasing
                curve(px, x + 1, y, w - 2, h, c, |f| ((f * tau).sin() * 2.0).round() / 2.0);
            } else {
                curve(px, x + 1, y, w - 2, h, c, |f| (f * tau).sin());
            }
        }
    }
}
