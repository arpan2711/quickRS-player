//! The keyboard cursor on Settings (P61.19, D949; new in quickRS): a player with a guitar in hand reaches every
//! setting without the mouse. Each control registers itself as a `Row` while its page draws (the building blocks do
//! it: `switch_row`, `button`, `fold`, `slider_row`, `stepper`; a segmented or radio control says so itself), so the
//! table is what's on screen, in the order it's drawn: a hidden or disabled control isn't in it and can't trap the
//! cursor. ↑ ↓ choose, ← → change, Enter or Space switches or opens. The ring shows from the first arrow press and
//! goes when the mouse is used.

use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Event, Pos2, Rect};
use qrs_ui::units::px;

/// How long a row opened from the search stands out.
pub(super) const FLASH: Duration = Duration::from_millis(1000);

/// What a row's keys do: the same actions its clicks queue.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Ctl {
    /// A key: Enter presses it (← → go to the key beside it).
    Press(String),
    /// ← off, → on, Enter switches.
    Switch { act: String, on: bool },
    /// ← → the option beside the chosen one, Enter the next (round to the first). "" is one that can't be picked.
    Choice { acts: Vec<String>, sel: Option<usize> },
    /// ← less, → more (a stepper, a slider, a card's place).
    Step { minus: String, plus: String },
    /// → or Enter opens, ← or Enter shuts.
    Fold { id: String, open: bool },
    /// Enter types into it.
    Text(egui::Id),
}

/// One control on the page as drawn.
#[derive(Clone, Debug)]
pub(super) struct Row {
    pub key: String,
    /// Where the ring goes (screen points) and its corners.
    pub rect: Rect,
    pub r: f32,
    pub ctl: Ctl,
    /// Display's heading and name for the first control of a named row (P61.18); "" elsewhere.
    #[cfg_attr(not(test), expect(dead_code))]
    pub group: &'static str,
    #[cfg_attr(not(test), expect(dead_code))]
    pub name: &'static str,
}

/// Whether `want` (a row's key, or the start of one up to a ":") means the row `key`.
pub(super) fn covers(want: &str, key: &str) -> bool {
    key.strip_prefix(want)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
}

#[derive(Default)]
pub(super) struct Cursor {
    /// The chosen row (by key, so it stays on it while rows come and go above) and its place, for when it goes.
    pub key: Option<String>,
    pub at: usize,
    /// The keyboard's in use: the ring shows.
    pub on: bool,
    /// Scroll the chosen row into view once it's drawn.
    pub reveal: bool,
    /// After a page key or a scroll: take the first row in view.
    pub repick: bool,
    /// A row opened from the search stands out until then; `want`: the rows it may be, the first that's there.
    /// `missed`: none of them was.
    pub flash: Option<Instant>,
    pub want: Vec<String>,
    pub missed: bool,
    pointer: Option<Pos2>,
}

impl Cursor {
    /// Another page: its top row next.
    pub fn leave_page(&mut self) {
        self.key = None;
        self.at = 0;
        self.flash = None;
        self.want.clear();
    }

    /// The mouse used: the ring goes. (A pointer only jittering, or a window opening under it, doesn't count.)
    pub fn mouse(&mut self, ev: &Event) {
        match ev {
            Event::PointerMoved(p) => {
                if self.pointer.is_some_and(|q| q.distance(*p) > px(3.0)) {
                    self.on = false;
                }
                self.pointer = Some(*p);
            }
            Event::PointerButton { pressed: true, .. } | Event::MouseWheel { .. } => {
                self.on = false;
                self.flash = None;
            }
            _ => {}
        }
    }

    pub fn flashing(&self) -> bool {
        self.flash.is_some_and(|t| t.elapsed() < FLASH)
    }

    /// The ring shows.
    pub fn ringed(&self) -> bool {
        self.on || self.flashing()
    }

    /// Show the ring if it isn't there: true when this press did only that (nothing moves or changes unseen).
    fn wake(&mut self) -> bool {
        let woke = !self.on;
        if woke {
            self.on = true;
            // (where it was, or the top row in view)
            self.repick = self.key.is_none();
        }
        self.reveal = !self.repick;
        woke
    }

    /// ↑ (-1) or ↓ (1): the row above or below, stopping at the ends.
    pub fn step(&mut self, rows: &[Row], by: i32) {
        if self.wake() || rows.is_empty() {
            return;
        }
        let at = (self.at as i32 + by).clamp(0, rows.len() as i32 - 1) as usize;
        self.at = at;
        self.key = Some(rows[at].key.clone());
    }

