//! The quickRS Widget (P7.3; port of rsplay/notewidget.py and notefeed.py): a small always-on-top window showing the
//! note you're playing and the key you seem to be in. The Python app ran it as its own process fed over UDP; here
//! it's a second window of the app (an egui viewport) fed directly: the pitch from the guitar input the engine
//! captures (the tuner's McLeod method, the median of the last five readings, held for a second), the key from
//! `qrs_analysis::keyguess` (a fading pitch-class histogram against the Krumhansl-Kessler profiles).
//!
//! NOTE box: the note, on a disc coloured by the note (each of the 12 its own colour), and under it a cents bar
//! (flat / sharp in words, green when in tune, P54.25). KEY box: the key, on a disc coloured by which degree of the
//! key the note is (1 to 7; grey outside the key). P54.25 (D400-D409, the round-2 review's standard): three views,
//! NOTE | NECK | ALL by the title (and a double-click on the top; `layout.rs`): Note is the two boxes, Neck adds the
//! scale on the neck (P11.2; config "note_widget_scale"), All the chord's name beside them and a strip each for the
//! SCALE, the CHORD (chords.rs, D64), HOLD (hold.rs, D188) and HEAT (heat.rs, D68) (config "note_widget_more"). Every
//! neck is one `neck::Neck` with a `12 | 24` pill: 12 frets following what matters (the chord's shape, the hand
//! shape, the newest note, your hand), dragged or wheeled along the neck by hand, following again 4 s later; the
//! necks share one fret window (config "note_widget_together"). A strip folds to one line from its caption; a screen
//! too short folds them bottom-up before anything gets smaller. The whole widget has one size: the grip's (config
//! "note_widget_size", 0.6 to 2) times the app's text size. A new widget (and Reset) opens on the NOTE view (P57.26, D734:
//! one job on its face); a config from before keeps its view. Right-click: the views, Size, Opacity, necks together,
//! Low latency (FAST, D66: WASAPI exclusive; a pill by the title until P57.26), Lock (clicks go through;
//! Ctrl+Shift+W or Settings › Widget unlocks), Forget, Close. It listens on its own clock (a thread, P57.25). Settings › Widget:
//! card switches it on or off (config "note_widget").

use qrs_ui::tip::TipExt;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Align, Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Vec2, ViewportBuilder, ViewportCommand,
    ViewportId, pos2, vec2,
};
use qrs_analysis::chordname::{self, Listener};
use qrs_analysis::instrument::Instrument;
use qrs_analysis::keyguess::{self, Key, KeyGuess, Mode};
use qrs_analysis::spectrum::Spectra;
use qrs_formats::model::{Arrangement, GUITAR_OPEN_MIDI};
use qrs_ui::keys::hls_to_rgb;
use qrs_ui::raster::{Layers, Mask, mix};
use qrs_ui::text::{self, Style};

use crate::state::{AppState, AudioMode};

mod chords;
mod heat;
mod hold;
mod layout;
mod neck;
use chords::ChordStrip;
use heat::HeatStrip;
pub use hold::Mode as HoldMode;
use hold::{HoldStrip, Row};
pub use layout::View;
use layout::{
    BOX_H, GAP, H, Layout, PAD, PILL_H, Part, StripBox, W, Want, box_rect, cents_bar, disc_box, header_rect,
    neck_board, seg_w, view_rect,
};
use neck::{Neck, Span, TEXT_MIN, Window};

/// The open strings' column left of the nut (room for a dot).
const NUT_W: f32 = 18.0;
/// The frets numbered under the neck (and inlaid; 12 and 24 twice), as the player's neck tile.
const FRET_NUMBERS: [i32; 10] = [3, 5, 7, 9, 12, 15, 17, 19, 21, 24];
/// The grip's size range (times the widget's own, before the text size).
const ZOOM: (f32, f32) = (0.6, 2.0);
/// The right-click menu's sizes and background opacities (P54.25).
const SIZES: [(&str, f32); 4] = [("Small", 0.8), ("Medium", 1.0), ("Large", 1.4), ("Huge", 2.0)];
const OPACITY: [u8; 4] = [100, 85, 70, 55];
const EVERY: Duration = Duration::from_millis(50);
/// A background drawn for (which discs are live, the layout's fingerprint, its pixel scale x 256, its palette:
/// `pal_id`, so one theme's drawing isn't taken for another's).
type BgKey = ((bool, bool), u64, u32, u8);
/// How many backgrounds are kept (P27.3): both disc states at the size it's at, and a size or two before.
const BG_KEEP: usize = 8;
/// Idle (no sound for `QUIET_AFTER`, nothing moving), how often it looks for sound (P27.1).
const IDLE_POLL: Duration = Duration::from_millis(250);
/// While a colour glides, a neck is dragged or the grip is pulled, the window is drawn this often (P57.4: about 30 a
/// second); otherwise only when its picture changes (`NoteWidget::picture`).
const GLIDE: Duration = Duration::from_millis(33);
const QUIET_AFTER: Duration = Duration::from_secs(3);
/// Keep showing a note this long after the guitar goes quiet.
const HOLD: f32 = 1.0;
/// The cents bar: in tune within this many cents; a new verdict shows once it has held this long (no flicker).
const IN_TUNE: f64 = 5.0;
const TUNE_HOLD: Duration = Duration::from_millis(300);

use qrs_formats::model::NOTE_NAMES;
/// The scale degree of each semitone above the tonic; the ones outside the key named as raised / lowered degrees.
const DEG_MAJOR: [&str; 12] = ["1", "♭2", "2", "♭3", "3", "4", "♯4", "5", "♭6", "6", "♭7", "7"];
const DEG_MINOR: [&str; 12] = ["1", "♭2", "2", "3", "♯3", "4", "♯4", "5", "6", "♯6", "7", "♯7"];
const IN_MAJOR: [usize; 7] = [0, 2, 4, 5, 7, 9, 11];
const IN_MINOR: [usize; 7] = [0, 2, 3, 5, 7, 8, 10];

fn degree_color(d: &str) -> Color32 {
    match d {
        "1" => Color32::from_rgb(0xf5, 0xc5, 0x42),
        "2" => Color32::from_rgb(0x7f, 0xc8, 0xf8),
        "3" => Color32::from_rgb(0x4c, 0xaf, 0x7d),
        "4" => Color32::from_rgb(0xb4, 0x8e, 0xf0),
        "5" => Color32::from_rgb(0xf0, 0x8c, 0x4a),
        "6" => Color32::from_rgb(0x4f, 0xd1, 0xc5),
        "7" => Color32::from_rgb(0xef, 0x6f, 0x8a),
        _ => pal().out_of_key,
    }
}

/// A MIDI note's degree (1 to 7) in a key's scale; None outside it.
fn scale_degree((tonic, mode): Key, midi: i32) -> Option<&'static str> {
    let rel = (midi - tonic as i32).rem_euclid(12) as usize;
    let (degs, inside) = if mode == Mode::Major {
        (&DEG_MAJOR, IN_MAJOR.contains(&rel))
    } else {
        (&DEG_MINOR, IN_MINOR.contains(&rel))
    };
    inside.then_some(degs[rel])
}

/// The All view's strips that are shown (Settings › Widget, P52.3): CHORD, HOLD's two rows,
/// HEAT (off for a new user, P54.25, D408). A strip that isn't shown does no work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strips {
    pub chord: bool,
    pub hold_rs: bool,
    pub hold_ours: bool,
    pub heat: bool,
}

impl Strips {
    pub const ALL: Strips = Strips {
        chord: true,
        hold_rs: true,
        hold_ours: true,
        heat: true,
    };

    /// As the config has them ("note_widget_chords", "note_widget_hold" with "note_widget_hold_rs" and
    /// "note_widget_hold_qrs", "note_widget_heat").
    pub fn read(cfg: &qrs_library::Config) -> Strips {
        let hold = cfg.bool("note_widget_hold", true);
        Strips {
            chord: cfg.bool("note_widget_chords", true),
            hold_rs: hold && cfg.bool("note_widget_hold_rs", true),
            hold_ours: hold && cfg.bool("note_widget_hold_qrs", true),
            heat: cfg.bool("note_widget_heat", HEAT_DEFAULT),
        }
    }

    pub fn any(self) -> bool {
        self.chord || self.heat || !self.rows().is_empty()
    }

    /// HOLD's rows shown, top to bottom.
    fn rows(self) -> Vec<Row> {
        [(self.hold_rs, Row::Rs), (self.hold_ours, Row::Ours)]
            .into_iter()
            .filter(|r| r.0)
            .map(|r| r.1)
            .collect()
    }
}

/// HEAT for a user who never set it (D408): off (a config.json from before P54.25 is given its old `true` when
/// loaded, `keep_note_widget`).
pub const HEAT_DEFAULT: bool = false;

/// The work the widget does each listen beyond the note and the key (P52.3): only what a strip that's shown needs,
/// none of it outside the All view. The chord listener (the heaviest: a spectrum and a chord search 20 times a
/// second) runs for CHORD, or for HEAT's YOU row (a chord's shape lights it); HOLD reads the chart only, once a part.
/// A folded strip still works (its line says what it found).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Work {
    /// The All view is on (with a strip to show).
    pub drawer: bool,
    pub chords: bool,
    pub hold: bool,
    pub heat: bool,
}

impl Work {
    pub fn of(drawer: bool, s: Strips) -> Work {
        Work {
            drawer,
            chords: drawer && (s.chord || s.heat),
            hold: drawer && (s.hold_rs || s.hold_ours),
            heat: drawer && s.heat,
        }
    }

    /// As the config has it (Settings shows it): the widget on, the All view, the strips.
    pub fn from_config(cfg: &qrs_library::Config) -> Option<Work> {
        let s = Strips::read(cfg);
        enabled(cfg).then(|| Work::of(cfg.bool("note_widget_more", false) && s.any(), s))
    }
}

/// The widget window on (config `note_widget`). Off unless switched on (P54.6, D222: it floats over everything, so
/// a new user opts in; a config.json from before keeps its value, and one without the key is given `true` when it's
/// loaded, `keep_note_widget`, so the widget a user already had stays).
pub fn enabled(cfg: &qrs_library::Config) -> bool {
    cfg.bool("note_widget", false)
}

/// For a config.json that was already there when quickRS started (not a first run): the widget as it was before
/// P54.6 made it off by default (on, unless switched off), and HEAT as it was before P54.25 (on). Once (the marker
/// `note_widget_kept`: a reset that later clears the keys isn't undone at the next start). True when it set a key.
///
/// On a first run the widget is written off (P54.20, D342; saved with the first thing that saves the config), so a
/// config.json from a quickRS without the marker doesn't take a new user's for one from before P54.6.
pub fn keep_note_widget(cfg: &mut qrs_library::Config, first_run: bool) -> bool {
    if cfg.get("note_widget_kept").is_some() {
        return false;
    }
    cfg.set("note_widget_kept", true);
    if first_run {
        if cfg.get("note_widget").is_none() {
            cfg.set("note_widget", false);
        }
        // a new widget opens on NOTE (P57.26, D734); a config without the keys keeps the NECK it always opened on
        if cfg.get("note_widget_scale").is_none() && cfg.get("note_widget_more").is_none() {
            View::Note.write(cfg);
        }
        return false; // (kept with the config whenever it's first saved)
    }
    for key in ["note_widget", "note_widget_heat"] {
        if cfg.get(key).is_none() {
            cfg.set(key, true);
        }
    }
    true
}

/// Ctrl+Shift+W in the app (P54.25, D407): the widget locked (clicks go through it to what's under it) or not.
pub fn toggle_lock(st: &mut AppState) {
    if !enabled(&st.config) {
        return;
    }
    let lock = !st.config.bool("note_widget_lock", false);
    st.config.set("note_widget_lock", lock);
    st.save_config();
}

/// A key as the config keeps it ("9 minor"), and back; "auto" (or anything else) is None.
fn key_to_config(key: Option<Key>) -> String {
    match key {
        Some((t, m)) => format!("{t} {}", if m == Mode::Major { "major" } else { "minor" }),
        None => "auto".into(),
    }
}

fn key_from_config(s: &str) -> Option<Key> {
    let (t, m) = s.split_once(' ')?;
    let t: u8 = t.parse().ok().filter(|&t| t < 12)?;
    match m {
        "major" => Some((t, Mode::Major)),
        "minor" => Some((t, Mode::Minor)),
        _ => None,
    }
}

/// What the scale's neck marks: the key's notes by degree, the roots only (the rest grey), or none (D69).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
enum Marks {
    All,
    Roots,
    Off,
}

impl Marks {
    const ALL: [Marks; 3] = [Marks::All, Marks::Roots, Marks::Off];

    fn label(self) -> &'static str {
        match self {
            Marks::All => "ALL",
            Marks::Roots => "ROOT",
            Marks::Off => "OFF",
        }
    }

    fn config(self) -> &'static str {
        match self {
            Marks::All => "all",
            Marks::Roots => "roots",
            Marks::Off => "off",
        }
    }

    fn from_config(s: &str) -> Marks {
        Marks::ALL
            .into_iter()
            .find(|m| m.config() == s)
            .unwrap_or(Marks::All)
    }

    fn tip(self) -> &'static str {
        match self {
            Marks::All => "Every note of the key, coloured by degree",
            Marks::Roots => "Only the roots in colour, the rest grey",
            Marks::Off => "An empty neck: only the notes you play light up",
        }
    }
}

/// What the KEY switch's segments mean.
const SOURCE_TIPS: [&str; 2] = [
    "YOU: the key you seem to be playing in (a guess, by ear)",
    "SONG: the open song's own key, from its notes",
];

/// Each strip's `12 | 24` (config): CHORD keeps its "note_widget_zoom" (true = 12 frets), the others are new.
fn span_key(part: Part) -> &'static str {
    match part {
        Part::Scale => "note_widget_scale_24",
        Part::Chord => "note_widget_zoom",
        Part::Hold => "note_widget_hold_24",
        Part::Heat => "note_widget_heat_24",
    }
}

fn read_span(cfg: &qrs_library::Config, part: Part) -> Span {
    let whole = match part {
        Part::Chord => !cfg.bool(span_key(part), true),
        _ => cfg.bool(span_key(part), false),
    };
    if whole { Span::Whole } else { Span::Follow }
}

fn write_span(cfg: &mut qrs_library::Config, part: Part, s: Span) {
    let whole = s == Span::Whole;
    cfg.set(span_key(part), if part == Part::Chord { !whole } else { whole });
}

/// Something on the widget the pointer can work: a pill's segment, a strip's caption, a neck to drag along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Zone {
    Fast,
    View(View),
    /// YOU (0) / SONG (1): in the KEY box, and by the chord strip's key.
    Source(u8),
    StripSource(u8),
    Marks(Marks),
    Span(Part, Span),
    HoldMode(HoldMode),
    /// A HOLD row's ◀ (-1) / ▶ (1), the row on screen.
    HoldStep(usize, i32),
    Shapes,
    KeyMenu,
    Fold(Part),
    /// A neck (its strip, its row) to drag or wheel along.
    Board(Part, usize),
}

/// A control laid out: its zone and box (widget points), its label, lit (picked) or not, usable or not, the pill it
/// belongs to (segments of one pill are drawn as one), its tooltip.
#[derive(Clone, Debug)]
struct Ctl {
    zone: Zone,
    rect: Rect,
    label: String,
    on: bool,
    live: bool,
    group: Option<u16>,
    tip: String,
}

/// Lays pills left to right so the last ends at `right` (D405: `[12|24]` first, then the strip's own), at `y`.
fn pill_row(
    out: &mut Vec<Ctl>,
    gid: &mut u16,
    right: f32,
    y: f32,
    groups: Vec<Vec<(Zone, String, bool, String)>>,
) {
    let total: f32 = groups
        .iter()
        .map(|g| g.iter().map(|s| seg_w(&s.1)).sum::<f32>())
        .sum::<f32>()
        + 6.0 * groups.len().saturating_sub(1) as f32;
    let mut x = right - total;
    for g in groups {
        *gid += 1;
        for (zone, label, on, tip) in g {
            let w = seg_w(&label);
            out.push(Ctl {
                zone,
                rect: Rect::from_min_size(pos2(x, y), vec2(w, PILL_H)),
                label,
                on,
                live: true,
                group: Some(*gid),
                tip,
            });
            x += w;
        }
        x += 6.0;
    }
}

/// The `12 | 24` pill's segments for a strip.
fn span_segs(part: Part, now: Span) -> Vec<(Zone, String, bool, String)> {
    vec![
        (
            Zone::Span(part, Span::Follow),
            "12".into(),
            now == Span::Follow,
            "12 frets that follow what you play; drag or scroll the neck to look along it".into(),
        ),
        (
            Zone::Span(part, Span::Whole),
            "24".into(),
            now == Span::Whole,
            "The whole neck, nut to fret 24".into(),
        ),
    ]
}

/// Settings › Audio's FAST green.
const FAST: Color32 = Color32::from_rgb(52, 199, 123);

/// How far a box's disc is taken towards the panel's colour.
const DISC_CALM: f32 = 0.18;

/// The 12 notes round the colour wheel (C red, E yellow-green, G# blue...).
pub fn note_color(pc: usize) -> Color32 {
    let (r, g, b) = hls_to_rgb(pc as f32 / 12.0, 0.56, 0.62);
    Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

/// Text that reads on a background colour: the dark ink or the light, whichever contrasts more (by brightness alone
/// white on the lime disc was 2.3:1, R2 M10).
fn ink(c: Color32) -> Color32 {
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let y = |c: Color32| 0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b());
    let ratio = |a: Color32, b: Color32| (y(a).max(y(b)) + 0.05) / (y(a).min(y(b)) + 0.05);
    let (dark, pale) = (Color32::BLACK, Color32::WHITE);
    if ratio(dark, c) >= ratio(pale, c) {
        dark
    } else {
        pale
    }
}

/// One of the two boxes: what it shows, gliding between colours.
struct Shown {
    fill: Option<Color32>,
    target: Option<Color32>,
    big: String,
    small: String,
}

