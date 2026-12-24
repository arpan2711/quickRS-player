//! The quickRS Widget's layout (P54.25, D400, D404): three views and the strips under them, at size 1 (the whole
//! widget is then drawn at one size, the grip's times the app's text size, D400).
//!
//! - Note: the NOTE and KEY boxes.
//! - Neck: and the SCALE box right of them (the view the widget always had).
//! - All: NOTE, KEY and a third box naming the chord (the hero row), then a strip each for SCALE, CHORD, HOLD and HEAT
//!   across the widget, each neck at the same left edge and width, so fret 7 is at one x in every strip.
//!
//! A strip folds to one line from its caption. A screen too short for the strips folds them bottom-up (HEAT, HOLD,
//! CHORD, SCALE) before anything is drawn smaller.

use eframe::egui::{self, Rect, pos2, vec2};

/// The widget's size at 1 (the system's points): the two boxes, and with the third box or the strips this wide.
pub const W: f32 = 272.0;
pub const H: f32 = 196.0;
pub const PAD: f32 = 14.0;
pub const BOX_W: f32 = 116.0;
pub const BOX_H: f32 = 140.0;
pub const GAP: f32 = 12.0;
pub const DISC: f32 = 72.0;
/// The third box: as tall as the others, wide enough for the nut and 24 frets.
pub const NECK_W: f32 = 436.0;
pub const WIDE: f32 = W + GAP + NECK_W;
/// A strip: its caption row, then a row for each neck (the board and its fret numbers).
pub const STRIP_TOP: f32 = 30.0;
pub const ROW_H: f32 = 100.0;
pub const BOARD_H: f32 = 82.0;
/// Where a strip's necks start (from the strip's left): the words go left of them.
pub const LABEL_W: f32 = 150.0;
/// A folded strip's line.
pub const FOLD_H: f32 = 36.0;
const BLOCK_GAP: f32 = 8.0;
/// A control's height (every pill: D405).
pub const PILL_H: f32 = 20.0;

/// The widget's three views (config: `note_widget_scale` and `note_widget_more`, as before; D404).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Note,
    Neck,
    All,
}

impl View {
    pub const ALL: [View; 3] = [View::Note, View::Neck, View::All];

    pub fn label(self) -> &'static str {
        match self {
            View::Note => "NOTE",
            View::Neck => "NECK",
            View::All => "ALL",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            View::Note => "Note and key",
            View::Neck => "With the scale on the neck",
            View::All => "Everything (chords, holds, heat)",
        }
    }

    /// The next view (a double-click on the top).
    pub fn next(self) -> View {
        match self {
            View::Note => View::Neck,
            View::Neck => View::All,
            View::All => View::Note,
        }
    }

    /// As the config has it: the drawer out (with a strip to show) is All, the scale box shown is Neck.
    pub fn from_config(cfg: &qrs_library::Config, any_strip: bool) -> View {
        if cfg.bool("note_widget_more", false) && any_strip {
            View::All
        } else if cfg.bool("note_widget_scale", true) {
            View::Neck
        } else {
            View::Note
        }
    }

    /// Kept in the same two keys, so Settings and an older quickRS read it.
    pub fn write(self, cfg: &mut qrs_library::Config) {
        cfg.set("note_widget_more", self == View::All);
        cfg.set("note_widget_scale", self != View::Note);
    }

    pub fn width(self) -> f32 {
        if self == View::Note { W } else { WIDE }
    }
}

/// The strips, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Scale,
    Chord,
    Hold,
    Heat,
}

impl Part {
    pub const ALL: [Part; 4] = [Part::Scale, Part::Chord, Part::Hold, Part::Heat];
    /// The order they fold in on a short screen.
    pub const FOLD_ORDER: [Part; 4] = [Part::Heat, Part::Hold, Part::Chord, Part::Scale];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn key(self) -> &'static str {
        match self {
            Part::Scale => "scale",
            Part::Chord => "chord",
            Part::Hold => "hold",
            Part::Heat => "heat",
        }
    }

    pub fn from_key(s: &str) -> Option<Part> {
        Part::ALL.into_iter().find(|p| p.key() == s)
    }

    pub fn caption(self) -> &'static str {
        match self {
            Part::Scale => "SCALE",
            Part::Chord => "CHORD",
            Part::Hold => "HOLD",
            Part::Heat => "HEAT",
        }
    }
}

