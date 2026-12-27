//! The Shapes tile (P54.30, new in quickRS; D490-D494): the hand shape to hold now and the ones that come next, each
//! drawn as a chord box (a few frets round the shape, the first fret's number at the side, a finger in each dot, open
//! and muted strings marked above, a barre as a bar). Whose shapes, by an `RS | quickRS` switch: RS's own (the chart's
//! hand shapes, `hold::from_chart`) or quickRS's (worked out from the notes, `hold::deduce`, D188). A part with no RS
//! shapes (many CDLC) shows quickRS's, RS greyed with a tip that says why.
//!
//! The shape now: large, named as the shape under a capo (D424, with what it sounds), a bar that runs out until the
//! change; then the next three, smaller, in order with when they come. A shape played again straight after itself is
//! one entry (`steps`); arpeggio shapes say so. A short tile column folds the next ones to a line of names first.
//! Worked out once a part, and only while the tile is open (D188: hidden tiles do no work).

use eframe::egui;
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use qrs_analysis::hold::{self, Hold};
use qrs_formats::model::HandShape;
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::tip::Tip;
use qrs_ui::units::{pixels, px};
use qrs_ui::widgets::{self, Segmented, interact};

use super::PlayerView;
use super::tiles::CLOSE_SLOT;
use crate::state::AppState;

/// The tile's key in config.json's "tiles".
pub const KEY: &str = "shapes";
/// Whose shapes the tile shows: "rs" (the default, when the part has them) or "quickrs".
pub const SOURCE: &str = "shapes_tile_source";
/// The next shapes shown after the one now.
pub const UPCOMING: usize = 3;
/// A shape starts this early (the hand gets there just before the note), and a gap shorter than this between two
/// holds of one shape keeps it held (a repeated chord is one entry).
const LEAD: f64 = 0.05;
const KEEP: f64 = 1.5;
/// P54.30's key for the full-screen panel folded (one for both full screens, D495); since P54.33 the dock keeps
/// `tab_full_shapes` / `hw_full_shapes` and [`migrate_panel_key`] carries this one over.
pub const OLD_PANEL_FOLDED: &str = "shapes_panel_folded";
/// The full-screen panel's width.
const PANEL_W: f32 = 330.0;
/// The large box's row.
const MAIN_H: f32 = 92.0;
/// The large box's width.
const BIG_W: f32 = 100.0;
/// Below this tile-column height the next shapes fold to a line of names (D492): only where the whole tile (244) hardly
/// fits. It was 470, which layout A's shorter column (P54.37) is under at every usual window, so the boxes never showed
/// (D703).
const COMPACT_BELOW: f32 = 280.0;

/// The tile's (and the panel's) height: the next shapes as boxes, or as a line of names (`compact`).
pub fn body_h(compact: bool) -> f32 {
    let next_h = if compact { 20.0 } else { 86.0 };
    px(12.0 + 24.0 + 8.0 + MAIN_H + 10.0 + next_h + 12.0)
}

/// The full-screen Shapes panel's size in the dock (P54.30, D495; P54.33): the tile's compact body, 330 pt wide.
pub fn shapes_panel_size() -> egui::Vec2 {
    vec2(px(PANEL_W), body_h(true))
}

/// Carries P54.30's `shapes_panel_folded` over to the dock's keys (P54.33, D540): folded there is folded on both full
/// screens, unless a page already has its own key. Removes the old key; true when the config changed.
pub fn migrate_panel_key(cfg: &mut qrs_library::Config) -> bool {
    let Some(old) = cfg.remove(OLD_PANEL_FOLDED) else {
        return false;
    };
    let open = !old.as_bool().unwrap_or(false);
    for page in [super::dock::Page::Tab, super::dock::Page::Highway] {
        if cfg.get(&super::dock::open_key(page, KEY)).is_none() {
            super::dock::set_open(cfg, page, KEY, open);
        }
    }
    true
}

/// Whose shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Rs,
    Ours,
}

impl Source {
    /// The one shown: the saved choice, but quickRS's when the part has no RS shapes.
    pub fn pick(cfg: &qrs_library::Config, has_rs: bool) -> Source {
        if has_rs && cfg.str(SOURCE, "rs") != "quickrs" {
            Source::Rs
        } else {
            Source::Ours
        }
    }
}

/// A run of holds of one shape, one after another (repeats collapsed): when it starts and ends, the first hold of
/// the run and how many there are.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub start: f64,
    pub end: f64,
    pub first: usize,
    pub count: usize,
}

/// The same shape: the same frets and fingers; for a position (nothing held), the same box.
fn same(a: &Hold, b: &Hold) -> bool {
    if a.is_position() || b.is_position() {
        a.is_position() && b.is_position() && a.pos == b.pos
    } else {
        a.frets == b.frets && a.fingers == b.fingers
    }
}

/// The holds as steps: a hold that repeats the one before, with the hand kept there (a gap under `KEEP`), joins it.
pub fn steps(holds: &[Hold]) -> Vec<Step> {
    let mut out: Vec<Step> = Vec::new();
    for (i, h) in holds.iter().enumerate() {
        if let Some(last) = out.last_mut()
            && same(&holds[last.first], h)
            && h.start - last.end < KEEP
        {
            last.end = last.end.max(h.end);
            last.count += 1;
            continue;
        }
        out.push(Step {
            start: h.start,
            end: h.end,
            first: i,
            count: 1,
        });
    }
    out
}

/// At time `t`: the step held now (if any) and the next `n` after it (or after `t` when nothing's held).
pub fn at(steps: &[Step], t: f64, n: usize) -> (Option<usize>, Vec<usize>) {
    let k = steps.partition_point(|s| s.start <= t + LEAD);
    let now = k.checked_sub(1).filter(|&i| t < steps[i].end);
    (now, (k..steps.len().min(k + n)).collect())
}

