//! The controls in place of the tiles. Was a port of the controls half of rsplay/app.py `PlayerView`; redesigned in
//! P35.1 (D90, the owner's layout A of the controls review): three tabs, Practise / Sound / View, as a segmented strip
//! at the top, each fitting the panel at 1440 x 900 (it scrolls only in a smaller window).
//! - Practise: speed (a stepper and presets 50 / 70 / 100), difficulty (a notched slider) with level-up, the
//!   loop and Save as a lick, the practice modes (note by note, continuous, ear, count-in: its one home) with a line
//!   each, the take, the review.
//! - Sound: your guitar (hear it: its one home, the tone, recorded or synth guitar in the song), pitch, the stems one
//!   row each, and TIMING: the low-latency (FAST) switch (P54.20, D341: the same switch as the note widget's pill
//!   and Settings › Timing's, through `fastout::apply`) and a link to Settings › Timing (the buffer, the sync).
//! - View: what the tab shows (notation on or off: its one home), the highway's strings.
//!
//! P54.5 (D208) took out what had a home elsewhere: the Reduce delay card (Settings › Timing; D174 had put it
//! first here), "Go to" (the transport), "My Rigs (on the Rig tile)" (Shift T, the Rig tile), Tab or highway (the
//! toolbar's pill, V) and the two tile switches (each tile folds on its own header, Y for the lyrics).
//!
//! One on/off style throughout (`widgets::switch`), no knobs (the header's SPEED knob opens Practise). The panel
//! remembers its tab (config `controls_tab`). Every control here is also a key; the keys are drawn beside them.

use eframe::egui;
use egui::{Align2, CursorIcon, Painter, Pos2, Rect, Sense, Ui, pos2, vec2};
use qrs_library::Config;
use qrs_ui::icons::{self, Icon};
use qrs_ui::keys::{CapOn, keycap, keycap_width};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::{fmt_time, t};
use qrs_ui::units::{px, snap};
use qrs_ui::widgets::{self, ButtonStyle, Segmented, interact};

use super::{PlayerView, SPEEDS, tone_label};
use crate::settings::fastout;
use crate::state::{AppState, AudioMode};

/// The Sound tab's low-latency switch's action (the player hands it to `fastout::apply`, as Settings does).
pub const FASTOUT_ACT: &str = "fastout:exclusive";

/// Low-latency output (FAST) now: None when there's nothing to switch (no audio engine, or Silent mode).
pub fn fastout_state(st: &AppState) -> Option<bool> {
    match &st.audio {
        Some(a) if st.audio_mode != AudioMode::Silent => Some(a.prefs().exclusive),
        _ => None,
    }
}

/// The panel's tabs, in the strip's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CtrlTab {
    Practise,
    Sound,
    View,
}

impl CtrlTab {
    pub const ALL: [CtrlTab; 3] = [CtrlTab::Practise, CtrlTab::Sound, CtrlTab::View];

    pub fn key(self) -> &'static str {
        match self {
            CtrlTab::Practise => "practise",
            CtrlTab::Sound => "sound",
            CtrlTab::View => "view",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CtrlTab::Practise => "Practise",
            CtrlTab::Sound => "Sound",
            CtrlTab::View => "View",
        }
    }

    pub fn from_key(k: &str) -> Option<CtrlTab> {
        CtrlTab::ALL.into_iter().find(|t_| t_.key() == k)
    }
}

/// The tab the panel was last on (Practise at first; the old `panel_open` folds are ignored).
pub fn ctrl_tab(cfg: &Config) -> CtrlTab {
    CtrlTab::from_key(&cfg.str("controls_tab", "practise")).unwrap_or(CtrlTab::Practise)
}

pub fn set_ctrl_tab(cfg: &mut Config, tab: CtrlTab) {
    cfg.set("controls_tab", tab.key());
}

/// The speed presets beside the stepper: three, so none has to go at a narrow card, and 50 (where learning a song
/// starts) always shows (P54.39b, D582; 90 went: the ladder climbs from 85 to 100 by itself).
pub const PRESETS: [f64; 3] = [0.5, 0.7, 1.0];

/// The speed step nearest `v` (the presets, and anything typed into `speed_set:`, land on one of `SPEEDS`).
pub fn snap_speed(v: f64) -> f64 {
    SPEEDS
        .iter()
        .copied()
        .min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()))
        .unwrap_or(1.0)
}

/// The difficulty step from `cur` to `target` (both 0..1; the target lands on a tenth): what `change_mastery` takes.
pub fn diff_step(cur: f64, target: f64) -> f64 {
    let to = (target.clamp(0.0, 1.0) * 10.0).round() / 10.0;
    ((to - cur) * 100.0).round() / 100.0
}

/// The difficulty slider's stops (0, 10, ... 100 %).
const DIFF_STOPS: usize = 11;

/// A card's padding, the gap between cards, a row of keys' height.
const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
const KEY_H: f32 = 34.0;

/// A small-caps heading at the left of a card's top line.
fn heading(p: &Painter, s: &str, x: f32, cy: f32) -> Rect {
    text::caps(p, s, pos2(x, cy), 11.0, t().caption, Align2::LEFT_CENTER, None)
}

/// Text in the caption colour.
fn note(p: &Painter, s: &str, at: Pos2, anchor: Align2, max_w: Option<f32>) -> Rect {
    text::draw(p, s, at, anchor, Style::new(11.5, 500, t().caption), max_w)
}

/// Key caps (with "/" between alternatives as text; the keys between, a chord, on one cap) ending at `right`, centred
/// on `cy`. Returns their left edge.
fn keys_left_of(p: &Painter, keys: &[&str], right: f32, cy: f32) -> f32 {
    let th = t();
    let mut x = right;
    for (i, chord) in keys.split(|k| *k == "/").rev().enumerate() {
        if i > 0 {
            let r = text::draw(
                p,
                "/",
                pos2(x - px(3.0), cy),
                Align2::RIGHT_CENTER,
                Style::new(11.0, 500, th.caption),
                None,
            );
            x = r.min.x - px(3.0);
        }
        if !chord.is_empty() {
            let r = keycap(
                p,
                &chord.join(" "),
                pos2(x, cy),
                Align2::RIGHT_CENTER,
                11.0,
                cap_on(),
            );
            x = r.min.x - px(3.0);
        }
    }
    x
}

/// What key caps on the panel sit on: outlined in the glass ink (as on the glass keys).
fn cap_on() -> CapOn {
    CapOn::Ivory
}

/// A card: a well sunk into the console.
fn card(p: &Painter, r: Rect) {
    paint::inset(p, r, Some(18.0), 5.0, Fill::Base);
}

