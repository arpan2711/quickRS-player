//! How a pedalboard block looks (PLAN.md P14.3-P14.4): a stompbox in its enclosure colour (powder coat, a bevel,
//! screws, a chrome footswitch), an amp's control panel on tolex (Fender blackface, Marshall gold, tweed, Vox red,
//! Mesa diamond plate, Ampeg silver), a cab's grille with the mic in front of a speaker, a rack unit in brushed
//! aluminium with a readout, a graphic EQ's sliders. The bodies are drawn with tiny-skia once per size and cached
//! (`paint::Store::Face`); knobs, faders, switches, the LED and the print are drawn live on top, so turning a knob
//! costs nothing. `layout` says where each control is, for drawing and for the mouse.

use std::hash::{Hash, Hasher};

use eframe::egui;
use egui::epaint::Shadow;
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};
use qrs_audio::board::{Block, Face, Kind, KnobDef, Unit, catalog};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use tiny_skia::{
    Color, GradientStop, LinearGradient, Paint, PathBuilder, Point, RadialGradient, SpreadMode, Transform,
};

// -- colours --------------------------------------------------------------------------------------------------------

pub use crate::ampbutton::rgb;

fn luminance(c: [u8; 3]) -> f32 {
    (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0
}

/// The print on an enclosure: dark on light colours, light on dark ones.
pub fn ink(c: [u8; 3]) -> Color32 {
    if luminance(c) > 0.55 {
        Color32::from_rgb(27, 28, 31)
    } else {
        Color32::from_rgb(244, 244, 241)
    }
}

pub(crate) fn shade(c: [u8; 3], k: f32) -> [u8; 3] {
    let f = |v: u8| -> u8 {
        if k >= 0.0 {
            (v as f32 + (255.0 - v as f32) * k).round().clamp(0.0, 255.0) as u8
        } else {
            (v as f32 * (1.0 + k)).round().clamp(0.0, 255.0) as u8
        }
    };
    [f(c[0]), f(c[1]), f(c[2])]
}

pub(crate) fn sk(c: [u8; 3], a: f32) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8)
}

pub(crate) fn solid(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c);
    p.anti_alias = true;
    p
}

pub(crate) fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.quad_to(x + w, y, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.quad_to(x + w, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.quad_to(x, y + h, x, y + h - r);
    b.line_to(x, y + r);
    b.quad_to(x, y, x + r, y);
    b.close();
    b.finish()
}

pub(crate) fn linear(p0: (f32, f32), p1: (f32, f32), stops: Vec<(f32, Color)>) -> Option<Paint<'static>> {
    let stops = stops.into_iter().map(|(o, c)| GradientStop::new(o, c)).collect();
    let shader = LinearGradient::new(
        Point::from_xy(p0.0, p0.1),
        Point::from_xy(p1.0, p1.1),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )?;
    Some(Paint {
        shader,
        anti_alias: true,
        ..Default::default()
    })
}

pub(crate) fn radial(c: (f32, f32), r: f32, stops: Vec<(f32, Color)>) -> Option<Paint<'static>> {
    let stops: Vec<GradientStop> = stops.into_iter().map(|(o, c)| GradientStop::new(o, c)).collect();
    let shader = RadialGradient::new(
        Point::from_xy(c.0, c.1),
        0.0,
        Point::from_xy(c.0, c.1),
        r,
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )?;
    Some(Paint {
        shader,
        anti_alias: true,
        ..Default::default()
    })
}

/// A tiny repeatable random number (powder coat, tolex grain).
pub(crate) fn hash01(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

// -- the print font ---------------------------------------------------------------------------------------------------

/// Bahnschrift (Windows' DIN-like face), the pedal print; Manrope's heaviest where there's no such font.
fn print_family(ctx: &egui::Context) -> Option<FontFamily> {
    use egui::FontData;
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering};
    const NAME: &str = "pedal-print";
    static BYTES: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static ASKED: AtomicU64 = AtomicU64::new(u64::MAX);
    let bytes = BYTES.get_or_init(|| {
        let dir = std::env::var_os("WINDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| "C:\\Windows".into());
        std::fs::read(dir.join("Fonts").join("bahnschrift.ttf")).ok()
    });
    let bytes = bytes.as_ref()?;
    let family = FontFamily::Name(NAME.into());
    if ctx.fonts(|f| f.families().contains(&family)) {
        return Some(family);
    }
    let pass = ctx.cumulative_pass_nr();
    if ASKED.swap(pass, Ordering::Relaxed) != pass {
        qrs_ui::text::add_font(
            ctx,
            FontInsert::new(
                NAME,
                FontData::from_owned(bytes.clone()),
                vec![InsertFontFamily {
                    family,
                    priority: FontPriority::Highest,
                }],
            ),
        );
    }
    None
}

/// A pedal's name in its print, fitted into `max_w`.
pub fn print(p: &Painter, s: &str, pos: Pos2, anchor: Align2, size: f32, color: Color32, max_w: f32) -> Rect {
    let ctx = p.ctx();
    match print_family(ctx) {
        Some(family) => {
            let mut sz = size;
            let up = s.to_uppercase();
            let mut g =
                ctx.fonts_mut(|f| f.layout_no_wrap(up.clone(), FontId::new(sz, family.clone()), color));
            // (down to whatever fits, as `lettering`: P54.15)
            while g.size().x > max_w && sz > 2.5 {
                sz -= if sz > 7.0 { 0.5 } else { 0.25 };
                g = ctx.fonts_mut(|f| f.layout_no_wrap(up.clone(), FontId::new(sz, family.clone()), color));
            }
            let r = anchor.anchor_size(pos, g.size());
            // a faux bold, as the print is heavy
            p.galley(r.min, g.clone(), color);
            p.galley(r.min + vec2(0.45, 0.0), g, color);
            r
        }
        None => text::draw(
            p,
            &s.to_uppercase(),
            pos,
            anchor,
            Style::new(size * 0.85, 800, color),
            Some(max_w),
        ),
    }
}

// -- logo lettering (P21) -----------------------------------------------------------------------------------------------

/// A logo's style of letters, in the spirit of an era (never a real maker's mark). All OFL fonts in assets/fonts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Lettering {
    /// A flowing 50s/60s script (Damion).
    Script,
    /// A brushed, slanted script (Kaushan Script).
    Brush,
    /// A heavy grotesque, 70s pedal print (Archivo Black).
    Heavy,
    /// Tall condensed capitals (Bebas Neue).
    Condensed,
    /// Engraved roman capitals, a brass plate (Cinzel).
    Engraved,
    /// Wide techno capitals, 80s and rack gear (Michroma).
    Wide,
    /// A rounded 70s display face (Righteous).
    Rounded,
    /// The pedal print as today (Bahnschrift, else Manrope).
    Print,
}

