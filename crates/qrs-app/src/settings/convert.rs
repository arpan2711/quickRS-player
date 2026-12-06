//! Settings › Library's CONVERT TO FEEDPAKS (P54.31, D500): the converter that was `quickRS Converter.exe`, as a
//! card folded under the keys. From (the library's folders with .psarc songs, or one chosen), To (next to RS's dlc
//! folder, or chosen; saved), Convert / Stop, how far it is and how it ended, the failures. The job itself is
//! `crate::convert`, held by the state so it carries on with Settings closed; the first run's songs page starts the
//! same job (`setup.rs`).

use std::path::PathBuf;

use eframe::egui;
use egui::{Align2, Rect, Ui, pos2, vec2};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle};

use super::{SettingsView, centre_y, line_h, snap};
use crate::convert::{self, Shown};
use crate::state::AppState;

/// What converting does, in plain words (the card and the first run say it alike).
pub const WHAT: &str = "Makes a feedpak of every .psarc song: an open file that plays without RS's keys from then \
                        on (the keys are needed this once). Your .psarc files are only read, never changed, and songs \
                        already converted are skipped (ones from an older converter are made again).";

impl SettingsView {
    /// The fold, and the card under it while it's open (open by itself once a conversion has started).
    pub(super) fn draw_convert_fold(
        &mut self,
        ui: &mut Ui,
        st: &mut AppState,
        x: f32,
        y: f32,
        body: Rect,
    ) -> f32 {
        let w = snap(body.width().min(760.0));
        if std::mem::take(&mut st.convert.announce) {
            self.folds.open("convert");
        }
        let (h, open) = self.fold(
            ui,
            x,
            y,
            w,
            "convert",
            "Convert songs to feedpaks",
            "psarc songs as open files that play without keys",
        );
        self.anchor("convert", y, body);
        if !open {
            return y + h;
        }
        self.draw_convert(
            ui,
            st,
            Rect::from_min_size(pos2(x, y + h + px(12.0)), body.size()),
        )
    }

