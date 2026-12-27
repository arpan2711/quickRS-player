//! The first-time setup's panel (P23.14, owner request; new code, no Python source): a modal panel over the app,
//! the size of Settings', with the steps along its top (Your songs, Your guitar (Your bass once Bass is picked),
//! Done; P54.8, D230), the page's words and controls on the left, a picture of what it's about on the right, and
//! Close / Back / Skip / Next at the bottom (Esc, Backspace, S, Enter). The summary's one row of extras opens the
//! optional pages (NAM captures, Look, Note widget: a click or 1-3, D1047), each with one way out: back
//! to the summary. `setup.rs` has the pages and their logic.
//!
//! It runs on Settings' own pieces, held in a `SettingsView` of its own: the guitar page runs the guided guitar
//! setup (`guide.rs`) in the panel, the folders page the Library page's actions and key boxes, the switches
//! the Audio page's actions, so everything is saved exactly as Settings saves it.

use qrs_ui::tip::TipExt;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Align2, CursorIcon, Event, Key, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use qrs_ui::keys::{CapOn, keycap};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::{self, ThemeName, t};
use qrs_ui::units::{px, px_line};
use qrs_ui::widgets::{self, ButtonStyle, interact};

use super::guide::GuideExit;
use super::library::{key_box_id, text_box};
use super::turbobox;
use super::{SettingsView, centre_y, line_h, snap};
use crate::calibrate;
use crate::drawn::{self, Thing};
use crate::guitar_setup::{Mark, Step};
use crate::keyfile::{self, KeyState};
use crate::player::PlayerView;
use crate::setup::{self as fs, Flow, Page, Pic};
use crate::state::AppState;
use crate::still::{Axe, SCENE};

/// The first-time setup under way.
pub struct FirstSetup {
    pub flow: Flow,
    /// Settings' pieces: the guided guitar setup, the key boxes, the folder and device actions, their messages.
    view: SettingsView,
    /// Set when the panel should close (the app drops it).
    pub closed: bool,
    /// Set with `closed`: Done's "Open the amp room".
    pub room: bool,
    /// Set with `closed`: Done's "Play an easy song", that song's row (the app opens it).
    pub play: Option<usize>,
    /// Done's song, and what it was worked out from (the library's and user data's versions, bass).
    song: Option<((u64, u64, bool), Option<(usize, bool)>)>,
    /// The songs page's "What are these?" and "Convert to feedpaks" folds opened by hand.
    what_open: bool,
    convert_open: bool,
    /// Screenshots: a page made up as it would look (nothing is saved).
    staged: bool,
    acts: Vec<String>,
    /// NAM captures (P36.7, D312): the answer while staged (screenshots save nothing).
    nam_staged: Option<bool>,
    /// NAM captures: Get captures for my songs was pressed (the page shows TONE3000 and your files, not the intro).
    nam_getting: bool,
    /// Opened on an extra from Settings (`at`): leaving it closes the panel, and nothing is recorded.
    only_extra: bool,
    turbo: TurboPick,
    /// Screenshots: the summary with nothing left to do.
    all_done: bool,
    /// The songs page's key boxes shown ("Type them in…"; always while a keys file reads badly).
    keys_open: bool,
    /// Keys were found and "Change keys…" was pressed: the three key buttons shown (P54.13: folded when found).
    keys_change: bool,
}

/// The themes' words on the look page.
fn theme_words(t: ThemeName) -> &'static str {
    match t {
        ThemeName::Midnight => "Dark, deep blue. The default.",
        ThemeName::Graphite => "Dark grey, a little warm.",
        ThemeName::Black => "Near-black, for a dark room.",
        ThemeName::Daylight => "Light, for a bright room.",
    }
}

/// A page's words under its heading, a paragraph each, for what you play (`inst`).
fn intro(page: Page, inst: qrs_analysis::instrument::Instrument) -> Vec<String> {
    let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<String>>();
    let n = inst.noun();
    match page {
        Page::Look => v(&["Four looks, the same app. Pick one and the whole app changes as you pick."]),
        Page::Guitar => vec![
            format!(
                "quickRS listens to your {n}: it scores your playing and plays it through its amps and pedals. \
                 Short steps set it up: a level check, a strum or two, the open strings and more."
            ),
            format!("About two minutes. Have your {n} plugged in and tuned."),
        ],
        Page::Widget => v(&[
            "A small window that stays on top of everything and shows the note and key when you play outside a \
             song: the note, how in tune it is, and the key you seem to be in. Its menu adds the key's scale over \
             the neck, and more.",
            "Great with two screens, or if you don't mind it floating over your one screen. Drag it where you \
             like; right-click it for its menu.",
        ]),
        Page::Folders => v(&["Songs are .psarc or .feedpak files."]),
        // (the intro's own words and picture: `page_nam`, D312)
        Page::Nam => Vec::new(),
        // (its line depends on what's left: `draw_page`)
        Page::Done => Vec::new(),
    }
}

/// Whether the output plays through ASIO now.
fn asio_out(st: &AppState) -> bool {
    output_mode(st).is_some_and(|m| m == "ASIO")
}

fn output_mode(st: &AppState) -> Option<String> {
    st.audio
        .as_ref()
        .and_then(|a| a.engine.status().output)
        .map(|o| o.mode)
}

/// How long a sound device gets to open for Turbo before it counts as refused.
const TURBO_GRACE: Duration = Duration::from_secs(4);

/// What Turbo's box on the guitar page has been through (D1117).
#[derive(Default)]
struct TurboPick {
    /// Screenshots: on or off as it's staged.
    staged: bool,
    /// The wait before it was switched on.
    before: Option<f64>,
    /// Switched here, and when it was last switched on.
    touched: bool,
    asked: Option<Instant>,
    refused: bool,
}

/// Whether Turbo is switched on.
fn low_latency_on(st: &AppState) -> bool {
    st.audio
        .as_ref()
        .map(|a| a.prefs().exclusive)
        .unwrap_or_else(|| fs::low_latency(&st.config))
}

/// What the picture beside a page shows, under it.
fn pic_caption(pic: Pic) -> &'static str {
    match pic {
        Pic::Guitar => "The setup checks each step and says what to change, in plain words",
        Pic::Widget => "The note widget, over whatever else is on your screen",
        Pic::Folders => "A folder of songs becomes your library",
    }
}

impl FirstSetup {
    /// The setup from its first page (a first run, Settings' button or Home's Getting started), on the current
    /// settings: nothing changes until you change it.
    pub fn new() -> FirstSetup {
        FirstSetup {
            flow: Flow::default(),
            view: SettingsView::new("sound"),
            closed: false,
            room: false,
            play: None,
            song: None,
            what_open: false,
            convert_open: false,
            staged: false,
            acts: Vec::new(),
            nam_staged: None,
            nam_getting: false,
            only_extra: false,
            turbo: TurboPick::default(),
            all_done: false,
            keys_open: false,
            keys_change: false,
        }
    }

    /// The setup opened on a page (Settings > Tone's Suggested captures opens it on Use NAM?): an extra opens on
    /// its own, and leaving it closes the panel.
    pub fn at(page: &str) -> FirstSetup {
        let mut s = FirstSetup::new();
        if let Some(p) = Page::parse(page) {
            s.flow.go(p);
            s.only_extra = p.is_extra();
        }
        s
    }

    #[cfg(feature = "shots")]
    /// Screenshots: a page ("folders", "folders_keys" with the key boxes open, "guitar", "guitar_<step>" for a step
    /// of the guitar setup in it, "guitar_cable" for a Real Tone Cable's first part,
    /// "guitar_turbo" with Turbo on, "done", "done_all" with nothing
    /// left to do, and the extras "look", "widget", "nam", "nam_yes") made up as it would look.
    pub fn staged(page: &str) -> FirstSetup {
        let mut s = FirstSetup::new();
        s.staged = true;
        let (p, step) = match page.split_once('_') {
            Some((p, step)) => (p, Step::parse(step)),
            None => (page, None),
        };
        let p = Page::parse(p).unwrap_or(Page::Folders);
        // (the pages before it shown as done; an extra over the summary, every step done)
        let k = if p.is_extra() {
            s.flow.pages().len() - 1
        } else {
            s.flow.pages().iter().position(|q| *q == p).unwrap_or(0)
        };
        for _ in 0..k {
            s.flow.next();
        }
        s.flow.open_extra(p);
        s.all_done = page == "done_all";
        s.turbo.staged = page == "guitar_turbo";
        if p == Page::Nam {
            // ("nam_yes": Get captures pressed: TONE3000 and your files)
            s.nam_staged = (page == "nam_yes").then_some(true);
            s.nam_getting = page == "nam_yes";
            s.view.nam_staged(true);
        } else if page == "folders_keys" {
            s.keys_open = true;
        } else if page == "folders_convert" {
            s.convert_open = true;
        } else if page == "guitar_cable" {
            s.view.open_guide_embedded(Step::Level, true);
            s.view.guide_for_cable(true);
        } else if let Some(step) = step {
            s.view.open_guide_embedded(step, true);
        }
        s
    }

    pub fn say(&mut self, msg: impl Into<String>) {
        self.view.say(msg);
    }

    /// The page showing (the note widget shows itself on its own page).
    pub fn page(&self) -> Page {
        self.flow.shown()
    }

    // -- input --------------------------------------------------------------------------------------------------
    pub fn handle(&mut self, st: &mut AppState, ev: &Event) {
        let typing = st.ctx.memory(|m| {
            m.focused()
                .is_some_and(|id| id == key_box_id("psarc") || id == key_box_id("sng"))
        });
        if typing {
            return;
        }
        if self.view.setup.is_some() {
            self.view.guide_key(ev);
            return;
        }
        let Event::Key {
            key, pressed: true, ..
        } = ev
        else {
            return;
        };
        let page = self.flow.shown();
        let extra = page.is_extra();
        let act = match key {
            Key::Escape => Some("close".to_string()),
            Key::Enter | Key::ArrowRight if extra => Some("back".into()),
            // (Done's Enter is its main button: a song, or the amp room with none)
            Key::Enter if page == Page::Done => Some("main".into()),
            Key::A if page == Page::Folders => Some("addfolder".into()),
            Key::K if page == Page::Folders && self.find_shown(st) => Some("findkeys".into()),
            Key::Enter | Key::ArrowRight => Some(if self.flow.is_last() {
                "finish".into()
            } else {
                "next".into()
            }),
            Key::Backspace | Key::ArrowLeft => Some("back".into()),
            Key::S if !self.flow.is_last() && !extra => Some("skip".into()),
            Key::Space if page == Page::Widget => Some("notewidget".into()),
            Key::Num1 if page == Page::Nam => Some("nam:no".into()),
            Key::Num2 if page == Page::Nam => Some("nam:yes".into()),
            Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 if page == Page::Look => {
                let i = match key {
                    Key::Num1 => 0,
                    Key::Num2 => 1,
                    Key::Num3 => 2,
                    _ => 3,
                };
                ThemeName::ALL.get(i).map(|n| format!("theme:{}", n.key()))
            }
            // (the summary's extras, by the figures on them)
            Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 if page == Page::Done => {
                let i = *key as usize - Key::Num1 as usize;
                fs::extras().get(i).map(|p| format!("extra:{}", p.key()))
            }
            _ => None,
        };
        if let Some(a) = act {
            self.acts.push(a);
        }
    }

