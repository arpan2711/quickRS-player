//! The Timing page (P35.4, D92; replaces the Python app's Practice page, settingsview.py `draw_practice`): where to
//! go when it feels late. Its cards, top to bottom:
//!
//!     Guitar timing      how it's set (learned from your songs, still learning, or by hand), Auto calibrate
//!                        (`timing_cal::decide`, config.json `timing_auto`), and the Guitar latency `input_offset`
//!                        shown as the delay (-input_offset, D132; Ctrl+, shorter / Ctrl+. longer; Bass on a bass):
//!                        set by hand, it turns Auto calibrate off. Below 0 (you play ahead of the chart) a red line
//!                        says so. The click test that measured it went with the calibration plan of 2026-12-17.
//!     REDUCE DELAY       low-latency output (Windows' exclusive mode), the buffer, and the latency chip
//!     › Screen           folded: SCREEN `display_offset`, the picture only (P36.1)
//!     › Chart sync       `av_offset` (, / .), folded: only for a chart whose notes run ahead of its own music
//!
//! Level up after a clean loop, once on the Practice page, is the song's Controls panel's alone (P35.1); so is the
//! count-in since P54.5 (D208; Shift C).

use eframe::egui;
use egui::{Align2, Rect, Ui, pos2, vec2};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle};

use super::{SettingsView, caption_lines, centre_y, fastout, line_h, snap};
use crate::state::AppState;

/// An offset in config.json (seconds) as the page shows it: "+31 ms", "−10 ms", "0 ms".
pub fn ms_label(secs: f64) -> String {
    let ms = (secs * 1000.0).round();
    if ms == 0.0 {
        "0 ms".into()
    } else {
        format!("{ms:+.0} ms").replace('-', "\u{2212}")
    }
}

/// The instrument's delay for `input_offset` (P37.6a, D132): how late your playing reaches quickRS, which is what
/// the scorer takes off, so `input_offset` -18 ms is a delay of "18 ms" (no sign when it's late, the usual way;
/// "−5 ms" for an input that counts later).
pub fn delay_label(input_offset: f64) -> String {
    let ms = (-input_offset * 1000.0).round();
    if ms == 0.0 {
        "0 ms".into()
    } else if ms > 0.0 {
        format!("{ms:.0} ms")
    } else {
        format!("\u{2212}{:.0} ms", -ms)
    }
}

/// Every timing nudge's step (P37.6a, review 3 #5): 5 ms, Shift 1 ms, in the setup, Settings and the player alike.
pub const NUDGE_MS: i32 = 5;

/// The Guitar timing card's words (the calibration plan of 2026-12-17).
pub const LEARNS: &str = "quickRS learns your timing from the songs you play and adjusts it for you.";
pub const MANUAL_NOTE: &str = "Auto calibrate is off because you set the latency yourself.";
pub const LATENCY_CAPTION: &str =
    "Added to what your audio system reports. Set it by hand if you prefer: 5 ms a step (Shift: 1 ms).";
pub const BELOW_ZERO: &str =
    "Below 0 ms means you tend to strike notes ahead of the chart. quickRS accounts for it.";

/// How the Guitar latency is set now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Auto calibrate set it, or the songs played agree it's right.
    Learned,
    /// Auto calibrate is on and still listening.
    Learning,
    /// Set by hand: Auto calibrate is off.
    ByHand,
}

/// The card's status line: Auto calibrate on or off, the latency in use (`io`, s), the songs heard on this setup.
pub fn guitar_status(auto: bool, io: f64, songs: usize) -> (&'static str, Status) {
    if !auto {
        ("Set by hand", Status::ByHand)
    } else if io.abs() >= 0.0005 || songs >= crate::timing_cal::SONGS_TO_AGREE {
        ("Calibrated from songs you have played", Status::Learned)
    } else {
        ("Calibrating as you play", Status::Learning)
    }
}

