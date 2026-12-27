//! One neck for every strip of the quickRS Widget (P54.25, D401; new in quickRS). The scale, the chord, HOLD (LIVE,
//! ONE and FOUR's short necks) and HEAT all draw their board with `Neck`: the same nut, frets, inlays, strings and
//! fret numbers, and one dot rule. A neck shows 12 frets that follow what matters (`Span::Follow`, the default), or
//! the whole neck, nut to fret 24 (`Span::Whole`), picked with the `12 | 24` pill at each strip's top right. In
//! Follow a drag on the neck or the mouse wheel over it moves the window along the neck (`Window::pan`); following
//! starts again `RESUME` after the last move.

use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Align2, Color32, Pos2, Rect, Stroke};
use qrs_ui::text::Style;

use super::{FRET_NUMBERS, NUT_W, pal, pil_text};

/// Frets in view following, and the neck's last fret.
pub const SPAN: f32 = 12.0;
pub const FRETS: f32 = 24.0;
/// A neck moved by hand is left where it is this long before it follows again.
pub const RESUME: Duration = Duration::from_secs(4);
/// A note's dot (radius, widget points at size 1): a third of a fret, kept between these.
pub const DOT_MIN: f32 = 5.0;
pub const DOT_MAX: f32 = 9.0;
/// A dot gets its digit or name only when it's at least this many screen pixels across its radius (D402); smaller,
/// it's plain colour.
pub const LABEL_PX: f32 = 6.0;
/// The smallest text the widget draws (points at size 1, D403).
pub const TEXT_MIN: f32 = 9.0;

/// What a strip's neck shows: 12 frets following, or the whole neck.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Span {
    #[default]
    Follow,
    Whole,
}

impl Span {
    pub fn frets(self) -> f32 {
        match self {
            Span::Follow => SPAN,
            Span::Whole => FRETS,
        }
    }
}

/// The first fret in view, kept so 12 frets fit on the neck.
pub fn clamp_from(f: f32) -> f32 {
    f.clamp(0.0, FRETS - SPAN)
}

/// Where a following neck starts: two frets below what matters (`follow`), unless it was moved by hand in the last
/// `RESUME`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Window {
    pub from: f32,
    moved: Option<Instant>,
}

impl Window {
    /// Follow `target` (the lowest and highest fret that matter): left alone while it's all in view; else the window
    /// starts two frets below its lowest. Nothing while the neck was moved by hand in the last `RESUME`.
    pub fn follow(&mut self, target: Option<(i32, i32)>, now: Instant) {
        if self.panned(now) {
            return;
        }
        self.moved = None;
        let Some((lo, hi)) = target else { return };
        let lo = lo.max(1) as f32;
        let hi = (hi as f32).max(lo);
        if lo < self.from + 1.0 || hi > self.from + SPAN {
            self.from = clamp_from(lo - 2.0).round();
        }
    }

    /// Moved by hand `frets` along the neck (a drag or the wheel).
    pub fn pan(&mut self, frets: f32, now: Instant) {
        self.from = clamp_from(self.from + frets);
        self.moved = Some(now);
    }

    /// Whole frets in view once a drag ends.
    pub fn settle(&mut self) {
        self.from = clamp_from(self.from.round());
    }

    /// Moved by hand in the last `RESUME`.
    pub fn panned(&self, now: Instant) -> bool {
        self.moved
            .is_some_and(|m| now.saturating_duration_since(m) < RESUME)
    }
}

/// A neck's geometry on its board (the widget's points): `n` strings, low at the bottom, frets `from` to
/// `from + span`, the open strings in a column left of the nut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Neck {
    pub board: Rect,
    pub n: usize,
    pub from: f32,
    pub span: f32,
}

impl Neck {
    pub fn new(board: Rect, n: usize, span: Span, from: f32) -> Neck {
        let from = match span {
            Span::Follow => clamp_from(from),
            Span::Whole => 0.0,
        };
        Neck {
            board,
            n: n.max(1),
            from,
            span: span.frets(),
        }
    }

    /// FOUR's short necks: `span` frets from `from`.
    pub fn short(board: Rect, n: usize, from: f32, span: f32) -> Neck {
        Neck {
            board,
            n: n.max(1),
            from,
            span,
        }
    }

    pub fn x0(&self) -> f32 {
        self.board.min.x + NUT_W
    }

    pub fn x1(&self) -> f32 {
        self.board.max.x - 3.0
    }

    /// A fret's width.
    pub fn fw(&self) -> f32 {
        (self.x1() - self.x0()) / self.span
    }

    fn margin(&self) -> f32 {
        8.0
    }

    /// The space between two strings.
    pub fn gap(&self) -> f32 {
        (self.board.height() - 2.0 * self.margin()) / (self.n - 1).max(1) as f32
    }

    /// String `s`'s height (0 the lowest, at the bottom).
    pub fn sy(&self, s: usize) -> f32 {
        let s = s.min(self.n - 1);
        self.board.min.y + self.margin() + (self.n - 1 - s) as f32 * self.gap()
    }

