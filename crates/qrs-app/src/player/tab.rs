//! Page tab view (like Songsterr; port of rsplay/tabview.py): the whole chart as rows of tab measures on one dark
//! screen, the current bar a lighter band on it, a glowing accent cursor moving through that bar (the notes under it
//! lit), rhythm notation under the staff, a page that scrolls to keep the cursor in view, and selections (a drag
//! across the page, P54.18; Ctrl-drag before) with their toolbar, a hint and a right-click menu (`super::pick`).
//!
//! Laid out in the Python app's whole screen pixels: the layout is kept in pixels (f64, so the arithmetic is the
//! Python app's own, `int(n * s)` and all) and turned into points only to draw; what the Python app draws with
//! pygame.draw (lines, bars, chips, the cursor's marker, stems and rests) is drawn pixel for pixel as pygame does,
//! aliased. Only the scroll (and what's derived from it for the player) stays in points.

use qrs_ui::tip::Tip;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

use eframe::egui;
use egui::{
    Align2, Color32, CursorIcon, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2,
};
use qrs_formats::Techs;
use qrs_formats::ascii_tab::section_label;
use qrs_ui::Mat;
use qrs_ui::icons::Icon;
use qrs_ui::paint::{self, Fill};
use qrs_ui::raster::mix;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::{judge_color, string_color, t};
use qrs_ui::units;
use qrs_ui::widgets::{self, ButtonStyle, RoundKind, interact};

use super::pick::{self, Press};
use super::{Chart, Glyph};

pub(super) mod lyrics;
pub mod print;
mod staff;
pub use staff::Score;

/// How far the loop's bars are tinted towards the accent, and the selection.
pub const LOOP_WASH: f32 = 0.08;
pub const SEL_WASH: f32 = 0.08;

/// Where the selection's bar is: between the rows over the selection or under it, or at the well's edge when neither
/// has room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelSide {
    Over,
    Under,
    Docked,
}

/// Where the selection's bar goes (pixels, D1100): over the selection (`over`: the middle to centre on, its y), else
/// under it, else at the well's top or foot, never on what floats over the tab (`avoid`: the toolbar's plate, the
/// full screen's panels) nor, while there's any other place, on the selected bars (`sel_y`, top and bottom). It slides
/// sideways past what's in its way. `keep`: the side it was on, kept while it still fits.
fn place_sel_bar(
    (w, h): (f64, f64),
    well: PRect,
    avoid: &[PRect],
    over: (f64, f64),
    under: (f64, f64),
    sel_y: (f64, f64),
    keep: Option<SelSide>,
) -> (PRect, SelSide) {
    let (edge, gap) = (ipx(12.0), ipx(12.0));
    let (left, right) = (well.x + edge, well.right() - edge - w);
    let (top, foot) = (well.y + ipx(8.0), well.bottom() - ipx(12.0) - h);
    let clear = |x: f64, y: f64| {
        avoid.iter().all(|a| {
            x >= a.right() + gap
                || x + w + gap <= a.x
                || y >= a.bottom() + ipx(6.0)
                || y + h + ipx(6.0) <= a.y
        })
    };
    let off_sel = |y: f64| y + h <= sel_y.0 || y >= sel_y.1;
    // the free x nearest `x` at `y`
    let slide = |x: f64, y: f64| {
        let want = int_(x).min(right).max(left);
        let mut xs = vec![want];
        for a in avoid {
            xs.extend([int_(a.x - gap - w), int_(a.right() + gap).ceil()]);
        }
        xs.into_iter()
            .filter(|&x| x == want || (left..=right).contains(&x))
            .filter(|&x| clear(x, y))
            .min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs()))
    };
    let at = |x: f64, y: f64| PRect { x, y, w, h };
    let mut sides = [(SelSide::Over, over), (SelSide::Under, under)];
    if keep == Some(SelSide::Under) {
        sides.swap(0, 1);
    }
    for (side, (mid, y)) in sides {
        if (top..=foot).contains(&y)
            && off_sel(y)
            && let Some(x) = slide(mid - w / 2.0, y)
        {
            return (at(x, y), side);
        }
    }
    // at the well's top beside the toolbar, under it, at the foot, over the panels there, or right by the selection; the selected bars only when they fill the well
    let mut ys = vec![top];
    ys.extend(avoid.iter().map(|a| (a.bottom() + ipx(6.0)).ceil()));
    ys.push(foot);
    ys.extend(avoid.iter().map(|a| (a.y - ipx(6.0) - h).floor()));
    ys.extend([(sel_y.1 + ipx(4.0)).ceil(), (sel_y.0 - ipx(4.0) - h).floor()]);
    ys.retain(|y| (top..=foot).contains(y));
    for strict in [true, false] {
        for &y in &ys {
            if (!strict || off_sel(y))
                && let Some(x) = slide(left, y)
            {
                return (at(x, y), SelSide::Docked);
            }
        }
    }
    (at(left, foot.max(well.y)), SelSide::Docked)
}
/// Seconds of playback after you scroll away before the page follows the cursor again.
const RELOCK_AFTER: f32 = 4.0;
/// Two notes on a string closer than this (grace notes, flams) are drawn side by side.
pub const GRACE: f64 = 0.05;
/// The bend's amount, small at the top right inside its note's chip.
const BEND_SIZE: f32 = 10.0;

// -- the Python app's whole pixels --------------------------------------------------------------------------------
// It works in screen pixels and makes every layout number whole as it goes (`int(n * s)`; pygame Rects truncate).
// The layout here is that arithmetic in f64 pixels, in the same order, so it comes out bit for bit as the Python
// app's (its float quirks too: a row that adds up to 953.99999 ends at 953). A whole pixel read back from f32 points
// (the callers' rects, a scroll they keep) has ~1e-4 px of noise, so it's truncated with a little slack (`int_pt`),
// and one handed to something that truncates it again (text anchors) goes a hair inside its pixel (`pt`).

/// The Python app's scale (1 until the app has set one).
pub(super) fn sc() -> f64 {
    let s = units::scale();
    if s > 0.0 { s } else { 1.0 }
}

/// `int(v)` of a pixel value: toward zero.
pub(super) fn int_(v: f64) -> f64 {
    v.trunc()
}

/// `int(n * s)` of a scale-1 number, in pixels.
pub(super) fn ipx(n: f64) -> f64 {
    (n * sc()).trunc()
}

/// `neu.px(n)`, `int(round(n * s))` with Python's round (halves to even), in pixels.
pub(super) fn rpx(n: f64) -> f64 {
    (n * sc()).round_ties_even()
}

/// Pixels as points (a whole pixel a hair inside itself).
pub(super) fn pt(v: f64) -> f32 {
    ((v + if v < 0.0 { -1e-3 } else { 1e-3 }) / sc()) as f32
}

/// Points as pixels.
pub(super) fn px_of(v: f32) -> f64 {
    v as f64 * sc()
}

/// pygame's width of a line of text, in pixels.
pub(super) fn tw(ctx: &egui::Context, s: &str, st: Style) -> f64 {
    (text::width(ctx, s, st) as f64 * ctx.pixels_per_point() as f64).round()
}

/// pygame's height of a line of text in this style, in pixels.
pub(super) fn th_px(ctx: &egui::Context, st: Style) -> f64 {
    (text::line_height(ctx, st) as f64 * ctx.pixels_per_point() as f64).round()
}

/// `blit_text`: text with its `anchor` at (x, y) (pixels; truncated, as pygame's Rect takes them), cut with an
/// ellipsis to `max_w` pixels. Returns its box.
pub(super) fn put(
    p: &Painter,
    s: &str,
    x: f64,
    y: f64,
    anchor: Align2,
    st: Style,
    max_w: Option<f64>,
) -> PRect {
    let r = text::draw(
        p,
        s,
        pos2(pt(int_(x)), pt(int_(y))),
        anchor,
        st,
        max_w.map(|m| ((m + 1e-3) / sc()) as f32),
    );
    PRect::of(r)
}

/// A pygame Rect: whole screen pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl PRect {
    /// `pygame.Rect(x, y, w, h)` of floats: each truncated.
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> PRect {
        PRect {
            x: int_(x),
            y: int_(y),
            w: int_(w),
            h: int_(h),
        }
    }

    /// A rect in points that sits on whole pixels (as the components draw it: edges rounded).
    pub fn of(r: Rect) -> PRect {
        let s = sc();
        let (x, y) = ((r.min.x as f64 * s).round(), (r.min.y as f64 * s).round());
        PRect {
            x,
            y,
            w: (r.max.x as f64 * s).round() - x,
            h: (r.max.y as f64 * s).round() - y,
        }
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn centerx(&self) -> f64 {
        self.x + (self.w / 2.0).floor()
    }

    pub fn centery(&self) -> f64 {
        self.y + (self.h / 2.0).floor()
    }

    /// pygame's `inflate`: grown by (dx, dy) whole pixels, half on each side (C's truncating halves).
    pub fn inflate(&self, dx: f64, dy: f64) -> PRect {
        PRect {
            x: self.x - (dx / 2.0).trunc(),
            y: self.y - (dy / 2.0).trunc(),
            w: self.w + dx,
            h: self.h + dy,
        }
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        self.x <= x && x < self.right() && self.y <= y && y < self.bottom()
    }

    /// In points, for the components.
    pub fn rect(&self) -> Rect {
        Rect::from_min_max(
            pos2(pt(self.x), pt(self.y)),
            pos2(pt(self.right()), pt(self.bottom())),
        )
    }
}

/// What pygame.draw lights, pixel for pixel (aliased), as whole-pixel boxes drawn as one solid mesh.
#[derive(Default)]
pub(super) struct Pix(Vec<[i32; 4]>);

/// pygame's filled circle of radius `r` (`draw_circle_filled`, a midpoint algorithm), as rows relative to its
/// centre: (dy, from dx, to dx), both ends drawn.
fn circle_rows(r: i32) -> std::rc::Rc<BTreeMap<i32, (i32, i32)>> {
    thread_local! {
        static ROWS: std::cell::RefCell<HashMap<i32, std::rc::Rc<BTreeMap<i32, (i32, i32)>>>> =
            std::cell::RefCell::new(HashMap::new());
    }
    // (each radius worked out once: every chip and dot of every frame asked again, D640)
    if let Some(rows) = ROWS.with_borrow(|m| m.get(&r).cloned()) {
        return rows;
    }
    let rows = std::rc::Rc::new(circle_rows_of(r));
    ROWS.with_borrow_mut(|m| {
        if m.len() > 256 {
            m.clear();
        }
        m.insert(r, rows.clone());
    });
    rows
}

fn circle_rows_of(r: i32) -> BTreeMap<i32, (i32, i32)> {
    let mut rows: BTreeMap<i32, (i32, i32)> = BTreeMap::new();
    let mut span = |a: i32, y: i32, b: i32| {
        if b >= a {
            let e = rows.entry(y).or_insert((a, b));
            *e = (e.0.min(a), e.1.max(b));
        }
    };
    let (mut f, mut ddx, mut ddy, mut x, mut y) = (1 - r, 0, -2 * r, 0, r);
    while x < y {
        if f >= 0 {
            y -= 1;
            ddy += 2;
            f += ddy;
        }
        x += 1;
        ddx += 2;
        f += ddx + 1;
        span(-x, y - 1, x - 1);
        span(-x, -y, x - 1);
        span(-y, x - 1, y - 1);
        span(-y, -x, y - 1);
    }
    rows
}

impl Pix {
    /// Pixels x0..=x1 of row y.
    fn span(&mut self, x0: i32, x1: i32, y: i32) {
        if x1 >= x0 {
            // (a row right under the last one, as wide: the same box made taller, one quad not two; P54.39f, D640)
            if let Some(last) = self.0.last_mut()
                && last[0] == x0
                && last[2] == x1 + 1
                && last[3] == y
            {
                last[3] = y + 1;
                return;
            }
            self.0.push([x0, y, x1 + 1, y + 1]);
        }
    }

    fn block(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if w > 0 && h > 0 {
            self.0.push([x, y, x + w, y + h]);
        }
    }

    fn dot(&mut self, x: i32, y: i32) {
        self.0.push([x, y, x + 1, y + 1]);
    }

    /// `pygame.draw.line` (pygame-ce's draw_line / draw_line_width): its ends truncated and both drawn, `width`
    /// pixels thick across its main direction (an even width's extra pixel after it).
    pub fn line(&mut self, a: (f64, f64), b: (f64, f64), width: f64) {
        let (mut x1, mut y1) = (int_(a.0) as i32, int_(a.1) as i32);
        let (x2, y2) = (int_(b.0) as i32, int_(b.1) as i32);
        let width = width as i32;
        if width < 1 {
            return;
        }
        let (dx, dy) = ((x2 - x1).abs(), (y2 - y1).abs());
        if width == 1 {
            if y1 == y2 {
                self.span(x1.min(x2), x1.max(x2), y1);
            } else if x1 == x2 {
                self.block(x1, y1.min(y2), 1, dy + 1);
            } else {
                let (sx, sy) = (if x1 < x2 { 1 } else { -1 }, if y1 < y2 { 1 } else { -1 });
                let mut err = (if dx > dy { dx } else { -dy }) / 2;
                while x1 != x2 || y1 != y2 {
                    self.dot(x1, y1);
                    let e2 = err;
                    if e2 > -dx {
                        err -= dy;
                        x1 += sx;
                    }
                    if e2 < dy {
                        err += dx;
                        y1 += sy;
                    }
                }
                self.dot(x2, y2);
            }
            return;
        }
        let extra = 1 - width % 2;
        let half = width / 2;
        let across = 2 * half + 1 - extra;
        let xinc = dx <= dy; // thick across x (the line is upright), else across y
        if x1 == x2 && y1 == y2 {
            self.span(x1 - half + extra, x1 + half, y1);
        } else if x1 == x2 {
            self.block(x1 - half + extra, y1.min(y2), across, dy + 1);
        } else if y1 == y2 {
            self.block(x1.min(x2), y1 - half + extra, dx + 1, across);
        } else {
            let (sx, sy) = (if x2 > x1 { 1 } else { -1 }, if y2 > y1 { 1 } else { -1 });
            let mut err = (if dx > dy { dx } else { -dy }) / 2;
            loop {
                if xinc {
                    if y1 == y2 + sy {
                        break;
                    }
                    self.span(x1 - half + extra, x1 + half, y1);
                } else {
                    if x1 == x2 + sx {
                        break;
                    }
                    self.block(x1, y1 - half + extra, 1, across);
                }
                let e2 = err;
                if e2 > -dx {
                    err -= dy;
                    x1 += sx;
                }
                if e2 < dy {
                    err += dx;
                    y1 += sy;
                }
            }
        }
    }

    /// `pygame.draw.lines` (open): each segment a line.
    pub fn lines(&mut self, pts: &[(f64, f64)], width: f64) {
        for w in pts.windows(2) {
            self.line(w[0], w[1], width);
        }
    }

    /// `pygame.draw.rect`, filled, with `border_radius` (its corners pygame's circle quadrants).
    pub fn rect(&mut self, r: PRect, radius: f64) {
        let (x, y, w, h) = (r.x as i32, r.y as i32, r.w as i32, r.h as i32);
        if w <= 0 || h <= 0 {
            return;
        }
        let rad = (radius as i32).min(w / 2).min(h / 2);
        if rad <= 0 {
            self.block(x, y, w, h);
            return;
        }
        let rows = circle_rows(rad);
        let (l, rt) = (x + rad, x + w - rad); // the corner circles' centres (columns)
        for (cy, ys) in [(y + rad, y..y + rad), (y + h - rad, y + h - rad..y + h)] {
            for py in ys {
                if let Some(&(a, b)) = rows.get(&(py - cy)) {
                    self.span((l + a).max(x), (rt + b).min(x + w - 1), py);
                }
            }
        }
        self.block(x, y + rad, w, h - 2 * rad);
    }

    /// `pygame.draw.circle`, filled (its centre truncated).
    pub fn circle(&mut self, c: (f64, f64), r: f64) {
        let (cx, cy, r) = (int_(c.0) as i32, int_(c.1) as i32, r as i32);
        if r < 1 {
            return;
        }
        for (&dy, &(a, b)) in circle_rows(r).iter() {
            self.span(cx + a, cx + b, cy + dy);
        }
    }