impl Shown {
    fn new() -> Shown {
        Shown {
            fill: None,
            target: None,
            big: "—".into(),
            small: String::new(),
        }
    }

    fn set(&mut self, target: Option<Color32>, big: &str, small: &str) {
        self.target = target;
        self.big = big.into();
        self.small = small.into();
    }

    /// The glide has arrived (each channel within 2 of the target), or there's nothing to show.
    fn settled(&self) -> bool {
        match (self.fill, self.target) {
            (Some(f), Some(t)) => {
                f.r().abs_diff(t.r()) <= 2 && f.g().abs_diff(t.g()) <= 2 && f.b().abs_diff(t.b()) <= 2
            }
            (None, None) => true,
            _ => false,
        }
    }

    /// Glide toward the target (0.35 of the way every 30 ms, as the Python widget did).
    fn step(&mut self, dt: f32) {
        match (self.fill, self.target) {
            (_, None) => self.fill = None,
            (f, Some(t_)) => {
                // (a disc that lights up glides from the panel's colour, as the Python widget's)
                let k = 1.0 - 0.65f32.powf(dt / 0.03);
                self.fill = Some(mix(f.unwrap_or(pal().base), t_, k));
            }
        }
    }
}

/// The cents bar's verdict (-1 flat, 0 in tune, 1 sharp) for `cents`.
fn tune_of(cents: f64) -> i8 {
    if cents.abs() <= IN_TUNE {
        0
    } else if cents < 0.0 {
        -1
    } else {
        1
    }
}

/// The verdict shown moves to a new one only once that has held `TUNE_HOLD` (D406: no flicker at the edge).
fn settle_tune(shown: &mut i8, pending: &mut (i8, Instant), now_says: i8, now: Instant) {
    if now_says == *shown || pending.0 != now_says {
        *pending = (now_says, now);
    } else if now.saturating_duration_since(pending.1) >= TUNE_HOLD {
        *shown = now_says;
    }
}

/// A staged widget for screenshot mode (`preview`): which view, strips and moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(any(test, feature = "shots"))]
pub enum Stage {
    /// The Neck view (`41_note_widget`).
    Neck,
    /// The All view, every strip (`41b`), fitted to the shot.
    All,
    /// HOLD alone in the All view (`41c`, `41d`).
    Hold(HoldMode),
    /// The Note view (`41e`).
    Note,
    /// The All view as first opened, with its hint (`41f`).
    First,
    /// The All view on a 1080p screen at 150 % (`41g`: 720 points tall).
    Short,
    /// The All view at the largest text size (`41h`).
    Large,
    /// RS and quickRS agreeing, one HOLD row (`41i`).
    Agree,
    /// Every neck on 24 frets, SCALE and HEAT (`41j`).
    Whole,
}

#[cfg(feature = "shots")]
impl Stage {
    pub fn from_name(s: &str) -> Stage {
        match s {
            "all" => Stage::All,
            "hold_one" => Stage::Hold(HoldMode::One),
            "hold_four" => Stage::Hold(HoldMode::Four),
            "note" => Stage::Note,
            "first" => Stage::First,
            "short" => Stage::Short,
            "large" => Stage::Large,
            "agree" => Stage::Agree,
            "whole" => Stage::Whole,
            _ => Stage::Neck,
        }
    }
}

/// What a click or the menu asks for, done after the frame's drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Zone(Zone),
    View(View),
    Size(f32),
    Opacity(u8),
    Together,
    Lock,
    Forget,
    Close,
    Key(Option<Key>),
}

pub struct NoteWidget {
    key: KeyGuess,
    hist: VecDeque<f64>,
    midi: Option<f64>,
    seen: Option<Instant>,
    next: Instant,
    last_step: Instant,
    /// What the input plays (P32.5).
    instrument: Instrument,
    note: Shown,
    deg: Shown,
    status: String,
    /// Closed from its menu (until switched on again, or the next start).
    pub closed: bool,
    was_on: bool,
    start: Instant,
    pos: Option<Pos2>,
    /// The drawn backgrounds (P27.3: the last few kept, so a note starting or stopping doesn't draw it again; while
    /// the grip is dragged one of the same layout is stretched, and it's drawn sharp once the drag ends).
    bg: Vec<(BgKey, egui::TextureHandle)>,
    /// A background being drawn on another thread (P54.39f, D634): meanwhile the last one drawn is shown.
    bg_next: Option<(BgKey, std::sync::mpsc::Receiver<egui::ColorImage>)>,
    /// Screenshots and tests: every background drawn at once (a shot shows the one it asked for).
    bg_sync: bool,
    /// What the pointer is over.
    hot: Option<Zone>,
    /// The window has its rounded corners and border (Windows 11), at this opacity.
    styled: Option<u8>,
    /// The view, and the strips folded by hand, the one opened by hand (it stays open while others fold).
    view: View,
    folded: Vec<Part>,
    open: Option<Part>,
    /// What the scale draws: the key, and the note being played (MIDI).
    scale: Option<Key>,
    playing: Option<i32>,
    /// The neck's open strings (MIDI, low to high) and the tuning's name.
    strings: Vec<i32>,
    tuning: String,
    /// The size the window was last fitted on its screen at, and the screen's room (its work area less the edges,
    /// the system's points: height, width).
    fitted: Option<[f32; 2]>,
    room: Option<(f32, f32)>,
    chords: ChordStrip,
    /// The config read once (the modes and sizes kept between frames).
    read: bool,
    /// A neck is being dragged along.
    dragging: bool,
    /// The key picked in the chord strip's KEY menu (None: the widget's guess).
    key_pick: Option<Key>,
    /// Low-latency output is on (Some), off, or can't be switched here (None: no engine, silent, not Windows).
    fast: Option<bool>,
    /// What the scale's neck marks.
    marks: Marks,
    /// How big the whole widget is (config "note_widget_size"), the size being dragged to; the app's text size (a
    /// factor, P54.7) it's multiplied by.
    zoom: f32,
    zoom_drag: Option<f32>,
    text_k: f32,
    /// The widget made smaller to fit a screen too short even with every strip folded (1 when it fits): not the
    /// user's size, never saved, never under the text floor (D404).
    fit: f32,
    /// When the input was last above the noise (P27.1: it repaints at 20 Hz for a while after).
    loud_at: Option<Instant>,
    grip_hot: bool,
    heat: HeatStrip,
    /// When the open song was last stepped (HEAT's and HOLD's chart notes, on the main window's frames).
    last_song: Option<Instant>,
    /// The song's key (the player's, else the open part's own); the KEY switch shows it instead of the guess (SONG,
    /// config "note_widget_song_key"). The part's own key (from its chart's notes) and the part it was found for.
    song_key: Option<Key>,
    part_key: Option<Key>,
    song_of: Option<(String, String, usize)>,
    song_mode: bool,
    /// The strips shown, and HOLD's state.
    strips: Strips,
    hold: HoldStrip,
    /// Each strip's 12 or 24 frets; the fret window they share (config "note_widget_together", on) or each its own.
    spans: [Span; 4],
    win: Window,
    wins: [Window; 4],
    together: bool,
    /// Where the hand seems to be (the index finger's fret, from the notes played; None before one).
    hand: Option<i32>,
    /// The note's cents off, and the cents bar's verdict shown and the one waiting to show.
    cents: Option<f64>,
    tune: i8,
    tune_next: (i8, Instant),
    /// The one-time hint line is showing (config "note_widget_hint" once it has been shown).
    hint: bool,
    /// Clicks go through (config "note_widget_lock"), as last told to the window; the window's opacity (percent,
    /// config "note_widget_bg").
    lock: bool,
    told_lock: Option<bool>,
    opacity: u8,
    /// Screenshot mode: the room the shot gives the widget (its points at size 1).
    stage_room: Option<f32>,
    /// The backing's corner radius: the body's, where the app draws it inside its own window (a window of its own
    /// is rounded by the system, R2 M10).
    round: f32,
    /// What the window's own pass leaves for the main window's next one: clicks, a new place, a new size to save.
    acts: Vec<Act>,
    save_pos: Option<Pos2>,
    save_zoom: bool,
    /// The fingerprint of the picture last asked for (P57.4): the window is drawn again only when it changes.
    drawn: Option<u64>,
    /// The layout and the window's size, worked out when the widget listens, acts or its own pass asks (P57.8: not
    /// on every main frame); `relayout` is that ask.
    shape: Option<(Layout, [f32; 2])>,
    relayout: bool,
    /// P57.25 (D890): the widget listens on its own clock (`clock`, a thread started once), not in the main window's
    /// frame: the engine it listens to (handed over by the main window's frames), whether it's on and open, and
    /// whether a song plays (it listens 20 times a second then). The main window's side reads the config at most
    /// this often (`look`), on frames it draws anyway.
    ear: Option<Arc<qrs_audio::Engine>>,
    live: bool,
    clock: bool,
    song_playing: bool,
    look: Instant,
}

/// The analysis' own buffers: the clock thread's, so the widget isn't locked while it works (P61.28, D973).
#[derive(Default)]
struct Ears {
    sp: Spectra,
    buf: Vec<f32>,
    chord_sp: Spectra,
    chord_buf: Vec<f32>,
}

/// What a look takes from the widget before it listens.
struct Ask {
    ear: Option<Arc<qrs_audio::Engine>>,
    instrument: Instrument,
    /// The chord strip is listening; the neck's lowest open string.
    chords: bool,
    lowest: i32,
}

/// What the input was found to be.
struct Heard {
    status: &'static str,
    level: f32,
    /// The note's frequency, when it's clear.
    hz: Option<f64>,
    chord: Option<chordname::Frame>,
}

impl Ask {
    fn analyse(&self, ears: &mut Ears) -> Heard {
        let mut h = Heard {
            status: "listening",
            level: 0.0,
            hz: None,
            chord: None,
        };
        let Some(e) = self.ear.as_deref() else {
            h.status = "audio engine off";
            return h;
        };
        if e.status().input.is_none() {
            h.status = "no input (F2)";
            return h;
        }
        let rate = e.capture().rate();
        h.level = e.meters().level;
        if self.chords {
            ears.chord_buf.resize(Listener::frame_len(rate), 0.0);
            if e.capture().latest(&mut ears.chord_buf).is_some() {
                h.chord = Some(chordname::hear(
                    &mut ears.chord_sp,
                    &ears.chord_buf,
                    rate,
                    self.lowest,
                ));
            }
        }
        ears.buf.resize(self.instrument.pitch_window(48000), 0.0);
        if e.meters().level >= 0.002 && e.capture().latest(&mut ears.buf).is_some() {
            let (hz, clarity) =
                qrs_analysis::instrument::pitch_for(self.instrument, &mut ears.sp, &ears.buf, rate);
            h.hz = (hz > 0.0 && clarity >= 0.85).then_some(hz);
        }
        h
    }
}

/// One look of the clock, the widget locked only before and after the analysis.
fn look(shared: &Mutex<NoteWidget>, now: Instant, analyse: impl FnOnce(&Ask) -> Heard) -> Tick {
    let ask = lock(shared).begin(now);
    match ask {
        Err(t) => t,
        Ok(ask) => {
            let heard = analyse(&ask);
            lock(shared).finish(now, heard)
        }
    }
}

/// What the widget's clock did (`NoteWidget::tick`): when to look again, and which windows to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tick {
    wait: Duration,
    widget: bool,
    main: bool,
}

impl Default for NoteWidget {
    fn default() -> Self {
        NoteWidget {
            key: KeyGuess::default(),
            hist: VecDeque::new(),
            midi: None,
            seen: None,
            next: Instant::now(),
            last_step: Instant::now(),
            instrument: Instrument::Guitar,
            note: Shown::new(),
            deg: Shown::new(),
            status: String::new(),
            closed: false,
            was_on: false,
            start: Instant::now(),
            pos: None,
            bg: Vec::new(),
            bg_next: None,
            bg_sync: cfg!(test),
            hot: None,
            styled: None,
            view: View::Neck,
            folded: Vec::new(),
            open: None,
            scale: None,
            playing: None,
            strings: GUITAR_OPEN_MIDI.to_vec(),
            tuning: "E Standard".into(),
            fitted: None,
            room: None,
            chords: ChordStrip::default(),
            read: false,
            dragging: false,
            key_pick: None,
            fast: None,
            marks: Marks::All,
            zoom: 1.0,
            zoom_drag: None,
            text_k: 1.0,
            fit: 1.0,
            loud_at: None,
            grip_hot: false,
            heat: HeatStrip::default(),
            last_song: None,
            ear: None,
            live: false,
            clock: false,
            song_playing: false,
            look: Instant::now(),
            song_key: None,
            part_key: None,
            song_of: None,
            song_mode: false,
            strips: Strips::ALL,
            hold: HoldStrip::default(),
            spans: [Span::Follow; 4],
            win: Window::default(),
            wins: [Window::default(); 4],
            together: true,
            hand: None,
            cents: None,
            tune: 0,
            tune_next: (0, Instant::now()),
            hint: false,
            lock: false,
            told_lock: None,
            opacity: 100,
            stage_room: None,
            round: 0.0,
            acts: Vec::new(),
            save_pos: None,
            save_zoom: false,
            drawn: None,
            shape: None,
            relayout: false,
        }
    }
}

/// The widget, shared by the main window and its own window's pass.
pub fn lock(shared: &Mutex<NoteWidget>) -> MutexGuard<'_, NoteWidget> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes the main window's screenshots out of one of the widget's passes. eframe gives a finished one to whichever
/// window's pass comes next, and the main window waits for its own (the frosted backdrop behind Settings stayed
/// unopened when the widget's pass swallowed it).
pub fn hold_screenshots(held: &mut Vec<egui::Event>, events: &mut Vec<egui::Event>) {
    events.retain(|e| match e {
        egui::Event::Screenshot { viewport_id, .. } if *viewport_id == ViewportId::ROOT => {
            held.push(e.clone());
            false
        }
        _ => true,
    });
}

fn pos_file(st: &AppState) -> std::path::PathBuf {
    st.data.cache().join("note_widget.json")
}

impl NoteWidget {
    /// Every main frame: take what the window was clicked for, hand the widget what only the main window knows (the
    /// config, the engine, the open song) and show the window while it's on. It listens on its own clock (P57.25,
    /// `tick`): a ringing guitar draws the widget, not the whole main window, and a minimised main window doesn't
    /// stop it. `song` is the part open in the player (whose tuning the necks take), the chart time at its now-line
    /// and whether it's playing; `key` the song's key as the player has it.
    ///
    /// The window is drawn in its own pass, when the system asks for it (a deferred viewport), not inside the main
    /// window's frame: drawn inside it, a hidden widget on Wayland held the whole app, up to a second a frame or for
    /// good (no buffer comes back for a window that isn't shown).
    ///
    /// Only the frame that opens it draws it inside (an immediate viewport): a new window has buffers to spare, it's
    /// mapped before the main window as ever (not taking the focus), and it has its own size. A deferred one's first
    /// pass could be handed egui's 10,000-point stand-in (after a change of scale): too big a background for the GPU.
    pub fn ui(
        shared: &Arc<Mutex<NoteWidget>>,
        ctx: &egui::Context,
        st: &mut AppState,
        song: Option<(&Arrangement, f64, bool)>,
        key: Option<Key>,
    ) {
        let id = ViewportId::from_hash_of("quickrs-note-widget");
        // (the lock is let go before the window is shown: egui may run its pass right there)
        let Some((builder, wake)) = lock(shared).update(ctx, st, song, key) else {
            return;
        };
        Self::start_clock(shared, ctx, id);
        let open = ctx.input(|i| {
            let info = i.raw.viewports.get(&id);
            info.is_some_and(|v| v.native_pixels_per_point.is_some())
        });
        if open {
            let widget = Arc::clone(shared);
            ctx.show_viewport_deferred(id, builder, move |ui, _class| lock(&widget).window(ui));
            // Drawn only when its picture changed (P57.4, D734): it used to be drawn on every main frame, 144 a second
            // with a song open, for a picture that changes at most 20 times a second. Its own pass keeps a glide or a
            // drag going (`GLIDE`), and egui draws it on its own input (hover, clicks).
            // (1 ns, not "now": egui draws a request for "now" twice)
            if wake {
                ctx.request_repaint_after_for(Duration::from_nanos(1), id);
            }
        } else {
            ctx.show_viewport_immediate(id, builder, |ui, _class| lock(shared).window(ui));
            ctx.request_repaint();
        }
    }

    /// The widget's clock (P57.25, D890): a thread that listens 20 times a second while there's something to hear
    /// (4 while it's quiet), and asks for the widget's window only when its picture changed (P57.4), the main
    /// window only when the widget's size changed (its builder sizes the window). Started once; it ends with the
    /// widget. Nothing here touches the audio thread: the engine's capture ring and meters are read as the tuner
    /// reads them.
    fn start_clock(shared: &Arc<Mutex<NoteWidget>>, ctx: &egui::Context, id: ViewportId) {
        if std::mem::replace(&mut lock(shared).clock, true) {
            return;
        }
        let weak = Arc::downgrade(shared);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("note-widget".into())
            .spawn(move || {
                let mut ears = Ears::default();
                loop {
                    let Some(widget) = weak.upgrade() else {
                        return;
                    };
                    let t = look(&widget, Instant::now(), |a| a.analyse(&mut ears));
                    drop(widget);
                    // (the lock let go first: egui may run a pass right there)
                    if t.widget {
                        // (1 ns, not "now": egui draws a request for "now" twice)
                        ctx.request_repaint_after_for(Duration::from_nanos(1), id);
                    }
                    if t.main {
                        ctx.request_repaint_of(ViewportId::ROOT);
                    }
                    std::thread::sleep(t.wait);
                }
            });
        if spawned.is_err() {
            lock(shared).clock = false; // (tried again next frame)
        }
    }

    /// One look of the clock in one go (the thread's own is `look`).
    #[cfg(test)]
    fn tick(&mut self, now: Instant) -> Tick {
        match self.begin(now) {
            Err(t) => t,
            Ok(ask) => {
                let heard = ask.analyse(&mut Ears::default());
                self.finish(now, heard)
            }
        }
    }

