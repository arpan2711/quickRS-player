//! The Score card's streak: molten glass (P62.8, D1104; new in quickRS). On a streak the whole card turns to dark
//! glass with one slow stream of melt inside it: it enters low, climbs to the right on a folded card, and runs behind
//! and under the accuracy ring on the open one. An ember at 12 in a row, full heat at 200; when the streak breaks it
//! cools in 0.7 s, white heat first, then the orange, then the glass.
//!
//! The melt is three photo-like textures (cool, mid, hot; `assets/melt/`, a lighter set for Daylight) on one mesh with
//! the same uv, each showing where the heat passes its own threshold. The mesh is the card's rounded outline at a few
//! insets (so the edge refracts and carries its own light) with a coarse grid inside. Lengths here are "m": the
//! mock-up's pixels, 43 to a folded card's height. What doesn't move is worked out once (`Geo`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Mutex;

use egui::epaint::{Vertex, WHITE_UV};
use egui::{
    Color32, ColorImage, Context, Mesh, Painter, Pos2, Rect, Shape, TextureHandle, TextureId, TextureOptions,
    Vec2, pos2, vec2,
};

use crate::knobs::RingBand;
use crate::units::px;

/// How long the melt takes to cool when the streak breaks (s).
pub const COOL_S: f64 = 0.7;
/// The time constant it climbs with (s).
const EASE_S: f32 = 0.45;
/// The streak at full heat: nothing changes past it.
pub const FULL: u32 = 200;
/// The drift, m a second.
const SPEED: f64 = 7.5;
/// The texture: its width, height, the mirrored margin above the picture, and the row its brightest vein lies on.
const TEX_W: f32 = 1024.0;
const TEX_H: f32 = 591.0;
const MARGIN: f32 = 112.0;
const VEIN: f32 = 280.0 * 1024.0 / 1196.0;
/// How far the light reaches outside the card (m).
const REACH: f32 = 14.0;

fn sm(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `x` through the points (`xs` rising), flat outside them.
fn interp(x: f32, xs: &[f32], ys: &[f32]) -> f32 {
    let i = xs.partition_point(|&v| v <= x);
    if i == 0 {
        return ys[0];
    }
    if i == xs.len() {
        return ys[i - 1];
    }
    ys[i - 1] + (ys[i] - ys[i - 1]) * (x - xs[i - 1]) / (xs[i] - xs[i - 1])
}

fn bell(x: f32) -> f32 {
    (-x * x).exp()
}

// -- the streak's look -----------------------------------------------------------------------------------------------

/// How strong each part of the picture is, 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// How far the stream has come out of its corner.
    pub reach: f32,
    pub glass: f32,
    pub cool: f32,
    pub mid: f32,
    pub hot: f32,
    pub halo: f32,
    pub ring: f32,
}

impl Look {
    fn each(self, o: Look, f: impl Fn(f32, f32) -> f32) -> Look {
        Look {
            reach: f(self.reach, o.reach),
            glass: f(self.glass, o.glass),
            cool: f(self.cool, o.cool),
            mid: f(self.mid, o.mid),
            hot: f(self.hot, o.hot),
            halo: f(self.halo, o.halo),
            ring: f(self.ring, o.ring),
        }
    }

    fn far(self, o: Look) -> f32 {
        let d = self.each(o, |a, b| (a - b).abs());
        [d.reach, d.glass, d.cool, d.mid, d.hot, d.halo, d.ring]
            .into_iter()
            .fold(0.0, f32::max)
    }

    /// Anything to draw.
    pub fn lit(&self) -> bool {
        self.glass > 0.003
    }
}

/// What a streak looks like.
pub fn look(streak: u32) -> Look {
    const AT: [f32; 7] = [0.0, 4.0, 12.0, 30.0, 50.0, 100.0, FULL as f32];
    let x = (streak.min(FULL) as f32).ln_1p();
    let xs = AT.map(f32::ln_1p);
    let f = |v: [f32; 7]| interp(x, &xs, &v);
    let mid = f([0.0, 0.0, 0.10, 0.42, 0.68, 0.88, 1.0]);
    Look {
        reach: ((mid - 0.10) / 0.90).clamp(0.0, 1.0),
        glass: f([0.0, 0.45, 1.0, 1.0, 1.0, 1.0, 1.0]),
        cool: f([0.0, 0.25, 0.85, 1.0, 1.0, 1.0, 1.0]),
        mid,
        hot: f([0.0, 0.0, 0.0, 0.0, 0.12, 0.48, 0.86]),
        halo: f([0.0, 0.0, 0.05, 0.18, 0.32, 0.66, 1.0]),
        ring: f([0.0, 0.03, 0.10, 0.34, 0.60, 0.84, 1.0]),
    }
}

/// `from` a part `u` (0-1) into its cooling: the white heat goes first, the glass last.
pub fn cooling(from: Look, u: f32) -> Look {
    let d = |a, b| 1.0 - sm(a, b, u);
    Look {
        reach: from.reach,
        hot: from.hot * d(0.0, 0.38),
        halo: from.halo * d(0.0, 0.45),
        mid: from.mid * d(0.06, 0.70),
        ring: from.ring * d(0.05, 0.95),
        cool: from.cool * d(0.30, 0.92),
        glass: from.glass * d(0.58, 1.0),
    }
}

/// The melt from frame to frame.
#[derive(Default)]
pub struct Melt {
    look: Look,
    streak: u32,
    cool: Option<(f64, Look)>,
    last: Option<f64>,
    /// How long it has flowed (s).
    flow: f64,
    geo: Option<Geo>,
}

impl Melt {
    pub fn look(&self) -> Look {
        self.look
    }

    /// Straight to a streak's look, flowed `flow` seconds (screenshots).
    pub fn snap(&mut self, streak: u32, flow: f64) {
        self.look = look(streak);
        self.streak = streak;
        self.cool = None;
        self.flow = flow;
    }

    /// On to `now` (seconds) with this streak; it flows at `pace` (0: still, the song paused).
    pub fn update(&mut self, now: f64, streak: u32, pace: f64) -> Look {
        let gap = self.last.map_or(0.0, |l| now - l);
        self.last = Some(now);
        if gap > 1.0 {
            // (not drawn for a while: as it is now, not where it was)
            self.look = look(streak);
            self.cool = None;
        }
        let dt = gap.clamp(0.0, 0.1);
        self.flow += dt * pace;
        if streak < self.streak && self.cool.is_none() && self.look.lit() {
            self.cool = Some((now, self.look));
        }
        self.streak = streak;
        if let Some((t0, from)) = self.cool {
            let u = ((now - t0) / COOL_S) as f32;
            if u < 1.0 {
                self.look = cooling(from, u);
                return self.look;
            }
            self.cool = None;
            self.look = Look::default();
        }
        let want = look(streak);
        self.look = if self.look.far(want) < 0.002 {
            want
        } else {
            let k = 1.0 - (-dt as f32 / EASE_S).exp();
            self.look.each(want, |a, b| a + (b - a) * k)
        };
        self.look
    }

