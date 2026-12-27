//! The size of a face's printed names (P61 R3, D1039): each control's name as large as its room allows, up to a cap
//! height that reads in every window, one size for all the names a face prints alike. A name grows away from its
//! control (its near edge stays where the face was drawn) until it would touch a neighbour, a knob or the edge.

use eframe::egui::{
    Align, Align2, Color32, Context, FontFamily, FontId, Painter, Pos2, Rect, Vec2, pos2, vec2,
};

use super::Lettering;

/// A capital's height in a font size (all the faces' letterings are within a hair of it).
pub(super) const CAP: f32 = 0.7;
/// Where a capital's middle is, from its line's middle (up, in font sizes).
const RISE: f32 = 0.05;
/// The capitals' height names are printed at when there's room, in the window's pixels: 11, in a small window 9 (at
/// 11 px there, neighbours' names ran into one line).
pub(super) fn cap_px(ppp: f32) -> f32 {
    11.0 * ppp.clamp(9.0 / 11.0, 1.0)
}
/// Print decorating a face (a subtitle, a scale's number) with lower capitals than this is left out: it's a smudge.
pub(super) const DECOR_PX: f32 = 6.6;

/// The font size (points) of a face's control names on a face `size` points: `cap_px` capitals, more on a face drawn big
/// (`own`: the size it was designed for, at this scale), never more than a small face carries.
pub(super) fn wanted(size: Vec2, own: f32, ppp: f32) -> f32 {
    let face = (size.x * size.y).max(0.0).sqrt() * 0.06;
    (cap_px(ppp) / ppp).min(face).max(own * CAP) / CAP
}

/// Whether decorating print at `size` points is big enough to read.
pub(super) fn reads(size: f32, ppp: f32) -> bool {
    size * CAP * ppp >= DECOR_PX
}

/// `s` as the lettering prints it.
fn cased(s: &str, style: Lettering) -> String {
    if matches!(style, Lettering::Script | Lettering::Brush) {
        s.to_string()
    } else {
        s.to_uppercase()
    }
}

/// The font of a lettering's names (the amps' print is the app's own letters; so is any other's until it's loaded).
fn family(ctx: &Context, style: Lettering) -> FontFamily {
    super::lettering_family(ctx, style).unwrap_or_else(|| qrs_ui::text::family(800))
}

/// How wide `s` is, in font sizes.
pub(super) fn breadth(ctx: &Context, s: &str, style: Lettering) -> f32 {
    let font = FontId::new(24.0, family(ctx, style));
    let g = ctx.fonts_mut(|f| f.layout_no_wrap(cased(s, style), font, Color32::WHITE));
    g.size().x / 24.0
}

/// Something a name keeps clear of.
#[derive(Clone, Copy, Debug)]
pub(super) enum Block {
    Box(Rect),
    Disc(Pos2, f32),
    /// A lamp: like a disc, and never covered, however close to it the face was drawn.
    Lamp(Pos2, f32),
}

impl Block {
    fn hits(&self, r: Rect, gap: f32) -> bool {
        match *self {
            Block::Box(b) => {
                let i = b.expand(gap).intersect(r);
                i.width() > 0.0 && i.height() > 0.0
            }
            Block::Disc(c, rad) | Block::Lamp(c, rad) => r.distance_to_pos(c) < rad + gap * 0.5,
        }
    }
}

/// Which way a name grows from its fixed edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Grow {
    Up,
    Down,
    Both,
}

/// One printed name.
#[derive(Clone, Debug)]
pub(super) struct Name {
    pub text: String,
    /// Its short form, for a face with no room ("" = none).
    pub short: String,
    /// Its fixed edge (points): the capitals' bottom (`Up`), top (`Down`) or middle.
    pub at: Pos2,
    pub side: Align,
    pub grow: Grow,
    /// The size it was drawn at (points), and the size it'd like.
    pub own: f32,
    pub want: f32,
    pub color: Color32,
    pub style: Lettering,
    /// Names of a group are one size.
    pub group: u32,
}

impl Name {
    /// Its capitals' box at `size`.
    fn rect(&self, w: f32, size: f32) -> Rect {
        let (w, h) = (w * size, CAP * size);
        let x = match self.side {
            Align::Min => self.at.x,
            Align::Center => self.at.x - w * 0.5,
            Align::Max => self.at.x - w,
        };
        let y = match self.grow {
            Grow::Up => self.at.y - h,
            Grow::Down => self.at.y,
            Grow::Both => self.at.y - h * 0.5,
        };
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }
}

/// A name with its size settled, and the box of its capitals.
#[derive(Clone, Debug)]
pub(super) struct Set {
    pub name: Name,
    pub size: f32,
    pub rect: Rect,
}

/// What `work_out` answered for one name: whether in its short form, its size and its box.
type Answer = (bool, f32, Rect);

/// How many answers are kept (a room's faces need a few; a window being resized makes many).
const KEPT: usize = 64;

