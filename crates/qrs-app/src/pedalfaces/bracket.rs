//! The bracket that carries a unit's added knobs (P37.13, P61 R2 A5): a small plate of folded steel bolted to the unit's
//! side (or under it where there's no width), only as big as its knobs, "ADDED" stamped in it. Its art is baked once per
//! size and the same in every theme; the knobs and their names are live.

use eframe::egui::{Align2, Color32, Painter, Pos2, Rect, Vec2, pos2, vec2};
use qrs_audio::board::{Block, catalog};
use qrs_ui::knobs::{self, KnobStyle, Scale};
use qrs_ui::paint::{self, Store};

use super::amps::{Cv, vnoise};
use super::{Hot, Layout, Lettering, lettering, names};

// The bracket at a face's own size (points, a pedal 190 to 200 tall).
/// A knob across, and the plate's margin beside it.
/// (P61 R4: 30, in bright steel, it was larger and brighter than the pedal's own)
const KNOB: f32 = 21.0;
const SIDE: f32 = 15.0;
/// The knobs' pitch, across and down.
const PITCH: (f32, f32) = (45.0, 38.0);
/// The plate over the first knob (the stamp's place) and under the last name.
const HEAD: f32 = 14.0;
const FOOT: f32 = 4.0;
/// Between the unit's box and the plate, where the bracket's tongue shows.
const GAP: f32 = 9.0;

/// Where a unit's bracket goes: the face's box, the plate, the scale.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bracket {
    pub face: Rect,
    pub plate: Rect,
    pub k: f32,
    cols: usize,
    /// Bolted to the unit's right side, else under it.
    beside: bool,
}

fn cols(n: usize, h: f32) -> usize {
    let rows_fit = (((h - HEAD - FOOT) / PITCH.1).floor() as usize).max(1);
    n.div_ceil(rows_fit).max(1)
}

fn plate_size(n: usize, cols: usize) -> Vec2 {
    vec2(
        KNOB + 2.0 * SIDE + (cols - 1) as f32 * PITCH.0,
        HEAD + FOOT + n.div_ceil(cols) as f32 * PITCH.1,
    )
}

/// The width `n` added knobs take beside a face `h` high (at its own size).
pub(crate) fn width(n: usize, h: f32) -> f32 {
    GAP + plate_size(n, cols(n, h)).x + 1.0
}

/// The face (its own size `own`) and the bracket for `n` knobs in `r`: beside it when `r` is wide enough, else under.
pub(crate) fn place(own: Vec2, r: Rect, n: usize) -> Bracket {
    let k = r.height() / own.y;
    let c = cols(n, own.y);
    let w = width(n, own.y) * k;
    if r.width() >= (own.x * k + w) * 0.97 {
        // (its top at the unit's shoulder; a unit lower than its bracket carries it at its middle, a little smaller)
        let sz = plate_size(n, c);
        let q = (own.y / sz.y).min(1.0);
        let sz = sz * k * q;
        let top = (r.min.y + 10.0 * k).min(r.center().y - sz.y * 0.5).max(r.min.y);
        return Bracket {
            face: Rect::from_min_max(r.min, pos2(r.max.x - w, r.max.y)),
            plate: Rect::from_min_size(pos2(r.max.x - k - sz.x, top), sz),
            k: k * q,
            cols: c,
            beside: true,
        };
    }
    let sz = plate_size(n, n.max(1));
    let k = (r.height() / (own.y + sz.y + GAP)).min(r.width() / sz.x);
    Bracket {
        face: Rect::from_min_max(r.min, pos2(r.max.x, r.max.y - (sz.y + GAP) * k)),
        plate: Rect::from_min_size(pos2(r.center().x - sz.x * k * 0.5, r.max.y - sz.y * k), sz * k),
        k,
        cols: n.max(1),
        beside: false,
    }
}

impl Bracket {
    /// Each knob's (centre, diameter).
    pub(crate) fn cells(&self, n: usize) -> Vec<(Pos2, f32)> {
        let k = self.k;
        (0..n)
            .map(|j| {
                let (cx, cy) = ((j % self.cols) as f32, (j / self.cols) as f32);
                let at = vec2(
                    SIDE + KNOB * 0.5 + PITCH.0 * cx,
                    HEAD + KNOB * 0.5 + 1.0 + PITCH.1 * cy,
                );
                (self.plate.min + at * k, KNOB * k)
            })
            .collect()
    }

