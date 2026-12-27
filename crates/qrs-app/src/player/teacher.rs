//! The Teacher tile and its full-screen panel (new in quickRS, P54.28, D470-D475; owner: "a difficulty bar so
//! people immediately see what difficulty they're at, can keep adjusting it, and with things that help them replay
//! a bar or keep replaying bits").
//!
//! One body, drawn in two places: a tile in the console's column (like the others: it folds, drags, reorders), and
//! a panel in the full screens' dock (P54.33; `dock.rs` places it with the score and the Shapes panel, draws its
//! plate and folds it to a pill): `DOCK_ID`, `DOCK_TITLE`, `dock_size`, `dock_draw` and `dock_pill`, the dock's
//! `Panel` field for field. The panel's body is the tile's a little shorter, so the card fits above the
//! highway's far end beside the other two: no title row (its level row says "TEACHER · LEVEL"), and what happens
//! next is the tip of the phrase's level, not a line.
//!
//! The body, top to bottom:
//! - the song's level ("62%"), how many phrases are mastered, − / + for the whole song;
//! - the bar: the song phrase by phrase, each column as wide as its phrase is long and filled to its level (the
//!   headroom dim, a mastered phrase in the hit colour, a locked one capped, the phrase being played outlined); a
//!   click goes to that phrase;
//! - this phrase: its level, − / +, the lock, and in words what happens next;
//! - Replay bar (Z) | Loop phrase (Shift L) as one pill; Auto | By hand, and the speed's stepper (P57.13b).
//!
//! A chart with one level says so and keeps the practice keys (D464).

use eframe::egui;
use egui::{Align2, CursorIcon, Rect, Sense, Ui, Vec2, pos2, vec2};
use qrs_analysis::dyndiff::Next;
use qrs_ui::icons::Icon;
use qrs_ui::paint::{self, Fill};
use qrs_ui::raster::mix;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::tip::{Gesture, Tip};
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle, PillSize, StepPart, interact};

use super::tiles::{at, caps, half, txt, whole};
use super::{PlayerView, SECTION_LEAD_IN, rules};
use crate::state::AppState;

const PAD_X: f32 = 16.0;
const PAD_Y: f32 = 14.0;
/// The small round keys (− / +, the lock).
const KEY: f32 = 26.0;
const BAR_H: f32 = 38.0;
/// The panel's width in the dock (the dock narrows it to the screen).
const PANEL_W: f32 = 320.0;

/// The tile's height (unscaled) with levels to pick, and for a chart with one level.
const H_LEVELS: f32 =
    PAD_Y + 12.0 + 12.0 + 34.0 + 10.0 + BAR_H + 12.0 + KEY + 4.0 + 16.0 + 10.0 + 30.0 + 10.0 + KEY + PAD_Y;
const H_ONE: f32 = PAD_Y + 12.0 + 12.0 + 18.0 + 2.0 + 16.0 + 10.0 + 30.0 + 10.0 + KEY + PAD_Y;
// (shorter for a chart with one level; with levels it has to fit a 574 px window's column beside another tile)
const _: () = assert!(H_ONE < H_LEVELS && H_LEVELS < 300.0);
/// The panel's body in the dock: the tile's with less air, a smaller figure, a lower bar and lower keys, no title
/// row and no line of words.
const PAD_C: f32 = 10.0;
const BAR_C: f32 = 26.0;
const H_LEVELS_C: f32 = PAD_C + 30.0 + 6.0 + BAR_C + 6.0 + KEY + 6.0 + 26.0 + 6.0 + KEY + PAD_C;
const H_ONE_C: f32 = PAD_C + 12.0 + 12.0 + 18.0 + 2.0 + 16.0 + 6.0 + 26.0 + 6.0 + KEY + PAD_C;
// (the highway's dock is a row under the toolbar, 58 down, and a card on the lanes fades the whole dock, the
// score with it. Over the lanes' far end, where the card is when the others are folded, there's room for the
// Shapes panel's 178 and little more)
const _: () = assert!(H_ONE_C < H_LEVELS_C && H_LEVELS_C <= 178.0);
/// The play column's tile (P57.19, D735): the panel's body without the row of Auto | By hand and the speed, which
/// live in Controls › Practise.
const H_LEVELS_T: f32 = H_LEVELS_C - 6.0 - KEY;
const H_ONE_T: f32 = H_ONE_C - 6.0 - KEY;