/// Everything a settling depends on. (A name's colour isn't in it: a pointer over a knob changes that alone.)
fn question(ctx: &Context, names: &[Name], blocks: &[Block], inside: Rect, gap: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let num = |h: &mut std::collections::hash_map::DefaultHasher, v: &[f32]| {
        v.iter().for_each(|x| x.to_bits().hash(h));
    };
    let (a, b) = (inside.min, inside.max);
    num(&mut h, &[ctx.pixels_per_point(), gap, a.x, a.y, b.x, b.y]);
    names.len().hash(&mut h);
    for n in names {
        (&n.text, &n.short, n.side as u8, n.grow as u8, n.group).hash(&mut h);
        // (the family, not the lettering: a face's font can load after its first frame)
        family(ctx, n.style).hash(&mut h);
        num(&mut h, &[n.at.x, n.at.y, n.own, n.want]);
    }
    for b in blocks {
        std::mem::discriminant(b).hash(&mut h);
        match *b {
            Block::Box(r) => num(&mut h, &[r.min.x, r.min.y, r.max.x, r.max.y]),
            Block::Disc(c, r) | Block::Lamp(c, r) => num(&mut h, &[c.x, c.y, r]),
        }
    }
    h.finish()
}

/// The size of every group of `names`: the largest up to what they want at which each clears `blocks`, the edge of
/// `inside` and the other names by `gap`. Worked out once: a face at rest asks the same every frame.
pub(super) fn settle(ctx: &Context, names: Vec<Name>, blocks: &[Block], inside: Rect, gap: f32) -> Vec<Set> {
    type Memo = std::sync::Arc<std::collections::HashMap<u64, Vec<Answer>>>;
    let id = eframe::egui::Id::new("face_names");
    let q = question(ctx, &names, blocks, inside, gap);
    let memo: Memo = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    if let Some(known) = memo.get(&q) {
        return names
            .into_iter()
            .zip(known)
            .map(|(mut name, &(short, size, rect))| {
                if short {
                    name.text = name.short.clone();
                }
                Set { name, size, rect }
            })
            .collect();
    }
    let whole: Vec<String> = names.iter().map(|n| n.text.clone()).collect();
    let set = work_out(ctx, names, blocks, inside, gap);
    let answer = set
        .iter()
        .zip(&whole)
        .map(|(s, w)| (s.name.text != *w, s.size, s.rect))
        .collect();
    let mut next = if memo.len() < KEPT {
        (*memo).clone()
    } else {
        Default::default()
    };
    next.insert(q, answer);
    ctx.data_mut(|d| d.insert_temp(id, Memo::new(next)));
    set
}

fn work_out(ctx: &Context, names: Vec<Name>, blocks: &[Block], inside: Rect, gap: f32) -> Vec<Set> {
    let mut wide: Vec<f32> = names.iter().map(|n| breadth(ctx, &n.text, n.style)).collect();
    let mut names = names;
    let ppp = ctx.pixels_per_point();
    let mut size: Vec<f32> = names.iter().map(|n| n.own).collect();
    let mut groups: Vec<u32> = names.iter().map(|n| n.group).collect();
    groups.sort_unstable();
    groups.dedup();
    for g in groups {
        let of: Vec<usize> = (0..names.len()).filter(|&i| names[i].group == g).collect();
        let want = of
            .iter()
            .map(|&i| names[i].want.max(names[i].own))
            .fold(f32::INFINITY, f32::min);
        let try_ = |names: &[Name], wide: &[f32]| -> f32 {
            // (what a name sits on as it was drawn is its place, not a neighbour)
            let free: Vec<Vec<&Block>> = of
                .iter()
                .map(|&i| {
                    let r = names[i].rect(wide[i], names[i].own.min(want) * 0.6);
                    blocks
                        .iter()
                        .filter(|b| matches!(b, Block::Lamp(..)) || !b.hits(r, gap))
                        .collect()
                })
                .collect();
            let mut z = want;
            for _ in 0..40 {
                let ok = of.iter().enumerate().all(|(k, &i)| {
                    let r = names[i].rect(wide[i], z);
                    r.min.x >= inside.min.x
                        && r.max.x <= inside.max.x
                        && r.min.y >= inside.min.y
                        && r.max.y <= inside.max.y
                        && !free[k].iter().any(|b| b.hits(r, gap))
                        && (0..names.len()).filter(|&j| j != i).all(|j| {
                            let zj = if names[j].group == g { z } else { size[j] };
                            // (words side by side need more than a word's space, one over another a clear line)
                            let q = names[j].rect(wide[j], zj);
                            !Block::Box(q).hits(
                                Rect::from_center_size(r.center(), r.size() + vec2(0.95 * z, 0.36 * z)),
                                0.0,
                            )
                        })
                });
                if ok {
                    break;
                }
                z *= 0.96;
            }
            // (never to nothing where the face was drawn tight: near the size it was drawn at, or 6.5 px)
            let least = of.iter().map(|&i| names[i].own).fold(want, f32::min) * 0.85;
            z.max(least.min(6.5 / CAP / ppp))
        };
        let mut z = try_(&names, &wide);
        if z < want * 0.8 && z * CAP * ppp < 8.0 {
            // (the widest names in their short form, when that's worth it)
            let mut short = names.clone();
            let mut sw = wide.clone();
            for &i in &of {
                if !short[i].short.is_empty() && wide[i] > 1.9 {
                    short[i].text = short[i].short.clone();
                    sw[i] = breadth(ctx, &short[i].text, short[i].style);
                }
            }
            let zs = try_(&short, &sw);
            if zs > z * 1.18 {
                (z, names, wide) = (zs, short, sw);
            }
        }
        for &i in &of {
            size[i] = z;
        }
    }
    names
        .into_iter()
        .zip(wide)
        .zip(size)
        .map(|((name, w), size)| Set {
            rect: name.rect(w, size),
            name,
            size,
        })
        .collect()
}

