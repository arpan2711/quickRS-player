//! The Widget page (P52.3, new in quickRS; a card on Display from P54.5 to P62.7, D188 -> D208 -> D1103): what the
//! always-on-top note widget shows, and what it's doing. At the left the window on or off, its All view, and its lock
//! (clicks go through it: unlocked here or with Ctrl+Shift+W, P54.25); at the right each of the All view's strips,
//! CHORD, HOLD and HEAT (HEAT off for a new user, D408). "quickRS Widget" is its one name (D188, P54.25). Folded under them, WHAT IT'S DOING: the work those
//! settings leave running (`notewidget::Work`): a strip that's off does none, and with the drawer shut only the note
//! and the key are worked out. With the widget off the card is its switch alone (P61.18). The scale box (`note_widget_scale`) is the widget's own right-click menu's, and HOLD's
//! two rows (`note_widget_hold_rs`, `_qrs`) keep their stored values (both on unless changed before P54.5).

use eframe::egui;
use egui::{Align2, Rect, Ui, pos2, vec2};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets;

use super::{SettingsView, line_h, snap};
use crate::notewidget::Work;
use crate::state::AppState;

/// The All view's strips: (config key, label, hint, on when never set).
const STRIPS: [(&str, &str, &str, bool); 3] = [
    (
        "note_widget_chords",
        "Chord names",
        "the chord you strum, named, on a neck",
        true,
    ),
    (
        "note_widget_hold",
        "How to hold it",
        "the shape to hold for the song's riff, with fingers",
        true,
    ),
    (
        "note_widget_heat",
        "Heat trail",
        "the tab's notes and yours on the neck, fading",
        crate::notewidget::HEAT_DEFAULT,
    ),
];
/// Under the strips.
const NOTE: &str = "A strip that's off does no work: switch off what you don't look at. Holds come from the open \
                    song's chart (the sound can't say which string a note was on).";

/// From one line of that note to the next.
fn note_step(ctx: &egui::Context) -> f32 {
    text::line_step(ctx, Style::new(12.0, 500, t().caption), px(17.0))
}

/// What the widget is doing, line by line: (what, how it stands, running).
pub fn doing(work: Option<Work>, input: bool, song: bool) -> Vec<(&'static str, String, bool)> {
    let Some(w) = work else {
        return vec![("quickRS Widget", "off: nothing runs for it".into(), false)];
    };
    let off = || {
        if w.drawer {
            "off (its strip is hidden)".to_string()
        } else {
            "off (only in the All view)".to_string()
        }
    };
    vec![
        (
            "Note and key",
            if input {
                "listening while there's sound, 20 times a second".into()
            } else {
                "waiting for a guitar input".into()
            },
            input,
        ),
        (
            "Chord listener",
            if w.chords {
                "listening (for Chord names and the Heat trail)".into()
            } else {
                off()
            },
            w.chords && input,
        ),
        (
            "Holds",
            match (w.hold, song) {
                (true, true) => "from the open song's chart, worked out once a part".into(),
                (true, false) => "waiting for a song".into(),
                (false, _) => off(),
            },
            w.hold && song,
        ),
        (
            "Heat trail",
            if w.heat {
                "following the tab and your notes".into()
            } else {
                off()
            },
            w.heat,
        ),
    ]
}

