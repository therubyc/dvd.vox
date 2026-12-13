//! Presets: whole-plugin snapshots (factory ones built here, your own ones as
//! small JSON files in Documents/dvd.vox/presets), and per-machine presets for
//! the TALK machines.
//!
//! A preset stores plain values by parameter id. Anything a preset leaves out
//! goes back to a neutral start (empty slots, the parameter's default).

use crate::carrier::{CarMode, Scale, Wave};
use crate::chainerr::{ErrMode, ReadM};
use crate::glitch::GlImg;
use crate::modsrc::{LfoRate, Shape, Src, Trig};
use crate::modules::Kind;
use crate::steps::Steps;
use crate::talkm::TalkM;
use crate::vocm::VocM;
use crate::codec::CodecM;
use crate::{VoxParams, SLOTS};
use nih_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    #[serde(default)]
    pub values: BTreeMap<String, f32>,
    #[serde(default)]
    pub steps: Option<Steps>,
    #[serde(skip)]
    pub user: bool,
}

fn ix<E: Enum>(e: E) -> f32 {
    e.to_index() as f32
}

/// Builder for the factory presets: starts from the neutral state.
struct B(Preset);

impl B {
    fn new(name: &str) -> Self {
        let mut v = BTreeMap::new();
        for i in 1..=SLOTS {
            v.insert(format!("kind_{i}"), ix(Kind::Off));
            for p in ["a", "b", "c", "d"] {
                v.insert(format!("{p}_{i}"), 0.5);
            }
            for p in ["srca", "srcb", "srcc", "srcd"] {
                v.insert(format!("{p}_{i}"), ix(Src::Off));
            }
            for p in ["amta", "amtb", "amtc", "amtd"] {
                v.insert(format!("{p}_{i}"), 0.0);
            }
            v.insert(format!("mix_{i}"), 1.0);
            v.insert(format!("mach_{i}"), 3.0);
            v.insert(format!("on_{i}"), 1.0);
        }
        B(Preset { name: name.into(), values: v, steps: None, user: false })
    }
    fn set(mut self, id: &str, v: f32) -> Self {
        self.0.values.insert(id.into(), v);
        self
    }
    /// slot n (1..6): device, its four values
    fn dev(mut self, n: usize, k: Kind, vals: [f32; 4]) -> Self {
        self.0.values.insert(format!("kind_{n}"), ix(k));
        for (p, v) in ["a", "b", "c", "d"].iter().zip(vals) {
            self.0.values.insert(format!("{p}_{n}"), v);
        }
        self
    }
    fn talk(self, n: usize, m: TalkM, vals: Option<[f32; 4]>) -> Self {
        let v = vals.unwrap_or(m.defaults());
        self.dev(n, Kind::Talk, v).set(&format!("mach_{n}"), m as u8 as f32)
    }
    fn modu(mut self, n: usize, k: usize, s: Src, amt: f32) -> Self {
        let l = ["a", "b", "c", "d"][k];
        self.0.values.insert(format!("src{l}_{n}"), ix(s));
        self.0.values.insert(format!("amt{l}_{n}"), amt);
        self
    }
    fn mix(self, n: usize, m: f32) -> Self {
        self.set(&format!("mix_{n}"), m)
    }
    #[allow(clippy::too_many_arguments)]
    fn car(self, c: CarMode, w: Wave, bands: i32, q: f32, att: f32, rel: f32, detune: f32, retro: bool) -> Self {
        self.set("carrier", ix(c))
            .set("wave", ix(w))
            .set("bands", bands as f32)
            .set("bw", q)
            .set("vatt", att)
            .set("vrel", rel)
            .set("detune", detune)
            .set("retro", if retro { 1.0 } else { 0.0 })
    }
    fn read(self, n: usize, m: ErrMode, vals: [f32; 4]) -> Self {
        self.dev(n, Kind::Read, vals).set(&format!("mach_{n}"), ReadM::index(m) as f32)
    }
    fn done(self) -> Preset {
        self.0
    }
}

