//! The controls in place of the tiles. Was a port of the controls half of rsplay/app.py `PlayerView`; redesigned in
//! P35.1 (D90, the owner's layout A of the controls review): three tabs, Practise / Sound / View, as a segmented strip
//! at the top, each fitting the panel at 1440 x 900 (it scrolls only in a smaller window).
//! - Practise: speed (a stepper and presets 50 / 70 / 100), difficulty (a notched slider) with level-up, the
//!   loop and Save as a lick, the practice modes (note by note, continuous, ear, count-in: its one home) with a line
//!   each, the take, the review.
//! - Sound: your guitar (hear it: its one home, the tone, recorded or synth guitar in the song), pitch, the stems one
//!   row each. TIMING (the low-latency FAST switch, P54.20, D341, and a link to Settings › Timing) was here until
//!   P57.16: it's the Setup page's OUTPUT now (D735; still switchable from the song).
//! - View: what the tab shows (notation on or off: its one home), the highway's strings. Folded (P61.21, D951): the
//!   view in use is open and the rest are one-line strips with a summary; a strip opened by hand stays open.
//!
//! P54.5 (D208) took out what had a home elsewhere: the Reduce delay card (Settings › Timing; D174 had put it
//! first here), "Go to" (the transport), "Your sounds on the Rig" (Shift T, the Rig tile), Tab or highway (the
//! toolbar's pill, V) and the two tile switches (each tile folds on its own header).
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
use qrs_ui::tip::{Gesture, Tip};
use qrs_ui::units::{px, snap};
use qrs_ui::widgets::{self, ButtonStyle, PillSize, Segmented, interact};

use super::{Backdrop, PlayerView, SPEEDS, tone_label};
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
            CtrlTab::Practise => "Practice",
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

/// Controls › View's folding cards, in their fixed order (P61.21, D951: fold, never delete, never move).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewFold {
    Tab,
    Highway,
    Look,
    SongFile,
}

impl ViewFold {
    pub fn key(self) -> &'static str {
        match self {
            ViewFold::Tab => "tab",
            ViewFold::Highway => "highway",
            ViewFold::Look => "look",
            ViewFold::SongFile => "file",
        }
    }

    fn title(self) -> &'static str {
        match self {
            ViewFold::Tab => "ON THE TAB",
            ViewFold::Highway => "ON THE HIGHWAY",
            ViewFold::Look => "HIGHWAY LOOK",
            ViewFold::SongFile => "FROM THE SONG'S FILE",
        }
    }

    /// The card of the view in use (the toolbar's pill, V): always open, with nothing to fold.
    fn in_use(self, highway: bool) -> bool {
        self == if highway { ViewFold::Highway } else { ViewFold::Tab }
    }
}

/// config.json: the folds opened by hand.
pub const VIEW_OPEN: &str = "ctrl_view_open";

fn opened_by_hand(cfg: &Config, f: ViewFold) -> bool {
    cfg.get(VIEW_OPEN)
        .and_then(|v| v.as_array())
        .is_some_and(|a| a.iter().any(|k| k.as_str() == Some(f.key())))
}

pub fn fold_open(cfg: &Config, f: ViewFold, highway: bool) -> bool {
    f.in_use(highway) || opened_by_hand(cfg, f)
}

/// Opens a folded card, or folds one opened by hand.
pub fn toggle_fold(cfg: &mut Config, f: ViewFold) {
    let mut open: Vec<String> = cfg
        .get(VIEW_OPEN)
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|k| k.as_str().map(String::from)).collect())
        .unwrap_or_default();
    match open.iter().position(|k| k == f.key()) {
        Some(i) => {
            open.remove(i);
        }
        None => open.push(f.key().into()),
    }
    cfg.set(VIEW_OPEN, open);
}

/// A strip's summary: as many of `parts` as `fits`, then how many more; never cut mid-word.
fn summary_line(parts: &[String], fits: impl Fn(&str) -> bool) -> String {
    for n in (1..=parts.len()).rev() {
        let mut s = parts[..n].join(", ");
        if n < parts.len() {
            s.push_str(&format!(" +{}", parts.len() - n));
        }
        if fits(&s) {
            return s;
        }
    }
    String::new()
}

/// A folded card's height.
const STRIP_H: f32 = 40.0;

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
/// A switch row's explanation wrapped to `w`, two lines at most (the second cut with "…" only past that).
fn switch_lines(ctx: &egui::Context, s: &str, w: f32) -> Vec<String> {
    let mut lines = text::wrap(ctx, s, Style::new(11.5, 500, t().caption), w);
    if lines.len() > 2 {
        let rest = lines.split_off(1).join(" ");
        lines.push(rest);
    }
    lines
}

fn note(p: &Painter, s: &str, at: Pos2, anchor: Align2, max_w: Option<f32>) -> Rect {
    text::draw(p, s, at, anchor, Style::new(11.5, 500, t().caption), max_w)
}

/// From a switch's name to its explanation's first line.
fn switch_gap(ctx: &egui::Context) -> f32 {
    text::apart(
        ctx,
        Style::new(13.0, 700, t().text),
        Style::new(11.5, 500, t().caption),
        px(17.0),
    )
}

