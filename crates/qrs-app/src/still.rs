//! The painter behind `drawn.rs` (P61, D1046): an electric guitar (or bass) with its cable, a small audio interface, a
//! strip of faders, a studio speaker, and a crate of records, each painted once into a picture with tiny-skia. Every
//! object is an invented one: no maker's outline, headstock or name, no real record's cover. The light comes from the
//! upper left, as on the gear. Only tiny-skia here, no egui, so a picture can be made and looked at on its own.
//! New code (no Python source).

use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap,
    Point, RadialGradient, Rect, SpreadMode, Stroke, Transform,
};

type C3 = [f32; 3];

const fn hx(h: u32) -> C3 {
    [
        ((h >> 16) & 255) as f32,
        ((h >> 8) & 255) as f32,
        (h & 255) as f32,
    ]
}

fn mix(a: C3, b: C3, k: f32) -> C3 {
    let k = k.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}

/// `c` lit by `k`: over 0 towards white, under 0 towards black.
fn lit(c: C3, k: f32) -> C3 {
    if k >= 0.0 {
        mix(c, [255.0; 3], k)
    } else {
        mix(c, [0.0; 3], -k)
    }
}

/// A colour between stops (`at` rising).
fn ramp(stops: &[(f32, C3)], x: f32) -> C3 {
    let mut last = stops[0];
    for &s in stops {
        if x < s.0 {
            return mix(last.1, s.1, (x - last.0) / (s.0 - last.0).max(1e-4));
        }
        last = s;
    }
    last.1
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 13;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Smooth noise, 0 to 1, a cell a unit.
fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let s = |v: f32| v * v * (3.0 - 2.0 * v);
    let (fx, fy) = (s(x - xi), s(y - yi));
    let (xi, yi) = (xi as i32, yi as i32);
    let a = hash(xi, yi, seed) + (hash(xi + 1, yi, seed) - hash(xi, yi, seed)) * fx;
    let b = hash(xi, yi + 1, seed) + (hash(xi + 1, yi + 1, seed) - hash(xi, yi + 1, seed)) * fx;
    a + (b - a) * fy
}

/// Oiled walnut, its grain along x: the colour at (x, y), a figure about every `s`.
fn walnut(x: f32, y: f32, s: f32, seed: u32) -> C3 {
    // rings cut along their length: long, slowly wandering lines
    let bend = noise(x / (s * 9.0), y / (s * 2.2), seed) * 5.0;
    let ring = ((y / s * 1.15 + bend) * std::f32::consts::TAU * 0.5).sin() * 0.5 + 0.5;
    let fine = noise(x / (s * 3.0), y / (s * 0.09), seed ^ 7);
    let pore = noise(x / (s * 0.9), y / (s * 0.05), seed ^ 19);
    let broad = noise(x / (s * 6.0), y / (s * 3.0), seed ^ 3);
    let k = 0.34 * ring.powf(1.6) + 0.30 * fine + 0.36 * broad;
    let c = ramp(
        &[
            (0.0, hx(0x5A3820)),
            (0.35, hx(0x7E5030)),
            (0.65, hx(0x9C6A41)),
            (1.0, hx(0xB98553)),
        ],
        k,
    );
    if pore > 0.80 {
        lit(c, -(pore - 0.80) * 1.3)
    } else {
        c
    }
}

// -- the canvas ---------------------------------------------------------------------------------------------------

/// A picture in the making, drawn in its own units (`t` takes them to pixels).
pub struct Canvas {
    pm: Pixmap,
    t: Transform,
}

fn colour(c: C3, a: f32) -> Color {
    Color::from_rgba8(
        c[0].clamp(0.0, 255.0) as u8,
        c[1].clamp(0.0, 255.0) as u8,
        c[2].clamp(0.0, 255.0) as u8,
        (a.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

fn flat(c: C3, a: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(colour(c, a));
    p.anti_alias = true;
    p
}

fn stops(s: &[(f32, C3, f32)]) -> Vec<GradientStop> {
    s.iter()
        .map(|&(o, c, a)| GradientStop::new(o, colour(c, a)))
        .collect()
}

fn along(a: (f32, f32), b: (f32, f32), s: &[(f32, C3, f32)]) -> Paint<'static> {
    let sh = LinearGradient::new(
        Point::from_xy(a.0, a.1),
        Point::from_xy(b.0, b.1),
        stops(s),
        SpreadMode::Pad,
        Transform::identity(),
    );
    match sh {
        Some(shader) => Paint {
            shader,
            anti_alias: true,
            ..Default::default()
        },
        None => flat(s[0].1, s[0].2),
    }
}

/// A ball's shading: lit from the upper left, out to `r`.
fn round(c: (f32, f32), r: f32, s: &[(f32, C3, f32)]) -> Paint<'static> {
    let sh = RadialGradient::new(
        Point::from_xy(c.0 - r * 0.36, c.1 - r * 0.42),
        0.0,
        Point::from_xy(c.0, c.1),
        r,
        stops(s),
        SpreadMode::Pad,
        Transform::identity(),
    );
    match sh {
        Some(shader) => Paint {
            shader,
            anti_alias: true,
            ..Default::default()
        },
        None => flat(s[0].1, s[0].2),
    }
}

fn path(f: impl FnOnce(&mut PathBuilder)) -> Option<Path> {
    let mut b = PathBuilder::new();
    f(&mut b);
    b.finish()
}

fn circle(c: (f32, f32), r: f32) -> Option<Path> {
    PathBuilder::from_circle(c.0, c.1, r)
}

fn oval(c: (f32, f32), rx: f32, ry: f32) -> Option<Path> {
    PathBuilder::from_oval(Rect::from_ltrb(c.0 - rx, c.1 - ry, c.0 + rx, c.1 + ry)?)
}

/// A box with true round corners.
fn slab(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = r * 0.552_285;
    path(|b| {
        b.move_to(x + r, y);
        b.line_to(x + w - r, y);
        b.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
        b.line_to(x + w, y + h - r);
        b.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
        b.line_to(x + r, y + h);
        b.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
        b.line_to(x, y + r);
        b.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
        b.close();
    })
}

fn line(a: (f32, f32), b: (f32, f32)) -> Option<Path> {
    path(|p| {
        p.move_to(a.0, a.1);
        p.line_to(b.0, b.1);
    })
}

fn stroke(w: f32, cap: LineCap) -> Stroke {
    Stroke {
        width: w,
        line_cap: cap,
        line_join: LineJoin::Round,
        ..Default::default()
    }
}

impl Canvas {
    /// `w` x `h` units, `k` pixels a unit.
    pub fn new(w: f32, h: f32, k: f32) -> Option<Canvas> {
        Some(Canvas {
            pm: Pixmap::new((w * k).round().max(2.0) as u32, (h * k).round().max(2.0) as u32)?,
            t: Transform::from_scale(k, k),
        })
    }

    pub fn finish(self) -> Pixmap {
        self.pm
    }

    /// Draws `f` with the units moved by `t` first.
    fn with(&mut self, t: Transform, f: impl FnOnce(&mut Canvas)) {
        let was = self.t;
        self.t = was.pre_concat(t);
        f(self);
        self.t = was;
    }

    /// Pixels a unit.
    fn k(&self) -> f32 {
        (self.t.sx * self.t.sx + self.t.ky * self.t.ky).sqrt()
    }

    fn fill(&mut self, p: Option<Path>, paint: &Paint) {
        if let Some(p) = p {
            self.pm.fill_path(&p, paint, FillRule::Winding, self.t, None);
        }
    }

    /// A line `w` units wide, never thinner than most of a pixel (it goes faint instead).
    fn draw(&mut self, p: Option<Path>, w: f32, paint: &Paint, cap: LineCap) {
        let Some(p) = p else { return };
        let least = 0.7 / self.k();
        let mut pt = paint.clone();
        if w < least {
            pt.shader.apply_opacity(w / least);
        }
        self.pm
            .stroke_path(&p, &pt, &stroke(w.max(least), cap), self.t, None);
    }

    fn hair(&mut self, a: (f32, f32), b: (f32, f32), w: f32, c: C3, al: f32) {
        self.draw(line(a, b), w, &flat(c, al), LineCap::Butt);
    }

    fn mask(&self, p: &Path) -> Option<Mask> {
        let mut m = Mask::new(self.pm.width(), self.pm.height())?;
        m.fill_path(p, FillRule::Winding, true, self.t);
        Some(m)
    }

    /// `p` filled a pixel at a time: `f` gives the colour and how much of it at a place in the canvas's units.
    fn shade(&mut self, p: Option<Path>, f: impl Fn(f32, f32) -> (C3, f32)) {
        let Some(p) = p else { return };
        let (Some(m), Some(back)) = (self.mask(&p), self.t.invert()) else {
            return;
        };
        let Some(b) = p.bounds().transform(self.t) else {
            return;
        };
        let (w, h) = (self.pm.width() as i32, self.pm.height() as i32);
        let (x0, x1) = (
            (b.left() as i32 - 1).clamp(0, w),
            (b.right() as i32 + 2).clamp(0, w),
        );
        let (y0, y1) = (
            (b.top() as i32 - 1).clamp(0, h),
            (b.bottom() as i32 + 2).clamp(0, h),
        );
        let data = self.pm.data_mut();
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y * w + x) as usize;
                let cov = m.data()[i];
                if cov == 0 {
                    continue;
                }
                let mut at = Point::from_xy(x as f32 + 0.5, y as f32 + 0.5);
                back.map_point(&mut at);
                let (c, a) = f(at.x, at.y);
                over(&mut data[i * 4..i * 4 + 4], c, a * cov as f32 / 255.0);
            }
        }
    }

    /// `p`'s soft shadow, moved by (`dx`, `dy`) and blurred over `blur` units.
    fn shadow(&mut self, p: Option<Path>, dx: f32, dy: f32, blur: f32, a: f32) {
        let Some(p) = p else { return };
        let (w, h) = (self.pm.width() as usize, self.pm.height() as usize);
        let k = self.k();
        let mut m = match Mask::new(w as u32, h as u32) {
            Some(m) => m,
            None => return,
        };
        // (moved in the picture, not along the object: the light stays where it is when a thing is tilted)
        m.fill_path(&p, FillRule::Winding, true, self.t.post_translate(dx * k, dy * k));
        let r = ((blur * k / 2.0).round() as usize).max(1);
        let mut v: Vec<f32> = m.data().iter().map(|&b| b as f32 / 255.0).collect();
        for _ in 0..2 {
            v = box_blur(&v, w, h, r, true);
            v = box_blur(&v, w, h, r, false);
        }
        let data = self.pm.data_mut();
        for (i, s) in v.iter().enumerate() {
            if *s > 0.002 {
                over(&mut data[i * 4..i * 4 + 4], [0.0; 3], s * a);
            }
        }
    }

    /// A knob seen from the front: its skirt, its cap and a pointer at `turn` degrees (0 straight up).
    fn knob(&mut self, c: (f32, f32), r: f32, cap: C3, mark: C3, turn: f32) {
        self.shadow(circle(c, r), r * 0.14, r * 0.26, r * 0.5, 0.55);
        self.fill(
            circle(c, r),
            &along(
                (c.0 - r, c.1 - r),
                (c.0 + r, c.1 + r),
                &[(0.0, lit(cap, 0.10), 1.0), (1.0, lit(cap, -0.55), 1.0)],
            ),
        );
        let q = r * 0.80;
        self.fill(
            circle(c, q),
            &round(
                c,
                q * 1.25,
                &[
                    (0.0, lit(cap, 0.55), 1.0),
                    (0.35, lit(cap, 0.12), 1.0),
                    (0.8, lit(cap, -0.12), 1.0),
                    (1.0, lit(cap, -0.32), 1.0),
                ],
            ),
        );
        let a = turn.to_radians();
        let at = |d: f32| (c.0 + a.sin() * d, c.1 - a.cos() * d);
        self.draw(
            line(at(r * 0.22), at(r * 0.84)),
            r * 0.17,
            &flat(mark, 1.0),
            LineCap::Round,
        );
    }

    /// A slotted screw's head.
    fn screw(&mut self, c: (f32, f32), r: f32) {
        self.fill(
            circle((c.0 + r * 0.12, c.1 + r * 0.22), r * 1.12),
            &flat([0.0; 3], 0.35),
        );
        self.fill(
            circle(c, r),
            &round(
                c,
                r * 1.2,
                &[
                    (0.0, hx(0xF6F3EA), 1.0),
                    (0.6, hx(0xB7B2A6), 1.0),
                    (1.0, hx(0x6E6A62), 1.0),
                ],
            ),
        );
        self.hair(
            (c.0 - r * 0.62, c.1 + r * 0.4),
            (c.0 + r * 0.62, c.1 - r * 0.4),
            r * 0.26,
            hx(0x3A3732),
            0.85,
        );
    }
}