    /// The tongue from the plate to behind the unit's body.
    fn tongue(&self, body: Rect) -> Rect {
        let (k, q) = (self.k, self.plate);
        if self.beside {
            // (low on the plate, clear of a pedal's jack at its shoulder)
            let y = q.max.y - 15.0 * k;
            Rect::from_min_max(
                pos2((body.max.x - 5.0 * k).min(q.min.x), y - 9.0 * k),
                pos2(q.min.x + 3.0 * k, y + 9.0 * k),
            )
        } else {
            Rect::from_min_max(
                pos2(q.center().x - 14.0 * k, (body.max.y - 4.0 * k).min(q.min.y)),
                pos2(q.center().x + 14.0 * k, q.min.y + 3.0 * k),
            )
        }
    }
}

/// A plate of dark brushed steel with a screw in each corner, `k` its scale; light from the upper left.
pub(super) fn steel(cv: &mut Cv, plate: Rect, k: f32) {
    let px = 1.0 / cv.s;
    let rad = 4.0 * k;
    cv.rr(plate, rad, 0x0a0b0c, 1.0);
    let q = plate.shrink(px);
    let (w, h) = (q.width(), q.height());
    cv.pattern(q, rad - px, |x, y| {
        let t = (0.35 * x / w + 0.65 * y / h).clamp(0.0, 1.0);
        let grain = (vnoise(x / (9.0 * k), y / (0.42 * k), 5) - 0.5) * 0.028
            + (vnoise(x / (2.2 * k), y / (0.3 * k), 9) - 0.5) * 0.014;
        let m = |a: f32, b: f32| (a + (b - a) * t) / 255.0 + grain;
        [m(66.0, 40.0), m(68.0, 42.0), m(72.0, 45.0), 1.0]
    });
    // its edges: lit along the top and the left, dark at the bottom
    let e = px * 0.5;
    let (l, r, t, b) = (q.min.x, q.max.x, q.min.y, q.max.y);
    for (a, z, c, al) in [
        (pos2(l + rad, t + e), pos2(r - rad, t + e), 0xffffff, 0.34),
        (pos2(l + e, t + rad), pos2(l + e, b - rad), 0xffffff, 0.16),
        (pos2(l + rad, b - e), pos2(r - rad, b - e), 0x000000, 0.4),
    ] {
        cv.seg(a, z, px, c, al);
    }
    let i = 5.6 * k;
    for c in [
        pos2(l + i, t + i),
        pos2(r - i, t + i),
        pos2(l + i, b - i),
        pos2(r - i, b - i),
    ] {
        cv.disc(c, 2.1 * k, 0x000000, 0.28);
        cv.screw(c, 1.5 * k);
    }
}

/// The bracket's art over `area`: the tongue, the plate, its screws.
fn art(area: Rect, plate: Rect, tongue: Rect, k: f32, beside: bool, ppp: f32) -> qrs_ui::raster::Image {
    let Some(mut cv) = Cv::new(area, ppp) else {
        return qrs_ui::raster::Image::new(1, 1);
    };
    let px = 1.0 / ppp;
    // the tongue: a step back, so it's in the plate's shade
    cv.rr(tongue.expand(px), 1.0 * k, 0x0c0d0f, 0.9);
    cv.rr_v(
        tongue,
        1.0 * k,
        &[(0.0, 0x5c5f65, 1.0), (0.1, 0x3e4044, 1.0), (1.0, 0x26282b, 1.0)],
    );
    let (fold, a, b) = if beside {
        let f = Rect::from_min_max(
            pos2(plate.min.x - 5.0 * k, tongue.min.y),
            pos2(plate.min.x, tongue.max.y),
        );
        (f, f.left_center(), f.right_center())
    } else {
        let f = Rect::from_min_max(
            pos2(tongue.min.x, plate.min.y - 5.0 * k),
            pos2(tongue.max.x, plate.min.y),
        );
        (f, f.center_top(), f.center_bottom())
    };
    cv.rr_grad(fold, 0.0, a, b, &[(0.0, 0, 0.0), (1.0, 0, 0.6)]);
    steel(&mut cv, plate, k);
    cv.image()
}

