//! Real knobs (the knob pack's renders, `crate::knob_art`) with their scale printed round them, and the gauges: the
//! accuracy ring, the tuner's arc and the level meters. Port of
//! rsplay/neu.py (`knob`, `_tick_ring`, `ring_gauge`, `_arc_band`,
//! `arc_gauge`, `meter`, `led_meter`): the numpy recipes run the same way, and what it draws with pygame (the
//! ticks, the arcs, the pointer and its rotation, the indicator line, the smoothscale of everything drawn at 3-4x)
//! goes through crate::raster::pg, pygame's own routines.

use std::sync::atomic::Ordering;

use egui::{Color32, Mesh, Painter, Pos2, Rect};

use crate::paint::{
    Fill, PxRect, Store, blit, ck, cover, inset_px, ipx, key_of, pill_px, pxr, raised_px, rrect_px, sc,
    texture,
};
use crate::raster::pg::{self, Surf};
use crate::raster::{Image, mix};
use crate::theme::{self, t};
use crate::{glass::State, knob_art};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KnobStyle {
    Amp,
    Pedal,
    Chrome,
    Vintage,
}

impl KnobStyle {
    pub const ALL: [KnobStyle; 4] = [
        KnobStyle::Amp,
        KnobStyle::Pedal,
        KnobStyle::Chrome,
        KnobStyle::Vintage,
    ];

    /// Its pictures' name (`assets/knobs`).
    pub fn key(self) -> &'static str {
        match self {
            KnobStyle::Amp => "amp",
            KnobStyle::Pedal => "pedal",
            KnobStyle::Chrome => "chrome",
            KnobStyle::Vintage => "vintage",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            KnobStyle::Amp => "Amp gold",
            KnobStyle::Pedal => "Pedal black",
            KnobStyle::Chrome => "Chrome",
            KnobStyle::Vintage => "Vintage",
        }
    }
}

/// The app's own knobs (Speed, the guide's), where no style is asked for. Four were a choice in Settings until P62.10
/// (D1106, owner); the one they had picked stays.
pub const OWN: KnobStyle = KnobStyle::Pedal;

/// A dial's ticks as drawn, for screenshot mode's layout checker (P61: "Power master" sat on its dial's ticks, which a
/// check of texts alone can't see). Kept only once `keep_dials` was called.
#[derive(Clone, Copy, Debug)]
pub struct Dial {
    pub pass: u64,
    pub layer: egui::LayerId,
    /// The layer's shape index its ticks are painted at.
    pub at: usize,
    pub center: Pos2,
    /// The ticks' inner and outer radius (points); they go 135 degrees either side of 12 o'clock.
    pub r: (f32, f32),
}

static KEEP_DIALS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DIALS: std::sync::Mutex<Vec<Dial>> = std::sync::Mutex::new(Vec::new());

pub fn keep_dials() {
    KEEP_DIALS.store(true, Ordering::Relaxed);
}

/// The dials drawn in frame `pass` of `ctx`.
pub fn dials(pass: u64) -> Vec<Dial> {
    let a = DIALS.lock().unwrap_or_else(|e| e.into_inner());
    a.iter().filter(|d| d.pass == pass).copied().collect()
}

fn keep_dial(p: &Painter, c: (i32, i32), r0: f64, r1: f64) {
    if !KEEP_DIALS.load(Ordering::Relaxed) {
        return;
    }
    let ctx = p.ctx();
    let (pass, ppp) = (ctx.cumulative_pass_nr(), ctx.pixels_per_point());
    let layer = p.layer_id();
    let at = ctx.graphics(|g| g.get(layer).map_or(0, |l| l.next_idx().0));
    let mut a = DIALS.lock().unwrap_or_else(|e| e.into_inner());
    a.retain(|d| d.pass == pass);
    a.push(Dial {
        pass,
        layer,
        at,
        center: Pos2::new(c.0 as f32 / ppp, c.1 as f32 / ppp),
        r: (r0 as f32 / ppp, r1 as f32 / ppp),
    });
}

/// `_tick_ring`: the scale printed around a knob: n ticks, those in `lit` (a range of indices) in the accent with a
/// faint glow; `home` (a tick index) drawn longer. Drawn at 3x and smoothed.
fn tick_ring(
    boxw: i32,
    r0: f64,
    r1: f64,
    n: i32,
    lit: (i32, i32),
    width: f64,
    home: Option<i32>,
    s: f64,
) -> Image {
    let th = t();
    let ss = 3;
    let nn = boxw * ss;
    let mut surf = Surf::new(nn, nn);
    let mut lit_s = Surf::new(nn, nn);
    let c = nn as f64 / 2.0;
    let ssf = ss as f64;
    for i in 0..n {
        let a = (-135.0 + 270.0 * i as f64 / (n - 1).max(1) as f64).to_radians();
        let on = lit.0 <= i && i <= lit.1;
        let (mut ra, mut rb) = (r0, r1);
        if home == Some(i) {
            ra = r0 - (r1 - r0) * 0.35;
            rb = r1 + (r1 - r0) * 0.25;
        }
        let p0 = (c + ra * ssf * a.sin(), c - ra * ssf * a.cos());
        let p1 = (c + rb * ssf * a.sin(), c - rb * ssf * a.cos());
        let w = (((width + if on { 0.4 } else { 0.0 }) * ssf) as i32).max(2);
        let col = pg::rgb(if on {
            th.accent
        } else if home == Some(i) {
            th.text_2
        } else {
            th.knob_tick
        });
        for s_ in if on {
            vec![&mut surf, &mut lit_s]
        } else {
            vec![&mut surf]
        } {
            pg::line_f(s_, col, p0, p1, w);
            pg::circle(s_, col, p0, w as f64 / 2.0, 0);
            pg::circle(s_, col, p1, w as f64 / 2.0, 0);
        }
    }
    let out = surf.smoothscale(boxw, boxw);
    if lit.1 < lit.0 {
        return out.image();
    }
    let mut g = lit_s.smoothscale(boxw, boxw).gaussian_blur(pxr(2.0, s).max(1));
    g.fill_mult([255, 255, 255, (255.0 * th.glow_a as f64 * 1.6) as u8]);
    g.blit(&out, 0, 0);
    g.image()
}