fn over(px: &mut [u8], c: C3, a: f32) {
    let a = a.clamp(0.0, 1.0);
    for i in 0..3 {
        px[i] = (c[i].clamp(0.0, 255.0) * a + px[i] as f32 * (1.0 - a) + 0.5) as u8;
    }
    px[3] = (255.0 * a + px[3] as f32 * (1.0 - a) + 0.5) as u8;
    // (premultiplied: no channel over its alpha after rounding)
    for i in 0..3 {
        px[i] = px[i].min(px[3]);
    }
}

fn box_blur(v: &[f32], w: usize, h: usize, r: usize, across: bool) -> Vec<f32> {
    let mut out = vec![0.0; v.len()];
    let (n, lines, step, next) = if across { (w, h, 1, w) } else { (h, w, w, 1) };
    let span = (2 * r + 1) as f32;
    for l in 0..lines {
        let o = l * next;
        let mut sum: f32 = (0..r.min(n)).map(|i| v[o + i * step]).sum();
        for i in 0..n {
            if i + r < n {
                sum += v[o + (i + r) * step];
            }
            if i > r {
                sum -= v[o + (i - r - 1) * step];
            }
            out[o + i * step] = sum / span;
        }
    }
    out
}

// -- the guitar -------------------------------------------------------------------------------------------------------

/// What hangs on the wall.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axe {
    Guitar,
    Bass4,
    Bass5,
}

/// The instrument lies with its head to the right, in millimetres: x along the strings from the bridge saddles, y
/// down (the thin strings below).
struct Build {
    scale: f32,
    strings: usize,
    /// Half the fingerboard's width at the nut and at its end over the body.
    nut: f32,
    end: f32,
    /// Half the strings' spread at the bridge.
    spread: f32,
    /// Where the fingerboard ends, over the body.
    board: f32,
    frets: usize,
    head: f32,
}

impl Axe {
    fn build(self) -> Build {
        match self {
            Axe::Guitar => Build {
                scale: 628.0,
                strings: 6,
                nut: 21.5,
                end: 28.5,
                spread: 25.5,
                board: 170.0,
                frets: 22,
                head: 178.0,
            },
            Axe::Bass4 | Axe::Bass5 => Build {
                scale: 780.0,
                strings: if self == Axe::Bass4 { 4 } else { 5 },
                nut: if self == Axe::Bass4 { 21.0 } else { 23.5 },
                end: if self == Axe::Bass4 { 30.0 } else { 33.0 },
                spread: if self == Axe::Bass4 { 27.0 } else { 31.0 },
                board: 226.0,
                frets: 21,
                head: if self == Axe::Bass4 { 186.0 } else { 214.0 },
            },
        }
    }
}

/// The body's outline: offset, two horns, the upper one longer. An outline of our own.
fn body() -> Option<Path> {
    path(|b| {
        b.move_to(-122.0, -6.0);
        b.cubic_to(-124.0, -92.0, -72.0, -164.0, 6.0, -165.0);
        b.cubic_to(66.0, -166.0, 98.0, -121.0, 150.0, -118.0);
        b.cubic_to(200.0, -115.0, 236.0, -150.0, 284.0, -148.0);
        b.cubic_to(326.0, -146.0, 333.0, -108.0, 298.0, -92.0);
        b.cubic_to(262.0, -76.0, 236.0, -70.0, 234.0, -28.0);
        b.line_to(234.0, 28.0);
        b.cubic_to(235.0, 62.0, 246.0, 72.0, 262.0, 84.0);
        b.cubic_to(288.0, 103.0, 280.0, 133.0, 248.0, 135.0);
        b.cubic_to(200.0, 138.0, 172.0, 104.0, 124.0, 108.0);
        b.cubic_to(76.0, 112.0, 48.0, 161.0, -24.0, 163.0);
        b.cubic_to(-90.0, 164.0, -120.0, 84.0, -122.0, -6.0);
        b.close();
    })
}

/// Whether (x, y) is inside the closed line `pts`.
fn inside(pts: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut inn = false;
    for k in 0..pts.len() {
        let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
        if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1) {
            inn = !inn;
        }
    }
    inn
}

/// The binding's width (units), and how much of a pixel at depth `d` is lacquer, not binding (`px` the pixel's size
/// in units): the edge between them is blended over the one pixel it crosses (D1090; it was a hard cut, a stair).
const BINDING: f32 = 5.2;
fn past_binding(d: f32, px: f32) -> f32 {
    ((d - BINDING) / px.max(1e-3) + 0.5).clamp(0.0, 1.0)
}

