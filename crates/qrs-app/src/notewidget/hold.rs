//! The note widget's HOLD strip (P52, new in quickRS; D188), in the drawer: how to hold what the open song plays
//! right now, the shape the fretting hand keeps down while it picks, a finger on each note. Two rows (each can be
//! switched off in Settings > Widget): RS, the chart's own hand shapes with its fingers, and quickRS, the holds
//! `qrs_analysis::hold::deduce` works out from the notes. Each row: the shape's name, where the hand sits and what
//! comes next, then a neck (12 frets from just below the hand) with the shape held as dots, each in its finger's
//! colour with the finger's number on it (a barre as a bar behind its strings), the riff's other notes as rings with
//! their fingers, the note at the now-line lit and the next one ringed in gold. No song open, nothing to show: it
//! works from the chart only (the sound can't tell which string a note was played on).
//!
//! P52.4: LIVE / ONE / FOUR by the caption (config "note_widget_hold_mode"). LIVE follows the song as above. ONE
//! holds the shapes still: each row's ◀ ▶ step through its shapes one at a time in song order (starting from the one
//! playing when it was picked). FOUR shows four at once, each on a short neck around its own box (five frets), ◀ ▶
//! paging by four; the one playing now is outlined in gold.

use eframe::egui;
use egui::{Align2, Color32, Pos2, Rect, pos2, vec2};
use qrs_analysis::hold::{self, Hold};
use qrs_formats::model::Arrangement;
#[cfg(any(test, feature = "shots"))]
use qrs_formats::model::{Beat, Note};
use qrs_ui::text::Style;

use super::layout::StripBox;
use super::neck::Neck;
use super::pil_text;
use super::{degree_color, ink, pal};

/// A note glows this long after it passes the now-line (chart seconds).
const LIT: f64 = 0.3;

/// Frets on each of FOUR's short necks: the box's four and one below it.
const MINI: f32 = 5.0;
/// FOUR's necks a row.
pub const PER_PAGE: usize = 4;

/// What the strip shows: the song as it plays, one shape at a time, or four (P52.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    #[default]
    Live,
    One,
    Four,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Live, Mode::One, Mode::Four];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Live => "LIVE",
            Mode::One => "ONE",
            Mode::Four => "FOUR",
        }
    }

    pub fn config(self) -> &'static str {
        match self {
            Mode::Live => "live",
            Mode::One => "one",
            Mode::Four => "four",
        }
    }

    pub fn from_config(s: &str) -> Mode {
        Mode::ALL
            .into_iter()
            .find(|m| m.config() == s)
            .unwrap_or_default()
    }

    pub fn tip(self) -> &'static str {
        match self {
            Mode::Live => "Follow the song: the shape held now",
            Mode::One => "Hold still: step through the shapes one by one, in song order",
            Mode::Four => "Four shapes at a time, in song order",
        }
    }

    /// How far ◀ ▶ step.
    fn stride(self) -> usize {
        if self == Mode::Four { PER_PAGE } else { 1 }
    }
}

/// Row `row`'s ◀ (`dir` -1) or ▶ (1), at the bottom of its words (ONE and FOUR), a pill's height.
pub fn step_rect(sb: &StripBox, row: usize, dir: i32) -> Rect {
    let board = sb.board(row);
    let x = sb.x() + if dir > 0 { 30.0 } else { 0.0 };
    Rect::from_min_size(pos2(x, board.min.y + 62.0), vec2(28.0, super::layout::PILL_H))
}

/// FOUR's short neck `k` of `PER_PAGE` in a row's board.
pub fn panel_rect(board: Rect, k: usize) -> Rect {
    let gap = 10.0;
    let pw = (board.width() - gap * (PER_PAGE - 1) as f32) / PER_PAGE as f32;
    Rect::from_min_size(
        pos2(board.min.x + k as f32 * (pw + gap), board.min.y),
        vec2(pw, board.height()),
    )
}

/// A hold's big words: its name, else "shape" (or "position", a line that holds nothing).
fn title(h: &Hold) -> &str {
    if !h.name.is_empty() {
        &h.name
    } else if h.is_position() {
        "position"
    } else {
        "shape"
    }
}

