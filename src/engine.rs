//! The chain: six slots in series, the carrier, the pitch tracker and the
//! modulation. Host independent, so the offline renderer can drive it too.

use crate::carrier::{CarMode, Scale, Synth, Wave};
use crate::chainerr::{ErrGrid, ErrMode};
use crate::glitch::{GlImg, Glitch};
use crate::dsp::*;
use crate::modsrc::{lfo, lfo_at, lfo_hz, Adsr, LfoRate, Shape, Src, Trig, NUM_SRC};
use crate::modules::{Ctx, Kind, Slot, VocSet, NB};
use crate::steps::Steps;

pub const SLOTS: usize = 6;
pub const BLOCK: usize = 32;
pub const VIS_LEN: usize = 1 << 14;
pub const VIS_FRAME: usize = 256;
/// analyser bands for the window (input and output)
pub const VB: usize = 24;

#[derive(Clone, Copy)]
pub struct SlotSet {
    pub kind: Kind,
    pub base: [f32; 4],
    pub src: [Src; 4],
    pub amt: [f32; 4],
    pub mix: f32,
    /// which machine of the device (TALK: SPELL, RADIO, TALKBOX, CLEAN)
    pub mach: u8,
    /// the device is switched on
    pub on: bool,
}

impl Default for SlotSet {
    fn default() -> Self {
        SlotSet { kind: Kind::Off, base: [0.5; 4], src: [Src::Off; 4], amt: [0.0; 4], mix: 1.0, mach: 3, on: true }
    }
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub slots: [SlotSet; SLOTS],
    pub car: CarMode,
    pub wave: Wave,
    pub octave: i32,
    pub detune: f32,
    pub glide_ms: f32,
    pub spin: f32,
    pub key: i32,
    pub scale: Scale,
    pub voc: VocSet,
    pub lfo: [(LfoRate, Shape); 2],
    /// free running instead of synced, and the free rate 0..1
    pub lfo_free: [(bool, f32); 2],
    pub adsr: [f32; 4],
    pub trig: Trig,
    pub errors: f32,
    pub err_grid: ErrGrid,
    pub err_mode: ErrMode,
    pub gl_rate: LfoRate,
    pub gl_img: GlImg,
    pub gl_amt: f32,
    pub seed: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            slots: [SlotSet::default(); SLOTS],
            car: CarMode::Midi,
            wave: Wave::Saw,
            octave: 0,
            detune: 0.2,
            glide_ms: 0.0,
            spin: 0.0,
            key: 9,
            scale: Scale::Minor,
            voc: VocSet::default(),
            lfo: [(LfoRate::Quarter, Shape::Sine), (LfoRate::B1, Shape::Misread)],
            lfo_free: [(false, 0.4), (false, 0.4)],
            adsr: [5.0, 200.0, 0.4, 300.0],
            trig: Trig::Voice,
            errors: 0.0,
            err_grid: ErrGrid::Eighth,
            err_mode: ErrMode::Stutter,
            gl_rate: LfoRate::B1,
            gl_img: GlImg::Disc,
            gl_amt: 0.5,
            seed: 1,
        }
    }
}

pub struct Engine {
    pub sr: f32,
    pub slots: Vec<Slot>,
    pub synth: Synth,
    lfo_pos: [f64; 2],
    pub glitch: Glitch,
    err_cell: i64,
    pitch: Pitch,
    rng: Rng,
    follow: f32,
    follow_slow: f32,
    onset_armed: bool,
    pub adsr: Adsr,
    held: Vec<(i32, f32)>,
    last_note: f32,
    last_vel: f32,
    side_rms: f32,
    blk: usize,
    tick_no: i64,
    step_tick: i64,
    track_note: f32,
    /// per slot: effective A..D values (for the window)
    pub eff: [[f32; 4]; SLOTS],
    pub src_v: [f32; NUM_SRC],
    params: [[f32; 4]; SLOTS],
    snap: [[bool; 4]; SLOTS],
    pub steps_idx: [usize; 2],
    // read-out for the window
    pub vis: Vec<u32>,
    pub vis_w: usize,
    vis_n: usize,
    vis_peak: f32,
    vis_err: u32,
    pub levels: [f32; NB],
    ana: [[Biquad; VB]; 2],
    ana_env: [[f32; VB]; 2],
    ana_peak: [[f32; VB]; 2],
    vis_voiced: bool,
    /// per vis frame: VB output levels then VB input levels (u8 each)
    pub vis_bands: Vec<u8>,
}

pub fn vis_band_freq(k: usize) -> f32 {
    90.0 * (9000.0f32 / 90.0).powf(k as f32 / (VB - 1) as f32)
}