/// "in 1.4 s", "in 12 s", "at 1:05".
pub fn when(dt: f64, at: f64) -> String {
    let dt = dt.max(0.0);
    if dt < 10.0 {
        format!("in {dt:.1} s")
    } else if dt < 60.0 {
        format!("in {} s", dt.round() as i64)
    } else {
        let s = at.max(0.0) as i64;
        format!("at {}:{:02}", s / 60, s % 60)
    }
}

/// What a string shows above the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Top {
    Muted,
    Open,
    Fretted,
}

/// A dot in the box: its string, its row (0 the first fret shown), its finger (-1 none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dot {
    pub string: usize,
    pub row: i32,
    pub finger: i32,
}

/// A shape laid out as a chord box (strings across, low on the left; frets down).
#[derive(Clone, Debug, PartialEq)]
pub struct BoxGeom {
    pub strings: usize,
    /// The first fret shown as the app numbers it (from the capo when frets count from it, D424).
    pub label: i32,
    /// Frets shown (at least four).
    pub rows: i32,
    /// The top line is the nut, or the capo when there is one (the shape sits right against it).
    pub nut: bool,
    pub capo: bool,
    pub top: Vec<Top>,
    pub dots: Vec<Dot>,
    /// One finger across several strings: (row, finger, lowest string, highest string).
    pub barre: Option<(i32, i32, usize, usize)>,
    /// The riff's notes played round the shape (rings), when asked for.
    pub around: Vec<Dot>,
}

/// The fewest frets a box shows, and the most.
const MIN_ROWS: i32 = 4;
const MAX_ROWS: i32 = 6;

/// A hold as a chord box, on a neck of `n` strings with a capo on `capo` (0 none); `from_capo`: frets numbered from
/// the capo (D424). The box starts at the nut (the capo) when the shape fits in four frets from it, else at the lowest
/// fret held; a position (nothing held) shows its four frets.
pub fn geom(h: &Hold, n: usize, capo: i32, from_capo: bool, around: bool) -> BoxGeom {
    let capo = capo.max(0);
    let n = n.max(2);
    let fret = |s: usize| h.frets.get(s).copied().unwrap_or(-1);
    let held: Vec<i32> = (0..n).map(fret).filter(|&f| f > 0).collect();
    let (lo, hi) = match (held.iter().min(), held.iter().max()) {
        (Some(&lo), Some(&hi)) => (lo, hi),
        _ => (h.pos.max(capo + 1), h.pos.max(capo + 1) + hold::BOX),
    };
    let first = capo + 1;
    let start = if hi - first < MIN_ROWS { first } else { lo };
    let rows = (hi - start + 1).clamp(MIN_ROWS, MAX_ROWS);
    let in_box = |f: i32| f >= start && f < start + rows;
    let top = (0..n)
        .map(|s| match fret(s) {
            f if f < 0 => Top::Muted,
            0 => Top::Open,
            _ => Top::Fretted,
        })
        .collect();
    let dots = (0..n)
        .filter(|&s| fret(s) > 0 && in_box(fret(s)))
        .map(|s| Dot {
            string: s,
            row: fret(s) - start,
            finger: h.fingers.get(s).copied().unwrap_or(-1),
        })
        .collect();
    let barre = h
        .barre()
        .filter(|b| in_box(b.0) && b.3 < n)
        .map(|(f, g, a, b)| (f - start, g, a, b));
    let mut ring: Vec<Dot> = Vec::new();
    if around {
        for p in h.around() {
            let d = Dot {
                string: p.string,
                row: p.fret - start,
                finger: p.finger,
            };
            if p.fret > 0
                && p.string < n
                && in_box(p.fret)
                && !ring.iter().any(|r| r.string == d.string && r.row == d.row)
            {
                ring.push(d);
            }
        }
    }
    BoxGeom {
        strings: n,
        label: if from_capo && capo > 0 {
            start - capo
        } else {
            start
        },
        rows,
        nut: start == first,
        capo: capo > 0 && start == first,
        top,
        dots,
        barre,
        around: ring,
    }
}

/// A chart's hand shape as this tile's chord box (P54.39b, D583: the Note & chord tile drew its own from the nut
/// under a capo, so one screen drew one shape two ways): `n` strings, the chart's capo.
pub fn draw_hand_box(p: &egui::Painter, rect: Rect, sh: &HandShape, n: usize, capo: i32) {
    let h = Hold {
        start: sh.start,
        end: sh.end,
        name: sh.name.clone(),
        frets: sh.frets.clone(),
        fingers: sh.fingers.clone(),
        pos: sh.frets.iter().copied().filter(|&f| f > 0).min().unwrap_or(1),
        arpeggio: sh.arpeggio,
        notes: Vec::new(),
    };
    draw_box(
        p,
        rect,
        &geom(&h, n, capo, super::from_capo(), false),
        false,
        false,
    );
}

/// A hold as the chord tile's hand shape, to be named the way the chord tile names it (P54.9, D424).
fn as_shape(h: &Hold) -> HandShape {
    HandShape {
        start: h.start,
        end: h.end,
        name: h.name.clone(),
        frets: h.frets.clone(),
        fingers: h.fingers.clone(),
        arpeggio: h.arpeggio,
    }
}