pub fn factory() -> Vec<Preset> {
    use CarMode::*;
    vec![
        B::new("ELECTRO VOX").dev(1, Kind::Vocoder, [0.5, 0.0, 0.5, 0.65]).car(Track, Wave::Saw, 20, 5.0, 1.0, 15.0, 0.15, false).done(),
        // sing into it: your melody, snapped to the key, two octaves down on a
        // bright saw. The vowels stay yours, the pitch turns into a machine.
        B::new("DEEP SINGER")
            .dev(1, Kind::Vocoder, [0.5, 0.0, 0.55, 0.62])
            .set("mach_1", 0.0)
            .car(Track, Wave::Saw, 24, 5.0, 1.0, 20.0, 0.08, false)
            .set("octave", -2.0)
            .set("key", 8.0)
            .set("scale", ix(Scale::Minor))
            .set("glide", 15.0)
            .set("range", 0.75)
            .set("gain", 1.6)
            .done(),
        B::new("ROBOT 83")
            .dev(1, Kind::Vocoder, [0.55, 0.0, 0.3, 0.6])
            .dev(2, Kind::Drive, [0.25, 0.0, 0.6, 0.0])
            .car(Track, Wave::Saw, 10, 4.0, 2.0, 40.0, 0.0, true)
            .set("scale", ix(Scale::Root))
            .done(),
        B::new("DETROIT")
            .dev(1, Kind::Vocoder, [0.5, 0.0, 0.4, 0.65])
            .dev(2, Kind::Shift, [0.53, 0.0, 0.0, 0.6])
            .car(Track, Wave::Buzz, 12, 5.0, 1.0, 60.0, 0.1, true)
            .set("scale", ix(Scale::Fifth))
            .done(),
        B::new("CHOIR MACHINE")
            .dev(1, Kind::Vocoder, [0.45, 0.0, 0.25, 0.5])
            .dev(2, Kind::Comb, [0.5, 0.45, 0.6, 0.6])
            .mix(2, 0.4)
            .car(Track, Wave::Choir, 20, 5.0, 15.0, 250.0, 0.6, false)
            .done(),
        B::new("WHISPER")
            .dev(1, Kind::Vocoder, [0.5, 0.1, 0.9, 0.7])
            .car(Track, Wave::Noise, 24, 3.0, 1.0, 80.0, 0.0, false)
            .done(),
        B::new("TOY SPELLER")
            .talk(1, TalkM::Spell, None)
            .modu(1, 1, Src::Step1, 0.4)
            .dev(2, Kind::Shift, [0.6, 0.6, 0.5, 0.3])
            .modu(2, 0, Src::Lfo2, 0.15)
            .car(Track, Wave::Buzz, 20, 5.0, 1.0, 30.0, 0.2, false)
            .done(),
        B::new("RADIO GHOST")
            .talk(1, TalkM::Radio, None)
            .modu(1, 1, Src::Glitch, 0.3)
            .dev(2, Kind::Comb, [0.5, 0.3, 0.7, 0.4])
            .mix(2, 0.35)
            .car(Track, Wave::Buzz, 20, 5.0, 1.0, 15.0, 0.1, false)
            .done(),
        B::new("TALKBOX FUNK")
            .talk(1, TalkM::Talkbox, None)
            .modu(1, 1, Src::Follow, 0.3)
            .dev(2, Kind::Drive, [0.3, 0.0, 0.55, 0.0])
            .car(Track, Wave::Square, 20, 5.0, 1.0, 15.0, 0.1, false)
            .set("glide", 40.0)
            .done(),
        B::new("DVD SINGER")
            .dev(1, Kind::Singer, [0.9, 0.6, 0.5, 0.7])
            .set("mach_1", 0.0)
            .read(2, ErrMode::Stutter, [0.25, 0.5, 0.0, 0.5])
            .done(),
        B::new("BROKEN DISC")
            .dev(1, Kind::Vocoder, [0.5, 0.25, 0.35, 0.62])
            .read(2, ErrMode::Stutter, [0.45, 0.5, 0.0, 0.5])
            .car(Track, Wave::Saw, 20, 5.0, 1.0, 15.0, 0.15, false)
            .done(),
        B::new("SCRATCH TAPE")
            .dev(1, Kind::Vocoder, [0.5, 0.0, 0.5, 0.65])
            .read(2, ErrMode::Scratch, [0.5, 0.0, 0.33, 0.5])
            .car(Track, Wave::Buzz, 20, 5.0, 1.0, 15.0, 0.15, true)
            .done(),
        B::new("BARBER POLE")
            .dev(1, Kind::Vocoder, [0.5, 0.0, 0.5, 0.65])
            .dev(2, Kind::Shift, [0.65, 0.85, 0.7, 0.5])
            .modu(2, 0, Src::Lfo1, 0.2)
            .car(Track, Wave::Saw, 20, 5.0, 1.0, 15.0, 0.15, false)
            .set("l1free", 1.0)
            .set("l1hz", 0.3)
            .set("l1shape", ix(Shape::Tri))
            .done(),
        B::new("GLITCH SINGER")
            .talk(1, TalkM::Clean, None)
            .dev(2, Kind::Pitch, [0.6458, 0.4, 0.2, 0.15])
            .modu(2, 2, Src::Glitch, 0.5)
            .mix(2, 0.6)
            .car(Track, Wave::Saw, 20, 5.0, 1.0, 15.0, 0.15, false)
            .set("glimg", ix(GlImg::Bars))
            .set("glrate", ix(LfoRate::Half))
            .read(3, ErrMode::Glitch, [0.35, 1.0, 0.0, 0.5])
            .done(),
        B::new("ENV PUMP")
            .dev(1, Kind::Vocoder, [0.5, 0.0, 0.5, 0.65])
            .modu(1, 3, Src::Adsr, 0.4)
            .dev(2, Kind::Vowel, [0.5, 0.5, 0.6, 0.3])
            .modu(2, 0, Src::Adsr, 0.8)
            .car(Track, Wave::Saw, 20, 5.0, 1.0, 15.0, 0.15, false)
            .set("trig", ix(Trig::Voice))
            .set("atk", 5.0)
            .set("dec", 300.0)
            .set("sus", 0.2)
            .done(),
    ]
}

