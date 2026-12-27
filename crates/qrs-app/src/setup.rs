//! The first-time setup (P23.14, owner request; new code, no Python source): one flow over the app the first time
//! it runs, replacing the getting-started welcome (P20.2) and the guitar setup's fading first-run card (P23.8).
//! Its pages since P54.8 (D230): your songs (song folders and RS's keys), your guitar (the guided guitar setup of
//! `settings/guide.rs`, run inside this flow; a Real Tone Cable skips its input, output and "what's plugged in"
//! parts) and a summary. The rest are extras, never in the way: the look (the theme), low latency (Windows only:
//! WASAPI exclusive), the note widget and Use NAM? (NAM builds only, P36.7), each opened from the summary's EXTRAS
//! card (or Settings) as a page of its own that returns to the summary. This module is what it decides: the pages
//! and how Back / Next / Skip move through them, when it opens by itself, where its choices are saved, and its
//! pictures; `settings/setup.rs` draws it.
//!
//! config.json `first_setup`: "done" (Finish) or "skipped" (closed before the end). Either stops it opening by
//! itself; Settings' "Run the first-time setup again" always opens it. A config that already has song folders, an
//! input calibrated, the old welcome or guitar setup recorded (or keys found) is an upgrade: not forced on them.

use std::cell::RefCell;
use std::collections::HashMap;
#[cfg(test)]
use std::path::{Path, PathBuf};

use eframe::egui;
use egui::{ColorImage, TextureHandle, TextureId, TextureOptions};
use qrs_library::Config;
use qrs_ui::theme::ThemeName;
use serde_json::Value;

use crate::guitar_setup::Mark;

/// The config.json key recording how the setup went.
pub const KEY: &str = "first_setup";

/// The pages: the three steps and the extras.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Look,
    Latency,
    Guitar,
    /// Use NAM? (P36.7, D96): captures of real gear through your own TONE3000 account, or our models.
    Nam,
    Widget,
    Folders,
    Done,
}

impl Page {
    pub const ALL: [Page; 7] = [
        Page::Look,
        Page::Latency,
        Page::Guitar,
        Page::Nam,
        Page::Widget,
        Page::Folders,
        Page::Done,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Page::Look => "look",
            Page::Guitar => "guitar",
            Page::Latency => "latency",
            Page::Nam => "nam",
            Page::Widget => "widget",
            Page::Folders => "folders",
            Page::Done => "done",
        }
    }

    pub fn parse(s: &str) -> Option<Page> {
        Page::ALL.into_iter().find(|p| p.key() == s)
    }

    /// Its name in the step indicator and the extras card (NAM by its name and mark: D311, reversing D230's).
    pub fn short(self) -> &'static str {
        match self {
            Page::Look => "Look",
            Page::Guitar => "Your guitar",
            Page::Latency => "Low latency",
            Page::Nam => "NAM captures",
            Page::Widget => "Note widget",
            Page::Folders => "Your songs",
            Page::Done => "Done",
        }
    }

    /// Its heading.
    pub fn title(self) -> &'static str {
        match self {
            Page::Look => "Pick a look",
            Page::Guitar => "Your guitar",
            Page::Latency => "Low-latency output",
            Page::Nam => "Play through real amps",
            Page::Widget => "The note widget",
            Page::Folders => "Your songs",
            Page::Done => "You're set",
        }
    }

    /// Its name in the step indicator for what you play (P37.6a): "Your bass" once Bass is picked.
    pub fn short_for(self, inst: qrs_analysis::instrument::Instrument) -> &'static str {
        match self {
            Page::Guitar if inst.is_bass() => "Your bass",
            _ => self.short(),
        }
    }

    /// One of the extras (opened from the summary, not a step).
    pub fn is_extra(self) -> bool {
        matches!(self, Page::Look | Page::Latency | Page::Nam | Page::Widget)
    }

    /// Its heading for what you play (as `short_for`).
    pub fn title_for(self, inst: qrs_analysis::instrument::Instrument) -> &'static str {
        match self {
            Page::Guitar if inst.is_bass() => "Your bass",
            _ => self.title(),
        }
    }

    /// Where Settings has it (the page's "change it later" line); None for the summary.
    pub fn settings_section(self) -> Option<&'static str> {
        match self {
            Page::Look => Some("Display"),
            Page::Guitar => Some("Sound"),
            Page::Latency => Some("Timing"),
            Page::Nam => Some("Tone › NAM captures"),
            Page::Widget => Some("Display › Note widget"),
            Page::Folders => Some("Library"),
            Page::Done => None,
        }
    }

    /// The page's "change it later" line.
    pub fn later(self) -> String {
        match self.settings_section() {
            Some(s) => format!("You can change this any time in Settings › {s}."),
            None => "Settings has all of this; Settings › About runs this setup again.".into(),
        }
    }
}

