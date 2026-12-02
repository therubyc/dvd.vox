//! dvd.vox: six slots in a chain, each holding one voice module (vocoder, LPC
//! talker, splice pitch, frequency shifter, ring, drive, formants, combs, read
//! errors). Every module value can take one modulation source. MIDI notes play
//! the carrier and tune pitch, shift, ring and combs. ERRORS makes the chain
//! itself misread: slots skip, loop or drop out on the 1/16 grid.

use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};

pub mod carrier;
pub mod chainerr;
pub mod codec;
pub mod singer;
pub mod dsp;
mod editor;
pub mod engine;
pub mod glitch;
pub mod modsrc;
pub mod modules;
pub mod morph;
pub mod presets;
pub mod px;
pub mod steps;
pub mod talkm;
pub mod vocm;

use carrier::{CarMode, Scale, Wave};
use chainerr::{ErrGrid, ErrMode};
use glitch::GlImg;
pub use engine::{Engine, Settings, SlotSet, SLOTS, VIS_LEN};
use modsrc::{LfoRate, Shape, Src, Trig, NUM_SRC};
use modules::{Kind, VocSet, NB};
use steps::Steps;

fn unit(name: impl Into<String>, def: f32) -> FloatParam {
    FloatParam::new(name, def, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
        .with_unit("%")
}

fn amt(name: impl Into<String>) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
        .with_value_to_string(Arc::new(|v| format!("{:+.0}", v * 100.0)))
}

fn ms(name: &str, def: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, def, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_unit(" ms")
        .with_value_to_string(Arc::new(|v| format!("{v:.0}")))
}

/// free LFO rate, stored 0..1 and shown in Hz
fn hz_param(name: &str) -> FloatParam {
    FloatParam::new(name, 0.4, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_value_to_string(Arc::new(|v| format!("{:.2} Hz", modsrc::lfo_hz(v))))
}

#[derive(Params)]
pub struct SlotParams {
    #[id = "kind"]
    pub kind: EnumParam<Kind>,
    #[id = "a"]
    pub a: FloatParam,
    #[id = "b"]
    pub b: FloatParam,
    #[id = "c"]
    pub c: FloatParam,
    #[id = "d"]
    pub d: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "srca"]
    pub src_a: EnumParam<Src>,
    #[id = "srcb"]
    pub src_b: EnumParam<Src>,
    #[id = "srcc"]
    pub src_c: EnumParam<Src>,
    #[id = "srcd"]
    pub src_d: EnumParam<Src>,
    #[id = "amta"]
    pub amt_a: FloatParam,
    #[id = "amtb"]
    pub amt_b: FloatParam,
    #[id = "amtc"]
    pub amt_c: FloatParam,
    #[id = "amtd"]
    pub amt_d: FloatParam,
    /// which machine of the device (TALK: 0 SPELL, 1 RADIO, 2 TALKBOX, 3 CLEAN)
    #[id = "mach"]
    pub mach: IntParam,
    #[id = "on"]
    pub on: BoolParam,
}