/// What happens next to a phrase, in words (short enough for the tile's width).
pub(super) fn next_words(next: Next) -> &'static str {
    match next {
        Next::OneLevel => "One level: nothing to pick here",
        Next::Locked => "Locked: it stays at this level",
        Next::Mastered => "Learned",
        Next::Top => "Every note: play it clean to learn it",
        Next::ByHand => "It stays where you put it",
        Next::Clean { easing: true, .. } => "One more rough pass eases it",
        Next::Clean { more: 1, .. } => "A clean pass steps it up",
        Next::Clean { .. } => "Two clean passes step it up",
    }
}

/// What happens next below 85% speed (P54.39b, D576).
pub(super) const SLOW_WORDS: &str = "Below 85% speed the level holds";

// -- the panel in the full screens' dock (P54.33) ------------------------------------------------------------------
//
// `PlayerView::dock_panels` has it as
// `Panel { id: DOCK_ID, title: DOCK_TITLE, size: dock_size(self), draw: dock_draw, pill: dock_pill }`. Open or
// folded is the dock's `<page>_full_<id>`: config.json `tab_full_teacher` and `hw_full_teacher`, open at first.

/// The panel's id in the dock.
pub(super) const DOCK_ID: &str = "teacher";
/// Its name on the folded pill.
pub(super) const DOCK_TITLE: &str = "Teacher";

/// The open panel's size at the scale in force (the dock narrows the width to the screen).
pub(super) fn dock_size(pv: &PlayerView) -> Vec2 {
    vec2(whole(px(PANEL_W)), pv.teacher_panel_height())
}

/// The dock's draw function: the tile (its screen and body) in `rect`, from its top and at its width. Returns the
/// height used. The plate around it, the fold key and the pill are the dock's.
pub(super) fn dock_draw(pv: &mut PlayerView, ui: &Ui, _st: &mut AppState, rect: Rect) -> f32 {
    let card = Rect::from_min_size(rect.min, vec2(rect.width(), pv.teacher_panel_height()));
    pv.tile_card(ui.painter(), card, false);
    pv.draw_teacher_body(ui, card, "panel", true);
    card.height()
}

/// The dock's pill summary: the song's level ("62%"), a dash for a chart with one level.
pub(super) fn dock_pill(pv: &PlayerView) -> String {
    match &pv.dd {
        Some(d) if pv.teacher_levels() => format!("{}%", (d.level() * 100.0).round() as i64),
        _ => "–".to_string(),
    }
}

/// A phrase's level as the Teacher says it, longest first: "All notes" at its top.
fn level_forms(level: i32, top: i32) -> Vec<String> {
    if level >= top {
        return vec!["All notes".to_string(), "All".to_string()];
    }
    vec![
        format!("Level {level} of {top}"),
        format!("Level {level}/{top}"),
        format!("Lvl {level}/{top}"),
        format!("{level}/{top}"),
    ]
}

/// The count under the song's level, longest first.
fn learned_forms(done: usize, of: usize) -> [String; 2] {
    [
        format!("{done} of {of} parts learned"),
        format!("{done}/{of} learned"),
    ]
}

/// Mastered phrase iterations of those in play: what the bar shows, a column each (a mastered group lights all of
/// its iterations' columns).
pub(super) fn mastered_phrases(dd: &qrs_analysis::dyndiff::Dd) -> (usize, usize) {
    let (mut done, mut of) = (0, 0);
    for i in 0..dd.phrases() {
        if dd.top(i) <= 0 {
            continue;
        }
        of += 1;
        if dd.group(i).is_some_and(|g| g.mastered) {
            done += 1;
        }
    }
    (done, of)
}

impl PlayerView {
    /// Whether the chart has levels to pick.
    pub(super) fn teacher_levels(&self) -> bool {
        self.dd.as_ref().is_some_and(|d| d.engine.in_play()) && !self.shot_one_level
    }

    /// The tile's height at the scale in force: the panel's compact body since P54.39a (D563: the tall tile was cut
    /// at the column's foot at every size, round 3 H3), without its speed row since P57.19.
    pub(super) fn teacher_height(&self) -> f32 {
        px(if self.teacher_levels() {
            H_LEVELS_T
        } else {
            H_ONE_T
        })
    }