    /// What to listen to, or (not due, off) when to look again.
    fn begin(&mut self, now: Instant) -> Result<Ask, Tick> {
        let mut t = Tick {
            wait: IDLE_POLL,
            widget: false,
            main: false,
        };
        if !self.live {
            return Err(t); // (off or closed: nothing to hear, a look 4 times a second for being opened)
        }
        if now < self.next {
            t.wait = self.next - now;
            return Err(t);
        }
        Ok(Ask {
            ear: self.ear.clone(),
            instrument: self.instrument,
            chords: self.work().chords,
            lowest: self.strings.iter().copied().min().unwrap_or(40),
        })
    }

    fn work(&self) -> Work {
        Work::of(self.view == View::All && self.strips.any(), self.strips)
    }

    /// What was heard taken in, and what to draw.
    fn finish(&mut self, now: Instant, heard: Heard) -> Tick {
        let mut t = Tick {
            wait: IDLE_POLL,
            widget: false,
            main: false,
        };
        if !self.live {
            return t; // (closed while it listened)
        }
        self.listen(now, heard);
        let lay = self.layout();
        self.follow(&lay, now);
        let size = self.size(&lay);
        if self.shape.as_ref().is_some_and(|(_, s)| *s != size) {
            // (a new size: the main window's builder gives the window it)
            self.relayout = true;
            t.main = true;
        }
        let print = self.picture(&lay, size);
        t.widget = self.drawn.is_some() && self.drawn != Some(print);
        if self.drawn.is_some() {
            self.drawn = Some(print);
        }
        self.shape = Some((lay, size));
        // 20 times a second only while something can change (sound in the last 3 s, a song playing, a neck moved
        // by hand coming back); else a look 4 times a second for sound (P27.1)
        let busy = self.loud_at.is_some_and(|l| now.duration_since(l) < QUIET_AFTER)
            || self.song_playing
            || self.win.panned(now)
            || self.wins.iter().any(|w| w.panned(now));
        t.wait = if busy { EVERY } else { IDLE_POLL };
        self.next = now + t.wait;
        t
    }

    /// The main window's side of `ui`: the window to show, or None while it's off or closed.
    fn update(
        &mut self,
        ctx: &egui::Context,
        st: &mut AppState,
        song: Option<(&Arrangement, f64, bool)>,
        key: Option<Key>,
    ) -> Option<(ViewportBuilder, bool)> {
        let acted = self.apply(st);
        let arr = song.map(|s| s.0);
        let on = enabled(&st.config);
        if on && !self.was_on {
            self.closed = false; // switched on (again) in Settings
        }
        self.was_on = on;
        if !on || self.closed {
            self.drawn = None; // (drawn whole when it opens again)
            self.live = false;
            self.ear = None;
            return None;
        }
        self.live = true;
        let engine = st.audio.as_ref().map(|a| &a.engine);
        if engine.map(Arc::as_ptr) != self.ear.as_ref().map(Arc::as_ptr) {
            self.ear = engine.cloned();
        }
        let now = Instant::now();
        // (the config 4 times a second at most, on frames the main window draws anyway: P57.25)
        let due = now >= self.look;
        if due {
            self.look = now + IDLE_POLL;
        }
        self.song_playing = song.is_some_and(|s| s.2);
        let stepped = self.step_song(song, now);
        // (the config, the layout and the picture's fingerprint when something may have changed, not on every main
        // frame: P57.8)
        let fresh = due
            || stepped
            || acted
            || !self.read
            || self.drawn.is_none()
            || std::mem::take(&mut self.relayout)
            || self.zoom_drag.is_some();
        if fresh {
            self.read_config(&st.config);
        }
        if !self.read {
            self.read = true;
            // the one-time hint: shown the first time the widget opens, until it's first clicked
            if !st.config.bool("note_widget_hint", false) {
                self.hint = true;
                st.config.set("note_widget_hint", true);
                st.save_config();
            }
        }
        self.set_tuning(arr, st.instrument());
        self.set_song_key(arr, key);
        let shape = match self.shape.take() {
            Some(s) if !fresh => s,
            _ => {
                let lay = self.layout();
                self.follow(&lay, now);
                let size = self.size(&lay);
                (lay, size)
            }
        };
        let [w, h] = shape.1;
        // (no frames asked of the main window for the widget: it listens on its own clock, P57.25)
        if self.pos.is_none() {
            self.pos = std::fs::read_to_string(pos_file(st))
                .ok()
                .and_then(|t| serde_json::from_str::<[f32; 2]>(&t).ok())
                .map(|[x, y]| pos2(x, y))
                .or_else(default_pos);
        }
        // The window's size and place are the system's points (as the Python widget's, and `pos`, saved). egui's
        // builder takes its own points, which the main window's zoom scales, so they go in divided by it.
        let z = ctx.zoom_factor();
        let mut builder = ViewportBuilder::default()
            .with_title("quickRS notes")
            .with_inner_size([w / z, h / z])
            .with_resizable(false)
            .with_decorations(false)
            .with_always_on_top()
            // (opened without taking the focus: owner report, 2026-11-03)
            .with_active(false)
            .with_taskbar(false)
            .with_mouse_passthrough(self.lock);
        if let Some(p) = self.pos {
            builder = builder.with_position(pos2(p.x / z, p.y / z));
        }
        // (screenshots and drive mode: off every screen like the main window, D900)
        if crate::offscreen() {
            builder = builder
                .with_position(pos2(-30000.0, -30000.0))
                .with_window_level(egui::WindowLevel::Normal);
        }
        self.fast = match &st.audio {
            Some(a) if cfg!(windows) && st.audio_mode != AudioMode::Silent => Some(a.prefs().exclusive),
            _ => None,
        };
        if self.styled != Some(self.opacity) && style_window(self.opacity) {
            self.styled = Some(self.opacity); // (once the window exists; again when the opacity changes)
        }
        let wake = fresh && {
            let print = self.picture(&shape.0, shape.1);
            self.drawn.replace(print) != Some(print)
        };
        self.shape = Some(shape);
        Some((builder, wake))
    }