    /// Whether the next frame differs from this one (`flowing`: the song runs).
    pub fn moving(&self, flowing: bool) -> bool {
        self.cool.is_some() || (flowing && self.look.lit()) || self.look != look(self.streak)
    }
}

// -- the words' colours ----------------------------------------------------------------------------------------------

/// The words' colours on the glass (each faded in from the theme's with `Look::glass`: `tint`).
pub struct Ink {
    pub label: [u8; 3],
    pub strong: [u8; 3],
    pub arrow: [u8; 3],
    /// The open card's small words, its streak and multiplier, its best run.
    pub caption: [u8; 3],
    pub heat: [u8; 3],
    pub best: [u8; 3],
    pub hit: [u8; 3],
    pub late: [u8; 3],
    pub miss: [u8; 3],
}

pub fn ink(l: &Look, light: bool) -> Ink {
    if light {
        return Ink {
            label: [92, 52, 24],
            strong: [36, 20, 10],
            arrow: [80, 44, 20],
            caption: [92, 54, 28],
            heat: [108, 62, 0],
            best: [120, 52, 0],
            hit: [0, 88, 56],
            late: [14, 72, 150],
            miss: [156, 28, 14],
        };
    }
    let k = l.mid.min(1.0);
    let m = |a: f32, b: f32| (a + (b - a) * k).round() as u8;
    Ink {
        label: [222, 200, 178],
        strong: [255, 251, 244],
        arrow: [252, 240, 226],
        caption: [190, 176, 164],
        heat: [m(226.0, 250.0), m(196.0, 190.0), m(150.0, 92.0)],
        best: [242, 181, 60],
        hit: [88, 212, 146],
        late: [116, 184, 255],
        miss: [250, 112, 96],
    }
}

/// `base` on its way to `to`.
pub fn tint(base: Color32, to: [u8; 3], k: f32) -> Color32 {
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(m(base.r(), to[0]), m(base.g(), to[1]), m(base.b(), to[2]))
}

// -- the textures ----------------------------------------------------------------------------------------------------

macro_rules! melt {
    ($n:literal) => {
        include_bytes!(concat!("../../../assets/melt/melt_", $n, ".webp")).as_slice()
    };
}
static DARK: [&[u8]; 3] = [melt!("cool"), melt!("mid"), melt!("hot")];
static LIGHT: [&[u8]; 3] = [melt!("dcool"), melt!("dmid"), melt!("dhot")];

/// Which set: Daylight's, and at what part of its size (1, 2, 4: egui makes no smaller copies itself, and a small
/// window would shimmer).
type Which = (bool, u32);

/// Decoded, waiting for the UI thread to put them on the GPU; None while a thread is at it.
static READY: Mutex<Option<HashMap<Which, Option<Vec<ColorImage>>>>> = Mutex::new(None);

struct Set {
    which: Which,
    tex: Vec<TextureHandle>,
}

thread_local! {
    static SET: RefCell<Option<Set>> = const { RefCell::new(None) };
}

fn decode((light, part): Which) -> Vec<ColorImage> {
    let set = if light { &LIGHT } else { &DARK };
    set.iter()
        .map(|b| {
            let mut im = image::load_from_memory(b).expect("melt texture").to_rgb8();
            if part > 1 {
                let (w, h) = (im.width() / part, im.height() / part);
                im = image::imageops::resize(&im, w, h, image::imageops::FilterType::Triangle);
            }
            ColorImage::from_rgb([im.width() as usize, im.height() as usize], &im)
        })
        .collect()
}

fn which(ppp: f32, light: bool) -> Which {
    // (a folded card shows 2.3 texels an m)
    let per_px = 2.3 / (m_pts() * ppp).max(0.05);
    let part = if per_px > 6.0 {
        4
    } else if per_px > 3.0 {
        2
    } else {
        1
    };
    (light, part)
}

/// Gets the melt's pictures ready, off the UI thread, then onto the GPU one a frame, so a streak never waits for them;
/// true once they are. `wait`: now (screenshots).
pub fn warm(ctx: &Context, light: bool, wait: bool) -> bool {
    let w = which(ctx.pixels_per_point(), light);
    SET.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(set) = s.as_ref()
            && set.which == w
            && set.tex.len() == 3
        {
            return true;
        }
        let mut ready = READY.lock().unwrap_or_else(|e| e.into_inner());
        let ready = ready.get_or_insert_with(HashMap::new);
        if wait {
            ready.insert(w, Some(decode(w)));
        }
        match ready.get_mut(&w) {
            None => {
                ready.insert(w, None);
                let job = move || {
                    let ims = decode(w);
                    let mut r = READY.lock().unwrap_or_else(|e| e.into_inner());
                    r.get_or_insert_with(HashMap::new).insert(w, Some(ims));
                };
                if std::thread::Builder::new()
                    .name("melt".into())
                    .spawn(job)
                    .is_err()
                {
                    ready.remove(&w);
                }
                false
            }
            Some(None) => false,
            Some(Some(ims)) => {
                if s.as_ref().is_none_or(|x| x.which != w) {
                    *s = Some(Set {
                        which: w,
                        tex: Vec::new(),
                    });
                }
                let set = s.as_mut().expect("set above");
                let opt = TextureOptions {
                    wrap_mode: egui::TextureWrapMode::Repeat,
                    ..TextureOptions::LINEAR
                };
                while set.tex.len() < 3 && !ims.is_empty() {
                    set.tex.push(ctx.load_texture("melt", ims.remove(0), opt));
                    if !wait {
                        break;
                    }
                }
                let done = set.tex.len() == 3;
                if ims.is_empty() {
                    ready.remove(&w);
                }
                done
            }
        }
    })
}

fn textures(light: bool) -> Option<[TextureId; 3]> {
    SET.with(|s| {
        let s = s.borrow();
        let set = s.as_ref().filter(|s| s.which.0 == light && s.tex.len() == 3)?;
        Some([set.tex[0].id(), set.tex[1].id(), set.tex[2].id()])
    })
}

// -- the card --------------------------------------------------------------------------------------------------------