/// How far inside `p` each place is, in units, on a grid of `step`: the burst follows the outline by it.
struct Depth {
    x0: f32,
    y0: f32,
    step: f32,
    w: usize,
    d: Vec<f32>,
}

impl Depth {
    fn of(p: &Path, step: f32) -> Depth {
        use tiny_skia::PathSegment::*;
        let mut pts: Vec<(f32, f32)> = Vec::new();
        let mut at = (0.0, 0.0);
        for s in p.segments() {
            match s {
                MoveTo(q) | LineTo(q) => {
                    let n = 6;
                    for i in 1..=n {
                        let t = i as f32 / n as f32;
                        if !pts.is_empty() {
                            pts.push((at.0 + (q.x - at.0) * t, at.1 + (q.y - at.1) * t));
                        }
                    }
                    if pts.is_empty() {
                        pts.push((q.x, q.y));
                    }
                    at = (q.x, q.y);
                }
                CubicTo(a, b, c) => {
                    for i in 1..=20 {
                        let t = i as f32 / 20.0;
                        let u = 1.0 - t;
                        let f = |p0: f32, p1: f32, p2: f32, p3: f32| {
                            u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3
                        };
                        pts.push((f(at.0, a.x, b.x, c.x), f(at.1, a.y, b.y, c.y)));
                    }
                    at = (c.x, c.y);
                }
                QuadTo(_, c) => {
                    pts.push((c.x, c.y));
                    at = (c.x, c.y);
                }
                Close => {}
            }
        }
        let b = p.bounds();
        let w = (b.width() / step).ceil() as usize + 3;
        let h = (b.height() / step).ceil() as usize + 3;
        let (x0, y0) = (b.left() - step, b.top() - step);
        let mut d = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                let (x, y) = (x0 + i as f32 * step, y0 + j as f32 * step);
                let mut best = f32::MAX;
                for k in 0..pts.len() {
                    let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
                    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
                    let t =
                        (((x - a.0) * vx + (y - a.1) * vy) / (vx * vx + vy * vy).max(1e-6)).clamp(0.0, 1.0);
                    let (dx, dy) = (x - a.0 - vx * t, y - a.1 - vy * t);
                    best = best.min(dx * dx + dy * dy);
                }
                // (outside it's less than nothing: read between two places astride the outline, the depth stayed too
                // big, and the binding's inner edge waved with the grid)
                d.push(if inside(&pts, x, y) {
                    best.sqrt()
                } else {
                    -best.sqrt()
                });
            }
        }
        Depth { x0, y0, step, w, d }
    }

    fn at(&self, x: f32, y: f32) -> f32 {
        let (fx, fy) = ((x - self.x0) / self.step, (y - self.y0) / self.step);
        let (i, j) = (fx.max(0.0) as usize, fy.max(0.0) as usize);
        let g = |i: usize, j: usize| {
            let k = j * self.w + i.min(self.w - 1);
            self.d.get(k).or(self.d.last()).copied().unwrap_or(0.0)
        };
        let (u, v) = ((fx - i as f32).clamp(0.0, 1.0), (fy - j as f32).clamp(0.0, 1.0));
        let a = g(i, j) + (g(i + 1, j) - g(i, j)) * u;
        let b = g(i, j + 1) + (g(i + 1, j + 1) - g(i, j + 1)) * u;
        a + (b - a) * v
    }
}

/// The guitar's box in millimetres, before it's tilted: left, top, right, bottom.
pub fn axe_box(axe: Axe) -> (f32, f32, f32, f32) {
    let b = axe.build();
    (-124.0, -168.0, b.scale + b.head + 4.0, 166.0)
}

/// Where the cable's plug goes in, in millimetres, on the lower edge of the body.
const JACK: (f32, f32) = (-84.0, 129.0);

impl Canvas {
    fn axe(&mut self, axe: Axe) {
        let g = axe.build();
        // everything's shadow on the card behind
        self.shadow(body(), 7.0, 16.0, 20.0, 0.50);
        self.shadow(
            slab(200.0, -20.0, g.scale + g.head - 210.0, 40.0, 6.0),
            7.0,
            16.0,
            16.0,
            0.42,
        );
        self.headstock(axe, &g);
        self.body(axe);
        self.neck(&g);
        self.fittings(axe, &g);
        self.strings(&g);
    }

    fn body(&mut self, axe: Axe) {
        let Some(outline) = body() else { return };
        let depth = Depth::of(&outline, 5.0);
        // a burst: honey at the heart, amber, oxblood, near black at the edge; a bass wears it darker
        let burst: [(f32, C3); 6] = if axe == Axe::Guitar {
            [
                (0.0, hx(0x24090A)),
                (10.0, hx(0x4A1210)),
                (26.0, hx(0x9A3417)),
                (46.0, hx(0xD5782A)),
                (72.0, hx(0xEFAA4C)),
                (110.0, hx(0xF8C978)),
            ]
        } else {
            [
                (0.0, hx(0x160A08)),
                (12.0, hx(0x2E120C)),
                (30.0, hx(0x6B2A14)),
                (52.0, hx(0xA85624)),
                (78.0, hx(0xCB823C)),
                (110.0, hx(0xDA9C56)),
            ]
        };
        let one = 1.0 / self.k();
        self.shade(Some(outline.clone()), |x, y| {
            let d = depth.at(x, y);
            let wood = past_binding(d, one);
            let e = 3.0;
            let (gx, gy) = (
                (depth.at(x + e, y) - depth.at(x - e, y)) / (2.0 * e),
                (depth.at(x, y + e) - depth.at(x, y - e)) / (2.0 * e),
            );
            // which way the edge faces (the light from the upper left): +1 to the light
            let face = (gx * 0.50 + gy * 0.86).clamp(-1.0, 1.0);
            // cream binding, round over its edge
            let cream = mix(hx(0xE9DCBB), hx(0xFFF6DE), 0.5 + 0.5 * face);
            let cream = lit(
                cream,
                -0.30 * (1.0 - smooth(0.0, 2.6, d)) - 0.16 * (0.5 - 0.5 * face),
            );
            if wood <= 0.0 {
                return (cream, 1.0);
            }
            let d = (d - BINDING).max(0.0);
            // two bookmatched halves of figured maple under the lacquer
            let my = y.abs();
            let sway = noise(x / 90.0, my / 60.0, 5) * 26.0 + my * 0.16;
            let fig = ((x + sway) / 7.6 + 2.2 * noise(x / 34.0, my / 90.0, 11)).sin();
            let fig = fig * (0.45 + 0.75 * noise(x / 40.0, my / 34.0, 23));
            let grain = noise(x / 70.0, y / 1.5, 31) - 0.5;
            let mut c = ramp(&burst, d + 5.0 * (noise(x / 50.0, y / 50.0, 41) - 0.5));
            let open = smooth(12.0, 60.0, d);
            c = lit(c, (0.105 * fig + 0.05 * grain) * (0.30 + 0.70 * open));
            // the carve: the top falls away to its edge
            let slope = 1.0 - smooth(0.0, 34.0, d);
            c = lit(c, slope * face * if face > 0.0 { 0.34 } else { 0.30 });
            // the lacquer's shine: a broad soft light across the upper bout, a crisp one along the lit edge
            let sheen = (-((x * 0.42 + y * 0.90 + 92.0) / 46.0).powi(2)).exp();
            c = lit(c, 0.20 * sheen * smooth(4.0, 30.0, d));
            let rim = (-((d - 9.0) / 3.6).powi(2)).exp() * smooth(0.25, 0.95, face);
            c = lit(c, 0.42 * rim);
            (mix(cream, c, wood), 1.0)
        });
        // the line between binding and lacquer, and the outside edge
        self.draw(Some(outline), 1.3, &flat(hx(0x1A0D08), 0.65), LineCap::Round);
    }