/// What a knob shows round it.
#[derive(Clone, Copy, Debug)]
pub struct Scale {
    pub n: i32,
    /// For values either side of a centre (EQ gains): the lit ticks run from here, and its tick is drawn longer.
    pub zero: Option<f32>,
    /// A value whose tick is drawn longer (100% speed).
    pub home: Option<f32>,
    pub ticks: bool,
}

impl Default for Scale {
    fn default() -> Self {
        Scale {
            n: 21,
            zero: None,
            home: None,
            ticks: true,
        }
    }
}

/// A real knob `size` points across at `center` (`int(center)`), turned to `u` (0..1 over 270 degrees, 7 to 5
/// o'clock), with its scale printed round it. Returns the knob's rect.
pub fn knob(p: &Painter, center: Pos2, size: f32, u: f32, sc_: Scale, st: Option<KnobStyle>) -> Rect {
    knob_in(p, center, size, u, sc_, st, State::Normal)
}

/// `knob` hovered or held (the dark themes' baked knobs show it: their shadow, body and room; P34.8).
pub fn knob_in(
    p: &Painter,
    center: Pos2,
    size: f32,
    u: f32,
    sc_: Scale,
    st: Option<KnobStyle>,
    state: State,
) -> Rect {
    let ppp = p.pixels_per_point();
    knob_px(
        p,
        (ipx(center.x, ppp), ipx(center.y, ppp)),
        size,
        u,
        sc_,
        st,
        state,
    )
    .to_rect(ppp)
}

/// `knob` centred on whole pixels.
pub(crate) fn knob_px(
    p: &Painter,
    (cx, cy): (i32, i32),
    size: f32,
    u: f32,
    sc_: Scale,
    st: Option<KnobStyle>,
    state: State,
) -> PxRect {
    let st = st.unwrap_or(OWN);
    let s = sc(p.pixels_per_point());
    let big_s = pxr(size, s).max(12);
    let u = u.clamp(0.0, 1.0) as f64;
    let deg = -135.0 + 270.0 * u;
    let small = size < 50.0;
    let r0 = big_s as f64 / 2.0 + pxr(if small { 5.0 } else { 8.0 }, s) as f64;
    let r1 = big_s as f64 / 2.0 + pxr(if small { 9.0 } else { 14.0 }, s) as f64;
    let boxw = (2.0 * r1 + pxr(8.0, s) as f64) as i32;
    if sc_.ticks {
        keep_dial(p, (cx, cy), r0, r1);
        let steps = (sc_.n - 1) as f64;
        let idx = (u * steps).round_ties_even() as i32;
        let z = sc_.zero.map(|z| (z as f64 * steps).round_ties_even() as i32);
        let lit = match z {
            None => (0, idx),
            Some(z) => (idx.min(z), idx.max(z)),
        };
        let home = sc_
            .home
            .or(sc_.zero)
            .map(|h| (h as f64 * steps).round_ties_even() as i32);
        let width = if small { 1.6 } else { 2.0 };
        let key = key_of((
            "ticks",
            boxw,
            r0.to_bits(),
            r1.to_bits(),
            sc_.n,
            lit,
            small,
            home,
            theme::generation(),
            ck(t().accent),
        ));
        let (tex, sz) = texture(p.ctx(), Store::Small, key, || {
            tick_ring(boxw, r0, r1, sc_.n, lit, width, home, s)
        });
        blit(
            p,
            tex,
            sz,
            (cx - boxw / 2) as f32,
            (cy - boxw / 2) as f32,
            Color32::WHITE,
        );
    }
    let rect = PxRect {
        x: cx - big_s / 2,
        y: cy - big_s / 2,
        w: big_s,
        h: big_s,
    };
    // the pack's renders (P34.8), centred where the ticks are
    knob_art::draw(p, st, big_s, boxw, (cx - boxw / 2, cy - boxw / 2), deg, state);
    rect
}

/// `pygame.draw.aaline(screen, col, p0, p1, w)` (points in the screen's pixels, as f32).
fn aaline(p: &Painter, col: Color32, p0: (f32, f32), p1: (f32, f32), w: i32) {
    let (x0, x1) = (p0.0.min(p1.0).floor() as i32, p0.0.max(p1.0).ceil() as i32);
    let (y0, y1) = (p0.1.min(p1.1).floor() as i32, p0.1.max(p1.1).ceil() as i32);
    let pad = w + 3;
    let bx = PxRect {
        x: x0 - pad,
        y: y0 - pad,
        w: x1 - x0 + 2 * pad + 1,
        h: y1 - y0 + 2 * pad + 1,
    };
    // the shape at a position whole pixels away is the same (to f32 rounding)
    let fr = |v: f32, o: i32| ((v - o as f32) * 64.0).round() as i32;
    let key = key_of((
        "aaline",
        fr(p0.0, bx.x),
        fr(p0.1, bx.y),
        fr(p1.0, bx.x),
        fr(p1.1, bx.y),
        w,
        ck(col),
    ));
    let c = pg::rgb(col);
    cover(p, key, bx, |cv| pg::aaline(cv, c, p0, p1, w));
}