/// One m in points.
fn m_pts() -> f32 {
    px(34.0) / 43.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A folded tile of the side column.
    Fold,
    /// A full screen's folded card.
    Dock,
    /// The open card, in either.
    Open,
}

/// A card to fill with melt.
#[derive(Clone, Copy, Debug)]
pub struct Card {
    pub kind: Kind,
    pub rect: Rect,
    /// Its corners (points, before `px`).
    pub radius: f32,
    /// Where a folded card's words end, or the open one's ring (points from its left): the stream keeps off them.
    pub words: f32,
    /// Where the open card's bottom row starts (points from its top).
    pub foot: f32,
    pub light: bool,
    /// On the highway: dimmer.
    pub calm: bool,
}

/// The mock-up's cards: width, height, where the words (the ring) end.
fn model(kind: Kind) -> (f32, f32, f32) {
    match kind {
        Kind::Fold => (456.0, 43.0, 188.0),
        Kind::Dock => (276.0, 43.0, 190.0),
        Kind::Open => (456.0, 214.0, 150.0),
    }
}

/// The stream's centre line, at `x` of the mock-up's card.
fn line(kind: Kind, reach: f32, x: f32) -> f32 {
    let w = model(kind).0;
    // (a young streak is an ember in the bottom right corner; the stream climbs from there)
    let low = (1.0 - reach) * (24.0 * sm(w * 0.55, w * 0.95, x) + 3.0);
    match kind {
        Kind::Open => interp(
            x,
            &[-30.0, 0.0, 40.0, 90.0, 150.0, 215.0, 300.0, 500.0],
            &[112.0, 124.0, 160.0, 186.0, 198.0, 206.0, 214.0, 222.0],
        ),
        Kind::Dock => {
            low + interp(
                x,
                &[-20.0, 40.0, 110.0, 180.0, 200.0, 218.0, 250.0, 300.0],
                &[46.0, 45.0, 44.0, 41.0, 34.0, 25.0, 19.0, 16.0],
            )
        }
        Kind::Fold => {
            low + interp(
                x,
                &[-20.0, 60.0, 170.0, 240.0, 300.0, 360.0, 410.0, 480.0],
                &[43.0, 41.0, 36.0, 30.0, 24.0, 18.0, 14.0, 11.0],
            )
        }
    }
}

/// How much heat may show at a point of the mock-up's card.
fn heat(kind: Kind, light: bool, reach: f32, x: f32, y: f32) -> f32 {
    let d = y - line(kind, reach, x);
    let fall = |w: f32| (-(d.abs() / w).powf(1.9)).exp();
    let both = |a: f32, b: f32| a.max(b) + 0.10 * a.min(b);
    if kind == Kind::Open {
        let w = if d < 0.0 {
            interp(
                x,
                &[0.0, 110.0, 170.0, 250.0, 460.0],
                &[74.0, 66.0, 46.0, 36.0, 30.0],
            )
        } else {
            46.0
        };
        let mut a = fall(w)
            * interp(
                x,
                &[-30.0, 0.0, 130.0, 210.0, 300.0, 380.0, 500.0],
                &[1.0, 1.0, 1.0, 0.82, 0.46, 0.26, 0.16],
            )
            * interp(x, &[-30.0, 16.0, 60.0], &[1.18, 1.18, 1.0]);
        let deep = interp(x, &[0.0, 30.0, 90.0], &[1.0, 0.92, 0.70]);
        a *= 1.0 + (deep - 1.0) * sm(186.0, 198.0, y);
        let b = interp(
            x,
            &[-20.0, 0.0, 60.0, 170.0, 300.0],
            &[0.46, 0.42, 0.22, 0.06, 0.03],
        ) * interp(y, &[0.0, 50.0, 110.0], &[0.62, 0.70, 1.0]);
        return both(a, b);
    }
    let dock = kind == Kind::Dock;
    let w = match (d < 0.0, dock) {
        (false, _) => 26.0,
        (true, true) => interp(x, &[0.0, 188.0, 212.0], &[8.5, 9.0, 17.0]),
        (true, false) => interp(x, &[0.0, 188.0, 225.0], &[13.0, 13.0, 18.0]),
    };
    let (along, rest) = if dock {
        (
            interp(
                x,
                &[
                    -20.0, 20.0, 100.0, 176.0, 196.0, 212.0, 226.0, 240.0, 254.0, 300.0,
                ],
                &[0.26, 0.38, 0.58, 0.70, 0.80, 0.82, 0.66, 0.46, 0.44, 0.55],
            ),
            interp(
                x,
                &[0.0, 190.0, 215.0, 240.0, 276.0],
                &[0.13, 0.13, 0.28, 0.30, 0.34],
            ),
        )
    } else {
        (
            interp(
                x,
                &[
                    -20.0, 40.0, 130.0, 200.0, 238.0, 288.0, 330.0, 368.0, 396.0, 418.0, 440.0, 500.0,
                ],
                &[
                    0.24, 0.27, 0.35, 0.49, 0.68, 0.90, 1.0, 0.84, 0.56, 0.36, 0.32, 0.36,
                ],
            ),
            interp(
                x,
                &[0.0, 190.0, 300.0, 390.0, 430.0, 456.0],
                &[0.12, 0.15, 0.30, 0.24, 0.16, 0.20],
            ),
        )
    };
    let mut a = both(fall(w) * along, rest);
    // (a short streak lights only the right-hand end; full heat the bottom edge from end to end)
    let (x0, wide) = if dock {
        (
            interp(reach, &[0.0, 0.64, 1.0], &[182.0, 160.0, -60.0]),
            interp(reach, &[0.64, 1.0], &[52.0, 90.0]),
        )
    } else {
        ((1.0 - reach) * 190.0 - 60.0 * reach, 90.0)
    };
    a *= sm(x0, x0 + wide, x);
    if light && !dock {
        a = a.max(0.88 * reach * sm(330.0, 380.0, x) * bell(d / 30.0));
    }
    let (cw, ch, _) = model(kind);
    let (len, tall) = match (dock, light) {
        (true, _) => (74.0, 15.0),
        (false, true) => (230.0, 11.0),
        (false, false) => (170.0, 14.0),
    };
    let young = 1.0 - sm(0.0, 0.5, reach);
    let ember = sm(cw - len, cw - 0.2 * len, x) * bell((ch - 4.0 - y).clamp(0.0, 99.0) / tall);
    a * (1.0 - young) + 1.12 * ember * young
}