    fn headstock(&mut self, axe: Axe, g: &Build) {
        let (n, l) = (g.scale, g.head);
        let w = if axe == Axe::Guitar { 39.0 } else { 44.0 };
        // a slim paddle, its end cut on the slant with a shallow scoop
        let shape = path(|b| {
            b.move_to(n - 6.0, -g.nut);
            b.cubic_to(n + 16.0, -g.nut, n + 20.0, -w, n + 48.0, -w - 1.0);
            b.line_to(n + l - 20.0, -w + 6.0);
            b.cubic_to(
                n + l - 4.0,
                -w + 7.0,
                n + l + 3.0,
                -w + 18.0,
                n + l - 3.0,
                -w + 30.0,
            );
            b.cubic_to(n + l - 12.0, -4.0, n + l - 16.0, 6.0, n + l - 20.0, w - 18.0);
            b.cubic_to(
                n + l - 22.0,
                w - 9.0,
                n + l - 28.0,
                w - 5.0,
                n + l - 38.0,
                w - 4.0,
            );
            b.line_to(n + 48.0, w + 1.0);
            b.cubic_to(n + 20.0, w, n + 16.0, g.nut, n - 6.0, g.nut);
            b.close();
        });
        // the tuners' buttons and shafts, under the head's edge
        for (x, y, s) in pegs(g) {
            let out = w - 3.0 - (x - n) * 0.02;
            let y1 = s * out;
            let _ = y;
            self.fill(
                slab(
                    x - 3.2,
                    if s > 0.0 { y1 - 2.0 } else { y1 - 15.0 },
                    6.4,
                    17.0,
                    1.5,
                ),
                &along(
                    (x - 3.2, 0.0),
                    (x + 3.2, 0.0),
                    &[
                        (0.0, hx(0x8E8A80), 1.0),
                        (0.4, hx(0xF5F2EA), 1.0),
                        (1.0, hx(0x6B675F), 1.0),
                    ],
                ),
            );
            let c = (x, y1 + s * 21.0);
            let (rx, ry) = if axe == Axe::Guitar {
                (10.5, 8.5)
            } else {
                (14.0, 10.0)
            };
            self.shadow(oval(c, rx, ry), 2.0, 4.0, 5.0, 0.35);
            self.fill(
                oval(c, rx, ry),
                &round(
                    c,
                    rx * 1.15,
                    &[
                        (0.0, hx(0xFFF8E6), 1.0),
                        (0.55, hx(0xE8D9B4), 1.0),
                        (1.0, hx(0xA48F64), 1.0),
                    ],
                ),
            );
        }
        self.shade(shape.clone(), |x, y| {
            // black lacquer over the wood, a lift of light along the upper edge
            let c = mix(hx(0x2A1512), hx(0x170B0A), smooth(-w, w, y));
            let g = noise(x / 30.0, y / 1.4, 3) - 0.5;
            let sheen = (-((x - n - 70.0 + y * 0.8) / 26.0).powi(2)).exp();
            (lit(c, 0.05 * g + 0.14 * sheen), 1.0)
        });
        self.draw(shape, 2.6, &flat(hx(0xE4D5AF), 0.95), LineCap::Round);
        // a small cream pick set in the face, where a maker's name would be
        let c = (n + l - 34.0, 1.0);
        self.fill(
            path(|b| {
                b.move_to(c.0 - 9.0, c.1);
                b.cubic_to(c.0 - 4.0, c.1 - 6.0, c.0 + 2.0, c.1 - 10.0, c.0 + 6.0, c.1 - 8.0);
                b.cubic_to(c.0 + 10.0, c.1 - 5.0, c.0 + 10.0, c.1 + 5.0, c.0 + 6.0, c.1 + 8.0);
                b.cubic_to(c.0 + 2.0, c.1 + 10.0, c.0 - 4.0, c.1 + 6.0, c.0 - 9.0, c.1);
                b.close();
            }),
            &along(
                (c.0, c.1 - 9.0),
                (c.0, c.1 + 9.0),
                &[(0.0, hx(0xF6D58C), 1.0), (1.0, hx(0xC48A34), 1.0)],
            ),
        );
        for (x, y, _) in pegs(g) {
            self.fill(circle((x + 0.8, y + 1.8), 7.4), &flat([0.0; 3], 0.45));
            self.fill(
                circle((x, y), 6.8),
                &round(
                    (x, y),
                    7.6,
                    &[
                        (0.0, hx(0xFFFDF6), 1.0),
                        (0.5, hx(0xC9C4B8), 1.0),
                        (1.0, hx(0x716C62), 1.0),
                    ],
                ),
            );
            self.fill(
                circle((x, y), 3.4),
                &along(
                    (x, y - 3.4),
                    (x, y + 3.4),
                    &[(0.0, hx(0x8C877C), 1.0), (1.0, hx(0xF4F1E8), 1.0)],
                ),
            );
        }
    }

    fn neck(&mut self, g: &Build) {
        let half = |x: f32| g.end + (g.nut - g.end) * (x - g.board) / (g.scale - g.board);
        let board = path(|b| {
            b.move_to(g.board, -g.end);
            b.line_to(g.scale, -g.nut);
            b.line_to(g.scale, g.nut);
            b.line_to(g.board, g.end);
            b.close();
        });
        // its shadow on the body
        self.shadow(slab(g.board, -g.end, 66.0, g.end * 2.0, 1.0), 2.0, 5.0, 7.0, 0.55);
        self.shade(board.clone(), |x, y| {
            let c = ramp(
                &[(0.0, hx(0x2A1A14)), (0.5, hx(0x4A2E22)), (1.0, hx(0x6B4330))],
                0.5 * noise(x / 60.0, y / 2.4, 71) + 0.35 * noise(x / 18.0, y / 0.8, 72) + 0.2,
            );
            // (a gentle radius: the middle catches the light, the lower edge turns away)
            let k = y / half(x);
            (
                lit(c, 0.09 * (1.0 - (k + 0.35).powi(2)) - 0.18 * smooth(0.3, 1.0, k)),
                1.0,
            )
        });
        // cream binding down both sides
        for s in [-1.0, 1.0] {
            let c = if s < 0.0 { hx(0xFBEFD0) } else { hx(0xC9B88F) };
            self.draw(
                line((g.board, s * (g.end - 1.1)), (g.scale, s * (g.nut - 1.1))),
                2.4,
                &flat(c, 1.0),
                LineCap::Butt,
            );
        }
        self.hair(
            (g.board + 1.0, -g.end),
            (g.board + 1.0, g.end),
            2.2,
            hx(0xF1E4C2),
            1.0,
        );
        let fret = |n: usize| g.scale * 2f32.powf(-(n as f32) / 12.0);
        // inlays: pearl blocks, one a fret on the usual ones, two short ones at the octave
        for n in [3usize, 5, 7, 9, 12, 15, 17, 19, 21] {
            if n > g.frets || fret(n) < g.board {
                continue;
            }
            let (a, b) = (fret(n), fret(n - 1));
            let (m, w) = ((a + b) / 2.0, (b - a) * 0.30);
            let hh = half(m) * if n == 12 { 0.24 } else { 0.40 };
            let spots: &[f32] = if n == 12 { &[-0.44, 0.44] } else { &[0.0] };
            for s in spots {
                let cy = s * half(m);
                self.shade(slab(m - w, cy - hh, 2.0 * w, 2.0 * hh, 2.2), |x, y| {
                    let k = noise(x / 6.0 + y / 9.0, y / 7.0, 90 + n as u32);
                    (mix(hx(0xD8D2C4), hx(0xFFFDF4), k), 0.94)
                });
            }
        }
        for n in 1..=g.frets {
            let x = fret(n);
            if x < g.board + 2.0 {
                break;
            }
            let h = half(x) - 0.6;
            self.hair((x + 1.1, -h), (x + 1.1, h), 1.6, [0.0; 3], 0.45);
            self.draw(
                line((x, -h), (x, h)),
                1.9,
                &along(
                    (x, -h),
                    (x, h),
                    &[
                        (0.0, hx(0xFFFFFF), 1.0),
                        (0.45, hx(0xD9D5CA), 1.0),
                        (1.0, hx(0x8F8A7F), 1.0),
                    ],
                ),
                LineCap::Butt,
            );
        }
        // the nut
        self.fill(
            slab(g.scale - 2.5, -g.nut - 0.6, 5.5, 2.0 * g.nut + 1.2, 1.0),
            &along(
                (0.0, -g.nut),
                (0.0, g.nut),
                &[(0.0, hx(0xFFF8E4), 1.0), (1.0, hx(0xC9B78C), 1.0)],
            ),
        );
    }

