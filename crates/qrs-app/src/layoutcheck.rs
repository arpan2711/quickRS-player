//! The layout checker of screenshot mode (P54.15, D280): on the frame a shot is captured, every text and textured
//! sprite egui is about to paint is read back from its paint lists (nothing is recorded while drawing, so it costs
//! nothing outside screenshot mode) and checked for what a person would see as broken at that window size:
//!
//! - `overlap`: two texts' inked boxes cross, or meet on one line under half a pixel apart (same layer; not when an opaque fill painted between them hides the
//!   first, nor a wash of 80% or more over it, and not a text's own shadow: the same words a few points off);
//! - `cut`: a text runs past its clip sideways (or is cut top/bottom by a box hardly taller than it, or runs off the
//!   window) and egui didn't elide it with "…";
//! - `spill`: a text runs out of the filled box it sits on (the last fill painted under its middle);
//! - `stretched`: a sprite drawn at an aspect more than 2% from its source pixels' (squashed or stretched art);
//! - `short`: a short label cut with "…" (P54.13): what the app's `text::fit` cut was 14 characters or fewer, or two
//!   words of 20 or fewer, or fewer than 4 letters were left before the "…" ("Contr…", "1…", "Secti…": the
//!   cut is fine for a long title, not for a control's name); a list's name cut by `text::fit_tipped`, whose whole
//!   name shows in a tooltip on hover, may (P54.35);
//! - `empty` (P54.39a, D573): a control that should say something (a mode chip; `expect_label`) shows no words, only
//!   its icon (round 3: the chips showed a bare "×" and the checker passed them, as nothing was cut);
//! - `covered` (D573): a floating panel (`floating`: the full screens' dock cards) lies over what must stay readable
//!   (`keep_clear`: the tab's cursor row and the row after it). Over any other row it's fine (P54.44, D685): the
//!   cards are see-through glass over the rows ahead, and their words over the page's aren't an `overlap`;
//! - `buried` (P57.29): a button (`control`) under a panel painted after it in the same layer: a card drawn over the
//!   footer's keys (0.6.1 QA: the guitar setup's YOUR SETTINGS over Finish, Back and Close), which no text overlap
//!   shows when the panel has no words where the key's are;
//! - `tight` (D1088): two lines of words, one under the other, nearer than 1.25 of their size (1.15 of it for a title
//!   and its caption, whose sizes differ): larger text on steps drawn for the normal one;
//! - `small`: text under the readable floor (QUICKRS_LAYOUT_FLOOR physical pixels, 7 by default), unless it's the
//!   print on a picture (a unit's face, the VU dial: `art` marks where those are drawn; D281).
//!
//! The report is `<shot>.layout.json` next to the PNG; `tools/layoutcheck.py` renders a matrix of window sizes and
//! sums them up. Rects are in physical pixels of the shot.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;
use egui::{Color32, LayerId, Order, Rect, Shape, TextureId, emath::TSTransform, epaint, pos2};
use serde_json::{Value, json};

static ON: AtomicBool = AtomicBool::new(false);
/// This frame's pictures with print on them (the frame's pass number, the rect).
static ART: Mutex<Vec<(u64, Rect)>> = Mutex::new(Vec::new());
/// This frame's parts of pictures whose words are meant to be read (`read_in_art`).
static READ: Mutex<Vec<(u64, Rect)>> = Mutex::new(Vec::new());
/// Textures that are only a soft falloff (a pool of light): any shape is theirs.
static SOFT: Mutex<Vec<egui::TextureId>> = Mutex::new(Vec::new());
/// This frame's marks for `empty` and `covered` (the pass number, what, the rect, its name).
static MARKS: Mutex<Vec<(u64, Mark, Rect, String)>> = Mutex::new(Vec::new());
/// This frame's floating panels, where their painting starts (the pass number, the layer, the shape index there, the
/// rect): what's painted from there in the rect is the panel's, what was before it the page under the glass.
static FLOATS: Mutex<Vec<(u64, LayerId, usize, Rect)>> = Mutex::new(Vec::new());
/// This frame's buttons, where their painting starts (the pass number, the layer, the shape index there, the rect,
/// its label), for `buried`.
static CONTROLS: Mutex<Vec<(u64, LayerId, usize, Rect, String)>> = Mutex::new(Vec::new());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Label,
    Floating,
    KeepClear,
    /// a panel opened on purpose over the page (a menu, the downloads card from its badge): what it covers isn't
    /// `buried`
    Popover,
    /// a scrolled list's view: what its top or bottom edge cuts is scrolled out, not `cut`
    ScrollView,
    /// no words in it may be cut (`whole_words`)
    WholeWords,
    /// a shorter form of a control's words that says something else (`shortened`)
    Lost,
}

/// The frame that marks are of: its pass number. In the tests a window has the process to share with those of the tests
/// beside it, so theirs has the thread's number over it (P63.7: a key of one was "buried" under a panel of another's).
fn pass_of(ctx: &egui::Context) -> u64 {
    let n = ctx.cumulative_pass_nr();
    #[cfg(test)]
    {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        thread_local!(static ME: u64 = NEXT.fetch_add(1, Ordering::Relaxed) << 40);
        ME.with(|t| t | n)
    }
    #[cfg(not(test))]
    n
}

/// A mark of frame `x` isn't an old one at frame `pass`.
fn still(x: u64, pass: u64) -> bool {
    x == pass || cfg!(test) && x >> 40 != pass >> 40
}

fn mark(ctx: &egui::Context, m: Mark, r: Rect, what: &str) {
    if !ON.load(Ordering::Relaxed) || !r.is_positive() {
        return;
    }
    let pass = pass_of(ctx);
    let mut a = MARKS.lock().unwrap_or_else(|e| e.into_inner());
    a.retain(|x| still(x.0, pass));
    a.push((pass, m, r, what.to_string()));
}

/// `r` is a control that should show words (a mode chip): a frame where no text is drawn in it is an `empty` problem.
pub fn expect_label(ctx: &egui::Context, r: Rect, what: &str) {
    mark(ctx, Mark::Label, r, what);
}

/// `r` is a panel floating over the page (a dock card) on `layer`, about to be painted; `standing` when it's there to
/// be read (not faded or fading out of the way: then it may pass over anything, D684).
pub fn floating(ctx: &egui::Context, layer: LayerId, r: Rect, what: &str, standing: bool) {
    if standing {
        mark(ctx, Mark::Floating, r, what);
    }
    if ON.load(Ordering::Relaxed) && r.is_positive() {
        let pass = pass_of(ctx);
        let at = ctx.graphics(|g| g.get(layer).map_or(0, |l| l.next_idx().0));
        let mut a = FLOATS.lock().unwrap_or_else(|e| e.into_inner());
        a.retain(|x| still(x.0, pass));
        a.push((pass, layer, at, r));
    }
}

/// `r` is a scrolled view: words its top or bottom edge cuts are scrolled out of it.
pub fn scroll_view(ctx: &egui::Context, r: Rect) {
    mark(ctx, Mark::ScrollView, r, "");
}

/// `r` is a button on `layer`, about to be painted: nothing painted after it may cover it (`buried`).
pub fn control(ctx: &egui::Context, layer: LayerId, r: Rect, what: &str) {
    if !ON.load(Ordering::Relaxed) || !r.is_positive() {
        return;
    }
    let pass = pass_of(ctx);
    let at = ctx.graphics(|g| g.get(layer).map_or(0, |l| l.next_idx().0));
    let mut a = CONTROLS.lock().unwrap_or_else(|e| e.into_inner());
    a.retain(|x| still(x.0, pass));
    a.push((pass, layer, at, r, what.to_string()));
}

/// `r` is a panel the user opened over the page (it closes again): the buttons it covers aren't `buried`.
pub fn popover(ctx: &egui::Context, r: Rect, what: &str) {
    mark(ctx, Mark::Popover, r, what);
}