/// The steps, the same on every computer (D230): your songs first (nothing works without them), your guitar, done.
pub const STEPS: [Page; 3] = [Page::Folders, Page::Guitar, Page::Done];

pub fn pages() -> &'static [Page] {
    &STEPS
}

/// The extras this computer offers on the summary: low latency is WASAPI exclusive mode, Windows only (a Mac's Core
/// Audio is already direct, so there's nothing to choose there); amp captures only in a build with NAM.
pub fn extras() -> &'static [Page] {
    extras_for(cfg!(windows), crate::captures::ON)
}

/// NAM first: the card's hero (P54.23, D370).
pub fn extras_for(windows: bool, nam: bool) -> &'static [Page] {
    use Page::*;
    const ALL: [Page; 4] = [Nam, Look, Widget, Latency];
    const NO_NAM: [Page; 3] = [Look, Widget, Latency];
    const MAC: [Page; 3] = [Nam, Look, Widget];
    const MAC_NO_NAM: [Page; 2] = [Look, Widget];
    match (windows, nam) {
        (true, true) => &ALL,
        (true, false) => &NO_NAM,
        (false, true) => &MAC,
        (false, false) => &MAC_NO_NAM,
    }
}

/// Where the setup is, and how each page was left; `extra`: an extra opened over the summary (or on its own, from
/// Settings), which Back / Next / Esc leave for the summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flow {
    pages: &'static [Page],
    pub page: Page,
    pub extra: Option<Page>,
    marks: HashMap<Page, Mark>,
}

impl Default for Flow {
    fn default() -> Self {
        Flow::new(pages())
    }
}

impl Flow {
    pub fn new(pages: &'static [Page]) -> Flow {
        Flow {
            pages,
            page: pages[0],
            extra: None,
            marks: HashMap::new(),
        }
    }

    pub fn pages(&self) -> &'static [Page] {
        self.pages
    }

    /// The page on screen: an extra opened over the summary, else the step.
    pub fn shown(&self) -> Page {
        self.extra.unwrap_or(self.page)
    }

    /// Open an extra (on the summary).
    pub fn open_extra(&mut self, p: Page) {
        if p.is_extra() {
            self.extra = Some(p);
        }
    }

    /// Where the page is among them (0-based), and how many there are.
    pub fn place(&self) -> (usize, usize) {
        (
            self.pages.iter().position(|p| *p == self.page).unwrap_or(0),
            self.pages.len(),
        )
    }

    pub fn mark(&self, p: Page) -> Mark {
        self.marks.get(&p).copied().unwrap_or_default()
    }

    pub fn is_last(&self) -> bool {
        self.page == *self.pages.last().unwrap_or(&Page::Done)
    }

    /// Next: this page done, on to the next (it stays on the last).
    pub fn next(&mut self) {
        self.leave(Mark::Done);
    }

    /// Skip: on to the next page, this one marked skipped (unless it was done before).
    pub fn skip(&mut self) {
        self.leave(Mark::Skipped);
    }

    fn leave(&mut self, how: Mark) {
        if self.extra.take().is_some() {
            return;
        }
        let (i, n) = self.place();
        if i + 1 >= n {
            return;
        }
        if !(how == Mark::Skipped && self.mark(self.page) == Mark::Done) {
            self.marks.insert(self.page, how);
        }
        self.page = self.pages[i + 1];
    }

    /// Back a page (none before the first).
    pub fn back(&mut self) -> bool {
        if self.extra.take().is_some() {
            return true;
        }
        let (i, _) = self.place();
        if i == 0 {
            return false;
        }
        self.page = self.pages[i - 1];
        true
    }

    /// Straight to a page (the step indicator's), if this computer shows it; an extra opens over the summary.
    pub fn go(&mut self, p: Page) -> bool {
        if self.pages.contains(&p) {
            self.page = p;
            self.extra = None;
            true
        } else if p.is_extra() {
            self.page = *self.pages.last().unwrap_or(&Page::Done);
            self.extra = Some(p);
            true
        } else {
            false
        }
    }
}

