//! The NAM mark (new in quickRS, P54.16, D310): one sign for "this is a NAM capture" on every surface: a small drawn
//! glyph (a rough wave into a node, a smooth one out: a sound in, learnt, a sound out) and the word NAM in a thin
//! outlined pill, in a violet reserved for it (no other part of the app uses the hue; amber stays the one accent, red
//! stays miss / error). Below `GLYPH_ONLY` tall the pill holds the glyph alone. An IR gets the same pill saying IR in
//! grey, with no glyph and no violet. On gear faces (whatever the theme) `on_face` draws it on a small dark plate.
//! `hero_edge` is the soft violet-to-silver edge kept for the one intro card. Nothing here animates.
//!
//! Sizes are in the app's units (as `Style` sizes and `units::px` take them).

use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

use crate::text::{self, Style};
use crate::theme::{self, ThemeName};
use crate::units::px;

/// A pill shorter than this (units) shows the glyph alone.
pub const GLYPH_ONLY: f32 = 13.0;

/// `on_face`'s mark shorter than this (units) shows the glyph alone.
pub const FACE_GLYPH_ONLY: f32 = 10.0;

/// What the mark means, for a tip beside it.
pub const ABOUT: &str = "NAM capture: a recording of a real amp or pedal, learnt by a small neural network";

const LAVENDER: Color32 = Color32::from_rgb(0xb4, 0xa7, 0xf5);
const LAVENDER_LO: Color32 = Color32::from_rgb(0x8f, 0x7f, 0xe6);
const VIOLET_INK: Color32 = Color32::from_rgb(0x5a, 0x46, 0xb5);

fn dark_for(name: ThemeName) -> bool {
    name != ThemeName::Daylight
}

/// The mark's ink (text, glyph) in a theme: 7.8:1 on Midnight's base, 5.6:1 on Daylight's.
pub fn ink_for(name: ThemeName) -> Color32 {
    if dark_for(name) { LAVENDER } else { VIOLET_INK }
}

/// The ink in the current theme.
pub fn ink() -> Color32 {
    ink_for(theme::theme())
}

/// The pill's outline in the current theme.
pub fn edge() -> Color32 {
    if theme::is_dark() {
        LAVENDER_LO.gamma_multiply(0.85)
    } else {
        VIOLET_INK.gamma_multiply(0.6)
    }
}

/// A faint violet fill (a selected NAM pill, a hovered badge).
pub fn tint() -> Color32 {
    ink().gamma_multiply(if theme::is_dark() { 0.14 } else { 0.12 })
}

/// The glyph, `size` tall (points), centred on `c`: it is 1.6 times as wide as tall.
pub fn glyph(p: &Painter, c: Pos2, size: f32, col: Color32) {
    let s = size;
    let w = (s * 0.11).max(1.0);
    let st = Stroke::new(w, col);
    let node = s * 0.19;
    let (x0, x1) = (c.x - 0.8 * s, c.x + 0.8 * s);
    // the rough wave in: a zig-zag
    let a = 0.32 * s;
    let left = c.x - node - s * 0.06;
    let pts: Vec<Pos2> = (0..=4)
        .map(|i| {
            let f = i as f32 / 4.0;
            let y = match i {
                1 => -a,
                2 => a * 0.7,
                3 => -a * 0.45,
                _ => 0.0,
            };
            pos2(x0 + (left - x0) * f, c.y + y)
        })
        .collect();
    p.add(Shape::line(pts, st));
    // the node: learnt
    p.circle_filled(c, node * 0.55, col);
    p.circle_stroke(c, node, Stroke::new(w * 0.8, col));
    // the smooth wave out: one sine
    let right = c.x + node + s * 0.06;
    let pts: Vec<Pos2> = (0..=14)
        .map(|i| {
            let f = i as f32 / 14.0;
            pos2(
                right + (x1 - right) * f,
                c.y - (f * std::f32::consts::TAU).sin() * a * 0.85,
            )
        })
        .collect();
    p.add(Shape::line(pts, st));
}

/// The pill's width for a height `h` (units): with the word, or the glyph alone when short.
pub fn badge_width(ctx: &egui::Context, h: f32) -> f32 {
    let hp = px(h);
    if h < GLYPH_ONLY {
        return hp * 1.5;
    }
    let tw = text::fixed(|| text::width(ctx, "NAM", word_style(h, Color32::WHITE)));
    hp * 0.42 + hp * 0.62 * 1.6 + hp * 0.24 + tw + hp * 0.42
}

fn word_style(h: f32, col: Color32) -> Style {
    let mut s = Style::new(h * 0.6, 750, col);
    s.track = 0.04;
    s
}

fn place(at: Pos2, align: Align2, size: egui::Vec2) -> Rect {
    let x = match align.x() {
        egui::Align::Min => at.x,
        egui::Align::Center => at.x - size.x / 2.0,
        egui::Align::Max => at.x - size.x,
    };
    let y = match align.y() {
        egui::Align::Min => at.y,
        egui::Align::Center => at.y - size.y / 2.0,
        egui::Align::Max => at.y - size.y,
    };
    Rect::from_min_size(pos2(x, y), size)
}