    fn fittings(&mut self, axe: Axe, g: &Build) {
        let nickel = |x0: f32, x1: f32| {
            along(
                (x0, 0.0),
                (x1, 0.0),
                &[
                    (0.0, hx(0x8F8B82), 1.0),
                    (0.28, hx(0xFBF9F2), 1.0),
                    (0.6, hx(0xC6C1B5), 1.0),
                    (1.0, hx(0x77736A), 1.0),
                ],
            )
        };
        let at: &[f32] = if axe == Axe::Guitar {
            &[139.0, 47.0]
        } else {
            &[150.0, 66.0]
        };
        for &x in at {
            let (w, h) = if axe == Axe::Guitar {
                (43.0, 77.0)
            } else {
                (36.0, 92.0)
            };
            let ring = slab(x - w / 2.0, -h / 2.0, w, h, 5.0);
            self.shadow(ring.clone(), 1.5, 3.5, 6.0, 0.55);
            if axe == Axe::Guitar {
                // a cream ring round a nickel cover with one row of screws
                self.fill(
                    ring,
                    &along(
                        (0.0, -h / 2.0),
                        (0.0, h / 2.0),
                        &[(0.0, hx(0xFFF5DA), 1.0), (1.0, hx(0xD3C194), 1.0)],
                    ),
                );
                let (cw, ch) = (w - 9.0, h - 11.0);
                self.fill(
                    slab(x - cw / 2.0 - 0.8, -ch / 2.0 - 0.8, cw + 1.6, ch + 1.6, 4.0),
                    &flat(hx(0x4A3C24), 0.8),
                );
                self.shade(slab(x - cw / 2.0, -ch / 2.0, cw, ch, 3.6), |px, py| {
                    // polished: the room's light in a slanted band
                    let k = (px - x) * 0.9 + py * 0.55;
                    let c = ramp(
                        &[
                            (-40.0, hx(0x9C978C)),
                            (-20.0, hx(0xF7F4EC)),
                            (-6.0, hx(0xD5D0C5)),
                            (12.0, hx(0xA39E93)),
                            (20.0, hx(0xE9E5DB)),
                            (40.0, hx(0x7F7A70)),
                        ],
                        k,
                    );
                    (c, 1.0)
                });
                for i in 0..6 {
                    let y = (i as f32 - 2.5) * 10.0;
                    self.fill(circle((x + 8.5, y + 0.5), 2.7), &flat(hx(0x4E4A42), 0.8));
                    self.fill(circle((x + 8.3, y), 2.1), &flat(hx(0xEDE9DE), 1.0));
                }
            } else {
                // a plain black bar
                self.fill(
                    ring,
                    &along(
                        (x - w / 2.0, -h / 2.0),
                        (x + w / 2.0, h / 2.0),
                        &[
                            (0.0, hx(0x4B4846), 1.0),
                            (0.4, hx(0x232120), 1.0),
                            (1.0, hx(0x121110), 1.0),
                        ],
                    ),
                );
                for s in [-1.0, 1.0] {
                    self.screw((x, s * (h / 2.0 - 7.0)), 3.0);
                }
            }
        }
        // the bridge and the bar the strings start from
        let bh = g.spread + 13.0;
        for (x, w, h) in [(-34.0, 15.0, bh + 4.0), (0.0, 13.0, bh)] {
            let bar = slab(x - w / 2.0, -h, w, 2.0 * h, w * 0.45);
            self.shadow(bar.clone(), 2.0, 5.0, 6.0, 0.6);
            self.fill(bar, &nickel(x - w / 2.0, x + w / 2.0));
            for s in [-1.0, 1.0] {
                self.screw((x, s * (h - 5.0)), 4.6);
            }
        }
        for i in 0..g.strings {
            let y = string_y(g, i, g.spread);
            self.fill(slab(-4.0, y - 2.6, 8.0, 5.2, 0.8), &flat(hx(0x6E6A60), 0.9));
            self.fill(slab(-4.0, y - 2.6, 5.5, 4.2, 0.8), &flat(hx(0xF2EEE3), 0.95));
        }
        // the knobs, amber as the app's own, and the switch
        let knobs: &[(f32, f32, f32)] = &[(22.0, 106.0, -40.0), (-30.0, 118.0, 30.0)];
        for &(x, y, turn) in knobs {
            self.knob((x, y), 14.5, hx(0xE2A23C), hx(0x3A1A0A), turn);
        }
        if axe == Axe::Guitar {
            let c = (214.0, -98.0);
            self.shadow(circle(c, 13.0), 1.0, 3.0, 5.0, 0.4);
            self.fill(
                circle(c, 13.0),
                &along(
                    (c.0 - 9.0, c.1 - 9.0),
                    (c.0 + 9.0, c.1 + 9.0),
                    &[(0.0, hx(0xFFF5DA), 1.0), (1.0, hx(0xCDBB8E), 1.0)],
                ),
            );
            self.fill(circle(c, 5.6), &flat(hx(0x57534B), 1.0));
            let tip = (c.0 - 8.0, c.1 + 5.0);
            self.draw(line(c, tip), 4.2, &flat(hx(0xE6E2D8), 1.0), LineCap::Round);
            self.fill(
                circle(tip, 4.6),
                &round(
                    tip,
                    5.0,
                    &[
                        (0.0, hx(0xFFFBEF), 1.0),
                        (0.6, hx(0xF0DFB4), 1.0),
                        (1.0, hx(0xA98F58), 1.0),
                    ],
                ),
            );
        }
        for c in [(-114.0, -6.0), (296.0, -120.0)] {
            self.screw(c, 6.4);
        }
    }

    fn strings(&mut self, g: &Build) {
        let pegs = pegs(g);
        for i in 0..g.strings {
            let (y0, y1) = (string_y(g, i, g.spread), string_y(g, i, g.nut - 4.0));
            // the thick ones above
            let w = 2.0 - 1.25 * i as f32 / (g.strings - 1) as f32;
            let w = if g.strings < 6 { w * 1.5 } else { w };
            // (from the bridge's bar over the saddles, along the neck, on to its own post)
            let peg = pegs[i];
            let run = path(|b| {
                b.move_to(-30.0, y0);
                b.line_to(0.0, y0);
                b.line_to(g.scale, y1);
                b.line_to(peg.0, peg.1 - peg.2 * 5.0);
            });
            let low = Transform::from_translate(0.0, 2.2);
            self.with(low, |c| {
                c.draw(run.clone(), w, &flat([0.0; 3], 0.34), LineCap::Butt)
            });
            let c = if i < g.strings / 2 {
                hx(0xE8D3A2)
            } else {
                hx(0xF1F0EC)
            };
            self.draw(run, w, &flat(c, 0.95), LineCap::Round);
        }
    }
}

/// String `i`'s y (0 the thickest, on top) where the strings spread over `half`.
fn string_y(g: &Build, i: usize, half: f32) -> f32 {
    -half + 2.0 * half * i as f32 / (g.strings - 1) as f32
}

/// Each string's post: x, y and which side of the head it's on.
fn pegs(g: &Build) -> Vec<(f32, f32, f32)> {
    let n = g.strings;
    let up = n.div_ceil(2);
    let gap = if n == 6 { 40.0 } else { 52.0 };
    let first = g.scale + if n == 6 { 48.0 } else { 52.0 };
    let y = if n == 6 { 23.0 } else { 26.0 };
    (0..n)
        .map(|i| {
            // (the outer strings to the nearest posts)
            let (k, s) = if i < up { (i, -1.0) } else { (n - 1 - i, 1.0) };
            (first + k as f32 * gap, s * (y - k as f32 * 1.2), s)
        })
        .collect()
}

// -- cables ------------------------------------------------------------------------------------------------------------

impl Canvas {
    /// A cable along `run`, `w` thick: woven cloth in `c`, or plain rubber.
    fn cable(&mut self, run: Option<Path>, w: f32, c: C3, woven: bool) {
        let Some(run) = run else { return };
        let k = self.k();
        // its shadow on what's behind
        let st = stroke(w, LineCap::Round);
        if let Some(area) = run.stroke(&st, k) {
            self.shadow(Some(area), w * 0.5, w * 0.9, w * 1.2, 0.45);
        }
        self.draw(Some(run.clone()), w, &flat(lit(c, -0.62), 1.0), LineCap::Round);
        self.draw(Some(run.clone()), w * 0.78, &flat(c, 1.0), LineCap::Round);
        if woven && w * k > 2.4 {
            // the weave: dark flecks across it
            let mut st = stroke(w * 0.78, LineCap::Butt);
            st.dash = tiny_skia::StrokeDash::new(vec![w * 0.42, w * 0.72], 0.0);
            self.pm
                .stroke_path(&run, &flat(lit(c, -0.55), 0.55), &st, self.t, None);
        }
        let up = Transform::from_translate(-w * 0.10, -w * 0.18);
        self.with(up, |cv| {
            cv.draw(Some(run), w * 0.24, &flat(lit(c, 0.65), 0.75), LineCap::Round);
        });
    }

    /// A jack plug's barrel, its tip end at `at`, lying along `deg` (0 to the right, 90 down) away from what it's in.
    fn plug(&mut self, at: (f32, f32), deg: f32, s: f32) {
        self.with(Transform::from_translate(at.0, at.1).pre_rotate(deg), |c| {
            c.shadow(
                slab(0.0, -4.2 * s, 24.0 * s, 8.4 * s, 2.0 * s),
                1.6 * s,
                3.0 * s,
                4.0 * s,
                0.4,
            );
            let across = |a: C3, b: C3, d: C3| {
                along(
                    (0.0, -4.4 * s),
                    (0.0, 4.4 * s),
                    &[(0.0, d, 1.0), (0.32, b, 1.0), (0.62, a, 1.0), (1.0, d, 1.0)],
                )
            };
            let steel = across(hx(0xBDB8AC), hx(0xFFFDF6), hx(0x6C685F));
            let gold = across(hx(0xD39A38), hx(0xFFE3A0), hx(0x7A4E12));
            c.fill(slab(-2.0 * s, -2.3 * s, 5.0 * s, 4.6 * s, 0.6 * s), &steel);
            c.fill(slab(2.0 * s, -4.4 * s, 17.0 * s, 8.8 * s, 1.8 * s), &steel);
            c.fill(slab(5.2 * s, -4.4 * s, 2.2 * s, 8.8 * s, 0.2 * s), &gold);
            c.fill(
                slab(18.0 * s, -3.1 * s, 8.0 * s, 6.2 * s, 2.0 * s),
                &flat(hx(0x2A2624), 1.0),
            );
        });
    }
}