// -- when it opens -----------------------------------------------------------------------------------------------

/// Whether any input has been calibrated.
pub fn any_calibrated(cfg: &Config) -> bool {
    cfg.get("input_cal")
        .and_then(Value::as_object)
        .is_some_and(|m| m.values().any(|v| v.get("peak_db").is_some()))
}

/// An existing user's config (an upgrade from an earlier quickRS, or the Python app's, brought over): song folders
/// added, an input calibrated, the old welcome or guitar setup gone through, or keys found.
pub fn upgrader(cfg: &Config, keys_found: bool) -> bool {
    keys_found
        || !cfg.added_dirs().is_empty()
        || any_calibrated(cfg)
        || cfg.bool("welcome_done", false)
        || cfg.get(crate::guitar_setup::KEY).is_some()
}

/// Whether the setup opens by itself: never once it was done or skipped; on a first run (no config.json at the
/// start); otherwise only for a config with nothing of an existing user's in it.
pub fn due(cfg: &Config, first_run: bool, keys_found: bool) -> bool {
    if cfg.get(KEY).is_some() {
        return false;
    }
    first_run || !upgrader(cfg, keys_found)
}

/// Record how it went ("done" or "skipped"); "done" isn't undone by a later skip (a run from Settings closed early).
pub fn record(cfg: &mut Config, what: &str) {
    if cfg.get(KEY).and_then(Value::as_str) == Some("done") && what != "done" {
        return;
    }
    cfg.set(KEY, what);
}

// -- where its choices go (where Settings reads them) ------------------------------------------------------------

/// The theme, as the sidebar's pick and Settings > Display save it.
pub fn set_theme(cfg: &mut Config, name: ThemeName) {
    cfg.set("theme", name.key());
    if name != ThemeName::Daylight {
        cfg.set("dark_theme", name.key());
    }
}

/// Low-latency output (WASAPI exclusive) in config.json's `audio`, as Settings > Audio saves it.
pub fn set_low_latency(cfg: &mut Config, on: bool) {
    let mut prefs: qrs_audio::AudioPrefs = cfg
        .get("audio")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    prefs.exclusive = on;
    cfg.set("audio", serde_json::to_value(&prefs).unwrap_or_default());
}

/// Low-latency output as the engine will start it: on for a new user (`AudioPrefs`' default, as the engine's).
pub fn low_latency(cfg: &Config) -> bool {
    cfg.get("audio")
        .and_then(|v| serde_json::from_value::<qrs_audio::AudioPrefs>(v.clone()).ok())
        .unwrap_or_default()
        .exclusive
}

/// The note widget on or off (off unless switched on: P54.6, D222).
pub fn set_note_widget(cfg: &mut Config, on: bool) {
    cfg.set("note_widget", on);
}

pub fn note_widget(cfg: &Config) -> bool {
    crate::notewidget::enabled(cfg)
}

pub use qrs_library::config::default_songs_dir;