impl Lettering {
    fn font(self) -> Option<(&'static str, &'static [u8])> {
        Some(match self {
            Lettering::Script => (
                "logo-script",
                include_bytes!("../../../../assets/fonts/Damion-Regular.ttf"),
            ),
            Lettering::Brush => (
                "logo-brush",
                include_bytes!("../../../../assets/fonts/KaushanScript-Regular.ttf"),
            ),
            Lettering::Heavy => (
                "logo-heavy",
                include_bytes!("../../../../assets/fonts/ArchivoBlack-Regular.ttf"),
            ),
            Lettering::Condensed => (
                "logo-condensed",
                include_bytes!("../../../../assets/fonts/BebasNeue-Regular.ttf"),
            ),
            Lettering::Engraved => (
                "logo-engraved",
                include_bytes!("../../../../assets/fonts/Cinzel-Variable.ttf"),
            ),
            Lettering::Wide => (
                "logo-wide",
                include_bytes!("../../../../assets/fonts/Michroma-Regular.ttf"),
            ),
            Lettering::Rounded => (
                "logo-rounded",
                include_bytes!("../../../../assets/fonts/Righteous-Regular.ttf"),
            ),
            Lettering::Print => return None,
        })
    }
}

/// The font family for a lettering, once it's loaded (it's added to the context on first use and ready a frame
/// later; until then None).
fn lettering_family(ctx: &egui::Context, l: Lettering) -> Option<FontFamily> {
    use egui::FontData;
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    let (name, bytes) = l.font()?;
    let family = FontFamily::Name(name.into());
    if ctx.fonts(|f| f.families().contains(&family)) {
        return Some(family);
    }
    qrs_ui::text::add_font(
        ctx,
        FontInsert::new(
            name,
            FontData::from_static(bytes),
            vec![InsertFontFamily {
                family,
                priority: FontPriority::Highest,
            }],
        ),
    );
    None
}

/// Print smaller than this (its font's size in the window's pixels) is left out: on a small picture it came
/// out as a row of smudges (P61 R3, D1083).
const SMUDGE_PX: f32 = 5.0;

/// A logo or name in a lettering, shrunk to fit `max_w`. `caps` upper-cases it (the script styles read best as
/// written). Falls back to the pedal print while the font loads.
#[allow(clippy::too_many_arguments)]
pub(crate) fn lettering(
    p: &Painter,
    s: &str,
    pos: Pos2,
    anchor: Align2,
    size: f32,
    color: Color32,
    max_w: f32,
    style: Lettering,
    caps: bool,
) -> Rect {
    let ctx = p.ctx();
    let s = if caps { s.to_uppercase() } else { s.to_string() };
    match lettering_family(ctx, style) {
        Some(family) => {
            let mut sz = size;
            let lay = |sz: f32| {
                ctx.fonts_mut(|f| f.layout_no_wrap(s.clone(), FontId::new(sz, family.clone()), color))
            };
            let mut g = lay(sz);
            // (smaller until it fits its room: on a face drawn small a floor of 6 ran each label into the next,
            // "MASTERPRESENCE", P54.15; the print scales with the picture, D281)
            while g.size().x > max_w && sz > 2.5 {
                sz -= if sz > 6.0 { 0.5 } else { 0.25 };
                g = lay(sz);
            }
            if sz * ctx.pixels_per_point() < SMUDGE_PX {
                return Rect::NOTHING;
            }
            let r = anchor.anchor_size(pos, g.size());
            p.galley(r.min, g, color);
            r
        }
        None => print(p, &s, pos, anchor, size, color, max_w),
    }
}

pub mod ahead;
mod amps;
mod bracket;
mod cabs;
pub use cabs::mic_kind;
pub use silver::knob_text;
pub(crate) mod light;
mod matrix;
mod mic;
mod names;
mod pedals;
/// The drawing kit, for other realistic faces (the tuner's, P48.3).
pub(crate) use pedals::kit;
mod racks;
pub mod silver;

// -- families -------------------------------------------------------------------------------------------------------

/// Which painter draws a model: each family has its own file (layout, body, controls, board size), so they can be
/// redrawn apart (PLAN.md P21).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Family {
    Amp,
    Cab,
    /// Stompboxes, consoles (tape echo, vibe), the rotary cabinet.
    Pedal,
    /// Rack units and graphic EQs.
    Rack,
    /// The generic brushed-silver unit (`silver`): file blocks whose skin doesn't map every control (D101).
    Silver,
}

pub(crate) fn family(def: &qrs_audio::board::ModelDef) -> Family {
    if def.file {
        return Family::Silver;
    }
    match def.face {
        Face::Amp => Family::Amp,
        Face::Cab => Family::Cab,
        // (a model with no drawn face of its own is the silver unit: P37.13 for one with switches, P62.12 for all. Every
        // model of ours has one, `every_model_has_its_own_face`)
        Face::Pedal if pedals::has_spec(def.id) => Family::Pedal,
        Face::Rack | Face::Graphic if racks::has_spec(def.id) => Family::Rack,
        Face::Pedal | Face::Rack | Face::Graphic => Family::Silver,
    }
}

/// How a skin's front controls map onto a file block's real ones (D101): skin Gain (drive, distortion...) is the
/// capture's Input, Master / Volume / Level its Output, a tone knob the block's knob of that name (a post-capture
/// EQ, when it has one). For each skin front control, the file block's knob it turns. None unless every skin control
/// maps AND every front knob of the file block is reached: a face shows only controls that turn something, and
/// every real control is on it.
pub fn skin_map(skin: &qrs_audio::board::ModelDef, own: &qrs_audio::board::ModelDef) -> Option<Vec<usize>> {
    let find = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| own.front_knobs().iter().position(|x| x.key == *k))
    };
    let mut out: Vec<usize> = Vec::new();
    for kd in skin.front_knobs() {
        let j = match kd.key {
            "gain" | "drive" | "dist" | "fuzz" | "sustain" => find(&["input"]),
            "master" | "volume" | "level" | "output" => find(&["output", "level"]),
            "middle" => find(&["mid"]),
            k => find(&[k]),
        }?;
        if out.contains(&j) {
            return None;
        }
        out.push(j);
    }
    (out.len() == own.front_len()).then_some(out)
}