/// Where your own presets live: Documents/dvd.vox/presets
pub fn user_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join("Documents").join("dvd.vox").join("presets"))
}

pub fn load_user() -> Vec<Preset> {
    let mut out = Vec::new();
    let Some(dir) = user_dir() else { return out };
    let Ok(rd) = std::fs::read_dir(&dir) else { return out };
    let mut files: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().map(|x| x == "json").unwrap_or(false)).collect();
    files.sort();
    for f in files {
        if let Ok(txt) = std::fs::read_to_string(&f) {
            if let Ok(mut p) = serde_json::from_str::<Preset>(&txt) {
                p.user = true;
                if p.name.is_empty() {
                    p.name = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                }
                out.push(p);
            }
        }
    }
    out
}

/// Everything the plugin is set to right now.
pub fn capture(params: &VoxParams, name: &str) -> Preset {
    let mut values = BTreeMap::new();
    for (id, ptr, _) in params.param_map() {
        // SAFETY: the pointers come from the params object we hold
        let v = unsafe { ptr.unmodulated_plain_value() };
        values.insert(id, v);
    }
    let steps = params.steps.read().ok().map(|s| s.clone());
    Preset { name: name.into(), values, steps, user: true }
}

fn file_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if s.is_empty() {
        "preset".into()
    } else {
        s
    }
}

pub fn save(p: &Preset) -> std::io::Result<PathBuf> {
    let dir = user_dir().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no home folder"))?;
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.json", file_name(&p.name)));
    let txt = serde_json::to_string_pretty(p).map_err(std::io::Error::other)?;
    std::fs::write(&path, txt)?;
    Ok(path)
}

