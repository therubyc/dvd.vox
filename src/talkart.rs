//! Pictures for the TALK machines (a submodule of the editor). Each machine
//! looks like the thing it comes from: a toy with a keypad and a little
//! display, a field radio with dials and a meter, a talkbox pedal with a tube
//! running into a head. CLEAN keeps the throat columns.

use super::{hash, hill, plot, TAU};
use crate::engine::VB;
use crate::px::{Look, Px, ACC, INK, LBL, MID, WHITE};
use crate::talkm::{self, TalkM};

pub fn circle(px: &mut Px, cx: i32, cy: i32, r: i32, c: u8) {
    let (mut x, mut y, mut d) = (r, 0, 1 - r);
    while x >= y {
        for (a, b) in [(x, y), (y, x), (-y, x), (-x, y), (-x, -y), (-y, -x), (y, -x), (x, -y)] {
            px.set(cx + a, cy + b, c);
        }
        y += 1;
        if d < 0 {
            d += 2 * y + 1;
        } else {
            x -= 1;
            d += 2 * (y - x) + 1;
        }
    }
}

fn level(out: &[f32; VB]) -> f32 {
    out.iter().fold(0.0f32, |m, v| m.max(*v))
}

/// The big (or small) picture of a TALK machine.
#[allow(clippy::too_many_arguments)]
pub fn talk_art(px: &mut Px, m: TalkM, e: [f32; 4], x: i32, y: i32, w: i32, h: i32, look: Look, t: f32, out: &[f32; VB], bad: bool) {
    let lv = level(out);
    let small = h < 40;
    match m {
        TalkM::Spell => {
            // a toy: rounded body, a display line on top, a keypad, a speaker grille
            let r = if small { 2 } else { 5 };
            px.hline(x + r, x + w - 1 - r, y, INK);
            px.hline(x + r, x + w - 1 - r, y + h - 1, INK);
            px.vline(x, y + r, y + h - 1 - r, INK);
            px.vline(x + w - 1, y + r, y + h - 1 - r, INK);
            px.line(x, y + r, x + r, y, INK);
            px.line(x + w - 1 - r, y, x + w - 1, y + r, INK);
            px.line(x, y + h - 1 - r, x + r, y + h - 1, INK);
            px.line(x + w - 1 - r, y + h - 1, x + w - 1, y + h - 1 - r, INK);
            // the display: 10 segment columns = the 10 coefficients, stepping per frame
            let dh = if small { h / 2 - 2 } else { h * 2 / 5 };
            let (dx0, dy0, dw) = (x + 3 + r, y + 3, w - 6 - 2 * r);
            px.fill(dx0, dy0, dw, dh, INK);
            let frame = talkm::spell_frame_ms(e[0]) / 1000.0;
            let tq = (t / frame).floor() * frame;
            let levels = (8.0 / (1.0 + e[1] * 3.0)).max(2.0);
            let n = 10;
            let cw = (dw - 2) / n;
            let mut best = (0, 0.0f32);
            let mut vals = [0.0f32; 10];
            for (i, v) in vals.iter_mut().enumerate() {
                let live = out[(i * 2 + 1).min(VB - 1)];
                let wob = 0.5 + 0.5 * ((tq * 7.0 + i as f32 * 1.7).sin());
                *v = ((live * 0.8 + wob * 0.25 * lv.max(0.2)).min(1.0) * levels).round() / levels;
                if *v > best.1 {
                    best = (i, *v);
                }
            }
            for (i, v) in vals.iter().enumerate() {
                let hh = ((v * (dh - 2) as f32) as i32).max(1);
                let c = if i == best.0 { ACC } else { WHITE };
                // segment style: one pixel gaps every 2 rows
                for yy in 0..hh {
                    if yy % 2 == 0 {
                        px.hline(dx0 + 1 + i as i32 * cw + 1, dx0 + i as i32 * cw + cw - 1, dy0 + dh - 2 - yy, c);
                    }
                }
            }
            if small {
                return;
            }
            // speaker grille on the left of the keypad
            let ky = dy0 + dh + 4;
            let kh = y + h - 4 - ky;
            let gr = (kh / 2 - 1).max(3);
            let (gx, gy) = (x + 6 + gr, ky + kh / 2);
            circle(px, gx, gy, gr, INK);
            let pulse = (lv * gr as f32) as i32;
            for yy in (gy - gr + 2..gy + gr - 1).step_by(2) {
                for xx in (gx - gr + 2..gx + gr - 1).step_by(2) {
                    let d = (((xx - gx) * (xx - gx) + (yy - gy) * (yy - gy)) as f32).sqrt() as i32;
                    if d < gr - 1 {
                        px.set(xx, yy, if d <= pulse { ACC } else { INK });
                    }
                }
            }
            // keypad: lit keys follow the loudness, stepping like the chip
            let kx0 = gx + gr + 8;
            let cols = ((x + w - 6 - kx0) / 9).max(1);
            let rows = (kh / 9).max(1);
            let lit = ((lv * (cols * rows) as f32) as i32).min(cols * rows);
            for rr in 0..rows {
                for cc in 0..cols {
                    let kx = kx0 + cc * 9;
                    let kyy = ky + rr * 9;
                    let i = rr * cols + cc;
                    let on = (hash(i as usize * 13 + (tq * 40.0) as usize) % (cols * rows) as u32) < lit as u32;
                    px.rect(kx, kyy, 7, 7, INK);
                    if on {
                        px.tone(kx + 1, kyy + 1, 5, 5, 0.7, if bad { ACC } else { INK }, look);
                    }
                }
            }
        }
        TalkM::Radio => {
            // field radio: two dials, a band window, a meter
            px.rect(x, y, w, h, INK);
            px.rect(x + 2, y + 2, w - 4, h - 4, MID);
            let r = ((h - 8) / 2).min(w / 8).max(3);
            let cy = y + h / 2;
            // left dial: pitch (own guess or carrier)
            let c1 = x + 4 + r;
            circle(px, c1, cy, r, INK);
            let pa = (t * 0.7).sin() * 0.6 + (e[0] - 0.5) * 1.6;
            px.line(c1, cy, c1 + (pa.sin() * (r - 1) as f32) as i32, cy - (pa.cos() * (r - 1) as f32) as i32, ACC);
            for k in 0..8 {
                let a = -2.2 + k as f32 * 0.63;
                px.set(c1 + (a.sin() * (r + 2) as f32) as i32, cy - (a.cos() * (r + 2) as f32) as i32, INK);
            }
            // meter on the right: needle = loudness
            let mr = (h - 12).min(w / 6).max(4);
            let mcx = x + w - 6 - mr;
            let mcy = y + h - 4;
            for k in 0..=24 {
                let a = -1.0 + k as f32 / 24.0 * 2.0;
                let (sx, sy) = (mcx + (a.sin() * mr as f32) as i32, mcy - (a.cos() * mr as f32) as i32);
                px.set(sx, sy, if k > 18 { ACC } else { INK });
            }
            let na = -1.0 + lv.min(1.0) * 2.0;
            px.line(mcx, mcy, mcx + (na.sin() * (mr - 2) as f32) as i32, mcy - (na.cos() * (mr - 2) as f32) as i32, INK);
            // band window in the middle: the voice squeezed into the radio band
            let bx0 = c1 + r + 6;
            let bx1 = mcx - mr - 6;
            if bx1 - bx0 > 8 {
                let by0 = y + 6;
                let bh = h - 12;
                px.rect(bx0, by0, bx1 - bx0, bh, INK);
                let lo = 0.05 + e[3] * 0.15;
                let hi = 0.95 - e[3] * 0.35;
                let ww = bx1 - bx0 - 2;
                for i in 0..ww {
                    let f = i as f32 / ww as f32;
                    let inside = f > lo && f < hi;
                    let band = out[((f * VB as f32) as usize).min(VB - 1)];
                    let hh = if inside { ((band * 0.9 + 0.05) * (bh - 2) as f32) as i32 } else { 1 };
                    px.tone(bx0 + 1 + i, by0 + bh - 1 - hh, 1, hh, 0.6, INK, look);
                }
                px.vline(bx0 + 1 + (lo * ww as f32) as i32, by0 + 1, by0 + bh - 2, LBL);
                px.vline(bx0 + 1 + (hi * ww as f32) as i32, by0 + 1, by0 + bh - 2, LBL);
                // bit errors: red flips in the window
                let ber = talkm::radio_ber(e[1]);
                let n = (ber * 400.0) as usize + if bad { 3 } else { 0 };
                for k in 0..n {
                    let hv = hash(k * 977 + (t * 9.0) as usize * 131);
                    px.fill(bx0 + 1 + (hv % ww.max(1) as u32) as i32, by0 + 1 + ((hv >> 12) % (bh - 3).max(1) as u32) as i32, 2, 2, ACC);
                }
            }
        }
        TalkM::Talkbox => {
            // pedal bottom left, tube up and over into a head on the right
            let bw = (w / 5).max(10);
            let bh = (h / 3).max(6);
            let (bx, by) = (x + 2, y + h - bh - 1);
            px.rect(bx, by, bw, bh, INK);
            px.tone(bx + 1, by + 1, bw - 2, bh - 2, 0.3 + e[3] * 0.5, if e[3] > 0.6 { ACC } else { INK }, look);
            circle(px, bx + bw / 2, by + bh / 2, (bh / 3).max(1), INK);
            // head in profile, facing left: forehead, nose, lips, chin, neck, back of the head
            let hw = (w / 4).max(14);
            let hx = x + w - hw;
            let hy = y + 2;
            let hh = h - 4;
            let sc = |fx: f32, fy: f32| (hx + (fx * hw as f32) as i32, hy + (fy * hh as f32) as i32);
            let open = (lv * hh as f32 * 0.12) as i32;
            let (_, mouth_y) = sc(0.0, 0.66);
            let front = [(0.30, 0.0), (0.14, 0.12), (0.10, 0.30), (0.12, 0.40), (-0.06, 0.52), (0.08, 0.58), (0.06, 0.62)];
            for k in 0..front.len() - 1 {
                let (a0, b0) = sc(front[k].0, front[k].1);
                let (a1, b1) = sc(front[k + 1].0, front[k + 1].1);
                px.line(a0, b0, a1, b1, INK);
            }
            // lips, opening with the voice
            let (lx0, _) = sc(0.04, 0.0);
            let (lx1, _) = sc(0.16, 0.0);
            px.line(sc(0.06, 0.62).0, sc(0.06, 0.62).1, lx0, mouth_y - open / 2 - 1, INK);
            px.hline(lx0, lx1, mouth_y - open / 2 - 1, INK);
            px.hline(lx0, lx1, mouth_y + open / 2 + 1, INK);
            if open > 0 {
                px.tone(lx0 + 1, mouth_y - open / 2, lx1 - lx0, open + 1, 0.8, ACC, look);
            }
            let back = [(0.04, 0.0), (0.06, 0.74), (0.16, 0.86), (0.36, 0.88), (0.42, 1.0)];
            let (a0, b0) = (lx0, mouth_y + open / 2 + 1);
            let mut prev = (a0, b0);
            for (fx, fy) in back.iter().skip(1) {
                let p = sc(*fx, *fy);
                px.line(prev.0, prev.1, p.0, p.1, INK);
                prev = p;
            }
            // skull and back of the head
            let skull = [(0.30, 0.0), (0.62, 0.02), (0.88, 0.18), (0.96, 0.42), (0.86, 0.66), (0.80, 0.8), (0.84, 1.0)];
            for k in 0..skull.len() - 1 {
                let (a0, b0) = sc(skull[k].0, skull[k].1);
                let (a1, b1) = sc(skull[k + 1].0, skull[k + 1].1);
                px.line(a0, b0, a1, b1, INK);
            }
            // eye
            let (ex0, ey0) = sc(0.26, 0.30);
            px.hline(ex0, ex0 + 2, ey0, INK);
            let hx = lx0 + 2;
            // the tube: from the pedal into the mouth, wavier when longer
            let (sx, sy) = (bx + bw, by + bh / 2);
            let (ex, ey) = (hx - 8, mouth_y);
            let loops = 1.0 + e[0] * 3.0;
            let n = 80;
            let mut prev = (sx, sy);
            for i in 1..=n {
                let f = i as f32 / n as f32;
                let xx = sx as f32 + (ex - sx) as f32 * f;
                let arc = -(f * std::f32::consts::PI).sin() * (h as f32 * 0.35);
                let wig = (f * TAU * loops + t * 2.0 * (1.0 - e[1])).sin() * (h as f32 * 0.08);
                let yy = sy as f32 + (ey - sy) as f32 * f + arc + wig;
                let p = (xx as i32, yy as i32);
                px.line(prev.0, prev.1, p.0, p.1, INK);
                px.line(prev.0, prev.1 + 1, p.0, p.1 + 1, INK);
                // the sound travelling in the tube
                if ((f * 12.0 - t * 4.0).rem_euclid(1.0)) < 0.18 && lv > 0.05 {
                    px.set(p.0, p.1 - 1, ACC);
                }
                prev = p;
            }
            // what leaks: little dots from the mouth to the side
            let leak = (e[2] * 6.0) as i32;
            for k in 0..leak {
                px.set(hx - 9 - k * 3, mouth_y + ((t * 5.0 + k as f32).sin() * 2.0) as i32, LBL);
            }
        }
        TalkM::Clean => {}
    }
}

