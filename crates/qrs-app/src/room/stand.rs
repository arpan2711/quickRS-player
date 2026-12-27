//! A rig standing on the wall's floor (P63.3): how big each piece is and where it goes, its name on at most two lines,
//! and the room's light on it. The drawings themselves are `pedalfaces`', untouched: they are drawn as anywhere else,
//! then shaded here by the lamps (`light::Lamps::gear`), given a soft shadow on the wall, a tight one at the foot and a
//! short reflection. Apart from `backdrop` because the stage, the small chain, the open piece and the gear cards all
//! stand things the same way.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, Context, Mesh, Painter, Pos2, Rect, Shadow, Shape, TextureId, pos2, vec2,
};
use qrs_audio::board::{Block, Board, Face, Kind as Gear};
use qrs_ui::text;

use super::backdrop::{Kind, Place};
use super::light::Lamps;
use super::line::{self, Foot, Run, Signal};
use super::look::{self, Type};
use super::parts;
use crate::pedalfaces::{self, Detail, Hot};

/// How tall a piece stands (the look's pixels, before the rig's one scale): real gear's sizes, drawn closer together.
fn tall(b: &Block, aspect: f32) -> f32 {
    let d = b.def();
    match (d.kind, d.id) {
        (Gear::Amp, _) if d.file => 84.0,
        (Gear::Amp, _) if aspect > 2.1 => 125.0,
        (Gear::Amp, _) => 165.0,
        (Gear::Cab, "cab_1x12") => 250.0,
        (Gear::Cab, "cab_4x12" | "cab_8x10") => 330.0,
        (Gear::Cab, _) => 300.0,
        (_, "wah") => 104.0,
        _ if small(b) => 122.0,
        // (a wide unit: the spring's box, a rack's plate)
        _ => (230.0 / aspect).clamp(60.0, 122.0),
    }
}

/// What a piece is, in one word under its name.
pub fn word(b: &Block) -> &'static str {
    let d = b.def();
    match d.kind {
        _ if d.file => "CAPTURE",
        Gear::Amp => "AMP",
        Gear::Cab => "CAB",
        _ if small(b) => "PEDAL",
        _ => "EFFECT",
    }
}

/// A stompbox, or a graphic equaliser as small: not a rack unit, a spring's box or a tape echo.
fn small(b: &Block) -> bool {
    b.def().face != Face::Rack && aspect(b) < 2.0
}

fn aspect(b: &Block) -> f32 {
    let s = pedalfaces::board_size(b);
    s.x / s.y.max(1.0)
}

/// A name on one line if it fits in `max_w`, else on two broken where they're most even. One word too long for the
/// room it has, or a capture's long name, is cut (its whole name is then its tip's).
fn lines_of(ctx: &Context, name: &str, st: text::Style, max_w: f32) -> Vec<String> {
    if text::width(ctx, name, st) <= max_w {
        return vec![name.to_string()];
    }
    match halves(ctx, name, st) {
        Some((a, b, w)) => {
            if w <= max_w {
                vec![a, b]
            } else {
                [a, b]
                    .iter()
                    .map(|s| text::fit_tipped(ctx, s, st, max_w))
                    .collect()
            }
        }
        None => vec![text::fit_tipped(ctx, name, st, max_w)],
    }
}

