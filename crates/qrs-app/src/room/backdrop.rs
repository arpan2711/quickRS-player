//! The wall and floor behind the gear (P63.3, `art/G`): look D's panelled wall. A dark plate with the wall's own shade,
//! three soft lamps added over it as light (`light::Lamps`), then what has to be sharp (the panels' joints, the gap at
//! the wall's foot, the grain) drawn at the screen's own pixels. The pictures are smooth, so one set serves every
//! window: nothing is made again when the window changes, and a lamp that moves only changes a colour.

use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui::{
    self, Color32, ColorImage, Context, Mesh, Painter, Pos2, Rect, Shape, TextureHandle, TextureOptions,
    TextureWrapMode, pos2, vec2,
};

use super::light::Lamps;
use super::look;

/// The pictures, in the order they're drawn.
const PICTURES: [&[u8]; 6] = [
    include_bytes!("../../../../assets/room/wall.webp"),
    include_bytes!("../../../../assets/room/wall-cove.webp"),
    include_bytes!("../../../../assets/room/wall-low.webp"),
    include_bytes!("../../../../assets/room/wall-room.webp"),
    include_bytes!("../../../../assets/room/wall-seam.webp"),
    include_bytes!("../../../../assets/room/grain.png"),
];
const PLATE: usize = 0;
const COVE: usize = 1;
const LOW: usize = 2;
const ROOM: usize = 3;
const SEAM: usize = 4;
const GRAIN: usize = 5;

fn decode() -> Vec<ColorImage> {
    PICTURES
        .iter()
        .map(|b| match image::load_from_memory(b) {
            Ok(im) => {
                let im = im.to_rgba8();
                let size = [im.width() as usize, im.height() as usize];
                ColorImage::from_rgba_unmultiplied(size, im.as_raw())
            }
            // (built in: a test decodes every one)
            Err(_) => ColorImage::filled([1, 1], Color32::BLACK),
        })
        .collect()
}

static DECODED: OnceLock<Vec<ColorImage>> = OnceLock::new();
/// Windows to wake when the pictures are there; `None`: nobody has asked for them yet.
static ASKED: Mutex<Option<Vec<Context>>> = Mutex::new(None);

/// This window's textures, put up the first time they're asked for after decoding.
fn textures(ctx: &Context) -> Option<Arc<Vec<TextureHandle>>> {
    let key = look::id("wall-textures");
    if let Some(t) = ctx.data(|d| d.get_temp::<Arc<Vec<TextureHandle>>>(key)) {
        return Some(t);
    }
    let Some(ims) = DECODED.get() else {
        let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(who) = asked.as_mut() {
            who.push(ctx.clone());
            return None;
        }
        *asked = Some(vec![ctx.clone()]);
        drop(asked);
        let made = std::thread::Builder::new().name("room-art".into()).spawn(|| {
            DECODED.get_or_init(decode);
            let who = ASKED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .replace(Vec::new());
            for c in who.into_iter().flatten() {
                c.request_repaint();
            }
        });
        if made.is_err() {
            DECODED.get_or_init(decode);
        }
        return None;
    };
    let t: Vec<TextureHandle> = ims
        .iter()
        .enumerate()
        .map(|(i, im)| {
            let o = if i == GRAIN {
                TextureOptions {
                    wrap_mode: TextureWrapMode::Repeat,
                    ..TextureOptions::NEAREST
                }
            } else {
                TextureOptions::LINEAR
            };
            ctx.load_texture(format!("room-wall-{i}"), im.clone(), o)
        })
        .collect();
    let t = Arc::new(t);
    ctx.data_mut(|d| d.insert_temp(key, t.clone()));
    Some(t)
}

/// Have the pictures ready before the room is opened: true once they are. Until then `draw` is the plain dark page.
pub fn ready(ctx: &Context) -> bool {
    textures(ctx).is_some()
}

/// Wait for the pictures: for screenshots, which have one frame.
pub fn wait() {
    DECODED.get_or_init(decode);
}

/// What stands on the wall's floor, and so how the wall is cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The whole rig.
    Stage,
    /// The small chain over an open piece.
    Chain,
    /// One piece, open.
    Piece,
    /// A card in the gear page: no joints but the level one, no gap for a line.
    Card,
}

/// Where the wall, its foot and the gear are in a rect (points).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub kind: Kind,
    pub rect: Rect,
    /// The wall's foot: the floor starts.
    pub foot: f32,
    /// What the gear stands on.
    pub base: f32,
    /// The signal line's middle.
    pub line: f32,
    /// Nothing that stands there is taller than from `base` to here.
    pub top: f32,
}