/// FOUR's short neck's first fret for a hold: the fret under its box, so the shape held is in view (and a note of
/// the riff far from it clipped, P53.1: one on the 12th scrolled a G shape out); further up only for a held fret.
fn four_from(h: &Hold) -> f32 {
    let held = h.frets.iter().copied().max().unwrap_or(0);
    ((h.pos - 1).max(0) as f32)
        .max(held as f32 - MINI)
        .clamp(0.0, 24.0 - MINI)
}

/// A chart time as the song's clock shows it ("1:05").
fn clock(t: f64) -> String {
    let t = t.max(0.0) as u64;
    format!("{}:{:02}", t / 60, t % 60)
}

/// The two rows: the chart's hand shapes (RS) and quickRS's own; one row for both when they agree (P54.25, D409).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Rs,
    Ours,
    Both,
}

impl Row {
    fn index(self) -> usize {
        match self {
            Row::Rs | Row::Both => 0,
            Row::Ours => 1,
        }
    }

    /// The row's name, and what it is (its tooltip, D403: the hints under 9 pt went).
    pub fn name(self) -> (&'static str, &'static str) {
        match self {
            Row::Rs => ("RS", "RS: the chart's own hand shapes"),
            Row::Ours => ("quickRS", "quickRS: worked out from the notes"),
            Row::Both => (
                "RS = quickRS",
                "The chart's hand shapes and quickRS's agree for this part",
            ),
        }
    }
}

/// The two rows agree (D409): each has shapes, and wherever either holds a shape the other holds the same (frets and
/// fingers) at that moment.
pub fn agree(rs: &[Hold], ours: &[Hold]) -> bool {
    let same = |a: &[Hold], b: &[Hold]| {
        a.iter().all(|h| {
            let mid = (h.start + h.end) / 2.0;
            hold::at(b, mid).is_some_and(|(_, o)| o.frets == h.frets && o.fingers == h.fingers)
        })
    };
    !rs.is_empty() && !ours.is_empty() && same(rs, ours) && same(ours, rs)
}

/// A finger's colour (1 index to 4 pinky, 0 the thumb), from the widget's degree colours.
pub fn finger_color(finger: i32) -> Color32 {
    match finger {
        1 => degree_color("2"),
        2 => degree_color("3"),
        3 => degree_color("5"),
        4 => degree_color("7"),
        0 => degree_color("4"),
        _ => pal().nut,
    }
}

fn finger_label(finger: i32) -> &'static str {
    match finger {
        0 => "T",
        1 => "1",
        2 => "2",
        3 => "3",
        4 => "4",
        _ => "",
    }
}

#[derive(Default)]
pub struct HoldStrip {
    /// The part they were worked out for (title, name, notes), and the holds: the chart's, quickRS's.
    of: Option<(String, String, usize)>,
    rs: Vec<Hold>,
    ours: Vec<Hold>,
    /// The chart time at the now-line (None: no song open).
    now: Option<f64>,
    /// The two rows agree for this part (one row for both, LIVE: D409).
    pub agree: bool,
    /// LIVE, ONE or FOUR, and each row's shape (ONE) or first shape (FOUR) when it's held still.
    pub mode: Mode,
    cur: [usize; 2],
    /// Strings the neck has under the chart's (a 5-string bass's low B under a 4-string part): the chart's string
    /// `s` is the neck's `s + off`.
    pub off: usize,
}

impl HoldStrip {
    /// What the strip draws, into the widget's fingerprint (P57.4). The chart time moves it (a note glows after it
    /// passes the now-line), so it changes every listen while a song plays.
    pub fn picture(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        (self.mode as u8, self.cur, self.off, self.agree).hash(h);
        (self.of.as_ref().map(|o| o.2), self.rs.len(), self.ours.len()).hash(h);
        self.now.map(f64::to_bits).hash(h);
    }

    /// Every listen while the strip is shown: the open part (worked out once a part) and where it is.
    pub fn song(&mut self, song: Option<(&Arrangement, f64, bool)>) {
        let Some((arr, t, _)) = song else {
            self.now = None;
            return;
        };
        let of = (
            arr.title.as_str(),
            arr.name.as_str(),
            arr.notes.len() + arr.chords.len(),
        );
        if self.of.as_ref().map(|(a, b, c)| (a.as_str(), b.as_str(), *c)) != Some(of) {
            self.of = Some((of.0.to_owned(), of.1.to_owned(), of.2));
            self.rs = hold::from_chart(arr);
            self.ours = hold::deduce(arr);
            self.agree = agree(&self.rs, &self.ours);
            self.cur = [0, 0];
            if self.mode != Mode::Live {
                self.cur = [Row::Rs, Row::Ours].map(|r| self.playing_index(r, t));
            }
        }
        self.now = Some(t);
    }

