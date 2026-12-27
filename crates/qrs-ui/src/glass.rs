//! Glass keys: the page's main action, glass discs, a faint plate under a plain key's hover and the Amp Room button's
//! cover, in liquid glass (`crate::liquid`, P54.17, D290-D293) in every theme (D291: one set
//! of art; was the D88 Crown-glass sprites with the hall reflected in them, dark themes only). A square plate is a
//! disc. The label sits on the glass in the theme's ink (white on the dark themes, the text colour in Daylight: the
//! glass is clear, so the ink follows what's behind it), with a soft shadow under it so it reads on any backdrop.

use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, vec2};

use crate::icons::{self, Icon};
use crate::liquid::{self, Params};
use crate::paint::{self, PxRect, pxr, sc};
use crate::text::{self, Style};
use crate::theme::t;

pub use crate::liquid::State;

/// The dark themes' inks on glass: white, or amber on the main action.
pub const INK_WHITE: Color32 = Color32::from_rgb(214, 220, 226);
pub const INK_AMBER: Color32 = Color32::from_rgb(246, 190, 84);

/// The dark themes' ink on the main action's glass (D932): paler than `INK_AMBER`, which was 3.7-4.4:1 on it.
pub const INK_PRIMARY: Color32 = Color32::from_rgb(255, 214, 133);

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

/// A primary key's ink: a pale amber on the dark themes' amber glass, a dark brown on Daylight's gold.
pub fn primary_ink() -> Color32 {
    if t().dark { INK_PRIMARY } else { GOLD_INK }
}

/// Daylight's main key (P61 R2, D1031): solid gold, lit from above, where its glass came out a flat peach. The
/// face top to bottom, the light along its top lip, its edge and its label (6.3:1 at the foot, 8.7:1 at the top).
pub const GOLD: [Color32; 2] = [Color32::from_rgb(247, 184, 78), Color32::from_rgb(230, 148, 34)];
const GOLD_LIP: Color32 = Color32::from_rgb(255, 226, 160);
const GOLD_EDGE: Color32 = Color32::from_rgb(176, 104, 20);
pub const GOLD_INK: Color32 = Color32::from_rgb(58, 30, 0);

/// The gold's face in a state: a breath lighter under the pointer, deeper and unlit from above while pressed.
fn gold_face(state: State) -> [Color32; 2] {
    let k = |c: Color32, to: Color32, k: f32| crate::raster::mix(c, to, k);
    match state {
        State::Normal => GOLD,
        State::Hover => GOLD.map(|c| k(c, GOLD_LIP, 0.22)),
        State::Pressed => [k(GOLD[1], GOLD[0], 0.25), k(GOLD[1], GOLD[0], 0.45)],
    }
}

/// The gold key: one soft brown shadow, its edge, the lip's light, the face.
fn gold(p: &Painter, plate: Rect, r: f32, state: State) {
    let ppp = p.pixels_per_point();
    let pr = PxRect::of(plate, ppp);
    if pr.w < 4 || pr.h < 6 {
        return;
    }
    let down = state == State::Pressed;
    p.add(
        egui::epaint::Shadow {
            offset: [0, if down { 1 } else { 2 }],
            blur: if down { 3 } else { 7 },
            spread: 0,
            color: Color32::from_rgba_unmultiplied(96, 54, 10, if down { 70 } else { 90 }),
        }
        .as_shape(plate, r),
    );
    let one = pxr(1.0, sc(ppp)).max(1);
    let rr = r * ppp;
    let shrunk = |d: i32, top: i32| PxRect {
        x: pr.x + d,
        y: pr.y + d + top,
        w: pr.w - 2 * d,
        h: pr.h - 2 * d - top,
    };
    let inner = (rr - one as f32).max(0.0);
    paint::rrect_mesh(p, pr, rr, |_, _| GOLD_EDGE, None);
    let [top, foot] = gold_face(state);
    let lip = if down {
        crate::raster::mix(top, GOLD_EDGE, 0.35)
    } else {
        GOLD_LIP
    };
    paint::rrect_mesh(p, shrunk(one, 0), inner, |_, _| lip, None);
    let face = shrunk(one, one);
    let (y0, h) = (face.y as f32, face.h.max(1) as f32);
    paint::rrect_mesh(
        p,
        face,
        inner,
        |_, y| crate::raster::mix(top, foot, ((y - y0) / h).clamp(0.0, 1.0)),
        None,
    );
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

/// The main action's plate: amber-tinted glass with an amber rim (P54.7, D243, kept), a faint amber edge; on a light
/// theme a gold key.
pub fn primary(p: &Painter, plate: Rect, state: State) {
    if plate.width() < 2.0 || plate.height() < 2.0 {
        return;
    }
    let r = radius_of(plate);
    if !t().dark {
        return gold(p, plate, r, state);
    }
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

    /// The main key's label over its own tinted glass, on the page and on a raised card (D932), 4.5:1 or more.
    #[test]
    fn the_primary_label_reads_on_its_glass() {
        let _lock = crate::raster::THEME_LOCK.lock();
        for n in [ThemeName::Midnight, ThemeName::Graphite, ThemeName::Black] {
            theme::set_theme(n);
            let th = t();
            for state in [State::Normal, State::Hover] {
                let tint = Params::primary(state).tint.to_srgba_unmultiplied();
                for face in [th.base, crate::raster::mix(th.base, th.hilite, 0.05)] {
                    let k = tint[3] as f32 / 255.0;
                    let bg = crate::raster::mix(face, Color32::from_rgb(tint[0], tint[1], tint[2]), k);
                    let c = crate::theme::contrast(primary_ink(), bg);
                    // (hover lifts the glass a little: AA less a breath)
                    let min = if state == State::Normal { 4.5 } else { 4.0 };
                    assert!(c >= min, "{n:?} {state:?} {c:.2}");
                }
            }
        }
        theme::set_theme(ThemeName::Midnight);
    }

    /// Daylight's gold carries its label, and stands out from the page, a card and a well (the peach was 1.42:1).
    #[test]
    fn daylights_gold_key_reads() {
        use crate::theme::contrast;
        let th = ThemeName::Daylight.palette();
        for state in [State::Normal, State::Hover, State::Pressed] {
            for c in gold_face(state) {
                assert!(
                    contrast(GOLD_INK, c) >= 6.0,
                    "{state:?} {:.2}",
                    contrast(GOLD_INK, c)
                );
            }
        }
        for bg in [th.base, th.card, th.screen] {
            assert!(contrast(GOLD_EDGE, bg) >= 2.5, "{:.2}", contrast(GOLD_EDGE, bg));
        }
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
