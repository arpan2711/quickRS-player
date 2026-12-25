//! Settings › Tone › NAM captures (P37.15, D146-D147; new in quickRS, owner request): the one home of everything NAM,
//! a fold at the end of Tone (NAM builds only; its own page until P54.5, D208). Until it's set up, the fold is a short
//! guided setup of its own (P54.16, D312: what a capture is with its picture, get captures from TONE3000 or your own
//! files side by side, use them for songs or not, done); after it, the management page: captures for songs, the
//! TONE3000 key, your captures (your NAM folder, add files, details, take off the list), the
//! suggestions, the interface reference level the captures are driven at, level matching, and the setup again.
//!
//! TONE3000 (D80, D96): quickRS doesn't come with captures; every one comes through your own account, picked by you on
//! TONE3000's own page (`captures::tone3000`, PKCE: no secret in the app), and quickRS downloads the ones you pick.
//! The key it asks for is the publishable one (`t3k_pub_...`, a public id), unless the build has one (D313); no
//! sign-in or token is kept.
//!
//! config.json: `nam_setup` / `nam_songs` (the first-time setup's, `crate::setup::set_nam`), `nam_page` ("done" once
//! this page's setup was finished), `nam_input_dbu` (the reference level, +12 dBu unless set), `tone3000_client_id`.

use std::time::Duration;

use eframe::egui;
use egui::{Align2, Rect, Ui, pos2, vec2};
use qrs_library::Config;
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle};
use serde_json::Value;

use super::namintro::{self, KeyAct};
use super::{Confirm, SettingsView, caption_lines, centre_y};
use crate::captures::{self, Kind, tone3000};
use crate::state::AppState;

/// "done" once the page's own setup was finished.
pub const KEY_DONE: &str = "nam_page";
/// The interface reference level (dBu at 0 dBFS).
pub const KEY_DBU: &str = "nam_input_dbu";
/// The TONE3000 publishable key.
pub const KEY_T3K: &str = "tone3000_client_id";

/// The reference levels offered: (label, what it is, dBu at 0 dBFS). -10 dBV is -7.78 dBu.
pub const LEVELS: [(&str, &str, f32); 3] = [
    ("+12 dBu", "most interfaces, NAM's own default", 12.0),
    ("+4 dBu", "pro line level", 4.0),
    ("\u{2212}10 dBV", "consumer line level", -7.78),
];

/// The guided setup's steps (P54.16: six to four; your files sit beside TONE3000, and no answer skips them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    About,
    Get,
    Songs,
    Done,
}

impl Step {
    pub const ALL: [Step; 4] = [Step::About, Step::Get, Step::Songs, Step::Done];

    pub fn key(self) -> &'static str {
        match self {
            Step::About => "about",
            Step::Get => "get",
            Step::Songs => "songs",
            Step::Done => "done",
        }
    }

    /// A step by its key (the old steps' keys open the step that has them now).
    pub fn parse(s: &str) -> Option<Step> {
        match s {
            "account" | "suggest" | "files" => Some(Step::Get),
            _ => Step::ALL.into_iter().find(|p| p.key() == s),
        }
    }

    pub fn index(self) -> usize {
        Step::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    /// Its name in the step line.
    pub fn short(self) -> &'static str {
        match self {
            Step::About => "What it is",
            Step::Get => "Get captures",
            Step::Songs => "For songs",
            Step::Done => "Done",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Step::About => namintro::TITLE,
            Step::Get => "Get captures",
            Step::Songs => "Use them for songs?",
            Step::Done => "NAM captures are set up",
        }
    }

    pub fn next(self) -> Step {
        Step::ALL[(self.index() + 1).min(Step::ALL.len() - 1)]
    }

    pub fn back(self) -> Step {
        Step::ALL[self.index().saturating_sub(1)]
    }
}

/// Whether NAM has been set up: songs use it (the first-time setup's yes or this page's), or this page's setup was
/// finished (with a no, too). Not set up: the page opens on its guided setup.
pub fn is_set_up(cfg: &Config) -> bool {
    crate::setup::nam_choice(cfg) == Some(true) || cfg.get(KEY_DONE).and_then(Value::as_str) == Some("done")
}

/// The reference level config.json has (the default when it has none).
pub fn input_dbu(cfg: &Config) -> f32 {
    cfg.get(KEY_DBU)
        .and_then(Value::as_f64)
        .map(|v| qrs_audio::board::nam::clamp_dbu(v as f32))
        .unwrap_or(qrs_audio::board::nam::INPUT_DBU)
}

/// Which of `LEVELS` a level is (None: custom).
pub fn level_preset(dbu: f32) -> Option<usize> {
    LEVELS.iter().position(|l| (l.2 - dbu).abs() < 0.05)
}

/// A level as people say it: "+12 dBu", "-10 dBV" for the consumer one.
pub fn level_label(dbu: f32) -> String {
    match level_preset(dbu) {
        Some(i) => LEVELS[i].0.to_string(),
        None => format!("{dbu:+.0} dBu").replace('-', "\u{2212}"),
    }
}

/// A capture's architecture as NAM's people call it: SlimmableContainer is A2, WaveNet and LSTM are A1.
pub fn arch_label(arch: &str) -> String {
    match arch {
        "SlimmableContainer" => "A2".into(),
        "WaveNet" => "A1 (WaveNet)".into(),
        "LSTM" => "A1 (LSTM)".into(),
        "" => "unknown".into(),
        other => other.to_string(),
    }
}

/// A saved key shown without all of it: "t3k_pub_...a1b2".
pub fn key_hint(key: &str) -> String {
    let tail: String = key
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("t3k_pub_\u{2026}{tail}")
}

/// The page's state that lives while Settings is open.
#[derive(Default)]
pub struct NamPage {
    pub step: Option<Step>,
    /// Run the NAM setup again was pressed: the guided setup shows although it's set up.
    pub rerun: bool,
    /// Screenshots: the guided setup (true) or the management page (false), whatever the config says.
    pub staged: Option<bool>,
    /// The answer to Use them for songs? while staged (nothing is saved in screenshots).
    pub staged_songs: Option<bool>,
    /// The download this page started last (its end opens the capture's details).
    pick: Option<u64>,
    note: Option<String>,
    key_in: String,
    /// A built-in key is there, but you asked to use your own: the box shows.
    own_key: bool,
    /// The capture whose details are open.
    open: Option<u32>,
    measuring: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// The guided setup card's height last frame.
    card_h: f32,
    /// The management page's first row of cards: their height last frame (the key block decides it).
    top_h: f32,
}

impl SettingsView {
    fn nam_guided(&self, st: &AppState) -> bool {
        match self.nam.staged {
            Some(g) => g,
            None => self.nam.rerun || !is_set_up(&st.config),
        }
    }

    fn nam_use(&self, st: &AppState) -> Option<bool> {
        if self.nam.staged.is_some() {
            return self.nam.staged_songs;
        }
        crate::setup::nam_choice(&st.config)
    }

    /// The key in use and where it's from (staged: none in the guided setup, the way most people first see it; one
    /// of yours on the management page).
    fn nam_key(&self, st: &AppState) -> Option<(String, tone3000::KeySource)> {
        match self.nam.staged {
            Some(true) => None,
            Some(false) => Some(("t3k_pub_0000000000a1b2".into(), tone3000::KeySource::Yours)),
            None => tone3000::key(&st.config),
        }
    }

    #[cfg(feature = "shots")]
    /// The first run's NAM page runs on this page's pieces: staged there (nothing saved, no key shown).
    pub(super) fn nam_staged(&mut self, on: bool) {
        self.nam.staged = on.then_some(true);
    }

    /// What the page last said (an add, a pick).
    pub(super) fn nam_note(&self) -> Option<String> {
        self.nam.note.clone()
    }