/// `r` must stay readable: nothing floating may lie over it (the tab's cursor row, the row after it).
pub fn keep_clear(ctx: &egui::Context, r: Rect, what: &str) {
    mark(ctx, Mark::KeepClear, r, what);
}

/// No words inside `r` may be cut with "…", however long: each cut there is `short` (a sheet of instructions; R1:
/// "…(turns Au…" passed as a long title).
pub fn whole_words(ctx: &egui::Context, r: Rect) {
    mark(ctx, Mark::WholeWords, r, "whole words");
}

/// A control at `r` shows `shown` for `whole` (a chip's short form): a "no", "not", "off" or "muted" the whole says
/// and the shown words don't is a `meaning` problem ("no input" shortened to "input", D1053).
pub fn shortened(ctx: &egui::Context, r: Rect, shown: &str, whole: &str) {
    if drops_the_status(shown, whole) {
        mark(ctx, Mark::Lost, r, &format!("{shown} (for {whole})"));
    }
}

/// Whether `shown` loses the word of `whole` that says something isn't so.
pub fn drops_the_status(shown: &str, whole: &str) -> bool {
    let says = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric()).any(|w| {
            ["no", "not", "off", "muted", "gone"]
                .iter()
                .any(|n| w.eq_ignore_ascii_case(n))
        })
    };
    says(whole) && !says(shown)
}

/// Screenshot mode is on: `art` starts keeping what it's told.
pub fn turn_on() {
    ON.store(true, Ordering::Relaxed);
    qrs_ui::text::keep_cuts(true);
    qrs_ui::knobs::keep_dials();
    qrs_ui::widgets::keep_keys();
}

/// A cut that loses a short label's meaning: `whole` cut to `shown` (ending in "…").
pub fn short_cut(shown: &str, whole: &str) -> bool {
    let kept = shown.trim_end_matches('…').trim().chars().count();
    let whole = whole.trim();
    let n = whole.chars().count();
    let words = whole.split_whitespace().count();
    kept < 4 || n <= 14 || (words <= 2 && n <= 20)
}

/// `r` is a part of a picture whose words are meant to be read (an open unit's added knobs, a cabinet's controls):
/// held to the floor like the app's own text, though the art round it isn't (P61: "ADDED" was 6 pixels tall and the
/// report said the smallest text was 10).
pub fn read_in_art(ctx: &egui::Context, r: Rect) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let pass = pass_of(ctx);
    let mut a = READ.lock().unwrap_or_else(|e| e.into_inner());
    a.retain(|x| still(x.0, pass));
    a.push((pass, r));
}

/// `tex` has no shape of its own (a soft disc of light): stretching it isn't a fault.
pub fn soft(tex: egui::TextureId) {
    if ON.load(Ordering::Relaxed) {
        let mut a = SOFT.lock().unwrap_or_else(|e| e.into_inner());
        if !a.contains(&tex) {
            a.push(tex);
        }
    }
}

/// Whether text centred at `c` is only a picture's print.
fn only_art(c: egui::Pos2, art: &[Rect], read: &[Rect]) -> bool {
    art.iter().any(|r| r.contains(c)) && !read.iter().any(|r| r.contains(c))
}

/// `r` is a picture whose print isn't meant to be read at every size (a unit's face, a miniature, the VU dial's
/// numbers): its text isn't held to the floor. Nothing is kept outside screenshot mode.
pub fn art(ctx: &egui::Context, r: Rect) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let pass = pass_of(ctx);
    let mut a = ART.lock().unwrap_or_else(|e| e.into_inner());
    if a.last().is_some_and(|x| x.0 != pass) {
        a.clear();
    }
    a.push((pass, r));
}

struct Text {
    layer: usize,
    seq: usize,
    ink: Rect,
    clip: Rect,
    text: String,
    px: f32,
    elided: bool,
    /// its baseline (its first line's)
    base: f32,
    /// a space before / after its words (one run of a line drawn in several styles: the space is the line's)
    spaced: (bool, bool),
}

struct Fill {
    layer: usize,
    seq: usize,
    rect: Rect,
    /// hides what's under it: opaque, or a wash dark enough that what's under it is meant to be out of the way
    hides: bool,
    /// a plain filled box (a button, a card), which a text sitting on it should stay inside
    boxy: bool,
    /// the box's colour (a plain box's; transparent for the others), for the report
    color: Color32,
}

struct Sprite {
    rect: Rect,
    clip: Rect,
    tex: TextureId,
    /// the source pixels' width / height (the texture's size times the uv rect)
    src: egui::Vec2,
}

#[derive(Default)]
struct Scene {
    layers: Vec<LayerId>,
    texts: Vec<Text>,
    fills: Vec<Fill>,
    sprites: Vec<Sprite>,
    seq: usize,
    /// what `text::fit` cut: (shown, whole)
    cuts: Vec<(String, String)>,
    /// the cuts whose whole text is in a tooltip (`text::fit_tipped`: a list's names)
    tipped: Vec<String>,
    /// this frame's `expect_label` / `floating` / `keep_clear` marks
    marks: Vec<(Mark, Rect, String)>,
    /// the floating panels: (layer, the first seq painted for it, its rect)
    floats: Vec<(usize, usize, Rect)>,
    /// the buttons: (layer, the first seq painted for it, its rect, its label)
    controls: Vec<(usize, usize, Rect, String)>,
    /// the dials' ticks: (layer, the seq they're painted from, centre, inner and outer radius)
    dials: Vec<(usize, usize, egui::Pos2, (f32, f32))>,
}

impl Scene {
    fn walk(&mut self, layer: usize, clip: Rect, t: TSTransform, shape: &Shape) {
        self.seq += 1;
        let seq = self.seq;
        match shape {
            Shape::Vec(v) => {
                for s in v {
                    self.walk(layer, clip, t, s);
                }
            }
            Shape::Text(ts) => self.text(layer, seq, clip, t, ts),
            Shape::Rect(r) => {
                let rect = t.mul_rect(r.rect);
                if let Some(b) = &r.brush
                    && b.fill_texture_id != TextureId::default()
                {
                    self.sprite(layer, seq, rect, clip, b.fill_texture_id, b.uv);
                } else if r.fill.a() >= 100 && r.blur_width <= 0.0 {
                    self.fills.push(Fill {
                        layer,
                        seq,
                        rect: rect.intersect(clip),
                        hides: r.fill.a() >= 200,
                        boxy: true,
                        color: r.fill,
                    });
                }
            }
            Shape::Mesh(m) => {
                let quad = m.texture_id != TextureId::default() && m.vertices.len() == 4;
                if quad {
                    let pos = Rect::from_points(&m.vertices.iter().map(|v| v.pos).collect::<Vec<_>>());
                    let uv = Rect::from_points(
                        &m.vertices
                            .iter()
                            .map(|v| egui::pos2(v.uv.x, v.uv.y))
                            .collect::<Vec<_>>(),
                    );
                    // only an upright quad: each corner on the box's corners (a rotated or bent mesh isn't a sprite)
                    let upright = m.vertices.iter().all(|v| {
                        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
                        (near(v.pos.x, pos.min.x) || near(v.pos.x, pos.max.x))
                            && (near(v.pos.y, pos.min.y) || near(v.pos.y, pos.max.y))
                    });
                    let distinct = m.vertices.iter().filter(|v| v.pos == pos.min).count() == 1;
                    if upright && distinct {
                        self.sprite(layer, seq, t.mul_rect(pos), clip, m.texture_id, uv);
                    }
                } else {
                    // a filled shape tessellated by hand (a rounded card, a frosted glass panel): its solid part, when
                    // it fills its box (not a line's)
                    let solid: Vec<egui::Pos2> = m
                        .vertices
                        .iter()
                        .filter(|v| v.color.a() >= 200)
                        .map(|v| v.pos)
                        .collect();
                    let bbox = Rect::from_points(&solid);
                    let covered: f32 = m
                        .indices
                        .chunks_exact(3)
                        .filter_map(|tri| {
                            let at = |k: usize| m.vertices.get(tri[k] as usize);
                            let (Some(a), Some(b), Some(c)) = (at(0), at(1), at(2)) else {
                                return None;
                            };
                            if a.color.a() < 200 || b.color.a() < 200 || c.color.a() < 200 {
                                return None;
                            }
                            let (u, w) = (b.pos - a.pos, c.pos - a.pos);
                            Some((u.x * w.y - u.y * w.x).abs() / 2.0)
                        })
                        .sum();
                    // (a textured patch drawn in slices, quad by quad: a sunken well, a key's face, a lamp key's box.
                    // Text sits inside one as in a plain filled box; before P54.32 these weren't boxes, so a label
                    // running out of its well was never a spill)
                    let patch = m.texture_id != TextureId::default()
                        && m.vertices.len() % 4 == 0
                        && m.indices.len() == m.vertices.len() / 4 * 6;
                    if solid.len() >= 3 && bbox.is_positive() && covered >= 0.6 * bbox.area() {
                        self.fills.push(Fill {
                            layer,
                            seq,
                            rect: t.mul_rect(bbox).intersect(clip),
                            hides: true,
                            boxy: patch,
                            color: Color32::TRANSPARENT,
                        });
                    }
                }
            }
            Shape::Path(ps) if ps.closed && ps.fill.a() >= 200 && ps.points.len() >= 3 => {
                self.fills.push(Fill {
                    layer,
                    seq,
                    rect: t.mul_rect(Rect::from_points(&ps.points)).intersect(clip),
                    hides: true,
                    boxy: false,
                    color: Color32::TRANSPARENT,
                });
            }
            _ => {}
        }
    }