/// The pill's inside: the glyph (and the word) in `ink` within `r`.
/// `h`: the word's pill height in units (None: the glyph alone).
fn inside(p: &Painter, r: Rect, h: Option<f32>, ink: Color32) {
    let hp = r.height();
    let Some(h) = h else {
        glyph(p, r.center(), hp * 0.55, ink);
        return;
    };
    let gs = hp * 0.62;
    let gx = r.min.x + hp * 0.42 + gs * 0.8;
    glyph(p, pos2(gx, r.center().y), gs, ink);
    text::fixed(|| {
        text::draw(
            p,
            "NAM",
            pos2(gx + gs * 0.8 + hp * 0.24, r.center().y),
            Align2::LEFT_CENTER,
            word_style(h, ink),
            None,
        )
    });
}

/// The NAM badge on the app's own surfaces (a list row, a heading, a card): a 1 px violet outline, no fill, the glyph
/// and NAM in the theme's violet. `h` is its height in units; `at` is the point `align` names. Returns its box.
pub fn badge(p: &Painter, at: Pos2, align: Align2, h: f32) -> Rect {
    let size = vec2(badge_width(p.ctx(), h), px(h));
    let r = place(at, align, size);
    p.rect_stroke(
        r,
        r.height() / 2.0,
        Stroke::new(1.0, edge()),
        egui::StrokeKind::Inside,
    );
    inside(p, r, (h >= GLYPH_ONLY).then_some(h), ink());
    r
}

/// `badge`, filled faintly (hovered or selected).
pub fn badge_lit(p: &Painter, at: Pos2, align: Align2, h: f32) -> Rect {
    let size = vec2(badge_width(p.ctx(), h), px(h));
    let r = place(at, align, size);
    p.rect_filled(r, r.height() / 2.0, tint());
    badge(p, at, align, h)
}

/// The IR pill: the same shape, "IR" in the caption grey, no glyph, no violet. Returns its box.
pub fn ir_badge(p: &Painter, at: Pos2, align: Align2, h: f32) -> Rect {
    let th = theme::t();
    let st = word_style(h, th.caption);
    let tw = text::fixed(|| text::width(p.ctx(), "IR", st));
    let hp = px(h);
    let r = place(at, align, vec2(tw + hp * 0.9, hp));
    p.rect_stroke(
        r,
        hp / 2.0,
        Stroke::new(1.0, th.caption.gamma_multiply(0.7)),
        egui::StrokeKind::Inside,
    );
    if h >= GLYPH_ONLY * 0.8 {
        text::fixed(|| text::draw(p, "IR", r.center(), Align2::CENTER_CENTER, st, None));
    }
    r
}

/// The mark on a gear face (any skin, the silver plate, whatever the theme): a small dark plate with a lavender edge
/// and the glyph and NAM (or a grey IR) on it, so it reads on cream, black or brushed metal. `h` is in points here
/// (faces are drawn to their own size). Returns its box.
pub fn on_face(p: &Painter, at: Pos2, align: Align2, h: f32, ir: bool) -> Rect {
    let sc = crate::units::scale() as f32;
    let units = if sc > 0.0 { h / sc } else { h };
    // (a face's mark keeps its word down to 10 units: the faces' lettering has its own 8 px floor)
    let word = units >= FACE_GLYPH_ONLY;
    if ir && !word {
        // (an IR's pill with no room for its word would be an empty box: none)
        return place(at, align, vec2(0.0, h));
    }
    let w = if ir {
        h * 1.7
    } else if word {
        let tw =
            text::fixed(|| text::width(p.ctx(), "NAM", word_style(units.max(GLYPH_ONLY), Color32::WHITE)));
        h * (0.42 + 0.62 * 1.6 + 0.24 + 0.42) + tw
    } else {
        h * 1.5
    };
    let r = place(at, align, vec2(w, h));
    let plate = Color32::from_rgba_unmultiplied(0x16, 0x15, 0x1f, 225);
    p.rect_filled(
        r.translate(vec2(0.0, h * 0.06)),
        h / 2.0,
        Color32::from_black_alpha(60),
    );
    p.rect_filled(r, h / 2.0, plate);
    let (edge, ink) = if ir {
        (Color32::from_gray(150), Color32::from_gray(205))
    } else {
        (LAVENDER_LO, LAVENDER)
    };
    p.rect_stroke(
        r,
        h / 2.0,
        Stroke::new((h * 0.06).max(0.8), edge),
        egui::StrokeKind::Inside,
    );
    if ir {
        if word {
            text::fixed(|| {
                text::draw(
                    p,
                    "IR",
                    r.center(),
                    Align2::CENTER_CENTER,
                    word_style(units, ink),
                    None,
                )
            });
        }
    } else {
        inside(p, r, word.then_some(units.max(GLYPH_ONLY)), ink);
    }
    r
}

