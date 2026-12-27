//! Continuous mode (new in quickRS, P29.2, owner request; no Python source): the loop plays on without stopping
//! (its end runs straight into its start, no lead-in, no count-in) and every pass is scored as you go. A plate at
//! the tab's foot holds the passes: the last one (and against the one before), the pass under way so far, the best
//! three, every pass as a column. O, or the review strip's key, turns it on for the loop set (a review spot, L,
//! [ ], a lick); clearing the loop turns it off. The difficulty doesn't go up by itself in it (the passes stay
//! comparable); the speed ladder climbs as it does outside (P54.13, D423). Each loop's passes are kept while the song is open, so a spot comes back with its own.

use eframe::egui;
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use qrs_analysis::Judgement;
use qrs_ui::icons::{self, Icon};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::tip::Tip;
use qrs_ui::units::px;
use qrs_ui::widgets::interact;

use super::history::pct;
use super::review::CLEAN;
use super::tab::{self, TabCtx};
use super::{PlayerView, ipos, snap};
use crate::home::group_digits;
use crate::library::{caps, txt};

/// The passes drawn as columns (the latest).
const COLUMNS: usize = 24;

/// The strip's height, the passes' plate's and the room under the strip (units).
const STRIP_H: f32 = 56.0;
const PLATE_H: f32 = 146.0;
const FOOT_GAP: f32 = 12.0;

/// What's drawn at the tab's or the highway's foot this frame, and the room the view above it gets (P61 H4).
pub(super) struct Foot {
    /// Continuous mode's passes, review and score as one strip (`draw_practice_strip`).
    pub strip: bool,
    /// The tab's rows close up, so that the strip stays under the next one (D987).
    pub compact: bool,
    /// The lyric line goes (tab and staff together over the strip, D1004).
    pub no_lyrics: bool,
    /// The tab or the highway: the whole well, or the part over the strip.
    pub view: Rect,
}

/// A loop's key in the passes kept: its ends in milliseconds.
pub(super) fn loop_key(a: f64, b: f64) -> (i64, i64) {
    ((a * 1000.0).round() as i64, (b * 1000.0).round() as i64)
}

/// The best three passes: (pass number from 1, accuracy), best first (the earlier of equals first).
pub(super) fn top3(passes: &[f64]) -> Vec<(usize, f64)> {
    let mut v: Vec<(usize, f64)> = passes.iter().enumerate().map(|(i, &a)| (i + 1, a)).collect();
    v.sort_by(|x, y| y.1.total_cmp(&x.1).then(x.0.cmp(&y.0)));
    v.truncate(3);
    v
}

/// Clean passes (90%+) in a row, up to the last.
pub(super) fn clean_streak(passes: &[f64]) -> usize {
    passes.iter().rev().take_while(|&&a| a >= CLEAN).count()
}

/// What the toast says of the pass just played (the last of `passes`): a new best, its place in the top three, or
/// how it went against the one before.
/// "mostly late" (or early) when more than half a pass's notes were: why its figure is low.
fn mostly(notes: impl Iterator<Item = Judgement>) -> Option<&'static str> {
    let (mut n, mut late, mut early) = (0, 0, 0);
    for j in notes {
        n += 1;
        late += usize::from(j == Judgement::Late);
        early += usize::from(j == Judgement::Early);
    }
    match () {
        () if late * 2 > n => Some("mostly late"),
        () if early * 2 > n => Some("mostly early"),
        () => None,
    }
}

pub(super) fn pass_word(passes: &[f64]) -> String {
    let Some((&last, before)) = passes.split_last() else {
        return String::new();
    };
    if before.is_empty() {
        return "the first".into();
    }
    // (by the percent shown: equal figures are equal)
    let pc = |v: f64| (v * 100.0).round() as i64;
    let (now, was) = (pc(last), pc(before[before.len() - 1]));
    let better = before.iter().filter(|&&b| pc(b) > now).count();
    if before.iter().all(|&b| now > pc(b)) {
        return "new best".into();
    }
    if better == 0 {
        return "equals your best".into();
    }
    if now == was {
        return "same as the last".into();
    }
    if better < 3 {
        return ["2nd best", "3rd best"][better - 1].into();
    }
    match now - was {
        d if d > 0 => format!("up {d} points"),
        d => format!("down {} points", -d),
    }
}