/// Use NAM? (P36.7): config.json `nam_setup` ("yes" / "no"), and `nam_songs` to match (songs open on captures, or
/// on our models; D82's switch).
pub fn set_nam(cfg: &mut Config, on: bool) {
    cfg.set("nam_setup", if on { "yes" } else { "no" });
    cfg.set("nam_songs", on);
    crate::captures::set_songs_use_nam(on);
}

/// What NAM's hero on the EXTRAS card says you get (D370), and what it takes (P54.39d, D608): with quickRS's own
/// TONE3000 key built in, only a sign-in when you pick; without one, an account and a key of your own first.
pub fn nam_hero_words(built_in_key: bool) -> &'static str {
    // (short, the cost first: the hero shows two lines, and at 1366x768 a longer line was cut before "account")
    if built_in_key {
        "Free captures of real amps and pedals: the closest quickRS gets to the real thing."
    } else {
        "Free captures of real amps and pedals; the first time needs a TONE3000 account and key."
    }
}

/// The summary's NAM row (P54.39d, D609): "On" only once there's something to play through (a capture, or a
/// TONE3000 key to pick them with); Yes answered with neither says it isn't set up yet.
pub fn nam_state(choice: Option<bool>, captures: usize, key: bool) -> &'static str {
    match choice {
        Some(true) if captures > 0 => "On: songs play on your captures where you have them",
        Some(true) if key => "On, no captures yet: Get captures picks some for your songs",
        Some(true) => "Not set up yet: no captures and no TONE3000 key",
        Some(false) => "Off: quickRS's own amps",
        None => "Real amps and pedals, recorded",
    }
}

/// Whether NAM's row counts as set up (its button says Change… then, else Have a look…).
pub fn nam_set_up(choice: Option<bool>, captures: usize, key: bool) -> bool {
    choice == Some(true) && (captures > 0 || key)
}

/// Whether the EXTRAS card shows NAM as its hero (D370): until it's answered either way, and not after Later
/// (this visit only: Later records nothing, and nothing asks again).
pub fn nam_hero(choice: Option<bool>, later: bool) -> bool {
    choice.is_none() && !later
}

/// Low latency's state on the EXTRAS card, in plain words (D372).
pub fn latency_state(on: bool) -> &'static str {
    if on {
        "On: quicker sound; other apps go quiet"
    } else {
        "Off: quicker when on, but other apps go quiet"
    }
}

/// What was answered (None: not asked yet).
pub fn nam_choice(cfg: &Config) -> Option<bool> {
    match cfg.get("nam_setup").and_then(Value::as_str) {
        Some("yes") => Some(true),
        Some("no") => Some(false),
        _ => None,
    }
}

// -- the pictures ------------------------------------------------------------------------------------------------

/// The pictures beside the pages: crops of the app's own screenshots (`tools/setup-shots.py` makes them from the
/// shared build with scratch data), compiled in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pic {
    Theme(ThemeName),
    Guitar,
    Latency,
    Widget,
    Folders,
    Room,
}

