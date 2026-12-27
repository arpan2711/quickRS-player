//! Small still lifes in the app's own drawing (P61, D1033, D1046): record sleeves and the crate they stand in, the
//! library's covers fanned, the ruby play key, the guitar with its cable and what it's plugged into, the themes in
//! small. The first-time setup and the pages with no songs yet use them, and the results card for a song without
//! art. Objects, not chrome: the same colours in every theme. `still.rs` paints them. New code (no Python source).

use eframe::egui;
use egui::{Color32, Painter, Pos2, Rect, Vec2, pos2, vec2};
use qrs_audio::board::Block;
use qrs_ui::paint;
use qrs_ui::paint::Store;
use qrs_ui::raster;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::ThemeName;
use qrs_ui::units::px;

use crate::state::AppState;
use crate::still;

/// What a drawing in a row is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    /// A crate of records.
    Crate,
    /// Three of the library's covers, or three drawn sleeves with no songs yet.
    Covers,
    /// The transport's ruby key.
    PlayKey,
}

/// `thing` standing on `foot` (its middle), at most `size`.
pub fn thing(p: &Painter, st: &AppState, thing: Thing, foot: Pos2, size: Vec2) {
    let on_foot = |w: f32, h: f32| Rect::from_min_size(foot - vec2(w / 2.0, h), vec2(w, h));
    match thing {
        Thing::Crate => {
            let h = size.y.min(size.x / 1.3);
            crate_of_records(p, on_foot(h * 1.3, h));
        }
        Thing::Covers => {
            let h = size.y.min(size.x / 1.8);
            covers(p, st, on_foot(h * 1.8, h));
        }
        Thing::PlayKey => {
            use crate::player::transport_art::{Art, Glow, State};
            // (the stone is 65 points across in a canvas of 96)
            Art::shared(p.ctx()).gem(p, foot - vec2(0.0, px(33.0)), State::Normal, &Glow::default());
        }
    }
}

/// The setup's instrument with its neck over what it's plugged into, all on one cable, `w` wide with its foot at
/// `foot` (the left end): the thirds are the instrument's body, the box, and the app's meter.
pub fn scene(p: &Painter, foot: Pos2, w: f32, axe: still::Axe) {
    let ppp = p.pixels_per_point();
    let wp = (w * ppp).round().max(2.0);
    let key = paint::key_of(("still-scene", wp as u32, axe));
    let top = pos2(foot.x, foot.y - w * still::SCENE);
    picture(p, key, top, || still::scene(wp as u32, axe));
    crate::layoutcheck::art(p.ctx(), Rect::from_min_max(top, pos2(foot.x + w, foot.y)));
    let h = w * 0.112;
    let at = pos2(foot.x + w * 5.0 / 6.0 - h * 0.75, foot.y - h);
    crate::ampbutton::meter(p, Rect::from_min_size(at, vec2(h * 1.5, h)), 0.56);
}

/// A picture made once at the size it's shown (`key`), its upper left on the pixel nearest `at`.
fn picture(p: &Painter, key: u64, at: Pos2, make: impl FnOnce() -> Option<tiny_skia::Pixmap>) {
    let ppp = p.pixels_per_point();
    let (tex, size) = paint::texture(p.ctx(), Store::Face, key, || {
        make().map_or_else(|| raster::Image::new(1, 1), |pm| raster::from_pixmap(&pm))
    });
    paint::blit(
        p,
        tex,
        size,
        (at.x * ppp).round(),
        (at.y * ppp).round(),
        Color32::WHITE,
    );
}

