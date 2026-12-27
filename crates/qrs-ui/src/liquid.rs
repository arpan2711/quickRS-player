//! Liquid glass (P54.17, D290-D293; new in quickRS): the one glass material of every key, disc and floating panel,
//! after Apple's Liquid Glass (WWDC 2025) as Kyant0/AndroidLiquidGlass ("Backdrop") builds it on Android:
//!
//! - a rounded rect's signed distance gives every pixel its depth from the edge and the edge's outward normal (the
//!   gradient, its corner radius widened by half so the normal turns smoothly round the corner);
//! - the lens: in a band `bezel` deep at the edge the glass bends what's behind it, sampling `amount ·
//!   circle(1 - depth / bezel)` further out along the normal (`circle(x) = 1 - sqrt(1 - x²)`, a convex rim), with
//!   chromatic dispersion (red bent a little more, blue a little less);
//! - the rim light: a thin line just inside the edge, brightest where the normal faces the light (45 degrees,
//!   up-left), a weaker reflection on the far side; a soft sheen across the bezel toward the light;
//! - the surface: a light tint over the (blurred, saturated) backdrop, a soft shadow outside, and on a light theme a
//!   faint dark hairline so the edge still reads on a pale page.
//!
//! egui's wgpu renderer draws a frame in one render pass into a surface texture it doesn't share, so a shape can't
//! sample the live frame behind it (D290). Where a captured backdrop exists (the floating panels' frosted page,
//! `paint::set_frost`), `lens` refracts it for real: a mesh of rings across the bezel whose UVs are pushed outward by
//! the lens profile, drawn once per colour channel for the dispersion. Everywhere else (keys and discs on a panel)
//! what's behind is the panel's flat material, which a lens can't visibly bend, so `plate` draws what's left of the
//! look: tint, rim light, sheen, the far side's thickness and the shadow, baked per pixel on the CPU, nine-sliced and
//! cached per size (a straight edge's normal is the same all along it, so stretching the middle is exact).

use std::cell::RefCell;
use std::collections::HashMap;

use egui::epaint::Vertex;
use egui::{
    Color32, ColorImage, Context, Mesh, Painter, Pos2, Rect, Shape, TextureHandle, TextureId, pos2, vec2,
};

use crate::paint::key_of;
use crate::theme::{self, t};

/// A key's state.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum State {
    Normal,
    Hover,
    Pressed,
}

impl State {
    pub fn of(hot: bool, down: bool) -> State {
        if down {
            State::Pressed
        } else if hot {
            State::Hover
        } else {
            State::Normal
        }
    }
}

/// How one piece of liquid glass looks (sizes in points).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// The surface's tint (straight alpha): how much of its colour lies over what's behind.
    pub tint: Color32,
    /// The lens band at the edge (Kyant's `refractionHeight`) and how far it pulls the backdrop at the very edge
    /// (`refractionAmount`).
    pub bezel: f32,
    pub amount: f32,
    /// Red bent this much more and blue this much less than green (0: none).
    pub dispersion: f32,
    /// The rim light: its colour, strength, width, and how sharply it follows the light (Kyant's `falloff`).
    pub rim_col: Color32,
    pub rim: f32,
    pub rim_w: f32,
    pub falloff: f32,
    /// The light the bezel catches toward the light, and the shade on its far side (the glass's thickness).
    pub sheen: f32,
    pub thick: f32,
    /// The shadow outside: its strength, drop and softness.
    pub shadow: f32,
    pub drop: f32,
    pub soft: f32,
    /// A dark hairline just outside the edge (light themes: the edge on a pale page).
    pub hairline: f32,
    /// A soft light from the middle (a press: the glass lit where it's touched).
    pub glow: f32,
}

/// The main action's tint on the dark themes (D932): the accent at 34 % over a navy or grey face came out khaki, so
/// the glass is tinted a deeper, warmer amber than the ink-and-edge accent.
pub const PRIMARY_TINT: Color32 = Color32::from_rgb(255, 162, 0);

/// The light's direction: up-left, 45 degrees (screen y down).
const LIGHT: [f32; 2] = [-std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2];
/// The far side's reflection, against the lit side's.
const FAR: f32 = 0.45;