/// What doesn't move of a card's vertex. Places are m from the card's top left.
#[derive(Clone, Copy, Debug)]
struct Still {
    at: Vec2,
    heat: f32,
    /// Where it looks into the texture (texels, before the drift).
    uv: Vec2,
    /// The waves' phases there (`WAVES`).
    phase: [f32; 5],
    /// How near a folded card's arrow it is (the orange holds back there).
    arrow: f32,
    /// The edge's own light: all round, along the bottom, the studio's along the top; where the melt lights it.
    edge: [f32; 3],
    gate: f32,
    /// How far right of the ring it is (the open card's faint warmth).
    right: f32,
    down: f32,
    /// 0 on the feather outside the outline.
    cover: f32,
}

/// The waves that make the melt sway (3, m) and swell (2): seconds a turn.
const WAVES: [f64; 5] = [6.1, 4.9, 7.3, 7.1, 0.0];

#[derive(PartialEq, Clone, Copy, Debug)]
struct Key {
    kind: Kind,
    size: [f32; 2],
    radius: f32,
    words: f32,
    foot: f32,
    reach: f32,
    light: bool,
    /// Physical pixels an m.
    scale: f32,
}

struct Geo {
    key: Key,
    face: Vec<Still>,
    tris: Vec<u32>,
    /// The light outside: the place, how strong, the vertex of `face` that feeds it.
    halo: Vec<(Vec2, f32, u32)>,
    halo_tris: Vec<u32>,
}

/// A rounded rect's outline `inset` in from its edge (out when negative): the points and which way is out. The same
/// number at every inset.
fn outline(w: f32, h: f32, r: f32, inset: f32, xs: &[f32], ys: &[f32], arc: usize) -> Vec<(Vec2, Vec2)> {
    let rr = (r - inset).max(0.0);
    let mut out = Vec::with_capacity(2 * (xs.len() + ys.len()) + 4 * arc);
    let corner = |out: &mut Vec<(Vec2, Vec2)>, c: Vec2, from: f32| {
        for k in 1..arc {
            let (s, co) = (from + FRAC_PI_2 * k as f32 / arc as f32).sin_cos();
            let n = vec2(co, s);
            out.push((c + n * rr, n));
        }
    };
    let i = inset.min(r);
    out.extend(xs.iter().map(|&x| (vec2(x, i), vec2(0.0, -1.0))));
    corner(&mut out, vec2(w - r, r), -FRAC_PI_2);
    out.extend(ys.iter().map(|&y| (vec2(w - i, y), vec2(1.0, 0.0))));
    corner(&mut out, vec2(w - r, h - r), 0.0);
    out.extend(xs.iter().rev().map(|&x| (vec2(x, h - i), vec2(0.0, 1.0))));
    corner(&mut out, vec2(r, h - r), FRAC_PI_2);
    out.extend(ys.iter().rev().map(|&y| (vec2(i, y), vec2(-1.0, 0.0))));
    corner(&mut out, vec2(r, r), PI);
    out
}

/// Quads between rings of `n` points, one after the other from vertex `base`, each ring closed.
fn rings(tris: &mut Vec<u32>, base: u32, n: u32, count: u32) {
    for k in 0..count.saturating_sub(1) {
        for i in 0..n {
            let j = (i + 1) % n;
            let (a, b) = (base + k * n + i, base + k * n + j);
            tris.extend([a, b, a + n, b, b + n, a + n]);
        }
    }
}

fn steps(a: f32, b: f32, step: f32) -> Vec<f32> {
    let n = ((b - a) / step).ceil().max(1.0) as usize;
    (0..=n).map(|i| a + (b - a) * i as f32 / n as f32).collect()
}

impl Geo {
    fn new(key: Key) -> Geo {
        let [w, h] = key.size;
        let r = key.radius.min(w / 2.0).min(h / 2.0);
        let (mw, mh, mwords) = model(key.kind);
        let open = key.kind == Kind::Open;
        let scl = if open { 1.55 } else { 2.3 };
        let half_px = 0.5 / key.scale.max(0.05);
        // the card's own width and height onto the mock-up's: the words (the ring) and what's right of them, the
        // open card's rows and its foot
        let words = key.words.clamp(1.0, w - 1.0);
        let mx = |x: f32| {
            if x < words {
                x * mwords / words
            } else {
                mwords + (x - words) * (mw - mwords) / (w - words)
            }
        };
        let foot = key.foot.clamp(1.0, h - 1.0);
        let my = |y: f32| {
            if !open {
                y * mh / h
            } else if y < foot {
                y * 159.0 / foot
            } else {
                159.0 + (y - foot) * (mh - 159.0) / (h - foot)
            }
        };
        let still = |at: Vec2, out: Vec2, inset: f32, cover: f32| {
            // the slab bends what's seen through its edge
            let deep = interp(
                inset.max(0.0),
                &[0.0, 2.5, 5.0, 7.5, 10.0, 15.0, 20.0],
                &[5.0, 6.0, 7.2, 8.8, 11.0, 15.5, 20.0],
            );
            let s = at - out * (deep - inset.max(0.0)).max(0.0);
            let (x, y) = (mx(s.x), my(s.y));
            let arrow = if open {
                0.0
            } else {
                let c = w - if key.kind == Kind::Dock { 26.0 } else { 30.0 };
                sm(c - 60.0, c - 14.0, s.x)
            };
            let i = inset.max(half_px);
            let top = if out.y < 0.0 { (-out.y).powf(0.7) } else { 0.0 };
            let studio = (0.85 * bell((i - 1.1) / 0.62) + 0.12 * bell((i - 1.8) / 2.0))
                * bell((at.x / w - 0.20) / 0.17)
                * top;
            let bottom = bell((i - 1.2) / 0.8) * out.y.max(0.0).sqrt();
            let gate = match key.kind {
                Kind::Open => 1.0 - sm(mw * 0.22, mw * 0.58, x),
                Kind::Dock => sm(178.0, 215.0, x),
                Kind::Fold => sm(mw * 0.3, mw * 0.62, x),
            };
            Still {
                at,
                heat: heat(key.kind, key.light, key.reach, x, y),
                uv: vec2(s.x * scl, VEIN + (y - line(key.kind, key.reach, x)) * scl),
                phase: [
                    s.x / 61.0 + s.y / 27.0,
                    s.x / 31.0,
                    s.x / 83.0 - s.y / 45.0,
                    s.x / 170.0,
                    s.x / 46.0 + s.y / 40.0 + 1.0,
                ],
                arrow,
                edge: [bell((i - 1.3) / 1.1), bottom, studio],
                gate,
                right: sm(120.0, 330.0, x),
                down: at.y / h,
                cover,
            }
        };
        let (xs, ys) = (steps(r, w - r, 10.0), steps(r, h - r, 10.0));
        let arc = 8;
        let mut insets = vec![-half_px, half_px];
        for i in [1.3, 2.6, 4.0, 5.0, 7.5, 10.0, 15.0, 20.0] {
            if i > insets[insets.len() - 1] + 0.3 && i < r - 0.5 {
                insets.push(i);
            }
        }
        insets.push(r);
        let mut face = Vec::new();
        let mut n = 0;
        for (k, &i) in insets.iter().enumerate() {
            let o = outline(w, h, r, i, &xs, &ys, arc);
            n = o.len() as u32;
            face.extend(
                o.into_iter()
                    .map(|(at, out)| still(at, out, i, if k == 0 { 0.0 } else { 1.0 })),
            );
        }
        let mut tris = Vec::new();
        rings(&mut tris, 0, n, insets.len() as u32);
        if h - 2.0 * r > 1.0 {
            let base = face.len() as u32;
            for &y in &ys {
                face.extend(xs.iter().map(|&x| still(vec2(x, y), Vec2::ZERO, 99.0, 1.0)));
            }
            let c = xs.len() as u32;
            for j in 0..ys.len() as u32 - 1 {
                for i in 0..c - 1 {
                    let a = base + j * c + i;
                    tris.extend([a, a + 1, a + c, a + 1, a + c + 1, a + c]);
                }
            }
        }
        // (fed by the ring of vertices about 7 m in)
        let feed = insets.iter().position(|&i| i >= 7.0).unwrap_or(insets.len() - 1) as u32;
        let outs = [0.0, 1.5, 3.5, 6.0, 9.0, REACH];
        let mut halo = Vec::new();
        for d in outs {
            let fall = (0.80 * (-d / 4.5).exp() + 0.20 * (-d / 13.0).exp()) * sm(REACH - 1.0, REACH * 0.3, d);
            for (i, (at, _)) in outline(w, h, r, -d, &xs, &ys, arc).into_iter().enumerate() {
                let side = if open { 1.0 - sm(0.22, 0.62, at.x / w) } else { 1.0 };
                halo.push((at, fall * side, feed * n + i as u32));
            }
        }
        let mut halo_tris = Vec::new();
        rings(&mut halo_tris, 0, n, outs.len() as u32);
        Geo {
            key,
            face,
            tris,
            halo,
            halo_tris,
        }
    }
}

