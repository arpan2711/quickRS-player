//! Find a setting (P61.20, D950; new in quickRS): the box in Settings' header (Ctrl F) finds any setting by its name
//! or by the words a player would use for it. The results take the page's place (name, where it is, what it's set to);
//! Enter or a click opens its page with the row ringed for a second. The song screen's Controls are in the list too,
//! with their route. A new setting needs a line in `ENTRIES` (the tests draw every page and say so).

use eframe::egui;
use egui::{Align2, Event, Key, Rect, Ui, pos2, vec2};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::{self, t};
use qrs_ui::units::px;
use qrs_ui::widgets;

use super::{SettingsView, centre_y, cursor, nav};
use crate::library::{draw_search, search_clear_rect};
#[cfg(test)]
use crate::player::controls::CtrlTab;
use crate::state::AppState;
use crate::textfield::{Edit, Field};

/// One findable thing: a setting on one of the pages, or a control on the song screen.
pub(super) struct Entry {
    /// The page it's on; "" the song screen's.
    pub page: &'static str,
    /// Its row's key (`cursor::Row`; the start of one, up to a ":"); for a song screen's control, its route.
    pub key: &'static str,
    pub name: &'static str,
    /// Other words for it, comma separated.
    pub words: &'static str,
    /// The folds to open so its row shows.
    pub folds: &'static [&'static str],
    /// What's said when its row isn't on the page (it shows only for some setups): no row is ringed in its place.
    pub why: &'static str,
}

const fn e(page: &'static str, key: &'static str, name: &'static str, words: &'static str) -> Entry {
    Entry {
        page,
        key,
        name,
        words,
        folds: &[],
        why: "",
    }
}

impl Entry {
    const fn fold(mut self, f: &'static [&'static str]) -> Entry {
        self.folds = f;
        self
    }
    const fn why(mut self, w: &'static str) -> Entry {
        self.why = w;
        self
    }
    /// This build has it at all: NAM's row only with NAM, Turbo only on Windows (`fastout::Shown::switch`).
    pub(super) fn here(&self) -> bool {
        match self.key {
            "fold:nam" => crate::captures::ON,
            "exclusive" => cfg!(windows),
            _ => true,
        }
    }
}

const WIDGET: &str = "Turn on quickRS Widget first";
const KEYS: &str = "Shows when there are keys to set";
const PRACTICE: &str = "Song screen \u{203a} Controls \u{203a} Practice";
const SOUND: &str = "Song screen \u{203a} Controls \u{203a} Sound";
const VIEW: &str = "Song screen \u{203a} Controls \u{203a} View";
const SIZE: &str = "Song screen \u{203a} Tab size, on the tab";