    /// The chosen row, when the ring is on it.
    pub fn row<'a>(&self, rows: &'a [Row]) -> Option<&'a Row> {
        let key = self.key.as_deref().filter(|_| self.on)?;
        rows.iter().find(|r| r.key == key)
    }

    /// ← (-1) or → (1): the action it makes, if any.
    pub fn change(&mut self, rows: &[Row], by: i32) -> Option<String> {
        if self.wake() {
            return None;
        }
        let row = self.row(rows)?;
        match &row.ctl {
            Ctl::Switch { act, on } => (*on != (by > 0)).then(|| act.clone()),
            Ctl::Choice { acts, sel } => {
                let n = acts.len() as i32;
                let from = sel.map(|i| i as i32).unwrap_or(if by > 0 { -1 } else { n });
                let mut i = from + by;
                while (0..n).contains(&i) && acts[i as usize].is_empty() {
                    i += by;
                }
                (0..n).contains(&i).then(|| acts[i as usize].clone())
            }
            Ctl::Step { minus, plus } => Some(if by < 0 { minus.clone() } else { plus.clone() }),
            Ctl::Fold { id, open } => (*open != (by > 0)).then(|| format!("fold:{id}")),
            // the key beside it on the same line
            Ctl::Press(_) => {
                let c = row.rect.center();
                let beside = rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| {
                        let d = r.rect.center();
                        matches!(r.ctl, Ctl::Press(_))
                            && (d.y - c.y).abs() < px(4.0)
                            && (d.x - c.x) * by as f32 > px(1.0)
                    })
                    .min_by(|a, b| {
                        (a.1.rect.center().x - c.x)
                            .abs()
                            .total_cmp(&(b.1.rect.center().x - c.x).abs())
                    });
                if let Some((i, r)) = beside {
                    self.at = i;
                    self.key = Some(r.key.clone());
                }
                None
            }
            Ctl::Text(_) => None,
        }
    }

    /// Enter or Space on the chosen row. A text box's id comes back in `focus`.
    pub fn activate(&mut self, rows: &[Row], focus: &mut Option<egui::Id>) -> Option<String> {
        self.reveal = true;
        match &self.row(rows)?.ctl {
            Ctl::Press(act) | Ctl::Switch { act, .. } => Some(act.clone()),
            Ctl::Choice { acts, sel } => {
                let n = acts.len();
                let from = sel.map(|i| i + 1).unwrap_or(0);
                (0..n)
                    .map(|k| &acts[(from + k) % n])
                    .find(|a| !a.is_empty())
                    .cloned()
            }
            Ctl::Step { .. } => None,
            Ctl::Fold { id, .. } => Some(format!("fold:{id}")),
            Ctl::Text(id) => {
                *focus = Some(*id);
                None
            }
        }
    }

    /// The page is drawn: the cursor back on its row (the one now in its place if that one went). `view`: what of
    /// the page is in sight.
    pub fn settle(&mut self, rows: &[Row], view: Rect) {
        if rows.is_empty() {
            return;
        }
        let in_view = || {
            rows.iter()
                .position(|r| r.rect.min.y >= view.min.y && r.rect.max.y <= view.max.y)
                .unwrap_or(0)
        };
        if !self.want.is_empty() {
            // opened from the search
            let at = self
                .want
                .iter()
                .find_map(|w| rows.iter().position(|r| covers(w, &r.key)));
            self.want.clear();
            // (not there: no ring at all, so a second Enter presses nothing, P61 H6)
            let Some(at) = at else {
                (self.on, self.flash, self.key, self.missed) = (false, None, None, true);
                return;
            };
            self.at = at;
            self.key = Some(rows[self.at].key.clone());
            self.reveal = true;
        }
        if std::mem::take(&mut self.repick) {
            self.at = in_view();
            self.key = Some(rows[self.at].key.clone());
            self.reveal = true;
        }
        if let Some(k) = self.key.as_deref() {
            if let Some(i) = rows.iter().position(|r| r.key == k) {
                self.at = i;
            } else {
                self.at = self.at.min(rows.len() - 1);
                self.key = Some(rows[self.at].key.clone());
            }
        }
    }
}

/// How far to scroll so `rect` is inside `view` (0: it is).
pub(super) fn into_view(rect: Rect, view: Rect) -> f32 {
    if rect.min.y < view.min.y {
        rect.min.y - view.min.y
    } else if rect.max.y > view.max.y {
        (rect.max.y - view.max.y).min(rect.min.y - view.min.y)
    } else {
        0.0
    }
}
