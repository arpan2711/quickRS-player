//! Drawing in the highway's 3D world: every primitive takes world points (gaps) and projects them through the
//! [`View`]. Two blends, as the game: alpha for solid things, additive (premultiplied colour with alpha 0) for
//! light (lit lines, halos, flashes).

use eframe::egui::epaint::Vertex;
use eframe::egui::{Align2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureId, pos2, vec2};
use qrs_ui::text::{self, Style};

use super::view::{V3, View};

pub const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// `c` at opacity a (alpha-blended).
pub fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// `c` as added light at intensity k.
pub fn add(c: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 4.0);
    let f = |v: u8| (v as f32 * k).round().min(255.0) as u8;
    Color32::from_rgba_premultiplied(f(c.r()), f(c.g()), f(c.b()), 0)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// `c` times k (k > 1 brightens, clamped).
pub fn scale(c: Color32, k: f32) -> Color32 {
    let f = |v: u8| (v as f32 * k).round().clamp(0.0, 255.0) as u8;
    rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// Premultiplied light (or colour) `c` at strength k (0..1): every channel, alpha too.
pub fn dim_light(c: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    let f = |v: u8| (v as f32 * k).round() as u8;
    Color32::from_rgba_premultiplied(f(c.r()), f(c.g()), f(c.b()), f(c.a()))
}

pub fn smooth(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

pub struct Pen<'a> {
    pub p: &'a Painter,
    pub v: &'a View,
    /// The song's note material's colours (skin.rs).
    pub pal: &'a Pal,
    /// The note material's atlas (8 gems in a row, as `pal`), when the skin is loaded.
    pub gems: Option<TextureId>,
    /// The note boxes' size (P43.3: Settings > Display, 1.0 = RS's).
    pub gem: f32,
    /// The ambient glows' strength (P54.21, Settings › Display's Glow; 1 = as measured): scales every `halo`.
    pub glow: f32,
    /// The material pictures' tint (P54.21: Soft notes grey them a little; 1 = as rendered).
    pub gem_k: f32,
    /// A light highway (P54.29, D480): light can't be added to a light stage, so what glows on the dark ones is
    /// drawn as ink (`light`), and the floor, board and numbers take `floor`'s light set.
    pub ink: bool,
    pub floor: &'static FloorPal,
}

impl Pen<'_> {
    /// String s's colour (an index in `pal`): E A D G B e in the game's own, a 7- or 8-string's extra low strings in
    /// the two after them (P62.18; they wrapped round to red and yellow, and shifted every other string's).
    pub fn si(&self, s: i32) -> usize {
        qrs_ui::theme::string_slot(s.max(0) as usize, self.v.n_str)
    }

    /// Light `c` at strength k: added on a dark stage; on a light one, `c` deepened to read on it, laid on.
    pub fn light(&self, c: Color32, k: f32) -> Color32 {
        if self.ink { ink(c, k) } else { add(c, k) }
    }

    /// A white sheen over something solid (a lit gem): added on a dark stage, laid on as white on a light one.
    pub fn sheen(&self, k: f32) -> Color32 {
        if self.ink {
            alpha(Color32::WHITE, 0.75 * k)
        } else {
            add(Color32::WHITE, k)
        }
    }

    /// A word over the strings (MISS, LATE), in its string's colour: lightened on a dark stage, deepened on a light.
    pub fn word(&self, c: Color32) -> Color32 {
        if self.ink {
            deepen(c)
        } else {
            mix(c, Color32::WHITE, 0.5)
        }
    }

    fn pts(&self, q: &[V3]) -> Option<Vec<Pos2>> {
        q.iter().map(|x| self.v.pt(*x)).collect()
    }

    /// A flat convex polygon. Slivers are skipped (P46.2: a gem's side seen nearly edge-on, a fraction of a pixel
    /// thick, made egui's anti-aliasing feather throw a thin spike across the highway, One Headlight's "vertical bar
    /// that goes as the notes come closer"); they'd draw nothing anyway.
    pub fn poly(&self, q: &[V3], col: Color32) {
        if col == Color32::TRANSPARENT {
            return;
        }
        if let Some(s) = self.pts(q)
            && !sliver(&s)
        {
            self.p.add(Shape::convex_polygon(s, col, Stroke::NONE));
        }
    }

    /// A quad with a colour per corner.
    pub fn grad(&self, q: [V3; 4], cols: [Color32; 4]) {
        let Some(s) = self.pts(&q) else { return };
        let mut m = Mesh::default();
        for (pt, c) in s.into_iter().zip(cols) {
            m.colored_vertex(pt, c);
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        self.p.add(Shape::mesh(m));
    }

    /// A grid: `rows` of points (each row the same length), a colour per point; consecutive rows joined.
    pub fn grid(&self, rows: &[Vec<V3>], cols: &[Vec<Color32>]) {
        let mut m = Mesh::default();
        let n = rows.first().map_or(0, |r| r.len());
        for (r, c) in rows.iter().zip(cols) {
            for (q, k) in r.iter().zip(c) {
                // (behind the camera: clamp onto the near plane's side; callers keep grids in front)
                let s = self.v.pt(*q).unwrap_or(pos2(-1e4, -1e4));
                m.colored_vertex(s, *k);
            }
        }
        for i in 0..rows.len().saturating_sub(1) as u32 {
            for j in 0..n.saturating_sub(1) as u32 {
                let a = i * n as u32 + j;
                let b = a + n as u32;
                m.add_triangle(a, a + 1, b + 1);
                m.add_triangle(a, b + 1, b);
            }
        }
        self.p.add(Shape::mesh(m));
    }

    /// A screen-facing line from a to b, `w` world units wide (never thinner than `min_px`; thinner lines fade
    /// instead), colours ca at a and cb at b, with a feather `fw` world units each side.
    #[allow(clippy::too_many_arguments)]
    pub fn line(&self, a: V3, b: V3, w: f32, fw: f32, ca: Color32, cb: Color32, min_px: f32) {
        let (Some(sa), Some(sb)) = (self.v.pt(a), self.v.pt(b)) else {
            return;
        };
        let d = sb - sa;
        let len = d.length();
        if len < 0.01 {
            return;
        }
        let n = vec2(-d.y, d.x) / len;
        let mut m = Mesh::default();
        for (s, q, c) in [(sa, a, ca), (sb, b, cb)] {
            let k = self.v.scale(q);
            let wp = w * k;
            let (hw, c) = if wp < min_px {
                (min_px / 2.0, fade_col(c, wp / min_px))
            } else {
                (wp / 2.0, c)
            };
            let f = (fw * k).max(0.5);
            for (off, cc) in [
                (-hw - f, Color32::TRANSPARENT),
                (-hw, c),
                (hw, c),
                (hw + f, Color32::TRANSPARENT),
            ] {
                m.colored_vertex(s + n * off, cc);
            }
        }
        for k in 0..3u32 {
            m.add_triangle(k, k + 1, k + 5);
            m.add_triangle(k, k + 5, k + 4);
        }
        self.p.add(Shape::mesh(m));
    }

    /// A screen-facing band along a polyline with a symmetric cross-section: `stops` (offset in world units from
    /// the centre line, colour), from the centre outward.
    pub fn band(&self, pts: &[V3], stops: &[(f32, Color32)]) {
        let s: Vec<Option<Pos2>> = pts.iter().map(|q| self.v.pt(*q)).collect();
        let k = stops.len();
        if k < 2 {
            return;
        }
        let mut m = Mesh::default();
        // vertices per point: stops mirrored, from -last to +last
        let per = (2 * k - 1) as u32;
        let mut prev: Option<u32> = None;
        for i in 0..pts.len() {
            let Some(p0) = s[i] else {
                prev = None;
                continue;
            };
            let a = s[i.saturating_sub(1)].unwrap_or(p0);
            let b = s[(i + 1).min(pts.len() - 1)].unwrap_or(p0);
            let d = b - a;
            if d.length() < 1e-3 {
                prev = None;
                continue;
            }
            let n = vec2(-d.y, d.x) / d.length();
            let sc = self.v.scale(pts[i]);
            let base = m.vertices.len() as u32;
            for j in (1..k).rev() {
                m.colored_vertex(p0 - n * stops[j].0 * sc, stops[j].1);
            }
            for st in stops {
                m.colored_vertex(p0 + n * st.0 * sc, st.1);
            }
            if let Some(pb) = prev {
                for j in 0..per - 1 {
                    m.add_triangle(pb + j, pb + j + 1, base + j + 1);
                    m.add_triangle(pb + j, base + j + 1, base + j);
                }
            }
            prev = Some(base);
        }
        self.p.add(Shape::mesh(m));
    }

    /// Text standing at a world point, `h` world units tall (the em), screen-aligned.
    pub fn text(&self, s: &str, at: V3, h: f32, anchor: Align2, weight: u16, col: Color32) -> Option<f32> {
        let pt = self.v.pt(at)?;
        let size = h * self.v.scale(at);
        if size < 4.0 || col.a() == 0 {
            return None;
        }
        text::draw(self.p, s, pt, anchor, Style::new(size, weight, col), None);
        Some(size)
    }

    /// A round additive glow of radius r px: `inner` at the centre falling to `outer` at the rim.
    pub fn glow(&self, c: Pos2, r: f32, inner: Color32, outer: Color32) {
        if r < 0.5 {
            return;
        }
        let mut m = Mesh::default();
        m.colored_vertex(c, inner);
        let n = 32;
        for k in 0..=n {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            m.colored_vertex(c + vec2(a.cos(), a.sin()) * r, outer);
            if k > 0 {
                m.add_triangle(0, k, k + 1);
            }
        }
        self.p.add(Shape::mesh(m));
    }

    /// A textured quad (corners tl tr br bl) with `uv`, tinted by `tint` (premultiplied; alpha 0 adds light).
    pub fn tex_quad(&self, q: [V3; 4], tex: TextureId, uv: Rect, tint: Color32) {
        let Some(s) = self.pts(&q) else {
            return;
        };
        let mut m = Mesh::with_texture(tex);
        let uvs = [uv.left_top(), uv.right_top(), uv.right_bottom(), uv.left_bottom()];
        for (p, t) in s.iter().zip(uvs) {
            m.vertices.push(Vertex {
                pos: *p,
                uv: t,
                color: tint,
            });
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        self.p.add(Shape::mesh(m));
    }

    /// A soft additive halo `w` px wide around a convex screen polygon.
    pub fn halo(&self, s: &[Pos2], w: f32, col: Color32) {
        if w < 0.5 || s.len() < 3 || self.glow <= 0.0 {
            return;
        }
        let col = if self.glow < 1.0 {
            dim_light(col, self.glow)
        } else {
            col
        };
        let n = s.len() as f32;
        let c = pos2(
            s.iter().map(|p| p.x).sum::<f32>() / n,
            s.iter().map(|p| p.y).sum::<f32>() / n,
        );
        let out: Vec<Pos2> = s.iter().map(|q| *q + (*q - c).normalized() * w).collect();
        let mut m = Mesh::default();
        for k in 0..s.len() {
            let j = (k + 1) % s.len();
            let i0 = m.vertices.len() as u32;
            m.colored_vertex(s[k], col);
            m.colored_vertex(s[j], col);
            m.colored_vertex(out[j], Color32::TRANSPARENT);
            m.colored_vertex(out[k], Color32::TRANSPARENT);
            m.add_triangle(i0, i0 + 1, i0 + 2);
            m.add_triangle(i0, i0 + 2, i0 + 3);
        }
        self.p.add(Shape::mesh(m));
    }
}

/// A screen polygon thinner than a quarter pixel on average (twice its area over its perimeter), or with no area.
pub fn sliver(s: &[Pos2]) -> bool {
    if s.len() < 3 {
        return true;
    }
    let (mut area2, mut per) = (0.0f32, 0.0f32);
    for k in 0..s.len() {
        let (a, b) = (s[k], s[(k + 1) % s.len()]);
        area2 += a.x * b.y - b.x * a.y;
        per += (b - a).length();
    }
    per.is_nan() || per <= 0.0 || area2.abs() / per < 0.25
}

/// A colour faded by k (alpha or additive alike: premultiplied scaling).
pub fn fade_col(c: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    let f = |v: u8| (v as f32 * k).round() as u8;
    Color32::from_rgba_premultiplied(f(c.r()), f(c.g()), f(c.b()), f(c.a()))
}

/// A sharp (♯) drawn as strokes (fonts on some systems lack U+266F: the Mac "C□5" bug, P26.1): `h` px tall,
/// centred at c.
pub fn draw_sharp(p: &Painter, c: Pos2, h: f32, col: Color32) {
    let w = (h * 0.09).max(1.0);
    let st = Stroke::new(w, col);
    let (hx, hy) = (h * 0.22, h * 0.5);
    for dx in [-0.35, 0.35] {
        p.line_segment(
            [
                c + vec2(dx * hx * 2.0 * 0.6, -hy),
                c + vec2(dx * hx * 2.0 * 0.6, hy),
            ],
            st,
        );
    }
    let sw = Stroke::new(w * 1.5, col);
    for dy in [-0.18, 0.18] {
        p.line_segment(
            [
                c + vec2(-hx * 1.3, dy * h + h * 0.06),
                c + vec2(hx * 1.3, dy * h - h * 0.06),
            ],
            sw,
        );
    }
}

/// Draw text with every ♯ (or #) drawn by hand: runs of plain text and a stroked sharp between them. Returns the
/// width drawn. `pos` is the text's left baseline-ish centre (left-centre anchor).
pub fn text_sharp(p: &Painter, s: &str, pos: Pos2, st: Style) -> f32 {
    let mut x = pos.x;
    for (i, part) in s.split(['♯', '#']).enumerate() {
        if i > 0 {
            let w = st.size * 0.45;
            draw_sharp(
                p,
                pos2(x + w / 2.0, pos.y - st.size * 0.12),
                st.size * 0.62,
                st.color,
            );
            x += w;
        }
        if !part.is_empty() {
            let r = text::draw(p, part, pos2(x, pos.y), Align2::LEFT_CENTER, st, None);
            x = r.max.x;
        }
    }
    x - pos.x
}

/// Relative luminance (WCAG, sRGB), 0..1.
pub fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let x = v as f32 / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// WCAG contrast ratio of two colours (1..21).
#[cfg(test)]
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The darkest a light highway's ink is allowed to be lit: a colour is brought down to this luminance (keeping its
/// hue) so it reads on the light stage; a near-white (a flash's core) becomes a deep slate.
const INK_MAX_L: f32 = 0.11;

/// `c` deepened for a light stage (P54.29, D480): its saturation doubled (darkening alone runs the strings' hues
/// together into browns), then its luminance brought to at most `INK_MAX_L`, hue kept; greys and near-whites go to a
/// slate.
pub fn deepen(c: Color32) -> Color32 {
    // (memoised: a frame asks for the same few palette colours many times)
    thread_local! {
        static SEEN: std::cell::RefCell<std::collections::HashMap<[u8; 3], Color32>> = Default::default();
    }
    let key = [c.r(), c.g(), c.b()];
    if let Some(d) = SEEN.with(|m| m.borrow().get(&key).copied()) {
        return d;
    }
    let d = deepen_now(c);
    SEEN.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 4096 {
            m.clear();
        }
        m.insert(key, d);
    });
    d
}