/// Every setting, in page order, then the song screen's.
pub(super) const ENTRIES: &[Entry] = &[
    // Sound
    e(
        "sound",
        "setup:open",
        "Set up my guitar",
        "guitar setup, wizard, new interface, set up again",
    ),
    e(
        "sound",
        "calinst",
        "Instrument on this input",
        "bass, guitar, 5 string, five string",
    ),
    e(
        "sound",
        "fold:dev_input",
        "Guitar input",
        "input device, interface, microphone, cable, asio, choose input, no sound from guitar",
    ),
    e("sound", "ch", "Input channel", "channel, jack, which socket")
        .why("Shows for an input with more than one channel"),
    e(
        "sound",
        "fold:dev_output",
        "Output",
        "output device, speakers, headphones, no sound, where the song plays",
    ),
    e(
        "sound",
        "monitor",
        "Hear my guitar",
        "hear my bass, monitor, hear myself, can't hear my guitar, mute guitar, guitar silent",
    ),
    e(
        "sound",
        "toggle:even_song_levels",
        "Even out song levels",
        "loud, quiet, volume, loudness, normalise, songs jump in volume, too loud, too quiet",
    ),
    e(
        "sound",
        "songtarget",
        "How loud songs play",
        "loud, quiet, song level, volume target, louder, quieter",
    )
    .why("Turn on Even out song levels first"),
    e(
        "sound",
        "setup:calibrate",
        "Calibrate my input",
        "input level, gain, too loud, too quiet, clipping, pick up notes, noise",
    ),
    e(
        "sound",
        "calkind",
        "This input is",
        "dry, amp, modeller, mic, what's plugged in",
    )
    .why("Shows once an input is listening"),
    e(
        "sound",
        "fold:trim",
        "Input boost by hand",
        "trim, gain, louder guitar, quiet input",
    ),
    e(
        "sound",
        "cal:match",
        "Match how hard I play",
        "drive, distortion, too much gain",
    )
    .fold(&["trim"])
    .why("Shows once your input is calibrated"),
    e(
        "sound",
        "fold:rs_setup",
        "RS2014 setup",
        "rs asio, ini, start from my setup, start on my rs setup",
    ),
    e(
        "sound",
        "fold:devices",
        "All devices",
        "look for devices, virtual device, device missing, rescan devices",
    ),
    e(
        "sound",
        "reset",
        "Reset Sound to defaults",
        "start over, restore, undo",
    ),
    // Timing
    e(
        "timing",
        "tauto",
        "Auto calibrate from my playing",
        "latency, lag, delay, automatic timing, auto timing",
    ),
    e(
        "timing",
        "ms:input_offset",
        "Guitar latency",
        "latency, lag, delay, bass latency, notes marked late, notes marked early, timing is off, out of time",
    ),
    e(
        "timing",
        "screen:toggle",
        "Screen line up",
        "picture, tv, lag, delay, sync, video, flash and click, game mode",
    ),
    e(
        "timing",
        "slider:screen",
        "Picture earlier or later",
        "display offset, video delay, picture behind the sound",
    ),
    e(
        "timing",
        "screen:use",
        "Use this picture timing",
        "save screen timing",
    )
    .why("Move the picture first, under Screen line up"),
    e(
        "timing",
        "exclusive",
        "Turbo",
        "low latency, low-latency output, lag, delay, fast, exclusive, wasapi",
    )
    .why("This output has no Turbo to switch"),
    e(
        "timing",
        "buffer",
        "Buffer",
        "latency, lag, delay, crackles, glitches, pops, stutter, samples",
    ),
    e(
        "timing",
        "fold:chartsync",
        "Chart sync (per song)",
        "song out of sync, notes early, notes late, one song is off",
    ),
    e(
        "timing",
        "reset",
        "Reset Timing to defaults",
        "start over, restore, undo",
    ),
    // Tone
    e(
        "tone",
        "tone-main",
        "Tone outside songs",
        "sound of my guitar, amp sound, clean, crunch, lead, distortion, your sound, menus, idle",
    ),
    e(
        "tone",
        "tone-songs",
        "Tone in songs",
        "song's tone, the song's own tone, follow the song, keep my tone",
    ),
    e(
        "tone",
        "toneothers",
        "Other tones",
        "as is, acoustic, bass, custom, no effects",
    ),
    e(
        "tone",
        "amproom",
        "Open the amp room",
        "pedals, amp, cab, rig, effects, saved sounds",
    ),
    e(
        "tone",
        "fold:asis",
        "What \u{201c}As is\u{201d} means",
        "modeller, raw, own amp",
    ),
    e(
        "tone",
        "fold:nam",
        "NAM captures",
        "neural amp modeler, tone3000, real amps",
    ),
    e(
        "tone",
        "reset",
        "Reset Tone to defaults",
        "start over, restore, undo",
    ),
    // Display
    e(
        "display",
        "theme",
        "Theme",
        "colour, color, dark mode, light mode, daylight, midnight, graphite, black, bright",
    ),
    e(
        "display",
        "textsize",
        "Text size",
        "bigger text, bigger words, font size, scale, larger, can't read, small writing",
    ),
    e(
        "display",
        "toggle:less_motion",
        "Less motion",
        "animation, animations, reduce motion, reduced motion, moving, effects, fades, dizzy",
    ),
    e(
        "display",
        "toggle:string_colors",
        "String colours",
        "colour blind, colourblind, color blind, colorblind, string colors, rs colours",
    ),
    e(
        "display",
        "toggle:show_fingers",
        "Fretting fingers",
        "finger numbers, fingering",
    ),
    e(
        "display",
        "fold:notation",
        "Fine-tune notation",
        "rhythm, sheet music, score",
    ),
    e("display", "nota:snap", "Snap to beats", "notation").fold(&["notation"]),
    e("display", "nota:rests", "Rests", "notation").fold(&["notation"]),
    e("display", "nota:beams", "Beams & ties", "notation").fold(&["notation"]),
    e("display", "nota:triplets", "Triplets", "notation").fold(&["notation"]),
    e(
        "display",
        "hwbg",
        "Highway background",
        "stage, venue, picture behind the notes, backdrop",
    ),
    e(
        "display",
        "hwlook:hw_notes",
        "Highway notes and strings",
        "look, strings, faint notes",
    ),
    e(
        "display",
        "hwlook:hw_shade",
        "Highway background shade",
        "dim, darker, too busy, brightness",
    ),
    e(
        "display",
        "hwlook:hw_glow",
        "Highway glow",
        "bloom, effects, too bright",
    ),
    e(
        "display",
        "fold:hwfile",
        "From the song's file",
        "stage data, what the song brings",
    ),
    e(
        "display",
        "toggle:hw_rs_lights",
        "Highway: Light show",
        "lights, stage",
    )
    .fold(&["hwfile"]),
    e(
        "display",
        "toggle:hw_rs_crowd",
        "Highway: Crowd",
        "audience, cheers",
    )
    .fold(&["hwfile"]),
    e(
        "display",
        "toggle:hw_rs_tones",
        "Highway: Tone changes",
        "tone line",
    )
    .fold(&["hwfile"]),
    e(
        "display",
        "toggle:hw_rs_sections",
        "Highway: Sections",
        "verse, chorus",
    )
    .fold(&["hwfile"]),
    e(
        "display",
        "toggle:hw_rs_beats",
        "Highway: Beat pulse",
        "beats, pulse",
    )
    .fold(&["hwfile"]),
    e(
        "display",
        "tile",
        "Card order",
        "move cards, layout, rearrange, order of the cards",
    ),
    e("display", "fold:morelooks", "More looks", "looks"),
    e(
        "display",
        "hwcolours",
        "Highway note colours",
        "colour blind, colourblind, color blind, colorblind, vivid",
    )
    .fold(&["morelooks"]),
    e(
        "display",
        "hwgem",
        "Highway note boxes",
        "box size, bigger boxes, smaller boxes",
    )
    .fold(&["morelooks"]),
    e(
        "display",
        "tunerface",
        "Tuner face",
        "tuner style, tuner look, needle, strobe, pedal, arc lamps, digital, change tuner",
    ),
    e(
        "display",
        "reset",
        "Reset Display to defaults",
        "start over, restore, undo",
    ),
    // Widget
    e(
        "widget",
        "notewidget",
        "quickRS Widget",
        "note widget, always on top, tuner window, floating",
    ),
    e(
        "widget",
        "toggle:note_widget_more",
        "Widget: All view",
        "scale, chord, hold, heat",
    )
    .why(WIDGET),
    e(
        "widget",
        "toggle:note_widget_lock",
        "Widget: Locked",
        "click through, stuck widget, unlock",
    )
    .why(WIDGET),
    e(
        "widget",
        "toggle:note_widget_chords",
        "Widget: Chord names",
        "chord",
    )
    .why(WIDGET),
    e(
        "widget",
        "toggle:note_widget_hold",
        "Widget: How to hold it",
        "shape, fingers",
    )
    .why(WIDGET),
    e("widget", "toggle:note_widget_heat", "Widget: Heat trail", "heat").why(WIDGET),
    e(
        "widget",
        "fold:widget-doing",
        "Widget: What it's doing",
        "cpu, listening",
    )
    .why(WIDGET),
    e(
        "widget",
        "reset",
        "Reset Widget to defaults",
        "restore defaults, start over",
    ),
    // Library
    e(
        "library",
        "addfolder",
        "Add a song folder",
        "import songs, my songs are missing, add music, dlc",
    ),
    e("library", "rmfolder", "Remove a song folder", "folders").why("No song folder added yet"),
    e(
        "library",
        "rescan",
        "Rescan folders",
        "refresh songs, new songs not showing, reload",
    ),
    e(
        "library",
        "searchdlc",
        "Search RS's dlc folder",
        "dlc, installed game songs",
    ),
    e(
        "library",
        "toggle:select_preview",
        "Preview the selected song",
        "preview, clip, music when I pick a song, loud, quiet",
    ),
    e(
        "library",
        "prefer",
        "Songs in both formats",
        "psarc, feedpak, which copy plays, duplicate",
    )
    .why("Shows once a song is there both as .psarc and as a feedpak"),
    e(
        "library",
        "box:psarc",
        "RS keys",
        "psarc key, sng key, decrypt, locked songs, songs won't open",
    )
    .fold(&["keys"])
    .why(KEYS),
    e("library", "findkeys", "Find my keys", "keys, rsmods")
        .fold(&["keys"])
        .why(KEYS),
    e("library", "loadkeys", "Load keys file", "keys.json")
        .fold(&["keys"])
        .why(KEYS),
    e(
        "library",
        "fold:convert",
        "Convert songs to feedpaks",
        "psarc, export, without keys",
    ),
    e(
        "library",
        "fold:recordings",
        "Recordings folders",
        "where are my recordings, takes, wav, record",
    ),
    e(
        "library",
        "reset",
        "Reset Library to defaults",
        "start over, restore, undo",
    ),
    // About
    e(
        "about",
        "toggle:update_check",
        "Check for updates on start",
        "update, automatic updates, internet",
    ),
    e(
        "about",
        "update:check",
        "Check for updates",
        "update, new version, upgrade",
    ),
    e(
        "about",
        "whatsnew",
        "What's new",
        "changes, release notes, version",
    ),
    e(
        "about",
        "fold:updcheck",
        "How updates are checked",
        "privacy, download",
    ),
    e(
        "about",
        "shortcut",
        "Desktop shortcut",
        "icon, app menu, start menu",
    )
    .why("Not offered on this computer"),
    e(
        "about",
        "update:bug",
        "Report a bug",
        "help, problem, crash, feedback, contact",
    ),
    e("about", "update:log", "Show the log file", "logs, error, crash"),
    e(
        "about",
        "firstsetup",
        "Run the first-time setup again",
        "wizard, welcome, start again",
    ),
    e(
        "about",
        "reset:all",
        "Reset all settings",
        "factory reset, start over, restore defaults",
    ),
    e(
        "about",
        "backups:open",
        "Backups of your data",
        "restore, lost scores, open the backups folder",
    ),
    // Experimental
    e(
        "experimental",
        "toggle:exp_levels",
        "Difficulty levels",
        "experimental, dynamic difficulty, easier, fewer notes, level",
    ),
    e(
        "experimental",
        "toggle:exp_teacher",
        "Teacher card",
        "experimental, teacher, phrase level, coach",
    ),
    e(
        "experimental",
        "reset",
        "Reset Experimental to defaults",
        "start over, restore, undo",
    ),
    // the song screen's Controls
    e(
        "",
        PRACTICE,
        "Speed",
        "slow down, tempo, slower, faster, half speed",
    ),
    e(
        "",
        PRACTICE,
        "Difficulty",
        "easier, harder, fewer notes, level up, adapt as i play, new songs start at",
    ),
    e(
        "",
        PRACTICE,
        "Loop",
        "repeat a part, practise a section, riff, save as a lick, lick, clear the loop",
    ),
    e(
        "",
        PRACTICE,
        "Note by note (W)",
        "wait mode, waits for me, step through",
    ),
    e("", PRACTICE, "Continuous (O)", "loop without stopping"),
    e("", PRACTICE, "Ear mode (H)", "hide notes, by ear"),
    e("", PRACTICE, "Count-in (Shift C)", "countdown, 3 2 1"),
    e("", PRACTICE, "Click (Shift M)", "metronome"),
    e(
        "",
        PRACTICE,
        "Record a take (Ctrl R)",
        "record myself, listen back",
    ),
    e("", PRACTICE, "Review the run (E)", "spots to practise, mistakes"),
    e(
        "",
        SOUND,
        "Volumes: the knobs under a song",
        "loud, quiet, song volume, guitar volume, master, turn down, turn up",
    ),
    e(
        "",
        SOUND,
        "Pitch and tuning",
        "transpose, drop d, another tuning, semitone, capo",
    ),
    e(
        "",
        SOUND,
        "Stems",
        "mute the guitar in the song, backing track, solo, drums",
    ),
    e("", SOUND, "In the song (G)", "synth, recorded, guitar track"),
    e(
        "",
        VIEW,
        "Notation (S, N)",
        "tab, sheet music, rhythm, written as, rhythm notation",
    ),
    e("", VIEW, "Chord names (K)", "numerals, roman"),
    e(
        "",
        VIEW,
        "Full view (F)",
        "full screen, fill the window, bigger tab, see more of the tab",
    ),
    e("", VIEW, "Compact rows (C)", "smaller rows, see more lines"),
    e(
        "",
        SIZE,
        "Tab size",
        "zoom, note size, bigger notes, smaller notes, bar width, string spacing, bigger tab",
    ),
    e("", VIEW, "Lyrics under the notes", "words, karaoke"),
    e("", VIEW, "Bars the same width", "even bars"),
    e("", VIEW, "Mark misses and timing", "struck through, late marks"),
    e("", VIEW, "Notes the level leaves out, faded", "hidden notes"),
    e("", VIEW, "PDF as I play it now", "export, print, paper"),
    e("", VIEW, "Fret number on every new note", "fret numbers"),
    e(
        "",
        VIEW,
        "Note size on the highway",
        "bigger notes, smaller notes, zoom, far away, size, note size, highway size",
    ),
    e(
        "",
        VIEW,
        "Note speed on the highway",
        "scroll speed, notes too fast",
    ),
    e(
        "",
        VIEW,
        "Camera on the highway",
        "steady, moving view, motion sickness",
    ),
    e(
        "",
        VIEW,
        "Low E at the bottom (I)",
        "flip strings, upside down, invert, left handed",
    ),
    e("", VIEW, "Lyrics over the highway (Y)", "words, karaoke"),
];