impl Engine {
    pub fn new(sr: f32) -> Self {
        Engine {
            sr,
            slots: (0..SLOTS).map(|_| Slot::new(sr)).collect(),
            synth: Synth::default(),
            lfo_pos: [0.0; 2],
            glitch: Glitch::default(),
            err_cell: i64::MIN,
            pitch: Pitch::new(sr),
            rng: Rng(0xC0FF_EE11),
            follow: 0.0,
            follow_slow: 0.0,
            onset_armed: true,
            adsr: Adsr::default(),
            held: Vec::with_capacity(128),
            last_note: 60.0,
            last_vel: 0.0,
            side_rms: 0.0,
            blk: 0,
            tick_no: i64::MIN,
            step_tick: i64::MIN,
            track_note: 0.0,
            eff: [[0.0; 4]; SLOTS],
            src_v: [0.0; NUM_SRC],
            params: [[0.5; 4]; SLOTS],
            snap: [[true; 4]; SLOTS],
            steps_idx: [0; 2],
            vis: vec![0; VIS_LEN],
            vis_w: 0,
            vis_n: 0,
            vis_peak: 0.0,
            vis_err: 0,
            levels: [0.0; NB],
            ana: {
                let mut a = [[Biquad::default(); VB]; 2];
                for side in a.iter_mut() {
                    for (k, b) in side.iter_mut().enumerate() {
                        b.set_bp(sr, vis_band_freq(k), 3.5);
                    }
                }
                a
            },
            ana_env: [[0.0; VB]; 2],
            ana_peak: [[0.0; VB]; 2],
            vis_voiced: false,
            vis_bands: vec![0; VIS_LEN * VB * 2],
        }
    }

    pub fn reset(&mut self) {
        let sr = self.sr;
        *self = Engine::new(sr);
    }

    pub fn note_on(&mut self, note: i32, vel: f32, s: &Settings) {
        self.held.retain(|(n, _)| *n != note);
        if self.held.len() < 120 {
            self.held.push((note, vel));
        }
        self.last_note = note as f32;
        self.last_vel = vel;
        // MIDI plays the carrier in MIDI mode, and takes over from the voice in VOICE mode
        if s.car == CarMode::Midi || s.car == CarMode::Track {
            self.synth.spin = s.spin;
            self.synth.note_on(note);
        }
        // the envelope starts on notes in MIDI mode and also in VOICE mode
        if s.trig == Trig::Midi || s.trig == Trig::Voice {
            self.adsr.gate_on();
        }
    }

    pub fn note_off(&mut self, note: i32, s: &Settings) {
        self.held.retain(|(n, _)| *n != note);
        self.synth.note_off(note);
        if (s.trig == Trig::Midi || s.trig == Trig::Voice) && self.held.is_empty() {
            self.adsr.gate_off();
        }
    }

    pub fn all_notes_off(&mut self) {
        self.held.clear();
        self.synth.all_off();
        self.adsr.gate_off();
    }