impl PlayerView {
    /// The controls in place of the tiles: the tab strip, then the tab's page. Scrolls only when the window is too
    /// small for the page, sliding out under the console's edges.
    pub(super) fn draw_controls(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect) {
        let p = ui.painter().clone();
        let tab = ctrl_tab(&st.config);
        // the tab strip stays put; the page under it scrolls if it must
        let strip = Rect::from_min_size(area.min, vec2(area.width(), px(44.0)));
        let labels: Vec<&str> = CtrlTab::ALL.iter().map(|t_| t_.label()).collect();
        let sel = CtrlTab::ALL.iter().position(|t_| *t_ == tab);
        let seg = Segmented {
            size: 14.0,
            r: 16.0,
            inner_r: 12.0,
            pad: 5.0,
            ..Segmented::new(&labels, sel)
        };
        let (_, hit) = widgets::segmented(ui, strip, "ctrl-tabs", &seg);
        if let Some(i) = hit
            && Some(i) != sel
        {
            self.acts.push(format!("ctrl_tab:{}", CtrlTab::ALL[i].key()));
        }
        let page = Rect::from_min_max(pos2(area.min.x, strip.max.y + px(GAP)), area.max);
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(page));
        cui.set_clip_rect(page.intersect(ui.clip_rect()));
        let top = page.min.y - snap(self.ctrl_scroll);
        let (x, w) = (page.min.x, page.width());
        let bottom = match tab {
            CtrlTab::Practise => self.draw_practise_page(&cui, st, x, top, w),
            CtrlTab::Sound => self.draw_sound_page(&cui, st, x, top, w),
            CtrlTab::View => self.draw_view_page(&cui, st, x, top, w),
        };
        self.ctrl_max = (bottom - top - page.height()).max(0.0);
        self.ctrl_scroll = self.ctrl_scroll.clamp(0.0, self.ctrl_max);
        if self.ctrl_scroll > 0.5 || self.ctrl_scroll < self.ctrl_max - 0.5 {
            // what's behind the edges (the console's face) laid back over the content, fading out inwards
            let pad = px(16.0);
            let console = Rect::from_min_max(
                area.min - vec2(pad, pad),
                pos2(area.max.x + pad, area.max.y + px(12.0) + px(48.0) + pad),
            );
            paint::fade_edges(
                &p,
                page,
                self.ctrl_scroll > 0.5,
                self.ctrl_scroll < self.ctrl_max - 0.5,
                24.0,
                paint::FaceKind::Base {
                    rect: console,
                    sunk: false,
                },
            );
        }
    }

    // -- the pieces every page uses ------------------------------------------------------------------------------

    /// A card's top line: its heading at the left and, at the right, a caption and its keys. Returns the y below it.
    #[allow(clippy::too_many_arguments)]
    fn card_top(&self, p: &Painter, title: &str, lx: f32, rx: f32, y: f32, hint: &str, keys: &[&str]) -> f32 {
        let cy = y + px(9.0);
        let hr = heading(p, title, lx, cy);
        let kx = if keys.is_empty() {
            rx
        } else {
            keys_left_of(p, keys, rx, cy) - px(3.0)
        };
        if !hint.is_empty() {
            note(
                p,
                hint,
                pos2(kx, cy),
                Align2::RIGHT_CENTER,
                Some((kx - hr.max.x - px(12.0)).max(px(20.0))),
            );
        }
        y + px(18.0) + px(8.0)
    }

    /// A row with a name (its key cap after it, an explanation under it) and a switch at the right; the whole row
    /// clicks. Pushes `action` when clicked.
    #[allow(clippy::too_many_arguments)]
    fn switch_row(
        &mut self,
        ui: &Ui,
        row: Rect,
        label: &str,
        key: &str,
        explain: &str,
        on: bool,
        action: &str,
        enabled: bool,
    ) {
        let p = ui.painter();
        let th = t();
        let sw = Rect::from_min_size(
            pos2(row.max.x - px(46.0), snap(row.center().y - px(12.0))),
            vec2(px(46.0), px(24.0)),
        );
        let resp = interact(
            ui,
            row,
            ("ctrl-sw", action),
            if enabled { Sense::click() } else { Sense::hover() },
        );
        let hot = enabled && resp.hovered();
        widgets::draw_switch(p, sw, egui::Id::new(("ctrl-sw-k", action)), on);
        let ly = if explain.is_empty() {
            row.center().y
        } else {
            row.center().y - px(8.0)
        };
        let col = if enabled { th.text } else { th.caption };
        let lr = text::draw(
            p,
            label,
            pos2(row.min.x, ly),
            Align2::LEFT_CENTER,
            Style::new(13.0, 700, col),
            Some(sw.min.x - row.min.x - px(40.0)),
        );
        if !key.is_empty() {
            keycap(
                p,
                key,
                pos2(lr.max.x + px(7.0), ly),
                Align2::LEFT_CENTER,
                10.0,
                cap_on(),
            );
        }
        if !explain.is_empty() {
            note(
                p,
                explain,
                pos2(row.min.x, ly + px(17.0)),
                Align2::LEFT_CENTER,
                Some(sw.min.x - row.min.x - px(8.0)),
            );
        }
        if hot {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            self.acts.push(action.into());
        }
    }

    /// A line that goes somewhere (Settings, the pedalboard): caption text, an arrow, its key. Pushes `action`.
    fn link_row(&mut self, ui: &Ui, x: f32, cy: f32, max_w: f32, label: &str, key: &str, action: &str) {
        let p = ui.painter();
        let th = t();
        let ctx = ui.ctx();
        let st = Style::new(12.0, 600, th.caption);
        let key_w = if key.is_empty() {
            0.0
        } else {
            keycap_width(ctx, key, 10.0) + px(6.0)
        };
        let lw = text::width(ctx, label, st).min(max_w - px(16.0) - key_w);
        let hit = Rect::from_min_size(
            pos2(x - px(4.0), cy - px(11.0)),
            vec2(lw + px(16.0) + key_w + px(8.0), px(22.0)),
        );
        let resp = interact(ui, hit, ("ctrl-link", action), Sense::click());
        let col = if resp.hovered() { th.text } else { th.caption };
        let lr = text::draw(
            p,
            label,
            pos2(x, cy),
            Align2::LEFT_CENTER,
            Style { color: col, ..st },
            Some(lw + px(1.0)),
        );
        icons::icon(p, Icon::Right, pos2(lr.max.x + px(8.0), cy), 11.0, col);
        if !key.is_empty() {
            keycap(
                p,
                key,
                pos2(lr.max.x + px(16.0), cy),
                Align2::LEFT_CENTER,
                10.0,
                cap_on(),
            );
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            self.acts.push(action.into());
        }
    }

    /// A key (a glass plate on the dark themes, ivory elsewhere). Pushes `action` when clicked.
    #[allow(clippy::too_many_arguments)]
    fn key_btn(
        &mut self,
        ui: &Ui,
        r: Rect,
        label: &str,
        key: &str,
        action: &str,
        active: bool,
        enabled: bool,
    ) {
        let size = if matches!(label, "−" | "+") { 17.0 } else { 12.5 };
        // (the key cap goes when label and cap don't both fit: "Record a t… Ctrl R" at 980 wide, P54.13)
        let key = if !key.is_empty() && widgets::button_width(ui.ctx(), label, key, size, false) > r.width() {
            ""
        } else {
            key
        };
        let style = ButtonStyle {
            active,
            enabled,
            // (a stepper's − and + read as signs)
            size,
            r: Some(12.0),
            align: if key.is_empty() {
                widgets::Align::Center
            } else {
                widgets::Align::Split
            },
            ..Default::default()
        };
        if widgets::button(ui, r, ("ctrl-key", action), label, key, style).clicked() {
            self.acts.push(action.into());
        }
    }

    /// A two-way choice beside a name (Recorded | Synth, As charted | In the key). Pushes `action` when the other
    /// option is clicked.
    fn choice(&mut self, ui: &Ui, r: Rect, id: &'static str, labels: &[&str], sel: usize, action: &str) {
        let seg = Segmented {
            size: 12.0,
            r: 13.0,
            inner_r: 10.0,
            pad: 4.0,
            ..Segmented::new(labels, Some(sel))
        };
        // (sized to their bold labels: halves cut "As charted", P54.13)
        let seg = widgets::fit_segmented(ui.ctx(), r.width(), seg, None);
        let (_, hit) = widgets::segmented(ui, r, id, &seg);
        if hit.is_some_and(|i| i != sel) {
            self.acts.push(action.into());
        }
    }

    /// A name with its key cap at the left of a row (the row's control is drawn by the caller). Returns its rect.
    fn row_name(&self, p: &Painter, label: &str, key: &str, x: f32, cy: f32) -> Rect {
        let th = t();
        let lr = text::draw(
            p,
            label,
            pos2(x, cy),
            Align2::LEFT_CENTER,
            Style::new(13.0, 700, th.text),
            None,
        );
        if key.is_empty() {
            return lr;
        }
        let kr = keycap(
            p,
            key,
            pos2(lr.max.x + px(7.0), cy),
            Align2::LEFT_CENTER,
            10.0,
            cap_on(),
        );
        lr.union(kr)
    }

    /// A stepper: a round − key, the value, a round + key. Returns its right edge.
    #[allow(clippy::too_many_arguments)]
    fn stepper(&mut self, ui: &Ui, x: f32, y: f32, value: &str, value_w: f32, less: &str, more: &str) -> f32 {
        let th = t();
        let d = px(KEY_H);
        let minus = Rect::from_min_size(pos2(x, y), vec2(d, d));
        self.key_btn(ui, minus, "−", "", less, false, true);
        let vx = minus.max.x + px(4.0);
        text::draw(
            ui.painter(),
            value,
            pos2(vx + value_w / 2.0, minus.center().y),
            Align2::CENTER_CENTER,
            Style::new(16.0, 800, th.accent_ink),
            None,
        );
        let plus = Rect::from_min_size(pos2(vx + value_w + px(4.0), y), vec2(d, d));
        self.key_btn(ui, plus, "+", "", more, false, true);
        plus.max.x
    }

    // -- Practise ------------------------------------------------------------------------------------------------

    /// Speed and difficulty, the loop, the practice modes. Returns the page's bottom.
    fn draw_practise_page(&mut self, ui: &Ui, st: &mut AppState, x: f32, y: f32, w: f32) -> f32 {
        let dd = (
            super::dd::auto_on(&st.config),
            super::dd::StartAt::from_config(&st.config),
        );
        let y = self.draw_speed_card(ui, x, y, w, dd) + px(GAP);
        let y = self.draw_loop_card(ui, x, y, w) + px(GAP);
        self.draw_modes_card(ui, x, y, w)
    }

    /// SPEED (a stepper and the presets) and DIFFICULTY (a notched slider: the song's level) with the loop's ladder,
    /// "Adapt as I play" and where new songs start (P54.28; `dd`: those two as the config has them). Returns its
    /// bottom.
    fn draw_speed_card(
        &mut self,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        (auto, start): (bool, super::dd::StartAt),
    ) -> f32 {
        let p = ui.painter().clone();
        let th = t();
        let h = px(PAD) * 2.0
            + px(26.0)
            + px(KEY_H)
            + px(16.0)
            + px(26.0)
            + px(26.0)
            + px(8.0)
            + px(28.0)
            + px(4.0 + 28.0 + 10.0 + 22.0 + 30.0);
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let (lx, rx) = (x + px(PAD), r.max.x - px(PAD));
        let mut yy = self.card_top(&p, "SPEED", lx, rx, y + px(PAD), "", &["Ctrl", "=", "/", "="]);
        let speed = self.pending_speed.unwrap_or_else(|| self.speed());
        let pct = (speed * 100.0).round() as i64;
        let right = self.stepper(ui, lx, yy, &format!("{pct}%"), px(50.0), "slower", "faster");
        // the presets: equal keys in what's left, lit when the speed is on one
        let gap = px(4.0);
        let x0 = right + px(10.0);
        let shown: &[f64] = &PRESETS;
        let n = shown.len() as f32;
        let pw = ((rx - x0 - gap * (n - 1.0)) / n).floor();
        for (i, v) in shown.iter().enumerate() {
            let pr = Rect::from_min_size(pos2(x0 + i as f32 * (pw + gap), yy), vec2(pw, px(KEY_H)));
            // (lit by an amber label: a light wouldn't fit beside the number)
            let style = ButtonStyle {
                accent: (speed - v).abs() < 1e-6,
                size: 12.5,
                r: Some(12.0),
                ..Default::default()
            };
            let label = format!("{}", (v * 100.0).round() as i64);
            if widgets::button(ui, pr, ("ctrl-preset", i), &label, "", style).clicked() {
                self.acts.push(format!("speed_set:{v}"));
            }
        }
        yy += px(KEY_H) + px(16.0);
        // the difficulty: what the slider is set to while it's dragged
        let shown = self.diff_preview.unwrap_or(self.mastery);
        let cy = yy + px(9.0);
        let hr = heading(&p, "DIFFICULTY", lx, cy);
        text::draw(
            &p,
            &format!("{}%", (shown * 100.0).round() as i64),
            pos2(hr.max.x + px(10.0), cy),
            Align2::LEFT_CENTER,
            Style::new(14.0, 800, th.text),
            None,
        );
        keys_left_of(&p, &["Ctrl", "↓", "/", "Ctrl", "↑"], rx, cy);
        yy += px(26.0);
        let groove = Rect::from_min_size(
            pos2(lx + px(4.0), snap(yy + px(13.0) - px(4.0))),
            vec2(rx - lx - px(8.0), px(8.0)),
        );
        let hit = groove.expand2(vec2(px(10.0), px(12.0)));
        let resp = interact(ui, hit, "ctrl-diff", Sense::click_and_drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let at = |pos: Pos2| ((pos.x - groove.min.x) / groove.width()).clamp(0.0, 1.0) as f64;
        if (resp.dragged() || resp.is_pointer_button_down_on())
            && let Some(pos) = resp.interact_pointer_pos()
        {
            self.diff_preview = Some(((at(pos) * 10.0).round() / 10.0).clamp(0.0, 1.0));
        }
        if resp.drag_stopped() || resp.clicked() {
            let target = resp
                .interact_pointer_pos()
                .map(at)
                .or(self.diff_preview)
                .unwrap_or(self.mastery);
            self.diff_preview = None;
            if diff_step(self.mastery, target).abs() > 1e-9 {
                self.acts
                    .push(format!("diff_set:{}", (target * 10.0).round() / 10.0));
            }
        } else if !resp.dragged() && !resp.is_pointer_button_down_on() {
            self.diff_preview = None;
        }
        widgets::slider_notched(
            &p,
            groove,
            shown as f32,
            DIFF_STOPS,
            18.0,
            resp.hovered() || resp.dragged(),
        );
        yy += px(26.0) + px(8.0);
        // one switch, Auto (P54.39b, D581: "Step up after clean loops" and "Adapt the level as I play" both raised
        // the level after clean play): the phrases' levels follow the passes, a loop steps its speed then its level.
        // The Teacher tile is its home (Auto | By hand, this phrase, the lock); this is the same switch
        let levels = self.teacher_levels();
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + px(28.0))),
            "Auto: adapt as I play",
            "",
            "",
            auto,
            "dd_auto",
            true,
        );
        yy += px(28.0 + 4.0);
        note(
            &p,
            "This phrase's level and its lock: the Teacher tile",
            pos2(lx, yy + px(14.0)),
            Align2::LEFT_CENTER,
            Some(rx - lx),
        );
        yy += px(28.0 + 10.0);
        let hr = heading(&p, "NEW SONGS START AT", lx, yy + px(9.0));
        if !levels {
            note(
                &p,
                "this chart has one level",
                pos2(rx, hr.center().y),
                Align2::RIGHT_CENTER,
                Some(rx - hr.max.x - px(10.0)),
            );
        }
        yy += px(22.0);
        let labels: Vec<&str> = super::dd::StartAt::ALL.iter().map(|s| s.label()).collect();
        let sel = super::dd::StartAt::ALL
            .iter()
            .position(|s| *s == start)
            .unwrap_or(0);
        let sr = Rect::from_min_size(pos2(lx, yy), vec2(rx - lx, px(30.0)));
        let seg = Segmented {
            size: 12.0,
            r: 13.0,
            inner_r: 10.0,
            pad: 4.0,
            ..Segmented::new(&labels, Some(sel))
        };
        let seg = widgets::fit_segmented(ui.ctx(), sr.width(), seg, None);
        let (_, hit) = widgets::segmented(ui, sr, "ctrl-dd-start", &seg);
        if let Some(i) = hit.filter(|i| *i != sel) {
            self.acts
                .push(format!("dd_start:{}", super::dd::StartAt::ALL[i].key()));
        }
        r.max.y
    }

    /// LOOP: its readout, Start / End / Section / Clear, Save as a lick. Returns its bottom.
    fn draw_loop_card(&mut self, ui: &Ui, x: f32, y: f32, w: f32) -> f32 {
        let p = ui.painter().clone();
        let th = t();
        let h = px(PAD) * 2.0 + px(26.0) + px(40.0) + px(10.0) + px(KEY_H) + px(8.0) + px(KEY_H);
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let (lx, rx) = (x + px(PAD), r.max.x - px(PAD));
        let mut yy = self.card_top(&p, "LOOP", lx, rx, y + px(PAD), "or drag across the tab", &[]);
        let disp = Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + px(40.0)));
        paint::display(&p, disp, Some(12.0), 3.0);
        let cy = disp.center().y;
        let tx = disp.min.x + px(14.0);
        match (self.loop_a, self.loop_b) {
            (Some(a), Some(b)) => {
                let ta = text::draw(
                    &p,
                    &format!("{}–{}", fmt_time(a), fmt_time(b)),
                    pos2(tx, cy),
                    Align2::LEFT_CENTER,
                    Style::new(15.0, 800, th.text),
                    None,
                );
                if !self.tab.measures.is_empty() {
                    let (ma, mb) = (
                        self.tab.measure_at(a).map(|m| m.number).unwrap_or(0),
                        self.tab.measure_at(b - 1e-3).map(|m| m.number).unwrap_or(0),
                    );
                    note(
                        &p,
                        &if ma == mb {
                            format!("bar {ma}")
                        } else {
                            format!("bars {ma}–{mb}")
                        },
                        pos2(ta.max.x + px(10.0), cy),
                        Align2::LEFT_CENTER,
                        None,
                    );
                }
                // the ladder's rung when it has a clean pass to its name ("75% → 80% · 1 of 2 clean"), else the
                // pass (P54.13: the ladder's state was only ever a toast)
                let ladder = self.ladder_state();
                if !ladder.is_empty() || self.loop_passes > 0 {
                    let s = if ladder.is_empty() {
                        format!(
                            "pass {}{}",
                            self.loop_passes,
                            self.loop_acc
                                .map(|a| format!("  ·  {}%", (a * 100.0).round_ties_even() as i64))
                                .unwrap_or_default()
                        )
                    } else {
                        ladder
                    };
                    text::draw(
                        &p,
                        &s,
                        pos2(disp.max.x - px(14.0), cy),
                        Align2::RIGHT_CENTER,
                        Style::new(13.0, 800, th.accent_ink),
                        None,
                    );
                }
            }
            (Some(a), None) => {
                text::draw(
                    &p,
                    &format!("from {}: set the end with ]", fmt_time(a)),
                    pos2(tx, cy),
                    Align2::LEFT_CENTER,
                    Style::new(13.0, 700, th.text_2),
                    Some(disp.max.x - px(14.0) - tx),
                );
            }
            _ => {
                text::draw(
                    &p,
                    "No loop: set one with the keys",
                    pos2(tx, cy),
                    Align2::LEFT_CENTER,
                    Style::new(13.0, 700, th.caption),
                    Some(disp.max.x - px(14.0) - tx),
                );
            }
        }
        yy = disp.max.y + px(10.0);
        // Start / End / Section in a row; Clear and Save as a lick under them
        let gap = px(6.0);
        let kw = ((rx - lx - 2.0 * gap) / 3.0).floor();
        let has_loop = self.loop_a.zip(self.loop_b).is_some();
        let keys = [
            ("Start", "[", "loop_start", self.loop_a.is_some(), true),
            ("End", "]", "loop_end", self.loop_b.is_some(), true),
            ("Section", "L", "loop_section", false, true),
            ("Clear", "\\", "clear_loop", false, true),
            ("Save as a lick", "Ctrl S", "lick_loop", false, has_loop),
        ];
        for (i, (label, key, action, on, enabled)) in keys.into_iter().enumerate() {
            let (col, row) = (i % 3, i / 3);
            let kx = lx + col as f32 * (kw + gap);
            let kr = Rect::from_min_max(
                pos2(kx, yy + row as f32 * (px(KEY_H) + px(8.0))),
                pos2(
                    if i == 4 { rx } else { kx + kw },
                    yy + row as f32 * (px(KEY_H) + px(8.0)) + px(KEY_H),
                ),
            );
            // (the key cap goes when the label and cap don't both fit: "Secti… L" at 980x574, P54.13)
            let key = if widgets::button_width(ui.ctx(), label, key, 12.0, false) > kr.width() {
                ""
            } else {
                key
            };
            let style = ButtonStyle {
                active: on,
                enabled,
                size: 12.0,
                r: Some(12.0),
                align: if key.is_empty() {
                    widgets::Align::Center
                } else {
                    widgets::Align::Split
                },
                ..Default::default()
            };
            if widgets::button(ui, kr, ("ctrl-loop", action), label, key, style).clicked() {
                self.acts.push(action.into());
            }
        }
        r.max.y
    }

    /// PRACTISE IT: note by note, continuous, ear mode, each with a line; a take and listening back; the review.
    /// Returns its bottom.
    fn draw_modes_card(&mut self, ui: &Ui, x: f32, y: f32, w: f32) -> f32 {
        let p = ui.painter().clone();
        let row_h = px(39.0);
        let h = px(PAD) * 2.0 + px(26.0) + 5.0 * row_h + px(8.0) + px(KEY_H) + px(10.0) + px(22.0);
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let (lx, rx) = (x + px(PAD), r.max.x - px(PAD));
        let mut yy = self.card_top(&p, "PRACTISE IT", lx, rx, y + px(PAD), "", &[]);
        let modes = [
            (
                "Note by note",
                "W",
                "waits for each note  ·  Enter skips",
                self.nbn,
                "nbn",
            ),
            (
                "Continuous",
                "O",
                "loops without stopping, every pass scored",
                self.continuous,
                "continuous",
            ),
            (
                "Ear mode",
                "H",
                "notes hidden until you play them",
                self.ear,
                "ear",
            ),
            (
                "Count-in",
                "Shift C",
                "3, 2, 1 before playing: songs, loops, spots, takes",
                self.countdown_on,
                "countdown",
            ),
            (
                "Click",
                "Shift M",
                "a metronome on the song's beats, at its speed",
                self.practice.click_on,
                "song_click",
            ),
        ];
        for (label, key, explain, on, action) in modes {
            let row = Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h));
            self.switch_row(ui, row, label, key, explain, on, action, true);
            yy += row_h;
        }
        yy += px(8.0);
        let gap = px(8.0);
        let bw = ((rx - lx - gap) / 2.0).floor();
        let recording = self.take.as_ref().is_some_and(|s| s.recording());
        let can_listen = self.take.as_ref().is_some_and(|s| s.has_input());
        let listening = self.take.as_ref().is_some_and(|s| s.listening());
        self.key_btn(
            ui,
            Rect::from_min_size(pos2(lx, yy), vec2(bw, px(KEY_H))),
            "Record a take",
            "Ctrl R",
            "take:record",
            recording,
            true,
        );
        self.key_btn(
            ui,
            Rect::from_min_size(pos2(lx + bw + gap, yy), vec2(rx - lx - bw - gap, px(KEY_H))),
            if listening {
                "Stop listening"
            } else {
                "Listen back"
            },
            "B",
            "take:listen",
            listening,
            can_listen,
        );
        yy += px(KEY_H) + px(10.0);
        self.link_row(
            ui,
            lx,
            yy + px(11.0),
            rx - lx,
            "Review the run: spots to practise",
            "E",
            "review",
        );
        r.max.y
    }

    // -- Sound ---------------------------------------------------------------------------------------------------

    /// Your guitar, pitch, the stems, timing. Returns the page's bottom.
    fn draw_sound_page(&mut self, ui: &Ui, st: &mut AppState, x: f32, y: f32, w: f32) -> f32 {
        let y = self.draw_guitar_card(ui, st, x, y, w) + px(GAP);
        let y = self.draw_pitch_card(ui, x, y, w) + px(GAP);
        let y = if self.mixer.stems.is_some() {
            self.draw_stems_card(ui, x, y, w) + px(GAP)
        } else {
            y
        };
        self.draw_timing_card(ui, st, x, y, w)
    }

    /// YOUR GUITAR: hear it, the tone, recorded or synth guitar in the song. Returns its bottom.
    fn draw_guitar_card(&mut self, ui: &Ui, st: &AppState, x: f32, y: f32, w: f32) -> f32 {
        let p = ui.painter().clone();
        let row_h = px(36.0);
        let Some(e) = self.engine().cloned() else {
            let h = px(PAD) * 2.0 + px(26.0) + px(20.0) + px(26.0);
            let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
            card(&p, r);
            let (lx, rx) = (x + px(PAD), r.max.x - px(PAD));
            let inst = st.instrument();
            let yy = self.card_top(&p, &inst.say("YOUR GUITAR"), lx, rx, y + px(PAD), "", &[]);
            note(
                &p,
                &inst.say("Hearing your guitar needs the audio engine"),
                pos2(lx, yy + px(10.0)),
                Align2::LEFT_CENTER,
                Some(rx - lx),
            );
            self.link_row(
                ui,
                lx,
                yy + px(20.0) + px(13.0),
                rx - lx,
                "Settings › Sound",
                "F2",
                "settings",
            );
            return r.max.y;
        };
        let h = px(PAD) * 2.0 + px(26.0) + 3.0 * row_h;
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let (lx, rx) = (x + px(PAD), r.max.x - px(PAD));
        let inst = st.instrument();
        let mut yy = self.card_top(
            &p,
            &inst.say("YOUR GUITAR"),
            lx,
            rx,
            y + px(PAD),
            &inst.say("its level: the GUITAR knob below"),
            &[],
        );
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            &inst.say("Hear my guitar"),
            "M",
            "",
            e.monitor(),
            "monitor",
            true,
        );
        yy += row_h;
        let cy = yy + row_h / 2.0;
        let nr = self.row_name(&p, "Tone", "T", lx, cy);
        let tw_ = (rx - lx) * 0.6;
        let tr = Rect::from_min_size(
            pos2(rx - tw_.max(rx - nr.max.x - px(12.0)).min(tw_), cy - px(15.0)),
            vec2(tw_.min(rx - nr.max.x - px(12.0)), px(30.0)),
        );
        let style = ButtonStyle {
            size: 12.5,
            r: Some(12.0),
            ..Default::default()
        };
        let label = tone_label(&e.tone());
        let resp = widgets::button(ui, tr, "ctrl-tone", &label, "", style);
        if resp.hovered() {
            self.tip = Some((
                "The next tone".into(),
                "T".into(),
                pos2(tr.center().x, tr.min.y - px(6.0)),
                Align2::CENTER_BOTTOM,
            ));
        }
        if resp.clicked() {
            self.acts.push("tone".into());
        }
        yy += row_h;
        let cy = yy + row_h / 2.0;
        let nr = self.row_name(&p, "In the song", "G", lx, cy);
        let synth = self.song_synth.on;
        let cw = (rx - nr.max.x - px(12.0)).min((rx - lx) * 0.6);
        self.choice(
            ui,
            Rect::from_min_size(pos2(rx - cw, cy - px(15.0)), vec2(cw, px(30.0))),
            "ctrl-synth",
            &["Recorded", "Synth"],
            usize::from(synth),
            "song_synth",
        );
        r.max.y
    }

    /// PITCH: a stepper in semitones and Original pitch. Returns its bottom.
    fn draw_pitch_card(&mut self, ui: &Ui, x: f32, y: f32, w: f32) -> f32 {
        let p = ui.painter().clone();
        let h = px(PAD) * 2.0 + px(26.0) + px(KEY_H);
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let (lx, rx) = (x + px(PAD), r.max.x - px(PAD));
        let yy = self.card_top(
            &p,
            "PITCH",
            lx,
            rx,
            y + px(PAD),
            "the tab stays as written",
            &["Shift", "↑", "↓"],
        );
        let pitch = self.mixer.pitch;
        let right = self.stepper(
            ui,
            lx,
            yy,
            &super::songaudio::pitch_short(pitch),
            px(56.0),
            "pitch-",
            "pitch+",
        );
        self.key_btn(
            ui,
            Rect::from_min_max(pos2(right + px(12.0), yy), pos2(rx, yy + px(KEY_H))),
            "Original pitch",
            "",
            "pitch0",
            pitch == 0,
            true,
        );
        r.max.y
    }

    /// STEMS: one row each (level, solo, on) and "As the pack sets them". Returns its bottom.
    fn draw_stems_card(&mut self, ui: &Ui, x: f32, y: f32, w: f32) -> f32 {
        let p = ui.painter().clone();
        let th = t();
        let Some(set) = self.mixer.stems.clone() else {
            return y;
        };
        let row_h = px(32.0);
        let n = set.stems.len().min(self.mixer.mix.len());
        let h = px(PAD) * 2.0 + px(26.0) + n as f32 * row_h + px(8.0) + px(30.0);
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let (lx, rx) = (x + px(PAD), r.max.x - px(PAD));
        let mut yy = self.card_top(&p, "STEMS", lx, rx, y + px(PAD), "level  ·  solo  ·  on", &[]);
        let max_gain = qrs_audio::stems::MAX_GAIN;
        for i in 0..n {
            let (s, m) = (&set.stems[i], self.mixer.mix[i]);
            let cy = yy + row_h / 2.0;
            // a stem with no name shows its id ("drums"): capitalised like the named ones
            let mut c = s.info.name.chars();
            let name: String = c
                .next()
                .map(|f| f.to_uppercase().chain(c).collect())
                .unwrap_or_default();
            text::draw(
                &p,
                &name,
                pos2(lx, cy),
                Align2::LEFT_CENTER,
                Style::new(13.0, 700, if m.on { th.text } else { th.caption }),
                Some(px(70.0)),
            );
            let sw = Rect::from_min_size(pos2(rx - px(44.0), snap(cy - px(11.0))), vec2(px(44.0), px(22.0)));
            if widgets::switch(ui, sw, ("ctrl-stem-on", i), m.on).clicked() {
                self.acts.push(format!("stem:on:{i}"));
            }
            let solo = Rect::from_min_size(
                pos2(sw.min.x - px(8.0) - px(26.0), cy - px(13.0)),
                vec2(px(26.0), px(26.0)),
            );
            let style = ButtonStyle {
                active: false,
                accent: m.solo,
                size: 11.0,
                r: Some(13.0),
                ..Default::default()
            };
            if widgets::button(ui, solo, ("ctrl-stem-solo", i), "S", "", style).clicked() {
                self.acts.push(format!("stem:solo:{i}"));
            }
            let groove = Rect::from_min_max(
                pos2(lx + px(78.0), snap(cy - px(3.0))),
                pos2(solo.min.x - px(12.0), snap(cy - px(3.0)) + px(6.0)),
            );
            let hit = groove.expand2(vec2(px(8.0), px(10.0)));
            let resp = interact(ui, hit, ("ctrl-stem-lvl", i), Sense::click_and_drag());
            if (resp.dragged() || resp.clicked())
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let u = ((pos.x - groove.min.x) / groove.width()).clamp(0.0, 1.0);
                let g = (u * max_gain * 10.0).round() / 10.0;
                if (g - m.gain).abs() > 1e-3 {
                    self.acts.push(format!("stem:set:{i}:{g}"));
                }
            }
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                self.tip = Some((
                    format!("{name} {}%", (m.gain * 100.0).round() as i64),
                    String::new(),
                    pos2(groove.center().x, groove.min.y - px(10.0)),
                    Align2::CENTER_BOTTOM,
                ));
            }
            widgets::slider(
                &p,
                groove,
                m.gain / max_gain,
                None,
                14.0,
                resp.hovered() || resp.dragged(),
                if m.on { None } else { Some(th.tick) },
            );
            yy += row_h;
        }
        yy += px(8.0);
        self.key_btn(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + px(30.0))),
            "As the pack sets them",
            "",
            "stem:reset",
            set.is_default(&self.mixer.mix),
            true,
        );
        r.max.y
    }

    /// TIMING: where its settings are (and Reduce delay's, P54.5: its card was first on Practise). Returns its bottom.
    fn draw_timing_card(&mut self, ui: &Ui, st: &AppState, x: f32, y: f32, w: f32) -> f32 {
        let p = ui.painter().clone();
        let row_h = px(40.0);
        let h = px(PAD) * 2.0 + px(26.0) + row_h + px(20.0) + px(24.0);
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let (lx, rx) = (x + px(PAD), r.max.x - px(PAD));
        let yy = self.card_top(&p, "TIMING", lx, rx, y + px(PAD), "", &[]);
        // the low-latency (FAST) switch, as the note widget's pill and Settings › Timing's card (P54.20, D341)
        let fast = fastout_state(st);
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            fastout::LABEL,
            "",
            &format!("{}: {}", fastout::BADGE, fastout::HINT),
            fast.unwrap_or(false),
            FASTOUT_ACT,
            fast.is_some(),
        );
        let yy = yy + row_h;
        note(
            &p,
            "The buffer, when your notes count, chart sync: set once",
            pos2(lx, yy + px(10.0)),
            Align2::LEFT_CENTER,
            Some(rx - lx),
        );
        self.link_row(
            ui,
            lx,
            yy + px(20.0) + px(12.0),
            rx - lx,
            "Settings › Timing",
            "",
            "settings:practice",
        );
        r.max.y
    }

    // -- View ----------------------------------------------------------------------------------------------------

    /// The tab's options, the highway's. Returns the page's bottom.
    /// CAPO (P54.14, D270), only for a capo song: play it without one, its open strings moved to the capo's fret on the
    /// tab, the highway and in the scoring. Returns where the next card starts.
    fn draw_capo_card(&mut self, ui: &Ui, x: f32, y: f32, w: f32) -> f32 {
        let capo = self.song_capo();
        if capo == 0 {
            return y;
        }
        let p = ui.painter().clone();
        let row_h = px(40.0);
        // (counting from the capo only means something with the capo on)
        let rows = if self.no_capo { 1.0 } else { 2.0 };
        let h = px(PAD) * 2.0 + px(26.0) + rows * row_h;
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let (lx, rx) = (x + px(PAD), r.max.x - px(PAD));
        let title = format!("CAPO ON FRET {capo}");
        let yy = self.card_top(&p, &title, lx, rx, y + px(PAD), "", &[]);
        let off = self.no_capo;
        let explain = format!("Open strings played on fret {capo}");
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Play without a capo",
            "",
            &explain,
            off,
            "no_capo",
            true,
        );
        if !off {
            // frets written from the capo, as lessons write them (P54.13, D424)
            let yy = yy + row_h;
            let explain = format!("fret {} is written 1; chords named as the shape", capo + 1);
            self.switch_row(
                ui,
                Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
                "Count frets from the capo",
                "",
                &explain,
                super::from_capo(),
                "frets_from_capo",
                true,
            );
        }
        r.max.y + px(GAP)
    }

    fn draw_view_page(&mut self, ui: &Ui, _st: &mut AppState, x: f32, y: f32, w: f32) -> f32 {
        let y = self.draw_capo_card(ui, x, y, w);
        let p = ui.painter().clone();
        let row_h = px(36.0);
        // ON THE TAB (Tab or Highway: the toolbar's pill, V)
        let pdf_h = px(28.0);
        let h = tab_card_h(row_h, pdf_h);
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let (lx, rx) = (x + px(PAD), r.max.x - px(PAD));
        let mut yy = self.card_top(&p, "ON THE TAB", lx, rx, y + px(PAD), "", &[]);
        // written as: tab, notation over the tab, or notation alone (S; P53.3: only the toolbar's icon had it)
        let cy = yy + row_h / 2.0;
        let nr = self.row_name(&p, "Written as", "S", lx, cy);
        let cw = (rx - nr.max.x - px(12.0)).min((rx - lx) * 0.66);
        let scores = [
            super::tab::Score::Tab,
            super::tab::Score::Both,
            super::tab::Score::Staff,
        ];
        let sel = scores.iter().position(|&sc| sc == self.tab_score).unwrap_or(0);
        // (sized to its bold labels: equal thirds cut "Notation" at 980 wide, P54.13)
        let seg = widgets::fit_segmented(
            ui.ctx(),
            cw,
            Segmented {
                size: 12.0,
                r: 13.0,
                inner_r: 10.0,
                pad: 4.0,
                ..Segmented::new(&["Tab", "Both", "Notation"], Some(sel))
            },
            None,
        );
        let (_, hit) = widgets::segmented(
            ui,
            Rect::from_min_size(pos2(rx - cw, cy - px(15.0)), vec2(cw, px(30.0))),
            "ctrl-score",
            &seg,
        );
        if let Some(i) = hit.filter(|&i| i != sel) {
            self.acts.push(format!("tab_score:{}", scores[i].key()));
        }
        yy += row_h;
        // the lyric line under the notes, with any of the three (P54.21, D351; resting for a song without lyrics)
        let (lyr, has) = (self.tab_lyrics, !self.lyrics.is_empty());
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Lyrics under the notes",
            "",
            if has { "" } else { "this song has no lyrics" },
            lyr,
            super::TAB_LYRICS,
            has,
        );
        yy += row_h;
        // (under a staff the rhythm row isn't drawn, the staff has the rhythm: the switch rests then)
        let nota = self.nota.show;
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Rhythm notation",
            "N",
            "",
            nota,
            "nota:show",
            !self.tab_score.staff(),
        );
        yy += row_h;
        let cy = yy + row_h / 2.0;
        let nr = self.row_name(&p, "Chord names", "K", lx, cy);
        let cw = (rx - nr.max.x - px(12.0)).min((rx - lx) * 0.6);
        let numerals = self.chord_numerals;
        self.choice(
            ui,
            Rect::from_min_size(pos2(rx - cw, cy - px(15.0)), vec2(cw, px(30.0))),
            "ctrl-chords",
            &["As charted", "In the key"],
            usize::from(numerals),
            "chord_numerals",
        );
        yy += row_h;
        let (compact, full) = (self.tab.compact, self.tab_full);
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Compact rows",
            "C",
            "",
            compact,
            "tab_compact",
            true,
        );
        yy += row_h;
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Full screen",
            "F",
            "",
            full,
            "tab_full",
            true,
        );
        yy += row_h;
        // every bar of a row as wide, whatever it holds (P54.27, D457)
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Bars the same width",
            "",
            "",
            self.tab.even,
            super::TAB_EVEN,
            true,
        );
        yy += row_h;
        // below full difficulty (P54.39b, D579-D580): the notes left out, faded; and what the PDF prints
        let levelled = self.dd_levelled();
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Notes the level leaves out, faded",
            "",
            if levelled.is_some() {
                ""
            } else {
                "every note shows now"
            },
            self.tab_faded,
            super::TAB_FADED,
            levelled.is_some(),
        );
        yy += row_h;
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "PDF as I play it now",
            "",
            match levelled {
                Some(_) if self.pdf_levelled => "",
                Some(_) => "off: it prints every note",
                None => "every note shows now",
            },
            self.pdf_levelled,
            super::PDF_LEVELLED,
            levelled.is_some(),
        );
        yy += row_h;
        note(
            &p,
            "Zoom, bar width, string spacing: Tab size, on the tab's toolbar",
            pos2(lx, yy + px(9.0)),
            Align2::LEFT_CENTER,
            Some(rx - lx),
        );
        yy += px(18.0) + px(EXPORT_GAP);
        // the song as it's written here, on paper (P54.22): last, under every option it follows, saying what it
        // prints (P54.27, D455-D456: "under Lyrics" it read as the lyrics alone)
        let items = super::tab::print::contents(&self.print_ctx());
        let room = rx - lx - px(16.0) - px(2.0);
        let ctx = ui.ctx().clone();
        let label = super::tab::print::export_label(&items, |s| {
            text::width(&ctx, s, Style::new(12.0, 600, t().caption)) <= room
        });
        self.link_row(ui, lx, yy + pdf_h / 2.0 - px(4.0), rx - lx, &label, "", "tab_pdf");
        debug_assert!(
            yy + pdf_h <= r.max.y - px(PAD) + 0.5,
            "the card holds the export row"
        );
        // ON THE HIGHWAY
        let y = r.max.y + px(GAP);
        let h = px(PAD) * 2.0 + px(26.0) + 2.0 * row_h + px(18.0);
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let mut yy = self.card_top(&p, "ON THE HIGHWAY", lx, rx, y + px(PAD), "", &[]);
        // RS's karaoke line over the stage (P54.21, D357; Shift Y, the highway's Lyrics key; resting without lyrics)
        let has = !self.lyrics.is_empty();
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Lyrics over the highway",
            "Shift Y",
            if has { "" } else { "this song has no lyrics" },
            self.hw_lyrics,
            super::HW_LYRICS,
            has,
        );
        yy += row_h;
        let inv = self.highway.invert;
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Low E at the bottom",
            "I",
            "",
            inv,
            "hw_invert",
            true,
        );
        note(
            &p,
            "Note speed and camera: the highway's toolbar",
            pos2(lx, yy + row_h + px(9.0)),
            Align2::LEFT_CENTER,
            Some(rx - lx),
        );
        r.max.y
    }
}