impl Params {
    /// A key on a panel: nearly clear glass, a crisp rim, a short shadow.
    pub fn key(state: State) -> Params {
        let (dark, rim_k) = (t().dark, t().rim_k);
        let (tint_a, rim, sheen, glow): (f32, f32, f32, f32) = match state {
            State::Normal => (0.07, 0.75, 0.12, 0.0),
            State::Hover => (0.10, 0.92, 0.16, 0.0),
            State::Pressed => (0.12, 0.80, 0.10, 0.16),
        };
        Params {
            tint: if dark {
                Color32::from_white_alpha((tint_a * 255.0) as u8)
            } else {
                // on a pale page clear glass is a breath of white and a little shade
                Color32::from_rgba_unmultiplied(255, 255, 255, ((tint_a * 3.5).min(0.6) * 255.0) as u8)
            },
            bezel: 9.0,
            amount: 14.0,
            dispersion: 0.25,
            rim_col: Color32::WHITE,
            // (on Black the rim carries the edge a shadow can't)
            rim: (rim * rim_k).min(1.0),
            rim_w: 1.0,
            falloff: 1.3,
            sheen,
            thick: if dark { 0.22 } else { 0.07 },
            shadow: if dark {
                0.42
            } else if state == State::Pressed {
                0.12
            } else {
                0.18
            },
            drop: if state == State::Pressed { 0.6 } else { 1.6 },
            soft: if state == State::Pressed { 2.0 } else { 4.0 },
            hairline: if dark { 0.0 } else { 0.16 },
            glow,
        }
    }

    /// The page's main action (D243 kept): amber-tinted glass with an amber rim.
    pub fn primary(state: State) -> Params {
        let th = t();
        let k = match state {
            State::Normal => 0.34,
            State::Hover => 0.40,
            State::Pressed => 0.46,
        } + if th.dark { 0.0 } else { 0.08 };
        let a = th.accent;
        let rim_col = if th.dark {
            Color32::from_rgb(
                ((a.r() as u16 + 255) / 2) as u8,
                ((a.g() as u16 + 230) / 2) as u8,
                ((a.b() as u16 + 160) / 2) as u8,
            )
        } else {
            Color32::WHITE
        };
        let key = Params::key(state);
        // (Midnight's navy under it pulls the amber to olive: a redder tint there, R1 L1)
        let tc = match theme::theme() {
            theme::ThemeName::Midnight => Color32::from_rgb(255, 150, 0),
            _ if th.dark => PRIMARY_TINT,
            _ => a,
        };
        Params {
            tint: Color32::from_rgba_unmultiplied(tc.r(), tc.g(), tc.b(), (k * 255.0) as u8),
            rim_col,
            rim: key.rim + 0.15,
            thick: if th.dark { key.thick } else { 0.0 },
            ..key
        }
    }

    /// A floating panel (settings, dialogs, cards): a wide lens over the page, a soft rim, a long soft shadow.
    pub fn panel() -> Params {
        let (dark, rim_k) = (t().dark, t().rim_k);
        Params {
            tint: Color32::TRANSPARENT,
            bezel: 22.0,
            amount: 30.0,
            dispersion: 0.3,
            rim_col: Color32::WHITE,
            rim: (if dark { 0.42 } else { 0.7 } * rim_k).min(1.0),
            rim_w: 1.0,
            falloff: 1.4,
            sheen: if dark { 0.06 } else { 0.1 },
            thick: if dark { 0.12 } else { 0.03 },
            shadow: if dark { 0.5 } else { 0.2 },
            drop: 8.0,
            soft: 18.0,
            hairline: if dark { 0.0 } else { 0.1 },
            glow: 0.0,
        }
    }

    /// The same glass with its tint replaced.
    pub fn tinted(self, tint: Color32) -> Params {
        Params { tint, ..self }
    }

    fn quant(&self) -> [u32; 16] {
        let q = |v: f32| (v * 1000.0).round() as u32;
        [
            u32::from_le_bytes(self.tint.to_array()),
            q(self.bezel),
            q(self.amount),
            q(self.dispersion),
            u32::from_le_bytes(self.rim_col.to_array()),
            q(self.rim),
            q(self.rim_w),
            q(self.falloff),
            q(self.sheen),
            q(self.thick),
            q(self.shadow),
            q(self.drop),
            q(self.soft),
            q(self.hairline),
            0,
            0,
        ]
    }
}

// -- the shape's maths ------------------------------------------------------------------------------------------