impl SettingsView {
    /// The WIDGET card across the page at `y`; its options only while the widget is on. Returns its bottom.
    pub(super) fn draw_widget_card(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect, y: f32) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (gap, pad) = (px(24.0), px(22.0));
        let hh = Self::h_heading(&ctx);
        let md = Self::h_switch("md", true);
        let colw = snap((body.width() - 2.0 * pad - gap) / 2.0);
        let on = crate::notewidget::enabled(&st.config);
        const WHAT: &str = "shows the note and key when you play outside a song"; // (D895)
        // off: the switch alone, saying what it is (P61.18, D948)
        self.named = Some(("WIDGET", "quickRS Widget"));
        if !on {
            let card = Rect::from_min_size(pos2(body.min.x, y), vec2(body.width(), 2.0 * pad + hh + md));
            paint::card(&p, card, 24.0, false);
            let x = card.min.x + pad;
            let top = self.heading(&p, "WIDGET", x, card.min.y + pad, None, "", "");
            self.switch_row(
                ui,
                x,
                top,
                card.width() - 2.0 * pad,
                "quickRS Widget",
                WHAT,
                false,
                "notewidget",
                "md",
                "",
                700,
            );
            return card.max.y;
        }
        let note = text::wrap(&ctx, NOTE, Style::new(12.0, 500, th.caption), colw);
        let input = st
            .audio
            .as_ref()
            .is_some_and(|a| a.engine.status().input.is_some());
        let lines = doing(Work::from_config(&st.config), input, self.song_open);
        let lh = line_h(&ctx, 14.0) + px(4.0) + line_h(&ctx, 12.0);
        let n = lines.len() as f32;
        let doing_open = self.folds.is_open("widget-doing");
        let left_h = 2.0 * md + px(12.0);
        let right_h = 3.0 * md + 2.0 * px(12.0) + px(14.0) + note.len() as f32 * note_step(&ctx);
        let card = Rect::from_min_size(
            pos2(body.min.x, y),
            vec2(
                body.width(),
                2.0 * pad
                    + hh
                    + md
                    + px(12.0)
                    + left_h.max(right_h)
                    + px(10.0)
                    + px(widgets::FOLD_ROW_H)
                    + if doing_open {
                        px(10.0) + n * lh + (n - 1.0) * px(14.0)
                    } else {
                        0.0
                    },
            ),
        );
        paint::card(&p, card, 24.0, false);
        let x = card.min.x + pad;
        let top = self.heading(
            &p,
            "WIDGET",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "always on top: drag it to move it, double-click its top to switch views, right-click for its menu",
            "",
        );
        // the window across the card; under it its All view and lock at the left, the strips at the right
        self.switch_row(
            ui,
            x,
            top,
            card.width() - 2.0 * pad,
            "quickRS Widget",
            WHAT,
            on,
            "notewidget",
            "md",
            "",
            700,
        );
        let top = top + md + px(12.0);
        let mut ly = top;
        for (label, hint, key) in [
            (
                "All view",
                "scale, chord, hold and heat strips",
                "note_widget_more",
            ),
            ("Locked", "Ctrl Shift W: clicks go through it", "note_widget_lock"),
        ] {
            self.named = Some(("WIDGET", label));
            let act = format!("toggle:{key}:off");
            let set = st.config.bool(key, false);
            ly += self.switch_row(ui, x, ly, colw, label, hint, set, &act, "md", "", 700) + px(12.0);
        }
        // the drawer's strips
        let x2 = x + colw + gap;
        let mut ry = top;
        for (i, (key, label, hint, dflt)) in STRIPS.into_iter().enumerate() {
            self.named = Some(("WIDGET", label));
            let on = st.config.bool(key, dflt);
            ry += self.switch_row(
                ui,
                x2,
                ry,
                colw,
                label,
                hint,
                on,
                &format!("toggle:{key}{}", if dflt { "" } else { ":off" }),
                "md",
                "",
                700,
            );
            if i < STRIPS.len() - 1 {
                ry += px(12.0);
            }
        }
        ry += px(14.0);
        for line in &note {
            text::draw(
                &p,
                line,
                pos2(x2, ry),
                Align2::LEFT_TOP,
                Style::new(12.0, 500, th.caption),
                None,
            );
            ry += note_step(&ctx);
        }
        // what it's doing, folded
        self.named = Some(("WIDGET", "What it's doing"));
        let fy = top + left_h.max(right_h) + px(10.0);
        let running = lines.iter().filter(|l| l.2).count();
        let (h, open) = self.fold(
            ui,
            x - px(10.0),
            fy,
            card.width() - 2.0 * pad + px(20.0),
            "widget-doing",
            "What it's doing",
            &format!("{running} of {} at work now", lines.len()),
        );
        if open {
            let mut y = fy + h + px(10.0);
            let wd = card.width() - 2.0 * pad;
            for (what, how, running) in lines {
                paint::dot(
                    &p,
                    pos2(x + px(5.0), y + line_h(&ctx, 14.0) / 2.0),
                    4.0,
                    if running { th.accent } else { th.tick },
                );
                text::draw(
                    &p,
                    what,
                    pos2(x + px(20.0), y),
                    Align2::LEFT_TOP,
                    Style::new(14.0, 700, if running { th.text } else { th.text_2 }),
                    None,
                );
                text::draw(
                    &p,
                    &how,
                    pos2(x + px(20.0), y + line_h(&ctx, 14.0) + px(4.0)),
                    Align2::LEFT_TOP,
                    Style::new(12.0, 500, th.caption),
                    Some(wd - px(20.0)),
                );
                y += lh + px(14.0);
            }
        }
        card.max.y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_is_doing_follows_the_settings() {
        let mut cfg = qrs_library::Config::default();
        cfg.set("note_widget", true); // (off by default since P54.6)
        // the drawer starts shut: only the note and the key
        let l = doing(Work::from_config(&cfg), true, true);
        assert_eq!(l.iter().filter(|x| x.2).count(), 1, "{l:?}");
        cfg.set("note_widget_more", true);
        cfg.set("note_widget_heat", true); // (off for a new user, P54.25)
        let l = doing(Work::from_config(&cfg), true, true);
        assert!(l.iter().all(|x| x.2), "{l:?}");
        // CHORD off but HEAT on: the chord listener still runs for HEAT
        cfg.set("note_widget_chords", false);
        assert!(doing(Work::from_config(&cfg), true, false)[1].2);
        cfg.set("note_widget_heat", false);
        let l = doing(Work::from_config(&cfg), true, false);
        assert!(!l[1].2 && !l[2].2 && !l[3].2, "{l:?}");
        assert!(l[2].1.contains("waiting for a song"));
        assert!(l[1].1.contains("hidden"));
        cfg.set("note_widget_more", false);
        assert!(
            doing(Work::from_config(&cfg), true, false)[1]
                .1
                .contains("All view")
        );
        cfg.set("note_widget", false);
        assert_eq!(doing(Work::from_config(&cfg), true, true).len(), 1);
    }
}