/// Print a settled name.
pub(super) fn print(p: &Painter, s: &Set) {
    let font = FontId::new(s.size, family(p.ctx(), s.name.style));
    if s.size * p.pixels_per_point() < super::SMUDGE_PX {
        return;
    }
    let text = cased(&s.name.text, s.name.style);
    let g = p.ctx().fonts_mut(|f| f.layout_no_wrap(text, font, s.name.color));
    let at = Align2::CENTER_CENTER.anchor_size(s.rect.center() + vec2(0.0, RISE * s.size), g.size());
    p.galley(at.min, g, s.name.color);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str, x: f32, group: u32) -> Name {
        Name {
            text: text.into(),
            short: String::new(),
            at: pos2(x, 20.0),
            side: Align::Center,
            grow: Grow::Up,
            own: 6.0,
            want: 16.0,
            color: Color32::WHITE,
            style: Lettering::Condensed,
            group,
        }
    }

    /// Names take the size they want where there's room, one size a group, and stop short of a neighbour or a knob.
    #[test]
    fn a_name_grows_into_its_room() {
        let ctx = super::super::fit_tests::ctx();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let _ = super::super::lettering_family(ui.ctx(), Lettering::Condensed);
        });
        out.textures_delta.clear();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let inside = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 100.0));
            let far = settle(
                ui.ctx(),
                vec![name("Level", 60.0, 0), name("Tone", 200.0, 0)],
                &[],
                inside,
                2.0,
            );
            assert!(far.iter().all(|s| s.size == 16.0), "{far:?}");
            let near = settle(
                ui.ctx(),
                vec![name("Level", 60.0, 0), name("Tone", 84.0, 0)],
                &[],
                inside,
                2.0,
            );
            assert!(near[0].size == near[1].size && near[0].size < 16.0);
            assert!(near[0].rect.max.x < near[1].rect.min.x);
            let lamp = Block::Disc(pos2(60.0, 8.0), 4.0);
            let under = settle(ui.ctx(), vec![name("Level", 60.0, 0)], &[lamp], inside, 1.0);
            assert!(under[0].rect.min.y >= 12.0, "{under:?}");
            // a lamp in the way isn't printed over, even one the face was drawn against
            let lamp = Block::Lamp(pos2(60.0, 10.0), 4.0);
            let under = settle(ui.ctx(), vec![name("Level", 60.0, 0)], &[lamp], inside, 1.0);
            assert!(under[0].size < 16.0, "{under:?}");
            // a name drawn tight on its own knob keeps a size that reads
            let knob = Block::Disc(pos2(60.0, 30.0), 10.5);
            let on = settle(ui.ctx(), vec![name("Gain", 60.0, 0)], &[knob], inside, 2.0);
            assert!(on[0].size >= 6.0 * 0.85, "{on:?}");
            // asked again it's the same answer, in the colour asked for; a knob that moved is a new question
            let ask = |x: f32, color: Color32| {
                let mut n = [name("Presence", 60.0, 0), name("Tone", 84.0, 0)];
                n[0].short = "Pres".into();
                n.iter_mut().for_each(|n| n.color = color);
                let knob = Block::Disc(pos2(x, 12.0), 4.0);
                settle(ui.ctx(), n.to_vec(), &[knob], inside, 2.0)
            };
            let (first, again) = (ask(300.0, Color32::WHITE), ask(300.0, Color32::RED));
            assert_eq!(first[0].name.text, "Pres");
            for (a, b) in first.iter().zip(&again) {
                assert_eq!((&a.name.text, a.size, a.rect), (&b.name.text, b.size, b.rect));
                assert_eq!(b.name.color, Color32::RED);
            }
            let one = |x: f32| {
                let knob = Block::Disc(pos2(x, 8.0), 4.0);
                settle(ui.ctx(), vec![name("Level", 60.0, 0)], &[knob], inside, 1.0)[0].size
            };
            assert!(one(300.0) == 16.0 && one(60.0) < 16.0 && one(300.0) == 16.0);
        });
        out.textures_delta.clear();
    }
}