/// A premultiplied colour laid over what's there: `rgb` (0-255) at `a`, hiding `hide` of it.
fn lay(rgb: [f32; 3], a: f32, hide: f32) -> [f32; 4] {
    let a = a.clamp(0.0, 1.0);
    [rgb[0] * a, rgb[1] * a, rgb[2] * a, a * hide]
}

/// `b` over `a`.
fn over(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let k = 1.0 - b[3];
    [
        a[0] * k + b[0],
        a[1] * k + b[1],
        a[2] * k + b[2],
        1.0 - (1.0 - a[3]) * k,
    ]
}

fn colour(c: [f32; 4]) -> Color32 {
    let f = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(f(c[0]), f(c[1]), f(c[2]), f(c[3] * 255.0))
}

/// A texture's vertex colour at `a`, its light at `k` of itself.
fn sheet(a: f32, k: f32) -> Color32 {
    let a = a.clamp(0.0, 1.0);
    colour([255.0 * a * k, 255.0 * a * k, 255.0 * a * k, a])
}

/// The triangles with anything to show.
fn seen(tris: &[u32], v: &[Vertex]) -> Vec<u32> {
    let on = |i: u32| v[i as usize].color != Color32::TRANSPARENT;
    tris.chunks_exact(3)
        .filter(|t| on(t[0]) || on(t[1]) || on(t[2]))
        .flatten()
        .copied()
        .collect()
}

fn add(p: &Painter, tex: TextureId, vertices: Vec<Vertex>, tris: &[u32]) {
    let indices = seen(tris, &vertices);
    if !indices.is_empty() {
        p.add(Shape::mesh(Mesh {
            indices,
            vertices,
            texture_id: tex,
        }));
    }
}

impl Melt {
    /// The drift (texels at `scl` an m, within the texture's width) and the waves' turns now.
    fn drift(&self, scl: f64) -> f32 {
        ((self.flow * SPEED + 97.0) * scl).rem_euclid(TEX_W as f64) as f32
    }