    /// A fingerprint of everything the window draws that the main window's side changes (P57.4): what it heard, the
    /// controls, the strips, the size and the theme. What its own pass changes (the glides, hover) it draws itself.
    fn picture(&self, lay: &Layout, size: [f32; 2]) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let key = |k: Option<Key>| k.map(|(t, m)| (t, m == Mode::Major));
        (lay.sig(), size.map(f32::to_bits), pal_id(), self.k().to_bits()).hash(&mut h);
        for c in self.ctls(lay) {
            let r = [c.rect.min.x, c.rect.min.y, c.rect.max.x, c.rect.max.y].map(f32::to_bits);
            (c.zone, r, &c.label, c.on, c.live, c.group).hash(&mut h);
        }
        for s in [&self.note, &self.deg] {
            (&s.big, &s.small, s.target).hash(&mut h);
        }
        // (the cents bar to half a cent: what a pixel of it is at the largest size)
        let cents = self.cents.map(|c| (c * 2.0).round() as i64);
        (&self.status, cents, self.tune, self.playing, self.hand).hash(&mut h);
        (&self.strings, &self.tuning, self.marks, self.spans, self.together).hash(&mut h);
        (
            key(self.scale),
            key(self.song_key),
            key(self.key_pick),
            key(self.key.key),
        )
            .hash(&mut h);
        (self.view, self.hint, self.fast, self.song_mode).hash(&mut h);
        for p in Part::ALL {
            self.win(p).from.to_bits().hash(&mut h);
        }
        for s in &lay.strips {
            match s.part {
                Part::Scale => {}
                Part::Chord => self.chords.picture(&mut h),
                Part::Hold => self.hold.picture(&mut h),
                Part::Heat => self.heat.picture(&mut h),
            }
        }
        h.finish()
    }

    /// The window's own pass.
    fn window(&mut self, ui: &mut egui::Ui) {
        // (black behind its rounded corners: a pass of its own is cleared with the main window's colour)
        ui.painter()
            .rect_filled(ui.ctx().content_rect(), 0.0, Color32::BLACK);
        let lay = self.layout();
        let [w, h] = self.size(&lay);
        let ctls = self.ctls(&lay);
        let mut save_pos = None;
        let mut acts: Vec<Act> = Vec::new();
        let mut save_zoom = false;
        let wctx = ui.ctx().clone();
        if self.told_lock != Some(self.lock) {
            self.told_lock = Some(self.lock);
            wctx.send_viewport_cmd(ViewportCommand::MousePassthrough(self.lock));
        }
        // where the window is, in the system's points (egui's points times the zoom)
        let z = wctx.zoom_factor();
        let place = || {
            wctx.input(|i| i.viewport().outer_rect)
                .map(|r| pos2(r.min.x * z, r.min.y * z))
        };
        // opened, or grown: the screen's room noted (strips fold to it next frame), and slid left or up if it
        // would now run off its screen (the builder moves it next frame)
        if self.fitted != Some([w, h])
            && let Some(at) = place()
        {
            self.fitted = Some([w, h]);
            if let Some(work) = work_area(at, wctx.pixels_per_point() / z) {
                let room = (work.height() - 2.0 * EDGE, work.width() - 2.0 * EDGE);
                if self.zoom_drag.is_none() {
                    self.room = Some(room);
                }
                let p = fit_on(at, vec2(w, h), work);
                if p != at {
                    save_pos = Some(p);
                }
            }
        }
        let area = wctx.content_rect();
        let v = Rect::from_min_size(Pos2::ZERO, vec2(lay.w, lay.h));
        let u = area.width() / v.width();
        let screen =
            |r: Rect| Rect::from_min_max(area.min + r.min.to_vec2() * u, area.min + r.max.to_vec2() * u);
        let hover = wctx.input(|i| i.pointer.hover_pos());
        let over = |r: Rect| hover.is_some_and(|h| screen(r).contains(h));
        self.grip_hot = self.zoom_drag.is_some() || over(grip(&lay));
        self.hot = ctls
            .iter()
            .find(|c| c.live && !matches!(c.zone, Zone::Board(..)) && over(c.rect))
            .map(|c| c.zone);
        self.draw(ui, area, &lay, &ctls);
        let resp = ui.interact(area, egui::Id::new("note-widget-drag"), Sense::click_and_drag());
        // (made after the window's own, so they're on top of it)
        // the grip: drag it to make the whole widget bigger or smaller (its top left stays put)
        let g = ui.interact(
            screen(grip(&lay)),
            egui::Id::new("note-widget-grip"),
            Sense::drag(),
        );
        if g.hovered() || g.dragged() {
            wctx.set_cursor_icon(CursorIcon::ResizeNwSe);
        }
        if g.dragged() {
            let d = g.drag_delta();
            let zz = self.zoom_drag.unwrap_or(self.zoom);
            let zz = (zz * (1.0 + (d.x / area.width() + d.y / area.height()) / 2.0)).clamp(ZOOM.0, ZOOM.1);
            self.zoom_drag = Some(zz);
            self.zoom = (zz * 50.0).round() / 50.0; // (in 2% steps: the background is drawn again at each)
        }
        if g.drag_stopped() {
            self.zoom_drag = None;
            self.fitted = None; // (fitted on the screen at the new size)
            save_zoom = true;
        }
        let wheel = wctx.input(|i| i.smooth_scroll_delta);
        let now = Instant::now();
        for c in &ctls {
            let id = egui::Id::new(("note-widget-ctl", c.zone));
            match c.zone {
                Zone::Board(part, _) => {
                    let r = ui.interact(screen(c.rect), id, Sense::click_and_drag());
                    // a fret's width on this neck (12 in view)
                    let fw = (c.rect.width() - NUT_W - 3.0) / neck::SPAN * u;
                    if r.dragged() {
                        self.dragging = true;
                        self.win_mut(part).pan(-r.drag_delta().x / fw, now);
                    }
                    if r.drag_stopped() {
                        self.dragging = false;
                        self.win_mut(part).settle();
                    }
                    if r.hovered() {
                        wctx.set_cursor_icon(if r.dragged() {
                            CursorIcon::Grabbing
                        } else {
                            CursorIcon::Grab
                        });
                        let d = wheel.y + wheel.x;
                        if d.abs() > 0.1 {
                            self.win_mut(part).pan(-d / fw, now);
                        }
                    }
                }
                _ if !c.live => {}
                Zone::KeyMenu => {
                    let r = ui.interact(screen(c.rect), id, Sense::click());
                    if r.hovered() {
                        wctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let pick = self.key_pick;
                    let guess = self.key.key;
                    egui::Popup::menu(&r).show(|ui| {
                        let label = match guess {
                            Some(key) => format!("Auto: follow my playing ({})", chords::key_name(key)),
                            None => "Auto: follow my playing".into(),
                        };
                        if ui.selectable_label(pick.is_none(), label).clicked() {
                            acts.push(Act::Key(None));
                            ui.close();
                        }
                        ui.separator();
                        egui::Grid::new("note-widget-keys").show(ui, |ui| {
                            for t in [0u8, 7, 2, 9, 4, 11, 6, 1, 8, 3, 10, 5] {
                                for key in [(t, Mode::Major), ((t + 9) % 12, Mode::Minor)] {
                                    if ui
                                        .selectable_label(pick == Some(key), chords::key_name(key))
                                        .clicked()
                                    {
                                        acts.push(Act::Key(Some(key)));
                                        ui.close();
                                    }
                                }
                                ui.end_row();
                            }
                        });
                    });
                    r.tip(qrs_ui::tip::Tip::parse(&c.tip));
                }
                _ => {
                    let r = ui.interact(screen(c.rect), id, Sense::click());
                    if r.clicked() {
                        acts.push(Act::Zone(c.zone));
                    }
                    if r.hovered() {
                        wctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if !c.tip.is_empty() {
                        r.tip(qrs_ui::tip::Tip::parse(&c.tip));
                    }
                }
            }
        }
        if resp.drag_started() {
            wctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let in_header = |p: Option<Pos2>| {
            p.is_some_and(|p| {
                header_rect(lay.w).contains(pos2((p.x - area.min.x) / u, (p.y - area.min.y) / u))
            })
        };
        if resp.double_clicked() && in_header(resp.interact_pointer_pos()) {
            acts.push(Act::View(self.view.next()));
        }
        if resp.hovered() {
            wctx.set_cursor_icon(CursorIcon::Grab);
        }
        if self.hint && wctx.input(|i| i.pointer.any_pressed()) && hover.is_some() {
            self.hint = false; // (the hint goes at the first click on the widget)
        }
        if resp.drag_stopped() || wctx.input(|i| i.pointer.primary_released()) {
            save_pos = place();
        }
        let (view, zoom, opacity, together, fast) =
            (self.view, self.zoom, self.opacity, self.together, self.fast);
        resp.context_menu(|ui| {
            for v in View::ALL {
                if ui.radio(view == v, v.name()).clicked() {
                    acts.push(Act::View(v));
                    ui.close();
                }
            }
            ui.separator();
            ui.menu_button("Size", |ui| {
                for (name, s) in SIZES {
                    if ui.radio((zoom - s).abs() < 0.01, name).clicked() {
                        acts.push(Act::Size(s));
                        ui.close();
                    }
                }
                ui.label("(or drag the corner)");
            });
            ui.menu_button("Opacity", |ui| {
                for pct in OPACITY {
                    if ui.radio(opacity == pct, format!("{pct}%")).clicked() {
                        acts.push(Act::Opacity(pct));
                        ui.close();
                    }
                }
            });
            if ui.radio(together, "Necks move together").clicked() {
                acts.push(Act::Together);
                ui.close();
            }
            // (low latency: a pill on its face until P57.26, D734; one job on the face, the switch in the menu)
            if let Some(on) = fast {
                let r = ui.radio(on, "Turbo (shorter delay)");
                if r.clicked() {
                    acts.push(Act::Zone(Zone::Fast));
                    ui.close();
                }
                r.tip(
                    qrs_ui::tip::Tip::new(if on {
                        "Turbo is on: a shorter delay, and other apps are silent"
                    } else {
                        "Turbo is off: other apps keep their sound"
                    })
                    .note("Settings \u{203a} Timing has it too")
                    .how(&[(
                        qrs_ui::tip::Gesture::Click,
                        if on { "turn it off" } else { "turn it on" },
                    )]),
                );
            }
            if ui
                .button("Lock: clicks go through (Ctrl Shift W or Settings › Widget unlocks)")
                .clicked()
            {
                acts.push(Act::Lock);
                ui.close();
            }
            ui.separator();
            if ui.button("Forget the key and the trails (start again)").clicked() {
                acts.push(Act::Forget);
                ui.close();
            }
            if ui.button("Close").clicked() {
                acts.push(Act::Close);
                ui.close();
            }
        });
        if wctx.input(|i| i.viewport().close_requested()) {
            acts.push(Act::Close);
        }
        // the main window's turn: something to save or do, or the window's size to change
        let moved = save_pos.is_some_and(|p| Some(p) != self.pos);
        let next = self.layout();
        let resized = self.size(&next) != [w, h];
        if !acts.is_empty() || save_zoom || moved || resized || self.zoom_drag.is_some() {
            self.relayout = true;
            ui.ctx().request_repaint_of(ViewportId::ROOT);
        }
        // a glide, a drag along a neck or of the grip: drawn on (P57.4: else only when the picture changes)
        if !self.note.settled() || !self.deg.settled() || self.dragging || self.zoom_drag.is_some() {
            wctx.request_repaint_after(GLIDE);
        }
        self.acts.append(&mut acts);
        self.save_pos = save_pos.or(self.save_pos);
        self.save_zoom |= save_zoom;
    }

    /// What the window's passes left to do.
    fn apply(&mut self, st: &mut AppState) -> bool {
        let mut did = false;
        if std::mem::take(&mut self.save_zoom) {
            did = true;
            st.config.set("note_widget_size", self.zoom as f64);
            st.save_config();
        }
        let acts = std::mem::take(&mut self.acts);
        if !acts.is_empty() {
            did = true;
            let lay = self.layout();
            for a in acts {
                self.act(a, st, &lay);
            }
        }
        if let Some(p) = self.save_pos.take()
            && Some(p) != self.pos
        {
            self.pos = Some(p);
            let f = pos_file(st);
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(f, format!("[{}, {}]", p.x, p.y));
        }
        did
    }

    /// The config, every frame (Settings and the menu change it): the view, the strips, the modes, the size.
    fn read_config(&mut self, cfg: &qrs_library::Config) {
        self.strips = Strips::read(cfg);
        self.view = View::from_config(cfg, self.strips.any());
        self.song_mode = cfg.bool("note_widget_song_key", false);
        self.marks = Marks::from_config(&cfg.str("note_widget_scale_marks", "all"));
        self.together = cfg.bool("note_widget_together", true);
        self.lock = cfg.bool("note_widget_lock", false);
        self.opacity = (cfg.f64("note_widget_bg", 100.0).round() as i64).clamp(40, 100) as u8;
        self.text_k = text::text_size() as f32 / 100.0;
        for p in Part::ALL {
            self.spans[p.index()] = read_span(cfg, p);
        }
        self.folded = match cfg.get("note_widget_folded").and_then(|v| v.as_array().cloned()) {
            Some(a) => a
                .iter()
                .filter_map(|v| v.as_str().and_then(Part::from_key))
                .collect(),
            None => Vec::new(),
        };
        if !self.read {
            self.hold.mode = hold::Mode::from_config(&cfg.str("note_widget_hold_mode", "live"));
            self.win.from = neck::clamp_from(cfg.f64("note_widget_from", 0.0) as f32);
            self.chords.set_all(cfg.bool("note_widget_shapes", false));
            self.zoom = (cfg.f64("note_widget_size", 1.0) as f32).clamp(ZOOM.0, ZOOM.1);
            self.key_pick = key_from_config(&cfg.str("note_widget_chord_key", "auto"));
        }
    }

    /// A click's or the menu's action, after the frame.
    fn act(&mut self, a: Act, st: &mut AppState, lay: &Layout) {
        let cfg = &mut st.config;
        match a {
            Act::Zone(Zone::Fast) => {
                // (one switch: Settings › Timing's and Controls › Sound's do the same, P54.20)
                if crate::settings::fastout::apply(st, crate::settings::fastout::Act::Toggle).is_ok() {
                    self.fast = st.audio.as_ref().map(|a| a.prefs().exclusive);
                }
            }
            Act::Zone(Zone::View(v)) | Act::View(v) => {
                v.write(cfg);
                self.view = v;
                self.fitted = None;
            }
            Act::Zone(Zone::Source(i)) | Act::Zone(Zone::StripSource(i)) => {
                self.song_mode = i == 1;
                cfg.set("note_widget_song_key", i == 1);
            }
            Act::Key(k) => {
                self.key_pick = k;
                cfg.set("note_widget_chord_key", key_to_config(k));
                // (a key picked from the menu is a choice of yours: the switch goes back to YOU)
                self.song_mode = false;
                cfg.set("note_widget_song_key", false);
            }
            Act::Zone(Zone::Marks(m)) => {
                self.marks = m;
                cfg.set("note_widget_scale_marks", m.config());
            }
            Act::Zone(Zone::Span(part, s)) => {
                self.spans[part.index()] = s;
                write_span(cfg, part, s);
            }
            Act::Zone(Zone::HoldMode(m)) => {
                self.hold.set_mode(m);
                cfg.set("note_widget_hold_mode", m.config());
                self.fitted = None;
            }
            Act::Zone(Zone::HoldStep(r, d)) => {
                if let Some(&row) = self.hold_rows().get(r) {
                    self.hold.step(row, d);
                }
                return;
            }
            Act::Zone(Zone::Shapes) => {
                self.chords.set_all(!self.chords.all);
                cfg.set("note_widget_shapes", self.chords.all);
            }
            Act::Zone(Zone::Fold(part)) => {
                let folded_now = lay.strip(part).is_some_and(|s| s.folded);
                if folded_now {
                    self.folded.retain(|&p| p != part);
                    self.open = Some(part);
                } else {
                    self.folded.push(part);
                    if self.open == Some(part) {
                        self.open = None;
                    }
                }
                let keys: Vec<&str> = self.folded.iter().map(|p| p.key()).collect();
                cfg.set("note_widget_folded", serde_json::json!(keys));
                self.fitted = None;
            }
            Act::Size(s) => {
                self.zoom = s;
                cfg.set("note_widget_size", s as f64);
                self.fitted = None;
            }
            Act::Opacity(pct) => {
                self.opacity = pct;
                cfg.set("note_widget_bg", pct as f64);
            }
            Act::Together => {
                self.together = !self.together;
                cfg.set("note_widget_together", self.together);
            }
            Act::Lock => {
                self.lock = true;
                cfg.set("note_widget_lock", true);
            }
            Act::Forget => {
                self.key.reset();
                self.chords.reset();
                self.heat.reset();
                self.hand = None;
                return;
            }
            Act::Close => {
                self.closed = true;
                return;
            }
            Act::Zone(Zone::KeyMenu | Zone::Board(..)) => return,
        }
        st.save_config();
    }

    /// HOLD's rows shown: one ("RS = quickRS") when both are on and agree for the whole part (LIVE only: ONE and
    /// FOUR step each row on its own; D409).
    fn hold_rows(&self) -> Vec<Row> {
        let rows = self.strips.rows();
        if rows.len() == 2 && self.hold.mode == hold::Mode::Live && self.hold.agree {
            vec![Row::Both]
        } else {
            rows
        }
    }

    /// What the layout is asked for.
    fn want(&self) -> Want {
        let s = self.strips;
        let mut parts = vec![(Part::Scale, 1)];
        if s.chord {
            parts.push((Part::Chord, 1));
        }
        let rows = self.hold_rows().len();
        if rows > 0 {
            parts.push((Part::Hold, rows));
        }
        if s.heat {
            parts.push((Part::Heat, 2));
        }
        Want {
            parts,
            folded: self.folded.clone(),
            open: self.open,
            hint: self.hint,
        }
    }

    /// The whole widget's size (D400): the grip's times the app's text size.
    fn k(&self) -> f32 {
        self.zoom * self.text_k
    }

    /// The layout now, folded to the screen's room.
    fn layout(&self) -> Layout {
        let room = self.stage_room.or(self.room.map(|r| r.0 / self.k()));
        Layout::new(self.view, &self.want(), room)
    }

    /// The window's size (the system's points): the layout at the widget's size, smaller only if it still doesn't
    /// fit with every strip folded, and never so small its 9 pt text goes under 9 points (D404).
    fn size(&mut self, lay: &Layout) -> [f32; 2] {
        let k = self.k();
        self.fit = match self.room {
            Some((rh, rw)) if self.zoom_drag.is_none() => {
                let need = (rh / (lay.h * k)).min(rw / (lay.w * k));
                need.clamp((1.0 / k).min(1.0), 1.0)
            }
            Some(_) => self.fit,
            None => 1.0,
        };
        let v = vec2(lay.w, lay.h) * k * self.fit;
        [v.x, v.y]
    }

    fn win(&self, part: Part) -> &Window {
        if self.together {
            &self.win
        } else {
            &self.wins[part.index()]
        }
    }

    fn win_mut(&mut self, part: Part) -> &mut Window {
        if self.together {
            &mut self.win
        } else {
            &mut self.wins[part.index()]
        }
    }

    /// What each strip's neck follows (lowest and highest fret): the scale your hand, the chord its shape, HOLD the
    /// hand shape shown, HEAT the newest note.
    fn targets(&self) -> [Option<(i32, i32)>; 4] {
        let shape = self.chords.shape.as_ref().and_then(|s| {
            let f: Vec<i32> = s.iter().copied().filter(|&f| f > 0).collect();
            Some((*f.iter().min()?, *f.iter().max()?))
        });
        [
            self.hand.map(|h| (h, h + 3)),
            shape,
            self.hold.target(&self.hold_rows()),
            self.heat.newest().map(|f| (f, f)),
        ]
    }

    /// The fret windows follow (D401): together, what matters most of the necks shown (HOLD's shape, the chord's,
    /// the newest note, your hand); else each its own.
    fn follow(&mut self, lay: &Layout, now: Instant) {
        let t = self.targets();
        let shown = |p: Part| match lay.view {
            View::Neck => p == Part::Scale,
            View::All => lay.strip(p).is_some_and(|s| !s.folded),
            View::Note => false,
        } && self.spans[p.index()] == Span::Follow;
        if self.together {
            let target = [Part::Hold, Part::Chord, Part::Heat, Part::Scale]
                .into_iter()
                .filter(|&p| shown(p))
                .find_map(|p| t[p.index()]);
            self.win.follow(target, now);
        } else {
            for p in Part::ALL {
                self.wins[p.index()].follow(t[p.index()], now);
            }
        }
    }

    /// A strip's neck on `board` (`n` strings): its span, its window.
    fn neck(&self, part: Part, board: Rect) -> Neck {
        Neck::new(
            board,
            self.strings.len(),
            self.spans[part.index()],
            self.win(part).from,
        )
    }

    /// The controls on the widget now, laid out (D405): the views in the header (FAST is in the menu since P57.26), YOU / SONG in the KEY box,
    /// `[12|24]` then each strip's own at its top right, the strips' captions (a click folds), the necks to drag.
    fn ctls(&self, lay: &Layout) -> Vec<Ctl> {
        let mut out = Vec::new();
        let mut gid = 0u16;
        gid += 1;
        for (i, v) in View::ALL.into_iter().enumerate() {
            out.push(Ctl {
                zone: Zone::View(v),
                rect: view_rect(lay.w, i),
                label: v.label().into(),
                on: self.view == v,
                live: true,
                group: Some(gid),
                tip: format!("{}  \u{b7}  click: switch to it", v.name()),
            });
        }
        if self.song_key.is_some() {
            let bx = box_rect(1);
            let segs = ["YOU", "SONG"]
                .into_iter()
                .enumerate()
                .map(|(i, l)| {
                    (
                        Zone::Source(i as u8),
                        l.into(),
                        self.song_mode == (i == 1),
                        SOURCE_TIPS[i].into(),
                    )
                })
                .collect();
            pill_row(&mut out, &mut gid, bx.max.x - 6.0, bx.min.y + 5.0, vec![segs]);
        }
        let marks = || -> Vec<(Zone, String, bool, String)> {
            Marks::ALL
                .into_iter()
                .map(|m| (Zone::Marks(m), m.label().into(), self.marks == m, m.tip().into()))
                .collect()
        };
        let board_zone = |out: &mut Vec<Ctl>, part: Part, row: usize, board: Rect| {
            if self.spans[part.index()] == Span::Follow {
                out.push(Ctl {
                    zone: Zone::Board(part, row),
                    rect: board,
                    label: String::new(),
                    on: false,
                    live: true,
                    group: None,
                    tip: String::new(),
                });
            }
        };
        if lay.view == View::Neck {
            let bx = box_rect(2);
            let span = self.spans[Part::Scale.index()];
            pill_row(
                &mut out,
                &mut gid,
                bx.max.x - 12.0,
                bx.min.y + 5.0,
                vec![span_segs(Part::Scale, span), marks()],
            );
            board_zone(&mut out, Part::Scale, 0, neck_board());
        }
        let rows = self.hold_rows();
        for s in &lay.strips {
            out.push(Ctl {
                zone: Zone::Fold(s.part),
                rect: s.caption_rect(),
                label: String::new(),
                on: false,
                live: true,
                group: None,
                tip: format!(
                    "{}  \u{b7}  click: {}",
                    strip_tip(s.part),
                    if s.folded { "open" } else { "fold" }
                ),
            });
            if s.folded {
                continue;
            }
            let span = self.spans[s.part.index()];
            let (right, y) = (s.rect.max.x - 12.0, s.rect.min.y + 5.0);
            let mut groups = vec![span_segs(s.part, span)];
            match s.part {
                Part::Scale => groups.push(marks()),
                Part::Chord => {
                    if let Some(on) = self.chords.song {
                        groups.push(
                            ["YOU", "SONG"]
                                .into_iter()
                                .enumerate()
                                .map(|(i, l)| {
                                    (
                                        Zone::StripSource(i as u8),
                                        l.into(),
                                        on == (i == 1),
                                        SOURCE_TIPS[i].into(),
                                    )
                                })
                                .collect(),
                        );
                    }
                    groups.push(vec![(
                        Zone::Shapes,
                        "OTHER SHAPES".into(),
                        self.chords.all,
                        "Also every other place on the neck this chord is played, fainter".into(),
                    )]);
                    let how = match (self.chords.song, self.key_pick) {
                        (Some(true), _) => "the song's key",
                        (_, None) => "following your playing",
                        (_, Some(_)) => "picked",
                    };
                    let name = self.chords.key.map_or("KEY".to_string(), chords::key_name);
                    groups.push(vec![(
                        Zone::KeyMenu,
                        format!("{name}   "),
                        false,
                        format!("The key the chord is numbered in ({how})  \u{b7}  click: pick one"),
                    )]);
                }
                Part::Hold => groups.push(
                    HoldMode::ALL
                        .into_iter()
                        .map(|m| {
                            (
                                Zone::HoldMode(m),
                                m.label().into(),
                                self.hold.mode == m,
                                m.tip().into(),
                            )
                        })
                        .collect(),
                ),
                Part::Heat => {}
            }
            pill_row(&mut out, &mut gid, right, y, groups);
            if s.part == Part::Hold && self.hold.mode != HoldMode::Live && self.hold.has_song() {
                for (r, &row) in rows.iter().enumerate() {
                    gid += 1;
                    for d in [-1, 1] {
                        out.push(Ctl {
                            zone: Zone::HoldStep(r, d),
                            rect: hold::step_rect(s, r, d),
                            label: if d < 0 { "\u{25c0}" } else { "\u{25b6}" }.into(),
                            on: false,
                            live: self.hold.can_step(row, d),
                            group: Some(gid),
                            tip: String::new(),
                        });
                        gid += 1;
                    }
                }
            }
            let follows = !(s.part == Part::Hold && self.hold.mode == HoldMode::Four);
            for r in 0..s.rows {
                if follows {
                    board_zone(&mut out, s.part, r, s.board(r));
                }
            }
        }
        out
    }

    #[cfg(any(test, feature = "shots"))]
    /// Screenshot mode: the widget as it looks with Eb3 a few cents sharp, in Eb major (the scale on a guitar in E
    /// standard), drawn in the main window with its right edge at `rect`'s. The All view stages the Am7 it hears
    /// from the notes of x02010, and a song open in G major with the KEY switch on SONG.
    pub fn preview(&mut self, ui: &egui::Ui, rect: Rect, stage: Stage) {
        self.bg_sync = true;
        self.view = match stage {
            Stage::Neck => View::Neck,
            Stage::Note => View::Note,
            _ => View::All,
        };
        let all = self.view == View::All;
        self.strips = match stage {
            Stage::Hold(_) => Strips {
                chord: false,
                heat: false,
                ..Strips::ALL
            },
            Stage::Agree => Strips {
                heat: false,
                ..Strips::ALL
            },
            Stage::Whole => Strips {
                chord: false,
                hold_rs: false,
                hold_ours: false,
                heat: true,
            },
            _ => Strips::ALL,
        };
        self.folded = if matches!(stage, Stage::Hold(_)) {
            vec![Part::Scale]
        } else {
            Vec::new()
        };
        self.hint = stage == Stage::First;
        self.spans = [if stage == Stage::Whole {
            Span::Whole
        } else {
            Span::Follow
        }; 4];
        self.text_k = if stage == Stage::Large {
            1.25
        } else {
            text::text_size() as f32 / 100.0
        };
        self.zoom = 1.0;
        self.marks = if all { Marks::Roots } else { Marks::All };
        if all {
            self.chords.set_all(true);
            self.chords
                .stage(&[45, 52, 55, 60, 64], &["G", "D", "C", "Am7"], &self.strings);
            self.chords.key = Some((7, Mode::Major));
            self.heat.stage(&self.strings);
            let mode = match stage {
                Stage::Hold(m) => m,
                _ => HoldMode::Live,
            };
            self.hold.stage(mode, stage == Stage::Agree);
            self.song_key = Some((7, Mode::Major));
            self.song_mode = true;
            self.chords.song = Some(true);
        } else {
            // (no song: the shots share one widget, so an earlier All shot's song key mustn't carry over)
            self.song_key = None;
            self.song_mode = false;
            self.chords.song = None;
        }
        self.status = "listening".into();
        self.note.set(Some(note_color(3)), "Eb", "Eb3  +3¢");
        self.cents = Some(3.0);
        self.tune = 0;
        self.deg.set(Some(degree_color("1")), "1", "Eb major");
        self.scale = Some((3, Mode::Major));
        if all {
            // (the song's G major: Eb is its flat sixth, outside the key)
            self.deg.set(Some(pal().out_of_key), "♭6", "G major · song");
            self.scale = self.song_key;
        }
        self.playing = Some(51);
        self.hand = Some(5);
        let k = self.k();
        // the room the shot gives it: from its top to the window's foot (a 1080p screen at 150 % for `Short`)
        let top = if all {
            ui.max_rect().min.y + 12.0
        } else {
            rect.min.y
        };
        self.stage_room = Some(match stage {
            Stage::Short => 720.0 - 2.0 * EDGE,
            _ => (ui.max_rect().max.y - top - 12.0) / k,
        });
        let lay = self.layout();
        self.stage_room = None;
        let now = Instant::now();
        self.win = Window::default();
        self.follow(&lay, now);
        let size = vec2(lay.w, lay.h) * k;
        let r = Rect::from_min_size(pos2(rect.max.x - size.x, top), size);
        let p = ui.painter();
        // (a soft shadow round the window's corner, R1 M16: a flat band with square inner corners read as a frame)
        let shadow = egui::epaint::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(if std::ptr::eq(pal(), &LIGHT) { 46 } else { 115 }),
        };
        p.add(shadow.as_shape(r, 20.0 * k));
        let ctls = self.ctls(&lay);
        self.round = 20.0 * k;
        self.draw(ui, r, &lay, &ctls);
        self.round = 0.0;
    }

    /// The neck's strings: the open part's tuning (a bass part's four strings), else a guitar in E standard. On a
    /// bass (P32.5): a 5-string's low B under a bass part's four, and with no part the bass's own strings.
    fn set_tuning(&mut self, arr: Option<&Arrangement>, inst: Instrument) {
        let strings = match arr {
            Some(a) if a.is_bass => inst.strings_for(&a.open_string_midi()),
            Some(a) => a.open_string_midi(),
            None if inst.is_bass() => inst.open_strings(),
            None => GUITAR_OPEN_MIDI.to_vec(),
        };
        // (HOLD's and HEAT's chart notes go on the part's strings: over a 5-string's added low B, P53.1)
        let off = arr.map_or(0, |a| strings.len().saturating_sub(a.open_string_midi().len()));
        self.hold.off = off;
        self.heat.off = off;
        if strings != self.strings {
            self.tuning = match arr {
                Some(a) => a.tuning_name(),
                None if inst.is_bass() => format!("{} in E Standard", inst.label()),
                None => "E Standard".into(),
            };
            self.strings = strings;
        }
        if inst != self.instrument {
            self.instrument = inst;
            self.hist.clear();
        }
    }

    /// The song's key: the player's (`known`: from all the song's parts, `keyguess::parts_key`, as the notation and
    /// the chord numbers have it, P53.1), else the open part's own (`keyguess::song_key`, found once a part).
    fn set_song_key(&mut self, arr: Option<&Arrangement>, known: Option<Key>) {
        let of = arr.map(|a| (a.title.as_str(), a.name.as_str(), a.notes.len() + a.chords.len()));
        if self
            .song_of
            .as_ref()
            .map(|(t, n, c)| (t.as_str(), n.as_str(), *c))
            != of
        {
            self.song_of = of.map(|(t, n, c)| (t.to_owned(), n.to_owned(), c));
            self.part_key = arr.and_then(keyguess::song_key);
        }
        self.song_key = if arr.is_some() {
            known.or(self.part_key)
        } else {
            None
        };
    }

    /// The song's key is what the KEY box, the scale and the chord numbers show (SONG, with a song open).
    fn song_on(&self) -> bool {
        self.song_mode && self.song_key.is_some()
    }

    /// The key shown: the song's (SONG) or the guess from your playing.
    fn shown_key(&self) -> Option<Key> {
        if self.song_on() {
            self.song_key
        } else {
            self.key.key
        }
    }

    /// The open song's chart where it's at, for HEAT and HOLD (20 times a second at most, on the main window's
    /// frames: they come 144 a second while a song plays, and a paused song's chart doesn't move). True when it
    /// stepped.
    fn step_song(&mut self, song: Option<(&Arrangement, f64, bool)>, now: Instant) -> bool {
        if self.last_song.is_some_and(|l| now.duration_since(l) < EVERY) {
            return false;
        }
        let dt = self
            .last_song
            .map_or(0.0, |l| now.duration_since(l).as_secs_f64().min(0.5));
        self.last_song = Some(now);
        let work = Work::of(self.view == View::All && self.strips.any(), self.strips);
        if work.heat {
            self.heat.song(song, dt, self.strings.len());
        }
        if work.hold {
            self.hold.song(song);
        }
        true
    }

    /// The note you're playing (from the guitar input) and the key it's in (a chord's notes count too); the heat
    /// maps' notes. On the widget's clock (P57.25), from the engine the main window handed it.
    fn listen(&mut self, now: Instant, heard: Heard) {
        let work = self.work();
        let level = heard.level;
        self.status = heard.status.into();
        if level >= 0.002 {
            self.loud_at = Some(now);
        }
        if work.chords && heard.status == "listening" {
            let t = now.duration_since(self.start).as_secs_f64();
            self.chords.heard(heard.chord, &self.strings, t);
        }
        if let Some(hz) = heard.hz {
            let m = 69.0 + 12.0 * (hz / 440.0).log2();
            if self.midi.is_some_and(|x| (m - x).abs() > 0.6) {
                self.hist.clear(); // a new note: don't let the median drag behind it
            }
            self.hist.push_back(m);
            while self.hist.len() > 5 {
                self.hist.pop_front();
            }
            let mut v: Vec<f64> = self.hist.iter().copied().collect();
            v.sort_by(|a, b| a.total_cmp(b));
            self.midi = Some(v[v.len() / 2]);
            self.seen = Some(now);
        }
        let since = self
            .seen
            .map(|s| now.duration_since(s).as_secs_f32())
            .unwrap_or(f32::MAX);
        let held = self.midi.filter(|_| since < HOLD);
        let pc = held
            .filter(|_| since < 0.15)
            .map(|m| (m.round() as i64).rem_euclid(12) as u8);
        let t = now.duration_since(self.start).as_secs_f64();
        let tones = if work.chords {
            self.chords.ringing_tones()
        } else {
            Vec::new()
        };
        if pc.is_none() && tones.len() >= 2 {
            self.key.add_all(&tones, t);
        } else {
            self.key.add(pc, t);
        }
        self.scale = self.shown_key();
        let was = self.playing;
        self.playing = held.map(|m| m.round() as i32);
        // where the hand seems to be: each new note placed as HEAT's YOU row places it
        let sounding = held.filter(|_| since < 0.15).map(|m| m.round() as i32);
        if let Some(m) = sounding
            && was != Some(m)
        {
            let mut hand = self.hand.unwrap_or(1);
            if heat::place(m, &self.strings, &mut hand).is_some() {
                self.hand = Some(hand);
            }
        }
        self.chords.key = if self.song_on() {
            self.song_key
        } else {
            self.key_pick.or(self.key.key)
        };
        self.chords.song = self.song_key.map(|_| self.song_mode);
        let chord = if work.chords {
            self.chords.ringing_shape()
        } else {
            None
        };
        if work.heat {
            self.heat
                .listen(t, sounding, self.playing, chord, level, &self.strings);
        }
        // what the boxes show
        match held {
            None => {
                self.note.set(None, "—", "play a note");
                self.cents = None;
            }
            Some(midi) => {
                let m = midi.round() as i64;
                let cents = (midi - m as f64) * 100.0;
                let name = NOTE_NAMES[m.rem_euclid(12) as usize];
                self.note.set(
                    Some(note_color(m.rem_euclid(12) as usize)),
                    name,
                    &format!("{name}{}  {:+}¢", m.div_euclid(12) - 1, cents.round() as i64),
                );
                self.cents = Some(cents);
                settle_tune(&mut self.tune, &mut self.tune_next, tune_of(cents), now);
            }
        }
        match self.shown_key() {
            None => self.deg.set(None, "?", "listening for a key"),
            Some((tonic, mode)) => {
                let name = format!(
                    "{} {}{}",
                    NOTE_NAMES[tonic as usize % 12],
                    if mode == Mode::Major { "major" } else { "minor" },
                    if self.song_on() { " · song" } else { "" }
                );
                match held {
                    None => {
                        let c = mix(pal().base, degree_color("1"), 0.25);
                        self.deg.set(Some(c), NOTE_NAMES[tonic as usize % 12], &name);
                    }
                    Some(midi) => {
                        let rel = (midi.round() as i64 - tonic as i64).rem_euclid(12) as usize;
                        let (degs, inside) = if mode == Mode::Major {
                            (&DEG_MAJOR, IN_MAJOR.contains(&rel))
                        } else {
                            (&DEG_MINOR, IN_MINOR.contains(&rel))
                        };
                        let d = degs[rel];
                        let c = if inside { degree_color(d) } else { pal().out_of_key };
                        let small = if inside {
                            name
                        } else {
                            format!("{name} \u{b7} outside")
                        };
                        self.deg.set(Some(c), d, &small);
                    }
                }
            }
        }
    }

    /// The panel, its sunken boxes and strips, each disc raised (live) or sunk in (empty); then the discs' colours,
    /// the necks, the controls and the text (notewidget.py `background` and `compose`), all at one size.
    fn draw(&mut self, ui: &egui::Ui, area: Rect, lay: &Layout, ctls: &[Ctl]) {
        // (its lettering is drawn to its boxes, at the widget's own size: the text size is in it, D400)
        qrs_ui::text::fixed(|| self.draw_widget(ui, area, lay, ctls))
    }

    /// A background drawn, kept (the oldest dropped past `BG_KEEP`); its index.
    fn keep_bg(&mut self, ctx: &egui::Context, key: BgKey, img: egui::ColorImage) -> usize {
        let tex = ctx.load_texture("note-widget-bg", img, egui::TextureOptions::LINEAR);
        if self.bg.len() >= BG_KEEP {
            drop(self.bg.remove(0)); // (the oldest goes, its texture freed)
        }
        self.bg.push((key, tex));
        self.bg.len() - 1
    }

    fn draw_widget(&mut self, ui: &egui::Ui, area: Rect, lay: &Layout, ctls: &[Ctl]) {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        // (a glide's first step after the window rested is one frame's, not the rest's: it starts as smoothly as ever)
        let dt = now
            .duration_since(self.last_step)
            .as_secs_f32()
            .min(GLIDE.as_secs_f32());
        self.last_step = now;
        self.note.step(dt);
        self.deg.step(dt);
        let (w, h) = (lay.w, lay.h);
        // `u` points a widget point: the window is the layout times the widget's size, in the system's points; egui's
        // zoom (the main window's scale) applies to every window, so its content area is that / zoom points
        let u = area.width() / w;
        let live = (self.note.target.is_some(), self.deg.target.is_some());
        let k = u * ctx.pixels_per_point(); // screen pixels a widget point
        let four = self.hold.mode == HoldMode::Four;
        // (k rounded: redrawing this background took 45 ms a step of a resize: D70)
        let key = (
            live,
            lay.sig() * 2 + four as u64,
            (k * 256.0).round() as u32,
            pal_id(),
        );
        let have = self.bg.iter().position(|(kk, _)| *kk == key).or_else(|| {
            // dragging the grip: any size of this layout, stretched (P27.3)
            self.zoom_drag
                .and(self.bg.iter().rposition(|(kk, _)| kk.0 == key.0 && kk.1 == key.1))
        });
        // A new background is drawn on another thread (a song opening, a note starting: 50-300 ms of blurs that
        // froze the app's frame, D634) and the last one drawn stands in until it's ready; the first is drawn here.
        let ready = match &self.bg_next {
            Some((kk, rx)) if *kk == key => rx.try_recv().ok(),
            _ => None,
        };
        let i = match (have, ready) {
            (Some(i), _) => Some(i),
            (None, Some(img)) => {
                self.bg_next = None;
                Some(self.keep_bg(&ctx, key, img))
            }
            (None, None) if self.bg.is_empty() || self.bg_sync => {
                let img = background(live, lay, four, k);
                Some(self.keep_bg(&ctx, key, img))
            }
            (None, None) => {
                if self.bg_next.as_ref().is_none_or(|(kk, _)| *kk != key) {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let lay = lay.clone();
                    let wake = ctx.clone();
                    let spawned = std::thread::Builder::new()
                        .name("qrs-widget-bg".into())
                        .spawn(move || {
                            let _ = tx.send(background(live, &lay, four, k));
                            wake.request_repaint_of(ViewportId::from_hash_of("quickrs-note-widget"));
                        });
                    self.bg_next = spawned.is_ok().then_some((key, rx));
                }
                ctx.request_repaint_after(EVERY);
                Some(self.bg.len() - 1)
            }
        };
        let i = i.unwrap_or(0);
        let o = area.min;
        if let Some((_, tex)) = self.bg.get(i) {
            let back = egui::epaint::RectShape::filled(
                Rect::from_min_size(o, vec2(w, h) * u),
                self.round,
                Color32::WHITE,
            )
            .with_texture(tex.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
            p.add(back);
        }
        let at = |x: f32, y: f32| pos2(o.x + x * u, o.y + y * u);
        let st = |size: f32, weight: u16, color: Color32| Style::new(size * u, weight, color);
        pil_text(
            &p,
            "quickRS",
            at(PAD + 2.0, PAD + 2.0),
            Align2::LEFT_TOP,
            st(14.0, 800, pal().fg),
        );
        // the status (listening, no input) left of the views' pill, where there's room
        if lay.w > W {
            pil_text(
                &p,
                &self.status,
                at(view_rect(w, 0).min.x - 10.0, PAD + 3.0),
                Align2::RIGHT_TOP,
                st(11.0, 500, pal().dim),
            );
        }
        // the grip's three lines in the bottom right corner
        let gr = grip(lay);
        let col = if self.grip_hot { pal().fg } else { pal().dim };
        for kk in [4.0, 8.0, 12.0] {
            p.line_segment(
                [
                    at(gr.max.x - 5.0 - kk, gr.max.y - 5.0),
                    at(gr.max.x - 5.0, gr.max.y - 5.0 - kk),
                ],
                Stroke::new(1.3 * u, col),
            );
        }
        let boxes = [("NOTE", &self.note), ("KEY", &self.deg)];
        for (i, &(name, b)) in boxes.iter().enumerate() {
            let bx = box_rect(i);
            caption(&p, &ctx, u, &at, name, bx.min);
            let (c, _) = disc_box(bx);
            let main = match b.fill {
                Some(fill) if b.target.is_some() => {
                    // (the note's or degree's colour, taken down a step towards the panel: full strength it
                    // outshone the app, R1 M16)
                    let fill = qrs_ui::raster::mix(fill, pal().base, DISC_CALM);
                    p.circle_filled(at(c.x, c.y), layout::DISC / 2.0 * u, fill);
                    ink(fill)
                }
                _ => pal().dim,
            };
            let size = if b.big.chars().count() <= 2 { 34.0 } else { 22.0 };
            pil_text(
                &p,
                &b.big,
                at(c.x, c.y + 1.0),
                Align2::CENTER_CENTER,
                st(size, 800, main),
            );
            // (in the Note view the status shows here when it isn't plain listening)
            let small = if i == 0 && lay.w <= W && b.target.is_none() && self.status != "listening" {
                self.status.clone()
            } else {
                b.small.clone()
            };
            pil_text(
                &p,
                &small,
                at(bx.center().x, bx.min.y + 122.0),
                Align2::CENTER_TOP,
                st(11.0, 500, pal().sub),
            );
        }
        self.draw_cents(&p, u, &at);
        match lay.view {
            View::Neck => {
                let bx = box_rect(2);
                caption(&p, &ctx, u, &at, "SCALE", bx.min);
                // the tuning after the caption, to the pills
                let pills_x = ctls
                    .iter()
                    .filter(|c| matches!(c.zone, Zone::Span(Part::Scale, _)))
                    .map(|c| c.rect.min.x)
                    .fold(bx.max.x, f32::min);
                let x = bx.min.x + 62.0;
                text::draw(
                    &p,
                    &self.tuning,
                    at(x, bx.min.y + 9.0),
                    Align2::LEFT_TOP,
                    st(11.0, 500, pal().sub),
                    Some((pills_x - 8.0 - x) * u),
                );
                let neck = self.neck(Part::Scale, neck_board());
                self.draw_scale(&p, u, &at, &neck);
            }
            View::All => {
                let bx = box_rect(2);
                if self.strips.chord {
                    caption(&p, &ctx, u, &at, "CHORD", bx.min);
                    self.chords.draw_hero(&p, u, &at, bx);
                } else {
                    caption(&p, &ctx, u, &at, "SCALE", bx.min);
                    self.draw_key_hero(&p, u, &at, bx);
                }
            }
            View::Note => {}
        }
        let rows = self.hold_rows();
        for s in &lay.strips {
            caption(&p, &ctx, u, &at, s.part.caption(), s.rect.min);
            // the fold arrow after the caption: right when folded, down when open
            let cr = s.caption_rect();
            let c = pos2(cr.max.x - 8.0, s.rect.min.y + 14.5);
            let hot = self.hot == Some(Zone::Fold(s.part));
            let col = if hot { pal().fg } else { pal().dim };
            let pts = if s.folded {
                vec![
                    at(c.x - 2.5, c.y - 4.5),
                    at(c.x + 3.0, c.y),
                    at(c.x - 2.5, c.y + 4.5),
                ]
            } else {
                vec![
                    at(c.x - 4.5, c.y - 2.5),
                    at(c.x + 4.5, c.y - 2.5),
                    at(c.x, c.y + 3.0),
                ]
            };
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
            if s.folded {
                text::draw(
                    &p,
                    &self.summary(s.part, &rows),
                    at(cr.max.x + 8.0, s.rect.min.y + 8.0),
                    Align2::LEFT_TOP,
                    st(11.0, 700, pal().sub),
                    Some((s.rect.max.x - 14.0 - cr.max.x - 8.0) * u),
                );
                continue;
            }
            self.draw_strip(&p, u, &at, s, &rows);
        }
        draw_ctls(&p, u, &at, ctls, self.hot);
        if let Some(hr) = lay.hint {
            let lines: &[&str] = if lay.view == View::Note {
                &[
                    "Double-click the top: switch views",
                    "Right-click: size, opacity and more",
                ]
            } else {
                &[
                    "Double-click the top: switch views  \u{b7}  Drag a neck: move along it  \u{b7}  Right-click: size",
                ]
            };
            for (i, l) in lines.iter().enumerate() {
                pil_text(
                    &p,
                    l,
                    at(hr.min.x, hr.min.y + i as f32 * 13.0),
                    Align2::LEFT_TOP,
                    st(TEXT_MIN, 600, pal().sub),
                );
            }
        }
    }

    /// The NOTE box's cents bar (D406): a track 50 cents each way, the note's mark on it (green within 5 cents,
    /// orange off), "flat" and "sharp" at its ends, the one it leans to lit; the verdict holds 300 ms.
    fn draw_cents(&self, p: &egui::Painter, u: f32, at: &impl Fn(f32, f32) -> Pos2) {
        let Some(cents) = self.cents.filter(|_| self.note.target.is_some()) else {
            return;
        };
        let bx = box_rect(0);
        let bar = cents_bar(bx);
        let r = |r: Rect| Rect::from_min_max(at(r.min.x, r.min.y), at(r.max.x, r.max.y));
        p.rect_filled(r(bar), bar.height() / 2.0 * u, pal().shade);
        let half = bar.width() / 2.0;
        let cx = bar.center().x;
        let zone = Rect::from_center_size(
            bar.center(),
            vec2(half * IN_TUNE as f32 / 50.0 * 2.0, bar.height()),
        );
        p.rect_filled(r(zone), bar.height() / 2.0 * u, FAST.gamma_multiply(0.35));
        p.line_segment(
            [at(cx, bar.min.y - 2.0), at(cx, bar.max.y + 2.0)],
            Stroke::new(u, pal().dim),
        );
        let x = cx + (cents as f32 / 50.0).clamp(-1.0, 1.0) * half;
        let col = if self.tune == 0 { FAST } else { degree_color("5") };
        p.circle_filled(at(x, bar.center().y), 4.5 * u, col);
        let word = |s: &str, x: f32, anchor: Align2, lit: bool| {
            pil_text(
                p,
                s,
                at(x, bar.max.y + 3.0),
                anchor,
                Style::new(TEXT_MIN * u, 700, if lit { pal().fg } else { pal().dim }),
            );
        };
        // (drawn small, the readable floor's taller letters ran into the note and its cents under them: left out
        // there, the mark's side and colour still say which way, R3 M6)
        let st = Style::new(TEXT_MIN * u, 700, pal().dim);
        if text::line_height(p.ctx(), st) / u > 14.5 {
            return;
        }
        word("flat", bar.min.x - 2.0, Align2::LEFT_TOP, self.tune < 0);
        word("sharp", bar.max.x + 2.0, Align2::RIGHT_TOP, self.tune > 0);
    }

    /// The third box without a chord strip: the key, big, and the tuning.
    fn draw_key_hero(&self, p: &egui::Painter, u: f32, at: &impl Fn(f32, f32) -> Pos2, bx: Rect) {
        let (name, col) = match self.scale {
            Some((t, m)) => (
                format!(
                    "{} {}",
                    NOTE_NAMES[t as usize % 12],
                    if m == Mode::Major { "major" } else { "minor" }
                ),
                pal().fg,
            ),
            None => ("\u{2014}".into(), pal().dim),
        };
        pil_text(
            p,
            &name,
            at(bx.min.x + 14.0, bx.min.y + 34.0),
            Align2::LEFT_TOP,
            Style::new(34.0 * u, 800, col),
        );
        pil_text(
            p,
            &self.tuning,
            at(bx.min.x + 14.0, bx.min.y + 86.0),
            Align2::LEFT_TOP,
            Style::new(11.0 * u, 500, pal().sub),
        );
    }

    /// A folded strip's line (D404): what it would show, in a few words.
    fn summary(&self, part: Part, rows: &[Row]) -> String {
        match part {
            Part::Scale => match self.scale {
                Some((t, m)) => format!(
                    "{} {}  \u{b7}  {}",
                    NOTE_NAMES[t as usize % 12],
                    if m == Mode::Major { "major" } else { "minor" },
                    self.tuning
                ),
                None => format!("listening for a key  \u{b7}  {}", self.tuning),
            },
            Part::Chord => self.chords.summary(),
            Part::Hold => self.hold.summary(rows),
            Part::Heat => self.heat.summary(),
        }
    }

    /// An open strip: its words left of its necks, its necks.
    fn draw_strip(
        &self,
        p: &egui::Painter,
        u: f32,
        at: &impl Fn(f32, f32) -> Pos2,
        s: &StripBox,
        rows: &[Row],
    ) {
        let neck = |board: Rect| self.neck(s.part, board);
        match s.part {
            Part::Scale => {
                let b = s.board(0);
                let (name, col) = match self.scale {
                    Some((t, m)) => (
                        format!(
                            "{} {}",
                            NOTE_NAMES[t as usize % 12],
                            if m == Mode::Major { "major" } else { "minor" }
                        ),
                        pal().fg,
                    ),
                    None => ("listening".into(), pal().dim),
                };
                pil_text(
                    p,
                    &name,
                    at(s.x(), b.min.y),
                    Align2::LEFT_TOP,
                    Style::new(15.0 * u, 800, col),
                );
                text::draw(
                    p,
                    &self.tuning,
                    at(s.x(), b.min.y + 22.0),
                    Align2::LEFT_TOP,
                    Style::new(11.0 * u, 500, pal().sub),
                    Some((layout::LABEL_W - 20.0) * u),
                );
                self.draw_scale(p, u, at, &neck(b));
            }
            Part::Chord => self
                .chords
                .draw_strip(p, u, at, s, &neck(s.board(0)), &self.strings),
            Part::Hold => self.hold.draw(p, u, at, s, rows, &self.strings, &neck),
            Part::Heat => self.heat.draw(p, u, at, s, &self.strings, &neck),
        }
    }

    /// The scale on a neck: each note of the key a dot in its degree's colour with the degree on it (D402: when the
    /// dot is big enough), and the note being played ringed wherever it lies (on a grey dot outside the scale; in
    /// its note's colour before there's a key, or with the marks OFF).
    fn draw_scale(&self, p: &egui::Painter, u: f32, at: &impl Fn(f32, f32) -> Pos2, neck: &Neck) {
        let off = self.marks == Marks::Off;
        let fill_at = |midi: i32| {
            let deg = self.scale.and_then(|key| scale_degree(key, midi));
            let playing = self.playing == Some(midi);
            // OFF: only the note played, in its note's own colour with its name (owner request, 2026-11-02)
            let deg = if off { None } else { deg };
            let fill = match (deg, self.marks) {
                (Some("1"), _) | (Some(_), Marks::All) => degree_color(deg.unwrap_or("1")),
                (Some(_), _) => pal().grey_note,
                (None, Marks::Off) if playing => note_color(midi.rem_euclid(12) as usize),
                (None, _) if playing && self.scale.is_some() => pal().out_of_key,
                (None, _) if playing => note_color(midi.rem_euclid(12) as usize),
                (None, _) => return None,
            };
            Some((fill, deg))
        };
        let r = neck.dot_r();
        let covered = |f: i32, y: f32| {
            self.strings
                .iter()
                .enumerate()
                .any(|(s, &open)| (neck.sy(s) - y).abs() < r + 2.2 && fill_at(open + f).is_some())
        };
        neck.draw(p, u, at, true, &covered);
        let spots = || {
            self.strings
                .iter()
                .enumerate()
                .flat_map(|(s, &open)| (0..=24).map(move |f| (s, f, open + f)))
        };
        for (s, f, midi) in spots() {
            let Some((fill, deg)) = fill_at(midi) else {
                continue;
            };
            let label = if off {
                Some(NOTE_NAMES[midi.rem_euclid(12) as usize])
            } else {
                deg
            };
            neck.dot(p, u, at, s, f, fill, label.map(|l| (l, ink(fill))), 1.0);
        }
        // (the rings last, over any neighbour's dot)
        for (s, f, _) in spots().filter(|&(_, _, midi)| self.playing == Some(midi)) {
            neck.ring(p, u, at, s, f, 2.0, 1.6, pal().fg);
        }
    }
}

/// What each strip is, for its caption's tooltip.
fn strip_tip(part: Part) -> &'static str {
    match part {
        Part::Scale => "The key's notes on the neck",
        Part::Chord => "The chord you strum, named from the sound, on a neck",
        Part::Hold => "How to hold the song's riff: RS's hand shapes and quickRS's, a finger on each note",
        Part::Heat => "Where the tab's notes and yours land, fading over a few seconds",
    }
}

/// The resize grip: the bottom right corner.
fn grip(lay: &Layout) -> Rect {
    Rect::from_min_max(pos2(lay.w - 20.0, lay.h - 20.0), pos2(lay.w, lay.h))
}

/// A box's or strip's caption at `min` (its top left): small caps, letter-spaced by 1.2 points.
fn caption(
    p: &egui::Painter,
    ctx: &egui::Context,
    u: f32,
    at: &impl Fn(f32, f32) -> Pos2,
    s: &str,
    min: Pos2,
) {
    let mut x = min.x + 12.0;
    for ch in s.chars() {
        let cs = Style::new(TEXT_MIN * u, 800, pal().dim);
        pil_text(p, &ch.to_string(), at(x, min.y + 10.0), Align2::LEFT_TOP, cs);
        let adv = CAPTION_ADV.iter().find(|(c, _)| *c == ch).map(|a| a.1);
        x += adv.unwrap_or_else(|| text::width(ctx, &ch.to_string(), cs) / u) + 1.2;
    }
}

/// Every control (D405): one pill style, 20 points tall, 9 pt capitals; a pill's segments on one rounded strip, the
/// picked one lit in the root's gold, the one under the pointer highlighted.
fn draw_ctls(p: &egui::Painter, u: f32, at: &impl Fn(f32, f32) -> Pos2, ctls: &[Ctl], hot: Option<Zone>) {
    let sr = |r: Rect| Rect::from_min_max(at(r.min.x, r.min.y), at(r.max.x, r.max.y));
    let mut i = 0;
    while i < ctls.len() {
        let c = &ctls[i];
        let Some(g) = c.group else {
            i += 1;
            continue;
        };
        let n = ctls[i..].iter().take_while(|x| x.group == Some(g)).count();
        let segs = &ctls[i..i + n];
        let whole = segs.iter().fold(segs[0].rect, |r, s| r.union(s.rect));
        p.rect_filled(sr(whole), PILL_H / 2.0 * u, pal().shade);
        for s in segs {
            let r = sr(s.rect.shrink(1.5));
            let col = if !s.live {
                pal().fret
            } else if s.on {
                // the chosen one as the app's segmented controls draw it: a raised glassy pad, the word in accent
                // (a solid yellow pill was brighter than anything in the app, R1 M16)
                p.rect(
                    r,
                    r.height() / 2.0,
                    pal().hilite,
                    Stroke::new(u, Color32::from_white_alpha(40)),
                    egui::StrokeKind::Inside,
                );
                qrs_ui::theme::t().accent_ink
            } else if hot == Some(s.zone) {
                p.rect_filled(r, r.height() / 2.0, pal().hilite);
                pal().fg
            } else {
                pal().dim
            };
            let c = s.rect.center();
            match s.label.as_str() {
                l @ ("\u{25c0}" | "\u{25b6}") => {
                    let d = if l == "\u{25c0}" { -1.0 } else { 1.0 };
                    p.add(egui::Shape::convex_polygon(
                        vec![
                            at(c.x + d * 4.0, c.y),
                            at(c.x - d * 3.0, c.y - 4.5),
                            at(c.x - d * 3.0, c.y + 4.5),
                        ],
                        col,
                        Stroke::NONE,
                    ));
                }
                l if s.zone == Zone::KeyMenu => {
                    pil_text(
                        p,
                        l.trim_end(),
                        at(s.rect.min.x + 10.0, c.y),
                        Align2::LEFT_CENTER,
                        Style::new(TEXT_MIN * u, 800, col),
                    );
                    let a = pos2(s.rect.max.x - 11.0, c.y);
                    p.add(egui::Shape::convex_polygon(
                        vec![
                            at(a.x - 4.0, a.y - 2.0),
                            at(a.x + 4.0, a.y - 2.0),
                            at(a.x, a.y + 3.0),
                        ],
                        col,
                        Stroke::NONE,
                    ));
                }
                l => pil_text(
                    p,
                    l,
                    r.center(),
                    Align2::CENTER_CENTER,
                    Style::new(TEXT_MIN * u, 800, col),
                ),
            }
        }
        i += n;
    }
}

/// Where the widget first opens, as the Python one: 300 points left of the screen's right edge, 40 from the top.
#[cfg(windows)]
fn default_pos() -> Option<Pos2> {
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN};
    unsafe {
        let (w, dpi) = (GetSystemMetrics(SM_CXSCREEN), GetDpiForSystem());
        (w > 0 && dpi > 0).then(|| pos2(w as f32 / (dpi as f32 / 96.0) - 300.0, 40.0))
    }
}