    fn holds(&self, row: Row) -> &[Hold] {
        match row {
            Row::Rs | Row::Both => &self.rs,
            Row::Ours => &self.ours,
        }
    }

    /// A song is open.
    pub fn has_song(&self) -> bool {
        self.now.is_some()
    }

    /// What the long necks follow (D401): the first row's shape shown, its box to its highest note.
    pub fn target(&self, rows: &[Row]) -> Option<(i32, i32)> {
        let h = rows.iter().find_map(|&r| self.shown(r))?;
        let hi = h
            .frets
            .iter()
            .chain(h.notes.iter().map(|n| &n.fret))
            .copied()
            .max()
            .unwrap_or(h.pos);
        Some((h.pos, hi.max(h.pos)))
    }

    /// The shape held now, for a folded strip: "Bb7sus4  ·  frets 1–4".
    pub fn summary(&self, rows: &[Row]) -> String {
        if self.now.is_none() {
            return "open a song".into();
        }
        match rows.iter().find_map(|&r| self.shown(r)) {
            Some(h) => format!(
                "{}  \u{b7}  frets {}\u{2013}{}",
                title(h),
                h.pos,
                h.pos + hold::BOX
            ),
            None => "nothing held here".into(),
        }
    }

    /// The shape playing at `t` in a row (else the next one, else the last).
    fn playing_index(&self, row: Row, t: f64) -> usize {
        let holds = self.holds(row);
        hold::at(holds, t)
            .map(|x| x.0)
            .unwrap_or_else(|| holds.partition_point(|h| h.start <= t))
            .min(holds.len().saturating_sub(1))
    }

    /// The shape a row shows on its long neck: the one held now (LIVE, else the next one), or the one stepped to.
    fn shown(&self, row: Row) -> Option<&Hold> {
        let holds = self.holds(row);
        match self.mode {
            Mode::Live => {
                let t = self.now?;
                hold::at(holds, t).map(|x| x.1).or_else(|| hold::next(holds, t))
            }
            _ => holds.get(self.cur[row.index()]),
        }
    }

    /// LIVE, ONE or FOUR; held still, each row starts at the shape playing now.
    pub fn set_mode(&mut self, m: Mode) {
        if m != Mode::Live && self.mode == Mode::Live {
            let t = self.now.unwrap_or(0.0);
            self.cur = [Row::Rs, Row::Ours].map(|r| self.playing_index(r, t));
        }
        self.mode = m;
    }

    /// ◀ (`dir` -1) or ▶ (1) on a row: the shape before or after (ONE), the four before or after (FOUR).
    pub fn step(&mut self, row: Row, dir: i32) {
        let n = self.holds(row).len();
        let k = self.mode.stride();
        let i = &mut self.cur[row.index()];
        *i = if dir < 0 {
            i.saturating_sub(k)
        } else {
            (*i + k).min(n.saturating_sub(if k > 1 { k.min(n) } else { 1 }))
        };
    }

    /// Whether a row's ◀ / ▶ can go further.
    pub fn can_step(&self, row: Row, dir: i32) -> bool {
        let n = self.holds(row).len();
        let i = self.cur[row.index()];
        if dir < 0 {
            i > 0
        } else {
            i + self.mode.stride() < n
        }
    }