    // -- actions ------------------------------------------------------------------------------------------------
    fn act(&mut self, st: &mut AppState, player: Option<&mut PlayerView>, name: &str) {
        let (verb, arg) = name.split_once(':').unwrap_or((name, ""));
        match verb {
            "next" if self.flow.shown() == Page::Guitar && !guitar_ready(st) => {
                self.turbo_seen(st);
                self.start_guitar(st);
            }
            "next" => self.flow.next(),
            // (the guitar page's Turbo box, D1117)
            "turbo" => self.pick_turbo(st, player, arg),
            "skip" => self.flow.skip(),
            "back" => {
                self.flow.back();
            }
            "go" => {
                if let Some(p) = Page::parse(arg) {
                    self.flow.go(p);
                }
            }
            "extra" => {
                if let Some(p) = Page::parse(arg) {
                    self.flow.open_extra(p);
                }
            }
            "keysopen" => self.keys_open = !self.keys_open,
            "keyschange" => self.keys_change = true,
            "guitar" => self.start_guitar(st),
            // (the Done page's Finish my guitar setup: straight to the part that's left, P54.39d)
            "guitarleft" => {
                self.flow.go(Page::Guitar);
                self.view.open_guide_embedded(Step::Calibrate, self.staged);
                self.view.guide_for_cable(super::guide::real_tone_cable(st));
            }
            "instrument" => set_instrument(st, qrs_analysis::instrument::Instrument::parse(arg)),
            "nam" if arg == "yes" || arg == "no" => {
                let on = arg == "yes";
                if self.staged {
                    self.nam_staged = Some(on);
                } else {
                    fs::set_nam(&mut st.config, on);
                    st.save_config();
                }
            }
            // the intro's three ways (D312): get captures (TONE3000 and your files), add your own now, not now
            "namget" => {
                self.act(st, player, "nam:yes");
                self.nam_getting = true;
            }
            "namown" => {
                self.act(st, None, "nam:yes");
                self.nam_getting = true;
                self.view.act(st, player, "nam:addfiles");
            }
            "namnot" => {
                self.act(st, player, "nam:no");
                self.nam_getting = false;
                self.flow.next();
            }
            "namintro" => self.nam_getting = false,
            "close" => self.close(st),
            "finish" => self.finish(st),
            "main" => match self.done_song(st) {
                Some((g, _)) => self.act(st, player, &format!("play:{g}")),
                None if st.scanning() => self.finish(st),
                None => self.act(st, player, "room"),
            },
            "play" => {
                if let Ok(g) = arg.parse() {
                    self.finish(st);
                    self.play = Some(g);
                }
            }
            "whatsongs" => self.what_open = !self.what_open,
            "convertfold" => self.convert_open = !self.convert_open,
            "room" => {
                self.finish(st);
                self.room = true;
            }
            "theme" => {
                if !self.staged {
                    st.apply_theme(ThemeName::parse(arg));
                }
            }
            "rsmods" => crate::update::open_url(keyfile::RSMODS_PAGE),
            "addrsdlc" => {
                if let Some(d) = st.key_find.rs_dlc.take() {
                    match st.add_folder(&d) {
                        Ok(msg) => self.view.say(msg),
                        Err(e) => self.view.say(e),
                    }
                }
            }
            "songsdefault" => {
                let dir = fs::default_songs_dir(&st.data.root);
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    self.view.say(format!("Couldn't make {}: {e}", dir.display()));
                    return;
                }
                match st.add_folder(&dir) {
                    Ok(_) => self.view.say(format!(
                        "Made {}: put your feedpaks or psarc files in it",
                        dir.display()
                    )),
                    Err(e) => self.view.say(e),
                }
            }
            // the switches: through the engine as Settings > Audio does (with no engine, saved for the next start)
            "exclusive" if st.audio.is_none() => {
                let on = !fs::low_latency(&st.config);
                fs::set_low_latency(&mut st.config, on);
                st.save_config();
            }
            "notewidget" => {
                let on = !fs::note_widget(&st.config);
                fs::set_note_widget(&mut st.config, on);
                self.view.changed(st, player);
            }
            "openfolder" => {
                if let Some(d) = st.dirs.first() {
                    crate::recording::open_dir(d);
                }
            }
            // Settings' own: the switches, the folders, the keys
            _ => self.view.act(st, player, name),
        }
    }

    /// The Turbo box's answer: "on", "off", or "refused" (the sound device wouldn't: switched off again, so it doesn't
    /// come on by itself another day).
    fn pick_turbo(&mut self, st: &mut AppState, player: Option<&mut PlayerView>, arg: &str) {
        let on = arg == "on";
        if self.staged {
            self.turbo.staged = on;
            return;
        }
        let was = low_latency_on(st);
        if on && !was {
            let sides = super::fastout::sides(st);
            self.turbo.before = (sides.len() > 1).then(|| super::fastout::estimate(&sides).0);
        }
        self.turbo.asked = on.then(Instant::now);
        self.turbo.refused = arg == "refused";
        self.turbo.touched = true;
        if on != was {
            self.act(st, player, "exclusive");
        }
        st.config
            .set(super::fastout::OFFER_KEY, if on { "yes" } else { "no" });
        st.save_config();
    }

    /// What Turbo's box shows, None where this computer has no use for it.
    fn turbo_shown(&self, st: &AppState) -> Option<turbobox::Shown> {
        if self.staged {
            return turbobox::Shown::of(&turbobox::Now {
                windows: true,
                on: self.turbo.staged,
                before: Some(32.0),
                sides: if self.turbo.staged {
                    let side = |ms| super::fastout::Side { ms, shared: false };
                    vec![side(5.6), side(6.0)]
                } else {
                    super::fastout::STAGED_SIDES.to_vec()
                },
                ..Default::default()
            });
        }
        turbobox::Shown::of(&turbobox::Now {
            windows: cfg!(windows),
            asio: asio_out(st),
            on: low_latency_on(st),
            sides: super::fastout::sides(st),
            before: self.turbo.before,
            touched: self.turbo.touched,
            refused: self.turbo.refused,
        })
    }

    /// Whether the device has had its time to open for Turbo and is still sharing.
    fn turbo_refused(&self, on: bool, mode: Option<&str>) -> bool {
        on && mode == Some("WASAPI shared") && self.turbo.asked.is_some_and(|t| t.elapsed() >= TURBO_GRACE)
    }

    /// Turbo was asked about on the guitar page and left as it was: the answer kept, so the guitar setup's end doesn't
    /// ask again.
    fn turbo_seen(&self, st: &mut AppState) {
        if self.staged || self.turbo_shown(st).is_none() || super::fastout::answered(&st.config).is_some() {
            return;
        }
        let on = low_latency_on(st);
        st.config
            .set(super::fastout::OFFER_KEY, if on { "yes" } else { "no" });
        st.save_config();
    }

    /// The guided guitar setup in the panel; a Real Tone Cable's skips the parts it has no choice in (D231).
    fn start_guitar(&mut self, st: &AppState) {
        self.view.open_guide_embedded(Step::Input, self.staged);
        self.view.guide_for_cable(super::guide::real_tone_cable(st));
    }

    /// The songs page's Find my keys is on screen (K acts only then): not while found keys are folded away.
    fn find_shown(&self, st: &AppState) -> bool {
        !matches!(st.key_state, KeyState::Found { .. }) || self.keys_change || self.keys_open
    }

    /// Done's song and whether it's an easy one (`home::HomeView::first_song`), worked out once per library state.
    fn done_song(&mut self, st: &AppState) -> Option<(usize, bool)> {
        let key = (st.version, st.userdata.version, st.instrument().is_bass());
        match self.song {
            Some((k, s)) if k == key => s,
            _ => {
                let s = crate::home::HomeView::first_song(st);
                self.song = Some((key, s));
                s
            }
        }
    }

    /// Esc or Close: it doesn't open by itself again (Settings has it).
    fn close(&mut self, st: &mut AppState) {
        // (leaving the last page is finishing: nothing is left to resume)
        if self.flow.is_last() && self.flow.extra.is_none() && self.view.setup.is_none() && !self.only_extra {
            return self.finish(st);
        }
        self.closed = true;
        if self.staged || self.only_extra {
            return;
        }
        fs::record(&mut st.config, "skipped");
        st.save_config();
        st.say("First-time setup closed: you can run it again from Settings › About");
    }

    fn finish(&mut self, st: &mut AppState) {
        self.closed = true;
        if self.staged {
            return;
        }
        fs::record(&mut st.config, "done");
        st.save_config();
    }

    // -- drawing --------------------------------------------------------------------------------------------------
    /// The panel (with `draw` false, only the actions queued by keys: the frame the page under it is captured in).
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        st: &mut AppState,
        mut player: Option<&mut PlayerView>,
        area: Rect,
        draw: bool,
    ) {
        if draw {
            self.draw(ui, st, area);
        }
        for a in std::mem::take(&mut self.acts) {
            self.act(st, player.as_deref_mut(), &a);
        }
        // the guided setup's and the Library page's own buttons
        for a in std::mem::take(&mut self.view.acts) {
            self.act(st, player.as_deref_mut(), &a);
        }
        match self.view.guide_exit.take() {
            Some(GuideExit::Close) => self.close(st),
            Some(GuideExit::Back) => {}
            Some(GuideExit::Finish) => self.flow.next(),
            None => {}
        }
        // (an extra opened on its own from Settings: once it's left, the panel goes, nothing recorded)
        if self.only_extra && self.flow.extra.is_none() {
            self.closed = true;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(40));
    }

    fn draw(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let panel = SettingsView::panel_rect(area);
        // modal: clicks outside the panel do nothing (a stray click doesn't end a first run's setup)
        interact(ui, area, "first-setup-modal", Sense::click());
        // (a solid face under the glass: the page's words and covers would show through it)
        paint::rrect(&p, panel, px(30.0), th.base);
        paint::dialog(&p, panel, Some(30.0));
        let pad = px(28.0);
        let head = Rect::from_min_size(
            pos2(panel.min.x + pad, panel.min.y + pad),
            vec2(panel.width() - 2.0 * pad, px(46.0)),
        );
        let tr = text::draw(
            &p,
            "Set up quickRS",
            pos2(head.min.x, centre_y(head)),
            Align2::LEFT_CENTER,
            Style::new(26.0, 800, th.text),
            None,
        );
        if !self.only_extra {
            self.draw_steps(
                ui,
                st.instrument(),
                Rect::from_min_max(pos2(tr.max.x + px(28.0), head.min.y), head.max),
            );
        }
        let body = Rect::from_min_max(
            pos2(head.min.x, head.max.y + px(24.0)),
            pos2(head.max.x, panel.max.y - pad),
        );
        let mut child = ui.new_child(UiBuilder::new().max_rect(panel));
        child.set_clip_rect(panel.intersect(ui.clip_rect()));
        if self.view.setup.is_some() {
            // the guided guitar setup, in the panel (its own heading, footer and keys)
            self.view.draw_guide(&mut child, st, body);
        } else {
            self.draw_page(&mut child, st, body);
        }
        if let Some((msg, at)) = &self.view.message
            && at.elapsed() < Duration::from_secs(5)
        {
            widgets::toast(&p, msg, pos2(panel.center().x, panel.max.y - px(110.0)), "");
        }
    }

    /// The steps along the top: a well with a key each (the page on it raised), a light for each page left done
    /// (green) or skipped (amber); a click goes to it.
    fn draw_steps(&mut self, ui: &Ui, inst: qrs_analysis::instrument::Instrument, room: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let pages = self.flow.pages();
        let n = pages.len() as f32;
        let gap = px(4.0);
        let inner = px(5.0);
        let w = (px(190.0) * n + gap * (n - 1.0) + 2.0 * inner).min(room.width());
        let well = Rect::from_min_size(pos2(room.max.x - w, room.min.y), vec2(w, room.height()));
        paint::well(&p, well, 18.0);
        let pw = snap((w - 2.0 * inner - gap * (n - 1.0)) / n);
        for (i, pg) in pages.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(well.min.x + inner + i as f32 * (pw + gap), well.min.y + inner),
                vec2(pw, well.height() - 2.0 * inner),
            );
            let on = *pg == self.flow.page;
            if on {
                paint::raised(&p, r, Some(12.0), 3.0, Fill::Base, 0.0);
            }
            let resp = interact(ui, r, ("first-setup-step", i), Sense::click());
            let guide = self.view.setup.is_some();
            if resp.hovered() && !guide {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() && !guide {
                self.acts.push(format!("go:{}", pg.key()));
            }
            let c = pos2(r.min.x + px(16.0), centre_y(r));
            match (on, self.flow.mark(*pg)) {
                (true, _) => paint::led(&p, c, 9.0, th.accent),
                (_, Mark::Done) => paint::led(&p, c, 8.0, th.hit),
                (_, Mark::Skipped) => paint::led(&p, c, 8.0, th.warn),
                (_, Mark::Todo) => paint::lamp(&p, c, 8.0, false),
            }
            text::draw(
                &p,
                &format!("{}  {}", i + 1, pg.short_for(inst)),
                pos2(c.x + px(14.0), centre_y(r)),
                Align2::LEFT_CENTER,
                Style::new(
                    13.0,
                    if on { 800 } else { 600 },
                    if on {
                        th.accent_ink
                    } else if resp.hovered() {
                        th.text
                    } else {
                        th.text_2
                    },
                ),
                Some(r.max.x - c.x - px(18.0)),
            );
        }
    }

    /// A page: the footer, the words and controls at the left, the picture at the right (the look page: its three
    /// themes across).
    fn draw_page(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let page = self.flow.shown();
        let extra = page.is_extra();
        let (i, n) = self.flow.place();
        let last = self.flow.is_last() && !extra;
        // the footer: Close at the left; Back, Skip and Next (Finish on the last page) at the right
        let bh = px(46.0);
        let fy = body.max.y - bh;
        let bst = |primary: bool, enabled: bool| ButtonStyle {
            size: 14.0,
            r: Some(14.0),
            primary,
            enabled,
            ..Default::default()
        };
        // (on Done, Finish is Esc's key: one way out, not two)
        let cw = if last {
            0.0
        } else {
            widgets::button_width(&ctx, "Close", "Esc", 14.0, false)
        };
        if !last
            && widgets::button(
                ui,
                Rect::from_min_size(pos2(body.min.x, fy), vec2(cw, bh)),
                "first-setup-close",
                "Close",
                "Esc",
                bst(false, true),
            )
            .clicked()
        {
            self.acts.push("close".into());
        }
        let next_label = if extra {
            if self.only_extra {
                "Done"
            } else {
                "Back to the summary"
            }
        } else if last {
            "Finish"
        } else if page == Page::Guitar && !guitar_ready(st) {
            if st.instrument().is_bass() {
                "Set up my bass"
            } else {
                "Set up my guitar"
            }
        } else {
            "Next"
        };
        // (Done's own main button is the amber one; Finish stays quiet beside Back)
        let mut buttons = vec![(
            next_label,
            if last { "Esc" } else { "Enter" },
            if extra {
                "back"
            } else if last {
                "finish"
            } else {
                "next"
            },
            // (one amber key a page: on the NAM page its own "Get captures for my songs" is the one, P54.13)
            // (nor on the songs page while a folder's key is the amber one)
            !(last
                || (extra && page == Page::Nam)
                || (page == Page::Folders && (st.dirs.is_empty() || st.key_find.rs_dlc.is_some()))),
            true,
        )];
        if !last && !extra {
            buttons.push(("Skip", "S", "skip", false, true));
        }
        if !extra {
            buttons.push(("Back", "", "back", false, i > 0));
        }
        let mut right = body.max.x;
        for (label, key, act, primary, enabled) in buttons {
            let bw = widgets::button_width(&ctx, label, key, 14.0, false).max(px(110.0));
            let r = Rect::from_min_size(pos2(right - bw, fy), vec2(bw, bh));
            if widgets::button(ui, r, ("first-setup-btn", act), label, key, bst(primary, enabled)).clicked() {
                self.acts.push(act.to_string());
            }
            right = r.min.x - px(10.0);
        }
        let lx = body.min.x + cw + if last { 0.0 } else { px(18.0) };
        text::draw(
            &p,
            // (the page's one "change it later" line, here only: the body said it too, P54.13)
            &if extra {
                "Optional: if you're not sure, leave it as it is.".to_string()
            } else {
                page.later()
            },
            pos2(lx, fy + bh / 2.0),
            Align2::LEFT_CENTER,
            Style::new(13.0, 500, th.caption),
            Some((right - px(8.0) - lx).max(px(40.0))),
        );
        let content = Rect::from_min_max(body.min, pos2(body.max.x, fy - px(24.0)));
        // the left column: the step, the heading, the words, the page's controls, and where it is in Settings
        let full = matches!(page, Page::Look | Page::Done);
        let gap = px(36.0);
        let lw = if full || page == Page::Nam {
            content.width()
        } else if page == Page::Folders {
            snap(content.width() * 0.6)
        } else {
            snap(content.width() * 0.5)
        };
        let (x, w) = (content.min.x, lw);
        let cr = text::caps(
            &p,
            &if extra {
                "EXTRA  \u{b7}  OPTIONAL".to_string()
            } else {
                format!("STEP {} OF {n}", i + 1)
            },
            pos2(x, content.min.y),
            12.0,
            th.caption,
            Align2::LEFT_TOP,
            None,
        );
        // (what the summary has left: it's not "You're set" while there's something, D1047)
        let left = if page == Page::Done {
            self.left_to_do(st)
        } else {
            Vec::new()
        };
        let title_bottom = if page == Page::Nam {
            // (NAM's own mark before its title, D310)
            super::namintro::title(&p, pos2(x, cr.max.y + px(8.0)), 30.0, w)
        } else {
            text::draw(
                &p,
                if !left.is_empty() {
                    "Nearly there"
                } else {
                    page.title_for(st.instrument())
                },
                pos2(x, cr.max.y + px(8.0)),
                Align2::LEFT_TOP,
                Style::new(30.0, 800, th.text),
                Some(w),
            )
            .max
            .y
        };
        let mut y = title_bottom + px(10.0);
        let ist = Style::new(15.0, 500, th.text_2);
        let mut paras = intro(page, st.instrument());
        if page == Page::Folders && self.what_open {
            paras.push(SONGS_WORDS.into());
        }
        if page == Page::Done {
            paras.push(if left.is_empty() {
                "That's it: time to play.".into()
            } else {
                "You can play already. What's left can wait.".into()
            });
        }
        let mut end = pos2(x, y);
        // (the folders page is tight: its words in one line less)
        for (k, para) in paras.iter().enumerate() {
            if k > 0 {
                y += px(8.0);
            }
            for line in text::wrap(&ctx, para, ist, w) {
                let r = text::draw(&p, &line, pos2(x, y), Align2::LEFT_TOP, ist, None);
                if k == 0 {
                    end = r.max;
                }
                y = r.max.y;
            }
        }
        if page == Page::Folders {
            let label = if self.what_open { "Less" } else { "What are these?" };
            let bw = widgets::button_width(&ctx, label, "", 13.0, false);
            let h = px(30.0);
            // (beside the line when it fits, under it otherwise)
            let beside = end.x + px(8.0) + bw <= x + w && !self.what_open;
            let at = if beside {
                pos2(end.x + px(8.0), end.y - line_h(&ctx, 15.0) / 2.0 - h / 2.0)
            } else {
                pos2(x, y + px(4.0))
            };
            if widgets::button(
                ui,
                Rect::from_min_size(at, vec2(bw, h)),
                "first-setup-whatsongs",
                label,
                "",
                ButtonStyle {
                    size: 13.0,
                    r: Some(10.0),
                    plain: true,
                    ..Default::default()
                },
            )
            .clicked()
            {
                self.acts.push("whatsongs".into());
            }
            if !beside {
                y = at.y + h;
            }
        }
        y += px(20.0);
        let later_h = line_h(&ctx, 13.0);
        let ctl = Rect::from_min_max(pos2(x, y), pos2(x + w, content.max.y - later_h - px(14.0)));
        match page {
            Page::Look => self.page_look(ui, ctl),
            Page::Guitar => self.page_guitar(ui, st, ctl),
            Page::Widget => self.page_widget(ui, st, ctl),
            Page::Folders => self.page_folders(ui, st, ctl),
            Page::Nam => self.page_nam(ui, st, ctl),
            Page::Done => self.page_done(ui, st, Rect::from_min_max(ctl.min, content.max), &left),
        }
        // the picture, in a framed screen, with what it shows under it (not on the summary: its extras are there)
        if let Some(pic) = Pic::of(page) {
            let col = Rect::from_min_max(pos2(x + lw + gap, content.min.y), content.max);
            // (songs and guitar: drawn diagrams in the NAM page's style, in the theme's own inks; they were grey crops
            // of Settings with 6 px words, P54.39a, D574, round 3 M5)
            match diagram_nodes(pic, st.instrument()) {
                Some(nodes) => diagram(ui, st, &nodes, col, pic_caption(pic)),
                None => widget_picture(ui, col, pic_caption(pic)),
            }
        }
    }

    /// The themes: each a card with its picture, name and words, the one in use ringed; all four across where they
    /// fit, else two rows of two.
    fn page_look(&mut self, ui: &Ui, area: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let n = ThemeName::ALL.len();
        let gap = px(if n > 3 { 18.0 } else { 24.0 });
        let across = |cols: usize| snap((area.width() - (cols - 1) as f32 * gap) / cols as f32);
        let cols = if across(n) >= px(200.0) { n } else { n.div_ceil(2) };
        let rows = n.div_ceil(cols);
        let cw = across(cols);
        let now = theme::theme();
        // under the cards: the sidebar's pick (the logo by "quickRS") steps through the themes any time, with the
        // pick itself drawn in the line
        let pick_h = px(30.0);
        // the cards as tall as their picture and words (the pictures all one shape)
        let ipad = px(16.0);
        // (the words may take two lines on a narrow card)
        let text_h = line_h(&ctx, 18.0) + px(6.0) + 2.0 * line_h(&ctx, 13.0) + px(4.0);
        let aspect = drawn::MINI;
        let card_h = (2.0 * ipad + (cw - 2.0 * ipad) / aspect + px(12.0) + text_h)
            .min((area.height() - pick_h - px(22.0) - (rows - 1) as f32 * gap) / rows as f32);
        let ly = area.min.y + rows as f32 * card_h + (rows - 1) as f32 * gap + px(22.0);
        let lst = Style::new(14.0, 600, th.text_2);
        let a = text::draw(
            &p,
            "Click the",
            pos2(area.min.x + px(4.0), ly + pick_h / 2.0),
            Align2::LEFT_CENTER,
            lst,
            None,
        );
        let pr = Rect::from_min_size(pos2(a.max.x + px(6.0), ly), vec2(pick_h, pick_h));
        if let Some(tex) = crate::picks::pick(
            &ctx,
            if theme::is_dark() {
                "pick-gold"
            } else {
                "pick-graphite"
            },
        ) {
            paint::image(&p, tex, pr, egui::Color32::WHITE);
        }
        text::draw(
            &p,
            &format!(
                "pick at the top left, beside \"quickRS\" in the sidebar, to switch themes any time: {} in turn.",
                ThemeName::ALL.map(|n| n.label()).join(", ")
            ),
            pos2(pr.max.x + px(6.0), ly + pick_h / 2.0),
            Align2::LEFT_CENTER,
            lst,
            Some(area.max.x - pr.max.x - px(10.0)),
        );
        for (i, name) in ThemeName::ALL.into_iter().enumerate() {
            let (col, row) = (i % cols, i / cols);
            let card = Rect::from_min_size(
                pos2(
                    area.min.x + col as f32 * (cw + gap),
                    area.min.y + row as f32 * (card_h + gap),
                ),
                vec2(cw, card_h),
            );
            let on = name == now;
            let resp = interact(ui, card, ("first-setup-theme", i), Sense::click());
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.acts.push(format!("theme:{}", name.key()));
            }
            paint::card(&p, card, 24.0, resp.hovered() && !on);
            if on {
                paint::ring(&p, card, Some(24.0), 3.0, th.accent, false);
            }
            let pr = Rect::from_min_max(
                card.min + vec2(ipad, ipad),
                pos2(card.max.x - ipad, card.max.y - ipad - text_h - px(12.0)),
            );
            drawn::theme_mini(&p, fit(pr, aspect, true), name);
            let ty = card.max.y - ipad - text_h;
            let nr = text::draw(
                &p,
                name.label(),
                pos2(card.min.x + ipad + px(4.0), ty),
                Align2::LEFT_TOP,
                Style::new(18.0, 800, if on { th.accent_ink } else { th.text }),
                None,
            );
            keycap(
                &p,
                &(i + 1).to_string(),
                pos2(card.max.x - ipad - px(4.0), centre_y(nr)),
                Align2::RIGHT_CENTER,
                11.0,
                CapOn::Material,
            );
            if on {
                text::caps(
                    &p,
                    "IN USE",
                    pos2(nr.max.x + px(12.0), centre_y(nr)),
                    11.0,
                    th.hit,
                    Align2::LEFT_CENTER,
                    None,
                );
            }
            text::draw(
                &p,
                theme_words(name),
                pos2(card.min.x + ipad + px(4.0), nr.max.y + px(6.0)),
                Align2::LEFT_TOP,
                Style::new(13.0, 500, th.caption),
                Some(cw - 2.0 * ipad),
            );
        }
    }

    /// Your guitar: how it stands, the button that starts the steps, and what works without songs.
    fn page_guitar(&mut self, ui: &Ui, st: &AppState, area: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (x, w) = (area.min.x, area.width());
        let mut y = area.min.y;
        let ready = guitar_ready(st);
        let (status, ok) = match guitar_status(st) {
            // (D231: the cable said so, and that its input and channel need no choosing)
            (_, false) if super::guide::real_tone_cable(st) => (
                "Found your Real Tone Cable: no input or channel to pick".to_string(),
                true,
            ),
            s => s,
        };
        let sr = text::draw(
            &p,
            &status,
            pos2(x + px(22.0), y),
            Align2::LEFT_TOP,
            Style::new(14.0, 700, if ok { th.hit } else { th.text_2 }),
            Some(w - px(22.0)),
        );
        let c = pos2(x + px(7.0), centre_y(sr));
        if ok {
            paint::led(&p, c, 8.0, th.hit);
        } else {
            paint::lamp(&p, c, 8.0, false);
        }
        y = sr.max.y + px(18.0);
        // what you play (P32.1): a guitar unless you say bass; Settings > Audio has it per input
        {
            use qrs_analysis::instrument::Instrument;
            let labels = ["Guitar", "Bass", "5-string bass"];
            let now = st.instrument();
            let sel = Instrument::ALL.iter().position(|i| *i == now);
            let seg = Rect::from_min_size(pos2(x, y), vec2(px(360.0).min(w), px(40.0)));
            let mut so = widgets::Segmented::new(&labels, sel);
            so.size = 13.0;
            so.pad = 4.0;
            so.r = 14.0;
            so.inner_r = 10.0;
            let (_, clicked) = widgets::segmented(ui, seg, "first-setup-instrument", &so);
            if let Some(i) = clicked {
                self.acts.push(format!("instrument:{}", Instrument::ALL[i].key()));
            }
            let cr = text::draw(
                &p,
                match now {
                    Instrument::Bass5 => {
                        "A 5-string bass: its notes are read down to the low B, and songs open on their bass part."
                    }
                    Instrument::Bass => {
                        "A bass: its notes are read down to the low E, and songs open on their bass part."
                    }
                    Instrument::Guitar => "What you play. A guitar can play bass parts too.",
                },
                pos2(x, seg.max.y + px(8.0)),
                Align2::LEFT_TOP,
                Style::new(13.0, 500, th.caption),
                Some(w),
            );
            y = cr.max.y + px(18.0);
        }
        // Turbo, in a box of its own where the computer has a use for it (D1117)
        let turbo = self.turbo_shown(st);
        if let Some(s) = &turbo {
            let full = turbobox::height(&ctx, w, s, false);
            let below = if ready { px(18.0 + 50.0) } else { 0.0 };
            let compact = y + full + below > area.max.y;
            let h = if compact {
                turbobox::height(&ctx, w, s, true)
            } else {
                full
            };
            let r = Rect::from_min_size(pos2(x, snap(y)), vec2(w, h));
            if let Some(on) = turbobox::draw(ui, r, s, compact)
                && on != s.on
            {
                self.acts.push(format!("turbo:{}", if on { "on" } else { "off" }));
            }
            y = r.max.y + px(18.0);
            if !self.staged && s.on && self.turbo.asked.is_some() {
                if self.turbo_refused(s.on, output_mode(st).as_deref()) {
                    self.acts.push("turbo:refused".into());
                }
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        // (not set up yet, the footer's amber key starts it: two amber "Set up my guitar" keys before, P54.13)
        let label = "Set it up again";
        let bw = widgets::button_width(&ctx, label, "", 15.0, false).max(px(220.0));
        if ready
            && widgets::button(
                ui,
                Rect::from_min_size(pos2(x, y), vec2(bw, px(50.0))),
                "first-setup-guitar",
                label,
                "",
                ButtonStyle {
                    size: 15.0,
                    r: Some(15.0),
                    ..Default::default()
                },
            )
            .clicked()
        {
            self.acts.push("guitar".into());
        }
        if ready {
            y += px(50.0) + px(26.0);
        }
        // the amp room works with no songs and no keys
        let nst = Style::new(14.0, 500, th.text_2);
        let st_noun = st.instrument().noun();
        // (not "No songs or keys yet?" to someone whose songs are there and play, P54.13)
        let words = if st.songs.iter().any(|s| !s.needs_keys) {
            format!(
                "Between songs, play through the amp room and record yourself: it needs only your {}.",
                st.instrument().noun()
            )
        } else {
            format!(
                "No songs or keys yet? You can still play through the amp room and record yourself: it needs \
                 only your {}.",
                st.instrument().noun()
            )
        };
        let lines = text::wrap(&ctx, &words, nst, w - px(40.0));
        let lh = text::line_height(&ctx, nst);
        let box_h = px(20.0) + line_h(&ctx, 12.0) + px(6.0) + lines.len() as f32 * lh + px(18.0);
        let bx = Rect::from_min_size(pos2(x, y), vec2(w, box_h));
        // (under Turbo's box a second box would take from it: the same said in a line)
        if turbo.is_some() {
            let st = Style::new(13.0, 500, th.caption);
            let words = format!(
                "The amp room works without songs: play and record yourself with only your {}.",
                st_noun
            );
            let lines = text::wrap(&ctx, &words, st, w);
            if y + lines.len() as f32 * text::line_height(&ctx, st) <= area.max.y + px(4.0) {
                for l in &lines {
                    y = text::draw(&p, l, pos2(x, y), Align2::LEFT_TOP, st, None).max.y;
                }
            }
        } else if bx.max.y <= area.max.y + px(4.0) {
            paint::well(&p, bx, 18.0);
            let cr = text::caps(
                &p,
                "THE AMP ROOM",
                pos2(x + px(20.0), y + px(18.0)),
                12.0,
                th.accent_ink,
                Align2::LEFT_TOP,
                None,
            );
            let mut ly = cr.max.y + px(6.0);
            for l in &lines {
                ly = text::draw(&p, l, pos2(x + px(20.0), ly), Align2::LEFT_TOP, nst, None)
                    .max
                    .y;
            }
        }
    }

    /// The note widget: a switch to choose now, and what it is.
    fn page_widget(&mut self, ui: &Ui, st: &AppState, area: Rect) {
        let p = ui.painter().clone();
        let (x, w) = (area.min.x, area.width());
        let pad = px(20.0);
        let h = SettingsView::h_switch("lg", true) + 2.0 * pad;
        let card = Rect::from_min_size(area.min, vec2(w, h));
        paint::card(&p, card, 22.0, false);
        let on = fs::note_widget(&st.config);
        self.view.switch_row(
            ui,
            x + pad,
            card.min.y + pad,
            w - 2.0 * pad,
            "Note widget",
            if on {
                "on: it floats over your screen"
            } else {
                "off: no window of its own"
            },
            on,
            "notewidget",
            "lg",
            "Space",
            700,
        );
        super::caption_lines(
            &p,
            "It listens to the input you set up, songs or not.",
            x + px(4.0),
            card.max.y + px(14.0),
            w - px(8.0),
            13.0,
            2,
        );
    }

    /// Your songs: the song folders and RS's keys (recordings' folders are Settings > Library's, D230). The key
    /// boxes stay folded behind "Type them in…" unless a keys file reads badly: Find my keys does it for most.
    fn page_folders(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (x, w) = (area.min.x, area.width());
        let mut y = area.min.y;
        let bs = ButtonStyle {
            size: 13.0,
            r: Some(12.0),
            ..Default::default()
        };
        let small_h = px(36.0);
        // SONGS
        let note = if st.scanning() {
            let done = st.library.done.load(std::sync::atomic::Ordering::Relaxed);
            let total = st.library.total.load(std::sync::atomic::Ordering::Relaxed);
            format!("reading songs… {done} of {total}")
        } else {
            format!("{} found", crate::home::songs(st.groups.len()))
        };
        y = self.view.heading(&p, "SONGS", x, y, Some(x + w), &note, "");
        let dirs = st.dirs.clone();
        let rows = dirs.len().clamp(1, 2);
        let row_h = px(22.0);
        let bx = Rect::from_min_size(pos2(x, y), vec2(w, px(12.0) + rows as f32 * row_h));
        paint::display(&p, bx, Some(12.0), 3.0);
        if dirs.is_empty() {
            text::draw(
                &p,
                "No song folder yet",
                pos2(bx.min.x + px(14.0), centre_y(bx)),
                Align2::LEFT_CENTER,
                Style::new(13.0, 500, th.caption),
                Some(w - px(28.0)),
            );
        }
        for (k, d) in dirs.iter().take(rows).enumerate() {
            let more = if k + 1 == rows && dirs.len() > rows {
                format!("  (and {} more)", dirs.len() - rows)
            } else {
                String::new()
            };
            text::draw(
                &p,
                &format!("{}{more}", d.display()),
                pos2(
                    bx.min.x + px(14.0),
                    bx.min.y + px(6.0) + k as f32 * row_h + row_h / 2.0,
                ),
                Align2::LEFT_CENTER,
                Style::new(13.0, 600, th.text),
                Some(w - px(28.0)),
            );
        }
        y = bx.max.y + px(10.0);
        let mut bxr = x;
        // RS found outside Steam (beside the tool the keys came from): its dlc folder offered first (P54.13)
        let rs_dlc = st.key_find.rs_dlc.clone();
        if let Some(d) = &rs_dlc {
            let label = "Add RS's songs";
            let bw = widgets::button_width(&ctx, label, "", 13.0, false);
            let r = Rect::from_min_size(pos2(bxr, y), vec2(bw, small_h));
            if widgets::button(
                ui,
                r,
                "first-setup-rsdlc",
                label,
                "",
                ButtonStyle { primary: true, ..bs },
            )
            .tip(d.display().to_string())
            .clicked()
            {
                self.acts.push("addrsdlc".into());
            }
            bxr = r.max.x + px(10.0);
        }
        if dirs.is_empty() && rs_dlc.is_none() {
            let dflt = fs::default_songs_dir(&st.data.root);
            let label = format!("Make {}", folder_name(&dflt));
            let bw = widgets::button_width(&ctx, &label, "", 13.0, false);
            let r = Rect::from_min_size(pos2(bxr, y), vec2(bw, small_h));
            if widgets::button(
                ui,
                r,
                "first-setup-songsdefault",
                &label,
                "",
                ButtonStyle { primary: true, ..bs },
            )
            .tip(dflt.display().to_string())
            .clicked()
            {
                self.acts.push("songsdefault".into());
            }
            bxr = r.max.x + px(10.0);
        }
        let label = if dirs.is_empty() {
            "Pick a folder…"
        } else {
            "Add another folder…"
        };
        let bw = widgets::button_width(&ctx, label, "A", 13.0, false);
        let r = Rect::from_min_size(pos2(bxr, y), vec2(bw, small_h));
        if widgets::button(ui, r, "first-setup-addfolder", label, "A", bs).clicked() {
            self.acts.push("addfolder".into());
        }
        let cx = r.max.x + px(14.0);
        let found_at = rs_dlc
            .as_ref()
            .and_then(|d| d.parent())
            .map(|d| format!("Found RS at {}", d.display()));
        text::draw(
            &p,
            if let Some(f) = &found_at {
                f.as_str()
            } else if st.config.search_dlc() && !qrs_library::config::rs_dlc_dirs().is_empty() {
                "RS's dlc folder is read too"
            } else {
                "or drop a folder on the window"
            },
            pos2(cx, centre_y(r)),
            Align2::LEFT_CENTER,
            Style::new(12.0, 500, th.caption),
            Some((x + w - cx).max(px(20.0))),
        );
        y = r.max.y + px(26.0);
        let y = self.keys_part(ui, st, x, y, w, area);
        // or convert them (P54.31, D501)
        self.convert_part(ui, st, x, y, w, area);
    }

    /// The songs page's RS KEYS: what was found, Find my keys / Load keys file… / Type them in…, the boxes; returns
    /// the y under it.
    fn keys_part(&mut self, ui: &mut Ui, st: &mut AppState, x: f32, y: f32, w: f32, area: Rect) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let mut y = y;
        let bs = ButtonStyle {
            size: 13.0,
            r: Some(12.0),
            ..Default::default()
        };
        let small_h = px(36.0);
        // RS KEYS
        let waiting = st.songs.iter().filter(|s| s.needs_keys).count();
        y = self.view.heading(
            &p,
            "RS KEYS",
            x,
            y,
            Some(x + w),
            "only for RS's own .psarc songs: feedpaks need none",
            "",
        );
        let found = matches!(st.key_state, KeyState::Found { .. });
        let bad = matches!(st.key_state, KeyState::Partial { .. } | KeyState::Invalid { .. });
        let (status, col) = match &st.key_state {
            KeyState::Found { .. } => ("Keys found: your psarc songs play".to_string(), th.hit),
            KeyState::Partial { .. } => ("Your keys file has only one of the two keys".into(), th.miss),
            KeyState::Invalid { .. } => (
                "Your keys file doesn't read: type the keys in again".into(),
                th.miss,
            ),
            KeyState::Missing if waiting > 0 => {
                (format!("{} need RS's keys", crate::home::songs(waiting)), th.text)
            }
            KeyState::Missing => ("No keys yet: only needed for .psarc songs".into(), th.text_2),
        };
        let sr = text::draw(
            &p,
            &status,
            pos2(x, y),
            Align2::LEFT_TOP,
            Style::new(14.0, 700, col),
            Some(w),
        );
        y = sr.max.y + px(6.0);
        if !found {
            y = super::caption_lines(
                &p,
                "quickRS doesn't come with RS's keys. Find my keys looks for them in RS modding tools on this \
                 computer (RSMods, the Toolkit, DLC Builder); a keys file or typing them in works too.",
                x,
                y,
                w,
                13.0,
                3,
            ) + px(4.0);
        }
        y += px(8.0);
        // keys found: the three ways folded behind one quiet key (P54.13: they sat under "Keys found")
        if found && !self.keys_change && !self.keys_open {
            let cw = widgets::button_width(&ctx, "Change keys…", "", 13.0, false);
            if widgets::button(
                ui,
                Rect::from_min_size(pos2(x, y), vec2(cw, small_h)),
                "first-setup-changekeys",
                "Change keys…",
                "",
                ButtonStyle { plain: true, ..bs },
            )
            .clicked()
            {
                self.acts.push("keyschange".into());
            }
            return y + small_h;
        }
        // Find my keys (D198), Load keys file…, Type them in…: Find is the one to press while songs wait for keys
        let looking = st.key_find.running();
        let fw = widgets::button_width(&ctx, "Find my keys", "K", 13.0, false);
        let find = Rect::from_min_size(pos2(x, y), vec2(fw, small_h));
        if widgets::button(
            ui,
            find,
            "first-setup-findkeys",
            if looking { "Looking…" } else { "Find my keys" },
            "K",
            ButtonStyle {
                primary: !found && waiting > 0,
                plain: found || waiting == 0,
                enabled: !looking,
                ..bs
            },
        )
        .clicked()
        {
            self.acts.push("findkeys".into());
        }
        let lw = widgets::button_width(&ctx, "Load keys file…", "", 13.0, false);
        let load = Rect::from_min_size(pos2(find.max.x + px(10.0), y), vec2(lw, small_h));
        if widgets::button(
            ui,
            load,
            "first-setup-loadkeys",
            "Load keys file…",
            "",
            ButtonStyle { plain: true, ..bs },
        )
        .clicked()
        {
            self.acts.push("loadkeys".into());
        }
        let open = self.keys_open || bad;
        let tlabel = if open { "Hide the boxes" } else { "Type them in…" };
        let tw = widgets::button_width(&ctx, tlabel, "", 13.0, false);
        let typ = Rect::from_min_size(pos2(load.max.x + px(10.0), y), vec2(tw, small_h));
        if widgets::button(
            ui,
            typ,
            "first-setup-typekeys",
            tlabel,
            "",
            ButtonStyle {
                plain: true,
                enabled: !bad,
                ..bs
            },
        )
        .clicked()
        {
            self.acts.push("keysopen".into());
        }
        y = find.max.y + px(10.0);
        // (a search running: where it's looking and what it has found so far, P54.39d)
        let progress = st.key_find.looking();
        let in_progress = progress.is_some();
        let note = match progress {
            Some(l) => Some((l, true)),
            None => self.view.key_note.clone().or_else(|| st.key_find.note.clone()),
        };
        if let Some((msg, ok)) = note {
            let r = text::draw(
                &p,
                &msg,
                pos2(x, y),
                Align2::LEFT_TOP,
                Style::new(
                    12.0,
                    700,
                    if in_progress {
                        th.text_2
                    } else if ok {
                        th.hit
                    } else {
                        th.miss
                    },
                ),
                Some(w),
            );
            y = r.max.y + px(10.0);
            // nothing found and no tool here: where to get one (P54.13)
            if !ok && !found && msg.contains("RSMods") {
                let gw = widgets::button_width(&ctx, "Get RSMods…", "", 13.0, false);
                let g = Rect::from_min_size(pos2(x, y), vec2(gw, small_h));
                if widgets::button(
                    ui,
                    g,
                    "first-setup-rsmods",
                    "Get RSMods…",
                    "",
                    ButtonStyle { plain: true, ..bs },
                )
                .tip(keyfile::RSMODS_PAGE)
                .clicked()
                {
                    self.acts.push("rsmods".into());
                }
                y = g.max.y + px(10.0);
            }
        }
        if !open {
            return y - px(10.0);
        }
        // the boxes: each checks as you type; a whole keys.json pasted into either fills both
        let kgap = px(12.0);
        let kw = snap((w - kgap) / 2.0);
        let box_h = px(38.0);
        let mut pasted = None;
        for (k, (which, hint)) in [("psarc", "PSARC key (64 characters)"), ("sng", "SNG key")]
            .into_iter()
            .enumerate()
        {
            let r = Rect::from_min_size(pos2(x + k as f32 * (kw + kgap), y), vec2(kw, box_h));
            let value = if which == "psarc" {
                &mut self.view.psarc_in
            } else {
                &mut self.view.sng_in
            };
            let resp = text_box(ui, r, which, value, hint);
            if resp.changed()
                && let Some(both) = keyfile::split_pasted(value)
            {
                pasted = Some(both);
            }
            if let Err(e) = keyfile::check_key(value) {
                text::draw(
                    &p,
                    &e,
                    pos2(r.min.x + px(4.0), r.max.y + px(3.0)),
                    Align2::LEFT_TOP,
                    Style::new(11.0, 600, th.miss),
                    Some(kw),
                );
            }
        }
        if let Some((a, b, m)) = pasted {
            self.view.psarc_in = a;
            self.view.sng_in = b;
            self.view.mac_in = m;
        }
        y += box_h + px(20.0);
        let ready = matches!(keyfile::check_key(&self.view.psarc_in), Ok(Some(_)))
            && matches!(keyfile::check_key(&self.view.sng_in), Ok(Some(_)));
        let sw = widgets::button_width(&ctx, "Save keys", "", 13.0, false);
        let save = Rect::from_min_size(pos2(x, y), vec2(sw, small_h));
        if save.max.y <= area.max.y + px(4.0)
            && widgets::button(
                ui,
                save,
                "first-setup-savekeys",
                "Save keys",
                "",
                ButtonStyle {
                    primary: ready,
                    enabled: ready,
                    ..bs
                },
            )
            .clicked()
        {
            self.acts.push("savekeys".into());
        }
        let nx = save.max.x + px(14.0);
        text::draw(
            &p,
            "A whole keys.json pasted into either box fills both",
            pos2(nx, centre_y(save)),
            Align2::LEFT_CENTER,
            Style::new(12.0, 500, th.caption),
            Some((x + w - nx).max(px(20.0))),
        );
        save.max.y
    }

    /// The songs page's other way (P54.31, D501): convert the .psarc songs to feedpaks once, which then need no keys;
    /// what it does and costs, Convert my songs (Stop while it runs) and how it's going. Shown while there are .psarc
    /// songs (or a conversion to show), in what room is left under the keys.
    fn convert_part(&mut self, ui: &mut Ui, st: &mut AppState, x: f32, y: f32, w: f32, area: Rect) {
        use crate::convert::{self as cv, Shown};
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let from = st.convert.sources(&st.dirs, &st.songs);
        let (n, _) = cv::psarc_songs(&from, &st.songs);
        let shown = st.convert.shown();
        let running = matches!(shown, Shown::Running(..));
        let frac = match &shown {
            Shown::Running(pr) if pr.total > 0 => Some(pr.done as f32 / pr.total as f32),
            _ => None,
        };
        let status = cv::status(&shown);
        let idle = matches!(shown, Shown::Idle);
        drop(shown);
        if n == 0 && idle {
            return;
        }
        let small_h = px(36.0);
        // folded until asked for (or a conversion to show)
        if idle {
            let label = if self.convert_open {
                "Hide converting"
            } else {
                "Convert them to feedpaks…"
            };
            let bw = widgets::button_width(&ctx, label, "", 13.0, false);
            // (its face on the text's edge, R2 M5)
            let r = Rect::from_min_size(pos2(x, y + px(14.0)), vec2(bw, small_h));
            if r.max.y > area.max.y + px(4.0) {
                return;
            }
            if widgets::button(
                ui,
                r,
                "first-setup-convertfold",
                label,
                "",
                ButtonStyle {
                    size: 13.0,
                    r: Some(12.0),
                    plain: true,
                    ..Default::default()
                },
            )
            .clicked()
            {
                self.acts.push("convertfold".into());
            }
            if !self.convert_open {
                return;
            }
        }
        let y = if idle {
            y + px(14.0) + small_h - px(16.0)
        } else {
            y
        };
        let l13 = line_h(&ctx, 13.0);
        let mut y = y + px(24.0);
        // (what's left under the heading for the words, the key and the bar: the words give way first)
        let room = area.max.y - y - SettingsView::h_heading(&ctx) - small_h - px(14.0);
        let lines = ((room / (l13 + px(1.0))).floor().max(0.0) as usize).min(3);
        if room < 0.0 {
            return;
        }
        y = self.view.heading(
            &p,
            "ALSO: CONVERT THEM",
            x,
            y,
            Some(x + w),
            "optional: needs the keys once, never after",
            "",
        );
        if lines > 0 {
            y = super::caption_lines(&p, CONVERT_WORDS, x, y, w, 13.0, lines) + px(10.0);
        }
        let into = st
            .convert
            .target(st.convert_saved_to(), &from)
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        let o = convert_offer(
            n,
            !from.is_empty(),
            st.keys.can_read_psarc(),
            running,
            status,
            &into,
        );
        let bw = widgets::button_width(&ctx, "Convert my songs", "", 13.0, false);
        let r = Rect::from_min_size(pos2(x, y), vec2(bw, small_h));
        if widgets::button(
            ui,
            r,
            "first-setup-convert",
            o.label,
            "",
            ButtonStyle {
                size: 13.0,
                r: Some(12.0),
                plain: !running,
                enabled: o.enabled,
                ..Default::default()
            },
        )
        .clicked()
        {
            self.acts.push(o.act.into());
        }
        let cx = r.max.x + px(14.0);
        let (line, ok) = (o.line, o.ok);
        let cw = (x + w - cx).max(px(20.0));
        text::draw(
            &p,
            &line,
            pos2(cx, centre_y(r) - if frac.is_some() { px(6.0) } else { 0.0 }),
            Align2::LEFT_CENTER,
            Style::new(
                12.0,
                if running { 700 } else { 500 },
                if ok { th.caption } else { th.miss },
            ),
            Some(cw),
        );
        if let Some(f) = frac {
            let bar = Rect::from_min_size(pos2(cx, centre_y(r) + px(8.0)), vec2(cw, px(6.0)));
            paint::inset(&p, bar, Some(3.0), 2.0, Fill::Base);
            if f > 0.0 {
                let fill = Rect::from_min_size(
                    bar.min,
                    vec2((bar.width() * f.min(1.0)).max(px(6.0)), bar.height()),
                );
                paint::pill(&p, fill, th.accent);
            }
        }
    }

    /// NAM captures (P54.16, D312): the intro (its words, three ways on, its picture beside them); after Get captures,
    /// TONE3000 (the key right here when it's needed) beside your own files: Settings › Tone's own pieces.
    fn page_nam(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (x, w) = (area.min.x, area.width());
        self.view.nam_poll(&ctx);
        if self.nam_getting {
            // TONE3000 | your own files
            let gap = px(40.0);
            let lw = ((w - gap) * 0.6).floor();
            let bottom = self.view.nam_tone3000(ui, st, x, area.min.y, lw, 4);
            ui.painter().vline(
                x + lw + gap / 2.0,
                area.min.y..=bottom.max(area.min.y + px(220.0)),
                (1.0, th.divider),
            );
            let right = self
                .view
                .nam_files_col(ui, x + lw + gap, area.min.y, w - lw - gap);
            let mut y = bottom.max(right) + px(12.0);
            if let Some(n) = self.view.nam_note() {
                y = super::caption_lines(&p, &n, x, y, w, 13.0, 2) + px(6.0);
            }
            let bw = widgets::button_width(&ctx, "What NAM is", "", 13.0, false);
            // (no room under the columns: up beside the heading; a key never drops out, D1052)
            let at = if y + px(36.0) <= area.max.y + px(4.0) {
                pos2(x, y)
            } else {
                pos2(area.max.x - bw, area.min.y - px(52.0))
            };
            if widgets::button(
                ui,
                Rect::from_min_size(at, vec2(bw, px(36.0))),
                "first-setup-nam-intro",
                "What NAM is",
                "",
                ButtonStyle {
                    size: 13.0,
                    r: Some(12.0),
                    plain: true,
                    ..Default::default()
                },
            )
            .clicked()
            {
                self.acts.push("namintro".into());
            }
            return;
        }
        // the intro: words and the three ways at the left, the picture at the right
        let lw = snap((w * 0.5).min(px(620.0)));
        // (the keys first, the words in the room over them: with larger text all three were gone, D1052)
        let bh = px(46.0);
        let low = area.max.y + px(4.0) - bh;
        let bottom = super::namintro::words_above(&p, x, area.min.y, lw, 15.0, low - px(8.0));
        let by = (bottom + px(22.0)).min(low);
        let mut bx = x;
        let choice = if self.staged {
            self.nam_staged
        } else {
            fs::nam_choice(&st.config)
        };
        for (label, act, primary, plain) in [
            ("Get captures for my songs", "namget", true, false),
            ("Add my own files\u{2026}", "namown", false, false),
            ("Not now", "namnot", false, true),
        ] {
            let bw = widgets::button_width(&ctx, label, "", 14.0, false).max(px(110.0));
            // (one row always: a second would be off the page)
            let r = Rect::from_min_size(pos2(bx, by), vec2(bw, bh));
            if widgets::button(
                ui,
                r,
                ("first-setup-nam", act),
                label,
                "",
                ButtonStyle {
                    size: 14.0,
                    r: Some(14.0),
                    primary,
                    plain,
                    ..Default::default()
                },
            )
            .clicked()
            {
                self.acts.push(act.into());
            }
            bx = r.max.x + px(12.0);
        }
        if choice == Some(true) {
            let (n, key) = nam_has(st, self.staged);
            text::draw(
                &p,
                fs::nam_state(choice, n, key),
                pos2(x, by + bh + px(12.0)),
                Align2::LEFT_TOP,
                Style::new(13.0, 600, th.text_2),
                Some(lw),
            );
        }
        let ax = x + lw + px(40.0);
        let ah = (area.height() - px(4.0)).min(px(330.0)).max(px(200.0));
        super::namintro::art(
            &p,
            Rect::from_min_size(pos2(ax, area.min.y), vec2(x + w - ax, ah)),
        );
    }

    /// Done: what's set, and where to go with no songs (the amp room, feedpaks, the converter).
    /// What the summary still has open, each with its way in: (what it is, the key's words, the action). The guitar's
    /// level, songs, RS's keys while songs wait for them.
    fn left_to_do(&mut self, st: &AppState) -> Vec<(String, &'static str, &'static str)> {
        let mut left = Vec::new();
        let (gs, gok) = guitar_status(st);
        if !gok && !self.all_done {
            let inner = self.view.guide_flow.as_ref();
            // (a step you skipped says so: not "not calibrated yet" right after you chose to skip it, P37.6a)
            let skipped = self.flow.mark(Page::Guitar) == Mark::Skipped
                || inner.is_some_and(|f| f.mark(Step::Calibrate) == Mark::Skipped);
            let words = if self.view.cal_unheard {
                super::guide::NOT_HEARD.to_string()
            } else if skipped {
                st.instrument()
                    .say("Your guitar's level, skipped: any time will do")
            } else {
                gs.trim_start_matches("Now: ").to_string()
            };
            let key = if st.instrument().is_bass() {
                "Finish my bass setup"
            } else {
                "Finish my guitar setup"
            };
            left.push((words, key, "guitarleft:calibrate"));
        }
        if st.scanning() {
            return left;
        }
        let waiting = st.songs.iter().filter(|s| s.needs_keys).count();
        if st.groups.is_empty() && waiting == 0 {
            let words = if st.dirs.is_empty() {
                "No song folder yet"
            } else {
                "No songs in your folders yet"
            };
            left.push((words.into(), "Add songs", "go:folders"));
        }
        if waiting > 0 && !matches!(st.key_state, KeyState::Found { .. }) {
            let words = format!("{} wait for RS's keys", crate::home::songs(waiting));
            left.push((words, "Find my keys", "go:folders"));
        }
        left
    }

    /// The summary (D1047): the record to start with, large, its key beside it and what's left as a line under the
    /// key; what's set in quiet lines; the extras in one row along the foot.
    fn page_done(
        &mut self,
        ui: &Ui,
        st: &AppState,
        area: Rect,
        left: &[(String, &'static str, &'static str)],
    ) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (x, w) = (area.min.x, area.width());
        // what's set
        let mut rows: Vec<(&str, String)> = Vec::new();
        let (gs, gok) = guitar_status(st);
        if gok {
            rows.push((
                Page::Guitar.short_for(st.instrument()),
                gs.trim_start_matches("Now: ").to_string(),
            ));
        } else if self.all_done {
            rows.push((
                Page::Guitar.short_for(st.instrument()),
                "Guitar Interface (ASIO), calibrated".into(),
            ));
        }
        // (timing: nothing to measure first, quickRS learns it from the songs you play)
        rows.push((
            "Timing",
            "learned from the songs you play (Settings › Timing)".into(),
        ));
        // (everyone starts on the tab; the highway is there to be found, D1116)
        rows.push((
            "Highway",
            "songs open on the tab; press V for the 3D highway".into(),
        ));
        let songs = st.groups.len();
        if st.scanning() {
            rows.push(("Songs", "reading your folders…".into()));
        } else if songs > 0 {
            rows.push((
                "Songs",
                format!(
                    "{} in {} folder{}",
                    crate::home::songs(songs),
                    st.dirs.len(),
                    if st.dirs.len() == 1 { "" } else { "s" }
                ),
            ));
        }
        if matches!(st.key_state, KeyState::Found { .. }) {
            rows.push(("RS keys", "found".into()));
        }
        // the one main action: an easy song by name, or the amp room with no songs to play
        let song = self.done_song(st);
        let reading = song.is_none() && st.scanning();
        let (title, sub) = match song {
            Some((g, _)) => {
                let e = st.song(g);
                (e.title.clone(), e.artist.clone())
            }
            None if reading => (
                "Reading your folders".to_string(),
                "Your songs appear on Home as they're read.".to_string(),
            ),
            None => (
                "Plug in and play".to_string(),
                "The amp room needs no songs: amps, pedals and your guitar.".to_string(),
            ),
        };
        let main = match song {
            Some((_, true)) => Some("Play an easy song"),
            Some((_, false)) => Some("Play a song"),
            None if reading => None,
            None => Some("Open the amp room"),
        };
        let strip_h = px(52.0);
        let strip = Rect::from_min_max(pos2(x, area.max.y - strip_h), area.max);
        self.extras_row(ui, st, strip);
        // the sleeve as large as the words and rows under it leave (they give way in turn: the rows last)
        let row_h = px(24.0);
        let rows_h = rows.len() as f32 * row_h;
        let room = strip.min.y - px(20.0) - area.min.y;
        let side = snap(
            (room - rows_h - px(18.0))
                .clamp(px(110.0), px(300.0))
                .min(w * 0.36),
        );
        // (what's spare is shared: the group doesn't hang from the top with a hole under it)
        let spare = (room - side - px(18.0) - rows_h).max(0.0);
        let top = snap(area.min.y + (spare * 0.35).min(px(28.0)));
        let pic = Rect::from_min_size(pos2(x, top), egui::Vec2::splat(side));
        match song {
            Some((g, _)) => {
                let e = st.song(g);
                let size = (side * ctx.pixels_per_point()) as f64;
                if !crate::covers::draw(&p, &st.covers, e, size, pic, 14.0, true) {
                    drawn::crate_of_records(&p, fit(pic.shrink(side * 0.10), 1.3, false));
                }
            }
            None => {
                paint::display(&p, pic, Some(14.0), 4.0);
                let inner = pic.shrink(side * 0.10);
                if reading {
                    drawn::crate_of_records(&p, fit(inner, 1.3, false));
                } else {
                    drawn::stack(&p, inner);
                }
            }
        }
        // beside it: the song and its artist, its key with the amp room's, and under them what's left
        let tx = pic.max.x + px(28.0);
        let tw = x + w - tx;
        let (bh, small_h) = (px(52.0), px(34.0));
        let left_h = left.len() as f32 * (small_h + px(8.0));
        let keys_h = if main.is_some() { bh + px(14.0) } else { 0.0 };
        let big = if side >= px(170.0) { 28.0 } else { 22.0 };
        let tst = Style::new(big, 800, th.text);
        let sst = Style::new(15.0, 600, th.text_2);
        let title_h = text::line_height(&ctx, tst);
        // (two lines of a long title only where they leave the rest its room)
        let lines_max = if 2.0 * title_h + line_h(&ctx, 15.0) + px(20.0) + keys_h + left_h <= side {
            2
        } else {
            1
        };
        let lines = text::wrap_max(&ctx, &title, tst, tw, lines_max);
        let words_h = lines.len() as f32 * title_h + px(4.0) + line_h(&ctx, 15.0);
        let block = words_h + px(16.0) + keys_h + left_h;
        let mut y = snap(pic.min.y + ((side - block) / 2.0).max(0.0));
        for l in &lines {
            y = text::draw(&p, l, pos2(tx, y), Align2::LEFT_TOP, tst, Some(tw))
                .max
                .y;
        }
        y = text::draw(&p, &sub, pos2(tx, y + px(4.0)), Align2::LEFT_TOP, sst, Some(tw))
            .max
            .y
            + px(16.0);
        if let Some(label) = main {
            let bw = widgets::button_width(&ctx, label, "Enter", 16.0, false).max(px(200.0));
            let key = Rect::from_min_size(pos2(tx, snap(y)), vec2(bw.min(tw), bh));
            if widgets::button(
                ui,
                key,
                "first-setup-main",
                label,
                "Enter",
                ButtonStyle {
                    primary: true,
                    size: 16.0,
                    r: Some(16.0),
                    ..Default::default()
                },
            )
            .clicked()
            {
                self.acts.push("main".into());
            }
            let room_w = widgets::button_width(&ctx, "Open the amp room", "", 14.0, false);
            if song.is_some() && key.max.x + px(12.0) + room_w <= x + w {
                let r = Rect::from_min_size(pos2(key.max.x + px(12.0), key.min.y), vec2(room_w, bh));
                let bs = ButtonStyle {
                    size: 14.0,
                    r: Some(16.0),
                    ..Default::default()
                };
                if widgets::button(ui, r, "first-setup-room", "Open the amp room", "", bs).clicked() {
                    self.acts.push("room".into());
                }
            }
            y = key.max.y + px(14.0);
        }
        // (what's left: an open ring, what it is, and its own quiet key)
        for (words, label, act) in left {
            let cy = snap(y + small_h / 2.0);
            p.circle_stroke(
                pos2(tx + px(6.0), cy),
                px(4.0),
                egui::Stroke::new(px_line(1.5), th.accent),
            );
            let bw = widgets::button_width(&ctx, label, "", 13.0, false);
            let wst = Style::new(14.0, 600, th.text_2);
            let ww = text::width(&ctx, words, wst).min(tw - px(22.0) - bw - px(14.0));
            text::draw(
                &p,
                words,
                pos2(tx + px(20.0), cy),
                Align2::LEFT_CENTER,
                wst,
                Some(ww),
            );
            let r = Rect::from_min_size(
                pos2(tx + px(20.0) + ww + px(14.0), snap(cy - small_h / 2.0)),
                vec2(bw, small_h),
            );
            let bs = ButtonStyle {
                size: 13.0,
                r: Some(11.0),
                ..Default::default()
            };
            if widgets::button(ui, r, ("first-setup-left", *act, *label), label, "", bs).clicked() {
                self.acts.push((*act).to_string());
            }
            y += small_h + px(8.0);
        }
        // what's set
        let y = snap(pic.max.y + px(18.0));
        let lw = px(130.0);
        for (k, (name, what)) in rows.iter().enumerate() {
            let cy = snap(y + (k as f32 + 0.5) * row_h);
            if cy + row_h / 2.0 > strip.min.y - px(4.0) {
                break;
            }
            paint::led(&p, pos2(x + px(6.0), cy), 7.0, th.hit);
            text::draw(
                &p,
                name,
                pos2(x + px(22.0), cy),
                Align2::LEFT_CENTER,
                Style::new(13.0, 700, th.text_2),
                Some(lw - px(26.0)),
            );
            text::draw(
                &p,
                what,
                pos2(x + lw, cy),
                Align2::LEFT_CENTER,
                Style::new(13.0, 500, th.text_2),
                Some(w - lw),
            );
        }
    }

    /// The summary's extras in one quiet row (D1047; a card with a hero for NAM before, D230, D370): a key each, with
    /// what it's set to now, its figure, and what it means in its tip. In a narrow window the settings go first, then
    /// the figures.
    fn extras_row(&mut self, ui: &Ui, st: &AppState, r: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        paint::well(&p, r, 16.0);
        let nam = if self.staged {
            self.nam_staged
        } else {
            fs::nam_choice(&st.config)
        };
        let on_off = |on: bool| if on { "on" } else { "off" };
        // (the page, what it's set to in a word, what that means)
        let items: Vec<(Page, String, String)> = fs::extras()
            .iter()
            .filter_map(|pg| {
                Some(match pg {
                    Page::Look => (
                        *pg,
                        theme::theme().label().to_string(),
                        "The app's colours: four looks".to_string(),
                    ),
                    Page::Widget => {
                        let on = fs::note_widget(&st.config);
                        (
                            *pg,
                            on_off(on).to_string(),
                            "A small window over your screen with the note and key you play".into(),
                        )
                    }
                    Page::Nam => {
                        let (n, key) = nam_has(st, self.staged);
                        let on = nam == Some(true) && (n > 0 || key);
                        let words = match nam {
                            None => {
                                let built_in = crate::captures::tone3000::BUILT_IN.is_some();
                                fs::nam_words(built_in).to_string()
                            }
                            _ => fs::nam_state(nam, n, key).to_string(),
                        };
                        let state = if on { "on" } else { "" };
                        (*pg, state.to_string(), words)
                    }
                    _ => return None,
                })
            })
            .collect();
        let pad = px(18.0);
        let head = text::caps(
            &p,
            "EXTRAS",
            pos2(r.min.x + pad, centre_y(r)),
            11.0,
            th.caption,
            Align2::LEFT_CENTER,
            None,
        );
        let x0 = head.max.x + px(14.0);
        let gap = px(8.0);
        let inside = r.max.x - px(8.0) - x0;
        let keys = |states: bool, caps: bool| -> Vec<(String, String, f32)> {
            items
                .iter()
                .enumerate()
                .map(|(i, (pg, state, _))| {
                    let label = if states && !state.is_empty() {
                        format!("{}: {state}", pg.short())
                    } else {
                        pg.short().to_string()
                    };
                    let cap = if caps { (i + 1).to_string() } else { String::new() };
                    let w = widgets::button_width(&ctx, &label, &cap, 13.0, false);
                    (label, cap, w)
                })
                .collect()
        };
        let wide = |k: &[(String, String, f32)]| {
            k.iter().map(|k| k.2).sum::<f32>() + gap * k.len().saturating_sub(1) as f32
        };
        let mut shown = keys(true, true);
        for (states, caps) in [(false, true), (false, false)] {
            if wide(&shown) > inside {
                shown = keys(states, caps);
            }
        }
        // (still too wide, at the largest text in the smallest window: shares of the row)
        let k = (inside / wide(&shown)).min(1.0);
        let mut x = x0;
        for ((pg, _, tip), (label, cap, w)) in items.iter().zip(shown) {
            let br = Rect::from_min_size(pos2(x, centre_y(r) - px(18.0)), vec2(w * k, px(36.0)));
            let resp = widgets::button(
                ui,
                br,
                ("first-setup-extra", pg.key()),
                &label,
                &cap,
                ButtonStyle {
                    size: 13.0,
                    r: Some(11.0),
                    plain: true,
                    ..Default::default()
                },
            )
            .tip(tip.as_str());
            if resp.clicked() {
                self.acts.push(format!("extra:{}", pg.key()));
            }
            x = br.max.x + gap * k;
        }
    }
}