    /// A textured quad: a sprite to check, and (a card's surface, a menu's glass, a cover) a box that hides what's
    /// under it once it's big enough to be one.
    fn sprite(&mut self, layer: usize, seq: usize, rect: Rect, clip: Rect, tex: TextureId, uv: Rect) {
        if rect.is_positive() {
            self.fills.push(Fill {
                layer,
                seq,
                rect: rect.intersect(clip),
                hides: rect.width() >= 24.0 && rect.height() >= 24.0,
                boxy: false,
                color: Color32::TRANSPARENT,
            });
        }
        self.sprites.push(Sprite {
            rect,
            clip,
            tex,
            src: uv.size(),
        });
    }

    fn text(&mut self, layer: usize, seq: usize, clip: Rect, t: TSTransform, ts: &epaint::TextShape) {
        let g = &ts.galley;
        if ts.opacity_factor < 0.15 || ts.angle.abs() > 1e-3 {
            return;
        }
        let raw = g.job.text.as_str();
        let text = raw.trim();
        if text.is_empty() {
            return;
        }
        let spaced = (
            raw.starts_with(char::is_whitespace),
            raw.ends_with(char::is_whitespace),
        );
        // (the colour: a text faded out isn't seen)
        let alpha = |c: Color32| {
            let c = if c == Color32::PLACEHOLDER {
                ts.fallback_color
            } else {
                c
            };
            ts.override_text_color.map_or(c.a(), |o| o.a())
        };
        let mut px = f32::INFINITY;
        let mut visible = false;
        for s in &g.job.sections {
            let words = g
                .job
                .text
                .get(s.byte_range.start.0..s.byte_range.end.0)
                .unwrap_or("");
            if words.trim().is_empty() || alpha(s.format.color) < 40 {
                continue;
            }
            visible = true;
            px = px.min(s.format.font_id.size * g.pixels_per_point * t.scaling);
        }
        if !visible {
            return;
        }
        let mut ink = Rect::NOTHING;
        let mut base = f32::NAN;
        for row in &g.rows {
            let Some(first) = row.row.glyphs.first() else {
                continue;
            };
            if base.is_nan() {
                base = row.pos.y + first.pos.y;
            }
            let b = row.row.visuals.mesh_bounds;
            if b.is_positive() {
                ink = ink.union(b.translate(row.pos.to_vec2()));
            }
        }
        if !ink.is_positive() {
            return;
        }
        let ink = t.mul_rect(ink.translate(ts.pos.to_vec2()));
        self.texts.push(Text {
            layer,
            seq,
            ink,
            clip,
            text: text.chars().take(60).collect(),
            px,
            elided: g.elided,
            base: t.mul_pos(pos2(0.0, base + ts.pos.y)).y,
            spaced,
        });
    }
}

/// The paint lists of this frame (call at the end of the app's frame, before egui ends it), checked; the report
/// written to `path`. Returns the number of problems.
pub fn check(ctx: &egui::Context, path: &Path) -> usize {
    let ppp = ctx.pixels_per_point();
    let screen = ctx.content_rect();
    let floor: f32 = std::env::var("QUICKRS_LAYOUT_FLOOR")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7.0);
    let mut sc = Scene::default();
    let order: Vec<LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let pass = pass_of(ctx);
    let floats: Vec<(LayerId, usize, Rect)> = FLOATS
        .lock()
        .map(|a| {
            a.iter()
                .filter(|x| x.0 == pass)
                .map(|x| (x.1, x.2, x.3))
                .collect()
        })
        .unwrap_or_default();
    let controls: Vec<(LayerId, usize, Rect, String)> = CONTROLS
        .lock()
        .map(|a| {
            a.iter()
                .filter(|x| x.0 == pass)
                .map(|x| (x.1, x.2, x.3, x.4.clone()))
                .collect()
        })
        .unwrap_or_default();
    let dials = qrs_ui::knobs::dials(pass);
    for o in [
        Order::Background,
        Order::Middle,
        Order::Foreground,
        Order::Tooltip,
        Order::Debug,
    ] {
        for &layer in order.iter().filter(|l| l.order == o) {
            let t = ctx.layer_transform_to_global(layer).unwrap_or_default();
            let shapes: Vec<(Rect, Shape)> = ctx.graphics(|g| {
                g.get(layer)
                    .map(|list| {
                        list.all_entries()
                            .map(|c| (c.clip_rect, c.shape.clone()))
                            .collect()
                    })
                    .unwrap_or_default()
            });
            if shapes.is_empty() {
                continue;
            }
            let li = sc.layers.len();
            sc.layers.push(layer);
            for (k, (clip, shape)) in shapes.iter().enumerate() {
                for f in floats.iter().filter(|f| f.0 == layer && f.1 == k) {
                    sc.floats.push((li, sc.seq + 1, t.mul_rect(f.2)));
                }
                for c in controls.iter().filter(|c| c.0 == layer && c.1 == k) {
                    sc.controls.push((li, sc.seq + 1, t.mul_rect(c.2), c.3.clone()));
                }
                for d in dials.iter().filter(|d| d.layer == layer && d.at == k) {
                    let r = (d.r.0 * t.scaling, d.r.1 * t.scaling);
                    sc.dials.push((li, sc.seq + 1, t.mul_pos(d.center), r));
                }
                let clip = t.mul_rect(*clip).intersect(screen);
                sc.walk(li, clip, t, shape);
            }
        }
    }
    sc.cuts = qrs_ui::text::take_cuts();
    sc.tipped = qrs_ui::text::take_tipped();
    sc.marks = MARKS
        .lock()
        .map(|a| {
            a.iter()
                .filter(|x| x.0 == pass)
                .map(|x| (x.1, x.2, x.3.clone()))
                .collect()
        })
        .unwrap_or_default();
    let art: Vec<Rect> = ART
        .lock()
        .map(|a| a.iter().filter(|x| x.0 == pass).map(|x| x.1).collect())
        .unwrap_or_default();
    let read: Vec<Rect> = READ
        .lock()
        .map(|a| a.iter().filter(|x| x.0 == pass).map(|x| x.1).collect())
        .unwrap_or_default();
    let soft = SOFT.lock().map(|a| a.clone()).unwrap_or_default();
    let probs = problems(&sc, screen, ppp, floor, (&art, &read), |id| {
        if soft.contains(&id) {
            return None;
        }
        ctx.tex_manager()
            .read()
            .meta(id)
            .map(|m| (m.name.clone(), egui::vec2(m.size[0] as f32, m.size[1] as f32)))
    });
    // (the smallest words on the screen, and the smallest inside a picture on their own: a count that left those out
    // said 10 while a unit's own labels were 6)
    let min_of = |in_art: Option<bool>| {
        let m = sc
            .texts
            .iter()
            .filter(|t| t.ink.intersect(t.clip).is_positive())
            .filter(|t| in_art.is_none_or(|w| w == art.iter().any(|r| r.contains(t.ink.center()))))
            .map(|t| t.px)
            .fold(f32::INFINITY, f32::min);
        if m.is_finite() {
            (m * 10.0).round() / 10.0
        } else {
            0.0
        }
    };
    let report = json!({
        "size": [(screen.width() * ppp).round(), (screen.height() * ppp).round()],
        "pixels_per_point": ppp,
        "texts": sc.texts.len(),
        "sprites": sc.sprites.len(),
        "min_text_px": min_of(None),
        "min_art_text_px": min_of(Some(true)),
        "floor_px": floor,
        "keys": qrs_ui::widgets::keys_drawn(pass),
        "problems": probs,
    });
    let n = report["problems"].as_array().map_or(0, Vec::len);
    if let Ok(s) = serde_json::to_string_pretty(&report) {
        let _ = std::fs::write(path, s);
    }
    n
}