    #[cfg(any(test, feature = "shots"))]
    /// Screenshot mode: six bars of a riff in F minor in first position, picked through a shape a bar (the first:
    /// index barred on the first fret, ring and pinky on the third and fourth); the chart marks two of them. LIVE and
    /// FOUR at the first bar's second note, ONE at the second bar. `agree`: the chart's shapes are quickRS's own
    /// (one row for both, D409).
    pub fn stage(&mut self, mode: Mode, agree: bool) {
        let mut a = Arrangement::new("Lead");
        a.title = "staged".into();
        const BAR: f64 = 2.5;
        let first = [
            (0.0, 2, 3),
            (0.6, 3, 1),
            (0.6, 4, 4),
            (0.9, 2, 3),
            (1.2, 3, 1),
            (1.5, 4, 4),
            (1.8, 2, 3),
            (2.1, 4, 3),
            (2.4, 1, 1),
        ];
        // then a shape a bar, nine picks each: Bb, Eb5, Ab(add9), Bbsus4, Bb
        let bb = [
            (1, 1),
            (2, 3),
            (4, 3),
            (2, 3),
            (1, 1),
            (4, 3),
            (2, 3),
            (4, 3),
            (1, 1),
        ];
        let bars: [[(i32, i32); 9]; 5] = [
            bb,
            [
                (2, 1),
                (3, 3),
                (4, 4),
                (3, 3),
                (2, 1),
                (4, 4),
                (3, 3),
                (4, 3),
                (2, 1),
            ],
            [
                (0, 4),
                (3, 3),
                (4, 1),
                (3, 3),
                (0, 4),
                (4, 1),
                (3, 3),
                (0, 3),
                (0, 4),
            ],
            [
                (2, 3),
                (3, 3),
                (4, 4),
                (3, 3),
                (2, 3),
                (4, 4),
                (3, 3),
                (4, 1),
                (2, 3),
            ],
            bb,
        ];
        a.notes = first.iter().map(|&(t, s, f)| Note::new(t, s, f)).collect();
        for (b, picks) in bars.iter().enumerate() {
            for (k, &(s, f)) in picks.iter().enumerate() {
                a.notes
                    .push(Note::new((b + 1) as f64 * BAR + k as f64 * 0.3, s, f));
            }
        }
        a.beats = (0..6)
            .map(|b| Beat {
                time: b as f64 * BAR,
                measure: b + 1,
            })
            .collect();
        let shape = |start: f64, frets: [i32; 6], fingers: [i32; 6]| qrs_formats::model::HandShape {
            start,
            end: start + BAR,
            name: String::new(),
            frets: frets.to_vec(),
            fingers: fingers.to_vec(),
            arpeggio: true,
        };
        a.handshapes = vec![
            shape(0.0, [-1, 1, 3, 1, 4, -1], [-1, 1, 3, 1, 4, -1]),
            shape(2.0 * BAR, [-1, -1, 1, 3, 4, -1], [-1, -1, 1, 3, 4, -1]),
        ];
        if agree {
            a.handshapes = hold::deduce(&a)
                .iter()
                .map(|h| qrs_formats::model::HandShape {
                    start: h.start,
                    end: h.end,
                    name: h.name.clone(),
                    frets: h.frets.clone(),
                    fingers: h.fingers.clone(),
                    arpeggio: h.arpeggio,
                })
                .collect();
        }
        self.of = None;
        self.mode = Mode::Live;
        let t = if mode == Mode::One { BAR + 0.5 } else { 0.7 };
        self.song(Some((&a, t, true)));
        self.set_mode(mode);
    }