impl Pic {
    /// The picture for the look in use: its Daylight version in Daylight (owner, 2026-12-05: a light app shows
    /// light pictures; P54.8 the guitar's, P54.7 the rest, D245).
    fn bytes(self) -> &'static [u8] {
        self.bytes_in(light_pictures())
    }

    fn bytes_in(self, daylight: bool) -> &'static [u8] {
        match self {
            Pic::Guitar if daylight => include_bytes!("../../../assets/setup/guitar-daylight.webp"),
            Pic::Latency if daylight => include_bytes!("../../../assets/setup/latency-daylight.webp"),
            Pic::Widget if daylight => include_bytes!("../../../assets/setup/widget-daylight.webp"),
            Pic::Folders if daylight => include_bytes!("../../../assets/setup/folders-daylight.webp"),
            Pic::Room if daylight => include_bytes!("../../../assets/setup/room-daylight.webp"),
            Pic::Theme(ThemeName::Midnight) => include_bytes!("../../../assets/setup/theme-midnight.webp"),
            Pic::Theme(ThemeName::Graphite) => include_bytes!("../../../assets/setup/theme-graphite.webp"),
            Pic::Theme(ThemeName::Daylight) => include_bytes!("../../../assets/setup/theme-daylight.webp"),
            Pic::Guitar => include_bytes!("../../../assets/setup/guitar.webp"),
            Pic::Latency => include_bytes!("../../../assets/setup/latency.webp"),
            Pic::Widget => include_bytes!("../../../assets/setup/widget.webp"),
            Pic::Folders => include_bytes!("../../../assets/setup/folders.webp"),
            Pic::Room => include_bytes!("../../../assets/setup/room.webp"),
        }
    }

    /// The picture for a page (the look page has its three themes instead).
    pub fn of(page: Page) -> Option<Pic> {
        match page {
            Page::Look => None,
            Page::Guitar => Some(Pic::Guitar),
            Page::Latency => Some(Pic::Latency),
            Page::Nam => None,
            Page::Widget => Some(Pic::Widget),
            Page::Folders => Some(Pic::Folders),
            Page::Done => Some(Pic::Room),
        }
    }
}

/// Whether pictures of the app are shown in their Daylight versions: the one place that decides it (D245), for every
/// screenshot of the app shown in it (the first run's pictures, Settings' pictures).
pub fn light_pictures() -> bool {
    !qrs_ui::theme::is_dark()
}

thread_local! {
    static PICS: RefCell<HashMap<String, Option<(TextureHandle, [usize; 2])>>> = RefCell::new(HashMap::new());
}

/// A picture's texture and its size in pixels, loaded once.
pub fn picture(ctx: &egui::Context, pic: Pic) -> Option<(TextureId, [usize; 2])> {
    PICS.with(|m| {
        let mut m = m.borrow_mut();
        let light = light_pictures();
        m.entry(format!("{pic:?}{}", if light { "-daylight" } else { "" }))
            .or_insert_with(|| {
                let img = image::load_from_memory(pic.bytes()).ok()?.to_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                let tex = ctx.load_texture(
                    format!("setup-{pic:?}"),
                    ColorImage::from_rgba_unmultiplied(size, img.as_raw()),
                    TextureOptions::LINEAR,
                );
                Some((tex, size))
            })
            .as_ref()
            .map(|(t, s)| (t.id(), *s))
    })
}

#[cfg(test)]
mod tests {
    /// P37.6a: the step is "Your guitar" until Bass is picked, then "Your bass"; no acronyms in the steps (D230).
    #[test]
    fn the_instrument_page_is_named_for_what_you_play() {
        use qrs_analysis::instrument::Instrument;
        assert_eq!(super::Page::Guitar.short_for(Instrument::Guitar), "Your guitar");
        assert_eq!(super::Page::Guitar.title_for(Instrument::Guitar), "Your guitar");
        assert_eq!(super::Page::Nam.short(), "NAM captures");
        assert_eq!(super::Page::Guitar.short_for(Instrument::Bass5), "Your bass");
        assert_eq!(super::Page::Guitar.title_for(Instrument::Bass), "Your bass");
        assert_eq!(super::Page::Look.short_for(Instrument::Bass), "Look");
    }

    use super::*;
    use qrs_library::config::songs_in;

