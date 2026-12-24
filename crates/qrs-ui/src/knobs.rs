//! Real knobs (the knob pack's renders, `crate::knob_art`) with their scale printed round them, and the gauges: the
//! accuracy ring, the tuner's arc and the level meters. Port of
//! rsplay/neu.py (`knob`, `_tick_ring`, `ring_gauge`, `_arc_band`,
//! `arc_gauge`, `meter`, `led_meter`): the numpy recipes run the same way, and what it draws with pygame (the
//! ticks, the arcs, the pointer and its rotation, the indicator line, the smoothscale of everything drawn at 3-4x)
//! goes through crate::raster::pg, pygame's own routines.

use std::sync::atomic::{AtomicU8, Ordering};

use egui::{Color32, Painter, Pos2, Rect};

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

    pub fn parse(s: &str) -> KnobStyle {
        match s {
            "pedal" => KnobStyle::Pedal,
            "chrome" => KnobStyle::Chrome,
            "vintage" => KnobStyle::Vintage,
            _ => KnobStyle::Amp,
        }
    }
}

static STYLE: AtomicU8 = AtomicU8::new(0);

/// The knob style chosen in Settings > Display.
pub fn set_style(s: KnobStyle) {
    STYLE.store(
        KnobStyle::ALL.iter().position(|k| *k == s).unwrap_or(0) as u8,
        Ordering::Relaxed,
    );
}