/// The ring gauge's dark track: radius `r`, width `w` (pixels), in its box (`ring_box`).
fn make_ring_track(r: i32, w: i32, s: f64) -> Image {
    let ss = 3;
    let boxw = ring_box(r, w, s);
    let n = boxw * ss;
    let mut track = Surf::new(n, n);
    let c = n as f64 / 2.0;
    pg::circle(
        &mut track,
        pg::rgb(t().unlit),
        (c, c),
        (r as f64 + w as f64 / 2.0) * ss as f64,
        w * ss,
    );
    track.smoothscale(boxw, boxw).image()
}

fn ring_box(r: i32, w: i32, s: f64) -> i32 {
    2 * r + 2 * w + pxr(10.0, s)
}

/// How far the lit arc's glow reaches past it (pixels): the blur's radius, and its kernel's reach.
fn ring_glow(s: f64) -> (i32, i32) {
    let sigma = pxr(3.0, s).max(1);
    (sigma, 2 * sigma)
}

/// The lit arc's end, straightened: the band runs down the picture (its width across, `m` of glow either side) from
/// a round cap whose centre is `m + w / 2` down, to where the glow no longer knows the end (the last row, which every
/// place further along looks like). `lit_strip` bends it round the ring, so a moving arc needs no new picture (D965).
fn make_ring_end(w: i32, color: Color32, s: f64, glow: f32) -> Image {
    let ss = 3;
    let (sigma, m) = ring_glow(s);
    let (nw, nh) = (w + 2 * m, 2 * m + w / 2 + 2);
    let mut big = Surf::new(nw * ss, nh * ss);
    let col = pg::rgb(color);
    let (wf, ssf) = (w as f64, ss as f64);
    let (x0, cy) = (m as f64 * ssf, (m as f64 + wf / 2.0) * ssf);
    pg::circle(&mut big, col, (x0 + wf * ssf / 2.0, cy), wf * ssf / 2.0, 0);
    // (past the bottom: an odd width's half pixel must not leave the last row, all of the arc, part covered)
    pg::rect(&mut big, col, (x0, cy, wf * ssf, (nh * ss) as f64), 0, 0);
    let lit = big.smoothscale(nw, nh);
    let mut out = lit.gaussian_blur(sigma);
    out.fill_mult([255, 255, 255, (255.0 * glow as f64 * 1.4) as u8]);
    out.blit(&lit, 0, 0);
    out.image()
}

/// The strip that carries `make_ring_end`'s picture round the ring: centre `c`, radius `r`, width `w` (pixels), `u`
/// of the turn lit from 12 o'clock. A mesh in pixels.
fn lit_strip(tex: egui::TextureId, c: (f64, f64), r: i32, w: i32, u: f64, s: f64) -> Mesh {
    let (_, m) = ring_glow(s);
    let (m, w) = (m as f64, w as f64);
    let (r0, r1, mid) = (r as f64 - m, r as f64 + w + m, r as f64 + w / 2.0);
    let rows = (2.0 * m + (w / 2.0).floor() + 2.0).max(1.0);
    let turn = std::f64::consts::TAU;
    let lit = u * turn;
    // a whole ring has no ends
    let whole = u * 400.0 >= 399.5;
    let end = if whole { 0.0 } else { (m + w / 2.0) / mid };
    let (a0, a1) = (-end, lit.min(turn) + end);
    // (flat pieces short enough that the edge stays within 0.05 px of the circle)
    let n = ((a1 - a0) / (2.0 * (0.1 / r1).sqrt())).ceil().max(2.0) as u32;
    let mut mesh = Mesh::with_texture(tex);
    // each half is measured from its own end; an even count puts a vertex where they meet
    let n = n + n % 2;
    for i in 0..=n {
        let a = a0 + (a1 - a0) * i as f64 / n as f64;
        let v = if whole {
            1.0
        } else {
            (a - a0).min(a1 - a) * mid / rows
        };
        for (r, x) in [(r0, 0.0), (r1, 1.0)] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: egui::pos2((c.0 + r * a.sin()) as f32, (c.1 - r * a.cos()) as f32),
                uv: egui::pos2(x, v as f32),
                color: Color32::WHITE,
            });
        }
        if i > 0 {
            let k = 2 * i;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    mesh
}

/// A ring gauge (accuracy): a dark track all round and an arc of the accent from 12 o'clock, round ends. Two pictures
/// whatever `u` is (D965: one a step of `u` was 6 ms of drawing in each frame of the count-in).
pub fn ring_gauge(p: &Painter, center: Pos2, radius: f32, width: f32, u: f32, color: Option<Color32>) {
    ring_gauge_glow(p, center, radius, width, u, color, t().glow_a);
}