    /// `pygame.draw.polygon`, filled (pygame-ce's draw_fillpoly; its points truncated).
    pub fn polygon(&mut self, pts: &[(f64, f64)]) {
        let xs: Vec<i32> = pts.iter().map(|p| int_(p.0) as i32).collect();
        let ys: Vec<i32> = pts.iter().map(|p| int_(p.1) as i32).collect();
        let n = xs.len();
        if n < 3 {
            return;
        }
        let (miny, maxy) = (*ys.iter().min().unwrap(), *ys.iter().max().unwrap());
        if miny == maxy {
            self.span(*xs.iter().min().unwrap(), *xs.iter().max().unwrap(), miny);
            return;
        }
        let mut inter = Vec::with_capacity(n);
        for y in miny..=maxy {
            inter.clear();
            for i in 0..n {
                let ip = if i > 0 { i - 1 } else { n - 1 };
                let (y1, y2, x1, x2) = match ys[ip].cmp(&ys[i]) {
                    std::cmp::Ordering::Less => (ys[ip], ys[i], xs[ip], xs[i]),
                    std::cmp::Ordering::Greater => (ys[i], ys[ip], xs[i], xs[ip]),
                    std::cmp::Ordering::Equal => continue,
                };
                if (y1 <= y && y < y2) || (y == maxy && y2 == maxy) {
                    inter.push((y - y1) * (x2 - x1) / (y2 - y1) + x1);
                }
            }
            inter.sort_unstable();
            for pair in inter.chunks_exact(2) {
                self.span(pair[0], pair[1], y);
            }
        }
        for i in 0..n {
            let ip = if i > 0 { i - 1 } else { n - 1 };
            let y = ys[i];
            if miny < y && ys[ip] == y && y < maxy {
                self.span(xs[i].min(xs[ip]), xs[i].max(xs[ip]), y);
            }
        }
    }

    /// Draw what's been lit, in one colour.
    pub fn draw(&mut self, p: &Painter, color: Color32) {
        if self.0.is_empty() {
            return;
        }
        let s = p.pixels_per_point();
        let mut mesh = Mesh::default();
        mesh.reserve_triangles(2 * self.0.len());
        mesh.reserve_vertices(4 * self.0.len());
        for &[x0, y0, x1, y1] in &self.0 {
            mesh.add_colored_rect(
                Rect::from_min_max(
                    pos2(x0 as f32 / s, y0 as f32 / s),
                    pos2(x1 as f32 / s, y1 as f32 / s),
                ),
                color,
            );
        }
        p.add(Shape::mesh(mesh));
        self.0.clear();
    }
}

/// One shape in one colour, pixel for pixel.
fn pg(p: &Painter, color: Color32, f: impl FnOnce(&mut Pix)) {
    let mut pix = Pix::default();
    f(&mut pix);
    pix.draw(p, color);
}

/// `neu.wash`: `rect` tinted towards `color`.
fn wash(p: &Painter, r: PRect, color: Color32, alpha: f32) {
    if r.w >= 1.0 && r.h >= 1.0 {
        paint::wash(p, r.rect(), color, alpha);
    }
}

/// An ellipse's outline (or its lower half: a tie) inside a pygame rect, anti-aliased along pygame's pixels.
fn ellipse(p: &Painter, r: PRect, width: f64, lower_half: bool, col: Color32) {
    if r.w < 2.0 || r.h < 2.0 {
        return;
    }
    let s = sc();
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (rx, ry) = (r.w / 2.0 - width / 2.0, r.h / 2.0 - width / 2.0);
    let n = 24;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let a = if lower_half {
                std::f64::consts::PI * i as f64 / n as f64
            } else {
                std::f64::consts::TAU * i as f64 / n as f64
            };
            pos2(((cx + rx * a.cos()) / s) as f32, ((cy + ry * a.sin()) / s) as f32)
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new((width / s) as f32, col)));
}

#[derive(Clone, Debug, PartialEq)]
pub struct Measure {
    pub start: f64,
    pub end: f64,
    pub number: i32,
    pub beats: usize,
    pub row: usize,
    /// Where it's drawn across the page, in the Python app's pixels.
    pub x: f64,
    pub w: f64,
}

/// A bent note's amount in half steps ("1", "0.5"), or "".
pub fn bend_text(g: &Glyph) -> String {
    if g.tech.has(Techs::BEND) && g.bend != 0.0 {
        let s = format!("{}", (g.bend * 1000.0).round() / 1000.0);
        s.trim_end_matches(".0").to_string()
    } else {
        String::new()
    }
}

/// What a click on the tab or its toolbar asks the player to do.
#[derive(Clone, Debug, PartialEq)]
pub enum TabAct {
    Seek(f64),
    Selected,
    Act(&'static str),
    /// A click back to the bar clicked just before (P54.18: time to say how to loop it).
    SeekAgain,
    /// A right-click on a bar (chart seconds, its number), on the selection or not, at `at` (points).
    Menu {
        at: Pos2,
        bar: (f64, f64),
        bar_no: i32,
        on_sel: bool,
    },
}

/// What the tab needs from the player to draw.
#[derive(Clone)]
pub struct TabCtx<'a> {
    pub chart: &'a Chart,
    pub states: &'a [Option<qrs_analysis::Judgement>],
    pub now: f64,
    pub loop_ab: Option<(f64, f64)>,
    pub synth_t: Option<f64>,
    pub synth_state: qrs_audio::synth::SynthState,
    pub playing: bool,
    pub notation: bool,
    pub snap: bool,
    pub beams: bool,
    pub sel_loop: bool,
    pub sel_slow: f64,
    pub sel_track: bool,
    pub track_ok: bool,
    /// Ear mode (P13.1): which of the chart's glyphs show (the rest, their chord names and the rhythm are hidden;
    /// the rows keep their layout, so nothing moves when it's switched).
    pub ear: Option<&'a [bool]>,
    /// Note by note (P15.3): the scorer group the song waits at, its breath (0..1) and a wrong note's flash (0..1).
    pub held: Option<(usize, f32, f32)>,
    /// Chord names as numbers in this key (the toolbar's chord-names key); None: as charted.
    pub numerals: Option<qrs_analysis::keyguess::Key>,
    /// Tab, standard notation, or both (P44.1).
    pub score: Score,
    /// On paper (P54.22, the PDF export, `print.rs`): just these rows (first, last), from the well's top, with
    /// nothing of playing (no cursor, current bar, loop, selection, rings, judgements, toolbar or scrollbar).
    pub print: Option<(usize, usize)>,
    /// The song's lyrics for the line of words under the notes (P54.21; empty: none, or the line is switched off).
    pub lyrics: &'a [qrs_formats::lyrics::Line],
    /// Dynamic difficulty below full (P54.39b, D579): the chart with every note, drawn faded where `chart` leaves a
    /// note out, and laid out by (so the bars keep their width as levels change). None: not shown.
    pub ghost: Option<&'a Chart>,
    /// The phrases below their top level: (start, level / top), a quiet "lvl 60%" by the bar number of the bar each
    /// starts in (P54.39b, D579). Empty: every phrase at its top, or a chart with one level.
    pub levels: &'a [(f64, f32)],
}

/// One row's heights (pixels).
struct Heights {
    line_gap: f64,
    staff_h: f64,
    /// With its lyric line, where the staff has it.
    stave_h: f64,
    lyric_h: f64,
    top_m: f64,
    bot_m: f64,
}

impl Heights {
    fn row_h(&self) -> f64 {
        self.top_m + self.stave_h + self.staff_h + self.bot_m
    }
}

pub struct TabView {
    /// The line for a technique mark under the pointer (P54.9, `marks`): (text, key, where, anchor), drawn by the
    /// player with its other tips.
    pub tip: Option<(Tip, Pos2, Align2)>,
    pub zoom: f32,
    /// On top of the zoom (owner request): how wide the bars are, and how far apart the strings (1 = as the zoom has
    /// them), so the page needn't keep one shape.
    pub width_k: f32,
    pub height_k: f32,
    /// Compact rows (owner request): less room above and below each staff and closer strings, so more rows fit.
    pub compact: bool,
    /// Bars the same width (P54.27, D457; Controls › View, `tab_even`): every bar of a row as wide, whatever it holds,
    /// instead of each as wide as its notes need (`pack_even`).
    pub even: bool,
    /// How far the page is scrolled (points; kept from `scroll_px`, and taken up again if changed).
    pub scroll: f32,
    /// The page tracks the cursor until you scroll away; the lock key brings it back.
    pub follow: bool,
    /// Go straight to the cursor's row next frame instead of gliding there.
    pub jump: bool,
    /// Screenshot mode: after that jump, scroll this far (points) and stop following.
    pub nudge: Option<f32>,
    /// How far the page can scroll (points).
    pub max_scroll: f32,
    /// The scroll and its most, in the Python app's pixels (its `scroll`, `max_scroll`).
    scroll_px: f64,
    max_scroll_px: f64,
    idle: f32,
    /// When the page was last drawn (the follow's frame time; a test sets it to say how long the frame was).
    pub(super) last: Instant,
    /// The selection's play position at the last draw (its loop going round shows as a step back).
    synth_last: Option<f64>,
    /// (pointer y, scroll) when the scrollbar's thumb was grabbed (pixels).
    drag: Option<(f64, f64)>,
    /// The selection (chart seconds; a drag across the page), played by the synth or the song's track.
    pub sel: Option<(f64, f64)>,
    sel_anchor: Option<f64>,
    sel_press: Pos2,
    sel_bar: Option<usize>,
    /// The press being held has moved far enough to select (or took the selection's edge).
    sel_live: bool,
    /// The "drag across bars" hint (P54.18; the player loads and saves it).
    pub hint: pick::Hint,
    again: pick::Again,
    /// The right-click menu is up (no hint or hover outline under it).
    pub menu_up: bool,
    /// The cursor's row and the row after it on screen this frame (points; clipped to the rows' area, NOTHING when
    /// out of view): the full screen's dock keeps clear of them (P54.33).
    pub cur_rows: (Rect, Rect),
    /// The tab's toolbar plate floating over the well's top right (P54.37, D547; points), or None (on
    /// paper): following, the page keeps the cursor's row under it and only the row before's foot (its played
    /// rhythm and words) above.
    pub plate: Option<Rect>,
    /// The full screen's dock panels as last drawn (points): they lie over the tab, so the selection's bar keeps off
    /// them too.
    pub panels: Vec<Rect>,
    /// The selection's bar as drawn (points; NOTHING while it isn't), and the side of the selection it's on: it stays
    /// there while it fits, so a scrolling page doesn't flip it over and back.
    pub sel_tools: Rect,
    sel_side: Option<((f64, f64), SelSide)>,
    // the layout, in the Python app's pixels
    /// The well's inside, where rows are drawn (clipped), and the screen y of the first row at scroll 0.
    region: PRect,
    top: f64,
    key: Option<(u64, u64, u64, u64, u32, u32, u64, (u32, u32))>,
    pub measures: Vec<Measure>,
    mstarts: Vec<f64>,
    rows: Vec<Vec<usize>>,
    names_x: f64,
    left: f64,
    row_w: f64,
    line_gap: f64,
    staff_h: f64,
    top_m: f64,
    /// How far above the top string the current bar's band starts (its bar number inside it).
    band_m: f64,
    row_h: f64,
    /// The row's foot under its last string line: its margin, the rhythm lane and the lyric line (pixels).
    foot: f64,
    pad: f64,
    note_k: f64,
    fret_size: f32,
    chip_h: f64,
    chip_pad: f64,
    /// The staff (P44.1): its band's height above the tab (0: tab only), the room above its top line, its staff
    /// space, and the clef and key signature's width (pixels).
    stave_h: f64,
    /// The lyric line's height (P54.21; 0: none): in the staff's band, under it, when there is one, else under the tab.
    lyric_h: f64,
    stave_above: f64,
    sp: f64,
    clef_w: f64,
}

impl Default for TabView {
    fn default() -> Self {
        TabView {
            tip: None,
            zoom: 1.0,
            width_k: 1.0,
            height_k: 1.0,
            compact: false,
            even: false,
            scroll: 0.0,
            follow: true,
            jump: false,
            nudge: None,
            max_scroll: 0.0,
            scroll_px: 0.0,
            max_scroll_px: 0.0,
            idle: 0.0,
            last: Instant::now(),
            synth_last: None,
            drag: None,
            sel: None,
            sel_anchor: None,
            sel_press: Pos2::ZERO,
            sel_bar: None,
            sel_live: false,
            hint: pick::Hint::default(),
            again: pick::Again::default(),
            menu_up: false,
            cur_rows: (Rect::NOTHING, Rect::NOTHING),
            plate: None,
            panels: Vec::new(),
            sel_tools: Rect::NOTHING,
            sel_side: None,
            region: PRect::default(),
            top: 0.0,
            key: None,
            measures: Vec::new(),
            mstarts: Vec::new(),
            rows: Vec::new(),
            names_x: 0.0,
            left: 0.0,
            row_w: 0.0,
            line_gap: 22.0,
            staff_h: 110.0,
            top_m: 72.0,
            band_m: 30.0,
            row_h: 200.0,
            foot: 26.0,
            pad: 12.0,
            note_k: 1.0,
            fret_size: 15.0,
            chip_h: 22.0,
            chip_pad: 10.0,
            stave_h: 0.0,
            lyric_h: 0.0,
            stave_above: 0.0,
            sp: 9.0,
            clef_w: 0.0,
        }
    }
}

/// The quiet mark by a bar number for a phrase below its top level: "lvl 60%" (whole percents; under 1% shows 0).
pub fn level_tick(f: f32) -> String {
    format!("lvl {}%", (f.clamp(0.0, 0.99) * 100.0).floor() as i32)
}

/// A bar number's left edge: `x` (its place by the bar line), or just right of the now-line's marker when the
/// marker (half width `mk`, at `cursor`) would sit on it (P53.3: at a bar's start the marker hid the number).
/// The lyric line's height (P54.21): 0 without one; else a line of its text (`text_px`, the text size's) with room
/// round it, never less than the tab's own measure for it.
fn lyric_line_h(shown: bool, compact: bool, text_px: f64) -> f64 {
    if !shown {
        return 0.0;
    }
    ipx(if compact { 20.0 } else { 24.0 }).max(text_px + ipx(8.0))
}

fn bar_number_x(x: f64, w: f64, cursor: Option<f64>, mk: f64) -> f64 {
    match cursor {
        Some(cx) if cx + mk + 2.0 > x && cx - mk - 2.0 < x + w => cx + mk + 3.0,
        _ => x,
    }
}

/// Bars the same width (P54.27, D457): the bars' needed widths (`need`, each at most `row_w`: room for every chip
/// apart, the staff's notes, the meter's beats) packed into rows of equal bars, as (the row's bars, their width).
/// The page's bar count: as many as fit at the width nine bars in ten need (so one busy bar doesn't thin the whole
/// song). A row holding a busier bar takes fewer bars, so its chips never collide; a row cut short by that bar
/// stretches its bars to the row (the row is all one width still); the last row keeps the page's width and ends
/// short.
fn pack_even(need: &[f64], row_w: f64) -> Vec<(Vec<usize>, f64)> {
    if need.is_empty() {
        return vec![(Vec::new(), row_w)];
    }
    let fit = |w: f64| ((row_w / w.max(1e-6)) + 1e-9).floor().max(1.0) as usize;
    let mut sorted: Vec<f64> = need.to_vec();
    sorted.sort_by(f64::total_cmp);
    let p90 = sorted[((sorted.len() as f64 * 0.9).ceil() as usize).clamp(1, sorted.len()) - 1];
    let n_page = fit(p90);
    let mut rows: Vec<(Vec<usize>, f64)> = Vec::new();
    let (mut row, mut widest) = (Vec::new(), 0.0f64);
    for (i, &w) in need.iter().enumerate() {
        let with = widest.max(w);
        if !row.is_empty() && row.len() + 1 > n_page.min(fit(with)) {
            // (full, or cut short by a busier bar: its bars fill the row)
            let n = row.len() as f64;
            rows.push((std::mem::take(&mut row), row_w / n));
            widest = 0.0;
        }
        widest = widest.max(w);
        row.push(i);
    }
    // (the last row: the width its bars would have in a full row)
    let n = n_page.min(fit(widest)).max(row.len());
    rows.push((row, row_w / n as f64));
    rows
}

fn lower_bound(v: &[f64], x: f64) -> usize {
    v.partition_point(|&a| a < x)
}

/// A time to the millisecond, as Python's `round(t, 3)` (correctly rounded, as the rhythm's onsets are).
fn r3(t: f64) -> f64 {
    format!("{t:.3}").parse().unwrap_or(t)
}