    #[test]
    fn it_opens_on_a_fresh_config_and_not_for_an_upgrade() {
        // no config.json: straight away
        let fresh = Config::default();
        assert!(due(&fresh, true, false));
        // a config with nothing of a user's in it (a start closed straight away): still due
        let mut bare = Config::default();
        bare.set("theme", "midnight");
        assert!(due(&bare, false, false));
        // upgrades: song folders, keys, a calibrated input, the old welcome or guitar setup
        let mut c = Config::default();
        c.set_library_dirs(&[PathBuf::from("D:/Songs")]);
        assert!(!due(&c, false, false));
        assert!(!due(&bare, false, true)); // keys found
        let mut c = Config::default();
        c.set(
            "input_cal",
            serde_json::json!({"Asio:X": {"trim_db": 3.0, "peak_db": -15.0}}),
        );
        assert!(!due(&c, false, false));
        for (k, v) in [
            ("welcome_done", Value::from(true)),
            ("guitar_setup", "dismissed".into()),
        ] {
            let mut c = Config::default();
            c.set(k, v);
            assert!(!due(&c, false, false), "{k}");
        }
        // done or skipped: never again, not even on a "first run"
        for what in ["done", "skipped"] {
            let mut c = Config::default();
            record(&mut c, what);
            assert!(!due(&c, true, false), "{what}");
            assert!(!due(&c, false, false), "{what}");
        }
        // done stays done
        let mut c = Config::default();
        record(&mut c, "done");
        record(&mut c, "skipped");
        assert_eq!(c.get(KEY).and_then(Value::as_str), Some("done"));
    }

    #[test]
    fn the_pages_go_in_order_back_and_skip() {
        // three steps on every computer: songs, guitar, done (D230)
        let mut f = Flow::default();
        assert_eq!(f.pages(), [Page::Folders, Page::Guitar, Page::Done]);
        assert_eq!(f.page, Page::Folders);
        assert!(!f.back()); // nothing before the first
        f.next();
        assert_eq!((f.page, f.mark(Page::Folders)), (Page::Guitar, Mark::Done));
        f.skip();
        assert_eq!((f.page, f.mark(Page::Guitar)), (Page::Done, Mark::Skipped));
        assert!(f.back());
        assert_eq!(f.page, Page::Guitar);
        f.next(); // done after all
        assert_eq!(f.mark(Page::Guitar), Mark::Done);
        assert!(f.back());
        f.skip(); // a skip doesn't undo a page that was done
        assert_eq!(f.mark(Page::Guitar), Mark::Done);
        assert_eq!(f.place(), (2, 3));
        for _ in 0..10 {
            f.next();
        }
        assert!(f.is_last());
        assert_eq!(f.page, Page::Done); // it stays on the last
        for p in Page::ALL {
            assert_eq!(Page::parse(p.key()), Some(p));
            assert_eq!(p.is_extra(), !STEPS.contains(&p), "{p:?}");
        }
        // the extras open over the summary and every way out goes back to it
        assert_eq!(f.shown(), Page::Done);
        f.open_extra(Page::Look);
        assert_eq!((f.page, f.shown()), (Page::Done, Page::Look));
        f.next();
        assert_eq!(f.shown(), Page::Done);
        f.open_extra(Page::Nam);
        assert!(f.back());
        assert_eq!(f.shown(), Page::Done);
        f.open_extra(Page::Widget);
        f.skip();
        assert_eq!(f.shown(), Page::Done);
        f.open_extra(Page::Guitar); // (a step isn't an extra)
        assert_eq!(f.shown(), Page::Done);
        // straight to an extra (Settings' "Suggested captures"): over the summary
        let mut g = Flow::default();
        assert!(g.go(Page::Nam));
        assert_eq!((g.page, g.shown()), (Page::Done, Page::Nam));
        assert!(g.go(Page::Folders));
        assert_eq!(g.shown(), Page::Folders);
        // what each computer offers: low latency only on Windows, amp captures only with NAM
        assert_eq!(
            extras_for(true, true),
            [Page::Nam, Page::Look, Page::Widget, Page::Latency]
        );
        assert_eq!(extras_for(false, true)[0], Page::Nam); // (NAM first wherever it's offered: the hero)
        assert!(!extras_for(false, true).contains(&Page::Latency));
        assert!(!extras_for(true, false).contains(&Page::Nam));
        assert!(extras_for(false, false).iter().all(|p| p.is_extra()));
        let mut c = Config::default();
        assert_eq!(nam_choice(&c), None);
        set_nam(&mut c, false);
        assert_eq!(nam_choice(&c), Some(false));
        assert_eq!(c.get("nam_songs").and_then(Value::as_bool), Some(false));
        set_nam(&mut c, true);
        assert_eq!(nam_choice(&c), Some(true));
    }