impl PlayerView {
    /// The passes of the loop set (empty without one).
    pub(super) fn passes(&self) -> &[f64] {
        self.loop_a
            .zip(self.loop_b)
            .and_then(|(a, b)| self.pass_hist.get(&loop_key(a, b)))
            .map_or(&[], |v| v.as_slice())
    }

    /// A pass was scored: kept with its loop's; in continuous mode, said.
    pub(super) fn continuous_pass(&mut self, acc: Option<f64>) {
        let (Some(acc), Some((a, b))) = (acc, self.loop_a.zip(self.loop_b)) else {
            return;
        };
        self.pass_timing = mostly(
            self.scorer
                .groups
                .iter()
                .filter(|g| a <= g.t && g.t < b)
                .filter_map(|g| g.state),
        );
        let list = self.pass_hist.entry(loop_key(a, b)).or_default();
        let best_before = list.iter().copied().reduce(f64::max);
        list.push(acc);
        if self.continuous {
            // (the score panel's chip says how the pass went: no toast over the tab)
            self.arcade_pass(acc, best_before);
        }
    }

    /// O: continuous mode on or off, for the loop set.
    pub(super) fn toggle_continuous(&mut self) {
        if self.continuous {
            self.continuous = false;
            self.say("Continuous off: ", "the loop goes back to its lead-in");
            return;
        }
        let Some((a, _)) = self.range() else {
            self.say_for(
                "Continuous needs a loop: ",
                "a review spot (E), L for this section, or [ and ]",
                3.0,
            );
            return;
        };
        self.continuous = true;
        self.say_for("Continuous: ", "the loop plays on, every pass scored", 2.5);
        if !self.transport.playing() && self.countdown_until.is_none() {
            self.seek_lead_in(a);
            self.count_in();
        }
    }

    /// The pass under way: its accuracy over the notes judged so far, and how many those are.
    fn pass_so_far(&self) -> Option<(f64, usize)> {
        let (a, b) = self.loop_a.zip(self.loop_b)?;
        let (mut n, mut got) = (0usize, 0.0);
        for g in self.scorer.groups.iter().filter(|g| a <= g.t && g.t < b) {
            match g.state {
                Some(Judgement::Hit) => got += 1.0,
                Some(Judgement::Late | Judgement::Early) => got += 0.5,
                Some(Judgement::Miss) => {}
                None => continue,
            }
            n += 1;
        }
        (n > 0).then(|| (got / n as f64, n))
    }

    /// What lies along the foot is one slim strip at every window size (continuous mode's, or the review's), and
    /// the view ends above it, so it covers no row (P61 H3, H4). Closer rows where two of the setting's don't fit.
    /// The passes' cards come up over the view only when asked for (the pointer on the strip, or a click). `tab` is
    /// None on the highway.
    pub(super) fn foot_layout(&self, ctx: &egui::Context, well: Rect, tab: Option<&mut TabCtx>) -> Foot {
        let cont = self.continuous && self.loop_a.zip(self.loop_b).is_some();
        let mut foot = Foot {
            strip: false,
            compact: false,
            no_lyrics: false,
            view: well,
        };
        if !(cont || self.review_spot().is_some()) || self.overlay_up() {
            return foot;
        }
        foot.strip = cont;
        foot.view.max.y = snap(well.max.y - px(FOOT_GAP + STRIP_H + 8.0));
        if let Some(c) = tab
            && self.tab.reading_bottom(ctx, c, foot.view, self.tab.compact) > foot.view.max.y
        {
            foot.compact = true;
            foot.no_lyrics = cont && c.score == tab::Score::Both;
            if foot.no_lyrics {
                c.lyrics = &[];
            }
        }
        foot
    }