/// A name broken at its evenest space, and the wider half's width.
fn halves(ctx: &Context, name: &str, st: text::Style) -> Option<(String, String, f32)> {
    name.match_indices(' ')
        .map(|(i, _)| {
            let (a, b) = (name[..i].trim(), name[i + 1..].trim());
            let w = text::width(ctx, a, st).max(text::width(ctx, b, st));
            (a.to_string(), b.to_string(), w)
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
}

/// One piece where it stands.
#[derive(Clone, Debug)]
pub struct Stood {
    /// Its place in the board.
    pub i: usize,
    pub uid: u32,
    pub r: Rect,
    /// Its name's lines, and their box.
    pub name: Vec<String>,
    pub name_r: Rect,
    pub on: bool,
    /// The sound reaches it (not a cab behind a capture that has one in it).
    pub used: bool,
    /// "not used" goes after the name, not under it.
    beside: bool,
}

const UNUSED: &str = " \u{b7} not used";

impl Stood {
    pub fn live(&self) -> bool {
        self.on && self.used
    }

    /// The box round piece and name: what's under the pointer, and the frame round the one that's chosen.
    pub fn hit(&self) -> Rect {
        self.r.union(self.name_r).expand(look::px(6.0))
    }
}

/// A rig laid out in a rect.
#[derive(Clone, Debug)]
pub struct Row {
    pub place: Place,
    pub pieces: Vec<Stood>,
    /// The middles of the gaps, on the line: where a piece can go in (one more than there are pieces).
    pub gaps: Vec<Pos2>,
    /// GUITAR's and OUT's sockets (none in the small chain).
    pub jacks: Option<(Pos2, Pos2)>,
    pub run: Run,
    narrow: bool,
}

impl Row {
    /// `name`: what a piece is called; `used`: whether the sound reaches it.
    pub fn new(
        ctx: &Context,
        board: &Board,
        rect: Rect,
        kind: Kind,
        narrow: bool,
        name: &dyn Fn(&Block) -> String,
        used: &dyn Fn(usize) -> bool,
    ) -> Row {
        let i = usize::from(!narrow);
        let stage = kind == Kind::Stage;
        let st = if stage { Type::Key } else { Type::Small }.style(look::TEXT);
        let n = board.blocks.len();
        let of = look::of_points;
        let names: Vec<String> = board.blocks.iter().map(name).collect();
        let sizes: Vec<(f32, f32)> = board
            .blocks
            .iter()
            .map(|b| {
                let a = aspect(b);
                let h = tall(b, a);
                (h * a, h)
            })
            .collect();
        // the least width a name needs, on two lines (a capture's can be any length: it's cut at some point)
        let whole: Vec<f32> = names.iter().map(|s| of(text::width(ctx, s, st))).collect();
        let least: Vec<f32> = names
            .iter()
            .zip(&whole)
            .map(|(s, w)| {
                let w = halves(ctx, s, st).map_or(*w, |h| of(h.2));
                w.min(if stage { 150.0 } else { 120.0 })
            })
            .collect();
        let w = of(rect.width());
        let side = if stage { look::SIDE[i] } else { 24.0 };
        let (gap_min, gap_max) = look::PIECE_GAP[i];
        let room = w - 2.0 * side;
        let tallest = sizes.iter().map(|s| s.1).fold(1.0, f32::max);
        const APART: f32 = 9.0; // (two names beside each other)
        // each piece's middle from the first's, at a scale and a gap: neither the pieces nor their names touch
        let middles = |k: f32, gap: f32| -> Vec<f32> {
            let mut x = 0.0;
            (0..n)
                .map(|j| {
                    if j > 0 {
                        let pieces = 0.5 * k * (sizes[j - 1].0 + sizes[j].0) + gap;
                        x += pieces.max(0.5 * (least[j - 1] + least[j]) + APART);
                    }
                    x
                })
                .collect()
        };
        let half = |k: f32, j: usize| (0.5 * k * sizes[j].0).max(0.5 * least[j]);
        // the whole row's width, with a gap at each end
        let span = |k: f32, gap: f32| -> f32 {
            match middles(k, gap).last() {
                Some(m) => m + half(k, 0) + half(k, n - 1) + 2.0 * gap,
                None => 0.0,
            }
        };
        // the most of something that still fits
        let most = |lo: f32, hi: f32, fits: &dyn Fn(f32) -> bool| -> f32 {
            if fits(hi) {
                return hi;
            }
            let (mut lo, mut hi) = (lo, hi);
            for _ in 0..20 {
                let mid = 0.5 * (lo + hi);
                if fits(mid) { lo = mid } else { hi = mid }
            }
            lo
        };
        // whether any name needs its second line depends on the gaps, and the floor on that
        let mut wrapped = false;
        let mut out = None;
        for _ in 0..2 {
            let mut place = Place::new(rect, kind, narrow, wrapped);
            let high = of(place.base - place.top);
            let k = most(0.05, (high / tallest).min((1.14 * w / 1248.0).max(0.6)), &|k| {
                span(k, gap_min) <= room
            });
            let over = high - tallest * k - 0.30 * high;
            if n > 0 && over > 0.0 {
                place = place.raised(look::px((0.16 * over).min(40.0)));
            }
            let gap = most(0.0, gap_max, &|g| span(k, g) <= room);
            let mids = middles(k, gap);
            let left = mids
                .last()
                .map_or(0.0, |m| 0.5 * (w - m) + 0.5 * (half(k, 0) - half(k, n - 1)));
            // a name goes on one line where its neighbours leave it the room
            let mut wide = least.clone();
            let mut free = |j: usize, want: f32| {
                let near = |o: usize| 0.5 * (want + wide[o]) + APART <= (mids[j] - mids[o]).abs();
                let edge = (left + mids[j]).min(w - left - mids[j]) - if stage { 0.7 * side } else { 4.0 };
                let ok = (j == 0 || near(j - 1)) && (j + 1 >= n || near(j + 1)) && 0.5 * want <= edge;
                if ok {
                    wide[j] = want;
                }
                ok
            };
            let mut pieces = Vec::with_capacity(n);
            let mut two = false;
            let note = of(text::width(ctx, UNUSED, Type::Small.style(look::CAPTION_FLOOR)));
            for (j, b) in board.blocks.iter().enumerate() {
                let mid = rect.min.x + look_px(left + mids[j]);
                let size = vec2(look_px(sizes[j].0 * k), look_px(sizes[j].1 * k));
                let r = Rect::from_min_size(pos2(mid - 0.5 * size.x, place.base - size.y), size);
                let used = used(j);
                let one = free(j, whole[j]);
                let beside = !used && one && free(j, whole[j] + note);
                let lines = if one {
                    vec![names[j].clone()]
                } else {
                    lines_of(ctx, &names[j], st, look_px(least[j]) + 0.5)
                };
                let step = name_step();
                let top = place.base + look::px(if stage { [18.0, 23.0][i] } else { [13.0, 16.0][i] });
                let mut wide = lines.iter().map(|s| text::width(ctx, s, st)).fold(0.0, f32::max);
                if beside {
                    wide += look_px(note);
                }
                let more = usize::from(stage) + usize::from(!used && !beside);
                two |= lines.len() + more > 1 + usize::from(stage);
                let name_r = Rect::from_min_size(
                    pos2(mid - 0.5 * wide, top),
                    vec2(wide, step * (lines.len() + more) as f32),
                );
                pieces.push(Stood {
                    i: j,
                    uid: b.uid,
                    r,
                    name: lines,
                    name_r,
                    on: b.on,
                    used,
                    beside,
                });
            }
            let again = two && !wrapped;
            out = Some((place, pieces));
            if !again {
                break;
            }
            wrapped = true;
        }
        let (place, pieces) = out.unwrap_or_else(|| (Place::new(rect, kind, narrow, false), Vec::new()));
        let jack = if stage {
            look::px([32.0, 38.0][i])
        } else {
            look::px(12.0)
        };
        let (g, o) = (
            pos2(rect.min.x + jack, place.line),
            pos2(rect.max.x - jack, place.line),
        );
        let edge = if stage { look::px(13.0) } else { 0.0 };
        let mut ends = vec![g.x + edge];
        for s in &pieces {
            ends.extend([s.r.min.x, s.r.max.x]);
        }
        ends.push(o.x - edge);
        // (the first and last are by the piece, not half way to a far socket)
        let near = look::px(gap_max * 0.5);
        let last = pieces.len();
        let gaps = ends
            .chunks(2)
            .enumerate()
            .map(|(j, e)| {
                let mut x = 0.5 * (e[0] + e[1]);
                if last > 0 && j == 0 {
                    x = x.max(e[1] - near);
                }
                if last > 0 && j == last {
                    x = x.min(e[0] + near);
                }
                pos2(x, place.line)
            })
            .collect();
        Row {
            run: Run {
                x0: g.x,
                x1: o.x,
                y: place.line,
                drop: look::px(if stage { 11.0 } else { 9.0 }),
                clear: look::px(if stage { 14.0 } else { 10.0 }),
                tall: look::px(if stage {
                    look::LINE_TALL
                } else {
                    look::LINE_TALL_CHAIN
                }),
            },
            place,
            pieces,
            gaps,
            jacks: stage.then_some((g, o)),
            narrow,
        }
    }

    /// The pieces on the line, for `Signal::tick` and `line::mesh`.
    pub fn feet(&self) -> Vec<Foot> {
        self.pieces
            .iter()
            .map(|s| Foot {
                uid: s.uid,
                x: (s.r.min.x, s.r.max.x),
                on: s.live(),
            })
            .collect()
    }

    /// The pieces, the line, the sockets and the names, on a wall already drawn (`backdrop::draw`). The + rings are the
    /// page's (`gaps`, `parts::plus`): they answer the pointer.
    pub fn draw(&self, p: &Painter, board: &Board, l: &Lamps, s: &Signal) {
        for x in &self.pieces {
            shadow(p, &self.place, x.r, l);
        }
        let wide = (self.run.x1 - self.run.x0).max(1.0);
        for x in &self.pieces {
            let Some(b) = board.blocks.get(x.i) else {
                continue;
            };
            let dim = if x.live() { 1.0 } else { look::OFF_LIGHT };
            piece(p, x.r, b, l, dim, Detail::Board, Hot::default());
            let u = |v: f32| (v - self.run.x0) / wide;
            let a = s.at_foot(x.uid, (u(x.r.min.x), u(x.r.max.x)));
            if a > 0.005 {
                foot_light(p, x.r, self.place.base, a);
            }
        }
        p.add(Shape::mesh(line::mesh(
            &self.run,
            s,
            &self.feet(),
            1.0 / p.pixels_per_point(),
        )));
        let stage = self.place.kind == Kind::Stage;
        if let Some((g, o)) = self.jacks {
            let d = look::px(if self.narrow {
                look::JACK_NARROW
            } else {
                look::JACK
            });
            for (at, w) in [(g, "GUITAR"), (o, "OUT")] {
                parts::jack(p, at, d);
                let y = self.place.base + look::px(if self.narrow { 20.0 } else { 26.0 });
                text::draw(
                    p,
                    w,
                    pos2(at.x, y),
                    Align2::CENTER_TOP,
                    Type::Caps.style(look::CAPTION_FLOOR),
                    None,
                );
            }
        }
        let st = if stage { Type::Key } else { Type::Small };
        for x in &self.pieces {
            let mut y = x.name_r.min.y;
            let step = name_step();
            let mid = x.r.center().x;
            let name = st.style(if x.live() { look::TEXT } else { look::TEXT_2 });
            let quiet = Type::Small.style(look::CAPTION_FLOOR);
            for s in &x.name {
                let runs = [(s.as_str(), name), (UNUSED, quiet)];
                text::draw_runs(
                    p,
                    &runs[..1 + usize::from(x.beside)],
                    pos2(mid, y),
                    Align2::CENTER_TOP,
                );
                y += step;
            }
            if !x.used && !x.beside {
                text::draw(p, "not used", pos2(mid, y), Align2::CENTER_TOP, quiet, None);
                y += step;
            }
            if stage && let Some(b) = board.blocks.get(x.i) {
                let caps = Type::Caps.style(look::CAPTION_FLOOR);
                let at = pos2(mid, y + look::px(2.0));
                text::draw(
                    p,
                    // (the one word that matters: both ran into the next piece's)
                    if x.on { word(b) } else { "OFF" },
                    at,
                    Align2::CENTER_TOP,
                    caps,
                    None,
                );
            }
        }
    }
}

/// From one line under a piece to the next (it grows with the text size asked for).
fn name_step() -> f32 {
    look::px(look::NAME_LINE * look::text_room().max(1.0))
}

/// `n` of the look's pixels in points, not rounded: gear is placed to the pixel by its own drawing.
fn look_px(n: f32) -> f32 {
    let one = look::px(100.0) / 100.0;
    n * one
}

/// The signal's light on the floor at a piece's feet, `a` strong: soft at its ends and gone before the names.
fn foot_light(p: &Painter, r: Rect, base: f32, a: f32) {
    let mut m = Mesh::default();
    let rows = [(-1.5, 0.0), (0.5, 1.0), (4.0, 0.55), (9.0, 0.18), (17.0, 0.0)];
    let w = r.width();
    let cols = [
        (0.0, 0.0),
        (0.08, 0.6),
        (0.2, 1.0),
        (0.8, 1.0),
        (0.92, 0.6),
        (1.0, 0.0),
    ];
    for (i, (dy, v)) in rows.iter().enumerate() {
        for (j, (u, h)) in cols.iter().enumerate() {
            let c = look::SIGNAL.gamma_multiply((a * v * h).clamp(0.0, 1.0));
            let at = pos2(r.min.x + u * w, base + look::px(1.0) * dy);
            m.colored_vertex(at, Color32::from_rgba_premultiplied(c.r(), c.g(), c.b(), 0));
            if i > 0 && j > 0 {
                let k = (i * cols.len() + j) as u32;
                let up = k - cols.len() as u32;
                m.add_triangle(up - 1, up, k);
                m.add_triangle(up - 1, k, k - 1);
            }
        }
    }
    p.add(Shape::mesh(m));
}

/// The shade a piece in `r` throws on the wall behind it and on the floor under it. Before the pieces are drawn: none
/// falls on its neighbour.
pub fn shadow(p: &Painter, at: &Place, r: Rect, l: &Lamps) {
    let wall = p.with_clip_rect(
        p.clip_rect()
            .intersect(Rect::from_min_max(at.rect.min, pos2(at.rect.max.x, at.foot))),
    );
    let px = |n: f32| look::px(n).round().clamp(1.0, 120.0);
    // (from above: down the wall; when the light is at the foot there's less of it)
    let a = 0.30 + 0.30 * l.cove.min(1.0);
    let sh = Shadow {
        offset: [0, px(10.0) as i8],
        blur: px(34.0) as u8,
        spread: 0,
        color: Color32::from_black_alpha((a * 255.0) as u8),
    };
    wall.add(sh.as_shape(r, look::px(6.0)));
    for (inset, under, blur, a) in [(0.0, 7.0, 16.0, 0.60), (3.0, 2.5, 5.0, 0.85)] {
        let b = Rect::from_min_max(
            pos2(r.min.x + look::px(inset), r.max.y - look::px(5.0)),
            pos2(r.max.x - look::px(inset), r.max.y + look::px(under) * 0.5),
        );
        let sh = Shadow {
            offset: [0, 0],
            blur: px(blur) as u8,
            spread: 0,
            color: Color32::from_black_alpha((a * 255.0) as u8),
        };
        p.add(sh.as_shape(b, look::px(2.0)));
    }
}

fn times(c: Color32, k: [f32; 3]) -> Color32 {
    let m = |v: u8, k: f32| (v as f32 * k + 0.5) as u8;
    Color32::from_rgba_premultiplied(m(c.r(), k[0]), m(c.g(), k[1]), m(c.b(), k[2]), c.a())
}

/// Shade what was drawn by the light at its height.
fn shade(s: &mut Shape, at: &impl Fn(f32) -> [f32; 3]) {
    match s {
        Shape::Vec(v) => v.iter_mut().for_each(|s| shade(s, at)),
        Shape::Mesh(m) => {
            for v in &mut Arc::make_mut(m).vertices {
                v.color = times(v.color, at(v.pos.y));
            }
        }
        // (a picture: its corners, each in its own light)
        Shape::Rect(r) if r.brush.is_some() && r.angle == 0.0 => {
            let Some(b) = r.brush.clone() else { return };
            let mut m = Mesh::with_texture(b.fill_texture_id);
            m.add_rect_with_uv(r.rect, b.uv, r.fill);
            for v in &mut m.vertices {
                v.color = times(v.color, at(v.pos.y));
            }
            *s = Shape::mesh(m);
        }
        // (one colour: over the text's own, not a copy of its letters)
        Shape::Text(t) if t.galley.job.sections.len() == 1 => {
            let own = t.galley.job.sections[0].format.color;
            let own = if own == Color32::PLACEHOLDER {
                t.fallback_color
            } else {
                own
            };
            let c = t.override_text_color.unwrap_or(own);
            let k = at(t.pos.y + 0.5 * t.galley.size().y);
            t.override_text_color = Some(times(c, k));
        }
        Shape::Noop | Shape::Callback(_) => {}
        _ => {
            let r = s.visual_bounding_rect();
            if r.is_finite() && r.is_positive() {
                let k = at(r.center().y);
                egui::epaint::shape_transform::adjust_colors(s, move |c| {
                    if *c != Color32::PLACEHOLDER {
                        *c = times(*c, k);
                    }
                });
            }
        }
    }
}

/// The piece's own picture among what was drawn: the largest inside `r`.
fn body(s: &Shape, r: Rect, best: &mut Option<(f32, TextureId, Rect, Rect)>) {
    let (id, rect, uv) = match s {
        Shape::Vec(v) => return v.iter().for_each(|s| body(s, r, best)),
        Shape::Rect(q) => match &q.brush {
            Some(b) => (b.fill_texture_id, q.rect, b.uv),
            None => return,
        },
        Shape::Mesh(m) if m.vertices.len() == 4 && m.texture_id != TextureId::default() => {
            let (a, b) = (m.vertices[0], m.vertices[3]);
            (
                m.texture_id,
                Rect::from_two_pos(a.pos, b.pos),
                Rect::from_two_pos(a.uv, b.uv),
            )
        }
        _ => return,
    };
    let a = rect.area();
    let most = best.map_or(0.5 * r.area(), |b| b.0);
    if a >= most && r.expand(2.0).contains_rect(rect) {
        *best = Some((a, id, rect, uv));
    }
}

/// A piece drawn in `r` as `pedalfaces` draws it, in the room's light (`dim` of it: `look::OFF_LIGHT` when it's off),
/// with its reflection in the floor. `hot`: what's under the pointer in an open piece.
pub fn piece(p: &Painter, r: Rect, b: &Block, l: &Lamps, dim: f32, detail: Detail, hot: Hot) {
    let layer = p.layer_id();
    let from = p.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    let lay = pedalfaces::layout(b, r, detail);
    pedalfaces::draw(p, r, b, &lay, detail, hot);
    let [top, foot] = l.gear;
    let h = r.height().max(1.0);
    let at = |y: f32| -> [f32; 3] {
        let k = ((y - r.min.y) / h).clamp(0.0, 1.0);
        std::array::from_fn(|i| (top[i] + (foot[i] - top[i]) * k) * dim)
    };
    let mut found = None;
    p.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for i in from.0..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(i), |s| {
                body(&s.shape, r, &mut found);
                shade(&mut s.shape, &at);
            });
        }
    });
    if let Some((_, id, rect, uv)) = found {
        let deep = look::px(20.0).min(0.5 * rect.height());
        let v = |k: f32| uv.max.y - (uv.max.y - uv.min.y) * k * deep / rect.height();
        let mut m = Mesh::with_texture(id);
        // (fading faster than evenly: three bands)
        for (i, (k, a)) in [(0.0, 0.46), (0.35, 0.20), (1.0, 0.0)].into_iter().enumerate() {
            let c = times(Color32::from_white_alpha((a * 255.0) as u8), at(r.max.y));
            let y = rect.max.y + k * deep;
            for (x, u) in [(rect.min.x, uv.min.x), (rect.max.x, uv.max.x)] {
                m.vertices.push(egui::epaint::Vertex {
                    pos: pos2(x, y),
                    uv: pos2(u, v(k)),
                    color: c,
                });
            }
            if i > 0 {
                let n = i as u32 * 2;
                m.add_triangle(n - 2, n - 1, n);
                m.add_triangle(n - 1, n, n + 1);
            }
        }
        p.add(Shape::mesh(m));
    }
}