impl Default for FirstSetup {
    fn default() -> Self {
        FirstSetup::new()
    }
}

/// The suggestions shown: the library's (`captures::suggested_captures`), or, in screenshots, a made-up library's.
/// The made-up library's cabs and amps vary song to song (P37.6a: one cab on every song read as "a Princeton 1x10 for
/// 40 of 40 songs", which no real library does); a bass's are bass parts' gear.
pub(super) fn nam_suggestions(
    staged: bool,
    limit: usize,
    inst: qrs_analysis::instrument::Instrument,
) -> (Vec<crate::captures::suggest::Suggestion>, usize, usize) {
    if !crate::captures::suggest::SHOWN {
        return (Vec::new(), 0, 0);
    }
    if staged {
        let bass = inst.is_bass();
        let songs: Vec<Vec<String>> = (0..40)
            .map(|i| {
                let (amp, cab) = if bass {
                    match i % 7 {
                        0..=2 => ("Bass_Amp_HT300B", "Bass_Cab_AT810BC_57_Cone"),
                        3 | 4 => ("Bass_Amp_LT25B", "Bass_Cab_AT1150BC_Tube_Cone"),
                        5 => ("DI_Amp_BassDriver", "Bass_Cab_BT410BC_Tube_Cone"),
                        _ => ("Bass_Amp_CH300B", "Bass_Cab_BT410BC_Tube_Cone"),
                    }
                } else {
                    match i % 7 {
                        0..=2 => ("Amp_AT20", "Cab_EN212C_57_Cone"),
                        3 | 4 => ("Amp_TW26", "Cab_TW110C_57_Cone"),
                        5 => ("Pedal_TubeScreamer", "Cab_CA412C_57_Cone"),
                        _ => ("Amp_MarshallPlexi", "Cab_GB412CMKIII_57_Cone"),
                    }
                };
                vec![amp.to_string(), cab.to_string()]
            })
            .collect();
        let have = |u: &crate::captures::suggest::Unit| {
            u.rs.contains(&"Amp_TW26") || u.rs.contains(&"Bass_Amp_LT25B")
        };
        let (l, c) = crate::captures::suggest::rank(&songs, have, limit, bass);
        return (l, c, songs.len());
    }
    crate::captures::suggested_captures(limit, inst)
}