    /// The passes' plate, over the strip.
    pub(super) fn draw_continuous(&mut self, ui: &Ui, well: Rect, above: f32) -> Option<Rect> {
        if !self.continuous || self.loop_a.zip(self.loop_b).is_none() {
            return None;
        }
        let p = ui.painter().clone();
        let th = t();
        let passes = self.passes().to_vec();
        let (w, h) = (snap(px(430.0).min(well.width() - px(28.0))), px(PLATE_H));
        let bottom = above - px(8.0);
        let plate = Rect::from_min_size(ipos(well.min.x + px(14.0), bottom - h), vec2(w, h));
        paint::raised(&p, plate, Some(18.0), 6.0, Fill::Base, 0.0);
        let (lx, rx) = (snap(plate.min.x + px(16.0)), snap(plate.max.x - px(16.0)));
        let mut y = snap(plate.min.y + px(14.0));
        // the head: what this is, the pass under way, clean in a row
        let title = caps(&p, "CONTINUOUS", pos2(lx, y), 11.0, Align2::LEFT_TOP, None);
        let streak = clean_streak(&passes);
        let head = match self.pass_so_far() {
            Some((acc, _)) => format!("pass {}  ·  {} so far", passes.len() + 1, pct(acc)),
            None => format!("pass {}", passes.len() + 1),
        };
        let head_r = txt(
            &p,
            &head,
            ipos(rx, y - px(1.0)),
            12.0,
            th.text_2,
            700,
            Align2::RIGHT_TOP,
            None,
        );
        if streak >= 2 {
            // (between the title and the pass under way; the shorter form, or none, before it touches either)
            let x = snap(title.max.x + px(12.0));
            let forms = [format!("{streak} clean in a row"), format!("{streak} clean")];
            let st = Style::new(12.0, 800, th.hit);
            if let Some(words) = forms
                .iter()
                .find(|w| x + text::width(ui.ctx(), w, st) + px(10.0) <= head_r.min.x)
            {
                txt(
                    &p,
                    words,
                    ipos(x, y - px(1.0)),
                    12.0,
                    th.hit,
                    800,
                    Align2::LEFT_TOP,
                    None,
                );
            }
        }
        y = snap(y + px(22.0));
        // the last pass, big, and the best three beside it
        let cy = snap(y + px(20.0));
        // where the last pass's words end: the best three start clear of them
        let mut used = lx;
        match passes.last() {
            Some(&last) => {
                let col = pass_col(last);
                let r = txt(
                    &p,
                    &pct(last),
                    pos2(lx, cy),
                    30.0,
                    col,
                    800,
                    Align2::LEFT_CENTER,
                    None,
                );
                txt(
                    &p,
                    "last pass",
                    pos2(lx, r.max.y + px(1.0)),
                    11.0,
                    th.caption,
                    700,
                    Align2::LEFT_TOP,
                    None,
                );
                let word = pass_word(&passes);
                used = txt(
                    &p,
                    &word,
                    pos2(r.max.x + px(10.0), cy),
                    12.0,
                    th.text_2,
                    700,
                    Align2::LEFT_CENTER,
                    None,
                )
                .max
                .x;
            }
            None => {
                txt(
                    &p,
                    "Play along: each pass is scored when it ends",
                    pos2(lx, cy),
                    13.0,
                    th.text_2,
                    600,
                    Align2::LEFT_CENTER,
                    Some(snap(rx - lx)),
                );
            }
        }
        let top = top3(&passes);
        if !top.is_empty() {
            let tx = snap((lx + px(200.0)).max(used + px(14.0)));
            let label = caps(
                &p,
                "BEST 3",
                pos2(tx, cy - px(20.0)),
                10.0,
                Align2::LEFT_TOP,
                None,
            );
            // (the figures under the label, not into it)
            let row = snap(label.max.y);
            // (the pass numbers on one line, clear of the chart below)
            let under = snap(row + text::line_height(ui.ctx(), Style::new(14.0, 800, th.text)));
            let mut x = tx;
            for (k, (n, a)) in top.iter().enumerate() {
                let size = if k == 0 { 16.0 } else { 14.0 };
                // (a narrow plate shows the best one or two whole, not a third over its edge)
                if x + text::width(ui.ctx(), &pct(*a), Style::new(size, 800, th.text)) > rx {
                    break;
                }
                let r = txt(
                    &p,
                    &pct(*a),
                    pos2(x, row),
                    size,
                    if k == 0 { th.accent_ink } else { th.text },
                    800,
                    Align2::LEFT_TOP,
                    None,
                );
                txt(
                    &p,
                    &format!("#{n}"),
                    pos2(x, under),
                    10.0,
                    th.caption,
                    700,
                    Align2::LEFT_TOP,
                    None,
                );
                x = snap(r.max.x + px(16.0));
            }
        }
        // every pass a column (the latest COLUMNS), the clean line across, the best lit
        let chart = Rect::from_min_max(
            pos2(lx, snap(plate.max.y - px(52.0))),
            pos2(rx, snap(plate.max.y - px(12.0))),
        );
        paint::inset(&p, chart, Some(6.0), 2.0, Fill::Base);
        let inner = chart.shrink2(vec2(px(6.0), px(4.0)));
        let line_y = inner.max.y - inner.height() * CLEAN as f32;
        p.hline(
            inner.x_range(),
            line_y,
            egui::Stroke::new(px(1.0), th.hit.gamma_multiply(0.45)),
        );
        let shown = &passes[passes.len().saturating_sub(COLUMNS)..];
        let first_no = passes.len() - shown.len();
        let best_no = top.first().map(|t| t.0);
        let cw = inner.width() / COLUMNS as f32;
        for (k, &a) in shown.iter().enumerate() {
            let x = inner.min.x + k as f32 * cw;
            let hh = (inner.height() * a as f32).max(px(2.0));
            let col = if a >= CLEAN {
                th.hit
            } else if a >= 0.6 {
                th.warn
            } else {
                th.miss
            };
            let best = best_no == Some(first_no + k + 1);
            p.rect_filled(
                Rect::from_min_size(
                    pos2(x + px(1.0), inner.max.y - hh),
                    vec2((cw - px(2.0)).max(px(1.0)), hh),
                ),
                px(1.5),
                if best { col } else { col.gamma_multiply(0.7) },
            );
        }
        Some(plate)
    }