/// What the box says before anything's typed, and when nothing fits.
const HINT: &str = "Find a setting";

pub(super) fn nothing(q: &str) -> String {
    format!("Nothing called '{q}'. Try sound, delay or colours.")
}

/// Lower case, hyphens and punctuation to spaces.
fn plain(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// How well an entry fits `q` (`plain`); 0: not at all.
fn score(e: &Entry, q: &str) -> u32 {
    let name = plain(e.name);
    // (a phrase at a word's start: "loud" finds "how loud songs play", not "cloud")
    let starts_in = |s: &str| s.starts_with(q) || s.contains(&format!(" {q}"));
    let words: Vec<String> = e.words.split(',').map(plain).collect();
    // (a setting before the song screen's controls when they fit alike)
    let here = u32::from(!e.page.is_empty());
    let base = if name == q {
        100
    } else if name.starts_with(q) {
        80
    } else if words.iter().any(|w| w == q) {
        70
    } else if starts_in(&name) {
        60
    } else if words.iter().any(|w| starts_in(w)) {
        50
    } else {
        // every word typed starts a word somewhere: its name, its other words, its page's name
        let page = if e.page.is_empty() { "song screen" } else { e.page };
        let all = format!("{name} {} {page}", words.join(" "));
        let found = q.split(' ').all(|t| all.split(' ').any(|w| w.starts_with(t)));
        if !found {
            return 0;
        }
        30
    };
    base * 2 + here
}

/// The entries fitting `query`, best first (ties: the list's order).
pub(super) fn find(query: &str) -> Vec<usize> {
    let q = plain(query);
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u32, usize)> = ENTRIES
        .iter()
        .enumerate()
        .filter(|(_, e)| e.here())
        .map(|(i, e)| (score(e, &q), i))
        .filter(|h| h.0 > 0)
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter().map(|h| h.1).collect()
}