/// `ring_gauge` with its glow's strength (0: flat, no light).
pub fn ring_gauge_glow(
    p: &Painter,
    center: Pos2,
    radius: f32,
    width: f32,
    u: f32,
    color: Option<Color32>,
    glow: f32,
) {
    let th = t();
    let color = color.unwrap_or(th.accent);
    let ppp = p.pixels_per_point();
    let s = sc(ppp);
    let (r, w) = (pxr(radius, s), pxr(width, s).max(2));
    let key = key_of(("ringtrack", r, w, ck(th.unlit), s.to_bits()));
    let (tex, sz) = texture(p.ctx(), Store::Small, key, || make_ring_track(r, w, s));
    let (cx, cy) = (ipx(center.x, ppp), ipx(center.y, ppp));
    let (x, y) = (cx - sz[0] as i32 / 2, cy - sz[1] as i32 / 2);
    blit(p, tex, sz, x as f32, y as f32, Color32::WHITE);
    let u = u.clamp(0.0, 1.0) as f64;
    if u * 400.0 < 0.5 {
        return;
    }
    let key = key_of(("ringend", w, ck(color), glow.to_bits(), s.to_bits()));
    let (tex, _) = texture(p.ctx(), Store::Small, key, || make_ring_end(w, color, s, glow));
    let half = ring_box(r, w, s) as f64 / 2.0;
    let mut mesh = lit_strip(tex, (x as f64 + half, y as f64 + half), r, w, u, s);
    for v in &mut mesh.vertices {
        v.pos = egui::pos2(v.pos.x / ppp, v.pos.y / ppp);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// The lit ring's resin, top to foot (the seek bar's), its light and how far that reaches (points).
const RESIN: [Color32; 2] = [Color32::from_rgb(255, 205, 105), Color32::from_rgb(226, 150, 40)];
const RESIN_LIGHT: Color32 = Color32::from_rgb(255, 176, 60);
const RESIN_REACH: f32 = 24.0;

/// The results ring lit from inside (P61 R2, D1029), laid over `ring_gauge`'s arc at `k` of its strength (0-1): the
/// seek bar's resin round the turn, a highlight along the side facing the light, and its light thrown on the card
/// both ways. Vertex colours only: no texture, whatever `u` and `k` are.
pub fn ring_lit(p: &Painter, band: &RingBand, k: f32) {
    let k = k.clamp(0.0, 1.0);
    let u = band.frac;
    if k <= 0.0 || u <= 0.002 {
        return;
    }
    let ppp = p.pixels_per_point();
    let dark = t().dark;
    let (r0, r1) = (band.r_in, band.r_out);
    let (mid, half) = ((r0 + r1) / 2.0, (r1 - r0) / 2.0);
    let turn = std::f32::consts::TAU;
    let whole = u * 400.0 >= 399.5;
    let mut mesh = Mesh::default();
    // a strip round the arc, reaching `wide` points either side of the band's middle: a row of vertices at each of
    // `rows` (offsets from the middle), coloured by (the angle, how far from the arc); its ends are half circles
    let mut strip = |rows: &[f32], color: &dyn Fn(f32, f32) -> Color32, wide: f32| {
        let (a0, a1) = (0.0, if whole { turn } else { u * turn });
        let over = if whole { 0.0 } else { wide / mid };
        let n = (((a1 - a0 + 2.0 * over) / 0.035).ceil() as usize).max(8);
        let base = mesh.vertices.len() as u32;
        let m = rows.len() as u32;
        for i in 0..=n {
            let a = a0 - over + (a1 - a0 + 2.0 * over) * i as f32 / n as f32;
            // how far past the arc's end this ray is, in points: the rows close in on the end's centre as a circle
            let past = ((a0 - a).max(a - a1).max(0.0)) * mid;
            for off in rows {
                let f = off.abs().max(1e-3);
                let round = (1.0 - (past / f).min(1.0).powi(2)).sqrt();
                let r = mid + off * round;
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: egui::pos2(band.center.x + r * a.sin(), band.center.y - r * a.cos()),
                    uv: egui::epaint::WHITE_UV,
                    color: color(a, f.max(past)),
                });
            }
        }
        for i in 0..n as u32 {
            for j in 0..m - 1 {
                let q = base + i * m + j;
                mesh.add_triangle(q, q + 1, q + m);
                mesh.add_triangle(q + 1, q + m + 1, q + m);
            }
        }
    };
    // the light it throws
    let reach = crate::units::px(RESIN_REACH);
    let glow_rows: Vec<f32> = (-6..=6)
        .map(|i| {
            let f = i as f32 / 6.0;
            f.signum()
                * if i == 0 {
                    0.0
                } else {
                    half * 0.9 + reach * (f.abs() - 1.0 / 6.0) * 1.2
                }
        })
        .collect();
    let top_a = if dark { 0.22 } else { 0.30 };
    let far = half * 0.9 + reach;
    strip(
        &glow_rows,
        &|_, far| {
            let d = ((far - half * 0.9).max(0.0) / reach).min(1.0);
            RESIN_LIGHT.gamma_multiply(k * top_a * (1.0 - d) * (1.0 - d))
        },
        far,
    );
    // the resin, with an anti-aliased edge half a pixel either side
    let aa = 0.5 / ppp;
    let rows = [-half - aa, -half + aa, half - aa, half + aa];
    let foot = if dark {
        RESIN[1]
    } else {
        Color32::from_rgb(214, 132, 22)
    };
    strip(
        &rows,
        &|a, far| {
            if far > half {
                return Color32::TRANSPARENT;
            }
            let v = (1.0 - a.cos()) / 2.0;
            crate::raster::mix(RESIN[0], foot, v).gamma_multiply(k)
        },
        half + aa,
    );
    // the highlight: outside at the upper left, inside at the lower right, gone where the band runs with the light
    let lw = half * 0.26;
    let at = half * 0.42;
    let n = ((u * turn / 0.035).ceil() as usize).max(8);
    let base = mesh.vertices.len() as u32;
    for i in 0..=n {
        let a = u * turn * i as f32 / n as f32;
        let s = (a + turn / 8.0).cos();
        // (fades in and out at the arc's ends)
        let ends = if whole {
            1.0
        } else {
            ((a.min(u * turn - a)) * mid / half).clamp(0.0, 1.0)
        };
        let c = Color32::from_rgb(255, 244, 214).gamma_multiply(k * 0.55 * s.abs().powf(1.4) * ends);
        for (off, on) in [(-lw, false), (0.0, true), (lw, false)] {
            let r = mid + at * s + off;
            mesh.vertices.push(egui::epaint::Vertex {
                pos: egui::pos2(band.center.x + r * a.sin(), band.center.y - r * a.cos()),
                uv: egui::epaint::WHITE_UV,
                color: if on { c } else { Color32::TRANSPARENT },
            });
        }
        if i > 0 {
            let q = base + 3 * (i as u32 - 1);
            for j in 0..2 {
                mesh.add_triangle(q + j, q + j + 1, q + j + 3);
                mesh.add_triangle(q + j + 1, q + j + 4, q + j + 3);
            }
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

/// A mark across a ring gauge's band at `u` of the turn (the old best's place): a line `w` points wide, a little
/// longer than the band is broad, with a dark edge either side so it shows on the lit arc and on the bare track.
pub fn ring_tick(p: &Painter, band: &RingBand, u: f32, w: f32) {
    let a = u.clamp(0.0, 1.0) * std::f32::consts::TAU;
    let dir = egui::vec2(a.sin(), -a.cos());
    let over = crate::units::px(3.0);
    let seg = |o: f32| {
        [
            band.center + dir * (band.r_in - o),
            band.center + dir * (band.r_out + o),
        ]
    };
    let line = crate::units::px_line(w);
    p.line_segment(
        seg(over + line * 0.5),
        egui::Stroke::new(line * 2.0, Color32::from_rgba_unmultiplied(40, 22, 4, 170)),
    );
    p.line_segment(
        seg(over),
        egui::Stroke::new(line, Color32::from_rgb(255, 246, 226)),
    );
}

/// Where a ring gauge's lit band is, in points: its centre, inner and outer radius, and the share of the turn lit
/// from 12 o'clock (as `ring_gauge` draws it; the round end caps lie beyond it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingBand {
    pub center: Pos2,
    pub r_in: f32,
    pub r_out: f32,
    pub frac: f32,
}

/// The lit band `ring_gauge(p, center, radius, width, u, _)` draws.
pub fn ring_band(ppp: f32, center: Pos2, radius: f32, width: f32, u: f32) -> RingBand {
    let s = sc(ppp);
    let (r, w) = (pxr(radius, s), pxr(width, s).max(2));
    let boxw = ring_box(r, w, s);
    // the texture's top left is (cx - boxw / 2, cy - boxw / 2) in pixels, the ring's centre boxw / 2.0 into it
    let at = |c: f32| (ipx(c, ppp) - boxw / 2) as f64 + boxw as f64 / 2.0;
    let (cx, cy) = (at(center.x), at(center.y));
    let k = 1.0 / ppp as f64;
    RingBand {
        center: Pos2::new((cx * k) as f32, (cy * k) as f32),
        r_in: (r as f64 * k) as f32,
        r_out: ((r + w) as f64 * k) as f32,
        frac: u.clamp(0.0, 1.0),
    }
}

/// `_arc_band`: the band between radii r0 and r1 from angle a0 to a1 (degrees, clockwise from 12 o'clock), with round
/// ends when `caps`.
fn arc_band(s: &mut Surf, c: (f64, f64), r0: f64, r1: f64, a0: f64, a1: f64, col: pg::Rgba, caps: bool) {
    let steps = ((((a1 - a0).abs() / 2.0) as i32) + 1).max(2);
    let mut outer = Vec::with_capacity(steps as usize + 1);
    let mut inner = Vec::with_capacity(steps as usize + 1);
    for i in 0..=steps {
        let a = (a0 + (a1 - a0) * i as f64 / steps as f64).to_radians();
        outer.push((c.0 + r1 * a.sin(), c.1 - r1 * a.cos()));
        inner.push((c.0 + r0 * a.sin(), c.1 - r0 * a.cos()));
    }
    outer.extend(inner.into_iter().rev());
    pg::polygon(s, col, &outer, 0);
    if caps {
        let (rm, w) = ((r0 + r1) / 2.0, (r1 - r0) / 2.0);
        for a in [a0.to_radians(), a1.to_radians()] {
            pg::circle(s, col, (c.0 + rm * a.sin(), c.1 - rm * a.cos()), w, 0);
        }
    }
}

/// The tuner dial's surface, `w` x `h` pixels, its centre `cy` down, the arc's radius `rr` (pixels).
fn make_arc_gauge(w: i32, h: i32, cy: i32, rr: f64) -> Image {
    let th = t();
    let k = rr / 74.0;
    let ss = 3;
    let ssf = ss as f64;
    let (bw, bh) = (w.max(1), h.max(1));
    let mut big = Surf::new(bw * ss, bh * ss);
    let c = (bw as f64 * ssf / 2.0, cy as f64 * ssf);
    let (r0, r1) = ((rr - 4.0 * k) * ssf, (rr + 4.0 * k) * ssf);
    arc_band(&mut big, c, r0, r1, -90.0, 90.0, pg::rgb(th.unlit), true);
    let mut zone = Surf::new(bw * ss, bh * ss);
    arc_band(&mut zone, c, r0, r1, -9.0, 9.0, pg::rgb(th.hit), false);
    zone.fill_mult([255, 255, 255, 150]);
    big.blit(&zone, 0, 0);
    for i in 0..11 {
        let a = (-90.0 + 18.0 * i as f64).to_radians();
        let r1 = if i == 5 { 92.0 } else { 88.0 } * k;
        let p0 = (c.0 + 82.0 * k * ssf * a.sin(), c.1 - 82.0 * k * ssf * a.cos());
        let p1 = (c.0 + r1 * ssf * a.sin(), c.1 - r1 * ssf * a.cos());
        let col = pg::rgb(if i == 5 { th.text_2 } else { th.bar_line });
        pg::line_f(&mut big, col, p0, p1, ((1.6 * k * ssf) as i32).max(2));
    }
    big.smoothscale(bw, bh).image()
}

/// The tuner's dial in rect (about 300 x 100): a dark arc from -50 to +50 cents with the in-tune zone and a tick
/// every 10 cents, and a needle at `cents` (none when nothing is heard) on a small hub.
pub fn arc_gauge(p: &Painter, rect: Rect, cents: Option<f32>, color: Color32) {
    let ppp = p.pixels_per_point();
    let s = sc(ppp);
    let pr = PxRect::of(rect, ppp);
    let th = t();
    let rr = (74.0 * s).min(pr.w as f64 * 0.42).min(pr.h as f64 * 0.74);
    let k = rr / 74.0;
    let (cx, cy) = (pr.x + pr.w / 2, pr.y + (pr.h as f64 * 0.94) as i32);
    let key = key_of((
        "arcg",
        pr.w,
        pr.h,
        (rr * 10.0).round_ties_even() as i64,
        theme::generation(),
    ));
    let (tex, sz) = texture(p.ctx(), Store::Small, key, || {
        make_arc_gauge(pr.w, pr.h, cy - pr.y, rr)
    });
    blit(p, tex, sz, pr.x as f32, pr.y as f32, Color32::WHITE);
    if let Some(cents) = cents {
        let a = ((cents as f64 / 50.0).clamp(-1.0, 1.0) * 90.0).to_radians();
        let (cxf, cyf) = (cx as f64, cy as f64);
        let p0 = (
            (cxf + 12.0 * k * a.sin()) as f32,
            (cyf - 12.0 * k * a.cos()) as f32,
        );
        let p1 = (
            (cxf + 70.0 * k * a.sin()) as f32,
            (cyf - 70.0 * k * a.cos()) as f32,
        );
        let halo = mix(color, th.screen, 0.72);
        aaline(p, halo, p0, p1, ((7.0 * k) as i32).max(3));
        aaline(p, color, p0, p1, ((3.0 * k) as i32).max(2));
    }
    let hub = ((18.0 * k) as i32).max(8);
    raised_px(
        p,
        PxRect {
            x: cx - hub / 2,
            y: cy - hub / 2,
            w: hub,
            h: hub,
        },
        None,
        3.0,
        Fill::Base,
        0,
    );
}

fn level(peak: f32) -> f64 {
    if peak <= 1e-5 {
        0.0
    } else {
        ((20.0 * (peak as f64).log10() + 60.0) / 60.0).clamp(0.0, 1.0)
    }
}

/// One scale for every input meter (D1053, R3 M8): green, amber from here (dBFS), red in the last 3 dB. A level the
/// guitar setup calls good (to -4) never shows red.
pub const METER_AMBER_DB: f64 = -9.0;
pub const METER_RED_DB: f64 = -3.0;

/// The colour of a level, or of a meter's segment by its middle (dBFS).
pub fn meter_color(db: f64) -> Color32 {
    let th = t();
    if db >= METER_RED_DB {
        th.miss
    } else if db >= METER_AMBER_DB {
        th.warn
    } else {
        th.hit
    }
}

/// Input level, -60..0 dBFS, in a sunken groove, coloured by `meter_color`.
pub fn meter(p: &Painter, peak: f32, rect: Rect) {
    let ppp = p.pixels_per_point();
    let s = sc(ppp);
    let r = PxRect::of(rect, ppp);
    inset_px(p, r, None, if r.h < pxr(10.0, s) { 2.0 } else { 3.0 }, Fill::Base);
    let lvl = level(peak);
    if lvl > 0.0 {
        let col = meter_color(lvl * 60.0 - 60.0);
        let w = ((r.w as f64 * lvl) as i32).max(r.h);
        pill_px(p, PxRect { w, ..r }, col);
    }
}

/// Input level as a row of LED segments (coloured by `meter_color`): `n` segments of a whole
/// pixel width `max(2, (w - gap (n - 1)) // n)`, `max(1, px(2))` apart, corners `max(1, px(1))`.
pub fn led_meter(p: &Painter, peak: f32, rect: Rect, n: usize) {
    let ppp = p.pixels_per_point();
    let s = sc(ppp);
    let th = t();
    let r = PxRect::of(rect, ppp);
    let lvl = level(peak);
    let n = n.max(1) as i32;
    let gap = pxr(2.0, s).max(1);
    let w = ((r.w - gap * (n - 1)).div_euclid(n)).max(2);
    let on = (lvl * n as f64).round_ties_even() as i32;
    let rad = pxr(1.0, s).max(1);
    for i in 0..n {
        let seg = PxRect {
            x: r.x + i * (w + gap),
            y: r.y,
            w,
            h: r.h,
        };
        let col = if i < on {
            meter_color((i as f64 + 0.5) / n as f64 * 60.0 - 60.0)
        } else {
            th.unlit
        };
        rrect_px(p, seg, rad, col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ring gauge as the Python app draws it, one picture a step: what `ring_gauge` must look like. Radius `r`, width `w` (pixels), `q` of 400 lit.
    fn make_ring_gauge(r: i32, w: i32, q: i32, color: Color32, s: f64) -> Image {
        let th = t();
        let ss = 3;
        let boxw = 2 * r + 2 * w + pxr(10.0, s);
        let n = boxw * ss;
        let mut track = Surf::new(n, n);
        let c = n as f64 / 2.0;
        let (rf, wf, ssf) = (r as f64, w as f64, ss as f64);
        pg::circle(
            &mut track,
            pg::rgb(th.unlit),
            (c, c),
            (rf + wf / 2.0) * ssf,
            w * ss,
        );
        let mut lit = Surf::new(n, n);
        let col = pg::rgb(color);
        if q > 0 {
            let steps = q.max(2);
            let mut pts_o = Vec::with_capacity(steps as usize + 1);
            let mut pts_i = Vec::with_capacity(steps as usize + 1);
            for i in 0..=steps {
                let a = (360.0 * (q as f64 / 400.0) * i as f64 / steps as f64).to_radians();
                pts_o.push((c + (rf + wf) * ssf * a.sin(), c - (rf + wf) * ssf * a.cos()));
                pts_i.push((c + rf * ssf * a.sin(), c - rf * ssf * a.cos()));
            }
            pts_o.extend(pts_i.into_iter().rev());
            pg::polygon(&mut lit, col, &pts_o, 0);
            for a_ in [0.0, (360.0 * q as f64 / 400.0).to_radians()] {
                let mid = (rf + wf / 2.0) * ssf;
                pg::circle(
                    &mut lit,
                    col,
                    (c + mid * a_.sin(), c - mid * a_.cos()),
                    wf * ssf / 2.0,
                    0,
                );
            }
        }
        let mut out = track.smoothscale(boxw, boxw);
        let g = lit.smoothscale(boxw, boxw);
        let mut glow = g.gaussian_blur(pxr(3.0, s).max(1));
        glow.fill_mult([255, 255, 255, (255.0 * th.glow_a as f64 * 1.4) as u8]);
        out.blit(&glow, 0, 0);
        out.blit(&g, 0, 0);
        out.image()
    }

    /// `mesh` with its texture `img`, over `under`, as the GPU draws it: bilinear, clamped, one sample a pixel.
    fn draw_mesh(under: &Image, img: &Image, mesh: &Mesh) -> Vec<[f32; 4]> {
        let pre = |i: &Image| -> Vec<[f32; 4]> {
            let one = |c: &[u8]| {
                let a = c[3] as f32 / 255.0;
                [c[0] as f32 * a, c[1] as f32 * a, c[2] as f32 * a, c[3] as f32]
            };
            i.rgba.chunks(4).map(one).collect()
        };
        let (mut out, tex) = (pre(under), pre(img));
        let at = |x: f32, y: f32| {
            let (x, y) = (x * img.w as f32 - 0.5, y * img.h as f32 - 0.5);
            let get = |x: f32, y: f32| {
                let cx = x.clamp(0.0, img.w as f32 - 1.0) as usize;
                tex[y.clamp(0.0, img.h as f32 - 1.0) as usize * img.w + cx]
            };
            let (fx, fy) = (x - x.floor(), y - y.floor());
            let (x, y) = (x.floor(), y.floor());
            let (a, b, c, d) = (get(x, y), get(x + 1.0, y), get(x, y + 1.0), get(x + 1.0, y + 1.0));
            std::array::from_fn::<f32, 4, _>(|i| {
                (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy
            })
        };
        for tri in mesh.indices.chunks(3) {
            let v: Vec<_> = tri.iter().map(|&i| mesh.vertices[i as usize]).collect();
            let edge = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
            let area = edge(v[0].pos, v[1].pos, v[2].pos);
            let span = |f: fn(&Pos2) -> f32, n: usize| {
                let lo = v.iter().map(|q| f(&q.pos)).fold(f32::MAX, f32::min);
                let hi = v.iter().map(|q| f(&q.pos)).fold(f32::MIN, f32::max);
                (lo.max(0.0) as usize)..(hi.max(0.0) as usize + 1).min(n)
            };
            for y in span(|q| q.y, under.h) {
                for x in span(|q| q.x, under.w) {
                    let p = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                    let k: [f32; 3] =
                        std::array::from_fn(|i| edge(v[(i + 1) % 3].pos, v[(i + 2) % 3].pos, p) / area);
                    if k.iter().any(|&q| q < 0.0) {
                        continue;
                    }
                    let uv = |f: fn(&Pos2) -> f32| (0..3).map(|i| k[i] * f(&v[i].uv)).sum::<f32>();
                    let c = at(uv(|q| q.x), uv(|q| q.y));
                    let d = &mut out[y * under.w + x];
                    for i in 0..4 {
                        d[i] = c[i] + d[i] * (1.0 - c[3] / 255.0);
                    }
                }
            }
        }
        out
    }

    /// D965: the ring from two pictures looks as the one-picture-a-step ring did, dark and light: they differ only in
    /// the half-covered pixels along the arc's edge (the old ones were darker, a dirty line on Daylight). Odd and even
    /// band widths.
    #[test]
    fn the_ring_looks_as_it_did() {
        let _lock = crate::raster::THEME_LOCK.lock();
        let mut worst = Vec::new();
        for th in [theme::ThemeName::Midnight, theme::ThemeName::Daylight] {
            theme::set_theme(th);
            for s in [0.7, 1.33] {
                for (radius, width) in [(40.0, 8.0), (64.0, 12.0)] {
                    let (r, w) = (pxr(radius, s), pxr(width, s).max(2));
                    for q in [4, 263, 400] {
                        let want = make_ring_gauge(r, w, q, t().accent, s);
                        let half = ring_box(r, w, s) as f64 / 2.0;
                        let u = q as f64 / 400.0;
                        let mesh = lit_strip(egui::TextureId::default(), (half, half), r, w, u, s);
                        let got = draw_mesh(
                            &make_ring_track(r, w, s),
                            &make_ring_end(w, t().accent, s, t().glow_a),
                            &mesh,
                        );
                        let (mut sum, mut far) = (0.0f64, 0usize);
                        for (g, c) in got.iter().zip(want.rgba.chunks(4)) {
                            let a = c[3] as f32 / 255.0;
                            let d = (0..3).map(|i| (g[i] - c[i] as f32 * a).abs()).fold(0.0, f32::max);
                            sum += d as f64;
                            far += (d > 48.0) as usize;
                        }
                        let mean = sum / got.len() as f64;
                        let share = far as f64 / got.len() as f64;
                        worst.push((mean, share, format!("{th:?} s {s} r {radius} q {q}")));
                    }
                }
            }
        }
        theme::set_theme(theme::ThemeName::Midnight);
        worst.sort_by(|a, b| b.0.total_cmp(&a.0));
        assert!(
            worst.iter().all(|w| w.0 < 2.5 && w.1 < 0.01),
            "{:#?}",
            &worst[..6]
        );
    }

    /// D965: a ring moving for 60 frames (the count-in) makes its two pictures once.
    #[test]
    fn a_moving_ring_makes_two_textures() {
        let _lock = crate::raster::THEME_LOCK.lock();
        let ctx = egui::Context::default();
        let mut made = 0;
        for i in 0..60 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let p = ui.ctx().layer_painter(egui::LayerId::background());
                ring_gauge(
                    &p,
                    egui::pos2(200.0, 150.0),
                    60.0,
                    8.0,
                    1.0 - i as f32 / 60.0,
                    None,
                );
            });
            // (the font atlas is a texture of its own)
            let new = out.textures_delta.set.iter();
            made += new.filter(|(id, _)| **id != egui::TextureId::default()).count();
            out.textures_delta.clear();
        }
        assert!((1..=2).contains(&made), "{made} textures");
    }

    /// The texture names a knob's shapes use, drawn in a real egui pass.
    fn drawn_textures(ctx: &egui::Context, st: KnobStyle, state: State) -> Vec<String> {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let p = ui.ctx().layer_painter(egui::LayerId::background());
            knob_in(
                &p,
                egui::pos2(200.0, 150.0),
                34.0,
                0.4,
                Scale::default(),
                Some(st),
                state,
            );
        });
        out.textures_delta.clear();
        let tm = ctx.tex_manager();
        let tm = tm.read();
        out.shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Mesh(m) => {
                    Some(tm.meta(m.texture_id).map(|x| x.name.clone()).unwrap_or_default())
                }
                _ => None,
            })
            .collect()
    }

    /// Every theme draws the pack's renders (P34.8; Daylight too since P54.17).
    #[test]
    fn every_theme_gets_the_baked_knobs() {
        let _lock = crate::raster::THEME_LOCK.lock();
        let ctx = egui::Context::default();
        for st in KnobStyle::ALL {
            theme::set_theme(theme::ThemeName::Daylight);
            let day = drawn_textures(&ctx, st, State::Normal);
            assert!(day.iter().any(|n| n.starts_with("knob-")), "{day:?}");
            theme::set_theme(theme::ThemeName::Midnight);
            let dark = drawn_textures(&ctx, st, State::Normal);
            assert!(dark.iter().any(|n| n.starts_with("knob-")), "{dark:?}");
            // the ticks stay code (the old path's texture), the room is the hall's
            assert!(dark[0].starts_with("neu-"));
            assert!(dark.iter().any(|n| n.starts_with("hall-")));
            // hover: the shadow for it and the body's 6 % added
            let hot = drawn_textures(&ctx, st, State::Hover);
            assert_eq!(hot.len(), dark.len() + 1);
            assert!(hot.iter().any(|n| n.contains("Shadow(Hover)")));
        }
        theme::set_theme(theme::ThemeName::Midnight);
    }
}