    /// Fills a card with the glass and the melt, under its words.
    pub fn card(&mut self, p: &Painter, c: &Card) {
        let l = self.look;
        if !l.lit() || c.rect.width() < 8.0 || c.rect.height() < 8.0 {
            return;
        }
        let Some(tex) = textures(c.light) else { return };
        let ppp = p.pixels_per_point();
        let m = m_pts();
        // (on whole pixels, as the card under it)
        let snap = |v: Pos2| pos2((v.x * ppp).round() / ppp, (v.y * ppp).round() / ppp);
        let rect = Rect::from_min_max(snap(c.rect.min), snap(c.rect.max));
        let key = Key {
            kind: c.kind,
            size: [rect.width() / m, rect.height() / m],
            radius: px(c.radius) / m,
            words: c.words / m,
            foot: c.foot / m,
            reach: l.reach,
            light: c.light,
            scale: m * ppp,
        };
        if self.geo.as_ref().is_none_or(|g| g.key != key) {
            self.geo = Some(Geo::new(key));
        }
        let geo = self.geo.as_ref().expect("made above");
        let open = c.kind == Kind::Open;
        let scl = if open { 1.55 } else { 2.3 };
        let drift = self.drift(scl as f64);
        let turn = WAVES.map(|s| {
            if s > 0.0 {
                (self.flow / s * TAU as f64).rem_euclid(TAU as f64) as f32
            } else {
                0.0
            }
        });
        let ride = (self.flow * SPEED * 0.8 / 46.0).rem_euclid(TAU as f64) as f32;
        let (light, dim) = (c.light, if c.calm { 0.80 } else { 1.0 });
        let sway = if c.calm { 0.06 } else { 0.11 };
        let th = 0.62 * (1.0 - l.mid);
        let young = 1.0 - sm(0.0, 0.5, l.reach);
        let full = sm(0.70, 1.0, l.mid);
        // (the open card's dark side at full heat: a faint deep red, so the whole card feels lit)
        let warmth = if open && !light {
            sm(0.60, 0.86, l.hot) * if c.calm { 0.6 } else { 1.0 }
        } else {
            0.0
        };
        let n = geo.face.len();
        let (mut glass, mut cool, mut mid, mut hot, mut edge) = (
            Vec::with_capacity(n),
            Vec::with_capacity(n),
            Vec::with_capacity(n),
            Vec::with_capacity(n),
            Vec::with_capacity(n),
        );
        let mut hots = Vec::with_capacity(n);
        for s in &geo.face {
            let pos = rect.min + s.at * m;
            let [a, b, d, e, f] = s.phase;
            let dx = 3.4 * (a - turn[0]).sin() + 1.2 * (b - turn[1]).sin();
            let dy = 2.2 * (d + turn[2]).sin();
            let swell = 1.0 + sway * (e + turn[3]).sin() + 0.22 * (f - ride).sin();
            let heat = s.heat * swell;
            hots.push(heat);
            let uv = pos2(
                (s.uv.x + dx * scl - drift) / TEX_W,
                ((s.uv.y + dy * scl + MARGIN) / TEX_H).clamp(0.002, 0.998),
            );
            let e1 = heat.clamp(0.0, 1.25);
            let flat = |c: [f32; 4]| Vertex {
                pos,
                uv: WHITE_UV,
                color: colour(c.map(|v| v * s.cover)),
            };
            let rgb = if light {
                let k = 1.0 - 0.03 * s.down;
                [247.0 * k, 232.0 * k, 214.0 * k]
            } else {
                let k = 1.06 - 0.12 * s.down;
                let w = warmth * s.right * (0.55 + 0.45 * s.down);
                [13.0 * k + 24.0 * w, 11.0 * k + 2.0 * w, 14.0 * k]
            };
            glass.push(flat(lay(rgb, l.glass, 1.0)));
            let img = |a: f32| Vertex {
                pos,
                uv,
                color: sheet(a * s.cover, dim),
            };
            cool.push(img(l.cool * sm(0.02 + th * 0.62, 0.50 + th * 0.62, e1)));
            let mut a = if light {
                if l.mid > 0.0 {
                    (0.55 + 0.45 * l.mid) * l.cool * sm(0.14 + th * 0.60, 0.66 + th * 0.45, e1)
                } else {
                    0.0
                }
            } else {
                l.mid * sm(0.0, 1.0, (e1 - 0.16 - 0.29 * s.arrow) / (0.58 - 0.03 * s.arrow))
            };
            if !open {
                // (the young ember has a little orange in it)
                let k = if light { 0.85 } else { 0.55 };
                a = a.max(k * young * l.cool * sm(0.45, 1.05, e1));
            }
            mid.push(img(a));
            hot.push(img(l.hot * sm(0.58, 1.12, e1) * if c.calm { 0.7 } else { 1.0 }));
            // the melt's light in the thick of the edge, then the one studio highlight
            let gate = if open {
                s.gate
            } else {
                1.0 - (1.0 - full) * (1.0 - s.gate)
            };
            let lit = heat.clamp(0.0, 1.2) * gate * l.mid * if c.calm { 0.5 } else { 1.0 };
            let glow = if light {
                [255.0, 120.0, 40.0]
            } else {
                [255.0, 150.0, 70.0]
            };
            let mut x = lay(glow, s.edge[0] * lit * 0.34, 0.35);
            x = over(x, lay([255.0, 190.0, 120.0], s.edge[1] * lit * 0.30, 0.3));
            let (key, k) = if light {
                ([255.0, 255.0, 255.0], 0.8)
            } else {
                ([226.0, 232.0, 240.0], 0.52)
            };
            x = over(x, lay(key, s.edge[2] * l.glass * k, 0.2));
            edge.push(flat(x));
        }
        // the light it throws around the card
        if l.halo > 0.0 {
            let k = l.halo * if light { 0.5 } else { 0.34 } * if c.calm { 0.45 } else { 1.0 };
            let v = geo
                .halo
                .iter()
                .map(|&(at, fall, from)| {
                    let a = k * fall * (hots[from as usize] * 1.15).clamp(0.0, 1.1);
                    Vertex {
                        pos: rect.min + at * m,
                        uv: WHITE_UV,
                        color: colour(if light {
                            lay([255.0, 132.0, 52.0], a * 1.3, 1.0)
                        } else {
                            lay([255.0, 96.0, 22.0], a, 0.5)
                        }),
                    }
                })
                .collect();
            add(p, TextureId::default(), v, &geo.halo_tris);
        }
        add(p, TextureId::default(), glass, &geo.tris);
        add(p, tex[0], cool, &geo.tris);
        add(p, tex[1], mid, &geo.tris);
        add(p, tex[2], hot, &geo.tris);
        add(p, TextureId::default(), edge, &geo.tris);
    }

