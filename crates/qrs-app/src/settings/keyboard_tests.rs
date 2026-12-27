//! Settings without a mouse (P61.19, P61.20): every page drawn headless on the null devices, walked and changed by
//! keys alone; the search; and that none of it shows to a mouse user.

use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, pos2, vec2};
use qrs_ui::theme::t;

use super::cursor::{Ctl, Row, covers};
use super::{SettingsView, nav, search};
use crate::state::{AppState, AudioMode};

const SMALL: egui::Vec2 = vec2(980.0, 574.0);

struct H {
    ctx: egui::Context,
    st: AppState,
    v: SettingsView,
    size: egui::Vec2,
    /// The ring shapes in the last frame.
    rings: usize,
    /// The words in the last frame, as drawn.
    words: Vec<String>,
    _dir: tempfile::TempDir,
}

fn null_device() -> qrs_audio::Choice {
    qrs_audio::Choice::Device(qrs_audio::DevicePref {
        backend: qrs_audio::backend::Backend::Null,
        id: "null:sine".into(),
        name: "Test signal".into(),
    })
}

/// Rect outlines of the ring's width and ink (`widgets::focus_ring`).
fn rings(shape: &Shape) -> usize {
    match shape {
        Shape::Vec(v) => v.iter().map(rings).sum(),
        Shape::Rect(r) => usize::from(
            r.stroke_kind == egui::StrokeKind::Outside
                && r.stroke.width == 2.0
                && r.stroke.color == if t().dark { t().accent } else { t().text },
        ),
        _ => 0,
    }
}

/// The words of the texts in `shape`.
fn words(shape: &Shape, into: &mut Vec<String>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| words(s, into)),
        Shape::Text(t) => into.push(t.galley.text().to_string()),
        _ => {}
    }
}

impl H {
    fn new(page: &str) -> H {
        // never a real device or driver
        qrs_audio::backend::only_null();
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let mut st = AppState::for_test(&ctx, dir.path().join("data"), Default::default());
        st.audio_mode = AudioMode::Devices;
        st.audio = Some(qrs_audio::Audio::start(
            qrs_audio::AudioPrefs {
                input: null_device(),
                channel: Some(0),
                output: null_device(),
                use_rs_setup: false,
                ..Default::default()
            },
            Vec::new(),
        ));
        let until = Instant::now() + Duration::from_secs(30);
        while crate::calibrate::current_input(&st).is_none() {
            assert!(Instant::now() < until, "no input");
            std::thread::sleep(Duration::from_millis(10));
        }
        H {
            ctx,
            st,
            v: SettingsView::new(page),
            size: vec2(1200.0, 800.0),
            rings: 0,
            words: Vec::new(),
            _dir: dir,
        }
    }

    /// A frame as `app.rs`'s `settings_frame` runs it: the events to Settings, then the panel. With `apply` false the
    /// keys' actions are only returned (some open a folder dialog or a web page).
    fn frame(&mut self, mut events: Vec<Event>, apply: bool) -> Vec<String> {
        // (each key let go again, as a keyboard does: egui takes a second press without it for a key held down)
        let up: Vec<Event> = events
            .iter()
            .filter_map(|e| match e {
                Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } => Some(Event::Key {
                    key: *key,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers: *modifiers,
                }),
                _ => None,
            })
            .collect();
        events.extend(up);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        let mut acts = Vec::new();
        let (v, st) = (&mut self.v, &mut self.st);
        let mut out = self.ctx.run_ui(input, |ui| {
            for ev in ui.ctx().input(|i| i.events.clone()) {
                v.handle(st, &ev);
            }
            acts = v.acts.clone();
            if !apply {
                v.acts.clear();
            }
            let area = ui.ctx().content_rect();
            v.ui(ui, st, None, area, true);
        });
        out.textures_delta.clear();
        self.rings = out.shapes.iter().map(|c| rings(&c.shape)).sum();
        self.words.clear();
        for c in &out.shapes {
            words(&c.shape, &mut self.words);
        }
        acts
    }

    fn draw(&mut self) {
        for _ in 0..3 {
            self.frame(Vec::new(), true);
        }
    }

    fn press(&mut self, key: Key, apply: bool) -> Vec<String> {
        let acts = self.frame(vec![key_event(key, Modifiers::NONE)], apply);
        self.frame(Vec::new(), apply);
        acts
    }

    fn at(&self) -> Option<&Row> {
        let k = self.v.cursor.key.as_deref()?;
        self.v.rows.iter().find(|r| r.key == k)
    }
}