/// An amp's head on its cab, filling `r`'s width from its foot up.
pub fn stack(p: &Painter, r: Rect) {
    let (Some(head), Some(cab)) = (Block::of("amp_crunch"), Block::of("cab_4x12")) else {
        return;
    };
    let (hs, cs) = (
        crate::pedalfaces::board_size(&head),
        crate::pedalfaces::board_size(&cab),
    );
    // both as wide as each other, as tall together as fits
    let w = r.width().min(r.height() / (hs.y / hs.x + cs.y / cs.x));
    let (hh, ch) = (w * hs.y / hs.x, w * cs.y / cs.x);
    let x = r.center().x - w / 2.0;
    let cab_r = Rect::from_min_size(pos2(x, r.max.y - ch), vec2(w, ch));
    crate::pedalfaces::miniature(p, cab_r, &cab, 0.0);
    crate::pedalfaces::miniature(
        p,
        Rect::from_min_size(pos2(x, cab_r.min.y - hh), vec2(w, hh)),
        &head,
        0.0,
    );
}

/// The three covers, the middle one in front and larger. The songs' own (the first with art, as the library sorts
/// them); a drawn sleeve where there's none.
fn covers(p: &Painter, st: &AppState, r: Rect) {
    let h = r.height();
    let side = h * 0.80;
    let foot = r.max.y;
    let at = |cx: f32, s: f32| Rect::from_min_size(pos2(cx - s / 2.0, foot - s), Vec2::splat(s));
    let slots = [
        at(r.min.x + side / 2.0, side),
        at(r.max.x - side / 2.0, side),
        at(r.center().x, h),
    ];
    let n = st.groups.len();
    for (k, s) in slots.into_iter().enumerate() {
        shadow(p, s);
        // (three from across the library, not three of one record)
        let shown = n >= 3 && {
            let e = st.song(k * (n - 1) / 2);
            crate::covers::draw(
                p,
                &st.covers,
                e,
                (s.width() * p.pixels_per_point()) as f64,
                s,
                4.0,
                false,
            )
        };
        if !shown {
            sleeve(p, s, k);
        }
    }
}

fn shadow(p: &Painter, r: Rect) {
    let sh = egui::epaint::Shadow {
        offset: [0, 2],
        blur: 8,
        spread: 0,
        color: Color32::from_black_alpha(90),
    };
    p.add(sh.as_shape(r, 3.0));
}

/// An invented record's sleeve filling `r` (one of `still::COVERS`), its shadow round it.
pub fn sleeve(p: &Painter, r: Rect, k: usize) {
    let side = (r.width() * p.pixels_per_point()).round().max(2.0) as u32;
    let key = paint::key_of(("still-sleeve", side, k % still::COVERS));
    let at = r.min - Vec2::splat(r.width() * still::SLEEVE_PAD);
    picture(p, key, at, || still::sleeve(side, k));
}

/// A walnut crate with records standing in it, filling `r` (`still::CRATE` wide for its height).
pub fn crate_of_records(p: &Painter, r: Rect) {
    let h = (r.height() * p.pixels_per_point()).round().max(2.0) as u32;
    let key = paint::key_of(("still-crate", h));
    picture(p, key, r.min, || still::crate_of_records(h));
}