fn deepen_now(c: Color32) -> Color32 {
    let (mx, mn) = (c.r().max(c.g()).max(c.b()), c.r().min(c.g()).min(c.b()));
    if mx.saturating_sub(mn) < 48 && mn > 150 {
        return rgb(46, 54, 74);
    }
    let y = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    let f = |v: u8| (y + (v as f32 - y) * 2.0).round().clamp(0.0, 255.0) as u8;
    let c = rgb(f(c.r()), f(c.g()), f(c.b()));
    if luminance(c) <= INK_MAX_L {
        return rgb(c.r(), c.g(), c.b());
    }
    // (luminance isn't linear in a channel scale: halving steps find the scale)
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..14 {
        let k = (lo + hi) / 2.0;
        if luminance(scale(c, k)) > INK_MAX_L {
            hi = k;
        } else {
            lo = k;
        }
    }
    scale(c, lo)
}

/// Light `c` at strength k as ink on a light stage: deepened and laid on (alpha), never fully opaque.
pub fn ink(c: Color32, k: f32) -> Color32 {
    alpha(deepen(c), (k * 0.85).min(0.92))
}

/// The floor, board and neck's colours (scene.rs): the measured dark set, and a light set for a light stage.
pub struct FloorPal {
    pub lane_unlit: Color32,
    pub lane_lit: Color32,
    pub hump: [(f32, Color32); 4],
    pub beat: Color32,
    pub bar_top: Color32,
    pub bar_body: Color32,
    pub floor_num: [Color32; 3],
    pub neck_num_in: Color32,
    pub neck_num_out: Color32,
    pub inlay_in: Color32,
    pub inlay_out: Color32,
    pub post_in: Color32,
    pub post_out: Color32,
    pub board: Color32,
    /// The hump's opacity (0.8 on the dark: a dark zone on a dark floor; lighter on light).
    pub hump_a: f32,
}

