//! The amp room's header (P54.24, the round-2 review's §6.1-6.3): one bar for the sound you're on, as every amp sim
//! keeps it. Left to right: back, the source chips (Song tone / My sound / Blank, unchanged at the owner's wish),
//! the sound (◀ its name as a picker ▶ and "• edited"), Undo / Redo in words with the step each takes back, then at
//! the right Compare, Save as, Save, Tutorial and, apart after a divider, Record. When the window is narrow the
//! lower-priority words go first (D282): the "AMP ROOM" caps, Save's key cap, the words on Undo / Redo (the icons and
//! tooltips stay), the word on Tutorial.

use eframe::egui;
use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::interact;

use super::draw::{self, KeyLook};
use super::{AB_KEY, RoomView, Source};
use crate::player::board::Pick;
use crate::state::AppState;

/// How much the header drops to fit (0 = everything; each level drops one more thing, D282).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fit(pub u8);

impl Fit {
    pub fn room_caps(self) -> bool {
        self.0 < 1
    }
    pub fn save_cap(self) -> bool {
        self.0 < 2
    }
    pub fn undo_words(self) -> bool {
        self.0 < 3
    }
    pub fn help_word(self) -> bool {
        self.0 < 4
    }
}

/// The least the sound's name gets before the header drops words.
const NAME_MIN: f32 = 170.0;

/// The words on the sound picker and the mark after it: (name, mark).
pub fn sound_words(
    src_song: bool,
    name: &str,
    saved: bool,
    edited: bool,
    blank: bool,
) -> (String, &'static str) {
    if blank {
        return ("A blank rig".into(), "");
    }
    let mark = if src_song {
        if edited { "\u{2022} yours" } else { "" }
    } else if !saved {
        "\u{2022} not saved"
    } else if edited {
        "\u{2022} edited"
    } else {
        ""
    };
    (name.to_string(), mark)
}

/// The Undo / Redo tooltip for the step it would take (D193's names: "Undo: Gain 6 → 7 on Perspex 100").
pub fn step_tip(undo: bool, label: Option<&str>) -> String {
    match (undo, label) {
        (true, Some(l)) => format!("Undo: {l}"),
        (false, Some(l)) => format!("Redo: {l}"),
        (true, None) => "Nothing to undo".into(),
        (false, None) => "Nothing to redo".into(),
    }
}