/// What an entry is set to now, "" when it's a key to press (or the page says it better).
fn value(st: &AppState, song_open: bool, e: &Entry) -> String {
    let on = |k: &str, d: bool| if st.config.bool(k, d) { "On" } else { "Off" }.to_string();
    let cfg = &st.config;
    match e.key {
        "calinst" => st.instrument().noun_cap().to_string(),
        "monitor" => if st.monitor_on() { "On" } else { "Off" }.into(),
        "toggle:even_song_levels" => if crate::songlevel::enabled(cfg) {
            "On"
        } else {
            "Off"
        }
        .into(),
        "songtarget" => {
            let target = crate::songlevel::target(cfg);
            qrs_audio::songlevel::TARGETS
                .iter()
                .position(|v| *v == target)
                .map(crate::songlevel::target_words)
                .unwrap_or_default()
        }
        "tauto" => if crate::timing_cal::auto_on(cfg) {
            "On"
        } else {
            "Off"
        }
        .into(),
        "ms:input_offset" => super::delay_label(cfg.f64("input_offset", 0.0)),
        "slider:screen" => super::screen_sync::pick_words(-cfg.f64("display_offset", 0.0) * 1000.0),
        "exclusive" => {
            let x = st.audio.as_ref().is_some_and(|a| a.prefs().exclusive);
            if x { "On" } else { "Off" }.into()
        }
        "buffer" => match st.audio.as_ref().and_then(|a| a.prefs().buffer) {
            Some(n) => n.to_string(),
            None => "Auto".into(),
        },
        "tone-main" => crate::tones::outside_label(cfg).to_string(),
        "tone-songs" => if crate::tones::songs_own(cfg) {
            "Song's own"
        } else {
            "Same"
        }
        .into(),
        "theme" => theme::theme().label().to_string(),
        "textsize" => format!("{}%", text::text_size()),
        "toggle:string_colors" => on("string_colors", false),
        "toggle:show_fingers" => on(crate::player::hints::FINGERS_KEY, true),
        "notewidget" => if crate::notewidget::enabled(cfg) {
            "On"
        } else {
            "Off"
        }
        .into(),
        "toggle:note_widget_more" => on("note_widget_more", false),
        "toggle:note_widget_lock" => on("note_widget_lock", false),
        "toggle:note_widget_chords" => on("note_widget_chords", true),
        "toggle:note_widget_hold" => on("note_widget_hold", true),
        "toggle:note_widget_heat" => on("note_widget_heat", crate::notewidget::HEAT_DEFAULT),
        "toggle:exp_levels" => on(crate::experimental::LEVELS, false),
        "toggle:exp_teacher" => on(crate::experimental::TEACHER, false),
        "toggle:select_preview" => on("select_preview", true),
        "searchdlc" => if cfg.search_dlc() { "On" } else { "Off" }.into(),
        "toggle:update_check" => on(crate::update::KEY_CHECK, true),
        "fold:nam" if song_open => String::new(),
        k if k.starts_with("nota:") => {
            let v = cfg
                .get("notation")
                .and_then(|m| m.get(&k[5..]))
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            if v { "On" } else { "Off" }.into()
        }
        k if k.starts_with("toggle:hw_rs_") => on(&k[7..], false),
        _ => String::new(),
    }
}