/// RS's (05 §5).
pub static DARK_FLOOR: FloorPal = FloorPal {
    lane_unlit: rgb(45, 100, 125),
    lane_lit: rgb(65, 240, 250),
    hump: [
        (0.0, rgb(0, 10, 25)),
        (0.08, rgb(1, 16, 43)),
        (0.23, rgb(6, 37, 70)),
        (0.40, rgb(17, 56, 90)),
    ],
    beat: rgb(90, 150, 190),
    bar_top: rgb(117, 200, 219),
    bar_body: rgb(71, 150, 169),
    floor_num: [rgb(142, 232, 252), rgb(12, 188, 190), rgb(21, 122, 119)],
    neck_num_in: rgb(220, 168, 56),
    neck_num_out: rgb(27, 55, 51),
    inlay_in: rgb(145, 120, 65),
    inlay_out: rgb(44, 66, 62),
    post_in: rgb(81, 67, 51),
    post_out: rgb(37, 31, 19),
    board: rgb(30, 24, 20),
    hump_a: 0.8,
};

/// The light stage's: the same roles in deeper teals and a pale blue zone, a light maple board, dark numbers.
pub static LIGHT_FLOOR: FloorPal = FloorPal {
    lane_unlit: rgb(120, 150, 172),
    lane_lit: rgb(0, 120, 150),
    hump: [
        (0.0, rgb(176, 214, 232)),
        (0.08, rgb(160, 204, 226)),
        (0.23, rgb(138, 190, 218)),
        (0.40, rgb(118, 176, 208)),
    ],
    beat: rgb(52, 92, 126),
    bar_top: rgb(20, 120, 146),
    bar_body: rgb(40, 140, 164),
    floor_num: [rgb(0, 84, 110), rgb(20, 104, 116), rgb(78, 120, 128)],
    neck_num_in: rgb(150, 92, 0),
    neck_num_out: rgb(92, 108, 116),
    inlay_in: rgb(176, 128, 40),
    inlay_out: rgb(150, 160, 162),
    post_in: rgb(120, 96, 64),
    post_out: rgb(150, 142, 128),
    board: rgb(214, 196, 166),
    hump_a: 0.7,
};

