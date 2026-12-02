//! The window: devices as little machines in a row (signal flows left to right),
//! the selected one opened big underneath, the playable mod devices at the
//! bottom. All graphics are pixel-native (see px.rs); text sits on top.

use crate::carrier::{CarMode, Scale, Wave};
use crate::engine::VB;
use crate::modsrc::{LfoRate, Shape, Src, Trig, NUM_SRC};
use crate::modules::{self, Kind};
use crate::talkm::TalkM;
use crate::vocm::VocM;
use crate::codec::CodecM;
use crate::singer::SingM;
use crate::chainerr::{cells_of, ErrGrid, ReadM};
use crate::morph::MorphLoop;

#[path = "talkart.rs"]
mod talkart;
#[path = "icons.rs"]
mod icons;
use icons::Icon;
use crate::px::{Al, Look, Looks, Px, ACC, DESK, DLBL, F, INK, LBL, LH, LW, MID, PAL, WHITE, WIN};
use crate::presets::{self, Preset};
use crate::steps::{Steps, MAX_STEPS};
use crate::{voc_range, SlotParams, Vis, VoxParams, KEYS, SLOTS, VIS_LEN};
use nih_plug::prelude::*;
use nih_plug_egui::egui::{self, Align2, Color32, ColorImage, FontFamily, FontId, Pos2, Rect, Response, Sense, TextureHandle, TextureOptions, Vec2};
use nih_plug_egui::create_egui_editor;
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub const WIDTH: u32 = (LW * 2) as u32;
pub const HEIGHT: u32 = (LH * 2) as u32;
const HIST: usize = 120;

#[derive(Clone, Copy, PartialEq)]
enum Sel {
    Slot(usize),
    Carrier,
    Morph,
    Lfo(usize),
}

/// device type chooser: slot, position
#[derive(Clone, Copy, PartialEq)]
struct Menu(usize, i32, i32);

struct Ui {
    tex: Option<TextureHandle>,
    img: ColorImage,
    px: Px,
    sel: Sel,
    menu: Option<Menu>,
    /// the preset list is open
    pmenu: bool,
    presets: Vec<Preset>,
    /// typing a name for a new preset
    saving: Option<String>,
    note: Option<(String, f64)>,
    hist: Vec<Vec<f32>>,
    hist_w: usize,
    out_s: [f32; VB],
    in_s: [f32; VB],
    step_row: usize,
    /// the path being drawn on the morph pad
    rec: Vec<[f32; 2]>,
}

pub fn create(params: Arc<VoxParams>, vis: Arc<Vis>) -> Option<Box<dyn Editor>> {
    let state = Ui {
        tex: None,
        img: ColorImage::new([LW, LH], Color32::BLACK),
        px: Px::new(),
        sel: Sel::Slot(0),
        menu: None,
        pmenu: false,
        presets: Vec::new(),
        saving: None,
        note: None,
        hist: vec![vec![0.0; HIST]; NUM_SRC],
        hist_w: 0,
        out_s: [0.0; VB],
        in_s: [0.0; VB],
        step_row: 0,
        rec: Vec::new(),
    };
    create_egui_editor(
        params.editor_state.clone(),
        state,
        |ctx, st| {
            // every time the window opens it gets a new egui context; a texture
            // from the previous window would point into the old one and stay invisible
            st.tex = None;
            st.presets = all_presets();
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert("inter".to_owned(), Arc::new(egui::FontData::from_static(include_bytes!("../assets/Inter-Medium.ttf"))));
            fonts.font_data.insert("mono".to_owned(), Arc::new(egui::FontData::from_static(include_bytes!("../assets/JetBrainsMono-Regular.ttf"))));
            fonts.families.insert(FontFamily::Name("inter".into()), vec!["inter".to_owned(), "mono".to_owned()]);
            fonts.families.insert(FontFamily::Name("mono".into()), vec!["mono".to_owned(), "inter".to_owned()]);
            fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".to_owned());
            fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "mono".to_owned());
            ctx.set_fonts(fonts);
        },
        move |ctx, setter, st| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(Color32::from_rgb(0, 0, 170)))
                .show(ctx, |ui| draw(ui, setter, &params, &vis, st));
            ctx.request_repaint();
        },
    )
}

// ------------------------------------------------------------------ helpers

/// the fixed shading of each device type
fn kind_look(k: Kind) -> Look {
    match k {
        Kind::Vocoder | Kind::Ring | Kind::Comb => Look::Lines,
        Kind::Talk | Kind::Read => Look::Dither,
        Kind::Singer => Look::Pattern,
        Kind::Codec | Kind::Pitch => Look::Dots,
        _ => Look::Pattern,
    }
}

/// neighbouring parameters get a different shading than each other
fn param_look(base: Look, k: usize) -> Look {
    let mut l = base;
    for _ in 0..(k + 1) {
        l = l.next();
    }
    l
}

fn col(c: u8) -> Color32 {
    let p = PAL[c as usize];
    Color32::from_rgb(p[0], p[1], p[2])
}

fn font(f: F) -> FontId {
    match f {
        F::Title => FontId::new(14.0, FontFamily::Name("inter".into())),
        F::Label => FontId::new(12.0, FontFamily::Name("inter".into())),
        F::Mono => FontId::new(12.0, FontFamily::Name("mono".into())),
        F::Small => FontId::new(10.5, FontFamily::Name("mono".into())),
    }
}

fn lr(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect::from_min_size(Pos2::new(x as f32 * 2.0, y as f32 * 2.0), Vec2::new(w as f32 * 2.0, h as f32 * 2.0))
}

fn hit(ui: &egui::Ui, id: impl std::hash::Hash, x: i32, y: i32, w: i32, h: i32, sense: Sense) -> Response {
    ui.interact(lr(x, y, w, h), ui.id().with(id), sense)
}

fn set_plain<P: Param>(setter: &ParamSetter, p: &P, v: P::Plain) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

fn set_norm<P: Param>(setter: &ParamSetter, p: &P, v: f32) {
    setter.begin_set_parameter(p);
    setter.set_parameter_normalized(p, v);
    setter.end_set_parameter(p);
}

/// Drag left/right to change (shift = fine), double click resets. Stepped
/// params with few steps (choices, switches) cycle instead: click = next,
/// right click = back, wheel.
/// Drag through a stepped value: every `per` pixels (right or up) one step.
fn step_drag<P: Param>(ui: &egui::Ui, setter: &ParamSetter, p: &P, resp: &Response, id: egui::Id, d: f32, per: f32) {
    let Some(n) = p.step_count() else { return };
    if resp.drag_started() {
        ui.data_mut(|m| m.insert_temp(id, (p.unmodulated_normalized_value(), 0.0f32)));
        setter.begin_set_parameter(p);
    }
    if resp.dragged() {
        let (v0, acc) = ui.data(|m| m.get_temp::<(f32, f32)>(id)).unwrap_or((p.unmodulated_normalized_value(), 0.0));
        let acc = acc + d;
        ui.data_mut(|m| m.insert_temp(id, (v0, acc)));
        let cur0 = (v0 * n as f32).round() as i32;
        let next = (cur0 + (acc / per).round() as i32).clamp(0, n as i32);
        let nv = next as f32 / n as f32;
        if (nv - p.unmodulated_normalized_value()).abs() > 1e-6 {
            setter.set_parameter_normalized(p, nv);
        }
    }
    if resp.drag_stopped() {
        setter.end_set_parameter(p);
    }
}

fn drive<P: Param>(ui: &egui::Ui, setter: &ParamSetter, p: &P, resp: &Response, width_px: f32) {
    if let Some(n) = p.step_count().filter(|n| *n <= 16) {
        // drag left/right (or up/down) runs through the values
        let d = resp.drag_delta();
        step_drag(ui, setter, p, resp, resp.id.with("step"), d.x - d.y, 9.0);
        let dir = if resp.clicked() {
            1
        } else if resp.secondary_clicked() {
            -1
        } else if resp.hovered() {
            let d = ui.input(|i| i.raw_scroll_delta.y);
            if d > 0.0 {
                -1
            } else if d < 0.0 {
                1
            } else {
                0
            }
        } else {
            0
        };
        if dir != 0 {
            let cur = (p.unmodulated_normalized_value() * n as f32).round() as i32;
            let next = (cur + dir).rem_euclid(n as i32 + 1);
            set_norm(setter, p, next as f32 / n as f32);
        }
        return;
    }
    if resp.double_clicked() {
        set_norm(setter, p, p.default_normalized_value());
        return;
    }
    if resp.drag_started() {
        setter.begin_set_parameter(p);
    }
    if resp.dragged() {
        let fine = if ui.input(|i| i.modifiers.shift) { 0.2 } else { 1.0 };
        let v = (p.unmodulated_normalized_value() + resp.drag_delta().x / width_px * fine).clamp(0.0, 1.0);
        setter.set_parameter_normalized(p, v);
    }
    if resp.drag_stopped() {
        setter.end_set_parameter(p);
    }
}

/// Mod depth: drag, double click = exactly 0. Bipolar depths go -100..+100
/// over the width, others 0..100.
fn drive_amt(ui: &egui::Ui, setter: &ParamSetter, p: &FloatParam, resp: &Response, width_px: f32, bipolar: bool) {
    if resp.double_clicked() {
        set_plain(setter, p, 0.0);
        return;
    }
    if resp.drag_started() {
        setter.begin_set_parameter(p);
    }
    if resp.dragged() {
        let fine = if ui.input(|i| i.modifiers.shift) { 0.2 } else { 1.0 };
        let span = if bipolar { 2.0 } else { 1.0 };
        let lo = if bipolar { -1.0 } else { 0.0 };
        let v = (p.unmodulated_plain_value().max(lo) + resp.drag_delta().x / width_px * span * fine).clamp(lo, 1.0);
        setter.set_parameter(p, v);
    }
    if resp.drag_stopped() {
        setter.end_set_parameter(p);
    }
}

/// A value bar: a well, the filled part in the device's look, modulation as a
/// red tick that stays inside the well plus a thin red range line under it.
#[allow(clippy::too_many_arguments)]
fn bar_px(px: &mut Px, x: i32, y: i32, w: i32, h: i32, v: f32, eff: Option<f32>, look: Look) {
    px.rect(x, y, w, h, INK);
    let fw = ((w - 2) as f32 * v.clamp(0.0, 1.0)).round() as i32;
    px.tone(x + 1, y + 1, fw, h - 2, 0.6, INK, look);
    if let Some(e) = eff {
        let ex = x + 1 + ((w - 3) as f32 * e.clamp(0.0, 1.0)).round() as i32;
        px.vline(ex, y + 1, y + h - 2, ACC);
        let bx = x + 1 + ((w - 3) as f32 * v.clamp(0.0, 1.0)).round() as i32;
        px.hline(bx.min(ex), bx.max(ex), y + h + 1, ACC);
    }
}

#[allow(clippy::too_many_arguments)]
fn win(px: &mut Px, x: i32, y: i32, w: i32, h: i32, title: &str, sub: &str, act: bool) {
    px.fill(x + 3, y + 3, w, h, INK);
    px.fill(x, y, w, h, WIN);
    px.rect(x, y, w, h, INK);
    if act {
        px.fill(x + 1, y + 1, w - 2, 10, ACC);
    }
    px.hline(x, x + w - 1, y + 11, INK);
    px.rect(x + 3, y + 3, 6, 6, if act { WHITE } else { INK });
    px.t(x + 12, y + 1, title, F::Title, if act { WHITE } else { INK }, Al::L);
    if !sub.is_empty() {
        px.t(x + w - 4, y + 2, sub, F::Label, if act { WHITE } else { LBL }, Al::R);
    }
}

#[allow(clippy::too_many_arguments)]
fn button(px: &mut Px, ui: &egui::Ui, id: impl std::hash::Hash, x: i32, y: i32, w: i32, label: &str, on: bool) -> Response {
    let r = hit(ui, id, x, y, w, 9, Sense::click_and_drag());
    px.fill(x + 1, y + 1, w, 9, INK);
    px.fill(x, y, w, 9, if on { ACC } else { WIN });
    px.rect(x, y, w, 9, INK);
    px.t(x + w / 2, y, label, F::Small, if on { WHITE } else { INK }, Al::C);
    r
}

/// A button with a symbol instead of a word. `sense` lets a button also be dragged.
#[allow(clippy::too_many_arguments)]
fn ibutton(px: &mut Px, ui: &egui::Ui, id: impl std::hash::Hash, x: i32, y: i32, w: i32, icon: Icon, on: bool, sense: Sense) -> Response {
    let r = hit(ui, id, x, y, w, 9, sense);
    px.fill(x + 1, y + 1, w, 9, INK);
    px.fill(x, y, w, 9, if on { ACC } else { WIN });
    px.rect(x, y, w, 9, INK);
    icons::draw(px, icon, x + 2, y + 2, w - 4, 5, if on { WHITE } else { INK });
    r
}

fn hash(a: usize) -> u32 {
    let mut x = a as u32 ^ 0x9E37_79B9;
    x = (x ^ (x >> 16)).wrapping_mul(0x7FEB_352D);
    x ^ (x >> 15)
}

fn band_at(vis: &Vis, frame: usize, side: usize, k: usize) -> f32 {
    let i = frame % VIS_LEN;
    let idx = side * VB + k;
    let w = vis.bands[i * VB / 2 + idx / 4].load(Ordering::Relaxed);
    ((w >> ((idx % 4) * 8)) & 0xFF) as f32 / 255.0
}

fn frame_level(vis: &Vis, f: usize, side: usize) -> f32 {
    (0..VB).map(|k| band_at(vis, f, side, k)).fold(0.0, f32::max)
}

fn misread_at(vis: &Vis, f: usize) -> bool {
    let v = vis.ring[f % VIS_LEN].load(Ordering::Relaxed);
    (v >> 8) & 0x3F != 0 || v & (1 << 15) != 0
}

fn lp_name(l: MorphLoop) -> &'static str {
    match l {
        MorphLoop::Off => "still",
        MorphLoop::Circle => "circle",
        MorphLoop::Eight => "eight",
        MorphLoop::Square => "square",
        MorphLoop::Wander => "wander",
        MorphLoop::Path => "path",
    }
}

fn rate_label(r: LfoRate) -> &'static str {
    match r {
        LfoRate::B4 => "4 bar",
        LfoRate::B2 => "2 bar",
        LfoRate::B1 => "1 bar",
        LfoRate::Half => "1/2",
        LfoRate::QuarterD => "1/4.",
        LfoRate::Quarter => "1/4",
        LfoRate::QuarterT => "1/4t",
        LfoRate::EighthD => "1/8.",
        LfoRate::Eighth => "1/8",
        LfoRate::EighthT => "1/8t",
        LfoRate::Sixteenth => "1/16",
        LfoRate::SixteenthT => "1/16t",
        LfoRate::ThirtySecond => "1/32",
    }
}

fn shape_label(s: Shape) -> &'static str {
    match s {
        Shape::Sine => "sine",
        Shape::Tri => "tri",
        Shape::Up => "ramp up",
        Shape::Down => "ramp down",
        Shape::Square => "square",
        Shape::Sh => "s&h",
        Shape::Drift => "drift",
        Shape::Misread => "misread",
    }
}

// ------------------------------------------------------------------ models

/// One-click settings per device: name + the four values.
pub fn models(k: Kind) -> &'static [(&'static str, [f32; 4])] {
    match k {
        Kind::Codec | Kind::Singer => &[],
        Kind::Talk => &[
            ("S&S-10", [0.3, 0.92, 0.3, 0.369]),
            ("LPC-10", [0.3, 0.77, 0.5, 0.326]),
            ("TALKER", [0.6, 0.62, 0.8, 0.163]),
            ("CHIP", [0.1, 1.0, 0.1, 0.72]),
            ("CLEAN", [1.0, 0.0, 0.4, 0.0]),
        ],
        Kind::Vocoder => &[
            ("CLASSIC", [0.5, 0.0, 0.4, 0.6]),
            ("SMALL HEAD", [0.75, 0.0, 0.4, 0.6]),
            ("GIANT", [0.2, 0.0, 0.3, 0.4]),
            ("BROKEN", [0.5, 0.6, 0.4, 0.6]),
            ("WHISPER", [0.5, 0.1, 0.9, 0.7]),
        ],
        Kind::Pitch => &[
            ("OCT DOWN", [0.25, 0.4, 0.1, 0.1]),
            ("FIFTH UP", [0.6458, 0.4, 0.2, 0.15]),
            ("DOUBLER", [0.5, 0.3, 0.0, 0.5]),
            ("OLD SPLICE", [0.75, 0.2, 0.8, 0.1]),
            ("SMEAR", [0.3958, 0.95, 0.3, 0.3]),
        ],
        Kind::Shift => &[
            ("BARBER", [0.6, 0.6, 0.5, 0.3]),
            ("DETUNED", [0.53, 0.0, 0.0, 0.6]),
            ("METAL", [0.75, 0.3, 0.6, 0.0]),
            ("DOWN", [0.3, 0.4, 0.3, 0.0]),
            ("SPIRAL", [0.65, 0.85, 0.7, 0.5]),
        ],
        Kind::Ring => &[
            ("BELL", [0.6, 0.0, 0.6, 0.2]),
            ("SQUARE", [0.4, 0.66, 0.3, 0.1]),
            ("TRACKED", [0.5, 0.0, 1.0, 0.3]),
            ("S&H", [0.55, 1.0, 0.0, 0.2]),
            ("AM", [0.3, 0.0, 0.5, 0.8]),
        ],
        Kind::Drive => &[
            ("WARM", [0.25, 0.0, 0.6, 0.0]),
            ("FOLD", [0.5, 0.33, 0.6, 0.2]),
            ("RECTIFY", [0.45, 0.66, 0.5, 0.4]),
            ("CRUSH", [0.6, 1.0, 0.7, 0.0]),
            ("SPUTTER", [0.7, 0.2, 0.4, 0.9]),
        ],
        Kind::Vowel => &[
            ("A", [0.0, 0.5, 0.6, 0.2]),
            ("I", [0.5, 0.5, 0.6, 0.2]),
            ("U", [1.0, 0.5, 0.6, 0.2]),
            ("CHILD", [0.25, 0.85, 0.7, 0.4]),
            ("GIANT", [0.75, 0.15, 0.7, 0.4]),
        ],
        Kind::Comb => &[
            ("UNISON", [0.5, 0.6, 0.4, 0.1]),
            ("FIFTH", [0.6458, 0.6, 0.4, 0.1]),
            ("METAL", [0.5, 0.85, 0.1, 0.3]),
            ("WOOD", [0.5, 0.7, 0.8, 0.2]),
            ("WIDE", [0.5, 0.6, 0.4, 1.0]),
        ],
        Kind::Read => &[],
        Kind::Off => &[],
    }
}

fn current_model(sp: &SlotParams) -> Option<&'static str> {
    let k = sp.kind.value();
    if k == Kind::Talk {
        return Some(TalkM::from(sp.mach.value() as u8).name());
    }
    if k == Kind::Read {
        return Some(ReadM::name(ReadM::from(sp.mach.value() as u8)));
    }
    models(k).iter().find(|(_, v)| (0..4).all(|i| (sp.val(i).unmodulated_plain_value() - v[i]).abs() < 0.012)).map(|(n, _)| *n)
}

fn uses_carrier(k: Kind) -> bool {
    matches!(k, Kind::Vocoder | Kind::Talk)
}

struct Style {
    name: &'static str,
    car: CarMode,
    wave: Wave,
    retro: bool,
    bands: i32,
    q: f32,
    att: f32,
    rel: f32,
    detune: f32,
    spin: f32,
    scale: Scale,
}

const STYLES: [Style; 6] = [
    Style { name: "ROBOT 83", car: CarMode::Track, wave: Wave::Saw, retro: true, bands: 10, q: 4.0, att: 2.0, rel: 40.0, detune: 0.0, spin: 0.0, scale: Scale::Minor },
    Style { name: "DETROIT", car: CarMode::Track, wave: Wave::Buzz, retro: true, bands: 12, q: 5.0, att: 1.0, rel: 60.0, detune: 0.0, spin: 0.0, scale: Scale::Root },
    Style { name: "TALKBOX", car: CarMode::Track, wave: Wave::Square, retro: false, bands: 28, q: 8.0, att: 1.0, rel: 20.0, detune: 0.1, spin: 0.0, scale: Scale::Minor },
    Style { name: "CHOIR", car: CarMode::Track, wave: Wave::Choir, retro: false, bands: 20, q: 5.0, att: 15.0, rel: 250.0, detune: 0.6, spin: 0.0, scale: Scale::Minor },
    Style { name: "WHISPER", car: CarMode::Track, wave: Wave::Noise, retro: false, bands: 24, q: 3.0, att: 1.0, rel: 80.0, detune: 0.0, spin: 0.0, scale: Scale::Minor },
    Style { name: "DRIVE", car: CarMode::Track, wave: Wave::Efm, retro: false, bands: 16, q: 6.0, att: 1.0, rel: 40.0, detune: 0.3, spin: 0.5, scale: Scale::Minor },
];

fn apply_style(setter: &ParamSetter, p: &VoxParams, s: &Style) {
    set_plain(setter, &p.carrier, s.car);
    set_plain(setter, &p.wave, s.wave);
    set_plain(setter, &p.retro, s.retro);
    set_plain(setter, &p.bands, s.bands);
    set_plain(setter, &p.bw, s.q);
    set_plain(setter, &p.vatt, s.att);
    set_plain(setter, &p.vrel, s.rel);
    set_plain(setter, &p.detune, s.detune);
    set_plain(setter, &p.spin, s.spin);
    set_plain(setter, &p.scale, s.scale);
}

struct MachInfo {
    idx: u8,
    name: &'static str,
    line: &'static str,
    help: &'static str,
    defaults: [f32; 4],
}