/// A NAM capture or IR drawn as the model of ours it stands in for (P33.3, its library item's `skin`), only where
/// every control of the skin maps to a real one (`skin_map`), its knobs at the block's values; None for the rest
/// (drawn as the brushed-silver unit, D101).
pub fn skinned(b: &Block) -> Option<Block> {
    if !b.def().file {
        return None;
    }
    let skin = crate::captures::with(|l| l.get(b.asset).map(|i| i.skin.clone()))?;
    let mut s = Block::of(skin.as_deref()?)?;
    if s.def().file {
        return None;
    }
    let map = skin_map(s.def(), b.def())?;
    s.on = b.on;
    s.uid = b.uid;
    let (sd, od) = (s.def(), b.def());
    for (i, &j) in map.iter().enumerate() {
        s.v[i] = sd.knobs[i].from_u(od.knobs[j].to_u(b.v[j]));
    }
    Some(s)
}

/// The face a block is drawn with (a skinned capture's: its skin's).
pub fn face_of(b: &Block) -> Face {
    skinned(b).map_or(b.def().face, |s| s.def().face)
}

/// Whether a block is drawn as another (its skin's controls stand for its own; `layout` gives its own indices).
#[cfg(test)]
pub fn is_skinned(b: &Block) -> bool {
    skinned(b).is_some()
}

/// Where everything on a block's face goes, in `r`. A skinned block's indices are its own (the skin's mapped through
/// `skin_map`), so every caller turns real knobs.
pub fn layout(b: &Block, r: Rect, detail: Detail) -> Layout {
    let s = skinned(b);
    let Some(sk) = s.as_ref() else {
        let l = family_layout(b, r, detail);
        let missing = unplaced(b, &l);
        if missing.is_empty() || detail != Detail::Full {
            return l;
        }
        // (its other real knobs on a bracket beside the face when the rect has the width, else under it: P37.13)
        let br = bracket::place(board_size(b), r, missing.len());
        let mut l = family_layout(b, br.face, detail);
        for (&k, (c, d)) in missing.iter().zip(br.cells(missing.len())) {
            // (never larger than the unit's own)
            let own = l.knobs.iter().map(|q| q.2).fold(0.0, f32::max);
            l.extra.push((k, c, if own > 0.0 { d.min(own) } else { d }));
        }
        return l;
    };
    let mut l = family_layout(sk, r, detail);
    if let Some(map) = skin_map(sk.def(), b.def()) {
        let to = |i: usize| map.get(i).copied().unwrap_or(i);
        for k in &mut l.knobs {
            k.0 = to(k.0);
        }
        for k in &mut l.faders {
            k.0 = to(k.0);
        }
        for k in &mut l.choices {
            k.0 = to(k.0);
        }
    }
    l
}

/// Front knobs a layout doesn't place.
fn unplaced(b: &Block, l: &Layout) -> Vec<usize> {
    (0..b.def().front_len())
        .filter(|i| {
            !l.knobs.iter().any(|k| k.0 == *i)
                && !l.faders.iter().any(|k| k.0 == *i)
                && !l.choices.iter().any(|k| k.0 == *i)
        })
        .collect()
}

/// The open unit's face size (P37.13; Full detail, points): what every control and label needs, so a panel sized
/// from it never piles knobs or labels on each other. A cab is wider for its engineer's strip, a face with extra knobs
/// (a drive's Blend and Clean low) wider for their column.
pub fn unit_size(b: &Block) -> egui::Vec2 {
    let s = skinned(b);
    let drawn = s.as_ref().unwrap_or(b);
    let mut sz = match family(drawn.def()) {
        Family::Cab => cabs::unit_size(drawn),
        _ => board_size(drawn),
    };
    if s.is_none() {
        let l = family_layout(b, Rect::from_min_size(Pos2::ZERO, sz), Detail::Full);
        let n = unplaced(b, &l).len();
        if n > 0 {
            sz.x += bracket::width(n, sz.y);
        }
    }
    sz
}

/// The layout in the drawn block's own terms (a skin's indices for a skin).
fn family_layout(b: &Block, r: Rect, detail: Detail) -> Layout {
    match family(b.def()) {
        Family::Amp => amps::layout(b, r, detail),
        Family::Cab => cabs::layout(b, r, detail),
        Family::Pedal => pedals::layout(b, r, detail),
        Family::Rack => racks::layout(b, r, detail),
        Family::Silver => silver::layout(b, r, detail),
    }
}

/// A block's size standing small beside others (points, before the place it's drawn in scales it).
pub fn board_size(b: &Block) -> egui::Vec2 {
    let s = skinned(b);
    let b = s.as_ref().unwrap_or(b);
    match family(b.def()) {
        Family::Amp => amps::board_size(b),
        Family::Cab => cabs::board_size(b),
        Family::Pedal => pedals::board_size(b),
        Family::Rack => racks::board_size(b),
        Family::Silver => silver::board_size(b),
    }
}

// -- layout ---------------------------------------------------------------------------------------------------------

/// Where a face's controls are (points).
#[derive(Clone, Debug)]
pub struct Layout {
    /// (knob index, centre, diameter).
    pub knobs: Vec<(usize, Pos2, f32)>,
    /// (knob index, the whole switch's rect): a choice drawn as a row of options.
    pub choices: Vec<(usize, Rect)>,
    /// (knob index, the fader's track).
    pub faders: Vec<(usize, Rect)>,
    pub name: Rect,
    pub led: Pos2,
    /// The footswitch (or an amp's standby, a rack's bypass key).
    pub switch: Rect,
    /// An amp's control panel, a cab's grille, a rack's readout.
    pub panel: Rect,
    pub radius: f32,
    /// Front knobs the designed face has no place for (a drive's Blend and Clean low, P37.2): (knob, centre,
    /// diameter) on a bracket bolted to it, so every real control turns on it (D101). Empty on most faces.
    pub extra: Vec<(usize, Pos2, f32)>,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            knobs: Vec::new(),
            choices: Vec::new(),
            faders: Vec::new(),
            name: Rect::NOTHING,
            led: Pos2::ZERO,
            switch: Rect::NOTHING,
            panel: Rect::NOTHING,
            radius: 8.0,
            extra: Vec::new(),
        }
    }
}

/// How much a face shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Detail {
    /// The tile's face, or the open unit's: every control, labels.
    Full,
    /// A unit standing beside others: smaller labels.
    Board,
}

// -- bodies ---------------------------------------------------------------------------------------------------------

fn key(parts: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}

// -- drawing --------------------------------------------------------------------------------------------------------

/// What's going on with a face's controls this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hot {
    /// The knob (or fader, or switch) under the mouse.
    pub hover: Option<usize>,
    /// The one being turned: its value is shown.
    pub active: Option<usize>,
    /// The footswitch under the mouse.
    pub switch: bool,
}