    /// Screenshots: "nam" (as the config says), "nam_<step>" (the guided setup on that step), "nam_songs_yes"
    /// (the answer picked), "nam_manage" (the management page), "nam_manage_open" (a capture's details open).
    pub(super) fn show_nam(&mut self, what: &str) {
        self.section = "tone";
        self.scroll = 0.0;
        self.folds.open("nam");
        self.scroll_to = Some("nam");
        self.nam = NamPage::default();
        match what {
            "" => {}
            "manage" => self.nam.staged = Some(false),
            "manage_open" => {
                self.nam.staged = Some(false);
                self.nam.open = captures::with(|l| l.items.last().map(|i| i.id));
            }
            "songs_yes" => {
                self.nam.staged = Some(true);
                self.nam.step = Some(Step::Songs);
                self.nam.staged_songs = Some(true);
            }
            "manage_low" => {
                // (scrolled to its end: clamped as it's drawn)
                self.nam.staged = Some(false);
                self.scroll_to = None;
                self.scroll = 4000.0;
            }
            k => {
                self.nam.staged = Some(true);
                self.nam.step = Step::parse(k);
                // (Use them for songs? shown before it's answered; the later steps after a yes)
                self.nam.staged_songs = (self.nam.step != Some(Step::Songs)).then_some(true);
            }
        }
    }

    // -- actions ------------------------------------------------------------------------------------------------
    pub(super) fn nam_act(&mut self, st: &mut AppState, arg: &str) {
        let (verb, arg) = arg.split_once(':').unwrap_or((arg, ""));
        let staged = self.nam.staged.is_some();
        let step = self.nam.step.unwrap_or(Step::About);
        match verb {
            "next" => {
                // (Use them for songs? left as it starts: Yes)
                if step == Step::Songs && self.nam_use(st).is_none() {
                    if staged {
                        self.nam.staged_songs = Some(true);
                    } else {
                        crate::setup::set_nam(&mut st.config, true);
                        st.save_config();
                    }
                }
                self.nam.step = Some(step.next());
            }
            "back" => self.nam.step = Some(step.back()),
            "songs" => {
                let on = arg == "yes";
                if staged {
                    self.nam.staged_songs = Some(on);
                } else {
                    crate::setup::set_nam(&mut st.config, on);
                    st.save_config();
                }
            }
            "toggle" => {
                if staged {
                    return;
                }
                let on = !captures::songs_use_nam();
                crate::setup::set_nam(&mut st.config, on);
                // (answered here: the page stays the management page with NAM off)
                st.config.set(KEY_DONE, "done");
                st.save_config();
                self.say(if on {
                    "Songs play on your captures where you have them"
                } else {
                    "Songs play on quickRS's own models"
                });
            }
            "finish" => {
                if !staged {
                    st.config.set(KEY_DONE, "done");
                    st.save_config();
                }
                self.nam.rerun = false;
                self.nam.step = None;
                self.scroll = 0.0;
            }
            "rerun" => {
                self.nam.rerun = true;
                self.nam.step = Some(Step::About);
                self.scroll = 0.0;
            }
            "site" => crate::update::open_url(tone3000::KEYS_PAGE),
            "savekey" => {
                if staged {
                    return;
                }
                let pasted = if arg.is_empty() {
                    self.nam.key_in.clone()
                } else {
                    arg.to_string()
                };
                let Some(k) = tone3000::clean_key(&pasted) else {
                    self.say("That isn't a publishable key: it starts with t3k_pub_");
                    return;
                };
                if let Some(msg) = namintro::do_key_act(st, KeyAct::Save(k)) {
                    self.say(msg);
                }
                self.nam.key_in.clear();
                self.nam.own_key = false;
                self.nam.note = None;
            }
            "forgetkey" => {
                st.config.remove(KEY_T3K);
                st.save_config();
                self.say("Key forgotten here (sign out of tone3000.com itself in your browser)");
            }
            "ownkey" => self.nam.own_key = !self.nam.own_key,
            "find" => self.nam_find(st, arg.parse().unwrap_or(0)),
            "pick" => {
                let kind = Kind::ALL
                    .into_iter()
                    .find(|k| k.key() == arg)
                    .unwrap_or(Kind::Nam);
                self.nam_pick_any(st, kind);
            }
            "dlcancel" => crate::downloads::cancel(arg.parse().unwrap_or(0)),
            "dlretry" => crate::downloads::retry(arg.parse().unwrap_or(0)),
            "folder" => {
                if let Some(d) = captures::folder() {
                    crate::recording::open_dir(&d);
                }
            }
            "choose" => {
                if staged {
                    return;
                }
                match crate::player::board::captures::browse::choose_folder(st) {
                    Ok(true) => self.nam.note = None,
                    Ok(false) if crate::dialogs::unavailable() => self.say(crate::dialogs::NO_PICKER),
                    Ok(false) => {}
                    Err(e) => self.say(e),
                }
            }
            "pictures" => {
                if let Some(k) = tone3000::client_id(&st.config).filter(|_| !staged) {
                    tone3000::start_fill(k);
                }
            }
            "unhide" => {
                let n = captures::with(|l| l.hidden());
                captures::with(|l| l.unhide());
                captures::look_again();
                self.say(format!(
                    "Bringing back {n} capture{}",
                    if n == 1 { "" } else { "s" }
                ));
            }
            "askcopies" => {
                let (n, bytes) = captures::with(|l| l.copies());
                self.confirm = Some(Confirm {
                    title: format!("Delete the old copies ({})?", megabytes(bytes)),
                    text: format!(
                        "quickRS made copies of {n} captures before it could play them from your folder. The files in \
                         your folder stay as they are, and your rigs keep working."
                    ),
                    action: "nam:copies".into(),
                    ok: "Delete copies",
                });
            }
            "copies" => {
                if staged {
                    return;
                }
                captures::drop_copies();
                self.say("Done: your captures play from your folder now");
            }
            "add" | "addfiles" | "addfolder" => {
                if staged {
                    return;
                }
                let paths = if verb == "addfolder" {
                    crate::dialogs::pick_folder_titled("Add a folder of NAM captures and IRs", None)
                        .into_iter()
                        .collect()
                } else {
                    crate::dialogs::pick_capture_files()
                };
                if paths.is_empty() {
                    if crate::dialogs::unavailable() {
                        self.say(crate::dialogs::NO_PICKER);
                    }
                    return;
                }
                let rep = captures::add_files(&paths, None);
                self.nam_report(&rep);
            }
            "rescan" => {
                if staged {
                    return;
                }
                captures::look_again();
            }
            "open" => {
                let id: u32 = arg.parse().unwrap_or(0);
                self.nam.open = if self.nam.open == Some(id) { None } else { Some(id) };
            }
            "askremove" => {
                let id: u32 = arg.parse().unwrap_or(0);
                let name = captures::name_of(id).unwrap_or_else(|| "this capture".into());
                let yours = captures::with(|l| l.get(id).is_some_and(|i| i.path.is_some()));
                self.confirm = Some(Confirm {
                    title: format!("Take {name} off the list?"),
                    text: if yours {
                        "The file in your NAM folder isn't touched. Rigs and songs that used it play quickRS's own \
                         model in its place. \u{201c}Show hidden ones again\u{201d} brings it back."
                            .into()
                    } else {
                        "quickRS's copy of it is deleted. Rigs and songs that used it play quickRS's own model in \
                         its place; you can add it again from TONE3000 or its file."
                            .into()
                    },
                    action: format!("nam:remove:{id}"),
                    ok: "Remove",
                });
            }
            "remove" => {
                if staged {
                    return;
                }
                let id: u32 = arg.parse().unwrap_or(0);
                let name = captures::name_of(id).unwrap_or_default();
                captures::with(|l| l.remove(id));
                if self.nam.open == Some(id) {
                    self.nam.open = None;
                }
                self.say(format!("{name} is off the list"));
            }
            "level" => {
                let v: f32 = arg.parse().unwrap_or(qrs_audio::board::nam::INPUT_DBU);
                self.nam_set_level(st, v);
            }
            "levelstep" => {
                let d: f32 = arg.parse().unwrap_or(0.0);
                let v = (input_dbu(&st.config) + d).round();
                self.nam_set_level(st, v);
            }
            "measure" => {
                if staged || self.nam.measuring.is_some() {
                    return;
                }
                let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let f = flag.clone();
                std::thread::spawn(move || {
                    let n = crate::namcheck::calibrate(true);
                    crate::applog::write(&format!("captures: {n} level trims measured again"));
                    f.store(true, std::sync::atomic::Ordering::Release);
                });
                self.nam.measuring = Some(flag);
            }
            _ => {}
        }
    }