/// Devices that come as several machines (own algorithms), in list order.
fn machine_list(kind: Kind) -> Option<Vec<MachInfo>> {
    match kind {
        Kind::Talk => Some(
            (0..4u8)
                .map(|i| {
                    let m = TalkM::from(i);
                    MachInfo { idx: i, name: m.name(), line: m.line(), help: m.help(), defaults: m.defaults() }
                })
                .collect(),
        ),
        Kind::Codec => Some(
            CodecM::ALL
                .iter()
                .map(|m| MachInfo { idx: m.index(), name: m.name(), line: m.line(), help: m.help(), defaults: m.defaults() })
                .collect(),
        ),
        Kind::Vocoder => Some(
            VocM::ALL
                .iter()
                .map(|m| MachInfo { idx: m.index(), name: m.name(), line: m.line(), help: m.help(), defaults: m.defaults() })
                .collect(),
        ),
        Kind::Singer => Some(
            SingM::ALL
                .iter()
                .map(|m| MachInfo { idx: m.index(), name: m.name(), line: m.line(), help: m.help(), defaults: SingM::DEFAULTS })
                .collect(),
        ),
        Kind::Read => Some(
            ReadM::ALL
                .iter()
                .map(|m| MachInfo { idx: ReadM::index(*m), name: ReadM::name(*m), line: ReadM::line(*m), help: m.help(), defaults: ReadM::DEFAULTS })
                .collect(),
        ),
        _ => None,
    }
}

/// The machine index as the list knows it (the vocoder reads 3 as BANK).
fn machine_of(kind: Kind, mach: u8) -> u8 {
    match kind {
        Kind::Vocoder => VocM::from(mach).index(),
        Kind::Codec => CodecM::from(mach).index(),
        Kind::Read => mach.min(4),
        Kind::Singer => SingM::from(mach).index(),
        _ => mach,
    }
}

fn names_lc(kind: Kind, mach: u8, k: usize) -> String {
    modules::names(kind, mach)[k].to_lowercase()
}

fn all_presets() -> Vec<Preset> {
    let mut v = presets::factory();
    v.extend(presets::load_user());
    v
}

fn load_preset(setter: &ParamSetter, params: &VoxParams, p: &Preset) {
    presets::apply(p, params, setter.raw_context);
    if let Ok(mut s) = params.preset.write() {
        *s = p.name.clone();
    }
}

fn style_on(p: &VoxParams, s: &Style) -> bool {
    p.carrier.value() == s.car && p.wave.value() == s.wave && p.retro.value() == s.retro && p.bands.value() == s.bands
}

fn swap_slots(setter: &ParamSetter, a: &SlotParams, b: &SlotParams) {
    let (ka, kb) = (a.kind.value(), b.kind.value());
    set_plain(setter, &a.kind, kb);
    set_plain(setter, &b.kind, ka);
    let mut pairs: Vec<(&FloatParam, &FloatParam)> = vec![(&a.mix, &b.mix)];
    for k in 0..4 {
        pairs.push((a.val(k), b.val(k)));
        pairs.push((a.amt(k), b.amt(k)));
    }
    for (pa, pb) in pairs {
        let (va, vb) = (pa.unmodulated_plain_value(), pb.unmodulated_plain_value());
        set_plain(setter, pa, vb);
        set_plain(setter, pb, va);
    }
    for k in 0..4 {
        let (sa, sb) = (a.src(k).value(), b.src(k).value());
        set_plain(setter, a.src(k), sb);
        set_plain(setter, b.src(k), sa);
    }
    let (ma, mb) = (a.mach.value(), b.mach.value());
    set_plain(setter, &a.mach, mb);
    set_plain(setter, &b.mach, ma);
    let (oa, ob) = (a.on.value(), b.on.value());
    set_plain(setter, &a.on, ob);
    set_plain(setter, &b.on, oa);
}

/// The square in a device's title bar is its power switch: filled = on.
/// Returns true when it was clicked.
fn power(px: &mut Px, ui: &egui::Ui, id: impl std::hash::Hash, x: i32, y: i32, on: bool, act: bool) -> (bool, bool) {
    let r = hit(ui, id, x + 1, y + 1, 10, 10, Sense::click());
    let c = if act { WHITE } else { INK };
    px.fill(x + 3, y + 3, 6, 6, if act { ACC } else { WIN });
    px.rect(x + 3, y + 3, 6, 6, c);
    if on {
        px.fill(x + 4, y + 4, 4, 4, c);
    }
    if r.hovered() {
        px.rect(x + 2, y + 2, 8, 8, c);
    }
    (r.clicked(), r.hovered())
}

/// A small x to throw a device out of the chain.
fn closer(px: &mut Px, ui: &egui::Ui, id: impl std::hash::Hash, x: i32, y: i32, act: bool) -> (bool, bool) {
    let r = hit(ui, id, x, y + 1, 9, 10, Sense::click());
    let c = if act { WHITE } else { INK };
    px.line(x + 2, y + 3, x + 6, y + 7, c);
    px.line(x + 6, y + 3, x + 2, y + 7, c);
    if r.hovered() {
        px.rect(x, y + 1, 9, 9, c);
    }
    (r.clicked(), r.hovered())
}

// ------------------------------------------------------------------ morph

/// where a mod source goes, one line
fn targets_s(params: &VoxParams, active: &[usize], s: Src) -> String {
    let mut n = 0;
    let mut first = String::new();
    for (j, &si) in active.iter().enumerate() {
        let sp = &params.slots[si];
        for k in 0..4 {
            if sp.src(k).value() == s {
                if n == 0 {
                    first = format!("\u{2192} {} {}", j + 1, modules::names(sp.kind.value(), sp.mach.value() as u8)[k]);
                }
                n += 1;
            }
        }
    }
    if n > 1 {
        format!("{first} +{}", n - 1)
    } else if n == 0 {
        "not patched".into()
    } else {
        first
    }
}


/// The morph pad: corners A B C D, the loop it will run, and where it is now.
#[allow(clippy::too_many_arguments)]
fn morph_pad(px: &mut Px, x: i32, y: i32, w: i32, h: i32, params: &VoxParams, vis: &Vis, rec: &[[f32; 2]], big: bool) {
    let m = params.morph.read().map(|m| m.clone()).unwrap_or_default();
    let on = params.morph_on.value();
    let (cx, cy) = (params.morph_x.unmodulated_plain_value(), params.morph_y.unmodulated_plain_value());
    let to = |u: f32, v: f32| (x + (u.clamp(0.0, 1.0) * (w - 1) as f32).round() as i32, y + (v.clamp(0.0, 1.0) * (h - 1) as f32).round() as i32);
    px.fill(x, y, w, h, WHITE);
    // each corner's pull, shaded towards it
    let (px_, py_) = (vis.morph_x.load(Ordering::Relaxed), vis.morph_y.load(Ordering::Relaxed));
    let wt = crate::morph::weights(px_, py_);
    let looks = [Look::Lines, Look::Dots, Look::Pattern, Look::Dither];
    let (hw, hh) = (w / 2, h / 2);
    for c in 0..4 {
        let (qx, qy) = (x + (c as i32 % 2) * hw, y + (c as i32 / 2) * hh);
        let lv = if m.set[c] { 0.12 + 0.5 * wt[c] } else { 0.06 };
        px.tone(qx + 1, qy + 1, hw - 1, hh - 1, if on { lv } else { lv * 0.5 }, INK, looks[c]);
    }
    px.hline(x, x + w - 1, y + hh, MID);
    px.vline(x + hw, y, y + h - 1, MID);
    // the loop it runs
    let lp = params.morph_loop.value();
    let mut ml = crate::morph::MorphLocal::default();
    ml.copy_from(&m);
    if lp != MorphLoop::Off {
        let n = 96;
        let rate = params.morph_rate.value();
        let mut last = None;
        for i in 0..=n {
            let beat = rate.beats() * i as f64 / n as f64;
            let (u, v) = crate::morph::position(lp, cx, cy, params.morph_size.unmodulated_plain_value(), rate, beat, &ml);
            let pnt = to(u, v);
            if let Some(l) = last {
                let (a, b): (i32, i32) = l;
                if big || i % 2 == 0 {
                    px.line(a, b, pnt.0, pnt.1, LBL);
                }
            }
            last = Some(pnt);
        }
    }
    // a path being drawn right now
    for pr in rec.windows(2) {
        let (a, b) = (to(pr[0][0], pr[0][1]), to(pr[1][0], pr[1][1]));
        px.line(a.0, a.1, b.0, b.1, ACC);
    }
    // the corners
    let bs = if big { 11 } else { 7 };
    for c in 0..4 {
        let bx = if c % 2 == 0 { x } else { x + w - bs };
        let by = if c < 2 { y } else { y + h - bs };
        px.fill(bx, by, bs, bs, if m.set[c] { INK } else { WHITE });
        px.rect(bx, by, bs, bs, INK);
        if big {
            px.t(bx + bs / 2, by - 1, ["A", "B", "C", "D"][c], F::Small, if m.set[c] { WHITE } else { INK }, Al::C);
        }
    }
    // the knob point (cross) and where it is now (dot)
    if lp != MorphLoop::Path {
        let (kx, ky) = to(cx, cy);
        px.hline(kx - 2, kx + 2, ky, INK);
        px.vline(kx, ky - 2, ky + 2, INK);
    }
    let (dx, dy) = to(px_, py_);
    let d = if big { 3 } else { 2 };
    px.fill(dx - d, dy - d, 2 * d + 1, 2 * d + 1, if on { ACC } else { MID });
    px.rect(x - 1, y - 1, w + 2, h + 2, INK);
}

/// Put a stored state back on the knobs.
fn morph_load(setter: &ParamSetter, params: &VoxParams, v: &[f32]) {
    if v.len() != crate::morph::SV {
        return;
    }
    for (i, sp) in params.slots.iter().enumerate() {
        let o = i * crate::morph::PER_SLOT;
        for k in 0..4 {
            set_plain(setter, sp.val(k), v[o + k]);
            set_plain(setter, sp.amt(k), v[o + 4 + k]);
        }
        set_plain(setter, &sp.mix, v[o + 8]);
    }
    let g = SLOTS * crate::morph::PER_SLOT;
    set_plain(setter, &params.errors, v[g]);
    set_plain(setter, &params.detune, v[g + 1]);
    set_plain(setter, &params.spin, v[g + 2]);
    set_plain(setter, &params.bw, v[g + 3]);
    set_plain(setter, &params.vatt, v[g + 4]);
    set_plain(setter, &params.vrel, v[g + 5]);
    set_plain(setter, &params.range, v[g + 6]);
}

/// A drawn path, cut down to at most PATH evenly spaced points.
fn resample(rec: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let n = crate::morph::PATH;
    if rec.len() <= n {
        return rec.to_vec();
    }
    (0..n).map(|i| rec[i * (rec.len() - 1) / (n - 1)]).collect()
}

// ------------------------------------------------------------------ device art

/// What a device does, drawn from its current (modulated) values.
#[allow(clippy::too_many_arguments)]
fn device_art(px: &mut Px, kind: Kind, mach: u8, e: [f32; 4], x: i32, y: i32, w: i32, h: i32, look: Look, t: f32, out: &[f32; VB], bad: bool, sing: SingView) {
    let mid = y + h / 2;
    if kind == Kind::Talk && TalkM::from(mach) != TalkM::Clean {
        talkart::talk_art(px, TalkM::from(mach), e, x, y, w, h, look, t, out, bad);
        return;
    }
    if kind == Kind::Codec {
        codec_art(px, CodecM::from(mach), e, x, y, w, h, look, t, out, bad);
        return;
    }
    if kind == Kind::Vocoder && VocM::from(mach) != VocM::Bank {
        // the output outline, smoothly read across the bands
        let at = |f: f32| {
            let p = f * (VB - 1) as f32;
            let i = (p.floor() as usize).min(VB - 2);
            let fr = p - i as f32;
            (out[i] * (1.0 - fr) + out[i + 1] * fr).clamp(0.0, 1.0)
        };
        let base = y + h - 8;
        let hh = h - 14;
        if VocM::from(mach) == VocM::Fft {
            // FFT: a comb of bins, each a hairline, the outline on top in red
            for i in (0..w).step_by(2) {
                let f = i as f32 / (w - 1) as f32;
                let v = at(f);
                let jit = (hash(i as usize * 17 + (t * 20.0) as usize) % 100) as f32 / 400.0;
                let top = base - ((v * (0.8 + jit)) * hh as f32) as i32;
                px.vline(x + i, top, base, if bad { ACC } else { INK });
            }
            let mut prev: Option<i32> = None;
            for i in 0..w {
                let yy = base - (at(i as f32 / (w - 1) as f32) * hh as f32) as i32 - 2;
                if let Some(p) = prev {
                    px.vline(x + i, p.min(yy), p.max(yy), ACC);
                }
                prev = Some(yy);
            }
            px.hline(x, x + w - 1, base + 1, INK);
            px.t(x, base + 1, "80 Hz", F::Small, LBL, Al::L);
            px.t(x + w - 1, base + 1, "10 kHz", F::Small, LBL, Al::R);
        } else {
            // FORMANT: the voice outline as a surface, its three peaks marked
            let mut vals = vec![0.0f32; w as usize];
            for i in 0..w {
                let v = at(i as f32 / (w - 1) as f32);
                vals[i as usize] = v;
                let top = base - (v * hh as f32) as i32;
                px.tone(x + i, top, 1, base - top + 1, 0.35, INK, look);
                px.set(x + i, top, INK);
            }
            let mut peaks: Vec<(i32, f32)> = (2..w - 2)
                .filter(|&i| {
                    let v = vals[i as usize];
                    v > 0.15 && v >= vals[i as usize - 2] && v > vals[i as usize + 2]
                })
                .map(|i| (i, vals[i as usize]))
                .collect();
            peaks.dedup_by(|a, b| (a.0 - b.0).abs() < 8);
            peaks.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            peaks.truncate(3);
            peaks.sort_by_key(|p| p.0);
            for (n, (i, v)) in peaks.iter().enumerate() {
                let top = base - (v * hh as f32) as i32;
                px.vline(x + i, top - 4, base, ACC);
                px.fill(x + i - 1, top - 1, 3, 3, ACC);
                px.t(x + i, top - 13, format!("F{}", n + 1), F::Small, ACC, Al::C);
            }
            px.hline(x, x + w - 1, base + 1, INK);
        }
        return;
    }
    if kind == Kind::Singer {
        singer_art(px, e, x, y, w, h, look, t, sing);
        return;
    }
    match kind {
        Kind::Talk | Kind::Vocoder => {
            // the throat: columns, one per piece of the vocal tract / band
            let n: i32 = if kind == Kind::Talk { 11 } else { (w / 4).clamp(4, VB as i32) };
            let shape = [0.26, 0.34, 0.5, 0.29, 0.16, 0.39, 0.68, 1.0, 0.45, 0.24, 0.47];
            let cw = (w / n).max(2);
            let x0 = x + (w - cw * n) / 2;
            let quant = if kind == Kind::Talk { 1 + ((1.0 - modules::talk_bits(e[1]) as f32 / 16.0) * 7.0) as i32 } else { 1 };
            let mut best = (0usize, 0.0f32);
            let mut hs = vec![0.0f32; n as usize];
            for (i, hv) in hs.iter_mut().enumerate() {
                let live = if kind == Kind::Talk { (out[(i * 2).min(VB - 1)] + out[(i * 2 + 1).min(VB - 1)]) * 0.5 } else { out[(i * VB / n as usize).min(VB - 1)] };
                let base = if kind == Kind::Talk { shape[i] * 0.35 } else { 0.12 };
                let v = (base + live * 0.8).min(1.0);
                *hv = v;
                if v > best.1 {
                    best = (i, v);
                }
            }
            for (i, v) in hs.iter().enumerate() {
                let hh = (((v * h as f32) as i32) / quant * quant).max(2);
                let red = i == best.0;
                px.tone(x0 + i as i32 * cw + 1, mid - hh / 2, cw - 2, hh, if red { 0.7 } else { 0.25 + 0.5 * v }, if red { ACC } else { INK }, look);
            }
        }
        Kind::Pitch => {
            let semis = modules::pitch_semis(e[0]);
            let n = 9;
            let cw = (w / n).max(2);
            let gw = (cw as f32 * (0.4 + 0.6 * e[1])) as i32;
            for i in 0..n {
                let r = 2f32.powf(semis / 12.0 * i as f32 / (n - 1) as f32);
                let hh = ((h as f32 * 0.45 * r.clamp(0.25, 2.0)) as i32).clamp(2, h);
                let red = i == n - 1;
                let jit = if e[2] > 0.3 && hash(i as usize + (t * 6.0) as usize) % 3 == 0 { ((e[2] * 6.0) as i32).min(h - hh) } else { 0 };
                px.tone(x + i * cw + 1, y + h - hh - jit, gw.max(2), hh, if red { 0.7 } else { 0.45 }, if red { ACC } else { INK }, look);
            }
        }
        Kind::Shift => {
            // barber pole: stripes that keep moving, faster with more Hz
            let hz = modules::shift_hz(e[0]);
            let p = 10 - (e[1] * 5.0) as i32;
            let off = (t * hz / 40.0) as i32;
            for yy in 0..h {
                let mut xx = 0;
                while xx < w {
                    let ph = (xx + yy + off).rem_euclid(p * 2);
                    if ph < p {
                        let seg = (p - ph).min(w - xx);
                        px.tone(x + xx, y + yy, seg, 1, 0.6, INK, look);
                        xx += seg;
                    } else {
                        xx += 1;
                    }
                }
            }
            let ry = y + h / 2 + ((0.5 - e[0]) * h as f32 * 0.8) as i32;
            px.hline(x, x + w - 1, ry.clamp(y, y + h - 1), ACC);
        }
        Kind::Ring => {
            // XY: the voice against the carrier
            let ratio = 1.0 + (e[0] * 6.0).round();
            let (cx, cy) = (x + w / 2, mid);
            let (rx, ry) = (w as f32 * 0.42, h as f32 * 0.45);
            let n = 260;
            let ph = e[3] * 3.0 + t * 0.2;
            for i in 0..n {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                px.set(cx + (rx * (a + t * 0.6).sin()) as i32, cy + (ry * (a * ratio + ph).sin()) as i32, INK);
            }
            let a = (t * 3.0) % std::f32::consts::TAU;
            px.fill(cx + (rx * (a + t * 0.6).sin()) as i32 - 1, cy + (ry * (a * ratio + ph).sin()) as i32 - 1, 3, 3, ACC);
        }
        Kind::Drive => {
            // the transfer curve, filled from the middle
            let g = 1.0 + e[0] * 20.0;
            let ty = e[1];
            let mut prev = mid;
            for i in 0..w {
                let xin = i as f32 / (w - 1) as f32 * 2.0 - 1.0;
                let s = xin * g + (e[3] - 0.0) * 0.5;
                let tanh = s.tanh();
                let fold = (s * 0.5 * std::f32::consts::PI).sin();
                let rect_ = s.abs().tanh() * 2.0 - 1.0;
                let crush = (tanh * 4.0).round() / 4.0;
                let v = if ty < 0.33 {
                    tanh + (fold - tanh) * ty / 0.33
                } else if ty < 0.66 {
                    fold + (rect_ - fold) * (ty - 0.33) / 0.33
                } else {
                    rect_ + (crush - rect_) * (ty - 0.66) / 0.34
                };
                let yy = mid - (v.clamp(-1.0, 1.0) * (h as f32 * 0.46)) as i32;
                let (a, b) = (yy.min(mid), yy.max(mid));
                px.tone(x + i, a, 1, b - a + 1, 0.45, INK, look);
                px.vline(x + i, prev, yy, if i == (w as f32 * (0.5 + 0.25 * (t * 2.0).sin())) as i32 { ACC } else { INK });
                prev = yy;
            }
        }
        Kind::Vowel => {
            // three formant hills
            let table = [[0.25, 0.42, 0.78], [0.18, 0.62, 0.82], [0.1, 0.75, 0.9], [0.22, 0.32, 0.75], [0.12, 0.26, 0.72]];
            let vf = e[0] * 4.0;
            let (i0, fr) = ((vf.floor() as usize).min(3), vf - vf.floor().min(3.0));
            let n = 24;
            let cw = (w / n).max(2);
            for i in 0..n {
                let f = i as f32 / (n - 1) as f32;
                let mut v: f32 = 0.06;
                for k in 0..3 {
                    let c = table[i0][k] + (table[(i0 + 1).min(4)][k] - table[i0][k]) * fr;
                    let c = (c * (0.7 + e[1] * 0.6)).min(1.0);
                    let width = 0.02 + (1.0 - e[2]) * 0.06;
                    v = v.max((1.0 - k as f32 * 0.2) * (-((f - c) * (f - c)) / width / width * 0.5).exp());
                }
                let hh = ((v * h as f32) as i32).max(2);
                let red = v > 0.92;
                px.tone(x + i * cw, y + h - hh, cw - 1, hh, 0.3 + 0.4 * v, if red { ACC } else { INK }, look);
            }
        }
        Kind::Comb => {
            let sp = 4 + ((1.0 - e[0]) * 10.0) as i32;
            let tw = 1 + (e[2] * 3.0) as i32;
            let mut i = 0;
            let mut xx = x + 2;
            while xx < x + w - tw {
                let v = (-(i as f32) * (1.0 - e[1]) * 0.35).exp();
                let hh = ((v * h as f32) as i32).max(2);
                px.tone(xx, y + h - hh, tw, hh, 0.7, if i == 0 { ACC } else { INK }, look);
                if e[3] > 0.05 {
                    let dx = (e[3] * sp as f32 * 0.5) as i32;
                    px.vline(xx + dx, y + h - hh / 2, y + h - 1, MID);
                }
                xx += sp;
                i += 1;
            }
        }
        Kind::Read => read_art(px, mach, e, x, y, w, h, look, t, bad),
        Kind::Off | Kind::Codec | Kind::Singer => {}
    }
}

// ------------------------------------------------------------------ knob art

/// a curve over the width, -1..1 in the middle of the box
fn plot(px: &mut Px, x: i32, y: i32, w: i32, h: i32, c: u8, f: impl Fn(f32) -> f32) {
    let mid = y + h / 2;
    let mut prev: Option<i32> = None;
    for i in 0..w {
        let v = f(i as f32 / (w - 1).max(1) as f32).clamp(-1.0, 1.0);
        let yy = mid - (v * (h as f32 * 0.46)) as i32;
        if let Some(p) = prev {
            px.vline(x + i, p, yy, c);
        }
        px.set(x + i, yy, c);
        prev = Some(yy);
    }
}

/// the same, with the area to the middle filled in the look
#[allow(clippy::too_many_arguments)]
fn area(px: &mut Px, x: i32, y: i32, w: i32, h: i32, c: u8, look: Look, f: impl Fn(f32) -> f32) {
    let mid = y + h / 2;
    for i in 0..w {
        let v = f(i as f32 / (w - 1).max(1) as f32).clamp(-1.0, 1.0);
        let yy = mid - (v * (h as f32 * 0.46)) as i32;
        let (a, b) = (yy.min(mid), yy.max(mid));
        px.tone(x + i, a, 1, b - a + 1, 0.4, c, look);
    }
}

