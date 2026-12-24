//! Glass keys: the page's main action, glass discs, a faint plate under a plain key's hover and the Amp Room button's
//! cover, in liquid glass (`crate::liquid`, P54.17, D290-D293) in every theme (D291: one set
//! of art; was the D88 Crown-glass sprites with the hall reflected in them, dark themes only). A square plate is a
//! disc. The label sits on the glass in the theme's ink (white on the dark themes, the text colour in Daylight: the
//! glass is clear, so the ink follows what's behind it), with a soft shadow under it so it reads on any backdrop.

use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, vec2};

use crate::icons::{self, Icon};
use crate::liquid::{self, Params};
use crate::text::{self, Style};
use crate::theme::t;

pub use crate::liquid::State;

/// The dark themes' inks on glass: white, or amber on the main action.
pub const INK_WHITE: Color32 = Color32::from_rgb(214, 220, 226);
pub const INK_AMBER: Color32 = Color32::from_rgb(246, 190, 84);

/// A plate's corner radius at full size (points) and the height from which it's full (smaller keys scale it down).
const RADIUS: f32 = 16.0;
const FULL_H: f32 = 36.0;

/// The label's ink: white (the text colour on a light theme), or amber (its ink colour) on the main action.
pub fn ink(amber: bool) -> Color32 {
    let th = t();
    match (th.dark, amber) {
        (true, false) => INK_WHITE,
        (true, true) => INK_AMBER,
        (false, false) => th.text,
        (false, true) => th.accent_ink,
    }
}

/// A primary key's ink: the amber ink, deeper on Daylight (its peach glass under the accent ink was 3.7:1, P54.13,
/// D426; this is over 5:1).
pub fn primary_ink() -> Color32 {
    let th = t();
    if th.dark {
        INK_AMBER
    } else {
        crate::raster::mix(th.accent_ink, Color32::BLACK, 0.38)
    }
}

/// A plate's corner radius: a disc's half its size, a key's 16 points from 36 points high, less below.
pub fn radius_of(plate: Rect) -> f32 {
    let (w, h) = (plate.width(), plate.height());
    if (w - h).abs() < 0.5 {
        return w / 2.0;
    }
    let g = (w.min(h) / FULL_H).clamp(0.3, 1.0);
    (RADIUS * g).min(h / 2.0)
}

/// The glass's look at `alpha` of its strength (a faint plate under a text key's hover).
fn faint(mut prm: Params, alpha: f32) -> Params {
    let a = alpha.clamp(0.0, 1.0);
    if a >= 1.0 {
        return prm;
    }
    prm.tint = prm.tint.gamma_multiply(a);
    prm.rim *= a;
    prm.sheen *= a;
    prm.thick *= a;
    prm.shadow *= a;
    prm.hairline *= a;
    prm.glow *= a;
    prm
}

/// The glass plate over `plate` (the key's rect, points) in a state, at `alpha` of its strength.
pub fn plate(p: &Painter, plate: Rect, state: State, alpha: f32) {
    if plate.width() < 2.0 || plate.height() < 2.0 || alpha <= 0.0 {
        return;
    }
    liquid::plate(p, plate, radius_of(plate), &faint(Params::key(state), alpha));
}

/// The main action's plate: amber-tinted glass with an amber rim (P54.7, D243, kept), a faint amber edge.
pub fn primary(p: &Painter, plate: Rect, state: State) {
    if plate.width() < 2.0 || plate.height() < 2.0 {
        return;
    }
    let r = radius_of(plate);
    liquid::plate(p, plate, r, &Params::primary(state));
    p.rect_stroke(
        plate,
        r,
        Stroke::new(crate::units::px_line(1.0), t().accent.gamma_multiply(0.55)),
        StrokeKind::Inside,
    );
}

/// A whole glass key's body (no label).
pub fn key(p: &Painter, plate_r: Rect, state: State) {
    plate(p, plate_r, state, 1.0);
}