/// Set every parameter from a preset (from the editor). Parameters the preset
/// does not name go back to their defaults.
pub fn apply(p: &Preset, params: &VoxParams, ctx: &dyn GuiContext) {
    for (id, ptr, _) in params.param_map() {
        // SAFETY: as above, and the GUI context is the plugin's own
        unsafe {
            let norm = match p.values.get(&id) {
                Some(v) => ptr.preview_normalized(*v),
                None => ptr.default_normalized_value(),
            };
            ctx.raw_begin_set_parameter(ptr);
            ctx.raw_set_parameter_normalized(ptr, norm);
            ctx.raw_end_set_parameter(ptr);
        }
    }
    if let Ok(mut s) = params.steps.write() {
        let mut new = p.steps.clone().unwrap_or_default();
        new.sanitize();
        *s = new;
    }
}

/// Presets for one TALK machine: four values and up to two modulations.
pub struct MPre {
    pub name: &'static str,
    pub vals: [f32; 4],
    pub mods: &'static [(usize, Src, f32)],
}

pub fn machine_presets(kind: Kind, m: u8) -> &'static [MPre] {
    match kind {
        Kind::Talk => talk_presets(TalkM::from(m)),
        Kind::Vocoder => voc_presets(VocM::from(m)),
        Kind::Codec => codec_presets(CodecM::from(m)),
        Kind::Singer => &[
            MPre { name: "CHANT", vals: [0.1, 0.33, 0.0, 0.3], mods: &[] },
            MPre { name: "DA BA", vals: [0.5, 0.6, 0.3, 0.6], mods: &[] },
            MPre { name: "ROBOT", vals: [0.9, 0.6, 0.0, 1.0], mods: &[] },
            MPre { name: "MELODY", vals: [0.9, 0.4, 0.8, 0.4], mods: &[] },
        ],
        Kind::Read => &[
            MPre { name: "LIGHT", vals: [0.2, 0.5, 0.0, 0.5], mods: &[] },
            MPre { name: "BUSY", vals: [0.7, 1.0, 0.0, 0.6], mods: &[] },
            MPre { name: "HANG", vals: [0.45, 0.0, 1.0, 0.4], mods: &[] },
            MPre { name: "DARK", vals: [0.45, 0.5, 0.33, 0.1], mods: &[] },
        ],
        _ => &[],
    }
}

pub fn voc_presets(m: VocM) -> &'static [MPre] {
    match m {
        VocM::Bank => &[
            MPre { name: "CLEAR", vals: [0.5, 0.0, 0.6, 0.7], mods: &[] },
            MPre { name: "WARM", vals: [0.45, 0.0, 0.35, 0.45], mods: &[] },
            MPre { name: "SMALL", vals: [0.72, 0.0, 0.5, 0.7], mods: &[] },
            MPre { name: "BROKEN", vals: [0.5, 0.5, 0.5, 0.65], mods: &[(1, Src::Glitch, 0.3)] },
        ],
        VocM::Fft => &[
            MPre { name: "READABLE", vals: [0.5, 0.1, 0.6, 0.55], mods: &[] },
            MPre { name: "ROBOT", vals: [0.5, 0.0, 0.4, 0.12], mods: &[] },
            MPre { name: "GHOST", vals: [0.55, 0.45, 0.7, 0.85], mods: &[] },
            MPre { name: "FREEZE", vals: [0.5, 0.95, 0.4, 0.4], mods: &[(1, Src::Step1, 0.2)] },
        ],
        VocM::Formant => &[
            MPre { name: "SINGER", vals: [0.5, 0.4, 0.5, 0.6], mods: &[] },
            MPre { name: "WHISTLE", vals: [0.55, 0.85, 0.3, 0.7], mods: &[] },
            MPre { name: "SLIDE", vals: [0.5, 0.35, 0.5, 0.15], mods: &[] },
            MPre { name: "GIANT", vals: [0.25, 0.45, 0.4, 0.5], mods: &[(0, Src::Lfo2, 0.1)] },
        ],
    }
}