/// The box and what's in it.
#[derive(Default)]
pub(super) struct Search {
    pub query: String,
    /// Where you are in it (P61.R3 M2).
    field: Field,
    /// Typing goes to the box.
    pub focus: bool,
    /// The result Enter opens.
    pub at: usize,
    /// ↑ ↓ used: the ring is on it.
    ringed: bool,
    reveal: bool,
    /// `find` of `query`, worked out when it changes (not every frame).
    pub(super) hits: Vec<usize>,
    /// The chosen result's place as drawn.
    at_rect: Option<Rect>,
}

impl Search {
    /// The results are up.
    pub fn active(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub fn close(&mut self) {
        *self = Search::default();
    }

    pub fn set(&mut self, query: String) {
        if query != self.query {
            self.query = query;
            self.hits = find(&self.query);
            self.at = 0;
            self.ringed = false;
            self.reveal = true;
        }
    }
}

impl SettingsView {
    /// The box's keys and typing, and the results' keys. True: the event was the search's.
    pub(super) fn search_event(&mut self, ctx: &egui::Context, ev: &Event) -> bool {
        match ev {
            Event::PointerButton { pressed: true, .. } => {
                // (a click elsewhere takes the typing away; on the box, its own click gives it back)
                self.search.focus = false;
                false
            }
            Event::Key {
                key: Key::F,
                pressed: true,
                modifiers,
                ..
            } if modifiers.command => {
                if let Some(id) = ctx.memory(|m| m.focused()) {
                    ctx.memory_mut(|m| m.surrender_focus(id));
                }
                self.search.focus = true;
                self.search.field.select_all(&self.search.query);
                true
            }
            Event::Text(_) | Event::Paste(_) | Event::Copy | Event::Cut if self.search.focus => {
                self.search_edit(ctx, ev);
                true
            }
            Event::Key {
                key,
                pressed,
                repeat,
                modifiers,
                ..
            } if self.search.focus || self.search.active() => {
                if !*pressed || self.search_edit(ctx, ev) {
                    return true;
                }
                match key {
                    Key::Escape => self.search.close(),
                    Key::ArrowUp | Key::ArrowDown if !modifiers.command => {
                        let s = &mut self.search;
                        let by: i64 = if *key == Key::ArrowUp { -1 } else { 1 };
                        // (the first arrow only shows the ring)
                        if s.ringed {
                            s.at =
                                (s.at as i64 + by).clamp(0, s.hits.len().saturating_sub(1) as i64) as usize;
                        }
                        s.ringed = true;
                        s.reveal = true;
                    }
                    Key::Enter if !repeat => {
                        if let Some(&i) = self.search.hits.get(self.search.at) {
                            self.acts.push(format!("goto:{i}:key"));
                        }
                    }
                    Key::PageUp => self.scroll = (self.scroll - 400.0).clamp(0.0, self.max_scroll),
                    Key::PageDown => self.scroll = (self.scroll + 400.0).clamp(0.0, self.max_scroll),
                    Key::Tab => {
                        self.search.close();
                        return false;
                    }
                    // (letters come as text: nothing else here is a key of the page's)
                    _ => {}
                }
                true
            }
            _ => false,
        }
    }