/// Two texts on one line closer than this (physical pixels) are `touching` (D573).
const TOUCH_GAP: f32 = 2.0;

/// Text that is only notation's symbols (SMuFL's private-use glyphs: noteheads, rests, clefs, accidentals).
fn music(s: &str) -> bool {
    s.chars()
        .all(|c| ('\u{E000}'..='\u{F8FF}').contains(&c) || c.is_whitespace())
}

/// A point of `v` on a dial's ticks: between the radii, within 135 degrees of 12 o'clock.
fn on_ticks(v: Rect, c: egui::Pos2, (r0, r1): (f32, f32)) -> Option<egui::Pos2> {
    if !v.is_positive() {
        return None;
    }
    let (nx, ny) = (v.width().ceil() as usize, v.height().ceil() as usize);
    let (nx, ny) = (nx.clamp(1, 400), ny.clamp(1, 100));
    for j in 0..=ny {
        for i in 0..=nx {
            let p = v.lerp_inside(egui::vec2(i as f32 / nx as f32, j as f32 / ny as f32));
            let d = p - c;
            let deg = d.x.atan2(-d.y).to_degrees().abs();
            if d.length() >= r0 && d.length() <= r1 && deg <= 135.0 {
                return Some(p);
            }
        }
    }
    None
}

/// The line of words right under `a` when it's nearer than their sizes ask, and the step they ask (physical pixels).
fn tight_under<'a>(
    sc: &'a Scene,
    a: &Text,
    seen: impl Fn(&Text) -> Rect,
    ppp: f32,
) -> Option<(&'a Text, f32)> {
    let words = |s: &str| s.chars().filter(|c| c.is_alphabetic()).count() >= 4;
    if !words(&a.text) {
        return None;
    }
    let va = seen(a);
    // (words a panel was painted over, whole, aren't seen: the page behind a big card)
    let hid = |t: &Text, v: Rect| {
        sc.fills
            .iter()
            .any(|f| f.layer == t.layer && f.seq > t.seq && f.hides && f.rect.contains_rect(v))
    };
    if hid(a, va) {
        return None;
    }
    let (b, vb) = sc
        .texts
        .iter()
        .filter(|b| b.layer == a.layer && words(&b.text) && (b.base - a.base) * ppp >= 0.5 * a.px)
        .map(|b| (b, seen(b)))
        .filter(|(b, vb)| !hid(b, *vb))
        .filter(|(_, vb)| {
            // (one column: their left edges, right edges or middles in line)
            let near = |x: f32, y: f32| (x - y).abs() * ppp <= 6.0;
            vb.is_positive()
                && (near(vb.min.x, va.min.x)
                    || near(vb.max.x, va.max.x)
                    || near(vb.center().x, va.center().x))
        })
        .min_by(|x, y| x.0.base.total_cmp(&y.0.base))?;
    let step = (b.base - a.base) * ppp;
    let alike = (a.px - b.px).abs() < 0.6;
    let need = (a.px + b.px) / 2.0 * if alike { 1.25 } else { 1.15 };
    // (a fill painted between them, a card's edge or a key, makes them two things, not two lines; so does an open menu
    // that `a` is on, painted over part of the page's `b`)
    let apart = sc.fills.iter().any(|f| {
        f.layer == a.layer
            && f.hides
            && (f.seq > a.seq
                && f.seq < b.seq
                && f.rect.contains(vb.center())
                && !f.rect.contains(va.center())
                || f.seq > b.seq && f.seq < a.seq && f.rect.contains(va.center()))
    });
    (step < need - 0.6 && !apart).then_some((b, need))
}

fn px_rect(r: Rect, ppp: f32) -> Value {
    json!([
        (r.min.x * ppp).round(),
        (r.min.y * ppp).round(),
        (r.max.x * ppp).round(),
        (r.max.y * ppp).round()
    ])
}