fn upper_bound(v: &[f64], x: f64) -> usize {
    v.partition_point(|&a| a <= x)
}

/// [`qrs_ui::keys::keycaps_width`] (size 11), in whole pixels; one cap for a chord ("Ctrl S", P54.19).
fn keycap_w(ctx: &egui::Context, key: &str) -> f64 {
    if key.is_empty() {
        0.0
    } else {
        (qrs_ui::keys::keycaps_width(ctx, key, 11.0) as f64 * ctx.pixels_per_point() as f64).round()
    }
}

/// `neu.button_width`, in pixels.
fn button_w(ctx: &egui::Context, label: &str, key: &str, size: f32, icon: bool) -> f64 {
    let mut w = tw(ctx, label, Style::new(size, 700, Color32::WHITE)) + rpx(28.0);
    if !key.is_empty() {
        w += keycap_w(ctx, key) + rpx(8.0);
    }
    if icon {
        w += rpx(22.0);
    }
    w
}

impl TabView {
    /// A tab with its bars' width, its strings' spacing and compact rows as the owner left them.
    pub fn shaped(width_k: f32, height_k: f32, compact: bool) -> TabView {
        TabView {
            width_k,
            height_k,
            compact,
            ..TabView::default()
        }
    }

    /// The same tab with bars the same width or not (P54.27, `tab_even`).
    pub fn with_even(self, even: bool) -> TabView {
        TabView { even, ..self }
    }

    /// The same tab with the selection hint's state (P54.18) as config has it.
    pub fn with_hint(self, hint: pick::Hint) -> TabView {
        TabView { hint, ..self }
    }

    /// Let go of a drag or a selection being made (a panel opens over the tab).
    pub fn cancel_drags(&mut self) {
        self.drag = None;
        self.sel_anchor = None;
        self.sel_live = false;
    }

    /// Where a chart time sits on the page: its snapped time when snapping is on. The rhythm's onsets are the
    /// chart's times to the millisecond, so it's looked up by the time rounded so (`round(t, 3)`, as the Python
    /// app does; the times themselves rarely are).
    pub fn tt(chart: &Chart, snap: bool, time: f64) -> f64 {
        match &chart.rhythm {
            Some(r) if snap => r.snapped.get(&r3(time).to_bits()).copied().unwrap_or(time),
            _ => time,
        }
    }

    pub(crate) fn measures_of(chart: &Chart) -> Vec<Measure> {
        let downs: Vec<&qrs_formats::model::Beat> = chart.beats.iter().filter(|b| b.is_downbeat()).collect();
        let end = chart
            .length
            .max(chart.gtimes.last().map(|t| t + 1.0).unwrap_or(0.0));
        if downs.is_empty() {
            // no bar lines in the chart: 2-second blocks
            let n = ((end / 2.0) as usize + 1).max(1);
            return (0..n)
                .map(|i| Measure {
                    start: i as f64 * 2.0,
                    end: (i + 1) as f64 * 2.0,
                    number: i as i32 + 1,
                    beats: 4,
                    row: 0,
                    x: 0.0,
                    w: 0.0,
                })
                .collect();
        }
        let mut out = Vec::new();
        for (i, d) in downs.iter().enumerate() {
            let stop = if i + 1 < downs.len() {
                downs[i + 1].time
            } else {
                end.min(d.time + 4.0 * 60.0 / 120.0)
            };
            let nb = lower_bound(&chart.btimes, stop) - lower_bound(&chart.btimes, d.time);
            out.push(Measure {
                start: d.time,
                end: stop.max(d.time + 0.1),
                number: d.measure,
                beats: nb.max(1),
                row: 0,
                x: 0.0,
                w: 0.0,
            });
        }
        if let Some(&first) = chart.gtimes.first()
            && first < out[0].start
        {
            // notes before the first bar line (a pickup)
            let s0 = out[0].start;
            out.insert(
                0,
                Measure {
                    start: (first - 0.2).min(s0 - 0.5),
                    end: s0,
                    number: 0,
                    beats: 1,
                    row: 0,
                    x: 0.0,
                    w: 0.0,
                },
            );
        }
        out
    }

    /// How wide a note's fret number is, with its bend's amount after it (pixels).
    fn label_w(&self, ctx: &egui::Context, token: &str, bend: &str) -> f64 {
        tw(ctx, token, Style::new(self.fret_size, 800, Color32::WHITE))
            + if bend.is_empty() {
                0.0
            } else {
                ipx(1.0) + tw(ctx, bend, Style::new(BEND_SIZE, 800, Color32::WHITE))
            }
    }

    /// A row's heights with the rows compact or not (pixels): what `layout` draws, and what the player asks before
    /// it puts anything over the tab's foot (P61 H4).
    fn heights(&self, ctx: &egui::Context, c: &TabCtx, compact: bool) -> Heights {
        let s = sc();
        let zoom = self.zoom as f64;
        let hk = self.height_k as f64 * if compact { 0.8 } else { 1.0 };
        let line_gap = (22.0 * s * zoom.clamp(0.8, 1.3) * hk).trunc();
        let staff_h = if c.score.tab() {
            line_gap * (c.chart.n_strings.max(1) - 1) as f64
        } else {
            0.0
        };
        // the lyric line (P54.21): one line of words under the staff (between it and the tab), or under the tab alone
        let lyric_h = lyric_line_h(
            !c.lyrics.is_empty(),
            compact,
            th_px(ctx, Style::new(lyrics::lyric_size(compact), 600, Color32::WHITE)),
        );
        let mut stave_h = staff::staff_sizes(c, line_gap).map_or(0.0, |m| m.2);
        if c.score.staff() {
            stave_h += lyric_h;
        }
        // above the staff, top down: section labels, chord names, then a line of its own for the bar numbers
        // (compact: the section labels share the chord names' line, and the margins are tighter)
        let top_m = ipx(if compact { 46.0 } else { 72.0 });
        // (with the staff shown its rhythm is the one: the tab's own rhythm row would contradict a shuffle, P49)
        let lane_h = if c.notation && c.chart.rhythm.is_some() && c.score.tab() && !c.score.staff() {
            ipx(if compact { 40.0 } else { 46.0 })
        } else {
            0.0
        };
        let bot_m =
            ipx(if compact { 18.0 } else { 26.0 }) + lane_h + if c.score.staff() { 0.0 } else { lyric_h };
        Heights {
            line_gap,
            staff_h,
            stave_h,
            lyric_h,
            top_m,
            bot_m,
        }
    }

    /// Where the row after the one being read ends once following rests, in a tab drawn in `well` with the rows
    /// compact or not (a y in points). What floats at the tab's foot stays under it (D573, P61 H4).
    pub(super) fn reading_bottom(&self, ctx: &egui::Context, c: &TabCtx, well: Rect, compact: bool) -> f32 {
        let s = sc();
        let well = PRect::of(well);
        let h = self.heights(ctx, c, compact);
        let mut top = well.y + ipx(22.0);
        if let Some(plate) = self.plate.filter(|r| r.is_positive()) {
            top = top.max((plate.max.y as f64 * s).round() + 6.0 * s);
        }
        let k = self.zoom.clamp(0.8, 1.0) as f64;
        let k = if (22.0 * s * k).trunc() > h.line_gap {
            (h.line_gap / (22.0 * s)).max(0.6)
        } else {
            k
        };
        let region_h = well.h - 2.0 * ipx(10.0);
        let lead = self.lead_in(h.row_h(), h.bot_m, (22.0 * s * k).trunc(), top, region_h);
        ((top + lead + 2.0 * h.row_h()) / s) as f32
    }