// Colours, low E (string 0) first, then a 7-string's low B (teal) and an 8-string's low F# (silver), P62.18. Measured on RS (research/spec 02, 04, 05), sRGB as decoded.

/// The game's own string hues (`ActorGuitarString.EnabledColors`).
pub const STR_GAME: [Color32; 8] = [
    rgb(255, 0, 0),
    rgb(255, 255, 0),
    rgb(0, 31, 255),
    rgb(255, 138, 48),
    rgb(0, 255, 46),
    rgb(144, 102, 234),
    rgb(0, 225, 205),
    rgb(200, 212, 228),
];
/// Gems (02 §1): rim (outline core), face top / middle / bottom, top face.
pub const RIM: [Color32; 8] = [
    rgb(255, 170, 154),
    rgb(255, 250, 144),
    rgb(206, 255, 254),
    rgb(254, 212, 142),
    rgb(207, 255, 172),
    rgb(255, 178, 255),
    rgb(176, 255, 244),
    rgb(255, 255, 255),
];
pub const FACE_TOP: [Color32; 8] = [
    rgb(199, 24, 5),
    rgb(237, 171, 0),
    rgb(3, 126, 237),
    rgb(226, 107, 13),
    rgb(67, 165, 38),
    rgb(150, 29, 184),
    rgb(0, 150, 140),
    rgb(176, 186, 200),
];
pub const FACE_MID: [Color32; 8] = [
    rgb(180, 26, 8),
    rgb(226, 155, 5),
    rgb(8, 104, 199),
    rgb(220, 97, 0),
    rgb(42, 146, 25),
    rgb(145, 31, 183),
    rgb(0, 130, 122),
    rgb(150, 160, 176),
];
pub const FACE_BOT: [Color32; 8] = [
    rgb(133, 17, 7),
    rgb(170, 100, 3),
    rgb(14, 90, 166),
    rgb(159, 85, 3),
    rgb(8, 113, 28),
    rgb(111, 23, 130),
    rgb(0, 98, 94),
    rgb(104, 114, 130),
];
pub const TOP_FACE: [Color32; 8] = [
    rgb(106, 18, 8),
    rgb(137, 86, 5),
    rgb(6, 80, 150),
    rgb(150, 70, 5),
    rgb(7, 104, 30),
    rgb(106, 23, 112),
    rgb(0, 88, 84),
    rgb(96, 106, 122),
];
/// Strings lit (04 §1.2); active = 0.8 of it, inactive 0.3.
pub const STR_LIT: [Color32; 8] = [
    rgb(228, 74, 70),
    rgb(211, 176, 23),
    rgb(28, 150, 210),
    rgb(241, 149, 29),
    rgb(64, 181, 26),
    rgb(185, 62, 206),
    rgb(0, 190, 172),
    rgb(176, 188, 206),
];
/// A note material's colours: strings and stems, gem faces, rims, lit strings (low E first).
pub struct Pal {
    pub str_game: [Color32; 8],
    pub rim: [Color32; 8],
    pub face_top: [Color32; 8],
    pub face_mid: [Color32; 8],
    pub face_bot: [Color32; 8],
    pub top_face: [Color32; 8],
    pub str_lit: [Color32; 8],
}