impl SettingsView {
    pub(super) fn draw_timing(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let gap = px(24.0);
        // the page's title and what it's for
        text::draw(
            &p,
            "Timing",
            pos2(body.min.x, body.min.y + px(2.0)),
            Align2::LEFT_TOP,
            Style::new(22.0, 800, th.text),
            None,
        );
        let mut y = caption_lines(
            &p,
            "If the notes feel late, or your notes all score early or late: start at the top.",
            body.min.x,
            body.min.y + px(34.0),
            body.width(),
            13.0,
            2,
        ) + px(16.0);
        y = self.draw_guitar_timing(ui, st, body, y) + gap;
        y = self.draw_reduce_delay(ui, st, body, y) + gap;
        // the screen's timing, by hand, folded (P54.5; the count-in is the song's Controls' since then, D208)
        let dv = st.config.f64("display_offset", 0.0);
        let (h, open) = self.fold(
            ui,
            body.min.x,
            y,
            body.width(),
            "offsets",
            "Screen (the picture against the sound)",
            &format!(
                "only if the notes look ahead of or behind what you hear  \u{b7}  {}",
                ms_label(dv)
            ),
        );
        if dv.abs() >= 0.0005 {
            Self::changed_dot(&p, pos2(body.max.x - px(18.0), y + snap(h / 2.0)));
        }
        y += h;
        if open {
            let w = body.width().min(px(560.0));
            let r = Rect::from_min_size(pos2(body.min.x, y + px(14.0)), vec2(w, body.height()));
            y = self.draw_screen_card(ui, st, r).unwrap_or(y) + gap;
        } else {
            y += px(12.0);
        }
        // Chart sync, folded: the chart against its own music (not your setup)
        let av = st.config.f64("av_offset", 0.0);
        let (h, open) = self.fold(
            ui,
            body.min.x,
            y,
            body.width(),
            "chartsync",
            "Chart sync (notes against the song)",
            &format!(
                "comma and full stop keys  \u{b7}  only if a chart's notes run ahead of or behind the music itself  \u{b7}  {}",
                ms_label(av)
            ),
        );
        if av.abs() >= 0.0005 {
            Self::changed_dot(&p, pos2(body.max.x - px(18.0), y + snap(h / 2.0)));
        }
        y += h;
        if open {
            y += px(14.0);
            let x = body.min.x + px(42.0);
            let w = (body.width() - px(42.0)).min(px(520.0));
            y += self.stepper(
                ui,
                x,
                y,
                w,
                ("Notes earlier", ",", "ms:av_offset:-5"),
                &ms_label(av),
                ("Notes later", ".", "ms:av_offset:5"),
            );
            y = caption_lines(
                &p,
                &format!(
                    "Moves the chart against the song for every song (5 ms a step). Your playing's timing is {} \
                     latency, at the top.",
                    st.instrument().noun_cap()
                ),
                x,
                y + px(10.0),
                body.max.x - x,
                12.0,
                2,
            );
        }
        y
    }