/// One value of a TALK machine drawn as what it does.
#[allow(clippy::too_many_arguments)]
pub fn talk_knob(px: &mut Px, m: TalkM, k: usize, e: [f32; 4], x: i32, y: i32, w: i32, h: i32, look: Look, t: f32) {
    let mid = y + h / 2;
    match (m, k) {
        (TalkM::Spell, 0) => {
            // frames with the chip's 8 little steps inside each
            let frame = (talkm::spell_frame_ms(e[0]) / 300.0 * w as f32).max(4.0);
            let env = |f: f32| 0.6 * (f * 7.0).sin() * (f * 2.1 + 0.5).cos();
            plot(px, x, y, w, h, LBL, env);
            plot(px, x, y, w, h, ACC, |f| {
                let p = f * w as f32;
                let fs = (p / frame).floor() * frame;
                let sub = ((p - fs) / frame * 8.0).floor() / 8.0;
                let a = env(fs / w as f32);
                let b = env(((fs + frame) / w as f32).min(1.0));
                a + (b - a) * sub
            });
        }
        (TalkM::Spell, 1) => {
            // DAC steps, and the table steps as ticks on the left
            let bits = (8.0 - e[1] * 4.0 - 3.0).max(1.0);
            let q = (2.0f32).powf(bits);
            plot(px, x + 8, y, w - 8, h, LBL, |f| (f * TAU * 1.5).sin() * 0.9);
            plot(px, x + 8, y, w - 8, h, ACC, |f| ((f * TAU * 1.5).sin() * 0.9 * q).round() / q);
            let tl = (16.0 / (1.0 + e[1] * 3.0)).max(3.0) as i32;
            for i in 0..tl {
                px.hline(x, x + 4, y + 1 + i * (h - 2) / tl.max(1), INK);
            }
        }
        (TalkM::Spell, 2) => {
            // per period: the carrier's own shape (grey) or the chirp (red)
            let periods = 3;
            let pw = w / periods;
            for p in 0..periods {
                let px0 = x + p * pw;
                px.vline(px0, y + 1, y + h - 2, MID);
                plot(px, px0, y, pw, h, LBL, |f| (1.0 - f) * 2.0 - 1.0);
                plot(px, px0, y, pw, h, ACC, |f| {
                    let n = f * 40.0;
                    (TAU * (0.04 * n + 0.011 * n * n)).sin() * (-n / 11.0).exp() * e[2]
                });
            }
        }
        (TalkM::Spell, _) => {
            // a high tone, sampled at the chip's rate and held: the steps make the whistles
            let rate = talkm::spell_rate(e[3]);
            let step = (w as f32 * 1000.0 / rate / 1.2).max(2.0);
            plot(px, x, y, w, h, LBL, |f| (f * TAU * 6.0).sin() * 0.8);
            plot(px, x, y, w, h, ACC, |f| {
                let p = f * w as f32;
                let s = (p / step).floor() * step / w as f32;
                (s * TAU * 6.0).sin() * 0.8
            });
        }
        (TalkM::Radio, 0) => {
            // two pulse trains: its own guess (top, wobbly) and the carrier (bottom, even)
            let own_c = if e[0] < 0.5 { ACC } else { LBL };
            let car_c = if e[0] >= 0.5 { ACC } else { LBL };
            let mut xx = 0.0;
            let mut i = 0;
            while (xx as i32) < w {
                px.vline(x + xx as i32, y + 1, mid - 2, own_c);
                xx += 9.0 + 4.0 * ((i as f32 * 1.3 + t).sin());
                i += 1;
            }
            for k in (0..w).step_by(10) {
                px.vline(x + k, mid + 2, y + h - 2, car_c);
            }
            px.hline(x, x + w - 1, mid, MID);
        }
        (TalkM::Radio, 1) => {
            // one frame of 54 bits; red ones flipped on the way
            let ber = talkm::radio_ber(e[1]);
            let cols = 27;
            let cw = (w / cols).max(2);
            for b in 0..54 {
                let (cx, cy) = (x + (b % cols) * cw, y + 2 + (b / cols) * (h / 2));
                let one = hash(b as usize * 7 + 3) & 1 == 1;
                let flip = (hash(b as usize * 131 + (t * 6.0) as usize * 977) % 10000) as f32 / 10000.0 < ber * 4.0;
                let c = if flip { ACC } else { INK };
                if one || flip {
                    px.fill(cx, cy, cw - 1, h / 2 - 4, c);
                } else {
                    px.rect(cx, cy, cw - 1, h / 2 - 4, LBL);
                }
            }
        }
        (TalkM::Radio, 2) => {
            // how busy the wave is (zero crossings) against the threshold
            let zc = |f: f32| 0.2 + 0.5 * hill(f, 0.3, 0.06) + 0.6 * hill(f, 0.75, 0.05) + 0.1 * (f * 17.0).sin();
            let thr = 0.6 - e[2] * 0.55;
            for i in 0..w {
                let f = i as f32 / (w - 1) as f32;
                let v = zc(f);
                let yy = y + h - 1 - (v.clamp(0.0, 1.0) * (h - 2) as f32) as i32;
                if v < thr {
                    // voiced: buzz
                    if i % 3 == 0 {
                        px.vline(x + i, yy, y + h - 1, INK);
                    }
                } else {
                    // unvoiced: hiss
                    if hash(i as usize * 17) % 3 == 0 {
                        px.set(x + i, yy + (hash(i as usize) % 4) as i32, LBL);
                    }
                }
                px.set(x + i, yy, MID);
            }
            let ty = y + h - 1 - (thr * (h - 2) as f32) as i32;
            px.hline(x, x + w - 1, ty, ACC);
        }
        (TalkM::Radio, _) => {
            // the band: a hump between the low and high cut, hiss under it
            let lo = 0.05 + e[3] * 0.15;
            let hi = 0.95 - e[3] * 0.35;
            plot(px, x, y, w, h, ACC, |f| {
                let a = 1.0 / (1.0 + ((lo - f).max(0.0) * 30.0).powi(2));
                let b = 1.0 / (1.0 + ((f - hi).max(0.0) * 30.0).powi(2));
                a * b * 1.6 - 0.8
            });
            let hiss = (e[3] * e[3] * 40.0) as usize;
            for k in 0..hiss {
                let hv = hash(k * 31 + (t * 8.0) as usize * 7);
                px.set(x + (hv % w as u32) as i32, y + h - 2 - ((hv >> 10) % 4) as i32, LBL);
            }
        }
        (TalkM::Talkbox, 0) => {
            // the tube with its standing waves: longer tube, more and lower resonances
            let n = 1.0 + e[0] * 5.0;
            let th = (h / 3).max(4);
            let len = (w as f32 * (0.4 + 0.6 * e[0])) as i32;
            px.hline(x, x + len, mid - th / 2, INK);
            px.hline(x, x + len, mid + th / 2, INK);
            plot(px, x, mid - th / 2 + 1, len, th - 1, ACC, |f| (f * std::f32::consts::PI * n).sin() * 0.9);
            plot(px, x + len, y, w - len, h, LBL, |f| (f * TAU * 2.0).sin() * 0.3);
        }
        (TalkM::Talkbox, 1) => {
            // mouth target (steps) and the rubber mouth following it
            let tau = talkm::mouth_ms(e[1]) / 200.0;
            let target = |f: f32| [0.6, -0.4, 0.3, -0.7, 0.5][((f * 5.0) as usize).min(4)];
            plot(px, x, y, w, h, LBL, target);
            let mut v = 0.0f32;
            let mut vals = vec![0.0f32; w as usize];
            for (i, o) in vals.iter_mut().enumerate() {
                let f = i as f32 / w as f32;
                v += (target(f) - v) * (1.0 / (1.0 + tau * w as f32 * 0.05));
                *o = v;
            }
            plot(px, x, y, w, h, ACC, |f| vals[((f * (w - 1) as f32) as usize).min(vals.len() - 1)]);
        }
        (TalkM::Talkbox, 2) => {
            plot(px, x, y, w, h, INK, |f| (f * TAU * 5.0).sin() * 0.5 * (f * TAU).sin().abs());
            plot(px, x, y, w, h, ACC, |f| (f * TAU * 2.0 + 1.0).sin() * 0.8 * e[2]);
        }
        (TalkM::Talkbox, _) => {
            let d = 1.0 + e[3] * e[3] * 12.0;
            plot(px, x, y, w, h, LBL, |f| f * 2.0 - 1.0);
            plot(px, x, y, w, h, ACC, |f| ((f * 2.0 - 1.0) * d).tanh() / d.tanh());
            let _ = look;
        }
        (TalkM::Clean, _) => {}
    }
}