#[cfg(not(windows))]
fn default_pos() -> Option<Pos2> {
    None
}

/// How far in from the screen's edge a window moved onto it goes.
const EDGE: f32 = 12.0;

/// Where a window `size` big at `at` goes so it stays on its screen's work area `work`: moved left (`EDGE` in from
/// the edge) if it would run past its right, never past its left; moved up if it would run past its bottom (the
/// taskbar), never past its top (P53.1); else where it is. All in the system's points.
fn fit_on(at: Pos2, size: Vec2, work: Rect) -> Pos2 {
    let x = if at.x + size.x > work.max.x {
        (work.max.x - size.x - EDGE).max(work.min.x)
    } else {
        at.x
    };
    let y = if at.y + size.y > work.max.y {
        (work.max.y - size.y - EDGE).max(work.min.y)
    } else {
        at.y.max(work.min.y)
    };
    pos2(x, y)
}

/// The work area (the screen less the taskbar) of the screen at `at`, in the system's points; `ppp` the screen's
/// pixels a system point.
#[cfg(windows)]
fn work_area(at: Pos2, ppp: f32) -> Option<Rect> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    unsafe {
        let pt = POINT {
            x: (at.x * ppp).round() as i32,
            y: (at.y * ppp).round() as i32,
        };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return None;
        }
        let r = mi.rcWork;
        Some(Rect::from_min_max(
            pos2(r.left as f32 / ppp, r.top as f32 / ppp),
            pos2(r.right as f32 / ppp, r.bottom as f32 / ppp),
        ))
    }
}