    /// Fret wire `f`'s x.
    pub fn wire(&self, f: f32) -> f32 {
        self.x0() + (f - self.from) * self.fw()
    }

    /// Where a note on fret `f` goes (0: the open string's column left of the nut).
    pub fn fx(&self, f: i32) -> f32 {
        if f == 0 {
            self.board.min.x + NUT_W / 2.0
        } else {
            self.wire(f as f32 - 0.5)
        }
    }

    /// Fret `f` is in view (an open string always is).
    pub fn shows(&self, f: i32) -> bool {
        f == 0 || (f > 0 && f as f32 - 0.5 >= self.from && f as f32 - 0.5 <= self.from + self.span)
    }

    /// The one dot rule (D402): a third of a fret, no wider than half the space between strings, 5 to 9 points.
    pub fn dot_r(&self) -> f32 {
        (self.fw() * 0.34).min(self.gap() * 0.48).clamp(DOT_MIN, DOT_MAX)
    }

    /// The frets numbered under the neck: every fret in view on 12, the inlaid ones on the whole neck.
    pub fn numbered(&self) -> Vec<i32> {
        let lo = self.from.floor() as i32 + 1;
        let hi = (self.from + self.span).ceil() as i32;
        if self.span <= SPAN {
            (lo..=hi.min(24)).collect()
        } else {
            FRET_NUMBERS.to_vec()
        }
    }

    /// The painter for fret `f`'s dots: the frets' clipped to the board, the open strings' not.
    pub fn painter(&self, p: &egui::Painter, at: &impl Fn(f32, f32) -> Pos2, f: i32) -> egui::Painter {
        if f == 0 {
            p.clone()
        } else {
            p.with_clip_rect(self.clip(at))
        }
    }

    fn clip(&self, at: &impl Fn(f32, f32) -> Pos2) -> Rect {
        Rect::from_min_max(
            at(self.x0() - 0.5, self.board.min.y),
            at(self.x1() + 0.5, self.board.max.y + 16.0),
        )
    }

    /// The board: inlays (not where `covered(fret, y)` says a dot goes: they peeked out as specks, P53.1), frets, the
    /// nut (a plain wire when the nut is out of view), the strings, and with `numbers` the fret numbers under it.
    pub fn draw(
        &self,
        p: &egui::Painter,
        u: f32,
        at: &impl Fn(f32, f32) -> Pos2,
        numbers: bool,
        covered: &dyn Fn(i32, f32) -> bool,
    ) {
        let clip = p.with_clip_rect(self.clip(at));
        let (b, x0, x1, gap) = (self.board, self.x0(), self.x1(), self.gap());
        let mid = (b.min.y + b.max.y) / 2.0;
        for f in FRET_NUMBERS {
            let dots: &[f32] = if f % 12 == 0 { &[-1.0, 1.0] } else { &[0.0] };
            for d in dots {
                let y = mid + d * gap;
                if !covered(f, y) {
                    clip.circle_filled(at(self.fx(f), y), 2.4 * u, pal().inlay);
                }
            }
        }
        if numbers {
            for f in self.numbered() {
                let inlaid = FRET_NUMBERS.contains(&f);
                pil_text(
                    &clip,
                    &f.to_string(),
                    at(self.fx(f), b.max.y + 3.0),
                    Align2::CENTER_TOP,
                    Style::new(TEXT_MIN * u, 700, if inlaid { pal().sub } else { pal().dim }),
                );
            }
        }
        for f in 1..=24 {
            let x = self.wire(f as f32);
            clip.line_segment(
                [at(x, b.min.y + 3.0), at(x, b.max.y - 3.0)],
                Stroke::new(u, pal().fret),
            );
        }
        if self.from < 0.05 {
            p.rect_filled(
                Rect::from_min_max(at(x0 - 3.0, b.min.y + 3.0), at(x0, b.max.y - 3.0)),
                u,
                pal().nut,
            );
        } else {
            p.line_segment(
                [at(x0, b.min.y + 3.0), at(x0, b.max.y - 3.0)],
                Stroke::new(1.5 * u, pal().fret),
            );
        }
        for s in 0..self.n {
            // (a 7- or 8-string's extra strings as thick as the low E, P62.18)
            let thick = [1.6, 1.4, 1.2, 1.0, 0.9, 0.8][s.saturating_sub(self.n.max(6) - 6).min(5)];
            p.line_segment(
                [at(x0, self.sy(s)), at(x1, self.sy(s))],
                Stroke::new(thick * u, pal().string),
            );
        }
    }

    /// A dot at string `s`, fret `f` (`scale` times the rule's size, a fainter other place smaller), with `label` on
    /// it in `ink` when the dot is big enough on the screen (D402). Out of view, nothing.
    #[allow(clippy::too_many_arguments)]
    pub fn dot(
        &self,
        p: &egui::Painter,
        u: f32,
        at: &impl Fn(f32, f32) -> Pos2,
        s: usize,
        f: i32,
        fill: Color32,
        label: Option<(&str, Color32)>,
        scale: f32,
    ) {
        if !self.shows(f) || s >= self.n {
            return;
        }
        let r = self.dot_r() * scale;
        let c = at(self.fx(f), self.sy(s));
        let painter = self.painter(p, at, f);
        painter.circle_filled(c, r * u, fill);
        if let Some((text, ink)) = label {
            self.label(&painter, u, c, r, text, ink);
        }
    }