/// A piece as a small picture in a list, `r` tall and wide: drawn twice as large and brought down, which keeps its
/// panel and knobs readable where its drawing at this size would drop them.
pub fn thumb(p: &Painter, r: Rect, b: &Block) {
    let layer = p.layer_id();
    let from = p.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    let big = Rect::from_min_size(r.min, r.size() * 2.0);
    let q = p.with_clip_rect(Rect::EVERYTHING);
    pedalfaces::miniature(&q, big, b, 0.0);
    let t = egui::emath::TSTransform::new(r.min.to_vec2() * 0.5, 0.5);
    p.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for i in from.0..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(i), |s| {
                s.shape.transform(t);
                s.clip_rect = p.clip_rect();
            });
        }
    });
}

/// One piece as large as fits in a place (an open piece's view, a gear card): where it stands.
pub fn alone(at: &Place, b: &Block, detail: Detail) -> Rect {
    let s = match detail {
        Detail::Full => pedalfaces::unit_size(b),
        Detail::Board => pedalfaces::board_size(b),
    };
    let (w, h) = (at.rect.width() * 0.88, at.base - at.top);
    // (an open piece grows with the window, to one and a half times its drawn size)
    let k = (w / s.x)
        .min(h / s.y)
        .min(if detail == Detail::Full { 1.5 } else { f32::MAX });
    let s = s * k;
    Rect::from_min_size(pos2(at.rect.center().x - 0.5 * s.x, at.base - s.y), s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_audio::board::{MODELS, presets};
    use qrs_ui::units;

    fn name(b: &Block) -> String {
        b.def().name.to_string()
    }

    fn at(w: f32, h: f32, f: impl Fn(&Context, f32)) {
        let s = (w as f64 / 1400.0).min(h as f64 / 820.0).clamp(0.7, 2.2);
        units::with_scale(s, || {
            let ctx = Context::default();
            text::install(&ctx);
            ctx.set_pixels_per_point(s as f32);
            ctx.run_ui(egui::RawInput::default(), |_| {})
                .textures_delta
                .clear();
            ctx.run_ui(egui::RawInput::default(), |ui| f(ui.ctx(), s as f32))
                .textures_delta
                .clear();
        });
    }

    /// The stages of the page at the sizes the room has to work at.
    const STAGES: [(f32, f32, f32, f32); 4] = [
        (980.0, 574.0, 664.0, 250.0),
        (1366.0, 768.0, 1014.0, 406.0),
        (1600.0, 900.0, 1248.0, 538.0),
        (2560.0, 1440.0, 1996.0, 860.0),
    ];

    fn eight() -> Board {
        let ids = [
            "wah",
            "opto_comp",
            "green",
            "amp_crunch",
            "cab_4x12",
            "chorus",
            "analog_delay",
            "hall",
        ];
        Board::new(ids.iter().map(|i| Block::of(i).unwrap()).collect())
    }

    /// Every rig stands whole in its stage, in order, clear of its neighbours, with its names whole.
    #[test]
    fn every_ready_made_rig_fits_with_its_names_whole() {
        rigs_fit();
    }

    /// The same with larger text (the text size is the whole process's: one process for each).
    #[test]
    fn every_ready_made_rig_fits_with_larger_text() {
        const ONE: &str = "room::stand::tests::rigs_fit_at_this_text_size";
        for pct in [112, 125] {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", ONE, "--test-threads", "1"])
                .env("QRS_ROOM_TEXT_SIZE", pct.to_string())
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && said.contains("1 passed"),
                "{pct}%: {said}"
            );
        }
    }

    #[test]
    #[ignore = "run by every_ready_made_rig_fits_with_larger_text, one process per text size"]
    fn rigs_fit_at_this_text_size() {
        let pct: u32 = std::env::var("QRS_ROOM_TEXT_SIZE").unwrap().parse().unwrap();
        text::set_text_size(pct);
        rigs_fit();
    }

    fn rigs_fit() {
        for (w, h, sw, sh) in STAGES {
            at(w, h, |ctx, s| {
                let mut rigs = presets();
                rigs.push(("Eight", eight()));
                for (n, b) in &rigs {
                    for (kind, size) in [
                        (Kind::Stage, vec2(sw, sh)),
                        (Kind::Chain, vec2(sw, 186.0 * sh / 538.0 + 60.0)),
                    ] {
                        let r = Rect::from_min_size(pos2(300.0, 100.0) / s, size / s);
                        let row = Row::new(ctx, b, r, kind, w < 1150.0, &name, &|_| true);
                        assert_eq!(
                            (row.pieces.len(), row.gaps.len()),
                            (b.blocks.len(), b.blocks.len() + 1)
                        );
                        let what = format!("{n} {kind:?} at {w}");
                        for x in &row.pieces {
                            assert!(
                                r.contains_rect(x.r) && r.contains_rect(x.name_r),
                                "{what}: {x:?} in {r:?}"
                            );
                            assert!(x.r.min.y >= row.place.top - 0.6, "{what}: headroom");
                            assert!(
                                !x.name.iter().any(|l| l.contains('\u{2026}')),
                                "{what}: {:?} is cut",
                                x.name
                            );
                            assert!(x.name.len() <= 2);
                        }
                        for q in row.pieces.windows(2) {
                            assert!(
                                q[1].r.min.x - q[0].r.max.x > look::px(look::RING),
                                "{what}: no room for a +"
                            );
                            assert!(
                                q[1].name_r.min.x > q[0].name_r.max.x + 2.0,
                                "{what}: {:?} {:?}",
                                q[0].name,
                                q[1].name
                            );
                        }
                        for g in &row.gaps {
                            let ring = Rect::from_center_size(*g, vec2(1.0, 1.0) * look::px(look::RING));
                            assert!(
                                r.contains_rect(ring)
                                    && !row.pieces.iter().any(|x| x.r.intersects(ring.shrink(1.0))),
                                "{what}"
                            );
                        }
                    }
                }
            });
        }
    }

    #[test]
    fn a_rig_of_three_stands_large_and_eight_still_do() {
        at(1600.0, 900.0, |ctx, s| {
            let r = Rect::from_min_size(Pos2::ZERO, vec2(1248.0, 538.0) / s);
            let tallest = |b: &Board| {
                let row = Row::new(ctx, b, r, Kind::Stage, false, &name, &|_| true);
                row.pieces.iter().map(|x| x.r.height()).fold(0.0, f32::max) * s
            };
            let crunch = presets().into_iter().find(|p| p.0 == "Crunch").unwrap().1;
            assert!(tallest(&crunch) > 330.0, "{}", tallest(&crunch));
            assert!(tallest(&eight()) > 190.0, "{}", tallest(&eight()));
        });
    }

    #[test]
    fn an_empty_board_and_one_of_every_piece_lay_out() {
        at(980.0, 574.0, |ctx, s| {
            let r = Rect::from_min_size(Pos2::ZERO, vec2(664.0, 250.0) / s);
            let row = Row::new(ctx, &Board::default(), r, Kind::Stage, true, &name, &|_| true);
            assert!(row.pieces.is_empty() && row.gaps.len() == 1);
            for i in 0..MODELS.len() {
                let b = Board::new(vec![Block::new(i)]);
                let row = Row::new(ctx, &b, r, Kind::Stage, true, &name, &|_| false);
                assert!(r.contains_rect(row.pieces[0].r), "{}", MODELS[i].id);
                assert!(!row.feet()[0].on, "not used: the line goes round it");
                let card = Rect::from_min_size(Pos2::ZERO, vec2(180.0, 130.0));
                let at = Place::new(card, Kind::Card, true, false);
                assert!(
                    card.contains_rect(alone(&at, &b.blocks[0], Detail::Board)),
                    "{}",
                    MODELS[i].id
                );
            }
        });
    }

    /// The room's light only shades a drawing: nothing of it goes, and a piece that's off is darker.
    #[test]
    fn the_light_shades_a_drawing_and_leaves_it_whole() {
        at(1600.0, 900.0, |ctx, _| {
            let p = Painter::new(ctx.clone(), egui::LayerId::background(), Rect::EVERYTHING);
            let r = Rect::from_min_size(pos2(50.0, 50.0), vec2(200.0, 60.0));
            let b = Block::of("amp_crunch").unwrap();
            let sum = |dim: f32| {
                let from = ctx.graphics_mut(|g| g.entry(p.layer_id()).next_idx()).0;
                piece(&p, r, &b, &Lamps::still(), dim, Detail::Board, Hot::default());
                ctx.graphics_mut(|g| {
                    let l = g.entry(p.layer_id());
                    let light: u64 = l
                        .all_entries()
                        .skip(from)
                        .filter_map(|s| match &s.shape {
                            Shape::Mesh(m) => {
                                Some(m.vertices.iter().map(|v| v.color.r() as u64).sum::<u64>())
                            }
                            _ => None,
                        })
                        .sum();
                    (l.next_idx().0 - from, light)
                })
            };
            let (on, off) = (sum(1.0), sum(look::OFF_LIGHT));
            assert_eq!(on.0, off.0);
            assert!(on.1 > 0 && off.1 * 2 < on.1, "{on:?} {off:?}");
        });
    }
}
