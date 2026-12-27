//! The Timing page (P35.4, D92; replaces the Python app's Practice page, settingsview.py `draw_practice`): where to
//! go when it feels late. Its cards, top to bottom:
//!
//!     Guitar timing      how it's set (learned from your songs, still learning, or by hand), Auto calibrate
//!                        (`timing_cal::decide`, config.json `timing_auto`), and the Guitar latency `input_offset`
//!                        shown as the delay (-input_offset, D132; Ctrl+, shorter / Ctrl+. longer; Bass on a bass):
//!                        set by hand, it turns Auto calibrate off. Below 0 (you play ahead of the chart) a red line
//!                        says so. The click test that measured it went with the calibration plan of 2026-12-17.
//!     Screen | REDUCE DELAY   side by side (one under the other when narrow): Screen lines the picture up with
//!                        the sound (`screen_sync.rs`: a light flashes with a click, a slider moves it, Use this keeps
//!                        it as `display_offset`, the picture only, P36.1); REDUCE DELAY is low-latency output
//!                        (Windows' exclusive mode; the switch on Windows only), the buffer, and the latency chip
//!     › Chart sync       per song (userdata.json `song_audio` `sync_ms`, set in the player with , and .), folded:
//!                        how to fix a song charted out of step with its own music, and how many songs are moved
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

/// The Chart sync fold's words: it's per song, set in the player, and never your latency.
pub const CHART_SYNC: &str = "Some custom songs are charted a little out of step with their own music. While that \
     song plays, press , to move its notes earlier or . to move them later (5 ms a press; Shift: 1 ms). quickRS \
     remembers it for that song only, and it doesn't change your Guitar latency.";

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
    "Right notes marked late? Longer. Marked early? Shorter. 5 ms a press (Shift: 1 ms).";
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