#[cfg(not(windows))]
fn work_area(_at: Pos2, _ppp: f32) -> Option<Rect> {
    None
}

/// Windows 11: the system's rounded corners and a border in the shadow colour, as the Python widget asks for
/// (`round_corners`), and the window `opacity` percent of 94% opaque (the Python widget's `-alpha 0.94`; the menu's
/// Opacity, D407: egui's windows share one clear colour, so the whole window fades, not only its panel). The window is
/// found by its title among this process's windows; false until it exists.
#[cfg(windows)]
fn style_window(opacity: u8) -> bool {
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowThreadProcessId, LWA_ALPHA,
        SetLayeredWindowAttributes, SetWindowLongPtrW, WS_EX_LAYERED,
    };
    use windows::core::w;
    unsafe {
        let mut after: Option<HWND> = None;
        loop {
            let Ok(hwnd) = FindWindowExW(None, after, None, w!("quickRS notes")) else {
                return false;
            };
            if hwnd.is_invalid() {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == GetCurrentProcessId() {
                // 33: corner preference, 2 = round; 34: border colour, the shadow #1c1e21 as 0x00BBGGRR
                for (attr, value) in [(33, 2u32), (34, 0x0021_1E1C)] {
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWINDOWATTRIBUTE(attr),
                        &value as *const u32 as *const _,
                        4,
                    );
                }
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                match layered_alpha(opacity) {
                    Some(alpha) => {
                        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
                        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
                    }
                    // (100 %: an ordinary window, so the system needn't blend it over what's under it, P57.8)
                    None => {
                        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
                    }
                }
                return true;
            }
            after = Some(hwnd);
        }
    }
}

/// The window's see-through (0-255) at an opacity (percent): none at 100 % (an opaque window, not a layered one: P57.8,
/// D734), and the Python widget's 0.94 times the opacity below it (85, 70, 55 % from the menu).
#[cfg_attr(not(windows), allow(dead_code))]
fn layered_alpha(opacity: u8) -> Option<u8> {
    (opacity < 100).then(|| (0.94f32 * opacity as f32 / 100.0 * 255.0).round() as u8)
}

#[cfg(not(windows))]
fn style_window(_opacity: u8) -> bool {
    true
}

// -- drawing (notewidget.py's Pillow drawing, at the window's pixel scale) -----------------------------------
/// Pillow's advances (hinted, whole pixels) of the caption letters, Manrope ExtraBold at 9 px: the Python widget
/// spaces NOTE and KEY by these, plus 1.2 px. Every capital (P53.1), measured with Pillow from assets/fonts.
const CAPTION_ADV: [(char, f32); 26] = [
    ('A', 5.0),
    ('B', 6.0),
    ('C', 7.0),
    ('D', 7.0),
    ('E', 6.0),
    ('F', 5.0),
    ('G', 7.0),
    ('H', 7.0),
    ('I', 3.0),
    ('J', 5.0),
    ('K', 6.0),
    ('L', 5.0),
    ('M', 8.0),
    ('N', 7.0),
    ('O', 8.0),
    ('P', 6.0),
    ('Q', 8.0),
    ('R', 6.0),
    ('S', 7.0),
    ('T', 7.0),
    ('U', 7.0),
    ('V', 6.0),
    ('W', 9.0),
    ('X', 6.0),
    ('Y', 5.0),
    ('Z', 7.0),
];

#[cfg(test)]
thread_local! {
    /// Tests: the widget's points a widget point while drawing, and the smallest text drawn (widget points at size 1).
    static TEXT_LOG: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.0, f32::MAX)) };
}

/// Text where Pillow's `ImageDraw.text` puts it with anchor "la", "ra" (the ascender line at y) or "mm" (halfway
/// between the ascender and descender lines): Pillow's ascent is ceil(1.066 em), its descent ceil(0.3 em).
fn pil_text(p: &egui::Painter, s: &str, pos: Pos2, anchor: Align2, st: Style) {
    #[cfg(test)]
    TEXT_LOG.with(|l| {
        let (u, min) = l.get();
        if u > 0.0 && !s.trim().is_empty() {
            l.set((u, min.min(st.size / u)));
        }
    });
    let ppp = p.pixels_per_point();
    let px = (text::quantize(st.size, ppp) * ppp).round();
    let (asc, desc) = ((px * 1.066 - 1e-4).ceil(), (px * 0.3 - 1e-4).ceil());
    let y = (pos.y * ppp).round();
    let base = match anchor.y() {
        Align::Center => y + asc - ((asc + desc) / 2.0).floor(),
        _ => y + asc,
    };
    // (text::draw puts its box's top at y and the baseline at y + the same ascent)
    text::draw(
        p,
        s,
        pos2(pos.x, (base - asc) / ppp),
        Align2([anchor.x(), Align::Min]),
        st,
        None,
    );
}

