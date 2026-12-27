//! The About page (P20.1, D36; the Updates page until P35.3, D92; new in quickRS): this version, the check on start,
//! Check for updates, Update now (the work is `crate::update`'s; this page draws its phase and queues `update:<what>`
//! actions), Report a bug and the log file, the first-time setup again and Reset all settings… (asks first), What's
//! new, and your data's backups with Restore (P54.39c, D594, D597).

use eframe::egui;
use egui::{Align2, Rect, Ui, pos2, vec2};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle};

use super::{Confirm, SettingsView, caption_lines, snap};
use crate::state::AppState;
use crate::update::{self, Phase, Version};

const BUG: &str = "Something wrong, or an idea? Report a bug opens a new issue on quickRS's GitHub page in your browser, with this version and your system filled in: say what happened and what you did just before. If quickRS crashed or showed an error, attach the log file (Show the log file). Nothing is sent without you.";

/// What an update leaves alone (always shown), and how it's fetched and checked (folded, P61.18).
#[cfg(any(windows, target_os = "macos"))]
const KEPT: &str = "Your keys, settings, scores, licks and song folders are never touched.";
#[cfg(any(windows, target_os = "macos"))]
const CHECKED: &str = "Update now downloads the new version from quickRS's GitHub releases, checks it against the \
    release's SHA256SUMS.txt (a download that doesn't match is refused), puts the new program files in place of the \
    old ones and starts quickRS again. If quickRS's folder can't be written to, the release page opens in your \
    browser instead.";
/// Linux (P54.43, D676): an AppImage isn't swapped in place (D74); Update now opens the release page.
#[cfg(not(any(windows, target_os = "macos")))]
const KEPT: &str = "Your keys, settings, scores, licks and song folders are kept in your data folder, so the new \
    version finds them.";
#[cfg(not(any(windows, target_os = "macos")))]
const CHECKED: &str = "Update now opens the new version's release page on quickRS's GitHub in your browser: \
    download the new AppImage (or .tar.gz) there and put it in place of this one.";