impl Place {
    /// `narrow`: the page is laid out narrow (`look::narrow` of its width). `wrapped`: the names take two lines.
    pub fn new(rect: Rect, kind: Kind, narrow: bool, wrapped: bool) -> Place {
        let i = usize::from(!narrow);
        let h = look::of_points(rect.height());
        let (floor, behind) = match kind {
            Kind::Stage => {
                let (share, [small, wide, most]) = look::FLOOR;
                let f = (share * h).clamp(if narrow { small } else { wide }, most);
                (f, look::FLOOR_BEHIND * f)
            }
            Kind::Chain => look::CHAIN_FLOOR[i],
            Kind::Piece => look::PIECE_FLOOR[i],
            Kind::Card => (0.10 * h, 0.05 * h),
        };
        // (larger text needs more floor under the gear; the open piece and a card have none on it)
        let big = look::text_room().max(1.0);
        let lines = match kind {
            Kind::Stage => 2.0,
            Kind::Chain => 1.0,
            _ => 0.0,
        };
        let more = look::NAME_LINE * (lines * (big - 1.0) + if wrapped { big } else { 0.0 });
        let base = rect.max.y - look::px(floor + more);
        Place {
            kind,
            rect,
            foot: base - look::px(behind),
            base,
            line: base + look::px(look::LINE_UNDER),
            top: rect.min.y + look::px(look::HEADROOM[i]),
        }
    }

    /// The same with the floor `by` points higher (a low, wide rig: less empty wall over it).
    pub fn raised(self, by: f32) -> Place {
        Place {
            foot: self.foot - by,
            base: self.base - by,
            line: self.line - by,
            ..self
        }
    }
}

fn grey(v: f32) -> Color32 {
    Color32::from_gray((v * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// Light to add: no alpha, so it only brightens what's there.
fn light(tint: [f32; 3], v: f32) -> Color32 {
    let c = tint.map(|t| (t * v * 255.0).round().clamp(0.0, 255.0) as u8);
    Color32::from_rgba_premultiplied(c[0], c[1], c[2], 0)
}

/// A picture over the place: its wall rows to the wall, its floor rows to the floor.
fn sheet(p: &Painter, tex: &TextureHandle, at: &Place, c: Color32) {
    if c == Color32::TRANSPARENT {
        return;
    }
    let r = at.rect;
    // (half a row in from the joint, so neither side takes the other's light)
    let (cut, half) = (look::PIC_WALL / look::PIC_ROWS, 0.5 / look::PIC_ROWS);
    let mut m = Mesh::with_texture(tex.id());
    m.add_rect_with_uv(
        Rect::from_min_max(r.min, pos2(r.max.x, at.foot)),
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, cut - half)),
        c,
    );
    m.add_rect_with_uv(
        Rect::from_min_max(pos2(r.min.x, at.foot), r.max),
        Rect::from_min_max(pos2(0.0, cut + half), pos2(1.0, 1.0)),
        c,
    );
    p.add(Shape::mesh(m));
}

/// The dark rows (or columns) of a joint `n` pixels wide: how dark each is.
fn joint(n: i32) -> &'static [f32] {
    match n {
        1 => &[0.80],
        2 => &[0.40, 0.80],
        _ => &[0.40, 0.85, 0.60],
    }
}