/// The widget's colours (P54.7, D244; P54.20, D340): each theme's own material, so the widget follows the app:
/// Graphite the Python widget's own (the app's first material and its two shadows, the scale box's neck in the same
/// greys), Midnight its navy, Daylight the light material.
pub(super) struct Pal {
    pub base: Color32,
    pub hilite: Color32,
    pub shade: Color32,
    pub fg: Color32,
    pub sub: Color32,
    pub dim: Color32,
    /// The neck: frets, strings, the nut, the inlays (plain white on the dark board: owner request, 2026-11-02).
    pub fret: Color32,
    pub string: Color32,
    pub nut: Color32,
    pub inlay: Color32,
    /// A disc outside the key; the scale's other notes when only the roots are coloured.
    pub out_of_key: Color32,
    pub grey_note: Color32,
    /// A faint light over the board (the hand's box, the barre's band).
    glint: Color32,
}

impl Pal {
    pub fn glint(&self, a: u8) -> Color32 {
        let g = self.glint;
        Color32::from_rgba_unmultiplied(g.r(), g.g(), g.b(), a)
    }
}

const DARK: Pal = Pal {
    base: Color32::from_rgb(0x2a, 0x2d, 0x32),
    hilite: Color32::from_rgb(0x34, 0x38, 0x3e),
    shade: Color32::from_rgb(0x1c, 0x1e, 0x21),
    fg: Color32::from_rgb(0xe8, 0xea, 0xed),
    sub: Color32::from_rgb(0xb4, 0xb9, 0xc2),
    dim: Color32::from_rgb(0x9a, 0xa0, 0xaa),
    fret: Color32::from_rgb(0x4a, 0x4f, 0x57),
    string: Color32::from_rgb(0x8a, 0x90, 0x9a),
    nut: Color32::from_rgb(0xc9, 0xcc, 0xd1),
    inlay: Color32::from_rgb(0xf4, 0xf5, 0xf7),
    out_of_key: Color32::from_rgb(0x5d, 0x5d, 0x6a),
    grey_note: Color32::from_rgb(0x6b, 0x71, 0x7b),
    glint: Color32::from_rgb(0xe8, 0xea, 0xed),
};

/// Daylight's material and inks (theme.rs DAYLIGHT), the neck drawn dark on light.
const LIGHT: Pal = Pal {
    base: Color32::from_rgb(226, 220, 212),
    hilite: Color32::from_rgb(243, 239, 233),
    shade: Color32::from_rgb(196, 187, 177),
    fg: Color32::from_rgb(44, 38, 33),
    sub: Color32::from_rgb(70, 63, 56),
    dim: Color32::from_rgb(94, 86, 78),
    fret: Color32::from_rgb(178, 169, 161),
    string: Color32::from_rgb(120, 112, 105),
    nut: Color32::from_rgb(90, 84, 78),
    inlay: Color32::from_rgb(120, 112, 105),
    out_of_key: Color32::from_rgb(176, 171, 180),
    grey_note: Color32::from_rgb(160, 154, 148),
    glint: Color32::from_rgb(60, 40, 20),
};

/// Midnight's material and inks (theme.rs MIDNIGHT, P54.20): the navy panel, its pale blue-grey inks, the neck's
/// lines in the theme's blue-greys (the inlays white, as on the graphite widget).
const MIDNIGHT: Pal = Pal {
    base: Color32::from_rgb(17, 31, 43),
    hilite: Color32::from_rgb(27, 42, 56),
    shade: Color32::from_rgb(8, 18, 26),
    fg: Color32::from_rgb(231, 238, 246),
    sub: Color32::from_rgb(178, 192, 207),
    dim: Color32::from_rgb(140, 157, 175),
    fret: Color32::from_rgb(48, 66, 84),
    string: Color32::from_rgb(110, 130, 150),
    nut: Color32::from_rgb(190, 202, 214),
    inlay: Color32::from_rgb(240, 244, 248),
    out_of_key: Color32::from_rgb(62, 80, 100),
    grey_note: Color32::from_rgb(84, 104, 124),
    glint: Color32::from_rgb(200, 220, 245),
};

/// Black's (theme.rs BLACK, P59): the panel Black's near-black, its edge a faint lift, the inks and the neck's lines
/// Black's cool greys, the inlays white.
const BLACK: Pal = Pal {
    base: Color32::from_rgb(18, 18, 20),
    hilite: Color32::from_rgb(36, 36, 40),
    shade: Color32::from_rgb(0, 0, 0),
    fg: Color32::from_rgb(237, 238, 240),
    sub: Color32::from_rgb(190, 193, 198),
    dim: Color32::from_rgb(146, 149, 156),
    fret: Color32::from_rgb(58, 60, 65),
    string: Color32::from_rgb(106, 110, 118),
    nut: Color32::from_rgb(200, 202, 208),
    inlay: Color32::from_rgb(240, 241, 244),
    out_of_key: Color32::from_rgb(56, 58, 64),
    grey_note: Color32::from_rgb(82, 85, 92),
    glint: Color32::from_rgb(230, 232, 236),
};

/// The palette for a theme: each theme's widget in its own material (P54.20, D340: Graphite grey, Midnight navy,
/// Black black, Daylight light).
fn pal_for(name: qrs_ui::theme::ThemeName) -> &'static Pal {
    use qrs_ui::theme::ThemeName;
    match name {
        ThemeName::Graphite => &DARK,
        ThemeName::Midnight => &MIDNIGHT,
        ThemeName::Black => &BLACK,
        ThemeName::Daylight => &LIGHT,
    }
}

/// The widget's colours now.
pub(super) fn pal() -> &'static Pal {
    pal_for(qrs_ui::theme::theme())
}

/// Which palette is on (the background's cache key: a drawing in one theme's colours isn't another's).
fn pal_id() -> u8 {
    let p = pal();
    if std::ptr::eq(p, &LIGHT) {
        2
    } else if std::ptr::eq(p, &MIDNIGHT) {
        1
    } else if std::ptr::eq(p, &BLACK) {
        3
    } else {
        0
    }
}

/// A rounded box (or a circle) as an anti-aliased mask on the `wp` x `hp` canvas, at `k` pixels a point (`_shape`).
fn shape(r: Rect, radius: f32, ellipse: bool, k: f32, wp: usize, hp: usize) -> Mask {
    if ellipse {
        Mask::disc(wp, hp, r.center().x * k, r.center().y * k, r.width() / 2.0 * k)
    } else {
        Mask::rrect(
            r.width() * k,
            r.height() * k,
            radius * k,
            r.min.x * k,
            r.min.y * k,
            wp,
            hp,
        )
    }
}

/// `raised`: the shadow down-right, the light up-left (both the shape blurred by `d`), then the face.
fn raised(l: &mut Layers, s: &Mask, d: f32, k: f32) {
    let blur = s.blur(d * k);
    let o = (d * k).round() as i32;
    l.over_c(pal().shade, &blur.shift(o, o));
    l.over_c(pal().hilite, &blur.shift(-o, -o));
    l.over_c(pal().base, s);
}

/// `inset`: the face, then the light and the shadow on the inside edges (the shape's blur, moved, cut out of it).
fn inset(l: &mut Layers, s: &Mask, d: f32, k: f32) {
    let blur = s.blur(d * k);
    let o = (d * k).round() as i32;
    l.over_c(pal().base, s);
    l.over_c(pal().hilite, &blur.shift(-o, -o).map(|v| 1.0 - v).times(s));
    l.over_c(pal().shade, &blur.shift(o, o).map(|v| 1.0 - v).times(s));
}

