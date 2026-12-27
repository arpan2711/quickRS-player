//! The microphone in front of a cabinet's speaker (P41, P61 R2 redraw 3): a dynamic, a ribbon or a condenser on a boom
//! arm from a low stand at the lower right. Each mic is shaded per pixel once per size (metal, mesh, light from the upper
//! left) and moved as a picture, so sliding it or pulling it back draws nothing anew.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};
use qrs_ui::paint::{self, Store};
use qrs_ui::raster::Image;

use super::amps::{c32, ca};

/// The mic's picture around its capsule, in its own units (a dynamic's grille is 14 across the radius).
const BOX: Rect = Rect {
    min: Pos2::new(-46.0, -80.0),
    max: Pos2::new(134.0, 100.0),
};

/// The dynamic's slope, down to the right.
const SLOPE: f32 = 36.0;

/// Where the boom holds each mic (its units, from the capsule).
fn mount(kind: usize) -> Vec2 {
    let (sn, cs) = SLOPE.to_radians().sin_cos();
    match kind {
        0 => vec2(cs, sn) * 90.0,
        1 => vec2(0.0, 72.0),
        _ => vec2(27.0, 32.0),
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The light on a surface facing `n`: (diffuse, highlight).
fn lit(n: [f32; 3], sharp: f32) -> (f32, f32) {
    const L: [f32; 3] = [-0.50, -0.58, 0.643];
    // (halfway between the light and the eye)
    const H: [f32; 3] = [-0.276, -0.320, 0.906];
    (dot(n, L).max(0.0), dot(n, H).max(0.0).powf(sharp))
}

fn grey(v: f32, warm: f32) -> [f32; 3] {
    [v * (1.0 + warm), v, v * (1.0 - warm)]
}

/// A round bar's shade: `t` across it (-1..1), `side` the way across it points.
fn bar(t: f32, side: Vec2, base: f32, gloss: f32, sharp: f32, warm: f32) -> [f32; 3] {
    let t = t.clamp(-1.0, 1.0);
    let n = [side.x * t, side.y * t, (1.0 - t * t).sqrt()];
    let (d, s) = lit(n, sharp);
    grey(base * (0.22 + 0.95 * d) + gloss * s, warm)
}

/// Woven wire on a ball: `n` its facing, `w` the wires' pitch.
fn mesh(n: [f32; 3], along: Vec2, r: f32, w: f32) -> [f32; 3] {
    let a = (n[0] * along.x + n[1] * along.y).asin() * r;
    let b = (-n[0] * along.y + n[1] * along.x).asin() * r;
    let wire = |v: f32| ((v / w).rem_euclid(1.0) - 0.5).abs() * 2.0;
    let (p, q) = (wire(a + b), wire(a - b));
    let hole = ((1.0 - p.max(q)) * 3.2).clamp(0.0, 1.0);
    let (d, s) = lit(n, 14.0);
    grey((0.62 * (0.2 + 0.95 * d) + 0.55 * s) * (1.0 - 0.72 * hole), 0.0)
}

/// The colour of mic `kind` at (x, y), if it's there. `w` is the finest mesh the picture can hold.
fn at(kind: usize, x: f32, y: f32, w: f32) -> Option<[f32; 3]> {
    match kind {
        0 => {
            let (sn, cs) = SLOPE.to_radians().sin_cos();
            let (ax, side) = (vec2(cs, sn), vec2(-sn, cs));
            let (a, b) = (x * cs + y * sn, -x * sn + y * cs);
            let r = 14.0;
            if x * x + y * y < r * r {
                let n = [x / r, y / r, (1.0 - (x * x + y * y) / (r * r)).sqrt()];
                // (the band round a stage mic's ball)
                if (3.6..6.6).contains(&a) {
                    let (d, s) = lit(n, 10.0);
                    return Some(grey(0.5 * (0.25 + d) + 0.7 * s, 0.0));
                }
                return Some(mesh(n, ax, r, w));
            }
            let part = |a0: f32, a1: f32, h0: f32, h1: f32| {
                let h = h0 + (h1 - h0) * ((a - a0) / (a1 - a0)).clamp(0.0, 1.0);
                ((a0..a1).contains(&a) && b.abs() < h).then_some(b / h)
            };
            if let Some(t) = part(9.0, 16.0, 11.6, 11.2) {
                return Some(bar(t, side, 0.34, 0.5, 24.0, 0.0));
            }
            if let Some(t) = part(16.0, 17.4, 10.2, 10.2) {
                return Some(bar(t, side, 0.05, 0.0, 8.0, 0.0));
            }
            if let Some(t) = part(17.4, 112.0, 10.8, 7.4) {
                // (its edges a little lighter, or it's lost before a black cabinet)
                let rim = 0.26 * t.abs().powi(6);
                return Some(bar(t, side, 0.30, 0.42, 16.0, 0.02).map(|v| v + rim));
            }
            if let Some(t) = part(112.0, 116.0, 7.6, 7.6) {
                return Some(bar(t, side, 0.62, 0.5, 20.0, 0.0));
            }
            part(116.0, 126.0, 6.4, 6.4).map(|t| bar(t, side, 0.10, 0.25, 12.0, 0.0))
        }
        1 => {
            let side = vec2(1.0, 0.0);
            let h = 11.5;
            // a slim body with round ends
            let over = (-(y + 53.0)).max(y - 54.0).max(0.0);
            if over < h && x.abs() < (h * h - over * over).sqrt() {
                let q = (x.abs() - 5.6).max((y + 14.0).abs() - 37.0);
                if q < 0.0 {
                    // its window: louvres over the ribbon
                    let p = w.max(3.4);
                    let f = (y / p).rem_euclid(1.0);
                    let v = if f < 0.42 { 0.40 } else { 0.07 };
                    return Some(bar(x / h, side, v, v * 0.4, 14.0, 0.0));
                }
                if q < 1.1 {
                    return Some(grey(0.16, 0.0));
                }
                return Some(bar(x / h, side, 0.62, 0.42, 26.0, 0.03));
            }
            ((54.0..70.0).contains(&y) && x.abs() < 7.5).then(|| bar(x / 7.5, side, 0.13, 0.25, 12.0, 0.0))
        }
        _ => {
            let side = vec2(1.0, 0.0);
            // the near half of the shock mount's hoop, before the body
            let hoop = |y0: f32| {
                let e = ((x / 27.0).powi(2) + ((y - y0) / 9.0).powi(2)).sqrt();
                ((e - 1.0).abs() < 0.13 && (y > y0 || x.abs() > 15.0)).then_some((e - 1.0) / 0.13)
            };
            for y0 in [18.0, 46.0] {
                if let Some(t) = hoop(y0) {
                    return Some(bar(t, vec2(0.0, 1.0), 0.13, 0.35, 10.0, 0.0));
                }
            }
            if x.abs() < 17.4 && (-8.0..-2.5).contains(&y) {
                return Some(bar(x / 17.4, side, 0.55, 0.45, 24.0, 0.03));
            }
            if (-66.0..-8.0).contains(&y) {
                let h = 16.0;
                let over = (-(y + 53.0)).max(0.0) / 13.0;
                let hw = h * (1.0 - over * over).max(0.0).sqrt().max(0.35);
                if x.abs() < hw && over < 1.0 {
                    let t = x / h;
                    let n = [
                        t,
                        -over * 0.6,
                        (1.0 - t * t - over * over * 0.36).max(0.04).sqrt(),
                    ];
                    // (the frame across the basket)
                    if (y + 38.0).abs() < 1.3 || hw - x.abs() < 1.6 {
                        let (d, s) = lit(n, 14.0);
                        return Some(grey(0.6 * (0.25 + d) + 0.5 * s, 0.03));
                    }
                    return Some(mesh(n, vec2(0.8, 0.6), h, w));
                }
            }
            (x.abs() < 15.0 && (-2.5..76.0).contains(&y)).then(|| bar(x / 15.0, side, 0.58, 0.34, 22.0, 0.03))
        }
    }
}

/// The mic (or its soft `shadow`) at `px` pixels a unit.
fn art(kind: usize, px: f32, shadow: bool) -> Image {
    let (w, h) = (
        (BOX.width() * px).round().max(1.0) as usize,
        (BOX.height() * px).round().max(1.0) as usize,
    );
    let mut im = Image::new(w, h);
    let pitch = 2.7f32.max(3.4 / px);
    const N: usize = 3;
    for y in 0..h {
        for x in 0..w {
            let (mut c, mut n) = ([0.0f32; 3], 0.0f32);
            for k in 0..N * N {
                let sx = (x as f32 + ((k % N) as f32 + 0.5) / N as f32) / px + BOX.min.x;
                let sy = (y as f32 + ((k / N) as f32 + 0.5) / N as f32) / px + BOX.min.y;
                if let Some(q) = at(kind, sx, sy, pitch) {
                    for i in 0..3 {
                        c[i] += q[i].clamp(0.0, 1.0);
                    }
                    n += 1.0;
                }
            }
            if n > 0.0 {
                let v = c.map(|v| (v / n * 255.0).round() as u8);
                let a = (n / (N * N) as f32 * 255.0).round() as u8;
                im.rgba[(y * w + x) * 4..][..4].copy_from_slice(&[v[0], v[1], v[2], a]);
            }
        }
    }
    if !shadow {
        return im;
    }
    // three box blurs, near enough a gaussian
    let mut a: Vec<f32> = im.rgba.chunks_exact(4).map(|p| p[3] as f32).collect();
    let r = (3.4 * px).round().max(1.0) as isize;
    let line = |a: &mut [f32], start: usize, step: usize, n: usize| {
        let src: Vec<f32> = (0..n).map(|i| a[start + i * step]).collect();
        let get = |i: isize| {
            if (0..n as isize).contains(&i) {
                src[i as usize]
            } else {
                0.0
            }
        };
        let mut sum: f32 = (-r..=r).map(get).sum();
        for i in 0..n {
            a[start + i * step] = sum / (2 * r + 1) as f32;
            sum += get(i as isize + r + 1) - get(i as isize - r);
        }
    };
    for _ in 0..3 {
        for y in 0..h {
            line(&mut a, y * w, 1, w);
        }
        for x in 0..w {
            line(&mut a, x, w, h);
        }
    }
    for (p, v) in im.rgba.chunks_exact_mut(4).zip(a) {
        p.copy_from_slice(&[0, 0, 0, v.round() as u8]);
    }
    im
}

/// The mic of `kind` with its capsule at `m`: `s0` points a unit when it's close, `far` 0..1 how far it's pulled back
/// (smaller, its shadow further off and fainter). It's on a low stand: a cast foot on the floor at `foot`, a pole
/// `tall`, the arm from its top; `cab` is what the shadow falls on.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw(p: &Painter, m: Pos2, kind: usize, s0: f32, far: f32, foot: Pos2, tall: f32, cab: Rect) {
    let end = foot - vec2(0.0, tall);
    let ppp = p.pixels_per_point();
    let s = s0 * (1.0 - 0.3 * far);
    // (baked in steps of a size: a window's resize doesn't bake at every pixel)
    let px = ((s0 * ppp * 16.0).ceil() / 16.0).clamp(0.1, 6.0);
    let tex = |shadow: bool| {
        let k = super::key(("cab-mic", kind, (px * 16.0) as i32, shadow));
        // (the shadow is a blur: half the pixels, a quarter of the work)
        let px = if shadow { px * 0.5 } else { px };
        paint::texture(p.ctx(), Store::Face, k, || art(kind, px, shadow)).0
    };
    let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    let place = |c: Pos2| Rect::from_min_max(c + BOX.min.to_vec2() * s, c + BOX.max.to_vec2() * s);
    let joint = m + mount(kind) * s;
    let w = 6.6 * s;
    let away = (end - joint).normalized();
    // the clutch, where the thin tube slides into the thick one
    let len = (end - joint).length();
    let clutch = joint + away * (len * 0.42).min(70.0 * s);
    // the shadows on the cloth, down and to the right
    let sh = p.with_clip_rect(p.clip_rect().intersect(cab));
    let off = Vec2::splat((7.0 + 15.0 * far) * s0);
    for (k, a) in [(2.4, 20), (1.7, 34), (1.0, 48)] {
        let st = Stroke::new(w * k, Color32::from_black_alpha(a));
        sh.line_segment([joint + off, end + off], st);
        sh.line_segment([end + off, foot + off], st);
    }
    let a = (0.62 - 0.2 * far) * 255.0;
    sh.image(
        tex(true),
        place(m + off),
        whole,
        Color32::from_black_alpha(a as u8),
    );
    stand(p, foot, end, s0, w);
    // the arm: its highlight along its top left
    let mut n = vec2(away.y, -away.x);
    if n.x + n.y > 0.0 {
        n = -n;
    }
    for (a, b, w) in [(joint, clutch, w * 0.72), (clutch, end, w)] {
        p.line_segment([a, b], Stroke::new(w + 1.0 / ppp, c32(0x08090a)));
        p.line_segment([a, b], Stroke::new(w * 0.86, c32(0x24262a)));
        p.line_segment(
            [a + n * w * 0.12, b + n * w * 0.12],
            Stroke::new(w * 0.42, c32(0x3f4349)),
        );
        p.line_segment(
            [a + n * w * 0.24, b + n * w * 0.24],
            Stroke::new(w * 0.15, ca(0xffffff, 0.62)),
        );
    }
    let q = away * w * 0.8;
    p.line_segment([clutch - q, clutch + q], Stroke::new(w * 1.5, c32(0x0c0d0f)));
    p.line_segment(
        [clutch - q + n * w * 0.42, clutch + q + n * w * 0.42],
        Stroke::new(w * 0.2, ca(0xffffff, 0.34)),
    );
    clip(p, end, w * 1.15);
    // the mic in its clip
    if kind != 0 {
        clip(p, joint, w);
    }
    p.image(tex(false), place(m), whole, Color32::WHITE);
    if kind == 0 {
        let (sn, cs) = SLOPE.to_radians().sin_cos();
        let (ax, side) = (vec2(cs, sn), vec2(-sn, cs));
        // the clip's jaws round the body
        let b = |a: f32, b: f32| m + (ax * a + side * b) * s;
        p.line_segment([b(82.0, 0.0), b(98.0, 0.0)], Stroke::new(20.5 * s, c32(0x0d0e10)));
        p.line_segment(
            [b(82.0, -6.6), b(98.0, -6.6)],
            Stroke::new(2.2 * s, ca(0xffffff, 0.26)),
        );
        clip(p, m + (ax * 90.0 + side * 7.5) * s, w);
    }
}

/// The stand: a round cast foot seen a little from above, and its pole up to `top`.
fn stand(p: &Painter, foot: Pos2, top: Pos2, s: f32, w: f32) {
    let px = 1.0 / p.pixels_per_point();
    let disc = |c: Pos2, rx: f32, ry: f32, col: Color32| {
        let pts = (0..48)
            .map(|i| {
                let (sn, cs) = (i as f32 / 48.0 * std::f32::consts::TAU).sin_cos();
                c + vec2(cs * rx, sn * ry)
            })
            .collect();
        p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    };
    let (rx, ry) = (34.0 * s, 8.5 * s);
    let c = foot - vec2(0.0, ry);
    disc(
        c + vec2(3.0, 4.0) * s,
        rx * 1.08,
        ry * 1.1,
        Color32::from_black_alpha(90),
    );
    // its edge, then its top with the light on its far left
    disc(c + vec2(0.0, 3.2 * s), rx, ry, c32(0x0a0b0c));
    disc(c, rx, ry, c32(0x34373c));
    disc(c + vec2(0.8 * s, 0.9 * s), rx - px, ry - px, c32(0x1d1f22));
    disc(c - vec2(0.0, 0.6 * s), 7.0 * s, 2.4 * s, c32(0x3c4046));
    let (a, b) = (c - vec2(0.0, 0.6 * s), top);
    p.line_segment([a, b], Stroke::new(w + px, c32(0x08090a)));
    p.line_segment([a, b], Stroke::new(w * 0.86, c32(0x24262a)));
    let l = vec2(-w * 0.14, 0.0);
    p.line_segment([a + l, b + l], Stroke::new(w * 0.4, c32(0x3f4349)));
    let l = vec2(-w * 0.25, 0.0);
    p.line_segment([a + l, b + l], Stroke::new(w * 0.14, ca(0xffffff, 0.55)));
}

/// The swivel the arm ends in.
fn clip(p: &Painter, c: Pos2, w: f32) {
    p.circle_filled(c, w * 0.98, c32(0x08090a));
    p.circle_filled(c, w * 0.84, c32(0x2b2d31));
    p.circle_filled(c - Vec2::splat(w * 0.16), w * 0.5, c32(0x4a4e54));
    p.circle_filled(c - Vec2::splat(w * 0.26), w * 0.2, ca(0xffffff, 0.6));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each mic is there at its capsule, inside its picture, and lit from the upper left; its shadow is softer and wider.
    #[test]
    fn the_mics_are_lit_from_the_upper_left() {
        for kind in 0..3 {
            for px in [0.2, 1.0, 2.5] {
                let im = art(kind, px, false);
                let alpha = |x: usize, y: usize| im.rgba[(y * im.w + x) * 4 + 3];
                let (cx, cy) = ((-BOX.min.x * px) as usize, (-BOX.min.y * px) as usize);
                assert!(alpha(cx, cy) > 200, "{kind} at {px}: the capsule");
                for i in 0..im.w {
                    assert_eq!(alpha(i, 0) as u32 + alpha(i, im.h - 1) as u32, 0, "{kind}: cut");
                }
                let sh = art(kind, px, true);
                let n = |im: &Image| im.rgba.chunks_exact(4).filter(|p| p[3] > 0).count();
                assert!(n(&sh) > n(&im), "{kind} at {px}: the shadow is wider");
            }
        }
        let v = |x: f32, y: f32| at(0, x, y, 1e6).expect("the ball")[1];
        assert!(v(-6.0, -7.0) > v(6.0, 7.0) * 2.0);
    }
}