/// RS's measured colours (the highway without its skin).
pub static GAME: Pal = Pal {
    str_game: STR_GAME,
    rim: RIM,
    face_top: FACE_TOP,
    face_mid: FACE_MID,
    face_bot: FACE_BOT,
    top_face: TOP_FACE,
    str_lit: STR_LIT,
};

/// Bakelite (the owner's pick m5): maroon, butterscotch, navy, tangerine, bottle green, grape; strings lifted so the
/// dark ones still read.
pub static BAKELITE: Pal = Pal {
    str_game: [
        rgb(214, 72, 72),
        rgb(236, 192, 86),
        rgb(86, 120, 226),
        rgb(242, 132, 58),
        rgb(62, 176, 100),
        rgb(160, 96, 226),
        rgb(40, 190, 180),
        rgb(196, 206, 220),
    ],
    rim: [
        rgb(235, 215, 215),
        rgb(245, 235, 210),
        rgb(215, 220, 240),
        rgb(245, 225, 210),
        rgb(215, 235, 220),
        rgb(230, 215, 240),
        rgb(205, 240, 235),
        rgb(240, 244, 250),
    ],
    face_top: [
        rgb(170, 52, 60),
        rgb(240, 200, 100),
        rgb(60, 76, 160),
        rgb(244, 140, 70),
        rgb(46, 130, 80),
        rgb(140, 70, 200),
        rgb(30, 160, 152),
        rgb(196, 204, 214),
    ],
    face_mid: [
        rgb(122, 22, 34),
        rgb(227, 178, 60),
        rgb(31, 42, 112),
        rgb(232, 112, 28),
        rgb(18, 90, 46),
        rgb(94, 34, 144),
        rgb(10, 120, 114),
        rgb(164, 172, 184),
    ],
    face_bot: [
        rgb(80, 14, 22),
        rgb(170, 128, 36),
        rgb(18, 26, 74),
        rgb(170, 76, 16),
        rgb(10, 58, 28),
        rgb(62, 20, 98),
        rgb(6, 80, 76),
        rgb(110, 118, 130),
    ],
    top_face: [
        rgb(100, 20, 28),
        rgb(190, 148, 50),
        rgb(26, 34, 92),
        rgb(190, 92, 24),
        rgb(14, 74, 38),
        rgb(78, 28, 120),
        rgb(8, 96, 92),
        rgb(126, 134, 146),
    ],
    str_lit: [
        rgb(232, 104, 96),
        rgb(244, 208, 120),
        rgb(120, 150, 240),
        rgb(250, 158, 92),
        rgb(96, 200, 128),
        rgb(184, 130, 240),
        rgb(80, 212, 200),
        rgb(206, 214, 226),
    ],
};