/// A strip laid out: its box (widget points), its necks, folded or not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripBox {
    pub part: Part,
    pub rect: Rect,
    pub rows: usize,
    pub folded: bool,
}

impl StripBox {
    /// Neck `row`'s board: right of the words, under the caption row.
    pub fn board(&self, row: usize) -> Rect {
        board_in(self.rect, row)
    }

    /// The words' left edge.
    pub fn x(&self) -> f32 {
        self.rect.min.x + 14.0
    }

    /// The caption and its fold arrow (a click folds or unfolds the strip).
    pub fn caption_rect(&self) -> Rect {
        Rect::from_min_size(self.rect.min + vec2(4.0, 3.0), vec2(78.0, 24.0))
    }
}

/// Neck `row`'s board in a strip's box `rect`.
pub fn board_in(rect: Rect, row: usize) -> Rect {
    let y = rect.min.y + STRIP_TOP + row as f32 * ROW_H;
    Rect::from_min_max(
        pos2(rect.min.x + LABEL_W, y),
        pos2(rect.max.x - 14.0, y + BOARD_H),
    )
}

/// A strip's height in the widget (its box and the gap under it).
pub fn block_h(rows: usize, folded: bool) -> f32 {
    if folded {
        FOLD_H
    } else {
        STRIP_TOP + rows as f32 * ROW_H + BLOCK_GAP
    }
}

/// The hint line's height under the widget: two lines in the narrow Note view.
pub fn hint_h(view: View) -> f32 {
    if view == View::Note { 34.0 } else { 22.0 }
}

/// What the widget asks for: its view, the strips shown (each with its necks), the ones folded by hand, the one
/// opened by hand (it stays open while others fold), and the one-time hint line.
#[derive(Clone, Debug, Default)]
pub struct Want {
    pub parts: Vec<(Part, usize)>,
    pub folded: Vec<Part>,
    pub open: Option<Part>,
    pub hint: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub view: View,
    pub w: f32,
    pub h: f32,
    pub strips: Vec<StripBox>,
    pub hint: Option<Rect>,
    /// Folded to fit the screen (not by hand).
    pub auto: Vec<Part>,
}

impl Layout {
    pub fn strip(&self, part: Part) -> Option<&StripBox> {
        self.strips.iter().find(|s| s.part == part)
    }

    /// A short fingerprint of the boxes drawn (the background is kept per layout).
    pub fn sig(&self) -> u64 {
        let mut s = self.view as u64 + 1;
        for b in &self.strips {
            s = s * 31 + (b.part as u64 + 1) * 4 + b.rows as u64 * 2 + b.folded as u64;
        }
        s * 2 + self.hint.is_some() as u64
    }
}

impl Layout {
    /// The layout of `view` with `want`'s strips, fitted (when `room` is known) into `room` points of height at size 1:
    /// first the hint line goes, then strips fold bottom-up (D404).
    pub fn new(view: View, want: &Want, room: Option<f32>) -> Layout {
        let parts: &[(Part, usize)] = if view == View::All { &want.parts } else { &[] };
        let mut folded = want.folded.clone();
        let mut hint = want.hint;
        let mut auto = Vec::new();
        if let Some(room) = room {
            let tall = |folded: &[Part], hint: bool| Layout::build(view, parts, folded, hint, &[]).h > room;
            if tall(&folded, hint) {
                hint = false;
            }
            for p in Part::FOLD_ORDER {
                if !tall(&folded, hint) {
                    break;
                }
                if want.open == Some(p) || folded.contains(&p) || !parts.iter().any(|x| x.0 == p) {
                    continue;
                }
                folded.push(p);
                auto.push(p);
            }
        }
        Layout::build(view, parts, &folded, hint, &auto)
    }