pub fn codec_presets(m: CodecM) -> &'static [MPre] {
    match m {
        CodecM::Sine => &[
            MPre { name: "WHISTLE", vals: [0.5, 0.6, 0.1, 0.0], mods: &[] },
            MPre { name: "SINGING", vals: [0.5, 0.45, 0.2, 0.9], mods: &[] },
            MPre { name: "ORGAN", vals: [0.4, 0.3, 0.6, 1.0], mods: &[] },
            MPre { name: "BUZZ", vals: [0.55, 0.8, 0.95, 0.3], mods: &[(0, Src::Lfo1, 0.1)] },
        ],
        CodecM::Cvsd => &[
            MPre { name: "FIELD", vals: [0.45, 0.5, 0.05, 0.5], mods: &[] },
            MPre { name: "GRAVEL", vals: [0.1, 0.7, 0.1, 0.4], mods: &[] },
            MPre { name: "TAPE", vals: [0.75, 0.3, 0.0, 0.7], mods: &[] },
            MPre { name: "CRACKLE", vals: [0.3, 0.6, 0.6, 0.5], mods: &[(2, Src::Glitch, 0.3)] },
        ],
        CodecM::Gsm => &[
            MPre { name: "PHONE", vals: [0.5, 0.1, 0.0, 0.1], mods: &[] },
            MPre { name: "BAD LINE", vals: [0.7, 0.55, 0.0, 0.5], mods: &[] },
            MPre { name: "HD CALL", vals: [0.0, 0.0, 1.0, 0.0], mods: &[] },
            MPre { name: "ROBOT", vals: [1.0, 0.3, 0.2, 0.7], mods: &[(1, Src::Step1, 0.3)] },
        ],
    }
}

pub fn talk_presets(m: TalkM) -> &'static [MPre] {
    match m {
        TalkM::Spell => &[
            MPre { name: "TOY", vals: [0.33, 0.25, 0.8, 0.5], mods: &[] },
            MPre { name: "TEACHER", vals: [0.5, 0.1, 0.6, 0.7], mods: &[(0, Src::Lfo1, 0.2)] },
            MPre { name: "BROKEN TOY", vals: [0.2, 0.7, 0.9, 0.3], mods: &[(1, Src::Step1, 0.4)] },
            MPre { name: "FAST TALK", vals: [0.9, 0.3, 0.5, 0.6], mods: &[(0, Src::Rand, 0.3)] },
        ],
        TalkM::Radio => &[
            MPre { name: "FIELD", vals: [0.0, 0.15, 0.5, 0.4], mods: &[] },
            MPre { name: "BAD SIGNAL", vals: [0.0, 0.6, 0.5, 0.3], mods: &[(1, Src::Glitch, 0.4)] },
            MPre { name: "LOW BAND", vals: [0.3, 0.1, 0.4, 0.1], mods: &[] },
            MPre { name: "SPY", vals: [0.0, 0.3, 0.8, 0.7], mods: &[(3, Src::Lfo2, 0.3)] },
        ],
        TalkM::Talkbox => &[
            MPre { name: "FUNK", vals: [0.45, 0.4, 0.15, 0.35], mods: &[] },
            MPre { name: "WAH MOUTH", vals: [0.45, 0.5, 0.1, 0.3], mods: &[(1, Src::Follow, 0.4)] },
            MPre { name: "LONG TUBE", vals: [0.85, 0.3, 0.25, 0.5], mods: &[] },
            MPre { name: "DIRTY", vals: [0.35, 0.45, 0.3, 0.8], mods: &[(1, Src::Adsr, 0.3)] },
        ],
        TalkM::Clean => &[
            MPre { name: "HI-FI", vals: [1.0, 0.0, 0.4, 0.0], mods: &[] },
            MPre { name: "8 BIT", vals: [0.6, 0.6, 0.3, 0.2], mods: &[] },
            MPre { name: "STEPPER", vals: [0.7, 0.2, 0.4, 0.5], mods: &[(3, Src::Step1, 0.4)] },
            MPre { name: "MELT", vals: [0.4, 0.3, 0.6, 0.3], mods: &[(0, Src::Lfo1, 0.4)] },
        ],
    }
}