    /// What adding files did: a note on the page and a message; the first one added opened.
    fn nam_report(&mut self, rep: &captures::AddReport) {
        let w = rep.words();
        self.nam.note = Some(w.clone());
        if let Some(it) = rep.added.first() {
            self.nam.open = Some(it.id);
        }
        self.say(w);
    }

    fn nam_set_level(&mut self, st: &mut AppState, v: f32) {
        let v = qrs_audio::board::nam::clamp_dbu(v);
        if self.nam.staged.is_none() {
            if (v - qrs_audio::board::nam::INPUT_DBU).abs() < 1e-4 {
                st.config.remove(KEY_DBU);
            } else {
                st.config.set(KEY_DBU, ((v as f64) * 100.0).round() / 100.0);
            }
            st.save_config();
            qrs_audio::board::nam::set_input_dbu(v);
        }
    }

    /// Find on TONE3000: the search words to the clipboard and TONE3000's own picker in the browser (your account).
    fn nam_find(&mut self, st: &AppState, i: usize) {
        if self.nam.staged.is_some() {
            return;
        }
        let (list, _, _) = super::setup::nam_suggestions(false, 8, st.instrument());
        let Some(sg) = list.get(i) else { return };
        let Some(key) = tone3000::client_id(&st.config) else {
            self.nam.note = Some("Paste your TONE3000 key first (the steps above), then Find again.".into());
            return;
        };
        st.ctx.copy_text(sg.unit.query.to_string());
        self.nam.pick = Some(crate::downloads::start(key, sg.unit.kind, Some(sg.unit)));
        self.nam.note = Some(format!(
            "TONE3000 is open in your browser: search \"{}\" (copied) and pick a capture; it downloads here.",
            sg.unit.query
        ));
    }

    /// Pick any capture of a kind on TONE3000 (the shared build's way in, D179: no suggestions by name there).
    fn nam_pick_any(&mut self, st: &AppState, kind: Kind) {
        if self.nam.staged.is_some() {
            return;
        }
        let Some(key) = tone3000::client_id(&st.config) else {
            self.nam.note = Some("Paste your TONE3000 key first (the steps above), then pick again.".into());
            return;
        };
        self.nam.pick = Some(crate::downloads::start(key, kind, None));
        self.nam.note = Some(
            "TONE3000 is open in your browser: pick a capture there and it downloads here by itself.".into(),
        );
    }

    /// The download started here, and a measuring run: what they say now (the card over the page shows the
    /// download itself, `crate::downloads`).
    pub(super) fn nam_poll(&mut self, ctx: &egui::Context) {
        use tone3000::Phase;
        if let Some(id) = self.nam.pick {
            match crate::downloads::view(id).map(|v| v.phase) {
                Some(Phase::Done(it)) => {
                    self.nam.note = Some(format!("Added {} to your captures", it.name));
                    self.nam.open = Some(it.id);
                    self.nam.pick = None;
                }
                Some(Phase::Failed(_, e)) => {
                    self.nam.note = Some(format!("Didn't download: {e}"));
                    self.nam.pick = None;
                }
                Some(Phase::Cancelled { .. }) | None => {
                    self.nam.note = None;
                    self.nam.pick = None;
                }
                Some(_) => {}
            }
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if let Some(f) = &self.nam.measuring
            && f.load(std::sync::atomic::Ordering::Acquire)
        {
            self.nam.measuring = None;
            self.say("Every capture's level measured again");
        }
    }

    // -- drawing ------------------------------------------------------------------------------------------------
    pub(super) fn draw_nam(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) -> f32 {
        self.nam_poll(ui.ctx());
        if self.nam_guided(st) {
            self.draw_nam_setup(ui, st, body)
        } else {
            self.draw_nam_manage(ui, st, body)
        }
    }

    /// The guided setup: the steps along the top, the step's card, Back / Next under it.
    fn draw_nam_setup(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let step = self.nam.step.unwrap_or(Step::About);
        let use_nam = self.nam_use(st);
        // the steps
        let mut x = body.min.x + px(4.0);
        let sy = body.min.y + px(12.0);
        for s in Step::ALL {
            let (w, c) = if s == step {
                (800, th.accent_ink)
            } else if s.index() < step.index() {
                (700, th.text_2)
            } else {
                (600, th.caption)
            };
            let r = text::draw(
                &p,
                &format!("{}  {}", s.index() + 1, s.short()),
                pos2(x, sy),
                Align2::LEFT_CENTER,
                Style::new(13.0, w, c),
                None,
            );
            x = r.max.x + px(22.0);
        }
        let pad = px(26.0);
        let top = body.min.y + px(34.0);
        let x = body.min.x + pad;
        let w = body.width() - 2.0 * pad;
        // the card, as tall as its content was last frame (it follows the content a frame later)
        let card_h = self.nam.card_h.max(px(60.0));
        paint::card(
            &p,
            Rect::from_min_size(pos2(body.min.x, top), vec2(body.width(), card_h)),
            24.0,
            false,
        );
        let mut y = top + pad;
        y = text::caps(
            &p,
            &format!("STEP {} OF {}", step.index() + 1, Step::ALL.len()),
            pos2(x, y),
            12.0,
            th.caption,
            Align2::LEFT_TOP,
            None,
        )
        .max
        .y + px(10.0);
        y = if step == Step::About {
            namintro::title(&p, pos2(x, y), 22.0, w)
        } else {
            text::draw(
                &p,
                step.title(),
                pos2(x, y),
                Align2::LEFT_TOP,
                Style::new(22.0, 800, th.text),
                Some(w),
            )
            .max
            .y
        } + px(12.0);
        for para in step_words(step, use_nam) {
            let n = text::wrap(&ctx, para, Style::new(14.0, 500, th.caption), w.min(px(860.0))).len();
            y = caption_lines(&p, para, x, y, w.min(px(860.0)), 14.0, n) + px(8.0);
        }
        y = match step {
            Step::About => self.nam_about(&p, x, y, w),
            Step::Get => self.nam_get(ui, st, x, y + px(12.0), w),
            Step::Songs => self.nam_songs_choice(ui, st, x, y + px(8.0), w),
            Step::Done => self.nam_done_rows(ui, st, x, y + px(8.0), w),
        };
        // Back / Next (Finish on the last)
        let bh = px(46.0);
        let by = y + px(14.0);
        let last = step == Step::Done;
        let next = match step {
            Step::About => "Next: get captures",
            Step::Done => "Finish",
            _ => "Next",
        };
        let nw = widgets::button_width(&ctx, next, "", 15.0, false).max(px(130.0));
        // (Use them for songs? starts on Yes, which its caption calls safe: Next takes it, P54.13)
        let enabled = true;
        self.button(
            ui,
            Rect::from_min_size(pos2(x + w - nw, by), vec2(nw, bh)),
            next,
            "",
            if last { "nam:finish" } else { "nam:next" },
            ButtonStyle {
                size: 15.0,
                r: Some(14.0),
                primary: true,
                enabled,
                ..Default::default()
            },
        );
        if step != Step::About {
            let bw = widgets::button_width(&ctx, "Back", "", 15.0, false).max(px(110.0));
            self.button(
                ui,
                Rect::from_min_size(pos2(x + w - nw - px(12.0) - bw, by), vec2(bw, bh)),
                "Back",
                "",
                "nam:back",
                ButtonStyle {
                    size: 15.0,
                    r: Some(14.0),
                    plain: true,
                    ..Default::default()
                },
            );
        }
        let bottom = by + bh + pad;
        if (bottom - top - self.nam.card_h).abs() > 0.5 {
            self.nam.card_h = bottom - top;
            ctx.request_repaint();
        }
        bottom.max(top + card_h)
    }

    /// What it is: the intro's words, and its picture beside them (under them when the card is narrow).
    fn nam_about(&self, p: &egui::Painter, x: f32, y: f32, w: f32) -> f32 {
        let wide = w >= px(820.0);
        let ww = if wide {
            (w * 0.5).min(px(560.0))
        } else {
            w.min(px(860.0))
        };
        let bottom = namintro::words(p, x, y, ww, 14.0);
        if wide {
            let ax = x + ww + px(36.0);
            let ah = (bottom - y).max(px(270.0));
            namintro::art(p, Rect::from_min_size(pos2(ax, y), vec2(x + w - ax, ah)));
            y + ah
        } else {
            let ah = px(270.0);
            namintro::art(
                p,
                Rect::from_min_size(pos2(x, bottom + px(18.0)), vec2(w.min(px(640.0)), ah)),
            );
            bottom + px(18.0) + ah
        }
    }

    /// Get captures: TONE3000 (the key if it's needed, then the suggestions or a pick of any kind) beside your own
    /// files (add files, a folder, the folder, look for new files): side by side, or one under the other when narrow.
    fn nam_get(&mut self, ui: &mut Ui, st: &AppState, x: f32, y: f32, w: f32) -> f32 {
        let wide = w >= px(760.0);
        let gap = px(36.0);
        let lw = if wide { ((w - gap) * 0.62).floor() } else { w };
        let left = self.nam_tone3000(ui, st, x, y, lw, 5);
        let (fx, fy, fw) = if wide {
            (x + lw + gap, y, w - lw - gap)
        } else {
            (x, left + px(22.0), w)
        };
        if wide {
            ui.painter().vline(
                x + lw + gap / 2.0,
                y..=left.max(y + px(200.0)),
                (1.0, t().divider),
            );
        }
        let right = self.nam_files_col(ui, fx, fy, fw);
        let mut bottom = left.max(right);
        if let Some(n) = &self.nam.note {
            bottom = caption_lines(ui.painter(), n, x, bottom + px(10.0), w, 13.0, 2);
        }
        bottom
    }

    /// The TONE3000 half: its heading, the key block when there's no key, then what to pick.
    pub(super) fn nam_tone3000(
        &mut self,
        ui: &mut Ui,
        st: &AppState,
        x: f32,
        y: f32,
        w: f32,
        limit: usize,
    ) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let mut y = text::caps(
            &p,
            "FROM TONE3000",
            pos2(x, y),
            12.0,
            th.caption,
            Align2::LEFT_TOP,
            None,
        )
        .max
        .y + px(12.0);
        if self.nam_key(st).is_none() {
            let (b, act) = namintro::key_block(ui, "nam", x, y, w, &mut self.nam.key_in);
            self.nam_key_act(act);
            y = b + px(16.0);
        } else {
            y = caption_lines(
                &p,
                "Each opens TONE3000's own page in your browser (you sign in there): pick a capture and it downloads \
                 here by itself.",
                x,
                y,
                w,
                13.0,
                2,
            ) + px(10.0);
        }
        self.nam_suggest_rows(ui, st, x, y, w, limit, true)
    }

