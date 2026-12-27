//! Metals and skins drawn pixel by pixel into a face's body (P61.R3, D1043): sandblasted aluminium, hand-hammered
//! sheet, and shapes punched out of a layer of their own (the stamped horse).

use tiny_skia::{BlendMode, FillRule, Mask, Path, Pixmap, PixmapPaint, Transform};

use super::kit::{self, C, Cv};

/// Blend `f(x, y)` (face units; its colour and alpha, 0..1) over every pixel of `m` in the box.
fn shade(cv: &mut Cv, m: &Mask, (x, y, w, h): (f32, f32, f32, f32), f: impl Fn(f32, f32) -> ([f32; 3], f32)) {
    let (pw, ph) = (cv.pm.width() as i32, cv.pm.height() as i32);
    if (m.width() as i32, m.height() as i32) != (pw, ph) {
        return;
    }
    let t = cv.tr;
    let px = |v: f32, s: f32, o: f32, n: i32| ((v * s + o).floor() as i32).clamp(0, n);
    let (x0, x1) = (px(x, t.sx, t.tx, pw), px(x + w, t.sx, t.tx, pw - 1) + 1);
    let (y0, y1) = (px(y, t.sy, t.ty, ph), px(y + h, t.sy, t.ty, ph - 1) + 1);
    let (cover, data) = (m.data(), cv.pm.data_mut());
    for j in y0..y1 {
        for i in x0..x1 {
            let k = (j * pw + i) as usize;
            if cover[k] == 0 {
                continue;
            }
            let (c, a) = f((i as f32 + 0.5 - t.tx) / t.sx, (j as f32 + 0.5 - t.ty) / t.sy);
            let a = a.clamp(0.0, 1.0) * cover[k] as f32 / 255.0;
            for (n, d) in data[k * 4..k * 4 + 4].iter_mut().enumerate() {
                let src = if n < 3 { c[n].clamp(0.0, 1.0) } else { 1.0 };
                *d = (src * 255.0 * a + *d as f32 * (1.0 - a)).round() as u8;
            }
        }
    }
}

/// Sandblasted aluminium: Wall of Wool's fine speckle and one soft diagonal sheen (the owner found coarse brushed
/// metal lame).
pub fn blasted(cv: &mut Cv, path: &Path, b: (f32, f32, f32, f32)) {
    let (x, y, w, h) = b;
    let m = cv.mask(path);
    let specks = [(0, 0.26), (0, 0.15), (0xffffff, 0.2)];
    kit::specks(cv, &m, b, 15.0, &specks, 0.4, 1.1, 5, false);
    cv.fill(
        path,
        &kit::lin(
            x,
            y,
            x + w,
            y + h,
            &[
                (0.0, 0xffffff, 0.05),
                (0.16, 0xffffff, 0.02),
                (0.31, 0xffffff, 0.26),
                (0.46, 0xffffff, 0.02),
                (0.62, 0x000000, 0.02),
                (1.0, 0x000000, 0.2),
            ],
        ),
    );
}

/// Hand-hammered sheet: broad shallow dishes `cell` units across, each with its own tilt, lit from the upper left (so
/// the far side of a dish catches the light); `patina` gathers in the corners. `k` is the depth (0..1).
pub fn hammered(
    cv: &mut Cv,
    path: &Path,
    b: (f32, f32, f32, f32),
    cell: f32,
    k: f32,
    light: C,
    patina: Option<C>,
) {
    let (x, y, w, h) = b;
    let m = cv.mask(path);
    // the blows: one in each cell of a grid, off its middle
    let (nx, ny) = ((w / cell).ceil() as usize + 4, (h / cell).ceil() as usize + 4);
    let blows: Vec<(f32, f32, f32)> = (0..nx * ny)
        .map(|n| {
            let r = |q: u32| kit::hash01(n as u32 * 3 + q + 17);
            let at = |i: usize, q: u32| (i as f32 - 1.5 + 0.8 * (r(q) - 0.5)) * cell;
            // (every other row stands half a cell along)
            let along = (n / nx % 2) as f32 * 0.5 * cell;
            (x + at(n % nx, 0) + along, y + at(n / nx, 1), r(2))
        })
        .collect();
    let part = |c: C| kit::rgb(c).map(|v| v as f32 / 255.0);
    let (light, green) = (part(light), patina.map(part));
    shade(cv, &m, b, |px, py| {
        let (gx, gy) = (
            ((px - x) / cell) as usize + 2,
            ((py - y).max(0.0) / cell) as usize + 2,
        );
        let (mut near, mut next, mut own) = (f32::MAX, f32::MAX, (0.0, 0.0, 0.0));
        for j in gy - 2..=(gy + 2).min(ny - 1) {
            for i in gx - 2..=(gx + 2).min(nx - 1) {
                let q = blows[j * nx + i];
                let d = (px - q.0).hypot(py - q.1);
                if d < near {
                    (next, near, own) = (near, d, q);
                } else if d < next {
                    next = d;
                }
            }
        }
        let (dx, dy) = ((px - own.0) / cell, (py - own.1) / cell);
        // (a dish flattens towards the ridge it shares with the next)
        let e = ((next - near) / cell / 0.4).clamp(0.0, 1.0);
        let e = e * e * (3.0 - 2.0 * e);
        let slope = (dx * 0.62 + dy * 0.78) * e;
        let glint = (-((dx - 0.17).powi(2) + (dy - 0.21).powi(2)) / 0.022).exp() * e;
        let v = k * (slope * 0.95 + (own.2 - 0.5) * 0.12 + glint * 0.26 + (1.0 - e) * 0.09);
        let (lit, a) = if v > 0.0 { (light, v) } else { ([0.0; 3], -v) };
        let Some(g) = green else { return (lit, a) };
        // the patina lies under the light, deepest in the ridges
        let corner = (px - x).min(x + w - px).hypot((py - y).min(y + h - py) * 0.9);
        let p = (1.0 - corner / (w.min(h) * 0.32)).clamp(0.0, 1.0).powf(1.4);
        let p = p * (0.75 - 0.45 * e + 0.25 * own.2);
        let all = a + p * (1.0 - a);
        let mixed = |n: usize| (lit[n] * a + g[n] * p * (1.0 - a)) / all.max(1e-4);
        ([mixed(0), mixed(1), mixed(2)], all)
    });
}

/// A stamped emblem: `parts` (path data and whether it adds or cuts away) built up on a layer of their own, so a cut
/// shows the metal underneath; pressed in, with a lit lower lip.
pub fn stamped(cv: &mut Cv, parts: &[(&str, bool)], (dx, dy, scale): (f32, f32, f32), ink: C, lip: C) {
    let layer = |cv: &Cv, c: C| -> Option<Pixmap> {
        let mut pm = Pixmap::new(cv.pm.width(), cv.pm.height())?;
        for &(d, add) in parts {
            if let Some(p) = kit::svg_path(d, dx, dy, scale) {
                let mut paint = kit::col(c, 1.0);
                if !add {
                    paint.blend_mode = BlendMode::Clear;
                }
                pm.fill_path(&p, &paint, FillRule::Winding, cv.tr, None);
            }
        }
        Some(pm)
    };
    let (Some(low), Some(top)) = (layer(cv, lip), layer(cv, ink)) else {
        return;
    };
    let off = (cv.tr.sx * 0.7).max(0.6);
    let paint = PixmapPaint {
        opacity: 0.6,
        ..Default::default()
    };
    let at = Transform::from_translate(off, off);
    cv.pm.draw_pixmap(0, 0, low.as_ref(), &paint, at, None);
    cv.pm.draw_pixmap(
        0,
        0,
        top.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}