fn hill(f: f32, c: f32, width: f32) -> f32 {
    (-((f - c) * (f - c)) / (width * width) * 0.5).exp()
}

const TAU: f32 = std::f32::consts::TAU;

/// One value drawn as what it does. Grey/black: the shared object of the
/// device, red: the part this value controls. Gets all four values.
#[allow(clippy::too_many_arguments)]
fn knob_art(px: &mut Px, kind: Kind, mach: u8, k: usize, e: [f32; 4], x: i32, y: i32, w: i32, h: i32, look: Look, t: f32) {
    if kind == Kind::Talk && TalkM::from(mach) != TalkM::Clean {
        talkart::talk_knob(px, TalkM::from(mach), k, e, x, y, w, h, look, t);
        return;
    }
    let mid = y + h / 2;
    let fx = |i: i32| i as f32 / (w - 1).max(1) as f32;
    match (kind, k) {
        // ---- TALK: the throat, coefficients, noise, frames
        (Kind::Talk, 0) => {
            let n = modules::talk_order(e[0]) as i32;
            let shape = |f: f32| 0.3 + 0.6 * hill(f, 0.7, 0.12) + 0.3 * hill(f, 0.25, 0.1);
            let cw = (w as f32 / n as f32).max(1.0);
            for i in 0..n {
                let x0 = x + (i as f32 * cw) as i32;
                let v = shape((i as f32 + 0.5) / n as f32);
                let hh = (v * h as f32) as i32;
                px.tone(x0, mid - hh / 2, (cw as i32 - 1).max(1), hh, 0.6, ACC, look);
            }
            plot(px, x, y, w, h, LBL, |f| shape(f) * 1.05);
        }
        (Kind::Talk, 1) => {
            let bits = modules::talk_bits(e[1]).min(6);
            let lv = (1 << bits) as f32 / 2.0;
            plot(px, x, y, w, h, LBL, |f| (f * TAU * 2.0).sin());
            plot(px, x, y, w, h, ACC, |f| ((f * TAU * 2.0).sin() * lv).round() / lv);
        }
        (Kind::Talk, 2) => {
            plot(px, x, y, w, h, LBL, |f| 0.6 * (f * TAU * 3.0).sin() * (f * TAU * 0.5).sin());
            for i in (0..w).step_by(2) {
                let hv = hash(i as usize * 31 + (t * 3.0) as usize);
                if (hv % 1000) as f32 / 1000.0 < e[2] {
                    px.set(x + i, y + (hv >> 10) as i32 % h, ACC);
                }
            }
        }
        (Kind::Talk, _) => {
            let step = ((modules::talk_frame_ms(e[3]) / 300.0) * w as f32).max(2.0);
            let env = |f: f32| 0.15 + 0.7 * ((f * 9.0).sin() * 0.5 + 0.5) * ((f * 2.3 + 1.0).sin() * 0.4 + 0.6);
            plot(px, x, y, w, h, LBL, |f| env(f) * 2.0 - 1.0);
            plot(px, x, y, w, h, ACC, |f| {
                let fs = ((f * w as f32 / step).floor() * step) / w as f32;
                env(fs) * 2.0 - 1.0
            });
        }
        // ---- VOCODER FFT / FORMANT machines
        (Kind::Vocoder, 1) if VocM::from(mach) == VocM::Fft => {
            // the outline now, and how long its ghosts hang on behind it
            let sm = e[1] * e[1];
            let trails = (sm * 7.0).round() as i32;
            let shape = |f: f32, ph: f32| 0.25 + 0.5 * hill(f, 0.25 + 0.05 * ph.sin(), 0.12) + 0.35 * hill(f, 0.6 + 0.05 * ph.cos(), 0.1);
            for tr in (1..=trails).rev() {
                let ph = t * 3.0 - tr as f32 * 0.5;
                let dx = tr * 3;
                for i in (0..w - dx).step_by(2) {
                    let v = shape(fx(i), ph);
                    px.set(x + i + dx, y + h - 1 - (v * (h - 2) as f32) as i32 - tr, MID);
                }
            }
            plot(px, x, y, w, h, ACC, |f| shape(f, t * 3.0) * 2.0 - 1.0);
        }
        (Kind::Vocoder, 3) if VocM::from(mach) == VocM::Fft => {
            // fine grey harmonics, the red outline drawn with more or less detail
            let l = crate::vocm::fft_lifter(e[3]) as f32;
            for i in (0..w).step_by(3) {
                let v = 0.3 + 0.5 * hill(fx(i), 0.3, 0.15) + 0.3 * hill(fx(i), 0.65, 0.1);
                let hh = (v * (h - 2) as f32) as i32;
                px.vline(x + i, y + h - 1 - hh, y + h - 1, LBL);
            }
            plot(px, x, y, w, h, ACC, |f| {
                let base = 0.3 + 0.5 * hill(f, 0.3, 0.15) + 0.3 * hill(f, 0.65, 0.1);
                let detail = (l / 60.0) * 0.25 * (f * l * 0.9).sin();
                (base + detail) * 2.0 - 1.0
            });
        }
        (Kind::Vocoder, 1) if VocM::from(mach) == VocM::Formant => {
            // three resonances, sharper with RESO
            let q = crate::vocm::fmt_q(e[1]);
            let fs = [0.18f32, 0.45, 0.72];
            for (i, f0) in fs.iter().enumerate() {
                let xx = x + (f0 * (w - 1) as f32) as i32;
                px.t(xx, y - 1, format!("F{}", i + 1), F::Small, LBL, Al::C);
            }
            plot(px, x, y + 6, w, h - 6, ACC, |f| {
                let mut m = 0.0f32;
                for (i, f0) in fs.iter().enumerate() {
                    let fr = (f + 0.05) / (f0 + 0.05);
                    let d = fr - 1.0 / fr;
                    m = m.max([1.0, 0.75, 0.55][i] / (1.0 + q * q * d * d * 0.2).sqrt());
                }
                m * 2.0 - 1.0
            });
        }
        (Kind::Vocoder, 3) if VocM::from(mach) == VocM::Formant => {
            // a vowel change: grey jumps, red slides
            let tc = crate::vocm::fmt_glide_ms(e[3]) / 300.0;
            let target = |f: f32| if (f * 3.0) as i32 % 2 == 0 { 0.6 } else { -0.5 };
            plot(px, x, y, w, h, LBL, target);
            let mut v = 0.6f32;
            let mut pts = Vec::with_capacity(w as usize);
            for i in 0..w {
                let k = 1.0 - (-1.0 / (tc * w as f32).max(0.5)).exp();
                v += (target(fx(i)) - v) * k;
                pts.push(v);
            }
            plot(px, x, y, w, h, ACC, |f| pts[((f * (w - 1) as f32) as usize).min(pts.len() - 1)]);
        }
        // ---- VOCODER: analysis bands against synthesis bands
        (Kind::Vocoder, 0) => {
            let shift = (e[0] - 0.5) * 0.5;
            for i in 0..10 {
                let f = 0.05 + i as f32 * 0.1;
                let xa = x + (f * w as f32) as i32;
                let xs = x + (((f + shift * f).clamp(0.0, 1.0)) * (w - 1) as f32) as i32;
                px.vline(xa, y, mid - 2, LBL);
                px.vline(xs, mid + 2, y + h - 1, ACC);
                px.line(xa, mid - 2, xs, mid + 2, MID);
            }
        }
        (Kind::Vocoder, 1) => {
            let n = 12;
            let cw = w / n;
            for i in 0..n {
                let v = 0.3 + 0.6 * hill(i as f32 / n as f32, 0.35, 0.2);
                let hh = (v * h as f32) as i32;
                let bad = (hash(i as usize + (t * 2.0) as usize * 13) % 1000) as f32 / 1000.0 < e[1];
                if bad {
                    px.rect(x + i * cw, y + h - hh, cw - 1, hh, ACC);
                } else {
                    px.tone(x + i * cw, y + h - hh, cw - 1, hh, 0.6, INK, look);
                }
            }
        }
        (Kind::Vocoder, 2) => {
            let n = 12;
            let cw = w / n;
            for i in 0..n {
                let v = 0.2 + 0.6 * hill(i as f32 / n as f32, 0.3, 0.2);
                let hh = (v * h as f32) as i32;
                px.tone(x + i * cw, y + h - hh, cw - 1, hh, 0.5, INK, look);
            }
            for i in (w * 2 / 3..w).step_by(2) {
                let hv = hash(i as usize * 7 + (t * 4.0) as usize);
                if (hv % 1000) as f32 / 1000.0 < e[2] {
                    px.set(x + i, y + (hv >> 10) as i32 % h, ACC);
                }
            }
        }
        (Kind::Vocoder, _) => {
            let tilt = (e[3] - 0.5) * 1.6;
            let n = 12;
            let cw = w / n;
            for i in 0..n {
                let f = i as f32 / (n - 1) as f32;
                let v = ((0.5 + tilt * (f - 0.5)) * (0.6 + 0.4 * hill(f, 0.35, 0.25))).clamp(0.05, 1.0);
                let hh = (v * h as f32) as i32;
                px.tone(x + i * cw, y + h - hh, cw - 1, hh, 0.5, INK, look);
            }
            px.line(x, mid + (tilt * h as f32 * 0.4) as i32, x + w - 1, mid - (tilt * h as f32 * 0.4) as i32, ACC);
        }
        // ---- PITCH: a wave against its transposed copy, splices
        (Kind::Pitch, 0) => {
            let r = 2f32.powf(modules::pitch_semis(e[0]) / 12.0);
            plot(px, x, y, w, h, LBL, |f| (f * TAU * 2.0).sin() * 0.8);
            plot(px, x, y, w, h, ACC, |f| (f * TAU * 2.0 * r).sin() * 0.8);
        }
        (Kind::Pitch, 1) => {
            let gw = ((modules::grain_ms(e[1]) / 200.0) * w as f32).max(3.0) as i32;
            area(px, x, y, w, h, INK, look, |f| (f * TAU * 5.0).sin() * 0.7);
            let mut gx = 0;
            while gx < w {
                px.vline(x + gx, y, y + h - 1, ACC);
                px.line(x + gx, y + h - 1, x + gx + (gw / 4).max(1), y, ACC);
                gx += gw;
            }
        }
        (Kind::Pitch, 2) => {
            let mut gx = 0;
            let mut i = 0;
            while gx < w {
                let j = (hash(i + (t * 1.5) as usize) % 100) as f32 / 100.0;
                let gw = (8.0 * (1.0 + (j - 0.5) * e[2] * 1.8)).max(2.0) as i32;
                let lift = ((j - 0.5) * e[2] * h as f32 * 0.6) as i32;
                px.tone(x + gx, y + 3 + lift.max(-3), gw - 1, h - 6, 0.5, if j > 0.75 && e[2] > 0.2 { ACC } else { INK }, look);
                gx += gw;
                i += 1;
            }
        }
        (Kind::Pitch, _) => {
            let d = e[3] * 0.08;
            plot(px, x, y, w, h, LBL, |f| (f * TAU * 3.0).sin() * 0.8);
            plot(px, x, y, w, h, ACC, |f| (f * TAU * 3.0 * (1.0 + d)).sin() * 0.8);
        }
        // ---- SHIFT: harmonics moved off the grid
        (Kind::Shift, 0) => {
            let off = (modules::shift_hz(e[0]) / 2500.0 * w as f32 * 0.12) as i32;
            for i in 1..8 {
                let xh = x + i * w / 8;
                px.vline(xh, y + h / 3, y + h - 1, LBL);
                let xs = xh + off;
                if xs >= x && xs < x + w {
                    px.vline(xs, y, y + h * 2 / 3, ACC);
                }
            }
        }
        (Kind::Shift, 1) => {
            let n = 1 + (e[1] * 7.0) as i32;
            for c in 0..n {
                let hh = (h as f32 * (1.0 - c as f32 / 8.0)) as i32;
                let off = c * 5;
                for i in 0..4 {
                    let xs = x + 4 + i * (w / 4) + off;
                    if xs < x + w {
                        px.vline(xs, y + h - hh, y + h - 1, if c == 0 { INK } else { ACC });
                    }
                }
            }
        }
        (Kind::Shift, 2) => {
            let g = 1.0 + e[2] * 8.0;
            plot(px, x, y, w, h, LBL, |f| f * 2.0 - 1.0);
            plot(px, x, y, w, h, ACC, |f| ((f * 2.0 - 1.0) * g).tanh());
        }
        (Kind::Shift, _) => {
            let s = e[3];
            for i in 1..6 {
                let xh = x + i * w / 6;
                let d = (s * 8.0) as i32;
                px.vline(xh + d, y, mid - 1, ACC);
                px.vline(xh - d, mid + 1, y + h - 1, INK);
            }
            px.hline(x, x + w - 1, mid, MID);
        }
        // ---- RING: voice times carrier
        (Kind::Ring, 0) => {
            let c = 1.0 + e[0] * 14.0;
            plot(px, x, y, w, h, LBL, |f| (f * TAU * 1.5).sin() * 0.5);
            plot(px, x, y, w, h, ACC, |f| (f * TAU * c).sin() * 0.9);
        }
        (Kind::Ring, 1) => {
            let s = e[1];
            let car = |f: f32| {
                let ph = (f * 4.0).fract();
                let sn = (ph * TAU).sin();
                let tri = 1.0 - 4.0 * (ph - 0.5).abs();
                let sq = if ph < 0.5 { 1.0 } else { -1.0 };
                let sh = ((hash((f * 16.0) as usize) % 200) as f32 / 100.0) - 1.0;
                if s < 0.33 {
                    sn + (tri - sn) * s / 0.33
                } else if s < 0.66 {
                    tri + (sq - tri) * (s - 0.33) / 0.33
                } else {
                    sq + (sh - sq) * (s - 0.66) / 0.34
                }
            };
            plot(px, x, y, w, h, ACC, |f| car(f) * 0.9);
        }
        (Kind::Ring, 2) => {
            let contour = |f: f32| 0.4 * (f * 5.0 + t * 0.5).sin() + 0.2 * (f * 13.0).sin();
            plot(px, x, y, w, h, LBL, contour);
            plot(px, x, y, w, h, ACC, |f| contour(f) * e[2] + 0.7 * (1.0 - e[2]));
        }
        (Kind::Ring, _) => {
            let v = |f: f32| (f * TAU * 1.5).sin() * 0.8;
            plot(px, x, y, w, h, LBL, v);
            area(px, x, y, w, h, ACC, look, |f| v(f) * (e[3] + (1.0 - e[3]) * (f * TAU * 9.0).sin()));
        }
        // ---- DRIVE: the transfer curve and what it does
        (Kind::Drive, 0) | (Kind::Drive, 1) => {
            let g = 1.0 + e[0] * 20.0;
            let ty = e[1];
            let curve = move |xin: f32| {
                let s = xin * g;
                let tanh = s.tanh();
                let fold = (s * 0.5 * std::f32::consts::PI).sin();
                let rect_ = s.abs().tanh() * 2.0 - 1.0;
                let crush = (tanh * 4.0).round() / 4.0;
                if ty < 0.33 {
                    tanh + (fold - tanh) * ty / 0.33
                } else if ty < 0.66 {
                    fold + (rect_ - fold) * (ty - 0.33) / 0.33
                } else {
                    rect_ + (crush - rect_) * (ty - 0.66) / 0.34
                }
            };
            plot(px, x, y, w, h, LBL, |f| f * 2.0 - 1.0);
            if k == 0 {
                plot(px, x, y, w, h, ACC, |f| curve(f * 2.0 - 1.0));
            } else {
                area(px, x, y, w, h, INK, look, |f| curve(f * 2.0 - 1.0));
                plot(px, x, y, w, h, ACC, |f| curve(f * 2.0 - 1.0));
            }
        }
        (Kind::Drive, 2) => {
            let fc = 0.1 + e[2] * 0.85;
            area(px, x, y, w, h, INK, look, |f| ((f * 40.0).sin().abs() * (1.0 - f) * 1.2) * 2.0 - 1.0);
            plot(px, x, y, w, h, ACC, |f| (1.0 / (1.0 + (f / fc).powi(6))).sqrt() * 2.0 - 1.0);
        }
        (Kind::Drive, _) => {
            let b = e[3];
            plot(px, x, y, w, h, LBL, |f| (f * TAU * 2.0).sin() * 0.7);
            plot(px, x, y, w, h, ACC, |f| ((f * TAU * 2.0).sin() * 2.0 + b * 1.5).tanh() * 0.9 - b * 0.4);
        }
        // ---- VOWEL: formant hills
        (Kind::Vowel, 0) => {
            let pos = e[0];
            for i in 0..5 {
                let bx = x + 4 + i * (w - 12) / 4;
                px.rect(bx, mid - 3, 5, 6, LBL);
            }
            let cx = x + 4 + (pos * (w - 12) as f32) as i32;
            px.fill(cx - 1, mid - 5, 7, 10, ACC);
            px.hline(x + 6, x + w - 6, mid + 8, MID);
        }
        (Kind::Vowel, 1) => {
            let s = 0.7 + e[1] * 0.6;
            plot(px, x, y, w, h, LBL, |f| (hill(f, 0.2, 0.05) + hill(f, 0.5, 0.06) * 0.8 + hill(f, 0.8, 0.05) * 0.6) * 1.8 - 0.9);
            plot(px, x, y, w, h, ACC, |f| (hill(f, 0.2 * s, 0.05) + hill(f, 0.5 * s, 0.06) * 0.8 + hill(f, (0.8 * s).min(1.0), 0.05) * 0.6) * 1.8 - 0.9);
        }
        (Kind::Vowel, 2) => {
            let wd = 0.02 + (1.0 - e[2]) * 0.12;
            area(px, x, y, w, h, ACC, look, |f| hill(f, 0.5, wd) * 1.8 - 0.9);
            plot(px, x, y, w, h, LBL, |f| hill(f, 0.5, 0.14) * 1.8 - 0.9);
        }
        (Kind::Vowel, _) => {
            let d = e[3] * 0.15;
            plot(px, x, y, w, h / 2, ACC, |f| hill(f, 0.4 - d, 0.07) * 1.8 - 0.9);
            plot(px, x, y + h / 2, w, h / 2, INK, |f| hill(f, 0.4 + d, 0.07) * 1.8 - 0.9);
        }
        // ---- COMB: teeth
        (Kind::Comb, 0) => {
            let sp = (3.0 + (1.0 - e[0]) * 12.0) as i32;
            let mut xx = x + 1;
            while xx < x + w {
                px.vline(xx, y, y + h - 1, ACC);
                xx += sp;
            }
        }
        (Kind::Comb, 1) | (Kind::Comb, 2) => {
            let decay = (1.0 - e[1]) * 0.5 + 0.03;
            let blur = 1 + (e[2] * 4.0) as i32;
            let mut i = 0;
            let mut xx = x + 1;
            while xx < x + w {
                let v = (-(i as f32) * decay).exp();
                let hh = ((v * (h - 1) as f32) as i32).max(1);
                let ww = if k == 2 { blur + i / 3 } else { 1 };
                px.tone(xx, y + h - hh, ww, hh, 0.7, ACC, look);
                xx += 6;
                i += 1;
            }
        }
        (Kind::Comb, _) => {
            let d = (e[3] * 4.0) as i32;
            let mut xx = x + 1;
            while xx + d < x + w {
                px.vline(xx, y, mid - 1, INK);
                px.vline(xx + d, mid + 1, y + h - 1, ACC);
                xx += 8;
            }
        }
        (Kind::Read, _) => read_knob(px, k, e, x, y, w, h, look),
        (Kind::Singer, _) => singer_knob(px, k, e, x, y, w, h, look),
        (Kind::Codec, _) => codec_knob(px, CodecM::from(mach), k, e, x, y, w, h, look, t),
        (Kind::Off, _) => {}
    }
}

/// READ: two bars of the track on the grid. Cells that misread play a
/// piece of the moment again (red), the rest passes (grey).
#[allow(clippy::too_many_arguments)]
fn read_art(px: &mut Px, mach: u8, e: [f32; 4], x: i32, y: i32, w: i32, h: i32, look: Look, t: f32, bad: bool) {
    let grid = ErrGrid::from_v(e[1]);
    let n = match grid {
        ErrGrid::Quarter => 8,
        ErrGrid::Eighth => 16,
        ErrGrid::Sixteenth => 32,
    };
    let mode = ReadM::from(mach);
    let cw = w as f32 / n as f32;
    let scroll = (t * 0.5) as usize;
    // which cells misread, as runs of LENGTH cells
    let mut err = [0u8; 32];
    let mut c = 0;
    while c < n {
        let hv = hash(c + scroll * 131);
        if (hv % 1000) as f32 / 1000.0 < e[0] * 0.7 {
            let l = cells_of(e[2], grid) as usize;
            for k in 0..l.min(n - c) {
                err[c + k] = if k == 0 { 1 } else { 2 };
            }
            c += l;
        } else {
            c += 1;
        }
    }
    let mid = y + h / 2;
    let wave = |f: f32| (f * TAU * 14.0).sin() * (0.35 + 0.65 * (f * TAU * 2.0).sin().abs());
    let mut prev: Option<i32> = None;
    let mut start = 0.0;
    for i in 0..w {
        let f = i as f32 / w as f32;
        let ci = ((i as f32 / cw) as usize).min(n - 1);
        let red = err[ci] != 0;
        if err[ci] == 1 && (i as f32 - ci as f32 * cw) < 1.0 {
            start = f;
        }
        let slice = 0.5 / n as f32 * 2.0;
        let v = if red {
            let d = f - start;
            match mode {
                crate::chainerr::ErrMode::Glitch => wave(start + d / 8.0),
                crate::chainerr::ErrMode::Scratch => wave(start - slice * (0.5 - 0.5 * (d / slice * TAU * 0.5).cos())),
                crate::chainerr::ErrMode::Skip => wave(start - slice * 2.0 + d % slice),
                _ => wave(start + d % slice),
            }
        } else {
            wave(f)
        };
        // TONE: darker = smoother, quieter tail
        let v = if red { v * (0.55 + 0.45 * e[3]) } else { v };
        let yy = mid - (v * (h as f32 * 0.42)) as i32;
        let (a, b) = (yy.min(mid), yy.max(mid));
        px.tone(x + i, a, 1, b - a + 1, if red { 0.6 } else { 0.35 }, if red { ACC } else { INK }, look);
        if let Some(p) = prev {
            px.vline(x + i, p.min(yy), p.max(yy), if red { ACC } else { INK });
        }
        prev = Some(yy);
    }
    for k in 0..=n {
        let xx = x + (k as f32 * cw) as i32;
        px.vline(xx.min(x + w - 1), y + h - 3, y + h - 1, if k % (n / 2) == 0 { INK } else { LBL });
    }
    if bad {
        px.rect(x, y, w, h, ACC);
    }
}