/// The signed distance from `q` (relative to the centre) to a rounded rect of half size `half`, radius `r`:
/// negative inside.
pub fn sd_rrect(q: [f32; 2], half: [f32; 2], r: f32) -> f32 {
    let cx = q[0].abs() - (half[0] - r);
    let cy = q[1].abs() - (half[1] - r);
    let out = (cx.max(0.0).hypot(cy.max(0.0))) - r;
    out + cx.max(cy).min(0.0)
}

/// The outward normal at `q` of a rounded rect whose corners are taken as radius `gr` (Kyant's gradient: `gr` a
/// half wider than the corner, so the normal turns smoothly).
pub fn grad_rrect(q: [f32; 2], half: [f32; 2], gr: f32) -> [f32; 2] {
    let cx = q[0].abs() - (half[0] - gr);
    let cy = q[1].abs() - (half[1] - gr);
    let sx = if q[0] < 0.0 { -1.0 } else { 1.0 };
    let sy = if q[1] < 0.0 { -1.0 } else { 1.0 };
    if cx >= 0.0 || cy >= 0.0 {
        let (mx, my) = (cx.max(0.0), cy.max(0.0));
        let l = mx.hypot(my);
        if l < 1e-6 {
            return [0.0, 0.0];
        }
        [sx * mx / l, sy * my / l]
    } else if cx >= cy {
        [sx, 0.0]
    } else {
        [0.0, sy]
    }
}

/// The lens profile: 1 at the edge (x = 1) falling to 0 inside the bezel (x = 0), a quarter circle.
pub fn circle(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    1.0 - (1.0 - x * x).max(0.0).sqrt()
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of the light a normal `n` catches: the lit side to the power of `falloff`, the far side weaker.
pub fn facing(n: [f32; 2], falloff: f32) -> f32 {
    let d = n[0] * LIGHT[0] + n[1] * LIGHT[1];
    if d >= 0.0 {
        d.powf(falloff)
    } else {
        FAR * (-d).powf(falloff)
    }
}

/// The plate baked at `k` pixels a point: a canvas `w + 2m` x `h + 2m` pixels, the plate `w` x `h` at (m, m) with
/// radius `r` pixels; `gr` the gradient's corner radius (from the real plate, which may be bigger than this patch).
/// Premultiplied; the light is additive (its colour may exceed its alpha).
fn bake(w: usize, h: usize, m: usize, r: f32, gr: f32, k: f32, prm: &Params) -> ColorImage {
    let (cw, ch) = (w + 2 * m, h + 2 * m);
    let half = [w as f32 / 2.0, h as f32 / 2.0];
    let centre = [m as f32 + half[0], m as f32 + half[1]];
    let r = r.min(half[0]).min(half[1]);
    let gr = gr.min(half[0]).min(half[1]).max(r);
    let bezel = (prm.bezel * k).max(1.0);
    let rim_w = (prm.rim_w * k).max(1.0);
    let (drop, soft) = (prm.drop * k, (prm.soft * k).max(0.8));
    // (Color32 is premultiplied: the tint's own colour, then its alpha)
    let tint = prm.tint.to_srgba_unmultiplied().map(|v| v as f32 / 255.0);
    let rim_c = prm.rim_col.to_normalized_gamma_f32();
    let mut px = Vec::with_capacity(cw * ch);
    for y in 0..ch {
        for x in 0..cw {
            let q = [x as f32 + 0.5 - centre[0], y as f32 + 0.5 - centre[1]];
            let sd = sd_rrect(q, half, r);
            let cov = (0.5 - sd).clamp(0.0, 1.0);
            let mut rgb = [0.0f32; 3];
            let mut a = 0.0f32;
            // the shadow, outside only (the glass is clear)
            if prm.shadow > 0.0 && cov < 1.0 {
                let sds = sd_rrect([q[0], q[1] - drop], half, r);
                let s = 1.0 - smooth(-soft * 0.4, soft, sds);
                let sa = prm.shadow * s * s * (1.0 - cov);
                a = sa;
            }
            // the hairline: a pixel just outside the edge
            if prm.hairline > 0.0 {
                let ring = (1.0 - (sd - 0.6).abs()).clamp(0.0, 1.0) * (1.0 - cov);
                let ha = prm.hairline * ring;
                rgb = rgb.map(|c| c * (1.0 - ha));
                a = a * (1.0 - ha) + ha;
            }
            if cov > 0.0 {
                // the tint
                let ta = tint[3] * cov;
                for c in 0..3 {
                    rgb[c] = rgb[c] * (1.0 - ta) + tint[c] * ta;
                }
                a = a * (1.0 - ta) + ta;
                let depth = -sd;
                let lens = circle(1.0 - (depth / bezel).clamp(0.0, 1.0));
                let n = grad_rrect(q, half, gr);
                let d = n[0] * LIGHT[0] + n[1] * LIGHT[1];
                // the far side's thickness: a little shade across the bezel facing away from the light
                let dk = prm.thick * lens * (-d).max(0.0) * cov;
                rgb = rgb.map(|c| c * (1.0 - dk));
                a = a * (1.0 - dk) + dk;
                // the light: the rim line, then the sheen toward the light
                let band = (rim_w + 0.5 - depth).clamp(0.0, 1.0) * cov;
                let rim = prm.rim * band * (0.16 + 0.84 * facing(n, prm.falloff));
                let sheen = prm.sheen * lens * (0.3 + 0.7 * d.max(0.0)) * cov;
                for c in 0..3 {
                    rgb[c] += rim * rim_c[c] + sheen;
                }
            }
            let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            px.push(Color32::from_rgba_premultiplied(
                b(rgb[0]),
                b(rgb[1]),
                b(rgb[2]),
                b(a),
            ));
        }
    }
    ColorImage::new([cw, ch], px)
}

// -- the texture cache ------------------------------------------------------------------------------------------

struct Entry {
    tex: TextureHandle,
    size: [usize; 2],
    used: u64,
}

#[derive(Default)]
struct Cache {
    map: HashMap<u64, Entry>,
    pass: u64,
    bytes: usize,
}

/// Textures kept (bytes, count), least recently used out first.
const BUDGET_BYTES: usize = 32 << 20;
const BUDGET_COUNT: usize = 400;

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

fn texture(ctx: &Context, key: u64, make: impl FnOnce() -> ColorImage) -> (TextureId, [usize; 2]) {
    let pass = ctx.cumulative_pass_nr();
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        c.pass = pass;
        if let Some(e) = c.map.get_mut(&key) {
            e.used = pass;
            return (e.tex.id(), e.size);
        }
        let img = make();
        let size = img.size;
        let bytes = size[0] * size[1] * 4;
        let tex = ctx.load_texture(format!("liquid-{key:016x}"), img, egui::TextureOptions::LINEAR);
        let id = tex.id();
        c.map.insert(
            key,
            Entry {
                tex,
                size,
                used: pass,
            },
        );
        c.bytes += bytes;
        while c.bytes > BUDGET_BYTES || c.map.len() > BUDGET_COUNT {
            let Some((&old, _)) = c
                .map
                .iter()
                .filter(|(k, _)| **k != key)
                .min_by_key(|(_, e)| e.used)
            else {
                break;
            };
            if let Some(e) = c.map.remove(&old) {
                c.bytes -= e.size[0] * e.size[1] * 4;
            }
        }
        (id, size)
    })
}