/// The holds of the open part, worked out once a part (only while the tile is open).
#[derive(Default)]
pub struct ShapesTile {
    of: Option<u64>,
    rs: Vec<Hold>,
    ours: Vec<Hold>,
    rs_steps: Vec<Step>,
    ours_steps: Vec<Step>,
    /// The longest names the folded pill can show in this part, and the part and source they're of (D1096).
    pub(super) longest: Vec<String>,
    longest_of: Option<(u64, Source)>,
    /// Screenshot mode: the part as if its chart had no hand shapes.
    no_rs: bool,
}

impl ShapesTile {
    /// Screenshot mode: the part shown as if its chart had no hand shapes (`no_rs`) or as it is.
    #[cfg(feature = "shots")]
    pub fn stage(&mut self, no_rs: bool) {
        self.no_rs = no_rs;
        self.of = None;
        self.longest_of = None;
    }

    fn update(&mut self, chart: &super::Chart) {
        if self.of == Some(chart.id) {
            return;
        }
        self.of = Some(chart.id);
        self.rs = if self.no_rs {
            Vec::new()
        } else {
            hold::from_chart(&chart.arr)
        };
        self.ours = hold::deduce(&chart.arr);
        self.rs_steps = steps(&self.rs);
        self.ours_steps = steps(&self.ours);
    }

    fn of(&self, s: Source) -> (&[Hold], &[Step]) {
        match s {
            Source::Rs => (&self.rs, &self.rs_steps),
            Source::Ours => (&self.ours, &self.ours_steps),
        }
    }
}

/// Draw a chord box in `rect` (the marks above and the fret number at the side inside it). `strong`: the shape now
/// (accent dots), else a quieter one. `fingers`: the finger in each dot, where it's large enough to read.
fn draw_box(p: &egui::Painter, rect: Rect, g: &BoxGeom, strong: bool, fingers: bool) {
    let th = t();
    let big = rect.height() >= px(80.0);
    let mark_h = if big { px(14.0) } else { px(11.0) };
    // (the first fret's number at the side gets the room it needs at this text size, P54.36)
    let label_st = Style::new(if big { 11.0 } else { 9.0 }, 700, th.caption);
    let labelled = !g.nut || g.label > 1;
    let side = if big { px(18.0) } else { px(16.0) };
    let side = if labelled {
        side.max(text::width(p.ctx(), &g.label.to_string(), label_st) + px(8.0))
    } else {
        side
    };
    let top = rect.min.y + mark_h;
    let left = rect.min.x + side;
    let gw = rect.max.x - px(4.0) - left;
    let gh = rect.max.y - px(2.0) - top;
    let n = g.strings;
    let dx = gw / (n - 1) as f32;
    let dy = gh / g.rows as f32;
    let thin = pixels(1.0);
    let line = if strong { th.text_3 } else { th.tick };
    for s in 0..n {
        let x = left + s as f32 * dx;
        p.line_segment([pos2(x, top), pos2(x, top + gh)], Stroke::new(thin, line));
    }
    for r in 0..=g.rows {
        let y = top + r as f32 * dy;
        p.line_segment([pos2(left, y), pos2(left + gw, y)], Stroke::new(thin, line));
    }
    if g.nut {
        // the nut, or the capo the shape sits against (a capo's a wider bar, past the strings)
        let (w, c, out) = if g.capo {
            (px(4.0), th.caption, px(3.0))
        } else {
            (px(3.0), th.text_2, 0.0)
        };
        p.rect_filled(
            Rect::from_min_max(pos2(left - out, top - w), pos2(left + gw + out, top)),
            1.0,
            c,
        );
    }
    if labelled {
        text::draw(
            p,
            &g.label.to_string(),
            pos2(left - px(5.0), top + dy / 2.0),
            Align2::RIGHT_CENTER,
            label_st,
            None,
        );
    }
    for (s, m) in g.top.iter().enumerate() {
        let x = left + s as f32 * dx;
        let y = top - px(3.0) - if g.nut { px(3.0) } else { 0.0 };
        match m {
            // (drawn, not typed: two muted strings side by side ran their marks into each other at the text floor, R3)
            Top::Muted => {
                let arm = (dx / 2.0 - px(1.5)).min(if big { px(3.5) } else { px(3.0) });
                let c = pos2(x, y - arm - px(1.0));
                for d in [vec2(arm, arm), vec2(arm, -arm)] {
                    p.line_segment([c - d, c + d], Stroke::new(pixels(1.5), th.caption));
                }
            }
            Top::Open => {
                let r = if big { px(3.5) } else { px(2.5) };
                p.circle_stroke(pos2(x, y - r - px(1.0)), r, Stroke::new(pixels(1.5), th.text_2));
            }
            Top::Fretted => {}
        }
    }
    let r = (dx.min(dy) * 0.42).max(pixels(3.0));
    let fill = if strong { th.accent } else { th.text_2 };
    let y_of = |row: i32| top + (row as f32 + 0.5) * dy;
    for d in &g.around {
        p.circle_stroke(
            pos2(left + d.string as f32 * dx, y_of(d.row)),
            r * 0.8,
            Stroke::new(pixels(1.5), th.caption),
        );
    }
    if let Some((row, _, a, b)) = g.barre {
        let y = y_of(row);
        paint::pill(
            p,
            Rect::from_min_max(
                pos2(left + a as f32 * dx - r, y - r),
                pos2(left + b as f32 * dx + r, y + r),
            ),
            fill,
        );
    }
    let numbers = fingers && r >= px(5.5);
    for d in &g.dots {
        let c = pos2(left + d.string as f32 * dx, y_of(d.row));
        paint::dot(p, c, r, fill);
        if numbers && (0..=4).contains(&d.finger) {
            text::draw(
                p,
                if d.finger == 0 {
                    "T".into()
                } else {
                    d.finger.to_string()
                }
                .as_str(),
                c,
                Align2::CENTER_CENTER,
                Style::new(9.0, 800, th.base),
                None,
            );
        }
    }
}