    /// The box's own text keys. True: it took it.
    fn search_edit(&mut self, ctx: &egui::Context, ev: &Event) -> bool {
        let mut q = self.search.query.clone();
        let done = self.search.field.event(ctx, &mut q, ev, 40);
        if done == Some(Edit::Changed) {
            self.search.set(q);
            self.scroll = 0.0;
        }
        done.is_some()
    }

    /// Open a result ("<entry>:key" from the keyboard, "<entry>:mouse" a click): its page, the folds it's under, its
    /// row ringed. A song screen's control says where it is.
    pub(super) fn go_to(&mut self, arg: &str) {
        let (i, how) = arg.split_once(':').unwrap_or((arg, ""));
        let Some(entry) = i.parse::<usize>().ok().and_then(|i| ENTRIES.get(i)) else {
            return;
        };
        if entry.page.is_empty() {
            let words = format!("{}: {}", entry.name, entry.key);
            self.say(words.clone());
            // (over a song, app.rs goes back to it and says this there)
            self.song_hint = Some(words);
            return;
        }
        self.show(entry.page);
        for f in entry.folds {
            self.folds.open(f);
        }
        self.cursor.on = how == "key";
        self.cursor.flash = Some(std::time::Instant::now());
        self.cursor.want = vec![entry.key.to_string()];
        self.why = if entry.key == "reset" {
            format!(
                "Nothing to reset: {} is as it came",
                entry
                    .name
                    .trim_start_matches("Reset ")
                    .trim_end_matches(" to defaults")
            )
        } else {
            entry.why.to_string()
        };
    }