/// The pieces of a stretched patch along one axis: (texel start, texel end, pixel start, pixel end); a patch of
/// `2c + 1` texels stretches its middle texel, a patch as long as the target is drawn 1:1.
fn segs(patch: usize, total: usize, c: Option<usize>) -> Vec<(f32, f32, f32, f32)> {
    let n = patch as f32;
    match c {
        Some(c) => {
            let mid = (c as f32 + 0.5) / n;
            vec![
                (0.0, c as f32 / n, 0.0, c as f32),
                (mid, mid, c as f32, (total - c) as f32),
                ((c + 1) as f32 / n, 1.0, (total - c) as f32, total as f32),
            ]
        }
        None => vec![(0.0, 1.0, 0.0, total as f32)],
    }
}

/// A plate in whole pixels: its rect snapped to the screen's pixels, the margin round it for its shadow, the corner
/// patch's size, the radius and the gradient's radius (pixels).
struct Fit {
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    m: usize,
    c: usize,
    r: f32,
    gr: f32,
}

fn fit(rect: Rect, radius: f32, prm: &Params, ppp: f32) -> Option<Fit> {
    let x0 = (rect.min.x * ppp).round() as i32;
    let y0 = (rect.min.y * ppp).round() as i32;
    let x1 = (rect.max.x * ppp).round() as i32;
    let y1 = (rect.max.y * ppp).round() as i32;
    if x1 - x0 < 2 || y1 - y0 < 2 {
        return None;
    }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let half = (w.min(h) as f32) / 2.0;
    let r = (radius * ppp).clamp(0.0, half);
    let gr = (r * 1.5).min(half);
    let m = if prm.shadow > 0.0 {
        ((prm.drop + prm.soft) * ppp).ceil() as usize + 1
    } else {
        2
    };
    let c = (gr.max(prm.bezel * ppp).max(prm.rim_w * ppp + 2.0).max(r)).ceil() as usize + 1;
    Some(Fit {
        x: x0,
        y: y0,
        w,
        h,
        m,
        c,
        r,
        gr,
    })
}