/// From one of `note`'s wrapped lines to the next.
fn note_step(ctx: &egui::Context) -> f32 {
    text::line_step(ctx, Style::new(11.5, 500, t().caption), px(15.0))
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

/// What key caps on the panel sit on: a key's face.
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
        if self.ctrl_to_hw && tab == CtrlTab::View {
            self.ctrl_scroll = self.ctrl_hw_at;
        }
        self.ctrl_scroll = self.ctrl_scroll.clamp(0.0, self.ctrl_max);
        if self.ctrl_scroll > 0.5 || self.ctrl_scroll < self.ctrl_max - 0.5 {
            // the console's face laid back over the rows at the page's edges
            paint::fade_edges(
                &p,
                page,
                self.ctrl_scroll > 0.5,
                self.ctrl_scroll < self.ctrl_max - 0.5,
                24.0,
                paint::FaceKind::Flat(paint::pad_face()),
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
        // (whole or not at all: cut, "its level: the GUITAR knob b…" said nothing, QA P57.28)
        let room = kx - hr.max.x - px(12.0);
        if !hint.is_empty() && text::width(p.ctx(), hint, Style::new(11.5, 500, t().caption)) <= room {
            note(p, hint, pos2(kx, cy), Align2::RIGHT_CENTER, None);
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
        // (a row made taller for it takes its explanation on two lines, not cut with "…": `switch_lines`, P57.28)
        let ew = sw.min.x - row.min.x - px(8.0);
        let lines = if explain.is_empty() {
            Vec::new()
        } else if row.height() >= px(52.0) {
            switch_lines(ui.ctx(), explain, ew)
        } else {
            vec![explain.to_string()]
        };
        let step = note_step(ui.ctx());
        let extra = lines.len().saturating_sub(1) as f32 * step;
        let gap = switch_gap(ui.ctx());
        let ly = if explain.is_empty() {
            row.center().y
        } else {
            row.center().y - gap + px(9.0) - extra / 2.0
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
        for (i, l) in lines.iter().enumerate() {
            note(
                p,
                l,
                pos2(row.min.x, ly + gap + i as f32 * step),
                Align2::LEFT_CENTER,
                Some(ew),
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

    /// A stepper (qrs_ui's, the header's transpose's twin, P57.11): − key, the value, + key, as one pill centred in
    /// a key's height. The value lights amber off its default (`reset`: what a click on it then does). `tips`: the
    /// down, value and up keys' hints. Returns its right edge.
    fn stepper(
        &mut self,
        ui: &Ui,
        x: f32,
        y: f32,
        o: &widgets::Stepper,
        acts: [&str; 3],
        tips: [Tip; 3],
    ) -> f32 {
        let h = px(o.size.h());
        let r = Rect::from_min_size(
            pos2(x, snap(y + (px(KEY_H) - h) / 2.0)),
            vec2(widgets::stepper_width(o.size, o.value_w), h),
        );
        let resp = widgets::stepper(ui, r, ("ctrl-step", acts[0]), o);
        if let Some(part) = resp.hovered {
            let i = part as usize;
            let tip = tips.into_iter().nth(i).unwrap_or_default();
            if !tip.is_empty() {
                let at = resp.rects.get(i).copied().unwrap_or(r);
                self.tip = Some((tip, pos2(at.center().x, r.min.y - px(6.0)), Align2::CENTER_BOTTOM));
            }
        }
        for (hit, a) in [(resp.down, acts[0]), (resp.reset, acts[1]), (resp.up, acts[2])] {
            if hit && !a.is_empty() {
                self.acts.push(a.into());
            }
        }
        r.max.x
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
        // (the levels off, D1097: the speed and the loop's step-up alone)
        let on = self.levels_on;
        let h = px(PAD) * 2.0
            + px(26.0)
            + px(KEY_H)
            + if on {
                px(16.0) + px(26.0) + px(26.0) + px(8.0) + px(28.0) + px(4.0 + 28.0 + 10.0 + 22.0 + 30.0)
            } else {
                px(12.0) + px(28.0)
            };
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let (lx, rx) = (x + px(PAD), r.max.x - px(PAD));
        let mut yy = self.card_top(&p, "SPEED", lx, rx, y + px(PAD), "", &["−", "/", "="]);
        let speed = self.pending_speed.unwrap_or_else(|| self.speed());
        let pct = (speed * 100.0).round() as i64;
        let value = format!("{pct}%");
        let o = widgets::Stepper {
            value: &value,
            value_w: px(52.0),
            down: "\u{2212}",
            up: "+",
            lit: pct != 100,
            can_down: true,
            can_up: true,
            size: PillSize::Regular,
        };
        let right = self.stepper(
            ui,
            lx,
            yy,
            &o,
            ["slower", "speed_set:1", "faster"],
            [
                Tip::new("Slower").keys("−"),
                if pct != 100 {
                    Tip::new("Full speed").how(&[(Gesture::Click, "back to 100%")])
                } else {
                    Tip::default()
                },
                Tip::new("Faster").keys("="),
            ],
        );
        // the presets: one choice pill in what's left (P57.13b), the one the speed is on chosen, else none
        let x0 = right + px(10.0);
        let shown: &[f64] = &PRESETS;
        let names: Vec<String> = shown
            .iter()
            .map(|v| format!("{}", (v * 100.0).round() as i64))
            .collect();
        let labels: Vec<&str> = names.iter().map(String::as_str).collect();
        let on = shown.iter().position(|v| (speed - v).abs() < 1e-6);
        let ph = px(PillSize::Regular.h());
        let pr = Rect::from_min_size(
            pos2(x0, snap(yy + (px(KEY_H) - ph) / 2.0)),
            vec2((rx - x0).floor(), ph),
        );
        let seg = Segmented::pill(&labels, on, PillSize::Regular);
        let resp = widgets::pill(ui, pr, "ctrl-presets", &seg);
        if let Some(i) = resp.clicked
            && let Some(v) = shown.get(i)
        {
            self.acts.push(format!("speed_set:{v}"));
        }
        if let Some(i) = resp.hovered
            && Some(i) != on
            && let Some(at) = resp.rects.get(i)
        {
            self.tip = Some((
                Tip::new(format!("{}% speed", names[i])),
                pos2(at.center().x, pr.min.y - px(6.0)),
                Align2::CENTER_BOTTOM,
            ));
        }
        if !self.levels_on {
            yy += px(KEY_H) + px(12.0);
            self.switch_row(
                ui,
                Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + px(28.0))),
                "Step up after clean loops",
                "",
                "",
                auto,
                "dd_auto",
                true,
            );
            return r.max.y;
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
            if self.teacher_on {
                "Phrase level: the Teacher card"
            } else {
                "This phrase: Ctrl Shift ↑ ↓"
            },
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
        // Start | End | Section as one actions pill, a set end's word amber, their key caps inside when they all fit
        // (else in the hints: P57.13b); Clear and Save as a lick under them, keys as before
        let gap = px(6.0);
        let kw = ((rx - lx - 2.0 * gap) / 3.0).floor();
        let has_loop = self.loop_a.zip(self.loop_b).is_some();
        let set = [self.loop_a.is_some(), self.loop_b.is_some(), false];
        let words = ["Start", "End", "Section"];
        let caps_of = ["[", "]", "L"];
        let acts = ["loop_start", "loop_end", "loop_section"];
        let what = [
            "Loop from here",
            "Loop up to here",
            "Loop the section being played",
        ];
        let pr = Rect::from_min_size(pos2(lx, yy), vec2(rx - lx, px(KEY_H)));
        let third = (pr.width() - 2.0 * px(3.0)) / 3.0;
        let with_caps = words.iter().zip(caps_of).all(|(l, k)| {
            text::width(ui.ctx(), l, Style::new(12.0, 800, th.text))
                + px(8.0)
                + keycap_width(ui.ctx(), k, 11.0)
                + px(24.0)
                <= third
        });
        let inks: Vec<Option<egui::Color32>> = set.iter().map(|&on| on.then_some(th.accent_ink)).collect();
        let seg = Segmented {
            size: 12.0,
            keys: with_caps.then_some(&caps_of[..]),
            inks: Some(&inks),
            ..Segmented::actions(&words, PillSize::Regular)
        };
        let ph = px(PillSize::Regular.h());
        let pr = Rect::from_min_size(pos2(lx, snap(yy + (px(KEY_H) - ph) / 2.0)), vec2(rx - lx, ph));
        let resp = widgets::pill(ui, pr, "ctrl-loop-ends", &seg);
        if let Some(i) = resp.clicked {
            self.acts.push(acts[i].into());
        }
        if let Some(i) = resp.hovered
            && let Some(at) = resp.rects.get(i)
        {
            let mut tip = Tip::new(what[i]).keys(caps_of[i]);
            if set[i] {
                tip = tip.note("Set: again moves it here");
            }
            self.tip = Some((
                tip,
                pos2(at.center().x, pr.min.y - px(6.0)),
                Align2::CENTER_BOTTOM,
            ));
        }
        let keys = [
            ("Clear", "\\", "clear_loop", false, true),
            ("Save as a lick", "Ctrl S", "lick_loop", false, has_loop),
        ];
        for (i, (label, key, action, on, enabled)) in keys.into_iter().enumerate() {
            let kx = lx + i as f32 * (kw + gap);
            let ky = yy + px(KEY_H) + px(8.0);
            let kr = Rect::from_min_max(
                pos2(kx, ky),
                pos2(if i == 1 { rx } else { kx + kw }, ky + px(KEY_H)),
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

    /// Your guitar, pitch, the stems. Returns the page's bottom.
    fn draw_sound_page(&mut self, ui: &Ui, st: &mut AppState, x: f32, y: f32, w: f32) -> f32 {
        let y = self.draw_guitar_card(ui, st, x, y, w) + px(GAP);
        let y = self.draw_pitch_card(ui, x, y, w);
        if self.mixer.stems.is_some() {
            self.draw_stems_card(ui, x, y + px(GAP), w)
        } else {
            y
        }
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
                Tip::new("The next tone").keys("T"),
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

    /// PITCH: a stepper in semitones (its lit value goes back to the original pitch), and at the right the A the
    /// recording is tuned to. Returns its bottom.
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
        let value = super::songaudio::pitch_short(pitch);
        let (flat, sharp) = widgets::flat_sharp();
        let o = widgets::Stepper {
            value: &value,
            value_w: px(56.0),
            down: flat,
            up: sharp,
            lit: pitch != 0,
            can_down: pitch > -qrs_audio::stretch::MAX_SEMITONES,
            can_up: pitch < qrs_audio::stretch::MAX_SEMITONES,
            size: PillSize::Regular,
        };
        // (no "Original pitch" key: the lit value is it, P57.11)
        self.stepper(
            ui,
            lx,
            yy,
            &o,
            ["pitch-", "pitch0", "pitch+"],
            [
                Tip::new("Transpose down a semitone").keys("Shift ↓"),
                if pitch != 0 {
                    Tip::new("Original pitch").how(&[(Gesture::Click, "back to it")])
                } else {
                    Tip::default()
                },
                Tip::new("Transpose up a semitone").keys("Shift ↑"),
            ],
        );
        self.draw_a4(ui, rx, yy);
        r.max.y
    }

    /// The A the recording is tuned to, its right edge at `rx`: "A = 425 Hz" in steps of 1 Hz, going on while a key
    /// is held (set once, when it's let go). The lit value goes back to 440.
    pub(super) fn draw_a4(&mut self, ui: &Ui, rx: f32, y: f32) {
        use super::songaudio::{A4, A4_MAX, A4_MIN};
        /// Seconds a key is held before it goes on by itself, and between its steps.
        const HOLD: f64 = 0.4;
        const STEP: f64 = 0.05;
        let set = self.mixer.a4;
        let shown = self.a4_hold.map_or(set, |h| h.0);
        let value = format!("A = {shown} Hz");
        let o = widgets::Stepper {
            value: &value,
            value_w: px(92.0),
            down: "\u{2212}",
            up: "+",
            lit: shown != A4,
            can_down: shown > A4_MIN,
            can_up: shown < A4_MAX,
            size: PillSize::Regular,
        };
        let h = px(o.size.h());
        let w = widgets::stepper_width(o.size, o.value_w);
        let r = Rect::from_min_size(pos2(snap(rx - w), snap(y + (px(KEY_H) - h) / 2.0)), vec2(w, h));
        let resp = widgets::stepper(ui, r, "ctrl-a4", &o);
        let (now, down, pressed) =
            ui.input(|i| (i.time, i.pointer.primary_down(), i.pointer.primary_pressed()));
        let way = match resp.hovered {
            Some(widgets::StepPart::Down) => -1,
            Some(widgets::StepPart::Up) => 1,
            _ => 0,
        };
        if pressed && way != 0 {
            self.a4_hold = Some((set, now + HOLD));
        }
        if down && let Some((hz, next)) = &mut self.a4_hold {
            if way != 0 && now >= *next {
                *hz = (*hz + way).clamp(A4_MIN, A4_MAX);
                *next = now + STEP;
            }
            let wait = (*next - now).clamp(0.01, HOLD);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
        if !down {
            // (held: what it got to; else a click's one step)
            let to = match self.a4_hold.take() {
                Some((hz, _)) if hz != set => Some(hz),
                _ if resp.down => Some(set - 1),
                _ if resp.up => Some(set + 1),
                _ if resp.reset => Some(A4),
                _ => None,
            };
            if let Some(hz) = to {
                self.acts.push(format!("a4:{hz}"));
            }
        }
        if let Some(part) = resp.hovered {
            let tip = Tip::new("The A the recording is tuned to");
            let tip = match part {
                widgets::StepPart::Value if shown != A4 => tip.how(&[(Gesture::Click, "back to 440 Hz")]),
                _ => tip.note("Set it for a song that sounds out of tune with a guitar tuned to 440 Hz"),
            };
            let at = resp.rects.get(part as usize).copied().unwrap_or(r);
            self.tip = Some((tip, pos2(at.center().x, r.min.y - px(6.0)), Align2::CENTER_BOTTOM));
        }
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
                    Tip::new(format!("{name} {}%", (m.gain * 100.0).round() as i64)),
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

    /// TIMING: the FAST switch and where the timing's settings are (and Reduce delay's, P54.5: its card was first on
    /// Practise). The Setup page's OUTPUT since P57.16. Returns its bottom.
    pub(super) fn draw_timing_card(&mut self, ui: &Ui, st: &AppState, x: f32, y: f32, w: f32) -> f32 {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (lx, rx) = (x + px(PAD), x + w - px(PAD));
        // (the switch's explanation and the line under it wrap at 980 wide, where "…" cut the only words saying what
        // they do, QA P57.28; the card grows to them)
        let explain = fastout::HINT;
        let ex_lines = switch_lines(&ctx, explain, rx - lx - px(46.0) - px(8.0)).len();
        let step = note_step(&ctx);
        let row_h = px(40.0) + ex_lines.saturating_sub(1) as f32 * step + (switch_gap(&ctx) - px(17.0));
        let row_h = if ex_lines > 1 { row_h.max(px(52.0)) } else { row_h };
        let buffer = "The buffer, when your notes count, chart sync: set once";
        let buf_lines = text::wrap(&ctx, buffer, Style::new(11.5, 500, t().caption), rx - lx);
        let buf_extra = buf_lines.len().saturating_sub(1) as f32 * step;
        let h = px(PAD) * 2.0 + px(26.0) + row_h + px(20.0) + buf_extra + px(24.0);
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let yy = self.card_top(&p, "OUTPUT", lx, rx, y + px(PAD), "", &[]);
        if self.output_now.as_ref().is_some_and(|o| o.1) {
            fastout::turbo_stamp(&p, pos2(rx, y + px(PAD) + px(9.0)));
        }
        // the low-latency (FAST) switch, as the note widget's pill and Settings › Timing's card (P54.20, D341)
        let fast = fastout_state(st);
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            fastout::LABEL,
            "",
            explain,
            fast.unwrap_or(false),
            FASTOUT_ACT,
            fast.is_some(),
        );
        let yy = yy + row_h;
        for (i, l) in buf_lines.iter().enumerate() {
            note(
                &p,
                l,
                pos2(lx, yy + px(10.0) + i as f32 * step),
                Align2::LEFT_CENTER,
                Some(rx - lx),
            );
        }
        let yy = yy + buf_extra;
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

    fn draw_view_page(&mut self, ui: &Ui, st: &mut AppState, x: f32, y: f32, w: f32) -> f32 {
        let page_top = y;
        let mut y = self.draw_capo_card(ui, x, y, w);
        // (a shot scrolled to the highway, P60.2, has its cards open)
        let (hw_on, shot) = (self.hw_on, self.ctrl_to_hw);
        for f in [
            ViewFold::Tab,
            ViewFold::Highway,
            ViewFold::Look,
            ViewFold::SongFile,
        ] {
            if f == ViewFold::Highway {
                self.ctrl_hw_at = y - page_top;
            }
            let open = fold_open(&st.config, f, hw_on) || (shot && f != ViewFold::Tab);
            y = if !open {
                let parts = self.fold_summary(st, f);
                self.draw_fold_strip(
                    ui,
                    st,
                    f,
                    Rect::from_min_size(pos2(x, y), vec2(w, px(STRIP_H))),
                    &parts,
                )
            } else {
                match f {
                    ViewFold::Tab => self.draw_tab_view_card(ui, st, x, y, w),
                    ViewFold::Highway => self.draw_hw_card(ui, st, x, y, w),
                    ViewFold::Look => self.draw_look_card(ui, st, x, y, w),
                    ViewFold::SongFile => self.draw_song_file_card(ui, st, x, y, w),
                }
            } + px(GAP);
        }
        y - px(GAP)
    }

    /// A folding card's title row: a click on it opens or folds the card (not the view in use's, which stays open).
    /// Returns the y below it.
    fn fold_top(&mut self, ui: &Ui, st: &mut AppState, f: ViewFold, lx: f32, rx: f32, y: f32) -> f32 {
        let p = ui.painter().clone();
        let below = self.card_top(&p, f.title(), lx, rx, y, "", &[]);
        if f.in_use(self.hw_on) || !opened_by_hand(&st.config, f) {
            return below;
        }
        let row = Rect::from_min_max(pos2(lx, y - px(PAD)), pos2(rx, below - px(4.0)));
        let resp = interact(ui, row, ("ctrl-fold", f.key()), Sense::click());
        let col = if resp.hovered() { t().text } else { t().caption };
        icons::icon(&p, Icon::Up, pos2(rx - px(6.0), y + px(9.0)), 12.0, col);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            toggle_fold(&mut st.config, f);
        }
        below
    }

    /// A folded card: one strip with its title, what it's set to and a chevron; a click opens it. Returns its bottom.
    fn draw_fold_strip(&mut self, ui: &Ui, st: &mut AppState, f: ViewFold, r: Rect, parts: &[String]) -> f32 {
        let p = ui.painter().clone();
        let th = t();
        paint::inset(&p, r, Some(14.0), 5.0, Fill::Base);
        let resp = interact(ui, r, ("ctrl-fold", f.key()), Sense::click());
        let col = if resp.hovered() { th.text } else { th.text_2 };
        let (lx, rx, cy) = (r.min.x + px(PAD), r.max.x - px(PAD), r.center().y);
        let hr = heading(&p, f.title(), lx, cy);
        icons::icon(&p, Icon::Down, pos2(rx - px(6.0), cy), 12.0, col);
        let style = Style::new(12.0, 600, col);
        let right = rx - px(20.0);
        let room = right - hr.max.x - px(12.0);
        let line = summary_line(parts, |s| text::width(ui.ctx(), s, style) <= room);
        text::draw(&p, &line, pos2(right, cy), Align2::RIGHT_CENTER, style, None);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            toggle_fold(&mut st.config, f);
        }
        r.max.y
    }

    /// What a folded card is set to now, the most telling first.
    fn fold_summary(&self, st: &AppState, f: ViewFold) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        let mut add = |on: bool, s: &str| {
            if on {
                v.push(s.to_string());
            }
        };
        let has = !self.lyrics.is_empty();
        match f {
            ViewFold::Tab => {
                add(
                    true,
                    match self.tab_score {
                        super::tab::Score::Tab => "Tab",
                        super::tab::Score::Both => "Tab and notation",
                        super::tab::Score::Staff => "Notation",
                    },
                );
                add(self.tab_lyrics && has, "lyrics");
                add(self.nota.show && !self.tab_score.staff(), "rhythm");
                add(self.chord_numerals, "chords in the key");
                add(self.tab.compact, "compact");
                add(self.tab_full, "full screen");
            }
            ViewFold::Highway => {
                add(true, &format!("{} background", self.highway.backdrop.label()));
                add(self.hw_lyrics && has, "lyrics");
                add(self.highway.invert, "low E at the bottom");
                add(self.highway.every_number, "every fret number");
            }
            ViewFold::Look => {
                for l in super::LOOK_STEPS {
                    let sel = l.from(&st.config);
                    add(sel != l.default, &format!("{}: {}", l.name, l.labels[sel]));
                }
                let colours = super::NoteColours::parse(&st.config.str("hw_colours", "vivid"));
                add(
                    colours != super::NoteColours::default(),
                    &format!("{} colours", colours.label()),
                );
                let gi = super::gem_from(&st.config);
                add(
                    gi != super::highway::GEM_DEFAULT,
                    &format!("boxes {:.0}%", super::GEM_SIZES[gi] * 100.0),
                );
                let hw = &self.highway;
                add(
                    hw.speed != super::highway::SPEED_DEFAULT,
                    &format!("speed {}%", hw.speed_pct()),
                );
                add(
                    hw.size != super::highway::SIZE_DEFAULT,
                    &format!("size {}", super::highway::size_label(hw.size)),
                );
                let cam = hw.camera.min(super::highway::CAMERAS.len() - 1);
                add(
                    cam != super::highway::CAMERA_DEFAULT,
                    &format!("{} camera", super::highway::CAMERAS[cam]),
                );
            }
            ViewFold::SongFile => {
                for (key, name, _) in super::STAGE_KEYS {
                    add(st.config.bool(key, false), name);
                }
            }
        }
        if v.is_empty() {
            // (nothing changed or on)
            v.push(
                if f == ViewFold::SongFile {
                    "All off"
                } else {
                    "As it comes"
                }
                .into(),
            );
        }
        v
    }

    /// ON THE TAB (Tab or Highway: the toolbar's pill, V). Returns its bottom.
    fn draw_tab_view_card(&mut self, ui: &Ui, st: &mut AppState, x: f32, y: f32, w: f32) -> f32 {
        let p = ui.painter().clone();
        let row_h = px(36.0);
        let pdf_h = px(28.0);
        // a choice whose words don't fit beside its row's name takes the line under it (larger text cut "Notation" and
        // "As charted", R3 M2)
        let room = |label: &str, key: &str| {
            w - 2.0 * px(PAD)
                - text::width(ui.ctx(), label, Style::new(13.0, 700, t().text))
                - px(7.0)
                - keycap_width(ui.ctx(), key, 10.0)
                - px(12.0)
        };
        let need = |labels: &[&str]| -> f32 {
            labels
                .iter()
                .map(|l| text::width(ui.ctx(), l, Style::new(12.0, 800, t().text)) + px(12.0))
                .sum::<f32>()
                + px(8.0)
        };
        let below = |on: bool| if on { px(32.0) } else { 0.0 };
        let score_below = below(need(&["Tab", "Both", "Notation"]) > room("Written as", "S"));
        let chords_below = below(need(&["As charted", "In the key"]) > room("Chord names", "K"));
        let h = tab_card_h(row_h, pdf_h, self.levels_on) + score_below + chords_below;
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let (lx, rx) = (x + px(PAD), r.max.x - px(PAD));
        let mut yy = self.fold_top(ui, st, ViewFold::Tab, lx, rx, y + px(PAD));
        // written as: tab, notation over the tab, or notation alone (S; P53.3: only the toolbar's icon had it)
        let cy = yy + row_h / 2.0;
        let nr = self.row_name(&p, "Written as", "S", lx, cy);
        let cw = if score_below > 0.0 {
            rx - lx
        } else {
            (rx - nr.max.x - px(12.0)).min((rx - lx) * 0.66)
        };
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
            Rect::from_min_size(pos2(rx - cw, cy + score_below - px(15.0)), vec2(cw, px(30.0))),
            "ctrl-score",
            &seg,
        );
        if let Some(i) = hit.filter(|&i| i != sel) {
            self.acts.push(format!("tab_score:{}", scores[i].key()));
        }
        yy += row_h + score_below;
        // the lyric line under the notes, with any of the three (P54.21, D351; resting for a song without lyrics)
        let (lyr, has) = (self.tab_lyrics, !self.lyrics.is_empty());
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Lyrics under the notes",
            "Y",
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
        // (as wide as its bold words need with their margins, where the row has it: at 980 wide "In the key" touched
        // the pill's edge, QA P57.28)
        let need: f32 = ["As charted", "In the key"]
            .iter()
            .map(|l| text::width(ui.ctx(), l, Style::new(12.0, 800, t().text)) + px(26.0))
            .sum::<f32>()
            + px(8.0);
        let cw = if chords_below > 0.0 {
            rx - lx
        } else {
            (rx - nr.max.x - px(12.0)).min(((rx - lx) * 0.6).max(need))
        };
        let numerals = self.chord_numerals;
        self.choice(
            ui,
            Rect::from_min_size(pos2(rx - cw, cy + chords_below - px(15.0)), vec2(cw, px(30.0))),
            "ctrl-chords",
            &["As charted", "In the key"],
            usize::from(numerals),
            "chord_numerals",
        );
        yy += row_h + chords_below;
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
        // P60.3 (D868): a judgement's shape on the tab, the staff and the review's mini tab (P54.7, D240: a miss struck
        // through, a bar under late or early); off, by colour alone, as before P54.7
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Mark misses and timing",
            "",
            "struck = missed, bar = late or early",
            st.config.bool(super::TAB_JUDGE_MARKS, true),
            super::TAB_JUDGE_MARKS,
            true,
        );
        yy += row_h;
        if self.levels_on {
            // below full difficulty (P54.39b, D579-D580): the notes left out, faded; and what the PDF prints
            let levelled = self.dd_levelled();
            // (these two say why they rest in a second line: a row with room for both, P57.13)
            let two_h = px(TWO_ROW_H);
            self.switch_row(
                ui,
                Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + two_h)),
                "Fade notes left out",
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
            yy += two_h;
            self.switch_row(
                ui,
                Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + two_h)),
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
            yy += two_h;
        }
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
        r.max.y
    }

    /// ON THE HIGHWAY: its switches and background. Returns its bottom.
    fn draw_hw_card(&mut self, ui: &Ui, st: &mut AppState, x: f32, y: f32, w: f32) -> f32 {
        let p = ui.painter().clone();
        let row_h = px(36.0);
        let (lx, rx) = (x + px(PAD), x + w - px(PAD));
        let strip = bg_strip(rx - lx);
        let h = hw_card_h(row_h, strip.3);
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let mut yy = self.fold_top(ui, st, ViewFold::Highway, lx, rx, y + px(PAD));
        // RS's karaoke line over the stage (P54.21, D357; Y, the highway's Lyrics key; resting without lyrics)
        let has = !self.lyrics.is_empty();
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Lyrics over the highway",
            "Y",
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
        yy += row_h;
        // P57.2 (D738): PR #27's floor numbers, a choice; RS's own stay the default
        let every = self.highway.every_number;
        self.switch_row(
            ui,
            Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
            "Fret number on every new note",
            "",
            "off: where RS shows them",
            every,
            super::highway::FRET_NUMBERS_KEY,
            true,
        );
        yy += row_h;
        // P60.2 (D867): the highway's look, here too (Settings › Display has the same, on the same config keys): the
        // background as small pictures, the looks, note colours and boxes, the size card's three, RS's stage data
        let cur = self.highway.backdrop;
        yy = self.card_top(&p, "BACKGROUND", lx, rx, yy + px(10.0), cur.label(), &["D"]);
        yy = self.backdrop_strip(ui, lx, yy, strip, cur);
        debug_assert!(yy <= r.max.y - px(PAD) + 0.5, "the highway card holds its rows");
        r.max.y
    }

    /// HIGHWAY LOOK: the looks, note colours and boxes, and the size card's three. Returns its bottom.
    fn draw_look_card(&mut self, ui: &Ui, st: &mut AppState, x: f32, y: f32, w: f32) -> f32 {
        let p = ui.painter().clone();
        let row_h = px(36.0);
        let (lx, rx) = (x + px(PAD), x + w - px(PAD));
        let h = px(PAD) * 2.0 + px(26.0) + (super::LOOK_STEPS.len() + 2 + 3) as f32 * row_h;
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let mut yy = self.fold_top(ui, st, ViewFold::Look, lx, rx, y + px(PAD));
        for l in super::LOOK_STEPS {
            let sel = l.from(&st.config);
            let acts = look_step_acts(l, sel);
            self.look_row(
                ui,
                (lx, rx, yy),
                l.name,
                l.labels[sel],
                sel != l.default,
                (sel > 0, sel + 1 < l.words.len()),
                [&acts[0], &acts[1], &acts[2]],
            );
            yy += row_h;
        }
        let colours = super::NoteColours::parse(&st.config.str("hw_colours", "vivid"));
        let ci = super::NoteColours::ALL
            .iter()
            .position(|&c| c == colours)
            .unwrap_or(0);
        let n = super::NoteColours::ALL.len();
        let acts = [
            format!(
                "hwlook:hw_colours:{}",
                super::NoteColours::ALL[ci.saturating_sub(1)].key()
            ),
            format!("hwlook:hw_colours:{}", super::NoteColours::default().key()),
            format!(
                "hwlook:hw_colours:{}",
                super::NoteColours::ALL[(ci + 1).min(n - 1)].key()
            ),
        ];
        self.look_row(
            ui,
            (lx, rx, yy),
            "Note colours",
            colours.label(),
            ci != 0,
            (ci > 0, ci + 1 < n),
            [&acts[0], &acts[1], &acts[2]],
        );
        yy += row_h;
        let gi = super::gem_from(&st.config);
        let gems = super::GEM_SIZES;
        let gem_act = |i: usize| format!("hwlook:hw_gem:{:.0}", gems[i] * 100.0);
        let acts = [
            gem_act(gi.saturating_sub(1)),
            gem_act(super::highway::GEM_DEFAULT),
            gem_act((gi + 1).min(gems.len() - 1)),
        ];
        self.look_row(
            ui,
            (lx, rx, yy),
            "Note boxes",
            &format!("{:.0}%", gems[gi] * 100.0),
            gi != super::highway::GEM_DEFAULT,
            (gi > 0, gi + 1 < gems.len()),
            [&acts[0], &acts[1], &acts[2]],
        );
        yy += row_h;
        // the size card's three (the toolbar's Highway size key, P54.6), on their own keys
        let hw = &self.highway;
        let (sp, sz, cam) = (hw.speed, hw.size, hw.camera);
        let rows: [(&str, String, bool, (bool, bool), [&str; 3]); 3] = [
            (
                "Note speed",
                format!("{}%", hw.speed_pct()),
                sp != super::highway::SPEED_DEFAULT,
                (sp > 0, sp + 1 < super::highway::SPEEDS.len()),
                ["hw_slower", "hw_speed_reset", "hw_faster"],
            ),
            (
                "Note size",
                super::highway::size_label(sz),
                sz != super::highway::SIZE_DEFAULT,
                (sz > 0, sz + 1 < super::highway::SIZES.len()),
                ["hw_smaller", "hw_size_reset", "hw_bigger"],
            ),
            (
                // (CAMERAS runs livelier to steadier: − steadier, + livelier, as the size card)
                "Camera",
                super::highway::CAMERAS[cam.min(super::highway::CAMERAS.len() - 1)].to_string(),
                cam != super::highway::CAMERA_DEFAULT,
                (cam + 1 < super::highway::CAMERAS.len(), cam > 0),
                ["hw_steadier", "hw_camera_reset", "hw_livelier"],
            ),
        ];
        for (name, value, lit, can, acts) in rows {
            self.look_row(ui, (lx, rx, yy), name, &value, lit, can, acts);
            yy += row_h;
        }
        debug_assert!(yy <= r.max.y - px(PAD) + 0.5, "the look card holds its rows");
        r.max.y
    }

    /// FROM THE SONG'S FILE: RS's stage data (P54.29, D484), all off until turned on. Returns its bottom.
    fn draw_song_file_card(&mut self, ui: &Ui, st: &mut AppState, x: f32, y: f32, w: f32) -> f32 {
        let p = ui.painter().clone();
        let row_h = px(36.0);
        let (lx, rx) = (x + px(PAD), x + w - px(PAD));
        let h = px(PAD) * 2.0 + px(26.0) + super::STAGE_KEYS.len() as f32 * row_h;
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, r);
        let mut yy = self.fold_top(ui, st, ViewFold::SongFile, lx, rx, y + px(PAD));
        for (key, name, hint) in super::STAGE_KEYS {
            let on = st.config.bool(key, false);
            self.switch_row(
                ui,
                Rect::from_min_max(pos2(lx, yy), pos2(rx, yy + row_h)),
                name,
                "",
                hint,
                on,
                &format!("hwlook:{key}:{}", !on),
                true,
            );
            yy += row_h;
        }
        debug_assert!(yy <= r.max.y - px(PAD) + 0.5, "the song-file card holds its rows");
        r.max.y
    }

    /// A row of the highway's look: its name at the left, a stepper at the right (−, the value, +; the value lit off
    /// its default, a click on it then puts the default back). `acts`: down, reset, up.
    #[allow(clippy::too_many_arguments)]
    fn look_row(
        &mut self,
        ui: &Ui,
        (lx, rx, y): (f32, f32, f32),
        name: &str,
        value: &str,
        lit: bool,
        (can_down, can_up): (bool, bool),
        acts: [&str; 3],
    ) {
        let p = ui.painter().clone();
        let row_h = px(36.0);
        self.row_name(&p, name, "", lx, y + row_h / 2.0);
        let o = widgets::Stepper {
            value,
            value_w: px(76.0),
            down: "\u{2212}",
            up: "+",
            lit,
            can_down,
            can_up,
            size: PillSize::Regular,
        };
        let x = rx - widgets::stepper_width(o.size, o.value_w);
        let less = format!("{name}: less");
        let more = format!("{name}: more");
        self.stepper(
            ui,
            x,
            y + (row_h - px(KEY_H)) / 2.0,
            &o,
            acts,
            [
                Tip::new(less),
                if lit {
                    Tip::new(name.to_string()).how(&[(Gesture::Click, "back to the default")])
                } else {
                    Tip::default()
                },
                Tip::new(more),
            ],
        );
    }

    /// The backgrounds as small pictures (P60.2, D867; Settings › Display's previews, smaller and unnamed): `cols` to
    /// a row, the chosen one ringed in the accent, each named in its hint. A click picks it. Returns the y below.
    fn backdrop_strip(
        &mut self,
        ui: &Ui,
        x: f32,
        y: f32,
        (cols, tw, th_, h): (usize, f32, f32, f32),
        cur: Backdrop,
    ) -> f32 {
        let p = ui.painter().clone();
        let th = t();
        for (i, b) in Backdrop::ALL.into_iter().enumerate() {
            let (cx, cy) = (i % cols, i / cols);
            let img = Rect::from_min_size(
                pos2(
                    snap(x + cx as f32 * (tw + px(STRIP_GAP))),
                    snap(y + cy as f32 * (th_ + px(STRIP_GAP))),
                ),
                vec2(tw, th_),
            );
            let resp = interact(ui, img, ("ctrl-hwbg", b.key()), Sense::click());
            super::preview(&p, img, b);
            let on = b == cur;
            let (sw, col) = if on {
                (px(2.0), th.accent)
            } else if resp.hovered() {
                (px(1.5), th.text_2)
            } else {
                (px(1.0), th.line)
            };
            p.rect_stroke(
                img.expand(if on { px(1.0) } else { 0.0 }),
                px(5.0),
                egui::Stroke::new(sw, col),
                egui::StrokeKind::Outside,
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                let tip = Tip::new(b.label()).note(b.about()).keys("D");
                self.tip = Some((
                    tip,
                    pos2(img.center().x, img.min.y - px(6.0)),
                    Align2::CENTER_BOTTOM,
                ));
            }
            if resp.clicked() && !on {
                self.acts.push(format!("hwlook:hw_backdrop:{}", b.key()));
            }
        }
        y + h + px(8.0)
    }
}

/// The gap between the background pictures (points, unscaled).
const STRIP_GAP: f32 = 6.0;

/// The background pictures' layout in a row `w` wide: (per row, picture width, height, the strip's height). All nine
/// on one row where each is at least 44 wide, else two rows.
fn bg_strip(w: f32) -> (usize, f32, f32, f32) {
    let n = Backdrop::ALL.len();
    let gap = px(STRIP_GAP);
    let fits = |cols: usize| (w - (cols - 1) as f32 * gap) / cols as f32;
    let cols = if fits(n) >= px(44.0) { n } else { n.div_ceil(2) };
    let tw = snap(fits(cols));
    let th = snap((tw * 0.5625).min(px(40.0)));
    let rows = n.div_ceil(cols);
    (cols, tw, th, rows as f32 * th + (rows - 1) as f32 * gap)
}

/// ON THE HIGHWAY's height (P60.2): its title, three switches, BACKGROUND and its pictures (`strip_h`).
fn hw_card_h(row_h: f32, strip_h: f32) -> f32 {
    let sub = px(10.0) + px(26.0);
    px(PAD) * 2.0 + px(26.0) + 3.0 * row_h + sub + strip_h + px(8.0)
}

/// A look's stepper's actions (P60.2): one step down, the default, one step up, as `hwlook:` on its config key.
pub fn look_step_acts(l: &super::highway::LookStep, sel: usize) -> [String; 3] {
    let last = l.words.len() - 1;
    [
        format!("hwlook:{}:{}", l.key, l.words[sel.saturating_sub(1)]),
        format!("hwlook:{}:{}", l.key, l.words[l.default]),
        format!("hwlook:{}:{}", l.key, l.words[(sel + 1).min(last)]),
    ]
}

/// Controls' highway look (`hwlook:<key>:<value>`, P60.2, D867) into the config, on the keys and in the shapes
/// Settings › Display writes (`set:` and `toggle:`): the background, looks, colours and boxes as words, RS's stage
/// switches as true / false. False for anything else.
pub fn hw_look_act(cfg: &mut Config, arg: &str) -> bool {
    let Some((k, v)) = arg.split_once(':') else {
        return false;
    };
    let word = |ok: bool| ok.then_some(v);
    let set = match k {
        "hw_backdrop" => word(Backdrop::ALL.iter().any(|b| b.key() == v)),
        "hw_colours" => word(super::NoteColours::ALL.iter().any(|c| c.key() == v)),
        "hw_gem" => word(super::GEM_SIZES.iter().any(|g| format!("{:.0}", g * 100.0) == v)),
        _ => super::LOOK_STEPS
            .iter()
            .find(|l| l.key == k)
            .and_then(|l| word(l.words.contains(&v))),
    };
    if let Some(v) = set {
        cfg.set(k, v);
        return true;
    }
    if super::STAGE_KEYS.iter().any(|s| s.0 == k)
        && let Ok(on) = v.parse::<bool>()
    {
        cfg.set(k, on);
        return true;
    }
    false
}

/// ON THE TAB's height (P54.27): its title, ten rows (Written as, lyrics, rhythm, chord names, compact, full
/// screen, bars the same width, the judgement marks (P60.3), the faded notes and the PDF's notes, P54.39b), the Tab size note, a gap, then the
/// export row last.
/// The last two are the levels' own (`levels`: they're on, D1097).
fn tab_card_h(row_h: f32, pdf_h: f32, levels: bool) -> f32 {
    let own = if levels { 2.0 * px(TWO_ROW_H) } else { 0.0 };
    px(PAD) * 2.0 + px(26.0) + 8.0 * row_h + own + px(18.0) + px(EXPORT_GAP) + pdf_h
}

/// A switch row with a second line under its name (why it rests): its two lines and air above and below (P57.13:
/// at a one-line row's 36 they touched the rows round them).
const TWO_ROW_H: f32 = 46.0;

/// Air between the Tab size note and the export row under it (P54.27: it read as the note's second line).
const EXPORT_GAP: f32 = 8.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::scenarios::H;

    /// P54.27: ON THE TAB is tall enough for every row and the export row under them, inside its padding.
    #[test]
    fn the_tab_card_holds_the_export_row() {
        let (row_h, pdf_h) = (px(36.0), px(28.0));
        let top = px(PAD) + px(26.0); // (card_top's title)
        let bottom = top + 8.0 * row_h + 2.0 * px(TWO_ROW_H) + px(18.0) + px(EXPORT_GAP) + pdf_h;
        let h = tab_card_h(row_h, pdf_h, true);
        assert!((bottom + px(PAD) - h).abs() < 1e-3, "{bottom} {h}");
        // three rows more than before P54.27 (bars the same width; P54.39b's faded notes and PDF notes), and one since
        // (P60.3's judgement marks); the export row moved, not added
        let before = px(PAD) * 2.0 + px(26.0) + 6.0 * row_h + pdf_h + px(18.0);
        // (P57.13: the two with a second line are TWO_ROW_H tall)
        assert!((h - before - 2.0 * row_h - 2.0 * px(TWO_ROW_H) - px(EXPORT_GAP)).abs() < 1e-3);
    }

    /// P60.2 (D867): Controls › View's highway look writes the config keys Settings › Display writes, in the same
    /// shapes (Settings: `set:<key>:<word>` as text, `toggle:<key>` as a bool), and the highway reads them back.
    #[test]
    fn the_highway_look_here_is_the_settings_one() {
        use super::super::highway::{StageOpts, Tune};
        use super::super::{GEM_SIZES, LOOK_STEPS, NoteColours, STAGE_KEYS, gem_from};
        let mut c = Config::default();
        for b in Backdrop::ALL {
            assert!(hw_look_act(&mut c, &format!("hw_backdrop:{}", b.key())));
            assert_eq!(Backdrop::parse(&c.str("hw_backdrop", "live")), b);
            let mut s = Config::default();
            s.set("hw_backdrop", b.key()); // (what Settings' "set:hw_backdrop:<key>" stores)
            assert_eq!(s.get("hw_backdrop"), c.get("hw_backdrop"));
        }
        for col in NoteColours::ALL {
            assert!(hw_look_act(&mut c, &format!("hw_colours:{}", col.key())));
            assert_eq!(NoteColours::parse(&c.str("hw_colours", "vivid")), col);
        }
        for (i, g) in GEM_SIZES.iter().enumerate() {
            assert!(hw_look_act(&mut c, &format!("hw_gem:{:.0}", g * 100.0)));
            assert_eq!(gem_from(&c), i);
        }
        // each look: its stepper's three actions land on the step below, the default and the step above
        for l in LOOK_STEPS {
            for sel in 0..l.words.len() {
                let acts = look_step_acts(l, sel);
                let want = [sel.saturating_sub(1), l.default, (sel + 1).min(l.words.len() - 1)];
                for (a, w) in acts.iter().zip(want) {
                    let arg = a.strip_prefix("hwlook:").expect("hwlook");
                    assert!(hw_look_act(&mut c, arg), "{a}");
                    assert_eq!(l.from(&c), w, "{a}");
                }
            }
        }
        let mut steps = [0; 3];
        for (i, l) in LOOK_STEPS.iter().enumerate() {
            steps[i] = l.words.len() - 1;
            assert!(hw_look_act(&mut c, &format!("{}:{}", l.key, l.words[steps[i]])));
        }
        assert_eq!(Tune::from(&c), Tune::of(steps));
        // RS's stage data: true / false, as Settings' switches
        for (k, _, _) in STAGE_KEYS {
            assert!(hw_look_act(&mut c, &format!("{k}:true")));
            assert!(c.bool(k, false));
        }
        assert_eq!(StageOpts::from(&c), StageOpts::all());
        // nothing else gets in: an unknown key, a word a key doesn't take, a non-bool switch
        assert!(!hw_look_act(&mut c, "volume:0"));
        assert!(!hw_look_act(&mut c, "hw_backdrop:purple"));
        assert!(!hw_look_act(&mut c, "hw_shade:middle"));
        assert!(!hw_look_act(&mut c, "hw_rs_crowd:yes"));
        assert!(!hw_look_act(&mut c, "hw_gem:130"));
    }

    /// P61.21 (D951): the view in use is open and can't be folded; a strip opened by hand stays open whichever view
    /// is in use, until it's folded again.
    #[test]
    fn folds_open_the_view_in_use_and_what_was_opened() {
        use ViewFold::*;
        let mut c = Config::default();
        for hw in [false, true] {
            assert_eq!(fold_open(&c, Tab, hw), !hw);
            assert_eq!(fold_open(&c, Highway, hw), hw);
            assert!(!fold_open(&c, Look, hw) && !fold_open(&c, SongFile, hw));
        }
        toggle_fold(&mut c, Tab);
        toggle_fold(&mut c, Look);
        for hw in [false, true] {
            assert!(fold_open(&c, Tab, hw) && fold_open(&c, Look, hw));
        }
        toggle_fold(&mut c, Tab);
        assert!(!fold_open(&c, Tab, true) && fold_open(&c, Look, true));
    }

    #[test]
    fn a_summary_counts_what_it_cannot_show() {
        let parts: Vec<String> = ["Tab", "lyrics", "rhythm"].map(String::from).to_vec();
        let fits = |w: usize| move |s: &str| s.len() <= w;
        assert_eq!(summary_line(&parts, fits(40)), "Tab, lyrics, rhythm");
        assert_eq!(summary_line(&parts, fits(14)), "Tab, lyrics +1");
        assert_eq!(summary_line(&parts, fits(6)), "Tab +2");
        assert_eq!(summary_line(&parts, fits(2)), "");
    }

    /// Frames of the player in a window tall enough for the whole View page.
    fn frames(h: &mut H, t: &mut f64, events: Vec<egui::Event>) {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 2400.0));
        for i in 0..3 {
            *t += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(area),
                time: Some(*t),
                events: if i == 0 { events.clone() } else { Vec::new() },
                ..Default::default()
            };
            let mut out = h.st.ctx.clone().run_ui(input, |ui| h.p.ui(ui, &mut h.st, area));
            out.textures_delta.clear();
        }
    }

    fn click(h: &mut H, t: &mut f64, id: egui::Id) {
        let at = h.st.ctx.read_response(id).expect("drawn").rect.center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frames(h, t, vec![egui::Event::PointerMoved(at)]);
        frames(h, t, vec![button(true)]);
        frames(h, t, vec![button(false)]);
    }

    /// P61.21: every control is at most one click away on either view (the open card's, or its strip's), and a
    /// strip opened by hand is still open in a new player on the saved config (the next song).
    #[test]
    fn every_view_control_is_one_click_away_and_stays_open() {
        let fold = |f: ViewFold| egui::Id::new(("ctrl-fold", f.key()));
        let probes = [
            (ViewFold::Tab, egui::Id::new(("ctrl-sw", "tab_compact"))),
            (ViewFold::Highway, egui::Id::new(("ctrl-sw", "hw_invert"))),
            (
                ViewFold::Look,
                egui::Id::new((egui::Id::new(("ctrl-step", "hw_slower")), 0usize)),
            ),
            (
                ViewFold::SongFile,
                egui::Id::new(("ctrl-sw", "hwlook:hw_rs_beats:true")),
            ),
        ];
        for hw in [false, true] {
            let mut h = H::with(|c| set_ctrl_tab(c, CtrlTab::View));
            qrs_ui::text::install(&h.st.ctx);
            h.p.hw_on = hw;
            h.act("aside:controls");
            let mut t = 1000.0;
            frames(&mut h, &mut t, vec![]);
            for (f, probe) in probes {
                let shown = |h: &H| h.st.ctx.read_response(probe).is_some();
                assert_eq!(shown(&h), f.in_use(hw), "{f:?} highway {hw}");
                if !f.in_use(hw) {
                    click(&mut h, &mut t, fold(f));
                    assert!(shown(&h), "{f:?} opened, highway {hw}");
                }
            }
            let saved = h.st.config.clone();
            let next = H::with(|c| *c = saved);
            for (f, _) in probes {
                assert!(fold_open(&next.st.config, f, hw), "{f:?} still open");
            }
        }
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
