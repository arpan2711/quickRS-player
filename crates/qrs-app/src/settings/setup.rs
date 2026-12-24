//! The first-time setup's panel (P23.14, owner request; new code, no Python source): a modal panel over the app,
//! the size of Settings', with the steps along its top (Your songs, Your guitar (Your bass once Bass is picked),
//! Done; P54.8, D230), the page's words and controls on the left, a picture of what it's about on the right, and
//! Close / Back / Skip / Next at the bottom (Esc, Backspace, S, Enter). The summary's EXTRAS card opens the optional
//! pages (NAM captures first, its hero until answered: P54.23; Look, Note widget, Low latency), each with one way
//! out: back to the summary. `setup.rs`
//! has the pages and their logic.
//!
//! It runs on Settings' own pieces, held in a `SettingsView` of its own: the guitar page runs the guided guitar
//! setup (`guide.rs`) in the panel, the folders page the Library page's actions and key boxes, the switches
//! the Audio page's actions, so everything is saved exactly as Settings saves it.

use std::time::Duration;

use eframe::egui;
use egui::{Align2, CursorIcon, Event, Key, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use qrs_ui::icons::Icon;
use qrs_ui::keys::{CapOn, keycap};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::{self, ThemeName, t};
use qrs_ui::units::{px, px_line};
use qrs_ui::widgets::{self, ButtonStyle, interact};

use super::guide::GuideExit;
use super::library::{key_box_id, text_box};
use super::{SettingsView, centre_y, fastout, line_h, snap};
use crate::calibrate;
use crate::guitar_setup::{Mark, Step};
use crate::keyfile::{self, KeyState};
use crate::player::PlayerView;
use crate::setup::{self as fs, Flow, Page, Pic};
use crate::state::AppState;

/// The first-time setup under way.
pub struct FirstSetup {
    pub flow: Flow,
    /// Settings' pieces: the guided guitar setup, the key boxes, the folder and device actions, their messages.
    view: SettingsView,
    /// Set when the panel should close (the app drops it).
    pub closed: bool,
    /// Set with `closed`: Done's "Go to the amp room".
    pub room: bool,
    /// Screenshots: a page made up as it would look (nothing is saved).
    staged: bool,
    acts: Vec<String>,
    /// NAM captures (P36.7, D312): the answer while staged (screenshots save nothing).
    nam_staged: Option<bool>,
    /// NAM captures: Get captures for my songs was pressed (the page shows TONE3000 and your files, not the intro).
    nam_getting: bool,
    /// Opened on an extra from Settings (`at`): leaving it closes the panel, and nothing is recorded.
    only_extra: bool,
    /// NAM's hero on the EXTRAS card put off for this visit (Later: a plain row; nothing recorded, D370).
    nam_later: bool,
    /// The songs page's key boxes shown ("Type them in…"; always while a keys file reads badly).
    keys_open: bool,
    /// Keys were found and "Change keys…" was pressed: the three key buttons shown (P54.13: folded when found).
    keys_change: bool,
}

/// The themes' words on the look page.
fn theme_words(t: ThemeName) -> &'static str {
    match t {
        ThemeName::Midnight => "Dark, deep blue. The default.",
        ThemeName::Graphite => "Dark grey: a softer dark.",
        ThemeName::Daylight => "Light, for a bright room.",
    }
}

/// A page's words under its heading, a paragraph each, for what you play (`inst`) and on an output that's ASIO
/// already (`asio`: the low-latency page has nothing to set then, P37.6a).
fn intro(page: Page, inst: qrs_analysis::instrument::Instrument, asio: bool) -> Vec<String> {
    let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<String>>();
    let n = inst.noun();
    match page {
        Page::Look => v(&["Three looks, the same app. Pick one and the whole app changes as you pick."]),
        Page::Guitar => vec![
            format!(
                "quickRS listens to your {n}: it scores your playing and plays it through its amps and pedals. A \
                 few short parts set it up: a level check, a strum or two, the open strings and a short tune."
            ),
            format!("About two minutes. Have your {n} plugged in and tuned."),
        ],
        Page::Latency if asio => v(&[
            "Your sound goes out through ASIO, which already talks to your sound device directly: there's nothing \
             to turn on here.",
            "Nothing to do: quickRS stays on ASIO.",
        ]),
        Page::Latency => v(&[
            "Think of it as turbo: quickRS sends its sound straight to your sound device instead of through \
             Windows' sound mixer, so what you play comes back sooner.",
            "It costs something: while quickRS plays it has the device to itself, so other apps go quiet, and on \
             some computers it can crackle (raise the Buffer, or turn it off).",
            "Without it quickRS is still good. Try it for focused practice or for recording; it's off unless you \
             turn it on.",
        ]),
        Page::Widget => v(&[
            "A small window that stays on top of everything: the note you're playing, the key you seem to be in, \
             and that key's scale over the whole neck.",
            "Great with two screens, or if you don't mind it floating over your one screen. Drag it where you \
             like; right-click it for its menu.",
        ]),
        Page::Folders => v(&[
            "Where your songs are. Feedpaks play straight away; RS's own .psarc songs also need RS's keys, which \
             quickRS can look for. Songs are read as soon as a folder is added.",
        ]),
        // (the intro's own words and picture: `page_nam`, D312)
        Page::Nam => Vec::new(),
        Page::Done => v(&["That's it: pick a song and play. Here's what's set; all of it is in Settings."]),
    }
}