    /// The key block's act, queued (the page's acts run after drawing).
    fn nam_key_act(&mut self, act: Option<KeyAct>) {
        match act {
            Some(KeyAct::Site) => self.acts.push("nam:site".into()),
            Some(KeyAct::Save(k)) => self.acts.push(format!("nam:savekey:{k}")),
            None => {}
        }
    }

    /// Your own files: how many, and the keys to add them.
    pub(super) fn nam_files_col(&mut self, ui: &Ui, x: f32, y: f32, w: f32) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let mut y = text::caps(
            &p,
            "YOUR OWN FILES",
            pos2(x, y),
            12.0,
            th.caption,
            Align2::LEFT_TOP,
            None,
        )
        .max
        .y + px(12.0);
        let n = if self.nam.staged.is_some() {
            0
        } else {
            captures::with(|l| l.items.len())
        };
        y = text::draw(
            &p,
            &format!("{n} capture{} in your library", if n == 1 { "" } else { "s" }),
            pos2(x, y),
            Align2::LEFT_TOP,
            Style::new(14.0, 700, th.text),
            Some(w),
        )
        .max
        .y + px(6.0);
        y = caption_lines(
            &p,
            "Choose the folder your .nam and .wav files are in. quickRS plays them from there, finds new ones by itself, and \
             TONE3000 downloads go there too.",
            x,
            y,
            w,
            13.0,
            3,
        ) + px(12.0);
        let bh = px(40.0);
        let style = ButtonStyle {
            size: 13.0,
            r: Some(12.0),
            ..Default::default()
        };
        let mut bx = x;
        let folder = captures::folder();
        for (label, action, primary) in [
            (
                if folder.is_some() {
                    "Change the folder\u{2026}"
                } else {
                    "Choose your NAM folder\u{2026}"
                },
                "nam:choose",
                folder.is_none(),
            ),
            ("Add files\u{2026}", "nam:addfiles", false),
        ] {
            let bw = widgets::button_width(&ctx, label, "", 13.0, false);
            if bx > x && bx + bw > x + w {
                bx = x;
                y += bh + px(10.0);
            }
            self.button(
                ui,
                Rect::from_min_size(pos2(bx, y), vec2(bw, bh)),
                label,
                "",
                action,
                ButtonStyle { primary, ..style },
            );
            bx += bw + px(10.0);
        }
        y += bh + px(14.0);
        caption_lines(&p, &folder_words(folder.as_deref()), x, y, w, 13.0, 2)
    }

    /// Use them for songs?: No / Yes, the two keys.
    fn nam_songs_choice(&mut self, ui: &Ui, st: &AppState, x: f32, y: f32, w: f32) -> f32 {
        let labels = ["No: quickRS's own amps", "Yes: captures where I have them"];
        let seg = Rect::from_min_size(pos2(x, y), vec2(px(620.0).min(w), px(46.0)));
        // (Yes shown chosen until answered: Next takes it, P54.13)
        let mut so = widgets::Segmented::new(&labels, Some(self.nam_use(st).unwrap_or(true) as usize));
        so.size = 14.0;
        so.pad = 4.0;
        so.r = 14.0;
        so.inner_r = 10.0;
        let (_, clicked) = widgets::segmented(ui, seg, "set-nam-songs", &so);
        if let Some(i) = clicked {
            self.acts
                .push(if i == 1 { "nam:songs:yes" } else { "nam:songs:no" }.into());
        }
        let words = match self.nam_use(st) {
            Some(true) => {
                "Songs play on your captures where you have one for their gear, and on quickRS's models for the rest."
            }
            Some(false) => {
                "Every song plays on quickRS's own amps, cabs and pedals. Your captures stay in the amp room, where \
                 each amp has MODELLED or NAM; turn this on here any time."
            }
            None => {
                "Not sure? Yes is safe: a song with no capture for its gear plays on quickRS's own models."
            }
        };
        caption_lines(ui.painter(), words, x + px(4.0), seg.max.y + px(14.0), w, 13.0, 2) + px(4.0)
    }

    /// Done: what's set, and how to hear it.
    fn nam_done_rows(&mut self, ui: &Ui, st: &AppState, x: f32, y: f32, w: f32) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let use_nam = self.nam_use(st);
        let key = self.nam_key(st).map(|k| k.1).or(if self.nam.staged.is_some() {
            Some(tone3000::KeySource::Yours)
        } else {
            None
        });
        let n = captures::with(|l| l.items.len());
        let rows: Vec<(&str, String)> = vec![
            (
                "Songs",
                match use_nam {
                    Some(true) => "your captures where you have them, quickRS's models for the rest".into(),
                    _ => "quickRS's own models".into(),
                },
            ),
            (
                "TONE3000",
                match key {
                    Some(tone3000::KeySource::BuiltIn) => {
                        "ready (quickRS's key; you sign in when you pick)".into()
                    }
                    Some(_) => "your key is saved".into(),
                    None => "no key yet (Get captures has the steps)".into(),
                },
            ),
            ("Captures", format!("{n} in your library")),
            (
                "Input level",
                level_label(if self.nam.staged.is_some() {
                    qrs_audio::board::nam::INPUT_DBU
                } else {
                    input_dbu(&st.config)
                }),
            ),
        ];
        let mut y = y;
        for (k, v) in rows {
            text::draw(
                &p,
                k,
                pos2(x, y),
                Align2::LEFT_TOP,
                Style::new(14.0, 700, th.text_2),
                None,
            );
            y = text::draw(
                &p,
                &v,
                pos2(x + px(150.0), y),
                Align2::LEFT_TOP,
                Style::new(14.0, 600, th.text),
                Some(w - px(150.0)),
            )
            .max
            .y + px(8.0);
        }
        y += px(6.0);
        y = text::draw(
            &p,
            "To hear one",
            pos2(x, y),
            Align2::LEFT_TOP,
            Style::new(14.0, 700, th.text),
            None,
        )
        .max
        .y + px(4.0);
        y = caption_lines(
            &p,
            "Open a song whose gear you have a capture of: it plays through it by itself. Or the amp room: any amp's \
             MODELLED / NAM switch compares quickRS's model with your capture.",
            x,
            y,
            w.min(px(860.0)),
            13.0,
            2,
        ) + px(10.0);
        let bw = widgets::button_width(&ctx, "Open the amp room", "", 13.0, false);
        self.button(
            ui,
            Rect::from_min_size(pos2(x, y), vec2(bw, px(40.0))),
            "Open the amp room",
            "",
            "amproom",
            ButtonStyle {
                size: 13.0,
                r: Some(12.0),
                ..Default::default()
            },
        );
        y + px(40.0)
    }

    /// The TONE3000 key on the management page: yours saved (Forget key), the built-in one (Use my own key…), or the
    /// steps and the box.
    fn nam_account(&mut self, ui: &mut Ui, st: &AppState, x: f32, y: f32, w: f32) -> f32 {
        let th = t();
        let ctx = ui.ctx().clone();
        let bh = px(42.0);
        let style = ButtonStyle {
            size: 13.0,
            r: Some(12.0),
            ..Default::default()
        };
        let mut y = y;
        match self.nam_key(st) {
            Some((k, src)) if src != tone3000::KeySource::BuiltIn || !self.nam.own_key => {
                let (label, button, act) = if src == tone3000::KeySource::BuiltIn {
                    (
                        "Ready: quickRS's own key".to_string(),
                        "Use my own key\u{2026}",
                        "nam:ownkey",
                    )
                } else {
                    (
                        format!("Key saved: {}", key_hint(&k)),
                        "Forget key",
                        "nam:forgetkey",
                    )
                };
                let r = text::draw(
                    ui.painter(),
                    &label,
                    pos2(x, y + bh / 2.0),
                    Align2::LEFT_CENTER,
                    Style::new(15.0, 700, th.text),
                    Some(w * 0.55),
                );
                let fw = widgets::button_width(&ctx, button, "", 13.0, false);
                self.button(
                    ui,
                    Rect::from_min_size(pos2(r.max.x + px(18.0), y), vec2(fw, bh)),
                    button,
                    "",
                    act,
                    ButtonStyle { plain: true, ..style },
                );
                y += bh + px(8.0);
                y = caption_lines(
                    ui.painter(),
                    "You sign in on TONE3000's own page when you pick a capture; the site remembers you. quickRS \
                     keeps no password or sign-in. To sign out, sign out on tone3000.com.",
                    x,
                    y,
                    w,
                    13.0,
                    3,
                );
            }
            _ => {
                let (b, act) = namintro::key_block(ui, "manage", x, y, w, &mut self.nam.key_in);
                self.nam_key_act(act);
                y = b + px(4.0);
            }
        }
        // the free tier's credit
        text::draw(
            ui.painter(),
            "Powered by TONE3000",
            pos2(x, y + px(6.0)),
            Align2::LEFT_TOP,
            Style::new(12.0, 700, th.caption),
            None,
        )
        .max
        .y + px(6.0)
    }

    /// The suggested captures (the gear your songs use most), each with Find on TONE3000; in the shared build (no
    /// gear by name, D58) a pick of any amp, pedal or cab IR.
    /// `head`: the list says what it is (it has no heading of its own there).
    #[allow(clippy::too_many_arguments)]
    fn nam_suggest_rows(
        &mut self,
        ui: &Ui,
        st: &AppState,
        x: f32,
        y: f32,
        w: f32,
        limit: usize,
        head: bool,
    ) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let staged = self.nam.staged.is_some();
        // the songs' gear is read here too (it was only started by the amp room and the board editor, so the first
        // run's "Get captures for my songs" said there were no songs, P54.13): once the scan is done
        if crate::captures::suggest::SHOWN
            && !staged
            && st.audio_mode != crate::state::AudioMode::Shots
            && !st.scanning()
            && !st.songs.is_empty()
        {
            crate::gearindex::start(
                st.songs.clone(),
                st.keys.clone(),
                st.data.cache().join("gear.json"),
            );
        }
        let (list, covered, total) = super::setup::nam_suggestions(staged, limit, st.instrument());
        let mut y = y;
        if !crate::captures::suggest::SHOWN {
            let mut bx = x;
            for (label, act) in [
                ("Pick an amp\u{2026}", "nam:pick:nam"),
                ("Pick a pedal\u{2026}", "nam:pick:pedal"),
                ("Pick a cab IR\u{2026}", "nam:pick:ir"),
            ] {
                let bw = widgets::button_width(&ctx, label, "", 13.0, false);
                if bx > x && bx + bw > x + w {
                    bx = x;
                    y += px(50.0);
                }
                self.button(
                    ui,
                    Rect::from_min_size(pos2(bx, y), vec2(bw, px(40.0))),
                    label,
                    "",
                    act,
                    ButtonStyle {
                        size: 13.0,
                        r: Some(12.0),
                        primary: label.starts_with("Pick an amp"),
                        ..Default::default()
                    },
                );
                bx += bw + px(10.0);
            }
            return y + px(48.0);
        }
        if list.is_empty() {
            let words = if crate::gearindex::reading().is_some() || st.scanning() {
                "Reading your songs' gear\u{2026}"
            } else {
                "No songs with RS tones yet: add your songs in Settings › Library, then look here again."
            };
            return text::draw(
                &p,
                words,
                pos2(x, y),
                Align2::LEFT_TOP,
                Style::new(14.0, 600, th.text_2),
                Some(w),
            )
            .max
            .y + px(8.0);
        }
        text::draw(
            &p,
            &format!(
                "{}hese cover {covered} of your {total} song{}",
                if head { "Suggested for your songs: t" } else { "T" },
                if total == 1 { "" } else { "s" }
            ),
            pos2(x, y),
            Align2::LEFT_TOP,
            Style::new(13.0, 700, th.text_2),
            Some(w),
        );
        y += px(26.0);
        let row_h = px(42.0);
        for (i, sg) in list.iter().enumerate() {
            let r = Rect::from_min_size(pos2(x, y), vec2(w, row_h));
            if i > 0 {
                p.hline(r.min.x..=r.max.x, r.min.y, (1.0, th.divider));
            }
            let cy = centre_y(r);
            let kind = match sg.unit.kind {
                Kind::Nam => "amp",
                Kind::Pedal => "pedal",
                Kind::Ir => "cab (IR)",
                Kind::Studio => "studio gear",
                Kind::Space => "reverb (IR)",
            };
            let bw = px(150.0);
            // (narrow: the name gets the room, the kind goes)
            let roomy = r.width() > px(640.0);
            let nr = text::draw(
                &p,
                sg.unit.name,
                pos2(r.min.x + px(4.0), cy),
                Align2::LEFT_CENTER,
                Style::new(15.0, 700, th.text),
                Some(r.width() - bw - px(if roomy { 190.0 } else { 104.0 })),
            );
            if roomy {
                text::draw(
                    &p,
                    &format!("{kind}{}", if sg.unit.bass { ", bass" } else { "" }),
                    pos2(nr.max.x + px(12.0), cy),
                    Align2::LEFT_CENTER,
                    Style::new(12.0, 600, th.caption),
                    None,
                );
            }
            let br = Rect::from_min_size(pos2(r.max.x - bw, cy - px(15.0)), vec2(bw, px(30.0)));
            match crate::downloads::suggestion_tail(ui, ("nam-sg", i), br, sg.unit, sg.have, sg.songs) {
                Some(crate::downloads::RowAct::Find) => self.acts.push(format!("nam:find:{i}")),
                Some(crate::downloads::RowAct::Cancel(id)) => self.acts.push(format!("nam:dlcancel:{id}")),
                Some(crate::downloads::RowAct::Retry(id)) => self.acts.push(format!("nam:dlretry:{id}")),
                None => {}
            }
            y += row_h;
        }
        y + px(4.0)
    }

    /// The management page: songs, TONE3000, your captures, the suggestions, the input level, the setup again.
    fn draw_nam_manage(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (gap, pad) = (px(24.0), px(22.0));
        let colw = super::snap((body.width() - gap) / 2.0);
        let wd = colw - 2.0 * pad;
        let full = body.width() - 2.0 * pad;
        let hh = Self::h_heading(&ctx);
        let staged = self.nam.staged.is_some();
        // captures for songs, and the TONE3000 key: side by side, as tall as the taller was last frame (the key's
        // steps decide it)
        let h1 = 2.0 * pad + hh + Self::h_switch("md", true) + px(14.0) + px(19.0) * 2.0;
        let h = h1.max(self.nam.top_h);
        let c1 = Rect::from_min_size(body.min, vec2(colw, h));
        let c2 = Rect::from_min_size(pos2(body.min.x + colw + gap, body.min.y), vec2(colw, h));
        paint::card(&p, c1, 24.0, false);
        paint::card(&p, c2, 24.0, false);
        let x = c1.min.x + pad;
        let mut y = namintro::heading(&p, "NAM CAPTURES", x, c1.min.y + pad);
        let on = if staged { true } else { captures::songs_use_nam() };
        y += self.switch_row(
            ui,
            x,
            y,
            wd,
            "Use them for songs",
            "songs play on your captures where you have them",
            on,
            "nam:toggle",
            "md",
            "",
            700,
        ) + px(14.0);
        caption_lines(
            &p,
            "Off: every song plays on quickRS's own models. The amp room has MODELLED or NAM on each amp either way.",
            x,
            y,
            wd,
            13.0,
            2,
        );
        let x2 = c2.min.x + pad;
        let y2 = self.heading(&p, "TONE3000", x2, c2.min.y + pad, None, "your own account", "");
        let b2 = self.nam_account(ui, st, x2, y2, wd) + pad;
        let want = (b2 - c2.min.y).max(h1);
        if (want - self.nam.top_h).abs() > 0.5 {
            self.nam.top_h = want;
            ctx.request_repaint();
        }
        // your captures
        let top = c1.max.y.max(c2.max.y) + gap;
        let y = self.nam_library_card(ui, st, body, top, pad, full);
        // the suggestions (the shared build: a pick of any kind)
        let top = y + gap;
        let list_h = if crate::captures::suggest::SHOWN {
            let (list, _, _) = super::setup::nam_suggestions(staged, 6, st.instrument());
            px(26.0) + list.len().max(1) as f32 * px(42.0) + px(8.0)
        } else {
            px(56.0)
        };
        let card = Rect::from_min_size(
            pos2(body.min.x, top),
            vec2(body.width(), 2.0 * pad + hh + list_h + px(26.0)),
        );
        paint::card(&p, card, 24.0, false);
        let x = card.min.x + pad;
        let yy = if crate::captures::suggest::SHOWN {
            self.heading(
                &p,
                "SUGGESTED FOR YOUR SONGS",
                x,
                card.min.y + pad,
                Some(card.max.x - pad),
                "the gear your songs use most",
                "",
            )
        } else {
            self.heading(
                &p,
                "FROM TONE3000",
                x,
                card.min.y + pad,
                Some(card.max.x - pad),
                "thousands of captures, free",
                "",
            )
        };
        let yy = self.nam_suggest_rows(ui, st, x, yy, full, 6, false);
        let note = self.nam.note.clone().unwrap_or_else(|| {
            "Each opens TONE3000's page in your browser: pick a capture there and quickRS downloads it into your \
             captures."
                .into()
        });
        caption_lines(&p, &note, x, yy + px(2.0), full, 13.0, 1);
        // the input level, and level matching / the setup again
        let top = card.max.y + gap;
        let dbu = if staged {
            qrs_audio::board::nam::INPUT_DBU
        } else {
            input_dbu(&st.config)
        };
        let lvl_words = "Calibrate (Settings › Sound) sets how loud your guitar arrives; this tells captures what that \
                         level means in volts, so each is driven as hard as its real amp was. Most interfaces: +12 \
                         dBu, so leave it unless captures sound too clean (raise it) or too dirty (lower it).";
        let lw = text::wrap(&ctx, lvl_words, Style::new(13.0, 500, th.caption), wd).len();
        let h = 2.0 * pad + hh + lw as f32 * px(19.0) + px(14.0) + px(46.0) + px(12.0) + px(46.0) + px(24.0);
        let c1 = Rect::from_min_size(pos2(body.min.x, top), vec2(colw, h));
        let c2 = Rect::from_min_size(pos2(body.min.x + colw + gap, top), vec2(colw, h));
        paint::card(&p, c1, 24.0, false);
        paint::card(&p, c2, 24.0, false);
        let x = c1.min.x + pad;
        let y = self.heading(
            &p,
            "INTERFACE REFERENCE LEVEL",
            x,
            c1.min.y + pad,
            Some(c1.max.x - pad),
            "what full scale means",
            "",
        );
        let y = caption_lines(&p, lvl_words, x, y, wd, 13.0, lw) + px(14.0);
        let mut labels: Vec<&str> = LEVELS.iter().map(|l| l.0).collect();
        labels.push("Custom");
        let sel = level_preset(dbu).unwrap_or(LEVELS.len());
        let seg = Rect::from_min_size(pos2(x, y), vec2(wd, px(46.0)));
        let mut so = widgets::Segmented::new(&labels, Some(sel));
        so.size = 13.0;
        so.pad = 4.0;
        so.r = 14.0;
        so.inner_r = 10.0;
        let (_, clicked) = widgets::segmented(ui, seg, "set-nam-level", &so);
        if let Some(i) = clicked {
            let v = LEVELS.get(i).map(|l| l.2).unwrap_or((dbu + 1.0).round());
            self.acts.push(format!("nam:level:{v}"));
        }
        let y = seg.max.y + px(12.0);
        // (the 1 dB steps only for a custom level: the presets are the switch above)
        match level_preset(dbu) {
            Some(i) => {
                caption_lines(&p, LEVELS[i].1, x, y + px(4.0), wd, 13.0, 1);
            }
            None => {
                self.stepper(
                    ui,
                    x,
                    y,
                    wd,
                    ("\u{2212} 1 dB", "", "nam:levelstep:-1"),
                    &level_label(dbu),
                    ("+ 1 dB", "", "nam:levelstep:1"),
                );
                caption_lines(
                    &p,
                    "custom: what your interface's manual gives as its maximum input level",
                    x,
                    y + px(46.0) + px(6.0),
                    wd,
                    12.0,
                    1,
                );
            }
        }
        // level matching and the setup again
        let x2 = c2.min.x + pad;
        let (n, trimmed) =
            captures::with(|l| (l.items.len(), l.items.iter().filter(|i| i.trim.is_some()).count()));
        let y2 = self.heading(&p, "LEVEL MATCHING", x2, c2.min.y + pad, None, "", "");
        let y2 = caption_lines(
            &p,
            &format!(
                "Each capture is measured once against the quickRS model it stands in for, so switching MODELLED and \
                 NAM keeps the level, and a gain ladder's steps sit together. {trimmed} of {n} measured."
            ),
            x2,
            y2,
            wd,
            13.0,
            3,
        ) + px(12.0);
        let measuring = self.nam.measuring.is_some();
        let mw = widgets::button_width(&ctx, "Measure every capture again", "", 13.0, false);
        self.button(
            ui,
            Rect::from_min_size(pos2(x2, y2), vec2(mw, px(42.0))),
            if measuring {
                "Measuring\u{2026}"
            } else {
                "Measure every capture again"
            },
            "",
            "nam:measure",
            ButtonStyle {
                size: 13.0,
                r: Some(12.0),
                enabled: !measuring && n > 0,
                ..Default::default()
            },
        );
        let y2 = y2 + px(42.0) + px(22.0);
        let y2 = self.heading(&p, "THE NAM SETUP", x2, y2, None, "", "");
        let rw = widgets::button_width(&ctx, "Run the NAM setup again", "", 13.0, false);
        self.button(
            ui,
            Rect::from_min_size(pos2(x2, y2), vec2(rw, px(42.0))),
            "Run the NAM setup again",
            "",
            "nam:rerun",
            ButtonStyle {
                size: 13.0,
                r: Some(12.0),
                plain: true,
                ..Default::default()
            },
        );
        c1.max.y.max(c2.max.y)
    }

    /// Your captures: how many and where, Add / Open the folder / Read again, the newest (or all) with their details.
    fn nam_library_card(
        &mut self,
        ui: &mut Ui,
        st: &AppState,
        body: Rect,
        top: f32,
        pad: f32,
        full: f32,
    ) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let all = self.folds.is_open("nam_all");
        let mut items: Vec<captures::Item> = captures::with(|l| l.here().cloned().collect());
        items.sort_by(|a, b| b.added.total_cmp(&a.added));
        let n = items.len();
        let shown = if all { n } else { n.min(8) };
        let row_h = px(40.0);
        let detail_h = px(19.0) * 4.0 + px(12.0);
        let open = self
            .nam
            .open
            .filter(|id| items.iter().take(shown).any(|i| i.id == *id));
        let list_h = shown.max(1) as f32 * row_h + if open.is_some() { detail_h } else { 0.0 };
        let more_h = if n > 8 { px(44.0) } else { 0.0 };
        let folder = captures::folder();
        // the keys: the folder's, files, then what's worth doing now (pictures, space, hidden ones)
        let mut keys: Vec<(String, &str, bool)> = Vec::new();
        if folder.is_some() {
            keys.push(("Change the folder\u{2026}".into(), "nam:choose", false));
            keys.push(("Open it".into(), "nam:folder", true));
            keys.push(("Look for new files".into(), "nam:rescan", true));
        } else {
            keys.push(("Choose your NAM folder\u{2026}".into(), "nam:choose", false));
        }
        keys.push(("Add files\u{2026}".into(), "nam:addfiles", true));
        if tone3000::client_id(&st.config).is_some() && captures::lacking_words() > 0 {
            keys.push(("Get their pictures".into(), "nam:pictures", true));
        }
        let (copies, bytes) = captures::with(|l| l.copies());
        if captures::with(|l| l.hidden()) > 0 {
            keys.push(("Show hidden ones again".into(), "nam:unhide", true));
        }
        // (they wrap: laid out first, for the card's height)
        let mut spots = Vec::new();
        let (mut kx, mut ky) = (0.0, 0.0);
        for (label, ..) in &keys {
            let bw = widgets::button_width(&ctx, label, "", 13.0, false);
            if kx > 0.0 && kx + bw > full {
                kx = 0.0;
                ky += px(50.0);
            }
            spots.push((kx, ky, bw));
            kx += bw + px(12.0);
        }
        let keys_h = ky + px(42.0);
        // (copies from before captures played from the player's folder: a quiet line under the list, while there are any)
        let copies_h = if copies > 0 { px(46.0) } else { 0.0 };
        let card = Rect::from_min_size(
            pos2(body.min.x, top),
            vec2(
                body.width(),
                2.0 * pad + Self::h_heading(&ctx) + px(26.0) + keys_h + px(14.0) + list_h + more_h + copies_h,
            ),
        );
        paint::card(&p, card, 24.0, false);
        let x = card.min.x + pad;
        let y = self.heading(
            &p,
            &format!("YOUR CAPTURES ({n})"),
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "amps, pedals, cabs, reverbs and studio gear",
            "",
        );
        text::draw(
            &p,
            &folder_words(folder.as_deref()),
            pos2(x, y),
            Align2::LEFT_TOP,
            Style::new(13.0, 600, th.text_2),
            Some(full),
        );
        if captures::folder::progress().is_some()
            || matches!(tone3000::filling(), tone3000::Filling::Going(..))
        {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        let y = y + px(26.0);
        for ((label, action, plain), (kx, ky, bw)) in keys.iter().zip(spots) {
            self.button(
                ui,
                Rect::from_min_size(pos2(x + kx, y + ky), vec2(bw, px(42.0))),
                label,
                "",
                action,
                ButtonStyle {
                    size: 13.0,
                    r: Some(12.0),
                    plain: *plain,
                    ..Default::default()
                },
            );
        }
        let y = y + keys_h - px(42.0);
        let mut y = y + px(42.0) + px(14.0);
        if n == 0 {
            caption_lines(
                &p,
                "None yet: choose the folder your .nam and .wav files are in, or pick some on TONE3000 below.",
                x,
                y + px(2.0),
                full,
                13.0,
                2,
            );
        }
        for it in items.iter().take(shown) {
            let r = Rect::from_min_size(pos2(x, y), vec2(full, row_h));
            p.hline(r.min.x..=r.max.x, r.min.y, (1.0, th.divider));
            let cy = centre_y(r);
            let kind = it.kind.one().to_lowercase();
            let pic = Rect::from_min_size(pos2(r.min.x + px(2.0), cy - px(16.0)), vec2(px(44.0), px(32.0)));
            let image = captures::with(|l| l.picture(it));
            crate::player::board::captures::browse::thumb(&p, pic, px(5.0), image.as_deref(), it.kind);
            let nr = text::draw(
                &p,
                &it.name,
                pos2(pic.max.x + px(10.0), cy),
                Align2::LEFT_CENTER,
                Style::new(14.0, 700, th.text),
                Some(full * 0.5),
            );
            text::draw(
                &p,
                &format!("{kind}{}", if it.bass { ", bass" } else { "" }),
                pos2(nr.max.x + px(12.0), cy),
                Align2::LEFT_CENTER,
                Style::new(12.0, 600, th.caption),
                None,
            );
            let rw = widgets::button_width(&ctx, "Remove", "", 12.0, false);
            let dw = widgets::button_width(&ctx, "Details", "", 12.0, false) + px(18.0);
            let style = ButtonStyle {
                size: 12.0,
                r: Some(11.0),
                plain: true,
                ..Default::default()
            };
            self.button(
                ui,
                Rect::from_min_size(pos2(r.max.x - rw, cy - px(15.0)), vec2(rw, px(30.0))),
                "Remove",
                "",
                &format!("nam:askremove:{}", it.id),
                style,
            );
            self.button(
                ui,
                Rect::from_min_size(
                    pos2(r.max.x - rw - px(8.0) - dw, cy - px(15.0)),
                    vec2(dw, px(30.0)),
                ),
                "Details",
                "",
                &format!("nam:open:{}", it.id),
                ButtonStyle {
                    active: open == Some(it.id),
                    ..style
                },
            );
            y += row_h;
            if open == Some(it.id) {
                let lines = capture_details(it);
                let mut ly = y + px(2.0);
                for l in lines.iter().take(4) {
                    ly = text::draw(
                        &p,
                        l,
                        pos2(x + px(20.0), ly),
                        Align2::LEFT_TOP,
                        Style::new(13.0, 600, th.text_2),
                        Some(full - px(24.0)),
                    )
                    .max
                    .y + px(3.0);
                }
                y += detail_h;
            }
        }
        if n > 8 {
            let label = if all {
                "Show the newest 8".to_string()
            } else {
                format!("Show all {n}")
            };
            let bw = widgets::button_width(&ctx, &label, "", 13.0, false);
            self.button(
                ui,
                Rect::from_min_size(pos2(x, y + px(8.0)), vec2(bw, px(36.0))),
                &label,
                "",
                "fold:nam_all",
                ButtonStyle {
                    size: 13.0,
                    r: Some(12.0),
                    plain: true,
                    ..Default::default()
                },
            );
        }
        if copies > 0 {
            let label = "Delete old copies";
            let bw = widgets::button_width(&ctx, label, "", 12.0, false);
            let cy = y + more_h + px(8.0) + px(16.0);
            self.button(
                ui,
                Rect::from_min_size(pos2(x + full - bw, cy - px(15.0)), vec2(bw, px(30.0))),
                label,
                "",
                "nam:askcopies",
                ButtonStyle {
                    size: 12.0,
                    r: Some(11.0),
                    plain: true,
                    ..Default::default()
                },
            );
            text::draw(
                &p,
                &old_copies_words(copies, bytes),
                pos2(x, cy),
                Align2::LEFT_CENTER,
                Style::new(12.0, 600, th.caption),
                Some(full - bw - px(16.0)),
            );
        }
        card.max.y
    }
}