    /// A ring (an open circle) on string `s`, fret `f`, `out` points outside the dot.
    #[allow(clippy::too_many_arguments)]
    pub fn ring(
        &self,
        p: &egui::Painter,
        u: f32,
        at: &impl Fn(f32, f32) -> Pos2,
        s: usize,
        f: i32,
        out: f32,
        width: f32,
        col: Color32,
    ) {
        if !self.shows(f) || s >= self.n {
            return;
        }
        let c = at(self.fx(f), self.sy(s));
        self.painter(p, at, f)
            .circle_stroke(c, (self.dot_r() + out) * u, Stroke::new(width * u, col));
    }

    /// A dot's lettering: at least `TEXT_MIN`, and only on a dot of `LABEL_PX` screen pixels or more.
    pub fn label(&self, p: &egui::Painter, u: f32, c: Pos2, r: f32, text: &str, ink: Color32) {
        if !labelled(r, u, p.pixels_per_point()) {
            return;
        }
        let k = if text.chars().count() > 1 { 1.1 } else { 1.35 };
        pil_text(
            p,
            text,
            c,
            Align2::CENTER_CENTER,
            Style::new((r * k).max(TEXT_MIN) * u, 800, ink),
        );
    }
}

/// A dot of radius `r` (widget points) carries its lettering at `u` points a widget point and `ppp` pixels a point.
pub fn labelled(r: f32, u: f32, ppp: f32) -> bool {
    r * u * ppp >= LABEL_PX
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn board() -> Rect {
        Rect::from_min_max(pos2(164.0, 300.0), pos2(692.0, 382.0))
    }

    /// The window stays on the neck (0 to 12, 12 frets in view) whatever it's asked.
    #[test]
    fn the_fret_window_stays_on_the_neck() {
        assert_eq!(clamp_from(-3.0), 0.0);
        assert_eq!(clamp_from(20.0), 12.0);
        let now = Instant::now();
        let mut w = Window::default();
        w.follow(Some((22, 24)), now);
        assert_eq!(w.from, 12.0);
        w.follow(Some((1, 3)), now);
        assert_eq!(w.from, 0.0, "the nut in view");
        w.follow(Some((7, 9)), now);
        assert_eq!(w.from, 0.0, "in view: left alone");
        w.follow(Some((14, 17)), now);
        assert_eq!(w.from, 12.0, "two below 14, kept on the neck");
        w.follow(Some((9, 12)), now);
        assert_eq!(w.from, 7.0);
        let mut w = Window::default();
        w.pan(100.0, now);
        assert_eq!(w.from, 12.0);
        w.pan(-3.4, now);
        w.settle();
        assert_eq!(w.from, 9.0);
    }

    /// Moved by hand, a neck stays put for 4 s, then follows again.
    #[test]
    fn following_comes_back_after_four_seconds() {
        let t0 = Instant::now();
        let mut w = Window::default();
        w.pan(5.0, t0);
        w.follow(Some((1, 3)), t0 + Duration::from_millis(3900));
        assert_eq!(w.from, 5.0, "still where the hand put it");
        assert!(w.panned(t0 + Duration::from_millis(3900)));
        w.follow(Some((1, 3)), t0 + Duration::from_millis(4100));
        assert_eq!(w.from, 0.0, "following again");
        assert!(!w.panned(t0 + Duration::from_millis(4100)));
        // nothing to follow: it stays
        w.follow(None, t0 + Duration::from_secs(9));
        assert_eq!(w.from, 0.0);
    }

    #[test]
    fn one_dot_rule() {
        let n = Neck::new(board(), 6, Span::Follow, 0.0);
        let w = Neck::new(board(), 6, Span::Whole, 7.0);
        assert_eq!(w.from, 0.0, "the whole neck from the nut");
        for k in [n, w] {
            let r = k.dot_r();
            assert!((DOT_MIN..=DOT_MAX).contains(&r));
            assert!(
                r <= k.gap() * 0.48 + 1e-4 || r == DOT_MIN,
                "no dots run into the next string's"
            );
        }
        // a narrow board: never under the floor
        let thin = Neck::new(
            Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(120.0, 40.0)),
            6,
            Span::Whole,
            0.0,
        );
        assert_eq!(thin.dot_r(), DOT_MIN);
        // the lettering: only on a dot of 6 screen pixels or more
        assert!(!labelled(5.0, 1.0, 1.0));
        assert!(labelled(5.0, 1.0, 1.25));
        assert!(labelled(6.3, 1.0, 1.0));
        // every fret numbered on 12, the inlaid ones on 24
        assert_eq!(n.numbered(), (1..=12).collect::<Vec<_>>());
        assert_eq!(w.numbered(), FRET_NUMBERS.to_vec());
        assert!(n.shows(0) && n.shows(12) && !n.shows(13));
        assert!(w.shows(24));
    }
}