impl SlotParams {
    fn new(kind: Kind, vals: [f32; 4]) -> Self {
        SlotParams {
            kind: EnumParam::new("Module", kind),
            a: unit("A", vals[0]),
            b: unit("B", vals[1]),
            c: unit("C", vals[2]),
            d: unit("D", vals[3]),
            mix: unit("Mix", 1.0),
            src_a: EnumParam::new("A mod", Src::Off),
            src_b: EnumParam::new("B mod", Src::Off),
            src_c: EnumParam::new("C mod", Src::Off),
            src_d: EnumParam::new("D mod", Src::Off),
            amt_a: amt("A depth"),
            amt_b: amt("B depth"),
            amt_c: amt("C depth"),
            amt_d: amt("D depth"),
            mach: IntParam::new("Machine", 3, IntRange::Linear { min: 0, max: 4 }),
            on: BoolParam::new("On", true),
        }
    }
    pub fn val(&self, k: usize) -> &FloatParam {
        [&self.a, &self.b, &self.c, &self.d][k]
    }
    pub fn src(&self, k: usize) -> &EnumParam<Src> {
        [&self.src_a, &self.src_b, &self.src_c, &self.src_d][k]
    }
    pub fn amt(&self, k: usize) -> &FloatParam {
        [&self.amt_a, &self.amt_b, &self.amt_c, &self.amt_d][k]
    }
    fn snapshot(&self) -> SlotSet {
        let mut s = SlotSet { kind: self.kind.value(), mix: self.mix.value(), mach: self.mach.value().clamp(0, 4) as u8, on: self.on.value(), ..SlotSet::default() };
        for k in 0..4 {
            s.base[k] = self.val(k).value();
            s.src[k] = self.src(k).value();
            s.amt[k] = self.amt(k).value();
        }
        s
    }
}

#[derive(Params)]
pub struct VoxParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<EguiState>,
    #[persist = "steps"]
    pub steps: Arc<RwLock<Steps>>,
    /// how each device draws its surfaces (lines, pattern, dots, dither)
    #[persist = "looks"]
    pub looks: Arc<RwLock<px::Looks>>,
    /// name of the preset last loaded or saved
    #[persist = "preset"]
    pub preset: Arc<RwLock<String>>,
    /// the four MORPH states and the drawn path
    #[persist = "morph"]
    pub morph: Arc<RwLock<morph::Morph>>,

    #[nested(array, group = "Slot")]
    pub slots: [SlotParams; SLOTS],

    #[id = "carrier"]
    pub carrier: EnumParam<CarMode>,
    #[id = "wave"]
    pub wave: EnumParam<Wave>,
    #[id = "octave"]
    pub octave: IntParam,
    #[id = "detune"]
    pub detune: FloatParam,
    #[id = "glide"]
    pub glide: FloatParam,
    #[id = "spin"]
    pub spin: FloatParam,
    #[id = "key"]
    pub key: IntParam,
    #[id = "scale"]
    pub scale: EnumParam<Scale>,
    #[id = "bands"]
    pub bands: IntParam,
    #[id = "bw"]
    pub bw: FloatParam,
    #[id = "vatt"]
    pub vatt: FloatParam,
    #[id = "vrel"]
    pub vrel: FloatParam,
    #[id = "range"]
    pub range: FloatParam,
    #[id = "retro"]
    pub retro: BoolParam,

    #[id = "l1rate"]
    pub l1_rate: EnumParam<LfoRate>,
    #[id = "l1shape"]
    pub l1_shape: EnumParam<Shape>,
    #[id = "l2rate"]
    pub l2_rate: EnumParam<LfoRate>,
    #[id = "l2shape"]
    pub l2_shape: EnumParam<Shape>,
    #[id = "l1free"]
    pub l1_free: BoolParam,
    #[id = "l1hz"]
    pub l1_hz: FloatParam,
    #[id = "l2free"]
    pub l2_free: BoolParam,
    #[id = "l2hz"]
    pub l2_hz: FloatParam,
    #[id = "atk"]
    pub atk: FloatParam,
    #[id = "dec"]
    pub dec: FloatParam,
    #[id = "sus"]
    pub sus: FloatParam,
    #[id = "rel"]
    pub rel: FloatParam,
    #[id = "trig"]
    pub trig: EnumParam<Trig>,

    #[id = "errors"]
    pub errors: FloatParam,
    #[id = "errgrid"]
    pub err_grid: EnumParam<ErrGrid>,
    #[id = "errmode"]
    pub err_mode: EnumParam<ErrMode>,
    #[id = "glrate"]
    pub gl_rate: EnumParam<LfoRate>,
    #[id = "glimg"]
    pub gl_img: EnumParam<GlImg>,
    #[id = "glamt"]
    pub gl_amt: FloatParam,
    #[id = "mon"]
    pub morph_on: BoolParam,
    #[id = "mx"]
    pub morph_x: FloatParam,
    #[id = "my"]
    pub morph_y: FloatParam,
    #[id = "mloop"]
    pub morph_loop: EnumParam<morph::MorphLoop>,
    #[id = "mrate"]
    pub morph_rate: EnumParam<LfoRate>,
    #[id = "msize"]
    pub morph_size: FloatParam,
    #[id = "seed"]
    pub seed: IntParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
}