    /// The dock's panel's height at the scale in force.
    fn teacher_panel_height(&self) -> f32 {
        px(if self.teacher_levels() {
            H_LEVELS_C
        } else {
            H_ONE_C
        })
    }

    /// The Teacher tile in the console's column. Returns its bottom.
    pub(super) fn draw_teacher_tile(&mut self, ui: &Ui, x: f32, y: f32, w: f32, lifting: bool) -> f32 {
        let card = Rect::from_min_size(pos2(x, y), vec2(w, self.teacher_height()));
        self.tile_card(ui.painter(), card, lifting);
        self.draw_teacher_body(ui, card, "tile", true);
        card.max.y
    }

    /// The body inside `card` (the tile's screen, or the dock's panel's). `id`: which of the two (their keys
    /// are separate widgets). `compact`: the panel's shorter body.
    fn draw_teacher_body(&mut self, ui: &Ui, card: Rect, id: &'static str, compact: bool) {
        let p = ui.painter().with_clip_rect(card.intersect(ui.clip_rect()));
        let th = t();
        let ctx = ui.ctx().clone();
        let (lx, rx) = (card.min.x + px(PAD_X), card.max.x - px(PAD_X));
        // (a length of the tile's, or the panel's)
        let len = |tile: f32, panel: f32| px(if compact { panel } else { tile });
        let levels = self.teacher_levels();
        // (the play column's tile, P57.19: no song − / +, no Auto | By hand, no speed: Controls › Practise has them;
        // the phrase's − / + and lock under the pointer)
        let tile = id == "tile";
        let hover = !tile
            || ctx
                .pointer_hover_pos()
                .is_some_and(|m| card.contains(m) && ui.clip_rect().contains(m));
        let mut yy = card.min.y + len(PAD_Y, PAD_C);
        if !(compact && levels) {
            caps(&p, "TEACHER", pos2(lx, yy), 12.0, Align2::LEFT_TOP, None);
            yy += px(24.0);
        }
        // a small round key with a sign on it (−, +, the lock; `on`: in the accent)
        let small =
            |r: Rect, name: &'static str, icon: Icon, on: bool, enabled: bool, ui: &Ui| -> egui::Response {
                widgets::button(
                    ui,
                    r,
                    ("teacher", id, name),
                    "",
                    "",
                    ButtonStyle {
                        icon: Some(icon),
                        icon_size: 11.0,
                        r: Some(KEY / 2.0),
                        accent: on,
                        enabled,
                        align: widgets::Align::Center,
                        ..Default::default()
                    },
                )
            };
        let key_at = |right: f32, y: f32, k: usize| -> Rect {
            // (the k-th round key from the right)
            let d = px(KEY);
            Rect::from_min_size(
                pos2(whole(right - d - k as f32 * (d + px(6.0))), whole(y)),
                vec2(d, d),
            )
        };
        // a stepper (qrs_ui's, P57.13b) whose right edge is `right`, centred on a key's row at `y`
        let step_at = |right: f32, y: f32, value_w: f32| -> Rect {
            let h = px(PillSize::Compact.h());
            let w = widgets::stepper_width(PillSize::Compact, value_w);
            Rect::from_min_size(pos2(whole(right - w), whole(y + (px(KEY) - h) / 2.0)), vec2(w, h))
        };
        let now = self.now();
        let here = self.dd_here();
        if levels && let Some(d) = &self.dd {
            // -- the song's level, − / + for all of it
            let levels = d.engine.levels();
            let pc = (d.ladder.fraction(&levels) * 100.0).round() as i64;
            // (phrases, as the bar has a column for each, not groups: "4 of 32" under 30 columns read wrong)
            let (done, of) = mastered_phrases(&d.engine);
            let row = len(34.0, 30.0);
            let cy = yy + half(row);
            let nr = text::draw(
                &p,
                &format!("{pc}%"),
                at(pos2(lx, cy)),
                Align2::LEFT_CENTER,
                Style::new(if compact { 22.0 } else { 26.0 }, 800, th.text),
                None,
            );
            let tx = nr.max.x + px(10.0);
            let room = if tile {
                rx
            } else {
                key_at(rx, yy, 1).min.x - px(8.0)
            } - tx;
            let half_apart = text::apart(
                &ctx,
                Style::new(10.0, 800, th.caption),
                Style::new(11.5, 600, th.text),
                px(18.0),
            ) / 2.0;
            caps(
                &p,
                if compact { "TEACHER · LEVEL" } else { "LEVEL" },
                // (4 px between the two lines' ink, R2 M16)
                pos2(tx, cy - half_apart),
                10.0,
                Align2::LEFT_CENTER,
                Some(room),
            );
            let learned = learned_forms(done, of);
            let learned = text::first_fit(
                &ctx,
                &[learned[0].as_str(), learned[1].as_str()],
                Style::new(11.5, 600, th.text),
                room,
            );
            txt(
                &p,
                &learned,
                pos2(tx, cy + half_apart),
                11.5,
                if done > 0 { th.text_2 } else { th.caption },
                600,
                Align2::LEFT_CENTER,
                Some(room),
            );
            let full = d.engine.full();
            let floor = levels.iter().all(|&l| l == 0);
            if !tile {
                // (− easier, + harder: the whole song a step; no value cell, the figure at the left says it)
                let r = step_at(rx, yy + half(row - px(KEY)), 0.0);
                let o = widgets::Stepper {
                    value: "",
                    value_w: 0.0,
                    down: "\u{2212}",
                    up: "+",
                    lit: false,
                    can_down: !floor,
                    can_up: !full,
                    size: PillSize::Compact,
                };
                let resp = widgets::stepper(ui, r, ("teacher", id, "song-step"), &o);
                if resp.down {
                    self.acts.push("easier".into());
                }
                if resp.up {
                    self.acts.push("harder".into());
                }
                if let Some(part @ (StepPart::Down | StepPart::Up)) = resp.hovered {
                    let k = if part == StepPart::Down { 0 } else { 2 };
                    let at = resp.rects.get(k).copied().unwrap_or(r);
                    self.tip = Some((
                        Tip::new(if part == StepPart::Down {
                            "Every phrase a step easier"
                        } else {
                            "Every phrase a step harder"
                        }),
                        pos2(at.center().x, r.min.y - px(6.0)),
                        Align2::CENTER_BOTTOM,
                    ));
                }
            }
            yy += row + len(10.0, 6.0);
            // -- the bar
            let bar = Rect::from_min_size(pos2(lx, whole(yy)), vec2(rx - lx, len(BAR_H, BAR_C)));
            self.draw_teacher_bar(ui, &p, bar, id, now, here);
            yy += bar.height() + len(12.0, 6.0);
            // -- this phrase
            let Some(d) = &self.dd else { return };
            let i = here.unwrap_or(0);
            let (level, top) = (d.engine.level(i), d.engine.top(i));
            let (locked, next) = (d.engine.locked(i), d.engine.next(i));
            let waiting = d.charted.get(i).is_some_and(|&c| c != level);
            let cy = yy + half(px(KEY));
            let cr = caps(&p, "THIS PHRASE", pos2(lx, cy), 10.0, Align2::LEFT_CENTER, None);
            let keys_left = key_at(rx, yy, 2).min.x - px(8.0);
            // ("Level 13 of 26": a level, not the 13th of 26 phrases; round 3. Shorter where the tile is narrow,
            // whole words or none)
            let room = keys_left - cr.max.x - px(10.0);
            let value = if top > 0 {
                let forms = level_forms(level, top);
                text::first_fit(
                    &ctx,
                    &forms.iter().map(String::as_str).collect::<Vec<_>>(),
                    Style::new(14.0, 800, th.text),
                    room,
                )
            } else {
                "–".to_string()
            };
            txt(
                &p,
                &value,
                pos2(cr.max.x + px(10.0), cy),
                14.0,
                th.text,
                800,
                Align2::LEFT_CENTER,
                Some(room),
            );
            let in_play = top > 0;
            // the lock, a key of its own (a state), and − + as one stepper left of it (P57.13b)
            if hover || locked {
                let r = key_at(rx, yy, 0);
                let resp = small(r, "dd_lock", Icon::Lock, locked, in_play, ui);
                if resp.clicked() && in_play {
                    self.acts.push("dd_lock".into());
                }
                if resp.hovered() {
                    self.tip = Some((
                        Tip::new(if locked {
                            "Locked: free this phrase"
                        } else {
                            "Lock this phrase at its level"
                        }),
                        pos2(r.center().x, r.min.y - px(6.0)),
                        Align2::CENTER_BOTTOM,
                    ));
                }
            }
            if hover {
                let r = step_at(key_at(rx, yy, 0).min.x - px(6.0), yy, 0.0);
                let o = widgets::Stepper {
                    value: "",
                    value_w: 0.0,
                    down: "\u{2212}",
                    up: "+",
                    lit: false,
                    can_down: in_play && level > 0,
                    can_up: in_play && level < top,
                    size: PillSize::Compact,
                };
                let resp = widgets::stepper(ui, r, ("teacher", id, "phrase-step"), &o);
                if resp.down {
                    self.acts.push("dd_down".into());
                }
                if resp.up {
                    self.acts.push("dd_up".into());
                }
                if let Some(part @ (StepPart::Down | StepPart::Up)) = resp.hovered {
                    let k = if part == StepPart::Down { 0 } else { 2 };
                    let at = resp.rects.get(k).copied().unwrap_or(r);
                    self.tip = Some((
                        Tip::new(if part == StepPart::Down {
                            "This phrase a step easier"
                        } else {
                            "This phrase a step harder"
                        }),
                        pos2(at.center().x, r.min.y - px(6.0)),
                        Align2::CENTER_BOTTOM,
                    ));
                }
            }
            // what happens next, in words: a line under the row; on the panel the tip of the phrase's level
            // (passes don't count below 85% speed, D576: said where the next step would be)
            let slow = !super::dd::dd_speed_counts(self.pending_speed.unwrap_or_else(|| self.speed()))
                && matches!(next, Next::Clean { .. } | Next::Top);
            let (words, col) = if waiting && top > 0 {
                (format!("Level {level} from its next turn"), th.accent_ink)
            } else if slow {
                (SLOW_WORDS.to_string(), th.caption)
            } else {
                (
                    next_words(next).to_string(),
                    if next == Next::Mastered {
                        th.hit
                    } else {
                        th.caption
                    },
                )
            };
            if compact {
                let r = Rect::from_min_max(pos2(lx, yy), pos2(keys_left, yy + px(KEY)));
                if interact(ui, r, ("teacher", id, "phrase"), Sense::hover()).hovered() {
                    self.tip = Some((
                        Tip::new(words),
                        pos2(r.center().x, r.min.y - px(6.0)),
                        Align2::CENTER_BOTTOM,
                    ));
                }
                yy += px(KEY + 6.0);
            } else {
                yy += px(KEY + 4.0);
                txt(
                    &p,
                    &words,
                    pos2(lx, yy + px(8.0)),
                    12.0,
                    col,
                    600,
                    Align2::LEFT_CENTER,
                    Some(rx - lx),
                );
                yy += px(16.0 + 10.0);
            }
        } else {
            txt(
                &p,
                "Every note shows",
                pos2(lx, yy + px(9.0)),
                14.0,
                th.text,
                800,
                Align2::LEFT_CENTER,
                Some(rx - lx),
            );
            yy += px(18.0 + 2.0);
            txt(
                &p,
                if self.levels_on {
                    "One level: slow it down or loop"
                } else {
                    "Difficulty levels are off"
                },
                pos2(lx, yy + px(8.0)),
                12.0,
                th.caption,
                600,
                Align2::LEFT_CENTER,
                Some(rx - lx),
            );
            yy += px(16.0) + len(10.0, 6.0);
        }
        // -- replay a bar, loop the phrase: one actions pill (P57.13b), the loop's word amber while it loops
        let looping = self.teacher_loop_on();
        let long = ["Replay bar", "Loop phrase"];
        let pr = Rect::from_min_size(pos2(whole(lx), whole(yy)), vec2(whole(rx - lx), len(30.0, 26.0)));
        let half_w = (pr.width() - 2.0 * px(3.0)) / 2.0;
        let fits = long
            .iter()
            .all(|l| text::width(&ctx, l, Style::new(12.0, 800, th.text)) + px(24.0) <= half_w);
        let labels = if fits { long } else { ["Bar", "Loop"] };
        let inks = [None, looping.then_some(th.accent_ink)];
        let seg = widgets::Segmented {
            size: 12.0,
            inks: Some(&inks),
            ..widgets::Segmented::actions(&labels, PillSize::Regular)
        };
        let resp = widgets::pill(ui, pr, ("teacher", id, "practise"), &seg);
        match resp.clicked {
            Some(0) => self.acts.push("dd_bar".into()),
            Some(1) => self.acts.push("dd_loop".into()),
            _ => {}
        }
        if let Some(k) = resp.hovered {
            let r = resp.rects.get(k).copied().unwrap_or(pr);
            let (tip, key) = if k == 0 {
                ("Back to the start of this bar and play it again", "Z")
            } else if looping {
                ("Stop looping this phrase", "Shift L")
            } else {
                ("Loop the phrase being played", "Shift L")
            };
            self.tip = Some((
                Tip::new(tip).keys(key),
                pos2(r.center().x, r.min.y - px(6.0)),
                Align2::CENTER_BOTTOM,
            ));
        }
        yy += len(30.0, 26.0) + len(10.0, 6.0);
        if tile {
            return;
        }
        // -- Auto | By hand, and the speed
        let cy = yy + half(px(KEY));
        let speed = self.pending_speed.unwrap_or_else(|| self.speed());
        let vw = px(52.0);
        let value = format!("{}%", (speed * 100.0).round() as i64);
        let o = widgets::Stepper {
            value: &value,
            value_w: vw,
            down: "\u{2212}",
            up: "+",
            lit: (speed - 1.0).abs() > 1e-6,
            can_down: true,
            can_up: true,
            size: PillSize::Compact,
        };
        let sr = step_at(rx, yy, vw);
        let resp = widgets::stepper(ui, sr, ("teacher", id, "speed"), &o);
        if resp.down {
            self.acts.push("slower".into());
        }
        if resp.up {
            self.acts.push("faster".into());
        }
        if resp.reset {
            self.acts.push("speed_set:1".into());
        }
        if let Some(part) = resp.hovered {
            let tip = match part {
                StepPart::Down => Some(Tip::new("Slower").keys("−")),
                StepPart::Up => Some(Tip::new("Faster").keys("=")),
                StepPart::Value if o.lit => {
                    Some(Tip::new("Full speed").how(&[(Gesture::Click, "back to 100%")]))
                }
                StepPart::Value => None,
            };
            if let Some(tip) = tip {
                let at = resp.rects.get(part as usize).copied().unwrap_or(sr);
                self.tip = Some((
                    tip,
                    pos2(at.center().x, sr.min.y - px(6.0)),
                    Align2::CENTER_BOTTOM,
                ));
            }
        }
        if levels {
            let auto = self.dd.as_ref().is_some_and(|d| d.engine.auto);
            let labels = ["AUTO", "BY HAND"];
            let seg = widgets::Segmented {
                caps: true,
                size: 10.0,
                ..widgets::Segmented::pill(&labels, Some(if auto { 0 } else { 1 }), PillSize::Compact)
            };
            let h = px(PillSize::Compact.h());
            let sw = widgets::pill_width(&ctx, &seg);
            let r = Rect::from_min_size(
                pos2(lx, whole(cy - h / 2.0)),
                vec2(whole(sw.min(sr.min.x - px(10.0) - lx)), h),
            );
            let resp = widgets::pill(ui, r, ("teacher", id, "auto"), &seg);
            if let Some(k) = resp.hovered {
                let at = resp.rects.get(k).copied().unwrap_or(r);
                self.tip = Some((
                    Tip::new(if k == 0 {
                        "Auto: clean passes raise a phrase, rough ones ease it"
                    } else {
                        "By hand: the level stays where you put it"
                    }),
                    pos2(at.center().x, r.min.y - px(6.0)),
                    Align2::CENTER_BOTTOM,
                ));
            }
            if resp.clicked.is_some_and(|k| (k == 0) != auto) {
                self.acts.push("dd_auto".into());
            }
        } else {
            caps(&p, "SPEED", pos2(lx, cy), 10.0, Align2::LEFT_CENTER, None);
        }
    }

    /// The song phrase by phrase: each column as wide as its phrase is long, filled to its level.
    fn draw_teacher_bar(
        &mut self,
        ui: &Ui,
        p: &egui::Painter,
        bar: Rect,
        id: &'static str,
        now: f64,
        here: Option<usize>,
    ) {
        let th = t();
        let Some(d) = &self.dd else { return };
        paint::inset(p, bar, Some(8.0), 2.0, Fill::Base);
        let inner = bar.shrink2(vec2(px(5.0), px(5.0)));
        let ph = &d.ladder.phrases;
        let (t0, t1) = (
            ph.first().map_or(0.0, |x| x.start).min(self.chart.first_note),
            self.chart.length.max(1.0),
        );
        let span = (t1 - t0).max(1e-6);
        let xt = |time: f64| inner.min.x + (((time - t0) / span).clamp(0.0, 1.0) as f32) * inner.width();
        let one = ui.ctx().pixels_per_point().recip();
        let headroom = mix(th.screen, th.caption, 0.22);
        let resp = interact(
            ui,
            bar.intersect(ui.clip_rect()),
            ("teacher", id, "bar"),
            Sense::click(),
        );
        let mouse = resp.hover_pos();
        let mut hovered: Option<usize> = None;
        for (i, x) in ph.iter().enumerate() {
            let end = ph.get(i + 1).map_or(t1, |n| n.start);
            let (x0, x1) = (whole(xt(x.start.max(t0))), whole(xt(end)));
            let col = Rect::from_min_max(pos2(x0, inner.min.y), pos2((x1 - one).max(x0 + one), inner.max.y));
            if mouse.is_some_and(|m| m.x >= x0 && m.x < x1.max(x0 + one)) {
                hovered = Some(i);
            }
            // (a phrase under 4 px wide read as a leftover stub, R1 L5)
            if here != Some(i) && x1 - x0 < px(4.0) {
                continue;
            }
            let (level, top) = (d.engine.level(i), d.engine.top(i));
            if top <= 0 {
                // one level: nothing to pick, a low step
                let r = Rect::from_min_max(pos2(col.min.x, col.max.y - px(3.0)), col.max);
                p.rect_filled(r, 0.0, th.tick);
            } else {
                p.rect_filled(col, 0.0, headroom);
                let g = d.engine.group(i);
                let h = (col.height() * level as f32 / top as f32).max(px(2.0));
                let fill = Rect::from_min_max(pos2(col.min.x, whole(col.max.y - h)), col.max);
                let mastered = g.is_some_and(|g| g.mastered);
                // (calm, P54.39a, D563: the phrases in a quiet ink, mastered ones a muted green, only the phrase
                // being played in the accent; 29 amber columns were the loudest thing in the player, round 3 H3)
                let fill_col = if here == Some(i) {
                    th.accent
                } else if mastered {
                    mix(th.screen, th.hit, 0.55)
                } else {
                    mix(th.screen, th.text_2, 0.42)
                };
                p.rect_filled(fill, 0.0, fill_col);
                if g.is_some_and(|g| g.locked) {
                    // locked: a cap on its column
                    let cap = Rect::from_min_size(col.min, vec2(col.width(), px(2.0)));
                    p.rect_filled(cap, 0.0, th.text_2);
                }
            }
            if here == Some(i) {
                // (the cursor: a soft-cornered box, no line through it, R1 L5)
                p.rect_stroke(
                    col.expand(one).intersect(bar),
                    2.0,
                    egui::Stroke::new(1.5 * one, th.text),
                    egui::StrokeKind::Outside,
                );
            }
        }
        // the playhead, where no phrase's box marks the place
        if here.is_none() {
            let x = whole(xt(now));
            p.rect_filled(
                Rect::from_min_max(pos2(x, bar.min.y + px(2.0)), pos2(x + one, bar.max.y - px(2.0))),
                0.0,
                th.text,
            );
        }
        if let Some(i) = hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            let (level, top) = (d.engine.level(i), d.engine.top(i));
            let what = if top > 0 {
                let at = if level >= top {
                    "all notes".to_string()
                } else {
                    format!("level {level} of {top}")
                };
                format!("Phrase {}  ·  {at}  ·  click to go there", i + 1)
            } else {
                format!("Phrase {}  ·  one level  ·  click to go there", i + 1)
            };
            self.tip = Some((
                Tip::parse(&what),
                pos2(bar.center().x, bar.min.y - px(6.0)),
                Align2::CENTER_BOTTOM,
            ));
            if resp.clicked() {
                self.acts.push(format!("dd_goto:{i}"));
            }
        }
    }

    /// The phrase iteration under the playhead as a stretch to loop: (start, end) in chart seconds.
    fn teacher_phrase_span(&self) -> Option<(f64, f64)> {
        let d = self.dd.as_ref()?;
        let i = d.ladder.at_time(self.now())?;
        let ph = &d.ladder.phrases;
        let a = if i == 0 {
            ph[0].start.min((self.chart.first_note - 1.0).max(0.0))
        } else {
            ph[i].start
        };
        let b = ph.get(i + 1).map_or(self.chart.length, |n| n.start);
        (b > a + 0.2).then_some((a, b))
    }

    /// Whether the loop is this phrase's.
    fn teacher_loop_on(&self) -> bool {
        match (self.range(), self.teacher_phrase_span()) {
            (Some((a, b)), Some((pa, pb))) => (a - pa).abs() < 0.02 && (b - pb).abs() < 0.02,
            _ => false,
        }
    }

    /// The tile's practice actions: `dd_bar` (replay this bar), `dd_loop` (loop this phrase, again to stop),
    /// `dd_goto:<i>` (to a phrase). True when `name` was one.
    pub(super) fn teacher_act(&mut self, name: &str) -> bool {
        if let Some(i) = name
            .strip_prefix("dd_goto:")
            .and_then(|v| v.parse::<usize>().ok())
        {
            if let Some(start) = self
                .dd
                .as_ref()
                .and_then(|d| d.ladder.phrases.get(i))
                .map(|p| p.start)
            {
                self.seek((start - SECTION_LEAD_IN).max(0.0) + self.offset);
                self.say(format!("Phrase {}", i + 1), "");
            }
            return true;
        }
        match name {
            "dd_bar" => {
                // this bar's first beat; the bar before when this one has only just begun
                let now = self.now();
                let bars: Vec<f64> = self
                    .chart
                    .beats
                    .iter()
                    .filter(|b| b.is_downbeat())
                    .map(|b| b.time)
                    .collect();
                let k = bars.partition_point(|&b| b <= now + 1e-6);
                let start = match k {
                    0 => 0.0,
                    k if now - bars[k - 1] < 0.6 && k >= 2 => bars[k - 2],
                    k => bars[k - 1],
                };
                self.seek(start + self.offset);
                if !self.transport.playing() && self.countdown_until.is_none() {
                    self.transport.play();
                }
                self.say("Replay the bar", "");
            }
            "dd_loop" => {
                if self.teacher_loop_on() {
                    self.clear_range();
                    self.say("Loop off", "");
                } else if let Some((a, b)) = self.teacher_phrase_span() {
                    self.set_range(a, b, rules::RangeFrom::Marks);
                    self.say("Looping this phrase", "");
                } else {
                    // (a chart without phrases: its section)
                    self.acts.push("loop_section".into());
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_for_what_is_next_fit_the_tile() {
        // (the tile's hint line: ~270 px at 12 pt holds about 42 characters)
        for n in [
            Next::OneLevel,
            Next::Locked,
            Next::Mastered,
            Next::Top,
            Next::ByHand,
            Next::Clean {
                more: 1,
                easing: false,
            },
            Next::Clean {
                more: 2,
                easing: false,
            },
            Next::Clean {
                more: 1,
                easing: true,
            },
        ] {
            let w = next_words(n);
            assert!(!w.is_empty() && w.chars().count() <= 40, "{w}");
            assert!(!w.contains("Rocksmith"));
        }
        assert_ne!(
            next_words(Next::Clean {
                more: 1,
                easing: false
            }),
            next_words(Next::Clean {
                more: 2,
                easing: false
            })
        );
    }

    #[test]
    fn the_top_level_is_all_notes_and_the_count_says_parts() {
        assert_eq!(level_forms(29, 29)[0], "All notes");
        assert_eq!(level_forms(13, 26)[0], "Level 13 of 26");
        assert_eq!(learned_forms(12, 17)[0], "12 of 17 parts learned");
    }

    #[test]
    fn the_panel_is_the_docks_shape() {
        // (P54.33's `dock::Draw` and `dock::Pill`, and its `<page>_full_<id>` switches)
        let _: super::super::dock::Draw = dock_draw;
        let _: super::super::dock::Pill = dock_pill;
        let _: fn(&PlayerView) -> Vec2 = dock_size;
        use super::super::dock::{Page, open_key};
        // (the keys a config.json may already hold)
        assert_eq!(open_key(Page::Tab, DOCK_ID), "tab_full_teacher");
        assert_eq!(open_key(Page::Highway, DOCK_ID), "hw_full_teacher");
        assert!(!DOCK_TITLE.is_empty() && !DOCK_TITLE.contains("Rocksmith"));
    }
}