/// The card's status line: Auto calibrate on or off, the latency in use (`io`, s) and whether it was set by hand,
/// the songs heard on this setup.
pub fn guitar_status(auto: bool, by_hand: bool, io: f64, songs: usize) -> (&'static str, Status) {
    if !auto {
        ("Set by hand", Status::ByHand)
    } else if by_hand {
        // (on again, but the number is still yours: P61 M3)
        ("Set by hand so far: calibrating as you play", Status::Learning)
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
            "Where to go when timing feels off. Delay is like standing further from your amp: 10 ms is about 11 feet.",
            body.min.x,
            body.min.y + px(34.0),
            body.width(),
            13.0,
            2,
        ) + px(16.0);
        y = self.draw_guitar_timing(ui, st, body, y) + gap;
        // Screen and Reduce delay side by side (the Screen tool the wider), one under the other when narrow
        let rw = snap((body.width() * 0.4).max(px(380.0)));
        if body.width() - rw - gap >= px(460.0) {
            let at = self.rows.len();
            let (bottom, card) = self.draw_reduce_delay(ui, st, body.max.x - rw, y, rw);
            let delay = self.rows.split_off(at);
            let left = Rect::from_min_size(pos2(body.min.x, y), vec2(body.width() - rw - gap, card));
            y = self.draw_screen_card(ui, st, left).max(bottom) + gap;
            // (the cursor goes left card first, though the right one is drawn first for its height)
            self.rows.extend(delay);
        } else {
            y = self.draw_screen_card(
                ui,
                st,
                Rect::from_min_size(pos2(body.min.x, y), vec2(body.width(), 0.0)),
            ) + gap;
            y = self.draw_reduce_delay(ui, st, body.min.x, y, body.width()).0 + gap;
        }
        // Chart sync, folded: per song (userdata.json `song_audio` `sync_ms`), set in the player with , and .
        let synced = st.userdata.song_audio.values().filter(|a| a.sync_ms != 0).count();
        let (h, open) = self.fold(
            ui,
            body.min.x,
            y,
            body.width(),
            "chartsync",
            "Chart sync (per song)",
            &format!(
                "for a song whose notes are out of step with its own music  \u{b7}  {}",
                match synced {
                    0 => "no songs moved".to_string(),
                    1 => "1 song moved".to_string(),
                    n => format!("{n} songs moved"),
                }
            ),
        );
        if synced > 0 {
            Self::changed_dot(&p, pos2(body.max.x - px(18.0), y + snap(h / 2.0)));
        }
        y += h;
        if open {
            y += px(14.0);
            let x = body.min.x + px(42.0);
            y = caption_lines(&p, CHART_SYNC, x, y, body.max.x - x, 13.0, 4);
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
        let by_hand = st.config.bool(crate::timing_cal::BY_HAND_KEY, false);
        let (status, status_c) = guitar_status(auto, by_hand, io, crate::timing_cal::songs_heard(&runs));
        let (x, wd) = (body.min.x + pad, body.width() - 2.0 * pad);
        let cw = wd.min(px(620.0));
        let sst = Style::new(13.0, 500, th.text_2);
        let cst = Style::new(12.0, 500, th.caption);
        // (not while it's off: it learns nothing then; the note under it says why)
        let lines = if auto {
            text::wrap(&ctx, LEARNS, sst, cw)
        } else {
            Vec::new()
        };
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
        // (the switch at the card's right inset, as every other one is: R1 M20)
        yy += self.switch_row(
            ui,
            x,
            yy,
            wd,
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

    /// Screen (`screen_sync.rs`): line the picture up with the sound. A light flashes with a click (Start / Stop), a
    /// slider moves the flash earlier or later, Use this keeps it as `display_offset`; a TV's Game Mode tip under it.
    /// `rect`: where it goes, its height the least it takes (to match the card beside it). Returns its bottom.
    pub(super) fn draw_screen_card(&mut self, ui: &mut Ui, st: &mut AppState, rect: Rect) -> f32 {
        use super::screen_sync as ss;
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(22.0);
        let saved = st.config.f64("display_offset", 0.0);
        let pick = self.screen_pick.unwrap_or(-saved * 1000.0);
        let running = self.screen_sync.is_some();
        let (x, wd) = (rect.min.x + pad, rect.width() - 2.0 * pad);
        let sst = Style::new(13.0, 500, th.text_2);
        let cst = Style::new(12.0, 500, th.caption);
        let intro = text::wrap(&ctx, ss::INTRO, sst, wd);
        let tip = text::wrap(&ctx, ss::TV_TIP, cst, wd);
        let light = px(96.0);
        let slider_h = line_h(&ctx, 15.0) + px(16.0) + px(12.0) + px(14.0);
        let right_h = px(40.0) + px(14.0) + slider_h + px(4.0) + line_h(&ctx, 12.0);
        let body_h = line_h(&ctx, 20.0)
            + px(8.0)
            + intro.len() as f32 * line_h(&ctx, 13.0)
            + px(16.0)
            + light.max(right_h)
            + px(16.0)
            + px(40.0)
            + px(14.0)
            + tip.len() as f32 * line_h(&ctx, 12.0);
        let card = Rect::from_min_size(
            rect.min,
            vec2(rect.width(), (2.0 * pad + body_h).max(rect.height())),
        );
        paint::card(&p, card, 24.0, false);
        let mut y = card.min.y + pad;
        let tr = text::draw(
            &p,
            "Screen",
            pos2(x, y),
            Align2::LEFT_TOP,
            Style::new(20.0, 800, th.text),
            None,
        );
        if saved.abs() >= 0.0005 {
            Self::changed_dot(&p, pos2(tr.max.x + px(12.0), centre_y(tr)));
        }
        y = tr.max.y + px(8.0);
        for line in &intro {
            y = text::draw(&p, line, pos2(x, y), Align2::LEFT_TOP, sst, None)
                .max
                .y;
        }
        y += px(16.0);
        // the light: lit with each click (shifted by the slider) while the click plays
        let lit = self.screen_sync.as_ref().is_some_and(|s| s.lit(pick));
        let c = pos2(x + light / 2.0, y + light.max(right_h) / 2.0);
        p.circle_filled(c, light / 2.0, th.base);
        p.circle_stroke(c, light / 2.0, egui::Stroke::new(px(2.0), th.line));
        p.circle_filled(c, light / 2.0 - px(14.0), if lit { th.accent } else { th.unlit });
        if running {
            ctx.request_repaint();
        }
        let rx = x + light + px(24.0);
        let rwd = (x + wd - rx).max(px(160.0));
        let label = if running { "Stop" } else { "Start" };
        let bw = widgets::button_width(&ctx, label, "", 15.0, false).max(px(120.0));
        self.button(
            ui,
            Rect::from_min_size(pos2(rx, y), vec2(bw, px(40.0))),
            label,
            "",
            "screen:toggle",
            ButtonStyle {
                size: 15.0,
                r: Some(14.0),
                primary: !running,
                ..Default::default()
            },
        );
        let sy = y + px(40.0) + px(14.0);
        let used = self.slider_row(
            ui,
            rx,
            sy,
            rwd,
            "Picture",
            &ss::pick_words(pick),
            ss::u_of(pick),
            "screen",
            "",
        );
        let ly = sy + used + px(4.0);
        text::draw(&p, "Earlier", pos2(rx, ly), Align2::LEFT_TOP, cst, None);
        text::draw(&p, "Later", pos2(rx + rwd, ly), Align2::RIGHT_TOP, cst, None);
        y += light.max(right_h) + px(16.0);
        p.hline(x..=x + wd, y - px(8.0), (1.0, th.divider));
        let changed = (pick + saved * 1000.0).abs() >= 0.5;
        let ulabel = "Use this";
        let uw = widgets::button_width(&ctx, ulabel, "", 14.0, false).max(px(110.0));
        self.button(
            ui,
            Rect::from_min_size(pos2(x, y), vec2(uw, px(40.0))),
            ulabel,
            "",
            "screen:use",
            ButtonStyle {
                size: 14.0,
                r: Some(12.0),
                accent: changed,
                ..Default::default()
            },
        );
        text::draw(
            &p,
            &ss::saved_words(saved),
            pos2(x + uw + px(14.0), y + px(20.0)),
            Align2::LEFT_CENTER,
            Style::new(13.0, 500, th.text_2),
            Some(wd - uw - px(14.0)),
        );
        y += px(40.0) + px(14.0);
        for line in &tip {
            y = text::draw(&p, line, pos2(x, y), Align2::LEFT_TOP, cst, None)
                .max
                .y;
        }
        card.max.y
    }

    /// The Screen tool's keys: Start / Stop, Use this.
    pub(super) fn screen_act(
        &mut self,
        st: &mut AppState,
        player: Option<&mut crate::player::PlayerView>,
        arg: &str,
    ) {
        match arg {
            "toggle" if self.screen_sync.is_some() => self.screen_sync = None,
            "toggle" => match (&st.audio, st.audio_mode) {
                (Some(a), m) if m != crate::state::AudioMode::Silent => {
                    self.screen_sync = Some(super::screen_sync::Sync::start(a.engine.clone()));
                }
                _ => self.say("No sound device: the Screen tool needs the click"),
            },
            "use" => {
                let pick = self
                    .screen_pick
                    .unwrap_or(-st.config.f64("display_offset", 0.0) * 1000.0);
                let was = st.config.f64("display_offset", 0.0);
                st.config.set("display_offset", -pick / 1000.0);
                if (was + pick / 1000.0).abs() >= 0.0005 {
                    // the picture moved: you may strike differently now, so Auto calibrate learns afresh
                    crate::timing_cal::clear_runs(&mut st.config);
                    st.config.set(crate::timing_cal::WAIT_KEY, false);
                }
                self.say(format!(
                    "Screen: picture {}",
                    super::screen_sync::pick_words(pick)
                ));
                self.changed(st, player);
            }
            _ => {}
        }
    }

    /// REDUCE DELAY: Low-latency output (highlighted: a TURBO badge, a tinted plate), the buffer, the latency chip
    /// (`fastout.rs`, P41.4). Returns the card's bottom.
    /// Returns the card's bottom and height.
    fn draw_reduce_delay(&mut self, ui: &mut Ui, st: &mut AppState, x: f32, y: f32, w: f32) -> (f32, f32) {
        let shown = fastout::Shown::of(st);
        let l = fastout::layout(ui.ctx(), x, y, w, &shown);
        if shown.switch {
            let ctl = super::cursor::Ctl::Switch {
                act: fastout::Act::Toggle.action(),
                on: shown.on,
            };
            self.row("exclusive", l.plate, px(14.0), ctl);
        }
        let acts = fastout::BUFFERS
            .iter()
            .map(|b| fastout::Act::Buffer(b.1).action())
            .collect();
        let sel = fastout::BUFFERS.iter().position(|b| b.1 == shown.buffer);
        self.choice("buffer", l.seg, sel, acts);
        let (card, act) = fastout::draw(ui, x, y, w, &shown, "set");
        if let Some(a) = act {
            self.acts.push(a.action());
        }
        (card.max.y, card.height())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_says_how_the_latency_is_set() {
        assert_eq!(guitar_status(true, false, 0.0, 0).1, Status::Learning);
        assert_eq!(guitar_status(true, false, 0.0, 1).1, Status::Learning);
        assert_eq!(guitar_status(true, false, 0.0, 2).1, Status::Learned);
        assert_eq!(guitar_status(true, false, -0.034, 1).1, Status::Learned);
        assert_eq!(
            guitar_status(false, true, -0.034, 3),
            ("Set by hand", Status::ByHand)
        );
        // (M3: set by hand and Auto turned on again isn't "calibrated from songs")
        let (words, s) = guitar_status(true, true, -0.034, 3);
        assert_eq!(s, Status::Learning);
        assert!(words.starts_with("Set by hand"), "{words}");
        assert!(!LEARNS.to_lowercase().contains("tune"));
        assert!(BELOW_ZERO.starts_with("Below 0 ms"));
    }

    fn texts(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            egui::Shape::Text(t) if !t.galley.job.text.trim().is_empty() => {
                out.push(t.galley.job.text.clone())
            }
            _ => {}
        }
    }

    /// The page drawn headless, `w` wide: the texts it shows.
    fn page(st: &mut AppState, ctx: &egui::Context, w: f32) -> Vec<String> {
        let mut v = SettingsView::new("timing");
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(w, 3000.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let body = Rect::from_min_size(pos2(20.0, 20.0), vec2(w - 40.0, 2900.0));
            v.draw_timing(ui, st, body);
        });
        out.textures_delta.clear();
        let mut ts = Vec::new();
        for cs in &out.shapes {
            texts(&cs.shape, &mut ts);
        }
        ts
    }

    /// The calibration plan of 2026-12-17: Guitar timing on top (no click test), Screen's line-up tool beside
    /// Reduce delay, wide or narrow; the red line below 0 ms and the by-hand note only when they apply.
    #[test]
    fn the_page_shows_guitar_timing_and_the_screen_tool() {
        let ctx = egui::Context::default();
        text::install(&ctx);
        let dir = std::env::temp_dir().join(format!("qrs-timing-page-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = AppState::for_test(&ctx, dir.clone(), Default::default());
        for w in [1400.0, 820.0] {
            let ts = page(&mut st, &ctx, w);
            for want in [
                "Guitar timing",
                "Calibrating as you play",
                LEARNS,
                "Auto calibrate from my playing",
                "Guitar latency",
                "0 ms",
                "Screen",
                "Start",
                "Use this",
                "Picture",
                "in step with the sound",
                fastout::HEADING,
            ] {
                assert!(ts.iter().any(|t| t.contains(want)), "{want} at {w}: {ts:?}");
            }
            for gone in [
                "Calibrate timing",
                "CALIBRATE TIMING",
                MANUAL_NOTE,
                "Below 0 ms",
                "Tune",
            ] {
                assert!(!ts.iter().any(|t| t.contains(gone)), "{gone} at {w}: {ts:?}");
            }
            assert!(
                !ts.iter().any(|t| t.contains('\u{2026}')),
                "nothing cut short at {w}: {ts:?}"
            );
        }
        // set by hand, ahead of the chart: the by-hand note, its way back, and the red line
        st.config.set("input_offset", 0.010);
        st.config.set(crate::timing_cal::AUTO_KEY, false);
        let ts = page(&mut st, &ctx, 1400.0);
        for want in ["Set by hand", "Let quickRS auto-calibrate", "\u{2212}10 ms"] {
            assert!(ts.iter().any(|t| t.contains(want)), "{want}: {ts:?}");
        }
        assert!(
            ts.concat().contains("Below 0 ms means you tend to strike notes"),
            "{ts:?}"
        );
        assert!(
            ts.concat().contains("Auto calibrate is off because you set"),
            "{ts:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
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