    /// The box in the header: the library search's look, quiet until it has the typing.
    pub(super) fn draw_search_box(&mut self, ui: &Ui, rect: Rect, modal: bool) {
        let p = ui.painter();
        let resp = widgets::interact(ui, rect, "set-search", egui::Sense::click());
        if ui.is_enabled() {
            crate::layoutcheck::control(ui.ctx(), ui.layer_id(), rect, HINT);
        }
        if resp.hovered() && !modal {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        let q = &self.search.query;
        let mut clear = (false, false);
        if !q.is_empty() {
            let cr = search_clear_rect(ui.ctx(), rect);
            let c = widgets::interact(ui, cr, "set-search-clear", egui::Sense::click());
            clear = (c.hovered(), c.is_pointer_button_down_on());
            if c.clicked() && !modal {
                self.search.close();
                return;
            }
        }
        draw_search(p, rect, q, &self.search.field, HINT, &["Ctrl", "F"], clear);
        if resp.clicked() && !modal {
            if !self.search.focus {
                self.search.field.select_all(&self.search.query);
            }
            self.search.focus = true;
        }
        if self.search.focus && self.search.query.is_empty() {
            widgets::focus_ring(p, rect, rect.height() / 2.0);
        }
    }

    /// The results, in the page's place. Returns their bottom.
    pub(super) fn draw_results(&mut self, ui: &mut Ui, st: &AppState, body: Rect) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        self.search.at_rect = None;
        let mut y = body.min.y;
        if self.search.hits.is_empty() {
            for line in text::wrap(
                &ctx,
                &nothing(self.search.query.trim()),
                Style::new(15.0, 700, th.text_2),
                body.width() - px(16.0),
            ) {
                y = text::draw(
                    &p,
                    &line,
                    pos2(body.min.x + px(8.0), y + px(4.0)),
                    Align2::LEFT_TOP,
                    Style::new(15.0, 700, th.text_2),
                    None,
                )
                .max
                .y;
            }
            return y;
        }
        let row_h = px(24.0) + super::line_h(&ctx, 15.0) + super::line_h(&ctx, 12.0);
        let hits = self.search.hits.clone();
        for (k, &i) in hits.iter().enumerate() {
            let entry = &ENTRIES[i];
            let r = Rect::from_min_size(pos2(body.min.x, y), vec2(body.width(), row_h));
            let chosen = k == self.search.at;
            if chosen {
                self.search.at_rect = Some(r);
            }
            if ui.clip_rect().intersects(r) {
                let resp = self.hit(ui, r, &format!("goto:{i}:mouse"));
                if chosen || resp.hovered() {
                    paint::raised(&p, r, Some(14.0), 3.0, Fill::Base, 0.0);
                }
                let v = value(st, self.song_open, entry);
                let vr = text::draw(
                    &p,
                    &v,
                    pos2(r.max.x - px(16.0), centre_y(r)),
                    Align2::RIGHT_CENTER,
                    Style::new(13.0, 600, th.text_2),
                    Some(r.width() * 0.35),
                );
                let w = vr.min.x - r.min.x - px(32.0);
                let name = text::draw(
                    &p,
                    entry.name,
                    pos2(r.min.x + px(16.0), r.min.y + px(8.0)),
                    Align2::LEFT_TOP,
                    Style::new(15.0, 700, th.text),
                    Some(w),
                );
                let place = match nav::pages().iter().find(|p| p.0 == entry.page) {
                    Some(page) => page.1,
                    None => entry.key,
                };
                text::draw(
                    &p,
                    place,
                    pos2(r.min.x + px(16.0), name.max.y + px(4.0)),
                    Align2::LEFT_TOP,
                    Style::new(12.0, 500, th.caption),
                    Some(w),
                );
                if chosen && self.search.ringed {
                    widgets::focus_ring(&p, r, px(14.0));
                }
            }
            y = r.max.y + px(8.0);
        }
        y - px(8.0)
    }