    /// The accuracy ring as a tube with the same melt in it, over `ring_gauge`'s (`band`), with the smoked disc its
    /// number sits on. `base`: the gauge's lit colour.
    pub fn ring(&self, p: &Painter, band: &RingBand, base: Color32, light: bool, calm: bool) {
        let l = self.look;
        if !l.lit() {
            return;
        }
        let Some(tex) = textures(light) else { return };
        let m = m_pts();
        let half_px = 0.5 / p.pixels_per_point();
        let hw = (band.r_out - band.r_in) / 2.0;
        let rm = (band.r_out + band.r_in) / 2.0;
        let white = TextureId::default();
        let c3 = |c: Color32| [c.r() as f32, c.g() as f32, c.b() as f32];
        // the disc
        let disc = if light {
            lay([250.0, 238.0, 224.0], 0.80 * l.glass, 1.0)
        } else {
            lay([12.0, 9.0, 11.0], 0.90 * l.glass, 1.0)
        };
        let segs = 48u32;
        let mut v = vec![Vertex {
            pos: band.center,
            uv: WHITE_UV,
            color: colour(disc),
        }];
        let mut tris = Vec::new();
        for i in 0..segs {
            let (s, c) = (TAU * i as f32 / segs as f32).sin_cos();
            for (r, a) in [(band.r_in - 8.0 * m, disc), (band.r_in - 1.0 * m, [0.0; 4])] {
                v.push(Vertex {
                    pos: band.center + vec2(s, c) * r.max(0.0),
                    uv: WHITE_UV,
                    color: colour(a),
                });
            }
            let (a, b) = (1 + 2 * i, 1 + 2 * ((i + 1) % segs));
            tris.extend([0, a, b, a, b, a + 1, b, b + 1, a + 1]);
        }
        add(p, white, v, &tris);
        // the track, all the way round
        let track = if light {
            [226.0, 204.0, 182.0]
        } else {
            [34.0, 26.0, 26.0]
        };
        let track = lay(track, l.glass * 0.94, 1.0);
        let o = half_px / hw;
        let edge = [-1.0 - o, -1.0 + o, 1.0 - o, 1.0 + o];
        let whole = Tube::new(band.center, rm, hw, TAU, &edge, false);
        let fade = |s: f32| ((1.0 + o - s.abs()) / (2.0 * o)).clamp(0.0, 1.0);
        whole.paint(p, white, |q| (WHITE_UV, colour(track.map(|v| v * fade(q.v)))));
        let span = band.frac.clamp(0.0, 1.0) * TAU;
        if span * rm < 0.5 {
            return;
        }
        let caps = band.frac < 0.999;
        // 0 where the arc starts, 1 at its leading end
        let w = |q: &Spot| (q.along / (span * rm)).clamp(0.0, 1.0);
        let calm_k = if calm { 0.45 } else { 1.0 };
        // its light on the glass
        if l.halo > 0.0 {
            let far = |d: f32| 1.0 + d * m / hw;
            let rows: Vec<f32> = [-18.0, -10.0, -5.0, -2.0, 0.0f32]
                .iter()
                .map(|&d| -far(-d))
                .chain([0.0])
                .chain([0.0, 2.0, 5.0, 10.0, 18.0].map(far))
                .collect();
            let glow = Tube::new(band.center, rm, hw, span, &rows, caps);
            glow.paint(p, white, |q| {
                let d = ((q.v.abs() - 1.0) * hw / m).max(0.0);
                let a = ((-d / 6.0).exp() - 0.05).max(0.0)
                    * (0.05 + 0.95 * w(q).powf(1.5))
                    * 0.34
                    * l.halo
                    * calm_k;
                (WHITE_UV, colour(lay([255.0, 104.0, 30.0], a, 0.3)))
            });
        }
        let rows = [
            -1.0 - o,
            -1.0 + o,
            -0.80,
            -0.60,
            -0.42,
            -0.24,
            0.0,
            0.24,
            0.42,
            0.60,
            0.80,
            1.0 - o,
            1.0 + o,
        ];
        let tube = Tube::new(band.center, rm, hw, span, &rows, caps);
        let gold = lay(c3(base), l.glass, 1.0);
        tube.paint(p, white, |q| (WHITE_UV, colour(gold.map(|v| v * fade(q.v)))));
        let drift = self.drift(1.55);
        let t = (self.flow / 7.0 * TAU as f64).rem_euclid(TAU as f64) as f32;
        let hw_m = hw / m;
        let uv = |q: &Spot| {
            let u = q.along / m;
            pos2(
                (u * 1.55 - drift + 330.0) / TEX_W,
                (VEIN + q.v * hw_m * 2.3 + 4.0 * (u / 37.0 - t).sin() + MARGIN) / TEX_H,
            )
        };
        let melt = l.ring * 0.92;
        let white_hot =
            |q: &Spot| ((0.25 + 0.75 * w(q)) * l.hot * 1.25).clamp(0.0, 1.0) * if calm { 0.8 } else { 1.0 };
        tube.paint(p, tex[1], |q| (uv(q), sheet(melt * fade(q.v), 1.0)));
        tube.paint(p, tex[2], |q| {
            (uv(q), sheet(melt * white_hot(q) * fade(q.v), 1.0))
        });
        // what shapes it: a little more light, the walls, the yellow-white core at full heat, the studio's streak
        let wall = if light {
            ([196.0, 74.0, 14.0], 0.08 + 0.34 * l.glass)
        } else {
            ([150.0, 40.0, 8.0], 0.08 + 0.58 * l.glass)
        };
        let core = if light { 0.4 } else { 0.62 } * sm(0.5, 0.86, l.hot) * if calm { 0.75 } else { 1.0 };
        tube.paint(p, white, |q| {
            let h = white_hot(q);
            let v = q.v.abs().min(1.0);
            let mut x = [
                (60.0 + (24.0 - 60.0) * h) * melt,
                (22.0 + (8.0 - 22.0) * h) * melt,
                (4.0 + (2.0 - 4.0) * h) * melt,
                0.0,
            ];
            x = over(x, lay(wall.0, wall.1 * l.glass * v.powf(2.6), 1.0));
            let ends = 0.25 + 0.75 * (PI * w(q).powf(0.8)).sin();
            x = over(x, lay([255.0, 236.0, 176.0], core * ends * bell(v / 0.42), 1.0));
            // (towards the light above: the outer wall of the top half, the inner of the bottom)
            let up = q.v * q.up;
            x = over(
                x,
                lay(
                    [255.0, 238.0, 205.0],
                    l.glass * 0.26 * bell((up - 0.42) / 0.16),
                    0.2,
                ),
            );
            (WHITE_UV, colour(x.map(|c| c * fade(q.v))))
        });
    }
}

// -- the ring's tube -------------------------------------------------------------------------------------------------

/// A point of the tube: how far along it (points; past its ends in the caps), across it (-1 the inner wall, 1 the
/// outer), and how much its outside faces up.
struct Spot {
    pos: Pos2,
    along: f32,
    v: f32,
    up: f32,
}

/// An arc from 12 o'clock with round ends, as rows across it.
struct Tube {
    spots: Vec<Spot>,
    tris: Vec<u32>,
}

impl Tube {
    fn new(c: Pos2, rm: f32, hw: f32, span: f32, rows: &[f32], caps: bool) -> Tube {
        let mut spots = Vec::new();
        let mut tris = Vec::new();
        let n = rows.len() as u32;
        let segs = ((span / TAU * 90.0).ceil() as u32).max(2);
        let place = |a: f32, r: f32| {
            let (s, co) = a.sin_cos();
            (c + vec2(s, -co) * r, co)
        };
        for i in 0..=segs {
            let a = span * i as f32 / segs as f32;
            for &v in rows {
                let (pos, up) = place(a, rm + v * hw);
                spots.push(Spot {
                    pos,
                    along: a * rm,
                    v,
                    up,
                });
            }
        }
        for i in 0..segs {
            for j in 0..n - 1 {
                let a = i * n + j;
                tris.extend([a, a + n, a + 1, a + n, a + n + 1, a + 1]);
            }
        }
        if caps {
            let out: Vec<f32> = rows.iter().copied().filter(|v| *v >= 0.0).collect();
            let k = out.len() as u32;
            for (a, dir) in [(0.0, -1.0), (span, 1.0f32)] {
                let base = spots.len() as u32;
                let (mid, up) = place(a, rm);
                let (s, co) = a.sin_cos();
                let (radial, ahead) = (vec2(s, -co), vec2(co, s) * dir);
                let turns = 10u32;
                for i in 0..=turns {
                    let (sn, cs) = (PI * i as f32 / turns as f32).sin_cos();
                    for &r in &out {
                        let flat = r * cs;
                        spots.push(Spot {
                            pos: mid + (radial * flat + ahead * (r * sn)) * hw,
                            along: a * rm + dir * r * sn * hw,
                            // (its shading goes round the end; its side keeps the sign)
                            v: if cs < 0.0 { -r } else { r },
                            up: up * cs.abs(),
                        });
                    }
                }
                for i in 0..turns {
                    for j in 0..k - 1 {
                        let a = base + i * k + j;
                        tris.extend([a, a + k, a + 1, a + k, a + k + 1, a + 1]);
                    }
                }
            }
        }
        Tube { spots, tris }
    }