/// The bracket and its knobs, under the unit's own body (`body`: its enclosure), so the tongue runs in behind it.
pub(super) fn draw(p: &Painter, br: &Bracket, body: Rect, b: &Block, l: &Layout, hot: Hot) {
    let (plate, k) = (br.plate, br.k);
    let ppp = p.pixels_per_point();
    let tongue = br.tongue(body);
    // (whole pixels, so the picture isn't resampled)
    let u = plate.union(tongue).expand(1.0 / ppp);
    let area = Rect::from_min_max(
        pos2((u.min.x * ppp).floor() / ppp, (u.min.y * ppp).floor() / ppp),
        pos2((u.max.x * ppp).ceil() / ppp, (u.max.y * ppp).ceil() / ppp),
    );
    let key = super::key((
        "added-bracket",
        (area.width() * ppp).round() as i32,
        (area.height() * ppp).round() as i32,
        (plate.width() * ppp) as i32,
        (tongue.width() * ppp) as i32,
    ));
    let (tex, _) = paint::texture(p.ctx(), Store::Face, key, || {
        art(area, plate, tongue, k, br.beside, ppp)
    });
    p.image(
        tex,
        area,
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    let def = b.def();
    // (P61 R3: quieter than the pedal's own names: 12 px capitals at 1080, 9 in a small window, the stamp less again)
    let px = |v: f32| v / ppp / names::CAP;
    let size = (6.7 * k).max(px(9.0));
    let stamp = (5.0 * k).max(px(7.0));
    // (P37.6c, D140: our additions say so; P61: on every bracket, Graphite Echo's had no title. Where some of its knobs
    // are the real unit's too, a "+" is on each that isn't)
    let all = l
        .extra
        .iter()
        .all(|e| catalog::is_added(def.id, def.knobs[e.0].key));
    // pressed into the steel and filled with paint: its upper edge in shade
    let at = pos2(plate.center().x, plate.min.y + 7.6 * k);
    let off = (0.35 * k).max(1.0 / ppp);
    for (o, c) in [
        (vec2(-off * 0.5, -off), Color32::from_black_alpha(200)),
        (Vec2::ZERO, Color32::from_rgb(0x9a, 0x98, 0x92)),
    ] {
        lettering(
            p,
            "ADDED",
            at + o,
            Align2::CENTER_CENTER,
            stamp,
            c,
            plate.width() - 18.0 * k,
            Lettering::Condensed,
            true,
        );
    }
    for &(i, c, d) in &l.extra {
        let kd = def.knobs[i];
        knobs::knob(
            p,
            c,
            d,
            kd.to_u(b.v[i]),
            Scale {
                ticks: false,
                ..Default::default()
            },
            Some(KnobStyle::Pedal),
        );
        let shown = hot.active == Some(i) || hot.hover == Some(i);
        let value = kd.text(b.v[i]);
        lettering(
            p,
            if shown { &value } else { kd.label },
            pos2(c.x, c.y + d * 0.5 + 2.8 * k + size * 0.4),
            Align2::CENTER_CENTER,
            if shown { size * 1.15 } else { size },
            if shown {
                Color32::WHITE
            } else {
                Color32::from_rgb(0xc2, 0xbf, 0xb6)
            },
            PITCH.0 * k - 3.0 * k,
            Lettering::Condensed,
            true,
        );
        if !all && catalog::is_added(def.id, kd.key) {
            super::plus_tab(p, c + vec2(d * 0.5, -d * 0.5), d);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The plate is as big as its knobs need and no more, beside the unit, every knob on it.
    #[test]
    fn the_bracket_is_sized_to_its_knobs() {
        let own = vec2(130.0, 190.0);
        for n in 1..=6 {
            let w = own.x + width(n, own.y);
            for s in [0.8, 1.3, 2.4] {
                let r = Rect::from_min_size(pos2(5.0, 7.0), vec2(w, own.y) * s);
                let b = place(own, r, n);
                assert!(b.beside && r.expand(0.5).contains_rect(b.plate), "{n} at {s}");
                assert!(b.plate.min.x > b.face.max.x);
                for (c, d) in b.cells(n) {
                    let knob = Rect::from_center_size(c, vec2(d, d));
                    assert!(b.plate.shrink(d * 0.3).contains_rect(knob), "{n} at {s}: {c:?}");
                }
            }
        }
        // one knob: about a third of the pedal, not the slab it was
        let r = Rect::from_min_size(Pos2::ZERO, vec2(own.x + width(1, own.y), own.y));
        assert!(place(own, r, 1).plate.height() < own.y * 0.4);
        // no width: under the face
        let b = place(own, Rect::from_min_size(Pos2::ZERO, own), 2);
        assert!(!b.beside && b.plate.min.y > b.face.max.y);
    }
}