    /// Continuous mode's one strip, where the cards would cover the rows being read (`foot_layout`): the last pass, its best and number at the left,
    /// the score at the right, the review's keys (or the loop's) between. A click opens the passes' plate and the score
    /// panel over it (the small chevron at its top says so); a click on it or on them, or Esc, closes them. Resting
    /// the pointer on it does nothing (P61.R3 M3, over D1020's hover: it covered the notes).
    pub(super) fn draw_practice_strip(&mut self, ui: &Ui, well: Rect, area: Rect) {
        self.practice_strip = Rect::NOTHING;
        if !self.continuous || self.loop_a.zip(self.loop_b).is_none() {
            self.cards_rect = Rect::NOTHING;
            self.cards_pinned = false;
            return;
        }
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let h = px(STRIP_H);
        // (as wide as the stage it stands under; on the tab, inside its sheet, D1049)
        let side = if self.hw_on { 0.0 } else { px(14.0) };
        let w = snap(well.width() - 2.0 * side);
        let plate = Rect::from_min_size(ipos(well.min.x + side, well.max.y - px(12.0) - h), vec2(w, h));
        self.practice_strip = plate;
        paint::raised(&p, plate, Some(18.0), 6.0, Fill::Base, 0.0);
        crate::layoutcheck::floating(&ctx, ui.layer_id(), plate, "practice strip", true);
        let resp = interact(ui, plate, "practice-strip", Sense::click());
        if resp.clicked() {
            self.cards_pinned = !self.cards_pinned;
        }
        let cy = snap(plate.center().y);
        let apart = text::apart(
            &ctx,
            Style::new(13.0, 800, th.text),
            Style::new(12.0, 700, th.text),
            px(19.0),
        );
        let (y1, y2) = (cy + px(0.5) - apart / 2.0, cy + px(0.5) + apart / 2.0);
        let review = self.review_spot().map(|(i, s)| {
            let at = self.review.as_ref().and_then(|r| {
                let k = r.list.iter().position(|&x| x == i)?;
                Some(format!("{} / {}", k + 1, r.list.len()))
            });
            let pl = s.place();
            let title = format!(
                "{}  \u{b7}  {}  \u{b7}  was {} this run",
                s.name,
                pl.bars,
                pct(pl.accuracy())
            );
            (at.unwrap_or_else(|| "part".into()), title)
        });
        // the score at the right, the keys left of it
        let rx = snap(plate.max.x - px(16.0));
        let mult = self.arcade.mult();
        let score = group_digits(self.arcade.total as usize);
        let under = format!("{mult}x  \u{b7}  streak {}", self.arcade.streak);
        let sr = txt(
            &p,
            &score,
            pos2(rx, y1),
            18.0,
            th.text,
            800,
            Align2::RIGHT_CENTER,
            None,
        );
        let ur = txt(
            &p,
            &under,
            pos2(rx, y2),
            11.0,
            th.text_2,
            700,
            Align2::RIGHT_CENTER,
            None,
        );
        let keys_end = snap(sr.min.x.min(ur.min.x) - px(14.0));
        let keys = self.strip_key_list(review.is_some());
        let (btn, gap) = (px(34.0), px(6.0));
        let keys_w = keys.len() as f32 * (btn + gap) - gap;
        let bx0 = snap(keys_end - keys_w);
        // the last pass at the left
        let lx = snap(plate.min.x + px(16.0));
        let passes = self.passes().to_vec();
        let number = match (passes.last(), self.pass_so_far()) {
            (Some(&l), _) => (pct(l), pass_col(l)),
            (None, Some((acc, _))) => (pct(acc), th.text),
            (None, None) => ("\u{2013}".to_string(), th.caption),
        };
        let nr = txt(
            &p,
            &number.0,
            pos2(lx, cy),
            24.0,
            number.1,
            800,
            Align2::LEFT_CENTER,
            None,
        );
        let tx = snap(nr.max.x + px(10.0));
        let best = passes.iter().copied().reduce(f64::max);
        let first = match passes.is_empty() {
            true => "pass 1".to_string(),
            false => match self.pass_timing {
                Some(t) => format!("last pass  \u{b7}  {}  \u{b7}  {t}", pass_word(&passes)),
                None => format!("last pass  \u{b7}  {}", pass_word(&passes)),
            },
        };
        let second = match (best, self.pass_so_far()) {
            (Some(b), Some((now, _))) => format!(
                "best {}  \u{b7}  pass {}, {} so far",
                pct(b),
                passes.len() + 1,
                pct(now)
            ),
            (Some(b), None) => format!("best {}  \u{b7}  pass {}", pct(b), passes.len()),
            (None, _) => "scored when it ends".to_string(),
        };
        // (a new speed on its way takes the second line, with its bar along the top: R2 art A1)
        let second = match self.preparing() {
            Some((words, u)) => {
                progress_edge(&p, plate, u);
                #[cfg(test)]
                {
                    self.foot_progress = plate;
                }
                words
            }
            None => second,
        };
        let preparing = self.preparing().is_some();
        // (a loop just mastered has the strip's two lines, D1078)
        let moment = self
            .moment
            .as_ref()
            .filter(|m| {
                !preparing
                    && m.at.elapsed() < super::MOMENT
                    && self.loop_a.zip(self.loop_b).map(|(a, b)| loop_key(a, b)) == Some(m.key)
            })
            .map(|m| {
                (
                    "clean twice at full speed".to_string(),
                    format!("{}  \u{b7}  {}", m.place, m.next),
                )
            });
        let gold = moment.is_some().then(super::hud::gold);
        let (first, second) = moment.unwrap_or((first, second));
        let mut room = snap(bx0 - tx - px(10.0));
        // the review's place in its list, where there's room for it beside the words
        if let Some((at, title)) = &review {
            let st = Style::new(13.0, 800, th.accent_ink);
            let aw = text::width(&ctx, at, st);
            let words = text::width(&ctx, &second, Style::new(12.0, 700, th.text));
            if words + aw + px(14.0) <= room {
                let r = txt(
                    &p,
                    at,
                    pos2(bx0 - px(10.0), cy),
                    13.0,
                    th.accent_ink,
                    800,
                    Align2::RIGHT_CENTER,
                    None,
                );
                room = snap(r.min.x - tx - px(10.0));
                if ui.rect_contains_pointer(r.expand(px(6.0))) {
                    self.tip = Some((
                        Tip::parse(title),
                        pos2(r.center().x, plate.min.y - px(8.0)),
                        Align2::CENTER_BOTTOM,
                    ));
                }
            }
        }
        // (whole items off, never a cut word: the pass's timing before what it was, D1079)
        let whole = |s: &str, st: Style| {
            let items: Vec<String> = s.split("  \u{b7}  ").map(String::from).collect();
            let drop: Vec<usize> = (1..items.len()).rev().collect();
            super::review::fit_items(&ctx, items, &drop, st, room)
        };
        let first = whole(&first, Style::new(12.0, 700, th.text));
        let second = whole(&second, Style::new(12.0, 700, th.text));
        txt(
            &p,
            &first,
            pos2(tx, y1),
            12.0,
            gold.unwrap_or(th.text_2),
            if gold.is_some() { 800 } else { 700 },
            Align2::LEFT_CENTER,
            Some(room),
        );
        txt(
            &p,
            &second,
            pos2(tx, y2),
            12.0,
            if preparing { th.text_2 } else { th.caption },
            700,
            Align2::LEFT_CENTER,
            Some(room),
        );
        let over_key = self.strip_keys(ui, &keys, bx0, cy);
        // the sign that it opens, and which way a click goes
        let over = !over_key
            && ctx
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|m| plate.contains(m));
        if over {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        icons::icon(
            &p,
            if self.cards_pinned { Icon::Down } else { Icon::Up },
            pos2(plate.center().x, snap(plate.min.y + px(6.0))),
            12.0,
            th.text_2,
        );
        if !self.cards_pinned {
            self.cards_rect = Rect::NOTHING;
            self.arcade.hide();
            return;
        }
        let Some(cards) = self.over_stage(|s| s.draw_continuous(ui, well, plate.min.y)) else {
            return;
        };
        self.over_stage(|s| s.draw_arcade(ui, cards.max.x + px(10.0), cards.max.y, area));
        let right = (cards.max.x + px(300.0)).min(area.max.x - px(14.0));
        self.cards_rect = cards.union(Rect::from_min_max(cards.min, pos2(right, plate.min.y)));
        crate::layoutcheck::popover(&ctx, self.cards_rect, "practice cards");
        if interact(ui, cards, "practice-cards", Sense::click()).clicked() {
            self.cards_pinned = false;
        }
    }
}