/// The soft shadow under ink on glass: dark under light ink, light under dark ink.
fn shadow_of(ink: Color32) -> Color32 {
    let lum = 0.2126 * ink.r() as f32 + 0.7152 * ink.g() as f32 + 0.0722 * ink.b() as f32;
    if lum > 128.0 {
        Color32::from_black_alpha(110)
    } else {
        Color32::from_white_alpha(90)
    }
}

/// How far the ink's shadow falls (points: one pixel).
fn shadow_off(p: &Painter) -> egui::Vec2 {
    vec2(0.0, 1.0 / p.pixels_per_point())
}

/// A label on the glass (its anchor at `pos`, cut to `max_w`); `st.color` is the ink. Returns the ink's box.
pub fn label(
    p: &Painter,
    label: &str,
    pos: Pos2,
    anchor: Align2,
    st: Style,
    max_w: Option<f32>,
    _state: State,
) -> Rect {
    let txt = match max_w {
        Some(m) => text::fit(p.ctx(), label, st, m),
        None => label.to_string(),
    };
    let sh = Style {
        color: shadow_of(st.color),
        ..st
    };
    text::draw(p, &txt, pos + shadow_off(p), anchor, sh, None);
    text::draw(p, &txt, pos, anchor, st, None)
}

/// An icon on the glass.
pub fn icon(p: &Painter, ic: Icon, center: Pos2, size: f32, ink: Color32, _state: State) -> Rect {
    icons::icon(p, ic, center + shadow_off(p), size, shadow_of(ink));
    icons::icon(p, ic, center, size, ink)
}

/// A key cap on glass: a thin outline in the ink, the key's name in it (`r` the cap's box).
pub fn cap(p: &Painter, r: Rect, ink: Color32) {
    let rad = (r.height() / 2.0).min(6.0);
    p.rect_stroke(
        r.shrink(0.5),
        rad,
        Stroke::new(1.0, ink.gamma_multiply(0.55)),
        StrokeKind::Inside,
    );
}

/// A premultiplied image resampled to `w` x `h` (Catmull-Rom, its support scaled to the shrink so it filters like an
/// area average, the edges kept crisp), each colour kept within its alpha (the filter's small overshoot would
/// otherwise add light at the edges). `additive`: the texels are light to add (alpha 0), kept as they come. (The
/// baked knobs and transport resample their sprites with it.)
pub fn resample(pm: &image::RgbaImage, w: u32, h: u32, additive: bool) -> image::RgbaImage {
    let mut r = image::imageops::resize(pm, w, h, image::imageops::FilterType::CatmullRom);
    if additive {
        return r;
    }
    for px in r.pixels_mut() {
        let a = px[3];
        for c in 0..3 {
            px[c] = px[c].min(a);
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{self, ThemeName};

    #[test]
    fn the_ink_follows_the_theme() {
        let _lock = crate::raster::THEME_LOCK.lock();
        theme::set_theme(ThemeName::Midnight);
        assert_eq!(ink(false), INK_WHITE);
        assert_eq!(ink(true), INK_AMBER);
        theme::set_theme(ThemeName::Daylight);
        assert_eq!(ink(false), t().text);
        assert_eq!(ink(true), t().accent_ink);
        theme::set_theme(ThemeName::Midnight);
    }

    #[test]
    fn a_square_plate_is_a_disc_and_small_keys_round_less() {
        let disc = Rect::from_min_size(Pos2::ZERO, vec2(44.0, 44.0));
        assert_eq!(radius_of(disc), 22.0);
        let key = Rect::from_min_size(Pos2::ZERO, vec2(180.0, 48.0));
        assert_eq!(radius_of(key), RADIUS);
        let small = Rect::from_min_size(Pos2::ZERO, vec2(80.0, 24.0));
        assert!((radius_of(small) - RADIUS * 24.0 / 36.0).abs() < 1e-4);
    }
}