/// A 1 px violet line down a row's left edge (the first run's EXTRAS row for NAM).
pub fn hairline(p: &Painter, x: f32, y0: f32, y1: f32) {
    p.line_segment([pos2(x, y0), pos2(x, y1)], Stroke::new(px(2.0).max(1.0), edge()));
}

/// The soft edge of the NAM intro's card (and nothing else): violet at the left fading to a cool silver at the right,
/// `width` points, round corners `r`. Static.
pub fn hero_edge(p: &Painter, rect: Rect, r: f32, width: f32) {
    let dark = theme::is_dark();
    let a = if dark {
        LAVENDER.gamma_multiply(0.75)
    } else {
        VIOLET_INK.gamma_multiply(0.7)
    };
    let b = if dark {
        Color32::from_rgb(0xc9, 0xd3, 0xde).gamma_multiply(0.35)
    } else {
        Color32::from_rgb(0x8a, 0x96, 0xa3).gamma_multiply(0.45)
    };
    let rect = rect.shrink(width / 2.0);
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let pts = rounded_path(rect, r, 12);
    let n = pts.len();
    for i in 0..n {
        let (q0, q1) = (pts[i], pts[(i + 1) % n]);
        let f = (((q0.x + q1.x) / 2.0 - rect.min.x) / rect.width()).clamp(0.0, 1.0);
        p.line_segment([q0, q1], Stroke::new(width, lerp(a, b, f)));
    }
}

fn lerp(a: Color32, b: Color32, f: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// A rounded rectangle's outline as points, clockwise from the top left corner's end, `k` points a corner.
fn rounded_path(r: Rect, rad: f32, k: usize) -> Vec<Pos2> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let corners = [
        (pos2(r.max.x - rad, r.min.y + rad), -FRAC_PI_2),
        (pos2(r.max.x - rad, r.max.y - rad), 0.0),
        (pos2(r.min.x + rad, r.max.y - rad), FRAC_PI_2),
        (pos2(r.min.x + rad, r.min.y + rad), PI),
    ];
    let mut out = Vec::with_capacity(4 * (k + 1) + 8);
    for (c, a0) in corners {
        for i in 0..=k {
            let a = a0 + FRAC_PI_2 * i as f32 / k as f32;
            out.push(c + vec2(a.cos(), a.sin()) * rad);
        }
    }
    // (the straight edges between corners: split so the colour can change along the long ones)
    let mut fine = Vec::with_capacity(out.len() * 4);
    for i in 0..out.len() {
        let (a, b) = (out[i], out[(i + 1) % out.len()]);
        let steps = ((b - a).length() / 24.0).ceil().max(1.0) as usize;
        for s in 0..steps {
            fine.push(a + (b - a) * (s as f32 / steps as f32));
        }
    }
    fine
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{DAYLIGHT, GRAPHITE, MIDNIGHT};

    fn lum(c: Color32) -> f64 {
        let f = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn the_violet_reads_in_every_theme() {
        // the word on a transparent pill sits on the surface under it: 4.5:1 for small text (WCAG 1.4.3)
        for th in [MIDNIGHT, GRAPHITE, DAYLIGHT] {
            let ink = ink_for(th.name);
            for bg in [th.base, th.base_hi, th.base_lo] {
                assert!(
                    contrast(ink, bg) >= 4.5,
                    "{:?}: {:.2}",
                    th.name,
                    contrast(ink, bg)
                );
            }
        }
        // on a face's dark plate
        let plate = Color32::from_rgb(0x16, 0x15, 0x1f);
        assert!(contrast(LAVENDER, plate) >= 7.0);
    }

    #[test]
    fn the_violet_is_not_a_status_colour() {
        // reserved: far from the accent, hit, miss and warn in every theme (late is a blue, kept apart by the word
        // and glyph; the mark is never drawn beside a judgement)
        let d = |a: Color32, b: Color32| {
            let (ar, ag, ab) = (a.r() as f32, a.g() as f32, a.b() as f32);
            let (br, bg, bb) = (b.r() as f32, b.g() as f32, b.b() as f32);
            ((ar - br).powi(2) + (ag - bg).powi(2) + (ab - bb).powi(2)).sqrt()
        };
        for th in [MIDNIGHT, GRAPHITE, DAYLIGHT] {
            let ink = ink_for(th.name);
            for c in [th.accent, th.hit, th.miss, th.warn] {
                assert!(d(ink, c) > 90.0, "{:?}", th.name);
            }
        }
    }

    #[test]
    fn the_hero_edge_goes_all_the_way_round() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0));
        let pts = rounded_path(r, 20.0, 8);
        // closed and inside the box, with the long edges split finely
        assert!(pts.len() > 40);
        for q in &pts {
            assert!(r.expand(0.01).contains(*q), "{q:?}");
        }
        let longest = (0..pts.len())
            .map(|i| (pts[(i + 1) % pts.len()] - pts[i]).length())
            .fold(0.0f32, f32::max);
        assert!(longest <= 24.5, "{longest}");
    }
}