/// The wall and floor in `at`, lit by `l`.
pub fn draw(p: &Painter, at: &Place, l: &Lamps) {
    let r = at.rect;
    let ppp = p.pixels_per_point();
    let snap = |v: f32| (v * ppp).round() as i32;
    let pt = |v: i32| v as f32 / ppp;
    let Some(tex) = textures(p.ctx()) else {
        p.rect_filled(r, 0.0, look::PAGE);
        return;
    };
    let at = &Place {
        foot: pt(snap(at.foot)),
        ..*at
    };
    sheet(p, &tex[PLATE], at, grey(look::PLATE));
    sheet(p, &tex[COVE], at, light(l.tint, look::PEAK_COVE * l.cove));
    sheet(p, &tex[LOW], at, light(l.tint, look::PEAK_LOW * l.low));
    sheet(p, &tex[ROOM], at, light(l.tint_room, look::PEAK_ROOM * l.room));
    sheet(
        p,
        &tex[SEAM],
        at,
        light(look::TINT_REC, look::PEAK_SEAM * look::REC_GLOW * l.rec),
    );

    let mut m = Mesh::default();
    let mut bar = |x0: i32, y0: i32, x1: i32, y1: i32, a: f32| {
        let c = Color32::from_black_alpha((a.clamp(0.0, 1.0) * 255.0) as u8);
        m.add_colored_rect(Rect::from_min_max(pos2(pt(x0), pt(y0)), pos2(pt(x1), pt(y1))), c);
    };
    let (x0, x1, y0, foot) = (snap(r.min.x), snap(r.max.x), snap(r.min.y), snap(at.foot));
    // the panels' joints: whole pixels, one in a small window, three in the largest
    let n = match snap(r.width()) {
        ..900 => 1,
        900..1900 => 2,
        _ => 3,
    };
    let (n, dark) = match at.kind {
        Kind::Card => (1, 0.55),
        Kind::Chain => ((n - 1).max(1), 0.75),
        _ => (n, 1.0),
    };
    if at.kind != Kind::Card {
        for f in look::JOINTS_X {
            let x = x0 + ((x1 - x0) as f32 * f).round() as i32;
            for (i, a) in joint(n).iter().enumerate() {
                bar(x + i as i32, y0, x + i as i32 + 1, foot, a * dark);
            }
        }
    }
    let y = y0 + ((foot - y0) as f32 * look::JOINT_Y).round() as i32;
    for (i, a) in joint(n).iter().enumerate() {
        bar(x0, y + i as i32, x1, y + i as i32 + 1, a * 1.1 * dark);
    }
    // the gap at the wall's foot
    let gap = ((look::px(look::GAP) * ppp).round() as i32)
        .min((foot - y0) / 24)
        .max(2);
    for i in 0..gap {
        let a = if i == 0 || i == gap - 1 { 0.55 } else { 0.94 };
        bar(x0, foot - gap + i, x1, foot - gap + i + 1, a);
    }
    p.add(Shape::mesh(m));
    // recording: one fine red line in it
    if l.rec > 0.0 {
        let t = (look::px(2.0) * ppp).round().max(1.0) as i32;
        let y = foot - gap / 2 - t / 2;
        let fade = 0.16 * r.width();
        let c = look::TINT_REC.map(|v| (v * look::REC_LINE * l.rec * 255.0) as u8);
        let on = Color32::from_rgb(c[0], c[1], c[2]).gamma_multiply(l.rec);
        let mut m = Mesh::default();
        for (i, (x, c)) in [
            (r.min.x, Color32::TRANSPARENT),
            (r.min.x + fade, on),
            (r.max.x - fade, on),
            (r.max.x, Color32::TRANSPARENT),
        ]
        .into_iter()
        .enumerate()
        {
            m.colored_vertex(pos2(x, pt(y)), c);
            m.colored_vertex(pos2(x, pt(y + t)), c);
            if i > 0 {
                let k = i as u32 * 2;
                m.add_triangle(k - 2, k - 1, k);
                m.add_triangle(k - 1, k, k + 1);
            }
        }
        p.add(Shape::mesh(m));
    }
    // the grain, a texel to a pixel
    let g = tex[GRAIN].size_vec2();
    let mut m = Mesh::with_texture(tex[GRAIN].id());
    m.add_rect_with_uv(
        r,
        Rect::from_min_size(Pos2::ZERO, vec2(r.width() * ppp / g.x, r.height() * ppp / g.y)),
        Color32::from_white_alpha(64),
    );
    p.add(Shape::mesh(m));
}