/// The songs page's "What are these?".
const SONGS_WORDS: &str = "Feedpaks play straight away. RS's own .psarc songs also need RS's keys, which quickRS can \
                           look for. Songs are read as soon as a folder is added.";

/// What the songs page says about converting (P54.31, D501).
const CONVERT_WORDS: &str = "Converting makes a feedpak of each .psarc song: an open file that plays without keys \
                             from then on (it needs the keys this once). About 2-3 seconds a song and about as much \
                             disk space as the .psarc files, which stay as they are.";

/// The songs page's Convert my songs key and the line beside it.
#[derive(Debug, PartialEq)]
struct Offer {
    label: &'static str,
    act: &'static str,
    enabled: bool,
    line: String,
    ok: bool,
}

/// The key and its line from `n` .psarc songs (in `has_from` folders), the keys, a running job, the last job's
/// status and the folder they'd go `into`.
fn convert_offer(
    n: usize,
    has_from: bool,
    keys: bool,
    running: bool,
    status: Option<(String, bool)>,
    into: &str,
) -> Offer {
    if running {
        let (line, ok) = status.unwrap_or_default();
        return Offer {
            label: "Stop",
            act: "convert:stop",
            enabled: true,
            line,
            ok,
        };
    }
    let (line, ok) = match status {
        Some(s) => s,
        None if !keys => ("Needs the keys first (above)".into(), true),
        None => (format!("{} into {into}", crate::home::songs(n)), true),
    };
    Offer {
        label: "Convert my songs",
        act: "convert:start",
        enabled: keys && has_from,
        line,
        ok,
    }
}