/// The liquid glass plate over `rect` (points), corner radius `radius` (points; half the height or more for a
/// pill, half the size for a disc): shadow, tint, rim light, sheen and the far side's shade.
pub fn plate(p: &Painter, rect: Rect, radius: f32, prm: &Params) {
    let ppp = p.pixels_per_point();
    let Some(f) = fit(rect, radius, prm, ppp) else {
        return;
    };
    // the patch: a corner each side and one middle texel to stretch, or the plate's own size when that's smaller
    let span = 2 * f.c + 1;
    let (pw, cx) = if f.w > span {
        (span, Some(f.c + f.m))
    } else {
        (f.w, None)
    };
    let (ph, cy) = if f.h > span {
        (span, Some(f.c + f.m))
    } else {
        (f.h, None)
    };
    let key = key_of((
        "liquid",
        pw,
        ph,
        f.m,
        f.r.to_bits(),
        f.gr.to_bits(),
        prm.quant(),
        ppp.to_bits(),
        theme::generation(),
    ));
    let k = ppp;
    let (tex, size) = texture(p.ctx(), key, || bake(pw, ph, f.m, f.r, f.gr, k, prm));
    let (tw, th) = (f.w + 2 * f.m, f.h + 2 * f.m);
    let (ox, oy) = ((f.x - f.m as i32) as f32, (f.y - f.m as i32) as f32);
    let mut mesh = Mesh::with_texture(tex);
    for &(v0, v1, y0, y1) in &segs(size[1], th, cy) {
        if y1 <= y0 {
            continue;
        }
        for &(u0, u1, x0, x1) in &segs(size[0], tw, cx) {
            if x1 <= x0 {
                continue;
            }
            let r = Rect::from_min_max(
                pos2((ox + x0) / ppp, (oy + y0) / ppp),
                pos2((ox + x1) / ppp, (oy + y1) / ppp),
            );
            mesh.add_rect_with_uv(r, Rect::from_min_max(pos2(u0, v0), pos2(u1, v1)), Color32::WHITE);
        }
    }
    p.add(Shape::mesh(mesh));
    if prm.glow > 0.0 {
        glow(p, rect, radius, prm.glow);
    }
}

/// A press's light: a soft white from the middle of the plate fading to nothing at its edge (additive).
fn glow(p: &Painter, rect: Rect, radius: f32, k: f32) {
    let inner = rect.shrink((radius * 0.35).min(rect.height() * 0.25));
    let c = inner.center();
    let n = 32;
    let mut mesh = Mesh::default();
    let v = (k * 255.0).round() as u8;
    mesh.vertices.push(Vertex {
        pos: c,
        uv: egui::epaint::WHITE_UV,
        color: Color32::from_rgba_premultiplied(v, v, v, 0),
    });
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        mesh.vertices.push(Vertex {
            pos: c + vec2(a.cos() * inner.width() / 2.0, a.sin() * inner.height() / 2.0),
            uv: egui::epaint::WHITE_UV,
            color: Color32::TRANSPARENT,
        });
    }
    for i in 0..n as u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n as u32);
    }
    p.add(Shape::mesh(mesh));
}

// -- the lens over a captured backdrop ----------------------------------------------------------------------------

/// Depths of the lens mesh's rings, as fractions of the bezel (the profile bends fastest at the edge).
const RINGS: [f32; 10] = [0.0, 0.02, 0.06, 0.12, 0.2, 0.3, 0.45, 0.62, 0.8, 1.0];