/// Round a picture's corners (`r` of radius `rad`) by painting what's outside them in the page's colour. `foot`: the
/// lower two as well (not where a panel goes on under it).
pub fn corners(p: &Painter, r: Rect, rad: f32, foot: bool, page: Color32) {
    let mut m = Mesh::default();
    let mut corner = |at: Pos2, dx: f32, dy: f32| {
        let b = m.vertices.len() as u32;
        m.colored_vertex(at, page);
        const N: u32 = 8;
        for i in 0..=N {
            let a = std::f32::consts::FRAC_PI_2 * i as f32 / N as f32;
            m.colored_vertex(
                at + egui::vec2(dx * rad * (1.0 - a.cos()), dy * rad * (1.0 - a.sin())),
                page,
            );
            if i > 0 {
                m.add_triangle(b, b + i, b + i + 1);
            }
        }
    };
    corner(r.left_top(), 1.0, 1.0);
    corner(r.right_top(), -1.0, 1.0);
    if foot {
        corner(r.left_bottom(), 1.0, -1.0);
        corner(r.right_bottom(), -1.0, -1.0);
    }
    p.add(Shape::mesh(m));
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_ui::units;

    fn at(w: f32, h: f32, f: impl Fn(f32)) {
        let s = (w as f64 / 1400.0).min(h as f64 / 820.0).clamp(0.7, 2.2);
        units::with_scale(s, || f(s as f32));
    }

    #[test]
    fn every_picture_of_the_room_is_there_and_the_size_it_should_be() {
        let ims = decode();
        assert_eq!(ims.len(), PICTURES.len());
        for i in &ims[..SEAM + 1] {
            assert_eq!(i.size[1] as f32, look::PIC_ROWS);
            assert!(
                i.pixels.iter().all(|p| p.a() == 255),
                "a lamp's picture has no holes"
            );
        }
        assert_eq!(ims[GRAIN].size, [128, 128]);
        assert!(PICTURES.iter().map(|b| b.len()).sum::<usize>() < 60_000);
    }

    /// The gear's floor, the line and the names fit, and the wall is most of the picture, at every size.
    #[test]
    fn the_wall_is_cut_for_every_window() {
        for (w, h, stage) in [
            (980.0, 574.0, vec2(660.0, 250.0)),
            (1600.0, 900.0, vec2(1248.0, 538.0)),
            (2560.0, 1440.0, vec2(1996.0, 860.0)),
        ] {
            at(w, h, |s| {
                for kind in [Kind::Stage, Kind::Chain, Kind::Piece, Kind::Card] {
                    for wrapped in [false, true] {
                        let r = Rect::from_min_size(pos2(10.0, 20.0), stage / s);
                        let p = Place::new(r, kind, w < 1000.0, wrapped);
                        assert!(
                            p.top < p.foot && p.foot < p.base && p.base < p.line && p.line < r.max.y,
                            "{p:?}"
                        );
                        assert!((p.foot - r.min.y) / r.height() > 0.5, "{kind:?} at {w}: {p:?}");
                    }
                }
            });
        }
        at(1600.0, 900.0, |s| {
            // (look D's own picture: the foot 99 pixels and the gear 83 over the stage's edge)
            let r = Rect::from_min_size(Pos2::ZERO, vec2(1248.0, 538.0) / s);
            let p = Place::new(r, Kind::Stage, false, false);
            assert!(
                ((r.max.y - p.foot) * s - 99.0).abs() < 1.5 && ((r.max.y - p.base) * s - 83.0).abs() < 1.5
            );
        });
    }

    /// The names stand on a floor the lamps light: they can be read whatever the rig sounds like, awake or not.
    #[test]
    fn names_can_be_read_on_the_floor_under_any_sound() {
        use super::super::light::Sound;
        let ims = decode();
        // (the floor from a little in front of the gear: `Row` puts the names there)
        let from = (look::PIC_WALL + 0.36 * (look::PIC_ROWS - look::PIC_WALL)) as usize;
        let brightest = |i: usize| {
            let w = ims[i].size[0];
            let v = ims[i].pixels[from * w..].iter().map(|p| p.r()).max().unwrap_or(0);
            v as f32 / 255.0
        };
        let at = [PLATE, COVE, LOW, ROOM, SEAM].map(brightest);
        for i in 0..=100 {
            let s = Sound {
                driven: (i % 11).min(10) as f32 / 10.0,
                space: (i / 11) as f32 / 10.0,
            };
            for rec in [0.0, 1.0] {
                let l = Lamps::of(s, 1.0, rec);
                let c: [f32; 3] = std::array::from_fn(|k| {
                    at[0] * look::PLATE
                        + at[1] * look::PEAK_COVE * l.cove * l.tint[k]
                        + at[2] * look::PEAK_LOW * l.low * l.tint[k]
                        + at[3] * look::PEAK_ROOM * l.room * l.tint_room[k]
                        + at[4] * look::PEAK_SEAM * look::REC_GLOW * rec * look::TINT_REC[k]
                });
                let [r, g, b] = c.map(|v| (v.min(1.0) * 255.0) as u8);
                let floor = Color32::from_rgb(r, g, b);
                let k = look::contrast(look::CAPTION_FLOOR, floor);
                assert!(k >= 4.5, "{s:?} rec {rec}: {floor:?} {k:.2}");
            }
        }
    }
}