/// Whether the guitar input listening now has been calibrated (the guitar page's Next moves on then): a run that
/// asked for another go doesn't count, unless it was kept anyway (P36.3).
fn guitar_ready(st: &AppState) -> bool {
    calibrate::current_input(st).is_some_and(|(id, _)| calibrate::load(&st.config, &id).calibrated())
}

/// How the guitar stands, in a line, and whether it's set up.
/// What you play, from the setup's pick (P32.1): the default for inputs never set, and the input listening now.
fn set_instrument(st: &mut AppState, inst: qrs_analysis::instrument::Instrument) {
    st.config.set("instrument", serde_json::json!(inst.key()));
    if let Some((id, _)) = calibrate::current_input(st) {
        let mut c = calibrate::load(&st.config, &id);
        c.instrument = inst;
        calibrate::save(&mut st.config, &id, &c);
    }
    st.save_config();
    calibrate::apply(st);
}

/// NAM's captures in the library and whether a TONE3000 key is there (staged: none of either).
fn nam_has(st: &AppState, staged: bool) -> (usize, bool) {
    if staged {
        return (0, false);
    }
    (
        crate::captures::with(|l| l.items.len()),
        crate::captures::tone3000::key(&st.config).is_some(),
    )
}

fn guitar_status(st: &AppState) -> (String, bool) {
    match calibrate::current_input(st) {
        Some((id, name)) if calibrate::load(&st.config, &id).calibrated() => {
            match calibrate::load(&st.config, &id).caveat() {
                Some(c) => (format!("Now: {name}, calibrated ({c})"), true),
                None => (format!("Now: {name}, calibrated"), true),
            }
        }
        Some((id, name)) if calibrate::load(&st.config, &id).peak_db.is_some() => (
            format!("Now: {name}: the last calibration asked for another go, calibrate again"),
            false,
        ),
        Some((_, name)) => (format!("Now: {name}, its level not set yet"), false),
        None if st.audio.is_none() => ("The audio engine isn't running".into(), false),
        None => (
            format!("No input found yet: plug your {} in", st.instrument().noun()),
            false,
        ),
    }
}