/// Whether the output plays through ASIO now (the low-latency page has nothing to set then). Screenshots show the
/// shared output's pages (as the guitar setup's staged turbo offer does).
fn asio_out(st: &AppState) -> bool {
    st.audio
        .as_ref()
        .and_then(|a| a.engine.status().output)
        .is_some_and(|o| o.mode == "ASIO")
}

/// What the picture beside a page shows, under it.
fn pic_caption(pic: Pic) -> &'static str {
    match pic {
        Pic::Guitar => "The setup checks each step and says what to change, in plain words",
        Pic::Latency => "Turbo takes Windows' mixer out of the way (Settings > Timing)",
        Pic::Widget => "The note widget, over whatever else is on your screen",
        Pic::Folders => "Change the folders any time in Settings > Library",
        Pic::Room => "The amp room: your rig of amps and pedals, no song needed",
        Pic::Theme(_) => "",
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
            staged: false,
            acts: Vec::new(),
            nam_staged: None,
            nam_getting: false,
            only_extra: false,
            nam_later: false,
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
    /// of the guitar setup in it, "guitar_cable" for a Real Tone Cable's first part, "done", and the extras "look",
    /// "latency", "widget", "nam", "nam_yes") made up as it would look.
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
        if p == Page::Nam {
            // ("nam_yes": Get captures pressed: TONE3000 and your files)
            s.nam_staged = (page == "nam_yes").then_some(true);
            s.nam_getting = page == "nam_yes";
            s.view.nam_staged(true);
        } else if page == "folders_keys" {
            s.keys_open = true;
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
            Key::Enter | Key::ArrowRight => Some(if self.flow.is_last() {
                "finish".into()
            } else {
                "next".into()
            }),
            Key::Backspace | Key::ArrowLeft => Some("back".into()),
            Key::S if !self.flow.is_last() && !extra => Some("skip".into()),
            Key::Space if page == Page::Latency => Some("exclusive".into()),
            Key::Space if page == Page::Widget => Some("notewidget".into()),
            Key::Num1 if page == Page::Nam => Some("nam:no".into()),
            Key::Num2 if page == Page::Nam => Some("nam:yes".into()),
            Key::Num1 | Key::Num2 | Key::Num3 if page == Page::Look => {
                let i = match key {
                    Key::Num1 => 0,
                    Key::Num2 => 1,
                    _ => 2,
                };
                Some(format!("theme:{}", ThemeName::ALL[i].key()))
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
            "next" if self.flow.shown() == Page::Guitar && !guitar_ready(st) => self.start_guitar(st),
            "next" => self.flow.next(),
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
                let step = if arg == "timing" {
                    Step::Timing
                } else {
                    Step::Calibrate
                };
                self.view.open_guide_embedded(step, self.staged);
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
            "namlater" => self.nam_later = true,
            "close" => self.close(st),
            "finish" => self.finish(st),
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

    /// The guided guitar setup in the panel; a Real Tone Cable's skips the parts it has no choice in (D231).
    fn start_guitar(&mut self, st: &AppState) {
        self.view.open_guide_embedded(Step::Input, self.staged);
        self.view.guide_for_cable(super::guide::real_tone_cable(st));
    }

    /// Esc or Close: it doesn't open by itself again (Settings has it).
    fn close(&mut self, st: &mut AppState) {
        self.closed = true;
        if self.staged || self.only_extra {
            return;
        }
        fs::record(&mut st.config, "skipped");
        st.save_config();
        st.say("Setup closed: you can run it again from Settings › About");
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
        paint::floating(&p, panel, Some(30.0));
        let pad = px(28.0);
        let head = Rect::from_min_size(
            pos2(panel.min.x + pad, panel.min.y + pad),
            vec2(panel.width() - 2.0 * pad, px(46.0)),
        );
        let tr = text::draw(
            &p,
            "Set up quickRS",
            pos2(head.min.x + px(4.0), centre_y(head)),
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
                (_, Mark::Todo) => paint::dot(&p, c, px(4.0), th.track),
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
        let cw = widgets::button_width(&ctx, "Close", "Esc", 14.0, false);
        if widgets::button(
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
        let mut buttons = vec![(
            next_label,
            "Enter",
            if extra {
                "back"
            } else if last {
                "finish"
            } else {
                "next"
            },
            // (one amber key a page: on the NAM page its own "Get captures for my songs" is the one, P54.13)
            !(extra && page == Page::Nam),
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
        let lx = body.min.x + cw + px(18.0);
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
        let full = page == Page::Look;
        let gap = px(36.0);
        let lw = if full || page == Page::Nam {
            content.width()
        } else if page == Page::Folders {
            snap(content.width() * 0.6)
        } else if page == Page::Done {
            snap(content.width() * 0.55)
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
        let asio = page == Page::Latency && !self.staged && asio_out(st);
        let title_bottom = if page == Page::Nam {
            // (NAM's own mark before its title, D310)
            super::namintro::title(&p, pos2(x, cr.max.y + px(8.0)), 30.0, w)
        } else {
            text::draw(
                &p,
                if asio {
                    "Low latency: already on"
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
        let paras = intro(page, st.instrument(), asio);
        // (the folders page is tight: its words in one line less)
        for (k, para) in paras.iter().enumerate() {
            if k > 0 {
                y += px(8.0);
            }
            for line in text::wrap(&ctx, para, ist, w) {
                y = text::draw(&p, &line, pos2(x, y), Align2::LEFT_TOP, ist, None)
                    .max
                    .y;
            }
        }
        y += px(20.0);
        let later_h = line_h(&ctx, 13.0);
        let ctl = Rect::from_min_max(pos2(x, y), pos2(x + w, content.max.y - later_h - px(14.0)));
        match page {
            Page::Look => self.page_look(ui, ctl),
            Page::Guitar => self.page_guitar(ui, st, ctl),
            Page::Latency if asio => {}
            Page::Latency => self.page_switch(ui, st, ctl, true),
            Page::Widget => self.page_switch(ui, st, ctl, false),
            Page::Folders => self.page_folders(ui, st, ctl),
            Page::Nam => self.page_nam(ui, st, ctl),
            Page::Done => {
                self.page_done(ui, st, ctl);
                let col = Rect::from_min_max(pos2(x + lw + gap, content.min.y), content.max);
                self.extras_card(ui, st, col);
            }
        }
        // the picture, in a framed screen, with what it shows under it (not on the summary: its extras are there;
        // nor on low latency through ASIO: it shows a switch that isn't needed then)
        if let Some(pic) = Pic::of(page).filter(|_| page != Page::Done && !asio) {
            let col = Rect::from_min_max(pos2(x + lw + gap, content.min.y), content.max);
            // (songs, guitar and low latency: drawn diagrams in the NAM page's style, in the theme's own inks; they
            // were grey crops of Settings with 6 px words, P54.39a, D574, round 3 M5)
            match diagram_nodes(pic) {
                Some(nodes) => diagram(ui, &nodes, col, pic_caption(pic)),
                None => picture(ui, pic, col, pic_caption(pic)),
            }
        }
    }

    /// The three themes across: each a card with its picture, name and words; the one in use ringed.
    fn page_look(&mut self, ui: &Ui, area: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let gap = px(24.0);
        let cw = snap((area.width() - 2.0 * gap) / 3.0);
        let now = theme::theme();
        // under the cards: the sidebar's pick (the logo by "quickRS") steps through the themes any time, with the
        // pick itself drawn in the line
        let pick_h = px(30.0);
        // the cards as tall as their picture and words (the pictures all one shape)
        let ipad = px(16.0);
        let text_h = line_h(&ctx, 18.0) + px(6.0) + line_h(&ctx, 13.0) + px(4.0);
        let aspect = fs::picture(&ctx, Pic::Theme(now))
            .map(|(_, [iw, ih])| iw as f32 / ih as f32)
            .unwrap_or(1.5);
        let card_h = (2.0 * ipad + (cw - 2.0 * ipad) / aspect + px(12.0) + text_h)
            .min(area.height() - pick_h - px(22.0));
        let ly = area.min.y + card_h + px(22.0);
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
            "pick at the top left, beside \"quickRS\" in the sidebar, to switch themes any time: Midnight, Graphite, \
             Daylight in turn.",
            pos2(pr.max.x + px(6.0), ly + pick_h / 2.0),
            Align2::LEFT_CENTER,
            lst,
            Some(area.max.x - pr.max.x - px(10.0)),
        );
        for (i, name) in ThemeName::ALL.into_iter().enumerate() {
            let card = Rect::from_min_size(
                pos2(area.min.x + i as f32 * (cw + gap), area.min.y),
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
            if let Some((tex, [iw, ih])) = fs::picture(&ctx, Pic::Theme(name)) {
                let r = fit(pr, iw as f32 / ih as f32, true);
                paint::art(&p, Some(tex), r, 16.0, true);
            }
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
            paint::dot(&p, c, px(4.0), th.track);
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
        if bx.max.y <= area.max.y + px(4.0) {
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

    /// Low latency or the note widget: a switch to choose now, and what it is.
    fn page_switch(&mut self, ui: &Ui, st: &AppState, area: Rect, latency: bool) {
        let th = t();
        let p = ui.painter().clone();
        let (x, w) = (area.min.x, area.width());
        let pad = px(20.0);
        let h = SettingsView::h_switch("lg", true) + 2.0 * pad;
        let card = Rect::from_min_size(area.min, vec2(w, h));
        paint::card(&p, card, 22.0, false);
        let (on, label, hint, act) = if latency {
            let on = st
                .audio
                .as_ref()
                .map(|a| a.prefs().exclusive)
                .unwrap_or_else(|| fs::low_latency(&st.config));
            (
                on,
                "Low-latency output",
                if on {
                    "on: other programs go quiet while quickRS plays"
                } else {
                    "off: other programs can play too (the usual way)"
                },
                "exclusive",
            )
        } else {
            let on = fs::note_widget(&st.config);
            (
                on,
                "Note widget",
                if on {
                    "on: it floats over your screen"
                } else {
                    "off: no window of its own"
                },
                "notewidget",
            )
        };
        self.view.switch_row(
            ui,
            x + pad,
            card.min.y + pad,
            w - 2.0 * pad,
            label,
            hint,
            on,
            act,
            "lg",
            "Space",
            700,
        );
        let mut y = card.max.y + px(14.0);
        let note = if latency {
            if st.audio.is_none() {
                "The audio engine isn't running, so it's saved for the next start."
            } else {
                "It takes effect straight away; if your device won't do it, quickRS stays on the shared output."
            }
        } else {
            "It listens to the input you set up, songs or not."
        };
        y = super::caption_lines(&p, note, x + px(4.0), y, w - px(8.0), 13.0, 2);
        let _ = (y, th);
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
            .on_hover_text(d.display().to_string())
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
            .on_hover_text(dflt.display().to_string())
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
        let bw = widgets::button_width(&ctx, label, "", 13.0, false);
        let r = Rect::from_min_size(pos2(bxr, y), vec2(bw, small_h));
        if widgets::button(ui, r, "first-setup-addfolder", label, "", bs).clicked() {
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
        let fw = widgets::button_width(&ctx, "Find my keys", "", 13.0, false);
        let find = Rect::from_min_size(pos2(x, y), vec2(fw, small_h));
        if widgets::button(
            ui,
            find,
            "first-setup-findkeys",
            if looking { "Looking…" } else { "Find my keys" },
            "",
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
                .on_hover_text(keyfile::RSMODS_PAGE)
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
            if y + px(36.0) <= area.max.y + px(4.0)
                && widgets::button(
                    ui,
                    Rect::from_min_size(pos2(x, y), vec2(bw, px(36.0))),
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
        let bottom = super::namintro::words(&p, x, area.min.y, lw, 15.0);
        let by = bottom + px(22.0);
        let bh = px(46.0);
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
            if bx > x && bx + bw > x + lw + px(40.0) {
                bx = x;
            }
            let r = Rect::from_min_size(pos2(bx, by), vec2(bw, bh));
            if r.max.y <= area.max.y + px(4.0)
                && widgets::button(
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
    fn page_done(&mut self, ui: &Ui, st: &AppState, area: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (x, w) = (area.min.x, area.width());
        let mut rows: Vec<(&str, String, bool)> = Vec::new();
        // (a step you skipped says so: not "not calibrated yet" right after you chose to skip it, P37.6a)
        let inner = self.view.guide_flow.as_ref();
        let page_skipped = self.flow.mark(Page::Guitar) == Mark::Skipped;
        let skipped = |s: Step| page_skipped || inner.is_some_and(|f| f.mark(s) == Mark::Skipped);
        let (gs, gok) = guitar_status(st);
        let gs = if !gok && skipped(Step::Calibrate) {
            "Skipped: Settings › Sound sets it up any time".to_string()
        } else {
            gs.trim_start_matches("Now: ").to_string()
        };
        rows.push((Page::Guitar.short_for(st.instrument()), gs, gok));
        let timing = super::timing_tool::summary(st);
        rows.push((
            "Timing",
            match &timing {
                Some(t) => t.clone(),
                None if skipped(Step::Timing) => {
                    "Skipped: Settings › Timing › Calibrate timing any time".into()
                }
                None => "not measured yet (Settings › Timing › Calibrate timing)".into(),
            },
            timing.is_some(),
        ));
        let songs = st.groups.len();
        rows.push((
            "Songs",
            if st.scanning() {
                "reading your folders…".into()
            } else if songs > 0 {
                format!(
                    "{} in {} folder{}",
                    crate::home::songs(songs),
                    st.dirs.len(),
                    if st.dirs.len() == 1 { "" } else { "s" }
                )
            } else if st.dirs.is_empty() {
                "no song folder yet".into()
            } else {
                "no songs in your folders yet".into()
            },
            songs > 0,
        ));
        let keys = matches!(st.key_state, KeyState::Found { .. });
        let waiting = st.songs.iter().filter(|s| s.needs_keys).count();
        rows.push((
            "RS keys",
            if keys {
                "found".into()
            } else if waiting > 0 {
                format!("none yet: {} wait for them", crate::home::songs(waiting))
            } else {
                "none (feedpaks don't need them)".into()
            },
            keys,
        ));
        let pad = px(18.0);
        let row_h = px(32.0);
        let card = Rect::from_min_size(area.min, vec2(w, 2.0 * pad + rows.len() as f32 * row_h));
        paint::card(&p, card, 22.0, false);
        let lw = px(150.0);
        for (k, (name, what, ok)) in rows.iter().enumerate() {
            let cy = card.min.y + pad + k as f32 * row_h + snap(row_h / 2.0);
            if k > 0 {
                p.hline(
                    x + pad..=card.max.x - pad,
                    cy - snap(row_h / 2.0),
                    (1.0, th.divider),
                );
            }
            let c = pos2(x + pad + px(6.0), cy);
            if *ok {
                paint::led(&p, c, 8.0, th.hit);
            } else {
                // (not done yet: an amber ring, not a near-black dot, P54.13)
                p.circle_stroke(c, px(4.5), egui::Stroke::new(px(1.5), th.accent));
            }
            text::draw(
                &p,
                name,
                pos2(x + pad + px(22.0), cy),
                Align2::LEFT_CENTER,
                Style::new(14.0, 700, th.text),
                Some(lw - px(26.0)),
            );
            text::draw(
                &p,
                what,
                pos2(x + pad + lw, cy),
                Align2::LEFT_CENTER,
                Style::new(14.0, 500, th.text_2),
                Some(w - 2.0 * pad - lw),
            );
        }
        let mut y = card.max.y + px(20.0);
        // what's left of the guitar setup, offered (P54.39d, D610): calibration, the play-along's timing
        let left: Vec<&str> = [(!gok, "calibration"), (timing.is_none(), "the timing check")]
            .into_iter()
            .filter(|l| l.0)
            .map(|l| l.1)
            .collect();
        if !left.is_empty() && y + px(46.0) <= area.max.y + px(4.0) {
            let label = "Finish my guitar setup";
            let bw = widgets::button_width(&ctx, label, "", 14.0, false);
            let r = Rect::from_min_size(pos2(x, y), vec2(bw, px(46.0)));
            if widgets::button(
                ui,
                r,
                "first-setup-guitarleft",
                label,
                "",
                ButtonStyle {
                    size: 14.0,
                    r: Some(14.0),
                    plain: true,
                    ..Default::default()
                },
            )
            .clicked()
            {
                self.acts.push(
                    if gok {
                        "guitarleft:timing"
                    } else {
                        "guitarleft:calibrate"
                    }
                    .into(),
                );
            }
            let lx = r.max.x + px(14.0);
            text::draw(
                &p,
                &format!("Left to do: {}", left.join(" and ")),
                pos2(lx, centre_y(r)),
                Align2::LEFT_CENTER,
                Style::new(13.0, 500, th.text_2),
                Some((x + w - lx).max(px(20.0))),
            );
            y = r.max.y + px(20.0);
        }
        if songs == 0 || !keys {
            let words = if songs == 0 {
                "No songs yet? Feedpaks play straight away: drop a folder of them on the window, or make them from \
                 your own RS songs with Convert my songs (Your songs, or Settings › Library). Meanwhile the amp room needs no songs: play \
                 through its amps and pedals, and record yourself."
            } else {
                "Your psarc songs wait for RS's keys (Find my keys on Your songs, or Settings > Library); \
                 feedpaks play now. The amp room needs no songs: play through its amps and pedals."
            };
            let nst = Style::new(13.0, 500, th.text_2);
            let bw = widgets::button_width(&ctx, "Go to the amp room", "", 14.0, false).max(px(200.0));
            for line in text::wrap(&ctx, words, nst, w) {
                y = text::draw(&p, &line, pos2(x, y), Align2::LEFT_TOP, nst, None)
                    .max
                    .y;
            }
            y += px(14.0);
            if y + px(46.0) <= area.max.y + px(4.0)
                && widgets::button(
                    ui,
                    Rect::from_min_size(pos2(x, y), vec2(bw, px(46.0))),
                    "first-setup-room",
                    "Go to the amp room",
                    "",
                    ButtonStyle {
                        primary: songs == 0,
                        size: 14.0,
                        r: Some(14.0),
                        ..Default::default()
                    },
                )
                .clicked()
            {
                self.acts.push("room".into());
            }
        }
    }
}

impl FirstSetup {
    /// The summary's EXTRAS card (D230; P54.23, D370): NAM captures first and as its hero while unanswered (a
    /// violet box: the glyph large, what you get, Have a look into the intro, a quiet Later), then the other
    /// optional pages a row each, with what it's set to now and a quiet button that opens it over the summary. Low
    /// latency says what it trades and wears a TURBO pill (D372). Rows get shorter, and the hero's words a line,
    /// when the window is short.
    fn extras_card(&mut self, ui: &Ui, st: &AppState, col: Rect) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let pad = px(20.0);
        let list = fs::extras();
        let hh = SettingsView::h_heading(&ctx);
        let nam = if self.staged {
            self.nam_staged
        } else {
            fs::nam_choice(&st.config)
        };
        let hero = list.contains(&Page::Nam) && fs::nam_hero(nam, self.nam_later);
        let n_rows = list.len() - usize::from(hero);
        // the hero's height with its words in `lines` lines; the rows share what's left (44-58 each)
        let hero_w = col.width() - 2.0 * pad;
        let hero_h = |lines: usize| {
            px(16.0)
                + line_h(&ctx, 15.0)
                + px(4.0)
                + lines as f32 * line_h(&ctx, 13.0)
                + px(12.0)
                + px(36.0)
                + px(16.0)
        };
        let avail = col.height() - 2.0 * pad - hh;
        let hero_lines = if hero {
            [2usize, 1]
                .into_iter()
                .find(|&l| avail - hero_h(l) - px(14.0) >= n_rows as f32 * px(50.0))
                .unwrap_or(1)
        } else {
            0
        };
        let hero_space = if hero { hero_h(hero_lines) + px(14.0) } else { 0.0 };
        let row_h = snap(((avail - hero_space) / n_rows.max(1) as f32).clamp(px(44.0), px(58.0)));
        let card = Rect::from_min_size(
            col.min,
            vec2(col.width(), 2.0 * pad + hh + hero_space + n_rows as f32 * row_h),
        );
        paint::card(&p, card, 22.0, false);
        let mut y = self.view.heading(
            &p,
            "EXTRAS",
            card.min.x + pad,
            card.min.y + pad,
            Some(card.max.x - pad),
            "optional, any time",
            "",
        );
        if hero {
            let r = Rect::from_min_size(pos2(card.min.x + pad, y), vec2(hero_w, hero_h(hero_lines)));
            self.nam_hero(ui, r, hero_lines);
            y = r.max.y + px(14.0);
        }
        let mut k = 0;
        for pg in list.iter() {
            if hero && *pg == Page::Nam {
                continue;
            }
            let r = Rect::from_min_size(
                pos2(card.min.x + pad, y + k as f32 * row_h),
                vec2(card.width() - 2.0 * pad, row_h),
            );
            if k > 0 {
                p.hline(r.min.x..=r.max.x, r.min.y, (1.0, th.divider));
            }
            k += 1;
            let (state, button): (String, Option<&str>) = match pg {
                Page::Look => (theme::theme().label().to_string(), Some("Change…")),
                Page::Widget => (
                    if fs::note_widget(&st.config) {
                        "On: a small window over your screen"
                    } else {
                        "Off"
                    }
                    .into(),
                    Some("Change…"),
                ),
                Page::Latency if !self.staged && asio_out(st) => ("ASIO: already the quickest".into(), None),
                Page::Latency => {
                    let on = st
                        .audio
                        .as_ref()
                        .map(|a| a.prefs().exclusive)
                        .unwrap_or_else(|| fs::low_latency(&st.config));
                    (fs::latency_state(on).into(), Some("Change…"))
                }
                Page::Nam => {
                    // (On only with a capture or a key to get some with, P54.39d)
                    let (n, key) = nam_has(st, self.staged);
                    (
                        fs::nam_state(nam, n, key).into(),
                        Some(if fs::nam_set_up(nam, n, key) {
                            "Change…"
                        } else {
                            "Have a look…"
                        }),
                    )
                }
                _ => continue,
            };
            // (NAM's row once answered: tinted violet all over, its mark after the name, D310 / D370)
            if *pg == Page::Nam {
                let tr = r.shrink2(vec2(-px(10.0), px(4.0)));
                p.rect_filled(tr, px(12.0), qrs_ui::capmark::tint());
            }
            let bw = button.map_or(0.0, |b| widgets::button_width(&ctx, b, "", 13.0, false));
            let tw = r.width() - bw - px(16.0);
            let two = row_h >= px(52.0);
            let name_y = if two { r.min.y + px(9.0) } else { r.min.y + px(5.0) };
            let nr = text::draw(
                &p,
                pg.short(),
                pos2(r.min.x, name_y),
                Align2::LEFT_TOP,
                Style::new(14.0, 700, th.text),
                Some(tw),
            );
            match pg {
                Page::Nam => {
                    qrs_ui::capmark::badge(
                        &p,
                        pos2(nr.max.x + px(10.0), nr.center().y),
                        Align2::LEFT_CENTER,
                        16.0,
                    );
                }
                Page::Latency => {
                    fastout::turbo_pill(
                        &p,
                        pos2(nr.max.x + px(10.0), nr.center().y),
                        Align2::LEFT_CENTER,
                        16.0,
                    );
                }
                _ => {}
            }
            text::draw(
                &p,
                &state,
                pos2(r.min.x, nr.max.y + px(if two { 3.0 } else { 1.0 })),
                Align2::LEFT_TOP,
                Style::new(12.0, 500, th.caption),
                Some(tw),
            );
            if let Some(b) = button {
                let br = Rect::from_min_size(pos2(r.max.x - bw, centre_y(r) - px(16.0)), vec2(bw, px(32.0)));
                if widgets::button(
                    ui,
                    br,
                    ("first-setup-extra", pg.key()),
                    b,
                    "",
                    ButtonStyle {
                        size: 13.0,
                        r: Some(11.0),
                        plain: true,
                        ..Default::default()
                    },
                )
                .clicked()
                {
                    self.acts.push(format!("extra:{}", pg.key()));
                }
            }
        }
    }

    /// NAM's hero box in the EXTRAS card (D370): violet-tinted with a violet edge, the glyph large on its own plate,
    /// "NAM captures" and the badge, what you get (`lines` lines), Have a look (into the intro) and a quiet Later
    /// (it becomes a row for this visit; nothing is recorded, nothing asks again).
    fn nam_hero(&mut self, ui: &Ui, r: Rect, lines: usize) {
        use qrs_ui::capmark;
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        p.rect_filled(r, px(16.0), capmark::tint());
        p.rect_stroke(
            r,
            px(16.0),
            egui::Stroke::new(px(1.2).max(1.0), capmark::edge()),
            egui::StrokeKind::Inside,
        );
        // the glyph, large, on a round plate
        let pr = px(26.0);
        let pc = pos2(r.min.x + px(16.0) + pr, r.min.y + px(16.0) + pr);
        p.circle_filled(pc, pr, th.base.gamma_multiply(0.85));
        p.circle_stroke(pc, pr, egui::Stroke::new(px(1.2).max(1.0), capmark::edge()));
        capmark::glyph(&p, pc, px(20.0), capmark::ink());
        let x = pc.x + pr + px(16.0);
        let w = r.max.x - px(16.0) - x;
        let nr = text::draw(
            &p,
            Page::Nam.short(),
            pos2(x, r.min.y + px(14.0)),
            Align2::LEFT_TOP,
            Style::new(15.0, 800, th.text),
            Some(w - px(60.0)),
        );
        capmark::badge(
            &p,
            pos2(nr.max.x + px(10.0), nr.center().y),
            Align2::LEFT_CENTER,
            16.0,
        );
        let wst = Style::new(13.0, 500, th.text_2);
        let mut y = nr.max.y + px(4.0);
        let built_in = crate::captures::tone3000::BUILT_IN.is_some();
        let words = text::wrap(&ctx, fs::nam_hero_words(built_in), wst, w);
        for (i, l) in words.iter().take(lines).enumerate() {
            // (cut short only when the window is too short for its two lines)
            let l = if i + 1 == lines && words.len() > lines {
                text::fit(&ctx, &format!("{l} {}", words[lines..].join(" ")), wst, w)
            } else {
                l.clone()
            };
            y = text::draw(&p, &l, pos2(x, y), Align2::LEFT_TOP, wst, None).max.y;
        }
        let by = r.max.y - px(16.0) - px(36.0);
        let label = "Have a look";
        let bw = widgets::button_width(&ctx, label, "", 13.0, false).max(px(120.0));
        let br = Rect::from_min_size(pos2(x, by), vec2(bw, px(36.0)));
        if widgets::button(
            ui,
            br,
            "first-setup-nam-hero",
            label,
            "",
            ButtonStyle {
                size: 13.0,
                r: Some(12.0),
                main: true,
                ..Default::default()
            },
        )
        .clicked()
        {
            self.acts.push("extra:nam".into());
        }
        p.rect_stroke(
            br,
            px(12.0),
            egui::Stroke::new(px(1.2).max(1.0), capmark::edge()),
            egui::StrokeKind::Inside,
        );
        let lw = widgets::button_width(&ctx, "Later", "", 13.0, false);
        if widgets::button(
            ui,
            Rect::from_min_size(pos2(br.max.x + px(8.0), by), vec2(lw, px(36.0))),
            "first-setup-nam-later",
            "Later",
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
            self.acts.push("namlater".into());
        }
        let _ = y;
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

/// A diagram ring's icon size (scale-1 units) for a ring of `rad` points. `px_line(1.0)`, not `px(1.0)`: in a window
/// under 1400 x 820 pixels the scale is under 1, `px(1.0)` is 0 and the size was infinite, a 16 GiB icon that aborted
/// quickRS on the first-time setup (0.6.0's Linux QA, a 1366 x 768 screen). The same as before at scale 1 and over.
fn diagram_icon(rad: f32) -> f32 {
    rad * 0.95 / px_line(1.0)
}

/// A drawn diagram's steps for a page (icon, name, what it means), or None for a page that shows a real picture.
fn diagram_nodes(pic: Pic) -> Option<[(Icon, &'static str, &'static str); 3]> {
    Some(match pic {
        Pic::Folders => [
            (Icon::Grid, "A folder", "your .psarc or .feedpak songs"),
            (Icon::Music, "Your library", "found and listed"),
            (Icon::Play, "Play", "pick a song on Home"),
        ],
        Pic::Guitar => [
            (Icon::Note, "Your guitar", "plugged in and tuned"),
            (Icon::Sliders, "Your interface", "its level checked"),
            (Icon::Check, "quickRS", "hears and scores you"),
        ],
        Pic::Latency => [
            (Icon::Note, "You play", "into your interface"),
            (Icon::Gear, "Windows' mixer", "skipped with turbo"),
            (Icon::Music, "You hear it", "a few ms sooner"),
        ],
        _ => return None,
    })
}

/// A diagram of three steps in `col` (at its top, as tall as it needs): each an icon in a ring with its name and a
/// line under it, arrows between, on a card like the NAM page's picture; its caption under it. Theme inks only, so
/// Daylight gets its own (D574).
fn diagram(ui: &Ui, nodes: &[(Icon, &str, &str); 3], col: Rect, caption: &str) {
    let th = t();
    let p = ui.painter().clone();
    let w = col.width().min(px(560.0));
    let h = px(220.0).min(col.height() - px(30.0)).max(px(150.0));
    let r = Rect::from_min_size(pos2(col.center().x - w / 2.0, col.min.y), vec2(w, h));
    paint::card(&p, r, 22.0, false);
    let inner = r.shrink2(vec2(px(18.0), px(22.0)));
    let slot_w = inner.width() / 3.0;
    let rad = (slot_w * 0.22).clamp(px(20.0), px(34.0));
    let cy = inner.min.y + rad + px(8.0);
    let line = egui::Stroke::new(px(1.5).max(1.0), th.text_3);
    for (i, (icon, name, sub)) in nodes.iter().enumerate() {
        let c = pos2(inner.min.x + slot_w * (i as f32 + 0.5), cy);
        p.circle_filled(c, rad, th.screen);
        p.circle_stroke(c, rad, egui::Stroke::new(px(1.2).max(1.0), th.line));
        qrs_ui::icons::icon(&p, *icon, c, diagram_icon(rad), th.text_2);
        let tr = text::draw(
            &p,
            name,
            pos2(c.x, c.y + rad + px(12.0)),
            Align2::CENTER_TOP,
            Style::new(14.0, 700, th.text),
            Some(slot_w - px(8.0)),
        );
        let lines = text::wrap(
            ui.ctx(),
            sub,
            Style::new(12.0, 500, th.caption),
            slot_w - px(10.0),
        );
        let mut y = tr.max.y + px(3.0);
        for l in lines.iter().take(2) {
            y = text::draw(
                &p,
                l,
                pos2(c.x, y),
                Align2::CENTER_TOP,
                Style::new(12.0, 500, th.caption),
                None,
            )
            .max
            .y;
        }
        if i < 2 {
            let (a, b) = (
                pos2(c.x + rad + px(10.0), cy),
                pos2(c.x + slot_w - rad - px(10.0), cy),
            );
            if b.x - a.x > px(12.0) {
                p.line_segment([a, b], line);
                let k = px(6.0);
                p.line_segment([b, b + vec2(-k, -k * 0.7)], line);
                p.line_segment([b, b + vec2(-k, k * 0.7)], line);
            }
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
fn picture(ui: &Ui, pic: Pic, col: Rect, caption: &str) {
    let th = t();
    let p = ui.painter().clone();
    let ctx = ui.ctx().clone();
    let Some((tex, [iw, ih])) = fs::picture(&ctx, pic) else {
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

    /// The diagram's icon has a sane size in a small window (0.6.0's Linux QA: at a scale under 1 it was infinite and
    /// the first-time setup aborted on a 1366 x 768 screen), and the size it always had at scale 1 and over.
    #[test]
    fn diagram_icon_is_finite_in_a_small_window() {
        for s in [0.7, 0.749, 0.9, 0.999] {
            let size = qrs_ui::units::with_scale(s, || diagram_icon(px(34.0)));
            assert!(size.is_finite() && size > 0.0 && size < 40.0, "scale {s}: {size}");
        }
        for s in [1.0, 1.03, 1.4, 2.0] {
            let (new, old) =
                qrs_ui::units::with_scale(s, || (diagram_icon(px(34.0)), px(34.0) * 0.95 / px(1.0)));
            assert_eq!(new, old, "scale {s}");
        }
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
}