#[allow(clippy::too_many_arguments)]
fn read_knob(px: &mut Px, k: usize, e: [f32; 4], x: i32, y: i32, w: i32, h: i32, look: Look) {
    let grid = ErrGrid::from_v(e[1]);
    match k {
        0 => {
            // cells on the grid, the ones that will misread are red
            let n = 16;
            let cw = w / n;
            for c in 0..n {
                let hv = hash(c as usize * 977 + 5);
                let bad = (hv % 1000) as f32 / 1000.0 < e[0] * 0.7;
                let hh = h - 4;
                px.tone(x + c * cw + 1, y + 2, cw - 2, hh, if bad { 0.7 } else { 0.25 }, if bad { ACC } else { INK }, look);
            }
        }
        1 => {
            let n = match grid {
                ErrGrid::Quarter => 4,
                ErrGrid::Eighth => 8,
                ErrGrid::Sixteenth => 16,
            };
            let cw = w as f32 / n as f32;
            for c in 0..n {
                let bx = x + (c as f32 * cw) as i32;
                let hh = if c % (n / 4).max(1) == 0 { h - 4 } else { h / 2 };
                px.tone(bx + 1, y + h - hh - 2, (cw as i32 - 2).max(1), hh, 0.55, INK, look);
            }
        }
        2 => {
            let n = 8;
            let cw = w / n;
            let l = cells_of(e[2], grid) as i32;
            for c in 0..n {
                let red = c >= 1 && c < 1 + l;
                px.tone(x + c * cw + 1, y + 4, cw - 2, h - 8, if red { 0.7 } else { 0.2 }, if red { ACC } else { INK }, look);
            }
            px.hline(x + cw, x + cw * (1 + l) - 2, y + 1, ACC);
        }
        _ => {
            // the tape lowpass: where it closes
            let fc = (e[3] * 0.85 + 0.1).min(1.0);
            area(px, x, y, w, h, INK, look, |f| {
                let g = if f < fc { 1.0 } else { (1.0 - (f - fc) * 6.0).max(0.0) };
                g * 1.8 - 0.9
            });
            let xx = x + (fc * (w - 1) as f32) as i32;
            px.vline(xx, y, y + h - 1, ACC);
        }
    }
}

/// What the SINGER sings now, from the audio thread.
#[derive(Clone, Copy)]
struct SingView {
    v: u32,
    f: [f32; 3],
}

impl SingView {
    fn read(vis: &Vis, si: usize) -> SingView {
        SingView { v: vis.sing[si].load(Ordering::Relaxed), f: [0, 1, 2].map(|j| vis.sing_f[si * 3 + j].load(Ordering::Relaxed)) }
    }
}

/// SINGER: the syllable it sings, big, and the mouth as a dot in the vowel chart
/// (F2 right to left, F1 top to bottom, like the phonetics books draw it).
#[allow(clippy::too_many_arguments)]
fn singer_art(px: &mut Px, e: [f32; 4], x: i32, y: i32, w: i32, h: i32, look: Look, t: f32, sv: SingView) {
    let on = sv.v & (1 << 31) != 0;
    let (b, wd, sy) = (((sv.v >> 16) & 0xFF) as usize, ((sv.v >> 8) & 0xFF) as usize, (sv.v & 0xFF) as usize);
    // the chart
    let cw = (h * 3 / 2).min(w / 2);
    let (qx, qy) = (x + w - cw, y);
    px.rect(qx, qy, cw, h, INK);
    for (f1, f2) in [(270.0, 2290.0), (730.0, 1090.0), (300.0, 870.0), (530.0, 1840.0), (570.0, 840.0)] {
        let (cx, cy) = vowel_xy(f1, f2, qx, qy, cw, h);
        px.set(cx, cy, LBL);
        px.set(cx + 1, cy, LBL);
    }
    let (dx, dy) = vowel_xy(sv.f[0], sv.f[1], qx, qy, cw, h);
    px.tone(qx + 1, dy, cw - 2, (qy + h - 1 - dy).max(0), 0.25, INK, look);
    px.fill(dx - 2, dy - 2, 5, 5, if on { ACC } else { MID });
    // the word: syllables of the current word, the sung one red
    let tw = w - cw - 6;
    let bank = crate::singer::bank(b.min(2));
    let syls = bank.get(wd).copied().unwrap_or(&[]);
    if syls.is_empty() {
        return;
    }
    let big = h >= 60;
    let f = if big { F::Title } else { F::Label };
    let cwid = if big { 9 } else { 7 };
    let total: i32 = syls.iter().map(|s| s.0.len() as i32 * cwid + cwid).sum();
    let mut tx = x + ((tw - total) / 2).max(0);
    let ty = y + h / 2 - if big { 8 } else { 6 };
    for (i, s) in syls.iter().enumerate() {
        let cur = i == sy && on;
        px.t(tx, ty, s.0, f, if cur { ACC } else if i < sy { INK } else { LBL }, Al::L);
        tx += s.0.len() as i32 * cwid + cwid;
    }
    if big {
        // the pitch line: robot steps or human vibrato
        let base = y + h - 8;
        for i in 0..tw {
            let ph = i as f32 / tw as f32;
            let vib = (1.0 - e[3]) * ((ph * 30.0 + t * 6.0).sin() * 2.0);
            let step = ((ph * 8.0).floor() * 1.7).sin() * 3.0 * e[2];
            px.set(x + i, base + (vib + step) as i32, INK);
        }
    }
}

fn vowel_xy(f1: f32, f2: f32, x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    let u = 1.0 - ((f2.clamp(600.0, 2600.0) / 600.0).ln() / (2600.0f32 / 600.0).ln());
    let v = (f1.clamp(220.0, 850.0) / 220.0).ln() / (850.0f32 / 220.0).ln();
    (x + 2 + (u * (w - 5) as f32) as i32, y + 2 + (v * (h - 5) as f32) as i32)
}

#[allow(clippy::too_many_arguments)]
fn singer_knob(px: &mut Px, k: usize, e: [f32; 4], x: i32, y: i32, w: i32, h: i32, look: Look) {
    match k {
        0 => {
            let b = crate::singer::bank_of(e[0]);
            for (i, s) in ["a o u", "da ba", "robot"].iter().enumerate() {
                let tx = x + 4 + i as i32 * (w - 8) / 3;
                px.t(tx, y + h / 2 - 6, *s, F::Small, if i == b { ACC } else { LBL }, Al::L);
            }
            let fill = (e[0] * (w - 2) as f32) as i32;
            px.tone(x + 1, y + h - 5, fill, 4, 0.6, INK, look);
        }
        1 => {
            let n = [2, 4, 8, 16][crate::singer::grid_of(e[1])];
            let cw = w as f32 / n as f32;
            for c in 0..n {
                let bx = x + (c as f32 * cw) as i32;
                px.tone(bx + 1, y + 4, (cw as i32 - 2).max(1), h - 8, if c == 0 { 0.7 } else { 0.4 }, if c == 0 { ACC } else { INK }, look);
            }
        }
        2 => {
            const PENTA: [f32; 6] = [0.0, 2.0, 4.0, 7.0, 9.0, 12.0];
            let n = 8;
            let cw = w / n;
            for i in 0..n {
                let hv = hash(i as usize * 77 + 3);
                let moves = (hv % 1000) as f32 / 1000.0 < e[2];
                let st = if moves { PENTA[(hv >> 10) as usize % 6] } else { 0.0 };
                let yy = y + h - 4 - (st / 12.0 * (h - 8) as f32) as i32;
                px.tone(x + i * cw + 1, yy, cw - 2, 3, 0.8, if moves { ACC } else { INK }, look);
            }
        }
        _ => {
            let r = e[3];
            plot(px, x, y, w, h, INK, |f| {
                let smooth = (f * TAU * 2.0).sin() * 0.7 + (f * TAU * 24.0).sin() * 0.05;
                let stepped = ((f * 8.0).floor() / 4.0 - 1.0).clamp(-1.0, 1.0) * 0.7;
                smooth * (1.0 - r) + stepped * r
            });
        }
    }
}

/// The CODEC machines, big.
#[allow(clippy::too_many_arguments)]
fn codec_art(px: &mut Px, m: CodecM, e: [f32; 4], x: i32, y: i32, w: i32, h: i32, look: Look, t: f32, out: &[f32; VB], bad: bool) {
    let lvl = |a: usize, b: usize| out[a..b].iter().fold(0.0f32, |m, v| m.max(*v));
    match m {
        CodecM::Sine => {
            // three whistles, one row each, height = how loud that formant is
            let rows = [(lvl(0, 7), 2.0f32), (lvl(7, 15), 5.0), (lvl(15, VB), 9.0)];
            let fold = 1.0 + e[2] * e[2] * 12.0;
            let rh = h / 3;
            for (i, (a, cyc)) in rows.iter().enumerate() {
                let ry = y + i as i32 * rh;
                let mid = ry + rh / 2;
                px.hline(x, x + w - 1, mid, MID);
                px.t(x, ry, format!("F{}", i + 1), F::Small, LBL, Al::L);
                let mut prev: Option<i32> = None;
                for k in 0..w {
                    let f = k as f32 / (w - 1) as f32;
                    let s = ((f * TAU * cyc * (1.0 + e[0]) + t * (3.0 + i as f32 * 2.0)).sin() * fold).tanh() / fold.tanh();
                    let yy = mid - (s * a.min(1.0) * (rh / 2 - 2) as f32) as i32;
                    if let Some(p) = prev {
                        px.vline(x + k, p.min(yy), p.max(yy), if bad { ACC } else if i == 0 { ACC } else { INK });
                    }
                    prev = Some(yy);
                }
            }
        }
        CodecM::Cvsd => {
            // the wave as a staircase of up/down steps, the bit stream under it
            let base = y + h - 14;
            let a = lvl(0, VB).min(1.0);
            let stepw = (2.0 + (1.0 - e[0]) * 10.0) as i32;
            let mut est = 0.0f32;
            let mut prev: Option<i32> = None;
            let mut bits: Vec<bool> = Vec::new();
            for k in 0..w {
                let f = k as f32 / (w - 1) as f32;
                let wv = a * 0.9 * (f * TAU * 3.0 + t * 4.0).sin() * (0.6 + 0.4 * (f * TAU * 0.8 - t).sin());
                if k % stepw == 0 {
                    let up = wv > est;
                    est += if up { 0.12 } else { -0.12 };
                    bits.push(up);
                }
                let yy = (y + (h - 16) / 2) - (est * ((h - 16) / 2) as f32) as i32;
                let gy = (y + (h - 16) / 2) - (wv * ((h - 16) / 2) as f32) as i32;
                px.set(x + k, gy, LBL);
                if let Some(p) = prev {
                    px.vline(x + k, p.min(yy), p.max(yy), ACC);
                }
                prev = Some(yy);
            }
            for (i, b) in bits.iter().enumerate() {
                let bx = x + i as i32 * stepw;
                if *b {
                    px.fill(bx, base + 4, (stepw - 1).max(1), 8, INK);
                } else {
                    px.rect(bx, base + 4, (stepw - 1).max(1), 8, MID);
                }
            }
        }
        CodecM::Gsm => {
            // packets going by, the voice inside them; lost ones red and hollow
            let n = 12;
            let bw = w / n;
            let scroll = (t * 4.0) as usize;
            for i in 0..n {
                let id = scroll + i as usize;
                let hv = hash(id * 131 + 7);
                let lost = (hv % 1000) as f32 / 1000.0 < e[1] * e[1] * 0.5;
                let lv = out[(i as usize * VB / n as usize).min(VB - 1)].min(1.0);
                let bx = x + i * bw;
                let ph = (h - 20) as f32 * (0.15 + 0.85 * lv);
                let top = y + h - 12 - ph as i32;
                if lost {
                    px.rect(bx, top, bw - 3, ph as i32, ACC);
                } else {
                    px.tone(bx, top, bw - 3, ph as i32, 0.6, if bad { ACC } else { INK }, look);
                    px.rect(bx, top, bw - 3, ph as i32, INK);
                }
            }
            px.hline(x, x + w - 1, y + h - 10, INK);
            // signal bars, fewer with more loss
            let bars = 4 - (e[1] * 4.0) as i32;
            for b in 0..4 {
                let bh = 3 + b * 3;
                let bx = x + w - 22 + b * 5;
                if b < bars {
                    px.fill(bx, y + 10 - bh + 8, 3, bh, INK);
                } else {
                    px.rect(bx, y + 10 - bh + 8, 3, bh, MID);
                }
            }
            px.t(x + w - 26, y, format!("{:.1}k", crate::codec::gsm_band(e[2]) / 1000.0), F::Small, LBL, Al::R);
        }
    }
}

/// CODEC values, each drawn as what it does.
#[allow(clippy::too_many_arguments)]
fn codec_knob(px: &mut Px, m: CodecM, k: usize, e: [f32; 4], x: i32, y: i32, w: i32, h: i32, look: Look, t: f32) {
    let fx = |i: i32| i as f32 / (w - 1).max(1) as f32;
    let wave = |f: f32| 0.7 * (f * TAU * 2.0).sin() * (0.6 + 0.4 * (f * TAU * 0.7 + 1.0).sin());
    match (m, k) {
        (CodecM::Sine, 0) => {
            // three whistles on a frequency line, moved by FORMANT
            let sh = (e[0] - 0.5) * 0.35;
            for (i, f0) in [0.2f32, 0.48, 0.74].iter().enumerate() {
                let xx = x + (((f0 + sh * f0).clamp(0.02, 0.98)) * (w - 1) as f32) as i32;
                let hh = (h as f32 * [0.9, 0.65, 0.45][i]) as i32;
                px.vline(xx, y + h - hh, y + h - 1, ACC);
                px.fill(xx - 1, y + h - hh, 3, 2, ACC);
                px.vline(x + (f0 * (w - 1) as f32) as i32, y + h - 3, y + h - 1, LBL);
            }
        }
        (CodecM::Sine, 1) | (CodecM::Gsm, 3) if m == CodecM::Sine => {
            let tc = crate::codec::sine_glide_ms(e[1]) / 200.0;
            let target = |f: f32| if (f * 3.0) as i32 % 2 == 0 { 0.6 } else { -0.5 };
            plot(px, x, y, w, h, LBL, target);
            let mut v = 0.6f32;
            let pts: Vec<f32> = (0..w)
                .map(|i| {
                    let kk = 1.0 - (-1.0 / (tc * w as f32).max(0.5)).exp();
                    v += (target(fx(i)) - v) * kk;
                    v
                })
                .collect();
            plot(px, x, y, w, h, ACC, |f| pts[((f * (w - 1) as f32) as usize).min(pts.len() - 1)]);
        }
        (CodecM::Sine, 2) => {
            let fold = 1.0 + e[2] * e[2] * 12.0;
            plot(px, x, y, w, h, LBL, |f| 0.9 * (f * TAU * 2.0).sin());
            plot(px, x, y, w, h, ACC, |f| 0.9 * ((f * TAU * 2.0).sin() * fold).tanh() / fold.tanh());
        }
        (CodecM::Sine, _) => {
            // a free glide in grey, the same pulled onto semitone steps in red
            plot(px, x, y, w, h, LBL, |f| f * 1.6 - 0.8);
            plot(px, x, y, w, h, ACC, |f| {
                let free = f * 1.6 - 0.8;
                let st = (free * 6.0).round() / 6.0;
                free * (1.0 - e[3]) + st * e[3]
            });
        }
        (CodecM::Cvsd, 0) => {
            // the wave, and the staircase the bits draw of it
            let stepw = (2.0 + (1.0 - e[0]) * 10.0) as i32;
            plot(px, x, y, w, h, LBL, wave);
            let mut est = 0.0f32;
            let mut pts = vec![0.0f32; w as usize];
            for i in 0..w {
                if i % stepw == 0 {
                    est += if wave(fx(i)) > est { 0.18 } else { -0.18 };
                }
                pts[i as usize] = est;
            }
            plot(px, x, y, w, h, ACC, |f| pts[((f * (w - 1) as f32) as usize).min(w as usize - 1)]);
        }
        (CodecM::Cvsd, 1) => {
            // the step size: grows on a run of equal bits, falls back after
            let grow = 1.15 + e[1] * 0.6;
            let mut step = 0.05f32;
            let mut pts = vec![0.0f32; w as usize];
            for i in 0..w {
                let run = (fx(i) * 5.0) as i32 % 2 == 0;
                step = if run { (step * (1.0 + (grow - 1.0) * 0.15)).min(1.0) } else { (step * 0.9).max(0.05) };
                pts[i as usize] = step * 1.8 - 0.9;
            }
            for i in 0..w {
                let yy = y + h - 1 - ((pts[i as usize] + 0.9) / 1.8 * (h - 2) as f32) as i32;
                px.tone(x + i, yy, 1, y + h - yy, 0.4, INK, look);
            }
            plot(px, x, y, w, h, ACC, |f| pts[((f * (w - 1) as f32) as usize).min(w as usize - 1)]);
        }
        (CodecM::Cvsd, 2) => {
            // a row of bits, the flipped ones red
            let n = (w / 5).max(1);
            for i in 0..n {
                let hv = hash(i as usize * 13 + (t * 6.0) as usize * 977);
                let bit = hv & 1 == 1;
                let flip = ((hv >> 8) % 1000) as f32 / 1000.0 < e[2] * 0.6;
                let bx = x + i * 5;
                let by = if bit { y + 4 } else { y + h - 9 };
                if flip {
                    px.fill(bx, by, 4, 5, ACC);
                } else {
                    px.rect(bx, by, 4, 5, INK);
                }
            }
        }
        (CodecM::Cvsd, _) | (CodecM::Gsm, 2) => {
            // a frequency line, what the filter lets through
            let cut = if m == CodecM::Cvsd { crate::codec::cvsd_filter(e[3]) } else { crate::codec::gsm_band(e[2]) };
            let lo = if m == CodecM::Gsm { 300.0 * (1.0 - e[2] * 0.7) } else { 20.0 };
            let pos = |hz: f32| ((hz / 50.0).ln() / (400.0f32).ln()).clamp(0.0, 1.0);
            let (a, b) = (pos(lo), pos(cut));
            for i in 0..w {
                let f = fx(i);
                let open = f >= a && f <= b;
                let v = if open { 0.8 } else { 0.8 * (-(if f > b { f - b } else { a - f }) * 18.0).exp() };
                let yy = y + h - 1 - (v * (h - 2) as f32) as i32;
                px.tone(x + i, yy, 1, y + h - yy, 0.5, INK, look);
                px.set(x + i, yy, if open { ACC } else { INK });
            }
        }
        (CodecM::Gsm, 0) => {
            let lv = ((1u32 << crate::codec::gsm_bits(e[0])) - 1) as f32 / 2.0;
            plot(px, x, y, w, h, LBL, wave);
            plot(px, x, y, w, h, ACC, |f| (wave(f) * lv).round() / lv);
        }
        (CodecM::Gsm, 1) => {
            // packets: the lost ones are holes, filled with a fading copy
            let n = 10;
            let bw = w / n;
            for i in 0..n {
                let hv = hash(i as usize * 31 + (t * 2.0) as usize * 131);
                let lost = (hv % 1000) as f32 / 1000.0 < e[1] * e[1] * 0.5 + 0.02 * e[1];
                let bx = x + i * bw;
                if lost {
                    px.rect(bx, y + 6, bw - 2, h - 12, ACC);
                    px.tone(bx + 1, y + h / 2, bw - 4, h / 2 - 7, 0.25, ACC, look);
                } else {
                    px.tone(bx, y + 6, bw - 2, h - 12, 0.6, INK, look);
                }
            }
        }
        (CodecM::Gsm, _) => {
            // a frame plays twice: the wave stutters
            let rep = e[3];
            plot(px, x, y, w, h, LBL, wave);
            plot(px, x, y, w, h, ACC, |f| {
                let seg = (f * 8.0).floor();
                let twice = hash(seg as usize * 7) % 100 < (rep * 60.0) as u32;
                let ff = if twice { (seg - 1.0).max(0.0) / 8.0 + f.fract() * 0.0 + (f * 8.0).fract() / 8.0 } else { f };
                wave(ff)
            });
        }
    }
}

// ------------------------------------------------------------------ drawing