/// A folder's last part ("quickRS Songs").
fn folder_name(d: &std::path::Path) -> String {
    d.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| d.display().to_string())
}

/// The largest rect of `aspect` (w / h) in `r`: at its top (`top`) or its middle, centred across.
fn fit(r: Rect, aspect: f32, top: bool) -> Rect {
    let (mut w, mut h) = (r.width(), r.width() / aspect);
    if h > r.height() {
        h = r.height();
        w = h * aspect;
    }
    let x = r.min.x + (r.width() - w) / 2.0;
    let y = if top {
        r.min.y
    } else {
        r.min.y + (r.height() - h) / 2.0
    };
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

/// What a page's picture is drawn from.
enum Drawing {
    /// Three things side by side.
    Row([Thing; 3]),
    /// The instrument plugged in, over the two things beside it.
    Scene,
}

/// A page's three things in a row (named, with what each means) and how they're drawn, or None for a page that shows
/// a real picture.
type Named = [(String, String); 3];
fn diagram_nodes(pic: Pic, inst: qrs_analysis::instrument::Instrument) -> Option<(Drawing, Named)> {
    let named = |a: [(&str, &str); 3]| a.map(|(n, s)| (inst.say(n), inst.say(s)));
    Some(match pic {
        Pic::Folders => (
            Drawing::Row([Thing::Crate, Thing::Covers, Thing::PlayKey]),
            named([
                ("A folder", "your .psarc or .feedpak songs"),
                ("Your library", "found and listed"),
                ("Play", "pick a song on Home"),
            ]),
        ),
        Pic::Guitar => (
            Drawing::Scene,
            named([
                ("Your guitar", "plugged in and tuned"),
                ("Your interface", "its level checked"),
                ("quickRS", "hears and scores you"),
            ]),
        ),
        Pic::Widget => return None,
    })
}

/// How tall three things in a row stand (points at scale 1).
const THING_H: f32 = 112.0;

/// A page's three things in `col` (at its top, as tall as it needs), standing on one line on a card, left to right as
/// they happen: each with its name and a line under it; its caption under the card. Objects, the same in every theme
/// (D1033); the guitar's pages show a guitar, on its cable (D1046).
fn diagram(ui: &Ui, st: &AppState, (drawing, nodes): &(Drawing, Named), col: Rect, caption: &str) {
    let th = t();
    let p = ui.painter().clone();
    let w = col.width().min(px(640.0));
    let (pad_x, pad_y) = (px(16.0), px(22.0));
    let words = px(12.0) + line_h(ui.ctx(), 14.0) + px(3.0) + 2.0 * line_h(ui.ctx(), 12.0);
    let most = col.height() - px(30.0) - 2.0 * pad_y - words;
    let inner_w = w - 2.0 * pad_x;
    let art_h = match drawing {
        Drawing::Row(_) => px(THING_H),
        Drawing::Scene => inner_w * SCENE,
    }
    .min(most)
    .max(px(40.0));
    let r = Rect::from_min_size(
        pos2(col.center().x - w / 2.0, col.min.y),
        vec2(w, 2.0 * pad_y + art_h + words),
    );
    paint::card(&p, r, 22.0, false);
    let foot = snap(r.min.y + pad_y + art_h);
    // (a scene that had to be shorter is narrower too, and its three places with it)
    let across = match drawing {
        Drawing::Row(_) => inner_w,
        Drawing::Scene => inner_w.min(art_h / SCENE),
    };
    let slot_w = across / 3.0;
    let x0 = snap(r.center().x - across / 2.0);
    if matches!(drawing, Drawing::Scene) {
        use qrs_analysis::instrument::Instrument;
        let axe = match st.instrument() {
            Instrument::Guitar => Axe::Guitar,
            Instrument::Bass => Axe::Bass4,
            Instrument::Bass5 => Axe::Bass5,
        };
        drawn::scene(&p, pos2(x0, foot), across, axe);
    }
    for (i, (name, sub)) in nodes.iter().enumerate() {
        let x = snap(x0 + slot_w * (i as f32 + 0.5));
        if let Drawing::Row(things) = drawing {
            drawn::thing(&p, st, things[i], pos2(x, foot), vec2(slot_w - px(22.0), art_h));
        }
        let tr = text::draw(
            &p,
            name,
            pos2(x, foot + px(12.0)),
            Align2::CENTER_TOP,
            Style::new(14.0, 700, th.text),
            Some(slot_w - px(8.0)),
        );
        let sst = Style::new(12.0, 500, th.caption);
        let mut y = tr.max.y + px(3.0);
        for l in text::wrap(ui.ctx(), sub, sst, slot_w - px(10.0)).iter().take(2) {
            y = text::draw(&p, l, pos2(x, y), Align2::CENTER_TOP, sst, None).max.y;
        }
    }
    text::draw(
        &p,
        caption,
        pos2(r.center().x, r.max.y + px(10.0)),
        Align2::CENTER_TOP,
        Style::new(12.0, 600, th.caption),
        Some(col.width()),
    );
}

/// A page's picture in `col`: framed like a screen, at the column's top, at most its own size (it isn't blown up
/// past the screenshot's pixels), with its caption under it.
fn widget_picture(ui: &Ui, col: Rect, caption: &str) {
    let th = t();
    let p = ui.painter().clone();
    let ctx = ui.ctx().clone();
    let Some((tex, [iw, ih])) = fs::widget_picture(&ctx) else {
        return;
    };
    let cap_h = line_h(&ctx, 12.0) + px(10.0);
    let ppp = ctx.pixels_per_point();
    let natural = vec2(iw as f32 / ppp, ih as f32 / ppp) + vec2(px(8.0), px(8.0));
    let room = Rect::from_min_size(
        col.min,
        vec2(
            col.width().min(natural.x * 1.25),
            (col.height() - cap_h).min(natural.y * 1.25),
        ),
    );
    let mut r = fit(room, iw as f32 / ih as f32, true);
    r = r.translate(vec2((col.width() - r.width()) / 2.0 - (r.min.x - col.min.x), 0.0));
    paint::art(&p, Some(tex), r, 18.0, true);
    text::draw(
        &p,
        caption,
        pos2(r.center().x, r.max.y + px(10.0)),
        Align2::CENTER_TOP,
        Style::new(12.0, 600, th.caption),
        Some(col.width()),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "shots")]
    const NAM_KEYS: &str = "settings::setup::tests::nam_pages_keys_at_this_text_size";

    /// D1053 (R3 H3): with larger text the NAM page's keys are all still there at the smallest window. The text size
    /// is global, so each size runs in a process of its own.
    #[cfg(feature = "shots")]
    #[test]
    fn larger_text_drops_no_key_from_the_nam_pages() {
        let exe = std::env::current_exe().unwrap();
        for pct in qrs_ui::text::TEXT_SIZES {
            let out = std::process::Command::new(&exe)
                .args(["--ignored", "--exact", NAM_KEYS, "--test-threads", "1"])
                .env("QRS_KEYS_TEXT_SIZE", pct.to_string())
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && said.contains("1 passed"),
                "{pct}%: {said}"
            );
        }
    }

    #[cfg(feature = "shots")]
    #[test]
    #[ignore = "run by larger_text_drops_no_key_from_the_nam_pages, one process per text size"]
    fn nam_pages_keys_at_this_text_size() {
        let pct: u32 = std::env::var("QRS_KEYS_TEXT_SIZE").unwrap().parse().unwrap();
        qrs_ui::text::set_text_size(pct);
        qrs_ui::widgets::keep_keys();
        let (mut st, dir) = state("namkeys", Vec::new());
        let ctx = st.ctx.clone();
        qrs_ui::text::install(&ctx);
        // (980 x 574 is laid out as 1400 x 820 points at 0.7)
        qrs_ui::units::with_scale(0.7, || {
            ctx.set_zoom_factor(0.7);
            for (page, want) in [
                (
                    "nam",
                    &["Get captures for my songs", "Add my own files\u{2026}", "Not now"][..],
                ),
                ("nam_yes", &["What NAM is"][..]),
            ] {
                let mut s = FirstSetup::staged(page);
                let area = Rect::from_min_size(egui::Pos2::ZERO, vec2(1400.0, 820.0));
                let mut drawn = Vec::new();
                for _ in 0..3 {
                    let input = egui::RawInput {
                        screen_rect: Some(area),
                        ..Default::default()
                    };
                    let mut out = ctx.run_ui(input, |ui| {
                        s.ui(ui, &mut st, None, area, true);
                        drawn = qrs_ui::widgets::keys_drawn(ui.ctx().cumulative_pass_nr());
                    });
                    out.textures_delta.clear();
                }
                for k in want {
                    assert!(
                        drawn.iter().any(|d| d == k),
                        "{pct}% {page}: no {k:?} in {drawn:?}"
                    );
                }
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The guitar's pages say bass to a bassist, and every drawn page has its three names (D1046).
    #[test]
    fn the_drawings_are_named_for_what_you_play() {
        use qrs_analysis::instrument::Instrument;
        for pic in [Pic::Folders, Pic::Guitar] {
            assert!(diagram_nodes(pic, Instrument::Guitar).is_some());
        }
        let name = |i| diagram_nodes(Pic::Guitar, i).map(|d| d.1[0].0.clone());
        assert_eq!(name(Instrument::Guitar).as_deref(), Some("Your guitar"));
        assert_eq!(name(Instrument::Bass5).as_deref(), Some("Your bass"));
    }

    /// D1047: the summary isn't "You're set" while something is left, each open thing leads to its own page, and
    /// every extra is one key away.
    #[test]
    fn the_summary_says_whats_left_and_keys_open_the_extras() {
        let (mut st, dir) = state("left", Vec::new());
        let mut s = FirstSetup::new();
        assert!(s.flow.go(Page::Done));
        let acts: Vec<_> = s.left_to_do(&st).into_iter().map(|l| l.2).collect();
        assert_eq!(acts, ["guitarleft:calibrate", "go:folders"]);
        st.set_songs_for_test(vec![song("Easy", 1)]);
        assert_eq!(s.left_to_do(&st).len(), 1);
        s.all_done = true;
        assert!(s.left_to_do(&st).is_empty());
        for (i, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4]
            .into_iter()
            .enumerate()
        {
            let Some(pg) = fs::extras().get(i) else { continue };
            let mut s = FirstSetup::new();
            assert!(s.flow.go(Page::Done));
            key(&mut s, &mut st, k);
            for a in std::mem::take(&mut s.acts) {
                s.act(&mut st, None, &a);
            }
            assert_eq!(s.flow.shown(), *pg);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The songs page's ways for .psarc songs (P54.31): the keys, or Convert my songs, which needs them this once
    /// and turns into Stop while it runs.
    #[test]
    fn convert_offer_follows_the_keys_and_the_job() {
        let none = convert_offer(12, true, false, false, None, "D:/RS/feedpak");
        assert_eq!((none.label, none.enabled), ("Convert my songs", false));
        assert!(none.line.contains("keys"), "{}", none.line);
        let ready = convert_offer(12, true, true, false, None, "D:/RS/feedpak");
        assert!(ready.enabled);
        assert_eq!(ready.act, "convert:start");
        assert_eq!(ready.line, "12 songs into D:/RS/feedpak");
        assert!(
            !convert_offer(12, false, true, false, None, "").enabled,
            "no folder to read"
        );
        let run = convert_offer(12, true, true, true, Some(("3 of 12 songs".into(), true)), "");
        assert_eq!((run.label, run.act, run.enabled), ("Stop", "convert:stop", true));
        assert_eq!(run.line, "3 of 12 songs");
        let done = convert_offer(
            12,
            true,
            true,
            false,
            Some(("Done: 12 converted".into(), true)),
            "",
        );
        assert_eq!(
            (done.label, done.line.as_str()),
            ("Convert my songs", "Done: 12 converted")
        );
    }

    fn key(s: &mut FirstSetup, st: &mut AppState, key: Key) {
        let ev = Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        s.handle(st, &ev);
    }

    fn song(title: &str, level: u8) -> qrs_library::SongEntry {
        qrs_library::SongEntry {
            path: format!("{title}.feedpak"),
            artist: "Band".into(),
            title: title.into(),
            arrangements: vec![qrs_library::PartEntry {
                name: "Lead".into(),
                key: "lead".into(),
                level: Some(qrs_library::PartLevel {
                    level,
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn state(tag: &str, songs: Vec<qrs_library::SongEntry>) -> (AppState, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("qrs-setup-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        let mut st = AppState::for_test(&ctx, dir.clone(), Default::default());
        st.set_songs_for_test(songs);
        (st, dir)
    }

    /// P61.17 (D946): one key from the last page asks for an easy song to be opened, and records the setup done.
    #[test]
    fn one_key_from_done_reaches_an_easy_song() {
        let (mut st, dir) = state("song", vec![song("Hard", 8), song("Easy", 1)]);
        let mut s = FirstSetup::new();
        assert!(s.flow.go(Page::Done));
        key(&mut s, &mut st, Key::Enter);
        for a in std::mem::take(&mut s.acts) {
            s.act(&mut st, None, &a);
        }
        let g = s.play.expect("a song to open");
        assert_eq!(st.song(g).title, "Easy");
        assert!(s.closed && !s.room);
        assert_eq!(st.config.str(fs::KEY, ""), "done");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With no songs, Enter goes to the amp room; Esc on the last page finishes (there's nothing left to resume).
    #[test]
    fn with_no_songs_done_leads_to_the_amp_room() {
        let (mut st, dir) = state("none", Vec::new());
        for (k, room) in [(Key::Enter, true), (Key::Escape, false)] {
            let mut s = FirstSetup::new();
            assert!(s.flow.go(Page::Done));
            key(&mut s, &mut st, k);
            for a in std::mem::take(&mut s.acts) {
                s.act(&mut st, None, &a);
            }
            assert!(s.closed);
            assert_eq!((s.room, s.play), (room, None));
            assert_eq!(st.config.str(fs::KEY, ""), "done");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The songs page by keyboard: A asks for the folder dialog, K looks for the keys while its button shows.
    /// D1117: Turbo's box on the guitar page: picking one sets it, leaving the page answers for the way it's set, and
    /// a device that won't have it is put back.
    #[test]
    fn the_guitar_page_s_turbo_box_sets_it() {
        use super::super::fastout;
        let (mut st, dir) = state("turbo", Vec::new());
        let mut s = FirstSetup::at("guitar");
        assert!(!low_latency_on(&st));
        assert_eq!(s.turbo_shown(&st).is_some(), cfg!(windows));
        assert_eq!(fastout::answered(&st.config), None);
        for _ in 0..2 {
            s.act(&mut st, None, "turbo:on"); // (picked again: it stays)
            assert!(low_latency_on(&st));
            assert_eq!(fastout::answered(&st.config), Some(true));
        }
        // (given a moment to open; past it and still shared, it's a no)
        assert!(!s.turbo_refused(true, Some("WASAPI shared")));
        s.turbo.asked = Instant::now().checked_sub(TURBO_GRACE);
        assert!(s.turbo_refused(true, Some("WASAPI shared")));
        assert!(!s.turbo_refused(true, Some("WASAPI exclusive")) && !s.turbo_refused(true, None));
        s.act(&mut st, None, "turbo:refused");
        assert!(!low_latency_on(&st) && s.turbo.refused);
        assert_eq!(fastout::answered(&st.config), Some(false));
        s.act(&mut st, None, "turbo:on");
        assert!(!s.turbo.refused);
        s.act(&mut st, None, "turbo:off");
        assert!(!low_latency_on(&st));
        if cfg!(windows) {
            // left as it was
            st.config.remove(fastout::OFFER_KEY);
            s.turbo_seen(&mut st);
            assert_eq!(fastout::answered(&st.config), Some(false));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The songs page by keyboard: A asks for the folder dialog, K looks for the keys while its button shows.
    #[test]
    fn the_songs_page_has_keys() {
        let (mut st, dir) = state("keys", Vec::new());
        let mut s = FirstSetup::new();
        key(&mut s, &mut st, Key::A);
        key(&mut s, &mut st, Key::K);
        assert_eq!(s.acts, ["addfolder", "findkeys"]);
        s.acts.clear();
        st.key_state = KeyState::Found {
            path: None,
            misnamed: false,
        };
        key(&mut s, &mut st, Key::K);
        assert!(s.acts.is_empty(), "no Find my keys on screen: {:?}", s.acts);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
