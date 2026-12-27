//! The setting-up tiles (P57.16, D735: their own page, the Setup page, until P57.28, D810; new in quickRS, no Python
//! source): under the play tiles in the play page's column, what you set up before playing or paused: the Tuner (with
//! the tuning card), the Input (the strip that was under the song's card), the Rig (the whole tile; one line while
//! your tone isn't the rig, a line on an amp modeller) and the Output (the low-latency switch). U brings the Tuner to
//! the column's top, open.
//!
//! Each folds and stays as left (config `setup_folded`); a folded one is the tiles' slim strip. Since P60.1 (D860) they
//! are cards like the play ones, in one order with them (`tiles::tile_order`), each dragged by its top edge.

use eframe::egui;
use egui::{Align2, CursorIcon, Rect, Sense, Ui, pos2, vec2};
use qrs_library::Config;
use qrs_ui::keys::{CapOn, keycap};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::{px, snap};
use qrs_ui::widgets::interact;
use serde_json::{Value, json};

use super::PlayerView;
use super::tiles::{caps, lift_plate, tile_card, txt};
use crate::state::AppState;

/// The page's sections, top to bottom: (key, name). "board" and "tuner" are the keys they had as tiles.
pub const SECTIONS: &[(&str, &str)] = &[
    ("tuner", "Tuner"),
    ("input", "Input"),
    ("board", "Rig"),
    ("output", "Output"),
];

/// config.json: the Setup sections folded (a list of keys).
pub const SETUP_FOLDED: &str = "setup_folded";
/// Folded at first: all but the Rig (D1116).
pub const FOLDED_AT_FIRST: &[&str] = &["tuner", "input", "output"];

fn folded_keys(cfg: &Config) -> Vec<String> {
    match cfg.get(SETUP_FOLDED) {
        Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        _ => FOLDED_AT_FIRST.iter().map(|k| k.to_string()).collect(),
    }
}

pub fn folded(cfg: &Config, key: &str) -> bool {
    folded_keys(cfg).iter().any(|k| k == key)
}

pub fn set_folded(cfg: &mut Config, key: &str, on: bool) {
    let mut keys = folded_keys(cfg);
    if keys.iter().any(|k| k == key) == on {
        return;
    }
    keys.retain(|k| k != key);
    if on {
        keys.push(key.to_string());
    }
    cfg.set(SETUP_FOLDED, json!(keys));
}