/// The line about the copies quickRS made before captures played from the player's folder.
fn old_copies_words(n: usize, bytes: u64) -> String {
    format!(
        "quickRS still has old copies of {n} capture{} it no longer needs ({}).",
        if n == 1 { "" } else { "s" },
        megabytes(bytes)
    )
}

/// The guided setup's words for a step, a paragraph each (What it is has the intro's own words and picture).
fn step_words(step: Step, use_nam: Option<bool>) -> &'static [&'static str] {
    match step {
        Step::About => &[],
        Step::Get => &[
            "quickRS doesn't come with captures. Choose them on TONE3000 and quickRS downloads the ones you pick, or \
             bring your own files. Either way they join your captures, and you can add more any time.",
        ],
        Step::Songs => &[
            "When a song starts, its tone is built from the gear it names. Your captures can stand in for that gear \
             where you have one.",
        ],
        Step::Done if use_nam == Some(false) => &[
            "Songs play on quickRS's own models. Settings › Tone › NAM captures keeps everything NAM: turn it on, add \
             captures or change the input level any time.",
        ],
        Step::Done => &[
            "Everything here stays in Settings › Tone › NAM captures to change later: captures for songs, TONE3000, \
             your captures and their details, and the input level they're driven at.",
        ],
    }
}

/// A capture's details, a line each: what it is (architecture, rate, size), what it was captured from, what it
/// sounds like of ours, its level.
pub fn capture_details(it: &captures::Item) -> Vec<String> {
    let info = qrs_audio::board::nam::capture_info(it.id);
    let mut out = Vec::new();
    let mut file: Vec<String> = Vec::new();
    match (&info, it.kind) {
        (Some(i), _) => {
            file.push(format!("Architecture {}", arch_label(&i.architecture)));
            if i.rate > 0.0 {
                file.push(format!("{} kHz", (i.rate / 100.0).round() / 10.0));
            }
        }
        (None, Kind::Ir) => file.push("Impulse response (a cab)".into()),
        (None, Kind::Space) => file.push("Impulse response (a room, reverb or echo)".into()),
        (None, _) => file.push("Not loaded (the file is missing or can't run here)".into()),
    }
    if let Some(s) = &it.size {
        file.push(format!("{s} size"));
    }
    if !it.kind.is_ir() && it.kind != Kind::Studio {
        match it.cab.or(info.as_ref().and_then(|i| i.includes_cab)) {
            Some(true) => file.push("cab included".into()),
            Some(false) => file.push("no cab: plays into a cab".into()),
            None => {}
        }
    }
    out.push(file.join(" \u{b7} "));
    let mut from: Vec<String> = Vec::new();
    if let Some(g) = it.gear.clone().or(info.as_ref().and_then(|i| i.gear.clone())) {
        from.push(format!("Captured from {g}"));
    }
    if let Some(c) = it
        .creator
        .clone()
        .or(info.as_ref().and_then(|i| i.modeled_by.clone()))
    {
        from.push(format!("by {c}"));
    }
    if it.source == "tone3000" {
        from.push(match &it.licence {
            Some(l) => format!("TONE3000 \u{b7} {}", captures::licence_name(l)),
            None => "TONE3000".into(),
        });
    }
    if from.is_empty() {
        from.push("Added from a file".into());
    }
    out.push(from.join(" \u{b7} "));
    let like = it
        .skin
        .as_deref()
        .and_then(qrs_audio::board::catalog::find)
        .map(|s| format!("Sounds like our {}", qrs_audio::board::MODELS[s].name))
        .unwrap_or_else(|| "Sounds like: no model of ours matched".into());
    out.push(like);
    out.push(match it.trim {
        Some(tr) => format!("Level matched: {tr:+.1} dB against our model"),
        None => "Level not measured yet".into(),
    });
    out
}