    fn build(view: View, parts: &[(Part, usize)], folded: &[Part], hint: bool, auto: &[Part]) -> Layout {
        let w = view.width();
        let mut y = H - 4.0;
        let mut strips = Vec::new();
        for &(part, rows) in parts {
            let f = folded.contains(&part);
            let bh = block_h(rows, f);
            strips.push(StripBox {
                part,
                rect: Rect::from_min_max(pos2(PAD, y), pos2(w - PAD, y + bh - BLOCK_GAP)),
                rows,
                folded: f,
            });
            y += bh;
        }
        let mut h = if strips.is_empty() { H } else { y - BLOCK_GAP + PAD };
        let hint = hint.then(|| {
            let r = Rect::from_min_size(pos2(PAD + 4.0, h - 8.0), vec2(w - 2.0 * PAD - 28.0, hint_h(view)));
            h += hint_h(view) - 4.0;
            r
        });
        Layout {
            view,
            w,
            h,
            strips,
            hint,
            auto: auto.to_vec(),
        }
    }
}

/// The NOTE (0), KEY (1) and third (2: the scale in Neck, the chord in All) boxes.
pub fn box_rect(i: usize) -> Rect {
    Rect::from_min_size(
        pos2(PAD + i as f32 * (BOX_W + GAP), PAD + 30.0),
        vec2(if i == 2 { NECK_W } else { BOX_W }, BOX_H),
    )
}

/// The neck's board in the Neck view's scale box: under the caption row, over the fret numbers.
pub fn neck_board() -> Rect {
    let bx = box_rect(2);
    Rect::from_min_size(
        pos2(bx.min.x + 12.0, bx.min.y + STRIP_TOP),
        vec2(bx.width() - 24.0, BOARD_H),
    )
}

/// The disc in a box: (centre, rect), its centre on the box's whole-pixel middle.
pub fn disc_box(bx: Rect) -> (egui::Pos2, Rect) {
    let cx = ((bx.min.x + bx.max.x) / 2.0).floor();
    let top = bx.min.y + 24.0;
    let r = Rect::from_min_size(pos2(cx - DISC / 2.0, top), vec2(DISC, DISC));
    (r.center(), r)
}

/// The NOTE box's cents bar: under the disc.
pub fn cents_bar(bx: Rect) -> Rect {
    Rect::from_min_max(
        pos2(bx.min.x + 14.0, bx.min.y + 102.0),
        pos2(bx.max.x - 14.0, bx.min.y + 107.0),
    )
}

/// The low-latency pill, right of the title.
pub fn fast_rect() -> Rect {
    Rect::from_min_size(pos2(PAD + 72.0, PAD - 1.0), vec2(52.0, PILL_H))
}

/// The views' pill (NOTE | NECK | ALL) at the top right, segment `i`.
pub fn view_rect(w: f32, i: usize) -> Rect {
    let sw = 38.0;
    Rect::from_min_size(
        pos2(w - PAD - 3.0 * sw + i as f32 * sw, PAD - 1.0),
        vec2(sw, PILL_H),
    )
}

/// The top of the widget (a double-click there switches the view).
pub fn header_rect(w: f32) -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(w, PAD + 26.0))
}