    /// CONVERT TO FEEDPAKS: what it does, From, To, Convert / Stop and how it's going.
    fn draw_convert(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(22.0);
        let hh = Self::h_heading(&ctx);
        let wd_all = snap(body.width().min(760.0));
        let wd = wd_all - 2.0 * pad;
        let l13 = line_h(&ctx, 13.0);
        let l12 = line_h(&ctx, 12.0);
        let from = st.convert.sources(&st.dirs, &st.songs);
        let to = st.convert.target(st.convert_saved_to(), &from);
        let (n, bytes) = convert::psarc_songs(&from, &st.songs);
        let shown = st.convert.shown();
        let running = matches!(shown, Shown::Running(..));
        let status = convert::status(&shown);
        let (frac, failures) = match &shown {
            Shown::Running(pr) => (
                (pr.total > 0).then(|| pr.done as f32 / pr.total as f32),
                pr.failures.clone(),
            ),
            Shown::Done(r) => (
                (r.error.is_none()).then(|| {
                    if r.progress.total > 0 {
                        r.progress.done as f32 / r.progress.total as f32
                    } else {
                        1.0
                    }
                }),
                r.progress.failures.clone(),
            ),
            Shown::Idle => (None, Vec::new()),
        };
        let last = match &shown {
            Shown::Running(pr) => pr.last.clone(),
            _ => String::new(),
        };
        let done_to = match &shown {
            Shown::Done(r)
                if r.error.is_none() && r.progress.made + r.progress.updated + r.progress.skipped > 0 =>
            {
                Some(r.to.clone())
            }
            _ => None,
        };
        drop(shown);
        let ready = convert::check(&st.keys, &from, to.as_deref().unwrap_or(std::path::Path::new("")));
        let cs = Style::new(13.0, 500, th.text_2);
        let what = text::wrap(&ctx, WHAT, cs, wd);
        let cost = text::wrap(&ctx, convert::COST, cs, wd);
        let fails_shown = failures.len().min(3);
        let extra_fail = usize::from(failures.len() > 3);
        let row_h = l13 + px(6.0) + px(52.0) + px(14.0);
        let card_h = pad
            + hh
            + (what.len() + cost.len()) as f32 * (l13 + px(2.0))
            + px(6.0)
            + px(18.0)
            + 2.0 * row_h
            + px(4.0)
            + px(46.0)
            + px(14.0)
            + px(8.0)
            + px(12.0)
            + l12
            + (fails_shown + extra_fail) as f32 * (l12 + px(4.0))
            + pad;
        let card = Rect::from_min_size(body.min, vec2(wd_all, card_h));
        paint::card(&p, card, 24.0, false);
        let x = card.min.x + pad;
        let note = if n > 0 {
            format!(
                "{n} .psarc song{}  \u{b7}  {}",
                if n == 1 { "" } else { "s" },
                convert::size_words(bytes)
            )
        } else {
            String::new()
        };
        let mut y = self.heading(
            &p,
            "CONVERT TO FEEDPAKS",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            &note,
            "",
        );
        for (k, l) in what.iter().chain(cost.iter()).enumerate() {
            if k == what.len() {
                y += px(6.0);
            }
            text::draw(&p, l, pos2(x, y), Align2::LEFT_TOP, cs, None);
            y += l13 + px(2.0);
        }
        if cost.is_empty() || what.is_empty() {
            y += px(6.0);
        }
        y += px(18.0);
        // From and To: a sunk box with the folder, and its buttons at the right
        let bs = ButtonStyle {
            size: 12.0,
            r: Some(10.0),
            enabled: !running,
            ..Default::default()
        };
        let from_chosen = st.convert.from.is_some();
        let to_line = to.as_ref().map(|d| d.display().to_string()).unwrap_or_default();
        let found_by_itself = to
            .as_ref()
            .is_some_and(|d| st.dirs.iter().any(|x| d.starts_with(x)) || next_to_dlc(d));
        let rows: [(&str, String, &str, Vec<(&str, &str, bool)>); 2] = [
            (
                "From",
                if from.is_empty() {
                    "No folder with .psarc songs yet".into()
                } else {
                    convert::folders_words(&from)
                },
                if from_chosen {
                    "chosen by you"
                } else {
                    "your library's folders with .psarc songs"
                },
                vec![
                    ("Choose\u{2026}", "convert:from", true),
                    ("Default", "convert:fromdefault", from_chosen),
                ],
            ),
            (
                "To",
                if to_line.is_empty() {
                    "Choose where the feedpaks go".into()
                } else {
                    to_line.clone()
                },
                if found_by_itself {
                    "read by the library already"
                } else {
                    "added to your song folders when it's done"
                },
                vec![
                    ("Change\u{2026}", "convert:to", true),
                    ("Open", "convert:open", to.as_ref().is_some_and(|d| d.is_dir())),
                ],
            ),
        ];
        for (label, path, sub, buttons) in rows {
            text::draw(
                &p,
                label,
                pos2(x, y),
                Align2::LEFT_TOP,
                Style::new(13.0, 700, th.text),
                None,
            );
            y += l13 + px(6.0);
            let bx = Rect::from_min_size(pos2(x, y), vec2(wd, px(52.0)));
            paint::display(&p, bx, Some(14.0), 4.0);
            let mut right = bx.max.x - px(10.0);
            for (b, act, enabled) in buttons.into_iter().rev() {
                let w = widgets::button_width(&ctx, b, "", 12.0, false);
                let r = Rect::from_min_size(pos2(right - w, centre_y(bx) - px(15.0)), vec2(w, px(30.0)));
                right = r.min.x - px(8.0);
                // (Open works while it runs: to watch them arrive)
                let style = ButtonStyle {
                    enabled: enabled && (bs.enabled || act == "convert:open"),
                    ..bs
                };
                self.button(ui, r, b, "", act, style);
            }
            let tw = right - px(4.0) - (bx.min.x + px(14.0));
            text::draw(
                &p,
                &path,
                pos2(bx.min.x + px(14.0), centre_y(bx) - px(8.0)),
                Align2::LEFT_CENTER,
                Style::new(13.0, 600, th.text),
                Some(tw),
            );
            text::draw(
                &p,
                sub,
                pos2(bx.min.x + px(14.0), centre_y(bx) + px(10.0)),
                Align2::LEFT_CENTER,
                Style::new(11.0, 500, th.caption),
                Some(tw),
            );
            y = bx.max.y + px(14.0);
        }
        y += px(4.0);
        // Convert (Stop while it runs), and the line beside it: how far, how it ended, or what's missing
        let label = if running { "Stop" } else { "Convert" };
        let bw = widgets::button_width(&ctx, "Convert", "", 14.0, false).max(px(130.0));
        let go = Rect::from_min_size(pos2(x, y), vec2(bw, px(46.0)));
        self.button(
            ui,
            go,
            label,
            "",
            if running { "convert:stop" } else { "convert:start" },
            ButtonStyle {
                size: 14.0,
                r: Some(14.0),
                primary: !running && ready.is_ok(),
                enabled: running || ready.is_ok(),
                ..Default::default()
            },
        );
        let sx = go.max.x + px(16.0);
        let (line, ok) = match (&status, &ready) {
            (Some(s), _) => s.clone(),
            (None, Err(e)) => (e.clone(), false),
            (None, Ok(())) => (
                format!(
                    "Ready{}",
                    if n > 0 {
                        format!(": {}", crate::home::songs(n))
                    } else {
                        String::new()
                    }
                ),
                true,
            ),
        };
        let col = if !ok {
            if status.is_some() { th.miss } else { th.caption }
        } else if done_to.is_some() {
            th.hit
        } else {
            th.text
        };
        let sub = if running && !last.is_empty() {
            last
        } else if let Some(d) = &done_to {
            format!("In your library now  \u{b7}  {}", d.display())
        } else {
            String::new()
        };
        let sw = x + wd - sx;
        if sub.is_empty() {
            text::draw(
                &p,
                &line,
                pos2(sx, centre_y(go)),
                Align2::LEFT_CENTER,
                Style::new(14.0, 700, col),
                Some(sw),
            );
        } else {
            text::draw(
                &p,
                &line,
                pos2(sx, centre_y(go) - px(9.0)),
                Align2::LEFT_CENTER,
                Style::new(14.0, 700, col),
                Some(sw),
            );
            text::draw(
                &p,
                &sub,
                pos2(sx, centre_y(go) + px(11.0)),
                Align2::LEFT_CENTER,
                Style::new(12.0, 500, th.caption),
                Some(sw),
            );
        }
        y = go.max.y + px(14.0);
        // the bar (empty until it starts)
        let bar = Rect::from_min_size(pos2(x, y), vec2(wd, px(8.0)));
        paint::inset(&p, bar, Some(4.0), 2.0, paint::Fill::Base);
        if let Some(f) = frac.filter(|f| *f > 0.0) {
            let fill = Rect::from_min_size(
                bar.min,
                vec2((bar.width() * f.min(1.0)).max(px(8.0)), bar.height()),
            );
            paint::pill(&p, fill, th.accent);
        }
        y = bar.max.y + px(12.0);
        // the failures (the first three, and how many more)
        let fs = Style::new(12.0, 500, th.miss);
        if failures.is_empty() {
            text::draw(
                &p,
                "Run it again after adding songs: only new ones are converted.",
                pos2(x, y),
                Align2::LEFT_TOP,
                Style::new(12.0, 500, th.caption),
                Some(wd),
            );
        } else {
            text::draw(
                &p,
                "Not converted:",
                pos2(x, y),
                Align2::LEFT_TOP,
                Style::new(12.0, 700, th.text_2),
                Some(wd),
            );
        }
        y += l12;
        for (name, why) in failures.iter().take(3) {
            y += px(4.0);
            text::draw(
                &p,
                &format!("{name}: {why}"),
                pos2(x, y),
                Align2::LEFT_TOP,
                fs,
                Some(wd),
            );
            y += l12;
        }
        if failures.len() > 3 {
            y += px(4.0);
            text::draw(
                &p,
                &format!("and {} more (quickRS's log has them all)", failures.len() - 3),
                pos2(x, y),
                Align2::LEFT_TOP,
                fs,
                Some(wd),
            );
        }
        card.max.y
    }