/// ON THE TAB's height (P54.27): its title, nine rows (Written as, lyrics, rhythm, chord names, compact, full
/// screen, bars the same width, the faded notes and the PDF's notes, P54.39b), the Tab size note, a gap, then the
/// export row last.
fn tab_card_h(row_h: f32, pdf_h: f32) -> f32 {
    px(PAD) * 2.0 + px(26.0) + 9.0 * row_h + px(18.0) + px(EXPORT_GAP) + pdf_h
}

/// Air between the Tab size note and the export row under it (P54.27: it read as the note's second line).
const EXPORT_GAP: f32 = 8.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// P54.27: ON THE TAB is tall enough for every row and the export row under them, inside its padding.
    #[test]
    fn the_tab_card_holds_the_export_row() {
        let (row_h, pdf_h) = (px(36.0), px(28.0));
        let top = px(PAD) + px(26.0); // (card_top's title)
        let bottom = top + 9.0 * row_h + px(18.0) + px(EXPORT_GAP) + pdf_h;
        let h = tab_card_h(row_h, pdf_h);
        assert!((bottom + px(PAD) - h).abs() < 1e-3, "{bottom} {h}");
        // three rows more than before P54.27 (bars the same width; P54.39b's faded notes and PDF notes); the export
        // row moved, not added
        let before = px(PAD) * 2.0 + px(26.0) + 6.0 * row_h + pdf_h + px(18.0);
        assert!((h - before - 3.0 * row_h - px(EXPORT_GAP)).abs() < 1e-3);
    }

    #[test]
    fn presets_land_on_speeds() {
        // (50% is where learning a song starts: it is never the one that goes, P54.39b)
        assert_eq!(PRESETS, [0.5, 0.7, 1.0]);
        for v in PRESETS {
            assert!(SPEEDS.iter().any(|s| (s - v).abs() < 1e-9), "{v} is a speed step");
            assert_eq!(snap_speed(v), v);
        }
        assert_eq!(snap_speed(0.77), 0.75);
        assert_eq!(snap_speed(0.1), 0.25);
        assert_eq!(snap_speed(9.0), 1.5);
        assert_eq!(snap_speed(1.36), 1.4);
    }

    #[test]
    fn difficulty_steps_to_a_tenth() {
        assert_eq!(diff_step(1.0, 0.5), -0.5);
        assert_eq!(diff_step(0.3, 0.84), 0.5);
        assert_eq!(diff_step(0.7, 0.7), 0.0);
        assert_eq!(diff_step(0.0, 1.7), 1.0);
        assert_eq!(diff_step(0.4, -1.0), -0.4);
        // (applied as change_mastery does, it lands on the target)
        let cur: f64 = 0.3;
        let new = ((cur + diff_step(cur, 0.9)).clamp(0.0, 1.0) * 100.0).round() / 100.0;
        assert_eq!(new, 0.9);
    }

    #[test]
    fn the_tab_is_remembered() {
        let mut cfg = Config::default();
        assert_eq!(ctrl_tab(&cfg), CtrlTab::Practise);
        set_ctrl_tab(&mut cfg, CtrlTab::View);
        assert_eq!(cfg.str("controls_tab", ""), "view");
        assert_eq!(ctrl_tab(&cfg), CtrlTab::View);
        set_ctrl_tab(&mut cfg, CtrlTab::Sound);
        assert_eq!(ctrl_tab(&cfg), CtrlTab::Sound);
        cfg.set("controls_tab", "nonsense");
        assert_eq!(ctrl_tab(&cfg), CtrlTab::Practise);
        // the old folds don't matter
        let mut old = Config::default();
        old.set("panel_open", serde_json::json!(["PART", "SOUND"]));
        assert_eq!(ctrl_tab(&old), CtrlTab::Practise);
    }
}