    pub fn held_notes(&self) -> impl Iterator<Item = i32> + '_ {
        self.held.iter().map(|(n, _)| *n)
    }

    pub fn det_freq(&self) -> (f32, f32) {
        (self.pitch.freq, self.pitch.conf)
    }

    fn control(&mut self, s: &Settings, steps: &Steps, beat: f64, ctx: &Ctx) {
        // modulation sources
        let mut v = [0.0f32; NUM_SRC];
        let dt = BLOCK as f64 / self.sr as f64;
        for i in 0..2 {
            let salt = s.seed ^ [0x11, 0x22][i];
            let idx = [Src::Lfo1.index(), Src::Lfo2.index()][i];
            v[idx] = if s.lfo_free[i].0 {
                // free: runs in Hz, ignores the song position
                self.lfo_pos[i] += lfo_hz(s.lfo_free[i].1) as f64 * dt;
                lfo_at(s.lfo[i].1, self.lfo_pos[i], salt)
            } else {
                lfo(s.lfo[i].1, s.lfo[i].0, beat, salt)
            };
        }
        for r in 0..2 {
            let row = &steps.rows[r];
            let i = row.index_at(beat);
            self.steps_idx[r] = i;
            v[Src::Step1.index() + r] = row.steps[i];
        }
        // step row 1 as ADSR trigger: every step that is up
        if s.trig == Trig::Step1 {
            let row = &steps.rows[0];
            let t = (beat / row.rate.beats()).floor() as i64;
            if t != self.step_tick {
                self.step_tick = t;
                if row.steps[row.index_at(beat)] > 0.0 {
                    self.adsr.gate_on();
                } else {
                    self.adsr.gate_off();
                }
            }
        }
        let dt = BLOCK as f32 / self.sr;
        v[Src::Adsr.index()] = self.adsr.run(dt, s.adsr[0], s.adsr[1], s.adsr[2], s.adsr[3]);
        v[Src::Follow.index()] = (self.follow * 4.0).min(1.0);
        let note = if let Some((n, _)) = self.held.last() { *n as f32 } else if self.track_note > 0.0 { self.track_note } else { self.last_note };
        v[Src::Note.index()] = ((note - 60.0) / 24.0).clamp(-1.0, 1.0);
        v[Src::Vel.index()] = self.last_vel;
        v[Src::Rand.index()] = hash01((ctx.tick_no as u64).wrapping_mul(0x2545F491) ^ s.seed) * 2.0 - 1.0;
        self.glitch.control(beat, s.gl_rate, s.gl_img, s.gl_amt, s.seed);
        v[Src::Glitch.index()] = self.glitch.val;
        v[Src::Jumps.index()] = self.glitch.jumps;
        self.src_v = v;

        for (i, sl) in s.slots.iter().enumerate() {
            for k in 0..4 {
                let m = if sl.src[k] == Src::Off { 0.0 } else { v[sl.src[k].index()] * sl.amt[k] };
                let val = (sl.base[k] + m).clamp(0.0, 1.0);
                self.params[i][k] = val;
                self.snap[i][k] = sl.src[k] == Src::Off || sl.amt[k] == 0.0;
                self.eff[i][k] = val;
            }
            self.slots[i].control(sl.kind, sl.mach, self.params[i], ctx);
        }
    }

    /// One stereo sample. `side`: sidechain sample (mono) if there is one.
    pub fn process(&mut self, s: &Settings, steps: &Steps, x: [f32; 2], side: f32, beat: f64, tempo: f64) -> [f32; 2] {
        let mono = (x[0] + x[1]) * 0.5;
        self.pitch.push(mono);
        let a = mono.abs();
        self.follow += (a - self.follow) * if a > self.follow { coef_ms(self.sr, 2.0) } else { coef_ms(self.sr, 120.0) };
        self.follow_slow += (a - self.follow_slow) * coef_ms(self.sr, 300.0);
        // voice onsets for the ADSR (and the TRACK carrier)
        if s.trig == Trig::Voice {
            if self.onset_armed && self.follow > 0.015 && self.follow > self.follow_slow * 1.6 {
                self.adsr.gate_on();
                self.onset_armed = false;
            } else if !self.onset_armed && (self.follow < self.follow_slow * 0.7 || self.follow < 0.006) {
                if self.held.is_empty() {
                    self.adsr.gate_off();
                }
                self.onset_armed = true;
            }
        }

        let voiced = if self.pitch.voiced() && self.follow > 0.004 { 1.0 } else { 0.0 };
        let det_f = self.pitch.freq;
        // the tracked voice, snapped to the scale
        if voiced > 0.5 && det_f > 40.0 {
            self.track_note = s.scale.snap(s.key, ftom(det_f));
        }

        let tick_no = (beat * 4.0).floor() as i64;
        let tick = tick_no != self.tick_no;
        self.tick_no = tick_no;
        let sixteenth = ((60.0 / tempo.max(20.0) / 4.0) * self.sr as f64) as usize;
        let in_step = (((beat * 4.0).fract()) * sixteenth as f64) as usize;

        // carrier
        let oct = (2.0f32).powi(s.octave);
        let glide = if s.glide_ms <= 0.5 { 1.0 } else { coef_ms(self.sr, s.glide_ms) };
        let noise = self.rng.bi() * 1.73;
        self.synth.spin = s.spin;
        let carrier = match s.car {
            CarMode::Midi => self.synth.run(self.sr, s.wave, oct, s.detune, glide, s.voc.retro),
            CarMode::Track => {
                if (tick || self.blk == 0) && self.held.is_empty() {
                    let on = voiced > 0.5 || self.follow > 0.01;
                    self.synth.follow(mtof(self.track_note.max(24.0)), on && self.track_note > 0.0);
                }
                self.synth.run(self.sr, s.wave, oct, s.detune, glide, s.voc.retro)
            }
            CarMode::SelfMod => 0.0,
            CarMode::Side => {
                self.side_rms += (side * side - self.side_rms) * coef_ms(self.sr, 80.0);
                side / self.side_rms.sqrt().max(0.01)
            }
        };

        // notes for the modules: held MIDI notes, else (TRACK) the snapped voice
        let mut notes = [0.0f32; 4];
        let mut n_notes = 0;
        for (n, _) in self.held.iter().rev().take(4) {
            notes[n_notes] = mtof(*n as f32) * oct;
            n_notes += 1;
        }
        if n_notes == 0 && s.car == CarMode::Track && voiced > 0.5 && self.track_note > 0.0 {
            notes[0] = mtof(self.track_note) * oct;
            n_notes = 1;
        }
        let ctx = Ctx {
            sr: self.sr,
            carrier,
            noise,
            notes,
            n_notes,
            root: mtof(48.0 + s.key as f32) * oct,
            det_f,
            voiced,
            tick,
            tick_no,
            in_step,
            sixteenth: sixteenth.max(64),
            seed: s.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            voc: s.voc,
            self_carrier: s.car == CarMode::SelfMod,
            beat,
            tempo,
        };

        if self.blk == 0 {
            self.control(s, steps, beat, &ctx);
        }
        self.blk = (self.blk + 1) % BLOCK;

        let cell = (beat / s.err_grid.beats()).floor() as i64;
        if cell != self.err_cell {
            self.err_cell = cell;
            for (i, sl) in self.slots.iter_mut().enumerate() {
                // ERRORS no longer skips single devices: the dry voice jumping out of
                // the vocoder sounded like a fault, not like a misread. The chain-wide
                // repeats below do the job.
                let _ = s.slots[i].kind;
                let e = 0.0;
                sl.roll_misread(e, i, cell, s.seed);
            }
        }

        let mut y = x;
        let mut err = 0u32;
        for i in 0..SLOTS {
            let st = &s.slots[i];
            if st.kind == Kind::Off && self.slots[i].misread == crate::modules::Misread::None {
                continue;
            }
            y = self.slots[i].run(st.kind, st.mach, st.on, self.params[i], self.snap[i], st.mix, y, &ctx);
            if self.slots[i].err(st.kind) {
                err |= 1 << i;
            }
        }
        for ch in 0..2 {
            if !y[ch].is_finite() {
                y[ch] = 0.0;
            }
        }
        // a soft ceiling, so a filter that rings up at an onset never hard clips
        for v in y.iter_mut() {
            let a = v.abs();
            if a > 0.8 {
                *v = v.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh());
            }
        }

        // analyser for the window: what came in, what goes out, per band
        let ym = (y[0] + y[1]) * 0.5;
        let rel = 1.0 - 1.0 / (self.sr * 0.012);
        for (side, v) in [(0usize, ym), (1usize, mono)] {
            for k in 0..VB {
                let a = self.ana[side][k].run(v).abs();
                let e = &mut self.ana_env[side][k];
                *e = if a > *e { a } else { *e * rel };
                let p = &mut self.ana_peak[side][k];
                *p = p.max(*e);
            }
        }
        self.vis_voiced |= voiced > 0.5;

        // read-out: one entry per 256 samples: peak (8 bit) and error flags
        self.vis_peak = self.vis_peak.max(y[0].abs().max(y[1].abs()));
        self.vis_err |= err;
        self.vis_n += 1;
        if self.vis_n >= VIS_FRAME {
            let pk = (self.vis_peak.min(1.0) * 255.0) as u32;
            self.vis[self.vis_w % VIS_LEN] = pk | (self.vis_err << 8) | if self.vis_voiced { 1 << 14 } else { 0 };
            let base = (self.vis_w % VIS_LEN) * VB * 2;
            for side in 0..2 {
                for k in 0..VB {
                    // a gentle log-ish scale: -54 dB .. 0 dB
                    let p = self.ana_peak[side][k] * 3.0;
                    let db = 20.0 * p.max(1e-6).log10();
                    let v = ((db + 54.0) / 54.0).clamp(0.0, 1.0);
                    self.vis_bands[base + side * VB + k] = (v * 255.0) as u8;
                    self.ana_peak[side][k] = 0.0;
                }
            }
            self.vis_voiced = false;
            self.vis_w += 1;
            self.vis_n = 0;
            self.vis_peak = 0.0;
            self.vis_err = 0;
            // vocoder band levels (first vocoder slot that has any)
            let mut lv = [0.0f32; NB];
            for sl in self.slots.iter_mut() {
                for k in 0..NB {
                    lv[k] = lv[k].max(sl.levels[k]);
                    sl.levels[k] = 0.0;
                }
            }
            self.levels = lv;
        }
        y
    }

    pub fn misread_mask(&self) -> u32 {
        let mut m = 0;
        for (i, sl) in self.slots.iter().enumerate() {
            if sl.misread != crate::modules::Misread::None {
                m |= 1 << i;
            }
        }
        m
    }
}