/// The tube-amp colours, for patina copper and worn paint: brick, sand, slate blue, ochre, olive, mauve.
pub static TUBE: Pal = Pal {
    str_game: [
        rgb(216, 104, 82),
        rgb(232, 196, 120),
        rgb(110, 160, 196),
        rgb(228, 156, 96),
        rgb(160, 184, 104),
        rgb(184, 138, 176),
        rgb(92, 196, 178),
        rgb(206, 206, 200),
    ],
    rim: [
        rgb(240, 200, 185),
        rgb(245, 230, 200),
        rgb(205, 222, 235),
        rgb(245, 215, 190),
        rgb(220, 230, 195),
        rgb(230, 205, 225),
        rgb(200, 236, 228),
        rgb(244, 244, 238),
    ],
    face_top: [
        rgb(214, 116, 92),
        rgb(240, 210, 140),
        rgb(124, 168, 194),
        rgb(232, 174, 109),
        rgb(173, 190, 126),
        rgb(184, 142, 174),
        rgb(100, 186, 170),
        rgb(214, 214, 208),
    ],
    face_mid: [
        rgb(184, 86, 62),
        rgb(220, 182, 110),
        rgb(94, 138, 164),
        rgb(212, 144, 79),
        rgb(143, 160, 96),
        rgb(154, 112, 144),
        rgb(70, 156, 140),
        rgb(184, 184, 178),
    ],
    face_bot: [
        rgb(120, 56, 40),
        rgb(143, 118, 72),
        rgb(61, 90, 107),
        rgb(138, 94, 51),
        rgb(93, 104, 62),
        rgb(100, 73, 94),
        rgb(46, 102, 92),
        rgb(120, 120, 116),
    ],
    top_face: [
        rgb(138, 64, 46),
        rgb(165, 136, 82),
        rgb(70, 104, 123),
        rgb(159, 108, 59),
        rgb(107, 120, 72),
        rgb(115, 84, 108),
        rgb(52, 116, 104),
        rgb(138, 138, 132),
    ],
    str_lit: [
        rgb(240, 130, 108),
        rgb(246, 214, 146),
        rgb(140, 186, 220),
        rgb(244, 180, 122),
        rgb(186, 208, 130),
        rgb(208, 164, 200),
        rgb(120, 214, 196),
        // (darker than the boxes: a light stage turns a near-white and the mauve above to one slate, `deepen`)
        rgb(150, 156, 160),
    ],
};

/// Gaussian core σ and halo τ per string (gaps).
pub const STR_SIGMA: [f32; 8] = [0.052, 0.039, 0.040, 0.036, 0.027, 0.030, 0.052, 0.054];
pub const STR_TAU: [f32; 8] = [0.27, 0.25, 0.17, 0.23, 0.20, 0.26, 0.27, 0.27];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slivers_are_told_from_faces() {
        // a gem's side nearly edge-on: 40 px long, 0.1 px thick
        let thin = [pos2(0.0, 0.0), pos2(40.0, 0.0), pos2(40.0, 0.1), pos2(0.0, 0.1)];
        assert!(sliver(&thin));
        // collapsed to a line, or a point
        assert!(sliver(&[pos2(0.0, 0.0), pos2(10.0, 10.0), pos2(20.0, 20.0)]));
        assert!(sliver(&[pos2(5.0, 5.0); 4]));
        // a small far gem's face (3 x 1.3 px) still draws, either winding
        let face = [pos2(0.0, 0.0), pos2(3.0, 0.0), pos2(3.0, 1.3), pos2(0.0, 1.3)];
        assert!(!sliver(&face));
        let mut rev = face;
        rev.reverse();
        assert!(!sliver(&rev));
    }
}