    /// Measures packed into rows across `content` (the well's inside, less its padding).
    fn layout(&mut self, ctx: &egui::Context, c: &TabCtx, content: PRect) {
        let chart = c.chart;
        // (with the full notes faded in, the bars are as wide as the full chart needs: nothing moves as levels change)
        let lay = c.ghost.unwrap_or(chart);
        let s = sc();
        let key = (
            chart.id ^ c.ghost.map_or(0, |g| g.id.rotate_left(29) | 1),
            content.x.to_bits(),
            content.w.to_bits(),
            s.to_bits(),
            self.zoom.to_bits(),
            (c.notation as u32)
                | (c.snap as u32) << 1
                | (self.compact as u32) << 2
                | (c.score as u32) << 3
                | (!c.lyrics.is_empty() as u32) << 8
                | (self.even as u32) << 9
                | text::text_size() << 16,
            chart.rhythm_id,
            (self.width_k.to_bits(), self.height_k.to_bits()),
        );
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        let zoom = self.zoom as f64;
        // the bars' width and the strings' spacing can each be stretched on top of the zoom
        let wzoom = zoom * self.width_k as f64;
        // the staff (P44.1): its band above the tab, and the clef and key signature left of the first bar
        let h = self.heights(ctx, c, self.compact);
        self.line_gap = h.line_gap;
        self.staff_layout(c);
        (self.line_gap, self.staff_h, self.stave_h) = (h.line_gap, h.staff_h, h.stave_h);
        self.lyric_h = h.lyric_h;
        self.left = content.x + ipx(40.0) + self.clef_w;
        self.names_x = self.left - ipx(28.0); // string names, centred in the margin
        self.row_w = content.right() - self.left - ipx(6.0);
        self.top_m = h.top_m;
        self.band_m = ipx(if self.compact { 26.0 } else { 30.0 });
        self.row_h = h.row_h();
        self.foot = h.bot_m;
        self.pad = ipx(12.0);
        // the fret numbers (on chips) shrink a little when zoomed out, with the strings (never below 80%)
        self.note_k = zoom.clamp(0.8, 1.0);
        if (22.0 * s * self.note_k).trunc() > self.line_gap {
            // strings closer than the chips are tall: the chips shrink to fit between them
            self.note_k = (self.line_gap / (22.0 * s)).max(0.6);
        }
        self.fret_size = (15.0 * self.note_k).round_ties_even() as f32;
        self.chip_h = (22.0 * s * self.note_k).trunc();
        self.chip_pad = (10.0 * s * self.note_k).trunc();
        let mut chip_ws: HashMap<(String, String), f64> = HashMap::new();
        let mut chip_w = |g: &Glyph| -> f64 {
            let k = (g.token.clone(), bend_text(g));
            if let Some(w) = chip_ws.get(&k) {
                return *w;
            }
            let w = self.chip_h.max(self.label_w(ctx, &k.0, &k.1) + self.chip_pad);
            chip_ws.insert(k, w);
            w
        };
        let beat_px = 34.0 * s * wzoom;
        let min_px = 26.0 * s * wzoom;
        let mut times: Vec<f64> = lay.gtimes.iter().map(|&t| r3(t)).collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        let mut ms = Self::measures_of(chart);
        // each bar's notes on each string, where they're drawn, with their chips' widths
        let starts: Vec<f64> = ms.iter().map(|m| m.start).collect();
        let mut strings: Vec<BTreeMap<i32, Vec<(f64, f64, f64)>>> = vec![Default::default(); ms.len()];
        for g in &lay.glyphs {
            let tt = Self::tt(chart, c.snap, g.t);
            let i = upper_bound(&starts, tt) as i64 - 1;
            if i >= 0 && (i as usize) < ms.len() {
                strings[i as usize]
                    .entry(g.string)
                    .or_default()
                    .push((tt, g.t, chip_w(g)));
            }
        }
        let clear = 3.0 * s; // at least this much screen between two chips on a string
        for (m, by_string) in ms.iter_mut().zip(strings.iter_mut()) {
            let (i0, i1) = (
                lower_bound(&times, m.start - 1e-3),
                lower_bound(&times, m.end - 1e-3),
            );
            let ts = &times[i0..i1.max(i0)];
            // the staff's notes need room too (P49): a bar the tab sees as empty or sparse can hold held notes, rests
            // and a slide-out that the staff draws
            let staff_need = match &chart.rhythm {
                Some(rh) if c.score.staff() => {
                    let (a, b) = (
                        lower_bound(&rh.staff_times, m.start - 1e-4),
                        lower_bound(&rh.staff_times, m.end - 1e-4),
                    );
                    let n = rh.staff[a..b.max(a)].iter().filter(|p| !p.bar_rest).count() as f64;
                    if n > 0.0 {
                        n * 3.2 * self.sp + 3.0 * self.sp
                    } else {
                        0.0
                    }
                }
                _ => 0.0,
            };
            if ts.is_empty() {
                m.w = self.row_w.min(
                    (40.0 * s)
                        .max(m.beats as f64 * 16.0 * s * wzoom)
                        .max(staff_need + 2.0 * self.pad),
                );
                continue;
            }
            let span = m.end - m.start;
            // (grace notes, strums: see below)
            let gaps = ts.windows(2).map(|w| w[1] - w[0]).filter(|&d| d >= GRACE);
            // the notes' rhythm stays readable...
            let mut need = match gaps.fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.min(b)))) {
                Some(g) => span / g * min_px,
                None => 0.0,
            };
            // ...and however far out you zoom, chips never overlap
            for notes in by_string.values_mut() {
                notes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                // the last run of grace notes (its first note) and the last note
                let (mut c_t, mut p_t, mut p_raw): (f64, Option<f64>, Option<f64>) = (0.0, None, None);
                // how far right of its first note the run's chips reach; the last chip's width
                let (mut c_right, mut p_w) = (0.0f64, 0.0f64);
                for &(tt, raw, w) in notes.iter() {
                    if p_raw.is_some_and(|p| (raw - p).abs() <= 1e-3) {
                        continue; // the same note twice
                    }
                    if p_raw.is_some_and(|p| raw - p < GRACE) {
                        c_right += clear + w; // a grace note: drawn right after the note before
                    } else {
                        if let Some(pt_) = p_t {
                            for (dt, room) in [
                                (tt - pt_, (p_w + w) / 2.0 + clear),
                                (tt - c_t, c_right + w / 2.0 + clear),
                            ] {
                                if dt > 1e-3 {
                                    need = need.max(span * room / dt);
                                }
                            }
                        }
                        c_t = tt;
                        c_right = w / 2.0;
                    }
                    p_t = Some(tt);
                    p_raw = Some(raw);
                    p_w = w;
                }
            }
            need = need.max(staff_need);
            m.w = self
                .row_w
                .min((m.beats as f64 * beat_px).max(need + 2.0 * self.pad));
        }
        if self.even {
            // every bar of a row as wide (P54.27, D457): a bar's notes keep their places in time within it
            let needs: Vec<f64> = ms.iter().map(|m| m.w).collect();
            let packed = pack_even(&needs, self.row_w);
            for (r, (row, w)) in packed.iter().enumerate() {
                let mut x = self.left;
                for &i in row {
                    ms[i].row = r;
                    ms[i].x = x;
                    ms[i].w = *w;
                    x += *w;
                }
            }
            self.rows = packed.into_iter().map(|(row, _)| row).collect();
            self.mstarts = ms.iter().map(|m| m.start).collect();
            self.measures = ms;
            return;
        }
        // pack into rows, then stretch each full row to the page width
        let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
        let mut used = 0.0f64;
        for (i, m) in ms.iter().enumerate() {
            if !rows.last().unwrap().is_empty() && used + m.w > self.row_w {
                rows.push(Vec::new());
                used = 0.0;
            }
            rows.last_mut().unwrap().push(i);
            used += m.w;
        }
        let nrows = rows.len();
        for (r, row) in rows.iter().enumerate() {
            let total: f64 = row.iter().map(|&i| ms[i].w).sum();
            let k = if (r < nrows - 1 || total > self.row_w * 0.7) && total != 0.0 {
                self.row_w / total
            } else {
                1.0
            };
            let mut x = self.left;
            for &i in row {
                ms[i].row = r;
                ms[i].x = x;
                ms[i].w *= k;
                x += ms[i].w;
            }
        }
        self.mstarts = ms.iter().map(|m| m.start).collect();
        self.measures = ms;
        self.rows = rows;
    }

    pub fn measure_index(&self, time: f64) -> usize {
        (upper_bound(&self.mstarts, time) as i64 - 1).max(0) as usize
    }

    pub fn measure_at(&self, time: f64) -> Option<&Measure> {
        if self.measures.is_empty() {
            return None;
        }
        Some(&self.measures[self.measure_index(time).min(self.measures.len() - 1)])
    }

    /// Where a note at a chart time on a string is drawn (points; P17.11, a take's "your tab" marks), when its row is
    /// in view. `time` as the page places it (`TabView::tt`).
    pub fn note_pos(&self, time: f64, string: i32, n_strings: usize) -> Option<Pos2> {
        let m = self.measure_at(time)?;
        let x = self.x_of(time, Some(m));
        let y0 = self.top + self.row_top(m.row) - self.scroll_px + self.top_m + self.stave_h;
        let n = n_strings.max(1) as i32;
        let y = y0 + (n - 1 - string.clamp(0, n - 1)) as f64 * self.line_gap;
        if y < self.region.y || y > self.region.bottom() {
            return None;
        }
        Some(pos2(pt(x), pt(y)))
    }

    /// The gap between two strings (points; P53.9, "your tab"'s badges sit in it).
    pub fn string_gap(&self) -> f32 {
        pt(self.line_gap)
    }

    /// The well's inside, where the rows are drawn (points).
    pub fn view_rect(&self) -> Rect {
        self.region.rect()
    }

    /// Where a chart time sits across the page (pixels).
    /// The lyric line's middle, from its row's top (pixels; P54.21): under the staff, the tab's gap below it (the
    /// staff's band ends with the line), or with the tab alone at the row's foot, under the rhythm.
    fn lyric_y(&self, c: &TabCtx) -> f64 {
        if c.score.staff() {
            let gap = if c.score.tab() { ipx(14.0) } else { 0.0 };
            self.top_m + self.stave_h - gap - self.lyric_h / 2.0
        } else {
            self.row_h - self.lyric_h / 2.0 - ipx(4.0)
        }
    }

    fn x_of(&self, time: f64, m: Option<&Measure>) -> f64 {
        let Some(m) = m.or_else(|| self.measure_at(time)) else {
            return self.left;
        };
        let frac = (time - m.start) / (m.end - m.start);
        m.x + self.pad + frac.clamp(0.0, 1.0) * (m.w - 2.0 * self.pad)
    }

    /// How much of the row before shows above the cursor's row while following (pixels): the end of it, since
    /// what's coming matters more than what's been played. Under the toolbar's plate (P54.37, D547) it's capped so
    /// the plate lies over that row's foot (its played rhythm and words) and the cursor's row starts under the
    /// plate; where the foot is too short for both (no rhythm or lyrics, the staff modes), the cursor's row wins.
    pub(super) fn follow_lead(&self, region_h: f64) -> f64 {
        self.lead_in(self.row_h, self.foot, self.chip_h, self.top, region_h)
    }

    /// [`Self::follow_lead`] for rows of these heights under `top`.
    fn lead_in(&self, row_h: f64, foot: f64, chip_h: f64, top: f64, region_h: f64) -> f64 {
        let lead = (row_h * 0.3).min(region_h * 0.12);
        let Some(plate) = self.plate.filter(|r| r.is_positive()) else {
            return lead;
        };
        let s = sc();
        let (p_top, p_bottom) = (plate.min.y as f64 * s, plate.max.y as f64 * s);
        // the cursor's row's top (its section label, chords and bar number) under the plate
        let least = p_bottom + 6.0 * s - top;
        // the row before's last string line and its notes above the plate
        let most = foot - chip_h / 2.0 - 2.0 * s + (p_top - top);
        lead.min(most).max(least).max(0.0)
    }

    /// Where a row's last string line sits under its top (pixels; tests).
    #[cfg(test)]
    pub(super) fn last_line_from_top(&self) -> f64 {
        self.row_h - self.foot
    }

    /// The row's height and its first string line under its top (pixels; tests).
    #[cfg(test)]
    pub(super) fn row_metrics(&self) -> (f64, f64, f64) {
        (self.row_h, self.top_m + self.stave_h, self.chip_h)
    }

    fn row_top(&self, r: usize) -> f64 {
        r as f64 * self.row_h
    }

    pub fn wheel(&mut self, notches: f32) {
        self.take_scroll();
        self.set_scroll(
            (self.scroll_px - notches as f64 * self.row_h * 0.5)
                .min(self.max_scroll_px)
                .max(0.0),
        );
        self.follow = false;
        self.idle = 0.0;
    }

    /// The scroll in pixels, and in points for the player.
    fn set_scroll(&mut self, px: f64) {
        self.scroll_px = px;
        self.scroll = (px / sc()) as f32;
    }

    /// If the scroll in points was changed from outside, the pixels follow it.
    fn take_scroll(&mut self) {
        if (self.scroll - (self.scroll_px / sc()) as f32).abs() > 1e-3 {
            self.scroll_px = px_of(self.scroll);
        }
    }

    /// A pointer position as the Python app's mouse pixels (whole).
    fn mouse_px(pos: Pos2) -> (f64, f64) {
        (px_of(pos.x).round(), px_of(pos.y).round())
    }

    /// (bar, chart time) under a point, clamped to the row it's over; None off the page.
    fn hit(&self, pos: Pos2) -> Option<(usize, f64)> {
        let (x, y) = Self::mouse_px(pos);
        if !self.region.contains(x, y) || self.rows.is_empty() {
            return None;
        }
        let r = ((y - self.top + self.scroll_px) / self.row_h).floor();
        if r < 0.0 || r as usize >= self.rows.len() {
            return None;
        }
        let row = &self.rows[r as usize];
        let (first, last) = (&self.measures[row[0]], &self.measures[*row.last()?]);
        let x = first.x.max(x.min(last.x + last.w - 1.0));
        for &i in row {
            let m = &self.measures[i];
            if m.x <= x && x < m.x + m.w {
                let frac = (x - m.x - self.pad) / (m.w - 2.0 * self.pad).max(1.0);
                return Some((i, m.start + frac.clamp(0.0, 1.0) * (m.end - m.start)));
            }
        }
        None
    }

    /// Select from t0 to t1 (either order), widened out to the beats on either side.
    fn set_sel(&mut self, chart: &Chart, t0: f64, t1: f64) {
        let (mut a, mut b) = (t0.min(t1), t0.max(t1));
        let bt = &chart.btimes;
        if !bt.is_empty() {
            let i = upper_bound(bt, a + 1e-3) as i64 - 1;
            if i >= 0 {
                a = bt[i as usize];
            }
            let j = lower_bound(bt, b - 1e-3);
            if j < bt.len() {
                b = bt[j];
            }
        }
        self.sel = Some((a, b));
    }

    /// The beat nearest a click (for seeking), or None off the page.
    fn time_at(&self, chart: &Chart, pos: Pos2) -> Option<f64> {
        let (x, y) = Self::mouse_px(pos);
        if !self.region.contains(x, y) {
            return None;
        }
        let r = ((y - self.top + self.scroll_px) / self.row_h).floor();
        if r < 0.0 || r as usize >= self.rows.len() {
            return None;
        }
        for &i in &self.rows[r as usize] {
            let m = &self.measures[i];
            if m.x <= x && x < m.x + m.w {
                let frac = (x - m.x - self.pad) / (m.w - 2.0 * self.pad).max(1.0);
                return Some(chart.snap(m.start + frac.clamp(0.0, 1.0) * (m.end - m.start)));
            }
        }
        None
    }

    // -- rhythm notation --------------------------------------------------------------------------------------

    fn draw_rhythm(&self, p: &Painter, c: &TabCtx, top: f64, r_start: f64, r_end: f64) {
        let Some(rh) = &c.chart.rhythm else { return };
        let th = t();
        let s = sc();
        let times = &rh.piece_times;
        let (i0, i1) = (
            lower_bound(times, r_start - 1e-4),
            lower_bound(times, r_end - 1e-4),
        );
        let pieces = &rh.pieces[i0..i1.max(i0)];
        let stem = ipx(24.0);
        let bottom = top + stem;
        let mid = top + stem / 2.0;
        let w = ipx(1.5).max(1.0);
        let xs: Vec<f64> = pieces
            .iter()
            .map(|pc| match pc.onset {
                Some(o) if !c.snap => self.x_of(o, None), // unsnapped: stems stay under the numbers
                _ => self.x_of(pc.t, None),
            })
            .collect();
        let mut beamed = HashSet::new();
        if c.beams {
            // runs of neighbouring eighths-or-shorter in the same beat get beamed (a rest breaks the run)
            let mut runs: Vec<Vec<usize>> = Vec::new();
            let mut run: Vec<usize> = Vec::new();
            for (k, pc) in pieces.iter().enumerate() {
                let beamable = !pc.rest && pc.flags >= 1;
                if beamable
                    && run
                        .last()
                        .is_some_and(|&l| l + 1 == k && pieces[l].beat() == pc.beat())
                {
                    run.push(k);
                } else {
                    if run.len() >= 2 {
                        runs.push(std::mem::take(&mut run));
                    }
                    run = if beamable { vec![k] } else { Vec::new() };
                }
            }
            if run.len() >= 2 {
                runs.push(run);
            }
            let thick = ipx(3.0).max(2.0);
            let mut pix = Pix::default();
            for run in &runs {
                beamed.extend(run.iter().copied());
                // one beam per level: eighths 1, sixteenths 2, 32nds 3
                for lvl in 1..=3 {
                    let yb = bottom - (lvl - 1) as f64 * 5.0 * s;
                    for (idx, &k) in run.iter().enumerate() {
                        if pieces[k].flags < lvl {
                            continue;
                        }
                        let nxt = run.get(idx + 1).copied();
                        let prv = if idx > 0 { Some(run[idx - 1]) } else { None };
                        if let Some(n) = nxt.filter(|&n| pieces[n].flags >= lvl) {
                            pix.line((xs[k], yb), (xs[n], yb), thick);
                        } else if prv.is_none_or(|pv| pieces[pv].flags < lvl) {
                            // alone at this level: a short stub
                            let d = if nxt.is_some() { 7.0 * s } else { -7.0 * s };
                            pix.line((xs[k], yb), (xs[k] + d, yb), thick);
                        }
                    }
                }
            }
            pix.draw(p, th.rhythm);
        }
        let mut prev_note_x: Option<f64> = None;
        for (k, (pc, &x)) in pieces.iter().zip(&xs).enumerate() {
            let col = if pc.rest {
                th.rest_ink(pc.t < c.now - 0.05)
            } else if pc.t >= c.now - 0.05 {
                th.rhythm
            } else {
                th.bar_line
            };
            let mut pix = Pix::default();
            if pc.rest {
                rest(&mut pix, x, mid, pc.flags);
            } else if pc.flags == -2 {
                // whole note: no stem
                ellipse(
                    p,
                    PRect::new(x - 5.0 * s, mid - 3.0 * s, 10.0 * s, 6.0 * s),
                    w,
                    false,
                    col,
                );
            } else {
                // half notes get a short stem
                let y_end = top + if pc.flags == -1 { stem / 2.0 } else { stem };
                pix.line((x, top), (x, y_end), w);
                if pc.flags >= 1 && !beamed.contains(&k) {
                    // flags
                    for lvl in 0..pc.flags {
                        let yb = bottom - lvl as f64 * 5.0 * s;
                        pix.line((x, yb), (x + 7.0 * s, yb - 6.0 * s), ipx(2.0).max(2.0));
                    }
                }
                if pc.tied
                    && c.beams
                    && let Some(px) = prev_note_x
                    && x > px
                {
                    // the tie: an arc under the two notes
                    ellipse(
                        p,
                        PRect::new(px, bottom + 2.0 * s, x - px, 10.0 * s),
                        ipx(1.5).max(1.0),
                        true,
                        col,
                    );
                }
            }
            if pc.dots > 0 {
                pix.circle((x + 6.0 * s, mid + 4.0 * s), ipx(2.0).max(2.0));
            }
            pix.draw(p, col);
            if !pc.rest {
                prev_note_x = Some(x);
            }
        }
        // triplets: a "3" under each beat that is written in triplets
        let mut k = 0;
        while k < pieces.len() {
            if pieces[k].triplet {
                let mut j = k;
                while j + 1 < pieces.len()
                    && pieces[j + 1].triplet
                    && pieces[j + 1].beat() == pieces[k].beat()
                {
                    j += 1;
                }
                put(
                    p,
                    "3",
                    (xs[k] + xs[j]) / 2.0,
                    bottom + 12.0 * s,
                    Align2::CENTER_CENTER,
                    Style::new(10.0, 700, th.rhythm),
                    None,
                );
                k = j + 1;
            } else {
                k += 1;
            }
        }
    }

    // -- drawing ----------------------------------------------------------------------------------------------

    /// The screen with the rows of tab, the selection's toolbar and caption, and the scrollbar in `groove`.
    /// Returns what was clicked.
    pub fn ui(&mut self, ui: &Ui, c: &TabCtx, well: Rect, groove: Rect) -> Vec<TabAct> {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let chart = c.chart;
        let s = sc();
        let mut acts = Vec::new();
        self.tip = None;
        self.cur_rows = (Rect::NOTHING, Rect::NOTHING);
        // (where the pointer is, for a technique mark's line: not while a drag or a selection is being made)
        let hover = ctx
            .input(|i| i.pointer.hover_pos())
            .filter(|_| self.drag.is_none() && self.sel_anchor.is_none() && c.print.is_none());
        if c.print.is_none() {
            paint::display(&p, well, Some(24.0), 6.0);
        }
        let well = PRect::of(well);
        let groove = PRect::of(groove);
        let (pad_x, pad_y) = (ipx(28.0), ipx(22.0));
        self.layout(&ctx, c, well.inflate(-2.0 * pad_x, -2.0 * pad_y));
        let d = ipx(10.0);
        let region = well.inflate(-d, -d); // rows are clipped just inside the well's edge
        self.region = region;
        self.top = well.y + pad_y;
        // (the first row starts under the toolbar's plate, so at the song's start its chords aren't under it: P54.37)
        if let Some(plate) = self.plate.filter(|r| r.is_positive() && c.print.is_none()) {
            self.top = self.top.max((plate.max.y as f64 * s).round() + 6.0 * s);
        }
        if self.measures.is_empty() {
            return acts;
        }
        if let Some((first, last)) = c.print {
            // on paper (P54.22): the rows asked for from the well's top, nothing else
            self.scroll_px = self.row_top(first);
            self.draw_rows(
                &ctx,
                &p,
                c,
                region,
                first,
                last.min(self.rows.len() - 1),
                None,
                None,
                None,
            );
            return acts;
        }
        let now = c.now;
        // the page follows what's playing: a selection (synth or the song's track, the song paused under it) as the
        // song itself; its loop going round brings the page back as the song's loop does (a seek)
        let lead = c.synth_t.unwrap_or(now);
        if let (Some(t), Some(before)) = (c.synth_t, self.synth_last)
            && t < before - 0.25
        {
            self.follow = true;
        }
        self.synth_last = c.synth_t;
        let cur_i = self.measure_index(lead).min(self.measures.len() - 1);
        let cur = self.measures[cur_i].clone();
        // follow the cursor: its row near the top of the view, with just the end of the row before above it, since
        // what's coming matters more than what's been played (owner request; the Python app kept it a third down)
        let target = (self.row_top(cur.row) - self.follow_lead(region.h)).max(0.0);
        let dt = self.last.elapsed().as_secs_f32();
        self.last = Instant::now();
        if !self.follow && self.drag.is_none() && (c.playing || c.synth_t.is_some()) {
            // a long gap between draws (another view was showing) isn't playback
            self.idle += dt.min(0.1);
            if self.idle >= RELOCK_AFTER {
                self.follow = true;
            }
        }
        self.take_scroll();
        if std::mem::take(&mut self.jump) {
            self.scroll_px = target;
            if let Some(dn) = self.nudge.take() {
                self.scroll_px = (target + dn as f64 * s).max(0.0);
                self.follow = false;
            }
        }
        if self.follow {
            let before = self.scroll_px;
            if (target - self.scroll_px).abs() > region.h * 0.75 {
                // far away (a long loop going round, a seek): straight there, not a slide through every row
                self.scroll_px = target;
            }
            self.scroll_px += (target - self.scroll_px) * (dt as f64 * 6.0).min(1.0);
            if (self.scroll_px - before).abs() > 0.05 {
                crate::repaint::request_moving(&ctx);
            }
        }
        self.max_scroll_px = (self.rows.len() as f64 * self.row_h - region.h * 0.5).max(0.0);
        self.max_scroll = (self.max_scroll_px / s) as f32;
        self.set_scroll(self.scroll_px.min(self.max_scroll_px).max(0.0));
        let row_on_screen = |r: usize| {
            let y = self.top + self.row_top(r) - self.scroll_px;
            let row = Rect::from_min_max(
                pos2((region.x / s) as f32, (y / s) as f32),
                pos2((region.right() / s) as f32, ((y + self.row_h) / s) as f32),
            )
            .intersect(region.rect());
            if r < self.rows.len() && row.is_positive() {
                row
            } else {
                Rect::NOTHING
            }
        };
        self.cur_rows = (row_on_screen(cur.row), row_on_screen(cur.row + 1));
        // (the rows being read: nothing floating may cover them, D573)
        if c.print.is_none() {
            for (r, what) in [(self.cur_rows.0, "cursor row"), (self.cur_rows.1, "next row")] {
                crate::layoutcheck::keep_clear(&ctx, r, what);
            }
        }

        // the page (P54.18): a click seeks to the beat under it; a drag across it selects, with or without Ctrl (a
        // press on the selection's edge moves that edge); Ctrl+click selects the whole bar; a right-click opens the
        // menu of what can be done there (pick.rs)
        let resp = interact(ui, region.rect(), "tab-page", Sense::click_and_drag());
        let ctrl = ui.input(|i| i.modifiers.command);
        if resp.drag_started()
            && let Some(origin) = ui
                .input(|i| i.pointer.press_origin())
                .or(resp.interact_pointer_pos())
            && let Some((bar, tm)) = self.hit(origin)
        {
            let edge = self.sel_edge_at(origin);
            self.sel_bar = Some(bar);
            self.sel_anchor = Some(edge.unwrap_or(tm));
            self.sel_press = origin;
            self.sel_live = edge.is_some();
        }
        if resp.dragged()
            && let Some(anchor) = self.sel_anchor
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let moved = (pos - self.sel_press).length();
            if self.sel_live || pick::press_outcome(ctrl, moved) == Press::Stretch {
                self.sel_live = true;
                if let Some((_, tm)) = self.hit(pos) {
                    self.set_sel(chart, anchor, tm);
                }
                ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
        }
        if resp.drag_stopped() && self.sel_anchor.take().is_some() {
            let end = resp.interact_pointer_pos().unwrap_or(self.sel_press);
            let moved = (end - self.sel_press).length();
            let live = std::mem::take(&mut self.sel_live);
            match if live {
                Press::Stretch
            } else {
                pick::press_outcome(ctrl, moved)
            } {
                Press::Stretch => acts.push(TabAct::Selected),
                // held still: a click after all
                Press::Bar => acts.extend(self.press_bar(self.sel_press)),
                Press::Seek => acts.extend(self.press_seek(chart, self.sel_press)),
            }
        }
        if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            match pick::press_outcome(ctrl, 0.0) {
                Press::Bar => acts.extend(self.press_bar(pos)),
                _ => acts.extend(self.press_seek(chart, pos)),
            }
        }
        if resp.secondary_clicked()
            && let Some(pos) = resp.interact_pointer_pos()
            && let Some((bar, tm)) = self.hit(pos)
        {
            let m = &self.measures[bar];
            let on_sel = self.sel.is_some_and(|(a, b)| a - 1e-6 <= tm && tm <= b + 1e-6);
            acts.push(TabAct::Menu {
                at: pos,
                bar: (m.start, m.end),
                bar_no: m.number,
                on_sel,
            });
        }
        // the selection's edges can be taken: the cursor says so
        if self.sel_anchor.is_none()
            && let Some(h) = hover
            && self.sel_edge_at(h).is_some()
        {
            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        // the bar under the pointer, outlined while the song is still (or Ctrl is held, or the hint is up): what a
        // click, a drag or a right-click there will take
        let hover_bar = hover
            .filter(|_| !self.menu_up)
            .and_then(|h| self.hit(h))
            .map(|(b, _)| b);
        let hint_up = self.hint.active() && self.sel.is_none() && hover_bar.is_some();
        let ghost = hover_bar.filter(|_| hint_up || ctrl || !(c.playing || c.synth_t.is_some()));

        let first = ((self.scroll_px - (self.top - region.y)) / self.row_h)
            .floor()
            .max(0.0) as usize;
        let last = (((self.scroll_px + region.bottom() - self.top) / self.row_h)
            .floor()
            .max(0.0) as usize)
            .min(self.rows.len() - 1);
        self.draw_rows(&ctx, &p, c, region, first, last, Some(cur_i), ghost, hover);
        // the hint, the first few songs (pick::Hint), over the bar under the pointer; a mark's own line first
        if hint_up
            && self.tip.is_none()
            && let (Some(b), Some(h)) = (hover_bar, hover)
            && let Some(band) = self.bar_band(b)
            && self.hint.fresh(h, ctx.input(|i| i.time))
        {
            // (painted again when its time on a resting pointer is up)
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            pick::draw_hint(&p, band, h.x, region.rect());
            self.hint.shown();
        }
        acts.extend(self.draw_sel_buttons(ui, c, well));
        self.draw_scrollbar(ui, groove, region, target);
        acts
    }

    /// Rows `first..=last` of the page (scrolled by `scroll_px`, clipped to `region`): the current bar `cur_i` lit and
    /// its cursor drawn (None on paper), the bar under the pointer outlined (`ghost`), a mark under `hover` explained.
    fn draw_rows(
        &mut self,
        ctx: &egui::Context,
        p: &Painter,
        c: &TabCtx,
        region: PRect,
        first: usize,
        last: usize,
        cur_i: Option<usize>,
        ghost: Option<usize>,
        hover: Option<Pos2>,
    ) {
        let ctx = ctx.clone();
        let th = t();
        let chart = c.chart;
        let s = sc();
        let now = c.now;
        let cur = cur_i.map(|i| self.measures[i].clone());
        let pc = p.with_clip_rect(region.rect());
        let n_strings = chart.n_strings.max(1) as i32;
        let scroll = self.scroll_px;
        // the next two note times after the cursor get a ring (not on paper)
        let mut nxt: Vec<f64> = Vec::new();
        let ahead = if cur.is_some() {
            upper_bound(&chart.gtimes, now + 0.06)
        } else {
            chart.gtimes.len()
        };
        for &tm in &chart.gtimes[ahead..] {
            if !nxt.contains(&tm) {
                nxt.push(tm);
            }
            if nxt.len() == 2 {
                break;
            }
        }
        let gap = self.line_gap;
        let lw = s.trunc().max(1.0);
        for r in first..=last {
            let row = &self.rows[r];
            let top = self.top + self.row_top(r) - scroll;
            let y0 = top + self.top_m + self.stave_h; // the highest string (the staff above it, P44.1)
            let last_m = &self.measures[*row.last().unwrap()];
            let x1 = last_m.x + last_m.w;
            // the current bar's band: from its number to just below the bottom string
            let band_top = y0 - self.stave_h - self.band_m;
            let band_h = y0 + self.staff_h + (gap * 0.45).max(self.chip_h / 2.0 + 2.0 * s) - band_top;
            let ys = |st: i32| y0 + (n_strings - 1 - st) as f64 * gap;
            for &mi in row {
                // the current bar: a lighter band on the screen
                if Some(mi) == cur_i {
                    let m = &self.measures[mi];
                    let band = PRect::new(m.x, band_top, m.w, band_h);
                    pg(&pc, th.screen_hi, |px| px.rect(band, ipx(10.0)));
                }
                if ghost == Some(mi) {
                    let m = &self.measures[mi];
                    let band = PRect::new(m.x, band_top, m.w, band_h);
                    paint::ring(
                        &pc,
                        band.rect(),
                        Some(10.0),
                        1.0,
                        th.caption.gamma_multiply(0.75),
                        false,
                    );
                }
            }
            if let Some((la_t, lb_t)) = c.loop_ab {
                // the loop: a faint accent wash, accent lines at its ends
                let mut edges = Pix::default();
                for &mi in row {
                    let m = &self.measures[mi];
                    if m.end > la_t && m.start < lb_t {
                        let la = if la_t <= m.start {
                            m.x
                        } else {
                            self.x_of(la_t, Some(m))
                        };
                        let lb = if lb_t >= m.end {
                            m.x + m.w
                        } else {
                            self.x_of(lb_t, Some(m))
                        };
                        wash(
                            &pc,
                            PRect {
                                x: int_(la),
                                y: int_(band_top),
                                w: int_(lb - la).max(1.0),
                                h: int_(band_h),
                            },
                            th.accent,
                            LOOP_WASH,
                        );
                        for (edge, te) in [(la, la_t), (lb, lb_t)] {
                            if m.start <= te && te < m.end {
                                edges.line(
                                    (int_(edge), int_(band_top)),
                                    (int_(edge), int_(band_top + band_h)),
                                    ipx(2.0).max(2.0),
                                );
                                edges.draw(&pc, th.accent);
                            }
                        }
                    }
                }
            }
            if let Some((sa_t, sb_t)) = self.sel {
                // the selection: tinted, ringed in the accent
                let mut segs: Vec<(f64, f64)> = Vec::new();
                for &mi in row {
                    let m = &self.measures[mi];
                    if m.end > sa_t && m.start < sb_t {
                        let sa = if sa_t <= m.start {
                            m.x
                        } else {
                            self.x_of(sa_t, Some(m))
                        };
                        let sb = if sb_t >= m.end {
                            m.x + m.w
                        } else {
                            self.x_of(sb_t, Some(m))
                        };
                        segs.push((sa, sb));
                    }
                }
                if !segs.is_empty() {
                    let sa = segs.iter().map(|s| s.0).fold(f64::MAX, f64::min);
                    let sb = segs.iter().map(|s| s.1).fold(f64::MIN, f64::max);
                    let bx = PRect {
                        x: int_(sa),
                        y: int_(band_top) - ipx(2.0),
                        w: ipx(8.0).max(int_(sb - sa)),
                        h: int_(band_h) + ipx(6.0),
                    };
                    wash(&pc, bx, th.accent, SEL_WASH);
                    paint::ring(&pc, bx.rect(), Some(14.0), 2.0, th.accent, false);
                }
            }
            if c.score.staff() {
                self.draw_staff(&pc, c, y0 - self.stave_h, row, r == 0);
            }
            if self.lyric_h > 0.0 {
                let y = top + self.lyric_y(c);
                let (t0, t1) = (
                    self.measures[row[0]].start,
                    self.measures[*row.last().unwrap()].end,
                );
                lyrics::draw_lyric_line(
                    &pc,
                    c.lyrics,
                    (t0, t1),
                    |t| self.x_of(t, None),
                    y,
                    x1,
                    Some(c.now),
                    self.compact,
                );
            }
            // strings and their names
            for st in 0..n_strings * c.score.tab() as i32 {
                let y = ys(st);
                pg(&pc, th.line, |px| px.line((self.left, y), (x1, y), lw));
                let name = chart.string_names.get(st as usize).copied().unwrap_or("?");
                put(
                    &pc,
                    name,
                    self.names_x,
                    y,
                    Align2::CENTER_CENTER,
                    Style::new(13.0, 800, string_color(st as usize, chart.n_strings)),
                    None,
                );
            }
            // the cursors' span: the staff's lines (P44.1) and the tab's strings
            let cur_top = if c.score.staff() {
                y0 - self.stave_h + self.stave_above - 1.5 * self.sp
            } else {
                y0 - gap * 0.64
            };
            let cur_bot = if c.score.tab() {
                y0 + self.staff_h + gap * 0.46
            } else {
                y0 - self.stave_h + self.stave_above + 5.5 * self.sp
            };
            // bar lines, and the bar numbers on their line, clear above the top string's notes
            let mut bars = Pix::default();
            let num_y = y0 - self.stave_h - ipx(if self.compact { 11.0 } else { 14.0 });
            // (the number steps aside only when the marker, 8 px over the cursor's top, reaches its line: P53.9, a
            // staff view's marker sits above the stave, clear of it)
            let cur_x = cur
                .as_ref()
                .filter(|m| m.row == r && cur_top - 8.0 * s < num_y && cur_bot > num_y - ipx(14.0))
                .map(|m| int_(self.x_of(now, Some(m))));
            for &mi in row {
                let m = &self.measures[mi];
                if c.score.tab() {
                    bars.line((int_(m.x), y0), (int_(m.x), y0 + self.staff_h), lw);
                }
            }
            if c.score.tab() {
                bars.line((int_(x1), y0), (int_(x1), y0 + self.staff_h), lw);
            }
            bars.draw(&pc, th.bar_line);
            let (r_start, r_end) = (self.measures[row[0]].start, last_m.end);
            let mut pills: Vec<PRect> = Vec::new();
            for sec in &chart.sections {
                // section names on small sunken labels at the top of the row
                if r_start <= sec.start && sec.start < r_end {
                    let label = section_label(sec).to_uppercase();
                    let st = Style::caps(10.0, th.text_2).tracked(0.1);
                    // what it is by RS's DNA, quieter after the name: "VERSE · CHORDS" (P54.10)
                    let kind = super::hints::section_tag(&chart.arr, sec)
                        .map(|k| format!("  \u{b7}  {}", k.to_uppercase()));
                    let kind_st = Style::caps(10.0, th.caption).tracked(0.1);
                    let (name_w, kind_w) = (
                        tw(&ctx, &label, st),
                        kind.as_deref().map_or(0.0, |k| tw(&ctx, k, kind_st)),
                    );
                    let pill = PRect {
                        x: int_(self.x_of(sec.start, None)) - ipx(4.0),
                        // (compact, the bar numbers' line is just under it: it sits at the row's top, P61.R3)
                        y: int_(top + if self.compact { 0.0 } else { 2.0 * s }),
                        w: name_w + kind_w + ipx(16.0),
                        h: ipx(if self.compact { 18.0 } else { 20.0 }),
                    };
                    if c.print.is_some() {
                        // (paper: a thin outline, not a label pressed into the screen)
                        pc.rect_stroke(
                            pill.rect(),
                            pt(ipx(7.0)),
                            Stroke::new(pt(lw), th.divider),
                            StrokeKind::Inside,
                        );
                    } else {
                        paint::inset(&pc, pill.rect(), Some(7.0), 2.0, Fill::Base);
                    }
                    pills.push(pill);
                    let lr = put(
                        &pc,
                        &label,
                        pill.centerx() - ((name_w + kind_w) / 2.0).floor(),
                        pill.centery(),
                        Align2::LEFT_CENTER,
                        st,
                        None,
                    );
                    if let Some(k) = &kind {
                        put(
                            &pc,
                            k,
                            lr.right(),
                            pill.centery(),
                            Align2::LEFT_CENTER,
                            kind_st,
                            None,
                        );
                    }
                }
            }
            for &mi in row {
                let m = &self.measures[mi];
                if m.number > 0 {
                    let num = m.number.to_string();
                    let num_st = Style::new(12.0, 700, th.caption);
                    let w = tw(&ctx, &num, num_st);
                    let mut at = bar_number_x(m.x + ipx(6.0), w, cur_x, 6.0 * s);
                    // (past a section's label it would meet: drawn small, "VERSE 3" sat on bar 13, R3 M6)
                    let top = num_y - th_px(&ctx, num_st) * 0.85;
                    for l in &pills {
                        if l.y + l.h > top && at < l.x + l.w && at + w > l.x {
                            at = l.x + l.w + ipx(5.0);
                        }
                    }
                    let nr = put(
                        &pc,
                        &num,
                        int_(at),
                        num_y,
                        Align2::LEFT_BOTTOM,
                        Style::new(12.0, 700, th.caption),
                        None,
                    );
                    // a phrase starting in this bar below its top level: how much of it shows (P54.39b, D579)
                    let k = c.levels.partition_point(|l| l.0 < m.start - 1e-3);
                    if let Some(&(_, f)) = c.levels.get(k).filter(|l| l.0 < m.end - 1e-3) {
                        put(
                            &pc,
                            &level_tick(f),
                            nr.right() + ipx(5.0),
                            num_y,
                            Align2::LEFT_BOTTOM,
                            Style::new(10.0, 600, th.caption.gamma_multiply(0.8)),
                            None,
                        );
                    }
                }
            }
            // chord names, above the current bar's panel
            let (c0, c1) = (
                lower_bound(&chart.ctimes, r_start),
                lower_bound(&chart.ctimes, r_end),
            );
            let mut last_name: Option<&str> = None;
            let mut last_x = -1e9f64;
            // where the last name drawn ends: chords close together (F#m F#5/C# C#m in a beat) push the next name
            // right of it instead of printing over it (owner report, Someday)
            let mut last_right = -1e9f64;
            let chords = if c.ear.is_some() {
                &chart.chords[0..0] // (ear mode: a chord's name gives it away)
            } else {
                &chart.chords[c0..c1.max(c0)]
            };
            let chord_st = Style::new(13.0, 800, th.accent_ink);
            let first = if c.ear.is_some() { 0 } else { c0 };
            for (ci, ch) in chords.iter().enumerate() {
                let at = self.x_of(Self::tt(chart, c.snap, ch.time), None);
                // (the chart's name, or the one its notes make when it has none or a wrong one: P54.9)
                let shown = chart
                    .chord_names
                    .get(first + ci)
                    .map_or(ch.name.as_str(), |s| s.as_str());
                let name: std::borrow::Cow<str> = match c.numerals {
                    Some(key) if !shown.trim().is_empty() => {
                        qrs_analysis::chordname::name_in_key(shown.trim(), key).into()
                    }
                    // (with the staff written as fingered, P49: the fingered name, the sounding one after it)
                    _ if c.score.staff() && chart.written_shift != 0 && !shown.trim().is_empty() => {
                        staff::fingered_name(chart, shown.trim()).into()
                    }
                    _ => shown.into(),
                };
                if !name.is_empty() && (last_name != Some(shown) || at - last_x > 160.0 * s) {
                    let half = tw(&ctx, &name, chord_st) / 2.0;
                    let mut cx = at.max(last_right + ipx(8.0) + half);
                    if self.compact {
                        // (the section labels are on this line too: a name that would sit on one goes after it)
                        for pl in &pills {
                            if cx + half > pl.x && cx - half < pl.right() {
                                cx = pl.right() + ipx(6.0) + half;
                            }
                        }
                    }
                    put(
                        &pc,
                        &name,
                        cx,
                        band_top - ipx(1.0),
                        Align2::CENTER_BOTTOM,
                        chord_st,
                        None,
                    );
                    last_name = Some(shown);
                    last_x = at;
                    last_right = cx + half;
                }
            }
            // the cursor, under the notes so their knock-outs mask it instead of it slicing through digits
            if let Some(cur) = cur.as_ref().filter(|m| m.row == r) {
                // a glowing line with a small marker on top
                let cx = int_(self.x_of(now, Some(cur)));
                let cw = ipx(3.0).max(2.0);
                let bar = PRect {
                    x: cx - (cw / 2.0).floor(),
                    y: int_(cur_top),
                    w: cw,
                    h: int_(cur_bot - cur_top),
                };
                paint::glow(&pc, bar.rect(), th.accent, 6.0, None, None);
                let mk = 6.0 * s;
                pg(&pc, th.accent, |px| {
                    px.rect(bar, ipx(2.0).max(1.0));
                    px.polygon(&[
                        (cx - mk, bar.y - 8.0 * s),
                        (cx + mk, bar.y - 8.0 * s),
                        (cx, bar.y - 1.0 * s),
                    ]);
                });
            }
            if let Some(stt) = c.synth_t
                && r_start <= stt
                && stt < r_end
            {
                // the synth's cursor: white, so it can't be taken for the (paused) playback cursor
                let sx = int_(self.x_of(stt, None));
                let bar = PRect {
                    x: sx - lw,
                    y: int_(cur_top),
                    w: ipx(2.0).max(2.0),
                    h: int_(cur_bot - cur_top),
                };
                pg(&pc, th.text, |px| px.rect(bar, lw));
            }
            // notes: fret numbers on knock-outs of the screen's colour; the ones being played now lit
            let (g0, g1) = (
                lower_bound(&chart.gtimes, r_start),
                if c.score.tab() {
                    lower_bound(&chart.gtimes, r_end)
                } else {
                    0 // standard notation alone: no fret numbers
                },
            );
            // the notes the level leaves out, faded (P54.39b, D579): the whole riff in view, the part in play lit
            if let Some(full) = c.ghost.filter(|_| c.score.tab() && c.ear.is_none()) {
                let (f0, f1) = (
                    lower_bound(&full.gtimes, r_start),
                    lower_bound(&full.gtimes, r_end),
                );
                let ink = th.text.gamma_multiply(0.28);
                for g in &full.glyphs[f0..f1.max(f0)] {
                    let k = lower_bound(&chart.gtimes, g.t - 1e-3);
                    let shown = chart.glyphs[k.min(chart.glyphs.len())..]
                        .iter()
                        .take_while(|h| h.t <= g.t + 1e-3)
                        .any(|h| h.string == g.string);
                    if shown {
                        continue;
                    }
                    let x = self.x_of(Self::tt(chart, c.snap, g.t), None);
                    let text_w = self.label_w(&ctx, &g.token, "");
                    let (bw, bh) = (self.chip_h.max(text_w + self.chip_pad), self.chip_h);
                    let bx = PRect {
                        x: int_(x) - (bw / 2.0).floor(),
                        y: int_(ys(g.string)) - (bh / 2.0).floor(),
                        w: bw,
                        h: bh,
                    };
                    pg(&pc, th.screen, |px| px.rect(bx, (bx.h / 2.0).floor()));
                    put(
                        &pc,
                        &g.token,
                        bx.centerx() - (text_w / 2.0).floor(),
                        bx.centery(),
                        Align2::LEFT_CENTER,
                        Style::new(self.fret_size, 700, ink),
                        None,
                    );
                }
            }
            let mut pm_runs: Vec<f64> = Vec::new();
            // each string's note before: (time, its chip's right edge)
            let mut before: HashMap<i32, (f64, f64)> = HashMap::new();
            for (gi, g) in chart.glyphs[g0..g1.max(g0)].iter().enumerate() {
                if let Some(shown) = c.ear
                    && !shown.get(g0 + gi).copied().unwrap_or(false)
                {
                    continue; // ear mode: not found yet
                }
                let x = self.x_of(Self::tt(chart, c.snap, g.t), None);
                let y = ys(g.string);
                let state = g.group.and_then(|i| c.states.get(i).copied().flatten());
                let now_note = (g.t - now).abs() <= 0.06;
                let judged = state.filter(|_| !now_note).map(judge_kind);
                let col = if now_note {
                    th.on_accent
                } else if let Some(k) = judged {
                    judge_color(k)
                } else if g.t < now - 0.06 {
                    th.caption
                } else {
                    th.text
                };
                let bend = bend_text(g);
                let text_w = self.label_w(&ctx, &g.token, &bend);
                let (bw, bh) = (self.chip_h.max(text_w + self.chip_pad), self.chip_h);
                let mut bx = PRect {
                    x: int_(x) - (bw / 2.0).floor(),
                    y: int_(y) - (bh / 2.0).floor(),
                    w: bw,
                    h: bh,
                };
                if let Some(&(pt_, pr)) = before.get(&g.string)
                    && 1e-3 < g.t - pt_
                    && g.t - pt_ < GRACE
                    && bx.x < pr + ipx(3.0)
                {
                    bx.x = pr + ipx(3.0); // a grace note (or a flam): its chip goes just after the one before
                }
                before.insert(g.string, (g.t, bx.right()));
                let tok = Style::new(self.fret_size, 800, col);
                let chip = if now_note {
                    paint::glow(
                        &pc,
                        bx.rect(),
                        th.accent,
                        6.0,
                        None,
                        Some((11.0 * self.note_k) as f32),
                    );
                    th.accent
                } else {
                    let base = if cur.as_ref().is_some_and(|m| m.start <= g.t && g.t < m.end) {
                        th.screen_hi
                    } else {
                        th.screen
                    };
                    match c.loop_ab {
                        Some((a, b)) if a <= g.t && g.t < b => mix(base, th.accent, LOOP_WASH),
                        _ => base,
                    }
                };
                pg(&pc, chip, |px| px.rect(bx, (bx.h / 2.0).floor()));
                let tr = put(
                    &pc,
                    &g.token,
                    bx.centerx() - (text_w / 2.0).floor(),
                    bx.centery(),
                    Align2::LEFT_CENTER,
                    tok,
                    None,
                );
                if let Some(k) = judged {
                    // the judgement's shape too, not only its colour (D240)
                    paint::judge_mark(&pc, bx.rect(), k, col);
                }
                if !bend.is_empty() {
                    // how far it bends, raised after the fret number, inside the chip
                    put(
                        &pc,
                        &bend,
                        tr.right() + ipx(1.0),
                        tr.centery() + ipx(2.0),
                        Align2::LEFT_BOTTOM,
                        Style::new(
                            BEND_SIZE,
                            800,
                            if now_note { th.on_accent } else { th.accent_ink },
                        ),
                        None,
                    );
                }
                if nxt.contains(&g.t) && !now_note {
                    // the next notes to play
                    paint::ring(
                        &pc,
                        bx.rect(),
                        Some((11.0 * self.note_k) as f32),
                        1.5,
                        th.accent,
                        false,
                    );
                }
                if let Some((hg, swell, wrong)) = c.held
                    && g.group == Some(hg)
                {
                    // note by note: the note the song waits at breathes; a wrong one flashes it red
                    let r = bx.rect();
                    let k = self.note_k as f32;
                    pc.rect_stroke(
                        r.expand((2.0 + 5.0 * swell) * k),
                        r.height() / 2.0 + (2.0 + 5.0 * swell) * k,
                        Stroke::new(1.5, th.accent.gamma_multiply(1.0 - 0.75 * swell)),
                        StrokeKind::Outside,
                    );
                    if wrong > 0.0 {
                        pc.rect_stroke(
                            r.expand(1.0),
                            r.height() / 2.0 + 1.0,
                            Stroke::new(2.5, th.miss.gamma_multiply(wrong)),
                            StrokeKind::Outside,
                        );
                    }
                }
                if g.tech.has(Techs::PALM_MUTE) {
                    pm_runs.push(x);
                }
                finger_mark(&pc, &bx, g.finger, th.caption);
                // a note with a mark says what it means and how to play it (P54.9)
                if self.tip.is_none()
                    && let Some(h) = hover
                    && bx.rect().expand(units::px(2.0)).contains(h)
                    && let Some(line) = super::marks::tip(&super::marks::of_note(&g.token, g.tech))
                {
                    self.tip = Some((
                        Tip::new(line),
                        Pos2::new(bx.rect().center().x, bx.rect().min.y - units::px(8.0)),
                        Align2::CENTER_BOTTOM,
                    ));
                }
            }
            // palm mute marks under the staff
            if !pm_runs.is_empty() {
                let yb = y0 + self.staff_h + ipx(14.0);
                pm_runs.sort_by(f64::total_cmp);
                let mut start = pm_runs[0];
                let mut prev = pm_runs[0];
                let it = pm_runs[1..].iter().map(|&x| Some(x)).chain(std::iter::once(None));
                for x in it {
                    if x.is_none_or(|x| x - prev > 60.0 * s) {
                        let pm = put(
                            &pc,
                            "PM",
                            start,
                            yb,
                            Align2::LEFT_CENTER,
                            Style::new(10.0, 800, th.caption),
                            None,
                        );
                        if self.tip.is_none()
                            && let Some(h) = hover
                            && pm.rect().expand(units::px(4.0)).contains(h)
                        {
                            self.tip = super::marks::tip(&[super::marks::PALM_MUTE]).map(|line| {
                                (
                                    Tip::new(line),
                                    Pos2::new(pm.rect().center().x, pm.rect().min.y - units::px(6.0)),
                                    Align2::CENTER_BOTTOM,
                                )
                            });
                        }
                        if prev - start > 30.0 * s {
                            pg(&pc, th.caption, |px| {
                                px.line((start + 20.0 * s, yb), (prev + 6.0 * s, yb), lw)
                            });
                        }
                        if let Some(x) = x {
                            start = x;
                        }
                    }
                    if let Some(x) = x {
                        prev = x;
                    }
                }
            }
            if c.notation && c.ear.is_none() && c.score.tab() && !c.score.staff() {
                self.draw_rhythm(&pc, c, y0 + self.staff_h + ipx(10.0), r_start, r_end);
            }
        }
    }

    /// A click on the page (no drag): to the beat under it; a second click into the bar clicked just before also
    /// says how to loop it (until a selection has been made once).
    fn press_seek(&mut self, chart: &Chart, pos: Pos2) -> Vec<TabAct> {
        let mut acts = Vec::new();
        if let Some(tm) = self.time_at(chart, pos) {
            acts.push(TabAct::Seek(tm));
            if let Some((bar, _)) = self.hit(pos)
                && !self.hint.learned()
                && self.again.seek(bar, Instant::now())
            {
                acts.push(TabAct::SeekAgain);
            }
        }
        acts
    }

    /// A Ctrl+click: the whole bar under it selected.
    fn press_bar(&mut self, pos: Pos2) -> Vec<TabAct> {
        let Some((bar, _)) = self.hit(pos) else {
            return Vec::new();
        };
        let m = &self.measures[bar];
        self.sel = Some((m.start, m.end));
        vec![TabAct::Selected]
    }

    /// On an edge of the selection (within a few points of it, on its row): the time of its other end, which stays
    /// put while this one is dragged.
    fn sel_edge_at(&self, pos: Pos2) -> Option<f64> {
        let (a, b) = self.sel?;
        let (bar, _) = self.hit(pos)?;
        let row = self.measures[bar].row;
        let (mx, _) = Self::mouse_px(pos);
        let tol = 6.0 * sc();
        let ma = self.measure_at(a + 1e-6)?;
        let xa = if a <= ma.start + 1e-6 {
            ma.x
        } else {
            self.x_of(a, Some(ma))
        };
        if ma.row == row && (xa - mx).abs() <= tol {
            return Some(b);
        }
        let mb = self.measure_at(b - 1e-6)?;
        let xb = if b >= mb.end - 1e-6 {
            mb.x + mb.w
        } else {
            self.x_of(b, Some(mb))
        };
        (mb.row == row && (xb - mx).abs() <= tol).then_some(a)
    }

    #[cfg(test)]
    pub fn bar_band_at(&self, t: f64) -> Option<Rect> {
        self.bar_band(self.measure_index(t))
    }

    #[cfg(test)]
    pub fn sel_side_now(&self) -> String {
        format!("{:?}", self.sel_side.map(|s| s.1))
    }

    /// A bar's band on the screen (points), when its row is in view: what the hover outline rings.
    pub fn bar_band(&self, bar: usize) -> Option<Rect> {
        let m = self.measures.get(bar)?;
        let y0 = self.top + self.row_top(m.row) - self.scroll_px + self.top_m + self.stave_h;
        let top = y0 - self.stave_h - self.band_m;
        let bottom = y0 + self.staff_h;
        if bottom < self.region.y || top > self.region.bottom() {
            return None;
        }
        Some(Rect::from_min_max(
            pos2(pt(m.x), pt(top)),
            pos2(pt(m.x + m.w), pt(bottom)),
        ))
    }

    #[cfg(feature = "shots")]
    /// The bar `k` rows down from the top of the view (screenshots: where the pointer rests for the hint).
    pub fn bar_in_view(&self, k: usize) -> Option<usize> {
        let first = (0..self.measures.len())
            .find(|&i| self.bar_band(i).is_some_and(|r| r.min.y >= pt(self.region.y)))?;
        let row = self.measures[first].row + k;
        self.measures.iter().position(|m| m.row == row)
    }

    /// A floating toolbar under the selection: what it plays from (an abalone key: a sine wave for the synth
    /// guitar, a waveform for the song's own track), then Play or Stop, Loop, Slow, Save lick and x as grey wells (owner request); and a
    /// caption saying what's selected.
    fn draw_sel_buttons(&mut self, ui: &Ui, c: &TabCtx, well: PRect) -> Vec<TabAct> {
        let mut acts = Vec::new();
        self.sel_tools = Rect::NOTHING;
        let Some((sa, sb)) = self.sel else { return acts };
        // (not while the right-click menu is up: three layers over the selected bars, P54.13)
        if (self.sel_anchor.is_some() && self.sel_live) || self.menu_up {
            return acts;
        }
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let s = sc();
        use qrs_audio::synth::SynthState;
        let slow = c.sel_slow < 0.999;
        let (play, icon) = match c.synth_state {
            SynthState::Rendering => ("Preparing…", None),
            SynthState::Playing => ("Stop", Some(Icon::Stop)),
            SynthState::Idle => ("Play", Some(Icon::Play)),
        };
        let (bh, gap, pad) = (ipx(44.0), ipx(8.0), ipx(8.0));
        let track = c.sel_track && c.track_ok;
        let slow_label = if slow {
            format!("Slow {}%", (c.sel_slow * 100.0).round_ties_even() as i64)
        } else {
            "Slow".to_string()
        };
        // (in a narrow well the key caps go, then the lick key's second word: nothing runs off or wraps)
        let room = well.w - 2.0 * ipx(12.0);
        let exit_gap = ipx(8.0);
        let mut fit = None;
        for (caps, lick) in [(true, "Save lick"), (false, "Save lick"), (false, "Save")] {
            let cap = |k: &'static str| if caps { k } else { "" };
            let w = |label: &str, key: &str, icon: bool| button_w(&ctx, label, key, 14.0, icon);
            let items: [(&str, &str, &'static str, f64); 6] = [
                ("", "", "sel_source", bh),
                (play, cap("P"), "sel_play", w(play, cap("P"), icon.is_some())),
                // (whether hearing it repeats: lit while on; it was "Loop", offered while the selection already was
                // the loop, P54.13)
                ("Repeat", "", "sel_loop", w("Repeat", "", false) + ipx(15.0)),
                // (as wide in all three states)
                (
                    &slow_label,
                    cap("S"),
                    "sel_slow",
                    w("Slow 70%", cap("S"), false) + ipx(18.0),
                ),
                // save the selection as a lick (the Saved licks page)
                (lick, cap("Ctrl S"), "lick_sel", w(lick, cap("Ctrl S"), false)),
                ("", "", "sel_clear", bh),
            ];
            let total = 2.0 * pad
                + items.iter().map(|i| i.3).sum::<f64>()
                + gap * (items.len() as f64 - 1.0)
                + exit_gap;
            let fits = total <= room;
            fit = Some((items, total));
            if fits {
                break;
            }
        }
        let Some((items, total)) = fit else { return acts };
        let h = bh + 2.0 * pad;
        // where it goes: between the rows, over the selection's first row or under its last (`place_sel_bar`)
        let fi = self.measure_index(sa + 1e-3).min(self.measures.len() - 1);
        let li = self.measure_index(sb - 1e-3).min(self.measures.len() - 1).max(fi);
        let (first, last) = (self.measures[fi].clone(), self.measures[li].clone());
        let end_of = |row: usize| {
            let m = &self.measures[*self.rows[row].last().unwrap()];
            m.x + m.w
        };
        let start_of = |row: usize| self.measures[self.rows[row][0]].x;
        let x0 = if sa <= first.start {
            first.x
        } else {
            self.x_of(sa, Some(&first))
        };
        let x1 = if sb < last.end {
            self.x_of(sb, Some(&last))
        } else {
            last.x + last.w
        };
        let one = first.row == last.row;
        let over = (x0 + if one { x1 } else { end_of(first.row) }) / 2.0;
        let under = (if one { x0 } else { start_of(last.row) } + x1) / 2.0;
        let y_of = |row: usize| self.top + self.row_top(row) - self.scroll_px;
        // over row `row`: above its chord names and section label where the row before leaves room under its strings, never on its bars
        let bot_m = self.row_h - self.top_m - self.stave_h - self.staff_h;
        let note = (self.line_gap * 0.45).max(self.chip_h / 2.0 + 2.0 * s);
        let between = |row: usize| {
            let band = y_of(row) + self.top_m - self.band_m;
            let names = band - ipx(if self.compact { 18.0 } else { 40.0 });
            let strings = y_of(row) - bot_m + note + ipx(6.0);
            int_((names - ipx(6.0) - h).max(strings).min(band - ipx(8.0) - h))
        };
        let sel_y = (
            y_of(first.row) + self.top_m - self.band_m - ipx(2.0),
            y_of(last.row) + self.row_h - bot_m + note + ipx(4.0),
        );
        let avoid: Vec<PRect> = self
            .plate
            .iter()
            .chain(&self.panels)
            .filter(|r| r.is_positive())
            .map(|r| PRect::of(*r))
            .collect();
        let keep = self
            .sel_side
            .filter(|(s, _)| *s == (sa, sb))
            .map(|(_, side)| side);
        let (bx, side) = place_sel_bar(
            (total, h),
            well,
            &avoid,
            (over, between(first.row)),
            (under, between(last.row + 1)),
            sel_y,
            keep,
        );
        if side != SelSide::Docked {
            self.sel_side = Some(((sa, sb), side));
        }
        self.sel_tools = bx.rect();
        // a plum glass of its own (D1100, owner: "a different color... so it's something to look at")
        let look = qrs_ui::theme::sel_bar(t());
        p.add(
            egui::Shadow {
                offset: [0, 0],
                blur: units::px(16.0) as u8,
                spread: units::px(2.0) as u8,
                color: look.glow,
            }
            .as_shape(bx.rect(), units::px(18.0)),
        );
        paint::raised(&p, bx.rect(), Some(18.0), 8.0, Fill::Color(look.plate), 0.0);
        paint::ring(&p, bx.rect(), Some(18.0), 1.0, look.edge, false);
        // a click on the toolbar's plate doesn't reach the tab under it
        let _ = interact(ui, bx.rect(), "sel-plate", Sense::click());
        let mut kx = bx.x + pad;
        let mut tip: Option<(PRect, String)> = None;
        for (i, (label, key, action, w)) in items.iter().enumerate() {
            if *action == "sel_clear" {
                // (the way out stands apart from the tools)
                let x = pt(kx - gap / 2.0 + exit_gap / 2.0);
                let (y0, y1) = (pt(bx.y + pad + ipx(8.0)), pt(bx.bottom() - pad - ipx(8.0)));
                p.vline(x, y0..=y1, (1.0, look.edge.gamma_multiply(0.7)));
                kx += exit_gap;
            }
            let r = PRect {
                x: kx,
                y: bx.y + pad,
                w: *w,
                h: bh,
            };
            let st = ButtonStyle {
                size: 14.0,
                r: Some(13.0),
                sunk: true,
                floor: Some(look.well),
                seed: i as u32,
                ..Default::default()
            };
            let resp = match *action {
                "sel_source" => {
                    let resp = widgets::button(
                        ui,
                        r.rect(),
                        "sel-source",
                        "",
                        "",
                        ButtonStyle {
                            size: 13.0,
                            mat: Some(Mat::Abalone),
                            sunk: false,
                            icon: Some(if track { Icon::Track } else { Icon::Synth }),
                            icon_size: 22.0,
                            enabled: c.track_ok,
                            seed: 0,
                            ..st
                        },
                    );
                    if resp.hovered() {
                        tip = Some((
                            r,
                            if !c.track_ok {
                                "Plays the synth guitar (no song audio)".into()
                            } else if track {
                                "Plays the song  ·  click: the synth".into()
                            } else {
                                "Plays the synth guitar  ·  click: the song".into()
                            },
                        ));
                    }
                    resp
                }
                "sel_play" => widgets::button(
                    ui,
                    r.rect(),
                    "sel-play",
                    label,
                    key,
                    // (quiet: the transport's Play is the page's main key, P54.13)
                    ButtonStyle { icon, ..st },
                ),
                "sel_loop" => widgets::button(
                    ui,
                    r.rect(),
                    "sel-loop",
                    label,
                    "",
                    ButtonStyle {
                        active: c.sel_loop,
                        ..st
                    },
                ),
                "sel_slow" => widgets::button(
                    ui,
                    r.rect(),
                    "sel-slow",
                    label,
                    key,
                    ButtonStyle { active: slow, ..st },
                ),
                "lick_sel" => widgets::button(ui, r.rect(), "sel-lick", label, key, st),
                _ => {
                    // red (owner: "so people know, okay, I can exit from there")
                    let resp = widgets::button(
                        ui,
                        r.rect(),
                        "sel-clear",
                        "",
                        "",
                        ButtonStyle {
                            size: 13.0,
                            icon: Some(Icon::X),
                            icon_size: 18.0,
                            floor: Some(look.exit),
                            color: Some(look.exit_ink),
                            ..st
                        },
                    );
                    if resp.hovered() {
                        tip = Some((r, "Closes this and lets the selection go (Esc)".into()));
                    }
                    resp
                }
            };
            if resp.clicked() {
                acts.push(TabAct::Act(action));
            }
            kx += w + gap;
        }
        if let Some((r, tip)) = tip {
            // what the first key does, over it (the one plate, P57.3)
            let tip = Tip::parse(&tip);
            let area = Rect::from_min_max(
                pos2(well.rect().min.x + units::px(8.0), f32::MIN),
                pos2(well.rect().max.x - units::px(8.0), f32::MAX),
            );
            // (under the bar where it's at the well's top: no room over it)
            let above = bx.rect().min.y - well.rect().min.y > units::px(50.0);
            let (y, anchor) = if above {
                (bx.rect().min.y - units::px(8.0), Align2::CENTER_BOTTOM)
            } else {
                (bx.rect().max.y + units::px(8.0), Align2::CENTER_TOP)
            };
            qrs_ui::tip::draw(&p, &tip, pos2(r.rect().center().x, y), anchor, area);
        }
        acts
    }

    /// A sunken groove beside the screen with a raised thumb and an accent mark where the cursor is; when you've
    /// scrolled away, a lock key in its middle goes back to following the cursor. `cursor_scroll` in pixels.
    fn draw_scrollbar(&mut self, ui: &Ui, groove: PRect, region: PRect, cursor_scroll: f64) {
        let p = ui.painter().clone();
        let th = t();
        if self.max_scroll_px <= 0.0 {
            self.follow = true;
            self.drag = None;
            paint::inset(&p, groove.rect(), None, 3.0, Fill::Base);
            return;
        }
        let max_scroll = self.max_scroll_px;
        let thumb_h = ipx(40.0).max(int_(groove.h * region.h / (max_scroll + region.h)));
        let room = groove.h - thumb_h;
        let thumb = PRect {
            x: groove.x,
            y: groove.y + int_(room * self.scroll_px / max_scroll),
            w: groove.w,
            h: thumb_h,
        };
        let resp = interact(
            ui,
            groove.inflate(ipx(10.0), 0.0).rect(),
            "tab-scroll",
            Sense::click_and_drag(),
        );
        if let Some(pos) = resp.interact_pointer_pos()
            && resp.is_pointer_button_down_on()
        {
            let (mx, my) = Self::mouse_px(pos);
            if self.drag.is_none() {
                self.follow = false;
                self.idle = 0.0;
                if !thumb.contains(mx, my) {
                    // click the track: the thumb jumps there
                    let frac = (my - thumb.h / 2.0 - groove.y) / room.max(1.0);
                    self.set_scroll((frac * max_scroll).min(max_scroll).max(0.0));
                }
                self.drag = Some((my, self.scroll_px));
            } else if let Some((y0, s0)) = self.drag {
                self.set_scroll(
                    (s0 + (my - y0) * max_scroll / room.max(1.0))
                        .min(max_scroll)
                        .max(0.0),
                );
                self.idle = 0.0;
            }
        } else {
            self.drag = None;
        }
        let hot = self.drag.is_some() || resp.hovered();
        let cy = groove.y + room * (cursor_scroll / max_scroll).min(1.0) + thumb_h / 2.0;
        widgets::scroll_groove(
            &p,
            groove.rect(),
            thumb.rect(),
            Some(pt(int_(cy))),
            hot,
            // (a glass thumb like the sliders': the tortoiseshell was a fifth material beside the transport, a brown
            // blob in Daylight, round 3 L6, D565)
            None,
        );
        if hot {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if self.follow {
            return;
        }
        let (lw_, lh) = (ipx(34.0), ipx(34.0));
        let lock = PRect {
            x: groove.centerx() - (lw_ / 2.0).floor(),
            y: region.centery() - (lh / 2.0).floor(),
            w: lw_,
            h: lh,
        };
        let lr = widgets::round_button(
            ui,
            lock.rect(),
            "tab-lock",
            Icon::Lock,
            16.0,
            RoundKind::Stone,
            false,
        );
        if lr.clicked() {
            self.follow = true;
        }
        if lr.hovered() {
            let st = Style::new(13.0, 700, th.text);
            let (pw, ph) = (tw(ui.ctx(), "Follow playback", st) + ipx(28.0), ipx(34.0));
            let pill = PRect {
                x: lock.x - ipx(10.0) - pw,
                y: lock.centery() - (ph / 2.0).floor(),
                w: pw,
                h: ph,
            };
            paint::raised(&p, pill.rect(), Some(14.0), 4.0, Fill::Base, 0.0);
            put(
                &p,
                "Follow playback",
                pill.centerx(),
                pill.centery(),
                Align2::CENTER_CENTER,
                st,
                None,
            );
        }
    }
}

/// A rest centred on (x, ym) (pixels), as `TabView._rest` draws it.
fn rest(pix: &mut Pix, x: f64, ym: f64, flags: i32) {
    let s = sc();
    if flags <= -1 {
        // whole rest hangs below a line, half rest sits on it
        let y = if flags == -2 { ym - 4.0 * s } else { ym };
        let line_y = if flags == -2 { ym } else { ym + 4.0 * s };
        pix.rect(PRect::new(x - 5.0 * s, y, 10.0 * s, 4.0 * s), 0.0);
        pix.line((x - 8.0 * s, line_y), (x + 8.0 * s, line_y), 1.0);
    } else if flags == 0 {
        // quarter rest: a zigzag
        let pts: Vec<(f64, f64)> = [(-2.0, -10.0), (3.0, -4.0), (-2.0, 1.0), (3.0, 6.0), (-1.0, 10.0)]
            .iter()
            .map(|(dx, dy)| (x + dx * s, ym + dy * s))
            .collect();
        pix.lines(&pts, ipx(2.0).max(2.0));
    } else {
        // eighth / sixteenth / 32nd rest: a slash with one hook per level
        pix.line(
            (x + 3.0 * s, ym - 7.0 * s),
            (x - 2.0 * s, ym + 8.0 * s),
            ipx(1.5).max(1.0),
        );
        for lvl in 0..flags.min(3) {
            pix.circle(
                (
                    x - 2.0 * s - lvl as f64 * 1.5 * s,
                    ym - 5.0 * s + lvl as f64 * 5.0 * s,
                ),
                ipx(2.5).max(2.0),
            );
        }
    }
}

/// The fretting finger the chart gives a single note (P54.10, D251), small and grey at the chip's lower right ("T" the
/// thumb), half below it so it keeps clear of the chip after; off with Settings › Display › Fretting fingers.
fn finger_mark(pc: &Painter, chip: &PRect, finger: i32, col: Color32) {
    let Some(txt) = super::hints::finger_text(finger) else {
        return;
    };
    if !super::hints::fingers_on() {
        return;
    }
    put(
        pc,
        txt,
        chip.right() - ipx(1.0),
        chip.bottom() + ipx(3.0),
        Align2::LEFT_BOTTOM,
        Style::new(9.5, 700, col),
        None,
    );
}

/// A judgement's name, as `judge_color` and `paint::judge_mark` take it.
pub(crate) fn judge_kind(j: qrs_analysis::Judgement) -> &'static str {
    match j {
        qrs_analysis::Judgement::Hit => "hit",
        qrs_analysis::Judgement::Late => "late",
        qrs_analysis::Judgement::Early => "early",
        qrs_analysis::Judgement::Miss => "miss",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_number_steps_out_from_under_the_now_marker() {
        // the number at 106..120, the marker 6 either side of the cursor
        assert_eq!(bar_number_x(106.0, 14.0, None, 6.0), 106.0);
        assert_eq!(bar_number_x(106.0, 14.0, Some(300.0), 6.0), 106.0);
        assert_eq!(bar_number_x(106.0, 14.0, Some(101.0), 6.0), 110.0);
        assert_eq!(bar_number_x(106.0, 14.0, Some(112.0), 6.0), 121.0);
        // (just clear of it on either side: left where it is)
        assert_eq!(bar_number_x(106.0, 14.0, Some(97.0), 6.0), 106.0);
        assert_eq!(bar_number_x(106.0, 14.0, Some(129.0), 6.0), 106.0);
    }

    fn lit(pix: &Pix) -> std::collections::BTreeSet<(i32, i32)> {
        let mut out = std::collections::BTreeSet::new();
        for &[x0, y0, x1, y1] in &pix.0 {
            for y in y0..y1 {
                for x in x0..x1 {
                    out.insert((x, y));
                }
            }
        }
        out
    }

    #[test]
    fn pygame_shapes() {
        // pygame-ce 2.5: circle((10, 10), 2) lights a 4 x 4 block less its corners
        let mut pix = Pix::default();
        pix.circle((10.7, 10.2), 2.0);
        let want: std::collections::BTreeSet<(i32, i32)> = [
            (9, 8),
            (10, 8),
            (8, 9),
            (9, 9),
            (10, 9),
            (11, 9),
            (8, 10),
            (9, 10),
            (10, 10),
            (11, 10),
            (9, 11),
            (10, 11),
        ]
        .into_iter()
        .collect();
        assert_eq!(lit(&pix), want);
        // a 2 px line across 10..=11, its ends included; 3 px centred
        let mut pix = Pix::default();
        pix.line((10.2, 2.5), (10.2, 20.5), 2.0);
        assert_eq!(lit(&pix).len(), 2 * 19);
        assert!(lit(&pix).contains(&(11, 20)) && !lit(&pix).contains(&(9, 2)));
        let mut pix = Pix::default();
        pix.line((2.0, 10.0), (20.0, 10.0), 3.0);
        assert!(lit(&pix).contains(&(2, 9)) && lit(&pix).contains(&(20, 11)) && lit(&pix).len() == 3 * 19);
        // a rounded rect's corner is its circle's quadrant: 22 x 22, r 11, as pygame (368 pixels)
        let mut pix = Pix::default();
        pix.rect(
            PRect {
                x: 3.0,
                y: 4.0,
                w: 22.0,
                h: 22.0,
            },
            11.0,
        );
        assert_eq!(lit(&pix).len(), 368);
        // the polygon (the cursor's marker), as pygame fills (4,4) (16,4) (10,11)
        let mut pix = Pix::default();
        pix.polygon(&[(4.0, 4.0), (16.0, 4.0), (10.0, 11.0)]);
        let l = lit(&pix);
        assert_eq!(l.len(), 62);
        assert!(l.contains(&(4, 4)) && l.contains(&(16, 4)) && l.contains(&(10, 11)));
        assert!(!l.contains(&(9, 11)) && !l.contains(&(11, 11)) && l.contains(&(16, 5)));
    }

    #[test]
    fn inflate_like_pygame() {
        let r = PRect {
            x: 28.0,
            y: 143.0,
            w: 960.0,
            h: 633.0,
        };
        let i = r.inflate(-11.0, -10.0);
        assert_eq!((i.x, i.y, i.w, i.h), (33.0, 148.0, 949.0, 623.0));
        assert_eq!(r.centerx(), 508.0);
    }

    /// A selected stretch playing (the synth or the song's track, the song paused at its start): the page
    /// follows it down, as it follows the song, and comes back up when its loop goes round.
    #[test]
    fn the_page_follows_a_playing_selection() {
        use qrs_formats::{Arrangement, Note};
        let mut arr = Arrangement::new("Lead");
        arr.song_length = 120.0;
        arr.notes = (0..230)
            .map(|i| Note::new(1.0 + i as f64 * 0.5, i % 6, 3))
            .collect();
        let nota = crate::player::Nota {
            show: false,
            snap: false,
            rests: true,
            beams: true,
            triplets: true,
        };
        let chart = Chart::new(arr, 120.0, &nota);
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let mut tv = TabView::default();
        let draw = |tv: &mut TabView, synth_t: Option<f64>| {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                let c = TabCtx {
                    chart: &chart,
                    states: &[],
                    now: 1.0,
                    loop_ab: None,
                    synth_t,
                    synth_state: qrs_audio::synth::SynthState::Playing,
                    playing: false,
                    notation: false,
                    snap: false,
                    beams: true,
                    sel_loop: true,
                    sel_slow: 1.0,
                    sel_track: false,
                    track_ok: false,
                    ear: None,
                    held: None,
                    numerals: None,
                    score: Score::Tab,
                    print: None,
                    lyrics: &[],
                    ghost: None,
                    levels: &[],
                };
                let well = Rect::from_min_size(egui::pos2(28.0, 143.0), egui::vec2(960.0, 400.0));
                let groove = Rect::from_min_size(egui::pos2(1002.0, 143.0), egui::vec2(10.0, 400.0));
                tv.ui(ui, &c, well, groove);
            });
            out.textures_delta.clear();
        };
        draw(&mut tv, None);
        let top = tv.scroll;
        draw(&mut tv, Some(80.0));
        let down = tv.scroll;
        assert!(down > top + 100.0, "the page stayed at {top} → {down}");
        // scrolled away, then the loop goes round to its start: the page comes back with it
        tv.wheel(3.0);
        draw(&mut tv, Some(90.0));
        draw(&mut tv, Some(20.0));
        assert!(
            tv.follow && tv.scroll < down,
            "after the loop went round: {}",
            tv.scroll
        );
    }

    #[test]
    fn the_tabs_shape_bends_without_the_zoom() {
        use qrs_formats::{Arrangement, Note};
        let mut arr = Arrangement::new("Lead");
        arr.song_length = 60.0;
        arr.notes = (0..110)
            .map(|i| Note::new(1.0 + i as f64 * 0.5, i % 6, 3))
            .collect();
        let nota = crate::player::Nota {
            show: true,
            snap: false,
            rests: true,
            beams: true,
            triplets: true,
        };
        let chart = Chart::new(arr, 60.0, &nota);
        let ctx = egui::Context::default();
        ctx.begin_pass(Default::default());
        let out = {
            let ctx = &ctx;
            let content = PRect::new(40.0, 40.0, 900.0, 600.0);
            let layout = |tv: &mut TabView| {
                let c = TabCtx {
                    chart: &chart,
                    states: &[],
                    now: 0.0,
                    loop_ab: None,
                    synth_t: None,
                    synth_state: qrs_audio::synth::SynthState::Idle,
                    playing: false,
                    notation: true,
                    snap: false,
                    beams: true,
                    sel_loop: false,
                    sel_slow: 1.0,
                    sel_track: false,
                    track_ok: false,
                    ear: None,
                    held: None,
                    numerals: None,
                    score: Score::Tab,
                    print: None,
                    lyrics: &[],
                    ghost: None,
                    levels: &[],
                };
                tv.layout(ctx, &c, content);
                (tv.row_h, tv.line_gap, tv.rows.len(), tv.chip_h)
            };
            vec![
                layout(&mut TabView::default()),
                layout(&mut TabView::shaped(1.0, 1.0, true)),
                layout(&mut TabView::shaped(0.6, 1.0, false)),
                layout(&mut TabView::shaped(1.0, 1.5, false)),
                layout(&mut TabView::shaped(1.0, 0.6, false)),
            ]
        };
        ctx.end_pass().textures_delta.clear();
        let [plain, compact, narrow, tall, close] = out[..] else {
            panic!()
        };
        // compact: shorter rows, closer strings, the same bars to a row
        assert!(compact.0 < plain.0 * 0.8 && compact.1 < plain.1 && compact.2 == plain.2);
        // narrower bars: more to a row, the rows as tall
        assert!(narrow.2 < plain.2 && narrow.0 == plain.0);
        // the strings apart or closer: the bars as wide
        assert!(tall.1 > plain.1 && tall.2 == plain.2 && close.1 < plain.1);
        // strings closer than the chips are tall: the chips shrink to fit between them
        assert!(close.3 <= close.1 && plain.3 == 22.0);
    }

    /// P54.27 (D457): bars the same width. Each row's bars share one width, never narrower than any of them needs;
    /// the page's count is what the busiest nine bars in ten allow; a busier bar's row takes fewer bars.
    #[test]
    fn bars_the_same_width_pack_by_the_busiest() {
        let check = |need: &[f64], row_w: f64| {
            let rows = pack_even(need, row_w);
            let mut seen = Vec::new();
            for (row, w) in &rows {
                for &i in row {
                    assert!(*w + 1e-9 >= need[i], "bar {i}: {w} < {}", need[i]);
                    seen.push(i);
                }
                assert!(row.len() as f64 * w <= row_w + 1e-6);
            }
            assert_eq!(
                seen,
                (0..need.len()).collect::<Vec<_>>(),
                "every bar once, in order"
            );
            rows
        };
        // all alike: ten to a row, a tenth of the row each, the last row as wide a bar and short
        let rows = check(&[100.0; 25], 1000.0);
        assert_eq!(rows.iter().map(|r| r.0.len()).collect::<Vec<_>>(), [10, 10, 5]);
        assert!(rows.iter().all(|r| (r.1 - 100.0).abs() < 1e-9));
        // a sparse bar (fewer notes) is as wide as the others
        let mut need = vec![100.0; 20];
        need[3] = 40.0;
        let rows = check(&need, 1000.0);
        assert_eq!(rows[0].0.len(), 10);
        assert!((rows[0].1 - 100.0).abs() < 1e-9);
        // one busy bar: its row takes two bars (each 500 wide); the rows before it fill the page; the rest keep ten
        let mut need = vec![100.0; 40];
        need[13] = 400.0;
        let rows = check(&need, 1000.0);
        let r13 = rows.iter().find(|r| r.0.contains(&13)).unwrap();
        assert_eq!(r13.0.len(), 2);
        assert!((r13.1 - 500.0).abs() < 1e-9);
        assert!(rows.iter().filter(|r| r.0.len() == 10).count() >= 2);
        for (row, w) in &rows[..rows.len() - 1] {
            assert!(
                (row.len() as f64 * w - 1000.0).abs() < 1e-6,
                "full rows fill the page"
            );
        }
        // a song of busy bars: fewer to a row everywhere; nothing at all: one empty row
        let rows = check(&[400.0; 6], 1000.0);
        assert!(rows.iter().all(|r| r.0.len() == 2));
        assert_eq!(pack_even(&[], 1000.0).len(), 1);
        // a bar as wide as the row: alone
        let rows = check(&[100.0, 1000.0, 100.0], 1000.0);
        assert_eq!(rows.iter().map(|r| r.0.len()).collect::<Vec<_>>(), [1, 1, 1]);
    }

    /// P54.27: with bars the same width the tab's layout gives every bar of a row one width in each mode, compact
    /// or not, with lyrics; notes keep their places in time within a bar.
    #[test]
    fn the_tab_lays_out_bars_the_same_width() {
        use qrs_formats::model::Beat;
        use qrs_formats::{Arrangement, Note};
        let mut arr = Arrangement::new("Lead");
        arr.song_length = 66.0;
        arr.beats = (0..128)
            .map(|i| Beat {
                time: 1.0 + i as f64 * 0.5,
                measure: if i % 4 == 0 { i / 4 + 1 } else { -1 },
            })
            .collect();
        // bars of 1, 4 and 16 notes
        let mut notes = Vec::new();
        for bar in 0..32 {
            let n = [1, 4, 16][bar % 3];
            for k in 0..n {
                notes.push(Note::new(
                    1.0 + bar as f64 * 2.0 + k as f64 * 2.0 / n as f64,
                    k % 6,
                    5,
                ));
            }
        }
        arr.notes = notes;
        let nota = crate::player::Nota {
            show: true,
            snap: false,
            rests: true,
            beams: true,
            triplets: true,
        };
        let chart = Chart::new(arr, 66.0, &nota);
        let ctx = egui::Context::default();
        ctx.begin_pass(Default::default());
        {
            let ctx = &ctx;
            let content = PRect::new(40.0, 40.0, 900.0, 600.0);
            for score in [Score::Tab, Score::Both, Score::Staff] {
                for compact in [false, true] {
                    let lay = |even: bool| {
                        let mut tv = TabView {
                            even,
                            ..TabView::shaped(1.0, 1.0, compact)
                        };
                        let c = TabCtx {
                            chart: &chart,
                            states: &[],
                            now: 0.0,
                            loop_ab: None,
                            synth_t: None,
                            synth_state: qrs_audio::synth::SynthState::Idle,
                            playing: false,
                            notation: true,
                            snap: false,
                            beams: true,
                            sel_loop: false,
                            sel_slow: 1.0,
                            sel_track: false,
                            track_ok: false,
                            ear: None,
                            held: None,
                            numerals: None,
                            score,
                            lyrics: &[],
                            ghost: None,
                            levels: &[],
                            print: None,
                        };
                        tv.layout(ctx, &c, content);
                        tv
                    };
                    let (off, on) = (lay(false), lay(true));
                    assert_eq!(on.measures.len(), off.measures.len());
                    // bars of 1 and 16 notes differ when spaced by what they hold
                    let w = |tv: &TabView, i: usize| tv.measures[i].w;
                    assert!(w(&off, 2) > w(&off, 0) * 1.3, "{score:?} {compact}");
                    for (r, row) in on.rows.iter().enumerate() {
                        let w0 = w(&on, row[0]);
                        for &i in row {
                            assert!((w(&on, i) - w0).abs() < 1e-6, "{score:?} {compact}: row {r}");
                            assert_eq!(on.measures[i].row, r);
                        }
                    }
                    // a note half way through a bar is drawn half way across it
                    let m = &on.measures[2];
                    let mid = on.x_of((m.start + m.end) / 2.0, Some(m));
                    assert!((mid - (m.x + m.w / 2.0)).abs() < 1e-6);
                }
            }
        }
        ctx.end_pass().textures_delta.clear();
    }

    /// P54.21: the lyric line takes a line of its own only when there are words to show; under the staff (in its
    /// band, above the tab's gap) with a staff, at the row's foot with the tab alone, and the rows reflow for it.
    #[test]
    fn the_lyric_line_has_its_own_room() {
        use qrs_formats::lyrics::{RawSyllable, build_lines};
        use qrs_formats::{Arrangement, Note};
        let mut arr = Arrangement::new("Lead");
        arr.song_length = 60.0;
        arr.notes = (0..80)
            .map(|i| Note::new(1.0 + i as f64 * 0.5, i % 6, 3))
            .collect();
        let nota = crate::player::Nota {
            show: true,
            snap: false,
            rests: true,
            beams: true,
            triplets: true,
        };
        let chart = Chart::new(arr, 60.0, &nota);
        let words: Vec<RawSyllable> = (0..20)
            .map(|i| RawSyllable {
                time: 2.0 + i as f64,
                length: 0.4,
                text: "la".into(),
                pitch: None,
            })
            .collect();
        let lines = build_lines(&words);
        let ctx = egui::Context::default();
        ctx.begin_pass(Default::default());
        let out = {
            let ctx = &ctx;
            let content = PRect::new(40.0, 40.0, 900.0, 600.0);
            let layout = |score: Score, lyrics: &[qrs_formats::lyrics::Line], compact: bool| {
                let mut tv = TabView::shaped(1.0, 1.0, compact);
                let c = TabCtx {
                    chart: &chart,
                    states: &[],
                    now: 0.0,
                    loop_ab: None,
                    synth_t: None,
                    synth_state: qrs_audio::synth::SynthState::Idle,
                    playing: false,
                    notation: true,
                    snap: false,
                    beams: true,
                    sel_loop: false,
                    sel_slow: 1.0,
                    sel_track: false,
                    track_ok: false,
                    ear: None,
                    held: None,
                    numerals: None,
                    score,
                    lyrics,
                    ghost: None,
                    levels: &[],
                    print: None,
                };
                tv.layout(ctx, &c, content);
                (
                    tv.row_h,
                    tv.lyric_h,
                    tv.lyric_y(&c),
                    tv.top_m + tv.stave_h,
                    tv.rows.len(),
                )
            };
            let mut v = Vec::new();
            for score in [Score::Tab, Score::Both, Score::Staff] {
                for compact in [false, true] {
                    v.push((
                        score,
                        compact,
                        layout(score, &[], compact),
                        layout(score, &lines, compact),
                    ));
                }
            }
            v
        };
        ctx.end_pass().textures_delta.clear();
        for (score, compact, off, on) in out {
            assert_eq!(off.1, 0.0, "{score:?}: no words, no line");
            assert!(on.1 >= ipx(if compact { 20.0 } else { 24.0 }), "{score:?}");
            // the row grows by the line exactly; the bars to a row stay
            assert!((on.0 - off.0 - on.1).abs() < 1e-9, "{score:?} {compact}");
            assert_eq!(on.4, off.4);
            let (y, top_string) = (on.2, on.3);
            if score.staff() {
                // in the staff's band: above the tab's top string (with its chips' half height and a gap)
                assert!(y + on.1 / 2.0 <= top_string, "{score:?}");
                // and below where the staff without the line ended its band (the line is added under it)
                assert!(y - on.1 / 2.0 >= off.3 - ipx(14.0) - 1e-9, "{score:?}");
            } else {
                // under the tab, at the row's foot
                assert!(y > top_string && y + on.1 / 2.0 <= on.0, "{score:?}");
            }
        }
    }
}