impl SettingsView {
    pub(super) fn draw_about(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (gap, pad) = (px(24.0), px(22.0));
        let colw = snap((body.width() - gap) / 2.0);
        let wd = colw - 2.0 * pad;
        let hh = Self::h_heading(&ctx);
        let phase = st.updater.phase();
        if phase.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let status = match &phase {
            Phase::Idle => "Not checked since quickRS started".to_string(),
            other => update::describe(other),
        };
        let cap = Style::new(13.0, 500, th.caption);
        let lines = text::wrap(&ctx, &status, cap, wd);
        let bh = px(46.0);
        let card = Rect::from_min_size(
            body.min,
            vec2(
                colw,
                2.0 * pad
                    + hh
                    + px(34.0)
                    + Self::h_switch("md", true)
                    + px(20.0)
                    + bh
                    + px(14.0)
                    + lines.len().max(1) as f32 * px(19.0),
            ),
        );
        paint::card(&p, card, 24.0, false);
        let x = card.min.x + pad;
        let mut y = self.heading(&p, "quickRS", x, card.min.y + pad, None, "", "");
        text::draw(
            &p,
            &format!("Version {}", Version::current()),
            pos2(x, y),
            Align2::LEFT_TOP,
            Style::new(17.0, 800, th.text),
            Some(wd),
        );
        y += px(34.0);
        y += self.switch_row(
            ui,
            x,
            y,
            wd,
            "Check for updates on start",
            "once a day at most, from GitHub",
            st.config.bool(update::KEY_CHECK, true),
            &format!("toggle:{}", update::KEY_CHECK),
            "md",
            "",
            700,
        ) + px(20.0);
        // the buttons, left to right: Check for updates, then Update now and its notes when there's one
        let style = |primary: bool| ButtonStyle {
            size: 14.0,
            r: Some(14.0),
            primary,
            enabled: !phase.busy(),
            ..Default::default()
        };
        let mut bx = x;
        let mut buttons = vec![
            ("Check for updates", "update:check", false),
            ("What's new", "whatsnew", false),
        ];
        if matches!(phase, Phase::Available(_)) {
            buttons.push(("Update now", "update:install", true));
            buttons.push(("Release notes", "update:notes", false));
        } else if matches!(phase, Phase::Failed(_) | Phase::Browser) {
            buttons.push(("Release page", "update:page", false));
        }
        for (label, action, primary) in buttons {
            let bw = widgets::button_width(&ctx, label, "", 14.0, false);
            if bx + bw > x + wd + px(1.0) {
                break;
            }
            self.button(
                ui,
                Rect::from_min_size(pos2(bx, y), vec2(bw, bh)),
                label,
                "",
                action,
                style(primary),
            );
            bx += bw + px(10.0);
        }
        y += bh + px(14.0);
        let failed = matches!(phase, Phase::Failed(_));
        for line in &lines {
            text::draw(
                &p,
                line,
                pos2(x, y),
                Align2::LEFT_TOP,
                Style::new(
                    13.0,
                    if failed { 700 } else { 500 },
                    if failed { th.text } else { th.caption },
                ),
                None,
            );
            y += px(19.0);
        }
        // the right card: what an update does, and a skipped version
        let skipped = st.config.str(update::KEY_SKIP, "");
        let x2 = body.min.x + colw + gap;
        let about = text::wrap(&ctx, KEPT, cap, wd);
        let checked = text::wrap(&ctx, CHECKED, cap, wd);
        let checked_open = self.folds.is_open("updcheck");
        // (each line as tall as the font draws it: at text 125 the last line ran out of the card)
        let lh = text::line_height(&ctx, cap).max(px(19.0));
        let mut h2 = 2.0 * pad + hh + about.len() as f32 * lh + px(10.0) + px(widgets::FOLD_ROW_H);
        if checked_open {
            h2 += px(10.0) + checked.len() as f32 * lh;
        }
        // (a Desktop shortcut, P54.39d, D612: Windows; Linux's app-menu entry, P54.43, D672; the line says when
        // there's one already)
        let has_desktop = crate::shortcut::OFFERED;
        if has_desktop {
            h2 += px(18.0) + bh;
        }
        if !skipped.is_empty() {
            h2 += px(18.0) + px(19.0) + px(12.0) + bh;
        }
        let card2 = Rect::from_min_size(pos2(x2, body.min.y), vec2(colw, h2));
        paint::card(&p, card2, 24.0, false);
        let x2 = x2 + pad;
        let y2 = self.heading(&p, "WHAT AN UPDATE CHANGES", x2, card2.min.y + pad, None, "", "");
        let mut y2 = caption_lines(&p, KEPT, x2, y2, wd, 13.0, about.len()) + px(10.0);
        let (h, open) = self.fold(
            ui,
            x2 - px(10.0),
            y2,
            wd + px(20.0),
            "updcheck",
            "How updates are checked",
            "",
        );
        y2 += h;
        if open {
            y2 = caption_lines(&p, CHECKED, x2, y2 + px(10.0), wd, 13.0, checked.len());
        }
        if has_desktop {
            y2 += px(18.0);
            let there = crate::shortcut::exists();
            let label = match (cfg!(target_os = "linux"), there) {
                (false, true) => "Make the desktop shortcut again",
                (false, false) => "Create desktop shortcut",
                (true, true) => "Update quickRS in the app menu",
                (true, false) => "Add quickRS to the app menu",
            };
            let bw = widgets::button_width(&ctx, label, "", 14.0, false).min(wd);
            self.button(
                ui,
                Rect::from_min_size(pos2(x2, y2), vec2(bw, bh)),
                label,
                "",
                "shortcut",
                ButtonStyle {
                    size: 14.0,
                    r: Some(14.0),
                    plain: true,
                    ..Default::default()
                },
            );
            y2 += bh;
        }
        if !skipped.is_empty() {
            y2 += px(18.0);
            text::draw(
                &p,
                &format!("Version {skipped} is skipped: it isn't offered on start."),
                pos2(x2, y2),
                Align2::LEFT_TOP,
                cap,
                Some(wd),
            );
            y2 += px(19.0) + px(12.0);
            let label = "Offer it again";
            let bw = widgets::button_width(&ctx, label, "", 14.0, false);
            self.button(
                ui,
                Rect::from_min_size(pos2(x2, y2), vec2(bw, bh)),
                label,
                "",
                "update:unskip",
                style(false),
            );
        }
        // under both: report a bug (a new GitHub issue, filled in) and the log file to attach
        let top = card.max.y.max(card2.max.y) + gap;
        let bw_full = 2.0 * colw + gap;
        let bug_lines = text::wrap(&ctx, BUG, cap, bw_full - 2.0 * pad);
        let card3 = Rect::from_min_size(
            pos2(body.min.x, top),
            vec2(
                bw_full,
                2.0 * pad + hh + bug_lines.len() as f32 * px(19.0) + px(14.0) + bh,
            ),
        );
        paint::card(&p, card3, 24.0, false);
        let y3 = self.heading(&p, "REPORT A BUG", x, card3.min.y + pad, None, "", "");
        let y3 = caption_lines(&p, BUG, x, y3, bw_full - 2.0 * pad, 13.0, bug_lines.len()) + px(14.0);
        let mut bx = x;
        for (label, action, primary) in [
            ("Report a bug", "update:bug", true),
            ("Show the log file", "update:log", false),
        ] {
            let bw = widgets::button_width(&ctx, label, "", 14.0, false);
            self.button(
                ui,
                Rect::from_min_size(pos2(bx, y3), vec2(bw, bh)),
                label,
                "",
                action,
                ButtonStyle {
                    size: 14.0,
                    r: Some(14.0),
                    primary,
                    ..Default::default()
                },
            );
            bx += bw + px(10.0);
        }
        // the first-time setup again (P23.14; at the panel's top before P35.3) and Reset all (P35.7), side by side
        let top = card3.max.y + gap;
        let setup_words = "The welcome's steps again: your songs and RS's keys, your guitar, and the extras (the \
                           look, the note widget, NAM captures). Nothing changes until you change it.";
        let reset_words = "Every page but your tone back to its defaults. Kept: your song folders, RS's keys, \
                           scores, your sounds and each input's calibration. It asks first.";
        let sl = text::wrap(&ctx, setup_words, cap, wd);
        let rl = text::wrap(&ctx, reset_words, cap, wd);
        let h = 2.0 * pad + hh + sl.len().max(rl.len()) as f32 * px(19.0) + px(22.0) + bh;
        for (i, (title, words, n, label, action, danger)) in [
            (
                "FIRST-TIME SETUP",
                setup_words,
                sl.len(),
                "Run the first-time setup again",
                "firstsetup",
                false,
            ),
            (
                "RESET",
                reset_words,
                rl.len(),
                "Reset all settings\u{2026}",
                "reset:all",
                true,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let card = Rect::from_min_size(pos2(body.min.x + i as f32 * (colw + gap), top), vec2(colw, h));
            paint::card(&p, card, 24.0, false);
            let cx = card.min.x + pad;
            let cy = self.heading(&p, title, cx, card.min.y + pad, None, "", "");
            caption_lines(&p, words, cx, cy, wd, 13.0, n);
            let bw = widgets::button_width(&ctx, label, "", 14.0, false);
            self.button(
                ui,
                Rect::from_min_size(pos2(cx, card.max.y - pad - bh), vec2(bw, bh)),
                label,
                "",
                action,
                ButtonStyle {
                    size: 14.0,
                    r: Some(14.0),
                    danger,
                    ..Default::default()
                },
            );
        }
        self.draw_backups(ui, st, body, top + h + gap)
    }

    /// Your data's backups (P54.39c, D594): what's kept and when, the newest few each with Restore… (asks first),
    /// and the folder. Returns the bottom.
    fn draw_backups(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect, top: f32) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (gap, pad) = (px(24.0), px(22.0));
        let colw = snap((body.width() - gap) / 2.0);
        let w = 2.0 * colw + gap;
        let wd = w - 2.0 * pad;
        let hh = Self::h_heading(&ctx);
        let stale = self
            .backups
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() > std::time::Duration::from_secs(3));
        if stale {
            self.backups = Some((
                std::time::Instant::now(),
                qrs_library::backup::list(&st.data.backups()),
            ));
        }
        let list: Vec<qrs_library::backup::Backup> = self
            .backups
            .as_ref()
            .map(|b| b.1.iter().take(SHOWN).cloned().collect())
            .unwrap_or_default();
        let cap = Style::new(13.0, 500, th.caption);
        let lines = text::wrap(&ctx, BACKUPS, cap, wd);
        let (bh, rh) = (px(46.0), px(44.0));
        let rows_h = if list.is_empty() {
            px(24.0)
        } else {
            list.len() as f32 * rh
        };
        let card = Rect::from_min_size(
            pos2(body.min.x, top),
            vec2(
                w,
                2.0 * pad + hh + lines.len() as f32 * px(19.0) + px(12.0) + rows_h + px(12.0) + bh,
            ),
        );
        paint::card(&p, card, 24.0, false);
        let x = card.min.x + pad;
        let y = self.heading(&p, "YOUR DATA · BACKUPS", x, card.min.y + pad, None, "", "");
        let mut y = caption_lines(&p, BACKUPS, x, y, wd, 13.0, lines.len()) + px(12.0);
        if list.is_empty() {
            text::draw(
                &p,
                "No backups yet: the first is made today.",
                pos2(x, y),
                Align2::LEFT_TOP,
                Style::new(14.0, 600, th.text_2),
                Some(wd),
            );
            y += px(24.0);
        }
        for (i, b) in list.iter().enumerate() {
            let label = "Restore\u{2026}";
            let bw = widgets::button_width(&ctx, label, "", 13.0, false);
            text::draw(
                &p,
                &b.label(),
                pos2(x, y + rh / 2.0),
                Align2::LEFT_CENTER,
                Style::new(14.0, 600, th.text),
                Some(wd - bw - px(16.0)),
            );
            let name = b
                .dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.button(
                ui,
                Rect::from_min_size(pos2(x + wd - bw, y + (rh - px(36.0)) / 2.0), vec2(bw, px(36.0))),
                label,
                "",
                &format!("backups:ask:{name}"),
                ButtonStyle {
                    size: 13.0,
                    r: Some(12.0),
                    plain: i > 0,
                    ..Default::default()
                },
            );
            y += rh;
        }
        y += px(12.0);
        let label = "Open the backups folder";
        let bw = widgets::button_width(&ctx, label, "", 14.0, false);
        self.button(
            ui,
            Rect::from_min_size(pos2(x, y), vec2(bw, bh)),
            label,
            "",
            "backups:open",
            ButtonStyle {
                size: 14.0,
                r: Some(14.0),
                ..Default::default()
            },
        );
        card.max.y
    }

    /// About's What's new: this version's notes and those of any versions skipped since the one updated from
    /// (`setup_prompt_from`, as the Home card lists them: P54.45, D690), in a note.
    pub(super) fn show_whats_new(&mut self, cfg: &qrs_library::Config) {
        let now = Version::current();
        let from = crate::whatsnew::notes_from(cfg).filter(|f| *f < now);
        let notes = crate::whatsnew::notes_since(from.as_ref(), &now);
        let several = notes.len() > 1;
        let text = if notes.is_empty() {
            "No notes for this version.".to_string()
        } else {
            notes
                .iter()
                .map(|(v, lines)| {
                    let items = lines
                        .iter()
                        .map(|l| format!("\u{2022} {l}"))
                        .collect::<Vec<_>>()
                        .join("   ");
                    if several { format!("{v}:   {items}") } else { items }
                })
                .collect::<Vec<_>>()
                .join("      ")
        };
        let title = match &from {
            Some(f) if several => format!("What's new since {f}"),
            _ => format!("What's new in {now}"),
        };
        self.confirm = Some(Confirm {
            title,
            text,
            action: String::new(),
            ok: "Close",
        });
    }

    /// `backups:ask:<folder>` (asks first), `backups:do:<folder>` (restores, then quickRS starts again), `open`.
    pub(super) fn backups_act(&mut self, st: &mut AppState, arg: &str) {
        let (what, name) = arg.split_once(':').unwrap_or((arg, ""));
        let find = |st: &AppState| {
            qrs_library::backup::list(&st.data.backups())
                .into_iter()
                .find(|b| b.dir.file_name().is_some_and(|n| n.to_string_lossy() == name))
        };
        match what {
            "open" => {
                let dir = st.data.backups();
                let _ = std::fs::create_dir_all(&dir);
                crate::recording::open_dir(&dir);
            }
            "ask" => {
                let Some(b) = find(st) else { return };
                let files: Vec<String> = b
                    .files
                    .iter()
                    .map(|(f, _)| f.rsplit('/').next().unwrap_or(f).to_string())
                    .collect();
                self.confirm = Some(Confirm {
                    title: "Restore this backup?".into(),
                    text: format!(
                        "{}. Puts back {} as they were then; anything since (scores, settings, favourites) goes. What's \
                         there now is backed up first, so this can be undone the same way. quickRS starts again.",
                        b.label(),
                        files.join(", ")
                    ),
                    action: format!("backups:do:{name}"),
                    ok: "Restore",
                });
            }
            "do" => {
                let Some(b) = find(st) else { return };
                match crate::state::restore_backup(st, &b) {
                    Ok(n) => self.say(format!("Restored {n} files: quickRS is starting again")),
                    Err(e) => self.say(format!("Couldn't restore: {e}")),
                }
                self.backups = None;
            }
            _ => {}
        }
    }
}

/// Backups shown on About (the folder holds more: the last 7 days and the last few before updates and restores).
const SHOWN: usize = 6;

const BACKUPS: &str = "quickRS copies your settings, scores, bests, reviews and captures list once a day (the \
    last 7 days are kept) and before each update. If something goes wrong (a damaged file, a bad update, a mistake) \
    restore one: quickRS starts again with it. Your songs, keys, takes and recordings aren't touched.";
