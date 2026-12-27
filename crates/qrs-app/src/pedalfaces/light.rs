//! The light on the gear (P61, R2 A6 and A9): one soft disc, a 128 px texture tinted and stretched where it's needed, so
//! nothing is baked per size or per lamp. It's drawn at a low alpha, which the renderer dithers: no rings, no bands.
//! The light comes from the upper left on every unit.

use eframe::egui::epaint::Shadow;
use eframe::egui::{Color32, Painter, Pos2, Rect, TextureId, Vec2, pos2, vec2};
use qrs_ui::paint::{self, Store};
use qrs_ui::raster::Image;

/// How a soft disc falls off from its middle to its edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Soft {
    /// A lamp's: full behind the lamp itself, then (1 - r)^2 to nothing at `GLOW` times its radius.
    Lamp,
    /// A pool of light: a broad middle, no edge.
    Pool,
}

/// How far a lamp's glow reaches, in the lamp's radii.
const GLOW: f32 = 2.2;

impl Soft {
    /// The strength at `d` (0 the middle, 1 the edge).
    fn at(self, d: f32) -> f32 {
        let d = d.clamp(0.0, 1.0);
        match self {
            Soft::Lamp => {
                let r = ((d * GLOW - 1.0) / (GLOW - 1.0)).clamp(0.0, 1.0);
                (1.0 - r).powi(2)
            }
            Soft::Pool => (1.0 - d * d).powi(2),
        }
    }
}

/// The soft disc's texture.
fn disc(p: &Painter, kind: Soft) -> TextureId {
    const N: usize = 128;
    let (tex, _) = paint::texture(p.ctx(), Store::Small, super::key(("soft-disc", kind)), || {
        let mut im = Image::new(N, N);
        let c = (N as f32 - 1.0) * 0.5;
        for y in 0..N {
            for x in 0..N {
                let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt() / (c - 0.5);
                let a = (kind.at(d) * 255.0).round() as u8;
                im.rgba[(y * N + x) * 4..][..4].copy_from_slice(&[255, 255, 255, a]);
            }
        }
        im
    });
    crate::layoutcheck::soft(tex);
    tex
}

/// A soft disc stretched over `r` in `tint` (its alpha is the middle's).
fn soft(p: &Painter, r: Rect, kind: Soft, tint: Color32) {
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    p.image(disc(p, kind), r, uv, tint);
}

/// A pool of light in `tint` over `r`: a lit display, the light behind a grid.
pub(crate) fn pool(p: &Painter, r: Rect, tint: Color32) {
    soft(p, r, Soft::Pool, tint);
}

/// The glow round a lit lamp of radius `r` (its bezel's, the outside). On a light panel (`light`) the lamp's colour
/// darkens the paint, as red light on cream does: a pale wash of it looked pink.
pub(crate) fn lamp_glow(p: &Painter, c: Pos2, r: f32, colour: [u8; 3], light: bool) {
    let k = if light { [0.68, 0.45, 0.35] } else { [1.0; 3] };
    let m = |i: usize| (colour[i] as f32 * k[i]).round() as u8;
    let tint = Color32::from_rgba_unmultiplied(m(0), m(1), m(2), (0.42 * 255.0) as u8);
    soft(
        p,
        Rect::from_center_size(c, Vec2::splat(2.0 * GLOW * r)),
        Soft::Lamp,
        tint,
    );
}

/// The shadow a unit casts on what's behind it: down and to the right.
pub(crate) fn cast(p: &Painter, r: Rect, rad: f32) {
    let sh = Shadow {
        offset: [3, 5],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(if qrs_ui::theme::t().dark { 150 } else { 70 }),
    };
    p.add(sh.as_shape(r, rad));
}

/// Units that aren't a box: their shadow follows their outline (a box's showed as a dark block beside a sloping side).
pub(crate) fn shaped(id: &str) -> bool {
    matches!(
        id,
        "bender" | "octave_fuzz" | "round_fuzz" | "treble_boost" | "spring" | "wah"
    )
}