fn draw(ui: &mut egui::Ui, setter: &ParamSetter, params: &VoxParams, vis: &Vis, st: &mut Ui) {
    let t = ui.input(|i| i.time) as f32;
    let mut px = std::mem::replace(&mut st.px, Px::new());
    px.clear(DESK);
    #[cfg(feature = "demo")]
    if let Ok(v) = std::env::var("DVD_SHOT") {
        if v.contains("carrier") {
            st.sel = Sel::Carrier;
        }
        if v.contains("six") && params.slots[5].kind.value() == Kind::Off {
            for (i, k) in [Kind::Talk, Kind::Shift, Kind::Vocoder, Kind::Drive, Kind::Ring, Kind::Read].into_iter().enumerate() {
                set_plain(setter, &params.slots[i].kind, k);
            }
        }
        for (name, m) in [("spell", 0), ("radio", 1), ("box", 2), ("clean", 3)] {
            if v.contains(name) && (params.slots[0].mach.value() != m || params.slots[0].kind.value() != Kind::Talk) {
                set_plain(setter, &params.slots[0].kind, Kind::Talk);
                set_plain(setter, &params.slots[0].mach, m);
                let d = TalkM::from(m as u8).defaults();
                for k in 0..4 {
                    set_plain(setter, params.slots[0].val(k), d[k]);
                }
            }
        }
        if v.contains("six") && t < 1.0 {
            set_plain(setter, &params.slots[2].on, false);
            set_plain(setter, &params.l1_free, true);
            set_plain(setter, params.slots[0].src(0), Src::Lfo1);
            set_plain(setter, params.slots[0].amt(0), 0.5);
            set_plain(setter, params.slots[0].src(1), Src::Step1);
            set_plain(setter, params.slots[0].amt(1), 0.4);
        }
        for (name, kd, m) in [("fft", Kind::Vocoder, 1), ("formant", Kind::Vocoder, 2), ("csine", Kind::Codec, 0), ("cgsm", Kind::Codec, 2)] {
            if v.contains(name) && (params.slots[0].mach.value() != m || params.slots[0].kind.value() != kd) {
                set_plain(setter, &params.slots[0].kind, kd);
                set_plain(setter, &params.slots[0].mach, m);
                let d = if kd == Kind::Codec { CodecM::from(m as u8).defaults() } else { VocM::from(m as u8).defaults() };
                for k in 0..4 {
                    set_plain(setter, params.slots[0].val(k), d[k]);
                }
            }
        }
        if v.contains("singer") && params.slots[0].kind.value() != Kind::Singer {
            set_plain(setter, &params.slots[0].kind, Kind::Singer);
            set_plain(setter, &params.slots[0].mach, 0);
            for k in 0..4 {
                set_plain(setter, params.slots[0].val(k), SingM::DEFAULTS[k]);
            }
        }
        if v.contains("lfo") {
            st.sel = Sel::Lfo(0);
        }
        if v.contains("readdev") && t > 1.0 {
            st.sel = Sel::Slot(1);
        }
        if v.contains("readdev") && params.slots[1].kind.value() != Kind::Read {
            set_plain(setter, &params.slots[1].kind, Kind::Read);
            set_plain(setter, &params.slots[1].mach, 0);
            for k in 0..4 {
                set_plain(setter, params.slots[1].val(k), ReadM::DEFAULTS[k]);
            }
            set_plain(setter, params.slots[1].val(0), 0.8);
        }
        if v.contains("morph") {
            st.sel = Sel::Morph;
            if t < 1.0 {
                if let Ok(mut m) = params.morph.write() {
                    m.sanitize();
                    let base = crate::morph::capture(&params.settings());
                    for c in 0..3 {
                        let mut s = base.clone();
                        s[c] = (s[c] + 0.3 * (c as f32 + 1.0)).fract();
                        s[SLOTS * crate::morph::PER_SLOT] = 0.25 * c as f32;
                        m.states[c] = s;
                        m.set[c] = true;
                    }
                }
                set_plain(setter, &params.morph_on, true);
                set_plain(setter, &params.morph_loop, MorphLoop::Eight);
                set_plain(setter, &params.morph_x, 0.45);
                set_plain(setter, &params.morph_y, 0.4);
            }
        }
        if v.contains("err") && params.errors.value() < 0.5 {
            set_plain(setter, &params.errors, 0.7);
        }
        if v.contains("pmenu") && t < 3.0 {
            st.pmenu = true;
        }
        if v.contains("menu") && !v.contains("pmenu") && st.menu.is_none() && t < 3.0 {
            st.menu = Some(Menu(0, 16, 140));
        }
    }
    let mut help = String::new();
    let menu_open = st.menu.is_some() || st.pmenu || st.saving.is_some();
    // every surface has its own fixed shading, neighbours never look the same
    let looks = Looks { slots: [Look::Lines; 6], carrier: Look::Dither, lfo: [Look::Dots, Look::Lines], env: Look::Pattern, steps: Look::Lines, follow: Look::Dots, glitch: Look::Dither };

    // live data
    let w = vis.ring_w.load(Ordering::Acquire);
    if w > 0 {
        let f = w - 1;
        for k in 0..VB {
            st.out_s[k] += (band_at(vis, f, 0, k) - st.out_s[k]) * 0.35;
            st.in_s[k] += (band_at(vis, f, 1, k) - st.in_s[k]) * 0.35;
        }
    }
    st.hist_w = (st.hist_w + 1) % HIST;
    for s in 0..NUM_SRC {
        st.hist[s][st.hist_w] = vis.src[s].load(Ordering::Relaxed);
    }
    let misread = vis.misread.load(Ordering::Relaxed);

    // ---------------- top bar
    px.t(6, 1, "dvd.vox", F::Title, WHITE, Al::L);
    px.t(46, 2, env!("CARGO_PKG_VERSION"), F::Mono, DLBL, Al::L);
    // presets: < name > SAVE
    {
        let cur_name = params.preset.read().map(|s| s.clone()).unwrap_or_default();
        let cur = st.presets.iter().position(|p| p.name == cur_name);
        let (bx, by) = (82, 2);
        let nw = 112;
        let prev = hit(ui, "pprev", bx, by - 1, 11, 11, Sense::click());
        let name_r = hit(ui, "pname", bx + 13, by - 1, nw, 11, Sense::click());
        let next = hit(ui, "pnext", bx + 15 + nw, by - 1, 11, 11, Sense::click());
        let save = hit(ui, "psave", bx + 30 + nw, by - 1, 30, 11, Sense::click());
        for (r, x, w, label) in [(&prev, bx, 11, "\u{25C0}"), (&next, bx + 15 + nw, 11, "\u{25B6}"), (&save, bx + 30 + nw, 30, "SAVE")] {
            px.rect(x, by - 1, w, 11, if r.hovered() { WHITE } else { DLBL });
            px.t(x + w / 2, by - 1, label, F::Small, WHITE, Al::C);
        }
        px.rect(bx + 13, by - 1, nw, 11, if name_r.hovered() || st.pmenu { WHITE } else { DLBL });
        let shown = if st.saving.is_some() { String::new() } else if cur_name.is_empty() { "no preset".into() } else { cur_name.clone() };
        px.t(bx + 17, by - 1, shown, F::Small, WHITE, Al::L);
        px.t(bx + 9 + nw, by - 1, "\u{25BE}", F::Small, WHITE, Al::R);
        let n = st.presets.len();
        if n > 0 && !menu_open {
            let step = if prev.clicked() {
                Some(cur.map(|c| (c + n - 1) % n).unwrap_or(n - 1))
            } else if next.clicked() {
                Some(cur.map(|c| (c + 1) % n).unwrap_or(0))
            } else {
                None
            };
            if let Some(i) = step {
                load_preset(setter, params, &st.presets[i]);
            }
        }
        if name_r.clicked() && !menu_open {
            st.presets = all_presets();
            st.pmenu = true;
        }
        if save.clicked() && !menu_open {
            st.saving = Some(if st.presets.get(cur.unwrap_or(usize::MAX)).map(|p| p.user).unwrap_or(false) { cur_name.clone() } else { String::new() });
        }
        if prev.hovered() || next.hovered() {
            help = "previous / next preset".into();
        } else if name_r.hovered() {
            help = "presets: click for the list".into();
        } else if save.hovered() {
            help = match presets::user_dir() {
                Some(d) => format!("save everything as your own preset  ({})", d.display()),
                None => "save everything as your own preset".into(),
            };
        }
        // typing a name: a real text field over the pixels
        if let Some(mut name) = st.saving.take() {
            let mut keep = true;
            let pos = Pos2::new((bx + 15) as f32 * 2.0, by as f32 * 2.0 - 2.0);
            egui::Area::new(egui::Id::new("preset_name")).fixed_pos(pos).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
                let te = egui::TextEdit::singleline(&mut name)
                    .desired_width((nw * 2 - 8) as f32)
                    .hint_text("name, then Enter")
                    .font(FontId::new(12.0, FontFamily::Name("inter".into())));
                let r = ui.add(te);
                r.request_focus();
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    keep = false;
                } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    keep = false;
                    let nm = name.trim().to_uppercase();
                    if !nm.is_empty() {
                        let pr = presets::capture(params, &nm);
                        match presets::save(&pr) {
                            Ok(path) => {
                                st.note = Some((format!("saved: {}", path.display()), t as f64));
                                if let Ok(mut s) = params.preset.write() {
                                    *s = nm.clone();
                                }
                            }
                            Err(e) => st.note = Some((format!("could not save: {e}"), t as f64)),
                        }
                        st.presets = all_presets();
                    }
                }
            });
            if keep {
                st.saving = Some(name);
                help = "type a name, Enter saves, Esc cancels".into();
            }
        }
    }
    let mut tx = LW as i32 - 6;
    let tops = [
        ("OUT", params.gain.normalized_value_to_string(params.gain.unmodulated_normalized_value(), true)),
        ("MIX", format!("{:.0}", params.mix.unmodulated_plain_value() * 100.0)),
        ("DISC", format!("{}", params.seed.value())),
    ];
    for (i, (label, shown)) in tops.into_iter().enumerate() {
        let vw = if i == 0 { 34 } else { 14 };
        let lw = label.len() as i32 * 4 + 2;
        px.t(tx, 2, shown, F::Mono, WHITE, Al::R);
        px.t(tx - vw - 3, 2, label, F::Label, DLBL, Al::R);
        let r = hit(ui, ("top", i), tx - vw - lw - 3, 0, vw + lw + 3, 13, Sense::click_and_drag());
        if !menu_open {
            match i {
                0 => drive(ui, setter, &params.gain, &r, 200.0),
                1 => drive(ui, setter, &params.mix, &r, 200.0),
                _ => drive(ui, setter, &params.seed, &r, 400.0),
            }
        }
        if r.hovered() {
            help = match i {
                0 => "output level".into(),
                1 => "dry / wet of the whole chain".into(),
                _ => "DISC: which disc. every disc misreads in its own way (the random seed)".into(),
            };
        }
        if r.hovered() {
            px.hline(tx - vw - lw - 3, tx, 12, DLBL);
        }
        tx -= vw + lw + 14;
    }
    px.hline(0, LW as i32 - 1, 14, DLBL);

    // ---------------- chain
    let y0 = 20;
    let ch = 92;
    let active: Vec<usize> = (0..SLOTS).filter(|&i| params.slots[i].kind.value() != Kind::Off).collect();
    if let Sel::Slot(s) = st.sel {
        if params.slots[s].kind.value() == Kind::Off {
            st.sel = active.first().map(|&i| Sel::Slot(i)).unwrap_or(Sel::Carrier);
        }
    }
    let (in_x, in_w) = (6, 50);
    let (car_x, car_w) = (62, 92);
    let (out_w, plus_w) = (50, 22);
    let out_x = LW as i32 - 6 - out_w - 3;
    let dev_x0 = car_x + car_w + 8;
    let n = active.len().max(1) as i32;
    let room = out_x - 8 - dev_x0 - if active.len() < SLOTS { plus_w + 8 } else { 0 };
    let dw = ((room - (n - 1) * 8) / n).min(200);
    let dev_x = |j: usize| dev_x0 + j as i32 * (dw + 8);
    let plus_x = dev_x(active.len());

    // cables first, the windows sit on them
    let ay = y0 + 46;
    px.hline(in_x + in_w, out_x, ay, DLBL);
    for (j, &si) in active.iter().enumerate() {
        if uses_carrier(params.slots[si].kind.value()) {
            let (cx, dx) = (car_x + car_w / 2, dev_x(j) + dw / 2);
            px.vline(cx, y0 + ch, y0 + ch + 6, ACC);
            px.hline(cx, dx, y0 + ch + 6, ACC);
            px.vline(dx, y0 + ch, y0 + ch + 6, ACC);
        }
    }

    // IN
    win(&mut px, in_x, y0, in_w, ch, "IN", "", false);
    px.t(in_x + 4, y0 + 14, "voice", F::Label, LBL, Al::L);
    if w > 0 {
        for i in 0..(in_w - 8) {
            let f = w.saturating_sub(1 + ((in_w - 9 - i) * 2) as usize);
            let hh = (frame_level(vis, f, 1) * 26.0) as i32;
            if hh > 0 && i % 2 == 0 {
                px.vline(in_x + 4 + i, y0 + 52 - hh, y0 + 52 + hh, INK);
            }
        }
    }
    px.hline(in_x + 4, in_x + in_w - 5, y0 + 52, MID);

    // CARRIER
    let car_sel = st.sel == Sel::Carrier;
    win(&mut px, car_x, y0, car_w, ch, "CARRIER", "", car_sel);
    {
        let cl = looks.carrier;
        px.t(car_x + 4, y0 + 14, params.carrier.value().label(), F::Label, INK, Al::L);
        px.t(car_x + car_w - 4, y0 + 14, params.wave.value().label(), F::Small, LBL, Al::R);
        // the carrier wave
        let (wx, wy, ww, wh) = (car_x + 4, y0 + 28, car_w - 8, 28);
        let wave = params.wave.value();
        let mut prev = wy + wh / 2;
        for i in 0..ww {
            let ph = (i as f32 / ww as f32 * 3.0 + t * 0.5).fract();
            let v = match wave {
                Wave::Saw => ph * 2.0 - 1.0,
                Wave::Square => {
                    if ph < 0.5 {
                        0.8
                    } else {
                        -0.8
                    }
                }
                Wave::Choir => ((ph * 6.283).sin() + (ph * 6.283 * 2.01 + 1.0).sin() * 0.6) * 0.6,
                Wave::Buzz => {
                    if ph < 0.12 {
                        1.0
                    } else {
                        -0.3
                    }
                }
                Wave::Efm => {
                    if hash((i / 3) as usize + (t * 4.0) as usize) % 2 == 0 {
                        0.7
                    } else {
                        -0.7
                    }
                }
                Wave::Noise => (hash(i as usize + (t * 30.0) as usize) % 1000) as f32 / 500.0 - 1.0,
            };
            let yy = wy + wh / 2 - (v * wh as f32 * 0.45) as i32;
            let (a, b) = (yy.min(wy + wh / 2), yy.max(wy + wh / 2));
            px.tone(wx + i, a, 1, b - a + 1, 0.4, INK, cl);
            px.vline(wx + i, prev, yy, INK);
            prev = yy;
        }
        let (df, dc) = (vis.det_f.load(Ordering::Relaxed), vis.det_conf.load(Ordering::Relaxed));
        let ln = vis.last_note.load(Ordering::Relaxed);
        let note_s = if ln >= 0 {
            format!("note {}{}", KEYS[(ln % 12) as usize], ln / 12 - 2)
        } else if dc > 0.75 && df > 50.0 {
            let m = 69.0 + 12.0 * (df / 440.0).log2();
            let nn = m.round() as i32;
            format!("voice {}{}", KEYS[nn.rem_euclid(12) as usize], nn / 12 - 2)
        } else {
            "no note".to_string()
        };
        px.t(car_x + 4, y0 + 62, note_s, F::Mono, if ln >= 0 { ACC } else { LBL }, Al::L);
        px.t(car_x + 4, y0 + 76, format!("oct {:+}  {} bands", params.octave.value(), params.bands.value()), F::Small, LBL, Al::L);
        let r = hit(ui, "car_win", car_x, y0, car_w, ch, Sense::click());
        if r.clicked() && !menu_open {
            st.sel = Sel::Carrier;
        }
    }

    // devices
    let mut swap: Option<(usize, usize)> = None;
    for (j, &si) in active.iter().enumerate() {
        let sp = &params.slots[si];
        let kind = sp.kind.value();
        let mach = sp.mach.value() as u8;
        let x = dev_x(j);
        let sel = st.sel == Sel::Slot(si);
        let look = kind_look(kind);
        let model = current_model(sp).unwrap_or("");
        let r = hit(ui, ("dev", si), x, y0, dw, 44, Sense::click());
        if r.clicked() && !menu_open {
            st.sel = Sel::Slot(si);
        }
        if r.hovered() {
            help = format!("{}  (click: open below)", modules::dhelp(kind, mach));
        }
        let dev_on = sp.on.value();
        let mut title = format!("{} {}", j + 1, kind.label());
        title.truncate(((dw - 26) as f32 / 4.6).max(3.0) as usize);
        win(&mut px, x, y0, dw, ch, &title, "", st.sel == Sel::Slot(si) || sel);
        if dw > 110 {
            px.t(x + dw - 13, y0 + 2, model, F::Label, if sel { WHITE } else { LBL }, Al::R);
        }
        let (pc, ph) = power(&mut px, ui, ("pow", si), x, y0, dev_on, sel);
        if pc && !menu_open {
            set_plain(setter, &sp.on, !dev_on);
        }
        if ph {
            help = if dev_on { "switch this device off (the signal passes through)".into() } else { "switch this device on".into() };
        }
        let (xc, xh) = closer(&mut px, ui, ("del", si), x + dw - 11, y0, sel);
        if xc && !menu_open {
            set_plain(setter, &sp.kind, Kind::Off);
            set_plain(setter, &sp.on, true);
            if st.sel == Sel::Slot(si) {
                st.sel = Sel::Carrier;
            }
        }
        if xh {
            help = "remove this device from the chain".into();
        }
        let bad = misread & (1 << si) != 0;
        let mut e = [0.0f32; 4];
        for (k, ev) in e.iter_mut().enumerate() {
            *ev = if sp.src(k).value() == Src::Off { sp.val(k).unmodulated_plain_value() } else { vis.eff[si * 4 + k].load(Ordering::Relaxed) };
        }
        device_art(&mut px, kind, mach, e, x + 4, y0 + 14, dw - 8, 28, look, t, &st.out_s, bad, SingView::read(vis, si));
        if !dev_on {
            // switched off: the picture fades behind the window grey
            px.tone(x + 2, y0 + 13, dw - 4, 31, 0.7, WIN, Look::Dither);
            px.t(x + dw / 2, y0 + 23, "OFF", F::Label, ACC, Al::C);
        }
        if bad {
            px.fill(x + dw - 10, y0 + 14, 6, 6, ACC);
        }
        let names = modules::names(kind, mach);
        if dw >= 110 {
            let cw = (dw - 12) / 2;
            for k in 0..4 {
                let cx = x + 4 + (k as i32 % 2) * (cw + 4);
                let cy = y0 + 46 + (k as i32 / 2) * 22;
                let p = sp.val(k);
                let src = sp.src(k).value();
                let on = src != Src::Off;
                px.t(cx, cy, names[k], F::Small, LBL, Al::L);
                let shown = modules::pshow(kind, mach, k, e[k]);
                px.t(cx + cw, cy, shown, F::Small, if on { ACC } else { INK }, Al::R);
                bar_px(&mut px, cx, cy + 10, cw, 5, p.unmodulated_plain_value(), if on { Some(e[k]) } else { None }, param_look(look, k));
                if on {
                    px.t(cx, cy + 16, src.short(), F::Small, ACC, Al::L);
                }
                let r = hit(ui, ("cbar", si, k), cx, cy + 8, cw, 9, Sense::click_and_drag());
                if !menu_open {
                    drive(ui, setter, p, &r, (cw * 2) as f32);
                }
            }
        } else {
            for k in 0..4 {
                let cy = y0 + 48 + k as i32 * 10;
                let p = sp.val(k);
                let on = sp.src(k).value() != Src::Off;
                px.t(x + 4, cy - 3, &names[k][..1], F::Small, LBL, Al::L);
                bar_px(&mut px, x + 12, cy, dw - 16, 5, p.unmodulated_plain_value(), if on { Some(e[k]) } else { None }, param_look(look, k));
                let r = hit(ui, ("cbar", si, k), x + 12, cy - 2, dw - 16, 9, Sense::click_and_drag());
                if !menu_open {
                    drive(ui, setter, p, &r, ((dw - 16) * 2) as f32);
                }
            }
        }
    }
    // + add a device
    if active.len() < SLOTS {
        let x = plus_x;
        for yy in (y0..y0 + 40).step_by(3) {
            px.set(x, yy, DLBL);
            px.set(x + plus_w - 1, yy, DLBL);
        }
        for xx in (x..x + plus_w).step_by(3) {
            px.set(xx, y0, DLBL);
            px.set(xx, y0 + 39, DLBL);
        }
        px.t(x + plus_w / 2, y0 + 12, "+", F::Title, WHITE, Al::C);
        px.t(x + plus_w / 2, y0 + 42, "ADD", F::Small, DLBL, Al::C);
        let r = hit(ui, "plus", x, y0, plus_w, 50, Sense::click());
        if r.clicked() && !menu_open {
            // the new device goes to the end of the chain
            if let Some(free) = (0..SLOTS).find(|&i| params.slots[i].kind.value() == Kind::Off) {
                set_plain(setter, &params.slots[free].kind, Kind::Drive);
                if let Some((_, v)) = models(Kind::Drive).first() {
                    for k in 0..4 {
                        set_plain(setter, params.slots[free].val(k), v[k]);
                    }
                }
                let mut cur = free;
                while let Some(nx) = (cur + 1..SLOTS).find(|&i| params.slots[i].kind.value() != Kind::Off) {
                    swap_slots(setter, &params.slots[cur], &params.slots[nx]);
                    cur = nx;
                }
                st.sel = Sel::Slot(cur);
                st.menu = Some(Menu(cur, x - 60, y0 + 12));
            }
        }
    }
    // OUT
    win(&mut px, out_x, y0, out_w, ch, "OUT", "", false);
    if w > 0 {
        for i in 0..(out_w - 8) {
            let f = w.saturating_sub(1 + ((out_w - 9 - i) * 2) as usize);
            let hh = (frame_level(vis, f, 0) * 26.0) as i32;
            if hh > 0 && i % 2 == 0 {
                px.vline(out_x + 4 + i, y0 + 52 - hh, y0 + 52 + hh, if misread_at(vis, f) { ACC } else { INK });
            }
        }
    }
    px.hline(out_x + 4, out_x + out_w - 5, y0 + 52, MID);
    px.t(out_x + 4, y0 + 14, "speakers", F::Label, LBL, Al::L);

    // ---------------- the selected device, big
    let ey = 128;
    let eh = 172;
    let (ex, ew) = (6, LW as i32 - 15);
    match st.sel {
        Sel::Slot(si) => {
            let sp = &params.slots[si];
            let kind = sp.kind.value();
            let mach = sp.mach.value() as u8;
            let look = kind_look(kind);
            let j = active.iter().position(|&a| a == si).unwrap_or(0);
            let title = format!("{} {}  \u{25BE}", j + 1, kind.label());
            win(&mut px, ex, ey, ew, eh, &title, "", true);
            let (pc, ph) = power(&mut px, ui, ("bigpow", si), ex, ey, sp.on.value(), true);
            if pc && !menu_open {
                set_plain(setter, &sp.on, !sp.on.value());
            }
            if ph {
                help = "on / off: off lets the signal pass through".into();
            }
            let tr = hit(ui, "kind_title", ex + 10, ey, 110, 11, Sense::click());
            if tr.clicked() && !menu_open {
                st.menu = Some(Menu(si, ex + 10, ey + 12));
            }
            // title bar tools
            let mut bx = ex + ew - 4;
            let tools: [(String, i32); 3] = [("REMOVE".into(), 36), ("\u{25B6}".into(), 14), ("\u{25C0}".into(), 14)];
            for (ti, (label, tw)) in tools.iter().enumerate() {
                bx -= tw;
                let r = hit(ui, ("tool", ti), bx, ey + 1, *tw, 10, Sense::click());
                px.rect(bx, ey + 2, *tw, 8, WHITE);
                px.t(bx + tw / 2, ey + 1, label.clone(), F::Small, WHITE, Al::C);
                if r.clicked() && !menu_open {
                    match ti {
                        0 => set_plain(setter, &sp.kind, Kind::Off),
                        1 => {
                            if let Some(&nx) = active.get(j + 1) {
                                swap = Some((si, nx));
                            }
                        }
                        2 => {
                            if j > 0 {
                                swap = Some((si, active[j - 1]));
                            }
                        }
                        _ => {}
                    }
                }
                bx -= 4;
            }

            // models
            let lx = ex + 6;
            if let Some(list) = machine_list(kind) {
                // real machines, each its own algorithm
                px.t(lx, ey + 15, "MACHINES", F::Small, LBL, Al::L);
                let cur_m = machine_of(kind, mach);
                // five machines need tighter rows to leave room for the presets
                let pitch = if list.len() > 4 { 21 } else { 26 };
                let bh = pitch - 4;
                for (row, m) in list.iter().enumerate() {
                    let my = ey + 26 + row as i32 * pitch;
                    let on = cur_m == m.idx;
                    if on {
                        px.fill(lx, my, 96, bh, ACC);
                    }
                    px.t(lx + 4, my + 1, m.name, F::Label, if on { WHITE } else { INK }, Al::L);
                    px.t(lx + 4, my + 11, m.line, F::Small, if on { WHITE } else { LBL }, Al::L);
                    let r = hit(ui, ("mach", row), lx, my, 96, bh, Sense::click());
                    if r.hovered() {
                        help = format!("{}  (click: switch, starts from its own settings)", m.help);
                    }
                    if r.clicked() && !menu_open && !on {
                        set_plain(setter, &sp.mach, m.idx as i32);
                        for k in 0..4 {
                            set_plain(setter, sp.val(k), m.defaults[k]);
                            set_plain(setter, sp.src(k), Src::Off);
                            set_plain(setter, sp.amt(k), 0.0);
                        }
                    }
                }
                // presets of this machine
                let py = ey + 26 + list.len() as i32 * pitch + 5;
                px.t(lx, py, "PRESETS", F::Small, LBL, Al::L);
                for (pi, pr) in presets::machine_presets(kind, cur_m).iter().enumerate() {
                    let (bx, by) = (lx + (pi as i32 % 2) * 49, py + 10 + (pi as i32 / 2) * 13);
                    let on = (0..4).all(|k| (sp.val(k).unmodulated_plain_value() - pr.vals[k]).abs() < 0.005)
                        && (0..4).all(|k| {
                            let want = pr.mods.iter().find(|m| m.0 == k);
                            match want {
                                Some((_, s_, a)) => sp.src(k).value() == *s_ && (sp.amt(k).unmodulated_plain_value() - a).abs() < 0.005,
                                None => sp.src(k).value() == Src::Off || sp.amt(k).unmodulated_plain_value() == 0.0,
                            }
                        });
                    let r = button(&mut px, ui, ("tpre", pi), bx, by, 47, pr.name, on);
                    if r.hovered() {
                        let mods: Vec<String> = pr.mods.iter().map(|(k, s_, _)| format!("{} by {}", names_lc(kind, mach, *k), s_.help())).collect();
                        help = if mods.is_empty() { format!("preset {}", pr.name) } else { format!("preset {}: {}", pr.name, mods.join(", ")) };
                    }
                    if r.clicked() && !menu_open {
                        for k in 0..4 {
                            set_plain(setter, sp.val(k), pr.vals[k]);
                            let want = pr.mods.iter().find(|m| m.0 == k);
                            set_plain(setter, sp.src(k), want.map(|m| m.1).unwrap_or(Src::Off));
                            set_plain(setter, sp.amt(k), want.map(|m| m.2).unwrap_or(0.0));
                        }
                    }
                }
            }
            if machine_list(kind).is_none() {
            px.t(lx, ey + 15, "MODELS", F::Small, LBL, Al::L);
            let cur = current_model(sp);
            for (mi, (name, vals)) in models(kind).iter().enumerate() {
                let my = ey + 26 + mi as i32 * 26;
                let on = cur == Some(*name);
                if on {
                    px.fill(lx, my, 96, 22, ACC);
                }
                px.t(lx + 4, my + 1, *name, F::Label, if on { WHITE } else { INK }, Al::L);
                let desc = format!("{}  {}", kind.show(0, vals[0]), kind.show(1, vals[1]));
                px.t(lx + 4, my + 11, desc, F::Small, if on { WHITE } else { LBL }, Al::L);
                let r = hit(ui, ("model", mi), lx, my, 96, 22, Sense::click());
                if r.hovered() {
                    help = format!("model {name}: sets the four values in one click");
                }
                if r.clicked() && !menu_open {
                    for k in 0..4 {
                        set_plain(setter, sp.val(k), vals[k]);
                    }
                }
            }
            }

            // the big picture
            let (dx, dy, dwid, dh) = (ex + 112, ey + 16, 262, 104);
            let mut e = [0.0f32; 4];
            for (k, ev) in e.iter_mut().enumerate() {
                *ev = if sp.src(k).value() == Src::Off { sp.val(k).unmodulated_plain_value() } else { vis.eff[si * 4 + k].load(Ordering::Relaxed) };
            }
            device_art(&mut px, kind, mach, e, dx, dy, dwid, dh, look, t, &st.out_s, misread & (1 << si) != 0, SingView::read(vis, si));
            if hit(ui, "art", dx, dy, dwid, dh, Sense::hover()).hovered() {
                help = modules::dhelp(kind, mach).to_string();
            }
            // underneath: what happens over time, drawn differently from the picture
            let (sy, sh) = (ey + 132, 34);
            let frame_ms = match TalkM::from(mach) {
                TalkM::Spell => crate::talkm::spell_frame_ms(e[0]),
                TalkM::Radio => 22.5,
                TalkM::Talkbox => 0.0,
                TalkM::Clean => modules::talk_frame_ms(e[3]),
            };
            if kind == Kind::Talk && frame_ms > 0.0 {
                // FRAMES: the voice as a thin line, the frames TALK holds as a red staircase
                px.t(dx, sy - 9, "FRAMES", F::Small, LBL, Al::L);
                let span = 160usize;
                let hold = ((frame_ms / 1000.0 * 48000.0 / 256.0).round() as usize).max(1);
                let ypos = |v: f32| sy + sh - 1 - (v.clamp(0.0, 1.0) * (sh - 2) as f32) as i32;
                // a tick per frame, thinned so they never sit closer than 6 px
                let spacing = dwid as f32 * hold as f32 / span as f32;
                let tick_every = (6.0 / spacing).ceil().max(1.0) as usize;
                let mut prev_g: Option<i32> = None;
                let mut prev_r: Option<i32> = None;
                for i in 0..dwid {
                    let back = span - 1 - (i as usize * span / dwid as usize);
                    let f = w.saturating_sub(1 + back);
                    let held = f - f % hold;
                    let g = ypos(frame_level(vis, f, 1));
                    let r = ypos(frame_level(vis, held, 1));
                    if let Some(p) = prev_g {
                        px.vline(dx + i, p, g, MID);
                    }
                    px.set(dx + i, g, MID);
                    if let Some(p) = prev_r {
                        px.vline(dx + i, p, r, ACC);
                    }
                    px.set(dx + i, r, ACC);
                    prev_g = Some(g);
                    prev_r = Some(r);
                    if f % (hold * tick_every) == 0 && i > 0 {
                        px.vline(dx + i, sy + sh, sy + sh + 2, INK);
                    }
                }
                px.t(dx + dwid - 6, sy - 9, format!("{:.1} ms per frame", frame_ms), F::Small, LBL, Al::R);
            } else {
                // IN against OUT: the voice as dots, what comes out as a surface, red where the disc misread
                px.t(dx, sy - 9, "IN \u{00B7} OUT", F::Small, LBL, Al::L);
                let span = 160usize;
                let base = sy + sh - 1;
                for i in 0..dwid {
                    let back = span - 1 - (i as usize * span / dwid as usize);
                    let f = w.saturating_sub(1 + back);
                    let o = (frame_level(vis, f, 0) * (sh - 2) as f32) as i32;
                    let iv = (frame_level(vis, f, 1) * (sh - 2) as f32) as i32;
                    let bad = misread_at(vis, f);
                    px.tone(dx + i, base - o, 1, o + 1, 0.5, if bad { ACC } else { INK }, look);
                    if i % 3 == 0 {
                        px.set(dx + i, base - iv, LBL);
                    }
                }
            }
            px.hline(dx, dx + dwid - 1, sy + sh, INK);
            if hit(ui, "strip", dx, sy - 10, dwid, sh + 12, Sense::hover()).hovered() {
                help = if kind == Kind::Talk {
                    "grey: your voice. red: what TALK hears, one value per frame. longer FRAME = wider steps, slower robot".into()
                } else {
                    "dots: your voice coming in. surface: what comes out of the chain. red: the disc misread".into()
                };
            }

            // controls: every value drawn as what it does
            let cx0 = ex + ew - 248;
            px.vline(cx0 - 6, ey + 14, ey + eh - 4, MID);
            let names = modules::names(kind, mach);
            let cw = 116;
            for k in 0..4 {
                let cx = cx0 + (k as i32 % 2) * (cw + 8);
                let cy = ey + 15 + (k as i32 / 2) * 54;
                let p = sp.val(k);
                let src = sp.src(k).value();
                let on = src != Src::Off;
                px.t(cx, cy, names[k], F::Label, INK, Al::L);
                let base = p.unmodulated_plain_value();
                let modded = on && sp.amt(k).unmodulated_plain_value() != 0.0;
                if modded {
                    // what you set, and where the modulation has it right now
                    let ms = modules::pshow(kind, mach, k, e[k]);
                    px.t(cx + cw, cy, ms.clone(), F::Mono, ACC, Al::R);
                    let mw_ = ms.chars().count() as i32 * 5 + 2;
                    px.t(cx + cw - mw_, cy, format!("{} \u{203A}", modules::pshow(kind, mach, k, base)), F::Mono, LBL, Al::R);
                } else {
                    px.t(cx + cw, cy, modules::pshow(kind, mach, k, base), F::Mono, INK, Al::R);
                }
                let (ky, kh) = (cy + 11, 30);
                px.rect(cx, ky, cw, kh, INK);
                knob_art(&mut px, kind, mach, k, e, cx + 2, ky + 2, cw - 4, kh - 4, param_look(look, k), t);
                let r = hit(ui, ("bbar", si, k), cx, ky, cw, kh, Sense::click_and_drag());
                if !menu_open {
                    drive(ui, setter, p, &r, (cw * 2) as f32);
                }
                if r.hovered() || r.dragged() {
                    let dflt = modules::pshow(kind, mach, k, p.default_plain_value());
                    help = format!("{}: {}  (drag, shift = fine, double click = back to {dflt})", names[k], modules::phelp(kind, mach, k));
                }
                // a ruler under the picture: grey = default, black = set, red = now
                let ry_ = ky + kh + 2;
                let rx_ = |v: f32| cx + 1 + ((cw - 3) as f32 * v.clamp(0.0, 1.0)).round() as i32;
                px.hline(cx, cx + cw - 1, ry_, MID);
                px.vline(rx_(p.default_plain_value()), ry_ - 1, ry_ + 1, LBL);
                let bxp = rx_(base);
                px.fill(bxp - 1, ry_ - 1, 2, 3, INK);
                if modded {
                    let exx = rx_(e[k]);
                    px.hline(bxp.min(exx), bxp.max(exx), ry_, ACC);
                    px.fill(exx - 1, ry_ - 1, 2, 3, ACC);
                }
                // modulation on its own line: source chip + depth
                let my = ky + kh + 6;
                let chip = hit(ui, ("src", si, k), cx, my, 18, 7, Sense::click());
                px.fill(cx, my, 18, 7, if on { ACC } else { WIN });
                px.rect(cx, my, 18, 7, if on { ACC } else { MID });
                px.t(cx + 9, my - 1, src.short(), F::Small, if on { WHITE } else { LBL }, Al::C);
                if !menu_open {
                    drive(ui, setter, sp.src(k), &chip, 40.0);
                }
                if chip.hovered() {
                    help = format!("mod source: {}  (click / right click / wheel)", src.help());
                }
                let (dx2, dw2) = (cx + 22, cw - 22);
                let amt = sp.amt(k).unmodulated_plain_value();
                let bip = modules::bipolar(kind, mach, k);
                px.hline(dx2, dx2 + dw2 - 1, my + 3, MID);
                // zero sits in the middle for +/- values, on the left for 0..100 values
                let zx = if bip { dx2 + dw2 / 2 } else { dx2 };
                px.vline(zx, my + 1, my + 5, MID);
                let ax = if bip { zx + (amt * dw2 as f32 * 0.5) as i32 } else { zx + (amt.max(0.0) * (dw2 - 1) as f32) as i32 };
                if amt != 0.0 {
                    px.fill(zx.min(ax), my + 2, (ax - zx).abs() + 1, 3, if on { ACC } else { LBL });
                }
                let dr = hit(ui, ("amt", si, k), dx2, my, dw2, 7, Sense::click_and_drag());
                if !menu_open {
                    drive_amt(ui, setter, sp.amt(k), &dr, dw2 as f32 * 2.0, bip);
                }
                if dr.hovered() || dr.dragged() {
                    help = if bip {
                        format!("mod depth {:+.0}%  (drag from the middle, double click = 0)", amt * 100.0)
                    } else {
                        format!("mod depth {:.0}%  (drag from the left, double click = 0)", amt.max(0.0) * 100.0)
                    };
                }
            }
            // mix: dry fading into wet
            let my = ey + 128;
            let mx_ = cx0;
            let mw_ = 2 * cw + 8;
            let mixv = sp.mix.unmodulated_plain_value();
            px.t(mx_, my, "MIX", F::Label, INK, Al::L);
            px.t(mx_ + mw_, my, format!("{:.0}% wet", mixv * 100.0), F::Mono, INK, Al::R);
            px.rect(mx_, my + 11, mw_, 16, INK);
            let split = mx_ + 1 + ((mw_ - 2) as f32 * mixv) as i32;
            px.tone(mx_ + 1, my + 12, split - mx_ - 1, 14, 0.6, ACC, look);
            px.tone(split, my + 12, mx_ + mw_ - 1 - split, 14, 0.2, INK, look);
            px.vline(split, my + 11, my + 26, INK);
            let r = hit(ui, ("mix", si), mx_, my + 11, mw_, 16, Sense::click_and_drag());
            if !menu_open {
                drive(ui, setter, &sp.mix, &r, (mw_ * 2) as f32);
            }
            if r.hovered() {
                help = "red: this device's sound, grey: what came in untouched".into();
            }
        }
        Sel::Morph => {
            let on = params.morph_on.value();
            win(&mut px, ex, ey, ew, eh, "MORPH", "", true);
            let (pc, ph) = power(&mut px, ui, "mbigpow", ex, ey, on, true);
            if pc && !menu_open {
                set_plain(setter, &params.morph_on, !on);
            }
            if ph {
                help = "on / off: off and the knobs alone decide".into();
            }
            let lp = params.morph_loop.value();
            // the pad
            let (gx, gy, gw, gh) = (ex + 10, ey + 18, 210, 146);
            morph_pad(&mut px, gx, gy, gw, gh, params, vis, &st.rec, true);
            let r = hit(ui, "mpad", gx, gy, gw, gh, Sense::click_and_drag());
            if !menu_open {
                let at = r.interact_pointer_pos().map(|p| (((p.x / 2.0) - gx as f32) / (gw - 1) as f32, ((p.y / 2.0) - gy as f32) / (gh - 1) as f32));
                let at = at.map(|(u, v)| (u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)));
                if lp == MorphLoop::Path {
                    if r.drag_started() {
                        st.rec.clear();
                    }
                    if let (true, Some((u, v))) = (r.dragged(), at) {
                        let far = st.rec.last().map(|l| (l[0] - u).hypot(l[1] - v) > 0.01).unwrap_or(true);
                        if far {
                            st.rec.push([u, v]);
                        }
                    }
                    if r.drag_stopped() {
                        if st.rec.len() >= 2 {
                            if let Ok(mut m) = params.morph.write() {
                                m.path = resample(&st.rec);
                            }
                            if !on {
                                set_plain(setter, &params.morph_on, true);
                            }
                        }
                        st.rec.clear();
                    }
                } else {
                    if r.drag_started() {
                        setter.begin_set_parameter(&params.morph_x);
                        setter.begin_set_parameter(&params.morph_y);
                        if !on {
                            set_plain(setter, &params.morph_on, true);
                        }
                    }
                    if let (true, Some((u, v))) = (r.dragged(), at) {
                        setter.set_parameter(&params.morph_x, u);
                        setter.set_parameter(&params.morph_y, v);
                    }
                    if r.drag_stopped() {
                        setter.end_set_parameter(&params.morph_x);
                        setter.end_set_parameter(&params.morph_y);
                    }
                    if let (true, Some((u, v))) = (r.clicked(), at) {
                        set_plain(setter, &params.morph_x, u);
                        set_plain(setter, &params.morph_y, v);
                    }
                }
            }
            if r.hovered() {
                help = if lp == MorphLoop::Path { "draw: drag a line, the point follows it in a loop".into() } else { "drag the point: near a corner = that state, in between = a mix".into() };
            }
            // the four states
            let sx = gx + gw + 16;
            px.t(sx, ey + 15, "STATES", F::Small, LBL, Al::L);
            let m = params.morph.read().map(|m| m.clone()).unwrap_or_default();
            let wt = crate::morph::weights(vis.morph_x.load(Ordering::Relaxed), vis.morph_y.load(Ordering::Relaxed));
            for c in 0..4 {
                let ry = ey + 28 + c as i32 * 22;
                px.fill(sx, ry, 13, 13, if m.set[c] { INK } else { WHITE });
                px.rect(sx, ry, 13, 13, INK);
                px.t(sx + 7, ry, ["A", "B", "C", "D"][c], F::Label, if m.set[c] { WHITE } else { INK }, Al::C);
                let pos = ["top left", "top right", "bottom left", "bottom right"][c];
                px.t(sx + 18, ry - 1, pos, F::Small, LBL, Al::L);
                if m.set[c] {
                    // how much of it you hear right now
                    let bw_ = 70;
                    px.rect(sx + 18, ry + 9, bw_, 4, INK);
                    px.tone(sx + 19, ry + 10, ((bw_ - 2) as f32 * if on { wt[c] } else { 0.0 }) as i32, 2, 0.8, ACC, Look::Lines);
                } else {
                    px.t(sx + 18, ry + 6, "empty: the knobs", F::Small, MID, Al::L);
                }
                let bx = sx + 100;
                let sb = button(&mut px, ui, ("mstore", c), bx, ry + 2, 36, "STORE", false);
                let lb = button(&mut px, ui, ("mload", c), bx + 40, ry + 2, 30, "LOAD", false);
                let xb = button(&mut px, ui, ("mclr", c), bx + 74, ry + 2, 12, "x", false);
                if !menu_open {
                    if sb.clicked() {
                        let v = crate::morph::capture(&params.settings());
                        if let Ok(mut mm) = params.morph.write() {
                            mm.sanitize();
                            mm.states[c] = v;
                            mm.set[c] = true;
                        }
                    }
                    if lb.clicked() && m.set[c] {
                        morph_load(setter, params, &m.states[c]);
                    }
                    if xb.clicked() {
                        if let Ok(mut mm) = params.morph.write() {
                            mm.set[c] = false;
                        }
                    }
                }
                if sb.hovered() {
                    help = format!("store: the knobs as they are now become corner {}", ["A", "B", "C", "D"][c]);
                } else if lb.hovered() {
                    help = "load: put this state back on the knobs, to change it and store again".into();
                } else if xb.hovered() {
                    help = "clear: this corner follows the knobs again".into();
                }
            }
            px.t(sx, ey + 118, "morphs: all device values, mod depths,", F::Small, LBL, Al::L);
            px.t(sx, ey + 128, "mix, ERRORS and the carrier sliders.", F::Small, LBL, Al::L);
            px.t(sx, ey + 138, "device types and switches stay.", F::Small, LBL, Al::L);
            // loop
            let lx = sx + 206;
            px.t(lx, ey + 15, "LOOP", F::Small, LBL, Al::L);
            for (i, l) in MorphLoop::ALL.iter().enumerate() {
                let bx = lx + (i as i32 % 2) * 92;
                let by = ey + 28 + (i as i32 / 2) * 14;
                let b = button(&mut px, ui, ("mlp", i), bx, by, 88, lp_name(*l), *l == lp);
                if b.clicked() && !menu_open {
                    set_plain(setter, &params.morph_loop, *l);
                }
                if b.hovered() {
                    help = l.help().into();
                }
            }
            px.t(lx, ey + 74, "RATE", F::Small, LBL, Al::L);
            let rb = button(&mut px, ui, "mrate", lx + 40, ey + 73, 48, rate_label(params.morph_rate.value()), false);
            px.t(lx + 96, ey + 74, "SIZE", F::Small, LBL, Al::L);
            let size = params.morph_size.unmodulated_plain_value();
            bar_px(&mut px, lx + 124, ey + 75, 56, 6, size, None, Look::Dots);
            let zb = hit(ui, "msize", lx + 124, ey + 72, 56, 11, Sense::click_and_drag());
            if !menu_open {
                drive(ui, setter, &params.morph_rate, &rb, 60.0);
                drive(ui, setter, &params.morph_size, &zb, 112.0);
            }
            if rb.hovered() {
                help = "one loop takes this long (click / right click / wheel)".into();
            } else if zb.hovered() {
                help = "how far the loop swings out from the point (drag, double click = reset)".into();
            }
            px.t(lx, ey + 92, lp.help(), F::Small, INK, Al::L);
            let tip = if !on {
                "switched off: the knobs alone decide"
            } else if m.set.iter().all(|b| !*b) {
                "store a sound on a corner to start"
            } else {
                "red dot: where the sound is now"
            };
            px.t(lx, ey + 104, tip, F::Small, if on { ACC } else { LBL }, Al::L);
            if lp == MorphLoop::Path {
                let cl = button(&mut px, ui, "mpathclr", lx, ey + 120, 70, "CLEAR PATH", false);
                if cl.clicked() && !menu_open {
                    if let Ok(mut mm) = params.morph.write() {
                        mm.path.clear();
                    }
                }
            }
        }
        Sel::Lfo(li) => {
            let (rate, shape, src) = if li == 0 { (&params.l1_rate, &params.l1_shape, Src::Lfo1) } else { (&params.l2_rate, &params.l2_shape, Src::Lfo2) };
            let (free, hz) = if li == 0 { (&params.l1_free, &params.l1_hz) } else { (&params.l2_free, &params.l2_hz) };
            let look = looks.lfo[li];
            win(&mut px, ex, ey, ew, eh, &format!("LFO {}", li + 1), "", true);
            let is_free = free.value();
            // the shape, two turns, and where it is now
            let (gx, gy, gw, gh) = (ex + 10, ey + 18, 250, 110);
            px.fill(gx, gy, gw, gh, WHITE);
            px.rect(gx - 1, gy - 1, gw + 2, gh + 2, INK);
            px.hline(gx, gx + gw - 1, gy + gh / 2, LBL);
            let sh = shape.value();
            let mut prev: Option<i32> = None;
            for i in 0..gw {
                let pos = i as f64 / gw as f64 * 2.0;
                let v = crate::modsrc::lfo_at(sh, pos, 7 + li as u64);
                let yy = gy + gh / 2 - (v * (gh as f32 * 0.44)) as i32;
                let (a, b) = (yy.min(gy + gh / 2), yy.max(gy + gh / 2));
                px.tone(gx + i, a, 1, b - a + 1, 0.45, INK, look);
                if let Some(p) = prev {
                    px.vline(gx + i, p.min(yy), p.max(yy), INK);
                }
                prev = Some(yy);
            }
            px.vline(gx + gw / 2, gy, gy + gh - 1, MID);
            let cur = st.hist[src.index()][st.hist_w];
            let cy = gy + gh / 2 - (cur.clamp(-1.0, 1.0) * (gh as f32 * 0.44)) as i32;
            px.fill(gx + gw - 5, cy - 2, 5, 5, ACC);
            let pad = hit(ui, ("lbigpad", li), gx, gy, gw, gh, Sense::click_and_drag());
            if !menu_open {
                let d = pad.drag_delta();
                if is_free {
                    if pad.drag_started() {
                        setter.begin_set_parameter(hz);
                    }
                    if pad.dragged() && d.x != 0.0 {
                        setter.set_parameter_normalized(hz, (hz.unmodulated_normalized_value() + d.x / 300.0).clamp(0.0, 1.0));
                    }
                    if pad.drag_stopped() {
                        setter.end_set_parameter(hz);
                    }
                } else {
                    step_drag(ui, setter, rate, &pad, egui::Id::new(("lbpr", li)), d.x, 14.0);
                }
                step_drag(ui, setter, shape, &pad, egui::Id::new(("lbps", li)), -d.y, 14.0);
            }
            if pad.hovered() {
                help = "drag \u{2194} speed, \u{2195} shape".into();
            }
            px.t(gx, gy + gh + 6, targets_s(params, &active, src), F::Small, ACC, Al::L);
            // shapes
            let sx = gx + gw + 18;
            px.t(sx, ey + 15, "SHAPE", F::Small, LBL, Al::L);
            for i in 0..8 {
                let s_ = <crate::modsrc::Shape as Enum>::from_index(i);
                let bx = sx + (i as i32 % 4) * 40;
                let by = ey + 27 + (i as i32 / 4) * 14;
                let b = ibutton(&mut px, ui, ("lshape", li, i), bx, by, 36, Icon::Shape(s_), s_ == sh, Sense::click());
                if b.clicked() && !menu_open {
                    set_plain(setter, shape, s_);
                }
                if b.hovered() {
                    help = format!("shape: {}", shape_label(s_));
                }
            }
            px.t(sx, ey + 60, shape_label(sh), F::Small, INK, Al::L);
            // speed
            let rx = sx + 170;
            px.t(rx, ey + 15, "SPEED", F::Small, LBL, Al::L);
            let sb = button(&mut px, ui, ("lsync", li), rx + 40, ey + 14, 36, "SYNC", !is_free);
            let fb = button(&mut px, ui, ("lfree", li), rx + 80, ey + 14, 36, "FREE", is_free);
            if !menu_open {
                if sb.clicked() {
                    set_plain(setter, free, false);
                }
                if fb.clicked() {
                    set_plain(setter, free, true);
                }
            }
            if is_free {
                let hv = hz.value();
                px.t(rx, ey + 32, if hv < 10.0 { format!("{hv:.2} Hz") } else { format!("{hv:.0} Hz") }, F::Mono, INK, Al::L);
                bar_px(&mut px, rx, ey + 46, 150, 7, hz.unmodulated_normalized_value(), None, Look::Dots);
                let hb = hit(ui, ("lhzbar", li), rx, ey + 43, 150, 13, Sense::click_and_drag());
                if !menu_open {
                    drive(ui, setter, hz, &hb, 300.0);
                }
                if hb.hovered() {
                    help = "speed in Hz, not tied to the song (drag, shift = fine, double click = reset)".into();
                }
            } else {
                for i in 0..13 {
                    let r_ = <LfoRate as Enum>::from_index(i);
                    let bx = rx + (i as i32 % 4) * 40;
                    let by = ey + 32 + (i as i32 / 4) * 14;
                    let b = button(&mut px, ui, ("lrate", li, i), bx, by, 36, rate_label(r_), r_ == rate.value());
                    if b.clicked() && !menu_open {
                        set_plain(setter, rate, r_);
                    }
                    if b.hovered() {
                        help = "one turn of the LFO takes this long, locked to the song".into();
                    }
                }
            }
        }
        Sel::Carrier => {
            let look = looks.carrier;
            win(&mut px, ex, ey, ew, eh, "CARRIER", "", true);
            let lx = ex + 6;
            px.t(lx, ey + 15, "STYLES", F::Small, LBL, Al::L);
            for (i, s) in STYLES.iter().enumerate() {
                let my = ey + 26 + i as i32 * 23;
                let on = style_on(params, s);
                if on {
                    px.fill(lx, my, 96, 20, ACC);
                }
                px.t(lx + 4, my + 1, s.name, F::Label, if on { WHITE } else { INK }, Al::L);
                px.t(lx + 4, my + 10, format!("{} · {} bands", s.wave.label(), s.bands), F::Small, if on { WHITE } else { LBL }, Al::L);
                let r = hit(ui, ("style", i), lx, my, 96, 20, Sense::click());
                if r.clicked() && !menu_open {
                    apply_style(setter, params, s);
                }
            }
            // the voice coming in, as columns
            let (dx, dy, dwid, dh) = (ex + 112, ey + 16, 250, 132);
            let cw = dwid / VB as i32;
            let best = (0..VB).max_by(|a, b| st.in_s[*a].partial_cmp(&st.in_s[*b]).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(0);
            for k in 0..VB {
                let v = st.in_s[k];
                let hh = ((v * dh as f32) as i32).max(2);
                let red = k == best && v > 0.2;
                px.tone(dx + k as i32 * cw, dy + dh - hh, cw - 2, hh, 0.3 + 0.5 * v, if red { ACC } else { INK }, look);
            }
            px.hline(dx, dx + dwid - 1, dy + dh, INK);
            px.t(dx, dy + dh + 3, "VOICE IN  low \u{2192} high", F::Small, LBL, Al::L);
            // settings in two columns
            let (lo, hi) = voc_range(params.range.value());
            let rows: [(&str, String, f32); 14] = [
                ("SOURCE", params.carrier.value().label().to_string(), params.carrier.unmodulated_normalized_value()),
                ("TONE", params.wave.value().label().to_string(), params.wave.unmodulated_normalized_value()),
                ("OCTAVE", format!("{:+}", params.octave.value()), params.octave.unmodulated_normalized_value()),
                ("DETUNE", format!("{:.0}%", params.detune.unmodulated_plain_value() * 100.0), params.detune.unmodulated_normalized_value()),
                ("GLIDE", format!("{:.0} ms", params.glide.value()), params.glide.unmodulated_normalized_value()),
                ("SPIN-UP", format!("{:.0}%", params.spin.unmodulated_plain_value() * 100.0), params.spin.unmodulated_normalized_value()),
                ("KEY", KEYS[params.key.value().rem_euclid(12) as usize].to_string(), params.key.unmodulated_normalized_value()),
                ("SCALE", params.scale.normalized_value_to_string(params.scale.unmodulated_normalized_value(), false), params.scale.unmodulated_normalized_value()),
                ("BANDS", format!("{}", params.bands.value()), params.bands.unmodulated_normalized_value()),
                ("WIDTH", format!("x{:.1}", params.bw.value() / 5.0), params.bw.unmodulated_normalized_value()),
                ("ATTACK", format!("{:.1} ms", params.vatt.value()), params.vatt.unmodulated_normalized_value()),
                ("RELEASE", format!("{:.0} ms", params.vrel.value()), params.vrel.unmodulated_normalized_value()),
                ("RANGE", format!("{:.0}-{:.0}k", lo, hi / 1000.0), params.range.unmodulated_normalized_value()),
                ("RETRO", if params.retro.value() { "on".into() } else { "off".into() }, params.retro.unmodulated_normalized_value()),
            ];
            let colw = 118;
            let wpx = (colw * 2) as f32;
            let root = params.key.value().rem_euclid(12);
            let mask = params.scale.value().mask();
            for (i, (label, shown, norm)) in rows.iter().enumerate() {
                let c = i as i32 / 7;
                let rx = ex + 376 + c * (colw + 10);
                let ry = ey + 16 + (i as i32 % 7) * 21;
                px.t(rx, ry, *label, F::Label, INK, Al::L);
                px.t(rx + colw, ry, shown.clone(), F::Mono, INK, Al::R);
                let (cx, cy, cw_, ch) = (rx, ry + 9, colw, 11);
                // rows that are a choice: symbol buttons
                let choice: Option<usize> = match i {
                    0 => Some(4),
                    1 => Some(6),
                    2 => Some(5),
                    13 => Some(2),
                    _ => None,
                };
                if let Some(n) = choice {
                    let cur = (norm * (n - 1) as f32).round() as usize;
                    let bw = (cw_ - (n as i32 - 1) * 2) / n as i32;
                    for k in 0..n {
                        let bx = cx + k as i32 * (bw + 2);
                        let on = k == cur;
                        let col = if on { WHITE } else { INK };
                        px.fill(bx + 1, cy + 1, bw, ch, INK);
                        px.fill(bx, cy, bw, ch, if on { ACC } else { WIN });
                        px.rect(bx, cy, bw, ch, INK);
                        let (ix, iy, iw, ih) = (bx + 3, cy + 2, bw - 6, ch - 4);
                        match i {
                            0 => icons::draw(&mut px, Icon::Src(CarMode::from_index(k)), ix, iy, iw, ih, col),
                            1 => icons::draw(&mut px, Icon::Wave(Wave::from_index(k)), ix, iy, iw, ih, col),
                            2 => px.t(bx + bw / 2, cy + 1, format!("{:+}", k as i32 - 2), F::Small, col, Al::C),
                            _ => icons::draw(&mut px, Icon::Retro(k == 1), ix, iy, iw, ih, col),
                        }
                        let r = hit(ui, ("carb", i, k), bx, cy, bw, ch, Sense::click());
                        if r.hovered() {
                            help = match i {
                                0 => format!("source: {}  (what the voice plays)", CarMode::from_index(k).label()),
                                1 => format!("tone: {}", Wave::from_index(k).label()),
                                2 => format!("octave {:+}", k as i32 - 2),
                                _ => if k == 1 { "retro: stepped, aliasing cheap chip waves that drift".into() } else { "retro off: clean waves".into() },
                            };
                        }
                        if r.clicked() && !menu_open {
                            match i {
                                0 => set_norm(setter, &params.carrier, k as f32 / 3.0),
                                1 => set_norm(setter, &params.wave, k as f32 / 5.0),
                                2 => set_plain(setter, &params.octave, k as i32 - 2),
                                _ => set_plain(setter, &params.retro, k == 1),
                            }
                        }
                    }
                    continue;
                }
                // everything else: a little picture of what the value does
                px.fill(cx, cy, cw_, ch, WIN);
                px.rect(cx, cy, cw_, ch, INK);
                let (ix, iy, iw, ih) = (cx + 1, cy + 1, cw_ - 2, ch - 2);
                let bot = iy + ih - 1;
                // plot a 0..1 curve, filled below in the look
                let plot = |px: &mut Px, col: u8, fill: bool, f: &dyn Fn(f32) -> f32| {
                    let mut prev: Option<i32> = None;
                    for k in 0..iw {
                        let v = f(k as f32 / (iw - 1) as f32).clamp(0.0, 1.0);
                        let yy = bot - (v * (ih - 1) as f32).round() as i32;
                        if fill && yy < bot {
                            px.tone(ix + k, yy + 1, 1, bot - yy, 0.45, INK, look);
                        }
                        if let Some(p) = prev {
                            px.vline(ix + k, p.min(yy), p.max(yy), col);
                        }
                        px.set(ix + k, yy, col);
                        prev = Some(yy);
                    }
                };
                let pi = std::f32::consts::PI;
                match i {
                    3 => {
                        // two voices drifting apart
                        let d = params.detune.unmodulated_plain_value();
                        plot(&mut px, INK, false, &|f| 0.5 + 0.45 * (f * TAU * 5.0).sin());
                        plot(&mut px, ACC, false, &|f| 0.5 + 0.45 * (f * TAU * 5.0 * (1.0 + d * 0.3)).sin());
                    }
                    4 => {
                        // a jump between two notes, slow or snapped
                        let g = *norm;
                        let wdt = 0.02 + g * 0.6;
                        plot(&mut px, INK, true, &|f| {
                            let t = ((f - 0.25) / wdt).clamp(0.0, 1.0);
                            let up = 0.15 + 0.7 * (t * t * (3.0 - 2.0 * t));
                            let t2 = ((f - 0.68) / wdt).clamp(0.0, 1.0);
                            up - 0.45 * (t2 * t2 * (3.0 - 2.0 * t2))
                        });
                    }
                    5 => {
                        // the drive speeding up: a wave that starts slow
                        let s = *norm;
                        let len = s * 0.9 + 0.001;
                        let n = 200;
                        let pts: Vec<f32> = {
                            let mut ph = 0.0f32;
                            (0..n)
                                .map(|k| {
                                    let f = k as f32 / (n - 1) as f32;
                                    ph += (f / len).min(1.0) * 9.0 * TAU / n as f32;
                                    0.5 + 0.45 * ph.sin()
                                })
                                .collect()
                        };
                        plot(&mut px, INK, false, &|f| pts[((f * (n - 1) as f32) as usize).min(n - 1)]);
                        if s > 0.01 {
                            px.vline(ix + (len.min(1.0) * (iw - 1) as f32) as i32, iy, bot, ACC);
                        }
                    }
                    6 => {
                        // a keyboard: red = the key, dots = notes of the scale
                        let kw = iw as f32 / 12.0;
                        for n in 0..12 {
                            let k0 = ix + (n as f32 * kw) as i32;
                            let k1 = ix + ((n + 1) as f32 * kw) as i32 - 1;
                            let black = matches!(n, 1 | 3 | 6 | 8 | 10);
                            let isroot = n == root;
                            let ins = mask >> ((n - root).rem_euclid(12)) & 1 == 1;
                            if isroot {
                                px.fill(k0, iy, k1 - k0 + 1, ih, ACC);
                            } else if black {
                                px.fill(k0, iy, k1 - k0 + 1, ih, INK);
                            }
                            if n > 0 {
                                px.vline(k0 - 1, iy, bot, INK);
                            }
                            if ins && !isroot {
                                px.fill((k0 + k1) / 2 - 1, bot - 2, 2, 2, if black { WHITE } else { ACC });
                            }
                        }
                    }
                    7 => {
                        // the scale as stairs from the root
                        let cwid = iw / 12;
                        for n in 0..12i32 {
                            let x0 = ix + n * cwid + (iw - cwid * 12) / 2;
                            if mask >> n & 1 == 1 {
                                let hh = 2 + (n * (ih - 2)) / 11;
                                px.tone(x0, bot - hh + 1, cwid - 1, hh, 0.6, INK, look);
                                px.hline(x0, x0 + cwid - 2, bot - hh + 1, if n == 0 { ACC } else { INK });
                            } else {
                                px.set(x0 + cwid / 2, bot, MID);
                            }
                        }
                    }
                    8 => {
                        // one hill per band
                        let n = params.bands.value() as f32;
                        plot(&mut px, INK, true, &|f| (f * n * pi).sin().abs().powf(1.5));
                    }
                    9 => {
                        // how narrow each band is
                        let q = params.bw.value();
                        plot(&mut px, INK, true, &|f| (f * 4.0 * pi).sin().abs().powf(q * 0.5));
                    }
                    10 => {
                        let a = norm * 0.85 + 0.02;
                        plot(&mut px, INK, true, &|f| (f / a).min(1.0) * 0.9);
                    }
                    11 => {
                        let r = norm * 0.85 + 0.02;
                        plot(&mut px, INK, true, &|f| if f < 0.1 { 0.9 } else { 0.9 * (1.0 - (f - 0.1) / r).max(0.0) });
                    }
                    _ => {
                        // a log frequency line 50 Hz .. 20 kHz with the band range on it
                        let pos = |hz: f32| ix + ((hz / 50.0).ln() / (400.0f32).ln() * (iw - 1) as f32).round() as i32;
                        let (a, b) = (pos(lo), pos(hi));
                        px.tone(a, iy + 2, b - a + 1, ih - 4, 0.5, INK, look);
                        px.vline(a, iy, bot, ACC);
                        px.vline(b, iy, bot, ACC);
                        px.hline(a, a + 2, iy, ACC);
                        px.hline(a, a + 2, bot, ACC);
                        px.hline(b - 2, b, iy, ACC);
                        px.hline(b - 2, b, bot, ACC);
                        for hz in [100.0, 1000.0, 10000.0] {
                            px.vline(pos(hz), bot - 1, bot, INK);
                        }
                    }
                }
                let sense = if i == 6 { Sense::click() } else { Sense::click_and_drag() };
                let r = hit(ui, ("car", i), rx, ry, colw, 21, sense);
                if r.hovered() {
                    help = match i {
                        6 => "key: click a key to set the root  (dots = notes of the scale)".into(),
                        7 => "scale: click / right click / wheel to change".into(),
                        _ => format!("{}: {}  (drag, shift = fine, double click = reset)", label.to_lowercase(), shown),
                    };
                }
                if !menu_open {
                    match i {
                        3 => drive(ui, setter, &params.detune, &r, wpx),
                        4 => drive(ui, setter, &params.glide, &r, wpx),
                        5 => drive(ui, setter, &params.spin, &r, wpx),
                        6 => {
                            if r.clicked() {
                                if let Some(p) = r.interact_pointer_pos() {
                                    let k = (((p.x / 2.0) - ix as f32) / (iw as f32 / 12.0)).floor().clamp(0.0, 11.0) as i32;
                                    set_plain(setter, &params.key, k);
                                }
                            }
                        }
                        7 => drive(ui, setter, &params.scale, &r, wpx),
                        8 => drive(ui, setter, &params.bands, &r, wpx),
                        9 => drive(ui, setter, &params.bw, &r, wpx),
                        10 => drive(ui, setter, &params.vatt, &r, wpx),
                        11 => drive(ui, setter, &params.vrel, &r, wpx),
                        _ => drive(ui, setter, &params.range, &r, wpx),
                    }
                }
            }
        }
    }
    // ---------------- mod devices
    let my = 310;
    let mh = 92;
    let mw = (LW as i32 - 12 - 6 * 6) / 7;
    let targets = |s: Src| -> String {
        let mut n = 0;
        let mut first = String::new();
        for (j, &si) in active.iter().enumerate() {
            let sp = &params.slots[si];
            for k in 0..4 {
                if sp.src(k).value() == s {
                    if n == 0 {
                        first = format!("\u{2192} {} {}", j + 1, modules::names(sp.kind.value(), sp.mach.value() as u8)[k]);
                    }
                    n += 1;
                }
            }
        }
        if n > 1 {
            format!("{first} +{}", n - 1)
        } else if n == 0 {
            "not patched".into()
        } else {
            first
        }
    };
    #[allow(clippy::too_many_arguments)]
    fn hist_area(px: &mut Px, hist: &[f32], hw: usize, x: i32, y: i32, ww: i32, hh: i32, bipolar: bool, look: Look) {
        let base = if bipolar { y + hh / 2 } else { y + hh - 1 };
        let ypos = |v: f32| if bipolar { base - (v.clamp(-1.0, 1.0) * (hh as f32 * 0.48)) as i32 } else { base - (v.clamp(0.0, 1.0) * (hh - 2) as f32) as i32 };
        for i in 0..ww {
            let idx = (hw + 1 + (i as usize * HIST / ww as usize)) % HIST;
            let yy = ypos(hist[idx]);
            let (a, b) = (yy.min(base), yy.max(base));
            px.tone(x + i, a, 1, b - a + 1, 0.5, INK, look);
            px.set(x + i, yy, INK);
        }
        let yy = ypos(hist[hw]);
        px.vline(x + ww - 1, y, y + hh - 1, ACC);
        px.fill(x + ww - 4, yy - 1, 4, 3, ACC);
    }
    // LFO 1 / 2
    for li in 0..2 {
        let x = 6 + li as i32 * (mw + 6);
        let (rate, shape, s) = if li == 0 { (&params.l1_rate, &params.l1_shape, Src::Lfo1) } else { (&params.l2_rate, &params.l2_shape, Src::Lfo2) };
        let (free, hz) = if li == 0 { (&params.l1_free, &params.l1_hz) } else { (&params.l2_free, &params.l2_hz) };
        let lsel = st.sel == Sel::Lfo(li);
        win(&mut px, x, my, mw, mh, &format!("LFO {}", li + 1), "", lsel);
        hist_area(&mut px, &st.hist[s.index()], st.hist_w, x + 4, my + 15, mw - 8, 46, true, looks.lfo[li]);
        // the scope is a pad: drag sideways = speed, up/down = shape, click = big editor
        let pad = hit(ui, ("lpad", li), x + 4, my + 15, mw - 8, 46, Sense::click_and_drag());
        if !menu_open {
            let d = pad.drag_delta();
            if free.value() {
                if pad.drag_started() {
                    setter.begin_set_parameter(hz);
                }
                if pad.dragged() && d.x != 0.0 {
                    setter.set_parameter_normalized(hz, (hz.unmodulated_normalized_value() + d.x / 150.0).clamp(0.0, 1.0));
                }
                if pad.drag_stopped() {
                    setter.end_set_parameter(hz);
                }
            } else {
                // faster to the right: the rate list runs slow -> fast
                step_drag(ui, setter, rate, &pad, egui::Id::new(("lpr", li)), d.x, 10.0);
            }
            step_drag(ui, setter, shape, &pad, egui::Id::new(("lps", li)), -d.y, 10.0);
            if pad.clicked() {
                st.sel = Sel::Lfo(li);
            }
        }
        if pad.hovered() || pad.dragged() {
            px.rect(x + 3, my + 14, mw - 6, 48, ACC);
            help = format!("LFO {}: drag ↔ speed, ↕ shape ({}), click = big editor", li + 1, shape_label(shape.value()));
        }
        px.t(x + 4, my + 64, targets(s), F::Small, ACC, Al::L);
        let is_free = free.value();
        let fb = ibutton(&mut px, ui, ("lfb", li), x + 4, my + 78, 16, if is_free { Icon::Free } else { Icon::Sync }, is_free, Sense::click());
        let rw = mw - 8 - 16 - 2 - 22 - 2;
        let (rb, sb) = if is_free {
            let hzv = hz.value();
            let t = if hzv < 10.0 { format!("{hzv:.2} Hz") } else { format!("{hzv:.0} Hz") };
            let rb = hit(ui, ("lrhz", li), x + 22, my + 78, rw, 9, Sense::click_and_drag());
            px.fill(x + 23, my + 79, rw, 9, INK);
            px.fill(x + 22, my + 78, rw, 9, WIN);
            px.rect(x + 22, my + 78, rw, 9, INK);
            let fw = ((rw - 2) as f32 * hz.unmodulated_normalized_value()) as i32;
            px.hline(x + 23, x + 22 + fw, my + 85, ACC);
            px.t(x + 22 + rw / 2, my + 78, t, F::Small, INK, Al::C);
            (rb, ibutton(&mut px, ui, ("lsb", li), x + mw - 26, my + 78, 22, Icon::Shape(shape.value()), false, Sense::click_and_drag()))
        } else {
            (
                button(&mut px, ui, ("lrb", li), x + 22, my + 78, rw, rate_label(rate.value()), false),
                ibutton(&mut px, ui, ("lsb", li), x + mw - 26, my + 78, 22, Icon::Shape(shape.value()), false, Sense::click_and_drag()),
            )
        };
        if !menu_open {
            if fb.clicked() {
                set_plain(setter, free, !is_free);
            }
            if is_free {
                drive(ui, setter, hz, &rb, 150.0);
            } else {
                drive(ui, setter, rate, &rb, 60.0);
            }
            drive(ui, setter, shape, &sb, 60.0);
        }
        if fb.hovered() {
            help = if is_free { "free: runs in Hz, not tied to the song (click: back to sync)".into() } else { "sync: follows the song tempo (click: free in Hz)".into() };
        } else if rb.hovered() {
            help = if is_free { "speed in Hz  (drag, shift = fine, double click = reset)".into() } else { "speed in note lengths  (click / right click / wheel)".into() };
        } else if sb.hovered() {
            help = format!("shape: {}  (click / right click / wheel)", shape_label(shape.value()));
        }
    }
    // ENV
    {
        let x = 6 + 2 * (mw + 6);
        let look = looks.env;
        win(&mut px, x, my, mw, mh, "ENV", "", false);
        // the ADSR shape, widths follow the times
        let (gx, gy, gw, gh) = (x + 4, my + 15, mw - 8, 46);
        let ta = (params.atk.unmodulated_normalized_value() * 0.3 + 0.03) * gw as f32;
        let td = (params.dec.unmodulated_normalized_value() * 0.3 + 0.03) * gw as f32;
        let trel = (params.rel.unmodulated_normalized_value() * 0.3 + 0.03) * gw as f32;
        let s = params.sus.unmodulated_plain_value();
        let hold = gw as f32 - ta - td - trel;
        for i in 0..gw {
            let fx = i as f32;
            let v = if fx < ta {
                fx / ta
            } else if fx < ta + td {
                1.0 - (1.0 - s) * (fx - ta) / td
            } else if fx < ta + td + hold {
                s
            } else {
                s * (1.0 - (fx - ta - td - hold) / trel).max(0.0)
            };
            let yy = gy + gh - 1 - (v * (gh - 2) as f32) as i32;
            px.tone(gx + i, yy, 1, gy + gh - yy, 0.5, INK, look);
            px.set(gx + i, yy, INK);
        }
        let cur = st.hist[Src::Adsr.index()][st.hist_w];
        let ly = gy + gh - 1 - (cur.clamp(0.0, 1.0) * (gh - 2) as f32) as i32;
        px.hline(gx, gx + gw - 1, ly, ACC);
        px.t(x + 4, my + 64, targets(Src::Adsr), F::Small, ACC, Al::L);
        let qw = (mw - 8) / 5;
        let vals = [
            ("A", format!("{:.0}", params.atk.value())),
            ("D", format!("{:.0}", params.dec.value())),
            ("S", format!("{:.0}", params.sus.value() * 100.0)),
            ("R", format!("{:.0}", params.rel.value())),
        ];
        for (i, (l, shown)) in vals.into_iter().enumerate() {
            let bx = x + 4 + i as i32 * qw;
            px.t(bx + (qw - 2) / 2, my + 70, l, F::Small, LBL, Al::C);
            px.t(bx + (qw - 2) / 2, my + 78, shown, F::Small, INK, Al::C);
            px.hline(bx, bx + qw - 3, my + 88, MID);
            let r = hit(ui, ("adsr", i), bx, my + 70, qw - 2, 18, Sense::click_and_drag());
            if !menu_open {
                match i {
                    0 => drive(ui, setter, &params.atk, &r, 200.0),
                    1 => drive(ui, setter, &params.dec, &r, 200.0),
                    2 => drive(ui, setter, &params.sus, &r, 200.0),
                    _ => drive(ui, setter, &params.rel, &r, 200.0),
                }
            }
        }
        let tl = match params.trig.value() {
            Trig::Midi => "midi notes",
            Trig::Voice => "the voice getting loud",
            Trig::Step1 => "step sequencer S1",
        };
        let tb = ibutton(&mut px, ui, "trigb", x + 4 + 4 * qw, my + 74, mw - 8 - 4 * qw, Icon::Trig(params.trig.value()), false, Sense::click());
        if tb.hovered() {
            help = format!("ENV starts on: {tl}  (click / right click / wheel)");
        }
        if !menu_open {
            drive(ui, setter, &params.trig, &tb, 60.0);
        }
    }
    // STEPS
    {
        let x = 6 + 3 * (mw + 6);
        let look = looks.steps;
        win(&mut px, x, my, mw, mh, "STEPS", "", false);
        {
            // one button flips between the two step rows
            let b = button(&mut px, ui, "srow", x + 38, my + 1, 16, if st.step_row == 0 { "S1" } else { "S2" }, true);
            if b.clicked() && !menu_open {
                st.step_row = 1 - st.step_row;
            }
            if b.hovered() {
                help = "two step rows, S1 and S2: click to switch which one you draw".into();
            }
        }
        let mut steps: Steps = params.steps.read().map(|m| m.clone()).unwrap_or_default();
        steps.sanitize();
        let mut dirty = false;
        let r = st.step_row;
        let row = &mut steps.rows[r];
        let play = vis.steps[r].load(Ordering::Relaxed) as usize;
        let (gx, gy, gw, gh) = (x + 4, my + 15, mw - 8, 48);
        let sw = gw / MAX_STEPS as i32;
        let mid = gy + gh / 2;
        let resp = hit(ui, ("strip", r), gx, gy, gw, gh, Sense::click_and_drag());
        if !menu_open && (resp.is_pointer_button_down_on() || resp.dragged() || resp.clicked() || resp.secondary_clicked()) {
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                let (lx, ly) = (p.x / 2.0, p.y / 2.0);
                let si = ((lx - gx as f32) / sw as f32).floor() as i32;
                if (0..MAX_STEPS as i32).contains(&si) {
                    let secondary = ui.input(|i| i.pointer.secondary_down()) || resp.secondary_clicked();
                    let mut v = ((mid as f32 - ly) / (gh as f32 * 0.5 - 1.0)).clamp(-1.0, 1.0);
                    if v.abs() < 0.08 || secondary {
                        v = 0.0;
                    }
                    let v = (v * 20.0).round() / 20.0;
                    if row.steps[si as usize] != v {
                        row.steps[si as usize] = v;
                        dirty = true;
                    }
                }
            }
        }
        px.hline(gx, gx + gw - 1, mid, MID);
        for i in 0..MAX_STEPS {
            let sx = gx + i as i32 * sw;
            let on = i < row.len;
            let a = row.steps[i];
            let hh = ((a.abs() * (gh as f32 * 0.5 - 1.0)) as i32).max(if a != 0.0 { 2 } else { 0 });
            let red = on && play == i;
            if hh > 0 {
                let yy = if a > 0.0 { mid - hh } else { mid + 1 };
                px.tone(sx + 1, yy, sw - 2, hh, if on { 0.6 } else { 0.2 }, if red { ACC } else if on { INK } else { MID }, look);
            }
            if red {
                px.hline(sx + 1, sx + sw - 2, gy + gh + 1, ACC);
            }
        }
        px.t(x + 4, my + 65, targets(if r == 0 { Src::Step1 } else { Src::Step2 }), F::Small, ACC, Al::L);
        let lb = button(&mut px, ui, "slen", x + 4, my + 78, mw / 2 - 6, &format!("{} steps", row.len), false);
        let rb = button(&mut px, ui, "srate", x + mw / 2, my + 78, mw / 2 - 4, row.rate.label(), false);
        if !menu_open {
            if lb.clicked() && row.len < MAX_STEPS {
                row.len += 1;
                dirty = true;
            }
            if lb.secondary_clicked() && row.len > 1 {
                row.len -= 1;
                dirty = true;
            }
            if rb.clicked() {
                row.rate = row.rate.step(1);
                dirty = true;
            }
            if rb.secondary_clicked() {
                row.rate = row.rate.step(-1);
                dirty = true;
            }
        }
        if dirty {
            if let Ok(mut wr) = params.steps.write() {
                *wr = steps;
            }
        }
    }
    // FOLLOW
    {
        let x = 6 + 4 * (mw + 6);
        let look = looks.follow;
        win(&mut px, x, my, mw, mh, "FOLLOW", "", false);
        hist_area(&mut px, &st.hist[Src::Follow.index()], st.hist_w, x + 4, my + 15, mw - 8, 48, false, look);
        px.t(x + 4, my + 66, targets(Src::Follow), F::Small, ACC, Al::L);
        px.t(x + 4, my + 78, "how loud you are", F::Small, LBL, Al::L);
    }
    // GLITCH: a picture breaking apart, a read line turns it into modulation
    {
        let x = 6 + 5 * (mw + 6);
        let look = looks.glitch;
        win(&mut px, x, my, mw, mh, "GLITCH", "", false);
        let (gx, gy, gw, gh) = (x + 4, my + 15, mw - 8, 46);
        let mut img = [0u8; crate::glitch::GW * crate::glitch::GH];
        for (i, a) in vis.gl_img.iter().enumerate() {
            let b = a.load(Ordering::Relaxed).to_le_bytes();
            img[i * 4..i * 4 + 4].copy_from_slice(&b);
        }
        let (iw, ih) = (crate::glitch::GW, crate::glitch::GH);
        for j in 0..gh {
            let sy = (j as usize * ih / gh as usize).min(ih - 1);
            for i in 0..gw {
                let sx = (i as usize * iw / gw as usize).min(iw - 1);
                let v = img[sy * iw + sx] as f32 / 255.0;
                px.tone(gx + i, gy + j, 1, 1, 1.0 - v, INK, look);
            }
        }
        px.rect(gx - 1, gy - 1, gw + 2, gh + 2, INK);
        let scan = vis.gl_scan.load(Ordering::Relaxed);
        let lx = gx + (scan * gw as f32) as i32;
        px.vline(lx, gy - 1, gy + gh, ACC);
        // what the line reads: brightness as a mark on the right edge
        let gv = st.hist[Src::Glitch.index()][st.hist_w];
        let my2 = gy + gh / 2 - (gv * (gh as f32 * 0.48)) as i32;
        px.fill(gx + gw - 3, my2 - 1, 4, 3, ACC);
        let tg = targets(Src::Glitch);
        let tj = targets(Src::Jumps);
        let tt = if tg == "not patched" { tj } else { tg };
        px.t(x + 4, my + 64, tt, F::Small, ACC, Al::L);
        let bw3 = (mw - 8) / 3;
        let rb = button(&mut px, ui, "glrate", x + 4, my + 78, bw3 - 2, rate_label(params.gl_rate.value()), false);
        let ib = ibutton(&mut px, ui, "glimg", x + 4 + bw3, my + 78, bw3 - 2, Icon::Pic(params.gl_img.value()), false, Sense::click());
        let ab = button(&mut px, ui, "glamt", x + 4 + 2 * bw3, my + 78, bw3 - 2, &format!("{:.0}%", params.gl_amt.value() * 100.0), false);
        if !menu_open {
            drive(ui, setter, &params.gl_rate, &rb, 60.0);
            drive(ui, setter, &params.gl_img, &ib, 60.0);
            drive(ui, setter, &params.gl_amt, &ab, 200.0);
        }
        if rb.hovered() {
            help = "how long the read line takes to cross the picture".into();
        } else if ib.hovered() {
            help = "the picture that breaks: disc, test bars, grid or clouds".into();
        } else if ab.hovered() {
            help = "damage per 1/16: low = it mostly heals, high = it falls apart (drag)".into();
        } else if hit(ui, "glpic", gx, gy, gw, gh, Sense::hover()).hovered() {
            help = "GLITCH: the picture breaks on every 1/16. GL = brightness under the red line, GJ = how much it jumps there".into();
        }
    }

    // MORPH: four snapshots on the corners of a pad
    {
        let x = 6 + 6 * (mw + 6);
        let sel = st.sel == Sel::Morph;
        win(&mut px, x, my, mw, mh, "MORPH", "", sel);
        let on = params.morph_on.value();
        let (pc, ph) = power(&mut px, ui, "mpow", x, my, on, sel);
        if pc && !menu_open {
            set_plain(setter, &params.morph_on, !on);
        }
        let (gx, gy, gw, gh) = (x + 4, my + 15, mw - 8, 46);
        morph_pad(&mut px, gx, gy, gw, gh, params, vis, &[], false);
        let n = params.morph.read().map(|m| m.set.iter().filter(|b| **b).count()).unwrap_or(0);
        let lp = params.morph_loop.value();
        let line = if n == 0 { "no states yet".to_string() } else if on { format!("{n} states, {}", lp_name(lp)) } else { format!("{n} states, off") };
        px.t(x + 4, my + 64, line, F::Small, if on { ACC } else { LBL }, Al::L);
        let bw2 = (mw - 8) / 2;
        let lb = button(&mut px, ui, "mloopb", x + 4, my + 78, bw2 - 2, lp_name(lp), false);
        let rb = button(&mut px, ui, "mrateb", x + 4 + bw2, my + 78, bw2 - 2, rate_label(params.morph_rate.value()), false);
        let pr = hit(ui, "mpad_s", gx, gy, gw, gh, Sense::click());
        if !menu_open {
            drive(ui, setter, &params.morph_loop, &lb, 60.0);
            drive(ui, setter, &params.morph_rate, &rb, 60.0);
            if pr.clicked() {
                st.sel = Sel::Morph;
            }
        }
        if ph {
            help = if on { "morph off: the knobs alone decide".into() } else { "morph on: the pad mixes the four stored states".into() };
        } else if pr.hovered() {
            help = "MORPH: four sound states on the corners, the point mixes them (click: open below)".into();
        } else if lb.hovered() {
            help = format!("loop: {}  (click / right click)", lp.help());
        } else if rb.hovered() {
            help = "how long one loop takes, in note lengths".into();
        }
    }

    // ---------------- device menu (on top)
    if st.pmenu {
        let cur_name = params.preset.read().map(|s| s.clone()).unwrap_or_default();
        let (iw, ih) = (150, 12);
        let n = st.presets.len() as i32;
        let per = 30;
        let cols = ((n + per - 1) / per).max(1);
        let rows = n.min(per);
        let (mx, my0) = (95, 13);
        let mw = iw * cols;
        let mh = ih * rows + 4;
        px.cover(mx - 8, my0, mw + 11, mh + 3);
        px.fill(mx + 3, my0 + 3, mw, mh, INK);
        px.fill(mx, my0, mw, mh, WIN);
        px.rect(mx, my0, mw, mh, INK);
        let mut close = false;
        let mut pick = None;
        for (i, pr) in st.presets.iter().enumerate() {
            let (c, r) = (i as i32 / per, i as i32 % per);
            let (ix_, iy) = (mx + c * iw + 2, my0 + 2 + r * ih);
            let h = ui.interact(lr(ix_, iy, iw - 4, ih), egui::Id::new(("preset_item", i)), Sense::click());
            let on = pr.name == cur_name;
            if on || h.hovered() {
                px.fill(ix_, iy, iw - 4, ih, if on { ACC } else { MID });
            }
            px.t(ix_ + 4, iy, pr.name.clone(), F::Small, if on { WHITE } else { INK }, Al::L);
            px.t(ix_ + iw - 8, iy, if pr.user { "yours" } else { "" }, F::Small, if on { WHITE } else { LBL }, Al::R);
            if h.clicked() {
                pick = Some(i);
                close = true;
            }
        }
        if let Some(i) = pick {
            let pr = st.presets[i].clone();
            load_preset(setter, params, &pr);
        }
        let outside = ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().map(|p| !lr(mx, my0, mw, mh).contains(p)).unwrap_or(false));
        if close || outside {
            st.pmenu = false;
        }
    }
    if let Some(Menu(si, mx, my0)) = st.menu {
        let items: Vec<Kind> = Kind::ALL.iter().copied().filter(|k| *k != Kind::Off).collect();
        let (iw, ih) = (150, 13);
        let mh = ih * items.len() as i32 + 4;
        let mx = mx.clamp(6, LW as i32 - iw - 6);
        px.cover(mx - 8, my0, iw + 11, mh + 3);
        px.fill(mx + 3, my0 + 3, iw, mh, INK);
        px.fill(mx, my0, iw, mh, WIN);
        px.rect(mx, my0, iw, mh, INK);
        let cur = params.slots[si].kind.value();
        let mut close = false;
        for (i, k) in items.iter().enumerate() {
            let iy = my0 + 2 + i as i32 * ih;
            let r = ui.interact(lr(mx + 2, iy, iw - 4, ih), egui::Id::new(("kind_item", i)), Sense::click());
            let on = *k == cur;
            if on || r.hovered() {
                px.fill(mx + 2, iy, iw - 4, ih, if on { ACC } else { MID });
            }
            px.t(mx + 6, iy + 1, k.label(), F::Label, if on { WHITE } else { INK }, Al::L);
            px.t(mx + iw - 6, iy + 2, k.params()[0].to_lowercase(), F::Small, if on { WHITE } else { LBL }, Al::R);
            if r.clicked() {
                if *k != cur {
                    set_plain(setter, &params.slots[si].kind, *k);
                    if let Some(list) = machine_list(*k) {
                        // machine devices start on their first machine
                        let m = &list[0];
                        set_plain(setter, &params.slots[si].mach, m.idx as i32);
                        for kk in 0..4 {
                            set_plain(setter, params.slots[si].val(kk), m.defaults[kk]);
                        }
                    } else if let Some((_, v)) = models(*k).first() {
                        for kk in 0..4 {
                            set_plain(setter, params.slots[si].val(kk), v[kk]);
                        }
                    }
                }
                close = true;
            }
        }
        let outside = ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().map(|p| !lr(mx, my0, iw, mh).contains(p)).unwrap_or(false));
        if close || (outside && menu_open) {
            st.menu = None;
        }
    }

    // status line: one plain sentence about what is under the mouse
    px.hline(0, LW as i32 - 1, 409, DLBL);
    let flags: Vec<String> = (0..SLOTS).filter(|i| misread & (1 << i) != 0).filter_map(|i| active.iter().position(|&a| a == i)).map(|j| format!("{}", j + 1)).collect();
    if let Some((_, at)) = &st.note {
        if (t as f64) - *at > 6.0 {
            st.note = None;
        }
    }
    let status = if !help.is_empty() {
        format!("> {help}")
    } else if let Some((n, _)) = &st.note {
        format!("> {n}")
    } else if vis.cerr.load(Ordering::Relaxed) & 0xFF != 0 {
        let cerr = vis.cerr.load(Ordering::Relaxed);
        let g = crate::chainerr::Gesture::ALL[((cerr & 0xFF) as usize - 1).min(8)];
        let n = (cerr >> 8) & 0xFF;
        if flags.is_empty() {
            format!("> READ misreads: {} ({} pieces)", g.label(), n)
        } else {
            format!("> misread: {} ({} pieces), skipping device {}", g.label(), n, flags.join(" "))
        }
    } else if !flags.is_empty() {
        format!("> misread: device {}", flags.join(" "))
    } else {
        "> ready".to_string()
    };
    px.t(6, 412, status, F::Small, WHITE, Al::L);

    if let Some((a, b)) = swap {
        swap_slots(setter, &params.slots[a], &params.slots[b]);
        st.sel = Sel::Slot(b);
    }

    // ---------------- to the screen
    for (d, s) in st.img.pixels.iter_mut().zip(px.b.iter()) {
        *d = col(*s);
    }
    let tex = st.tex.get_or_insert_with(|| ui.ctx().load_texture("px", st.img.clone(), TextureOptions::NEAREST));
    tex.set(st.img.clone(), TextureOptions::NEAREST);
    let painter = ui.painter();
    painter.image(tex.id(), Rect::from_min_size(Pos2::ZERO, Vec2::new(WIDTH as f32, HEIGHT as f32)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    for tx in px.texts.iter() {
        let al = match tx.al {
            Al::L => Align2::LEFT_TOP,
            Al::R => Align2::RIGHT_TOP,
            Al::C => Align2::CENTER_TOP,
        };
        painter.text(Pos2::new(tx.x * 2.0, tx.y * 2.0), al, &tx.s, font(tx.f), col(tx.c));
    }
    st.px = px;
}