fn problems(
    sc: &Scene,
    screen: Rect,
    ppp: f32,
    floor: f32,
    (art, read): (&[Rect], &[Rect]),
    meta: impl Fn(TextureId) -> Option<(String, egui::Vec2)>,
) -> Vec<Value> {
    let mut out = Vec::new();
    let one = 1.0 / ppp; // a physical pixel, in points
    let layer_name = |i: usize| format!("{:?}", sc.layers[i]);
    // a box that shows: not the colour of what was painted under it (a fill of the card's own colour isn't a box
    // anyone sees)
    let seen_box = |f: &Fill| {
        // (a textured patch's colour isn't known: its shading shows it)
        if f.color == Color32::TRANSPARENT {
            return true;
        }
        let under = sc
            .fills
            .iter()
            .filter(|g| g.layer == f.layer && g.seq < f.seq && g.rect.contains(f.rect.center()))
            .max_by_key(|g| g.seq);
        !under.is_some_and(|g| {
            g.boxy
                && [
                    (g.color.r(), f.color.r()),
                    (g.color.g(), f.color.g()),
                    (g.color.b(), f.color.b()),
                ]
                .iter()
                .all(|(x, y)| x.abs_diff(*y) <= 8)
        })
    };
    // what of a text shows: its ink inside its clip
    let seen = |t: &Text| t.ink.intersect(t.clip);
    for (i, a) in sc.texts.iter().enumerate() {
        let va = seen(a);
        if !va.is_positive() {
            continue;
        }
        // overlap: against every later text of the same layer
        for b in &sc.texts[i + 1..] {
            if b.layer != a.layer {
                continue;
            }
            let vb = seen(b);
            let x = va.intersect(vb);
            let crossing = x.is_positive()
                && x.width() >= 2.0 * one
                && x.height() >= 2.0 * one
                && x.area() >= 0.05 * va.area().min(vb.area());
            // (or two words on one line run together: under two pixels apart, "22006600", "Script PhaseGraphite";
            // half a pixel until P54.39a, D573)
            let same_line = x.height() >= 0.5 * va.height().min(vb.height());
            let gap = va.min.x.max(vb.min.x) - va.max.x.min(vb.max.x);
            // (runs of one line in several styles with a typed space between them, "best streak " + "9", are the
            // line's words: their space is the font's)
            let (left, right) = if va.min.x <= vb.min.x { (a, b) } else { (b, a) };
            let typed_space = left.spaced.1 || right.spaced.0;
            let touching = !crossing
                && same_line
                && gap < if typed_space { 0.5 } else { TOUCH_GAP } * one
                && gap > -2.0 * one;
            if !crossing && !touching {
                continue;
            }
            // (one word in two colours, as the lyrics' sung part: the same size, letter against letter, no gap)
            // (or a word's syllables, "nev-" + "er": the hyphen joins them)
            let joint = a
                .text
                .chars()
                .last()
                .is_some_and(|c| c.is_alphabetic() || c == '-')
                && b.text.chars().next().is_some_and(char::is_alphabetic);
            // (a word's later part starts lower case: "fi" + "re"; a new label starts anew, "Script Phase" + "Graphite")
            let lower = right.text.chars().next().is_some_and(char::is_lowercase);
            if touching && joint && lower && (a.px - b.px).abs() < 0.05 {
                continue;
            }
            // (the region to find hidden: where they cross, or the first one when they only meet, and where they meet:
            // a text half under a card meets a word on the card only in its hidden half, P54.35)
            let meet = pos2(
                (va.min.x.max(vb.min.x) + va.max.x.min(vb.max.x)) / 2.0,
                (va.min.y.max(vb.min.y) + va.max.y.min(vb.max.y)) / 2.0,
            );
            let x = if crossing { x } else { va };
            // (a floating card's words over the page's under its glass: two planes, not words on words, D685)
            if sc
                .floats
                .iter()
                .any(|f| f.0 == a.layer && a.seq < f.1 && b.seq >= f.1 && f.2.contains(vb.center()))
            {
                continue;
            }
            // (music: notation's glyphs, from the font's private area, stack on purpose)
            if music(&a.text) || music(&b.text) {
                continue;
            }
            // (a picture's own print under the readable floor, as a miniature's "1 2" by its dial: not meant to be
            // read, so not held to anything, as `small` isn't; P54.35)
            if a.px < floor
                && b.px < floor
                && art
                    .iter()
                    .any(|r| r.contains(va.center()) && r.contains(vb.center()))
            {
                continue;
            }
            // (a text's shadow or outline: the same words a few points off)
            if a.text == b.text && (a.ink.center() - b.ink.center()).length() < 6.0 {
                continue;
            }
            // (hidden under an opaque fill painted between them)
            let hidden = sc.fills.iter().any(|f| {
                f.layer == a.layer
                    && f.seq > a.seq
                    && f.seq < b.seq
                    && (f.hides || f.rect.area() > 0.4 * screen.area())
                    && if crossing {
                        f.rect.expand(0.5).contains_rect(x)
                    } else {
                        // (a card drawn in slices covers the first one in pieces: its middle is enough)
                        f.rect.contains(x.center()) || f.rect.shrink(one).contains(meet)
                    }
            });
            if hidden {
                continue;
            }
            out.push(json!({
                "kind": "overlap",
                "layer": layer_name(a.layer),
                "text": a.text,
                "rect": px_rect(va, ppp),
                "other": b.text,
                "other_rect": px_rect(vb, ppp),
                "touching": touching,
            }));
        }
        // cut: past its clip sideways, or top/bottom by a box hardly taller than it, or off the window
        if !a.elided {
            let side = a.ink.min.x < a.clip.min.x - one || a.ink.max.x > a.clip.max.x + one;
            let vert = a.ink.min.y < a.clip.min.y - one || a.ink.max.y > a.clip.max.y + one;
            let tight = a.clip.height() < 2.0 * a.ink.height();
            let window = !screen.shrink(one).contains_rect(a.ink);
            // (at a scrolled view's own top or bottom edge: scrolled out, however little of the line is left)
            let scrolled = sc.marks.iter().any(|(m, v, _)| {
                *m == Mark::ScrollView
                    && ((a.ink.max.y > a.clip.max.y + one && (a.clip.max.y - v.max.y).abs() <= one)
                        || (a.ink.min.y < a.clip.min.y - one && (a.clip.min.y - v.min.y).abs() <= one))
            });
            if side || (vert && (tight && !scrolled || window)) {
                out.push(json!({
                    "kind": "cut",
                    "layer": layer_name(a.layer),
                    "text": a.text,
                    "rect": px_rect(a.ink, ppp),
                    "clip": px_rect(a.clip, ppp),
                }));
            }
        }
        // tight: the next line of words under it, too near
        if !only_art(va.center(), art, read)
            && let Some((b, need)) = tight_under(sc, a, seen, ppp)
        {
            out.push(json!({
                "kind": "tight",
                "layer": layer_name(a.layer),
                "text": a.text,
                "other": b.text,
                "rect": px_rect(va, ppp),
                "step": ((b.base - a.base) * ppp * 10.0).round() / 10.0,
                "need": (need * 10.0).round() / 10.0,
            }));
        }
        // short: a short label that lost letters to "…"
        if a.text.ends_with('…')
            && !art.iter().any(|r| r.contains(va.center()))
            && !sc
                .tipped
                .iter()
                .any(|t| t.trim().chars().take(60).collect::<String>() == a.text)
            && let Some((_, whole)) = sc
                .cuts
                .iter()
                .find(|(shown, _)| shown.trim().chars().take(60).collect::<String>() == a.text)
            && (short_cut(&a.text, whole)
                || sc
                    .marks
                    .iter()
                    .any(|m| m.0 == Mark::WholeWords && m.1.contains(va.center())))
        {
            out.push(json!({
                "kind": "short",
                "layer": layer_name(a.layer),
                "text": a.text,
                "whole": whole,
                "rect": px_rect(a.ink, ppp),
            }));
        }
        // spill: out of the filled box it sits on
        let mid = va.center();
        // (the last thing painted under its middle: a box under a card or a wash over it isn't what it sits on; for a
        // floating card's words, only what the card painted: its see-through glass isn't a fill, the page under it
        // isn't what they sit on, D685)
        let card_from = sc
            .floats
            .iter()
            .filter(|f| f.0 == a.layer && a.seq >= f.1 && f.2.contains(mid))
            .map(|f| f.1)
            .max()
            .unwrap_or(0);
        let under = sc
            .fills
            .iter()
            .filter(|f| f.layer == a.layer && f.seq < a.seq && f.seq >= card_from && f.rect.contains(mid))
            .max_by_key(|f| f.seq)
            .filter(|f| {
                f.boxy
                    && f.rect.area() < 0.3 * screen.area()
                    && f.rect.width() >= 0.6 * va.width()
                    && f.rect.height() >= 0.8 * va.height()
                    && seen_box(f)
            });
        if let Some(f) = under {
            let tol = 2.0 * one;
            if va.min.x < f.rect.min.x - tol
                || va.max.x > f.rect.max.x + tol
                || va.min.y < f.rect.min.y - tol
                || va.max.y > f.rect.max.y + tol
            {
                out.push(json!({
                    "kind": "spill",
                    "layer": layer_name(a.layer),
                    "text": a.text,
                    "rect": px_rect(va, ppp),
                    "box": px_rect(f.rect, ppp),
                    "box_color": format!("{:?}", f.color),
                }));
            }
        }
        if a.px < floor && !only_art(va.center(), art, read) {
            out.push(json!({
                "kind": "small",
                "layer": layer_name(a.layer),
                "text": a.text,
                "rect": px_rect(va, ppp),
                "px": (a.px * 10.0).round() / 10.0,
            }));
        }
    }
    // overlap: words on a dial's ticks (they're part of its box, P61)
    for (li, s0, c, r) in &sc.dials {
        for a in &sc.texts {
            let v = seen(a);
            if a.layer != *li || !v.is_positive() || art.iter().any(|x| x.contains(v.center())) {
                continue;
            }
            let Some(at) = on_ticks(v.shrink(one), *c, *r) else {
                continue;
            };
            // (a panel painted over one of them hides it from the other)
            let (lo, hi) = (a.seq.min(*s0), a.seq.max(*s0));
            if sc
                .fills
                .iter()
                .any(|f| f.layer == *li && f.seq > lo && f.seq < hi && f.hides && f.rect.contains(at))
            {
                continue;
            }
            out.push(json!({
                "kind": "overlap",
                "layer": layer_name(a.layer),
                "text": a.text,
                "rect": px_rect(v, ppp),
                "other": "a dial's ticks",
                "other_rect": px_rect(Rect::from_center_size(*c, egui::Vec2::splat(2.0 * r.1)), ppp),
                "touching": false,
            }));
        }
    }
    // sliced: words part under a small box painted over them (the recording's pill over the song clock, D1053); a
    // panel that hides them whole is on purpose, and so is a menu or a floating card (a box that is part of a panel
    // painted after the words, or one over words such a panel already hides)
    for a in &sc.texts {
        let v = seen(a);
        if !v.is_positive() || music(&a.text) || art.iter().any(|x| x.contains(v.center())) {
            continue;
        }
        let over = sc.fills.iter().find(|f| {
            let x = f.rect.intersect(v);
            f.layer == a.layer
                && f.seq > a.seq
                && f.hides
                // (a filled box, not a lamp's soft glow)
                && f.boxy
                && x.is_positive()
                && x.width() >= 3.0 * one
                && x.height() >= 0.5 * v.height()
                && x.width() <= v.width() - 3.0 * one
                && f.rect.height() <= 3.0 * v.height()
                && f.rect.width() <= 0.3 * screen.width()
                && !sc
                    .floats
                    .iter()
                    .any(|p| p.0 == f.layer && f.seq >= p.1 && p.2.expand(one).contains_rect(f.rect))
                && !sc
                    .marks
                    .iter()
                    .any(|(m, r, _)| *m == Mark::Popover && r.expand(one).contains_rect(f.rect))
                && !sc.fills.iter().any(|g| {
                    g.layer == f.layer
                        && g.seq > a.seq
                        && g.seq < f.seq
                        && g.hides
                        && (g.rect.expand(one).contains_rect(v)
                            || (g.rect.expand(one).contains_rect(f.rect) && g.rect.area() >= 3.0 * f.rect.area()))
                })
        });
        if let Some(f) = over {
            out.push(json!({
                "kind": "sliced",
                "layer": layer_name(a.layer),
                "text": a.text,
                "rect": px_rect(v, ppp),
                "box": px_rect(f.rect, ppp),
            }));
        }
    }
    // meaning: a short form that says the opposite
    for (m, r, what) in &sc.marks {
        if *m == Mark::Lost {
            out.push(json!({ "kind": "meaning", "text": what, "rect": px_rect(*r, ppp) }));
        }
    }
    // empty: a control meant to show words with none drawn in it
    for (m, r, what) in &sc.marks {
        if *m != Mark::Label {
            continue;
        }
        let words = sc.texts.iter().any(|t| {
            let v = seen(t);
            v.is_positive() && r.expand(one).contains(v.center()) && t.text.chars().any(char::is_alphanumeric)
        });
        if !words {
            out.push(json!({ "kind": "empty", "text": what, "rect": px_rect(*r, ppp) }));
        }
    }
    // covered: a floating panel over what must stay readable
    for (m, r, what) in &sc.marks {
        if *m != Mark::Floating {
            continue;
        }
        for (k, c, other) in &sc.marks {
            let x = r.intersect(*c);
            if *k == Mark::KeepClear && x.is_positive() && x.width() >= 2.0 * one && x.height() >= 2.0 * one {
                out.push(json!({
                    "kind": "covered",
                    "text": what,
                    "rect": px_rect(*r, ppp),
                    "other": other,
                    "other_rect": px_rect(*c, ppp),
                }));
            }
        }
    }
    // buried: a button under an opaque panel painted after it in its layer (not one opened on purpose: a popover,
    // its shadow's mesh reaching 32 points past it) (its own face is about its size; a panel
    // is three times that or more, and covers at least 40% of it)
    for (li, s0, r, what) in &sc.controls {
        let a = r.area();
        if let Some(f) = sc.fills.iter().find(|f| {
            f.layer == *li
                && f.seq >= *s0
                && f.hides
                && f.rect.area() >= 3.0 * a
                && f.rect.intersect(*r).area() >= 0.4 * a
                && !sc
                    .marks
                    .iter()
                    .any(|(m, p, _)| *m == Mark::Popover && p.expand(32.0).contains_rect(f.rect))
        }) {
            out.push(json!({
                "kind": "buried",
                "text": what,
                "rect": px_rect(*r, ppp),
                "box": px_rect(f.rect, ppp),
            }));
        }
    }
    for s in &sc.sprites {
        if !s.rect.intersect(s.clip).is_positive() {
            continue;
        }
        let Some((name, size)) = meta(s.tex) else {
            continue;
        };
        let src = s.src * size;
        let drawn = s.rect.size() * ppp;
        // (a thin strip, a gradient or a 1-pixel fill stretched on purpose isn't art)
        if src.min_elem() < 8.0 || drawn.min_elem() < 8.0 {
            continue;
        }
        let r = (drawn.x / drawn.y) / (src.x / src.y);
        // (within a pixel of the source's aspect is rounding to whole pixels, not distortion)
        let off = (drawn.y - drawn.x * src.y / src.x)
            .abs()
            .min((drawn.x - drawn.y * src.x / src.y).abs());
        if r.ln().abs() > 1.02f32.ln() && off > 1.5 {
            out.push(json!({
                "kind": "stretched",
                "texture": name,
                "rect": px_rect(s.rect, ppp),
                "source": [src.x.round(), src.y.round()],
                "ratio": (r * 1000.0).round() / 1000.0,
            }));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(layer: usize, seq: usize, ink: Rect, words: &str) -> Text {
        Text {
            layer,
            seq,
            ink,
            clip: Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 1000.0)),
            text: words.into(),
            px: 14.0,
            elided: false,
            base: ink.max.y,
            spaced: (false, false),
        }
    }

    /// D1088: two lines of words nearer than 1.25 of their size are `tight`; at 1.25, beside each other, or on a card
    /// of its own, they aren't.
    #[test]
    fn lines_nearer_than_their_size_asks_are_flagged() {
        let two = |step: f32, x: f32| Scene {
            layers: vec![LayerId::background()],
            texts: vec![
                text(0, 1, r(10.0, 10.0, 90.0, 21.0), "keep pressing"),
                text(0, 3, r(x, 10.0 + step, x + 70.0, 21.0 + step), "as you slide"),
            ],
            ..Default::default()
        };
        assert_eq!(kinds(&two(14.0, 10.0)), ["tight"]);
        assert!(kinds(&two(17.5, 10.0)).is_empty());
        assert!(kinds(&two(14.0, 200.0)).is_empty(), "not in one column");
        let mut card = two(14.0, 10.0);
        card.fills.push(Fill {
            layer: 0,
            seq: 2,
            rect: r(0.0, 22.0, 200.0, 60.0),
            hides: true,
            boxy: true,
            color: Color32::BLACK,
        });
        assert!(kinds(&card).is_empty(), "the next thing, not the next line");
        // a menu open over part of the page: its line and the one behind it
        let mut menu = two(14.0, 10.0);
        menu.texts[0].seq = 5;
        menu.texts[1].seq = 1;
        menu.fills.push(Fill {
            layer: 0,
            seq: 3,
            rect: r(0.0, 0.0, 60.0, 60.0),
            hides: true,
            boxy: true,
            color: Color32::BLACK,
        });
        assert!(!kinds(&menu).contains(&"tight".to_string()), "{:?}", kinds(&menu));
    }

    fn kinds(sc: &Scene) -> Vec<String> {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 1000.0));
        problems(sc, screen, 1.0, 9.0, (&[], &[]), |_| {
            Some(("t".into(), egui::vec2(100.0, 50.0)))
        })
        .iter()
        .map(|p| p["kind"].as_str().unwrap().to_string())
        .collect()
    }

    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1))
    }

    /// D1053: the pill over the clock, and a status word dropped from a chip.
    #[test]
    fn a_box_over_part_of_a_word_and_a_dropped_no_are_flagged() {
        let mut sc = Scene {
            layers: vec![LayerId::background()],
            ..Default::default()
        };
        sc.texts
            .push(text(0, 1, r(100.0, 10.0, 160.0, 22.0), "1:01 / 4:05"));
        let pill = |seq, rect| Fill {
            layer: 0,
            seq,
            rect,
            hides: true,
            boxy: true,
            color: Color32::BLACK,
        };
        sc.fills.push(pill(2, r(40.0, 6.0, 126.0, 24.0)));
        assert_eq!(kinds(&sc), ["sliced"]);
        // wholly under it, or painted before the words: not a slice
        sc.fills[0] = pill(2, r(90.0, 6.0, 170.0, 24.0));
        assert!(kinds(&sc).is_empty());
        sc.fills[0] = pill(0, r(40.0, 6.0, 126.0, 24.0));
        assert!(kinds(&sc).is_empty());
        // a key on a menu opened over the words: the menu's, not a slice
        sc.fills[0] = pill(2, r(30.0, 0.0, 130.0, 200.0));
        sc.fills.push(pill(3, r(40.0, 6.0, 126.0, 24.0)));
        assert!(kinds(&sc).is_empty(), "{:?}", kinds(&sc));
        sc.fills.truncate(1);
        assert!(drops_the_status("input", "no guitar input \u{b7} not judged"));
        assert!(!drops_the_status("no input", "no guitar input \u{b7} not judged"));
        assert!(!drops_the_status("PC slept", "paused: the PC slept"));
        // and such a form, marked by the control that shows it, is in the report
        sc.fills.clear();
        sc.marks
            .push((Mark::Lost, r(0.0, 40.0, 60.0, 52.0), "input".into()));
        assert_eq!(kinds(&sc), ["meaning"]);
    }

    #[test]
    fn overlapping_texts_flagged_unless_hidden_or_a_shadow() {
        let mut sc = Scene {
            layers: vec![LayerId::background()],
            ..Default::default()
        };
        sc.texts.push(text(0, 1, r(10.0, 10.0, 110.0, 30.0), "Play"));
        sc.texts.push(text(0, 3, r(60.0, 15.0, 160.0, 35.0), "Library"));
        assert_eq!(kinds(&sc), ["overlap"]);
        // an opaque card between them hides the first
        sc.fills.push(Fill {
            layer: 0,
            seq: 2,
            rect: r(0.0, 0.0, 200.0, 50.0),
            hides: true,
            boxy: true,
            color: Color32::BLACK,
        });
        assert!(kinds(&sc).is_empty());
        // a shadow: the same words a point off
        let mut sc2 = Scene {
            layers: vec![LayerId::background()],
            ..Default::default()
        };
        sc2.texts.push(text(0, 1, r(10.0, 10.0, 110.0, 30.0), "Play"));
        sc2.texts.push(text(0, 2, r(11.0, 11.0, 111.0, 31.0), "Play"));
        assert!(kinds(&sc2).is_empty());
        // a text half under a card that meets a word on the card only in its hidden half (P54.35)
        let mut sc3 = Scene {
            layers: vec![LayerId::background()],
            ..Default::default()
        };
        sc3.texts
            .push(text(0, 1, r(400.0, 10.0, 650.0, 22.0), "a row behind, 2"));
        sc3.fills.push(Fill {
            layer: 0,
            seq: 2,
            rect: r(0.0, 0.0, 500.0, 300.0),
            hides: true,
            boxy: true,
            color: Color32::BLACK,
        });
        sc3.texts
            .push(text(0, 3, r(20.0, 10.0, 400.0, 22.0), "words on the card"));
        assert!(kinds(&sc3).is_empty(), "{:?}", kinds(&sc3));
        // (the same two meeting outside the card are still said; a wash, so the second isn't a spill off it)
        sc3.fills[0].rect = r(0.0, 0.0, 300.0, 300.0);
        sc3.fills[0].boxy = false;
        assert_eq!(kinds(&sc3), ["overlap"]);
    }

    /// P57.29: a card painted after the footer's Finish, over it: buried; the key's own face, or a card painted
    /// before it (the page it sits on), isn't.
    /// P61: a dial's ticks are part of its box: a heading on them is an overlap; its value in the gap under the
    /// knob isn't.
    #[test]
    fn words_on_a_dials_ticks_are_an_overlap() {
        let mut sc = Scene {
            layers: vec![LayerId::background()],
            ..Default::default()
        };
        sc.dials.push((0, 1, pos2(100.0, 100.0), (33.0, 41.0)));
        let at = |x: f32, y: f32, w: f32| Rect::from_min_size(pos2(x, y), egui::vec2(w, 12.0));
        sc.texts.push(text(0, 2, at(60.0, 55.0, 80.0), "Power master"));
        sc.texts.push(text(0, 3, at(88.0, 134.0, 24.0), "5.0"));
        sc.texts.push(text(0, 4, at(60.0, 40.0, 80.0), "Clear of it"));
        let screen = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(400.0, 300.0));
        let got = problems(&sc, screen, 1.0, 7.0, (&[], &[]), |_| None);
        let on: Vec<&str> = got
            .iter()
            .filter(|p| p["other"] == "a dial's ticks")
            .filter_map(|p| p["text"].as_str())
            .collect();
        assert_eq!(on, ["Power master"], "{got:?}");
    }

    #[test]
    fn a_button_under_a_later_panel_is_buried() {
        let fill = |seq: usize, rect: Rect| Fill {
            layer: 0,
            seq,
            rect,
            hides: true,
            boxy: true,
            color: Color32::BLACK,
        };
        let mut sc = Scene {
            layers: vec![LayerId::background()],
            ..Default::default()
        };
        let key = r(800.0, 900.0, 900.0, 940.0);
        sc.controls.push((0, 5, key, "Finish".into()));
        // the page under it, then its own face
        sc.fills.push(fill(1, r(0.0, 0.0, 1000.0, 1000.0)));
        sc.fills.push(fill(5, key));
        assert!(kinds(&sc).is_empty(), "{:?}", kinds(&sc));
        // YOUR SETTINGS drawn after it, down over the footer
        sc.fills.push(fill(9, r(300.0, 700.0, 950.0, 960.0)));
        assert_eq!(kinds(&sc), ["buried"]);
        // the same card ending above the footer: fine
        sc.fills[2].rect = r(300.0, 700.0, 950.0, 880.0);
        assert!(kinds(&sc).is_empty());
        // a card opened on purpose over it (a popover): fine
        sc.fills[2].rect = r(300.0, 700.0, 950.0, 960.0);
        sc.marks
            .push((Mark::Popover, r(300.0, 700.0, 950.0, 960.0), "downloads".into()));
        assert!(kinds(&sc).is_empty());
    }

    /// P61: a line cut at a scrolled view's edge is scrolled out; the same cut elsewhere is still said.
    #[test]
    fn a_line_at_a_scrolled_views_edge_is_not_cut() {
        let mut sc = Scene {
            layers: vec![LayerId::background()],
            ..Default::default()
        };
        let mut t = text(0, 2, r(10.0, 500.0, 54.0, 514.0), "100%");
        t.clip = r(0.0, 486.0, 230.0, 508.0);
        sc.texts.push(t);
        assert_eq!(kinds(&sc), ["cut"]);
        sc.marks
            .push((Mark::ScrollView, r(0.0, 100.0, 230.0, 508.0), String::new()));
        assert!(kinds(&sc).is_empty(), "{:?}", kinds(&sc));
        sc.marks[0].1 = r(0.0, 100.0, 230.0, 560.0);
        assert_eq!(kinds(&sc), ["cut"]);
    }

    /// P54.39a (D573): the three classes round 3 found the checker passing.
    #[test]
    fn touching_labels_empty_chips_and_covered_rows() {
        let mut sc = Scene {
            layers: vec![LayerId::background()],
            ..Default::default()
        };
        // "Script Phase" 1.5 px from "Graphite Echo" on one line: touching (half a pixel let it pass)
        sc.texts
            .push(text(0, 1, r(10.0, 10.0, 110.0, 22.0), "Script Phase"));
        sc.texts
            .push(text(0, 2, r(111.5, 10.0, 220.0, 22.0), "Graphite Echo"));
        assert_eq!(kinds(&sc), ["overlap"]);
        sc.texts[1].ink = r(113.0, 10.0, 220.0, 22.0);
        assert!(kinds(&sc).is_empty(), "3 px apart is fine");
        // a chip that should say its mode, with only an icon: empty; with its words: fine
        sc.marks
            .push((Mark::Label, r(300.0, 100.0, 380.0, 118.0), "loop".into()));
        assert_eq!(kinds(&sc), ["empty"]);
        sc.texts
            .push(text(0, 3, r(308.0, 103.0, 350.0, 115.0), "loop 28-38"));
        assert!(kinds(&sc).is_empty());
        // a dock card over the cursor's row: covered; under it: fine
        sc.marks
            .push((Mark::KeepClear, r(0.0, 400.0, 1000.0, 520.0), "row".into()));
        sc.marks
            .push((Mark::Floating, r(700.0, 500.0, 990.0, 700.0), "score".into()));
        assert_eq!(kinds(&sc), ["covered"]);
        sc.marks[2].1 = r(700.0, 530.0, 990.0, 700.0);
        assert!(kinds(&sc).is_empty());
        // P54.44 (D685): the card's words over a row further on, under its see-through glass: two planes, fine; the
        // same words without the card (painted on the page) overlap
        sc.texts.push(text(0, 10, r(720.0, 600.0, 760.0, 614.0), "8"));
        sc.texts.push(text(0, 12, r(715.0, 598.0, 800.0, 620.0), "8,450"));
        assert_eq!(kinds(&sc), ["overlap"]);
        sc.floats.push((0, 11, r(700.0, 530.0, 990.0, 700.0)));
        assert!(kinds(&sc).is_empty(), "{:?}", kinds(&sc));
        // and its words aren't held to a box of the page under the glass (a toolbar's plate it half covers)
        sc.fills.push(Fill {
            layer: 0,
            seq: 9,
            rect: r(650.0, 596.0, 990.0, 616.0),
            hides: true,
            boxy: true,
            color: Color32::from_rgb(40, 40, 40),
        });
        assert!(kinds(&sc).is_empty(), "{:?}", kinds(&sc));
    }

    /// A picture's own print isn't held to the floor; the parts of it meant to be read are (P61: a unit's added knobs).
    #[test]
    fn small_words_in_a_picture_count_where_they_are_meant_to_be_read() {
        let mut sc = Scene {
            layers: vec![LayerId::background()],
            ..Default::default()
        };
        for x in [10.0, 210.0] {
            let mut t = text(0, 1, r(x, 10.0, x + 40.0, 20.0), "ADDED");
            t.px = 6.0;
            sc.texts.push(t);
        }
        let screen = r(0.0, 0.0, 1000.0, 1000.0);
        let art = [r(0.0, 0.0, 400.0, 400.0)];
        let small = |read: &[Rect]| {
            problems(&sc, screen, 1.0, 7.0, (&art, read), |_| None)
                .iter()
                .filter(|p| p["kind"] == "small")
                .count()
        };
        assert_eq!(small(&[]), 0);
        assert_eq!(small(&[r(200.0, 0.0, 300.0, 100.0)]), 1);
    }

    #[test]
    fn cut_spill_small_and_stretched() {
        let mut sc = Scene {
            layers: vec![LayerId::background()],
            ..Default::default()
        };
        let mut t = text(0, 2, r(10.0, 10.0, 110.0, 30.0), "A long label");
        t.clip = r(0.0, 0.0, 80.0, 100.0);
        sc.texts.push(t);
        sc.fills.push(Fill {
            layer: 0,
            seq: 1,
            rect: r(5.0, 5.0, 70.0, 35.0),
            hides: true,
            boxy: true,
            color: Color32::BLACK,
        });
        let k = kinds(&sc);
        assert!(
            k.contains(&"cut".to_string()) && k.contains(&"spill".to_string()),
            "{k:?}"
        );
        let mut sc = Scene {
            layers: vec![LayerId::background()],
            ..Default::default()
        };
        let mut t = text(0, 1, r(10.0, 10.0, 50.0, 20.0), "tiny");
        t.px = 7.0;
        sc.texts.push(t);
        // a 100 x 50 texture drawn 200 x 50: stretched; drawn 200 x 100: fine
        sc.sprites.push(Sprite {
            rect: r(0.0, 100.0, 200.0, 150.0),
            clip: r(0.0, 0.0, 1000.0, 1000.0),
            tex: TextureId::Managed(5),
            src: egui::vec2(1.0, 1.0),
        });
        sc.sprites.push(Sprite {
            rect: r(0.0, 200.0, 200.0, 300.0),
            clip: r(0.0, 0.0, 1000.0, 1000.0),
            tex: TextureId::Managed(6),
            src: egui::vec2(1.0, 1.0),
        });
        assert_eq!(kinds(&sc), ["small", "stretched"]);
    }

    #[test]
    fn short_labels_cut_with_an_ellipsis_are_flagged() {
        assert!(short_cut("Contr…", "Controls"));
        assert!(short_cut("1…", "100"));
        assert!(short_cut("Secti…", "Section"));
        assert!(short_cut("late/ea…", "late/early"));
        assert!(short_cut("Ab…", "Absolutely everything you need to know"));
        assert!(!short_cut("Love in an Eleva…", "Love in an Elevator"));
        assert!(!short_cut("Eb Standard (this s…", "Eb Standard (this song)"));
        let mut sc = Scene {
            layers: vec![LayerId::background()],
            ..Default::default()
        };
        sc.texts.push(text(0, 1, r(10.0, 10.0, 60.0, 30.0), "Contr…"));
        sc.texts
            .push(text(0, 2, r(10.0, 50.0, 60.0, 70.0), "Away From the Sun…"));
        assert!(kinds(&sc).is_empty(), "no cut known: nothing said");
        sc.cuts = vec![
            ("Contr…".into(), "Controls".into()),
            (
                "Away From the Sun…".into(),
                "Away From the Sun (Deluxe Edition)".into(),
            ),
        ];
        assert_eq!(kinds(&sc), ["short"]);
        // a list's name whose whole name is in a tooltip may end in "…" (P54.35)
        sc.tipped = vec!["Contr…".into()];
        assert!(kinds(&sc).is_empty(), "a tipped name is fine");
        // on a sheet that may cut nothing, a long cut is flagged too (R1: the shortcuts sheet's "(turns Au…")
        sc.tipped.clear();
        sc.cuts = vec![(
            "Away From the Sun…".into(),
            "Away From the Sun (Deluxe Edition)".into(),
        )];
        assert!(kinds(&sc).is_empty(), "a long title may be cut");
        sc.marks = vec![(Mark::WholeWords, r(0.0, 0.0, 200.0, 100.0), "whole words".into())];
        assert_eq!(kinds(&sc), ["short"]);
    }
}