    /// The strip's rows over its sunken box (the background has it): each row's name, the shape's name, where the
    /// hand sits and what's next, and its neck (`neck` lays one on a board: the widget's span and fret window).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        p: &egui::Painter,
        u: f32,
        at: &impl Fn(f32, f32) -> Pos2,
        sb: &StripBox,
        rows: &[Row],
        strings: &[i32],
        neck: &dyn Fn(Rect) -> Neck,
    ) {
        let st = |size: f32, weight: u16, color: Color32| Style::new(size * u, weight, color);
        for (r, &row) in rows.iter().enumerate() {
            let board = sb.board(r);
            let x = sb.x();
            let name = row.name().0;
            pil_text(
                p,
                name,
                at(x, board.min.y),
                Align2::LEFT_TOP,
                st(15.0, 800, pal().fg),
            );
            if self.mode != Mode::Live {
                self.draw_still(p, u, at, sb, r, row, strings, neck);
                continue;
            }
            let holds = self.holds(row);
            let held = self.now.and_then(|t| hold::at(holds, t).map(|x| x.1));
            // the shape's name, where the hand is, what's next
            let (big, line) = match (self.now, held) {
                (None, _) => ("\u{2014}".to_string(), "open a song".to_string()),
                (Some(_), _) if holds.is_empty() => ("\u{2014}".to_string(), empty_line(row).into()),
                (Some(_), None) => ("\u{2014}".to_string(), "nothing held here".into()),
                (Some(_), Some(h)) => (
                    title(h).to_string(),
                    format!(
                        "frets {}\u{2013}{}{}",
                        h.pos,
                        h.pos + hold::BOX,
                        if h.arpeggio { "  \u{b7}  arpeggio" } else { "" }
                    ),
                ),
            };
            let col = if held.is_some() { pal().fg } else { pal().dim };
            pil_text(
                p,
                &big,
                at(x, board.min.y + 19.0),
                Align2::LEFT_TOP,
                st(big_size(&big), 800, col),
            );
            pil_text(
                p,
                &line,
                at(x, board.min.y + 46.0),
                Align2::LEFT_TOP,
                st(11.0, 600, pal().sub),
            );
            if let Some(t) = self.now
                && let Some(n) = hold::next(holds, t)
                && n.start - t < 30.0
            {
                let what = match title(n) {
                    "shape" => "a shape",
                    "position" => "a position",
                    t => t,
                };
                pil_text(
                    p,
                    &format!("next  {what}  in {:.1} s", (n.start - t).max(0.0)),
                    at(x, board.min.y + 63.0),
                    Align2::LEFT_TOP,
                    st(9.0, 500, pal().dim),
                );
            }
            self.draw_neck(p, u, at, &neck(board), strings, held, true);
        }
    }

    /// A row held still (ONE or FOUR): its words, where it is in the part (its ◀ ▶ are the widget's pills), and the
    /// shape stepped to on the long neck, or four shapes on short necks.
    #[allow(clippy::too_many_arguments)]
    fn draw_still(
        &self,
        p: &egui::Painter,
        u: f32,
        at: &impl Fn(f32, f32) -> Pos2,
        sb: &StripBox,
        r: usize,
        row: Row,
        strings: &[i32],
        neck: &dyn Fn(Rect) -> Neck,
    ) {
        let st = |size: f32, weight: u16, color: Color32| Style::new(size * u, weight, color);
        let board = sb.board(r);
        let holds = self.holds(row);
        let x = sb.x();
        let i = self.cur[row.index()].min(holds.len().saturating_sub(1));
        let now = self.now;
        let playing = |h: &Hold| now.is_some_and(|t| h.start <= t && t < h.end);
        let (big, line) = if now.is_none() {
            ("\u{2014}".to_string(), "open a song".to_string())
        } else if holds.is_empty() {
            ("\u{2014}".to_string(), empty_line(row).into())
        } else if self.mode == Mode::One {
            let h = &holds[i];
            (
                title(h).to_string(),
                format!(
                    "frets {}\u{2013}{}  \u{b7}  at {}",
                    h.pos,
                    h.pos + hold::BOX,
                    clock(h.start)
                ),
            )
        } else {
            let last = (i + PER_PAGE).min(holds.len());
            (
                format!("{}\u{2013}{}", i + 1, last),
                format!("of {}  \u{b7}  from {}", holds.len(), clock(holds[i].start)),
            )
        };
        pil_text(
            p,
            &big,
            at(x, board.min.y + 19.0),
            Align2::LEFT_TOP,
            st(big_size(&big), 800, pal().fg),
        );
        pil_text(
            p,
            &line,
            at(x, board.min.y + 46.0),
            Align2::LEFT_TOP,
            st(9.0, 600, pal().sub),
        );
        if self.mode == Mode::One && now.is_some() && !holds.is_empty() {
            let sr = step_rect(sb, r, 1);
            let col = playing_ink(playing(&holds[i]));
            pil_text(
                p,
                &format!("{} / {}", i + 1, holds.len()),
                at(sr.max.x + 8.0, sr.center().y),
                Align2::LEFT_CENTER,
                st(11.0, 700, col),
            );
        }
        match self.mode {
            Mode::Four => {
                for k in 0..PER_PAGE {
                    let pr = panel_rect(board, k);
                    let h = (now.is_some()).then(|| holds.get(i + k)).flatten();
                    // (past the last shape: the slot left empty; with none at all, one bare neck)
                    if h.is_none() && k > 0 {
                        continue;
                    }
                    let from = h.map_or(0.0, four_from);
                    let n = Neck::short(pr, strings.len(), from, MINI);
                    self.draw_neck(p, u, at, &n, strings, h, false);
                    let Some(h) = h else { continue };
                    let label = format!("{}  \u{b7}  fret {}", title(h), h.pos);
                    let col = playing_ink(playing(h));
                    pil_text(
                        p,
                        &label,
                        at(pr.center().x, pr.max.y + 3.0),
                        Align2::CENTER_TOP,
                        st(9.0, 700, col),
                    );
                    if playing(h) {
                        let o = Rect::from_min_max(
                            at(pr.min.x - 3.0, pr.min.y - 3.0),
                            at(pr.max.x + 3.0, pr.max.y + 3.0),
                        );
                        p.rect_stroke(
                            o,
                            6.0 * u,
                            egui::Stroke::new(1.5 * u, degree_color("1")),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
            }
            _ => {
                let h = now.and_then(|_| holds.get(i));
                self.draw_neck(p, u, at, &neck(board), strings, h, true);
            }
        }
    }

    /// The shape held on a neck (the fret numbers under it with `numbers`): the hand's box a faint band, a barre a
    /// bar behind its strings, the notes around the shape rings in their finger's colour, the shape held dots in
    /// their finger's colour with its number (the one dot rule, D402); LIVE lights the note at the now-line and rings
    /// the next one in gold.
    #[allow(clippy::too_many_arguments)]
    fn draw_neck(
        &self,
        p: &egui::Painter,
        u: f32,
        at: &impl Fn(f32, f32) -> Pos2,
        neck: &Neck,
        strings: &[i32],
        held: Option<&Hold>,
        numbers: bool,
    ) {
        let n = strings.len().max(1).min(neck.n);
        // (a chart string: the neck's strings under the part's come first)
        let off = self.off.min(n - 1);
        let s_of = |s: usize| s + off;
        let r = neck.dot_r();
        let covered = |f: i32, y: f32| {
            held.is_some_and(|h| {
                let shape = h.frets.iter().enumerate().filter(|x| *x.1 == f).map(|x| x.0);
                let around = h.around().filter(|nt| nt.fret == f).map(|nt| nt.string);
                shape
                    .chain(around)
                    .any(|s| s_of(s) < n && (neck.sy(s_of(s)) - y).abs() < r + 2.4)
            })
        };
        neck.draw(p, u, at, numbers, &covered);
        let Some(h) = held else { return };
        let clip = neck.painter(p, at, 1);
        // the hand's box: a faint band over its frets
        let band = Rect::from_min_max(
            at(neck.wire(h.pos as f32 - 1.0), neck.board.min.y + 2.0),
            at(neck.wire((h.pos + hold::BOX) as f32), neck.board.max.y - 2.0),
        );
        clip.rect_filled(band, 4.0 * u, pal().glint(10));
        if let Some((f, g, lo, hi)) = h.barre()
            && neck.shows(f)
        {
            let x = neck.fx(f);
            let bar = Rect::from_min_max(
                at(x - r * 0.75, neck.sy(s_of(hi)) - r * 0.75),
                at(x + r * 0.75, neck.sy(s_of(lo)) + r * 0.75),
            );
            clip.rect_filled(bar, r * 0.75 * u, finger_color(g).gamma_multiply(0.35));
        }
        let t = self.now.unwrap_or(0.0);
        // the notes around the shape: rings in their finger's colour
        let mut ringed: Vec<(usize, i32)> = Vec::new();
        for nt in h.around() {
            if ringed.contains(&(nt.string, nt.fret)) || s_of(nt.string) >= n || !neck.shows(nt.fret) {
                continue;
            }
            ringed.push((nt.string, nt.fret));
            let col = finger_color(nt.finger);
            let s = s_of(nt.string);
            neck.dot(p, u, at, s, nt.fret, pal().base, None, 1.0);
            neck.ring(p, u, at, s, nt.fret, -0.8, 1.6, col);
            let c = at(neck.fx(nt.fret), neck.sy(s));
            neck.label(
                &neck.painter(p, at, nt.fret),
                u,
                c,
                r,
                finger_label(nt.finger),
                col,
            );
        }
        // the shape held: dots in their finger's colour with its number
        for (s, (&f, &g)) in h.frets.iter().zip(&h.fingers).enumerate() {
            if f < 0 || s_of(s) >= n {
                continue;
            }
            let fill = finger_color(g);
            let label = if f == 0 { "0" } else { finger_label(g) };
            neck.dot(p, u, at, s_of(s), f, fill, Some((label, ink(fill))), 1.0);
        }
        // the note at the now-line lit; the next one ringed in gold (LIVE only)
        if self.mode != Mode::Live {
            return;
        }
        for nt in h.notes.iter().filter(|nt| nt.time <= t && t - nt.time < LIT) {
            let glow = (1.0 - (t - nt.time) / LIT) as f32;
            neck.ring(
                p,
                u,
                at,
                s_of(nt.string),
                nt.fret,
                2.5,
                2.2,
                pal().fg.gamma_multiply(glow),
            );
        }
        if let Some(nt) = h.notes.iter().find(|nt| nt.time > t + 1e-3) {
            neck.ring(p, u, at, s_of(nt.string), nt.fret, 2.5, 1.3, degree_color("1"));
        }
    }
}

/// A row with nothing to hold.
fn empty_line(row: Row) -> &'static str {
    match row {
        Row::Rs | Row::Both => "no hand shapes in this chart",
        Row::Ours => "no notes to hold",
    }
}

/// A shape's name's size: big, a little smaller when it's long (within the words' column).
fn big_size(s: &str) -> f32 {
    match s.chars().count() {
        0..=5 => 22.0,
        6..=8 => 17.0,
        _ => 15.0,
    }
}

/// Text for the shape playing: amber on the dark widget; on the light one amber text is faint, so the ink (the amber
/// frame or ring marks it). Else the quiet grey.
fn playing_ink(on: bool) -> Color32 {
    match (on, std::ptr::eq(pal(), &super::LIGHT)) {
        (true, false) => degree_color("1"),
        (true, true) => pal().fg,
        _ => pal().sub,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_staged_riff_is_held_both_ways() {
        let mut hs = HoldStrip::default();
        hs.stage(Mode::Live, false);
        let rs = hold::at(&hs.rs, 0.7).map(|x| x.1).expect("the chart's shape");
        let ours = hold::at(&hs.ours, 0.7).map(|x| x.1).expect("quickRS's");
        assert_eq!(rs.frets, ours.frets);
        assert_eq!(rs.pos, 1);
        assert_eq!(
            hs.target(&[Row::Rs]),
            Some((1, 4)),
            "first position: the necks follow the box"
        );
        assert!(!hs.agree, "the chart marks two shapes, quickRS six");
        // staged so they agree: one row for both
        hs.stage(Mode::Live, true);
        assert!(hs.agree);
        assert!(hs.summary(&[Row::Both]).contains("frets 1"));
        // no song: nothing
        hs.song(None);
        assert!(hs.now.is_none());
    }

    /// P52.4: held still, the shapes step in song order, one at a time or four, from the one playing.
    #[test]
    fn shapes_step_one_or_four_at_a_time() {
        let mut a = Arrangement::new("Lead");
        // ten shapes, one a bar, each a fret higher (a new box each time)
        a.notes = (0..10)
            .map(|k| Note::new(k as f64 * 2.0, 0, 1 + 4 * (k % 5)))
            .collect();
        a.beats = (0..10)
            .map(|k| Beat {
                time: k as f64 * 2.0,
                measure: k + 1,
            })
            .collect();
        let mut hs = HoldStrip::default();
        hs.song(Some((&a, 6.1, true)));
        assert_eq!(hs.ours.len(), 10);
        hs.set_mode(Mode::One);
        assert_eq!(hs.cur[1], 3, "starts at the shape playing (the fourth)");
        hs.step(Row::Ours, 1);
        assert_eq!(hs.shown(Row::Ours).map(|h| h.start), Some(8.0));
        hs.step(Row::Ours, -1);
        hs.step(Row::Ours, -1);
        assert_eq!(hs.cur[1], 2);
        for _ in 0..20 {
            hs.step(Row::Ours, 1);
        }
        assert_eq!(hs.cur[1], 9, "stops at the last");
        assert!(!hs.can_step(Row::Ours, 1) && hs.can_step(Row::Ours, -1));
        // the song playing on doesn't move it
        hs.song(Some((&a, 1.0, true)));
        assert_eq!(hs.cur[1], 9);
        // FOUR: pages of four, the last page the last four
        hs.set_mode(Mode::Four);
        hs.cur[1] = 0;
        hs.step(Row::Ours, 1);
        assert_eq!(hs.cur[1], 4);
        hs.step(Row::Ours, 1);
        assert_eq!(hs.cur[1], 6, "the last four: 7 to 10");
        assert!(!hs.can_step(Row::Ours, 1));
        hs.step(Row::Ours, -1);
        hs.step(Row::Ours, -1);
        assert_eq!(hs.cur[1], 0);
        // back to LIVE and ONE again: from the shape playing now
        hs.set_mode(Mode::Live);
        hs.song(Some((&a, 12.1, true)));
        hs.set_mode(Mode::One);
        assert_eq!(hs.cur[1], 6);
        assert_eq!(Mode::from_config(Mode::Four.config()), Mode::Four);
        assert_eq!(Mode::from_config("nonsense"), Mode::Live);
        // no shapes: nothing to step
        hs.step(Row::Rs, 1);
        assert_eq!(hs.cur[0], 0);
    }

    #[test]
    fn the_steps_sit_left_of_the_neck() {
        let sb = StripBox {
            part: super::super::layout::Part::Hold,
            rect: Rect::from_min_max(pos2(14.0, 500.0), pos2(706.0, 730.0)),
            rows: 2,
            folded: false,
        };
        for r in 0..2 {
            let b = sb.board(r);
            let (prev, next) = (step_rect(&sb, r, -1), step_rect(&sb, r, 1));
            assert!(
                prev.max.x < next.min.x && next.max.x + 40.0 < b.min.x,
                "left of the neck"
            );
            assert!(prev.min.y > b.min.y + 58.0 && prev.max.y <= b.max.y + 1.0);
            let (p0, p3) = (panel_rect(b, 0), panel_rect(b, 3));
            assert!((p0.min.x - b.min.x).abs() < 0.01 && (p3.max.x - b.max.x).abs() < 0.01);
        }
    }

    /// P53.1: FOUR's short neck shows the box, not a far note of the riff.
    #[test]
    fn four_shows_the_box() {
        let h = Hold {
            start: 0.0,
            end: 1.0,
            name: "G".into(),
            frets: vec![-1, -1, 5, 4, 3, 3],
            fingers: vec![-1, -1, 3, 2, 1, 1],
            pos: 3,
            arpeggio: false,
            notes: vec![hold::Played {
                time: 0.5,
                string: 5,
                fret: 12,
                finger: 4,
            }],
        };
        assert_eq!(four_from(&h), 2.0);
        assert_eq!(title(&h), "G");
        let run = Hold {
            name: String::new(),
            frets: vec![-1; 6],
            ..h
        };
        assert_eq!(title(&run), "position");
    }

    #[test]
    fn the_neck_follows_the_hand() {
        let mut a = Arrangement::new("Lead");
        a.notes = vec![Note::new(0.0, 0, 3), Note::new(4.0, 0, 15), Note::new(4.3, 1, 17)];
        let mut hs = HoldStrip::default();
        hs.song(Some((&a, 0.1, true)));
        assert_eq!(hs.target(&[Row::Ours]).map(|t| t.0), Some(3));
        hs.song(Some((&a, 4.1, true)));
        assert_eq!(
            hs.target(&[Row::Ours]),
            Some((15, 17)),
            "fret 15's box to the 17th"
        );
    }

    /// D409: the rows agree only when every shape of each is the other's at its moment.
    #[test]
    fn rows_agree_only_all_the_way() {
        let h = |start: f64, frets: Vec<i32>| Hold {
            start,
            end: start + 1.0,
            name: String::new(),
            fingers: frets.clone(),
            frets,
            pos: 1,
            arpeggio: false,
            notes: Vec::new(),
        };
        let a = vec![h(0.0, vec![1, 3, 3]), h(1.0, vec![3, 5, 5])];
        assert!(agree(&a, &a.clone()));
        let b = vec![h(0.0, vec![1, 3, 3]), h(1.0, vec![3, 5, 4])];
        assert!(!agree(&a, &b));
        assert!(!agree(&a, &a[..1]), "a shape the other hasn't");
        assert!(!agree(&[], &[]));
    }
}