const TWEED: C3 = hx(0xC9A05A);
const GREY: C3 = hx(0x8B8F95);

// -- the boxes ---------------------------------------------------------------------------------------------------------

/// The interface's size (its own units, a picture point each at its smallest).
pub const BOX: (f32, f32) = (132.0, 62.0);
/// Where its first input is, from its upper left corner.
const BOX_IN: (f32, f32) = (27.0, 33.0);

impl Canvas {
    /// A small two-input interface, its lower edge on y 0, from x 0: walnut cheeks, a cream front, two inputs, their
    /// two knobs, a big one, a level lamp row.
    fn interface(&mut self) {
        let (w, h) = BOX;
        let y0 = -h;
        // feet, and the shadow it stands in
        self.shadow(slab(4.0, -5.0, w - 8.0, 6.0, 3.0), 1.0, 3.0, 7.0, 0.65);
        for x in [16.0, w - 30.0] {
            self.fill(slab(x, -4.0, 14.0, 4.0, 1.4), &flat(hx(0x151312), 1.0));
        }
        let b = -3.0;
        // the lid's edge, then the front plate
        self.fill(
            slab(5.0, y0, w - 10.0, 12.0, 3.0),
            &along(
                (0.0, y0),
                (0.0, y0 + 5.0),
                &[(0.0, hx(0x5B5651), 1.0), (1.0, hx(0x2B2826), 1.0)],
            ),
        );
        self.shade(slab(6.0, y0 + 3.5, w - 12.0, b - y0 - 3.5, 1.5), |x, y| {
            let k = (y - y0) / h;
            let c = mix(hx(0xF7EDD3), hx(0xDDCDA6), k);
            let speck = hash((x * 2.6) as i32, (y * 2.6) as i32, 9) - 0.5;
            (lit(c, 0.03 * speck), 1.0)
        });
        self.hair((8.0, y0 + 4.2), (w - 8.0, y0 + 4.2), 0.8, hx(0xFFFFFF), 0.7);
        // walnut cheeks
        for x in [0.0, w - 9.0] {
            let cheek = slab(x, y0 - 1.5, 9.0, h - 0.5, 2.6);
            self.shade(cheek.clone(), |px, py| {
                let c = walnut(py, px + x * 3.0, 5.0, 77);
                let k = (px - x) / 9.0;
                (
                    lit(
                        c,
                        0.18 * (1.0 - smooth(0.0, 0.30, k)) - 0.28 * smooth(0.55, 1.0, k),
                    ),
                    1.0,
                )
            });
            self.draw(cheek, 0.7, &flat(hx(0x20120A), 0.6), LineCap::Round);
        }
        // two inputs
        for x in [BOX_IN.0, BOX_IN.0 + 25.0] {
            let c = (x, y0 + BOX_IN.1);
            self.fill(circle((c.0 + 0.5, c.1 + 1.2), 10.6), &flat([0.0; 3], 0.28));
            self.fill(
                circle(c, 10.2),
                &along(
                    (c.0 - 7.0, c.1 - 7.0),
                    (c.0 + 7.0, c.1 + 7.0),
                    &[(0.0, hx(0x4C4845), 1.0), (1.0, hx(0x1D1B1A), 1.0)],
                ),
            );
            self.fill(
                circle(c, 7.6),
                &round(
                    c,
                    8.0,
                    &[
                        (0.0, hx(0xFDFBF4), 1.0),
                        (0.5, hx(0xB9B4A8), 1.0),
                        (1.0, hx(0x6F6B62), 1.0),
                    ],
                ),
            );
            self.fill(circle(c, 4.2), &flat(hx(0x0E0D0D), 1.0));
            for a in [90.0f32, 210.0, 330.0] {
                let a = a.to_radians();
                self.fill(
                    circle((c.0 + a.cos() * 8.9, c.1 + a.sin() * 8.9), 0.8),
                    &flat(hx(0xB9B4A8), 0.9),
                );
            }
        }
        // a level row over the inputs: green, green, amber, unlit
        for (i, c) in [0x3FC784u32, 0x3FC784, 0xF2B33C, 0x8A7C5C]
            .into_iter()
            .enumerate()
        {
            let c0 = (BOX_IN.0 + 2.0 + i as f32 * 7.0, y0 + 14.0);
            if i < 3 {
                self.fill(
                    circle(c0, 3.6),
                    &round(c0, 3.6, &[(0.0, hx(c), 0.55), (1.0, hx(c), 0.0)]),
                );
            }
            self.fill(
                circle(c0, 1.7),
                &round(
                    c0,
                    1.9,
                    &[(0.0, lit(hx(c), 0.6), 1.0), (1.0, lit(hx(c), -0.1), 1.0)],
                ),
            );
        }
        // the knobs
        for (x, turn) in [(75.0, -34.0), (75.0, 12.0)]
            .into_iter()
            .zip([0, 1])
            .map(|(k, i)| ((k.0, i), k.1))
        {
            let y = y0 + 20.0 + x.1 as f32 * 23.0;
            self.knob((x.0, y), 7.0, hx(0x3A3532), hx(0xF6D58C), turn);
        }
        let big = (103.0, y0 + 33.0);
        for i in 0..11 {
            let a = (-140.0 + 28.0 * i as f32).to_radians();
            let p = |d: f32| (big.0 + a.sin() * d, big.1 - a.cos() * d);
            self.hair(p(17.4), p(20.0), 0.9, hx(0x3A2C1A), 0.75);
        }
        self.knob(big, 14.5, hx(0xE2A23C), hx(0x3A1A0A), 38.0);
    }
}

// -- the setup's scenes ------------------------------------------------------------------------------------------------

/// How tall a scene is for its width.
pub const SCENE: f32 = 0.52;
/// The room under its foot for the shadows, as a share of its width.
pub const SCENE_FOOT: f32 = 0.026;

/// The instrument lying across the whole picture, its neck over the interface at the picture's foot in the
/// middle, all on one cable; the right-hand place is left free for the meter. `w` pixels wide, `SCENE * w` tall.
pub fn scene(w: u32, axe: Axe) -> Option<Pixmap> {
    // (in units of a scene 540 wide)
    const W: f32 = 540.0;
    let h = W * SCENE;
    let foot = h;
    let mut c = Canvas::new(W, h + SCENE_FOOT * W, w as f32 / W)?;
    let (l, _, r, _) = axe_box(axe);
    let s = 506.0 / (r - l);
    // the body over the first third, the neck rising to the right
    let place = Transform::from_translate(12.0 - l * s, 152.0)
        .pre_scale(s, s)
        .pre_rotate(-11.0);
    let mut jack = Point::from_xy(JACK.0, JACK.1);
    place.map_point(&mut jack);
    let mid = W / 2.0;
    let (cx, cy) = (mid - BOX.0 * 1.06 / 2.0, foot);
    // on to the app: a thin grey lead out of the interface's right side into the meter's place
    let y = foot - 26.0;
    self::lead(
        &mut c,
        (cx + BOX.0 * 1.06 - 3.0, y),
        (W * 5.0 / 6.0 - 40.0, foot - 30.0),
        foot,
    );
    c.with(Transform::from_translate(cx, cy).pre_scale(1.06, 1.06), |c| {
        c.interface()
    });
    // the guitar's own cable, in tweed cloth
    let (jx, jy) = (jack.x, jack.y);
    let end = (cx + BOX_IN.0 * 1.06, foot - (BOX.1 - BOX_IN.1) * 1.06);
    let run = path(|b| {
        b.move_to(jx - 4.0, jy + 14.0);
        b.cubic_to(
            jx - 10.0,
            foot + 2.0,
            jx + 26.0,
            foot - 2.0,
            jx + 58.0,
            foot - 5.0,
        );
        b.cubic_to(
            jx + 96.0,
            foot - 8.0,
            end.0 - 44.0,
            foot + 4.0,
            end.0 - 30.0,
            foot - 14.0,
        );
        b.cubic_to(
            end.0 - 24.0,
            foot - 24.0,
            end.0 - 22.0,
            end.1 + 1.0,
            end.0 - 16.0,
            end.1,
        );
    });
    c.cable(run, 4.6, TWEED, true);
    // (straight into the front: the barrel comes out to the left)
    c.plug((end.0 + 1.0, end.1), 180.0, 0.95);
    c.plug((jx, jy), 104.0, 0.95);
    c.with(place, |c| c.axe(axe));
    Some(c.finish())
}