/// Draw a block's face in `r` (points) with the layout `l` (from `layout`). Its lettering is part of the face: it
/// keeps its size whatever the text size (`text::fixed`, D241).
pub fn draw(p: &Painter, r: Rect, b: &Block, l: &Layout, detail: Detail, hot: Hot) {
    // (its print is the unit's, sized with the face: the layout checker doesn't hold it to the text floor)
    crate::layoutcheck::art(p.ctx(), r);
    qrs_ui::text::fixed(|| draw_face(p, r, b, l, detail, hot))
}

fn draw_face(p: &Painter, r: Rect, b: &Block, l: &Layout, detail: Detail, hot: Hot) {
    let neural = b.def().file;
    let s = skinned(b);
    // (a skin is drawn with its own layout and indices; the caller's are the block's own)
    let skin_l;
    let mut hot = hot;
    let l = match &s {
        Some(sk) => {
            skin_l = family_layout(sk, r, detail);
            if let Some(map) = skin_map(sk.def(), b.def()) {
                let back = |o: Option<usize>| o.and_then(|j| map.iter().position(|&x| x == j));
                hot.hover = back(hot.hover);
                hot.active = back(hot.active);
            }
            &skin_l
        }
        None => l,
    };
    let b = s.as_ref().unwrap_or(b);
    let def = b.def();
    let ppp = p.pixels_per_point();
    // (extra knobs: the face, their bracket beside or under it, its tongue running in behind the body)
    let r = if l.extra.is_empty() {
        r
    } else {
        let br = bracket::place(board_size(b), r, l.extra.len());
        crate::layoutcheck::read_in_art(p.ctx(), br.plate);
        light::cast(p, br.plate, 4.0 * br.k);
        qrs_ui::theme::in_art(|| bracket::draw(p, &br, standing(b, br.face, l), b, l, hot));
        br.face
    };
    // the shadow it casts on the screen (a cabinet's is drawn with it: in Full it stands apart from its controls)
    if light::shaped(def.id) {
        light::cast_shape(p, r, def.id, |scale| match family(def) {
            Family::Rack => racks::body(b, r, l, scale),
            _ => pedals::body(b, r, l, scale),
        });
    } else if family(def) != Family::Cab {
        light::cast(p, standing(b, r, l), l.radius);
    } else {
        cabs::cast_strip(p, r, l);
    }
    let k = key((
        "face",
        def.id,
        (r.width() * ppp) as i32,
        (r.height() * ppp) as i32,
        detail == Detail::Board,
    ));
    let tex = ahead::texture(p.ctx(), k, || {
        let (b, l) = (*b, l.clone());
        Box::new(move || match family(b.def()) {
            Family::Amp => amps::body(&b, r, &l, ppp),
            Family::Cab => cabs::body(&b, r, &l, ppp),
            Family::Pedal => pedals::body(&b, r, &l, ppp),
            Family::Rack => racks::body(&b, r, &l, ppp),
            Family::Silver => silver::body(&b, r, &l, ppp),
        })
    });
    p.image(
        tex,
        on_pixels(r, ppp),
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    // (in the art's own colours: on Daylight the chrome knobs of a dark face cast a pale orange shadow)
    qrs_ui::theme::in_art(|| match family(def) {
        Family::Amp => amps::controls(p, r, b, l, detail, hot),
        Family::Cab => cabs::controls(p, r, b, l, detail, hot),
        Family::Pedal => pedals::controls(p, r, b, l, detail, hot),
        Family::Rack => racks::controls(p, r, b, l, detail, hot),
        Family::Silver => silver::controls(p, r, b, l, detail, hot),
    });
    if detail == Detail::Full && family(def) == Family::Pedal && s.is_none() {
        added_marks(p, b, l);
    }
    // (the silver unit carries its own stamp)
    if neural && family(def) != Family::Silver {
        capture_mark(p, r, def.id == "cab_ir");
    }
}

/// `r` on whole pixels, as its picture is baked (so the picture isn't resampled: fine cloth stays even).
pub(super) fn on_pixels(r: Rect, ppp: f32) -> Rect {
    let at = pos2((r.min.x * ppp).round(), (r.min.y * ppp).round()) / ppp;
    let size = vec2((r.width() * ppp).round(), (r.height() * ppp).round()) / ppp;
    Rect::from_min_size(at, size)
}

/// What stands there of a face drawn in `r` (the face's own box, without its bracket): a pedal's or rack's enclosure,
/// which can be narrower than its box, a cabinet without the controls beside it, else the box.
fn standing(b: &Block, r: Rect, l: &Layout) -> Rect {
    match family(b.def()) {
        // (a hair over the edge from rounding is still in it: Top Shelf's bracket hung in the air at some sizes)
        Family::Pedal | Family::Rack if l.panel.is_positive() && r.expand(0.5).contains_rect(l.panel) => {
            l.panel
        }
        Family::Cab => cabs::standing(b, r, l),
        Family::Silver => r,
        _ => r.shrink(2.0),
    }
}

/// `standing` for the open unit drawn in `r` (Full): the room's stage goes under it.
pub fn standing_in(b: &Block, r: Rect) -> Rect {
    let s = skinned(b);
    let b = s.as_ref().unwrap_or(b);
    let l = layout(b, r, Detail::Full);
    let r = if l.extra.is_empty() {
        r
    } else {
        bracket::place(board_size(b), r, l.extra.len()).face
    };
    standing(b, r, &l)
}

/// A small "+" tab on a face's knob that the real unit doesn't have (P37.6c, D140), where the face draws it itself
/// (a designed pedal: its Range, Attack, Depth or Mix).
fn added_marks(p: &Painter, b: &Block, l: &Layout) {
    let def = b.def();
    for &(i, c, d) in &l.knobs {
        if !catalog::is_added(def.id, def.knobs[i].key) {
            continue;
        }
        plus_tab(p, c + vec2(d * 0.5, -d * 0.5), d);
    }
}

/// The "+" tab at `at` on a knob `d` across that the real unit doesn't have.
fn plus_tab(p: &Painter, at: Pos2, d: f32) {
    // (a small dark stud, no ring: ringed in white it read as a button of its own, P61 R3)
    let r = (d * 0.1).clamp(3.2, 5.0);
    let at = at + vec2(-d, d) * 0.04;
    p.circle_filled(at, r, Color32::from_black_alpha(130));
    let s = r * 0.55;
    let st = Stroke::new(1.0, Color32::from_white_alpha(150));
    p.line_segment([at - vec2(s, 0.0), at + vec2(s, 0.0)], st);
    p.line_segment([at - vec2(0.0, s), at + vec2(0.0, s)], st);
}

/// The mark on a capture drawn as its gear's face (P54.16, D310; it replaced the red rubber stamp, which had replaced
/// the neuron sticker): the NAM badge on its dark plate at the top right, or a grey IR for an impulse response. On a
/// small face it holds the glyph alone.
pub fn capture_mark(p: &Painter, r: Rect, ir: bool) {
    let h = (r.width().min(r.height()) * 0.14).clamp(8.0, 22.0);
    let inset = h * 0.45;
    qrs_ui::capmark::on_face(
        p,
        pos2(r.max.x - inset, r.min.y + inset),
        Align2::RIGHT_TOP,
        h,
        ir,
    );
}

/// Faces this tall or smaller are always miniatures, whatever the caller asks (P37.12): their knobs would be under
/// about 8 points across, where the baked knob art, its ticks and its glow turn into a cluster of noise.
pub const MINI_H: f32 = 64.0;

thread_local! {
    /// Set while a cab or the silver unit is drawn as a miniature through `draw` (their faces aren't one cached body):
    /// knobs as dots, no print.
    static MINI: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the face being drawn is a miniature (see `MINI`).
pub(super) fn mini_now() -> bool {
    MINI.with(|m| m.get())
}

/// Whether a face `r` tall is drawn as a miniature (knobs as dots) rather than whole: under the caller's `full_h`,
/// or `MINI_H` and under in any case.
pub fn is_mini(r: Rect, full_h: f32) -> bool {
    r.height() < full_h || r.height() <= MINI_H
}

/// Knobs smaller than this (points across) are drawn as dots on a face drawn small (P37.12).
pub const KNOB_MIN_D: f32 = 13.0;

/// Whether a face's knobs, as laid out, are too small to draw as knobs: one under `KNOB_MIN_D` across, or two
/// overlapping (a layout that clamps its knobs' size, like the silver unit's, crowds them when it's small).
pub fn knobs_cramped(l: &Layout) -> bool {
    l.knobs.iter().any(|k| k.2 < KNOB_MIN_D)
        || l.knobs.iter().enumerate().any(|(i, a)| {
            l.knobs[i + 1..]
                .iter()
                .any(|b| a.1.distance(b.1) < (a.2 + b.2) * 0.5 * 0.95)
        })
}

/// A knob's dot on a miniature: its radius for a face `h` tall, and its colour (a little metal on an amp's or a rack's
/// dark panel, dark on the rest). Small and plain on purpose: no cap, ticks, pointer, glow or reflection (P37.12).
pub fn knob_dot(face: Face, h: f32) -> (f32, Color32) {
    let r = (h * 0.025).clamp(0.9, 1.8);
    let c = match face {
        Face::Amp => Color32::from_rgba_unmultiplied(196, 198, 202, 190),
        // (the studio rack units' plates are dark since P57.27: a light dot, as on an amp's panel)
        Face::Rack => Color32::from_rgba_unmultiplied(214, 210, 200, 190),
        Face::Graphic => Color32::from_rgba_unmultiplied(34, 36, 40, 170),
        Face::Cab | Face::Pedal => Color32::from_rgba_unmultiplied(22, 22, 24, 215),
    };
    (r, c)
}

/// A block's face as a miniature (the chain strips, P21.4; the shelf, the sounds): its body as drawn on the board,
/// each knob a tiny dot (P37.12), its LED, but no print (the family painters' labels don't shrink that far). Above
/// `full_h` points tall (and above `MINI_H`, with room for its knobs: `knobs_cramped`) the whole face is drawn. Every
/// small face goes through here (the chain rows, the shelf's cells, the Sounds drawer, the save card), so they all
/// get the dots.
pub fn miniature(p: &Painter, r: Rect, b: &Block, full_h: f32) {
    crate::layoutcheck::art(p.ctx(), r);
    qrs_ui::text::fixed(|| miniature_face(p, r, b, full_h))
}

fn miniature_face(p: &Painter, r: Rect, b: &Block, full_h: f32) {
    // (a capture drawn as its skin, with its sticker after)
    if let Some(s) = skinned(b) {
        miniature(p, r, &s, full_h);
        capture_mark(p, r, b.def().id == "cab_ir");
        return;
    }
    let l = layout(b, r, Detail::Board);
    if !is_mini(r, full_h) && !knobs_cramped(&l) {
        draw(p, r, b, &l, Detail::Board, Hot::default());
        return;
    }
    // (a cab's cabinet is drawn with its controls, not in its body, and the silver unit's plate and stamp are live:
    // those two go through `draw`, told it's a miniature)
    if matches!(family(b.def()), Family::Cab | Family::Silver) {
        MINI.with(|m| m.set(true));
        draw(p, r, b, &l, Detail::Board, Hot::default());
        MINI.with(|m| m.set(false));
        return;
    }
    let def = b.def();
    let ppp = p.pixels_per_point();
    let sh = Shadow {
        offset: [1, 2],
        blur: 6,
        spread: 0,
        color: Color32::from_black_alpha(130),
    };
    p.add(sh.as_shape(r, l.radius));
    let k = key((
        "face-mini",
        def.id,
        (r.width() * ppp) as i32,
        (r.height() * ppp) as i32,
    ));
    let tex = ahead::texture(p.ctx(), k, || {
        let (b, l) = (*b, l.clone());
        Box::new(move || match family(b.def()) {
            Family::Amp => amps::body(&b, r, &l, ppp),
            Family::Cab => cabs::body(&b, r, &l, ppp),
            Family::Pedal => pedals::mini_body(&b, r, &l, ppp),
            Family::Rack => racks::body(&b, r, &l, ppp),
            Family::Silver => silver::body(&b, r, &l, ppp),
        })
    });
    p.image(
        tex,
        on_pixels(r, ppp),
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    let (dr, dc) = knob_dot(def.face, r.height());
    for &(_, c, _) in &l.knobs {
        p.circle_filled(c, dr, dc);
    }
    for &(_, tr) in &l.faders {
        p.rect_filled(
            Rect::from_center_size(tr.center(), vec2(dr * 0.8, tr.height())),
            0.0,
            Color32::from_black_alpha(70),
        );
    }
    if def.face != Face::Cab && l.led != Pos2::ZERO && r.contains(l.led) {
        led_at(p, l.led, b.on, (r.width() * 0.09).clamp(2.5, 4.0));
    }
}

/// The size (from `size` down to `min`) at which `s` fits `max_w`, if it does.
fn fit_size(p: &Painter, s: &str, size: f32, min: f32, max_w: f32) -> Option<f32> {
    let mut sz = size;
    loop {
        if text::width(p.ctx(), s, Style::caps(sz, Color32::WHITE)) <= max_w {
            return Some(sz);
        }
        if sz <= min {
            return None;
        }
        sz -= 0.5;
    }
}

/// A long label as a panel prints it where there's no room.
pub(super) fn abbrev(s: &str) -> &str {
    match s {
        "Attack" => "Atk",
        "Balance" => "Bal",
        "Bass freq" => "B freq",
        "Compress" => "Comp",
        "Condenser" => "Cond",
        "Crossover" => "X-over",
        "Distance" => "Dist",
        "Distortion" => "Dist",
        "High cut" => "Hi cut",
        "Intensity" => "Inten",
        "Low cut" => "Lo cut",
        "Makeup" => "Mkup",
        "Master" => "Mstr",
        "Mic type" => "Mic",
        "Ultra Lo" => "U Lo",
        "Ultra Hi" => "U Hi",
        "Output" => "Out",
        "Pre-delay" => "Pre-dly",
        "Presence" => "Pres",
        "Release" => "Rel",
        "Repeats" => "Rpts",
        "Sustain" => "Sus",
        "Threshold" => "Thresh",
        "Treble" => "Treb",
        "Treble freq" => "T freq",
        "Volume" => "Vol",
        _ => s,
    }
}

/// A label's shortest form, as a panel prints it where even `abbrev`'s doesn't fit (P57.31: "INTEN...", "MAST...",
/// "ULT..." were cut on the Gemini and Blue Line faces).
pub(super) fn abbrev2(s: &str) -> &str {
    match s {
        "Intensity" => "Int",
        "Master" => "Mst",
        "Middle" => "Mid",
        "Reverb" => "Rev",
        "Speed" => "Spd",
        "Volume" => "Vol",
        "Ultra Lo" => "Lo",
        "Ultra Hi" => "Hi",
        "Presence" => "Pr",
        "Distortion" => "Dst",
        "Threshold" => "Thr",
        "Repeats" => "Rpt",
        _ => abbrev(s),
    }
}

/// A control's label in caps fitted to `max_w`: smaller, then its short form, then its shortest, and only then cut.
fn label(p: &Painter, s: &str, pos: Pos2, size: f32, color: Color32, max_w: f32) {
    let (s, sz) = match fit_size(p, s, size, (size - 1.5).max(5.5), max_w) {
        Some(sz) => (s, sz),
        None => {
            let a = abbrev(s);
            match fit_size(p, a, size, 5.5, max_w) {
                Some(sz) => (a, sz),
                None => {
                    let a2 = abbrev2(s);
                    (a2, fit_size(p, a2, size, 5.5, max_w).unwrap_or(5.5))
                }
            }
        }
    };
    text::caps(p, s, pos, sz, color, Align2::CENTER_CENTER, Some(max_w));
}

fn led_at(p: &Painter, c: Pos2, on: bool, d: f32) {
    if on {
        light::lamp_glow(p, c, d * 0.62, [255, 60, 40], false);
        p.circle_filled(c, d * 0.5, Color32::from_rgb(255, 74, 58));
        p.circle_filled(
            c - vec2(d * 0.12, d * 0.12),
            d * 0.22,
            Color32::from_rgb(255, 222, 214),
        );
    } else {
        p.circle_filled(c, d * 0.5, Color32::from_rgb(74, 26, 22));
        p.circle_stroke(c, d * 0.5, Stroke::new(1.0, Color32::from_black_alpha(120)));
    }
}

/// The grooves beside a cab (neutral: the theme's blue-black sat on a grey plate, P61).
const GROOVE: Color32 = Color32::from_rgb(18, 19, 22);

/// A switch with a few positions, its options side by side; the chosen one lit.
fn choice(p: &Painter, r: Rect, kd: KnobDef, v: f32, face: Face, ink_c: Color32, col: [u8; 3], hot: bool) {
    let Unit::Choice(opts) = kd.unit else { return };
    let th = t();
    if face == Face::Amp {
        // an amp's toggle: a chrome nut and a bat handle up (on) or down, ON / OFF printed beside
        let on = v >= 0.5;
        let c = r.center();
        let nut = (r.width() * 0.34).clamp(4.0, 8.0);
        p.circle_filled(c + vec2(0.0, 1.0), nut + 1.0, Color32::from_black_alpha(120));
        p.circle_filled(c, nut, Color32::from_rgb(150, 154, 160));
        p.circle_filled(
            c - vec2(nut * 0.25, nut * 0.25),
            nut * 0.55,
            Color32::from_rgb(220, 222, 226),
        );
        let len = (r.height() * 0.42).clamp(8.0, 16.0);
        let tip = pos2(c.x, if on { c.y - len } else { c.y + len });
        p.line_segment([c, tip], Stroke::new(3.2, Color32::from_rgb(60, 62, 66)));
        p.line_segment([c, tip], Stroke::new(2.2, Color32::from_rgb(236, 236, 240)));
        p.circle_filled(tip, 2.6, Color32::from_rgb(244, 244, 248));
        let opt = if let Unit::Choice(o) = kd.unit { o } else { &[] };
        let state = opt.get(if on { 1 } else { 0 }).copied().unwrap_or("");
        text::caps(
            p,
            state,
            pos2(
                c.x + nut + 3.0,
                if on { c.y - len * 0.6 } else { c.y + len * 0.6 },
            ),
            6.5,
            ink_c.gamma_multiply(0.85),
            Align2::LEFT_CENTER,
            None,
        );
        text::caps(
            p,
            kd.label,
            pos2(c.x, r.max.y + 6.0),
            7.5,
            ink_c,
            Align2::CENTER_CENTER,
            None,
        );
        if hot {
            p.circle_stroke(c, nut + 4.0, Stroke::new(1.5, th.accent));
        }
        return;
    }
    let sel = v.round().max(0.0) as usize;
    let screen = face == Face::Cab;
    // (beside a cab: a 32-point bar in the middle of its cell; the whole cell still takes the click)
    let r = if screen && r.height() > 32.0 {
        Rect::from_center_size(r.center(), vec2(r.width(), 32.0))
    } else {
        r
    };
    let (bg, lit_bg, lit_ink, off_ink) = if screen {
        (GROOVE, Color32::from_rgb(56, 59, 66), th.accent_ink, th.text_2)
    } else {
        (
            ink_c.gamma_multiply(0.14),
            ink_c,
            rgb(col),
            ink_c.gamma_multiply(0.8),
        )
    };
    p.rect_filled(r, r.height() * 0.5, bg);
    let n = opts.len().max(1);
    let w = r.width() / n as f32;
    for (k, o) in opts.iter().enumerate() {
        let seg = Rect::from_min_size(pos2(r.min.x + w * k as f32, r.min.y), vec2(w, r.height()));
        if k == sel {
            p.rect_filled(seg.shrink(1.5), (r.height() - 3.0) * 0.5, lit_bg);
            if screen {
                p.rect_stroke(
                    seg.shrink(1.5),
                    (r.height() - 3.0) * 0.5,
                    Stroke::new(1.0, Color32::from_white_alpha(38)),
                    egui::StrokeKind::Inside,
                );
            }
        }
        let ink = if k == sel { lit_ink } else { off_ink };
        if screen {
            // (in the steel plate's own print)
            let size = strip_print(p, r.height() / 13.0).min(r.height() * 0.62);
            let mid = Align2::CENTER_CENTER;
            lettering(
                p,
                o,
                seg.center(),
                mid,
                size,
                ink,
                w - 6.0,
                Lettering::Condensed,
                true,
            );
        } else {
            label(p, o, seg.center(), 7.0, ink, w - 3.0);
        }
    }
    if !screen {
        text::caps(
            p,
            kd.label,
            pos2(r.min.x - 4.0, r.center().y),
            7.0,
            ink_c.gamma_multiply(0.8),
            Align2::RIGHT_CENTER,
            None,
        );
    }
    if hot {
        p.rect_stroke(
            r.expand(1.5),
            r.height() * 0.5 + 1.5,
            Stroke::new(1.2, th.accent),
            egui::StrokeKind::Outside,
        );
    }
}

/// A fader: upright on a graphic EQ (its cap at the value), across on a cab's controls.
fn fader(p: &Painter, track: Rect, kd: &KnobDef, v: f32, face: Face, ink_c: Color32, hot: bool) {
    let th = t();
    let u = kd.to_u(v);
    if face == Face::Graphic {
        let y = track.max.y - u * track.height();
        let cap = Rect::from_center_size(pos2(track.center().x, y), vec2(16.0, 9.0));
        p.rect_filled(cap.translate(vec2(0.0, 1.5)), 2.0, Color32::from_black_alpha(120));
        p.rect_filled(cap, 2.0, Color32::from_rgb(44, 47, 52));
        p.line_segment(
            [
                pos2(cap.min.x + 2.0, cap.center().y),
                pos2(cap.max.x - 2.0, cap.center().y),
            ],
            Stroke::new(1.2, Color32::from_rgb(240, 240, 236)),
        );
        if hot {
            p.rect_stroke(
                cap.expand(1.5),
                3.0,
                Stroke::new(1.3, th.accent),
                egui::StrokeKind::Outside,
            );
            text::draw(
                p,
                &kd.text(v),
                pos2(track.center().x, track.min.y - 9.0),
                Align2::CENTER_CENTER,
                Style::new(8.5, 800, ink_c),
                None,
            );
        } else {
            text::caps(
                p,
                kd.label,
                pos2(track.center().x, track.min.y - 9.0),
                7.0,
                ink_c,
                Align2::CENTER_CENTER,
                None,
            );
        }
        return;
    }
    // across, beside a cab: the house slider, a thin lit line in a dark groove (P61: a thick flat amber bar was the
    // loudest thing in the room); its words grow with the strip
    let k = track.height() / 8.0;
    let track = Rect::from_center_size(track.center(), vec2(track.width(), 6.0));
    paint::inset(p, track, Some(3.0), 1.0, paint::Fill::Color(GROOVE));
    let x = track.min.x + u * track.width();
    let fill = Rect::from_min_max(track.min, pos2(x, track.max.y)).shrink2(vec2(1.5, 1.75));
    if fill.is_positive() {
        p.rect_filled(fill, 1.25, th.accent.gamma_multiply(if hot { 1.0 } else { 0.82 }));
    }
    qrs_ui::keys::thumb(p, pos2(x, track.center().y), 14.0);
    let (lo, hi) = match kd.key {
        "mic" => ("EDGE", "CAP"),
        "distance" => ("CLOSE", "FAR"),
        _ => ("", ""),
    };
    // (stamped in the steel plate they're on, as a bracket's names: P61 R3)
    let size = strip_print(p, k);
    let y = track.min.y - (6.0 * k).clamp(11.0, 14.0);
    let stamp = |s: &str, at: Pos2, al: Align2, size: f32, ink: Color32| {
        lettering(p, s, at, al, size, ink, f32::INFINITY, Lettering::Condensed, true);
    };
    // (a small strip has no room for the ends' words under the line, above the next one's name: they go on the
    // name's own line, the name between them, P63.11)
    let below = (5.4 * k).clamp(10.0, 13.0);
    let tight = cabs::FADER_PITCH * k < below + (track.min.y - y) + track.height() + size * names::CAP + 2.0;
    let (at, al) = if tight {
        (track.center().x, Align2::CENTER_CENTER)
    } else {
        (track.min.x, Align2::LEFT_CENTER)
    };
    stamp(kd.label, pos2(at, y), al, size, STAMPED);
    if hot {
        let st = Style::new(size * 0.85, 800, th.accent_ink);
        text::draw(
            p,
            &kd.text(v),
            pos2(track.max.x, y),
            Align2::RIGHT_CENTER,
            st,
            None,
        );
    }
    let y = if tight { y } else { track.max.y + below };
    for (s, x, al) in [
        (lo, track.min.x, Align2::LEFT_CENTER),
        (hi, track.max.x, Align2::RIGHT_CENTER),
    ] {
        // (while it's turned, its value has the far end's place)
        if tight && hot && al == Align2::RIGHT_CENTER {
            continue;
        }
        stamp(s, pos2(x, y), al, size * 0.82, STAMPED.gamma_multiply(0.78));
    }
}

/// The print on a steel plate, and its size beside a cab (`k`: the plate's scale): 10 px capitals at least.
pub(super) const STAMPED: Color32 = Color32::from_rgb(0xd2, 0xcf, 0xc6);
pub(super) fn strip_print(p: &Painter, k: f32) -> f32 {
    (7.0 * k).max(10.0 / names::CAP / p.pixels_per_point())
}

// -- kinds -------------------------------------------------------------------------------------------------------------

/// A kind's swatch colour.
pub fn kind_colour(k: Kind) -> Color32 {
    rgb(k.colour())
}

#[cfg(test)]
mod fit_tests;

#[cfg(test)]
mod reach_tests {
    use super::*;
    use qrs_audio::board::MODELS;

    /// Every amp draws its own face (P54.3).
    #[test]
    fn every_amp_has_a_designed_face() {
        for def in MODELS.iter() {
            if family(def) == Family::Amp {
                assert!(
                    amps::designed(def.id),
                    "{}: an amp without a designed face",
                    def.id
                );
            }
        }
    }

    /// Every front knob of every block is a control on its face (a designed face or the silver unit), at the size the
    /// editor and the tile draw it (B3, P37.1).
    #[test]
    fn every_front_knob_of_every_block_is_on_its_face() {
        for (m, def) in MODELS.iter().enumerate() {
            let b = Block::new(m);
            let sz = board_size(&b);
            let k = (900.0 / sz.x).min(420.0 / sz.y);
            let r = Rect::from_min_size(pos2(10.0, 10.0), sz * k);
            let l = layout(&b, r, Detail::Full);
            let mut on: Vec<usize> = l.knobs.iter().chain(&l.extra).map(|x| x.0).collect();
            on.extend(l.faders.iter().map(|x| x.0));
            on.extend(l.choices.iter().map(|x| x.0));
            for i in 0..def.front_len() {
                assert!(
                    on.contains(&i),
                    "{}: front knob {} ({}) isn't on its face",
                    def.id,
                    i,
                    def.knobs[i].key
                );
            }
            assert!(
                on.iter().all(|&i| i < def.front_len()),
                "{}: a control that isn't a front knob",
                def.id
            );
            // (file blocks without a library item are the silver unit)
            if def.file {
                assert_eq!(family(def), Family::Silver);
                assert!(!is_skinned(&b));
            }
        }
    }

    /// A skin is used only where each of its controls turns a real knob and every real knob is on it.
    #[test]
    fn a_skin_maps_every_control_or_is_not_used() {
        let find = |id: &str| &MODELS[qrs_audio::board::catalog::find(id).unwrap()];
        let (amp, cab) = (find("amp_nam"), find("cab_ir"));
        for skin in MODELS.iter().filter(|m| !m.file) {
            for own in [amp, cab, find("pedal_nam")] {
                if let Some(map) = skin_map(skin, own) {
                    assert_eq!(map.len(), skin.front_len(), "{} on {}", skin.id, own.id);
                    let mut seen = map.clone();
                    seen.sort_unstable();
                    seen.dedup();
                    assert_eq!(seen.len(), own.front_len(), "{} on {}", skin.id, own.id);
                }
            }
        }
        // the Perspex 100's Presence has no real control on a capture: never its skin
        assert!(skin_map(find("amp_crunch"), amp).is_none());
        // a cab skin's mic and distance aren't an IR's: never its skin
        assert!(skin_map(find("cab_4x12"), cab).is_none());
    }
}

#[cfg(test)]
mod mini_tests {
    use super::*;
    use qrs_audio::board::MODELS;

    /// Under the caller's size or `MINI_H` a face is a miniature (knobs as dots); big enough, it is drawn whole.
    #[test]
    fn small_faces_are_miniatures_and_big_ones_whole() {
        let r = |h: f32| Rect::from_min_size(Pos2::ZERO, vec2(h * 2.0, h));
        // the chain strips (asked for a miniature under 90)
        assert!(is_mini(r(40.0), 90.0));
        assert!(is_mini(r(85.0), 90.0));
        assert!(!is_mini(r(200.0), 90.0));
        // callers asking for the whole face (0.0) still get dots at thumbnail size, the face above it
        assert!(is_mini(r(MINI_H), 0.0));
        assert!(is_mini(r(30.0), 0.0));
        assert!(!is_mini(r(MINI_H + 1.0), 0.0));
        assert!(!is_mini(r(420.0), 0.0));
        // knobs too small or overlapping are dots whatever the face's height
        let mut l = Layout {
            knobs: vec![(0, pos2(0.0, 0.0), 30.0), (1, pos2(40.0, 0.0), 30.0)],
            ..Default::default()
        };
        assert!(!knobs_cramped(&l));
        l.knobs[1].1 = pos2(20.0, 0.0);
        assert!(knobs_cramped(&l));
        l.knobs = vec![(0, pos2(0.0, 0.0), 10.0)];
        assert!(knobs_cramped(&l));
        // the dot is tiny at every miniature size
        for h in [20.0, 40.0, 64.0, 89.0] {
            let (d, _) = knob_dot(Face::Amp, h);
            assert!((0.9..=2.2).contains(&d), "{h}: {d}");
        }
    }

    /// Every model's miniature draws each knob as one plain dot: at a knob's centre nothing but the dot (no cap,
    /// ticks, pointer, glow or baked knob image), and no knob art anywhere (P37.12).
    #[test]
    fn every_models_miniature_has_dots_not_knob_art() {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        // (the chain rows ask for a miniature under 90; the shelf and the Sounds drawer ask for the whole face, 0.0)
        for (h, full_h) in [(40.0, 90.0), (60.0, 90.0), (44.0, 0.0), (64.0, 0.0)] {
            for (m, def) in MODELS.iter().enumerate() {
                let b = Block::new(m);
                let sz = board_size(&b);
                let r = Rect::from_min_size(pos2(10.0, 10.0), sz * (h / sz.y));
                let l = layout(&b, r, Detail::Board);
                let (dr, _) = knob_dot(def.face, h);
                ctx.begin_pass(Default::default());
                let p = ctx.layer_painter(egui::LayerId::background());
                miniature(&p, r, &b, full_h);
                let mut out = ctx.end_pass();
                out.textures_delta.clear();
                let big = |s: &egui::Shape| {
                    let v = s.visual_bounding_rect();
                    v.width() * v.height() >= r.area() * 0.2
                };
                let mut dots = 0;
                for cs in &out.shapes {
                    let s = &cs.shape;
                    if let egui::Shape::Circle(c) = s
                        && (c.radius - dr).abs() < 1e-3
                    {
                        dots += 1;
                        continue;
                    }
                    // (the body, its shadow, the cab's art: whole-face shapes)
                    if big(s) {
                        continue;
                    }
                    let v = s.visual_bounding_rect();
                    // (the LED and its glow)
                    if l.led != Pos2::ZERO && v.contains(l.led) {
                        continue;
                    }
                    for &(i, c, _) in &l.knobs {
                        assert!(
                            !v.contains(c),
                            "{} at {h}: something besides the dot on knob {} ({:?})",
                            def.id,
                            def.knobs[i].key,
                            v
                        );
                    }
                }
                assert!(
                    dots >= l.knobs.len(),
                    "{} at {h}: {dots} dots for {} knobs",
                    def.id,
                    l.knobs.len()
                );
            }
        }
    }
}