pub fn style() -> KnobStyle {
    KnobStyle::ALL[STYLE.load(Ordering::Relaxed) as usize % 4]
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
    let st = st.unwrap_or_else(style);
    let s = sc(p.pixels_per_point());
    let big_s = pxr(size, s).max(12);
    let u = u.clamp(0.0, 1.0) as f64;
    let deg = -135.0 + 270.0 * u;
    let small = size < 50.0;
    let r0 = big_s as f64 / 2.0 + pxr(if small { 5.0 } else { 8.0 }, s) as f64;
    let r1 = big_s as f64 / 2.0 + pxr(if small { 9.0 } else { 14.0 }, s) as f64;
    let boxw = (2.0 * r1 + pxr(8.0, s) as f64) as i32;
    if sc_.ticks {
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

/// The ring gauge's surface: radius `r`, width `w` (pixels), `q` of 400 lit.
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

/// A ring gauge (accuracy): a dark track all round and an arc of the accent from 12 o'clock, round ends.
pub fn ring_gauge(p: &Painter, center: Pos2, radius: f32, width: f32, u: f32, color: Option<Color32>) {
    let th = t();
    let color = color.unwrap_or(th.accent);
    let ppp = p.pixels_per_point();
    let s = sc(ppp);
    let (r, w) = (pxr(radius, s), pxr(width, s).max(2));
    let q = (u.clamp(0.0, 1.0) as f64 * 400.0).round_ties_even() as i32;
    let key = key_of(("ringg", r, w, q, ck(color), ck(th.unlit), s.to_bits()));
    let (tex, sz) = texture(p.ctx(), Store::Small, key, || make_ring_gauge(r, w, q, color, s));
    let (cx, cy) = (ipx(center.x, ppp), ipx(center.y, ppp));
    let (bw, bh) = (sz[0] as i32, sz[1] as i32);
    blit(
        p,
        tex,
        sz,
        (cx - bw / 2) as f32,
        (cy - bh / 2) as f32,
        Color32::WHITE,
    );
}

/// Where a ring gauge's lit band is, in points: its centre, inner and outer radius, and the share of the turn lit
/// from 12 o'clock (as `ring_gauge` draws it, quantised the same way; the round end caps lie beyond it).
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
    let q = (u.clamp(0.0, 1.0) as f64 * 400.0).round_ties_even() as i32;
    let boxw = 2 * r + 2 * w + pxr(10.0, s);
    // the texture's top left is (cx - boxw / 2, cy - boxw / 2) in pixels, the ring's centre boxw / 2.0 into it
    let at = |c: f32| (ipx(c, ppp) - boxw / 2) as f64 + boxw as f64 / 2.0;
    let (cx, cy) = (at(center.x), at(center.y));
    let k = 1.0 / ppp as f64;
    RingBand {
        center: Pos2::new((cx * k) as f32, (cy * k) as f32),
        r_in: (r as f64 * k) as f32,
        r_out: ((r + w) as f64 * k) as f32,
        frac: q as f32 / 400.0,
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

/// Input level, -60..0 dBFS, in a sunken groove: green, orange near the top, red at clipping.
pub fn meter(p: &Painter, peak: f32, rect: Rect) {
    let ppp = p.pixels_per_point();
    let s = sc(ppp);
    let r = PxRect::of(rect, ppp);
    inset_px(p, r, None, if r.h < pxr(10.0, s) { 2.0 } else { 3.0 }, Fill::Base);
    let lvl = level(peak);
    if lvl > 0.0 {
        let th = t();
        let col = if lvl < 0.85 {
            th.hit
        } else if lvl < 0.97 {
            th.warn
        } else {
            th.miss
        };
        let w = ((r.w as f64 * lvl) as i32).max(r.h);
        pill_px(p, PxRect { w, ..r }, col);
    }
}

/// Input level as a row of LED segments (green, orange near the top, red at clipping): `n` segments of a whole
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
            let frac = (i + 1) as f64 / n as f64;
            if frac < 0.8 {
                th.hit
            } else if frac < 0.95 {
                th.warn
            } else {
                th.miss
            }
        } else {
            th.unlit
        };
        rrect_px(p, seg, rad, col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The knobs' parts against rsplay.neu's own surfaces (QRS_NEU_DUMPS, see keys.rs).
    #[test]
    fn neu_parity_knobs() {
        let Ok(dir) = std::env::var("QRS_NEU_DUMPS") else {
            return;
        };
        let _lock = crate::raster::THEME_LOCK.lock();
        let s = 1440.0f64 / 1400.0;
        let mut bad = Vec::new();
        let mut n = 0;
        for th in theme::ThemeName::ALL {
            theme::set_theme(th);
            // a 64 knob (S = 66) and a 36 one (S = 37), at a few values
            for (size, sq, small) in [(64.0f64, 66, false), (36.0, 37, true)] {
                let r0 = sq as f64 / 2.0 + pxr(if small { 5.0 } else { 8.0 }, s) as f64;
                let r1 = sq as f64 / 2.0 + pxr(if small { 9.0 } else { 14.0 }, s) as f64;
                let boxw = (2.0 * r1 + pxr(8.0, s) as f64) as i32;
                for (lit, home) in [((0, 14), None), ((6, 10), Some(10)), ((0, 0), Some(10))] {
                    n += 1;
                    let name = format!("{}_ticks_{size}_{}_{}_{:?}", th.key(), lit.0, lit.1, home);
                    let got = tick_ring(boxw, r0, r1, 21, lit, if small { 1.6 } else { 2.0 }, home, s);
                    if let Some(e) = crate::raster::tests_cmp(&dir, &name, &got) {
                        bad.push(e);
                    }
                }
            }
            for (radius, width, u) in [
                (46.0f32, 9.0f32, 0.72f64),
                (38.0, 7.0, 0.15),
                (46.0, 9.0, 0.0),
                (46.0, 9.0, 1.0),
            ] {
                let (r, w) = (pxr(radius, s), pxr(width, s).max(2));
                let q = (u * 400.0).round_ties_even() as i32;
                n += 1;
                let name = format!("{}_ringg_{r}_{w}_{q}", th.key());
                if let Some(e) =
                    crate::raster::tests_cmp(&dir, &name, &make_ring_gauge(r, w, q, t().accent, s))
                {
                    bad.push(e);
                }
            }
            for (w, h) in [(267, 103), (300, 100), (226, 90)] {
                let rr = (74.0 * s).min(w as f64 * 0.42).min(h as f64 * 0.74);
                n += 1;
                let name = format!("{}_arcg_{w}_{h}", th.key());
                let got = make_arc_gauge(w, h, (h as f64 * 0.94) as i32, rr);
                if let Some(e) = crate::raster::tests_cmp(&dir, &name, &got) {
                    bad.push(e);
                }
            }
        }
        theme::set_theme(theme::ThemeName::Midnight);
        eprintln!("neu knobs parity: {n} cases");
        assert!(bad.is_empty(), "{} of {n} differ:\n{}", bad.len(), bad.join("\n"));
    }
}