    fn paint(&self, p: &Painter, tex: TextureId, f: impl Fn(&Spot) -> (Pos2, Color32)) {
        let v = self
            .spots
            .iter()
            .map(|s| {
                let (uv, color) = f(s);
                Vertex {
                    pos: s.pos,
                    uv,
                    color,
                }
            })
            .collect();
        add(p, tex, v, &self.tris);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(l: Look) -> [f32; 7] {
        [l.reach, l.glass, l.cool, l.mid, l.hot, l.halo, l.ring]
    }

    #[test]
    fn a_longer_streak_is_never_cooler_and_200_is_full_heat() {
        assert_eq!(look(0), Look::default());
        let mut last = Look::default();
        for n in 0..=FULL {
            let l = look(n);
            assert!(all(l).iter().zip(all(last)).all(|(a, b)| *a >= b - 1e-6), "{n}");
            last = l;
        }
        assert_eq!(look(FULL), look(5_000));
        assert!((look(12).glass - 1.0).abs() < 1e-4 && look(12).hot == 0.0);
    }

    #[test]
    fn it_climbs_smoothly_and_cools_in_its_time() {
        let mut m = Melt::default();
        let mut t = 0.0;
        m.update(t, 0, 1.0);
        assert!(!m.moving(true));
        for _ in 0..600 {
            t += 1.0 / 60.0;
            let was = m.look();
            m.update(t, 200, 1.0);
            assert!(m.look().far(was) < 0.05, "no jump");
        }
        assert_eq!(m.look(), look(200));
        // (paused: the glass stands still and asks for no frames)
        assert!(m.moving(true) && !m.moving(false));
        let t0 = t + 0.01;
        m.update(t0, 0, 1.0);
        assert!(m.look().far(look(200)) < 0.01, "it doesn't pop");
        let at = |m: &mut Melt, s: f64| m.update(t0 + s, 1, 1.0);
        for k in 1..18 {
            at(&mut m, k as f64 / 60.0);
        }
        let l = at(&mut m, 0.30);
        assert!(
            l.hot == 0.0 && l.mid > 0.1 && l.glass > 0.99,
            "white heat first: {l:?}"
        );
        for k in 19..=42 {
            at(&mut m, k as f64 / 60.0);
        }
        let l = at(&mut m, COOL_S + 0.02);
        assert!(l.mid < 0.01 && l.hot == 0.0 && l.glass < 0.15, "{l:?}");
    }

    #[test]
    fn not_drawn_for_a_while_it_comes_back_as_it_is_now() {
        let mut m = Melt::default();
        m.update(0.0, 200, 1.0);
        m.update(30.0, 200, 1.0);
        assert_eq!(m.look(), look(200));
        m.update(90.0, 0, 1.0);
        assert!(!m.look().lit() && !m.moving(true));
    }

    fn key(kind: Kind, w: f32, h: f32, reach: f32, light: bool, scale: f32) -> Key {
        Key {
            kind,
            size: [w, h],
            radius: 22.8,
            words: if kind == Kind::Open { 150.0 } else { w * 0.45 },
            foot: 159.0f32.min(h * 0.8),
            reach,
            light,
            scale,
        }
    }

    #[test]
    fn the_mesh_keeps_to_the_card_and_the_texture_at_every_size() {
        for (kind, w, h) in [
            (Kind::Fold, 456.0, 43.0),
            (Kind::Fold, 240.0, 43.0),
            (Kind::Fold, 900.0, 44.5),
            (Kind::Dock, 276.0, 43.0),
            (Kind::Open, 456.0, 214.0),
            (Kind::Open, 330.0, 240.0),
            (Kind::Open, 700.0, 214.0),
        ] {
            for reach in [0.0, 0.5, 1.0] {
                for (light, scale) in [(false, 0.5), (true, 1.0), (false, 2.7)] {
                    let g = Geo::new(key(kind, w, h, reach, light, scale));
                    let o = 0.5 / scale + 1e-2;
                    assert!(g.face.len() < 4_000, "{kind:?} {}", g.face.len());
                    for s in &g.face {
                        assert!(s.at.x >= -o && s.at.x <= w + o && s.at.y >= -o && s.at.y <= h + o);
                        assert!(s.heat.is_finite() && (0.0..=1.6).contains(&s.heat), "{}", s.heat);
                        // (4 m of sway to spare: past the picture it would show the wrap's seam)
                        let v = s.uv.y + MARGIN;
                        assert!(v > 6.0 && v < TEX_H - 6.0, "{kind:?} {w}x{h} {reach}: {v}");
                    }
                    let n = g.face.len() as u32;
                    assert!(g.tris.iter().all(|&i| i < n) && g.tris.len().is_multiple_of(3));
                    assert!(g.halo.iter().all(|h| h.2 < n));
                }
            }
        }
    }

    #[test]
    fn the_words_stay_off_the_fire() {
        // at full heat what's behind a folded card's words is well under the heat right of them
        for kind in [Kind::Fold, Kind::Dock] {
            let words = heat(kind, false, 1.0, 100.0, 21.0);
            let right = heat(
                kind,
                false,
                1.0,
                if kind == Kind::Dock { 212.0 } else { 330.0 },
                21.0,
            );
            assert!(words < 0.25 && right > 0.7, "{kind:?} {words} {right}");
        }
        // the open card's numbers
        assert!(heat(Kind::Open, false, 1.0, 260.0, 70.0) < 0.1);
    }

    #[test]
    fn every_picture_opens_at_its_size() {
        for light in [false, true] {
            let ims = decode((light, 1));
            assert_eq!(ims.len(), 3);
            assert!(ims.iter().all(|i| i.size == [TEX_W as usize, TEX_H as usize]));
        }
        assert_eq!(decode((false, 4))[0].size, [256, 147]);
    }
}