impl RoomView {
    /// The header in `r` (the room's top band).
    pub(super) fn header(&mut self, ui: &Ui, st: &mut AppState, r: Rect) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let h = r.height();
        let src = self.source_now(st);
        // -- the widths of everything but the name, at each fit level
        let mut chips: Vec<(Source, &str)> = Vec::new();
        if self.rack.board.rig.is_some() {
            chips.push((Source::Song, "Song tone"));
        }
        chips.push((Source::Mine, "My sound"));
        chips.push((Source::Blank, "Blank"));
        let chips_w: f32 = chips
            .iter()
            .map(|c| draw::chip_w(&ctx, c.1, true, 11.5) + px(6.0))
            .sum();
        let caps_w = text::width(&ctx, "AMP ROOM", Style::caps(10.5, th.caption)) + px(14.0);
        let b_word = if src == Source::Song { "Original" } else { "Saved" };
        let step_w = px(30.0);
        let rec_word = if st.rec.status().is_some() {
            "Stop"
        } else {
            "Record"
        };
        let edited = self.edited(st) && (src != Source::Song || self.rack.can_undo());
        let blank = src == Source::Blank;
        let saved = self.state.rig.is_some();
        let (name, mark) = match src {
            Source::Song => {
                let (label, yours) = self.song_tone_words();
                let (n, m) = sound_words(true, &label, true, yours, false);
                (n, m)
            }
            _ => sound_words(false, &self.title(), saved, edited, blank),
        };
        let mark_w = if mark.is_empty() {
            0.0
        } else {
            text::width(&ctx, mark, Style::new(12.0, 700, th.accent_ink)) + px(12.0)
        };
        let undo_w = |words: bool| {
            if words {
                draw::key_w(&ctx, "Undo", "", true) + px(6.0) + draw::key_w(&ctx, "Redo", "", true)
            } else {
                2.0 * h + px(6.0)
            }
        };
        let right_w = |f: Fit| {
            let save = draw::key_w(&ctx, "Save", if f.save_cap() { "Ctrl S" } else { "" }, true);
            let saveas = draw::key_w(&ctx, "Save as\u{2026}", "", false);
            let help = if f.help_word() {
                draw::key_w(&ctx, "Tutorial", "", true)
            } else {
                h
            };
            let rec = if f.help_word() {
                draw::key_w(&ctx, rec_word, "", true)
            } else {
                h
            };
            draw::ab_w(&ctx, b_word) + saveas + save + help + rec + px(8.0 * 4.0 + 28.0)
        };
        let left_w = |f: Fit| {
            px(44.0 + 12.0)
                + if f.room_caps() { caps_w } else { 0.0 }
                + chips_w
                + px(18.0)
                + 2.0 * step_w
                + px(12.0)
                + mark_w
                + px(18.0)
                + undo_w(f.undo_words())
                + px(18.0)
        };
        let fit = (0..=4u8)
            .map(Fit)
            .find(|&f| left_w(f) + right_w(f) + px(NAME_MIN) <= r.width())
            .unwrap_or(Fit(4));
        self.header_fit = fit;
        // -- back
        let home = Rect::from_min_size(r.min, vec2(px(44.0), h));
        if draw::key(
            ui,
            home,
            "room-home",
            KeyLook::Dark,
            "",
            "",
            Some(&|p: &egui::Painter, c: Pos2, s: f32, col: Color32| draw::icon_chev(p, c, s, col, -1.0)),
        )
        .clicked()
        {
            self.closed = true;
        }
        let mut x = home.max.x + px(12.0);
        if fit.room_caps() {
            text::caps(
                &p,
                "AMP ROOM",
                pos2(x, r.center().y),
                10.5,
                th.caption,
                Align2::LEFT_CENTER,
                None,
            );
            x += caps_w;
        }
        // -- the source chips (unchanged, owner)
        for (s, l) in &chips {
            let w = draw::chip_w(&ctx, l, true, 11.5);
            let cr = Rect::from_min_size(pos2(x, r.center().y - px(14.0)), vec2(w, px(28.0)));
            x = cr.max.x + px(6.0);
            if draw::chip(ui, cr, ("room-src", *l), l, None, src == *s, 11.5).clicked() && src != *s {
                self.set_source(st, *s);
            }
        }
        x += px(12.0);
        divider(&p, x - px(6.0), r);
        // -- the right group, placed from the right edge
        let mut rx = r.max.x;
        let place = |rx: &mut f32, w: f32| {
            let rr = Rect::from_min_size(pos2(*rx - w, r.min.y), vec2(w, h));
            *rx = rr.min.x - px(8.0);
            rr
        };
        let rec_label = if fit.help_word() { rec_word } else { "" };
        let rec_r = place(&mut rx, draw::key_w(&ctx, rec_label, "", true).max(h));
        self.rec_at = rec_r;
        rx -= px(12.0);
        divider(&p, rx + px(6.0), r);
        rx -= px(8.0);
        let help_label = if fit.help_word() { "Tutorial" } else { "" };
        let help_r = place(&mut rx, draw::key_w(&ctx, help_label, "", true).max(h));
        let save_cap = if fit.save_cap() { "Ctrl S" } else { "" };
        let save_r = place(&mut rx, draw::key_w(&ctx, "Save", save_cap, true));
        let saveas_r = place(&mut rx, draw::key_w(&ctx, "Save as\u{2026}", "", false));
        let ab_r = place(&mut rx, draw::ab_w(&ctx, b_word));
        // -- the sound: ◀ name ▾ ▶ • edited
        let undo_total = undo_w(fit.undo_words());
        let name_room =
            (rx - px(18.0) - undo_total - px(18.0) - x - 2.0 * step_w - px(12.0) - mark_w).max(px(80.0));
        let name_w = (text::width(&ctx, &name, Style::new(15.0, 800, th.text)) + px(46.0))
            .clamp(px(NAME_MIN).min(name_room), name_room.min(px(420.0)));
        let prev_r = Rect::from_min_size(pos2(x, r.center().y - px(15.0)), vec2(step_w, px(30.0)));
        let pick_r = Rect::from_min_size(
            pos2(prev_r.max.x + px(4.0), r.min.y + px(4.0)),
            vec2(name_w, h - px(8.0)),
        );
        let next_r = Rect::from_min_size(pos2(pick_r.max.x + px(4.0), prev_r.min.y), vec2(step_w, px(30.0)));
        let steps = src != Source::Blank;
        for (rr, dir, id) in [(prev_r, -1, "room-prev"), (next_r, 1, "room-next")] {
            let icon = move |p: &egui::Painter, c: Pos2, s: f32, col: Color32| {
                draw::icon_chev(p, c, s * 0.8, col, dir as f32);
            };
            let resp = draw::key(ui, rr, id, KeyLook::Dark, "", "", Some(&icon));
            if !steps {
                paint::wash(&p, rr, th.base, 0.5);
                continue;
            }
            if resp.hovered() {
                self.rack.tip = Some((
                    if src == Source::Song {
                        if dir < 0 {
                            "The song's previous tone"
                        } else {
                            "The song's next tone"
                        }
                        .into()
                    } else if dir < 0 {
                        "The previous sound (loads at once; Undo brings your edits back)".into()
                    } else {
                        "The next sound (loads at once; Undo brings your edits back)".into()
                    },
                    if dir < 0 { "PgUp" } else { "PgDn" }.into(),
                    pos2(rr.center().x, rr.max.y + px(4.0)),
                    Align2::CENTER_TOP,
                ));
            }
            if resp.clicked() {
                self.step_sound(st, dir);
            }
        }
        self.anchor("room-sound", Rect::from_min_max(prev_r.min, next_r.max));
        // the picker: the name and ▾, a click opens the browser on Sounds
        let resp = interact(ui, pick_r, "room-picker", Sense::click());
        paint::inset(&p, pick_r, Some(px(12.0)), 2.0, paint::Fill::Base);
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            p.rect_stroke(
                pick_r.shrink(1.0),
                px(12.0),
                Stroke::new(1.0, th.accent.gamma_multiply(0.5)),
                egui::StrokeKind::Inside,
            );
            self.rack.tip = Some((
                "Pick a sound: the list opens on the right".into(),
                "L".into(),
                pos2(pick_r.center().x, pick_r.max.y + px(4.0)),
                Align2::CENTER_TOP,
            ));
        }
        text::draw(
            &p,
            &name,
            pos2(pick_r.min.x + px(14.0), pick_r.center().y),
            Align2::LEFT_CENTER,
            Style::new(15.0, 800, th.text),
            Some(pick_r.width() - px(40.0)),
        );
        draw::icon_chev_down(
            &p,
            pos2(pick_r.max.x - px(16.0), pick_r.center().y),
            px(14.0),
            th.caption,
        );
        if resp.clicked() {
            self.open_sounds(st);
        }
        if !mark.is_empty() {
            let dot_x = next_r.max.x + px(10.0);
            text::draw(
                &p,
                mark,
                pos2(dot_x, r.center().y),
                Align2::LEFT_CENTER,
                // (the Save key is the amber that says so, D567)
                Style::new(12.0, 700, th.text_2),
                None,
            );
        }
        // -- Undo / Redo, right after the sound
        let ux = next_r.max.x + px(12.0) + mark_w + px(18.0);
        divider(&p, ux - px(9.0), r);
        let (can_undo, can_redo) = (self.rack.can_undo(), self.rack.can_redo());
        let (uw, rw) = if fit.undo_words() {
            (
                draw::key_w(&ctx, "Undo", "", true),
                draw::key_w(&ctx, "Redo", "", true),
            )
        } else {
            (h, h)
        };
        let undo_r = Rect::from_min_size(pos2(ux, r.min.y), vec2(uw, h));
        let redo_r = Rect::from_min_size(pos2(undo_r.max.x + px(6.0), r.min.y), vec2(rw, h));
        let words = fit.undo_words();
        let undo = draw::key(
            ui,
            undo_r,
            "room-undo",
            KeyLook::Dark,
            if words { "Undo" } else { "" },
            "",
            Some(&draw::icon_undo),
        );
        let redo = draw::key(
            ui,
            redo_r,
            "room-redo",
            KeyLook::Dark,
            if words { "Redo" } else { "" },
            "",
            Some(&draw::icon_redo),
        );
        self.anchor("room-undo", Rect::from_min_max(undo_r.min, redo_r.max));
        let undo_label = self.rack.undo_label();
        let redo_label = self.rack.redo_label();
        for (resp, rr, is_undo, key, label) in [
            (&undo, undo_r, true, "Ctrl Z", undo_label.as_deref()),
            (&redo, redo_r, false, "Ctrl Y", redo_label.as_deref()),
        ] {
            if resp.hovered() {
                self.rack.tip = Some((
                    step_tip(is_undo, label),
                    key.into(),
                    pos2(rr.center().x, rr.max.y + px(4.0)),
                    Align2::CENTER_TOP,
                ));
            }
        }
        if undo.clicked() && can_undo {
            self.undo(st);
        }
        if redo.clicked() && can_redo {
            self.redo(st);
        }
        if !can_undo {
            paint::wash(&p, undo_r, th.base, 0.45);
        }
        if !can_redo {
            paint::wash(&p, redo_r, th.base, 0.45);
        }
        // -- Compare, Save as, Save, Tutorial, Record
        let ab_on = self.ab || (src == Source::Song && self.rack.board.audition.is_some());
        let ab = draw::ab_switch(ui, ab_r, "room-ab", b_word, ab_on);
        self.anchor("room-compare", ab_r);
        if ab.hovered() {
            self.rack.tip = Some((
                if src == Source::Song {
                    "Hear the song's own tone, as RS had it. Click again (or the key left of 1) to come back."
                        .into()
                } else {
                    "Hear your sound as you last saved it. Click again (or the key left of 1) to come back."
                        .into()
                },
                AB_KEY.into(),
                pos2(ab_r.center().x, ab_r.max.y + px(4.0)),
                Align2::CENTER_TOP,
            ));
        }
        if ab.clicked() {
            self.toggle_ab(st);
        }
        if draw::key(
            ui,
            saveas_r,
            "room-saveas",
            KeyLook::Dark,
            "Save as\u{2026}",
            "",
            None,
        )
        .clicked()
        {
            self.open_save(st);
        }
        let save = draw::key(
            ui,
            save_r,
            "room-save",
            KeyLook::Amber,
            "Save",
            save_cap,
            Some(&draw::icon_save),
        );
        self.anchor("room-save", save_r);
        self.anchor("room-tools", Rect::from_min_max(undo_r.min, save_r.max));
        if save.hovered() && !fit.save_cap() {
            self.rack.tip = Some((
                "Save this sound".into(),
                "Ctrl S".into(),
                pos2(save_r.center().x, save_r.max.y + px(4.0)),
                Align2::CENTER_TOP,
            ));
        }
        if save.clicked() {
            self.save_now(st);
        }
        let help_on = self.tutorial.menu || self.tutorial.running();
        let help = draw::key(
            ui,
            help_r,
            "room-tutorial",
            if help_on { KeyLook::Lit } else { KeyLook::Dark },
            help_label,
            "",
            Some(&draw::icon_help),
        );
        self.anchor("room-tutorial", help_r);
        if help.hovered() {
            self.rack.tip = Some((
                "A guided first sound, or a quick tour of the room".into(),
                String::new(),
                pos2(help_r.center().x, help_r.max.y + px(4.0)),
                Align2::CENTER_TOP,
            ));
        }
        if help.clicked() {
            if self.tutorial.running() {
                self.tutorial.stop(&mut st.config);
                st.save_config();
            } else {
                self.tutorial.menu = !self.tutorial.menu;
            }
        }
        self.tutorial.menu_at = Some(help_r);
        let recording = st.rec.status();
        let dot =
            |p: &egui::Painter, c: Pos2, s: f32, _: Color32| crate::recording::icon_dot(p, c, s, t().miss);
        let rec = draw::key(
            ui,
            rec_r,
            "room-rec",
            if recording.is_some() {
                KeyLook::Rec
            } else {
                KeyLook::Dark
            },
            rec_label,
            "",
            Some(&dot),
        );
        if rec.hovered() {
            self.rack.tip = Some((
                if recording.is_some() {
                    "Stop recording".into()
                } else {
                    "Record what you hear".into()
                },
                "R".into(),
                pos2(rec_r.center().x, rec_r.max.y + px(4.0)),
                Align2::RIGHT_TOP,
            ));
        }
        if rec.clicked()
            && let Some((a, b)) = crate::recording::toggle(st, crate::recording::Page::Room, &self.title())
        {
            self.say(a, b);
        }
    }

    /// A song tone's words for the picker: ("Lead · song tone 2 of 3", yours).
    fn song_tone_words(&self) -> (String, bool) {
        let rig = self.rack.board.rig.as_ref();
        let n = rig.map(|r| r.tones.len()).unwrap_or(0);
        let i = match self.rack.board.pick {
            Some(Pick::Tone(i)) => i,
            _ => self.rack.board.song_tone,
        }
        .min(n.saturating_sub(1));
        let (label, yours) = rig
            .and_then(|r| r.tones.get(i))
            .map(|t| (t.label.clone(), t.edited))
            .unwrap_or_default();
        (format!("{label} \u{b7} song tone {} of {n}", i + 1), yours)
    }

    /// ◀ ▶ (and PgUp / PgDn): the previous or next sound; a song's previous or next tone when a song tone plays.
    pub(super) fn step_sound(&mut self, st: &mut AppState, dir: i32) {
        if self.source_now(st) == Source::Song {
            let n = self.rack.board.rig.as_ref().map(|r| r.tones.len()).unwrap_or(0);
            if n == 0 {
                return;
            }
            let i = match self.rack.board.pick {
                Some(Pick::Tone(i)) => i,
                _ => self.rack.board.song_tone,
            };
            let j = (i as i32 + dir).rem_euclid(n as i32) as usize;
            self.rack.board_commit(st);
            self.rack.board.pick = Some(Pick::Tone(j));
            self.rack.board.sel = None;
            return;
        }
        self.step_rig(st, dir);
        let name = self.title();
        self.say(format!("Loaded {name}"), "  \u{b7}  Undo brings your edits back");
        self.toast_undo = self.rack.can_undo();
    }
}