pub const KEYS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

impl Default for VoxParams {
    fn default() -> Self {
        // starter chain: vocoder > pitch > shift > drive > read > (empty)
        VoxParams {
            editor_state: EguiState::from_size(editor::WIDTH, editor::HEIGHT),
            steps: Arc::new(RwLock::new(Steps::default())),
            looks: Arc::new(RwLock::new(px::Looks::default())),
            preset: Arc::new(RwLock::new("ELECTRO VOX".into())),
            morph: Arc::new(RwLock::new(morph::Morph::default())),
            // one device to start: a plain electro vocoder, played by your own voice
            // (snapped to A minor) or by MIDI notes as soon as they come in
            slots: [
                SlotParams::new(Kind::Vocoder, [0.5, 0.0, 0.5, 0.65]),
                SlotParams::new(Kind::Off, [0.5, 0.5, 0.5, 0.0]),
                SlotParams::new(Kind::Off, [0.5, 0.5, 0.5, 0.0]),
                SlotParams::new(Kind::Off, [0.5, 0.5, 0.5, 0.0]),
                SlotParams::new(Kind::Off, [0.5, 0.5, 0.5, 0.0]),
                SlotParams::new(Kind::Off, [0.5, 0.5, 0.5, 0.0]),
            ],
            carrier: EnumParam::new("Carrier", CarMode::Track),
            wave: EnumParam::new("Wave", Wave::Saw),
            octave: IntParam::new("Octave", 0, IntRange::Linear { min: -2, max: 2 }),
            detune: unit("Detune", 0.15),
            glide: ms("Glide", 0.0, 0.0, 800.0),
            spin: unit("Spin-up", 0.0),
            key: IntParam::new("Key", 9, IntRange::Linear { min: 0, max: 11 })
                .with_value_to_string(Arc::new(|v| KEYS[v.rem_euclid(12) as usize].to_string())),
            scale: EnumParam::new("Scale", Scale::Minor),
            bands: IntParam::new("Bands", 20, IntRange::Linear { min: 4, max: NB as i32 }),
            bw: FloatParam::new("Bandwidth", 5.0, FloatRange::Skewed { min: 1.5, max: 16.0, factor: FloatRange::skew_factor(-1.0) })
                .with_value_to_string(Arc::new(|v| format!("x{:.1}", v / 5.0))),
            vatt: ms("Vocoder attack", 1.0, 0.1, 100.0),
            vrel: ms("Vocoder release", 15.0, 2.0, 1000.0),
            range: unit("Range", 0.5),
            retro: BoolParam::new("Retro", false),
            l1_rate: EnumParam::new("LFO1 rate", LfoRate::Quarter),
            l1_shape: EnumParam::new("LFO1 shape", Shape::Sine),
            l2_rate: EnumParam::new("LFO2 rate", LfoRate::B1),
            l2_shape: EnumParam::new("LFO2 shape", Shape::Misread),
            l1_free: BoolParam::new("LFO1 free", false),
            l1_hz: hz_param("LFO1 Hz"),
            l2_free: BoolParam::new("LFO2 free", false),
            l2_hz: hz_param("LFO2 Hz"),
            atk: ms("Attack", 5.0, 0.5, 2000.0),
            dec: ms("Decay", 200.0, 1.0, 4000.0),
            sus: unit("Sustain", 0.4),
            rel: ms("Release", 300.0, 1.0, 4000.0),
            trig: EnumParam::new("Env trigger", Trig::Voice),
            errors: unit("Errors", 0.0),
            err_grid: EnumParam::new("Error grid", ErrGrid::Eighth),
            err_mode: EnumParam::new("Error mode", ErrMode::Stutter),
            gl_rate: EnumParam::new("Glitch read", LfoRate::B1),
            gl_img: EnumParam::new("Glitch picture", GlImg::Disc),
            gl_amt: unit("Glitch damage", 0.5),
            morph_on: BoolParam::new("Morph", false),
            morph_x: unit("Morph X", 0.0),
            morph_y: unit("Morph Y", 0.0),
            morph_loop: EnumParam::new("Morph loop", morph::MorphLoop::Off),
            morph_rate: EnumParam::new("Morph rate", LfoRate::B2),
            morph_size: unit("Morph size", 0.5),
            seed: IntParam::new("Disc", 1, IntRange::Linear { min: 1, max: 99 }),
            mix: unit("Mix", 1.0),
            gain: FloatParam::new(
                "Output",
                util::db_to_gain(0.0),
                FloatRange::Skewed {
                    min: util::db_to_gain(-24.0),
                    max: util::db_to_gain(12.0),
                    factor: FloatRange::gain_skew_factor(-24.0, 12.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(30.0))
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_gain_to_db(1))
            .with_string_to_value(formatters::s2v_f32_gain_to_db()),
        }
    }
}

/// vocoder frequency range from the RANGE value: low 60..240 Hz, high 3..12 kHz
pub fn voc_range(v: f32) -> (f32, f32) {
    let lo = 240.0 * (0.25f32).powf(v);
    let hi = 3000.0 * (4.0f32).powf(v);
    (lo, hi)
}

impl VoxParams {
    pub fn settings(&self) -> Settings {
        let mut slots = [SlotSet::default(); SLOTS];
        for (d, p) in slots.iter_mut().zip(self.slots.iter()) {
            *d = p.snapshot();
        }
        let (lo, hi) = voc_range(self.range.value());
        Settings {
            slots,
            car: self.carrier.value(),
            wave: self.wave.value(),
            octave: self.octave.value(),
            detune: self.detune.value(),
            glide_ms: self.glide.value(),
            spin: self.spin.value(),
            key: self.key.value(),
            scale: self.scale.value(),
            voc: VocSet {
                bands: self.bands.value().clamp(4, NB as i32) as usize,
                q: self.bw.value(),
                att_ms: self.vatt.value(),
                rel_ms: self.vrel.value(),
                lo,
                hi,
                retro: self.retro.value(),
            },
            lfo: [(self.l1_rate.value(), self.l1_shape.value()), (self.l2_rate.value(), self.l2_shape.value())],
            lfo_free: [(self.l1_free.value(), self.l1_hz.value()), (self.l2_free.value(), self.l2_hz.value())],
            adsr: [self.atk.value(), self.dec.value(), self.sus.value(), self.rel.value()],
            trig: self.trig.value(),
            errors: self.errors.value(),
            err_grid: self.err_grid.value(),
            err_mode: self.err_mode.value(),
            gl_rate: self.gl_rate.value(),
            gl_img: self.gl_img.value(),
            gl_amt: self.gl_amt.value(),
            seed: self.seed.value() as u64,
        }
    }
}

/// What the audio thread tells the window.
pub struct Vis {
    pub ring: Vec<AtomicU32>,
    pub ring_w: AtomicUsize,
    /// per frame: VB output then VB input band levels, 4 per u32
    pub bands: Vec<AtomicU32>,
    pub eff: Vec<AtomicF32>,
    pub src: Vec<AtomicF32>,
    pub levels: Vec<AtomicF32>,
    pub misread: AtomicU32,
    pub steps: [AtomicI32; 2],
    pub det_f: AtomicF32,
    pub det_conf: AtomicF32,
    pub notes: AtomicU32,
    pub last_note: AtomicI32,
    /// GLITCH picture, 4 pixels per u32, and the read line 0..1
    pub gl_img: Vec<AtomicU32>,
    pub gl_scan: AtomicF32,
    /// chain error: gesture index + 1 (0 = none), progress, slices
    pub cerr: AtomicU32,
    pub cerr_prog: AtomicF32,
    /// SINGER per slot: what it sings (bank, word, syllable, singing bit) and its formants
    pub sing: Vec<AtomicU32>,
    pub sing_f: Vec<AtomicF32>,
    /// where the MORPH point is right now
    pub morph_x: AtomicF32,
    pub morph_y: AtomicF32,
}

impl Default for Vis {
    fn default() -> Self {
        Vis {
            ring: (0..VIS_LEN).map(|_| AtomicU32::new(0)).collect(),
            ring_w: AtomicUsize::new(0),
            bands: (0..VIS_LEN * engine::VB / 2).map(|_| AtomicU32::new(0)).collect(),
            eff: (0..SLOTS * 4).map(|_| AtomicF32::new(0.0)).collect(),
            src: (0..NUM_SRC).map(|_| AtomicF32::new(0.0)).collect(),
            levels: (0..NB).map(|_| AtomicF32::new(0.0)).collect(),
            misread: AtomicU32::new(0),
            steps: [AtomicI32::new(0), AtomicI32::new(0)],
            det_f: AtomicF32::new(0.0),
            det_conf: AtomicF32::new(0.0),
            notes: AtomicU32::new(0),
            last_note: AtomicI32::new(-1),
            gl_img: (0..glitch::GW * glitch::GH / 4).map(|_| AtomicU32::new(0)).collect(),
            gl_scan: AtomicF32::new(0.0),
            cerr: AtomicU32::new(0),
            cerr_prog: AtomicF32::new(0.0),
            sing: (0..SLOTS).map(|_| AtomicU32::new(0)).collect(),
            sing_f: (0..SLOTS * 3).map(|_| AtomicF32::new(500.0)).collect(),
            morph_x: AtomicF32::new(0.0),
            morph_y: AtomicF32::new(0.0),
        }
    }
}

pub struct DvdVox {
    params: Arc<VoxParams>,
    vis: Arc<Vis>,
    engine: Engine,
    local: Steps,
    morph_local: Box<morph::MorphLocal>,
    sr: f32,
    free_beat: f64,
    vis_copied: usize,
}

impl Default for DvdVox {
    fn default() -> Self {
        let mut local = Steps::default();
        local.sanitize();
        DvdVox {
            params: Arc::new(VoxParams::default()),
            vis: Arc::new(Vis::default()),
            engine: Engine::new(48000.0),
            local,
            morph_local: Box::default(),
            sr: 48000.0,
            free_beat: 0.0,
            vis_copied: 0,
        }
    }
}

impl Plugin for DvdVox {
    const NAME: &'static str = "dvd.vox";
    const VENDOR: &'static str = "DVD";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames { layout: Some("Stereo + carrier"), main_input: None, main_output: None, aux_inputs: &["Carrier"], aux_outputs: &[] },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.vis.clone())
    }