    /// P54.23 (D370): NAM is the EXTRAS card's hero until it's answered; Later makes it a row for the visit.
    #[test]
    fn nam_is_the_hero_until_answered_or_put_off() {
        assert!(nam_hero(None, false));
        assert!(!nam_hero(None, true)); // Later
        assert!(!nam_hero(Some(true), false));
        assert!(!nam_hero(Some(false), false));
        let mut c = Config::default();
        assert!(nam_hero(nam_choice(&c), false));
        set_nam(&mut c, false); // "Not now" on the intro
        assert!(!nam_hero(nam_choice(&c), false));
        for built_in in [false, true] {
            let w = nam_hero_words(built_in);
            assert!(w.contains("real amps"));
            assert!(!w.to_lowercase().contains("rocksmith"));
            // (P54.39d: not "it takes a minute" when an account and a key come first)
            assert!(!w.contains("takes a minute"));
        }
        assert!(nam_hero_words(false).contains("account"));
    }

    /// P54.39d (D609): the summary says NAM is on only once there is a capture or a key to get some with.
    #[test]
    fn the_nam_row_says_on_only_with_something_to_play_through() {
        assert!(nam_state(Some(true), 3, false).starts_with("On:"));
        assert!(nam_state(Some(true), 0, true).starts_with("On, no captures yet"));
        assert!(nam_state(Some(true), 0, false).starts_with("Not set up yet"));
        assert!(nam_state(Some(false), 5, true).starts_with("Off"));
        assert!(!nam_state(None, 0, false).starts_with("On"));
        assert!(nam_set_up(Some(true), 1, false) && nam_set_up(Some(true), 0, true));
        assert!(!nam_set_up(Some(true), 0, false) && !nam_set_up(Some(false), 4, true));
    }

    /// P54.23: a new user starts with the note widget off (P54.20 keeps it too); low latency starts on (the
    /// calibration plan of 2026-12-17: Windows' mixer is most of the 20-30 ms a shared output adds).
    #[test]
    fn low_latency_starts_on_and_the_widget_off() {
        let c = Config::default();
        assert!(low_latency(&c));
        assert!(!note_widget(&c));
        assert!(qrs_audio::AudioPrefs::default().exclusive);
        assert!(latency_state(false).starts_with("Off"));
        assert!(latency_state(true).contains("other apps go quiet"));
    }

    #[test]
    fn every_page_says_where_to_change_it() {
        for p in Page::ALL {
            let l = p.later();
            assert!(l.contains("Settings"), "{p:?}");
            if p != Page::Done {
                assert!(l.starts_with("You can change this any time in Settings › "));
            }
        }
        assert_eq!(Page::Folders.settings_section(), Some("Library"));
        assert_eq!(Page::Latency.settings_section(), Some("Timing"));
        assert_eq!(Page::Widget.settings_section(), Some("Display › Note widget"));
    }

    /// P54.20 (D342): a new user starts with the note widget off and low latency on, at the first start and the
    /// next; a config.json from before keeps what it had (the widget on when it has no key, low latency as saved,
    /// off when its audio prefs don't say).
    #[test]
    fn new_users_start_with_the_widget_off_and_low_latency_on() {
        let mut fresh = Config::default();
        crate::notewidget::keep_note_widget(&mut fresh, true);
        assert!(!note_widget(&fresh) && low_latency(&fresh));
        crate::notewidget::keep_note_widget(&mut fresh, false); // (the second start)
        assert!(!note_widget(&fresh) && low_latency(&fresh));
        let mut old = Config::default();
        old.set("audio", serde_json::json!({"exclusive": true}));
        crate::notewidget::keep_note_widget(&mut old, false);
        assert!(note_widget(&old) && low_latency(&old));
        let mut shared = Config::default();
        shared.set("audio", serde_json::json!({"buffer": 256}));
        assert!(!low_latency(&shared));
        let mut chose = Config::default();
        set_note_widget(&mut chose, true);
        set_low_latency(&mut chose, true);
        crate::notewidget::keep_note_widget(&mut chose, true);
        assert!(note_widget(&chose) && low_latency(&chose));
    }