/// `cast` for a `shaped` unit whose picture fills `r`: its outline from `body` (the picture at a scale in px per
/// point), blurred. It's soft, so one small picture does for every size.
pub(crate) fn cast_shape(p: &Painter, r: Rect, id: &str, body: impl FnOnce(f32) -> Image) {
    // px: the picture's height, and the room round it for the blur (the same share of the height in points)
    const TALL: f32 = 112.0;
    const PAD: usize = 8;
    let k = super::key(("shape-shadow", id));
    let (tex, _) = paint::texture(p.ctx(), Store::Small, k, || {
        outline(&body(TALL / r.height()), PAD)
    });
    let pad = PAD as f32 / TALL * r.height();
    let a = if qrs_ui::theme::t().dark { 150 } else { 70 };
    p.image(
        tex,
        r.expand(pad).translate(vec2(3.0, 5.0)),
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        Color32::from_black_alpha(a),
    );
}

/// `im`'s alpha with `pad` px round it, blurred, as a white picture to tint.
fn outline(im: &Image, pad: usize) -> Image {
    let (w, h) = (im.w + 2 * pad, im.h + 2 * pad);
    let mut a = vec![0.0f32; w * h];
    for y in 0..im.h {
        for x in 0..im.w {
            a[(y + pad) * w + x + pad] = im.rgba[(y * im.w + x) * 4 + 3] as f32;
        }
    }
    // (two box blurs a way, each `R` px a side: never wider than the pad)
    const R: isize = 2;
    let blur = |a: &[f32], step: isize, along: &dyn Fn(usize) -> (isize, isize)| -> Vec<f32> {
        (0..a.len())
            .map(|i| {
                let (at, n) = along(i);
                let sum: f32 = (-R..=R)
                    .filter(|d| (0..n).contains(&(at + d)))
                    .map(|d| a[(i as isize + d * step) as usize])
                    .sum();
                sum / (2 * R + 1) as f32
            })
            .collect()
    };
    for _ in 0..2 {
        a = blur(&a, 1, &|i| ((i % w) as isize, w as isize));
        a = blur(&a, w as isize, &|i| ((i / w) as isize, h as isize));
    }
    let mut out = Image::new(w, h);
    for (p, v) in out.rgba.chunks_exact_mut(4).zip(a) {
        p.copy_from_slice(&[255, 255, 255, v.round() as u8]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shaped unit's shadow follows its outline: none where a trapezoid's box is empty, soft and whole at its edges.
    #[test]
    fn a_shaped_units_shadow_follows_its_outline() {
        let mut im = Image::new(40, 40);
        for y in 0..40 {
            for x in 20 - y / 2..20 + y / 2 {
                im.rgba[(y * 40 + x) * 4 + 3] = 255;
            }
        }
        let o = outline(&im, 8);
        let a = |x: usize, y: usize| o.rgba[((y + 8) * o.w + x + 8) * 4 + 3];
        assert_eq!((o.w, o.h), (56, 56));
        assert_eq!(a(2, 4), 0, "the empty corner of the box");
        assert_eq!(a(20, 25), 255);
        assert!((60..200).contains(&a(20, 39)), "soft at the foot");
        assert!(o.rgba[..o.w * 4].chunks(4).all(|p| p[3] == 0), "cut at the top");
    }

    /// The glow is one smooth falloff: it never steps up, never jumps, and is gone at its edge.
    #[test]
    fn the_glow_falls_smoothly_to_nothing() {
        for kind in [Soft::Lamp, Soft::Pool] {
            let v: Vec<f32> = (0..=200).map(|i| kind.at(i as f32 / 200.0)).collect();
            assert_eq!(v[0], 1.0);
            assert_eq!(v[200], 0.0);
            for w in v.windows(2) {
                assert!(w[1] <= w[0] && w[0] - w[1] < 0.03, "{kind:?}: {w:?}");
            }
        }
    }
}