    fn initialize(&mut self, _layout: &AudioIOLayout, config: &BufferConfig, _context: &mut impl InitContext<Self>) -> bool {
        self.sr = config.sample_rate;
        self.engine = Engine::new(config.sample_rate);
        if let Ok(mut m) = self.params.steps.write() {
            m.sanitize();
            self.local = m.clone();
        }
        if let Ok(mut m) = self.params.morph.write() {
            m.sanitize();
            self.morph_local.copy_from(&m);
        }
        self.vis_copied = 0;
        true
    }

    fn reset(&mut self) {
        self.engine.all_notes_off();
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        if let Ok(m) = self.params.steps.try_read() {
            if m.rows.len() == self.local.rows.len() {
                self.local.copy_from(&m);
            }
        }
        let mut set = self.params.settings();
        let transport = context.transport();
        let tempo = transport.tempo.unwrap_or(120.0).max(20.0);
        let playing = transport.playing;
        let mut beat = if playing { transport.pos_beats().unwrap_or(self.free_beat) } else { self.free_beat };
        let inc = tempo / 60.0 / f64::from(self.sr);
        let mix = self.params.mix.value();

        // MORPH: the point (still or looping) mixes the four stored states
        {
            let p = &self.params;
            let lp = p.morph_loop.value();
            let (mx, my) = morph::position(lp, p.morph_x.value(), p.morph_y.value(), p.morph_size.value(), p.morph_rate.value(), beat, &self.morph_local);
            if let Ok(m) = p.morph.try_read() {
                self.morph_local.copy_from(&m);
            }
            if p.morph_on.value() {
                morph::apply(&mut set, &self.morph_local, mx, my);
            }
            self.vis.morph_x.store(mx, Ordering::Relaxed);
            self.vis.morph_y.store(my, Ordering::Relaxed);
        }

        #[cfg(feature = "demo")]
        {
            // the standalone has no MIDI: hold a chord so the vocoder speaks
            if self.engine.held_notes().count() == 0 {
                for n in [45, 57, 60, 64] {
                    self.engine.note_on(n, 0.8, &set);
                }
            }
        }
        let side: Option<&[f32]> = aux.inputs.first().and_then(|b| b.as_slice_immutable().first().map(|c| &**c));
        let mut next = context.next_event();
        for (i, mut frame) in buffer.iter_samples().enumerate() {
            while let Some(ev) = next {
                if ev.timing() as usize > i {
                    break;
                }
                match ev {
                    NoteEvent::NoteOn { note, velocity, .. } => self.engine.note_on(note as i32, velocity, &set),
                    NoteEvent::NoteOff { note, .. } => self.engine.note_off(note as i32, &set),
                    NoteEvent::Choke { note, .. } => self.engine.note_off(note as i32, &set),
                    _ => {}
                }
                next = context.next_event();
            }
            let gain = self.params.gain.smoothed.next();
            let mut it = frame.iter_mut();
            let (Some(l), Some(r)) = (it.next(), it.next()) else {
                continue;
            };
            #[allow(unused_mut)]
            let mut input = [*l, *r];
            #[cfg(feature = "demo")]
            {
                input = demo_voice(beat, tempo, self.sr);
            }
            let sc = side.map(|s| s.get(i).copied().unwrap_or(0.0)).unwrap_or(0.0);
            let wet = self.engine.process(&set, &self.local, input, sc, beat, tempo);
            *l = (wet[0] * mix + input[0] * (1.0 - mix)) * gain;
            *r = (wet[1] * mix + input[1] * (1.0 - mix)) * gain;
            beat += inc;
        }
        self.free_beat = beat;

        // ---- publish for the window ----
        let v = &self.vis;
        let e = &self.engine;
        if e.vis_w > self.vis_copied + VIS_LEN {
            self.vis_copied = e.vis_w - VIS_LEN;
        }
        while self.vis_copied < e.vis_w {
            let i = self.vis_copied;
            v.ring[i % VIS_LEN].store(e.vis[i % VIS_LEN], Ordering::Relaxed);
            let b = (i % VIS_LEN) * engine::VB * 2;
            for q in 0..engine::VB / 2 {
                let c = &e.vis_bands[b + q * 4..b + q * 4 + 4];
                let w = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                v.bands[(i % VIS_LEN) * engine::VB / 2 + q].store(w, Ordering::Relaxed);
            }
            self.vis_copied += 1;
        }
        v.ring_w.store(e.vis_w, Ordering::Release);
        for s in 0..SLOTS {
            for k in 0..4 {
                v.eff[s * 4 + k].store(e.eff[s][k], Ordering::Relaxed);
            }
        }
        for k in 0..NUM_SRC {
            v.src[k].store(e.src_v[k], Ordering::Relaxed);
        }
        for k in 0..NB {
            v.levels[k].store(e.levels[k], Ordering::Relaxed);
        }
        v.misread.store(e.misread_mask(), Ordering::Relaxed);
        v.steps[0].store(e.steps_idx[0] as i32, Ordering::Relaxed);
        v.steps[1].store(e.steps_idx[1] as i32, Ordering::Relaxed);
        let (f, c) = e.det_freq();
        v.det_f.store(f, Ordering::Relaxed);
        v.det_conf.store(c, Ordering::Relaxed);
        v.notes.store(e.held_notes().count() as u32, Ordering::Relaxed);
        v.last_note.store(e.held_notes().last().unwrap_or(-1), Ordering::Relaxed);
        for (i, a) in v.gl_img.iter().enumerate() {
            let c = &e.glitch.img[i * 4..i * 4 + 4];
            a.store(u32::from_le_bytes([c[0], c[1], c[2], c[3]]), Ordering::Relaxed);
        }
        v.gl_scan.store(e.glitch.scan, Ordering::Relaxed);
        // the READ device that is misreading right now (for the status line and its window)
        let mut cv = 0u32;
        let mut cp = 0.0;
        for (i, sl) in e.slots.iter().enumerate() {
            let r = &sl.read;
            if r.active {
                let g = chainerr::Gesture::ALL.iter().position(|&g| g == r.gest).unwrap_or(0) as u32 + 1;
                cv = g | (r.slices.min(255) << 8) | ((i as u32) << 16);
                cp = r.progress;
                break;
            }
        }
        v.cerr.store(cv, Ordering::Relaxed);
        v.cerr_prog.store(cp, Ordering::Relaxed);
        for (i, sl) in e.slots.iter().enumerate() {
            v.sing[i].store(sl.sing.view, Ordering::Relaxed);
            for j in 0..3 {
                v.sing_f[i * 3 + j].store(sl.sing.fview[j], Ordering::Relaxed);
            }
        }
        ProcessStatus::Normal
    }
}