fn lead(c: &mut Canvas, a: (f32, f32), b: (f32, f32), foot: f32) {
    let run = path(|p| {
        p.move_to(a.0, a.1);
        p.cubic_to(a.0 + 18.0, a.1, a.0 + 8.0, foot - 5.0, a.0 + 24.0, foot - 4.0);
        p.cubic_to(b.0 - 20.0, foot - 3.0, b.0 - 16.0, b.1, b.0 + 8.0, b.1);
    });
    c.cable(run, 3.0, GREY, false);
}

// -- the records -------------------------------------------------------------------------------------------------------

/// How many covers there are.
pub const COVERS: usize = 4;

impl Canvas {
    /// An invented record's cover, `s` square with its upper left at 0, 0.
    fn cover(&mut self, k: usize, s: f32) {
        let u = s / 100.0;
        let card = slab(0.0, 0.0, s, s, 1.4 * u);
        self.shadow(card.clone(), 1.0 * u, 2.6 * u, 5.0 * u, 0.5);
        let Some(shape) = card.clone() else { return };
        let was = self.pm.clone();
        match k % COVERS {
            0 => {
                // a low sun over flat water
                self.fill(
                    card.clone(),
                    &along(
                        (0.0, 0.0),
                        (0.0, s),
                        &[
                            (0.0, hx(0x123B45), 1.0),
                            (0.60, hx(0x2A6A70), 1.0),
                            (0.61, hx(0x0F323C), 1.0),
                            (1.0, hx(0x0A2029), 1.0),
                        ],
                    ),
                );
                let y = 60.0 * u;
                let c = (50.0 * u, 41.0 * u);
                self.fill(
                    circle(c, 25.0 * u),
                    &along(
                        (0.0, c.1 - 25.0 * u),
                        (0.0, c.1 + 25.0 * u),
                        &[
                            (0.0, hx(0xF8D27C), 1.0),
                            (0.55, hx(0xEE9440), 1.0),
                            (1.0, hx(0xD2502E), 1.0),
                        ],
                    ),
                );
                // the slats of haze through it, then the sea over its foot
                for (i, h) in [1.2f32, 1.9, 2.8].into_iter().enumerate() {
                    let y = (44.0 + 6.2 * i as f32) * u;
                    self.fill(slab(20.0 * u, y, 60.0 * u, h * u, 0.0), &flat(hx(0x2A646B), 1.0));
                }
                self.fill(
                    slab(0.0, y, s, s - y, 0.0),
                    &along(
                        (0.0, y),
                        (0.0, s),
                        &[(0.0, hx(0x15424B), 1.0), (1.0, hx(0x0A2029), 1.0)],
                    ),
                );
                for i in 0..6 {
                    let w = (24.0 - 3.4 * i as f32) * u;
                    let yy = y + (2.6 + 4.6 * i as f32) * u;
                    self.fill(
                        slab(c.0 - w, yy, 2.0 * w, 1.4 * u, 0.7 * u),
                        &flat(hx(0xEE9A48), 0.85 - 0.11 * i as f32),
                    );
                }
            }
            1 => {
                // big letters on cream, a red bar
                self.fill(
                    card.clone(),
                    &along(
                        (0.0, 0.0),
                        (0.0, s),
                        &[(0.0, hx(0xF0E4C6), 1.0), (1.0, hx(0xD9C9A0), 1.0)],
                    ),
                );
                self.fill(
                    slab(9.0 * u, 8.0 * u, 82.0 * u, 5.0 * u, 0.0),
                    &flat(hx(0xA3202A), 1.0),
                );
                let ink = flat(hx(0x211A18), 1.0);
                // LOUD, drawn (no font needed): straight strokes and two rounds
                let (t, b) = (21.0 * u, 48.0 * u);
                let w = 7.0 * u;
                let h = w / 2.0;
                let x = |v: f32| v * u;
                self.draw(
                    path(|p| {
                        p.move_to(x(9.0) + h, t);
                        p.line_to(x(9.0) + h, b - h);
                        p.line_to(x(26.0), b - h);
                    }),
                    w,
                    &ink,
                    LineCap::Butt,
                );
                self.draw(
                    oval((x(38.5), (t + b) / 2.0), x(9.2) - h * 0.4, (b - t) / 2.0 - h),
                    w,
                    &ink,
                    LineCap::Butt,
                );
                self.draw(
                    path(|p| {
                        p.move_to(x(53.0) + h, t);
                        p.line_to(x(53.0) + h, b - x(9.0));
                        p.quad_to(x(53.0) + h, b - h, x(61.5), b - h);
                        p.quad_to(x(70.0) - h, b - h, x(70.0) - h, b - x(9.0));
                        p.line_to(x(70.0) - h, t);
                    }),
                    w,
                    &ink,
                    LineCap::Butt,
                );
                self.draw(
                    path(|p| {
                        p.move_to(x(74.0) + h, t + h);
                        p.line_to(x(79.0), t + h);
                        p.quad_to(x(91.0) - h, t + h, x(91.0) - h, (t + b) / 2.0);
                        p.quad_to(x(91.0) - h, b - h, x(79.0), b - h);
                        p.line_to(x(74.0) + h, b - h);
                        p.close();
                    }),
                    w,
                    &ink,
                    LineCap::Butt,
                );
                for (i, c) in [0xA3202Au32, 0xD2702C, 0x2A6A70].into_iter().enumerate() {
                    self.fill(
                        slab(9.0 * u, (56.0 + 11.0 * i as f32) * u, 82.0 * u, 7.0 * u, 0.0),
                        &flat(hx(c), 1.0),
                    );
                }
            }
            2 => {
                // rings going out from the middle, on oxblood
                self.fill(
                    card.clone(),
                    &along(
                        (0.0, 0.0),
                        (s, s),
                        &[(0.0, hx(0x6A1E22), 1.0), (1.0, hx(0x34101A), 1.0)],
                    ),
                );
                for i in 0..6 {
                    self.draw(
                        circle((50.0 * u, 44.0 * u), (6.0 + 6.6 * i as f32) * u),
                        2.4 * u,
                        &flat(mix(hx(0xF6D9A0), hx(0xD2702C), i as f32 / 5.0), 1.0),
                        LineCap::Butt,
                    );
                }
            }
            _ => {
                // slanting stripes in the corner of a blue night, a small moon
                self.fill(
                    card.clone(),
                    &along(
                        (0.0, 0.0),
                        (0.0, s),
                        &[(0.0, hx(0x23365E), 1.0), (1.0, hx(0x121C36), 1.0)],
                    ),
                );
                for (i, c) in [0xF0B347u32, 0xD9682E, 0xA3202A].into_iter().enumerate() {
                    let a = (30.0 + 16.0 * i as f32) * u;
                    self.fill(
                        path(|p| {
                            p.move_to(0.0, a);
                            p.line_to(s, a - 52.0 * u + 30.0 * u);
                            p.line_to(s, a - 52.0 * u + 41.0 * u);
                            p.line_to(0.0, a + 11.0 * u);
                            p.close();
                        }),
                        &flat(hx(c), 1.0),
                    );
                }
                self.fill(circle((22.0 * u, 15.0 * u), 6.5 * u), &flat(hx(0xF4E6C2), 1.0));
            }
        }
        // (nothing past the card's corners)
        if let Some(m) = self.mask(&shape) {
            for ((px, old), a) in self
                .pm
                .data_mut()
                .chunks_exact_mut(4)
                .zip(was.data().chunks_exact(4))
                .zip(m.data())
            {
                if *a < 255 {
                    let k = *a as f32 / 255.0;
                    for i in 0..4 {
                        px[i] = (px[i] as f32 * k + old[i] as f32 * (1.0 - k) + 0.5) as u8;
                    }
                }
            }
        }
        // worn at the edges, a ring the record has pressed into the card, the light on it
        self.draw(
            circle((50.0 * u, 50.0 * u), 44.0 * u),
            1.0 * u,
            &flat([255.0; 3], 0.07),
            LineCap::Butt,
        );
        self.fill(
            card.clone(),
            &along(
                (0.0, 0.0),
                (s, s),
                &[
                    (0.0, [255.0; 3], 0.16),
                    (0.45, [255.0; 3], 0.0),
                    (1.0, [0.0; 3], 0.20),
                ],
            ),
        );
        self.draw(
            slab(0.4 * u, 0.4 * u, s - 0.8 * u, s - 0.8 * u, 1.2 * u),
            0.8 * u,
            &along(
                (0.0, 0.0),
                (0.0, s),
                &[(0.0, [255.0; 3], 0.5), (1.0, [255.0; 3], 0.1)],
            ),
            LineCap::Butt,
        );
    }