/// A line about the player's NAM folder: which it is, and what's going on with it.
fn folder_words(folder: Option<&std::path::Path>) -> String {
    let Some(f) = folder else {
        return "No folder chosen yet: quickRS keeps what you add.".into();
    };
    if let Some((n, of)) = captures::folder::progress() {
        return format!("Looking through your folder: {n} of {of}");
    }
    if let tone3000::Filling::Going(n, of) = tone3000::filling() {
        return format!("Getting pictures from TONE3000: {n} of {of}");
    }
    let at = f.display();
    if captures::with(|l| l.offline) {
        return format!("Can't reach {at}: is its drive connected? Your captures come back when it is.");
    }
    match captures::folder::last() {
        Some(s) if !s.added.is_empty() || !s.failed.is_empty() => format!("{at} \u{b7} {}", s.words()),
        _ => format!("{at} \u{b7} new files show up by themselves"),
    }
}

/// A size as people say it.
fn megabytes(b: u64) -> String {
    let mb = b as f64 / 1e6;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0)
    } else {
        format!("{} MB", mb.ceil() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(name: &str, json: &str) -> Config {
        let dir = std::env::temp_dir().join(format!("qrs-nampage-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("config.json");
        std::fs::write(&p, json).unwrap();
        Config::load(&p)
    }

    #[test]
    fn set_up_or_not() {
        // never asked: the page's own setup
        assert!(!is_set_up(&cfg("new", "{}")));
        // the first-time setup's no: not set up (the page offers the setup)
        assert!(!is_set_up(&cfg(
            "no",
            r#"{"nam_setup": "no", "nam_songs": false}"#
        )));
        // its yes: set up
        assert!(is_set_up(&cfg("yes", r#"{"nam_setup": "yes"}"#)));
        // this page's setup finished, with a no too: the management page
        assert!(is_set_up(&cfg(
            "done",
            r#"{"nam_setup": "no", "nam_page": "done"}"#
        )));
    }

    #[test]
    fn the_setups_steps() {
        // four steps, the same whatever the answer: no answer skips your own files any more (P54.16)
        assert_eq!(Step::About.next(), Step::Get);
        assert_eq!(Step::Get.next(), Step::Songs);
        assert_eq!(Step::Songs.next(), Step::Done);
        assert_eq!(Step::Done.next(), Step::Done);
        assert_eq!(Step::Done.back(), Step::Songs);
        assert_eq!(Step::About.back(), Step::About);
        for s in Step::ALL {
            assert_eq!(Step::parse(s.key()), Some(s));
            assert_eq!(step_words(s, Some(true)).is_empty(), s == Step::About);
        }
        // the old steps' names (screenshots, links) open the step that has them now
        for old in ["account", "suggest", "files"] {
            assert_eq!(Step::parse(old), Some(Step::Get));
        }
    }

    #[test]
    fn the_reference_level() {
        assert_eq!(
            input_dbu(&cfg("dbu0", "{}")),
            12.0,
            "today's behaviour by default"
        );
        assert_eq!(input_dbu(&cfg("dbu4", r#"{"nam_input_dbu": 4}"#)), 4.0);
        assert_eq!(input_dbu(&cfg("dbu99", r#"{"nam_input_dbu": 99}"#)), 30.0);
        assert_eq!(level_preset(12.0), Some(0));
        assert_eq!(level_preset(-7.78), Some(2));
        assert_eq!(level_preset(9.0), None);
        assert_eq!(level_label(-7.78), "\u{2212}10 dBV");
        assert_eq!(level_label(9.0), "+9 dBu");
        assert_eq!(level_label(-3.0), "\u{2212}3 dBu");
        // the setting's effect on a capture trained at +12 dBu: the consumer level drives it ~19.8 dB softer
        use qrs_audio::board::nam::input_gain;
        let g = |dbu: f32| 20.0 * input_gain(dbu, Some(12.0)).log10();
        assert!(g(input_dbu(&cfg("dbu12", "{}"))).abs() < 1e-4);
        assert!((g(LEVELS[1].2) + 8.0).abs() < 1e-4);
        assert!((g(LEVELS[2].2) + 19.78).abs() < 1e-3);
    }

    #[test]
    fn words_for_people() {
        assert_eq!(arch_label("SlimmableContainer"), "A2");
        assert_eq!(arch_label("WaveNet"), "A1 (WaveNet)");
        assert_eq!(key_hint("t3k_pub_abcdef1234"), "t3k_pub_\u{2026}1234");
        // RS, not the full name, in what the page says (D138)
        for s in Step::ALL {
            for w in step_words(s, Some(true)).iter().chain(step_words(s, Some(false))) {
                assert!(!w.contains("Rocksmith"), "{w}");
                // one name (D311): never the old ones
                assert!(!w.contains("Amp captures") && !w.contains("Real-gear"), "{w}");
            }
        }
        for w in [namintro::LEAD, namintro::QUIET] {
            assert!(!w.contains("never downloads"), "true copy (D312): {w}");
        }
    }
}