/// A rounded rect's outline inset by `d` (pixels), `per` segments a corner: points and their outward normals, from
/// the top-left corner clockwise.
fn outline(x0: f32, y0: f32, w: f32, h: f32, r: f32, d: f32, per: usize) -> Vec<([f32; 2], [f32; 2])> {
    let ri = (r - d).max(0.0);
    // the inset outline's corner centres: the outer ones while the inset is within the radius, then the corners of
    // a plain inset rect
    let e = r.max(d);
    let corners = [
        (x0 + e, y0 + e, 180.0f32),
        (x0 + w - e, y0 + e, 270.0),
        (x0 + w - e, y0 + h - e, 0.0),
        (x0 + e, y0 + h - e, 90.0),
    ];
    let mut out = Vec::with_capacity(4 * (per + 1));
    for &(cx, cy, a0) in &corners {
        for i in 0..=per {
            let a = (a0 + 90.0 * i as f32 / per as f32).to_radians();
            let (cs, sn) = (a.cos(), a.sin());
            out.push(([cx + ri * cs, cy + ri * sn], [cs, sn]));
        }
    }
    out
}

/// The backdrop behind a glass shape, bent by its lens: `tex` covers the window rect `win` (points). Draw the plate
/// over it (`plate`). The shape is `rect` with corner radius `radius` (points).
pub fn lens(p: &Painter, rect: Rect, radius: f32, prm: &Params, tex: TextureId, win: Rect) {
    let ppp = p.pixels_per_point();
    let Some(f) = fit(rect, radius, prm, ppp) else {
        return;
    };
    let (x0, y0, w, h) = (f.x as f32, f.y as f32, f.w as f32, f.h as f32);
    let bezel = (prm.bezel * ppp).min(w.min(h) / 2.0 - 1.0).max(1.0);
    let amount = prm.amount * ppp;
    let per = ((f.r * std::f32::consts::FRAC_PI_2 / 3.0).ceil() as usize).clamp(2, 24);
    let uv_of = |x: f32, y: f32| -> Pos2 {
        pos2(
            (x / ppp - win.min.x) / win.width().max(1.0),
            (y / ppp - win.min.y) / win.height().max(1.0),
        )
    };
    // rings: a feather half a pixel outside, then the bezel's depths
    let mut depths = vec![-0.5f32, 0.5];
    depths.extend(RINGS.iter().skip(1).map(|t| t * bezel));
    let rings: Vec<Vec<([f32; 2], [f32; 2])>> = depths
        .iter()
        .map(|&d| outline(x0, y0, w, h, f.r, d, per))
        .collect();
    let n = rings[0].len() as u32;
    let centre = [x0 + w / 2.0, y0 + h / 2.0];
    // red, green, blue: the first replaces what's under it, the other two add their channel
    let channels: [([u8; 4], f32); 3] = [
        ([255, 0, 0, 255], 1.0 + prm.dispersion),
        ([0, 255, 0, 0], 1.0),
        ([0, 0, 255, 0], 1.0 - prm.dispersion),
    ];
    for (col, kd) in channels {
        let mut mesh = Mesh::with_texture(tex);
        for (ri, ring) in rings.iter().enumerate() {
            let depth = depths[ri].max(0.0);
            let disp = circle(1.0 - (depth / bezel).clamp(0.0, 1.0)) * amount * kd;
            let feather = ri == 0;
            for &(pt, nrm) in ring {
                let c = if feather {
                    Color32::TRANSPARENT
                } else {
                    Color32::from_rgba_premultiplied(col[0], col[1], col[2], col[3])
                };
                mesh.vertices.push(Vertex {
                    pos: pos2(pt[0] / ppp, pt[1] / ppp),
                    uv: uv_of(pt[0] + nrm[0] * disp, pt[1] + nrm[1] * disp),
                    color: c,
                });
            }
        }
        // the flat middle: a fan from the centre to the innermost ring
        let mid = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex {
            pos: pos2(centre[0] / ppp, centre[1] / ppp),
            uv: uv_of(centre[0], centre[1]),
            color: Color32::from_rgba_premultiplied(col[0], col[1], col[2], col[3]),
        });
        for ri in 0..rings.len() as u32 - 1 {
            for i in 0..n {
                let j = (i + 1) % n;
                let (a, b) = (ri * n + i, ri * n + j);
                let (c, d) = ((ri + 1) * n + i, (ri + 1) * n + j);
                mesh.add_triangle(a, b, c);
                mesh.add_triangle(b, d, c);
            }
        }
        let last = (rings.len() as u32 - 1) * n;
        for i in 0..n {
            mesh.add_triangle(mid, last + i, last + (i + 1) % n);
        }
        p.add(Shape::mesh(mesh));
    }
}