impl PlayerView {
    /// A hold's name as the chord tile would show it (D424: the shape under a capo), else "Position 5" / "Shape".
    fn hold_name(&self, h: &Hold) -> String {
        // (one string held is a note, not a chord: no chord name for it)
        if h.is_position() || h.frets.iter().filter(|&&f| f >= 0).count() == 1 {
            return format!("Position {}", super::shown_fret(self.chart.arr.capo, h.pos));
        }
        let n = self.shape_name(&as_shape(h));
        if n.is_empty() { "Shape".into() } else { n }
    }

    /// The Shapes tile (P54.30). Returns its bottom.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_shapes_tile(
        &mut self,
        ui: &Ui,
        st: &mut AppState,
        x: f32,
        y: f32,
        w: f32,
        now: f64,
        lifting: bool,
    ) -> f32 {
        let compact = ui.clip_rect().height() < px(COMPACT_BELOW);
        let card = Rect::from_min_size(pos2(x, y), vec2(w, body_h(compact)));
        super::tiles::tile_card(ui.painter(), card, lifting);
        self.draw_shapes_body(ui, st, card, now, compact, "shapes-src");
        card.max.y
    }

    /// Before the full screen's dock is laid out (P54.33): carries the old fold key over, works out the part's shapes
    /// and the folded pill's words (the shape now, or "next Em7"; nothing in ear mode).
    pub(super) fn prepare_shapes_panel(&mut self, st: &mut AppState) {
        if migrate_panel_key(&mut st.config) {
            st.save_config();
        }
        if self.ear {
            self.shapes_pill.clear();
            self.shapes.longest.clear();
            self.shapes.longest_of = None;
            return;
        }
        self.shapes.update(&self.chart);
        let src = Source::pick(&st.config, !self.shapes.rs.is_empty());
        let (holds, stp) = self.shapes.of(src);
        let pill = match at(stp, self.now(), 1) {
            (Some(i), _) => self.hold_name(&holds[stp[i].first]),
            (None, next) => next
                .first()
                .map(|&i| format!("next {}", self.hold_name(&holds[stp[i].first])))
                .unwrap_or_default(),
        };
        self.shapes_pill = pill;
        // (the pill's width: every name the part has, the few with the most letters measured, D1096)
        let of = Some((self.chart.id, src));
        if self.shapes.longest_of != of {
            let mut names: Vec<String> = stp.iter().map(|s| self.hold_name(&holds[s.first])).collect();
            names.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()).then_with(|| a.cmp(b)));
            names.dedup();
            names.truncate(6);
            self.shapes.longest = names.iter().map(|n| format!("next {n}")).collect();
            self.shapes.longest_of = of;
        }
    }

    /// The Shapes panel in the full screen's dock (P54.30, D495; P54.33): the tile's body at its compact size on a
    /// tile card at the top of `r` (the dock draws the plate, folds it and opens it). Returns the height used.
    pub(super) fn draw_shapes_panel(&mut self, ui: &Ui, st: &mut AppState, r: Rect) -> f32 {
        let card = Rect::from_min_size(r.min, vec2(r.width(), body_h(true)));
        super::tiles::tile_card(ui.painter(), card, false);
        let now = self.now();
        self.draw_shapes_body(ui, st, card, now, true, "shapes-src-panel");
        card.height()
    }

    /// The tile's insides in `card` (the tile's card or the panel's plate): the header with RS | quickRS, the shape
    /// now as a large box, and the next ones (a line of names when `compact`).
    fn draw_shapes_body(
        &mut self,
        ui: &Ui,
        st: &mut AppState,
        card: Rect,
        now: f64,
        compact: bool,
        id: &'static str,
    ) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let (pad_x, pad_y) = (px(16.0), px(12.0));
        let main_h = px(MAIN_H);
        let (lx, tw) = (card.min.x + pad_x, card.width() - 2.0 * pad_x);
        let hy = card.min.y + pad_y + px(12.0);
        if !self.ear {
            self.shapes.update(&self.chart);
        }
        let has_rs = !self.shapes.rs.is_empty();
        let src = Source::pick(&st.config, has_rs);
        // the switch: RS | quickRS, its thumb sliding (RS greyed when the part has none)
        let labels = ["RS", "quickRS"];
        let seg = Segmented {
            size: 11.0,
            r: 12.0,
            inner_r: 9.0,
            pad: 3.0,
            gap: 2.0,
            ..Segmented::new(&labels, Some(if src == Source::Rs { 0 } else { 1 }))
        };
        let need: f32 = widgets::segment_widths(&ctx, &labels, 11.0, 3.0)
            .iter()
            .sum::<f32>()
            + px(8.0);
        let sw = need.min(tw * 0.55);
        let sr = Rect::from_min_size(
            pos2(card.max.x - px(CLOSE_SLOT) - sw, hy - px(12.0)),
            vec2(sw, px(24.0)),
        );
        // (on the play column's tile the switch shows under the pointer only, P57.19; the dock's panel keeps it)
        let show = id != "shapes-src"
            || ctx
                .pointer_hover_pos()
                .is_some_and(|m| card.contains(m) && ui.clip_rect().contains(m));
        let (rects, hit) = if show {
            let seg = widgets::fit_segmented(&ctx, sw, seg, None);
            widgets::segmented(ui, sr, id, &seg)
        } else {
            (Vec::new(), None)
        };
        if !has_rs && let Some(r0) = rects.first() {
            p.rect_filled(r0.expand(px(1.0)), px(8.0), th.base.gamma_multiply(0.6));
            if interact(ui, *r0, (id, "rs-tip"), Sense::hover()).hovered() {
                self.tip = Some((
                    Tip::new("No RS shapes in this part")
                        .note("Its chart has no hand shapes: quickRS works them out from the notes"),
                    pos2(r0.center().x, r0.min.y - px(6.0)),
                    Align2::CENTER_BOTTOM,
                ));
            }
        }
        match hit {
            Some(0) if has_rs && src != Source::Rs => {
                st.config.set(SOURCE, "rs");
                st.save_config();
            }
            Some(1) if src != Source::Ours => {
                st.config.set(SOURCE, "quickrs");
                st.save_config();
            }
            _ => {}
        }
        // (the switch's room is the heading's while it doesn't show: "NEXT  ·  IN 0.7 S" was cut to "0.7 S", D1088)
        let title_w = if show { sr.min.x } else { sr.max.x } - lx - px(10.0);
        let main_y = card.min.y + pad_y + px(24.0) + px(8.0);
        let next_y = main_y + main_h + px(10.0);
        let caps = |s: &str, pos: Pos2, color: Color32, anchor: Align2, max_w: Option<f32>| {
            text::caps(&p, s, pos, 12.0, color, anchor, max_w)
        };
        let quiet = |s: &str, pos: Pos2, size: f32, color: Color32, anchor: Align2, max_w: f32| {
            text::draw(&p, s, pos, anchor, Style::new(size, 600, color), Some(max_w))
        };
        if self.ear {
            caps(
                "SHAPES",
                pos2(lx, hy),
                th.caption,
                Align2::LEFT_CENTER,
                Some(title_w),
            );
            quiet(
                "shapes hidden  \u{b7}  H shows them",
                pos2(lx, main_y + main_h / 2.0),
                13.0,
                th.caption,
                Align2::LEFT_CENTER,
                tw,
            );
            return;
        }
        let capo = self.chart.arr.capo;
        let from_capo = super::from_capo();
        let n = self.chart.n_strings;
        let (holds, stp) = self.shapes.of(src);
        let (cur, next) = at(stp, now, UPCOMING + 1);
        // the big box: the shape now, else the next one coming
        let (big, upcoming): (Option<usize>, Vec<usize>) = match cur {
            Some(i) => (Some(i), next.into_iter().take(UPCOMING).collect()),
            None => (
                next.first().copied(),
                next.into_iter().skip(1).take(UPCOMING).collect(),
            ),
        };
        let Some(bi) = big else {
            caps(
                "SHAPES",
                pos2(lx, hy),
                th.caption,
                Align2::LEFT_CENTER,
                Some(title_w),
            );
            let msg = if holds.is_empty() {
                "No shapes in this part"
            } else {
                "No more shapes in this part"
            };
            quiet(
                msg,
                pos2(lx, main_y + main_h / 2.0),
                14.0,
                th.caption,
                Align2::LEFT_CENTER,
                tw,
            );
            return;
        };
        let bs = &stp[bi];
        let bh = &holds[bs.first];
        let on = cur == Some(bi);
        // (a narrow header drops whole words: "NEXT  ·  IN 0.7 S", "NEXT  ·  0.7 S", P54.36)
        let head_col = if on { th.caption } else { th.accent_ink };
        let forms = if on {
            super::tiles::head_forms(&["SHAPE"], "NOW")
        } else {
            super::tiles::head_forms(
                &["NEXT SHAPE", "NEXT"],
                &when(bs.start - now, bs.start).to_uppercase(),
            )
        };
        let head = text::first_fit(
            &ctx,
            &forms.iter().map(String::as_str).collect::<Vec<_>>(),
            Style::caps(12.0, head_col),
            title_w,
        );
        caps(&head, pos2(lx, hy), head_col, Align2::LEFT_CENTER, Some(title_w));
        let bx = Rect::from_min_size(pos2(lx, main_y), vec2(px(BIG_W), main_h));
        // (the next shape with its fingers and the riff's notes too, only quieter: that's when the hand needs them, D703)
        draw_box(&p, bx, &geom(bh, n, capo, from_capo, true), on, true);
        let tx = bx.max.x + px(14.0);
        let tww = card.max.x - pad_x - tx;
        let name = self.hold_name(bh);
        // (a long name gets smaller, then two lines, never cut, P54.36)
        let name_st = Style::new(26.0, 800, if on { th.accent_ink } else { th.text_2 });
        let (size, lines) = super::tiles::name_lines(&ctx, &name, name_st, tww, 18.0, 14.0);
        let name_st = Style { size, ..name_st };
        let lh = text::line_height(&ctx, name_st);
        let mut nr = Rect::from_min_size(pos2(tx, main_y + px(4.0)), vec2(0.0, 0.0));
        for (k, l) in lines.iter().enumerate() {
            nr = nr.union(text::draw(
                &p,
                l,
                pos2(tx, main_y + px(4.0) + k as f32 * lh),
                Align2::LEFT_TOP,
                name_st,
                Some(tww),
            ));
        }
        // what it is: what it sounds under a capo, an arpeggio, a riff played round it, how many times
        let mut bits: Vec<String> = Vec::new();
        if let Some(s) = self.shape_sounding(&as_shape(bh)) {
            bits.push(format!("sounds {s}"));
        }
        if bh.arpeggio {
            bits.push("arpeggio".into());
        } else if bh.around().next().is_some() {
            bits.push("riff round it".into());
        }
        if bs.count > 1 {
            bits.push(format!("\u{d7}{}", bs.count));
        }
        if capo > 0 && from_capo && bits.is_empty() {
            bits.push(format!("capo {capo}"));
        }
        // the countdown to the change: a bar that runs out, and when
        let bar = Rect::from_min_size(pos2(tx, main_y + main_h - px(8.0)), vec2(tww, px(5.0)));
        // (what it is, by whole items, where it clears the countdown's words under it)
        let bits_st = Style::new(12.0, 600, th.text_2);
        let bits_lh = text::line_height(&ctx, bits_st);
        let words_top = bar.min.y - px(5.0) - text::line_height(&ctx, Style::new(12.0, 600, th.caption));
        if nr.max.y + px(4.0) + bits_lh <= words_top + 1e-3 {
            let joined = whole_items(&ctx, &bits, bits_st, tww);
            quiet(
                &joined,
                pos2(tx, nr.max.y + px(4.0)),
                12.0,
                th.text_2,
                Align2::LEFT_TOP,
                tww,
            );
        }
        let follow = stp.get(bi + 1);
        let (left_s, words) = if on {
            match follow {
                Some(f) if f.start - bs.end < KEEP => {
                    (f.start - now, format!("change {}", when(f.start - now, f.start)))
                }
                _ => (bs.end - now, format!("let go {}", when(bs.end - now, bs.end))),
            }
        } else {
            // (when, as the change is said: "get ready" with 0.2 s to go came too late to read, round 3)
            (
                bs.start - now,
                format!("starts {}", when(bs.start - now, bs.start)),
            )
        };
        quiet(
            &words,
            pos2(tx, bar.min.y - px(5.0)),
            12.0,
            th.caption,
            Align2::LEFT_BOTTOM,
            tww,
        );
        paint::inset(&p, bar, Some(3.0), 1.0, Fill::Base);
        let span = if on {
            (follow
                .map(|f| f.start)
                .filter(|&s| s - bs.end < KEEP)
                .unwrap_or(bs.end)
                - bs.start)
                .max(0.01)
        } else {
            left_s.max(0.01)
        };
        let frac = if on {
            (left_s / span).clamp(0.0, 1.0) as f32
        } else {
            1.0
        };
        if frac > 0.0 {
            paint::pill(
                &p,
                Rect::from_min_size(
                    bar.min,
                    vec2((bar.width() * frac).max(bar.height()), bar.height()),
                ),
                if on { th.accent } else { th.tick },
            );
        }
        // then: the next shapes, smaller, in order with when they come
        if upcoming.is_empty() {
            quiet(
                "last shape of the part",
                pos2(lx, next_y + px(10.0)),
                12.0,
                th.caption,
                Align2::LEFT_CENTER,
                tw,
            );
            return;
        }
        if compact {
            let line: Vec<String> = upcoming
                .iter()
                .map(|&i| {
                    let s = &stp[i];
                    format!(
                        "{} {}",
                        self.hold_name(&holds[s.first]),
                        when(s.start - now, s.start)
                    )
                })
                .collect();
            let lr = caps(
                "THEN",
                pos2(lx, next_y + px(10.0)),
                th.caption,
                Align2::LEFT_CENTER,
                None,
            );
            let room = card.max.x - pad_x - lr.max.x - px(10.0);
            quiet(
                &whole_items(&ctx, &line, Style::new(12.0, 600, th.text_2), room),
                pos2(lr.max.x + px(10.0), next_y + px(10.0)),
                12.0,
                th.text_2,
                Align2::LEFT_CENTER,
                card.max.x - pad_x - lr.max.x - px(10.0),
            );
            return;
        }
        let slot_w = tw / UPCOMING as f32;
        for (k, &i) in upcoming.iter().enumerate() {
            let s = &stp[i];
            let h = &holds[s.first];
            let sx = lx + k as f32 * slot_w;
            let sb = Rect::from_min_size(
                pos2(sx, next_y),
                vec2((slot_w - px(10.0)).min(px(62.0)), px(52.0)),
            );
            draw_box(&p, sb, &geom(h, n, capo, from_capo, false), false, false);
            let cx = sb.center().x + px(7.0);
            let nm = self.hold_name(h);
            let arp = format!("{nm} arp");
            // (smaller to fit, then without "arp", P54.36)
            let room = slot_w - px(6.0);
            let nm_st = Style::new(12.0, 600, th.text);
            let (shown, size) = [if h.arpeggio { arp.as_str() } else { &nm }, &nm]
                .iter()
                .find_map(|l| text::fit_size(&ctx, l, nm_st, room, 10.0).map(|s| (l.to_string(), s)))
                .unwrap_or((nm.clone(), 10.0));
            quiet(
                &shown,
                pos2(cx, sb.max.y + px(3.0)),
                size,
                th.text,
                Align2::CENTER_TOP,
                room,
            );
            quiet(
                &when(s.start - now, s.start),
                pos2(cx, sb.max.y + px(18.0)),
                10.0,
                th.caption,
                Align2::CENTER_TOP,
                slot_w - px(6.0),
            );
        }
    }
}