/// A pill segment's width for its label (9 pt capitals: D405).
pub fn seg_w(label: &str) -> f32 {
    16.0 + 6.4 * label.chars().count() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn want(rows_hold: usize) -> Want {
        Want {
            parts: vec![
                (Part::Scale, 1),
                (Part::Chord, 1),
                (Part::Hold, rows_hold),
                (Part::Heat, 2),
            ],
            ..Default::default()
        }
    }

    /// Every neck in the All view starts at one x and is as wide (fret 7 lines up).
    #[test]
    fn the_necks_line_up() {
        let l = Layout::new(View::All, &want(2), None);
        let boards: Vec<Rect> = l
            .strips
            .iter()
            .flat_map(|s| (0..s.rows).map(move |r| s.board(r)))
            .collect();
        assert_eq!(boards.len(), 6);
        for b in &boards {
            assert_eq!(b.min.x, boards[0].min.x);
            assert_eq!(b.width(), boards[0].width());
        }
        // inside their strips, clear of the next row's numbers, the strips clear of each other and the boxes
        for s in &l.strips {
            assert!(s.rect.min.y > box_rect(0).max.y);
            for r in 0..s.rows {
                assert!(s.rect.contains_rect(s.board(r)));
                assert!(s.board(r).max.y + 15.0 < s.rect.min.y + STRIP_TOP + (r + 1) as f32 * ROW_H + 4.0);
            }
        }
        for w in l.strips.windows(2) {
            assert!(w[0].rect.max.y < w[1].rect.min.y);
        }
        assert!(l.strips.last().unwrap().rect.max.y < l.h);
        assert!(l.auto.is_empty());
    }

    /// A short screen folds strips bottom-up; a 1080p screen at 150 % (720 points tall) fits the All view with HEAT
    /// folded when HOLD's rows agree (one row), and HOLD folded too when they don't.
    #[test]
    fn short_screens_fold_strips_bottom_up() {
        let room = 720.0 - 24.0;
        let one = Layout::new(View::All, &want(1), Some(room));
        assert_eq!(one.auto, vec![Part::Heat]);
        assert!(one.h <= room);
        let two = Layout::new(View::All, &want(2), Some(room));
        assert_eq!(two.auto, vec![Part::Heat, Part::Hold]);
        assert!(two.h <= room);
        // a tall screen folds nothing
        assert!(Layout::new(View::All, &want(2), Some(2000.0)).auto.is_empty());
        // tiny: everything folds, then it's as small as it gets
        let tiny = Layout::new(View::All, &want(2), Some(300.0));
        assert_eq!(tiny.auto.len(), 4);
        assert!(tiny.strips.iter().all(|s| s.folded));
        // a strip opened by hand stays open: the others fold first
        let mut w = want(2);
        w.open = Some(Part::Heat);
        let l = Layout::new(View::All, &w, Some(room));
        assert!(!l.strip(Part::Heat).unwrap().folded && l.strip(Part::Hold).unwrap().folded);
        // folded by hand: folded whatever the room
        let mut w = want(1);
        w.folded = vec![Part::Scale];
        assert!(
            Layout::new(View::All, &w, None)
                .strip(Part::Scale)
                .unwrap()
                .folded
        );
        // the hint goes before any strip folds
        let mut w = want(1);
        w.hint = true;
        let roomy = Layout::new(View::All, &w, Some(2000.0));
        assert!(roomy.hint.is_some() && roomy.h > Layout::new(View::All, &want(1), None).h);
        let l = Layout::new(
            View::All,
            &w,
            Some(Layout::new(View::All, &want(1), None).h + 1.0),
        );
        assert!(l.hint.is_none() && l.auto.is_empty());
    }

    #[test]
    fn three_views() {
        let w = want(2);
        let note = Layout::new(View::Note, &w, None);
        assert_eq!((note.w, note.h), (W, H));
        assert!(note.strips.is_empty());
        let neck = Layout::new(View::Neck, &w, None);
        assert_eq!((neck.w, neck.h), (WIDE, H));
        assert_eq!(box_rect(2).max.x + PAD, WIDE);
        assert_eq!(View::Note.next().next().next(), View::Note);
        // the pills fit the narrowest view: the views' right of FAST, in the window
        assert!(view_rect(W, 0).min.x > fast_rect().max.x + 4.0);
        assert!(view_rect(W, 2).max.x <= W - PAD + 0.01);
        // the config: two keys, as before
        let mut cfg = qrs_library::Config::default();
        assert_eq!(View::from_config(&cfg, true), View::Neck, "as it always opened");
        for v in View::ALL {
            v.write(&mut cfg);
            assert_eq!(View::from_config(&cfg, true), v);
        }
        View::All.write(&mut cfg);
        assert_eq!(
            View::from_config(&cfg, false),
            View::Neck,
            "no strips: no All view"
        );
        // the cents bar under the disc, inside the box
        let bx = box_rect(0);
        assert!(cents_bar(bx).min.y > disc_box(bx).1.max.y && bx.contains_rect(cents_bar(bx)));
        assert!(neck_board().max.y + 15.0 < box_rect(2).max.y);
        assert_eq!(Part::from_key("hold"), Some(Part::Hold));
    }
}