fn key_event(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// Every fold open and every optional control on show.
fn open_all(h: &mut H) {
    for f in [
        "dev_input",
        "dev_output",
        "trim",
        "rs_setup",
        "devices",
        "chartsync",
        "asis",
        "nam",
        "notation",
        "hwfile",
        "morelooks",
        "widget-doing",
        "keys",
        "convert",
        "recordings",
        "updcheck",
    ] {
        h.v.folds.open(f);
    }
    h.v.tone_others = true;
    let c = &mut h.st.config;
    c.set("note_widget", true);
    c.set("input_offset", 0.010);
    c.set(crate::timing_cal::AUTO_KEY, false);
    c.set("display_offset", 0.010);
    c.set("select_preview", false);
    c.set("string_colors", false);
    c.set("text_size", 100);
    // (a change on Display and on Experimental, so that their resets can be pressed)
    c.set("hw_fret_numbers", "off");
    c.set(crate::experimental::LEVELS, true);
    crate::tones::store(c, &crate::tones::spec_for(c, "clean"));
    let music = h.st.data.root.join("music");
    h.st.dirs = vec![music];
}

/// Rows that show only for a state these tests don't make, and why.
const NOT_HERE: &[(&str, &str)] = &[
    ("prefer", "needs a song in both formats"),
    ("shortcut", "not offered on every system"),
];

/// Rows with no line of their own in the search (a part of a setting that has one).
const PARTS: &[&str] = &[
    "input",
    "output",
    "devrescan",
    "rs_setup",
    "slider:trim",
    "calrec",
    "cal:learn",
    "tone-other",
    "section:sound",
    "tauto:on",
    "box:sng",
    "box:mac",
    "box:t3k",
    "savekeys",
    "rsmods",
    "convert",
    "recdir_change",
    "recdir_open",
    "recdir_reset",
    "fold:nam_all",
    "nam",
    "update:install",
    "update:notes",
    "update:page",
    "update:unskip",
    "backups:ask",
];

/// A choice or switch that sets something every other test reads (the theme, the words' size): seen, not applied.
fn global(key: &str) -> bool {
    ["theme", "textsize", "toggle:string_colors", "toggle:show_fingers"]
        .iter()
        .any(|g| covers(g, key))
        || key.starts_with("nam")
}

/// The row's keys do what the mouse would: the right action is queued, and (where it's safe to run) the control shows
/// the new state.
fn change_by_keys(h: &mut H, row: &Row) {
    let k = row.key.clone();
    // (a card moved at the list's end doesn't come back the way it went: its own test)
    let safe = !global(&k) && !covers("tile", &k);
    let (key, want): (Key, String) = match &row.ctl {
        Ctl::Press(act) => {
            assert_eq!(
                h.frame(vec![key_event(Key::Enter, Modifiers::NONE)], false),
                std::slice::from_ref(act),
                "{k}"
            );
            h.v.confirm = None;
            return;
        }
        Ctl::Text(id) => {
            h.press(Key::Enter, true);
            h.frame(Vec::new(), true);
            assert_eq!(
                h.ctx.memory(|m| m.focused()),
                Some(*id),
                "{k}: Enter types into it"
            );
            // typing keys are the box's; Esc leaves it, not Settings
            assert!(h.press(Key::ArrowDown, false).is_empty(), "{k}");
            h.press(Key::Escape, true);
            assert!(!h.v.closed, "{k}: Esc leaves the box only");
            assert_eq!(h.ctx.memory(|m| m.focused()), None, "{k}");
            return;
        }
        Ctl::Switch { act, on } => (if *on { Key::ArrowLeft } else { Key::ArrowRight }, act.clone()),
        Ctl::Fold { id, open } => (
            if *open { Key::ArrowLeft } else { Key::ArrowRight },
            format!("fold:{id}"),
        ),
        Ctl::Step { plus, .. } => (Key::ArrowRight, plus.clone()),
        Ctl::Choice { acts, sel } => {
            let next = sel.map_or(0, |i| i + 1);
            match acts.get(next).filter(|a| !a.is_empty()) {
                Some(a) => (Key::ArrowRight, a.clone()),
                None => (Key::ArrowLeft, acts[sel.expect(&k) - 1].clone()),
            }
        }
    };
    let acts = h.frame(vec![key_event(key, Modifiers::NONE)], safe);
    assert_eq!(acts, [want], "{k}");
    h.frame(Vec::new(), safe);
    if !safe {
        return;
    }
    let back = if key == Key::ArrowLeft {
        Key::ArrowRight
    } else {
        Key::ArrowLeft
    };
    let now = h.at().map(|r| (r.key.clone(), r.ctl.clone()));
    match (&row.ctl, now) {
        (Ctl::Switch { on, .. }, Some((_, Ctl::Switch { on: now, .. }))) => {
            assert_eq!(now, !*on, "{k} switched")
        }
        (Ctl::Choice { sel, .. }, Some((_, Ctl::Choice { sel: now, .. }))) => {
            // (a device's channel or a buffer may take a moment on the engine; the config choices are at once)
            if !matches!(
                k.as_str(),
                "ch" | "calinst" | "calkind" | "tone-main" | "tone-other"
            ) {
                assert_ne!(now, *sel, "{k} changed");
            }
        }
        (Ctl::Fold { open, .. }, Some((_, Ctl::Fold { open: now, .. }))) => assert_eq!(now, !*open, "{k}"),
        _ => {}
    }
    // and back, so the rows after it are as they were
    h.press(back, true);
}

fn walk_page(page: &str) {
    let mut h = H::new(page);
    open_all(&mut h);
    h.draw();
    let all: Vec<String> = h.v.rows.iter().map(|r| r.key.clone()).collect();
    assert!(!all.is_empty(), "{page}");
    let mut seen = std::collections::BTreeSet::new();
    // the first arrow only shows the ring, on the top row
    assert!(h.press(Key::ArrowDown, true).is_empty());
    assert_eq!(h.v.cursor.key.as_deref(), Some(all[0].as_str()), "{page}");
    assert_eq!(h.rings, 1, "{page}");
    for _ in 0..200 {
        h.frame(Vec::new(), true);
        let row = h.at().expect("the cursor is on a row").clone();
        // it's in view, clear of the header, the foot line and the fades
        let panel = SettingsView::panel_rect(Rect::from_min_size(Pos2::ZERO, h.size));
        assert!(
            row.rect.min.y >= panel.min.y + 80.0 && row.rect.max.y <= panel.max.y - 26.0,
            "{page} {}: {:?} in {panel:?}",
            row.key,
            row.rect
        );
        assert!(seen.insert(row.key.clone()), "{page}: {} twice (stuck?)", row.key);
        let want = search::ENTRIES
            .iter()
            .filter(|e| e.page == page)
            .map(|e| e.key)
            .chain(PARTS.iter().copied())
            .any(|w| covers(w, &row.key));
        assert!(want, "{page}: the row {} has no line in search::ENTRIES", row.key);
        change_by_keys(&mut h, &row);
        assert_eq!(h.v.section, nav::resolve(page).unwrap(), "{page} {}", row.key);
        assert!(!h.v.closed);
        // back on it (a fold shut and opened again, a list that closed)
        open_all_keeping(&mut h);
        h.draw();
        let before = h.v.cursor.key.clone();
        h.press(Key::ArrowDown, true);
        if h.v.cursor.key == before {
            break;
        }
    }
    let now: Vec<String> = h.v.rows.iter().map(|r| r.key.clone()).collect();
    for k in &now {
        assert!(seen.contains(k), "{page}: {k} never reached");
    }
    for e in search::ENTRIES.iter().filter(|e| e.page == page) {
        if NOT_HERE.iter().any(|n| n.0 == e.key) || (e.key == "fold:nam" && !crate::captures::ON) {
            continue;
        }
        assert!(
            now.iter().any(|k| covers(e.key, k)),
            "{page}: {} ({}) has no row the keyboard can reach: {now:?}",
            e.name,
            e.key
        );
    }
}

/// Folds and values a change may have shut, put back (the cursor stays).
fn open_all_keeping(h: &mut H) {
    let key = h.v.cursor.key.clone();
    let at = h.v.cursor.at;
    open_all(h);
    h.v.cursor.key = key;
    h.v.cursor.at = at;
}

#[test]
fn sound_by_keys_alone() {
    walk_page("sound");
}

#[test]
fn timing_by_keys_alone() {
    walk_page("timing");
}

#[test]
fn tone_by_keys_alone() {
    walk_page("tone");
}

#[test]
fn display_by_keys_alone() {
    walk_page("display");
}

#[test]
fn widget_by_keys_alone() {
    walk_page("widget");
}

#[test]
fn library_by_keys_alone() {
    walk_page("library");
}

#[test]
fn about_by_keys_alone() {
    walk_page("about");
}

#[test]
fn experimental_by_keys_alone() {
    walk_page("experimental");
}

#[test]
fn the_cursor_scrolls_its_row_clear_on_a_small_window() {
    let mut h = H::new("display");
    h.size = SMALL;
    open_all(&mut h);
    h.draw();
    h.press(Key::ArrowDown, true);
    let n = h.v.rows.len();
    let panel = SettingsView::panel_rect(Rect::from_min_size(Pos2::ZERO, SMALL));
    for down in [true, false] {
        for _ in 0..n {
            h.press(if down { Key::ArrowDown } else { Key::ArrowUp }, true);
            h.frame(Vec::new(), true);
            let r = h.at().unwrap();
            // (the header ends 80 under the panel's top; the fades are 24; the foot line starts 26 from its foot)
            let big = r.rect.height() > 200.0;
            // (at the page's very top or foot there's no fade, and nothing further to scroll)
            let top = panel.min.y + if h.v.scroll < 0.5 { 80.0 } else { 100.0 };
            let foot = panel.max.y
                - if h.v.scroll >= h.v.max_scroll - 1.0 {
                    26.0
                } else {
                    44.0
                };
            assert!(
                big || r.rect.min.y >= top && r.rect.max.y <= foot,
                "{}: {:?} in {panel:?}, scroll {} of {}",
                r.key,
                r.rect,
                h.v.scroll,
                h.v.max_scroll
            );
        }
    }
    assert_eq!(h.v.scroll, 0.0, "back at the top, the title shows");
}

#[test]
fn a_mouse_user_never_sees_the_ring() {
    for (page, ..) in nav::pages().iter().copied() {
        let mut h = H::new(page);
        h.draw();
        let mut p = pos2(100.0, 100.0);
        for _ in 0..5 {
            p += vec2(90.0, 60.0);
            let click = |pressed| Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            h.frame(vec![Event::PointerMoved(p)], false);
            assert_eq!(h.rings, 0, "{page}");
            h.frame(vec![click(true)], false);
            h.frame(vec![click(false)], false);
            assert_eq!(h.rings, 0, "{page}");
        }
    }
    // the keyboard shows it, the mouse takes it away, an arrow brings it back where it was
    let mut h = H::new("display");
    h.draw();
    h.frame(vec![Event::PointerMoved(pos2(300.0, 300.0))], true);
    h.press(Key::ArrowDown, true);
    h.press(Key::ArrowDown, true);
    let key = h.v.cursor.key.clone();
    assert_eq!(h.rings, 1);
    h.frame(vec![Event::PointerMoved(pos2(360.0, 330.0))], true);
    assert_eq!(h.rings, 0);
    h.press(Key::ArrowDown, true);
    assert_eq!((h.rings, h.v.cursor.key.clone()), (1, key));
}

#[test]
fn a_row_that_goes_does_not_trap_the_cursor() {
    let mut h = H::new("widget");
    h.st.config.set("note_widget", true);
    h.st.config.set("note_widget_more", true); // (so the reset link is there with the widget off too)
    h.draw();
    h.press(Key::ArrowDown, true);
    for _ in 0..100 {
        h.press(Key::ArrowDown, true);
    }
    // on the reset link, then the widget off: its strips are gone, and the cursor still moves
    h.st.config.set("note_widget", false);
    h.draw();
    let at = h.v.cursor.at;
    assert!(at < h.v.rows.len());
    h.press(Key::ArrowUp, true);
    assert_eq!(h.v.cursor.at, at - 1);
}

#[test]
fn a_card_moves_with_left_and_right() {
    let mut h = H::new("display");
    h.draw();
    h.press(Key::ArrowDown, true);
    for _ in 0..100 {
        if h.at().is_some_and(|r| covers("tile", &r.key)) {
            break;
        }
        h.press(Key::ArrowDown, true);
    }
    let first = h.at().unwrap().key.clone();
    let order = |h: &H| {
        crate::player::tiles::tile_order(&h.st)
            .iter()
            .map(|o| o.0)
            .collect::<Vec<_>>()
    };
    let was = order(&h);
    h.press(Key::ArrowRight, true);
    assert_eq!(order(&h)[1], was[0]);
    h.draw();
    assert_eq!(
        h.v.cursor.key.as_deref(),
        Some(first.as_str()),
        "the cursor goes with the card"
    );
    h.press(Key::ArrowLeft, true);
    assert_eq!(order(&h), was);
}

#[test]
fn every_setting_is_found_by_its_name() {
    for (i, e) in search::ENTRIES.iter().enumerate() {
        if e.key == "fold:nam" && !crate::captures::ON {
            continue;
        }
        let hits = search::find(e.name);
        assert!(
            hits.iter().take(3).any(|&h| h == i),
            "{}: {:?}",
            e.name,
            names(&hits)
        );
    }
}

fn names(hits: &[usize]) -> Vec<&'static str> {
    hits.iter().take(5).map(|&i| search::ENTRIES[i].name).collect()
}