/// How far a new speed has got, as an amber line along a strip's top edge.
pub(super) fn progress_edge(p: &egui::Painter, plate: Rect, u: Option<f32>) {
    let Some(u) = u else { return };
    let mut line = Rect::from_min_size(
        pos2(plate.min.x + px(18.0), plate.min.y),
        vec2(plate.width() - px(36.0), px(3.0)),
    );
    line.set_width(line.width() * u.clamp(0.0, 1.0));
    p.rect_filled(line, px(1.5), t().accent);
}

/// A pass's accuracy in its colour.
fn pass_col(acc: f64) -> egui::Color32 {
    let th = t();
    if acc >= CLEAN {
        th.hit
    } else if acc >= 0.6 {
        th.warn
    } else {
        th.miss
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_three_best_first() {
        assert_eq!(
            top3(&[0.5, 0.9, 0.7, 0.9, 0.6]),
            vec![(2, 0.9), (4, 0.9), (3, 0.7)]
        );
        assert_eq!(top3(&[0.4]), vec![(1, 0.4)]);
        assert!(top3(&[]).is_empty());
    }

    #[test]
    fn clean_in_a_row_counts_back_from_the_last() {
        assert_eq!(clean_streak(&[0.95, 0.5, 0.9, 0.92]), 2);
        assert_eq!(clean_streak(&[0.95, 0.5]), 0);
    }

    #[test]
    fn what_a_pass_is_called() {
        assert_eq!(pass_word(&[0.6]), "the first");
        assert_eq!(pass_word(&[0.6, 0.7]), "new best");
        assert_eq!(pass_word(&[0.6, 0.8, 0.7]), "2nd best");
        assert_eq!(pass_word(&[0.9, 0.8, 0.5, 0.7]), "3rd best");
        assert_eq!(pass_word(&[0.9, 0.8, 0.7, 0.65]), "down 5 points");
        assert_eq!(pass_word(&[0.9, 0.8, 0.7, 0.5, 0.6]), "up 10 points");
        // P61.R3: equal passes aren't "3rd best"
        assert_eq!(pass_word(&[1.0, 1.0]), "equals your best");
        assert_eq!(pass_word(&[1.0, 1.0, 1.0]), "equals your best");
        assert_eq!(pass_word(&[0.9, 0.8, 0.8]), "same as the last");
        assert_eq!(pass_word(&[0.9, 0.8, 0.7, 0.6, 0.6]), "same as the last");
    }

    #[test]
    fn a_loop_key_is_its_ends_in_ms() {
        assert_eq!(loop_key(1.0004, 2.5), (1000, 2500));
    }
}

#[cfg(test)]
mod timing_tests {
    use super::*;

    /// P61.R3: a pass of late notes says so (its figure is half, though every note was played).
    #[test]
    fn a_pass_mostly_late_says_late() {
        use Judgement::{Early, Hit, Late, Miss};
        assert_eq!(mostly([Late, Late, Hit].into_iter()), Some("mostly late"));
        assert_eq!(mostly([Early, Early, Miss].into_iter()), Some("mostly early"));
        assert_eq!(mostly([Late, Hit, Hit, Miss].into_iter()), None);
        assert_eq!(mostly([].into_iter()), None);
    }
}