    /// Scroll the chosen result into view.
    pub(super) fn reveal_result(&mut self, ctx: &egui::Context, clip: Rect) {
        if !std::mem::take(&mut self.search.reveal) {
            return;
        }
        let Some(r) = self.search.at_rect else { return };
        let view = Rect::from_min_max(
            pos2(clip.min.x, clip.min.y + px(30.0)),
            pos2(clip.max.x, clip.max.y - px(30.0)),
        );
        let to = if self.search.at == 0 {
            0.0
        } else {
            (self.scroll + cursor::into_view(r, view)).clamp(0.0, self.max_scroll)
        };
        if (to - self.scroll).abs() > 0.5 {
            self.scroll = to;
            self.search.reveal = true;
            ctx.request_repaint();
        }
    }
}

/// The Controls tabs the routes above name (a renamed tab fails the test).
#[cfg(test)]
pub(super) const ROUTE_TABS: [(&str, CtrlTab); 3] = [
    (PRACTICE, CtrlTab::Practise),
    (SOUND, CtrlTab::Sound),
    (VIEW, CtrlTab::View),
];

#[cfg(test)]
mod song_screen_tests {
    use super::*;

    /// P61.R3: a setting that lives on the song screen is marked to be said there (app.rs goes back to the song).
    #[test]
    fn a_song_screen_setting_is_handed_back_to_the_song() {
        let mut v = SettingsView::new("sound");
        let i = ENTRIES.iter().position(|e| e.page.is_empty()).expect("one");
        v.go_to(&format!("{i}:key"));
        let words = v.song_hint.clone().expect("a hint");
        assert!(words.starts_with(ENTRIES[i].name), "{words}");
    }
}