#[test]
fn a_players_words_find_it() {
    for (word, want) in [
        ("delay", "Guitar latency"),
        ("lag", "Guitar latency"),
        ("loud", "Even out song levels"),
        ("quiet", "Even out song levels"),
        ("colour blind", "String colours"),
        ("color blind", "String colours"),
        ("bigger notes", "Tab size"),
        ("bigger notes", "Note size on the highway"),
        ("hear my guitar", "Hear my guitar"),
        ("metronome", "Click (Shift M)"),
        ("slow down", "Speed"),
    ] {
        let hits = search::find(word);
        assert!(
            names(&hits).iter().take(3).any(|n| *n == want),
            "{word}: {:?}",
            names(&hits)
        );
    }
    for word in ["sound", "delay", "colours"] {
        assert!(!search::find(word).is_empty(), "the empty result suggests {word}");
    }
    assert!(search::find("xyzzy").is_empty());
    assert_eq!(
        search::nothing("xyz"),
        "Nothing called 'xyz'. Try sound, delay or colours."
    );
}

#[test]
fn the_song_screens_routes_name_its_tabs() {
    for (route, tab) in search::ROUTE_TABS {
        assert!(route.ends_with(tab.label()), "{route}");
    }
}

/// R2 H6: a result rings its own row or nothing, whatever is missing on the page: never another, where a second
/// Enter would start something else ("reset sound" with nothing to reset rang Set up my guitar).
#[test]
fn every_result_rings_its_own_row_or_none() {
    let mut missed = 0;
    // (the plain first start: no widget, nothing to reset; then the widget on and something off its default)
    for some in [false, true] {
        for (i, e) in search::ENTRIES.iter().enumerate() {
            if e.page.is_empty() || (e.key == "fold:nam" && !crate::captures::ON) {
                continue;
            }
            let mut h = H::new("sound");
            h.st.config.set("select_preview", false);
            if some {
                h.st.config.set("note_widget", true);
                h.st.config.set("volume_master", 0.4);
                h.st.config.set("show_fingers", false);
            }
            h.v.go_to(&format!("{i}:key"));
            h.draw();
            assert_eq!(h.v.section, e.page, "{}", e.name);
            match h.at() {
                Some(row) => {
                    assert!(covers(e.key, &row.key), "{}: on {}", e.name, row.key);
                    assert_eq!(h.rings, 1, "{}", e.name);
                }
                None => {
                    missed += 1;
                    assert_eq!(h.rings, 0, "{}: a ring with no row", e.name);
                    let said = h.v.message.as_ref().map_or("", |m| m.0.as_str());
                    assert!(!said.is_empty(), "{}: nothing says why", e.name);
                    let acts = h.press(Key::Enter, false);
                    assert!(acts.is_empty(), "{}: Enter did {acts:?}", e.name);
                }
            }
        }
    }
    assert!(missed > 0, "a missing row was met");
    let i = search::find("reset sound")[0];
    let mut h = H::new("sound");
    h.v.go_to(&format!("{i}:key"));
    h.draw();
    assert_eq!(h.rings, 0);
    assert_eq!(
        h.v.message.as_ref().unwrap().0,
        "Nothing to reset: Sound is as it came"
    );
    assert!(h.press(Key::Enter, false).is_empty());
    assert!(h.v.setup.is_none());
}