/// The panel, its two sunken boxes and each disc raised (live) or sunk in (empty), the third box (in the Neck view
/// with its board sunk in further and darker), and each strip's box with its boards, at `k` pixels a point
/// (`background`; the text and the necks go on top each frame). `four`: HOLD's rows are FOUR's short necks.
fn background(live: (bool, bool), lay: &Layout, four: bool, k: f32) -> egui::ColorImage {
    let (w, h) = (lay.w, lay.h);
    let (wp, hp) = ((w * k).round() as usize, (h * k).round() as usize);
    let mut l = Layers::new(wp, hp);
    l.over_all(qrs_ui::raster::rgbf(pal().base), 1.0);
    // the panel's own edge catches the light on the top left
    let panel = shape(
        Rect::from_min_size(Pos2::ZERO, vec2(w, h)),
        18.0,
        false,
        k,
        wp,
        hp,
    );
    let glow = panel.map(|v| 1.0 - v).blur(4.0 * k);
    let o = (3.0 * k).round() as i32;
    l.over_c(pal().hilite, &glow.shift(o, o).times(&panel));
    l.over_c(pal().shade, &glow.shift(-o, -o).times(&panel));
    for (i, on) in [live.0, live.1].into_iter().enumerate() {
        let bx = box_rect(i);
        inset(&mut l, &shape(bx, 18.0, false, k, wp, hp), 4.0, k);
        let disc = shape(disc_box(bx).1, 0.0, true, k, wp, hp);
        if on {
            raised(&mut l, &disc, 3.0, k);
        } else {
            inset(&mut l, &disc, 3.0, k);
        }
    }
    let board = |l: &mut Layers, b: Rect| {
        let m = shape(b, 8.0, false, k, wp, hp);
        inset(l, &m, 2.0, k);
        l.over_c(pal().shade, &m.map(|v| v * 0.5));
    };
    if lay.view != View::Note {
        inset(&mut l, &shape(box_rect(2), 18.0, false, k, wp, hp), 4.0, k);
    }
    if lay.view == View::Neck {
        board(&mut l, neck_board());
    }
    for s in &lay.strips {
        let radius = if s.folded { 12.0 } else { 18.0 };
        inset(&mut l, &shape(s.rect, radius, false, k, wp, hp), 4.0, k);
        if s.folded {
            continue;
        }
        for r in 0..s.rows {
            let b = s.board(r);
            if s.part == Part::Hold && four {
                for q in 0..hold::PER_PAGE {
                    board(&mut l, hold::panel_rect(b, q));
                }
            } else {
                board(&mut l, b);
            }
        }
    }
    let _ = (GAP, BOX_H, H); // (the boxes' measures live in layout.rs)
    l.image(None).to_egui()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_windows_screenshots_are_held_for_it() {
        let shot = |viewport_id| egui::Event::Screenshot {
            viewport_id,
            user_data: Default::default(),
            image: Default::default(),
        };
        let other = ViewportId::from_hash_of("another window");
        let mut events = vec![shot(ViewportId::ROOT), egui::Event::Copy, shot(other)];
        let mut held = Vec::new();
        hold_screenshots(&mut held, &mut events);
        assert_eq!(held, vec![shot(ViewportId::ROOT)]);
        assert_eq!(events, vec![egui::Event::Copy, shot(other)]);
    }

    /// P53.1: the song's key is the player's (from all its parts) when it has one, else the part's own.
    #[test]
    fn the_song_key_is_the_players() {
        let mut a = Arrangement::new("Lead");
        a.notes = (0..40)
            .map(|k| qrs_formats::model::Note::new(k as f64 * 0.5, 1, [0, 2, 4, 5, 7][k % 5]))
            .collect();
        for n in &mut a.notes {
            n.sustain = 0.5;
        }
        let mut nw = NoteWidget::default();
        nw.set_song_key(Some(&a), None);
        let own = nw.song_key;
        assert!(own.is_some());
        nw.set_song_key(Some(&a), Some((3, Mode::Major)));
        assert_eq!(nw.song_key, Some((3, Mode::Major)));
        nw.set_song_key(Some(&a), None);
        assert_eq!(nw.song_key, own, "the part's own again, not worked out again");
        nw.set_song_key(None, Some((3, Mode::Major)));
        assert_eq!(nw.song_key, None);
    }

    /// P53.1: the window is kept on its screen both ways.
    #[test]
    fn the_window_stays_on_its_screen() {
        let work = Rect::from_min_max(pos2(0.0, 0.0), pos2(1536.0, 824.0)); // 1080p at 125%, less the taskbar
        let tall = vec2(720.0, 600.0);
        assert_eq!(
            fit_on(pos2(100.0, 40.0), tall, work),
            pos2(100.0, 40.0),
            "fits: stays"
        );
        assert_eq!(
            fit_on(pos2(100.0, 400.0), tall, work),
            pos2(100.0, 824.0 - 600.0 - EDGE),
            "moved up off the taskbar"
        );
        assert_eq!(fit_on(pos2(1200.0, 40.0), tall, work).x, 1536.0 - 720.0 - EDGE);
        // taller than the screen: its top on the screen's
        assert_eq!(fit_on(pos2(100.0, 40.0), vec2(720.0, 900.0), work).y, 0.0);
        assert_eq!(fit_on(pos2(100.0, -50.0), tall, work).y, 0.0);
    }

    #[test]
    fn the_chord_key_is_kept_in_the_config() {
        for k in [None, Some((9, Mode::Major)), Some((6, Mode::Minor))] {
            assert_eq!(key_from_config(&key_to_config(k)), k);
        }
        assert_eq!(key_from_config("12 major"), None);
        assert_eq!(key_from_config("auto"), None);
    }

    /// P61.28 (D973): the widget isn't locked while the input is analysed (the main window takes the lock every
    /// frame).
    #[test]
    fn the_widget_is_not_locked_while_it_analyses() {
        let shared = Mutex::new(NoteWidget::default());
        lock(&shared).live = true;
        let mut asked = false;
        let t = look(&shared, Instant::now(), |a| {
            asked = true;
            assert!(shared.try_lock().is_ok(), "locked during the analysis");
            a.analyse(&mut Ears::default())
        });
        assert!(asked);
        assert_eq!(t.wait, IDLE_POLL);
        assert_eq!(lock(&shared).status, "audio engine off");
    }

    /// P57.4 (D734): the window is asked for a frame only when what it shows changed: not on every main frame, not
    /// on a listen that heard nothing new, not for a half-cent wobble; yes for a note, a click's act or a new size.
    #[test]
    fn the_widget_asks_for_a_frame_only_when_its_picture_changes() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("qrs-widget-frames-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = crate::state::AppState::for_test(&ctx, dir.clone(), Default::default());
        st.config.set("note_widget", true);
        st.config.set("note_widget_hint", true);
        let mut nw = NoteWidget::default();
        // (a main frame; the config read only when asked: `look`)
        let mut frame = |nw: &mut NoteWidget, look: bool| {
            nw.look = if look {
                Instant::now()
            } else {
                Instant::now() + Duration::from_secs(60)
            };
            nw.update(&ctx, &mut st, None, None).map(|(_, wake)| wake)
        };
        // the widget's clock (P57.25): a listen, and whether it asked for the widget's window
        let listen = |nw: &mut NoteWidget| {
            nw.next = Instant::now();
            nw.tick(Instant::now()).widget
        };
        assert_eq!(frame(&mut nw, true), Some(true), "opened: drawn");
        assert!(listen(&mut nw), "its first listen: the status (no audio engine)");
        // the main window's frames in between (144 a second with a song open): none
        for _ in 0..20 {
            assert_eq!(frame(&mut nw, false), Some(false));
        }
        assert_eq!(
            frame(&mut nw, true),
            Some(false),
            "the config read again: the same"
        );
        // a listen that heard nothing new: none
        assert!(!listen(&mut nw));
        // a note: drawn
        nw.midi = Some(45.0);
        nw.seen = Some(Instant::now());
        assert!(listen(&mut nw));
        assert!(!listen(&mut nw));
        // the cents bar: a half-cent wobble is the same picture, a cent isn't
        let lay = nw.layout();
        let size = nw.size(&lay);
        let at = |nw: &mut NoteWidget, c: f64| {
            nw.cents = Some(c);
            nw.picture(&lay, size)
        };
        assert_eq!(at(&mut nw, 3.1), at(&mut nw, 3.2));
        assert_ne!(at(&mut nw, 3.1), at(&mut nw, 4.1));
        // a click's act (another view): drawn
        frame(&mut nw, false);
        nw.acts.push(Act::View(View::Note));
        assert_eq!(frame(&mut nw, false), Some(true));
        assert_eq!(frame(&mut nw, false), Some(false));
        // off: nothing asked; on again: drawn whole
        nw.closed = true;
        assert_eq!(frame(&mut nw, false), None);
        nw.closed = false;
        assert_eq!(frame(&mut nw, false), Some(true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What a page at rest looks like with the widget open and a guitar ringing (P57.25): the main window is drawn
    /// only when something asks it for a frame (as eframe's loop does); the widget's own window is open (a deferred
    /// viewport). `main_for` seconds of main frames, then `alone_for` seconds with none (the main window
    /// minimised). Gives the main frames a second (after the first second) and whether the widget heard a note at
    /// the end.
    fn page_at_rest(main_for: f32, alone_for: f32) -> (f32, bool) {
        use qrs_audio::backend::Backend;
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false); // (its own window, as on a desktop: not drawn inside the main one)
        qrs_ui::text::install(&ctx);
        let dir = std::env::temp_dir().join(format!(
            "qrs-widget-rest-{}-{}",
            std::process::id(),
            (alone_for * 10.0) as u32
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = crate::state::AppState::for_test(&ctx, dir.clone(), Default::default());
        st.config.set("note_widget", true);
        st.config.set("note_widget_hint", true);
        let device = || {
            qrs_audio::Choice::Device(qrs_audio::DevicePref {
                backend: Backend::Null,
                id: "null:sine".into(),
                name: "Test signal".into(),
            })
        };
        st.audio_mode = AudioMode::Devices;
        st.audio = Some(qrs_audio::Audio::start(
            qrs_audio::AudioPrefs {
                input: device(),
                channel: Some(0),
                output: device(),
                use_rs_setup: false,
                ..Default::default()
            },
            Vec::new(),
        ));
        let asked = Arc::new(Mutex::new(Vec::<Duration>::new()));
        let seen = Arc::clone(&asked);
        ctx.set_request_repaint_callback(move |info| {
            if info.viewport_id == ViewportId::ROOT {
                seen.lock().unwrap().push(info.delay);
            }
        });
        let shared = Arc::new(Mutex::new(NoteWidget::default()));
        let id = ViewportId::from_hash_of("quickrs-note-widget");
        let start = Instant::now();
        let mut frames = 0u32;
        while start.elapsed().as_secs_f32() < main_for {
            asked.lock().unwrap().clear();
            let mut input = egui::RawInput::default();
            input.viewports.insert(
                id,
                egui::ViewportInfo {
                    native_pixels_per_point: Some(1.0),
                    ..Default::default()
                },
            );
            let mut out = ctx.run_ui(input, |ui| {
                NoteWidget::ui(&shared, ui.ctx(), &mut st, None, None);
            });
            out.textures_delta.clear();
            if start.elapsed() > Duration::from_secs(1) {
                frames += 1;
            }
            // the next main frame: when it was asked for (the page itself asks for none at rest), at most a second
            let wait = asked
                .lock()
                .unwrap()
                .iter()
                .min()
                .copied()
                .unwrap_or(Duration::from_secs(1))
                .min(Duration::from_secs(1));
            std::thread::sleep(wait.max(Duration::from_millis(1)));
        }
        let fps = frames as f32 / (start.elapsed().as_secs_f32() - 1.0).max(0.1);
        std::thread::sleep(Duration::from_secs_f32(alone_for));
        let heard = lock(&shared)
            .seen
            .is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
        (fps, heard)
    }

    /// P57.25 (D734): the widget listens on its own clock, so a ringing guitar no longer draws the main window 20
    /// times a second: a page at rest stays at its 4 (`repaint::REST`) with the widget open.
    #[test]
    fn a_ringing_guitar_leaves_a_page_at_rest() {
        let (fps, heard) = page_at_rest(4.0, 0.0);
        eprintln!("main frames a second with the widget open and a guitar ringing: {fps:.1}");
        assert!(heard, "the widget heard the guitar");
        assert!(fps <= 4.5, "{fps:.1} main frames a second");
    }

    /// P57.25: with the main window minimised (no main frames at all) the widget keeps listening.
    #[test]
    fn the_widget_listens_with_the_main_window_minimised() {
        let (_, heard) = page_at_rest(0.3, 2.5);
        assert!(heard, "heard with no main frames for 2.5 s");
    }

    /// P57.8: 100 % is an opaque window (not a layered one the system blends); the menu's others see through.
    #[test]
    fn the_widget_is_opaque_at_100() {
        assert_eq!(layered_alpha(100), None);
        assert_eq!(layered_alpha(85), Some(204));
        assert_eq!(layered_alpha(55), Some(132));
        assert!(OPACITY.iter().filter(|&&o| layered_alpha(o).is_none()).count() == 1);
    }

    /// P27.1: the widget only keeps repainting while a disc's colour is still gliding.
    #[test]
    fn a_glide_settles() {
        let mut sh = Shown::new();
        assert!(sh.settled(), "nothing to show is settled");
        sh.set(Some(Color32::from_rgb(200, 40, 40)), "C", "");
        assert!(!sh.settled());
        for _ in 0..60 {
            sh.step(0.03);
        }
        assert!(sh.settled(), "{:?}", sh.fill);
        sh.set(None, "-", "");
        sh.step(0.03);
        assert!(sh.settled());
    }

    #[test]
    fn colours_go_round_the_wheel() {
        let c = note_color(0);
        assert!(c.r() > c.g() && c.r() > c.b(), "C is red: {c:?}");
        assert_ne!(note_color(4), note_color(8));
        assert_eq!(degree_color("♭3"), pal().out_of_key);
        assert_eq!(ink(Color32::WHITE), Color32::BLACK);
        // (every note's disc reads, the lime one too: 4.5:1 or better, R2 M10)
        for pc in 0..12 {
            let c = qrs_ui::raster::mix(note_color(pc), pal().base, DISC_CALM);
            let y = |c: Color32| {
                let l = |v: u8| ((v as f32 / 255.0 + 0.055) / 1.055).powf(2.4);
                0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
            };
            let (a, b) = (y(c), y(ink(c)));
            assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5, "{pc}");
        }
    }

    #[test]
    fn scale_degrees_on_the_neck() {
        let eb_major = (3, Mode::Major);
        assert_eq!(scale_degree(eb_major, 51), Some("1")); // Eb3
        assert_eq!(scale_degree(eb_major, 55), Some("3")); // G3
        assert_eq!(scale_degree(eb_major, 62), Some("7")); // D4
        assert_eq!(scale_degree(eb_major, 57), None); // A3
        let a_minor = (9, Mode::Minor);
        assert_eq!(scale_degree(a_minor, 60), Some("3")); // C4
        assert_eq!(scale_degree(a_minor, 55), Some("7")); // G3
        assert_eq!(scale_degree(a_minor, 56), None); // G#3
        let per_octave = (40..52).filter(|&m| scale_degree(eb_major, m).is_some()).count();
        assert_eq!(per_octave, 7);
    }

    /// D400, D404: one size (the grip's times the text size); on a short screen the strips fold first, and the widget
    /// only gets smaller once all are folded, never under the text floor.
    #[test]
    fn one_size_and_folding_before_shrinking() {
        let mut nw = NoteWidget {
            view: View::All,
            ..Default::default()
        };
        let lay = nw.layout();
        assert_eq!(nw.size(&lay), [lay.w, lay.h], "no screen known: as laid out");
        nw.zoom = 1.4;
        nw.text_k = 1.25;
        assert_eq!(nw.size(&lay), [lay.w * 1.75, lay.h * 1.75]);
        // 1080p at 150 %: 720 x 1280 points less the taskbar's 48 and the edges
        for (zoom, text_k) in [(1.0, 1.0), (1.0, 1.25), (1.4, 1.0), (2.0, 1.25)] {
            nw.zoom = zoom;
            nw.text_k = text_k;
            nw.room = Some((720.0 - 48.0 - 24.0, 1280.0 - 24.0));
            let lay = nw.layout();
            let [w, h] = nw.size(&lay);
            let k = zoom * text_k;
            assert!(
                nw.fit * k >= 1.0 - 1e-4,
                "9 pt text never under 9 points ({zoom} x {text_k})"
            );
            if lay.strips.iter().any(|s| !s.folded) {
                assert_eq!(
                    nw.fit, 1.0,
                    "a strip still open: nothing shrunk ({zoom} x {text_k})"
                );
                assert!(
                    h <= 720.0 - 48.0 - 24.0 + 0.01 && w <= 1280.0,
                    "{w} x {h} ({zoom} x {text_k})"
                );
            }
        }
        // at size 1 and text 100 % the All view keeps SCALE and CHORD open on that screen
        nw.zoom = 1.0;
        nw.text_k = 1.0;
        let lay = nw.layout();
        assert!(!lay.strip(Part::Scale).unwrap().folded && !lay.strip(Part::Chord).unwrap().folded);
        assert!(lay.strip(Part::Heat).unwrap().folded);
    }

    /// D401: all the necks shown follow one fret window (fret 12 at one x in every strip), HOLD's shape first.
    #[test]
    fn the_necks_share_one_fret_window() {
        let mut nw = NoteWidget {
            view: View::All,
            ..Default::default()
        };
        nw.hand = Some(12);
        let lay = nw.layout();
        nw.follow(&lay, Instant::now());
        assert_eq!(nw.win.from, 10.0, "two below the hand once it leaves the window");
        let xs: Vec<f32> = lay
            .strips
            .iter()
            .filter(|s| !s.folded)
            .flat_map(|s| (0..s.rows).map(move |r| (s.part, s.board(r))))
            .map(|(p, b)| nw.neck(p, b).fx(12))
            .collect();
        assert!(
            xs.len() >= 2 && xs.iter().all(|&x| (x - xs[0]).abs() < 1e-3),
            "{xs:?}"
        );
        // moved by hand: every neck moves; each its own when they don't move together
        nw.win_mut(Part::Chord).pan(-4.0, Instant::now());
        assert_eq!(nw.win(Part::Scale).from, 6.0);
        nw.together = false;
        nw.win_mut(Part::Chord).pan(2.0, Instant::now());
        assert_eq!(nw.win(Part::Chord).from, 2.0);
        assert_eq!(nw.win(Part::Scale).from, 0.0);
    }

    /// D406: the cents bar's verdict changes only once the new one has held 300 ms.
    #[test]
    fn the_tune_verdict_holds() {
        assert_eq!((tune_of(-4.9), tune_of(-6.0), tune_of(12.0)), (0, -1, 1));
        let t0 = Instant::now();
        let (mut shown, mut pending) = (0i8, (0i8, t0));
        settle_tune(&mut shown, &mut pending, 1, t0 + Duration::from_millis(10));
        settle_tune(&mut shown, &mut pending, 1, t0 + Duration::from_millis(250));
        assert_eq!(shown, 0, "not yet");
        settle_tune(&mut shown, &mut pending, 0, t0 + Duration::from_millis(260));
        settle_tune(&mut shown, &mut pending, 1, t0 + Duration::from_millis(270));
        settle_tune(&mut shown, &mut pending, 1, t0 + Duration::from_millis(500));
        assert_eq!(shown, 0, "a flicker back to in tune starts the wait again");
        settle_tune(&mut shown, &mut pending, 1, t0 + Duration::from_millis(580));
        assert_eq!(shown, 1);
    }

    /// The keys from before keep working; new ones have their defaults; a new user gets HEAT off (D408).
    #[test]
    fn the_config_carries_over() {
        let mut cfg = qrs_library::Config::default();
        // an old config: the drawer out, the scale hidden, the chord's 24 frets, a size
        cfg.set("note_widget_more", true);
        cfg.set("note_widget_scale", false);
        cfg.set("note_widget_zoom", false);
        cfg.set("note_widget_size", 1.3);
        cfg.set("note_widget_hold_mode", "four");
        let mut nw = NoteWidget::default();
        nw.read_config(&cfg);
        assert_eq!(nw.view, View::All);
        assert_eq!(nw.spans[Part::Chord.index()], Span::Whole);
        assert_eq!(nw.spans[Part::Scale.index()], Span::Follow);
        assert!((nw.zoom - 1.3).abs() < 1e-6 && nw.hold.mode == HoldMode::Four);
        assert!(nw.together && !nw.lock && nw.opacity == 100);
        write_span(&mut cfg, Part::Chord, Span::Follow);
        assert!(cfg.bool("note_widget_zoom", false));
        write_span(&mut cfg, Part::Heat, Span::Whole);
        assert_eq!(read_span(&cfg, Part::Heat), Span::Whole);
        // folded strips by name; an unknown name is skipped
        cfg.set(
            "note_widget_folded",
            serde_json::json!(["heat", "nonsense", "scale"]),
        );
        nw.read_config(&cfg);
        assert_eq!(nw.folded, vec![Part::Heat, Part::Scale]);
        // HEAT: off for a new user, as it was (on) for a config from before
        let fresh = qrs_library::Config::default();
        assert!(!Strips::read(&fresh).heat);
        let mut fresh = qrs_library::Config::default();
        keep_note_widget(&mut fresh, true);
        assert!(!Strips::read(&fresh).heat);
        let mut old = qrs_library::Config::default();
        old.set("note_widget", false);
        assert!(keep_note_widget(&mut old, false));
        assert!(
            Strips::read(&old).heat && !enabled(&old),
            "HEAT kept on, the widget as it was"
        );
        // once: a reset that clears HEAT later isn't undone at the next start
        old.remove("note_widget_heat");
        assert!(!keep_note_widget(&mut old, false));
        assert!(!Strips::read(&old).heat);
        let mut set = qrs_library::Config::default();
        set.set("note_widget_heat", false);
        set.set("note_widget", true);
        keep_note_widget(&mut set, false);
        assert!(!Strips::read(&set).heat);
    }

    /// P52.3: a strip that isn't shown does no work; nothing beyond the note and key outside the All view.
    #[test]
    fn the_strips_shown_decide_the_work() {
        let all = Strips::ALL;
        let one = Strips {
            chord: false,
            hold_rs: false,
            hold_ours: true,
            heat: false,
        };
        assert_eq!(one.rows(), vec![Row::Ours]);
        let heat_only = Strips {
            hold_ours: false,
            heat: true,
            ..one
        };
        let none = Strips {
            heat: false,
            ..heat_only
        };
        assert!(!none.any());
        assert_eq!(
            Work::of(false, all),
            Work {
                drawer: false,
                chords: false,
                hold: false,
                heat: false
            }
        );
        assert_eq!(
            Work::of(true, one),
            Work {
                drawer: true,
                chords: false,
                hold: true,
                heat: false
            }
        );
        assert_eq!(
            Work::of(true, heat_only),
            Work {
                drawer: true,
                chords: true,
                hold: false,
                heat: true
            }
        );
        let mut cfg = qrs_library::Config::default();
        assert_eq!(Work::from_config(&cfg), None, "off for a new user (P54.6)");
        cfg.set("note_widget", true);
        assert_eq!(
            Work::from_config(&cfg).map(|w| w.chords),
            Some(false),
            "the Neck view at first"
        );
        cfg.set("note_widget_more", true);
        cfg.set("note_widget_hold", false);
        let s = Strips::read(&cfg);
        assert!(!s.hold_rs && !s.hold_ours && s.chord);
    }

    /// P54.6 (D222): off for a new user; a config.json from before without the key keeps the widget on; a value
    /// set by hand is kept either way.
    #[test]
    fn the_widget_is_off_for_new_users_only() {
        let mut fresh = qrs_library::Config::default();
        keep_note_widget(&mut fresh, true);
        assert!(!enabled(&fresh));
        // P54.20 (D342): the first run's config, saved and read at the next start, isn't taken for an old one
        assert_eq!(fresh.get("note_widget"), Some(&serde_json::Value::Bool(false)));
        assert!(!keep_note_widget(&mut fresh, false), "the second start");
        assert!(!enabled(&fresh));
        let mut old = qrs_library::Config::default();
        assert!(keep_note_widget(&mut old, false));
        assert!(enabled(&old));
        assert!(!keep_note_widget(&mut old, false), "once");
        let mut off = qrs_library::Config::default();
        off.set("note_widget", false);
        keep_note_widget(&mut off, false);
        assert!(!enabled(&off));
    }

    /// P57.26 (D734): a new widget, and a reset one, open on NOTE (note, cents, key); a config from before keeps
    /// the view it had (one without the keys opened on NECK, and still does); FAST is in the menu, not on its face.
    #[test]
    fn an_old_config_keeps_its_view() {
        let view = |cfg: &qrs_library::Config| {
            let mut nw = NoteWidget::default();
            nw.read_config(cfg);
            nw.view
        };
        // a new user: NOTE, at the first start and the next
        let mut fresh = qrs_library::Config::default();
        keep_note_widget(&mut fresh, true);
        assert_eq!(view(&fresh), View::Note);
        keep_note_widget(&mut fresh, false);
        assert_eq!(view(&fresh), View::Note);
        // configs from before: as they were, with or without the marker
        let mut old = qrs_library::Config::default();
        keep_note_widget(&mut old, false);
        assert_eq!(view(&old), View::Neck, "no keys: the NECK it always opened on");
        let mut kept = qrs_library::Config::default();
        kept.set("note_widget_kept", true);
        assert_eq!(view(&kept), View::Neck);
        for v in View::ALL {
            let mut c = qrs_library::Config::default();
            c.set("note_widget_kept", true);
            v.write(&mut c);
            keep_note_widget(&mut c, true); // (even taken for a first run)
            assert_eq!(view(&c), v);
        }
        // a reset: NOTE, and nothing left to reset
        let mut all = qrs_library::Config::default();
        View::All.write(&mut all);
        assert!(crate::settings::reset::differs(&all, "widget"));
        crate::settings::reset::reset(&mut all, "widget");
        assert_eq!(view(&all), View::Note);
        assert!(!crate::settings::reset::differs(&all, "widget"));
        // FAST: in the menu, not a control on its face
        let mut nw = NoteWidget {
            fast: Some(true),
            ..Default::default()
        };
        for v in View::ALL {
            nw.view = v;
            let lay = nw.layout();
            assert!(nw.ctls(&lay).iter().all(|c| c.zone != Zone::Fast), "{v:?}");
        }
    }

    /// D403, D405: drawn in every view and stage, no widget text is under 9 points at size 1, and every control is
    /// inside the widget and clear of the others.
    #[test]
    fn no_text_under_nine_points() {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let stages = [
            Stage::Neck,
            Stage::All,
            Stage::Hold(HoldMode::One),
            Stage::Hold(HoldMode::Four),
            Stage::Note,
            Stage::First,
            Stage::Short,
            Stage::Large,
            Stage::Agree,
            Stage::Whole,
        ];
        for stage in stages {
            let mut nw = NoteWidget::default();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(2000.0, 1400.0))),
                ..Default::default()
            };
            let mut lay = None;
            let mut out = ctx.run_ui(input, |ui| {
                let rect = Rect::from_min_size(pos2(1200.0, 100.0), vec2(272.0, 196.0));
                // (u: the preview draws at the text size; the log keeps text in widget points at size 1)
                let k = if stage == Stage::Large { 1.25 } else { 1.0 };
                TEXT_LOG.with(|l| l.set((k, f32::MAX)));
                nw.preview(ui, rect, stage);
                TEXT_LOG.with(|l| l.set((0.0, l.get().1)));
                lay = Some(nw.layout());
            });
            out.textures_delta.clear();
            let smallest = TEXT_LOG.with(|l| l.get().1);
            assert!(
                smallest >= TEXT_MIN - 1e-3,
                "{stage:?}: text at {smallest} points"
            );
            let lay = lay.unwrap();
            let ctls = nw.ctls(&lay);
            let whole = Rect::from_min_size(Pos2::ZERO, vec2(lay.w, lay.h));
            for (i, a) in ctls.iter().enumerate() {
                assert!(whole.contains_rect(a.rect), "{stage:?}: {:?} outside", a.zone);
                for b in &ctls[i + 1..] {
                    let both_boards = matches!(a.zone, Zone::Board(..)) || matches!(b.zone, Zone::Board(..));
                    let cross = a.rect.intersect(b.rect);
                    assert!(
                        both_boards || cross.width() <= 0.01 || cross.height() <= 0.01,
                        "{stage:?}: {:?} over {:?}",
                        a.zone,
                        b.zone
                    );
                }
            }
        }
    }
}