    /// A black record, its middle at 0, 0.
    fn record(&mut self, r: f32) {
        self.shadow(circle((0.0, 0.0), r), r * 0.02, r * 0.05, r * 0.10, 0.5);
        let k = self.k();
        self.shade(circle((0.0, 0.0), r), |x, y| {
            let d = (x * x + y * y).sqrt() / r;
            let a = y.atan2(x);
            // two wedges of light in the grooves, as black vinyl has
            let w = ((a + 0.92).cos()).abs().powi(14) * 0.42 + ((a - 0.55).cos()).abs().powi(26) * 0.16;
            let groove = if r * k > 24.0 {
                (d * 150.0).sin() * 0.030
            } else {
                0.0
            };
            let gap = [0.92, 0.74, 0.58].iter().any(|g: &f32| (d - g).abs() < 0.008);
            let c = lit(hx(0x17161A), w + groove + 0.05 + if gap { 0.10 } else { 0.0 });
            (if d > 0.975 { lit(c, 0.16) } else { c }, 1.0)
        });
    }
}

/// The sleeve `k` alone, `w` pixels square with room round it for its shadow (`SLEEVE_PAD` of its side each way).
pub fn sleeve(w: u32, k: usize) -> Option<Pixmap> {
    let side = 100.0;
    let pad = SLEEVE_PAD * side;
    let mut c = Canvas::new(side + 2.0 * pad, side + 2.0 * pad, w as f32 / side)?;
    c.with(Transform::from_translate(pad, pad), |c| c.cover(k, side));
    Some(c.finish())
}

pub const SLEEVE_PAD: f32 = 0.08;
/// The crate's width for its height.
pub const CRATE: f32 = 1.3;

/// A walnut crate of records, `h` pixels tall and `CRATE * h` wide.
pub fn crate_of_records(h: u32) -> Option<Pixmap> {
    // (in units of a crate 200 tall)
    let (w, t) = (200.0 * CRATE, 200.0);
    let mut c = Canvas::new(w, t, h as f32 / t)?;
    let foot = t - 11.0;
    let (x0, x1) = (8.0, w - 8.0);
    let top = 100.0;
    let front = |r: f32| slab(x0, top, x1 - x0, foot - top, r);
    // the back board, seen over the front's edge
    c.shade(slab(x0 + 5.0, top - 17.0, x1 - x0 - 10.0, 40.0, 2.0), |x, y| {
        (lit(walnut(x, y + 300.0, 13.0, 5), -0.50), 1.0)
    });
    // the records: each a little askew, back to front
    let side = 126.0;
    for (x, y, deg, k) in [(24.0, 22.0, -5.0, 2), (112.0, 12.0, 4.5, 3)] {
        c.with(Transform::from_translate(x, y).pre_rotate(deg), |c| {
            c.cover(k, side)
        });
    }
    // one half out of its sleeve
    c.with(Transform::from_translate(170.0, 80.0), |c| c.record(60.0));
    c.with(Transform::from_translate(74.0, 30.0).pre_rotate(-1.5), |c| {
        c.cover(1, side)
    });
    c.with(Transform::from_translate(34.0, 57.0).pre_rotate(2.4), |c| {
        c.cover(0, side)
    });
    // what's behind the front goes dark towards it
    c.fill(
        slab(x0 + 5.0, top - 12.0, x1 - x0 - 10.0, 30.0, 0.0),
        &along(
            (0.0, top - 12.0),
            (0.0, top + 2.0),
            &[(0.0, [0.0; 3], 0.0), (1.0, [0.0; 3], 0.42)],
        ),
    );
    c.shadow(
        slab(x0 + 4.0, foot - 6.0, x1 - x0 - 8.0, 8.0, 3.0),
        0.0,
        2.5,
        6.0,
        0.7,
    );
    // the front: two boards on two posts, the gap between them dark
    c.fill(front(3.0), &flat(hx(0x120A06), 1.0));
    let gap = 5.0;
    let bh = (foot - top - gap) / 2.0;
    let post = 19.0;
    for i in 0..2 {
        let y = top + i as f32 * (bh + gap);
        let board = slab(x0, y, x1 - x0, bh, 2.2);
        c.shade(board, |x, py| {
            let k = (py - y) / bh;
            let g = walnut(x + 90.0 * i as f32, py + 60.0 * i as f32, 12.0, 17 + i as u32);
            // the upper edge rounded to the light, the lower one away from it
            let edge = 0.34 * (1.0 - smooth(0.0, 0.09, k)) - 0.40 * smooth(0.90, 1.0, k);
            let across = 0.07 - 0.17 * (x - x0) / (x1 - x0);
            (lit(g, edge + across - 0.10 * k), 1.0)
        });
    }
    // the corner posts over them, their grain upright, with brass screws
    for x in [x0 - 1.5, x1 + 1.5 - post] {
        let p = slab(x, top - 3.0, post, foot - top + 3.0, 2.4);
        c.shadow(p.clone(), 1.2, 1.2, 4.0, 0.55);
        c.shade(p, |px, py| {
            let k = (px - x) / post;
            let g = walnut(py, px + x, 9.0, 29);
            (
                lit(
                    g,
                    0.08 + 0.22 * (1.0 - smooth(0.0, 0.14, k)) - 0.36 * smooth(0.82, 1.0, k)
                        + 0.30 * (1.0 - smooth(0.0, 2.5, py - top + 3.0)),
                ),
                1.0,
            )
        });
        for i in 0..2 {
            let y = top + i as f32 * (bh + gap) + bh / 2.0;
            let s = (x + post / 2.0, y);
            c.fill(circle((s.0 + 0.4, s.1 + 0.9), 3.6), &flat([0.0; 3], 0.4));
            c.fill(
                circle(s, 3.1),
                &round(
                    s,
                    3.6,
                    &[
                        (0.0, hx(0xFFE9B0), 1.0),
                        (0.5, hx(0xC79443), 1.0),
                        (1.0, hx(0x6E4716), 1.0),
                    ],
                ),
            );
            c.hair(
                (s.0 - 2.0, s.1 + 1.0),
                (s.0 + 2.0, s.1 - 1.0),
                0.8,
                hx(0x4A2E0C),
                0.9,
            );
        }
    }
    // the hand hole: a true round-ended slot, its lower lip lit, darkness and a record's edge inside
    let (hw, hh) = (58.0, 19.0);
    let (hx0, hy0) = (w / 2.0 - hw / 2.0, top + bh / 2.0 - hh / 2.0);
    c.draw(
        slab(hx0 - 0.9, hy0 - 0.5, hw + 1.8, hh + 2.0, hh / 2.0 + 0.9),
        1.6,
        &along(
            (0.0, hy0),
            (0.0, hy0 + hh),
            &[
                (0.0, hx(0x2A170C), 0.6),
                (0.5, hx(0xD9A56C), 0.1),
                (1.0, hx(0xE9BC86), 0.85),
            ],
        ),
        LineCap::Round,
    );
    c.fill(
        slab(hx0, hy0, hw, hh, hh / 2.0),
        &along(
            (0.0, hy0),
            (0.0, hy0 + hh),
            &[
                (0.0, hx(0x060302), 1.0),
                (0.35, hx(0x100805), 1.0),
                (1.0, hx(0x2A170D), 1.0),
            ],
        ),
    );
    Some(c.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D1090 (R4 art M2): the binding meets the lacquer over one blended pixel at every size, not in steps: walking in
    /// from the outline, some pixel is part cream, part lacquer.
    #[test]
    fn the_binding_blends_into_the_lacquer() {
        let outline = body().unwrap();
        let depth = Depth::of(&outline, 5.0);
        // (the depth is less than nothing outside: read astride the outline it's still the true one)
        assert!(depth.at(-124.0, 0.0) < 0.0);
        assert!(
            (depth.at(-120.0, -6.0) - 2.0).abs() < 0.4,
            "{}",
            depth.at(-120.0, -6.0)
        );
        for one in [0.25_f32, 0.5, 1.0, 2.0] {
            assert_eq!(past_binding(BINDING - one, one), 0.0);
            assert_eq!(past_binding(BINDING + one, one), 1.0);
            // pixels a whole one apart, wherever they fall: one of them is between
            for k in 0..8 {
                let at = BINDING - 0.5 * one + one * (k as f32 + 0.5) / 8.0;
                let v = past_binding(at, one);
                assert!(v > 0.0 && v < 1.0, "{one} {k}: {v}");
            }
        }
    }
}