    /// Guitar timing: how the Guitar latency is set now, Auto calibrate, and the latency itself (Shorter / Longer, 5
    /// ms a step, Shift 1 ms; set by hand it turns Auto calibrate off). Returns the card's bottom.
    pub(super) fn draw_guitar_timing(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect, y: f32) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(22.0);
        let inst = st.instrument();
        let io = st.config.f64("input_offset", 0.0);
        let auto = crate::timing_cal::auto_on(&st.config);
        let route = super::timing_route(st);
        let runs = crate::timing_cal::load_runs(&st.config, &route);
        let (status, status_c) = guitar_status(auto, io, crate::timing_cal::songs_heard(&runs));
        let (x, wd) = (body.min.x + pad, body.width() - 2.0 * pad);
        let cw = wd.min(px(620.0));
        let sst = Style::new(13.0, 500, th.text_2);
        let cst = Style::new(12.0, 500, th.caption);
        let lines = text::wrap(&ctx, LEARNS, sst, cw);
        let manual = text::wrap(&ctx, MANUAL_NOTE, Style::new(12.0, 700, th.warn), cw);
        let caption = text::wrap(&ctx, LATENCY_CAPTION, cst, cw);
        let below = (-io * 1000.0).round() < 0.0;
        let neg = text::wrap(&ctx, BELOW_ZERO, Style::new(12.0, 700, th.miss), cw);
        let sw_h = Self::h_switch("md", false);
        let lh = |n: usize, size: f32| n as f32 * line_h(&ctx, size);
        let h = 2.0 * pad
            + line_h(&ctx, 20.0)
            + px(6.0)
            + line_h(&ctx, 12.0)
            + px(10.0)
            + lh(lines.len(), 13.0)
            + px(10.0)
            + sw_h
            + if auto {
                0.0
            } else {
                px(6.0) + lh(manual.len(), 12.0) + px(8.0) + px(36.0)
            }
            + px(20.0)
            + line_h(&ctx, 15.0)
            + px(4.0)
            + lh(caption.len(), 12.0)
            + px(10.0)
            + px(46.0)
            + if below {
                px(10.0) + lh(neg.len(), 12.0)
            } else {
                0.0
            };
        let card = Rect::from_min_size(pos2(body.min.x, y), vec2(body.width(), h));
        paint::card(&p, card, 24.0, false);
        let mut yy = card.min.y + pad;
        yy = text::draw(
            &p,
            &format!("{} timing", inst.noun_cap()),
            pos2(x, yy),
            Align2::LEFT_TOP,
            Style::new(20.0, 800, th.text),
            Some(wd),
        )
        .max
        .y + px(6.0);
        let colour = match status_c {
            Status::Learned => th.hit,
            Status::Learning => th.late,
            Status::ByHand => th.warn,
        };
        let r = Rect::from_min_size(pos2(x, yy), vec2(cw, line_h(&ctx, 12.0)));
        paint::dot(&p, pos2(x + px(4.0), centre_y(r)), 3.5, colour);
        text::draw(
            &p,
            status,
            pos2(x + px(16.0), centre_y(r)),
            Align2::LEFT_CENTER,
            Style::new(12.0, 700, colour),
            Some(cw - px(16.0)),
        );
        yy = r.max.y + px(10.0);
        for line in &lines {
            yy = text::draw(&p, line, pos2(x, yy), Align2::LEFT_TOP, sst, None)
                .max
                .y;
        }
        yy += px(10.0);
        yy += self.switch_row(
            ui,
            x,
            yy,
            cw,
            "Auto calibrate from my playing",
            "",
            auto,
            "tauto:toggle",
            "md",
            "",
            700,
        );
        if !auto {
            yy += px(6.0);
            for line in &manual {
                yy = text::draw(
                    &p,
                    line,
                    pos2(x, yy),
                    Align2::LEFT_TOP,
                    Style::new(12.0, 700, th.warn),
                    None,
                )
                .max
                .y;
            }
            yy += px(8.0);
            let label = "Let quickRS auto-calibrate";
            let bw = widgets::button_width(&ctx, label, "", 13.0, false);
            self.button(
                ui,
                Rect::from_min_size(pos2(x, yy), vec2(bw, px(36.0))),
                label,
                "",
                "tauto:on",
                ButtonStyle {
                    size: 13.0,
                    r: Some(12.0),
                    ..Default::default()
                },
            );
            yy += px(36.0);
        }
        yy += px(20.0);
        p.hline(x..=x + wd, yy - px(10.0), (1.0, th.divider));
        yy = text::draw(
            &p,
            &format!("{} latency", inst.noun_cap()),
            pos2(x, yy),
            Align2::LEFT_TOP,
            Style::new(15.0, 700, th.text),
            Some(wd),
        )
        .max
        .y + px(4.0);
        for line in &caption {
            yy = text::draw(&p, line, pos2(x, yy), Align2::LEFT_TOP, cst, None)
                .max
                .y;
        }
        yy += px(10.0);
        yy += self.stepper(
            ui,
            x,
            yy,
            wd.min(px(520.0)),
            ("Shorter", "Ctrl+,", "ms:input_offset:5"),
            &delay_label(io),
            ("Longer", "Ctrl+.", "ms:input_offset:-5"),
        );
        if below {
            yy += px(10.0);
            for line in &neg {
                yy = text::draw(
                    &p,
                    line,
                    pos2(x, yy),
                    Align2::LEFT_TOP,
                    Style::new(12.0, 700, th.miss),
                    None,
                )
                .max
                .y;
            }
        }
        let _ = yy;
        card.max.y
    }

    /// SCREEN: `display_offset` (P36.1), the left of a pair with the delay: Earlier / the value / Later (5 ms a
    /// step); it moves only the picture, never the scoring. Returns its card's bottom.
    pub(super) fn draw_screen_card(&mut self, ui: &mut Ui, st: &mut AppState, rect: Rect) -> Option<f32> {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(22.0);
        let hh = Self::h_heading(&ctx);
        let v = st.config.f64("display_offset", 0.0);
        let card = Rect::from_min_size(
            rect.min,
            vec2(
                rect.width(),
                2.0 * pad + hh + px(18.0) + px(46.0) + px(14.0) + line_h(&ctx, 12.0),
            ),
        );
        paint::card(&p, card, 24.0, false);
        let (x, wd) = (card.min.x + pad, card.width() - 2.0 * pad);
        let mut y = self.heading(&p, "SCREEN", x, card.min.y + pad, None, "", "");
        if v.abs() >= 0.0005 {
            let r = text::caps(
                &p,
                "SCREEN",
                pos2(x, card.min.y + pad),
                12.0,
                th.caption,
                Align2::LEFT_TOP,
                None,
            );
            Self::changed_dot(&p, pos2(r.max.x + px(10.0), centre_y(r)));
        }
        text::draw(
            &p,
            "if the notes look ahead of or behind what you hear",
            pos2(x, y - px(4.0)),
            Align2::LEFT_TOP,
            Style::new(12.0, 500, th.caption),
            Some(wd),
        );
        y += px(18.0);
        let h = self.stepper(
            ui,
            x,
            y,
            wd,
            ("Earlier", "", "ms:display_offset:-5"),
            &ms_label(v),
            ("Later", "", "ms:display_offset:5"),
        );
        caption_lines(
            &p,
            "Only the picture: + draws the notes further on, for a screen that lags.",
            x,
            y + h + px(14.0),
            wd,
            12.0,
            1,
        );
        Some(card.max.y)
    }

    /// REDUCE DELAY: Low-latency output (highlighted: a TURBO badge, a tinted plate), the buffer, the latency chip
    /// (`fastout.rs`, P41.4). Returns the card's bottom.
    fn draw_reduce_delay(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect, y: f32) -> f32 {
        let shown = fastout::Shown::of(st);
        let (card, act) = fastout::draw(ui, body.min.x, y, body.width(), &shown, "set");
        if let Some(a) = act {
            self.acts.push(a.action());
        }
        card.max.y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_read_in_ms() {
        assert_eq!(ms_label(0.0), "0 ms");
        assert_eq!(ms_label(0.031), "+31 ms");
        assert_eq!(ms_label(-0.01), "\u{2212}10 ms");
        assert_eq!(ms_label(0.0002), "0 ms");
    }

    #[test]
    fn the_status_says_how_the_latency_is_set() {
        assert_eq!(guitar_status(true, 0.0, 0).1, Status::Learning);
        assert_eq!(guitar_status(true, 0.0, 1).1, Status::Learning);
        assert_eq!(guitar_status(true, 0.0, 2).1, Status::Learned);
        assert_eq!(guitar_status(true, -0.034, 1).1, Status::Learned);
        assert_eq!(guitar_status(false, -0.034, 3), ("Set by hand", Status::ByHand));
        assert!(!LEARNS.to_lowercase().contains("tune"));
        assert!(BELOW_ZERO.starts_with("Below 0 ms"));
    }

    /// P37.6a (D132): the delay is how late your playing reaches quickRS, the opposite of `input_offset`.
    #[test]
    fn the_delay_reads_as_lateness() {
        assert_eq!(delay_label(-0.018), "18 ms");
        assert_eq!(delay_label(0.0), "0 ms");
        assert_eq!(delay_label(0.005), "\u{2212}5 ms");
        assert_eq!(NUDGE_MS, 5);
    }
}