    #[test]
    fn choices_are_saved_where_settings_reads_them() {
        let mut c = Config::default();
        set_theme(&mut c, ThemeName::Graphite);
        assert_eq!(c.str("theme", ""), "graphite");
        assert_eq!(c.str("dark_theme", ""), "graphite");
        set_theme(&mut c, ThemeName::Daylight);
        assert_eq!(c.str("theme", ""), "daylight");
        assert_eq!(c.str("dark_theme", ""), "graphite"); // (the sidebar's dark one kept)
        // low latency: in the audio prefs the engine starts from, the rest of them kept
        assert!(low_latency(&c));
        c.set("audio", serde_json::json!({"buffer": 128}));
        assert!(!low_latency(&c));
        set_low_latency(&mut c, true);
        let p: qrs_audio::AudioPrefs = serde_json::from_value(c.get("audio").cloned().unwrap()).unwrap();
        assert!(p.exclusive);
        assert_eq!(p.buffer, Some(128));
        assert!(low_latency(&c));
        set_low_latency(&mut c, false);
        assert!(!low_latency(&c));
        // the note widget: off unless switched on (P54.6)
        assert!(!note_widget(&c));
        set_note_widget(&mut c, true);
        assert!(note_widget(&c));
        set_note_widget(&mut c, false);
        assert!(!c.bool("note_widget", true));
        // folders: a songs folder added is in library_dirs (Settings > Library's list); recordings' folders
        let songs = songs_in(Some(Path::new("M:/Music")), Path::new("D:/data"));
        assert_eq!(songs, Path::new("M:/Music").join("quickRS Songs"));
        assert_eq!(
            songs_in(None, Path::new("D:/data")),
            Path::new("D:/data").join("songs")
        );
        c.add_dir(&songs);
        assert!(c.added_dirs().iter().any(|d| d == &songs));
        let rec = std::env::temp_dir().join("Rec"); // (absolute on every OS; "M:/Rec" isn't on a Mac)
        c.set_folder(qrs_library::config::RECORDINGS_DIR, Some(&rec));
        assert_eq!(c.recordings_dir(Path::new("D:/data")), rec);
        // and an upgrade now: no setup forced on the next start
        assert!(upgrader(&c, false));
    }

    #[test]
    fn keys_saved_on_the_folders_page_are_read_as_settings_reads_them() {
        let dir = std::env::temp_dir().join(format!("qrs-setup-keys-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("keys.json");
        let k = |b: u8| {
            crate::keyfile::check_key(&format!("{b:02x}").repeat(32))
                .unwrap()
                .unwrap()
        };
        crate::keyfile::write(&path, k(0xab), k(0xcd), None).unwrap();
        let (_, state) = crate::keyfile::load(std::slice::from_ref(&path));
        assert!(matches!(state, crate::keyfile::KeyState::Found { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_picture_is_compiled_in_and_reads() {
        let mut pics = vec![Pic::Guitar, Pic::Latency, Pic::Widget, Pic::Folders, Pic::Room];
        pics.extend(ThemeName::ALL.map(Pic::Theme));
        let mut total = 0;
        for p in pics {
            let img = image::load_from_memory(p.bytes()).unwrap();
            let light = image::load_from_memory(p.bytes_in(true)).unwrap();
            assert_eq!(
                (light.width(), light.height()),
                (img.width(), img.height()),
                "{p:?}"
            );
            assert!(img.width() > 100 && img.height() > 60, "{p:?}");
            total += p.bytes().len();
        }
        assert!(total < 600_000, "the pictures are {total} bytes");
        for p in Page::ALL {
            assert_eq!(Pic::of(p).is_none(), matches!(p, Page::Look | Page::Nam));
        }
    }
}