/// A thin upright line between the header's groups.
fn divider(p: &egui::Painter, x: f32, r: Rect) {
    let x = x.round();
    p.line_segment(
        [pos2(x, r.min.y + px(8.0)), pos2(x, r.max.y - px(8.0))],
        Stroke::new(1.0, t().divider),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_is_marked_edited_not_saved_or_yours() {
        assert_eq!(
            sound_words(false, "Crunch", true, true, false).1,
            "\u{2022} edited"
        );
        assert_eq!(sound_words(false, "Crunch", true, false, false).1, "");
        assert_eq!(
            sound_words(false, "My rig", false, true, false).1,
            "\u{2022} not saved"
        );
        assert_eq!(sound_words(true, "Lead", true, true, false).1, "\u{2022} yours");
        assert_eq!(sound_words(false, "x", false, false, true).0, "A blank rig");
    }

    #[test]
    fn undo_and_redo_name_the_step() {
        assert_eq!(
            step_tip(true, Some("Gain 6 \u{2192} 7 on Perspex 100")),
            "Undo: Gain 6 \u{2192} 7 on Perspex 100"
        );
        assert_eq!(
            step_tip(false, Some("putting on Crunch")),
            "Redo: putting on Crunch"
        );
        assert_eq!(step_tip(true, None), "Nothing to undo");
        assert_eq!(step_tip(false, None), "Nothing to redo");
    }

    #[test]
    fn fit_levels_drop_words_in_order() {
        assert!(Fit(0).room_caps() && Fit(0).save_cap() && Fit(0).undo_words() && Fit(0).help_word());
        assert!(!Fit(1).room_caps() && Fit(1).save_cap());
        assert!(!Fit(2).save_cap() && Fit(2).undo_words());
        assert!(!Fit(3).undo_words() && Fit(3).help_word());
        assert!(!Fit(4).help_word());
    }
}