/// As many of `items` as fit `max_w` whole, joined by " · " (P54.36): a line of names or facts loses whole items from
/// its end, never letters; the first alone is cut when even it doesn't fit.
pub fn whole_items(ctx: &egui::Context, items: &[String], st: Style, max_w: f32) -> String {
    for k in (1..=items.len()).rev() {
        let line = items[..k].join("  \u{b7}  ");
        if text::width(ctx, &line, st) <= max_w + 1e-3 {
            return line;
        }
    }
    items.first().cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::model::{Arrangement, Note};

    #[test]
    fn a_line_of_names_loses_whole_items() {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let st = Style::new(12.0, 600, Color32::WHITE);
        let items: Vec<String> = ["Em7 in 1.4 s", "G in 2.6 s", "A7sus4 in 3.1 s"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let two = "Em7 in 1.4 s  \u{b7}  G in 2.6 s";
        assert_eq!(whole_items(&ctx, &items, st, 999.0), items.join("  \u{b7}  "));
        let room = text::width(&ctx, two, st) + 1.0;
        assert_eq!(whole_items(&ctx, &items, st, room), two);
        assert_eq!(whole_items(&ctx, &items, st, 1.0), "Em7 in 1.4 s");
        assert_eq!(whole_items(&ctx, &[], st, 99.0), "");
    }

    #[test]
    fn the_old_panel_fold_key_moves_to_the_docks() {
        use super::super::dock::{Page, is_open};
        let mut c = qrs_library::Config::default();
        assert!(!migrate_panel_key(&mut c), "nothing to carry over");
        assert!(
            !is_open(&c, Page::Tab, KEY) && !is_open(&c, Page::Highway, KEY),
            "a pill by default on both (D562, D1116)"
        );
        c.set(OLD_PANEL_FOLDED, true);
        assert!(migrate_panel_key(&mut c));
        assert!(c.get(OLD_PANEL_FOLDED).is_none(), "the old key is removed");
        assert!(!is_open(&c, Page::Tab, KEY) && !is_open(&c, Page::Highway, KEY));
        // a page's own key wins over the old one
        c.set(OLD_PANEL_FOLDED, true);
        c.set("hw_full_shapes", true);
        assert!(migrate_panel_key(&mut c));
        assert!(is_open(&c, Page::Highway, KEY));
        c.set(OLD_PANEL_FOLDED, false);
        c.remove("tab_full_shapes");
        migrate_panel_key(&mut c);
        assert!(is_open(&c, Page::Tab, KEY), "an old open carries over");
    }

    fn hold(start: f64, end: f64, frets: &[i32], fingers: &[i32]) -> Hold {
        let pos = frets.iter().copied().filter(|&f| f > 0).min().unwrap_or(1);
        Hold {
            start,
            end,
            name: String::new(),
            frets: frets.to_vec(),
            fingers: fingers.to_vec(),
            pos,
            arpeggio: false,
            notes: Vec::new(),
        }
    }

    const G: [i32; 6] = [3, 2, 0, 0, 0, 3];
    const G_F: [i32; 6] = [2, 1, -1, -1, -1, 3];
    const C: [i32; 6] = [-1, 3, 2, 0, 1, 0];
    const C_F: [i32; 6] = [-1, 3, 2, -1, 1, -1];

    #[test]
    fn a_shape_played_again_straight_after_is_one_step_a_gap_lets_go() {
        let holds = vec![
            hold(0.0, 1.0, &G, &G_F),
            hold(1.0, 2.0, &G, &G_F),
            hold(2.2, 3.0, &G, &G_F), // (a short gap: still held)
            hold(3.0, 4.0, &C, &C_F),
            hold(8.0, 9.0, &C, &C_F), // (4 s later: the hand let go)
            hold(9.0, 10.0, &G, &G_F),
        ];
        let s = steps(&holds);
        assert_eq!(s.len(), 4);
        assert_eq!((s[0].start, s[0].end, s[0].first, s[0].count), (0.0, 3.0, 0, 3));
        assert_eq!((s[1].first, s[1].count), (3, 1));
        assert_eq!((s[2].first, s[2].count), (4, 1));
        assert_eq!(s[3].first, 5);
        // the same frets with other fingers are another shape
        let other = vec![
            hold(0.0, 1.0, &G, &G_F),
            hold(1.0, 2.0, &G, &[3, 2, -1, -1, -1, 4]),
        ];
        assert_eq!(steps(&other).len(), 2);
    }

    #[test]
    fn now_and_the_next_ones_in_order() {
        let holds = vec![
            hold(0.0, 1.0, &G, &G_F),
            hold(1.0, 2.0, &C, &C_F),
            hold(4.0, 5.0, &G, &G_F),
            hold(5.0, 6.0, &C, &C_F),
            hold(6.0, 7.0, &G, &G_F),
        ];
        let s = steps(&holds);
        assert_eq!(at(&s, 0.5, 3), (Some(0), vec![1, 2, 3]));
        // (just before the change the next one is already up: the hand moves a hair early)
        assert_eq!(at(&s, 0.97, 3).0, Some(1));
        // between shapes: nothing now, the next ones from there
        assert_eq!(at(&s, 3.0, 3), (None, vec![2, 3, 4]));
        assert_eq!(at(&s, 6.5, 3), (Some(4), vec![]));
        assert_eq!(at(&s, 8.0, 3), (None, vec![]));
        assert_eq!(at(&[], 1.0, 3), (None, vec![]));
        assert_eq!(when(1.43, 0.0), "in 1.4 s");
        assert_eq!(when(12.4, 0.0), "in 12 s");
        assert_eq!(when(70.0, 65.0), "at 1:05");
    }

    /// RS's shapes when the part has them and RS is chosen (the default); quickRS's when chosen, or always when the
    /// part has none (the switch's RS greyed).
    #[test]
    fn rs_or_quickrs_and_quickrs_when_the_part_has_no_rs_shapes() {
        let mut cfg = qrs_library::Config::default();
        assert_eq!(Source::pick(&cfg, true), Source::Rs);
        assert_eq!(Source::pick(&cfg, false), Source::Ours);
        cfg.set(SOURCE, "quickrs");
        assert_eq!(Source::pick(&cfg, true), Source::Ours);
        cfg.set(SOURCE, "rs");
        assert_eq!(Source::pick(&cfg, false), Source::Ours);
        // from a part: a chart with hand shapes gives RS's (as charted), one without gives none (quickRS still
        // works its own out from the notes)
        let mut a = Arrangement::new("Rhythm");
        a.notes = (0..8)
            .map(|k| {
                Note::new(
                    k as f64 * 0.25,
                    [0, 1, 5, 1, 0, 1, 5, 1][k],
                    [3, 2, 3, 2, 3, 2, 3, 2][k],
                )
            })
            .collect();
        assert!(hold::from_chart(&a).is_empty());
        assert!(!hold::deduce(&a).is_empty());
        a.handshapes = vec![HandShape {
            start: 0.0,
            end: 2.0,
            name: "G".into(),
            frets: G.to_vec(),
            fingers: G_F.to_vec(),
            arpeggio: true,
        }];
        let rs = hold::from_chart(&a);
        let s = steps(&rs);
        assert_eq!(s.len(), 1);
        assert!(rs[0].arpeggio && rs[0].frets == G);
    }

    #[test]
    fn the_box_sits_on_the_nut_when_the_shape_fits_else_at_its_lowest_fret() {
        let g = geom(&hold(0.0, 1.0, &G, &G_F), 6, 0, true, false);
        assert_eq!((g.label, g.rows, g.nut, g.capo), (1, 4, true, false));
        assert_eq!(g.top[0], Top::Fretted);
        assert_eq!(g.top[2], Top::Open);
        assert_eq!(
            g.dots,
            vec![
                Dot {
                    string: 0,
                    row: 2,
                    finger: 2
                },
                Dot {
                    string: 1,
                    row: 1,
                    finger: 1
                },
                Dot {
                    string: 5,
                    row: 2,
                    finger: 3
                },
            ]
        );
        let c = geom(&hold(0.0, 1.0, &C, &C_F), 6, 0, true, false);
        assert_eq!(c.top[0], Top::Muted);
        assert!(c.barre.is_none());
        // an A-shape barre at the 5th: the box starts at the 5th, the index across five strings
        let a5 = hold(0.0, 1.0, &[-1, 5, 7, 7, 7, 5], &[-1, 1, 2, 3, 4, 1]);
        let g = geom(&a5, 6, 0, true, false);
        assert_eq!((g.label, g.rows, g.nut), (5, 4, false));
        assert_eq!(g.barre, Some((0, 1, 1, 5)));
        // an F barre on the 1st: on the nut, the index across all six
        let f = hold(0.0, 1.0, &[1, 3, 3, 2, 1, 1], &[1, 3, 4, 2, 1, 1]);
        let g = geom(&f, 6, 0, true, false);
        assert_eq!((g.label, g.nut, g.barre), (1, true, Some((0, 1, 0, 5))));
        // a wide stretch shows more frets (up to six)
        let wide = hold(0.0, 1.0, &[5, -1, -1, -1, -1, 10], &[1, -1, -1, -1, -1, 4]);
        assert_eq!(geom(&wide, 6, 0, true, false).rows, 6);
        // a position (a line in a box, nothing held): its four frets, nothing on the strings
        let mut pos = hold(0.0, 1.0, &[-1; 6], &[-1; 6]);
        pos.pos = 7;
        let g = geom(&pos, 6, 0, true, false);
        assert_eq!((g.label, g.rows, g.dots.len()), (7, 4, 0));
        // a bass: four strings
        assert_eq!(
            geom(
                &hold(0.0, 1.0, &[3, -1, -1, -1], &[2, -1, -1, -1]),
                4,
                0,
                true,
                false
            )
            .strings,
            4
        );
    }

    /// D424: under a capo the box starts at the capo and numbers frets from it (a capo-2 G is the G shape); counted
    /// from the nut, the same box shows the capo's real fret.
    #[test]
    fn under_a_capo_the_shape_sits_on_the_capo_numbered_from_it() {
        // RS counts from the nut: a G shape with a capo on 2 is frets 5 4 0 0 0 5
        let g2 = hold(0.0, 1.0, &[5, 4, 0, 0, 0, 5], &G_F);
        let g = geom(&g2, 6, 2, true, false);
        assert_eq!((g.label, g.nut, g.capo, g.rows), (1, true, true, 4));
        assert_eq!(
            g.dots[0],
            Dot {
                string: 0,
                row: 2,
                finger: 2
            }
        );
        assert_eq!(g.top[2], Top::Open);
        let g = geom(&g2, 6, 2, false, false);
        assert_eq!((g.label, g.nut, g.capo), (3, true, true));
        assert_eq!(g.dots[0].row, 2);
        // a shape well above the capo: no capo bar, numbered from it
        let high = hold(0.0, 1.0, &[-1, 9, 11, 11, 11, 9], &[-1, 1, 2, 3, 4, 1]);
        let g = geom(&high, 6, 2, true, false);
        assert_eq!((g.label, g.nut, g.capo), (7, false, false));
        assert_eq!(geom(&high, 6, 2, false, false).label, 9);
    }

    #[test]
    fn the_riffs_notes_round_the_shape_are_rings_in_the_box() {
        let mut h = hold(0.0, 2.0, &[-1, 3, 2, 0, 1, 0], &C_F);
        for (t, s, f, g) in [
            (0.0, 1, 3, 3),
            (0.5, 3, 2, 2),
            (1.0, 3, 2, 2),
            (1.5, 4, 1, 1),
            (1.7, 0, 9, 4),
        ] {
            h.notes.push(hold::Played {
                time: t,
                string: s,
                fret: f,
                finger: g,
            });
        }
        let g = geom(&h, 6, 0, true, true);
        // (the D string's 2nd, once; the low E's 9th is out of the box)
        assert_eq!(
            g.around,
            vec![Dot {
                string: 3,
                row: 1,
                finger: 2
            }]
        );
        assert!(geom(&h, 6, 0, true, false).around.is_empty());
    }
}