impl PlayerView {
    /// A setting-up card open at (x, y), `w` wide (`lifting`: on its raised plate while it's dragged). Its fold key,
    /// grab bar and strip are the play cards' (`draw_tiles`): since P60.1 every card moves (D860). Returns its bottom.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_setup_card(
        &mut self,
        ui: &Ui,
        st: &mut AppState,
        key: &str,
        x: f32,
        y: f32,
        w: f32,
        lifting: bool,
    ) -> f32 {
        match key {
            "tuner" => self.draw_tuner_tile(ui, x, y, w, lifting),
            "input" => self.draw_input_section(ui, st, x, y, w, lifting),
            "board" => {
                if crate::calibrate::board_tile_wanted(st) {
                    self.draw_board_tile(ui, st, x, y, w, lifting)
                } else {
                    self.draw_modeller_section(ui, x, y, w, lifting)
                }
            }
            _ => {
                // (the Output is Controls' card: its raised plate goes under it at its last height)
                if lifting && let Some(h) = self.tile_h.get("output").copied() {
                    lift_plate(&ui.painter().clone(), Rect::from_min_size(pos2(x, y), vec2(w, h)));
                }
                self.draw_output_section(ui, st, x, y, w)
            }
        }
    }

    /// INPUT: the guitar's input strip (the device, its level, what you hear, settings away from normal), and where
    /// its level is set. Returns its bottom.
    fn draw_input_section(&mut self, ui: &Ui, st: &AppState, x: f32, y: f32, w: f32, lifting: bool) -> f32 {
        let p = ui.painter().clone();
        let th = t();
        let (pad_x, pad_y) = (px(16.0), px(12.0));
        // (`input_extra`: the chips' row under the strip, as it was last frame; PR #30)
        let h = pad_y + px(18.0) + px(8.0) + px(34.0) + self.input_extra + px(8.0) + px(22.0) + pad_y;
        let card = Rect::from_min_size(pos2(x, y), vec2(w, h));
        tile_card(&p, card, lifting);
        let lx = card.min.x + pad_x;
        caps(
            &p,
            "INPUT",
            pos2(lx, card.min.y + pad_y + px(9.0)),
            12.0,
            Align2::LEFT_CENTER,
            None,
        );
        let sy = card.min.y + pad_y + px(18.0) + px(8.0);
        let iw = snap(w - 2.0 * pad_x);
        let strip = self.draw_status(ui, st, card.max.x - pad_x, sy, iw, iw, true);
        let extra = (strip.height() - px(34.0)).max(0.0);
        if (extra - self.input_extra).abs() > 0.5 {
            self.input_extra = extra;
            ui.ctx().request_repaint();
        }
        // the input's level and Calibrate are in Settings (F2)
        let ly = strip.max.y + px(8.0) + px(11.0);
        let words = "Calibrate, input boost: Settings";
        let ws = Style::new(12.0, 600, th.caption);
        let tw = text::width(ui.ctx(), words, ws).min(iw - px(40.0));
        let hit = Rect::from_min_size(pos2(lx - px(4.0), ly - px(11.0)), vec2(tw + px(44.0), px(22.0)));
        let resp = interact(ui, hit, "setup-input-settings", Sense::click());
        let r = txt(
            &p,
            words,
            pos2(lx, ly),
            12.0,
            if resp.hovered() { th.text } else { th.caption },
            600,
            Align2::LEFT_CENTER,
            Some(iw - px(40.0)),
        );
        // (with an input, F2 opens the page last used: no cap)
        if super::f2_opens_sound(false, Some(self.hearing())) {
            keycap(
                &p,
                "F2",
                pos2(r.max.x + px(8.0), ly),
                Align2::LEFT_CENTER,
                10.0,
                CapOn::Material,
            );
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            self.acts.push("settings".into());
        }
        card.max.y
    }

    /// RIG on an amp modeller: the modeller makes the tone (the board steps aside, D33), in one line. Returns its
    /// bottom.
    fn draw_modeller_section(&mut self, ui: &Ui, x: f32, y: f32, w: f32, lifting: bool) -> f32 {
        let p = ui.painter().clone();
        let th = t();
        let (pad_x, pad_y) = (px(16.0), px(12.0));
        let card = Rect::from_min_size(pos2(x, y), vec2(w, pad_y + px(18.0) + px(6.0) + px(18.0) + pad_y));
        tile_card(&p, card, lifting);
        let lx = card.min.x + pad_x;
        caps(
            &p,
            "RIG",
            pos2(lx, card.min.y + pad_y + px(9.0)),
            12.0,
            Align2::LEFT_CENTER,
            None,
        );
        txt(
            &p,
            "Your amp modeller makes the tone",
            pos2(lx, card.min.y + pad_y + px(18.0) + px(6.0) + px(9.0)),
            13.0,
            th.text_2,
            700,
            Align2::LEFT_CENTER,
            Some(w - 2.0 * pad_x),
        );
        let _ = ui;
        card.max.y
    }

    /// OUTPUT: the low-latency switch and where the timing's settings are (Controls › Sound's TIMING card until
    /// P57.16; its one home now, D208). Returns its bottom.
    fn draw_output_section(&mut self, ui: &Ui, st: &AppState, x: f32, y: f32, w: f32) -> f32 {
        self.draw_timing_card(ui, st, x, y, w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_folds_and_opens_and_is_remembered() {
        let mut c = Config::default();
        let open: Vec<&str> = SECTIONS.iter().map(|s| s.0).filter(|k| !folded(&c, k)).collect();
        assert_eq!(open, ["board"], "the Rig alone at first (D1116)");
        // the first fold made by hand keeps the others as they were
        set_folded(&mut c, "input", false);
        assert!(!folded(&c, "input") && folded(&c, "tuner") && folded(&c, "output"));
        c.set(SETUP_FOLDED, json!([]));
        set_folded(&mut c, "tuner", true);
        set_folded(&mut c, "tuner", true);
        assert!(folded(&c, "tuner") && !folded(&c, "board"));
        assert_eq!(c.get(SETUP_FOLDED).unwrap().as_array().unwrap().len(), 1);
        set_folded(&mut c, "tuner", false);
        assert!(!folded(&c, "tuner"));
        // the tiles' old folds don't carry over: the owner's Tuner tile was folded, Setup opens it (D735)
        c.set("tiles_collapsed", json!(["tuner", "board"]));
        assert!(!folded(&c, "tuner") && !folded(&c, "board"));
    }
}
