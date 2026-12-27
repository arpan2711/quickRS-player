//! The guided setup's Output step's BALANCE (P36.5; moved out of the timing tool, `timing_tool.rs`, when that went
//! with the calibration plan of 2026-12-17): the song's volume against the guitar's, with drums to play
//! along to.

use std::sync::Arc;

use eframe::egui;
use egui::{Rect, Ui, pos2, vec2};
use qrs_audio::Engine;
use qrs_audio::beat::{BeatKind, BeatParams};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle};

use super::{SettingsView, line_h};
use crate::state::AppState;

/// Drums playing to balance the guitar against (the song's level is the song volume).
pub(super) struct Band(Arc<Engine>);

impl Band {
    fn start(engine: Arc<Engine>) -> Band {
        engine.beat_play(BeatParams {
            kind: BeatKind::Drums,
            bpm: 100.0,
            volume: 0.9,
        });
        Band(engine)
    }
}

impl Drop for Band {
    fn drop(&mut self) {
        self.0.beat_stop();
    }
}

impl SettingsView {
    /// `band:toggle`: the drums on or off.
    pub(super) fn band_act(&mut self, st: &AppState) {
        let engine = st.audio.as_ref().map(|a| a.engine.clone());
        let Some(g) = self.setup.as_mut() else { return };
        if g.band.is_some() {
            g.band = None;
        } else if let Some(e) = engine.filter(|_| !g.staged) {
            g.band = Some(Band::start(e));
        }
    }

    /// The height `draw_balance` takes.
    pub(super) fn h_balance(ctx: &egui::Context) -> f32 {
        px(24.0)
            + Self::h_heading(ctx)
            + line_h(ctx, 15.0)
            + px(16.0)
            + px(12.0)
            + px(14.0)
            + px(10.0)
            + 2.0 * line_h(ctx, 13.0)
    }

    /// BALANCE, under Hearing your guitar (from `y`, `w` wide): the song's volume against the guitar's, with drums
    /// to play along to. Returns its bottom.
    pub(super) fn draw_balance(&mut self, ui: &Ui, st: &AppState, x: f32, y: f32, w: f32) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let y = y + px(24.0);
        p.hline(x..=x + w, y - px(12.0), (1.0, th.divider));
        let playing = self.setup.as_ref().is_some_and(|g| g.band.is_some());
        let label = if playing { "Stop drums" } else { "Play drums" };
        let bw = widgets::button_width(&ctx, label, "D", 13.0, false).max(px(130.0));
        let yy = self.heading(&p, "BALANCE", x, y, None, "", "");
        self.button(
            ui,
            Rect::from_min_size(pos2(x + w - bw, y - px(6.0)), vec2(bw, px(32.0))),
            label,
            "D",
            "band:toggle",
            ButtonStyle {
                size: 13.0,
                r: Some(11.0),
                ..Default::default()
            },
        );
        let vol = st
            .audio
            .as_ref()
            .map(|a| a.engine.song_gain())
            .unwrap_or(st.config.f64("volume", 0.8) as f32);
        let sh = self.slider_row(
            ui,
            x,
            yy + px(4.0),
            w,
            "Song volume",
            &format!("{}%", (vol * 100.0).round() as i64),
            vol,
            "vol",
            "9 0",
        );
        super::caption_lines(
            &p,
            // (two lines at 980 with larger text, whole: the warning was cut before its figure, D1088)
            "Can't hear yourself? Turn the Song down first.",
            x,
            yy + px(4.0) + sh + px(10.0),
            w,
            13.0,
            2,
        )
    }
}