    /// The converter's buttons.
    pub(super) fn convert_act(&mut self, st: &mut AppState, arg: &str) {
        match arg {
            "start" => match st.convert_songs() {
                Ok(to) => self.say(format!("Converting into {}", to.display())),
                Err(e) => self.say(e),
            },
            "stop" => {
                st.convert.stop();
                self.say("Stopping after the songs being converted now");
            }
            "from" => {
                let now = st.convert.sources(&st.dirs, &st.songs);
                if let Some(d) = crate::dialogs::pick_folder_titled(
                    "The folder with your .psarc songs",
                    now.first().map(|p| p.as_path()),
                ) {
                    st.convert.from = Some(vec![d]);
                } else if crate::dialogs::unavailable() {
                    self.say(crate::dialogs::NO_PICKER);
                }
            }
            "fromdefault" => st.convert.from = None,
            "to" => {
                let from = st.convert.sources(&st.dirs, &st.songs);
                let now = st.convert.target(st.convert_saved_to(), &from);
                let start = now.as_deref().map(|d| {
                    if d.is_dir() {
                        d.to_path_buf()
                    } else {
                        d.parent().map(PathBuf::from).unwrap_or_default()
                    }
                });
                if let Some(d) = crate::dialogs::pick_folder_titled("Where the feedpaks go", start.as_deref())
                {
                    st.config.set(convert::CONFIG_TO, d.display().to_string());
                    st.save_config();
                    st.convert.to = Some(d);
                } else if crate::dialogs::unavailable() {
                    self.say(crate::dialogs::NO_PICKER);
                }
            }
            "open" => {
                let from = st.convert.sources(&st.dirs, &st.songs);
                if let Some(d) = st.convert.target(st.convert_saved_to(), &from) {
                    crate::recording::open_dir(&d);
                }
            }
            _ => {}
        }
    }
}

/// A "feedpak" folder beside a "dlc" folder: the library finds it by itself.
fn next_to_dlc(d: &std::path::Path) -> bool {
    d.file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("feedpak"))
        && d.parent().is_some_and(|p| p.join("dlc").is_dir())
}