/// A whole piece of glass: the lens over `backdrop` (texture, window rect) when there is one, then the plate.
pub fn glass(p: &Painter, rect: Rect, radius: f32, prm: &Params, backdrop: Option<(TextureId, Rect)>) {
    if let Some((tex, win)) = backdrop {
        lens(p, rect, radius, prm, tex, win);
    }
    plate(p, rect, radius, prm);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_distance_is_signed() {
        let half = [50.0, 20.0];
        assert!((sd_rrect([0.0, 0.0], half, 8.0) + 20.0).abs() < 1e-5);
        assert!(sd_rrect([50.0, 0.0], half, 8.0).abs() < 1e-5);
        assert!(sd_rrect([60.0, 0.0], half, 8.0) > 9.9);
        // the corner is round: the box's corner point is outside by r (sqrt 2 - 1)
        let c = sd_rrect([50.0, 20.0], half, 8.0);
        assert!((c - 8.0 * (2f32.sqrt() - 1.0)).abs() < 1e-4, "{c}");
    }

    #[test]
    fn the_normal_points_out_and_turns_round_the_corner() {
        let half = [50.0, 20.0];
        assert_eq!(grad_rrect([0.0, -19.0], half, 12.0), [0.0, -1.0]);
        assert_eq!(grad_rrect([49.0, 0.0], half, 12.0), [1.0, 0.0]);
        let n = grad_rrect([49.0, 19.0], half, 12.0);
        assert!((n[0] - n[1]).abs() < 1e-5 && n[0] > 0.7, "{n:?}");
        let l = n[0].hypot(n[1]);
        assert!((l - 1.0).abs() < 1e-5);
    }

    #[test]
    fn the_lens_bends_most_at_the_edge() {
        assert_eq!(circle(0.0), 0.0);
        assert_eq!(circle(1.0), 1.0);
        assert!(circle(0.5) < 0.2 && circle(0.9) > 0.5);
    }

    #[test]
    fn the_light_comes_from_the_top_left() {
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let up_left = facing([-h, -h], 1.0);
        let down_right = facing([h, h], 1.0);
        assert!((up_left - 1.0).abs() < 1e-3);
        assert!((down_right - FAR).abs() < 1e-3);
        assert!(facing([1.0, -1.0 + 1e-6], 1.0) < 0.01);
    }

    #[test]
    fn a_baked_plate_has_its_rim_and_shadow() {
        let _lock = crate::raster::THEME_LOCK.lock();
        theme::set_theme(theme::ThemeName::Midnight);
        let prm = Params::key(State::Normal);
        let (w, h, m) = (61, 61, 8);
        let img = bake(w, h, m, 12.0, 18.0, 1.0, &prm);
        assert_eq!(img.size, [w + 2 * m, h + 2 * m]);
        let at = |x: usize, y: usize| img.pixels[y * (w + 2 * m) + x];
        // the top-left rim is lit more than the bottom-right one, and both more than the middle
        let tl = at(m + 20, m);
        let br = at(m + 40, m + h - 1);
        let mid = at(m + 30, m + 30);
        assert!(tl.r() > br.r() && br.r() > mid.r(), "{tl:?} {br:?} {mid:?}");
        // a shadow below the plate, none far away
        assert!(at(m + 30, m + h + 2).a() > 0);
        assert_eq!(at(0, 0).a(), 0);
    }

    #[test]
    fn the_light_theme_gets_a_hairline() {
        let _lock = crate::raster::THEME_LOCK.lock();
        theme::set_theme(theme::ThemeName::Daylight);
        assert!(Params::key(State::Normal).hairline > 0.0);
        theme::set_theme(theme::ThemeName::Midnight);
        assert_eq!(Params::key(State::Normal).hairline, 0.0);
    }

    #[test]
    fn the_outline_insets_keep_their_count() {
        let a = outline(0.0, 0.0, 100.0, 40.0, 10.0, 0.0, 4);
        let b = outline(0.0, 0.0, 100.0, 40.0, 10.0, 15.0, 4);
        assert_eq!(a.len(), b.len());
        // inset past the radius: the corner is a plain inset rect's corner
        let tl = b[2].0;
        assert!(
            (tl[0] - 15.0).abs() < 1e-3 && (tl[1] - 15.0).abs() < 1e-3,
            "{tl:?}"
        );
        // the outline's top-left corner sits on the arc
        let p = a[2].0;
        assert!(((p[0] - 10.0).hypot(p[1] - 10.0) - 10.0).abs() < 1e-3);
    }
}