/// A synthetic "voice" for the standalone screenshots: a buzzy source through
/// moving formants, syllables on the 1/8.
#[cfg(feature = "demo")]
fn demo_voice(beat: f64, tempo: f64, sr: f32) -> [f32; 2] {
    let t = beat * 60.0 / tempo;
    let syl = (beat * 2.0).floor() as i64;
    let ph = (beat * 2.0).fract() as f32;
    let f0 = [110.0, 123.5, 98.0, 130.8][(syl.rem_euclid(4)) as usize];
    let env = (ph * 12.0).min(1.0) * (1.0 - ph).powf(0.6);
    let mut s = 0.0;
    let formants = [[730.0, 1090.0], [270.0, 2290.0], [570.0, 840.0]][(syl.rem_euclid(3)) as usize];
    for h in 1..40 {
        let f = f0 * h as f32;
        if f > sr * 0.45 {
            break;
        }
        let g = formants.iter().map(|fm| 1.0 / (1.0 + ((f - fm) / 120.0).powi(2))).sum::<f32>() / h as f32;
        s += (std::f32::consts::TAU * f * t as f32).sin() * g;
    }
    let s = s * env * 0.6;
    [s, s]
}

impl ClapPlugin for DvdVox {
    const CLAP_ID: &'static str = "audio.dvd.dvd-vox";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Modular voice processor: vocoder, LPC, pitch, frequency shift, ring, drive, formants, combs, read errors");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::PitchShifter, ClapFeature::Distortion, ClapFeature::Glitch];
}

impl Vst3Plugin for DvdVox {
    const VST3_CLASS_ID: [u8; 16] = *b"dvdvox.chain.v01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift, Vst3SubCategory::Distortion, Vst3SubCategory::Stereo];
}

nih_export_clap!(DvdVox);
nih_export_vst3!(DvdVox);