/// R2 M1: every label a player reads, on the song screen and in Settings, finds its own setting first.
#[test]
fn every_label_finds_its_own_setting_first() {
    let mut bad = Vec::new();
    let mut check = |label: &str, want: &str| {
        let hits = search::find(label);
        if hits.first().map(|&i| search::ENTRIES[i].name) != Some(want) {
            bad.push(format!("(\"{label}\", \"{want}\"): {:?}", names(&hits)));
        }
    };
    for e in search::ENTRIES {
        if e.key != "fold:nam" || crate::captures::ON {
            check(e.name, e.name);
        }
    }
    for (label, want) in [
        // the song screen: the toolbar's size cards, the Controls tabs
        ("tab size", "Tab size"),
        ("zoom", "Tab size"),
        ("bar width", "Tab size"),
        ("string spacing", "Tab size"),
        ("note size", "Note size on the highway"),
        ("highway size", "Note size on the highway"),
        ("note speed", "Note speed on the highway"),
        ("camera", "Camera on the highway"),
        ("note boxes", "Highway note boxes"),
        ("note colours", "Highway note colours"),
        ("notes and strings", "Highway notes and strings"),
        ("shade", "Highway background shade"),
        ("glow", "Highway glow"),
        ("light show", "Highway: Light show"),
        ("crowd", "Highway: Crowd"),
        ("tone changes", "Highway: Tone changes"),
        ("sections", "Highway: Sections"),
        ("beat pulse", "Highway: Beat pulse"),
        ("low e at the bottom", "Low E at the bottom (I)"),
        ("lyrics over the highway", "Lyrics over the highway (Y)"),
        ("lyrics under the notes", "Lyrics under the notes"),
        ("written as", "Notation (S, N)"),
        ("rhythm notation", "Notation (S, N)"),
        ("chord names", "Chord names (K)"),
        ("compact rows", "Compact rows (C)"),
        ("full screen", "Full screen (F)"),
        ("adapt as i play", "Difficulty"),
        ("new songs start at", "Difficulty"),
        ("save as a lick", "Loop"),
        ("note by note", "Note by note (W)"),
        ("count-in", "Count-in (Shift C)"),
        ("click", "Click (Shift M)"),
        ("record a take", "Record a take (Ctrl R)"),
        ("listen back", "Record a take (Ctrl R)"),
        ("review the run", "Review the run (E)"),
        ("tone", "Tone outside songs"),
        ("in the song", "In the song (G)"),
        ("pitch", "Pitch and tuning"),
        ("capo", "Pitch and tuning"),
        ("output", "Output"),
        ("hear my guitar", "Hear my guitar"),
        ("hear my bass", "Hear my guitar"),
        // Settings' own words
        ("instrument", "Instrument on this input"),
        ("guitar input", "Guitar input"),
        ("start on my rs setup", "RS2014 setup"),
        ("look for devices", "All devices"),
        ("input level", "Calibrate my input"),
        ("what's plugged in", "This input is"),
        ("input boost", "Input boost by hand"),
        ("auto calibrate", "Auto calibrate from my playing"),
        ("chart sync", "Chart sync (per song)"),
        ("other tones", "Other tones"),
        ("add folder", "Add a song folder"),
        ("recordings folders", "Recordings folders"),
        ("load keys file", "Load keys file"),
        ("report a bug", "Report a bug"),
        ("backups", "Backups of your data"),
        ("all view", "Widget: All view"),
        ("how to hold it", "Widget: How to hold it"),
        ("heat trail", "Widget: Heat trail"),
    ] {
        check(label, want);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn ctrl_f_types_and_enter_opens_the_setting() {
    let mut h = H::new("sound");
    h.draw();
    h.frame(vec![key_event(Key::F, Modifiers::COMMAND)], true);
    // letters that are a page's own keys are typing here
    let acts = h.frame(
        vec![key_event(Key::M, Modifiers::NONE), Event::Text("m".into())],
        true,
    );
    assert!(acts.is_empty(), "{acts:?}");
    h.press(Key::Backspace, true);
    h.frame(vec![Event::Text("colour blind".into())], true);
    assert_eq!(h.v.search.query, "colour blind");
    assert_eq!(h.rings, 0, "no ring until an arrow");
    h.press(Key::ArrowDown, true);
    assert_eq!((h.rings, h.v.search.at), (1, 0));
    h.press(Key::Enter, true);
    h.draw();
    assert_eq!(h.v.section, "display");
    assert_eq!(h.v.cursor.key.as_deref(), Some("toggle:string_colors:off"));
    assert_eq!(h.rings, 1);
    assert!(!h.v.search.active());
    // Esc: first the search, then Settings
    h.draw();
    assert!(h.v.nav_lit && h.v.done_esc);
    h.frame(vec![key_event(Key::F, Modifiers::COMMAND)], true);
    h.frame(vec![Event::Text("xyz".into())], true);
    h.draw();
    // (R2 M13: results from every page light none of them, and Esc is the search's)
    assert!(!h.v.nav_lit && !h.v.done_esc);
    h.press(Key::Escape, true);
    assert!(!h.v.closed && h.v.search.query.is_empty());
    h.press(Key::Escape, true);
    assert!(h.v.closed);
}

#[test]
fn a_result_clicked_is_ringed_for_about_a_second() {
    let mut h = H::new("sound");
    let i = search::find("guitar latency")[0];
    h.v.go_to(&format!("{i}:mouse"));
    h.draw();
    assert_eq!(h.rings, 1);
    std::thread::sleep(Duration::from_millis(1100));
    h.draw();
    assert_eq!(h.rings, 0);
}

/// A control made straight from `widgets` has no row for the cursor: add it with `self.row` / `choice` / `radios`
/// (or use `self.button`, `switch_row`, `fold`), then count it here.
#[test]
fn no_control_without_a_row() {
    let direct = |src: &str| {
        let code = src.split("#[cfg(test)]").next().unwrap();
        [
            "widgets::segmented(",
            "widgets::radio_rows(",
            "widgets::button(",
            "interact(",
        ]
        .map(|w| code.matches(w).count())
    };
    for (name, src, want) in [
        ("audio.rs", include_str!("audio.rs"), [4, 3, 0, 0]),
        ("timing.rs", include_str!("timing.rs"), [0, 0, 0, 0]),
        ("tone.rs", include_str!("tone.rs"), [3, 0, 0, 0]),
        ("pages.rs", include_str!("pages.rs"), [4, 0, 0, 3]),
        ("widget.rs", include_str!("widget.rs"), [0, 0, 0, 0]),
        ("library.rs", include_str!("library.rs"), [1, 0, 0, 0]),
        ("convert.rs", include_str!("convert.rs"), [0, 0, 0, 0]),
        ("updates.rs", include_str!("updates.rs"), [0, 0, 0, 0]),
        ("nam.rs", include_str!("nam.rs"), [2, 0, 0, 0]),
    ] {
        assert_eq!(direct(src), want, "{name}");
    }
}

/// The door to the amp room says all its words (P63.7: its key was drawn too narrow for its icon).
#[test]
fn the_amp_rooms_key_says_all_its_words() {
    let mut h = H::new("tone");
    for size in [vec2(1200.0, 800.0), SMALL] {
        h.size = size;
        h.draw();
        let key: Vec<_> = h.words.iter().filter(|w| w.starts_with("Open the")).collect();
        assert_eq!(key, ["Open the amp room"], "{size:?}");
    }
}