/// Home in small, in `name`'s own colours, filling `r`: the sidebar with the pick, a song's card with its key, a row
/// of sleeves. Drawn at the size it's shown, so no word is cut or blurred (D1049; it was a cropped screenshot).
pub fn theme_mini(p: &Painter, r: Rect, name: ThemeName) {
    let th = name.palette();
    crate::layoutcheck::art(p.ctx(), r);
    // (320 x 176 units)
    let u = r.width() / 320.0;
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(r.min + vec2(x, y) * u, vec2(w, h) * u);
    paint::rrect(p, r, 9.0 * u, th.base);
    // a line of words too small to read, as a rule
    let rule = |x: f32, y: f32, w: f32, h: f32, c: Color32| paint::rrect(p, at(x, y, w, h), h * u / 2.0, c);
    // (a word under 8 px, the least text there is, is a rule too)
    let words = |x: f32, y: f32, s: &str, size: f32, w: u16, c: Color32| {
        if size * u * p.pixels_per_point() < 8.0 {
            let wide = s.len() as f32 * size * 0.5;
            return rule(x, y - size * 0.17, wide, size * 0.34, c);
        }
        text::fixed(|| {
            text::draw(
                p,
                s,
                r.min + vec2(x, y) * u,
                egui::Align2::LEFT_CENTER,
                Style::new(size * u, w, c),
                None,
            )
        });
    };
    // the sidebar
    paint::rrect(p, at(7.0, 7.0, 74.0, 162.0), 7.0 * u, th.screen);
    let pick = at(13.0, 13.0, 15.0, 15.0);
    if let Some(tex) = crate::picks::pick(p.ctx(), if th.dark { "pick-gold" } else { "pick-graphite" }) {
        paint::image(p, tex, pick, Color32::WHITE);
    }
    words(32.0, 20.5, "quickRS", 11.5, 800, th.text);
    paint::rrect(p, at(12.0, 35.0, 64.0, 15.0), 4.0 * u, th.card);
    p.circle_filled(at(17.0, 40.5, 4.0, 4.0).center(), 2.0 * u, th.accent);
    words(26.0, 42.7, "Home", 10.4, 800, th.accent_ink);
    for (i, w) in [34.0, 28.0, 38.0, 31.0, 26.0, 35.0, 24.0].into_iter().enumerate() {
        let y = 58.0 + 15.0 * i as f32;
        rule(17.0, y, 4.0, 4.0, th.tick);
        rule(27.0, y, w, 4.0, th.text_3.gamma_multiply(0.62));
    }
    // the song to carry on with
    paint::rrect(p, at(89.0, 7.0, 224.0, 92.0), 8.0 * u, th.card);
    sleeve(p, at(97.0, 15.0, 76.0, 76.0), 0);
    rule(183.0, 21.0, 34.0, 3.6, th.caption);
    words(182.5, 38.0, "Low Sun", 23.0, 800, th.text);
    rule(183.0, 53.0, 70.0, 4.0, th.text_2.gamma_multiply(0.8));
    let key = at(183.0, 68.0, 56.0, 20.0);
    if th.dark {
        paint::rrect(p, key, 5.0 * u, raster::mix(th.card, th.accent, 0.34));
        p.rect_stroke(
            key,
            5.0 * u,
            egui::Stroke::new((0.9 * u).max(1.0 / p.pixels_per_point()), th.accent),
            egui::StrokeKind::Inside,
        );
    } else {
        paint::rrect_shade(p, key, 5.0 * u, th.accent_hi, th.accent_lo);
    }
    let kc = if th.dark { th.accent_hi } else { th.on_accent };
    let t0 = at(191.0, 74.0, 8.0, 8.0);
    p.add(egui::Shape::convex_polygon(
        vec![t0.left_top(), pos2(t0.max.x, t0.center().y), t0.left_bottom()],
        kc,
        egui::Stroke::NONE,
    ));
    words(203.0, 78.0, "Play", 12.0, 800, kc);
    paint::rrect(p, at(245.0, 68.0, 42.0, 20.0), 5.0 * u, th.screen);
    rule(253.0, 76.2, 26.0, 3.6, th.text_2.gamma_multiply(0.8));
    // the shelf
    rule(90.0, 108.0, 46.0, 5.0, th.text_2);
    for i in 0..4 {
        let x = 90.0 + 57.0 * i as f32;
        sleeve(p, at(x, 119.0, 40.0, 40.0), i + 1);
    }
}

/// How wide a theme's small Home is for its height.
pub const MINI: f32 = 320.0 / 176.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// The themes' small Homes draw at every window's scale (at 980x574 and 1366x768 their words' size came out
    /// infinite and stopped the app, P61).
    #[test]
    fn the_theme_pictures_draw_at_every_scale() {
        for scale in [0.7f64, 0.94, 1.0, 1.31, 2.2] {
            let ctx = egui::Context::default();
            text::install(&ctx);
            ctx.set_zoom_factor(scale as f32);
            qrs_ui::units::with_scale(scale, || {
                for w in [90.0f32, 240.0, 330.0] {
                    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                        let r = Rect::from_min_size(egui::Pos2::ZERO, vec2(w, w / MINI));
                        for name in ThemeName::ALL {
                            theme_mini(ui.painter(), r, name);
                        }
                    });
                    out.textures_delta.clear();
                }
            });
        }
    }
}
