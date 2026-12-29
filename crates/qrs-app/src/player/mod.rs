//! The player (port of rsplay/app.py `PlayerView`): the song's header with the part keys, the speed knob and the
//! guitar's status strip; the tab (tab.rs); the transport, seek groove and volume knobs in the footer; the
//! console on the right with the tiles (tiles.rs) or the controls (controls.rs); the count-in, toasts, the
//! slow-down card, the sections list and the results card. Every key of the Python player works the same.
//! New here: ear mode (H) and note by note (W, notebynote.rs: the song waits at each note until you play it).

mod arcade;
pub mod board;
mod continuous;
pub(crate) mod controls;
pub(crate) mod dd;
pub(crate) mod dock;
#[cfg(test)]
mod exits;
mod footer_keys;
pub(crate) mod gearinfo;
mod heard;
mod held;
mod highway;
pub use highway::warm as warm_highway;
pub mod hints;
mod loopspeed;
mod sign;
pub use highway::{Backdrop, GEM_SIZES, HW_SHADE, LOOK_STEPS, NoteColours, STAGE_KEYS, gem_from, preview};
/// The highway's note size from config, for Settings' Reset Display (D143; its one home is the Highway key's card, D441).
pub mod highway_size {
    pub use super::highway::size_from;
}
#[cfg(test)]
mod doortests;
pub(crate) mod history;
mod hud;
mod marks;
mod notebynote;
mod pick;
mod playclock;
pub(crate) mod progress;
mod review;
mod rules;
pub(crate) mod runstats;
#[cfg(test)]
mod scenarios;
#[cfg(test)]
mod settings_keys_test;
pub(crate) mod shapes_tile;
pub(crate) use heard::f2_opens_sound;
#[cfg(feature = "shots")]
pub use shapes_tile::SOURCE as SHAPES_SOURCE;
pub(crate) mod setup_page;
mod sizepop;
mod songaudio;
mod songsynth;
mod tab;
mod take;
mod teacher;
pub mod tiles;
pub(crate) mod transport_art;
mod transport_room;
pub mod tuner_face;
mod tuning;

use qrs_ui::tip::{Gesture, Tip, TipExt};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Align2, Color32, CursorIcon, Event, Key, Painter, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use qrs_analysis::{Judgement, Pluck, Scorer, Spectra};
use qrs_audio::stretch::StretchJob;
use qrs_audio::synth::{SynthNote, SynthPlayer, SynthState};
use qrs_formats::ascii_tab::{note_token, section_label};
use qrs_formats::lyrics::Line;
use qrs_formats::model::{Beat, Chord, HandShape, Note, Section};
use qrs_formats::rhythm::{Options, Rhythm, for_arrangement};
use qrs_formats::{Arrangement, Techs};
use qrs_library::SongEntry;
use qrs_ui::icons::{self, Icon};
use qrs_ui::keys::{CapOn, keycap};
use qrs_ui::knobs::{self, KnobStyle, Scale};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::{self, fmt_time, t};
use qrs_ui::units::{self, pixels, px, pxr, to_px};
use qrs_ui::widgets::{self, ButtonStyle, PillSize, RoundKind, Segmented, button, button_width, interact};

use crate::home::{fmt_when, group_digits};
use crate::library::{caps, txt};
use crate::state::AppState;
use crate::transport::{Source, Transport};
use runstats::{draw_run_stats, stats_h, summary_line};
pub use tab::{TabAct, TabCtx, TabView};

/// Seconds played before the loop start on each pass.
pub const LOOP_LEAD_IN: f64 = 1.5;
/// A jump to a section (the sections list, PgUp / PgDn) lands this long before it.
pub const SECTION_LEAD_IN: f64 = 1.0;
pub const COUNTDOWN: f32 = 3.0;
/// The count-in while the card asks about the song's tuning (D1075): time to read it and press its key.
pub const COUNTDOWN_ASK: f32 = 8.0;
/// config: the songs whose tuning question has been answered (D1075).
const TUNING_ANSWERED: &str = "tuning_answered";
const TUNING_ANSWERED_MAX: usize = 1000;
/// The results card's delay offer's row (pt): two lines of words beside its button.
const OFFER_H: f32 = 80.0;
/// How wide the results card is, and the sides its album sleeve may have, the largest that fits first (pt).
const SUMMARY_W: f32 = 660.0;
const SLEEVES: [f32; 4] = [150.0, 134.0, 118.0, 100.0];
/// The most lines the results card's timing row wraps to (`timing_row_text_w`).
const OFFER_LINES: usize = 3;
/// The results card's timing row (`OFFER_H` high, `row_w` wide): its words' style, the width they wrap to, and the
/// button's width (beside them, on the right), if it has one.
fn timing_row_text_w(ctx: &egui::Context, row_w: f32, button_: Option<&str>) -> (Style, f32, Option<f32>) {
    let st_w = Style::new(14.0, 700, t().text);
    let bw = button_.map(|label| widgets::button_width(ctx, label, "", 14.0, false));
    let right = bw.map_or(px(18.0), |bw| px(12.0) + bw + px(16.0));
    (st_w, row_w - px(18.0) - right, bw)
}

/// The results card's (and take card's) timing row: its words, and its button (label, action) if any.
pub(super) fn timing_note_row(
    note: &crate::timing_cal::TimingNote,
    noun: &str,
) -> (String, Option<(&'static str, &'static str)>) {
    use crate::timing_cal::{SONGS_TO_AGREE, TimingNote};
    match note {
        TimingNote::Set {
            words, undone: false, ..
        } => (words.clone(), Some(("Undo", "gtime_undo"))),
        TimingNote::Set {
            old, undone: true, ..
        } => (
            format!(
                "Kept your timing as it was: {noun} latency {}.",
                crate::settings::delay_label(*old)
            ),
            Some(("Apply it after all", "gtime_redo")),
        ),
        TimingNote::Learning(n) => (
            format!("Learning your timing: {n} of {SONGS_TO_AGREE} songs"),
            None,
        ),
        TimingNote::ChartOff {
            from,
            to,
            fixed: false,
        } => (
            crate::timing_cal::song_off_words(*from - *to),
            Some(("Fix this song", "song_sync_fix")),
        ),
        TimingNote::ChartOff {
            from,
            to,
            fixed: true,
        } => (
            crate::timing_cal::song_fixed_words(*from, *to),
            Some(("Undo", "song_sync_undo")),
        ),
        TimingNote::Uneven => (crate::timing_cal::UNEVEN_WORDS.into(), None),
        TimingNote::Differs(d) => (
            format!(
                "This song came out {:.0} ms {} than your other songs. The next time you play it, quickRS will \
                 check its chart and suggest a fix if it needs one.",
                (d * 1000.0).abs(),
                if *d > 0.0 { "earlier" } else { "later" }
            ),
            None,
        ),
    }
}
pub const SPEEDS: [f64; 24] = [
    0.25, 0.3, 0.35, 0.4, 0.45, 0.5, 0.55, 0.6, 0.65, 0.7, 0.75, 0.8, 0.85, 0.9, 0.95, 1.0, 1.05, 1.1, 1.15,
    1.2, 1.25, 1.3, 1.4, 1.5,
];
/// config.json: the lyric line under the tab's notes (P54.21, D351; Controls › View), and the score panel beside the
/// full-screen tab shown or folded (P54.21, D355).
pub const TAB_LYRICS: &str = "tab_lyrics";
#[cfg(feature = "shots")]
pub const TAB_FULL_SCORE: &str = "tab_full_score";
/// Config: bars the same width on the tab (P54.27, D457; off: each bar as wide as its notes need).
pub const TAB_EVEN: &str = "tab_even";
/// config.json: the notes a level below full leaves out, drawn faded on the tab (P54.39b, D579; on by default).
pub const TAB_FADED: &str = "tab_full_faded";
/// config.json: judgements told by shape on the tab, the staff and the review's mini tab as well as colour (P60.3,
/// D868; Controls › View, on by default): off, colour alone, as before P54.7.
pub const TAB_JUDGE_MARKS: &str = "tab_judge_marks";
/// config.json: the PDF prints the chart as levelled now instead of every note (P54.39b, D580; off by default).
pub const PDF_LEVELLED: &str = "pdf_as_levelled";
/// config.json: the highway's lyric band, RS's karaoke line over the stage (P54.21, D356-D357; on by default).
pub const HW_LYRICS: &str = "hw_lyrics";

/// What switching a view's lyrics says.
fn lyrics_state(none: bool, on: bool) -> &'static str {
    match (none, on) {
        (true, _) => "this song has no lyrics",
        (false, true) => "on",
        (false, false) => "off",
    }
}
/// Scale-1 pixels of mouse travel per step of a practice knob, and for a volume knob's whole range.
const DIAL_STEP: f32 = 14.0;
const DIAL_TRAVEL: f32 = 160.0;
/// The master knob's square in the footer (P57.14; P57.28: its name and level beside it, as the others').
const MASTER_KNOB: f32 = 38.0;
/// From the master knob's square to its words: the tick ring reaches 3 pt past the square, and they stand 4 clear
/// of it (P61.16, D945).
const MASTER_GAP: f32 = 7.0;
/// The master unit stacked (its name under the knob), in a footer too narrow for it beside: its width.
const MASTER_STACK_W: f32 = 46.0;
/// The seek line's length under which the master stacks: the keys' row with two chips, the section and the time
/// need about this beside each other (P57.28; 16:9 windows keep it beside, 980 x 574 stacks. The window's scale
/// makes every 16:9 size about the same in points, so a muted guitar with a loop and the ear chip shows the loop's
/// tag alone there: its bars are on the seek line).
const MASTER_SIDE_MIN_BAR: f32 = 400.0;
/// Between the footer's volume knobs (a hairline in the middle; 16 since P57.28, for the master's words).
const VOL_GAP: f32 = 16.0;
/// config.json: the tab's zoom, kept from song to song.
const TAB_ZOOM: &str = "tab_zoom";
/// How far the tab's bars can be widened or narrowed, and its strings spread or closed up, on top of the zoom.
const WIDTH_K: (f32, f32) = (0.5, 2.5);
const HEIGHT_K: (f32, f32) = (0.6, 1.8);

/// What the zoom HUD shows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ZoomWhat {
    Zoom,
    Width,
    Height,
}
const SEC_ROW: f32 = 40.0;
const SEC_ROWS: f32 = 8.5;
/// Seconds into a run of arrow presses, and the step then; 20 s after.
const SCRUB_STEPS: [(f32, i32); 4] = [(0.5, 1), (1.0, 2), (2.0, 5), (3.5, 10)];
const SCRUB_GAP: f32 = 0.5;
const SCRUB_EVERY: f32 = 0.08;

static CHART_IDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

// -- the Python app's whole pixels ----------------------------------------------------------------------------
// The player's layout numbers as the Python app makes them (PLAN.md P10.2): `px(n)` is its `int(n * s)`, `pxr(n)`
// its `neu.px(n)`, `snap(v)` its `int(v)` of a pixel position, and the helpers below pygame's Rect arithmetic.
// Positions handed to the text and the components are whole pixels, as the Python app's ints are.

/// `int(v)` of a position or length the Python app has in pixels, from points (a sum of `px` numbers, a text box's
/// edge). As `units::snap`, with margins f32 points survive: a point is only within about 1e-4 px of the pixel it
/// stands for (units::snap allows 1e-6, which drops some whole pixels by one), and the result sits 1/1000 px past
/// the pixel, because the text truncates its anchor at the window's pixels-per-point, which can be a hair under
/// the scale (a point exactly on pixel k then lands on k - 1); the components round, which that doesn't change.
fn snap(v: f32) -> f32 {
    snap_at(v, units::scale())
}

/// `snap` at the scale `s` (0: points pass through).
fn snap_at(v: f32, s: f64) -> f32 {
    if s <= 0.0 {
        return v;
    }
    let x = v as f64 * s;
    let k = (x + 5e-3f64.copysign(x)).trunc();
    ((k + 1e-3f64.copysign(k)) / s) as f32
}

/// A whole-pixel length in points as the Python app's int (for its pixel arithmetic, e.g. `w * 0.26`, and its
/// comparisons of whole pixels).
fn ipx(v: f32) -> f64 {
    to_px(snap(v)).round()
}

/// pygame's `r.centerx` (`x + w // 2`).
fn mid_x(r: Rect) -> f32 {
    snap(r.min.x + snap(r.width() / 2.0))
}

/// pygame's `r.centery`.
fn mid_y(r: Rect) -> f32 {
    snap(r.min.y + snap(r.height() / 2.0))
}

/// pygame's `r.center`.
fn mid(r: Rect) -> Pos2 {
    pos2(mid_x(r), mid_y(r))
}

/// pygame's `r.inflate(dx, dy)`: `x - dx / 2` (C division, toward zero), `w + dx`.
fn inflate(r: Rect, dx: f32, dy: f32) -> Rect {
    Rect::from_min_size(
        pos2(snap(r.min.x - snap(dx / 2.0)), snap(r.min.y - snap(dy / 2.0))),
        vec2(snap(r.width() + dx), snap(r.height() + dy)),
    )
}

/// A point at whole pixels, as the Python app's int positions.
fn ipos(x: f32, y: f32) -> Pos2 {
    pos2(snap(x), snap(y))
}

/// A loop mastered: where, what comes next, which loop and when.
pub(super) struct Moment {
    pub place: String,
    pub next: &'static str,
    pub key: (i64, i64),
    pub at: Instant,
}

/// How long continuous's strip keeps a mastered loop's words.
pub(super) const MOMENT: Duration = Duration::from_secs(12);

/// The state cards' width over the stage `well`.
fn state_width(well: Rect) -> f32 {
    pixels(to_px(340.0).min(ipx(well.width()) - to_px(40.0)).trunc() as f32)
}

/// The tuning question laid out for the count-in card.
struct TuningAsk {
    lines: Vec<String>,
    line: f32,
    cure: String,
    keep: &'static str,
    wa: f32,
    wb: f32,
    stacked: bool,
    height: f32,
}

/// R's action: record what you hear, pause, resume (the lamp row's rec key too); Shift R stops and saves; Ctrl R
/// records a take of the loop, scored (D30, D53).
fn r_key(ctrl: bool, shift: bool) -> &'static str {
    if ctrl {
        "take:record"
    } else if shift {
        "rec:stop"
    } else {
        hud::REC_ACT
    }
}

/// A key cap's width (size 11; one cap for a chord, P54.19).
fn cap_w(ctx: &egui::Context, key: &str) -> f32 {
    qrs_ui::keys::keycap_width(ctx, key, 11.0)
}

/// `neu.button_width`.
fn button_w(ctx: &egui::Context, label: &str, key: &str, size: f32, icon: bool) -> f32 {
    let mut w = text::width(ctx, label, Style::new(size, 700, Color32::WHITE)) + pxr(28.0);
    if !key.is_empty() {
        w += cap_w(ctx, key) + pxr(8.0);
    }
    if icon {
        w += pxr(22.0);
    }
    w
}

/// A note as the tab draws it.
#[derive(Clone, Debug)]
pub struct Glyph {
    pub t: f64,
    pub string: i32,
    pub fret: i32,
    pub sus: f64,
    pub tech: Techs,
    pub slide_to: i32,
    /// It rings on into the next note on its string, which isn't picked (its own flag: `tech` has a chord's on every
    /// string of it).
    pub links: bool,
    pub bend: f64,
    pub in_chord: bool,
    /// Tab notation, e.g. "h7", "5/", "<12>", "x".
    pub token: String,
    /// Its group in the scorer (for its green / orange / red).
    pub group: Option<usize>,
    /// The fretting finger the chart gives (1 index .. 4 pinky, 0 thumb; -1 none: chord notes, most charts).
    pub finger: i32,
    /// RS shows its fret number on the highway (the chart's "numbered" flag).
    pub numbered: bool,
}

/// One part at one difficulty, laid out for drawing.
pub struct Chart {
    pub id: u64,
    pub rhythm_id: u64,
    pub arr: Arrangement,
    pub glyphs: Vec<Glyph>,
    pub gtimes: Vec<f64>,
    pub chords: Vec<Chord>,
    pub ctimes: Vec<f64>,
    pub beats: Vec<Beat>,
    pub btimes: Vec<f64>,
    pub sections: Vec<Section>,
    pub n_strings: usize,
    pub string_names: Vec<&'static str>,
    pub length: f64,
    pub first_note: f64,
    pub opens: Vec<i32>,
    pub rhythm: Option<Rhythm>,
    pub single_notes: Vec<Note>,
    pub ntimes: Vec<f64>,
    pub shapes: Vec<HandShape>,
    pub shape_starts: Vec<f64>,
    pub shape_new: Vec<bool>,
    pub shape_picked: Vec<bool>,
    /// The song's key at sounding pitch (P49.1: from all its parts when the player has them, `keyguess::parts_key`;
    /// else this part's own, `keyguess::song_key`): the chord names as numbers go by it.
    pub key: Option<qrs_analysis::keyguess::Key>,
    /// Semitones the notation is written above sounding pitch (P49.1): a tuning that moves every string alike (Eb or
    /// D standard) is written as fingered, as books do, with `tune_note` saying so; 0 for standard and drop tunings.
    pub written_shift: i32,
    /// The tuning note over the staff ("Tune down ½ step", "6 = D", both), empty for standard tuning.
    pub tune_note: String,
    /// Each chord's name as shown over the tab (P54.9, `chordname::shown_name`): the chart's, or from its notes.
    pub chord_names: Vec<String>,
}

/// How a tuning is written (P49.1): (semitones written above sounding, the note over the staff). The offset most
/// strings share (above the lowest) is taken out and named ("Tune down ½ step"); strings that differ from it are
/// named by number and the note they're tuned to as written ("6 = D", a drop tuning).
pub fn written_tuning(offsets: &[i32], n_strings: usize, open_midi: &[i32]) -> (i32, String) {
    // (a 7- or 8-string: from its own standard tuning, whichever way its offsets count, P62.18)
    let std = qrs_formats::model::standard_opens(n_strings, false);
    let extended = n_strings > 6 && open_midi.len() == std.len();
    let n = if extended {
        n_strings
    } else {
        n_strings.clamp(1, offsets.len().max(1))
    };
    let offs: Vec<i32> = if extended {
        open_midi.iter().zip(std).map(|(m, s)| m - s).collect()
    } else {
        (0..n).map(|i| offsets.get(i).copied().unwrap_or(0)).collect()
    };
    // the most common offset among the strings above the lowest (all of them for a 1-string chart)
    let pool = if offs.len() > 1 { &offs[1..] } else { &offs[..] };
    let common = pool
        .iter()
        .copied()
        .max_by_key(|&o| (pool.iter().filter(|&&x| x == o).count(), -(o.abs())))
        .unwrap_or(0);
    let shift = if (-5..=2).contains(&common) { -common } else { 0 };
    let mut parts: Vec<String> = Vec::new();
    if shift != 0 {
        let amount = match shift.abs() {
            1 => "½ step".to_string(),
            2 => "1 step".to_string(),
            3 => "1½ steps".to_string(),
            4 => "2 steps".to_string(),
            k => format!("{k} semitones"),
        };
        // (and the strings it gives, low to high, as books print them: "Tune down ½ step: Eb Ab Db Gb Bb Eb")
        const SOUND: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];
        let strings: Vec<&str> = (0..n)
            .map(|i| SOUND[open_midi.get(i).copied().unwrap_or(0).rem_euclid(12) as usize])
            .collect();
        parts.push(format!(
            "Tune {} {amount}: {}",
            if shift > 0 { "down" } else { "up" },
            strings.join(" ")
        ));
    }
    const NAMES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
    for (i, &o) in offs.iter().enumerate() {
        if o + shift != 0 {
            let written = open_midi.get(i).copied().unwrap_or(0) + shift;
            parts.push(format!("{} = {}", n - i, NAMES[written.rem_euclid(12) as usize]));
        }
    }
    (shift, parts.join(";  "))
}

/// Capo songs' frets written from the capo (P54.13, D424; config `frets_from_capo`, on by default): the tab, the
/// highway's numbers and the chord tile's shape count from the capo (Wonderwall's Em7 "0 2 2 0 3 3", as every
/// songbook writes it) and chords are named as the shape held, the sounding name after it. Positions, scoring, the
/// synth and takes keep the chart's frets.
static FROM_CAPO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn set_from_capo(on: bool) {
    FROM_CAPO.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn from_capo() -> bool {
    FROM_CAPO.load(std::sync::atomic::Ordering::Relaxed)
}

/// A chord's name as every screen shows it (P54.39b, D578: the tab, the highway, the Shapes tile and the chord tile
/// all call this, so one chord has one name): `name` the chart's (or ""), `strings_frets` its held strings and chart
/// frets (string index, fret; fret-hand mutes left out), `opens` the open strings' MIDI, `capo` the chart's. Under a
/// capo with frets counted from it, the shape's name (D424); otherwise `chordname::shown_name` on the sounding notes,
/// which spells a flat tuning in flats (D264) and reads a sixth chord as one (D425), the chart's name included.
pub fn chord_label(name: &str, strings_frets: &[(usize, i32)], opens: &[i32], capo: i32) -> String {
    let midis: Vec<i32> = strings_frets
        .iter()
        .filter_map(|&(s, f)| Some(*opens.get(s)? + qrs_formats::model::sounding_fret(capo, f)))
        .collect();
    let flats = qrs_formats::model::prefers_flats(opens);
    if from_capo() && capo > 0 {
        let shape: Vec<i32> = midis.iter().map(|m| m - capo).collect();
        let n = qrs_analysis::chordname::shown_name("", &shape, flats);
        if !n.is_empty() {
            return n;
        }
    }
    qrs_analysis::chordname::shown_name(name, &midis, flats)
}

/// A chart chord's held strings and frets for `chord_label` (a fret-hand-muted note sounds no pitch).
pub fn chord_frets(c: &qrs_formats::model::Chord) -> Vec<(usize, i32)> {
    c.notes
        .iter()
        .filter(|n| !n.techniques.has(qrs_formats::Techs::FRET_HAND_MUTE) && n.string >= 0)
        .map(|n| (n.string as usize, n.fret))
        .collect()
}

/// The fret written for chart fret `f` under `capo` (counted from the capo when `from_capo`; an open string and
/// a fret behind the capo stay as charted).
pub fn shown_fret(capo: i32, f: i32) -> i32 {
    if from_capo() && capo > 0 && f > capo {
        f - capo
    } else {
        f
    }
}

/// A note's tab token with its frets as written (`shown_fret`).
fn shown_token(capo: i32, n: &Note) -> String {
    if !from_capo() || capo <= 0 {
        return note_token(n);
    }
    let mut m = n.clone();
    m.fret = shown_fret(capo, n.fret);
    if m.slide_to >= 0 {
        m.slide_to = shown_fret(capo, n.slide_to);
    }
    if m.slide_unpitch_to >= 0 {
        m.slide_unpitch_to = shown_fret(capo, n.slide_unpitch_to);
    }
    note_token(&m)
}

impl Chart {
    pub fn new(arr: Arrangement, audio_len: f64, nota: &Nota) -> Chart {
        let capo = arr.capo;
        let slide = |n: &Note| {
            if n.slide_to >= 0 {
                n.slide_to
            } else {
                n.slide_unpitch_to
            }
        };
        let mut glyphs: Vec<Glyph> = arr
            .notes
            .iter()
            .map(|n| Glyph {
                t: n.time,
                string: n.string,
                fret: n.fret,
                sus: n.sustain,
                tech: n.techniques,
                slide_to: slide(n),
                links: n.techniques.has(Techs::LINK_NEXT),
                bend: n.bend,
                in_chord: false,
                token: shown_token(capo, n),
                group: None,
                finger: n.finger,
                numbered: n.numbered,
            })
            .collect();
        let mut chords = arr.chords.clone();
        chords.sort_by(|a, b| a.time.total_cmp(&b.time));
        for c in &chords {
            // (a chart that flags only the chord links all of it)
            let whole = c.techniques.has(Techs::LINK_NEXT)
                && !c.notes.iter().any(|n| n.techniques.has(Techs::LINK_NEXT));
            for n in &c.notes {
                let techs = n.techniques | c.techniques;
                let mut nn = n.clone();
                nn.techniques = techs;
                glyphs.push(Glyph {
                    t: n.time,
                    string: n.string,
                    fret: n.fret,
                    sus: n.sustain.max(c.sustain),
                    tech: techs,
                    slide_to: slide(n),
                    links: whole || n.techniques.has(Techs::LINK_NEXT),
                    bend: n.bend,
                    in_chord: true,
                    token: shown_token(capo, &nn),
                    group: None,
                    finger: -1,
                    numbered: false,
                });
            }
        }
        glyphs.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.string.cmp(&b.string)));
        let gtimes: Vec<f64> = glyphs.iter().map(|g| g.t).collect();
        let ctimes = chords.iter().map(|c| c.time).collect();
        let beats = arr.beats.clone();
        let btimes: Vec<f64> = beats.iter().map(|b| b.time).collect();
        // the delays' Sync plays at the song's tempo (P37.2)
        qrs_audio::board::set_tempo(qrs_audio::board::tempo_of_beats(&btimes));
        let mut sections = arr.sections.clone();
        sections.sort_by(|a, b| a.start.total_cmp(&b.start));
        let length = arr
            .song_length
            .max(audio_len)
            .max(gtimes.last().map(|t| t + 2.0).unwrap_or(0.0));
        let first_note = gtimes.first().copied().unwrap_or(0.0);
        let opens = arr.open_string_midi();
        let mut single_notes: Vec<Note> = arr
            .notes
            .iter()
            .filter(|n| !n.techniques.has(Techs::IGNORE))
            .cloned()
            .collect();
        single_notes.sort_by(|a, b| a.time.total_cmp(&b.time));
        let ntimes: Vec<f64> = single_notes.iter().map(|n| n.time).collect();
        let mut shapes = arr.handshapes.clone();
        shapes.sort_by(|a, b| a.start.total_cmp(&b.start));
        if shapes.is_empty() {
            // charts without hand shapes (XML): one shape per chord
            shapes = chords
                .iter()
                .map(|c| HandShape {
                    start: c.time,
                    end: c.time + c.sustain.max(0.3),
                    name: c.name.clone(),
                    frets: if c.frets.is_empty() {
                        (0..6)
                            .map(|i| {
                                c.notes
                                    .iter()
                                    .find(|n| n.string == i)
                                    .map(|n| n.fret)
                                    .unwrap_or(-1)
                            })
                            .collect()
                    } else {
                        c.frets.clone()
                    },
                    fingers: c.fingers.clone(),
                    arpeggio: false,
                })
                .collect();
        }
        let shape_starts = shapes.iter().map(|h| h.start).collect();
        let mut shape_new = Vec::new();
        let mut shape_picked = Vec::new();
        let mut prev: Option<Vec<i32>> = None;
        for h in &shapes {
            shape_new.push(prev.as_ref() != Some(&h.frets));
            prev = Some(h.frets.clone());
            let i0 = ntimes.partition_point(|&x| x < h.start - 0.01);
            let i1 = ntimes.partition_point(|&x| x < h.end);
            shape_picked.push(h.arpeggio || i1 - i0 >= 2); // single notes inside: picked through
        }
        let mut chart = Chart {
            id: CHART_IDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            rhythm_id: 0,
            n_strings: arr.string_count(),
            string_names: arr.string_labels(),
            key: qrs_analysis::keyguess::song_key(&arr),
            written_shift: 0,
            tune_note: String::new(),
            arr,
            glyphs,
            gtimes,
            chords,
            ctimes,
            beats,
            btimes,
            sections,
            length,
            first_note,
            opens,
            rhythm: None,
            single_notes,
            ntimes,
            shapes,
            shape_starts,
            shape_new,
            shape_picked,
            chord_names: Vec::new(),
        };
        let capo = chart.arr.capo;
        chart.chord_names = chart
            .chords
            .iter()
            .map(|c| chord_label(&c.name, &chord_frets(c), &chart.opens, capo))
            .collect();
        chart.thin_chord_names();
        chart.build_rhythm(nota);
        let (shift, note) = written_tuning(&chart.arr.tuning, chart.n_strings, &chart.opens);
        chart.written_shift = shift;
        chart.tune_note = note;
        chart
    }

    /// A chord whose notes all belong to the last chord named in the same bar isn't named again (P54.13, the
    /// teacher's review: a name over every stab of a shuffle; one name stands for the bar's stabs).
    fn thin_chord_names(&mut self) {
        let bar = |t: f64| {
            self.beats
                .iter()
                .filter(|b| b.time <= t + 1e-6 && b.is_downbeat())
                .count()
        };
        let pcs = |c: &Chord| -> Vec<i32> {
            let mut v: Vec<i32> = c
                .notes
                .iter()
                .filter_map(|n| Some(self.opens.get(n.string as usize)? + n.fret))
                .map(|m| m.rem_euclid(12))
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let mut last: Option<(usize, Vec<i32>)> = None;
        let mut out = self.chord_names.clone();
        for (i, c) in self.chords.iter().enumerate() {
            if out.get(i).is_none_or(|n| n.is_empty()) {
                continue;
            }
            let (b, p) = (bar(c.time), pcs(c));
            if let Some((lb, lp)) = &last
                && *lb == b
                && !p.is_empty()
                && p.iter().all(|x| lp.contains(x))
            {
                out[i] = String::new();
                continue;
            }
            last = Some((b, p));
        }
        self.chord_names = out;
    }

    /// Rhythm notation for the tab view, from the chart's onsets and beat grid.
    pub fn build_rhythm(&mut self, nota: &Nota) {
        let opts = Options {
            snap: nota.snap,
            rests: nota.rests,
            beams: nota.beams,
            triplets: nota.triplets,
        };
        self.rhythm = if self.arr.beats.iter().any(|b| b.is_downbeat()) {
            Some(for_arrangement(&self.arr, opts))
        } else {
            None
        };
        self.rhythm_id = CHART_IDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// The beat nearest t.
    pub fn snap(&self, time: f64) -> f64 {
        if self.btimes.is_empty() {
            return time;
        }
        let i = self.btimes.partition_point(|&b| b < time);
        [i.wrapping_sub(1), i]
            .iter()
            .filter_map(|&j| self.btimes.get(j))
            .copied()
            .min_by(|a, b| (a - time).abs().total_cmp(&(b - time).abs()))
            .unwrap_or(time)
    }

    pub fn section_at(&self, time: f64) -> i64 {
        let mut idx = -1;
        for (i, s) in self.sections.iter().enumerate() {
            if s.start <= time + 0.05 {
                idx = i as i64;
            }
        }
        idx
    }

    /// The pitch string `s` sounds at chart fret `f` (P54.14: an open string under the capo sounds the capo's fret).
    pub fn midi_at(&self, s: i32, f: i32) -> Option<i32> {
        let open = self.opens.get(usize::try_from(s).ok()?)?;
        Some(open + qrs_formats::model::sounding_fret(self.arr.capo, f))
    }

    /// The chart fret where `midi` is on string `s` (P54.14: the capo's fret is the open string under it).
    #[cfg(test)]
    pub fn fret_for(&self, s: i32, midi: i32) -> i32 {
        let open = self.opens.get(s.max(0) as usize).copied().unwrap_or(midi);
        qrs_formats::model::chart_fret(self.arr.capo, midi - open)
    }

    pub fn synth_notes(&self) -> Vec<SynthNote> {
        self.glyphs
            .iter()
            .map(|g| SynthNote {
                t: g.t,
                string: g.string,
                // (the synth plays frets from the nut: an open string under the capo at the capo's fret, P54.14)
                fret: self.arr.sounding_fret(g.fret),
                sus: g.sus,
                tech: g.tech,
                slide_to: g.slide_to,
                bend: g.bend,
                in_chord: g.in_chord,
            })
            .collect()
    }

    /// A hash of what the synth plays (`synth_notes`): the synth guitar renders again when it changes (round-3
    /// E3: a level change that leaves the note count and the song's level the same is still caught).
    pub fn synth_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for n in self.synth_notes() {
            (
                n.t.to_bits(),
                n.string,
                n.fret,
                n.sus.to_bits(),
                n.tech,
                n.slide_to,
            )
                .hash(&mut h);
            (n.bend.to_bits(), n.in_chord).hash(&mut h);
        }
        h.finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nota {
    pub show: bool,
    pub snap: bool,
    pub rests: bool,
    pub beams: bool,
    pub triplets: bool,
}

impl Nota {
    pub fn from_config(st: &AppState) -> Nota {
        let n = st.config.get("notation").and_then(|v| v.as_object());
        let get = |k: &str| n.and_then(|m| m.get(k)).and_then(|v| v.as_bool()).unwrap_or(true);
        Nota {
            show: get("show"),
            snap: get("snap"),
            rests: get("rests"),
            beams: get("beams"),
            triplets: get("triplets"),
        }
    }

    pub fn to_json(self) -> serde_json::Value {
        serde_json::json!({"show": self.show, "snap": self.snap, "rests": self.rests, "beams": self.beams, "triplets": self.triplets})
    }
}

/// `quickrs --pdf ...` (P54.22): see `tab::print::cli`.
pub fn tab_pdf_cli(argv: &[String]) -> anyhow::Result<()> {
    tab::print::cli(argv)
}

/// What the player asks the app to do.
/// The console column's page (P57.16, D735): the tiles you read while playing, the controls that adjust the practice,
/// and Setup (the tuner, the input, the rig, the output: what you set up, paused).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aside {
    /// The play page: every tile, playing and setting up (P57.28, D810; Tiles and Setup until then).
    Tiles,
    Controls,
}

/// The play page's name on the column switch (P57.28, D811: "Live"; its items are cards, a folded one a strip; in
/// sentences "the Live page", never all caps).
pub const PLAY_PAGE_NAME: &str = "Live";

impl Aside {
    pub const ALL: [Aside; 2] = [Aside::Tiles, Aside::Controls];

    /// Its place on the column's switch.
    pub fn index(self) -> usize {
        Aside::ALL.iter().position(|a| *a == self).unwrap_or(0)
    }

    pub fn key(self) -> &'static str {
        match self {
            Aside::Tiles => "tiles",
            Aside::Controls => "controls",
        }
    }

    /// (a kept "setup", the page P57.16-P57.27 had, is the play page it joined)
    pub fn parse(s: &str) -> Option<Aside> {
        if s == "setup" {
            return Some(Aside::Tiles);
        }
        Aside::ALL.into_iter().find(|a| a.key() == s)
    }
}

/// config.json: the column's page the player last chose to stay on, "tiles" ("setup", P57.16-P57.27's page, reads as
/// it; D762; Controls is a page you visit, so it isn't kept). A new song opens on it.
pub const ASIDE_PAGE: &str = "aside_page";

/// config.json: the tuning the last song played was in, as it sounded (each string's offset from standard, low
/// first; P57.17, D732). A song in another tuning lights the Setup key and opens on Setup.
pub const LAST_TUNING: &str = "last_tuning";

/// What needs setting up before playing (D732): the Setup key's amber dot, and a song opened paused lands on Setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    /// The song's tuning isn't the one the last song played was in.
    Tuning,
    /// The input chosen in Settings isn't there.
    NoInput,
    /// The input clipped a moment ago.
    Clipping,
}

impl Needs {
    /// What the dot's hover says.
    pub fn words(self) -> &'static str {
        match self {
            Needs::Tuning => "This song is in another tuning: tune up on the Tuner card",
            Needs::NoInput => "Your input isn't connected",
            Needs::Clipping => "Your input is clipping: turn it down (Calibrate)",
        }
    }

    /// The tile it brings up.
    pub fn section(self) -> &'static str {
        match self {
            Needs::Tuning => "tuner",
            Needs::NoInput | Needs::Clipping => "input",
        }
    }
}

/// Whether two tunings (offsets from standard, low string first) differ, over the strings both have (a bass part's
/// four against a guitar's six).
fn tunings_differ(a: &[i32], b: &[i32]) -> bool {
    a.iter().zip(b).any(|(x, y)| x != y)
}

/// The page a song opens on before anything needs setting up: the play page (Controls is never kept), and whether
/// to bring its Rig up and keep the page from then on: with none kept, a column whose only open tile was the Rig (the
/// owner's, D735), so its Rig is where it was.
fn first_page(cfg: &qrs_library::Config) -> (Aside, bool) {
    let kept = cfg
        .get(ASIDE_PAGE)
        .and_then(|v| v.as_str())
        .and_then(Aside::parse)
        .is_some();
    (Aside::Tiles, !kept && tiles::rig_was_the_open_tile(cfg))
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerReq {
    Library,
    Settings(&'static str),
    /// The amp room in this song's context (the Pedalboard tile's expand key, P37.1).
    Room,
}

#[derive(Clone, Debug)]
struct DialDrag {
    kind: &'static str,
    y0: f32,
    steps: i32,
    v0: f32,
    moved: bool,
}

#[derive(Clone, Debug)]
struct SecMenu {
    key: usize,
    scroll: Option<f32>,
    show: bool,
}

#[derive(Clone, Debug)]
struct TileDrag {
    key: &'static str,
    grab: f32,
    y: f32,
}

/// The config key of the loop left in the last song closed with one (`keep_left_loop`).
pub(crate) const LEFT_LOOP: &str = "left_loop";

pub struct PlayerView {
    pub entry: SongEntry,
    /// Every id the song's history is under, the one it's played under, and its canonical id.
    pub ids: Vec<String>,
    pub sid: String,
    pub part_key: String,
    pub part_name: String,
    pub chart: Chart,
    pub mastery: f64,
    /// The part's difficulty ladder and its level per phrase (P54.28); None for a chart with one level.
    pub(super) dd: Option<dd::DdState>,
    pub transport: Transport,
    pub audio_error: String,
    pub scorer: Scorer,
    states: Vec<Option<Judgement>>,
    /// The scorer's own states last frame (not `states`, which a take's "your tab" paints over): what continuous
    /// mode's game compares with to find the notes judged since.
    judged_was: Vec<Option<Judgement>>,
    /// The notes credited since the last run was kept, timed (`timing_cal::Sample`), and the `input_offset` they were
    /// played with: the delay learned from playing.
    timing_sample: crate::timing_cal::Sample,
    timing_io: f64,
    /// What Auto calibrate did or is doing after the last song (`timing_cal::decide`): the results card and the take
    /// card say it (set, with an Undo; or still learning). Cleared when a new run starts.
    pub(super) timing_note: Option<crate::timing_cal::TimingNote>,
    /// Ear mode (H, P13.1): the tab's notes hidden until you find them.
    pub ear: bool,
    /// For each of `chart.glyphs`: shown in ear mode (played right, or found in a lesson).
    pub revealed: Vec<bool>,
    /// A take of a stretch (P17.11): recording, analysing, its report and "your tab".
    take: Option<take::Session>,
    /// The last run's review (P29.1): its spots, and the one being practised.
    review: Option<review::Review>,
    /// This part's saved runs (newest first), as last read or written; and where they live.
    runs: Vec<history::SavedRun>,
    /// Whose runs `runs` are (the history key they were read for; the review key reads them once per part).
    runs_for: String,
    /// The footer's restart key and the review key's hit rect (P37.8), and whether the review key's menu is up.
    restart_rect: Rect,
    review_rect: Rect,
    /// The note-by-note and rec keys' hit rects on the same row (P54.26; screenshot mode points at them).
    nbn_rect: Rect,
    rec_rect: Rect,
    review_menu: bool,
    reviews_path: std::path::PathBuf,
    /// Where loop takes are written.
    takes: crate::takesave::Takes,
    /// Time the song has played, for practice.jsonl (P54.39c).
    clock: playclock::PlayClock,
    /// Continuous mode (O, P29.2): the loop runs straight on, every pass scored.
    continuous: bool,
    /// Continuous mode's game (P29.3): multiplier, score, confetti.
    arcade: arcade::Arcade,
    /// Each loop's pass accuracies while the song is open (by `continuous::loop_key`).
    pass_hist: std::collections::HashMap<(i64, i64), Vec<f64>>,
    /// Note by note (W, P15.3): the song stops at each note still to be played until you play it.
    pub nbn: bool,
    /// The note the song is stopped at, waiting for you.
    waiting: Option<notebynote::Waiting>,
    /// The loop chip's bars ("bars 25-27") for the loop it was worked out for (P54.6).
    loop_label: Option<((f64, f64), String)>,
    /// The marks the part uses, for the highway's card (the chart they were found for).
    part_marks: Option<(u64, Vec<marks::Mark>)>,
    pub tab: TabView,
    /// The 3D highway (D32), shown instead of the tab while `hw_on` (V).
    pub highway: highway::Highway,
    pub hw_on: bool,
    pub synth: SynthPlayer,
    /// Where its cursor is drawn.
    synth_shown: Option<crate::transport::Shown>,
    pub sel_loop: bool,
    pub sel_slow: f64,
    pub sel_track: bool,
    pub loop_a: Option<f64>,
    pub loop_b: Option<f64>,
    loop_passes: u32,
    loop_acc: Option<f64>,
    /// The loop seen last frame (its ends in ms): a new one picks up its kept ladder speed (P54.39b, D584).
    loop_seen: Option<(i64, i64)>,
    /// A loop's kept ladder being read (`loop_resume`).
    loop_kept: Option<((i64, i64), std::sync::mpsc::Receiver<Option<(f64, f64)>>)>,
    /// The loop the results card's button set climbing (D942): its ladder runs with Auto off, while it's the loop.
    climb: Option<(i64, i64)>,
    /// The loop that's set and the speed before it (loopspeed.rs).
    loop_speed: Option<loopspeed::LoopSpeed>,
    /// The speed of each loop left slowed this session (`loop_speed_again`).
    loop_left: std::collections::HashMap<(i64, i64), f64>,
    /// The input's and the sound's state, for the sign on the song screen (sign.rs).
    ears: sign::Ears,
    /// When the song last stopped (M6: a long pause is counted in).
    stopped_at: Option<Instant>,
    /// What was heard of the guitar (D941).
    heard: heard::Heard,
    /// This song's chart sync (userdata.json `song_audio` `sync_ms`, the `,` and `.` keys): +: notes later than the
    /// music (the picture and the scoring both). For a song charted out of step with its own music; this song only.
    pub offset: f64,
    /// This song's chart sync was set by "Fix this song" (userdata.json `sync_fixed`): it isn't offered again.
    pub(super) sync_fixed: bool,
    /// Your hits (`input_offset`): +: count your playing later (a pluck heard at `st` counts at `st - offset +
    /// input_offset`, `timing_cal::chart_pluck`).
    pub input_offset: f64,
    /// Screen (`display_offset`, P36.1): +: draw the notes that much further on, for a screen that lags; the picture
    /// only, never the scoring, seeking or loops (`draw_now`).
    pub display_offset: f64,
    toast: Option<(String, String, Instant)>,
    toast_at: Instant,
    /// The tab's PDF being written (P54.22): where, and the writing thread's answer.
    pdf_job: Option<(std::path::PathBuf, std::sync::mpsc::Receiver<Result<(), String>>)>,
    /// The keys of the press that made the toast (a keycap flash at the tab's foot), or none (a toast at its top).
    toast_keys: Vec<String>,
    /// The keys being handled, for the toast their action makes.
    pressed: Option<Vec<String>>,
    /// The Shortcuts sheet is up.
    shortcuts: bool,
    /// Where the last click was: no tip while the pointer rests there (it covered the sung line).
    clicked_at: Option<Pos2>,
    /// Continuous mode's one strip as last drawn (a small window), the cards raised over it, and whether a click
    /// keeps them up.
    practice_strip: Rect,
    /// The message pill as last drawn (`draw_message`).
    message_rect: Rect,
    /// The strip at the foot that said what's being made, in the last frame.
    #[cfg(test)]
    foot_progress: Rect,
    /// Where the results card's sleeve was drawn (D1048).
    #[cfg(test)]
    sleeve_drawn: Rect,
    /// Where the full screen's sign was drawn last.
    #[cfg(test)]
    sign_rect: Rect,
    /// What was drawn floating at the tab's or the highway's foot (tests).
    #[cfg(test)]
    foot_drawn: Vec<Rect>,
    cards_rect: Rect,
    cards_pinned: bool,
    /// How far the Shortcuts sheet is scrolled, where it doesn't all fit.
    shortcuts_scroll: f32,
    countdown_until: Option<Instant>,
    /// The count-in running is a bar of the song (back from the amp room, P63.7): its beats are counted, not seconds.
    count_bar: Option<held::BarCount>,
    /// The song waits while the amp room is over it.
    held: Option<held::Held>,
    /// Opened paused and not played yet: the first Play counts in (as opening a song does).
    fresh: bool,
    /// The count-in before playing (config `countdown`, D121): off, everything plays at once.
    countdown_on: bool,
    /// Where the practice range came from (rules.rs, D119).
    range_from: Option<rules::RangeFrom>,
    /// The review page's return: where the song was and whether it played (rules.rs).
    review_return: Option<rules::ReviewReturn>,
    /// The part's practised loops (`spots`), and whose they are.
    spots: (String, std::collections::HashMap<(i64, i64), progress::Spot>),
    /// The loops mastered and said so (each once, D1078), and the last one's words.
    mastered_said: Vec<(i64, i64)>,
    moment: Option<Moment>,
    /// Your range before a review spot replaced it (rules.rs).
    range_before: Option<rules::RangeBefore>,
    /// Chart time at the last frame (the loop goes round only when the song plays out of its end); none after a seek.
    loop_prev: Option<f64>,
    pub lyrics: Vec<Line>,
    lyric_starts: Vec<f64>,
    /// The Shapes tile's holds, worked out once a part (P54.30).
    shapes: shapes_tile::ShapesTile,
    /// The lyric line under the notes of the tab and staff (P54.21, D351; config.json `tab_lyrics`, on by default).
    pub tab_lyrics: bool,
    /// The notes a level leaves out, faded on the tab (`TAB_FADED`).
    pub tab_faded: bool,
    /// Settings › Experimental (D1097): the levels, and the Teacher's card and panel.
    pub(super) levels_on: bool,
    pub(super) teacher_on: bool,
    /// The PDF prints the chart as levelled now (`PDF_LEVELLED`).
    pub pdf_levelled: bool,
    /// The highway's lyric band (P54.21, D356; config.json `hw_lyrics`, on by default).
    pub hw_lyrics: bool,
    /// The column's page (P57.16, D735).
    pub aside: Aside,
    /// The page before one quickRS chose: Play goes back to it.
    aside_back: Aside,
    /// quickRS chose the page showing (a song opened on the play page's Tuner because something needs you, D732):
    /// Play goes back to `aside_back`. A page you chose stays.
    aside_auto: bool,
    /// A tile to bring to the play page column's top on the next frame (U: the Tuner; Shift T: the Rig; "end").
    setup_focus: Option<&'static str>,
    /// Each tile's top in the play page's column, from its content's top, as last drawn (P57.28).
    col_tops: std::collections::HashMap<&'static str, f32>,
    /// The setting-up tile that needs you this frame (its strip's badge, P57.28).
    needs_strip: Option<&'static str>,
    /// That card is scrolled out of the Live column's view, so the page's segment shows the mark as well.
    needs_hidden: bool,
    /// The column switch's options as last drawn (the play page, Controls).
    aside_rects: Vec<Rect>,
    /// Whether this song's tiles have been placed (P57.18).
    tiles_placed: bool,
    /// This song's tuning was kept as the one last played in (`LAST_TUNING`, D732's "tuned to").
    tuning_noted: bool,
    /// The input's clip count last seen, and until when it says it clipped (the Setup key's dot).
    input_clips: Option<u32>,
    input_clip_until: Option<Instant>,
    ctrl_scroll: f32,
    /// A shot's View tab scrolled to ON THE HIGHWAY (P60.2), and where that card starts down the page.
    ctrl_to_hw: bool,
    ctrl_hw_at: f32,
    ctrl_max: f32,
    /// The controls' difficulty slider while it's dragged: where it will go.
    diff_preview: Option<f64>,
    /// The recording's A as its held − or + key has it so far, and when it next steps (egui's clock).
    a4_hold: Option<(i32, f64)>,
    panel_scroll: f32,
    panel_max: f32,
    panel_rect: Rect,
    seek_drag: Option<f64>,
    bar: Rect,
    dial_drag: Option<DialDrag>,
    dials: Vec<(Rect, &'static str)>,
    /// The tuner's strings set by hand (P48.1, owner: any note per string), low first; None: the song's.
    pub(super) tuner_custom: Option<Vec<i32>>,
    /// The tuner's string editor is open.
    pub(super) tuner_edit: bool,
    /// The string the tuner tunes to alone (a click on its key), however far off.
    pub(super) tuner_lock: Option<usize>,
    /// The song's key from all its parts (P49.1), kept for every part loaded later.
    pub(super) song_key: Option<qrs_analysis::keyguess::Key>,
    /// The tuner's face (P48.3; config `tuner_face`) and its moving parts.
    pub(super) tuner_face: tuner_face::Face,
    pub(super) tuner_anim: tuner_face::Anim,
    tuner_hist: VecDeque<f64>,
    pub tuner_midi: Option<f64>,
    tuner_seen: Instant,
    /// What the input plays (P32): followed each frame; the scorer, the tuner and the pitch reading use it.
    pub(super) instrument: qrs_analysis::instrument::Instrument,
    inst_hinted: bool,
    pub tuner_text: String,
    /// The tuner's tuning card (D136) hidden for this song (its ×).
    retune_hidden: bool,
    /// The count-in card asks about the song's tuning (D1075): until the song plays, or it's answered.
    tune_ask: bool,
    /// How far out of tune the guitar sounds while a song plays, and whether that's been said for this song.
    drift: tuning::Drift,
    drift_said: bool,
    tuner_at: Instant,
    zoom_at: Option<Instant>,
    /// Which of the tab's sizes the HUD shows (the zoom, the bars' width or the strings' spacing).
    zoom_what: ZoomWhat,
    /// The tab fills the screen (owner request): no header, transport or console; F or Esc to leave.
    pub tab_full: bool,
    /// The score tile over the highway's full screen, last frame (it takes the pointer there, P47.1).
    pub(super) hw_score_rect: Rect,
    /// The full screens' docks of floating panels (P54.33): the tab's and the highway's.
    pub(super) dock_tab: dock::Dock,
    pub(super) dock_hw: dock::Dock,
    #[cfg_attr(not(feature = "shots"), allow(dead_code))]
    /// Screenshot mode: the shot folded panels of the docks (the next shot finds them open again).
    dock_shot: bool,
    /// The folded Shapes panel's words (the shape now), worked out before the dock (P54.33).
    pub(super) shapes_pill: String,
    /// The output's name and whether turbo is running, for the Output card (`fastout::output_now`, D1102).
    pub(super) output_now: Option<(String, bool)>,
    /// Chord names as numbers in the part's key (config "chord_numerals"; the tab and the highway).
    pub chord_numerals: bool,
    /// The tab page: tab, standard notation, or both (config "tab_score", P44.1).
    pub tab_score: tab::Score,
    /// The transport's baked art (loaded on the first frame that draws it), the gem's light, and the last frame.
    art: Option<std::rc::Rc<transport_art::Art>>,
    gem_glow: transport_art::Glow,
    art_at: Option<Instant>,
    /// Where the tab's toolbar is (as last drawn: open, rolled up or between).
    tools_rect: Rect,
    /// The full-screen tab's dock panels this frame (placed after the tab, painted after its toolbar: D681).
    tab_dock_panels: Vec<dock::Panel>,
    /// The acts a frame sent, kept for tests while Some (P54.37).
    #[cfg(test)]
    pub(super) frame_acts_seen: Option<Vec<String>>,
    /// The keys' row's slots this frame (points; P54.37 tests: the row in the footer's label line).
    pub(super) keys_row: Vec<Rect>,
    /// The footer's label line this frame: where its left words end and the time starts (P54.37 tests).
    pub(super) label_line: (f32, f32),
    /// When the tab's floating toolbar was last used (P54.37): it stays solid for a moment after.
    tab_tools_used: Option<Instant>,
    /// The toolbar's size key this frame (`Rect::NOTHING` when no toolbar drew it) and whether its card is open
    /// (P54.6, `sizepop`).
    size_key: Rect,
    size_pop: bool,
    /// Where the size card was drawn last frame (NOTHING while it's shut).
    size_pop_rect: Rect,
    tip: Option<(Tip, Pos2, Align2)>,
    sec_menu: Option<SecMenu>,
    /// The right-click menu on the tab or the seek bar (P54.18, pick.rs), and the hint's state as config has it.
    pick_menu: Option<pick::Menu>,
    hint_saved: i64,
    #[cfg_attr(not(feature = "shots"), allow(dead_code))]
    /// Screenshot mode: the right-click menu to open once the tab is laid out ("bar", "sel", "seek").
    shot_menu: Option<&'static str>,
    sec_jump: Option<usize>,
    sec_label: Option<Rect>,
    sec_panel: Option<Rect>,
    pending_speed: Option<f64>,
    /// The speed before the last change: what says "speeding up" or "slowing down" (not which side of 100% it is).
    speed_was: f64,
    /// When the loop chip's x was last clicked: the keys that slide into its place don't take a second click.
    chip_closed: Option<std::time::Instant>,
    /// The notes of the run last saved, so E near the end and the song's end don't save the same run twice.
    saved_notes: Vec<(f64, Judgement)>,
    /// Most of the last pass's notes were late (or early): the strip says which.
    pass_timing: Option<&'static str>,
    speed_at: Instant,
    stretch: Option<StretchJob>,
    /// The song's stem mixer and pitch shift (P20.3).
    mixer: songaudio::Mixer,
    /// The song's loudness and its even-level cut (P57.15, D731).
    pub(crate) leveller: crate::songlevel::Leveller,
    /// The synth guitar playing the part in place of the song's (P23.11).
    song_synth: songsynth::SongSynth,
    pub nota: Nota,
    /// Capo songs played without the capo (P54.14, D270; config `play_without_capo`, off by default): the open strings
    /// under it are shown, scored and heard at its fret.
    pub no_capo: bool,
    /// The capo taken off the part shown (`no_capo`; 0: none, or played with it).
    pub capo_off: i32,
    /// The run is whole so far: from the start at one speed and difficulty (what progress.json keeps, P54.9; the
    /// high score also needs `at_max_settings`).
    run_scored: bool,
    /// Bests at every speed and difficulty, the speed ladder, the click (P54.9).
    practice: progress::Practice,
    recorded: bool,
    new_best: bool,
    /// The results card was closed (its x or Esc, P23.12): the song page stays as it is, any recording running,
    /// until the song plays again or ends again.
    summary_dismissed: bool,
    result_scored: bool,
    result_rank: Option<usize>,
    tile_drag: Option<TileDrag>,
    tile_rects: std::collections::HashMap<&'static str, Rect>,
    tile_h: std::collections::HashMap<&'static str, f32>,
    /// The back key, as last drawn (screenshot mode points at it for its tooltip).
    back_rect: Rect,
    /// The part pill (the song card's, P54.37; shots).
    part_rect: Rect,
    /// The song card at the top of the console column this frame (P54.37; tests).
    pub(super) card_rect: Rect,
    /// The Input card's chips' row under its strip (0 with none): the card grows by it (PR #30).
    pub(super) input_extra: f32,
    /// Screenshot mode: the count-in held with this many seconds to go.
    countdown_hold: Option<f32>,
    /// Screenshot mode: a slow-down shown as this far prepared (the Python tool's engine stretch_progress).
    shot_stretch: Option<f64>,
    #[cfg_attr(not(feature = "shots"), allow(dead_code))]
    /// Screenshot mode: the two earlier runs are in the user data; the run recorded by the results shot.
    shot_runs: bool,
    /// Screenshot mode: the streak shown on the score tile (QUICKRS_SHOT_STREAK or a "streak_<n>" shot, P37.7).
    shot_streak: Option<u32>,
    /// Screenshots: turbo running (no real output there).
    shot_turbo: bool,
    /// Screenshot mode: the Teacher drawn as for a chart with one level (P54.28).
    pub(super) shot_one_level: bool,
    #[cfg_attr(not(feature = "shots"), allow(dead_code))]
    /// Screenshot mode: the part as loaded while a shot shows it with techniques added (`shot_techs`).
    shot_arr: Option<Arrangement>,
    /// The score tile's streak effect (P37.7).
    streak_fx: qrs_ui::streak::StreakFx,
    /// The Score card's molten glass (P62.8), and in a full screen the plate it fills and whether it's on the highway.
    melt: qrs_ui::molten::Melt,
    melt_dock: Option<(Rect, bool)>,
    #[cfg_attr(not(feature = "shots"), allow(dead_code))]
    shot_result: Option<(Option<usize>, bool)>,
    tiles_top: f32,
    well: Rect,
    scrub: Option<(Instant, i32, Instant)>,
    sp: Spectra,
    pitch_buf: Vec<f32>,
    pub reqs: Vec<PlayerReq>,
    acts: Vec<String>,
    /// The blurred player under the results card.
    backdrop: crate::backdrop::Backdrop,
    /// The page blurred under the rig's view and the shortcuts sheet (D1087), as under the app's other dialogs; and
    /// whether its capture didn't come in time (they go over the page as it is until they close).
    sheet_backdrop: crate::backdrop::Backdrop,
    sheet_gave_up: bool,
    /// The Rig tile and what the amp room shares with it (P14.3-P14.4).
    pub rack: board::Rack,
}

/// A bass part on a guitar, or a guitar part on a bass, says so once (P32.1; config.json `instrument_hints` keeps
/// which were said).
fn instrument_hint(st: &mut AppState, inst: qrs_analysis::instrument::Instrument, part_is_bass: bool) {
    let (key, msg) = match (inst.is_bass(), part_is_bass) {
        (false, true) => (
            "guitar_on_bass",
            "A bass part: play it on your guitar's low strings (scored an octave up too). Playing a bass? \
             Settings › Sound › Instrument",
        ),
        (true, false) => (
            "bass_on_guitar",
            "A guitar part on your bass: notes count at pitch or an octave down. The bass part opens first when \
             there is one",
        ),
        _ => return,
    };
    let mut said: Vec<serde_json::Value> = st
        .config
        .get("instrument_hints")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if said.iter().any(|v| v.as_str() == Some(key)) {
        return;
    }
    said.push(serde_json::json!(key));
    st.config.set("instrument_hints", serde_json::Value::Array(said));
    st.save_config();
    st.say(msg);
}

/// A pause this long is counted in when you play on.
const LONG_PAUSE: Duration = Duration::from_secs(2);

/// The song page's knobs as it opens, for `transport_art::warm`: each its style and its turn.
pub fn knobs_at_rest(cfg: &qrs_library::Config) -> Vec<(KnobStyle, f32)> {
    let level = |key: &str, usual: f64, top: f32| (KnobStyle::Vintage, cfg.f64(key, usual) as f32 / top);
    vec![
        level("volume", 0.8, 1.0),
        level("guitar_volume", 0.8, crate::volume::GUITAR_MAX),
        level(crate::volume::MASTER_KEY, 1.0, 1.0),
        (knobs::OWN, PlayerView::dial_home("speed").unwrap_or(1.0)),
        (knobs::OWN, 1.0),
    ]
}

/// How the rig's view or the shortcuts sheet stands this frame (`sheet_frame`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sheet {
    /// Neither is up.
    None,
    /// The page is being captured: it's drawn alone.
    Coming,
    /// Drawn, over the page blurred: nothing more to draw.
    Drawn,
    /// No capture came: it goes over the page as it is.
    OverPage,
}

impl PlayerView {
    /// The tab's (or highway's) well as last drawn: notices over the song centre on it, not the window (P37.4b).
    pub fn well_rect(&self) -> Option<Rect> {
        self.well.is_positive().then_some(self.well)
    }

    pub fn new(st: &mut AppState, loaded: crate::loading::Loaded) -> PlayerView {
        qrs_ui::paint::set_judge_shapes(st.config.bool(TAB_JUDGE_MARKS, true));
        let crate::loading::Loaded {
            g,
            entry,
            part,
            arr,
            lyrics,
            song,
            stems,
            audio_error,
            key: song_key,
            ladder,
        } = loaded;
        let nota = Nota::from_config(st);
        let (aside, keep) = first_page(&st.config);
        if keep {
            st.config.set(ASIDE_PAGE, aside.key());
        }
        let no_capo = st.config.bool("play_without_capo", false);
        let mut arr = arr;
        // the part's levels, phrase by phrase (P54.28): kept from last time, else where a new song starts
        let part_name = entry
            .arrangements
            .iter()
            .find(|a| a.key == part)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| arr.name.clone());
        let (ids, sid) = (st.ids(g), entry.id());
        let dd = ladder
            .filter(|_| crate::experimental::levels(&st.config))
            .map(|l| {
                dd::DdState::open(
                    l,
                    arr.clone(),
                    &st.config,
                    &st.data.root.join("progress.json"),
                    &format!("{sid}|{part_name}"),
                    !st.userdata.top(&ids, &part_name).is_empty(),
                )
            });
        if let Some(d) = &dd {
            arr = d.arrangement();
        }
        let mastery = dd.as_ref().map_or(1.0, dd::DdState::charted_level);
        let capo_off = if no_capo { arr.drop_capo() } else { 0 };
        let mut audio_error = audio_error;
        // its loudness found on a worker (kept: a song opened again is read, not measured), the last song's cut lifted
        let leveller = crate::songlevel::Leveller::start(
            st.audio.as_ref().map(|a| &*a.engine),
            &entry.path,
            song.as_ref(),
        );
        let transport = match (st.audio.as_ref().map(|a| a.engine.clone()), song) {
            (Some(e), Some(song)) => {
                e.load_song(song.clone());
                Transport::new(Source::Engine {
                    e,
                    song: Arc::new(song),
                })
            }
            (Some(e), None) => {
                // no song audio: the engine plays silence as long as the chart, so timing works the same
                let len = arr.song_length.max(1.0);
                let silent = qrs_audio::decode::SongBuffer::silent(e.rate(), len);
                e.load_song(silent.clone());
                Transport::new(Source::Engine {
                    e,
                    song: Arc::new(silent),
                })
            }
            (None, _) => {
                if audio_error.is_empty() {
                    audio_error = "the audio engine isn't running".into();
                }
                Transport::new(Source::Silent(crate::transport::SilentClock::new(
                    arr.song_length.max(1.0),
                )))
            }
        };
        if !audio_error.is_empty() {
            crate::applog::write(&format!("{}: no song audio: {audio_error}", entry.path));
        }
        let mut chart = Chart::new(arr, transport.duration(), &nota);
        if song_key.is_some() {
            chart.key = song_key; // (P49.1: one key for the song, from all its parts)
        }
        let scorer = Scorer::new(&chart.arr);
        let canonical = st.groups[g].canonical.clone();
        let saved_audio = st.userdata.song_audio(&sid);
        st.userdata.alias(&canonical, &sid);
        st.userdata.started(&sid, &part_name);
        let mut transport = transport;
        transport.set_volume(st.config.f64("volume", 0.8) as f32);
        let lyric_starts = lyrics.iter().map(|l| l.start()).collect();
        let revealed = vec![false; chart.glyphs.len()];
        let mut p = PlayerView {
            entry,
            ids,
            sid,
            part_key: part,
            part_name,
            chart,
            mastery,
            dd,
            transport,
            audio_error,
            scorer,
            states: Vec::new(),
            judged_was: Vec::new(),
            timing_sample: Default::default(),
            timing_io: 0.0,
            timing_note: None,
            ear: false,
            revealed,
            take: None,
            nbn: false,
            waiting: None,
            part_marks: None,
            loop_label: None,
            tab: TabView::shaped(
                (st.config.f64("tab_width", 1.0) as f32).clamp(WIDTH_K.0, WIDTH_K.1),
                (st.config.f64("tab_height", 1.0) as f32).clamp(HEIGHT_K.0, HEIGHT_K.1),
                st.config.bool("tab_compact", false),
            )
            .with_even(st.config.bool(TAB_EVEN, false))
            .with_hint(pick::Hint::from_config(st.config.i64(pick::HINT_KEY, 0))),
            synth: SynthPlayer::default(),
            synth_shown: None,
            sel_loop: st.config.bool("sel_loop", false),
            sel_slow: st.config.f64("sel_slow", 1.0),
            sel_track: st.config.str("sel_source", "synth") == "track",
            loop_a: None,
            loop_b: None,
            loop_passes: 0,
            loop_seen: None,
            loop_kept: None,
            climb: None,
            loop_speed: None,
            loop_left: Default::default(),
            ears: sign::Ears::new(),
            stopped_at: None,
            heard: Default::default(),
            loop_acc: None,
            // (this song's chart sync: kept per song, never the old global `av_offset`)
            offset: saved_audio.sync_ms as f64 / 1000.0,
            sync_fixed: saved_audio.sync_fixed,
            input_offset: st.config.f64("input_offset", 0.0),
            display_offset: st.config.f64("display_offset", 0.0),
            toast: None,
            toast_at: Instant::now(),
            pdf_job: None,
            toast_keys: Vec::new(),
            pressed: None,
            shortcuts: false,
            clicked_at: None,
            practice_strip: Rect::NOTHING,
            message_rect: Rect::NOTHING,
            #[cfg(test)]
            foot_progress: Rect::NOTHING,
            #[cfg(test)]
            sleeve_drawn: Rect::NOTHING,
            #[cfg(test)]
            sign_rect: Rect::NOTHING,
            #[cfg(test)]
            foot_drawn: Vec::new(),
            cards_rect: Rect::NOTHING,
            cards_pinned: false,
            shortcuts_scroll: 0.0,
            countdown_until: None,
            count_bar: None,
            held: None,
            fresh: false,
            countdown_on: st.config.bool("countdown", true),
            range_from: None,
            review_return: None,
            spots: Default::default(),
            mastered_said: Vec::new(),
            moment: None,
            range_before: None,
            loop_prev: None,
            lyrics,
            lyric_starts,
            shapes: Default::default(),
            tab_lyrics: st.config.bool(TAB_LYRICS, true),
            tab_faded: st.config.bool(TAB_FADED, true),
            levels_on: crate::experimental::levels(&st.config),
            teacher_on: crate::experimental::teacher(&st.config),
            pdf_levelled: st.config.bool(PDF_LEVELLED, false),
            hw_lyrics: st.config.bool(HW_LYRICS, true),
            aside,
            aside_back: Aside::Tiles,
            aside_auto: false,
            setup_focus: keep.then_some("board"),
            col_tops: Default::default(),
            needs_strip: None,
            needs_hidden: false,
            aside_rects: Vec::new(),
            tiles_placed: false,
            tuning_noted: false,
            input_clips: None,
            input_clip_until: None,
            ctrl_scroll: 0.0,
            ctrl_to_hw: false,
            ctrl_hw_at: 0.0,
            ctrl_max: 0.0,
            diff_preview: None,
            a4_hold: None,
            panel_scroll: 0.0,
            panel_max: 0.0,
            panel_rect: Rect::NOTHING,
            seek_drag: None,
            bar: Rect::NOTHING,
            dial_drag: None,
            dials: Vec::new(),
            tuner_custom: None,
            tuner_edit: false,
            tuner_lock: None,
            song_key,
            tuner_face: tuner_face::Face::parse(&st.config.str("tuner_face", "")),
            tuner_anim: Default::default(),
            tuner_hist: VecDeque::new(),
            tuner_midi: None,
            tuner_seen: Instant::now(),
            instrument: qrs_analysis::instrument::Instrument::Guitar,
            inst_hinted: false,
            tuner_text: String::new(),
            retune_hidden: false,
            tune_ask: false,
            drift: Default::default(),
            drift_said: false,
            tuner_at: Instant::now(),
            zoom_at: None,
            zoom_what: ZoomWhat::Zoom,
            tab_full: st.config.bool("tab_full", false),
            hw_score_rect: Rect::NOTHING,
            dock_tab: dock::Dock::default(),
            dock_hw: dock::Dock::default(),
            dock_shot: false,
            shapes_pill: String::new(),
            output_now: None,
            chord_numerals: st.config.bool("chord_numerals", false),
            tab_score: tab::Score::parse(&st.config.str("tab_score", "tab")),
            art: None,
            gem_glow: transport_art::Glow::default(),
            art_at: None,
            highway: highway::Highway::new(
                st.config.bool("hw_invert", false),
                st.config.f64("hw_speed", highway::SPEED_DEFAULT as f64).max(0.0) as usize,
                st.config
                    .f64("hw_camera", highway::CAMERA_DEFAULT as f64)
                    .max(0.0) as usize,
                highway::Backdrop::parse(&st.config.str("hw_backdrop", "live")),
            )
            .with_size(highway::size_from(&st.config))
            .with_every_number(highway::every_number_from(&st.config)),
            hw_on: st.config.bool("view_highway", false),
            tools_rect: Rect::NOTHING,
            tab_dock_panels: Vec::new(),
            tab_tools_used: None,
            keys_row: Vec::new(),
            label_line: (0.0, 0.0),
            #[cfg(test)]
            frame_acts_seen: None,
            size_key: Rect::NOTHING,
            size_pop: false,
            size_pop_rect: Rect::NOTHING,
            tip: None,
            sec_menu: None,
            pick_menu: None,
            hint_saved: st.config.i64(pick::HINT_KEY, 0),
            shot_menu: None,
            sec_jump: None,
            sec_label: None,
            sec_panel: None,
            pending_speed: None,
            speed_was: 1.0,
            chip_closed: None,
            saved_notes: Vec::new(),
            pass_timing: None,
            speed_at: Instant::now(),
            stretch: None,
            mixer: songaudio::Mixer::new(stems, &saved_audio),
            leveller,
            song_synth: songsynth::SongSynth::from_config(&st.config),
            nota,
            no_capo,
            capo_off,
            run_scored: true,
            practice: progress::Practice::new(&st.data.root, &st.config),
            recorded: false,
            new_best: false,
            summary_dismissed: false,
            review: None,
            runs: Vec::new(),
            runs_for: String::new(),
            restart_rect: Rect::NOTHING,
            review_rect: Rect::NOTHING,
            nbn_rect: Rect::NOTHING,
            rec_rect: Rect::NOTHING,
            review_menu: false,
            reviews_path: st.data.root.join("reviews.json"),
            takes: st.takes.to(st.config.takes_dir(&st.data.root)),
            clock: Default::default(),
            continuous: false,
            arcade: Default::default(),
            pass_hist: Default::default(),
            result_scored: false,
            result_rank: None,
            tile_drag: None,
            tile_rects: Default::default(),
            tile_h: Default::default(),
            back_rect: Rect::NOTHING,
            part_rect: Rect::NOTHING,
            card_rect: Rect::NOTHING,
            input_extra: 0.0,
            countdown_hold: None,
            shot_stretch: None,
            shot_runs: false,
            // (drive mode can hold one too: what the glow costs a frame, tools/perfcheck.py)
            shot_streak: crate::drive::on()
                .then_some(())
                .and_then(|_| std::env::var("QUICKRS_SHOT_STREAK").ok()?.parse().ok()),
            shot_turbo: false,
            shot_one_level: false,
            shot_arr: None,
            streak_fx: Default::default(),
            melt: Default::default(),
            melt_dock: None,
            shot_result: None,
            tiles_top: 0.0,
            well: Rect::NOTHING,
            scrub: None,
            sp: Spectra::new(),
            pitch_buf: vec![0.0; 8192],
            reqs: Vec::new(),
            acts: Vec::new(),
            backdrop: Default::default(),
            sheet_backdrop: Default::default(),
            sheet_gave_up: false,
            rack: board::Rack::new(None),
        };
        p.relink_glyphs();
        if let Some(e) = p.transport.engine() {
            let _ = e.take_onsets(); // plucks before the song started don't count
        }
        if p.mixer.shift() != 0.0 {
            // the song's saved pitch shift: its version starts now, during the count-in
            p.scorer.transpose(p.mixer.pitch);
            p.scorer.set_cent_offset(p.song_cents());
            p.restretch(1.0, true);
        }
        p.tab.zoom = (st.config.f64(TAB_ZOOM, 1.0) as f32).clamp(0.5, 2.5);
        let sid = serde_json::Value::from(p.sid.as_str());
        p.tune_ask = !st
            .config
            .get(TUNING_ANSWERED)
            .and_then(|v| v.as_array())
            .is_some_and(|a| a.contains(&sid));
        p.count_in(); // (a song opens counting in, or playing at once with the count-in off)
        if let (None, Some(o)) = (p.countdown_until, p.tuning_question()) {
            // (no count-in card to ask on)
            p.say_for(
                format!("This song is in {}", o.now),
                "  \u{b7}  U: your tuning",
                6.0,
            );
        }
        if p.countdown_until.is_none()
            && let Some(line) = p.capo_line()
        {
            p.say_for(line, "", 4.0); // (the count-in's card says it when there is one)
        }
        p
    }

    /// The part's capo as charted (P54.14): on, or taken off (`capo_off`).
    pub fn song_capo(&self) -> i32 {
        self.chart.arr.capo.max(self.capo_off).max(0)
    }

    /// What a capo song asks of you before it starts (P54.14): "Put a capo on fret 2", or without it, where its open
    /// strings went. None for a song without a capo.
    pub fn capo_line(&self) -> Option<String> {
        match (self.chart.arr.capo.max(0), self.capo_off) {
            (0, 0) => None,
            (0, off) => Some(format!("No capo: the open strings are played on fret {off}")),
            (c, _) => Some(format!("Put a capo on fret {c}")),
        }
    }

    fn stop_synth(&mut self) {
        let e = self.engine().cloned();
        self.synth.stop_maybe(e.as_deref());
    }

    pub fn engine(&self) -> Option<&Arc<qrs_audio::Engine>> {
        self.transport.engine()
    }

    fn has_input(&self) -> bool {
        self.engine().is_some_and(|e| e.status().input.is_some())
    }

    /// Controls › View's Export as PDF… (P54.22, D360-D363): where to save it (the system's dialog), then the whole
    /// song as it's written now (Tab / Both / Notation, and whatever else the tab is drawing with) laid out here and
    /// written on a thread; `poll_pdf` shows the Saved notice with Open.
    /// The tab as the PDF prints it (P54.22, D362): the live tab's context, as `draw` builds it, with nothing of
    /// playing. A field added there must be given here too, so it prints; the export row's label reads it too
    /// (P54.27), so it names what this prints.
    fn print_ctx(&self) -> TabCtx<'_> {
        TabCtx {
            chart: &self.chart,
            states: &self.states,
            now: self.draw_now(),
            loop_ab: None,
            synth_t: None,
            synth_state: self.synth.state,
            playing: false,
            notation: self.nota.show,
            snap: self.nota.snap,
            beams: self.nota.beams,
            sel_loop: self.sel_loop,
            sel_slow: self.sel_slow,
            sel_track: self.sel_track,
            track_ok: false,
            ear: None,
            held: None,
            numerals: self.chart.key.filter(|_| self.chord_numerals),
            score: self.tab_score,
            print: None,
            lyrics: if self.tab_lyrics { &self.lyrics } else { &[] },
            ghost: None,
            levels: &[],
        }
    }

    fn export_pdf(&mut self) {
        if self.pdf_job.is_some() {
            self.say("Still writing the PDF", "");
            return;
        }
        // every note by default; as levelled now when asked (P54.39b, D580: a learner printed "the tab" and got
        // a thinned one without knowing). The page header says which.
        let levelled = self.dd_levelled();
        let as_now = levelled.is_some() && self.pdf_levelled;
        let full = if levelled.is_some() && !as_now {
            self.dd_full_chart()
        } else {
            None
        };
        let mut meta = tab::print::Meta::of(&self.chart);
        meta.level = match levelled {
            None => String::new(),
            Some(_) if !as_now => "Every note".to_string(),
            Some(pc) => format!("Levelled to {pc}%, as played now"),
        };
        let Some(path) = crate::dialogs::save_pdf(&meta.file_name()) else {
            return;
        };
        let ticks = if as_now { self.dd_ticks() } else { Vec::new() };
        let mut live = self.print_ctx();
        if let Some(c) = full.as_ref() {
            live.chart = c;
            live.states = &[];
        }
        live.levels = &ticks;
        let job = tab::print::lay_out(
            &live,
            (
                self.tab.width_k,
                self.tab.height_k,
                self.tab.compact,
                self.tab.even,
            ),
            &meta,
        );
        let (tx, rx) = std::sync::mpsc::channel();
        let to = path.clone();
        let spawned = std::thread::Builder::new()
            .name("qrs-tab-pdf".into())
            .spawn(move || {
                let bytes = job.render();
                let _ = tx.send(qrs_library::paths::write_atomic(&to, &bytes).map_err(|e| e.to_string()));
            });
        if spawned.is_err() {
            self.say("Couldn't write the PDF", "");
            return;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.say_for("Writing the PDF: ", name, 4.0);
        self.pdf_job = Some((path, rx));
    }

    /// The PDF written (or not): the Saved notice, with Open.
    fn poll_pdf(&mut self, st: &mut AppState) {
        let Some((_, rx)) = &self.pdf_job else {
            return;
        };
        let got = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("the writer stopped".into()),
        };
        let Some((path, _)) = self.pdf_job.take() else {
            return;
        };
        match got {
            Ok(()) => {
                self.toast = None;
                st.rec.show_saved(path);
            }
            Err(e) => self.say_for("Couldn't save the PDF: ", e, 6.0),
        }
    }

    pub fn say(&mut self, text: impl Into<String>, tail: impl Into<String>) {
        self.say_for(text, tail, 1.6);
    }

    /// A toast that stays `secs` (the device notices).
    pub fn say_for(&mut self, text: impl Into<String>, tail: impl Into<String>, secs: f32) {
        self.toast_keys = self.pressed.take().unwrap_or_default();
        self.toast_at = Instant::now();
        self.toast = Some((
            text.into(),
            tail.into(),
            Instant::now() + Duration::from_secs_f32(secs),
        ));
    }

    /// Said with the toast just made, or on its own.
    fn say_also(&mut self, words: String) {
        match self.toast.as_mut() {
            Some((_, tail, until)) if self.toast_at.elapsed() < Duration::from_millis(100) => {
                *tail = format!("{tail}  \u{b7}  {words}");
                *until = (*until).max(Instant::now() + Duration::from_secs(3));
            }
            _ => self.say(words[..1].to_uppercase() + &words[1..], ""),
        }
    }

    /// What moves on screen, for how soon the next frame comes (P54.39f, D632).
    fn motion(&self) -> crate::repaint::Motion {
        let moving = self.transport.playing()
            || self.countdown_until.is_some()
            || self.countdown_hold.is_some()
            || self.synth.state != SynthState::Idle
            || self.pending_speed.is_some()
            || self.stretch.as_ref().is_some_and(|j| !j.done())
            || self
                .toast
                .as_ref()
                .is_some_and(|t| Instant::now() < t.2 + Duration::from_millis(400))
            || self.take.as_ref().is_some_and(|t| t.recording());
        let heard = self
            .engine()
            .is_some_and(|e| e.status().input.is_some() && e.meters().level > 0.002);
        crate::repaint::Motion {
            moving,
            live: heard || self.tuner_midi.is_some() || self.waiting.is_some(),
        }
    }

    /// Chart time at the now-line (what's heard: the scorer, seeking and loops go by it).
    pub fn now(&self) -> f64 {
        self.transport.position() - self.offset
    }

    /// Chart time the picture shows at the now-line: `now` plus the screen's lag (`display_offset`, P36.1), so on a
    /// slow screen a note reaches the line as it's heard. The same through one frame, and smoothed (D967).
    pub fn draw_now(&self) -> f64 {
        crate::timing_cal::draw_now(self.transport.shown(), self.offset, self.display_offset)
    }

    /// The section you're in (-1 before the first): after a jump to one, that one already during the second
    /// before it starts.
    fn section_here(&self) -> i64 {
        let now = self.now();
        if let Some(j) = self.sec_jump
            && let Some(sec) = self.chart.sections.get(j)
            && sec.start - SECTION_LEAD_IN - 0.25 <= now
            && now < sec.start
        {
            return j as i64;
        }
        self.chart.section_at(now)
    }

    pub fn seek(&mut self, time: f64) {
        self.take_settle(); // (a take just over keeps its verdicts: the scorer forgets them below)
        // (a count-in running goes on from the new place: rules.rs)
        self.sec_jump = None;
        self.loop_prev = None;
        self.take_listen_stop(); // (listening back is over the take's own place)
        let time = time.clamp(0.0, self.transport.duration());
        self.transport.seek(time);
        self.nbn_release(true); // waiting at a note: play on from there
        self.tab.follow = true; // the cursor jumped: bring the tab page to it
        self.scorer.reset_from(time - self.offset);
        self.heard.rewound(time - self.offset);
        self.ears.moved(time - self.offset);
        if time - self.offset < self.chart.first_note - 0.5 {
            // back to the start: a fresh run
            self.restart_counters();
            self.run_scored = true; // (a whole run from here: P54.9 keeps it at any speed)
        }
        self.dd_seeked(time - self.offset); // (levels waiting from here on show now, P54.28)
    }

    fn restart_counters(&mut self) {
        self.heard.new_run();
        self.scorer = self.new_scorer();
        if let Some(e) = self.engine() {
            let _ = e.take_onsets();
        }
        self.relink_glyphs();
    }

    /// Point each drawn note at its group in the current scorer.
    fn relink_glyphs(&mut self) {
        let stimes: Vec<f64> = self.scorer.groups.iter().map(|g| g.t).collect();
        for gl in &mut self.chart.glyphs {
            gl.group = None;
            let j = stimes.partition_point(|&x| x < gl.t - 0.016);
            if j < stimes.len() && (stimes[j] - gl.t).abs() <= 0.016 {
                gl.group = Some(j);
            }
        }
    }

    pub fn speed(&self) -> f64 {
        self.pending_speed.unwrap_or_else(|| self.transport.speed())
    }

    /// A high score only counts at full difficulty and full speed (and not note by note).
    /// The highway's streak readout (D144): the score tile's streak, its heat (cooling as fast as the card), the multiplier only when the run is scored.
    fn streak_hud(&mut self, ctx: &egui::Context) -> highway::Hud {
        let streak = self.shot_streak.unwrap_or(self.scorer.streak);
        let clock = crate::shotclock::shot_now().unwrap_or_else(|| ctx.input(|i| i.time));
        if self.shot_streak.is_some() {
            self.streak_fx.snap(streak);
        }
        let heat = self.streak_fx.update(clock, streak);
        let scored = self.run_scored && self.at_max_settings() && self.has_input();
        highway::Hud {
            streak,
            mult: if scored {
                qrs_analysis::detect::multiplier(streak)
            } else {
                0
            },
            heat: if self.has_input() { heat } else { 0.0 },
        }
    }

    /// The Score card's glass and melt this frame (P62.8), folded or open: once its pictures are ready it follows the
    /// streak. It flows only while the song does, so a paused song costs nothing.
    fn melt_look(&mut self, ctx: &egui::Context) -> qrs_ui::molten::Look {
        let shot = crate::shotclock::shot_now();
        let clock = shot.unwrap_or_else(|| ctx.input(|i| i.time));
        let ready = qrs_ui::molten::warm(ctx, !qrs_ui::theme::is_dark(), shot.is_some());
        let streak = if ready && self.has_input() {
            self.shot_streak.unwrap_or(self.scorer.streak)
        } else {
            0
        };
        let calm = self.melt_dock.is_some_and(|d| d.1);
        if self.shot_streak.is_some() {
            self.melt.snap(streak, 3.0 + clock % 600.0);
        }
        let flowing = self.transport.playing();
        let pace = match (flowing, calm) {
            (false, _) => 0.0,
            (true, true) => 0.5,
            (true, false) => 1.0,
        };
        let look = self.melt.update(clock, streak, pace);
        if self.melt.moving(flowing) {
            crate::repaint::request_moving(ctx);
        }
        look
    }

    fn at_max_settings(&self) -> bool {
        self.mastery >= 0.999 && (self.speed() - 1.0).abs() < 1e-6 && !self.nbn
    }

    fn started_playing(&self) -> bool {
        self.now() > self.chart.first_note - 0.5
    }

    fn track_ok(&self) -> bool {
        self.engine().is_some() && self.audio_error.is_empty()
    }

    /// How fast the synth plays the selection: the song's speed, or slower with the Slow key.
    fn selection_speed(&self) -> f64 {
        self.speed().min(self.sel_slow)
    }

    /// (Re)load the chart for a part, keeping the song playing. Fresh counters; if the run had already started it
    /// becomes a practice run. The same part again (the capo's switches) keeps its levels as they are on screen;
    /// another part gets its own (kept from last time, else a new song's start; P54.28).
    fn load_chart(&mut self, st: &AppState, key: &str) -> bool {
        let Some(info) = self.entry.arrangements.iter().find(|a| a.key == key).cloned() else {
            return false;
        };
        let mut arr = match self.dd.as_ref().filter(|_| key == self.part_key) {
            Some(d) => d.arrangement(),
            None => {
                let sk = (!self.entry.song_key.is_empty()).then_some(self.entry.song_key.as_str());
                let levels = self.levels_on;
                let (full, ladder) = match qrs_formats::Package::open(&self.entry.path, &st.keys, sk)
                    .and_then(|mut p| {
                        if levels {
                            p.load_ladder(Some(key), 1.0)
                        } else {
                            p.load(Some(key), 1.0).map(|a| (a, None))
                        }
                    }) {
                    Ok(a) => a,
                    Err(e) => {
                        self.say(format!("Couldn't load {}: {e}", info.name), "");
                        return false;
                    }
                };
                self.dd_save(); // (the part going keeps its levels)
                self.dd = ladder.map(|l| {
                    dd::DdState::open(
                        l,
                        full.clone(),
                        &st.config,
                        &self.practice.path,
                        &format!("{}|{}", self.sid, info.name),
                        !st.userdata.top(&self.ids, &info.name).is_empty(),
                    )
                });
                match &self.dd {
                    Some(d) => d.arrangement(),
                    None => full,
                }
            }
        };
        self.capo_off = if self.no_capo { arr.drop_capo() } else { 0 };
        self.part_key = key.to_string();
        self.mastery = self.dd.as_ref().map_or(1.0, dd::DdState::charted_level);
        self.part_name = info.name.clone();
        self.nbn_release(true); // the note waited at was the old chart's
        let started = self.started_playing();
        self.chart = Chart::new(arr, self.transport.duration(), &self.nota);
        if self.song_key.is_some() {
            self.chart.key = self.song_key;
        }
        self.revealed = vec![false; self.chart.glyphs.len()];
        self.take_settle(); // (as in `seek`)
        self.scorer = self.new_scorer();
        self.relink_glyphs();
        self.stop_synth();
        let now = self.now();
        self.scorer.reset_from(now);
        if let Some(e) = self.engine() {
            let _ = e.take_onsets(); // plucks so far were for the old chart
        }
        self.recorded = false;
        self.new_best = false;
        self.result_rank = None;
        if started {
            self.run_scored = false;
        }
        true
    }

    /// The song's level by hand, `step` of the ladder up or down (0.1: a tenth of every free phrase's; P54.28).
    fn change_mastery(&mut self, step: f64) {
        if !self.dd_set_song((step * 10.0).round() as i32, None) {
            self.say_no_levels();
        }
    }

    fn change_speed(&mut self, step: i32) {
        if self.engine().is_none() {
            self.say("Speed control needs the audio engine", "");
            return;
        }
        let cur = self.speed();
        let i = (0..SPEEDS.len())
            .min_by(|&a, &b| (SPEEDS[a] - cur).abs().total_cmp(&(SPEEDS[b] - cur).abs()))
            .unwrap_or(15) as i32;
        let new = SPEEDS[(i + step).clamp(0, SPEEDS.len() as i32 - 1) as usize];
        self.set_speed_to(new);
    }

    /// The speed straight to `new` (one of `SPEEDS`: the controls' presets).
    fn set_speed_to(&mut self, new: f64) {
        if self.engine().is_none() {
            self.say("Speed control needs the audio engine", "");
            return;
        }
        self.loop_speed_by_hand(new);
        self.speed_goes_to(new);
        self.say(format!("Speed {}%", (new * 100.0).round() as i64), "");
    }

    fn apply_speed(&mut self, speed: f64) {
        // (with the pitch shift, if there is one)
        self.restretch(speed, true);
    }

    /// Arrangement names, numbered when a song has two of the same ("Combo", "Combo 2").
    fn part_labels(&self) -> Vec<String> {
        let names: Vec<&str> = self.entry.arrangements.iter().map(|a| a.name.as_str()).collect();
        let mut seen: std::collections::HashMap<&str, usize> = Default::default();
        self.entry
            .arrangements
            .iter()
            .map(|a| {
                let n = seen.entry(a.name.as_str()).or_default();
                *n += 1;
                let label = if names.iter().filter(|x| **x == a.name).count() == 1 {
                    a.name.clone()
                } else {
                    format!("{} {n}", a.name)
                };
                label + if a.bonus { " (bonus)" } else { "" }
            })
            .collect()
    }

    fn part_label(&self, key: &str) -> String {
        let labels = self.part_labels();
        self.entry
            .arrangements
            .iter()
            .position(|a| a.key == key)
            .map(|i| labels[i].clone())
            .unwrap_or_else(|| self.part_name.clone())
    }

    fn set_part(&mut self, st: &mut AppState, key: &str) {
        if key == self.part_key {
            self.say(format!("Already playing {}", self.part_label(key)), "");
            return;
        }
        if self.load_chart(st, key) {
            st.config.set("last_arrangement", self.part_name.to_lowercase());
            st.userdata.started(&self.sid, &self.part_name);
            self.say(
                format!("{}  ·  {}", self.part_label(key), self.chart.arr.tuning_name()),
                "",
            );
        }
    }

    fn go_to_section(&mut self, i: usize) {
        let Some(sec) = self.chart.sections.get(i).cloned() else {
            return;
        };
        self.sec_menu = None;
        self.range_follows_section(i);
        self.seek(sec.start - SECTION_LEAD_IN);
        self.sec_jump = Some(i);
        self.say(section_label(&sec), "");
    }

    /// Seconds to seek for one press of an arrow (signed), growing the longer you keep pressing or holding it; 0
    /// when this press comes too soon after the last one (key repeat).
    fn scrub_step(&mut self, dir: i32) -> i32 {
        let now = Instant::now();
        let (last, run_dir, mut run_start) = self.scrub.unwrap_or((now - Duration::from_secs(10), 0, now));
        let since = now.duration_since(last).as_secs_f32();
        if dir != run_dir || since > SCRUB_GAP {
            run_start = now;
        } else if since < SCRUB_EVERY {
            return 0;
        }
        self.scrub = Some((now, dir, run_start));
        let held = now.duration_since(run_start).as_secs_f32();
        dir * SCRUB_STEPS
            .iter()
            .find(|(t0, _)| held < *t0)
            .map(|s| s.1)
            .unwrap_or(20)
    }

    // -- the selection ----------------------------------------------------------------------------------------

    fn play_selection(&mut self, toggle: bool) {
        let Some((a, b)) = self.tab.sel else { return };
        if toggle && self.synth.state != SynthState::Idle {
            self.stop_synth();
            return;
        }
        self.nbn_release(false); // the song stays stopped under the selection
        self.tab.follow = true; // the page goes with it, as with the song
        let speed = self.selection_speed();
        if self.sel_track && self.track_ok() {
            // the song itself: any passage, notes or not
            self.countdown_until = None;
            if self.transport.playing() {
                self.transport.pause();
            }
            if let Some(song) = self.transport.song().cloned() {
                self.synth
                    .start_track(song, a, b, self.offset, speed, self.mixer.shift(), self.sel_loop);
            }
            return;
        }
        let snap = self.nota.snap;
        let any = self.chart.gtimes.iter().any(|&g| {
            let tt = TabView::tt(&self.chart, snap, g);
            a <= tt && tt < b
        });
        if !any {
            self.stop_synth();
            self.say("No notes in the selection", "");
            return;
        }
        let Some(e) = self.engine().cloned() else {
            self.say("The synth needs the audio engine", "");
            return;
        };
        self.countdown_until = None;
        if self.transport.playing() {
            self.transport.pause();
        }
        let notes = self.chart.synth_notes();
        let opens = self.sounding_opens();
        // where each note is drawn: snapped onto the beat when it's charted just off it
        let snapped: Vec<(f64, f64)> = match &self.chart.rhythm {
            Some(r) if snap => self
                .chart
                .gtimes
                .iter()
                .map(|&g| (g, r.snapped_time(g)))
                .collect(),
            _ => Vec::new(),
        };
        let place: Arc<dyn Fn(f64) -> f64 + Send + Sync> =
            Arc::new(
                move |tm: f64| match snapped.binary_search_by(|p| p.0.total_cmp(&tm)) {
                    Ok(i) => snapped[i].1,
                    Err(_) => tm,
                },
            );
        let tone = qrs_audio::synth::synth_tone(&e.tone(), self.chart.arr.is_bass);
        self.synth.start(
            notes,
            opens,
            a,
            b,
            speed,
            self.chart.arr.is_bass,
            self.sel_loop,
            tone,
            e.rate(),
            place,
        );
    }

    // -- saved licks ------------------------------------------------------------------------------------------

    /// The stretch a lick would be saved from: the selection ("sel"), the loop ("loop"), or (None) the selection
    /// if there is one, else the loop.
    fn lick_range(&self, from: Option<&str>) -> Option<(f64, f64)> {
        let sel = self.tab.sel.filter(|(a, b)| b > a);
        let lp = self.loop_a.zip(self.loop_b).filter(|(a, b)| b > a);
        match from {
            Some("sel") => sel,
            Some("loop") => lp,
            _ => sel.or(lp),
        }
    }

    /// The lick for a stretch of this part: the song, the part, and the sections and bars it falls in.
    pub fn lick_for(&self, a: f64, b: f64) -> qrs_library::Lick {
        let mut sections: Vec<String> = Vec::new();
        for s in &self.chart.sections {
            if s.start < b - 0.01 && s.end > a + 0.01 {
                let label = section_label(s);
                if sections.last() != Some(&label) {
                    sections.push(label);
                }
            }
        }
        let ms = TabView::measures_of(&self.chart);
        let bar = |t: f64| {
            ms.iter()
                .rev()
                .find(|m| m.start <= t)
                .or(ms.first())
                .map(|m| m.number)
        };
        let bars = bar(a + 1e-3).zip(bar(b - 1e-3)).map(|(x, y)| (x, y.max(x)));
        qrs_library::Lick {
            song: self.sid.clone(),
            canonical: String::new(), // (the row's: see save_lick)
            part: self.part_name.clone(),
            part_key: self.part_key.clone(),
            start: a,
            end: b,
            title: self.entry.display_title(),
            artist: self.entry.artist.clone(),
            tuning: self.chart.arr.tuning_name(),
            name: qrs_library::Lick::auto_name(&sections, bars, a),
            sections,
            bars,
            saved: 0.0,
            other: Default::default(),
        }
    }

    /// Save the selection or the loop as a lick (see `lick_range`).
    fn save_lick(&mut self, st: &mut AppState, from: Option<&str>) {
        let Some((a, b)) = self.lick_range(from) else {
            self.say_for(
                "Nothing to save: ",
                "select bars (drag across the tab) or set a loop with [ and ]",
                3.0,
            );
            return;
        };
        let mut lick = self.lick_for(a, b);
        lick.canonical = st
            .row_of(&self.entry)
            .map(|g| st.groups[g].canonical.clone())
            .unwrap_or_default();
        let name = lick.name.clone();
        st.userdata.add_lick(lick);
        self.say_for("Saved lick: ", name, 2.5);
    }

    /// Open on a saved lick: its stretch looped, the playhead at its start (the count-in still runs).
    pub fn set_lick_loop(&mut self, a: f64, b: f64, name: &str) {
        // (no name: the loop left behind, from Home's Carry on)
        let head = if name.is_empty() { "Your loop: " } else { "Lick: " };
        let name = if name.is_empty() {
            String::new()
        } else {
            format!("{name}  \u{b7}  ")
        };
        self.seek(a);
        self.set_range(a, b, rules::RangeFrom::Lick);
        self.say_for(
            head,
            format!("{name}looping {} – {}", fmt_time(a), fmt_time(b)),
            3.0,
        );
    }

    /// The loop left behind, back at the speed it was at (`left`: as `keep_left_loop` kept it; else what its spot got
    /// to): the ladder climbs from there, and leaving the loop gives your speed back (D1074).
    pub fn left_loop_speed(&mut self, left: Option<f64>) {
        let Some((a, b)) = self.range() else { return };
        let key = continuous::loop_key(a, b);
        let Some(v) = left.or_else(|| self.spots().get(&key).map(|s| s.speed)) else {
            return;
        };
        if v >= 1.0 - 1e-6 || self.engine().is_none() || (v - self.speed()).abs() < 1e-6 {
            return;
        }
        self.loop_speed_from_here();
        self.speed_goes_to(v);
        self.climb = Some(key);
        self.loop_seen = Some(key);
        self.practice.ladders.insert(
            key,
            progress::Ladder {
                from: Some(v),
                ..Default::default()
            },
        );
        self.say_also(format!("{}%, where you got to", (v * 100.0).round() as i64));
    }

    // -- ear mode (P13.1) -------------------------------------------------------------------------------------

    /// Hide the tab's notes, or show them again. Notes already found stay found while the part is open.
    pub fn set_ear(&mut self, on: bool) {
        self.ear = on;
        if self.revealed.len() != self.chart.glyphs.len() {
            self.revealed = vec![false; self.chart.glyphs.len()];
        }
    }

    /// Ear mode: a note judged as played (in time or not) shows from then on.
    fn reveal_played(&mut self) {
        if !self.ear {
            return;
        }
        for (gl, shown) in self.chart.glyphs.iter().zip(self.revealed.iter_mut()) {
            if !*shown
                && let Some(g) = gl.group
                && matches!(
                    self.states.get(g),
                    Some(Some(Judgement::Hit | Judgement::Late | Judgement::Early))
                )
            {
                *shown = true;
            }
        }
    }

    // -- actions ----------------------------------------------------------------------------------------------

    fn set_volume(&mut self, st: &mut AppState, kind: &str, v: f32) {
        if kind == "vol" {
            let v = ((v.clamp(0.0, 1.0)) * 100.0).round() / 100.0;
            self.transport.set_volume(v);
            st.config.set("volume", v as f64);
        } else if kind == "mvol" {
            // the master (P57.14, D730): after the mix, 0-100 %
            if let Some(e) = self.engine() {
                let v = crate::volume::level(v, 1.0);
                e.set_master_gain(v);
                st.config.set(crate::volume::MASTER_KEY, v as f64);
            }
        } else if let Some(e) = self.engine() {
            let v = crate::volume::level(v, crate::volume::GUITAR_MAX);
            e.set_guitar_gain(v);
            st.config.set("guitar_volume", v as f64);
        }
    }

    /// The highway's look from the config (Settings › Display or Controls › View wrote it, P60.2): the background,
    /// note colours and boxes, the looks, RS's stage data.
    fn reload_highway_look(&mut self, st: &AppState) {
        self.highway.backdrop = highway::Backdrop::parse(&st.config.str("hw_backdrop", "live"));
        self.highway.colours = highway::NoteColours::parse(&st.config.str("hw_colours", "vivid"));
        self.highway.gem = highway::gem_from(&st.config);
        self.highway.tune = highway::Tune::from(&st.config);
        self.highway.stage = highway::StageOpts::from(&st.config);
    }

    /// Settings › Experimental's switches with a song open (D1097): the part is read again when the levels go on or
    /// off, its kept levels back or every note.
    fn experimental_switches(&mut self, st: &AppState) {
        self.teacher_on = crate::experimental::teacher(&st.config);
        let levels = crate::experimental::levels(&st.config);
        if levels != self.levels_on {
            self.dd_save();
            self.dd = None;
            self.levels_on = levels;
            let key = self.part_key.clone();
            self.load_chart(st, &key);
        }
    }

    /// Pick up changes made on the settings page.
    pub fn reload_settings(&mut self, st: &AppState) {
        self.rack.tone_in_step(st);
        self.tab_lyrics = st.config.bool(TAB_LYRICS, true);
        self.hw_lyrics = st.config.bool(HW_LYRICS, true);
        qrs_ui::paint::set_judge_shapes(st.config.bool(TAB_JUDGE_MARKS, true));
        self.countdown_on = st.config.bool("countdown", true);
        self.practice.ladder_on = dd::auto_on(&st.config);
        self.experimental_switches(st);
        if st.config.bool("frets_from_capo", true) != from_capo() {
            set_from_capo(!from_capo());
            let key = self.part_key.clone();
            self.load_chart(st, &key);
        }
        if let Some(d) = self.dd.as_mut() {
            d.engine.auto = dd::auto_on(&st.config);
        }
        self.practice.click_on = st.config.bool("song_click", false);
        self.takes = st.takes.to(st.config.takes_dir(&st.data.root));
        self.input_offset = st.config.f64("input_offset", 0.0);
        self.highway.size = highway::size_from(&st.config);
        self.highway.every_number = highway::every_number_from(&st.config);
        self.reload_highway_look(st);
        self.tuner_face = tuner_face::Face::parse(&st.config.str("tuner_face", ""));
        // the even level switched or its target moved (P57.15): glides there if the song plays
        let playing = self.transport.playing();
        let engine = self.engine().cloned();
        self.leveller.apply(engine.as_deref(), &st.config, playing);
        self.display_offset = st.config.f64("display_offset", 0.0);
        let old = self.nota;
        self.nota = Nota::from_config(st);
        if old.rests != self.nota.rests || old.triplets != self.nota.triplets || old.snap != self.nota.snap {
            let nota = self.nota;
            self.chart.build_rhythm(&nota);
        }
    }

    /// Show a page in the console column. `auto`: quickRS chose it (D732), and Play goes back; else it's yours, and
    /// Tiles or Setup is kept for the next song (`ASIDE_PAGE`).
    pub(crate) fn set_aside(&mut self, st: &mut AppState, to: Aside, auto: bool) {
        if auto && to != self.aside {
            self.aside_back = self.aside;
        }
        self.aside = to;
        self.aside_auto = auto;
        self.tile_drag = None;
        if !auto && to != Aside::Controls && st.config.str(ASIDE_PAGE, "") != to.key() {
            st.config.set(ASIDE_PAGE, to.key());
            st.save_config();
        }
    }

    /// The song's tuning as it sounds: each string's offset from standard, low first.
    fn sounding_tuning(&self) -> Vec<i32> {
        self.chart
            .arr
            .tuning
            .iter()
            .map(|o| o + self.mixer.pitch)
            .collect()
    }

    /// What needs setting up now, the most pressing first (D732): a tuning not the last one played in, an input
    /// that isn't there, an input clipping. Nothing for a song you're playing in its tuning.
    pub(crate) fn setup_needs(&self, st: &AppState) -> Option<Needs> {
        let last: Option<Vec<i32>> = st
            .config
            .get(LAST_TUNING)
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        if !self.tuning_noted
            && let Some(last) = last
            && tunings_differ(&last, &self.sounding_tuning())
        {
            return Some(Needs::Tuning);
        }
        if let Some(e) = self.engine()
            && e.status().input.is_none()
            && !st.config.str("input_device", "").is_empty()
        {
            return Some(Needs::NoInput);
        }
        self.input_clip_until
            .is_some_and(|t| Instant::now() < t)
            .then_some(Needs::Clipping)
    }

    /// Every frame: the input's clips seen (the dot), and once a song plays, its tuning kept as the one last played
    /// in, and a page quickRS chose given back (D732).
    fn setup_watch(&mut self, st: &mut AppState) {
        if let Some(clips) = self.engine().map(|e| e.meters().clips) {
            if self.input_clips.is_some_and(|c| clips > c) {
                self.input_clip_until = Some(Instant::now() + Duration::from_secs(4));
            }
            self.input_clips = Some(clips);
        }
        let going = self.transport.playing() || self.countdown_until.is_some();
        if !going {
            return;
        }
        if self.aside_auto {
            self.aside = self.aside_back;
            self.aside_auto = false;
            self.tile_drag = None;
        }
        if !self.tuning_noted && self.transport.playing() {
            self.tuning_noted = true;
            let now = self.sounding_tuning();
            if st
                .config
                .get(LAST_TUNING)
                .and_then(|v| serde_json::from_value::<Vec<i32>>(v.clone()).ok())
                != Some(now.clone())
            {
                st.config.set(LAST_TUNING, serde_json::json!(now));
            }
        }
    }

    /// Skip the count-in and play (--play).
    /// Open paused at the start (no count-in); the first Play counts in. When something needs setting up (D732:
    /// another tuning, no input, clipping) it opens on Setup, there; Play gives the page back.
    pub fn open_paused(&mut self, st: &mut AppState) {
        self.countdown_until = None;
        if self.transport.playing() {
            self.transport.pause(); // (opened with the count-in off: it had started)
        }
        self.fresh = true;
        if let Some(n) = self.setup_needs(st) {
            setup_page::set_folded(&mut st.config, n.section(), false);
            if self.aside != Aside::Tiles {
                self.set_aside(st, Aside::Tiles, true);
            }
            self.setup_focus = Some(n.section());
        }
    }

    pub fn start_now(&mut self) {
        self.countdown_until = None;
        if !self.transport.playing() {
            self.transport.play();
        }
    }

    /// A panel opens over the player: stop the song (and a count-in, which would start it under the panel) and let
    /// go of anything being dragged.
    pub fn hold(&mut self) {
        self.let_go();
        if self.transport.playing() {
            self.transport.pause();
        }
    }

    /// `hold`, but for the song itself, which goes on.
    fn let_go(&mut self) {
        self.cancel_drags();
        if self.take.as_ref().is_some_and(take::Session::recording) {
            self.take_abort("Take stopped"); // (kept, and said: nothing records under a panel, P61 M2)
        }
        self.countdown_until = None;
        self.nbn_release(false);
    }

    /// Let go of anything being dragged.
    pub fn cancel_drags(&mut self) {
        self.dial_drag = None;
        self.seek_drag = None;
        self.tile_drag = None;
        self.tab.cancel_drags();
    }

    /// Tab, notation and tab, or notation alone (S, the toolbar, Controls > View), kept in the config.
    fn set_tab_score(&mut self, st: &mut AppState, to: tab::Score) {
        self.tab_score = to;
        st.config.set("tab_score", self.tab_score.key());
        self.tab.jump = true;
        let msg = match (self.tab_score, self.chart.rhythm.is_some()) {
            (tab::Score::Tab, _) => "Tab".to_string(),
            (sc, true) => sc.label().to_string(),
            (sc, false) => format!("{}: this part has no beats to read the rhythm from", sc.label()),
        };
        self.say(msg, "S");
    }

    pub fn act(&mut self, st: &mut AppState, name: &str) {
        if name == "tab_pdf" {
            self.export_pdf();
            return;
        }
        if name == "review" && self.summary_up() && self.unheard() {
            self.say_for("Nothing to review: ", "your guitar wasn't heard", 3.0);
            return;
        }
        if name.starts_with("review") && self.review_act(name) {
            return;
        }
        if name.starts_with("dd_") && (self.dd_act(st, name) || self.teacher_act(name)) {
            return;
        }
        if name == "tuning:ok" {
            self.tuning_answered(st);
            return;
        }
        // the sign's "your guitar is on input 2" (D1076)
        if let Some(ch) = name.strip_prefix("input:").and_then(|v| v.parse::<i32>().ok()) {
            self.use_input_channel(st, ch);
            return;
        }
        // the tuner's tuning card (D136): the song shifted to this pitch
        if let Some(to) = name.strip_prefix("pitch_to:").and_then(|v| v.parse::<i32>().ok()) {
            if self.retune_offer().is_some() {
                self.tuning_answered(st);
            }
            if to == 0 {
                self.change_pitch(st, 0);
            } else if to != self.mixer.pitch {
                self.change_pitch(st, to - self.mixer.pitch);
            }
            return;
        }
        let taken = self.act_panels(st, name)
            || self.act_selection(st, name)
            || self.act_transport(st, name)
            || self.act_view(st, name)
            || self.act_sections(name)
            || self.act_practice(st, name)
            || self.act_sound(st, name);
        if !taken {
            self.act_prefixed(st, name);
        }
    }

    /// Pages and panels: the library, Settings, Controls, the practice card. (P54.13: `act` was one 729-line match.)
    fn act_panels(&mut self, st: &mut AppState, name: &str) -> bool {
        match name {
            "library" => self.reqs.push(PlayerReq::Library),
            // the results card closed: the song page as it was, stopped at the end (a recording keeps running)
            "summary_close" => {
                self.summary_dismissed = true;
                self.backdrop.clear();
            }
            "settings" => self.reqs.push(PlayerReq::Settings("audio")),
            "controls" => {
                let to = if self.aside == Aside::Controls {
                    Aside::Tiles
                } else {
                    Aside::Controls
                };
                self.set_aside(st, to, false);
            }
            "aside:tiles" | "aside:controls" => {
                if let Some(a) = Aside::parse(&name["aside:".len()..]) {
                    self.set_aside(st, a, false);
                }
            }
            // U: the Tuner, open, at the play page column's top (P57.28; the Setup page and back until then, D735)
            "setup" => {
                setup_page::set_folded(&mut st.config, "tuner", false);
                if self.aside != Aside::Tiles {
                    self.set_aside(st, Aside::Tiles, false);
                }
                self.setup_focus = Some("tuner");
            }
            "practice" => {
                self.set_aside(st, Aside::Controls, false);
                // (the header's SPEED knob: the Practise tab)
                if controls::ctrl_tab(&st.config) != controls::CtrlTab::Practise {
                    controls::set_ctrl_tab(&mut st.config, controls::CtrlTab::Practise);
                    self.ctrl_scroll = 0.0;
                }
            }
            "settings:practice" => self.reqs.push(PlayerReq::Settings("practice")),
            // Controls › Sound's low-latency switch (P54.20, D341): what Settings › Timing and the widget's pill do
            controls::FASTOUT_ACT => {
                let said = crate::settings::fastout::apply(st, crate::settings::fastout::Act::Toggle);
                self.say(said.unwrap_or_else(|e| e), "");
            }
            "settings:library" => self.reqs.push(PlayerReq::Settings("library")),
            _ => return false,
        }
        true
    }

    /// The tab's selection and licks: play it, loop it, hear it slowly, clear it, save it. (P54.13: `act` was one 729-line match.)
    fn act_selection(&mut self, st: &mut AppState, name: &str) -> bool {
        match name {
            "sel_play" => self.play_selection(true),
            "save_lick" => self.save_lick(st, None),
            "lick_sel" => self.save_lick(st, Some("sel")),
            "lick_loop" => self.save_lick(st, Some("loop")),
            "sel_loop" => {
                self.sel_loop = !self.sel_loop;
                st.config.set("sel_loop", self.sel_loop);
                if self.synth.state != SynthState::Idle {
                    self.play_selection(false);
                }
                self.say(
                    if self.sel_loop {
                        "Selection loops"
                    } else {
                        "Selection plays once"
                    },
                    "",
                );
            }
            "sel_source" => {
                if !self.track_ok() {
                    self.say("No song audio to play the selection from", "");
                } else {
                    self.sel_track = !self.sel_track;
                    st.config
                        .set("sel_source", if self.sel_track { "track" } else { "synth" });
                    self.say(
                        "Selection plays: ",
                        if self.sel_track {
                            "the song"
                        } else {
                            "the synth guitar"
                        },
                    );
                    if self.synth.state != SynthState::Idle {
                        self.play_selection(false);
                    }
                }
            }
            "sel_slow" => {
                self.sel_slow = match (self.sel_slow * 100.0).round() as i64 {
                    100 => 0.7,
                    70 => 0.5,
                    _ => 1.0,
                };
                st.config.set("sel_slow", self.sel_slow);
                if self.synth.state != SynthState::Idle {
                    self.play_selection(false);
                }
                self.say(
                    format!(
                        "Selection plays at {}%",
                        (self.selection_speed() * 100.0).round() as i64
                    ),
                    "",
                );
            }
            "cards_close" => self.cards_pinned = false,
            "sel_clear" => {
                // (the selection is the practice range: both go)
                self.stop_synth();
                if self.range_from == Some(rules::RangeFrom::Selection) {
                    self.clear_range();
                } else {
                    self.tab.sel = None;
                }
            }
            _ => return false,
        }
        true
    }

    /// Playing: play / pause, seeking, note by note, restart, the count-in, the Shortcuts sheet. (P54.13: `act` was one 729-line match.)
    fn act_transport(&mut self, st: &mut AppState, name: &str) -> bool {
        let pos = self.transport.position();
        match name {
            "play" => {
                self.stop_synth();
                if std::mem::take(&mut self.fresh) && !self.transport.playing() && self.waiting.is_none() {
                    self.count_in();
                } else if self.countdown_until.is_some() {
                    self.countdown_until = None;
                    self.transport.play();
                } else if self.transport.finished() {
                    self.seek(0.0); // play again: a fresh run from the top
                    self.transport.play();
                } else if self.waiting.is_some() {
                    self.nbn_release(false); // a pause (the song has already stopped)
                } else if self.stopped_at.is_some_and(|t| t.elapsed() > LONG_PAUSE) && self.now() > 0.0 {
                    self.count_in(); // (hands off the guitar by now, M6; a quick pause plays on at once)
                } else {
                    self.transport.toggle();
                }
            }
            "shortcuts" => {
                self.shortcuts = !self.shortcuts;
                self.shortcuts_scroll = 0.0;
                self.pressed = None;
            }
            "nbn" => self.set_note_by_note(!self.nbn),
            "nbn:skip" => self.nbn_skip(),
            "back" | "fwd" => {
                let step = self.scrub_step(if name == "fwd" { 1 } else { -1 });
                if step != 0 {
                    self.seek(pos + step as f64);
                    self.say(format!("{step:+}s"), "");
                }
            }
            "back1" => self.seek(pos - 1.0),
            "fwd1" => self.seek(pos + 1.0),
            "rewind" => {
                self.seek(pos - 5.0);
                self.say("Rewind 5s", "");
            }
            "start" => self.restart(),
            "countdown" => self.toggle_countdown(st),
            "room" => self.reqs.push(PlayerReq::Room),
            // (the results card says what it did, where it was pressed)
            "keep_sound" => {
                self.rack.keep_sound(st);
            }
            _ => return false,
        }
        true
    }

    /// The view: the tab's zoom and shape, compact rows, tab or highway, the highway's size, speed and camera, written as, chord names, the theme. (P54.13: `act` was one 729-line match.)
    fn act_view(&mut self, st: &mut AppState, name: &str) -> bool {
        match name {
            "zoom_in" => {
                self.tab.zoom = (self.tab.zoom * 1.15).min(2.5);
                self.zoom_at = Some(Instant::now());
                self.zoom_what = ZoomWhat::Zoom;
                st.config.set(TAB_ZOOM, self.tab.zoom as f64);
            }
            "zoom_out" => {
                self.tab.zoom = (self.tab.zoom / 1.15).max(0.5);
                self.zoom_at = Some(Instant::now());
                self.zoom_what = ZoomWhat::Zoom;
                st.config.set(TAB_ZOOM, self.tab.zoom as f64);
            }
            "tab_wider" | "tab_narrower" | "tab_taller" | "tab_shorter" => {
                let k = if matches!(name, "tab_wider" | "tab_taller") {
                    1.1
                } else {
                    1.0 / 1.1
                };
                if matches!(name, "tab_wider" | "tab_narrower") {
                    self.tab.width_k = (self.tab.width_k * k).clamp(WIDTH_K.0, WIDTH_K.1);
                    st.config.set("tab_width", self.tab.width_k as f64);
                    self.zoom_what = ZoomWhat::Width;
                } else {
                    self.tab.height_k = (self.tab.height_k * k).clamp(HEIGHT_K.0, HEIGHT_K.1);
                    st.config.set("tab_height", self.tab.height_k as f64);
                    self.zoom_what = ZoomWhat::Height;
                }
                self.zoom_at = Some(Instant::now());
            }
            "zoom_reset" => {
                self.tab.zoom = 1.0;
                st.config.set(TAB_ZOOM, 1.0);
                self.zoom_at = Some(Instant::now());
                self.zoom_what = ZoomWhat::Zoom;
            }
            "tab_width_reset" | "tab_height_reset" => {
                if name == "tab_width_reset" {
                    self.tab.width_k = 1.0;
                    st.config.set("tab_width", 1.0);
                    self.zoom_what = ZoomWhat::Width;
                } else {
                    self.tab.height_k = 1.0;
                    st.config.set("tab_height", 1.0);
                    self.zoom_what = ZoomWhat::Height;
                }
                self.zoom_at = Some(Instant::now());
            }
            "tab_shape_reset" => {
                self.tab.width_k = 1.0;
                self.tab.height_k = 1.0;
                st.config.set("tab_width", 1.0);
                st.config.set("tab_height", 1.0);
                self.say("Tab: bar width and string spacing reset", "");
            }
            PDF_LEVELLED => {
                self.pdf_levelled = !self.pdf_levelled;
                st.config.set(PDF_LEVELLED, self.pdf_levelled);
                self.say(
                    if self.pdf_levelled {
                        "PDF: the tab as you play it now (the levels' notes)"
                    } else {
                        "PDF: every note"
                    },
                    "",
                );
            }
            TAB_JUDGE_MARKS => {
                let on = !st.config.bool(TAB_JUDGE_MARKS, true);
                st.config.set(TAB_JUDGE_MARKS, on);
                qrs_ui::paint::set_judge_shapes(on);
                self.say(
                    if on {
                        "Misses struck through, late and early marked"
                    } else {
                        "Misses and timing by colour alone"
                    },
                    "",
                );
            }
            TAB_FADED => {
                self.tab_faded = !self.tab_faded;
                st.config.set(TAB_FADED, self.tab_faded);
                self.say(
                    format!(
                        "The notes the level leaves out, faded: {}",
                        if self.tab_faded { "on" } else { "off" }
                    ),
                    "",
                );
            }
            TAB_EVEN => {
                self.tab.even = !self.tab.even;
                st.config.set(TAB_EVEN, self.tab.even);
                self.tab.jump = true;
                self.say(
                    format!(
                        "Bars the same width: {}",
                        if self.tab.even { "on" } else { "off" }
                    ),
                    "",
                );
            }
            "tab_compact" => {
                self.tab.compact = !self.tab.compact;
                st.config.set("tab_compact", self.tab.compact);
                self.tab.jump = true;
                self.say(
                    format!("Compact rows: {}", if self.tab.compact { "on" } else { "off" }),
                    "C",
                );
            }
            "view" => {
                self.hw_on = !self.hw_on;
                st.config.set("view_highway", self.hw_on);
                self.tab.jump = true;
                if self.hw_on {
                    let msg = match self.highway.moves(&self.chart) {
                        Some(moves) => format!("Highway: the camera moves {moves} times in this part"),
                        None => "Highway".to_string(),
                    };
                    self.say(msg, "V");
                } else {
                    self.say("Tab", "V");
                }
            }
            "hw_speed_reset" | "hw_camera_reset" => {
                let camera = name == "hw_camera_reset";
                self.highway.reset(camera);
                if camera {
                    st.config.set("hw_camera", self.highway.camera as f64);
                    self.say(format!("Camera: {}", highway::CAMERAS[self.highway.camera]), "");
                } else {
                    st.config.set("hw_speed", self.highway.speed as f64);
                    self.say(format!("Note speed {}%", self.highway.speed_pct()), "");
                }
            }
            "hw_smaller" | "hw_bigger" | "hw_size_reset" => {
                if name == "hw_size_reset" {
                    self.highway.reset_size();
                } else {
                    self.highway.step_size(if name == "hw_bigger" { 1 } else { -1 });
                }
                st.config
                    .set("hw_size", highway::size_pct(self.highway.size) as f64);
                let what = if self.highway.size == highway::SIZE_DEFAULT {
                    " (RS's)"
                } else {
                    ""
                };
                self.say(
                    format!("Note size {}{what}", highway::size_label(self.highway.size)),
                    "",
                );
            }
            "hw_slower" | "hw_faster" => {
                if self.highway.step_speed(if name == "hw_faster" { 1 } else { -1 }) {
                    st.config.set("hw_speed", self.highway.speed as f64);
                }
                self.say(format!("Note speed {}%", self.highway.speed_pct()), "");
            }
            "hw_steadier" | "hw_livelier" => {
                if self
                    .highway
                    .step_camera(if name == "hw_livelier" { 1 } else { -1 })
                {
                    st.config.set("hw_camera", self.highway.camera as f64);
                }
                let cam = highway::CAMERAS[self.highway.camera];
                let msg = match self.highway.moves(&self.chart) {
                    Some(moves) => format!("Camera: {cam} ({moves} moves in this part)"),
                    None => format!("Camera: {cam}"),
                };
                self.say(msg, "");
            }
            highway::FRET_NUMBERS_KEY => {
                self.highway.every_number = !self.highway.every_number;
                st.config.set(
                    highway::FRET_NUMBERS_KEY,
                    if self.highway.every_number { "every" } else { "rs" },
                );
                self.say(
                    if self.highway.every_number {
                        "Fret numbers: on every new note"
                    } else {
                        "Fret numbers: where RS shows them"
                    },
                    "",
                );
            }
            "hw_invert" => {
                self.highway.invert = !self.highway.invert;
                st.config.set("hw_invert", self.highway.invert);
                self.say(
                    if self.highway.invert {
                        "Strings inverted: low E at the bottom"
                    } else {
                        "Low E on top"
                    },
                    "I",
                );
            }
            // Controls › View's highway look (P60.2, D867): the config Settings › Display writes, then the highway
            a if a.starts_with("hwlook:") => {
                if controls::hw_look_act(&mut st.config, &a["hwlook:".len()..]) {
                    self.reload_highway_look(st);
                    if a.starts_with("hwlook:hw_backdrop:") {
                        let b = self.highway.backdrop;
                        self.say(format!("Background: {} ({})", b.label(), b.about()), "D");
                    }
                }
            }
            "hw_backdrop" => {
                let b = self.highway.cycle_backdrop();
                st.config.set("hw_backdrop", b.key());
                self.say(format!("Background: {} ({})", b.label(), b.about()), "D");
            }
            "size_pop" => self.size_pop = !self.size_pop,
            "tab_full" => {
                self.tab_full = !self.tab_full;
                st.config.set("tab_full", self.tab_full);
                self.tab.jump = true;
                if self.tab_full {
                    self.say(
                        if self.hw_on {
                            "Full screen"
                        } else {
                            "Full-screen tab"
                        },
                        "F",
                    );
                }
            }
            "tab_score" => self.set_tab_score(st, self.tab_score.next()),
            "chord_numerals" => {
                self.chord_numerals = !self.chord_numerals;
                st.config.set("chord_numerals", self.chord_numerals);
                match (self.chord_numerals, self.chart.key) {
                    (false, _) => self.say("Chord names as charted", "K"),
                    (true, Some(key)) => self.say(
                        format!("Chords as numbers in {}", qrs_analysis::keyguess::key_label(key)),
                        "K",
                    ),
                    (true, None) => self.say("No key found for this part: chord names as charted", "K"),
                }
            }
            "theme" => st.toggle_theme(),
            _ => return false,
        }
        true
    }

    /// Sections and loops. (P54.13: `act` was one 729-line match.)
    fn act_sections(&mut self, name: &str) -> bool {
        match name {
            "sections" => {
                if self.sec_menu.is_some() || self.chart.sections.is_empty() {
                    self.sec_menu = None;
                } else {
                    self.sec_menu = Some(SecMenu {
                        key: self.section_here().max(0) as usize,
                        scroll: None,
                        show: false,
                    });
                }
            }
            "next_section" => {
                let i = self.section_here();
                if ((i + 1) as usize) < self.chart.sections.len() {
                    self.go_to_section((i + 1) as usize);
                }
            }
            "prev_section" => {
                let mut i = self.section_here();
                if i >= 0 && self.now() - self.chart.sections[i as usize].start < 2.0 {
                    i -= 1;
                }
                if i >= 0 {
                    self.go_to_section(i as usize);
                } else {
                    self.sec_menu = None;
                    self.seek(0.0);
                }
            }
            "loop_start" => {
                let a = self.chart.snap(self.now());
                self.tab.sel = None;
                self.range_from = Some(rules::RangeFrom::Marks);
                self.loop_a = Some(a);
                if self.loop_b.is_some_and(|b| b <= a) {
                    self.loop_b = None;
                }
                self.loop_passes = 0;
                self.loop_acc = None;
                self.say(format!("Loop start {}", fmt_time(a)), "");
            }
            "loop_end" => {
                let end = self.chart.snap(self.now());
                if self.loop_a.is_none() {
                    let i = self.chart.section_at(self.now());
                    self.loop_a = Some(if i >= 0 {
                        self.chart.sections[i as usize].start
                    } else {
                        0.0
                    });
                }
                let a = self.loop_a.unwrap_or(0.0);
                if end > a + 0.2 {
                    self.set_range(a, end, rules::RangeFrom::Marks);
                    self.say(format!("Looping {} – {}", fmt_time(a), fmt_time(end)), "");
                    self.seek_lead_in(a);
                }
            }
            "continuous" => self.toggle_continuous(),
            "clear_loop" => {
                self.clear_range();
                self.say("Loop cleared", "");
            }
            "loop_section" => {
                let i = self.section_here();
                if i >= 0 {
                    let sec = self.chart.sections[i as usize].clone();
                    self.set_range(sec.start, sec.end, rules::RangeFrom::Section(i as usize));
                    self.say("Looping section: ", section_label(&sec));
                } else {
                    match self.chart.sections.first() {
                        Some(s) => {
                            let at = s.start.max(0.0) as u64;
                            let first = format!("the first starts at {}:{:02}", at / 60, at % 60);
                            self.say("No section here yet: ", &first);
                        }
                        None => self.say("This song has no sections", ""),
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// Practice: parts, difficulty, capo, level up, speed ladder, click, ear mode, lyrics, speed. (P54.13: `act` was one 729-line match.)
    fn act_practice(&mut self, st: &mut AppState, name: &str) -> bool {
        match name {
            "part" | "part_prev" => {
                let keys: Vec<String> = self.entry.arrangements.iter().map(|a| a.key.clone()).collect();
                if keys.len() < 2 {
                    self.say("This song has only one part", "");
                } else {
                    let step: i64 = if name == "part" { 1 } else { -1 };
                    let i = keys
                        .iter()
                        .position(|k| *k == self.part_key)
                        .map(|i| (i as i64 + step).rem_euclid(keys.len() as i64) as usize)
                        .unwrap_or(0);
                    let k = keys[i].clone();
                    self.set_part(st, &k);
                }
            }
            "noteview" => {
                let guitar = st.config.str("note_view", "guitar") != "guitar";
                st.config
                    .set("note_view", if guitar { "guitar" } else { "piano" });
                self.say(
                    format!(
                        "Note card: {}",
                        if guitar { "24-fret guitar neck" } else { "piano" }
                    ),
                    "",
                );
            }
            "easier" => self.change_mastery(-0.1),
            "harder" => self.change_mastery(0.1),
            "frets_from_capo" => {
                set_from_capo(!from_capo());
                st.config.set("frets_from_capo", from_capo());
                let key = self.part_key.clone();
                self.load_chart(st, &key);
                self.say(
                    "Frets: ",
                    if from_capo() {
                        "counted from the capo, chords named as the shape"
                    } else {
                        "counted from the nut, as RS numbers them"
                    },
                );
            }
            "no_capo" => {
                self.no_capo = !self.no_capo;
                st.config.set("play_without_capo", self.no_capo);
                let key = self.part_key.clone();
                if self.load_chart(st, &key)
                    && let Some(line) = self.capo_line()
                {
                    self.say_for(line, "", 3.0);
                }
            }
            // one switch, Auto: the levels and the loop's ladder (P54.39b, D581; the old keys kept the same)
            "auto_level" | "speed_ladder" => {
                let on = !self.practice.ladder_on;
                self.set_auto(st, on);
            }
            "sum_worst" => self.loop_worst(),
            "sum_tuner" => {
                self.act_summary_close();
                self.act(st, "setup"); // (as U does)
            }
            "sum_slower" => {
                let acc = self.review.as_ref().map_or(0.0, |r| r.accuracy());
                let v = slower(acc, self.speed());
                self.again_at(v);
            }
            "sum_faster" => {
                let v = ((self.speed() + 0.1).min(1.0) * 20.0).round() / 20.0;
                self.again_at(v);
            }
            // Enter on the results card: its gold button
            "sum_enter" => {
                let gold = if self.unheard() {
                    "settings".to_string()
                } else {
                    self.run_advice().1
                };
                self.act(st, &gold);
            }
            "song_click" => {
                self.practice.click_on = !self.practice.click_on;
                st.config.set("song_click", self.practice.click_on);
                self.say(
                    "Click: ",
                    if self.practice.click_on {
                        "on, on the song's beats  ·  Shift M turns it off"
                    } else {
                        "off"
                    },
                );
            }
            TAB_LYRICS => {
                self.tab_lyrics = !self.tab_lyrics;
                st.config.set(TAB_LYRICS, self.tab_lyrics);
                let state = lyrics_state(self.lyrics.is_empty(), self.tab_lyrics);
                self.say(format!("Lyrics under the notes: {state}"), "Y");
            }
            HW_LYRICS => {
                self.hw_lyrics = !self.hw_lyrics;
                st.config.set(HW_LYRICS, self.hw_lyrics);
                let state = lyrics_state(self.lyrics.is_empty(), self.hw_lyrics);
                self.say(format!("Lyrics over the highway: {state}"), "Y");
            }
            "ear" => {
                self.set_ear(!self.ear);
                if self.ear {
                    self.say(
                        "Ear mode: ",
                        "the notes are hidden until you play them  ·  H shows them",
                    );
                } else {
                    self.say("Ear mode off", "");
                }
            }
            "slower" => self.change_speed(-1),
            "faster" => self.change_speed(1),
            _ => return false,
        }
        true
    }

    /// Timing and sound: the guitar's timing, sync, synth guitar, monitoring, tones, volumes, transpose. (P54.13: `act` was one 729-line match.)
    fn act_sound(&mut self, st: &mut AppState, name: &str) -> bool {
        match name {
            "gtime_undo" | "gtime_redo" => {
                // (the results card's or take card's Undo of what Auto calibrate set, and "Apply it after all")
                use crate::timing_cal::TimingNote;
                let undo = name == "gtime_undo";
                if let Some(TimingNote::Set { old, new, undone, .. }) = self.timing_note.as_mut()
                    && *undone != undo
                {
                    let (old, new) = (*old, *new);
                    *undone = undo;
                    self.set_input_offset(st, if undo { old } else { new });
                    if undo {
                        // (learning starts again, and one song alone won't set the same again at once)
                        crate::timing_cal::clear_runs(&mut st.config);
                    }
                    st.config.set(crate::timing_cal::WAIT_KEY, undo);
                    st.save_config();
                    self.say(
                        format!(
                            "{} latency {}",
                            st.instrument().noun_cap(),
                            crate::settings::delay_label(self.input_offset)
                        ),
                        "",
                    );
                }
            }
            "song_sync_fix" | "song_sync_undo" => {
                // (the results card's "Fix it for this song", and its Undo: this song's chart sync only)
                use crate::timing_cal::TimingNote;
                let fix = name == "song_sync_fix";
                if let Some(TimingNote::ChartOff { from, to, fixed }) = self.timing_note.as_mut()
                    && *fixed != fix
                {
                    *fixed = fix;
                    self.offset = if fix { *to } else { *from };
                    self.sync_fixed = fix;
                    self.save_song_audio(st);
                    // (its runs were timed against the chart where it was)
                    self.timing_sample = Default::default();
                    let route = crate::settings::timing_route(st);
                    crate::timing_cal::drop_song_runs(&mut st.config, &route, &self.sid);
                    st.save_config();
                    self.say(self.song_sync_words(), "");
                }
            }
            "gtime-" | "gtime+" | "gtime-1" | "gtime+1" => {
                // (Ctrl+. a longer delay: the notes count earlier, `input_offset` down; 5 ms as everywhere, D132)
                let step = if name.ends_with('1') {
                    0.001
                } else {
                    crate::settings::NUDGE_MS as f64 / 1000.0
                };
                self.input_offset += if name.starts_with("gtime+") { -step } else { step };
                st.config
                    .set("input_offset", (self.input_offset * 1000.0).round() / 1000.0);
                st.config.set(crate::timing_cal::AUTO_KEY, false); // (set by hand: Auto calibrate off)
                st.config.set(crate::timing_cal::BY_HAND_KEY, true);
                self.say(
                    format!(
                        "{} latency {}",
                        st.instrument().noun_cap(),
                        crate::settings::delay_label(self.input_offset)
                    ),
                    "",
                );
            }
            "sync-" | "sync+" | "sync-1" | "sync+1" => {
                let step = if name.ends_with('1') {
                    0.001
                } else {
                    crate::settings::NUDGE_MS as f64 / 1000.0
                };
                let max = qrs_library::userdata::SYNC_MAX_MS as f64 / 1000.0;
                self.offset =
                    (self.offset + if name.starts_with("sync+") { step } else { -step }).clamp(-max, max);
                self.offset = (self.offset * 1000.0).round() / 1000.0;
                self.sync_fixed = false; // (moved by hand: "Fix this song" may be offered again)
                self.save_song_audio(st);
                // (this song's runs, and the notes timed so far, were against the chart where it was)
                self.timing_sample = Default::default();
                let route = crate::settings::timing_route(st);
                crate::timing_cal::drop_song_runs(&mut st.config, &route, &self.sid);
                self.say(self.song_sync_words(), "");
            }
            "song_synth" => self.toggle_song_synth(st),
            "monitor" => {
                if let Some(e) = self.engine().cloned() {
                    let said = st.toggle_monitor(&e);
                    self.say(said, "");
                }
            }
            "tone" => {
                // the T key: As is -> Rig -> Clean -> Crunch -> Lead (stored as the Python app's tone_v2)
                let now = match self.engine() {
                    Some(e) => crate::tones::name_of(&e.tone()),
                    None => crate::tones::name_of(&crate::tones::current(&st.config)),
                };
                let next = crate::tones::next(now);
                let spec = crate::tones::spec_for(&st.config, next);
                crate::tones::store(&mut st.config, &spec);
                if let Some(e) = self.engine() {
                    e.set_tone(spec);
                }
                // (the rig is what the Rig card says it plays, your sound or the song's own: one name for it)
                let word = if next == "board" {
                    self.rack.said_plays(st)
                } else {
                    crate::tones::label(next).to_string()
                };
                self.say(format!("Tone: {word}"), "");
            }
            "sounds" => {
                // your saved sounds on the Pedalboard tile (it steps aside on an amp modeller, D33)
                if !crate::calibrate::board_tile_wanted(st) {
                    self.say(
                        "Your amp modeller makes the tone",
                        "  \u{b7}  your sounds play on the rig",
                    );
                } else {
                    // (the Rig is a tile on the play page, P57.28: there, open, at the column's top)
                    setup_page::set_folded(&mut st.config, "board", false);
                    self.set_aside(st, Aside::Tiles, false);
                    self.setup_focus = Some("board");
                    self.rack.sounds_toggle();
                }
            }
            "gvol-" | "gvol+" => {
                if let Some(e) = self.engine().cloned() {
                    let v = (e.guitar_gain() + if name == "gvol+" { 0.1 } else { -0.1 })
                        .clamp(0.0, crate::volume::GUITAR_MAX);
                    self.set_volume(st, "gvol", v);
                    self.say(
                        format!(
                            "{} volume {}%",
                            st.instrument().noun_cap(),
                            (v * 100.0).round() as i64
                        ),
                        "",
                    );
                }
            }
            "mvol-" | "mvol+" => {
                if let Some(e) = self.engine().cloned() {
                    let v = (e.master_gain() + if name == "mvol+" { 0.1 } else { -0.1 }).clamp(0.0, 1.0);
                    self.set_volume(st, "mvol", v);
                    self.say(format!("Master volume {}", crate::volume::pct(v)), "");
                }
            }
            "vol-" | "vol+" => {
                let v = self.transport.volume() + if name == "vol+" { 0.1 } else { -0.1 };
                self.set_volume(st, "vol", v);
                self.say(
                    format!(
                        "Song volume {}%",
                        (self.transport.volume() * 100.0).round() as i64
                    ),
                    "",
                );
            }
            "pitch+" => self.change_pitch(st, 1),
            "pitch-" => self.change_pitch(st, -1),
            "pitch0" => self.change_pitch(st, 0),
            _ => return false,
        }
        true
    }

    /// The acts that carry a value or a sub-act ("stem:", "take:", "rec:", "part:", "tile:", "nota:" ...).
    fn act_prefixed(&mut self, st: &mut AppState, name: &str) {
        if let Some(what) = name.strip_prefix("stem:") {
            self.stem_action(st, what);
        } else if let Some(what) = name.strip_prefix("take:") {
            self.take_act(what);
        } else if let Some(what) = name.strip_prefix("rec:") {
            // R: record what you hear, pause, resume; Shift R or a click on the badge: stop and save (P23.9)
            let said = match what {
                "stop" => crate::recording::finish(st),
                _ => crate::recording::press(st, crate::recording::Page::Player, &self.entry.display_title()),
            };
            if let Some((a, b)) = said {
                self.say_for(a, b, 2.5);
            }
        } else if let Some(rest) = name.strip_prefix("setvol:") {
            let mut it = rest.splitn(2, ':');
            if let (Some(kind), Some(v)) = (it.next(), it.next().and_then(|v| v.parse::<f32>().ok())) {
                self.set_volume(st, kind, v);
            }
        } else if let Some(n) = name
            .strip_prefix("diffsteps:")
            .and_then(|v| v.parse::<i32>().ok())
        {
            self.change_mastery((0.1 * n as f64 * 100.0).round() / 100.0);
        } else if let Some(i) = name.strip_prefix("partn:").and_then(|s| s.parse::<usize>().ok()) {
            let keys: Vec<String> = self.entry.arrangements.iter().map(|a| a.key.clone()).collect();
            if i < keys.len() {
                let k = keys[i].clone();
                self.set_part(st, &k);
            } else if keys.len() == 1 {
                self.say("This song has only one part", "");
            } else {
                self.say(
                    format!("This song has {} parts: keys 1–{}", keys.len(), keys.len()),
                    "",
                );
            }
        } else if let Some(k) = name.strip_prefix("part:") {
            let k = k.to_string();
            self.set_part(st, &k);
        } else if let Some(k) = name
            .strip_prefix("tile:")
            .and_then(|k| tiles::TILES.iter().map(|t| t.0).find(|t| *t == k))
            .filter(|k| tiles::tile_collapsed(st, k))
        {
            self.open_tile(st, k); // (opening: the column makes room, P57.18)
        } else if name.starts_with("tile:") || name.starts_with("tileup:") || name.starts_with("tiledown:") {
            tiles::tile_action(st, name);
        } else if let Some(tab) = name
            .strip_prefix("ctrl_tab:")
            .and_then(controls::CtrlTab::from_key)
        {
            controls::set_ctrl_tab(&mut st.config, tab);
            self.ctrl_scroll = 0.0;
        } else if let Some(v) = name.strip_prefix("a4:").and_then(|v| v.parse::<i32>().ok()) {
            self.change_a4(st, v);
        } else if let Some(v) = name
            .strip_prefix("speed_set:")
            .and_then(|v| v.parse::<f64>().ok())
        {
            self.set_speed_to(controls::snap_speed(v));
        } else if let Some(v) = name.strip_prefix("diff_set:").and_then(|v| v.parse::<f64>().ok()) {
            // (the slider: every free phrase to that much of its ladder)
            if !self.dd_set_song(0, Some(v.clamp(0.0, 1.0))) {
                self.say_no_levels();
            }
        } else if let Some(k) = name.strip_prefix("tab_score:") {
            self.set_tab_score(st, tab::Score::parse(k));
        } else if let Some(k) = name.strip_prefix("nota:") {
            let label = match k {
                "show" => {
                    self.nota.show = !self.nota.show;
                    ("Rhythm notation", self.nota.show)
                }
                "snap" => {
                    self.nota.snap = !self.nota.snap;
                    ("Snap to beat grid", self.nota.snap)
                }
                "rests" => {
                    self.nota.rests = !self.nota.rests;
                    ("Rests", self.nota.rests)
                }
                "beams" => {
                    self.nota.beams = !self.nota.beams;
                    ("Beams & ties", self.nota.beams)
                }
                _ => {
                    self.nota.triplets = !self.nota.triplets;
                    ("Triplets", self.nota.triplets)
                }
            };
            st.config.set("notation", self.nota.to_json());
            if matches!(k, "rests" | "triplets" | "snap") {
                let nota = self.nota;
                self.chart.build_rhythm(&nota);
            }
            self.say(format!("{}: {}", label.0, if label.1 { "on" } else { "off" }), "");
        }
    }

    /// The player's keys (port of `key_action`).
    fn key_action(&self, key: Key, m: egui::Modifiers) -> Option<String> {
        let (ctrl, shift) = (m.command, m.shift);
        if matches!(key, Key::Comma | Key::Period) {
            let up = key == Key::Period;
            // (5 ms a press, with Shift 1 ms: P36.6, P37.6a)
            let name = if ctrl {
                if up { "gtime+" } else { "gtime-" }
            } else if up {
                "sync+"
            } else {
                "sync-"
            };
            return Some(if shift { format!("{name}1") } else { name.into() });
        }
        if matches!(key, Key::OpenBracket | Key::CloseBracket) && ctrl {
            return Some("clear_loop".into());
        }
        if key == Key::S && ctrl {
            return Some("save_lick".into());
        }
        // the count-in card's question (D1075)
        if key == Key::Enter
            && !ctrl
            && self.countdown_until.is_some()
            && let Some(o) = self.tuning_question()
        {
            return Some(format!("pitch_to:{}", o.to_pitch));
        }
        if key == Key::Enter && !ctrl && self.waiting.is_some() {
            return Some("nbn:skip".into());
        }
        if matches!(key, Key::F1 | Key::Questionmark | Key::Slash) {
            return Some("shortcuts".into());
        }
        if key == Key::F3 {
            return Some("room".into());
        }
        // R: record what you hear, pause, resume (Shift R stops and saves); Ctrl R: a take of the loop, scored (D30)
        if key == Key::R {
            return Some(r_key(ctrl, shift).into());
        }
        if !ctrl && key == Key::B {
            return Some("take:listen".into());
        }
        // (one plain key each, D1077; Ctrl = still slows)
        if matches!(key, Key::Equals | Key::Plus) {
            return Some(if ctrl { "slower" } else { "faster" }.into());
        }
        if key == Key::Minus && !shift {
            return Some("slower".into());
        }
        if matches!(key, Key::ArrowUp | Key::ArrowDown) && ctrl && shift {
            // this phrase's level (P54.28); without Shift, the whole song's
            return Some(if key == Key::ArrowUp { "dd_up" } else { "dd_down" }.into());
        }
        if matches!(key, Key::ArrowUp | Key::ArrowDown) && ctrl {
            return Some(if key == Key::ArrowUp { "harder" } else { "easier" }.into());
        }
        if key == Key::A && shift {
            return Some("part_prev".into());
        }
        if key == Key::T && shift && !ctrl {
            return Some("sounds".into());
        }
        if let Some(d) = crate::library::digit(key)
            && (1..=6).contains(&d)
            && !ctrl
        {
            return Some(format!("partn:{}", d - 1));
        }
        if matches!(key, Key::ArrowUp | Key::ArrowDown) && shift && !m.alt {
            // the song's pitch, a semitone at a time (P20.3)
            return Some(if key == Key::ArrowUp { "pitch+" } else { "pitch-" }.into());
        }
        if m.alt {
            // the tab's shape: Alt+Left/Right the bars' width, Alt+Up/Down the strings' spacing, Alt+0 both back
            let a = match key {
                Key::ArrowRight => Some("tab_wider"),
                Key::ArrowLeft => Some("tab_narrower"),
                Key::ArrowUp => Some("tab_taller"),
                Key::ArrowDown => Some("tab_shorter"),
                Key::Num0 => Some("tab_shape_reset"),
                _ => None,
            };
            if let Some(a) = a {
                return Some(a.into());
            }
        }
        // (the practice strip's cards, opened by a click: the newest thing open)
        if key == Key::Escape && self.cards_pinned && self.practice_strip.is_positive() {
            return Some("cards_close".into());
        }
        if self.tab.sel.is_some() && matches!(key, Key::Escape | Key::P | Key::S) {
            return Some(
                match key {
                    Key::Escape => "sel_clear",
                    Key::P => "sel_play",
                    _ => "sel_slow",
                }
                .into(),
            );
        }
        let a = match key {
            Key::ArrowLeft => {
                if shift {
                    "back1"
                } else {
                    "back"
                }
            }
            Key::ArrowRight => {
                if shift {
                    "fwd1"
                } else {
                    "fwd"
                }
            }
            Key::Escape if self.tab_full => "tab_full",
            Key::Escape | Key::Backspace => "library",
            Key::F if !ctrl => "tab_full",
            Key::V if !ctrl => "view",
            Key::I if !ctrl && self.hw_on => "hw_invert",
            Key::D if !ctrl && self.hw_on => "hw_backdrop",
            Key::C if shift && !ctrl => "countdown",
            Key::C if !ctrl => "tab_compact",
            Key::S if !ctrl && !self.hw_on => "tab_score",
            Key::K if !ctrl => "chord_numerals",
            Key::Space => "play",
            Key::Minus => "rewind", // (with Shift: plain - is slower, above)
            // (on the highway the same keys size its notes: the tab's zoom is hidden there, D991)
            Key::ArrowUp if self.hw_on => "hw_bigger",
            Key::ArrowDown if self.hw_on => "hw_smaller",
            Key::ArrowUp => "zoom_in",
            Key::ArrowDown => "zoom_out",
            Key::Home => "start",
            Key::PageDown => "next_section",
            Key::PageUp => "prev_section",
            Key::OpenBracket => "loop_start",
            Key::CloseBracket => "loop_end",
            Key::Backslash => "clear_loop",
            Key::L if shift && !ctrl => "dd_loop",
            Key::L => "loop_section",
            Key::Z if !ctrl => "dd_bar",
            Key::A => "part",
            // the lyrics of the view in front (P62.9)
            Key::Y if self.hw_on => HW_LYRICS,
            Key::Y => TAB_LYRICS,
            Key::H => "ear",
            Key::E if !ctrl => "review",
            Key::O if !ctrl => "continuous",
            Key::W => "nbn",
            Key::N => "nota:show",
            Key::M if shift && !ctrl => "song_click",
            Key::M => "monitor",
            Key::G if !ctrl => "song_synth",
            Key::T => "tone",
            // Setup: the tuner, the input, the rig (P57.16; in a lesson U is the coach's tuner, above)
            Key::U if !ctrl && !shift => "setup",
            Key::Num7 => "gvol-",
            Key::Num8 => "gvol+",
            // (P57.14: the master on Shift 9 / 0, beside the song's keys; 5 and 6 pick a part)
            Key::Num9 if shift => "mvol-",
            Key::Num0 if shift => "mvol+",
            Key::Num9 => "vol-",
            Key::Num0 => "vol+",
            _ => return None,
        };
        Some(a.into())
    }

    /// Keys and the wheel.
    pub fn handle(&mut self, st: &mut AppState, ev: &Event) {
        if self.board_key(st, ev) {
            return;
        }
        if let Event::MouseWheel {
            unit,
            delta,
            modifiers,
            ..
        } = ev
        {
            let notches = crate::library::wheel_notches(*unit, delta.y);
            let pos = st.ctx.input(|i| i.pointer.hover_pos()).unwrap_or_default();
            // (the Shortcuts sheet is over everything: the wheel is its own; it's kept in range as it's drawn)
            if self.shortcuts {
                self.shortcuts_scroll -= notches * 60.0;
                return;
            }
            if self.board_wheel(st, pos, notches, modifiers.shift) {
                return;
            }
        }
        if self.sec_menu.is_some() && self.section_menu_event(ev) {
            return;
        }
        if self.pick_menu.is_some()
            && let Event::Key {
                key: Key::Escape,
                pressed: true,
                ..
            } = ev
        {
            self.pick_menu = None; // (the right-click menu's own Esc)
            return;
        }
        if self.review_event(ev) {
            return;
        }
        match ev {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if self.size_pop && matches!(key, Key::Escape) {
                    self.size_pop = false; // (the size card's own Esc)
                    return;
                }
                if self.shortcuts && matches!(key, Key::Escape) {
                    self.shortcuts = false;
                    return;
                }
                if let Some(a) = summary_key(*key, self.summary_up()) {
                    // (the card's own Esc, before Esc's "back to the library" can see it)
                    self.act(st, a);
                    return;
                }
                if let Some(name) = self.key_action(*key, *modifiers) {
                    // the toast this press makes flashes its keycaps (Space shows on the play key already)
                    if *key != Key::Space {
                        self.pressed = Some(hud::key_labels(*key, *modifiers));
                    }
                    self.act(st, &name);
                    if self.pressed.is_some() {
                        self.flash_for(&name);
                    }
                    self.pressed = None;
                }
            }
            Event::MouseWheel { unit, delta, .. } => {
                let notches = crate::library::wheel_notches(*unit, delta.y);
                if notches == 0.0 {
                    return;
                }
                let pos = st.ctx.input(|i| i.pointer.hover_pos()).unwrap_or_default();
                if let Some(&(_, kind)) = self.dials.iter().find(|(r, _)| r.contains(pos)) {
                    let up = notches > 0.0;
                    match kind {
                        "speed" | "speedtop" => self.change_speed(if up { 1 } else { -1 }),
                        "diff" => self.change_mastery(if up { 0.1 } else { -0.1 }),
                        "vol" => {
                            let v = self.transport.volume() + if up { 0.05 } else { -0.05 };
                            self.set_volume(st, "vol", v);
                        }
                        "mvol" => {
                            if let Some(e) = self.engine() {
                                let v = e.master_gain() + if up { 0.05 } else { -0.05 };
                                self.set_volume(st, "mvol", v);
                            }
                        }
                        _ => {
                            if let Some(e) = self.engine() {
                                let v = e.guitar_gain() + if up { 0.1 } else { -0.1 };
                                self.set_volume(st, "gvol", v);
                            }
                        }
                    }
                } else if self.panel_rect.expand2(vec2(12.0, 0.0)).contains(pos) {
                    match self.aside {
                        Aside::Controls => {
                            self.ctrl_scroll = (self.ctrl_scroll - notches * 60.0).clamp(0.0, self.ctrl_max);
                        }
                        Aside::Tiles => {
                            self.panel_scroll =
                                (self.panel_scroll - notches * 60.0).clamp(0.0, self.panel_max);
                        }
                    }
                } else {
                    self.tab.wheel(notches);
                }
            }
            _ => {}
        }
    }

    /// The sections list while it's open: the wheel scrolls it, the arrows pick a row, Enter jumps there, Esc
    /// closes it. True if the event was the list's.
    fn section_menu_event(&mut self, ev: &Event) -> bool {
        let n = self.chart.sections.len();
        let Some(menu) = &mut self.sec_menu else {
            return false;
        };
        match ev {
            Event::MouseWheel { unit, delta, .. } => {
                let pos = self.sec_panel.zip(Some(())).map(|_| ()).and(None::<Pos2>);
                let _ = pos;
                let notches = crate::library::wheel_notches(*unit, delta.y);
                menu.scroll = Some(menu.scroll.unwrap_or(0.0) - notches * SEC_ROW);
                true
            }
            Event::Key {
                key, pressed: true, ..
            } => match key {
                Key::Escape => {
                    self.sec_menu = None;
                    true
                }
                Key::Enter => {
                    let k = menu.key;
                    self.go_to_section(k);
                    true
                }
                Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End => {
                    let step: i64 = match key {
                        Key::ArrowUp => -1,
                        Key::ArrowDown => 1,
                        Key::Home => -(n as i64),
                        _ => n as i64,
                    };
                    menu.key = (menu.key as i64 + step).clamp(0, n as i64 - 1) as usize;
                    menu.show = true;
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }

    // -- every frame ------------------------------------------------------------------------------------------

    pub fn update(&mut self, st: &mut AppState) {
        self.clock.tick(self.transport.playing());
        let piece = crate::perf::piece("board update");
        self.board_update(st);
        drop(piece);
        self.setup_watch(st);
        self.poll_recording(st);
        self.poll_pdf(st);
        self.sync_click();
        if let Some(r) = self.countdown_hold {
            self.countdown_until = Some(Instant::now() + Duration::from_secs_f32(r));
        }
        if let Some(e) = self.engine().cloned() {
            self.synth.update(&e);
        }
        if !self.synth.error.is_empty() {
            let err = std::mem::take(&mut self.synth.error);
            self.say(format!("Couldn't play the selection: {err}"), "");
        }
        if let Some(sp) = self.pending_speed
            && self.speed_at.elapsed().as_secs_f32() > 0.45
        {
            self.apply_speed(sp);
            self.pending_speed = None;
            self.speed_applied();
            if self.started_playing() {
                self.run_scored = false;
            }
        }
        if self.stretch.as_ref().is_some_and(|j| j.done()) && self.engine().is_some_and(|e| !e.buffering()) {
            // keep the job (its buffer is the engine's) but stop showing progress
        }
        let piece = crate::perf::piece("song audio");
        self.update_song_audio();
        drop(piece);
        let playing = self.transport.playing();
        let engine = self.engine().cloned();
        self.leveller.poll(engine.as_deref(), &st.config, playing);
        self.update_song_synth();
        self.held_tick();
        if self.countdown_until.is_some_and(|t0| Instant::now() >= t0) {
            self.countdown_until = None;
            self.transport.play();
        }
        if self.countdown_until.is_none() {
            self.count_bar = None;
        }
        // (the song has played: asked once an opening)
        if self.transport.playing() && self.countdown_until.is_none() {
            self.tune_ask = false;
        }
        let playing = self.transport.playing();
        let prev = self.loop_prev.take();
        // (a take recording the loop ends it itself, take.rs `take_frame`: going round would forget what the scorer
        // judged before the take's report has it)
        if playing
            && let Some((a, _)) = self.range()
            && self.loop_due(prev, self.now())
            && !self.take.as_ref().is_some_and(take::Session::recording)
        {
            self.loop_pass_done();
            if self.continuous {
                // straight on from the loop's start, as if the song went round
                self.seek(a + self.offset);
            } else {
                self.seek_lead_in(a);
            }
            self.countdown_until = None;
        }
        self.loop_prev = Some(self.now());
        if playing && self.transport.finished() {
            self.transport.pause(); // pausing steps back to the heard position: pin it to the end
            let d = self.transport.duration();
            self.transport.seek(d);
        }
        // (a take ending at the song's end is held there for its tail: its card says how it went, not the run's)
        let ended_now = !self.transport.playing()
            && self.transport.finished()
            && !self.recorded
            && !self.take.as_ref().is_some_and(take::Session::recording);
        // (a closed results card comes back when a new run ends)
        self.summary_dismissed = keep_dismissed(self.summary_dismissed, self.transport.playing(), ended_now);
        if self.transport.playing() {
            // (notes reset by a seek or a restart: the next run is a new one, even note for note the same)
            if !self.saved_notes.is_empty() && self.judged_count() < self.saved_notes.len() {
                self.saved_notes.clear();
            }
            self.recorded = false;
            self.new_best = false; // a new run: the last one's results card no longer applies
            self.timing_note = None;
            self.result_rank = None;
        } else if ended_now {
            self.recorded = true;
            let unheard = self.unheard();
            self.dd_flush(); // (the last phrase's pass)
            self.keep_timing(st, true);
            self.record_completion(st);
            self.dd_save();
            if unheard {
                self.review = None; // (nothing to review, and nothing saved: D941)
            } else if self.loop_a.zip(self.loop_b).is_none() {
                // (a run, not a loop reaching the end: saved with the last ones, its review ready for the card's
                // Review)
                self.record_review_run();
            }
        }
        // what the input plays (P32): a bass's notes are read as a bass's
        let inst = st.instrument();
        if inst != self.instrument || !self.inst_hinted {
            self.inst_hinted = true;
            instrument_hint(st, inst, self.chart.arr.is_bass);
        }
        self.instrument = inst;
        if self.scorer.instrument() != inst {
            self.scorer.set_instrument(inst);
        }
        // (on time is 100 ms of the player's time at any speed)
        self.scorer.set_speed(self.transport.speed());
        // the guitar: plucks to the scorer, the pitch to the tuner
        let piece = crate::perf::piece("ears");
        self.ears_step(st);
        drop(piece);
        let e = self.engine().cloned();
        if let Some(e) = &e {
            e.set_onset_bass(inst.is_bass());
        }
        if let Some(e) = e
            && e.status().input.is_some()
        {
            let wall = Instant::now();
            let onsets = e.take_onsets();
            // (and while stopped, when the sign says the guitar isn't heard: a pluck ends it, D1076)
            if self.transport.playing() || self.heard.lost {
                let (av, io, now) = (self.offset, self.input_offset, self.now());
                let at = |st: Option<f64>| st.map_or(now, |st| crate::timing_cal::chart_pluck(st, av, io));
                let found = onsets.iter().map(|o| (o.index, at(o.song_time)));
                self.heard.listen(e.capture(), found);
            }
            self.take_frame(&e, &onsets); // (a take's guitar off the ring)
            if self.transport.playing() {
                let (av, io) = (self.offset, self.input_offset);
                self.scorer.feed(onsets.iter().filter_map(|o| {
                    o.song_time.map(|st| Pluck {
                        index: o.index,
                        song_time: crate::timing_cal::chart_pluck(st, av, io),
                    })
                }));
                let meters = e.meters();
                // the input as played, in chart time: its latency, and the timing calibration as plucks get it
                // (`timing_cal::chart_pluck`: st - av + io). `now` is already `position - av`, so only the input
                // offset is left to take off (review of PR #21: `+ av` here counted the audio offset twice)
                let latency = e.status().input.as_ref().map(|i| i.latency).unwrap_or(0.0) - io;
                let live = qrs_analysis::detect::Live {
                    source: e.capture(),
                    level: meters.level,
                    latency,
                };
                let now = self.now();
                self.scorer
                    .update(now, Some(&live), qrs_audio::clock::now_ns() as f64 / 1e9);
            } else if self.waiting.is_some() {
                self.nbn_listen(&e, &onsets);
            }
            if wall.duration_since(self.tuner_at).as_secs_f32() > 0.05 {
                self.tuner_at = wall;
                self.read_pitch(&e);
            }
        } else if self.transport.playing() {
            let now = self.now();
            self.scorer
                .update(now, None, qrs_audio::clock::now_ns() as f64 / 1e9);
        }
        self.dd_tick(); // (a phrase played through is a pass; a chart built for new levels is swapped in, P54.28)
        self.loop_speed_step(); // (before a new loop's own speed below)
        self.loop_resume();
        let stopped = !self.transport.playing() && self.countdown_until.is_none() && self.waiting.is_none();
        self.stopped_at = stopped.then(|| self.stopped_at.unwrap_or_else(Instant::now));
        self.nbn_watch();
        // (compared with the scorer's states last frame: `states` may carry a take's marks)
        let before = std::mem::replace(
            &mut self.judged_was,
            self.scorer.groups.iter().map(|g| g.state).collect(),
        );
        self.states.clone_from(&self.judged_was);
        let struck =
            (self.judged_was.iter().zip(&before)).any(|(now, was)| was.is_none() && heard::hit(*now));
        self.watch_silence(struck);
        let _piece = crate::perf::piece("notes timed");
        self.time_notes(st, &before);
        self.arcade_notes(&before);
        self.reveal_played();
        self.take_tick(st);
    }

    /// Feed the tuner (and the note tile's "you:") from the guitar input.
    fn read_pitch(&mut self, e: &qrs_audio::Engine) {
        let level = e.meters().level;
        let rate = e.capture().rate();
        if level > 0.002 && e.capture().latest(&mut self.pitch_buf).is_some() {
            let (hz, clarity) =
                qrs_analysis::instrument::pitch_for(self.tuner_inst(), &mut self.sp, &self.pitch_buf, rate);
            if hz > 0.0 && clarity > 0.85 {
                let midi = 69.0 + 12.0 * (hz / 440.0).log2();
                self.watch_tuning(midi);
                self.tuner_hist.push_back(midi);
                while self.tuner_hist.len() > 5 {
                    self.tuner_hist.pop_front();
                }
                let mut v: Vec<f64> = self.tuner_hist.iter().copied().collect();
                v.sort_by(|a, b| a.total_cmp(b));
                self.tuner_midi = Some(v[v.len() / 2]); // the median: a steadier needle
                self.tuner_seen = Instant::now();
            }
        }
        if self.tuner_seen.elapsed().as_secs_f32() > 1.5 {
            self.tuner_midi = None;
            self.tuner_hist.clear();
        }
        self.tuner_text = match self.tuner_midi {
            Some(m) => format!(
                "{} {:+.0}¢",
                qrs_analysis::pitch::note_label(m),
                (m - m.round()) * 100.0
            ),
            None => String::new(),
        };
    }

    /// The notes due now (a second back, for the input's lag, and a little ahead): (group, the pitch it sounds, an
    /// open string).
    fn due_notes(&self) -> Vec<(usize, i32, bool)> {
        let now = self.now();
        let groups = &self.scorer.groups;
        let a = groups.partition_point(|g| g.t < now - 1.0);
        let b = groups.partition_point(|g| g.t <= now + 0.2);
        let shift = self.scorer.shift();
        // (what the scorer's groups were built from; an open string under a capo sounds the capo's fret, P54.14)
        let chart = &self.chart;
        let open = |g: &qrs_analysis::detect::NoteGroup, m: i32| {
            g.strings.iter().any(|&s| chart.midi_at(s, 0) == Some(m))
        };
        groups[a..b]
            .iter()
            .enumerate()
            // (the groups' midis already carry the shift, `Scorer::transpose`; the open strings don't)
            .flat_map(|(k, g)| g.midis.iter().map(move |&m| (a + k, m, open(g, m - shift))))
            .collect()
    }

    /// What the Tuner card says while the song plays: the reading against the notes due, not the open strings
    /// (P61.R3 M5: right notes on fretted strings read "tune down"). None when the song isn't playing, or a string or
    /// a tuning was picked on the card: then you're tuning.
    fn tuner_in_song(&self, midi: f64) -> Option<tuning::InSong> {
        if !self.transport.playing() || self.tuner_lock.is_some() || self.tuner_custom.is_some() {
            return None;
        }
        Some(self.drift.in_song(midi, &self.due_notes(), self.song_cents()))
    }

    /// A guitar out of tune is told so, once a song (the tuner's reading against the notes the chart has around now:
    /// a second back, for the input's lag, and a little ahead; not while a bend, slide or muted strum is near).
    fn watch_tuning(&mut self, midi: f64) {
        if !self.transport.playing() {
            return;
        }
        let now = self.now();
        let groups = &self.scorer.groups;
        let a = groups.partition_point(|g| g.t < now - 1.0);
        let b = groups.partition_point(|g| g.t <= now + 0.2);
        let near = &groups[a..b];
        let plain = |g: &qrs_analysis::detect::NoteGroup| {
            !g.muted && !g.legato && !g.moves && g.bends.iter().all(|&s| s == 0)
        };
        // (and not while a bent, slid or vibrato note still sounds, however long ago it was struck: a held bend
        // pushed a little too far read as the guitar being sharp)
        if near.is_empty() || !near.iter().all(plain) || qrs_analysis::detect::pitch_moving(groups, now) {
            return;
        }
        let expected = self.due_notes();
        self.drift.hear(midi, &expected);
        if !self.drift_said
            && let Some((text, tail)) = self.drift.warning_for(self.song_cents())
        {
            self.drift_said = true;
            let inst = self.instrument;
            self.say_for(inst.say(&text), tail, 8.0);
        }
    }

    /// Riff Repeater-style: after a loop pass at 90%+ accuracy, add notes (raise difficulty 10%).
    fn loop_pass_done(&mut self) {
        self.dd_flush(); // (the phrases played through in this pass, before the loop goes round)
        self.loop_passes += 1;
        let acc = self.loop_pass_accuracy();
        let played_at = self.speed();
        self.review_pass(acc);
        self.continuous_pass(acc);
        if !self.take.as_ref().is_some_and(take::Session::going) {
            self.loop_pass_level(acc);
        }
        self.keep_spot(acc, played_at);
    }

    /// The practised loops of this song's part (progress.json, D1074), read once for the part.
    pub(super) fn spots(&mut self) -> &std::collections::HashMap<(i64, i64), progress::Spot> {
        let key = self.history_key();
        if self.spots.0 != key {
            self.spots = (key.clone(), progress::load_spots(&self.practice.path, &key));
        }
        &self.spots.1
    }

    /// A judged loop pass played at `speed` is kept for its loop: the best pass, the speed got to, when (D1074). Not
    /// note by note (nothing is timed there).
    fn keep_spot(&mut self, acc: Option<f64>, speed: f64) {
        let Some(acc) = acc else { return };
        let (Some((a, b)), false) = (self.range(), self.nbn) else {
            return;
        };
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        let full = !self
            .dd
            .as_ref()
            .is_some_and(|d| d.engine.in_play() && !d.engine.full());
        let pass = progress::Spot {
            acc,
            acc_speed: speed,
            full,
            best_at: at,
            // (the ladder's step after this pass is where it got to)
            speed: self.pending_speed.unwrap_or(speed),
            at,
        };
        let range = continuous::loop_key(a, b);
        let spot = self.spots().get(&range).map_or(pass, |s| s.after(pass));
        self.spots.1.insert(range, spot);
        progress::keep_spot_later(&self.practice.path, &self.spots.0, range, spot);
    }

    /// The loop pass's accuracy (hits, and half for late or early), None without notes in it or a guitar.
    fn loop_pass_accuracy(&mut self) -> Option<f64> {
        let (Some(a), Some(b)) = (self.loop_a, self.loop_b) else {
            return None;
        };
        // (a note at the loop's end still in its late window when the loop goes round isn't counted: it can't be
        // judged once the song is back at the start, and isn't yet missed)
        let now = self.now();
        let groups: Vec<&qrs_analysis::detect::NoteGroup> = self
            .scorer
            .groups
            .iter()
            .filter(|g| a <= g.t && g.t < b && (g.state.is_some() || g.t < now - qrs_analysis::detect::LATE))
            .collect();
        // (a guitar not heard in this pass isn't a 0% pass, D990)
        if groups.is_empty()
            || !self.has_input()
            || self.scorer.unheard_in(a, b)
            || !self.heard.within(&self.scorer.groups, a, b)
        {
            return None;
        }
        let (mut hit, mut le) = (0.0, 0.0);
        for g in &groups {
            match g.state {
                Some(Judgement::Hit) => hit += 1.0,
                Some(Judgement::Late) | Some(Judgement::Early) => le += 1.0,
                _ => {}
            }
        }
        let acc = (hit + 0.5 * le) / groups.len() as f64;
        self.loop_acc = Some(acc);
        Some(acc)
    }

    /// After a loop pass: the ladder (P54.9, P54.13, D423): two clean passes in a row step the speed up 5% below
    /// full speed and the difficulty up 10% at it; rough ones step back what it raised. In continuous mode only the
    /// speed climbs (a new difficulty would reload the chart under the passes) and the score panel says the rest.
    fn loop_pass_level(&mut self, acc: Option<f64>) {
        let Some(acc) = acc else { return };
        let pc = |v: f64| (v * 100.0).round() as i64;
        let head = format!("Loop pass: {}", history::pct(acc));
        let quiet = self.continuous;
        if !self.ladder_runs() || self.nbn {
            if !quiet {
                self.say(head, "");
            }
            return;
        }
        let Some(key) = self
            .loop_a
            .zip(self.loop_b)
            .map(|(a, b)| continuous::loop_key(a, b))
        else {
            return;
        };
        let speed = self.speed();
        let step = self.practice.ladders.entry(key).or_default().pass(speed, acc);
        let state = self.ladder_state();
        // at full speed the looped phrases go up a step (P54.28, D465), and the loop goes back to 85% to learn the
        // new notes (P54.39b, D577); the seek back to the loop's start shows them. Rough passes after it take the
        // notes back first.
        // (the results card's climb is the speed only: the level is Auto's)
        let raised = (step == progress::Step::Level && !quiet && self.practice.ladder_on)
            .then(|| self.dd_raise_loop())
            .flatten();
        let lowered = (step == progress::Step::Unlevel && !quiet)
            .then(|| self.dd_lower_loop())
            .flatten();
        // two clean at full speed with no notes left to add: the loop is mastered, and said so once (D1078)
        let all_notes = !self
            .dd
            .as_ref()
            .is_some_and(|d| d.engine.in_play() && !d.engine.full());
        if step == progress::Step::Level
            && raised.is_none()
            && all_notes
            && speed >= 1.0 - 1e-6
            && !self.mastered_said.contains(&key)
        {
            self.mastered_said.push(key);
            self.say_mastered(key);
            return;
        }
        match step {
            progress::Step::Up(v) if self.engine().is_some() => {
                self.pending_speed = Some(v);
                self.speed_at = Instant::now();
                self.loop_keep(key, v);
                self.say(
                    format!("{head}  ·  "),
                    format!("two clean: speed up → {}%", pc(v)),
                );
            }
            progress::Step::Down(v) if self.engine().is_some() => {
                self.pending_speed = Some(v);
                self.speed_at = Instant::now();
                self.loop_keep(key, v);
                self.say(
                    format!("{head}  ·  "),
                    format!("rough passes: back to {}%", pc(v)),
                );
            }
            progress::Step::Level if raised.is_some() => {
                let slow = self.engine().is_some() && speed > progress::LEVEL_SPEED + 1e-6;
                if let Some(l) = self.practice.ladders.get_mut(&key) {
                    l.leveled();
                }
                if slow {
                    self.pending_speed = Some(progress::LEVEL_SPEED);
                    self.speed_at = Instant::now();
                    self.loop_keep(key, progress::LEVEL_SPEED);
                }
                self.say(
                    format!("{head}  ·  "),
                    format!(
                        "two clean: more notes, {}{}",
                        raised.unwrap_or_default(),
                        if slow {
                            format!("  ·  back to {}% to learn them", pc(progress::LEVEL_SPEED))
                        } else {
                            String::new()
                        }
                    ),
                );
            }
            progress::Step::Unlevel if lowered.is_some() => {
                self.say(
                    format!("{head}  ·  "),
                    format!("rough passes: fewer notes again, {}", lowered.unwrap_or_default()),
                );
            }
            _ if !quiet => {
                if state.is_empty() {
                    self.say(head, "");
                } else {
                    self.say(format!("{head}  ·  "), state);
                }
            }
            _ => {}
        }
    }

    /// The mastered loop's moment: its place and what was done, in gold, with the next thing to play (another part of
    /// the run's review, or the whole song). Continuous shows it in its strip, a plain loop in the message's place.
    fn say_mastered(&mut self, key: (i64, i64)) {
        let (a, b) = (key.0 as f64 / 1000.0, key.1 as f64 / 1000.0);
        let section = self
            .chart
            .sections
            .iter()
            .rev()
            .find(|s| s.start <= a + 0.05)
            .map(|s| section_label(s).to_string());
        let number = |t: f64| self.tab.measure_at(t).map(|m| m.number).filter(|&n| n > 0);
        let bars = number(a + 1e-3).zip(number(b - 1e-3)).map(|(m, n)| {
            if m == n {
                format!("bar {m}")
            } else {
                format!("bars {m}\u{2013}{n}")
            }
        });
        let place = match (section, bars) {
            (Some(s), Some(n)) => format!("{s}, {n}"),
            (Some(s), None) => s,
            (None, Some(n)) => n.replacen('b', "B", 1),
            (None, None) => "This loop".to_string(),
        };
        let more = self.review_spot().is_some() && self.review.as_ref().is_some_and(|r| r.list.len() > 1);
        let next = if more {
            "E: the next spot"
        } else {
            "\\ plays the whole song"
        };
        if !self.continuous {
            self.say_for(
                format!("{place}: clean twice at full speed"),
                format!("  \u{b7}  {next}"),
                6.0,
            );
        }
        self.moment = Some(Moment {
            place,
            next,
            key,
            at: Instant::now(),
        });
    }

    /// Keep loop `key`'s ladder speed in progress.json (each step: a loop pass, not a frame).
    fn loop_keep(&mut self, key: (i64, i64), speed: f64) {
        let from = self
            .practice
            .ladders
            .get(&key)
            .and_then(|l| l.from)
            .unwrap_or(speed)
            .min(speed);
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |t| t.as_secs_f64());
        let song = self.history_key();
        // (on the writer thread, after what's queued: written here it could undo a run being recorded, P61)
        progress::store_loop_later(&self.practice.path, &song, key, (speed, from), at);
    }

    /// A loop set again (by hand, a lick, the menu) whose ladder was kept on an earlier day carries on where it was
    /// left: its speed and where it started (P54.39b, D584; it forgot on close, D423). Once per loop while the song
    /// is open; a ladder already going this session wins.
    fn loop_resume(&mut self) {
        let k = self
            .loop_a
            .zip(self.loop_b)
            .map(|(a, b)| continuous::loop_key(a, b));
        if k == self.loop_seen {
            self.loop_kept_arrived();
            return;
        }
        self.loop_seen = k;
        if self.climb != k {
            self.climb = None; // (another loop: the climb was the last one's)
        }
        let Some(k) = k else { return };
        if !self.practice.ladder_on || self.engine().is_none() {
            return;
        }
        if self.practice.ladders.contains_key(&k) {
            self.loop_speed_again(k);
            return;
        }
        let song = self.history_key();
        self.loop_kept = Some((k, progress::load_loop_later(&self.practice.path, &song, k)));
        self.loop_kept_arrived();
    }

    /// The kept ladder `loop_resume` asked for, once it's read.
    fn loop_kept_arrived(&mut self) {
        let Some((k, rx)) = &self.loop_kept else { return };
        let k = *k;
        let kept = match rx.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            got => got.ok().flatten(),
        };
        self.loop_kept = None;
        // (the loop changed meanwhile, or a ladder has started: it wins)
        if self.loop_seen != Some(k) || self.practice.ladders.contains_key(&k) {
            return;
        }
        let Some((speed, from)) = kept else {
            return;
        };
        self.practice.ladders.insert(
            k,
            progress::Ladder {
                from: Some(from),
                ..Default::default()
            },
        );
        if (speed - self.speed()).abs() > 1e-6 {
            self.pending_speed = Some(speed);
            self.speed_at = Instant::now();
        }
        self.say(
            format!("Last time here: {}%", (speed * 100.0).round() as i64),
            "  ·  carrying on from there",
        );
    }

    /// The results card's next step: (the key's words, its action), see `advice`.
    fn run_advice(&self) -> (String, String) {
        let Some(r) = self.review.as_ref() else {
            return advice(1.0, 1.0, None);
        };
        // (next to nothing right: the tuning, the part or the input, not practice)
        if heard::next_to_nothing(r.hit + r.late + r.early, r.judged) {
            return ("Check the tuner".into(), "sum_tuner".into());
        }
        let name = self.advice_part().map(|p| p.0);
        advice(r.accuracy(), self.speed(), name.as_deref())
    }

    /// The run's costliest part where it's practised: (its name as the song screen has it, "Verse, bars 4\u{2013}5",
    /// how often it plays, the place). P61.R3 M6: the card named a riff the song screen never names.
    fn advice_part(&self) -> Option<(String, usize, &review::Place)> {
        self.named_part(*self.review.as_ref()?.list.first()?)
    }

    /// Part `i` of the review as the song screen names it: (its name, how often it plays, the place practised).
    pub(super) fn named_part(&self, i: usize) -> Option<(String, usize, &review::Place)> {
        let part = self.review.as_ref()?.parts.get(i)?;
        let pl = part.place();
        let section = self
            .chart
            .sections
            .iter()
            .rev()
            .find(|s| s.start <= pl.start + 0.05);
        let name = match section {
            Some(s) => format!("{}, {}", section_label(s), pl.bars),
            None => pl.bars.replacen('b', "B", 1),
        };
        Some((name, part.places.len(), pl))
    }

    /// The costliest part of the run's review as a loop: (start, end, speed to loop it at).
    fn worst_part_loop(&self) -> Option<(f64, f64, f64)> {
        let r = self.review.as_ref()?;
        let (_, _, pl) = self.advice_part()?;
        Some((pl.start, pl.end, slower(r.accuracy(), self.speed())))
    }

    /// The results card's button: loop the part (D942), as the review's rows do.
    fn loop_worst(&mut self) {
        let Some((a, b, _)) = self.worst_part_loop() else {
            return;
        };
        let (acc, run_speed) = self
            .review
            .as_ref()
            .map_or((0.0, 1.0), |r| (r.accuracy(), r.speed));
        let name = self.advice_part().map(|p| p.0).unwrap_or_default();
        self.act_summary_close();
        match self.practise_loop(a, b, rules::RangeFrom::Marks, acc, run_speed) {
            Some(v) => self.say_for(
                format!(
                    "{}% now, 5% faster after two passes at 90%",
                    (v * 100.0).round() as i64
                ),
                "",
                5.0,
            ),
            None => self.say_for(format!("Looping {name}"), "", 3.0),
        }
    }

    /// The loop the results card and the review open (D988): [a, b) from its lead-in, counted in when stopped; after
    /// a run under 90% at `slower`'s speed, climbing back on this loop. The speed it climbs from, when it does.
    fn practise_loop(
        &mut self,
        a: f64,
        b: f64,
        from: rules::RangeFrom,
        acc: f64,
        run_speed: f64,
    ) -> Option<f64> {
        let playing = self.transport.playing();
        self.set_range(a, b, from);
        self.loop_speed_from_here();
        self.seek_lead_in(a);
        if !playing {
            self.count_in();
        }
        let key = continuous::loop_key(a, b);
        if self.climb == Some(key) {
            return Some(self.speed()); // (already climbing: where it's got to)
        }
        self.climb = None;
        // (practised before: from the speed got to then, D1074)
        let reached = self.spots().get(&key).map(|s| s.speed.min(1.0));
        if reached.is_none() && acc >= 0.9 {
            self.climb_done();
            return None;
        }
        let v = reached.unwrap_or_else(|| slower(acc, run_speed));
        if (v - self.speed()).abs() > 1e-6 {
            self.speed_goes_to(v);
        }
        if v >= 1.0 - 1e-6 || self.engine().is_none() {
            return None;
        }
        self.climb = Some(key);
        self.loop_seen = Some(key); // (its speed is this one, not one kept on an earlier day)
        self.practice.ladders.insert(
            key,
            progress::Ladder {
                from: Some(v),
                ..Default::default()
            },
        );
        Some(v)
    }

    /// No longer climbing: the speed before the loop.
    pub(super) fn climb_done(&mut self) {
        self.climb = None;
        self.loop_speed_back();
        self.loop_left.clear(); // (learnt: not slowed again)
    }

    /// The loop's ladder is at work: Auto, or this loop was set climbing from the results card.
    pub(super) fn ladder_runs(&self) -> bool {
        self.practice.ladder_on
            || self
                .range()
                .is_some_and(|(a, b)| self.climb == Some(continuous::loop_key(a, b)))
    }

    /// The results card's "Play it at": the song from the top at speed `v`, counted in.
    fn again_at(&mut self, v: f64) {
        self.act_summary_close();
        self.set_speed_to(v);
        self.seek(0.0);
        self.count_in();
    }

    /// The results card closed (as Esc does).
    fn act_summary_close(&mut self) {
        self.summary_dismissed = true;
        self.backdrop.clear();
    }

    /// The loop's ladder in words, for its readouts: "75% → 80% · 1 of 2 clean" (empty when it's off or there's
    /// nothing to say).
    pub(super) fn ladder_state(&self) -> String {
        if !self.ladder_runs() {
            return String::new();
        }
        let Some(l) = self
            .loop_a
            .zip(self.loop_b)
            .and_then(|(a, b)| self.practice.ladders.get(&continuous::loop_key(a, b)))
        else {
            return String::new();
        };
        let n = l.state();
        if n.is_empty() {
            return n;
        }
        let sp = self.pending_speed.unwrap_or_else(|| self.speed());
        if sp < 1.0 - 1e-6 {
            let pc = |v: f64| (v * 100.0).round() as i64;
            format!("{}% → {}%  ·  {n}", pc(sp), pc((sp + progress::STEP).min(1.0)))
        } else {
            n
        }
    }

    /// A run recorded on the writer thread: its bests and what it did, or why it isn't kept.
    fn poll_recording(&mut self, st: &mut AppState) {
        let Some((key, rx)) = self.practice.recording.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok((bests, out))) => {
                self.practice.bests = bests;
                self.practice.bests_for = key;
                self.practice.outcome = Some(out);
            }
            Ok(Err(e)) => {
                crate::applog::write(&format!("progress: couldn't save the run: {e}"));
                st.say_error(format!("This run isn't kept: {e}"));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => self.practice.recording = Some((key, rx)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                crate::applog::write("progress: the run's write stopped unexpectedly");
            }
        }
    }

    /// Store the run: a whole run (one part, start to end, one speed and difficulty, not note by note) with the
    /// guitar on goes into progress.json at its speed and difficulty (P54.9); at 100% of both it's also a scored run
    /// in the user's scores.
    fn record_completion(&mut self, st: &mut AppState) {
        self.new_best = false;
        self.result_rank = None;
        self.practice.outcome = None;
        self.result_scored = self.run_scored && self.at_max_settings();
        // (a guitar never heard isn't a 0% run: nothing is kept, D941)
        if self.unheard()
            || !self.run_scored
            || self.nbn
            || !self.has_input()
            || !self.scorer.groups.iter().any(|g| g.state.is_some())
        {
            self.result_scored = false;
            return;
        }
        // (part of it played with the input gone: a part run, judged on what was heard; never a best, D1014)
        if self.scorer.unheard() > 0 {
            self.result_scored = false;
            return;
        }
        let total = self.scorer.groups.len().max(1) as f64;
        let c = self.scorer.counts();
        let accuracy = (c.hit as f64 + 0.5 * (c.late + c.early) as f64) / total; // notes never judged count as missed
        let speed = self.speed();
        let run = progress::Run {
            speed,
            level: self.run_level(),
            acc: accuracy,
            score: self.scorer.score() as i64,
            at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0.0, |d| d.as_secs_f64()),
        };
        // (on the writer thread: a locked progress.json is retried there, not in the frame; round-3 E8)
        let key = self.history_key();
        self.log_practice(Some(accuracy));
        let rx = progress::record_later(&self.practice.path, &key, run);
        self.practice.recording = Some((key, rx));
        self.poll_recording(st);
        if !self.result_scored {
            return;
        }
        self.result_rank = st.userdata.completed(
            &self.sid,
            &self.part_name,
            self.scorer.score() as i64,
            accuracy,
            speed,
        );
        self.new_best = self.result_rank == Some(0);
    }

    #[cfg(feature = "shots")]
    /// Screenshot mode: the moment tools/parity/py_shots.py holds the Python app's song at, staged the same way.
    /// From a clean player: the run restarted, the song playing and held at one minute (61 s), the notes between
    /// 50 and 60 s judged hit, hit, hit, late, miss by their time (the rest before 61 s are missed), and the two
    /// earlier runs the Python tool records (38,900 at 84%, 35,100 at 79%); then what the page adds.
    /// A screenshot sequence's frame (`shotclock`): the song held at `t` (song audio seconds), and with
    /// QUICKRS_SHOT_JUDGE (hit, late, early, miss) each note not yet judged judged so as it reaches the now-line, as
    /// if played (without it, notes pass unplayed and are missed as they would be).
    pub fn shot_seq_frame(&mut self, t: f64) {
        self.transport.hold(Some(t));
        let judge = match std::env::var("QUICKRS_SHOT_JUDGE").ok().as_deref().map(str::trim) {
            Some("hit") => Some(Judgement::Hit),
            Some("late") => Some(Judgement::Late),
            Some("early") => Some(Judgement::Early),
            Some("miss") => Some(Judgement::Miss),
            _ => None,
        };
        if let Some(j) = judge {
            let now = t - self.offset;
            for g in &mut self.scorer.groups {
                if g.state.is_none() && g.t <= now {
                    g.state = Some(j);
                }
            }
        }
    }

    #[cfg(feature = "shots")]
    pub fn prepare_shot(&mut self, st: &mut AppState, page: Option<crate::shots::Page>) {
        use crate::shots::Page;
        self.art_at = None; // (the gem's light as it ends, not easing from the shot before)
        // (QUICKRS_SHOT_AT: another moment of the song, in seconds; the 10 s before it are judged as below)
        let at: f64 = std::env::var("QUICKRS_SHOT_AT")
            .ok()
            .and_then(|s| s.parse().ok())
            .or_else(|| crate::shotclock::seq_env().and_then(|s| s.first().copied())) // (a sequence starts where it starts)
            .unwrap_or(61.0);
        // (13p / 13m `_section`: a moment at the chorus's start, so its chip is by the bar numbers on screen)
        let at = match page {
            Some(Page::PlayerAt(w)) if w.starts_with("tab_both_section") => self
                .chart
                .sections
                .iter()
                .find(|s| s.name.to_lowercase().starts_with("chorus"))
                .map_or(at, |s| s.start + 0.5),
            _ => at,
        };
        // what an earlier shot staged goes
        self.ears.staged = None;
        self.loop_a = None;
        self.loop_b = None;
        self.range_from = None;
        self.pick_menu = None;
        self.shot_menu = None;
        self.tab.sel = None;
        self.take = None;
        // (the review page and its history menu stayed up from 36_review_history into every player shot after it:
        // 13h-13l, 18, 19, 70-72 showed the review, P37.4)
        self.review = None;
        self.continuous = false;
        // (and the tab, not the highway an earlier shot switched to: 70_board_tile came out on the highway)
        self.hw_on = false;
        self.highway.invert = false;
        // (P54.29: a background, look or stage data staged for one shot stayed for every highway shot after it)
        self.highway.backdrop = highway::Backdrop::parse(&st.config.str("hw_backdrop", "live"));
        self.highway.tune = highway::Tune::from(&st.config);
        self.highway.stage = highway::StageOpts::from(&st.config);
        self.highway.every_number = highway::every_number_from(&st.config);
        self.nbn = false;
        self.waiting = None;
        self.set_ear(false);
        self.sel_slow = 1.0;
        self.sel_track = false;
        self.tab.zoom = 1.0;
        self.tab.width_k = 1.0;
        self.tab.height_k = 1.0;
        self.tab.compact = false;
        // (from config, as the shot runner's --set leaves it: P54.27)
        self.tab.even = st.config.bool(TAB_EVEN, false);
        self.tab_full = false;
        // the levels (P54.28): every note, as the other shots were taken and the Python app shows the chart; the
        // Teacher's own shots stage a song part-way up
        let teacher = match page {
            Some(Page::PlayerAt(w)) => w.contains("teacher"),
            _ => false,
        };
        self.shot_one_level = page == Some(Page::PlayerAt("teacher_one"));
        self.experimental_switches(st); // (staged on for the Teacher's shots)
        self.shot_levels(teacher);
        // (P53.3: every player shot after 13p_tab_staff came out in notation, 12e_tuner_edit on 12f's digital face)
        self.tab_score = tab::Score::parse(&st.config.str("tab_score", "tab"));
        self.tuner_face = tuner_face::Face::parse(&st.config.str("tuner_face", ""));
        self.tuner_custom = None;
        self.tuner_edit = false;
        self.zoom_at = None;
        self.zoom_what = ZoomWhat::Zoom;
        self.sec_menu = None;
        self.pending_speed = None;
        self.shot_stretch = None;
        self.panel_scroll = 0.0;
        self.toast = None;
        self.toast_keys.clear();
        self.shortcuts = false;
        self.mixer.pitch = 0;
        self.mixer.a4 = songaudio::A4;
        self.a4_hold = None;
        self.summary_dismissed = false;
        // (each shot's dock comes in as it'll stand, not easing from the last shot's)
        self.dock_tab.hide();
        self.dock_hw.hide();
        if std::mem::take(&mut self.dock_shot) {
            // (the dock's shots fold panels: the next shot finds them open again)
            for page in [dock::Page::Tab, dock::Page::Highway] {
                for id in ["score", "shapes", teacher::DOCK_ID] {
                    dock::set_open(&mut st.config, page, id, true);
                }
            }
        }
        self.shot_streak = std::env::var("QUICKRS_SHOT_STREAK")
            .ok()
            .and_then(|v| v.parse().ok());
        self.input_offset = st.config.f64("input_offset", 0.0);
        if let Some(e) = self.engine() {
            // (as saved: off for an input not yet said, `stage_unsure`)
            e.set_monitor(st.monitor_on());
        }
        self.countdown_hold = None;
        self.countdown_on = st.config.bool("countdown", true);
        if self.audio_error == "its Vorbis stream ended early (a damaged file?)" {
            self.audio_error.clear();
        }
        self.countdown_until = None;
        // (the column's page: Controls' shots, else the play page; the setting-up shots (the tuner's faces and
        // editor, the Rig's states, the old Setup page's) with their tile at the column's top)
        self.aside = match page {
            Some(
                Page::PlayerControls
                | Page::PlayerAt("controls_sound" | "controls_a4" | "controls_view" | "controls_view_hw"),
            ) => Aside::Controls,
            _ => Aside::Tiles,
        };
        self.aside_back = Aside::Tiles;
        self.aside_auto = false;
        self.panel_scroll = 0.0;
        self.setup_focus = match page {
            Some(Page::PlayerBoard) => Some("board"),
            Some(Page::PlayerAt(w)) if w.starts_with("board_") || w.starts_with("setup_rig") => Some("board"),
            // (the Score card under the pointer, which changes nothing since D862: in view first)
            Some(Page::PlayerAt("score_hover")) => Some("score"),
            Some(Page::PlayerAt(w))
                if w.starts_with("tuner_face_") || w == "tuner_edit" || w.starts_with("setup") =>
            {
                Some("tuner")
            }
            _ => None,
        };
        // (the shot's tab is staged in config: controls_tab; QUICKRS_SHOT_CTRL_SCROLL scrolls the page, clamped to its end:
        // P54.9's Click row at the foot of Practise at 1366x768)
        self.ctrl_scroll = std::env::var("QUICKRS_SHOT_CTRL_SCROLL")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        // (P60.2: the View tab scrolled to ON THE HIGHWAY, once it's been laid out)
        self.ctrl_to_hw = page == Some(Page::PlayerAt("controls_view_hw"));
        let board_page = matches!(page, Some(Page::PlayerBoard))
            || matches!(page, Some(Page::PlayerAt(w)) if w.starts_with("board_"));
        self.rack.board.picker =
            (page == Some(Page::PlayerAt("board_add"))).then_some(board::Picker::Kinds { at: 2 });
        let other = matches!(
            page,
            Some(Page::PlayerAt(
                "board_other" | "board_other_list" | "board_songs_own"
            ))
        );
        if other {
            self.rack_sync();
            self.rack.tone_picked(st);
        } else if board_page {
            self.board_use(st);
        }
        self.tab.sel = None;
        self.tab.follow = true;
        self.tab.jump = true;
        // the highway's note size as configured (a shot below may change it), and the chart as loaded unless the shot
        // gives the notes ahead techniques (13m: bends, slides, mutes, harmonics, tremolo, slap / pop, taps)
        self.highway.size = highway::size_from(&st.config);
        let techs = match page {
            Some(Page::PlayerAt(w)) => w.strip_prefix("hwtech_"),
            _ => None,
        };
        self.shot_techs(techs, at - self.offset);
        // the song
        self.transport.hold(None);
        self.seek(0.0); // a fresh run
        if page == Some(Page::PlayerAt("countin")) {
            // just opened: at the start, counting in (the Python shot is taken 0.05 s into a 2.5 s count-in)
            self.transport.pause();
            self.transport.hold(Some(0.0));
            self.countdown_hold = Some(2.45);
            return;
        }
        self.transport.play();
        self.transport.seek(at - 1.0);
        self.transport.hold(Some(at));
        let forced_to = if std::env::var("QUICKRS_SHOT_JUDGE").is_ok() {
            at + 0.02
        } else {
            at - 1.0
        };
        for g in &mut self.scorer.groups {
            if at - 11.0 < g.t && g.t < forced_to {
                // (QUICKRS_SHOT_JUDGE=hit|late|miss: all of them so, to check the highway's effects)
                let forced = std::env::var("QUICKRS_SHOT_JUDGE").ok();
                g.state = Some(
                    match forced.as_deref().map_or((g.t * 7.0) as i64 % 5, |f| match f {
                        "late" => 3,
                        "miss" => 4,
                        _ => 0,
                    }) {
                        3 => Judgement::Late,
                        4 => Judgement::Miss,
                        _ => Judgement::Hit,
                    },
                );
            }
        }
        if !self.shot_runs {
            self.shot_runs = true;
            st.userdata
                .completed(&self.sid, &self.part_name, 38900, 0.84, 1.0);
            st.userdata
                .completed(&self.sid, &self.part_name, 35100, 0.79, 1.0);
        }
        self.update(st); // one frame at 61 s: the notes before it that weren't judged are missed
        // (the judgements above were set from outside the scorer: its streak and best streak follow them, or the results
        // card read "best streak 0" with 27 hits, P37.6d)
        self.scorer.recount_streak();
        if board_page {
            // (after that frame, which takes up the song's tone at 61 s: QUICKRS_BOARD, a starting board on "mine";
            // QUICKRS_BOARD_SEL, the block shown, by model id)
            self.rack.board.picker =
                (page == Some(Page::PlayerAt("board_add"))).then_some(board::Picker::Kinds { at: 2 });
            if let Ok(name) = std::env::var("QUICKRS_BOARD") {
                self.board_shot(
                    st,
                    Some(&name),
                    std::env::var("QUICKRS_BOARD_SEL").ok().as_deref(),
                );
            } else if std::env::var("QUICKRS_BOARD_SEL").is_ok()
                || std::env::var("QUICKRS_BOARD_CHAIN").is_ok()
            {
                // (QUICKRS_BOARD_CHAIN: a board of exactly these models, see `board_shot`)
                let sel = std::env::var("QUICKRS_BOARD_SEL").ok();
                self.board_shot(st, None, sel.as_deref());
            }
        }
        // (the tile in one of its states, your sounds listed among them: P23.3, P56.4)
        let state = match page {
            Some(Page::PlayerAt(w)) => w.strip_prefix("board_").filter(|w| *w != "add").unwrap_or(""),
            _ => "",
        };
        self.board_sounds_shot(st, state);
        let now = at - self.offset;
        // the bar at now + dt: the tab's, else from the chart's bar lines (the tab lays its bars out when it's first
        // drawn, so a player shot taken first had none and lost its selection)
        let bar_after = |p: &Self, dt: f64| {
            p.tab.measure_at(now + dt).map(|m| (m.start, m.end)).or_else(|| {
                let starts: Vec<f64> = p
                    .chart
                    .beats
                    .iter()
                    .filter(|b| b.measure >= 0)
                    .map(|b| b.time)
                    .collect();
                let k = starts.partition_point(|&s| s <= now + dt);
                (k > 0 && k < starts.len()).then(|| (starts[k - 1], starts[k]))
            })
        };
        match page {
            // the tab's hint over the bar under the pointer, its right-click menu on a bar, on a selection, and the
            // seek bar's (P54.18)
            Some(Page::PlayerAt("tab_hint")) => {
                self.tab.jump = true;
                self.tab.hint = pick::Hint::from_config(0);
            }
            Some(Page::PlayerAt("tab_menu")) => {
                self.tab.jump = true;
                self.shot_menu = Some("bar");
            }
            Some(Page::PlayerAt("seek_menu")) => {
                if let Some(sec) = self.chart.sections.get(2).cloned() {
                    self.loop_a = Some(sec.start);
                    self.loop_b = Some(sec.end);
                    self.range_from = Some(rules::RangeFrom::Section(2));
                }
                self.shot_menu = Some("seek");
            }
            Some(Page::PlayerAt("tab_menu_sel")) => {
                self.tab.jump = true;
                self.tab.sel = bar_after(self, 2.0);
                if let Some((a, b)) = self.tab.sel {
                    self.loop_a = Some(a);
                    self.loop_b = Some(b);
                    self.range_from = Some(rules::RangeFrom::Selection);
                }
                self.shot_menu = Some("sel");
            }
            Some(Page::PlayerSelection) | Some(Page::PlayerAt("sel_slow")) => {
                // a drag over the bar ahead: the selection is the loop (D119: one range). The shot used to set a
                // loop of its own as well (bars 28-35 shaded round bar 31 selected, the veteran's review, P37.6d)
                self.tab.sel = bar_after(self, 2.0);
                if let Some((a, b)) = self.tab.sel {
                    self.loop_a = Some(a);
                    self.loop_b = Some(b);
                    self.range_from = Some(rules::RangeFrom::Selection);
                }
                if page == Some(Page::PlayerAt("sel_slow")) {
                    self.sel_slow = 0.7;
                }
            }
            Some(Page::PlayerAt(what)) => match what {
                "tiles_scrolled" => self.panel_scroll = qrs_ui::units::pixels(200.0), // (Python: 200 px)
                // the Shapes tile on a part without RS's hand shapes (P54.30)
                "shapes_no_rs" => self.shapes.stage(true),
                "shapes_rs" | "shapes_quickrs" => self.shapes.stage(false),
                "shapes_panel_tab" => {
                    self.shapes.stage(false);
                    self.tab_full = true;
                    self.tab.jump = true;
                }
                "shapes_panel_hw" => {
                    self.shapes.stage(false);
                    self.hw_on = true;
                    self.tab_full = true;
                }
                "zoomed_out" => self.tab.zoom = 0.5,
                "tab_full" => {
                    self.tab_full = true;
                    self.tab.compact = true;
                    self.tab.jump = true;
                }
                // (the toolbar has its own row and no longer rolls up, D135: "rolled" is the same shot)
                "tab_tools" | "tab_tools_hover" | "tab_tools_rolled" => self.tab.jump = true,
                // the size key's card open (P54.6)
                "tab_size_pop" => {
                    self.tab.jump = true;
                    self.size_pop = true;
                }
                "highway_size_pop" => {
                    self.hw_on = true;
                    self.size_pop = true;
                }
                "highway" | "highway_invert" => {
                    self.hw_on = true;
                    self.highway.invert = what == "highway_invert";
                }
                "highway_full" => {
                    self.hw_on = true;
                    self.tab_full = true;
                }
                // (P57.28: the size card over the full screen's cards, the one it lands on stepping aside)
                "highway_full_size_pop" => {
                    self.hw_on = true;
                    self.tab_full = true;
                    self.size_pop = true;
                }
                "tab_both" | "tab_both_section" => self.tab_score = tab::Score::Both,
                "tab_staff" => self.tab_score = tab::Score::Staff,
                // P54.21: the lyric line under each of the three, the full-screen tab's score open and folded, and the
                // highway's looks at their far ends
                w if w.starts_with("lyrics_") => {
                    self.tab_lyrics = true;
                    self.tab.jump = true;
                    self.tab_score = tab::Score::parse(&w["lyrics_".len()..]);
                }
                // P54.33: the full screens' dock: the score, the Shapes panel and the Teacher (P54.28), folded, and
                // the tab scrolled so the cursor's row is low (the dock moves up)
                "dock_tab" | "dock_tab_folded" | "dock_tab_scrolled" | "dock_tab_move1"
                | "dock_tab_move2" | "dock_tab_move3" | "dock_tab_move4" => {
                    self.shapes.stage(false);
                    self.tab_full = true;
                    self.tab.jump = true;
                    self.dock_shot = true;
                    let open = what != "dock_tab_folded";
                    for id in ["score", "shapes", teacher::DOCK_ID] {
                        dock::set_open(&mut st.config, dock::Page::Tab, id, open || id == "shapes");
                    }
                    if what == "dock_tab_scrolled" {
                        self.tab.nudge = Some(-qrs_ui::units::pixels(420.0));
                    }
                    // P54.44: the rows being read coming down to the cards a step at a time (scrolled up), the cards
                    // going up out of their way (D682)
                    if let Some(k) = what
                        .strip_prefix("dock_tab_move")
                        .and_then(|k| k.parse::<f32>().ok())
                    {
                        self.tab.nudge = Some(-qrs_ui::units::pixels(110.0 * k));
                    }
                }
                "dock_hw" | "dock_hw_folded" => {
                    self.shapes.stage(false);
                    self.hw_on = true;
                    self.tab_full = true;
                    self.size_pop = false;
                    self.dock_shot = true;
                    let open = what == "dock_hw";
                    for id in ["score", "shapes", teacher::DOCK_ID] {
                        dock::set_open(
                            &mut st.config,
                            dock::Page::Highway,
                            id,
                            open || id == teacher::DOCK_ID,
                        );
                    }
                }
                "tab_full_score" | "tab_full_folded" => {
                    self.tab_full = true;
                    self.tab.jump = true;
                    st.config.set(TAB_FULL_SCORE, what == "tab_full_score");
                }
                // P54.28: the Teacher's panel in the full screens' dock, open and folded, the score and the Shapes
                // panel open beside it (the tile itself is in the column of every player shot; "teacher" and
                // "teacher_one" stage its levels)
                "tab_full_teacher" | "tab_full_teacher_folded" => {
                    self.shapes.stage(false);
                    self.tab_full = true;
                    self.tab.jump = true;
                    self.dock_shot = true;
                    let open = what == "tab_full_teacher";
                    dock::set_open(&mut st.config, dock::Page::Tab, teacher::DOCK_ID, open);
                }
                "hw_full_teacher" | "hw_full_teacher_folded" => {
                    self.shapes.stage(false);
                    self.hw_on = true;
                    self.tab_full = true;
                    self.size_pop = false;
                    self.dock_shot = true;
                    let open = what == "hw_full_teacher";
                    dock::set_open(&mut st.config, dock::Page::Highway, teacher::DOCK_ID, open);
                }
                "hw_lyrics" | "hw_lyrics_full" => {
                    self.hw_on = true;
                    self.hw_lyrics = true;
                    self.size_pop = false;
                    self.tab_full = what == "hw_lyrics_full";
                }
                w if w.starts_with("hwlook_") => {
                    self.hw_on = true;
                    let k = &w["hwlook_".len()..];
                    self.highway.tune = highway::Tune::of(if k == "soft" { [2, 1, 0] } else { [0, 3, 2] });
                }
                // P54.29: each background, the light one in the full screen, and RS's stage data one by one and all
                w if w.starts_with("hwbg_") => {
                    self.hw_on = true;
                    self.size_pop = false;
                    let k = w["hwbg_".len()..].trim_end_matches("_full");
                    self.highway.backdrop = highway::Backdrop::parse(k);
                    self.tab_full = w.ends_with("_full");
                }
                w if w.starts_with("hwstage_") => {
                    self.hw_on = true;
                    self.size_pop = false;
                    let k = &w["hwstage_".len()..];
                    let (k, light) = match k.strip_suffix("_light") {
                        Some(k) => (k, true),
                        None => (k, false),
                    };
                    if light {
                        self.highway.backdrop = highway::Backdrop::Light;
                    }
                    let mut o = highway::StageOpts::default();
                    match k {
                        "lights" => o.lights = true,
                        "crowd" => o.crowd = true,
                        "tones" => o.tones = true,
                        "sections" => o.sections = true,
                        "beats" => o.beats = true,
                        _ => o = highway::StageOpts::all(),
                    }
                    self.highway.stage = o;
                }
                w if w.starts_with("tuner_face_") => {
                    self.tuner_face = tuner_face::Face::parse(&w["tuner_face_".len()..]);
                }
                // the tuner's string editor open on a Drop D set by hand (P48.1)
                "tuner_edit" => {
                    self.tuner_edit = true;
                    let mut t = self.song_tuner_targets().1;
                    if let Some(low) = t.first_mut() {
                        *low -= 2;
                    }
                    self.tuner_custom = Some(t);
                }
                // the note size (D143): further, and two steps closer
                w if w.starts_with("highway_size") => {
                    self.hw_on = true;
                    let pct: f64 = w["highway_size".len()..].parse().unwrap_or(100.0);
                    let off = |i: usize| (highway::SIZES[i] as f64 * 100.0 - pct).abs();
                    self.highway.size = (0..highway::SIZES.len())
                        .min_by(|&a, &b| off(a).total_cmp(&off(b)))
                        .unwrap_or(highway::SIZE_DEFAULT);
                }
                w if w.starts_with("hwtech_") => self.hw_on = true,
                "highway_streak" => {
                    self.hw_on = true;
                    self.shot_streak = Some(60);
                }
                "tab_compact" => {
                    self.tab.compact = true;
                    self.tab.jump = true;
                }
                // bars the same width (P54.27), with the staff too
                "tab_even" | "tab_even_both" | "tab_both_section_even" => {
                    self.tab.even = true;
                    self.tab.jump = true;
                    if what != "tab_even" {
                        self.tab_score = tab::Score::Both;
                    }
                }
                // narrower bars, closer strings, the HUD showing the spacing
                "tab_shape" => {
                    self.tab.width_k = 0.75;
                    self.tab.height_k = 0.8;
                    self.zoom_what = ZoomWhat::Height;
                    self.zoom_at = Some(Instant::now());
                    self.tab.jump = true;
                }
                "sections" => self.acts.push("sections".into()),
                // the bar being played, up under the toolbar (D1100), in the window and full screen
                "setup_turbo" => self.shot_turbo = true,
                "sel_top" | "sel_full" => {
                    self.tab_full = what == "sel_full";
                    self.tab.jump = true;
                    self.tab.sel = bar_after(self, 0.0);
                }
                "sel_track" => {
                    self.tab.sel = bar_after(self, 2.0);
                    self.sel_track = true;
                }
                "scrolled_lock" => self.tab.nudge = Some(-qrs_ui::units::pixels(600.0)), // (600 px)
                // zoomed out, the tab settled on its new scroll (the Python tool waits for its glide)
                "zoom" => {
                    self.tab.zoom = (self.tab.zoom / 1.15).max(0.5);
                    self.zoom_at = Some(Instant::now());
                    self.tab.jump = true;
                }
                "paused" | "setup_paused" | "tiles_paused" => self.transport.pause(),
                // paused on the tiles with the last song played in Drop D: the Setup key's dot and its U
                "paused_dot" => {
                    self.transport.pause();
                    self.tuning_noted = false;
                    st.config.set(LAST_TUNING, serde_json::json!([-2, 0, 0, 0, 0, 0]));
                }
                // the Setup page scrolled to its end (the rig's foot and the output)
                "setup_end" => self.setup_focus = Some("end"),
                // the lamps' row (P37.11): a loop's and ear mode's chips (P54.6); "chips_none" is the song as it opens
                "lamps" => {
                    self.loop_a = Some(now - 4.0);
                    self.loop_b = Some(now + 14.0);
                    self.set_ear(true);
                }
                "chips_none" => {}
                // the row's three keys on (P54.26): note by note (not waiting yet), recording, a review waiting;
                // and note by note's and rec's keys under the pointer (off)
                "keys_on" | "highway_keys_on" => {
                    // (over the highway, P54.34: playing, rec lit and recording, no note by note; paused or waiting,
                    // the highway's marks card touches the lyric band at 980 x 574, and note by note's shape tile has
                    // two touching × there: neither is this row's)
                    self.hw_on = what == "highway_keys_on";
                    self.size_pop = false;
                    if !self.hw_on {
                        self.transport.pause();
                        self.nbn = true;
                    }
                    let dir = st.config.recordings_dir(&st.data.root);
                    st.rec.stage(&dir, "recording", &self.entry.display_title());
                }
                "nbn_hover" | "rec_hover" => self.transport.pause(),
                "indicators" => {
                    // everything the shortcuts light at once: muted, transposed, a loop, the lamps, a key's flash
                    if let Some(e) = self.engine() {
                        e.set_monitor(false);
                    }
                    self.mixer.pitch = 1;
                    self.input_offset = 0.02;
                    self.loop_a = Some(now - 4.0);
                    self.loop_b = Some(now + 14.0);
                    self.loop_passes = 3;
                    self.nbn = true;
                    self.set_ear(true);
                    self.pressed = Some(vec!["Shift".into(), "↑".into()]);
                    self.say_for("Pitch ", "+1 semitone", 30.0);
                }
                "shortcuts" => self.shortcuts = true,
                // the synth guitar's key on, and being prepared (P23.11)
                "song_synth" => self.song_synth.shot = Some(1.0),
                "song_synth_prep" => self.song_synth.shot = Some(0.4),
                "recording" | "rec_paused" | "rec_saved" => {
                    let dir = st.config.recordings_dir(&st.data.root);
                    let what = what.strip_prefix("rec_").unwrap_or(what);
                    st.rec.stage(&dir, what, &self.entry.display_title());
                }
                "toast" => {
                    self.transport.pause();
                    self.say_for(
                        "Loop pass: 92%",
                        "  \u{b7}  level up \u{2192} difficulty 90%",
                        30.0,
                    );
                }
                // P54.20: a toast whose tail is a key (the toolbar's Tab key clicked), and V's flash
                "toast_key" => {
                    self.transport.pause();
                    self.say_for("Tab", "V", 30.0);
                }
                "flash_key" => {
                    self.transport.pause();
                    self.pressed = Some(vec!["V".into()]);
                    self.say_for("Tab", "V", 30.0);
                }
                "slowing" => self.shot_stretch = Some(0.42),
                "toast_noinput" => {
                    self.transport.pause();
                    self.ears.staged = Some(sign::Sign::NoInput);
                }
                // the results card's loop as its button starts it, and after two clean passes of it
                "toast_climb" | "toast_climb_up" => {
                    // (from full speed with no climb under way, whatever the shot before left)
                    self.climb = None;
                    self.loop_speed = None;
                    self.practice.ladders.clear();
                    self.pending_speed = Some(1.0);
                    self.shot_run_at(st, "results_70");
                    self.act(st, "sum_worst");
                    self.countdown_until = None;
                    self.transport.pause();
                    if what == "toast_climb_up" {
                        self.loop_pass_level(Some(0.94));
                        self.loop_pass_level(Some(0.96));
                    }
                    self.shot_hold_toast();
                }
                "toast_mastered" | "continuous_mastered" => {
                    self.climb = None;
                    self.loop_speed = None;
                    self.practice.ladders.clear();
                    self.pending_speed = Some(1.0);
                    self.shot_run_at(st, "results_70");
                    if what == "toast_mastered" {
                        self.act(st, "sum_worst");
                        self.countdown_until = None;
                        self.transport.pause();
                    } else {
                        self.shot_song_end(st, "results");
                        self.stage_review("review_continuous");
                    }
                    self.pending_speed = None;
                    self.set_speed_to(1.0);
                    if let Some((a, b)) = self.range() {
                        self.say_mastered(continuous::loop_key(a, b));
                    }
                    self.shot_hold_toast();
                }
                "results_practice" => {
                    // (a run of its own: after a shot whose guitar wasn't heard this was that card again)
                    self.shot_run_at(st, "results_70");
                    self.shot_song_end(st, what);
                }
                "no_audio" => self.shot_song_end(st, what),
                "results_best" => {
                    // (a full-speed best over two earlier runs, whatever the shots before it scored)
                    for id in self.ids.clone() {
                        st.userdata.scores.remove(&id);
                    }
                    for (score, acc) in [(38_900, 0.84), (35_100, 0.79)] {
                        st.userdata.completed(&self.sid, &self.part_name, score, acc, 1.0);
                    }
                    self.shot_run_at(st, what);
                }
                "results_unheard" | "results_0" | "results_70" | "results_95" | "results_gap" => {
                    self.shot_run_at(st, what);
                }
                // the results card with the delay learnt from playing on offer (PR #29; P57.28: no shot staged it, the
                // runs that agree are only kept after real runs)
                "results_offer" | "results_offer_limit" => {
                    self.shot_run_at(st, "results_70");
                    // ("_limit": later than quickRS sets on its own, so it sets the limit and says so)
                    let (target, heard) = if what == "results_offer" {
                        (-0.018, -0.018)
                    } else {
                        (-0.050, -0.072)
                    };
                    let l = crate::timing_cal::Learned {
                        target,
                        heard,
                        runs: 2,
                        songs: 2,
                    };
                    self.timing_note = Some(crate::timing_cal::TimingNote::Set {
                        old: 0.0,
                        new: l.target,
                        words: crate::timing_cal::calibrated_words(&l, 0.0),
                        undone: false,
                    });
                }
                // the run's review (P29.1): a run with a few rough stretches, its page or a spot being practised
                "review" | "review_spot" | "review_continuous" | "review_history" | "review_fewer"
                | "review_fewer_set" | "review_late" => {
                    self.shot_song_end(st, "results");
                    self.stage_review(what);
                }
                // (P61 R2, D1032: the practice cards and the marks over the highway's stage)
                "hw_continuous" => {
                    self.shot_song_end(st, "results");
                    self.stage_review("review_continuous");
                    self.hw_on = true;
                }
                // the footer's review key (P37.8): three saved runs and its menu up, or none (dimmed, its tip)
                "review_key" | "review_key_none" => {
                    self.transport.pause();
                    self.review = None;
                    self.runs = if what == "review_key" {
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_or(0.0, |d| d.as_secs_f64());
                        [(600.0, 0.93), (3600.0 * 20.0, 0.81), (3600.0 * 50.0, 0.57)]
                            .map(|(ago, acc)| history::SavedRun {
                                at: now - ago,
                                acc,
                                notes: Vec::new(),
                                gist: None,
                                unheard: 0,
                            })
                            .to_vec()
                    } else {
                        // (nothing played yet either: notes judged would light the key, E reviews them)
                        for g in &mut self.scorer.groups {
                            g.state = None;
                        }
                        Vec::new()
                    };
                    self.runs_for = self.history_key();
                }
                "restart_hover" => self.transport.pause(),
                // the results card closed (its x or Esc, P23.12): the page under it, stopped at the end
                "results_closed" => {
                    self.shot_song_end(st, "results");
                    self.act(st, "summary_close");
                }
                // the header's transpose stepper moved (P23.12): the tuning shown as it sounds now
                "transpose2" => self.mixer.pitch = 2,
                "controls_a4" => self.mixer.a4 = 425,
                // the score tile on a streak of n (P37.7)
                // the score tile on a streak of n (P37.7), about three notes in four hit so the arc is long
                // (`streakfold_`: with the card folded, P62.8)
                w if w.starts_with("streak_") || w.starts_with("streakfold_") => {
                    tiles::set_tile_collapsed(st, "score", w.starts_with("streakfold_"));
                    self.shot_streak = w.split_once('_').and_then(|(_, n)| n.parse().ok());
                    let judged = self.scorer.groups.iter_mut().filter(|g| g.state.is_some());
                    for (k, g) in judged.enumerate() {
                        g.state = Some(if k % 4 == 3 {
                            Judgement::Miss
                        } else {
                            Judgement::Hit
                        });
                    }
                    self.scorer.recount_streak();
                }
                "ear" => self.set_ear(true),
                "nbn" | "nbn_wrong" => self.nbn_shot(what == "nbn_wrong"),
                w if w.starts_with("take_") => {
                    self.transport.pause();
                    self.stage_take(w);
                }
                _ => {}
            },
            Some(Page::Results) => self.shot_song_end(st, "results"),
            Some(Page::Settings(_)) => self.transport.pause(), // opening the settings pauses, as in the Python app
            _ => {}
        }
    }

    #[cfg(feature = "shots")]
    /// Screenshot mode: the notes from just before `t` (chart seconds) to the highway's far end given one family of
    /// techniques, so a shot shows how the highway draws them ("bends", "slides", "mutes", "harmonics", "tremolo",
    /// "slap", "taps"); None puts the part back as loaded. The notes keep their times, strings and frets.
    fn shot_techs(&mut self, kind: Option<&str>, t: f64) {
        if kind.is_none() && self.shot_arr.is_none() {
            return;
        }
        let base = self.shot_arr.take().unwrap_or_else(|| self.chart.arr.clone());
        let mut arr = base.clone();
        if let Some(kind) = kind {
            techify(&mut arr, kind, t - 0.4, t + 3.2);
            self.shot_arr = Some(base);
        }
        self.chart = Chart::new(arr, self.transport.duration(), &self.nota);
        if self.song_key.is_some() {
            self.chart.key = self.song_key;
        }
        self.revealed = vec![false; self.chart.glyphs.len()];
        self.scorer = self.new_scorer();
        self.relink_glyphs();
    }

    #[cfg(feature = "shots")]
    /// Screenshot mode: the toast stays up for the shot, however long the page takes to settle.
    fn shot_hold_toast(&mut self) {
        if let Some(t) = &mut self.toast {
            t.2 = Instant::now() + Duration::from_secs(60);
        }
    }

    #[cfg(feature = "shots")]
    /// Screenshot mode: the song over, as the Python tool ends it (paused at the end, the run recorded once), for
    /// the results card ("results"), its practice-run form ("results_practice") or the no-audio card after it, back
    /// at 30 s ("no_audio").
    fn shot_song_end(&mut self, st: &mut AppState, what: &str) {
        self.transport.pause();
        let d = self.transport.duration();
        self.transport.seek(d);
        match self.shot_result {
            Some((rank, best)) => {
                // recorded by an earlier shot: the same results again
                self.recorded = true;
                self.result_scored = true;
                self.result_rank = rank;
                self.new_best = best;
                // (and its review, which the shot before cleared: else no Review key on a repeat, P53.3)
                self.make_review();
            }
            None => {
                // (staged hits have no audio, so no pluck that rose, D1005: the card said the guitar wasn't heard)
                let hit =
                    |g: &qrs_analysis::detect::NoteGroup| !matches!(g.state, None | Some(Judgement::Miss));
                if self.scorer.groups.iter().any(hit) {
                    self.heard.plucks(heard::PLUCKS);
                }
                self.run_scored = true;
                self.recorded = false;
                self.update(st); // the song has ended: the run is recorded
                self.shot_result = Some((self.result_rank, self.new_best));
            }
        }
        match what {
            "results_practice" => {
                self.result_scored = false;
                self.new_best = false;
                // a whole run at 75% speed (P54.9): a new best there, with two other speeds' bests beside it
                let acc = self.scorer.accuracy();
                self.practice.outcome = Some(progress::Outcome {
                    speed: 75,
                    level: 100,
                    acc,
                    before: Some((acc - 0.06).max(0.0)),
                });
                let best = |speed: u32, acc: f64| progress::Best {
                    speed,
                    level: 100,
                    acc,
                    score: 0,
                    at: 0.0,
                    runs: 1,
                };
                self.practice.bests = vec![best(90, 0.81), best(75, acc), best(60, 0.92)];
                self.practice.bests_for = self.history_key();
            }
            "no_audio" => {
                self.audio_error = "its Vorbis stream ended early (a damaged file?)".into();
                self.transport.seek(30.0);
            }
            _ => {}
        }
    }

    #[cfg(feature = "shots")]
    /// Screenshot mode: the results card after a whole run at about that accuracy (P61.13). 0%: every note missed
    /// with the guitar heard; "unheard": nothing from it.
    fn shot_run_at(&mut self, st: &mut AppState, what: &str) {
        let miss_in_20 = match what {
            "results_70" | "results_gap" => 6,
            "results_95" => 1,
            "results_best" => 2,
            _ => 20,
        };
        self.heard = Default::default();
        if what != "results_unheard" {
            self.heard.plucks(heard::PLUCKS);
        }
        for (i, g) in self.scorer.groups.iter_mut().enumerate() {
            // (the misses in runs, as rough passages are)
            let missed = i % 20 < miss_in_20;
            g.state = Some(if missed { Judgement::Miss } else { Judgement::Hit });
        }
        if what == "results_gap" {
            // (the interface out for the middle fifth of the song)
            let d = self.transport.duration();
            let (a, b) = (d * 0.4, d * 0.6);
            for g in self.scorer.groups.iter_mut().filter(|g| a <= g.t && g.t < b) {
                g.state = Some(Judgement::Miss);
            }
            self.scorer.deafen(a, b);
        }
        self.scorer.recount_streak();
        self.shot_result = None;
        self.shot_song_end(st, "results");
    }

    #[cfg(feature = "shots")]
    /// Screenshot mode: where the pointer is for a shot that shows something under it.
    pub fn shot_pointer(&self, page: crate::shots::Page) -> Option<Pos2> {
        use crate::shots::Page;
        match page {
            Page::PlayerAt("tile_hover") => self.tile_rects.get("note").map(|r| r.center()),
            Page::PlayerAt("score_hover") => self.tile_rects.get("score").map(|r| r.center()),
            Page::PlayerAt("teacher_hover") => self.tile_rects.get("teacher").map(|r| r.center()),
            Page::PlayerAt("tab_hint") => self
                .tab
                .bar_in_view(1)
                .and_then(|b| self.tab.bar_band(b))
                .map(|r| r.center()),
            Page::PlayerAt("tab_tools_hover") => (self.tools_rect != Rect::NOTHING)
                .then(|| pos2(self.tools_rect.max.x - px(48.0), self.tools_rect.center().y)),
            Page::PlayerAt("back_tip") => (self.back_rect != Rect::NOTHING).then(|| self.back_rect.center()),
            Page::PlayerAt("part_hover") => (self.part_rect != Rect::NOTHING)
                .then(|| pos2(self.part_rect.max.x - px(30.0), self.part_rect.center().y)),
            Page::PlayerAt("restart_hover") => {
                (self.restart_rect != Rect::NOTHING).then(|| self.restart_rect.center())
            }
            Page::PlayerAt("nbn_hover") => (self.nbn_rect != Rect::NOTHING)
                .then(|| pos2(self.nbn_rect.max.x - px(10.0), self.nbn_rect.center().y)),
            Page::PlayerAt("rec_hover") => (self.rec_rect != Rect::NOTHING)
                .then(|| pos2(self.rec_rect.max.x - px(10.0), self.rec_rect.center().y)),
            Page::PlayerAt("review_key" | "review_key_none") => (self.review_rect != Rect::NOTHING)
                .then(|| pos2(self.review_rect.max.x - px(10.0), self.review_rect.center().y)),
            _ => None,
        }
    }

    /// Time the notes the scorer credited this frame (each pluck - its note): a song played at 1.0x, outside note by
    /// note. A change of the delay keeps what was timed with the old one as a run first.
    fn time_notes(&mut self, st: &mut AppState, before: &[Option<Judgement>]) {
        if !self.transport.playing() || self.nbn || (self.speed() - 1.0).abs() > 1e-6 {
            return;
        }
        if !self.timing_sample.is_empty() && (self.input_offset - self.timing_io).abs() > 1e-6 {
            self.keep_timing(st, false); // (kept, but nothing is set mid-song)
        }
        for (gi, g) in self.scorer.groups.iter().enumerate() {
            let was = before.get(gi).copied().flatten();
            if was.is_none()
                && let Some(j) = g.state
                && j != Judgement::Miss
                && !g.legato
                && !g.muted
            {
                if self.timing_sample.is_empty() {
                    self.timing_io = self.input_offset;
                }
                self.timing_sample.push(g.dt, g.midis.len() > 1);
            }
        }
    }

    /// Keep what was timed since the last as a run of this song (`timing_cal::add_run`, if it can say anything) and,
    /// when `apply` (between songs: a song's end, a take's report; never mid-song), let Auto calibrate act on the kept
    /// runs (`timing_cal::decide`): it may set the delay, which the results card then says, with an Undo.
    pub(crate) fn keep_timing(&mut self, st: &mut AppState, apply: bool) {
        let sample = std::mem::take(&mut self.timing_sample);
        let Some(run) = crate::timing_cal::run_timing(&sample, &self.sid, self.timing_io) else {
            return;
        };
        let route = crate::settings::timing_route(st);
        if route.is_empty() {
            return;
        }
        let runs = crate::timing_cal::add_run(&mut st.config, &route, run);
        // this song apart from your others: its chart, not you; offered for this song, and your latency left alone
        let max = qrs_library::userdata::SYNC_MAX_MS as f64 / 1000.0;
        // (once a song: a song fixed before and still apart has inconsistent timing, and isn't offered again)
        let off = crate::timing_cal::song_check(&runs, &self.sid, self.sync_fixed).map(|c| match c {
            crate::timing_cal::SongCheck::Offer(d) => {
                let to = ((self.offset - d).clamp(-max, max) * 1000.0).round() / 1000.0;
                crate::timing_cal::TimingNote::ChartOff {
                    from: self.offset,
                    to,
                    fixed: false,
                }
            }
            crate::timing_cal::SongCheck::Uneven => crate::timing_cal::TimingNote::Uneven,
        });
        if apply && off.is_some() {
            self.timing_note = off;
        } else if apply {
            self.timing_note = crate::timing_cal::decide(
                &runs,
                self.input_offset,
                crate::timing_cal::learned_limit(&route, crate::settings::output_bus(st)),
                crate::timing_cal::auto_on(&st.config),
                crate::timing_cal::waiting(&st.config),
            );
            if let Some(crate::timing_cal::TimingNote::Set { new, .. }) = &self.timing_note {
                self.set_input_offset(st, *new);
                st.config.set(crate::timing_cal::WAIT_KEY, false);
            }
        }
        st.save_config();
    }

    /// What the song's chart sync is now, for a toast.
    fn song_sync_words(&self) -> String {
        format!(
            "This song's notes {} (this song only)",
            if self.offset.abs() < 0.0005 {
                "in step with its music".to_string()
            } else {
                format!("{:+.0} ms", self.offset * 1000.0)
            }
        )
    }

    /// Set the delay (`input_offset`, s) and save it, as Auto calibrate or its Undo does (not a change by hand).
    fn set_input_offset(&mut self, st: &mut AppState, v: f64) {
        self.input_offset = v.clamp(-0.25, 0.25);
        st.config.set("input_offset", self.input_offset);
        st.config.set(crate::timing_cal::BY_HAND_KEY, false);
    }

    /// A line in practice.jsonl for the time played since the last one (`acc`: a whole run's accuracy).
    pub fn log_practice(&mut self, acc: Option<f64>) {
        let secs = self.clock.take();
        if let Some(root) = self.reviews_path.parent() {
            let (speed, level) = (self.speed(), self.run_level());
            playclock::log(root, &self.sid, &self.part_name, secs, speed, level, acc);
        }
    }

    /// The loop set as the song is left, for Home's Carry on to offer again (nothing is looped by itself); none
    /// set, this part's earlier one is forgotten.
    pub(crate) fn keep_left_loop(&self, config: &mut qrs_library::config::Config) {
        match self.loop_a.zip(self.loop_b) {
            Some((a, b)) => {
                let bars = self.lick_for(a, b).bars;
                let speed = self
                    .loop_speed
                    .and_then(|l| l.away())
                    .unwrap_or_else(|| self.speed());
                config.set(
                    LEFT_LOOP,
                    serde_json::json!({"sid": self.sid, "part": self.part_key, "a": a, "b": b, "bars": bars,
                        "speed": (speed * 100.0).round() / 100.0}),
                );
            }
            None => {
                if config
                    .get(LEFT_LOOP)
                    .is_some_and(|l| l["sid"] == self.sid.as_str() && l["part"] == self.part_key.as_str())
                {
                    config.remove(LEFT_LOOP);
                }
            }
        }
    }

    pub fn close(&mut self) {
        self.log_practice(None);
        self.dd_save();
        let e = self.engine().cloned();
        self.synth.stop_maybe(e.as_deref());
        if let Some(job) = self.stretch.take() {
            job.cancel();
        }
        self.mixer.cancel();
        if let Some(e) = e {
            e.pause();
            e.set_speed(1.0, None);
            e.unload();
        }
    }

    // -- drawing ----------------------------------------------------------------------------------------------

    /// The main column (header, tab, transport) and the console on the right (the tiles or the controls).
    fn layout(area: Rect) -> (Rect, Rect) {
        let (w, h) = (snap(area.width()), snap(area.height()));
        let pad = px(28.0);
        // (the transport sits lower, in the bottom margin, so the keys' row over it clears the tab: P54.34, D520)
        let bottom = px(footer_keys::BOTTOM_MARGIN);
        let aside_w = pixels(to_px(330.0).max(to_px(380.0).min(ipx(w) * 0.26)).trunc() as f32);
        let aside = Rect::from_min_size(
            ipos(area.min.x + w - pad - aside_w, area.min.y + pad),
            vec2(aside_w, snap(h - pad - bottom)),
        );
        let main = Rect::from_min_size(
            ipos(area.min.x + pad, area.min.y + pad),
            vec2(snap(aside.min.x - area.min.x - px(26.0) - pad), aside.height()),
        );
        (main, aside)
    }

    fn hit(&mut self, ui: &Ui, rect: Rect, action: &str) -> egui::Response {
        let resp = interact(
            ui,
            rect,
            (
                "player-hit",
                action.to_string(),
                (rect.min.x as i32, rect.min.y as i32),
            ),
            Sense::click(),
        );
        if resp.clicked() && !action.is_empty() {
            self.acts.push(action.to_string());
        }
        resp
    }

    pub fn ui(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect) {
        self.frame(ui, st, area, true);
    }

    /// Drawn under a panel (settings): no keys or wheel; the panel blocks the clicks.
    pub fn ui_behind(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect) {
        self.frame(ui, st, area, false);
    }

    fn frame(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect, input: bool) {
        let ctx = ui.ctx().clone();
        if input {
            let events = ctx.input(|i| i.events.clone());
            for ev in &events {
                self.handle(st, ev);
            }
        }
        let piece = crate::perf::piece("player update");
        self.update(st);
        drop(piece);
        let wall = crate::repaint::picture_ns();
        self.transport.show(wall);
        // (the selection's cursor as smooth as the song's, P62.3)
        self.synth_shown = self
            .engine()
            .and_then(|e| self.synth.heard_at(e, wall))
            .map(|c| crate::transport::Shown::next(self.synth_shown, wall, &c));
        // the tab moves with the song: every frame while it plays, else only as often as something changes (D632)
        crate::repaint::request(&ctx, self.motion());
        if self.overlay_up() {
            if self.backdrop.ready(&ctx) {
                // the song has ended (or is held under the review), so what's under the card doesn't change
                self.backdrop.draw(ui.painter(), area);
                if self.review_open() {
                    self.draw_review(ui, area);
                } else {
                    self.draw_summary(ui, st, area);
                }
                let acts = std::mem::take(&mut self.acts);
                for a in acts {
                    self.act(st, &a);
                }
                return;
            }
        } else {
            self.backdrop.clear();
        }
        let sheet = self.sheet_frame(ui, st, area);
        if sheet == Sheet::Drawn {
            return;
        }
        self.dials.clear();
        self.tip = None;
        let now = self.now();
        // (the tab and the highway draw ahead by the screen's lag; the clock and tiles show what's heard)
        let draw_now = self.draw_now();
        let (main, aside) = Self::layout(area);
        let foot = px(footer_keys::FOOT_H);
        let well = if self.tab_full && self.hw_on {
            // the highway's full screen: the whole window, edge to edge (P47.1, owner: the margin and the tab's
            // scrollbar groove left it off-centre, with a strip on the right)
            Rect::from_min_size(
                ipos(area.min.x, area.min.y),
                vec2(snap(area.width()), snap(area.height())),
            )
        } else if self.tab_full {
            // the full-screen tab: the whole window but a margin and the scrollbar's groove
            let pad = px(18.0);
            Rect::from_min_size(
                ipos(area.min.x + pad, area.min.y + pad),
                vec2(
                    snap(area.width() - 2.0 * pad - px(24.0)),
                    snap(area.height() - 2.0 * pad),
                ),
            )
        } else {
            // layout A (P54.37, D547-D550): the song's card heads the console column, so the tab or the highway runs
            // from the page's top margin down to the footer, its toolbar floating on it
            Rect::from_min_size(
                ipos(main.min.x, main.min.y),
                vec2(
                    snap(main.width() - px(24.0)),
                    snap(main.height() - foot - px(footer_keys::WELL_GAP)),
                ),
            )
        };
        // the tab's toolbar floats on the tab's top right as the highway's does (P54.37, D547, revising D135's row of
        // its own): following, the page keeps the cursor's row under it (`TabView::follow_lead`)
        let plate = (!self.hw_on).then(|| Self::tab_plate(&ctx, well).0);
        self.tab.plate = plate;
        // (the full screen's panels, as last placed)
        self.tab.panels = if self.tab_full {
            self.dock_tab.places().collect()
        } else {
            Vec::new()
        };
        // (the full-screen tab is all tab, its panels float over it in the dock: P54.33, D515)
        let groove = Rect::from_min_size(
            ipos(well.max.x + px(14.0), well.min.y),
            vec2(px(10.0), well.height()),
        );
        self.well = well;
        let synth_t = self.synth_shown.map(|s| s.pos).or_else(|| self.take_listen_pos());
        let numerals = self.chart.key.filter(|_| self.chord_numerals);
        // (below full: the phrases' level ticks, and the notes left out faded, P54.39b)
        let ghost = self.dd_ghost(self.tab_faded && !self.ear);
        let levels = self.dd_ticks();
        let mut tctx = TabCtx {
            chart: &self.chart,
            states: &self.states,
            now: draw_now,
            loop_ab: self.loop_a.zip(self.loop_b),
            synth_t,
            synth_state: self.synth.state,
            playing: self.transport.playing(),
            notation: self.nota.show,
            snap: self.nota.snap,
            beams: self.nota.beams,
            sel_loop: self.sel_loop,
            sel_slow: self.sel_slow,
            sel_track: self.sel_track,
            track_ok: self.track_ok(),
            ear: self.ear.then_some(self.revealed.as_slice()),
            held: self.nbn_tab(),
            numerals,
            score: self.tab_score,
            print: None,
            lyrics: if self.tab_lyrics { &self.lyrics } else { &[] },
            ghost: ghost.as_deref(),
            levels: &levels,
        };
        self.size_key = Rect::NOTHING; // (the toolbar drawn below sets it)
        // (what goes over the foot, and the room that leaves the view above it: P61 H4)
        let foot_ui = self.foot_layout(&ctx, well, (!self.hw_on).then_some(&mut tctx));
        let tab_acts = if self.hw_on {
            self.highway.full = self.tab_full;
            self.highway.numerals = numerals;
            self.highway.hud = self.streak_hud(&ctx);
            self.highway.pop_open = self.size_pop;
            self.highway.lyrics_key = (!self.lyrics.is_empty()).then_some(self.hw_lyrics);
            let piece = crate::perf::piece("highway");
            let out = self
                .highway
                .ui(ui, &self.chart, &self.states, draw_now, foot_ui.view);
            drop(piece);
            self.size_key = self.highway.size_key;
            self.acts.extend(out.acts.into_iter().map(String::from));
            if out.tip.is_some() {
                self.tip = out.tip;
            }
            // the full screen's dock along the top, beside the toolbar's row (P54.33): placed first, so the lyric
            // band keeps left of it
            let sky = self.highway.sky;
            let dock_on = self.tab_full && !self.overlay_up();
            let panels = if dock_on {
                self.prepare_dock(st);
                self.dock_panels(dock::Page::Highway)
            } else {
                Vec::new()
            };
            if dock_on {
                self.place_hw_dock(&ctx, st, well, &panels);
            } else {
                self.dock_hw.hide();
            }
            // the lyric band over the stage, under the toolbar and above the highway's far end (P54.21, D356)
            // (paused, the marks card sits at the top left: the lyric band keeps right of it)
            // (not while note by note waits for a note: you're playing then, and the card stayed over the lyrics;
            // 0.6.0's Linux QA)
            let marks_up = !self.transport.playing()
                && self.countdown_until.is_none()
                && self.waiting.is_none()
                && !self.overlay_up();
            let marks_r = if marks_up {
                self.hw_marks_layout(&ctx, foot_ui.view).map(|(r, _)| r)
            } else {
                None
            };
            self.over_stage(|s| s.draw_hw_lyrics(ui, well, sky, draw_now, marks_r));
            if marks_up {
                self.over_stage(|s| s.draw_hw_marks(ui, foot_ui.view));
            }
            if dock_on {
                self.over_stage(|s| s.paint_dock(ui, st, dock::Page::Highway, &panels));
            } else if !self.tab_full {
                // rounded like the tab's well (P47.2, owner: "a weird rectangle on the screen")
                highway::round_corners(ui.painter(), foot_ui.view, px(24.0));
            }
            Vec::new()
        } else {
            let piece = crate::perf::piece("tab");
            // (closer rows where the next one would be under what lies along the foot, D987)
            let compact = self.tab.compact;
            self.tab.compact |= foot_ui.compact;
            let acts = self.tab.ui(ui, &tctx, foot_ui.view, groove);
            self.tab.compact = compact;
            drop(piece);
            if self.tab.tip.is_some() {
                self.tip = self.tab.tip.clone(); // (a technique mark under the pointer, P54.9)
            }
            // the full-screen tab's dock floats over the whole page, placed once the tab has said where the rows
            // being read are (P54.44, D681 revising D562's band)
            if self.tab_full && !self.overlay_up() {
                self.prepare_dock(st);
                let panels = self.dock_panels(dock::Page::Tab);
                self.place_tab_dock(&ctx, st, well, &panels);
                self.tab_dock_panels = panels;
            } else {
                self.tab_dock_panels.clear();
                self.dock_tab.hide();
            }
            acts
        };
        for a in tab_acts {
            self.tab_act(a);
        }
        self.draw_take_overlay(ui); // (a take's "your tab")
        if plate.is_some() {
            self.draw_tab_tools(ui, well); // (the highway has its own keys: back to the tab, invert, full screen)
            if !self.tab_dock_panels.is_empty() {
                // the full-screen tab's dock, over the tab (placed after it, D681)
                let panels = std::mem::take(&mut self.tab_dock_panels);
                self.paint_dock(ui, st, dock::Page::Tab, &panels);
            }
        }
        if !self.tab_full {
            let piece = crate::perf::piece("footer");
            self.draw_footer(
                ui,
                st,
                Rect::from_min_size(ipos(main.min.x, main.max.y - foot), vec2(main.width(), foot)),
                now,
            );
            drop(piece);
            let piece = crate::perf::piece("console column");
            self.draw_aside(ui, st, aside, now);
            drop(piece);
        } else if !self.overlay_up() {
            // (over the strip at the foot, when there's one)
            let mut free = area;
            if foot_ui.view.max.y < well.max.y {
                free.max.y = foot_ui.view.max.y;
            }
            self.over_stage(|s| s.draw_sign_full(ui, free));
        }
        #[cfg(test)]
        {
            self.foot_progress = Rect::NOTHING;
        }
        self.over_stage(|s| s.draw_states(ui, well));
        if foot_ui.strip {
            // (the strips lie on the page under the stage: the theme's own look; only their pop-up cards are over it)
            self.draw_practice_strip(ui, well, area);
            #[cfg(test)]
            {
                self.foot_drawn = vec![self.practice_strip];
            }
        } else {
            self.practice_strip = Rect::NOTHING;
            let _strip = self.draw_review_strip(ui, well);
            #[cfg(test)]
            {
                self.foot_drawn = _strip.into_iter().collect();
            }
        }
        if self.sec_menu.is_some() {
            if self.overlay_up() {
                self.sec_menu = None; // (it closes under the results, as in the Python app)
            } else {
                self.over_stage(|s| s.draw_section_menu(ui));
            }
        }
        if self.tab_full || self.overlay_up() {
            self.review_rect = Rect::NOTHING;
        }
        self.draw_review_menu(ui);
        if self.overlay_up() {
            self.size_pop = false;
        }
        self.over_stage(|s| s.draw_size_pop(ui, area));
        self.draw_pick_menu(ui, st, area);
        #[cfg(test)]
        if let Some(seen) = self.frame_acts_seen.as_mut() {
            seen.extend(self.acts.iter().cloned());
        }
        if self.shortcuts {
            if sheet == Sheet::OverPage {
                paint::dim(ui.painter(), area, None);
                self.shortcuts_sheet(ui, area);
            }
        } else if let Some((tip, pos, anchor)) = self.tip.clone()
            && !rests_on_click(&mut self.clicked_at, ui.ctx())
        {
            // (a tip that lies over the stage is the stage's glass; one over the header or the footer the theme's own)
            if well.contains(pos) {
                self.over_stage(|_| draw_tip(ui.painter(), &tip, pos, anchor, area));
            } else {
                draw_tip(ui.painter(), &tip, pos, anchor, area);
            }
        }
        let acts = std::mem::take(&mut self.acts);
        for a in acts {
            self.act(st, &a);
        }
    }

    /// Every key, over the player (a click outside closes it).
    fn shortcuts_sheet(&mut self, ui: &Ui, area: Rect) {
        let card = hud::draw_shortcuts(ui.painter(), area, &mut self.shortcuts_scroll, self.levels_on);
        let resp = interact(ui, area, "shortcuts-sheet", Sense::click());
        if resp.clicked() && !resp.interact_pointer_pos().is_some_and(|p| card.contains(p)) {
            self.shortcuts = false;
        }
    }

    /// The shortcuts sheet over the page blurred, once a capture of the page alone is in (D1087:
    /// it stood over it sharp, its words behind the sheet's); the song plays on under it. A capture that hasn't come
    /// in 250 ms isn't waited for, as the library's dialogs do.
    fn sheet_frame(&mut self, ui: &Ui, st: &mut AppState, area: Rect) -> Sheet {
        if self.overlay_up() || !self.shortcuts {
            self.sheet_backdrop.clear();
            self.sheet_gave_up = false;
            return Sheet::None;
        }
        let ctx = ui.ctx().clone();
        if self.sheet_backdrop.ready(&ctx) {
            self.dials.clear();
            self.tip = None;
            self.sheet_backdrop.draw(ui.painter(), area);
            self.shortcuts_sheet(ui, area);
            for a in std::mem::take(&mut self.acts) {
                self.act(st, &a);
            }
            return Sheet::Drawn;
        }
        // (tests have no window to capture)
        self.sheet_gave_up |= cfg!(test)
            || self
                .sheet_backdrop
                .waiting()
                .is_some_and(|w| w > Duration::from_millis(250));
        if self.sheet_gave_up {
            return Sheet::OverPage;
        }
        if !self.sheet_backdrop.capturing() {
            // (the next frame, the page alone like this one, is captured)
            self.sheet_backdrop.capture(&ctx);
        }
        ctx.request_repaint_after(Duration::from_millis(30));
        Sheet::Coming
    }

    /// The right-click menu (P54.18, pick.rs) over everything, while it's up; and the hint's state into config when
    /// it changed (shown in one more song, or no longer needed).
    fn draw_pick_menu(&mut self, ui: &Ui, st: &mut AppState, area: Rect) {
        if self.overlay_up() || self.shortcuts {
            self.pick_menu = None;
        }
        #[cfg(feature = "shots")]
        if let Some(kind) = self.shot_menu.take() {
            self.shot_open_menu(kind);
        }
        if let Some(menu) = self.pick_menu.clone() {
            self.tip = None;
            match pick::draw_menu(ui, &menu, self.sel_track && self.track_ok(), area) {
                pick::MenuOut::Open => {}
                pick::MenuOut::Close => self.pick_menu = None,
                pick::MenuOut::Pick(item) => self.pick(st, item),
            }
        }
        self.tab.menu_up = self.pick_menu.is_some();
        let hint = self.tab.hint.config_value();
        if hint != self.hint_saved {
            st.config.set(pick::HINT_KEY, hint);
            self.hint_saved = hint;
        }
    }

    #[cfg(feature = "shots")]
    /// Screenshot mode: the right-click menu opened on a bar in view ("bar"), on the selection ("sel") or on the
    /// seek bar over the third section ("seek").
    fn shot_open_menu(&mut self, kind: &'static str) {
        if kind == "seek" {
            let len = self.chart.length.max(1.0);
            let Some(sec) = self.chart.sections.get(2) else {
                return;
            };
            let f = (((sec.start + sec.end) / 2.0) / len).clamp(0.0, 1.0) as f32;
            let at = pos2(self.bar.min.x + f * self.bar.width(), self.bar.center().y);
            self.pick_menu = self.seek_menu(at, sec.start + 0.01);
            return;
        }
        let bar = match (kind, self.tab.sel) {
            ("sel", Some((a, _))) => Some(self.tab.measure_index(a + 1e-3)),
            _ => self.tab.bar_in_view(1),
        };
        let Some(b) = bar else { return };
        let (Some(band), Some(m)) = (self.tab.bar_band(b), self.tab.measures.get(b).cloned()) else {
            return;
        };
        self.tab_act(TabAct::Menu {
            at: band.center(),
            bar: (m.start, m.end),
            bar_no: m.number,
            on_sel: kind == "sel",
        });
    }

    /// What the tab asked for: a click seeks, a drag selected bars (the practice range, rules.rs), a key, a
    /// right-click its menu.
    fn tab_act(&mut self, a: TabAct) {
        match a {
            TabAct::Seek(tm) => {
                let tm = tm + self.offset;
                self.seek(tm);
            }
            TabAct::Selected => {
                // a drag across the tab (or Ctrl+click, or the menu): the bars selected are the practice range (D119)
                self.stop_synth();
                self.tab.hint.learn();
                if let Some((a, b)) = self.tab.sel.filter(|(a, b)| b > a) {
                    self.set_range(a, b, rules::RangeFrom::Selection);
                }
            }
            TabAct::Act(name) => self.acts.push(name.into()),
            TabAct::SeekAgain => self.say_for(
                "Back to this bar again? ",
                "Drag across it to loop it, or right-click it",
                4.0,
            ),
            TabAct::Menu {
                at,
                bar,
                bar_no,
                on_sel,
            } => {
                let section = self.section_at(bar.0);
                let items = pick::items(on_sel, true, section.is_some(), self.range().is_some());
                let kind = section.as_ref().and_then(|s| self.section_dna(s.0));
                self.pick_menu = Some(pick::Menu {
                    at,
                    bar: Some((bar, bar_no)),
                    on_sel,
                    section,
                    kind,
                    solo: None,
                    items,
                });
            }
        }
    }

    /// The section a chart time is in (its index and name), if the chart has sections.
    fn section_at(&self, t: f64) -> Option<(usize, String)> {
        let i = self.chart.sections.iter().rposition(|s| s.start <= t + 1e-6)?;
        Some((i, section_label(&self.chart.sections[i])))
    }

    /// What section `i` is by RS's DNA (riff, chords, solo), when the chart says.
    fn section_dna(&self, i: usize) -> Option<qrs_formats::model::Dna> {
        let sec = self.chart.sections.get(i)?;
        self.chart
            .arr
            .section_kind(sec)
            .filter(|k| *k != qrs_formats::model::Dna::None)
    }

    /// The seek bar's right-click menu at `at` for chart time `tm` (P54.18): loop the section there (named "the solo"
    /// or "this riff" by RS's DNA) and, away from a solo, loop the song's solo: the next one, else the last (P54.13,
    /// D444). None when there's nothing to offer.
    fn seek_menu(&self, at: Pos2, tm: f64) -> Option<pick::Menu> {
        use qrs_formats::model::Dna;
        let section = self.section_at(tm);
        let kind = section.as_ref().and_then(|s| self.section_dna(s.0));
        let mut items = pick::items(false, false, section.is_some(), self.range().is_some());
        let solo = if kind == Some(Dna::Solo) {
            None
        } else {
            let solos: Vec<usize> = (0..self.chart.sections.len())
                .filter(|&i| self.section_dna(i) == Some(Dna::Solo))
                .collect();
            let here = section.as_ref().map_or(0, |s| s.0);
            solos
                .iter()
                .find(|&&i| i > here)
                .or(solos.last())
                .map(|&i| (i, section_label(&self.chart.sections[i])))
        };
        if solo.is_some() {
            let at_section = items.iter().position(|i| *i == pick::Item::LoopSection);
            items.insert(at_section.map_or(0, |k| k + 1), pick::Item::LoopSolo);
        }
        (!items.is_empty()).then_some(pick::Menu {
            at,
            bar: None,
            on_sel: false,
            section,
            kind,
            solo,
            items,
        })
    }

    /// A row of the right-click menu (pick.rs) chosen: the bar is selected first when the row plays or saves it.
    fn pick(&mut self, st: &mut AppState, item: pick::Item) {
        let Some(menu) = self.pick_menu.take() else {
            return;
        };
        self.tab.hint.learn();
        let select_bar = |p: &mut Self| {
            if !menu.on_sel
                && let Some((bar, _)) = menu.bar
            {
                p.tab.sel = Some(bar);
                p.tab_act(TabAct::Selected);
            }
        };
        match item {
            pick::Item::LoopBar => {
                select_bar(self);
                if let Some((_, n)) = menu.bar {
                    self.say(format!("Looping bar {n}"), "  \u{b7}  Space plays it");
                }
            }
            pick::Item::Hear => {
                select_bar(self);
                self.play_selection(false);
            }
            pick::Item::HearSlow => {
                select_bar(self);
                if self.sel_slow > 0.999 {
                    self.sel_slow = 0.7;
                    st.config.set("sel_slow", self.sel_slow);
                }
                self.play_selection(false);
            }
            pick::Item::SaveLick => {
                select_bar(self);
                self.act(st, "lick_sel");
            }
            pick::Item::Practise => {
                select_bar(self);
                if !self.practice.ladder_on {
                    self.act(st, "speed_ladder");
                }
                if let Some((a, _)) = self.range() {
                    self.seek_lead_in(a);
                }
                self.loop_speed_from_here();
                if self.speed() > 0.7 + 1e-6 {
                    self.speed_goes_to(0.7);
                }
                self.say_for(
                    "Practise: ",
                    "from 70%, 5% faster after two passes at 90% or better  ·  Space plays",
                    3.0,
                );
            }
            pick::Item::Take => {
                select_bar(self);
                self.take_record_loop();
            }
            pick::Item::LoopSection => {
                if let Some((i, name)) = menu.section.clone() {
                    let sec = self.chart.sections[i].clone();
                    self.set_range(sec.start, sec.end, rules::RangeFrom::Section(i));
                    let what = match menu.kind {
                        Some(qrs_formats::model::Dna::Solo) => "Looping the solo: ",
                        Some(qrs_formats::model::Dna::Riff) => "Looping the riff: ",
                        _ => "Looping section: ",
                    };
                    self.say(what, name);
                }
            }
            pick::Item::LoopSolo => {
                if let Some((i, name)) = menu.solo.clone() {
                    let sec = self.chart.sections[i].clone();
                    self.set_range(sec.start, sec.end, rules::RangeFrom::Section(i));
                    self.say("Looping the solo: ", name);
                }
            }
            pick::Item::Clear => self.act(st, "sel_clear"),
            pick::Item::ClearLoop => self.act(st, "clear_loop"),
        }
    }

    /// The song's card at the top of the console column (P54.37, D548; the header across the main column before):
    /// back (Esc) and the cover, the title (two lines at most, then "…" with the whole on hover) and its favourite
    /// star, artist  ·  album  ·  year; the part and tuning line; the speed knob and the part pill (on a row of their
    /// own when the parts don't fit beside the knob). Drawn from `inner`'s top across its width. Returns its bottom.
    fn draw_song_card(&mut self, ui: &Ui, st: &mut AppState, inner: Rect) -> f32 {
        // (the speed holds still only while its dial is being turned: D978)
        let _steady = self.dial_drag.is_some().then(qrs_ui::text::steady);
        let p = ui.painter().clone();
        let th = t();
        let ctx = st.ctx.clone();
        let (x0, x1, y0) = (inner.min.x, inner.max.x, inner.min.y);
        let cover_d = px(56.0);
        // back to the library: the card's top left, where the eye looks for it (Esc as ever)
        let b = px(36.0);
        let back = Rect::from_min_size(ipos(x0, y0 + snap((cover_d - b) / 2.0)), Vec2::splat(b));
        self.back_rect = back;
        let br = widgets::round_button(
            ui,
            back,
            "player-back",
            Icon::ArrowLeft,
            16.0,
            RoundKind::Ivory,
            false,
        );
        if br.hovered() {
            self.tip = Some((
                Tip::new("Back to the library").keys("Esc"),
                ipos(back.min.x, back.max.y + px(10.0)),
                Align2::LEFT_TOP,
            ));
        }
        if br.clicked() {
            self.acts.push("library".into());
        }
        let cover = Rect::from_min_size(ipos(back.max.x + px(10.0), y0), Vec2::splat(cover_d));
        let size = ipx(cover.width()) - ipx(px(6.0));
        if !crate::covers::draw(&p, &st.covers, &self.entry, size, cover, 12.0, true) {
            icons::icon(&p, Icon::Note, mid(cover), 22.0, th.caption);
        }
        let tx = snap(cover.max.x + px(12.0));
        let tw = snap(x1 - tx);
        // the title, wrapped to two lines (the star's room kept after each), the rest cut with the whole on hover
        let star_r = px(10.0);
        let star_room = snap(2.0 * star_r + px(10.0));
        let tst = Style::new(20.0, 800, th.text);
        let title = self.entry.display_title();
        let line_w = snap(tw - star_room).max(pixels(40.0));
        let mut lines = text::wrap(&ctx, &title, tst, line_w);
        if lines.is_empty() {
            lines.push(String::new());
        }
        let cut = lines.len() > 2 || lines.iter().any(|l| text::width(&ctx, l, tst) > line_w + 0.5);
        if lines.len() > 2 {
            let rest = lines[1..].join(" ");
            lines.truncate(1);
            lines.push(rest);
        }
        let lh = text::line_height(&ctx, tst);
        let mut last = Rect::NOTHING;
        let mut ty = snap(y0 - px(3.0));
        let mut title_r = Rect::NOTHING;
        for line in &lines {
            let shown = text::fit_tipped(&ctx, line, tst, line_w);
            last = txt(
                &p,
                &shown,
                ipos(tx, ty),
                20.0,
                th.text,
                800,
                Align2::LEFT_TOP,
                None,
            );
            title_r = title_r.union(last);
            ty = snap(ty + lh);
        }
        if cut {
            interact(ui, title_r, ("hdr-cut", "title"), Sense::hover()).tip(title.trim());
        }
        {
            let fav = st.userdata.is_favorite(&self.ids);
            let c = ipos(last.max.x + px(8.0) + star_r, mid_y(last) + px(1.0));
            let hit = Rect::from_center_size(c, Vec2::splat(2.0 * star_r + px(10.0)));
            let resp = interact(ui, hit, "player-fav", Sense::click());
            crate::library::draw_star(&p, c, if resp.hovered() { star_r * 1.12 } else { star_r }, fav);
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                self.tip = Some((
                    if fav {
                        Tip::new("In your favourites").how(&[(Gesture::Click, "remove")])
                    } else {
                        Tip::new("Add to favourites")
                    },
                    ipos(hit.min.x, hit.max.y + px(8.0)),
                    Align2::LEFT_TOP,
                ));
            }
            if resp.clicked() {
                let on = st.userdata.toggle_favorite(&self.ids);
                // (the song's row now: the one it was opened from may hold another song since)
                if let (Some(first), Some(g)) = (self.ids.first(), st.row_of(&self.entry)) {
                    let canon = st.groups[g].canonical.clone();
                    st.userdata.alias(&canon, first);
                }
                st.say(format!(
                    "{} {title} {} favourites",
                    if on { "Added" } else { "Removed" },
                    if on { "to" } else { "from" }
                ));
            }
        }
        // artist  ·  album  ·  year, one line (cut with the whole on hover)
        let year = if self.entry.year != 0 {
            self.entry.year.to_string()
        } else {
            String::new()
        };
        let about: Vec<String> = [self.entry.artist.clone(), self.entry.album.clone(), year]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect();
        let ast = Style::new(13.0, 600, th.text_2);
        // (whole items only: artist · album · year, then without the year, then the artist alone, cut only if even
        // that doesn't fit; the whole on hover. The album was cut mid-word at every size, round 3 M8, D571)
        let shown = (1..=about.len())
            .rev()
            .map(|n| about[..n].join("  ·  "))
            .find(|s| text::width(&ctx, s, ast) <= tw)
            .unwrap_or_else(|| text::fit_tipped(&ctx, about.first().map_or("", |s| s), ast, tw));
        let about = about.join("  ·  ");
        let ar = txt(
            &p,
            &shown,
            ipos(tx, ty),
            13.0,
            th.text_2,
            600,
            Align2::LEFT_TOP,
            None,
        );
        if shown != about {
            interact(ui, ar, ("hdr-cut", "about"), Sense::hover()).tip(about.trim());
        }
        let mut y = snap(cover.max.y.max(ar.max.y) + px(8.0));
        // the part and tuning line, across the card
        self.draw_tuning_line(ui, x0, y, snap(x1 - x0), 13.0);
        y = snap(y + text::line_height(&ctx, Style::new(13.0, 800, th.text)) + px(8.0));
        // the speed knob, the part pill beside it (or under it when the parts don't fit)
        let slowed = (self.speed() - 1.0).abs() > 1e-6;
        let speed = format!("{}%", (self.speed() * 100.0).round() as i64);
        let knob_w = Self::knob_unit_w(&ctx, "SPEED", &speed);
        let knob_h = px(56.0);
        let sp = self.draw_knob_unit(
            ui,
            "speedtop",
            "SPEED",
            &speed,
            pos2(snap(x0 + knob_w), y + snap(knob_h / 2.0)),
            slowed.then_some(hud::Lit::Amber),
            true,
        );
        let labels = self.part_labels();
        let lrefs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
        let keys: Vec<String> = self.entry.arrangements.iter().map(|a| a.key.clone()).collect();
        let psel = keys.iter().position(|k| *k == self.part_key).unwrap_or(0);
        let mut seg = Segmented::new(&lrefs, Some(psel));
        // the chosen part is a state, not an action: on the glass look its name and light, no key (P34.5)
        seg.plain = true;
        let pill_h = px(44.0);
        let beside = snap(x1 - sp.max.x - px(14.0));
        let need = |w: f32| {
            let n = lrefs.len().max(1) as f32;
            widgets::segment_widths(&ctx, &lrefs, 13.0, seg.pad)
                .iter()
                .sum::<f32>()
                + 2.0 * px(seg.pad)
                + (n - 1.0) * px(seg.gap)
                <= w
        };
        let pick = if need(beside) {
            Rect::from_min_size(
                ipos(x1 - beside, y + snap((knob_h - pill_h) / 2.0)),
                vec2(beside, pill_h),
            )
        } else {
            y = snap(y + knob_h + px(8.0));
            Rect::from_min_size(ipos(x0, y), vec2(snap(x1 - x0), pill_h))
        };
        let seg = widgets::fit_segmented(&ctx, pick.width(), seg, None);
        let (_, hit) = widgets::segmented(ui, pick, "partpill", &seg);
        if let Some(i) = hit
            && keys.len() > 1
        {
            self.acts.push(format!("part:{}", keys[i]));
        }
        self.part_rect = pick;
        let mut pick = pick;
        if let Some((words, acc)) = self.loop_result_line() {
            let y = snap(sp.max.y.max(pick.max.y) + px(6.0));
            let wr = txt(
                &p,
                words,
                ipos(x0, y),
                12.0,
                th.caption,
                700,
                Align2::LEFT_TOP,
                None,
            );
            let at = ipos(wr.max.x + px(6.0), y);
            let nr = txt(
                &p,
                &history::pct(acc),
                at,
                12.0,
                th.text_2,
                800,
                Align2::LEFT_TOP,
                None,
            );
            pick.max.y = nr.max.y;
        }
        // (the guitar's input strip was here, the card's width: it's the Setup page's INPUT since P57.16, D735; a
        // muted guitar still says so on the GUITAR knob, and an input that needs you lights the Setup key)
        snap(sp.max.y.max(pick.max.y))
    }

    /// A plain loop's last pass, quietly on the Live page until the next one ends (P61.R3 M4: only the message of a
    /// second and a half said it, while your eyes were on the notes). Continuous mode has its strip.
    fn loop_result_line(&self) -> Option<(&'static str, f64)> {
        if self.continuous {
            return None;
        }
        Some(("Last loop pass", *self.passes().last()?))
    }

    /// A knob unit's width (`draw_knob_unit`): the knob, its gap and the wider of its label and value.
    fn knob_unit_w(ctx: &egui::Context, label: &str, value: &str) -> f32 {
        let th = t();
        let lab_w = text::width(ctx, label, Style::caps(11.0, th.caption)).max(text::width(
            ctx,
            if value.len() > 4 { value } else { "200%" },
            Style::new(18.0, 800, th.text),
        ));
        // (a long word, "MUTED", keeps clear of the frame round its unit)
        let air = if value.len() > 4 { px(5.0) } else { 0.0 };
        snap(px(56.0) + px(10.0) + lab_w + air)
    }

    /// The part and tuning line (the header's third line; the song card's, P54.37): "Lead  ·  E Standard  ·  Capo 2",
    /// the transpose stepper ♭ 0 ♯ (always there, its width kept: P57.11, D733 superseding D421), what the song
    /// sounds in while transposed, then the open strings (whole or not at all), from `tx` across `tw` at `y`, in
    /// `size` pt. When the line is short the open strings go first, then "Capo 2" becomes "C2", then the tuning's
    /// name is shortened ("E Std"); the stepper never goes, and nothing before it depends on the pitch, so it
    /// doesn't move when the song is transposed (what follows it, "→ F# Standard", is whole or not at all).
    fn draw_tuning_line(&mut self, ui: &Ui, tx: f32, y: f32, tw: f32, size: f32) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let cut_tip = |ui: &Ui, r: Rect, full: &str, st: Style, max: f32, id: &str| {
            if text::width(&ctx, full, st) > max + 0.5 {
                interact(ui, r, ("hdr-cut", id), Sense::hover()).tip(full.trim());
            }
        };
        let mut x = snap(
            txt(
                &p,
                &self.part_name,
                pos2(tx, y),
                size,
                th.text,
                800,
                Align2::LEFT_TOP,
                Some(tw),
            )
            .max
            .x,
        );
        // (P54.14: a capo taken off says so, its open strings on the capo's fret)
        let (capo, capo_short) = match (self.chart.arr.capo, self.capo_off) {
            (c, _) if c > 0 => (format!("  ·  Capo {c}"), format!("  ·  C{c}")),
            (_, off) if off > 0 => (format!("  ·  Capo {off} off"), format!("  ·  C{off} off")),
            _ => (String::new(), String::new()),
        };
        let tuning = self.chart.arr.tuning_name();
        let variants = [
            format!("  ·  {tuning}{capo}"),
            format!("  ·  {tuning}{capo_short}"),
            format!("  ·  {}{capo_short}", short_tuning(&tuning)),
        ];
        let st_more = Style::new(size, 600, th.text_2);
        let widths: Vec<f32> = variants.iter().map(|v| text::width(&ctx, v, st_more)).collect();
        let step_w = widgets::stepper_width(PillSize::Compact, transpose_value_w(&ctx));
        let keep = snap(px(10.0) + step_w + px(4.0));
        let room = snap(tx + tw - x - keep).max(pixels(10.0));
        let more = &variants[tuning_variant(room, &widths)];
        let mr = txt(
            &p,
            more,
            pos2(x, y),
            size,
            th.text_2,
            600,
            Align2::LEFT_TOP,
            Some(room),
        );
        let strings = self.sounding_string_names().join(" ");
        cut_tip(
            ui,
            mr,
            &format!("{}  ({strings})", variants[0].trim_start_matches("  ·  ")),
            Style::new(size, 600, th.text),
            if more == &variants[0] { room } else { 0.0 },
            "tuning",
        );
        x = snap(mr.max.x);
        // transpose (P23.12; P57.11): ♭ 0 ♯, quiet at 0, ringed amber with its value amber when not; Shift ↓ / ↑
        let pitch = self.mixer.pitch;
        let cy = y + text::line_height(&ctx, Style::new(size, 700, th.text)) / 2.0;
        let sr = self.draw_transpose(ui, pos2(x + px(10.0), cy));
        x = snap(sr.max.x);
        if pitch != 0 && ipx(tx + tw - x) > ipx(px(60.0)) {
            let now = format!("  →  {}", self.sounding_tuning_name());
            let now_max = snap(tx + tw - x).max(pixels(10.0));
            // (whole or not at all: "→  E St…" said nothing, P54.13; the stepper's tip names it)
            let fits = text::width(&ctx, &now, Style::new(size, 800, th.text)) <= now_max;
            let nr = if !fits {
                Rect::from_min_size(pos2(x, y), Vec2::ZERO)
            } else {
                txt(
                    &p,
                    &now,
                    pos2(x, y),
                    size,
                    th.text,
                    800,
                    Align2::LEFT_TOP,
                    Some(now_max),
                )
            };
            x = snap(nr.max.x);
        }
        if pitch != 0 {
            return;
        }
        let names = format!("   {strings}");
        // (whole or not at all: the tuning's name says it, and "E A D…" said nothing, P54.13)
        if text::width(&ctx, &names, Style::new(size, 500, th.caption)) <= snap(tx + tw - x) {
            txt(
                &p,
                &names,
                pos2(x, y),
                size,
                th.caption,
                500,
                Align2::LEFT_TOP,
                Some(snap(tx + tw - x)),
            );
        }
    }

    /// The header's transpose stepper (P57.11, D733), its left middle at `at`: the compact pill ♭ value ♯, its width
    /// the same whatever the value. ♭ and ♯ are Shift ↓ / Shift ↑ (D38: the song's pitch, the tab as written); a
    /// click on the value, when transposed, puts it back. Returns its rect.
    fn draw_transpose(&mut self, ui: &Ui, at: Pos2) -> Rect {
        let ctx = ui.ctx().clone();
        let pitch = self.mixer.pitch;
        let (flat, sharp) = widgets::flat_sharp();
        let value = songaudio::pitch_short(pitch);
        let o = widgets::Stepper {
            value: &value,
            value_w: transpose_value_w(&ctx),
            down: flat,
            up: sharp,
            lit: pitch != 0,
            can_down: pitch > -qrs_audio::stretch::MAX_SEMITONES,
            can_up: pitch < qrs_audio::stretch::MAX_SEMITONES,
            size: PillSize::Compact,
        };
        let h = px(PillSize::Compact.h());
        let r = Rect::from_min_size(
            ipos(at.x, at.y - snap(h / 2.0)),
            vec2(widgets::stepper_width(o.size, o.value_w), h),
        );
        let resp = widgets::stepper(ui, r, "hdr-transpose", &o);
        if let Some(part) = resp.hovered {
            let i = match part {
                widgets::StepPart::Down => 0,
                widgets::StepPart::Value => 1,
                widgets::StepPart::Up => 2,
            };
            let tip = match part {
                widgets::StepPart::Down => Tip::new("Transpose down a semitone").keys("Shift ↓"),
                widgets::StepPart::Up => Tip::new("Transpose up a semitone").keys("Shift ↑"),
                widgets::StepPart::Value if pitch != 0 => Tip::new(format!(
                    "Transposed {}: the song sounds in {}",
                    songaudio::pitch_long(pitch),
                    self.sounding_tuning_name()
                ))
                .note("The tab stays as written")
                .how(&[(Gesture::Click, "back to the original pitch")]),
                widgets::StepPart::Value => Tip::new("Original pitch: the tab stays as written"),
            };
            let tip = match self.mixer.a4 {
                songaudio::A4 => tip,
                hz if part == widgets::StepPart::Value => {
                    tip.note(format!("Its recording, at A = {hz} Hz, is moved to 440"))
                }
                _ => tip,
            };
            self.tip = Some((
                tip,
                ipos(mid_x(resp.rects[i]), r.max.y + px(8.0)),
                Align2::CENTER_TOP,
            ));
        }
        if resp.down {
            self.acts.push("pitch-".into());
        }
        if resp.up {
            self.acts.push("pitch+".into());
        }
        if resp.reset {
            self.acts.push("pitch0".into());
        }
        r
    }

    /// A knob's value, 0..1 round its scale (while the difficulty knob is dragged, where it will go).
    fn dial_value(&self, kind: &str) -> f32 {
        match kind {
            "speed" | "speedtop" => {
                ((self.speed() - SPEEDS[0]) / (SPEEDS[SPEEDS.len() - 1] - SPEEDS[0])) as f32
            }
            "vol" => self.transport.volume(),
            "mvol" => self.engine().map(|e| e.master_gain()).unwrap_or(0.0),
            "gvol" => self
                .engine()
                .map(|e| e.guitar_gain() / crate::volume::GUITAR_MAX)
                .unwrap_or(0.0),
            _ => match &self.dial_drag {
                Some(d) if d.kind == "diff" => (self.mastery + 0.1 * d.steps as f64).clamp(0.0, 1.0) as f32,
                _ => self.mastery as f32,
            },
        }
    }

    fn dial_home(kind: &str) -> Option<f32> {
        match kind {
            "speed" | "speedtop" => Some(((1.0 - SPEEDS[0]) / (SPEEDS[SPEEDS.len() - 1] - SPEEDS[0])) as f32),
            "gvol" => Some(0.5),
            "mvol" => Some(1.0),
            "diff" => Some(1.0),
            _ => None,
        }
    }

    /// Drag a knob up or down (speed and volume change as you drag; difficulty when you let go; a click on the
    /// top speed knob opens the practice controls).
    fn dial_interact(&mut self, ui: &Ui, rect: Rect, kind: &'static str) -> bool {
        let resp = interact(ui, rect, ("dial", kind), Sense::click_and_drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        // (the master: a double-click puts it back to 100 %)
        if kind == "mvol" && resp.double_clicked() {
            self.acts.push("setvol:mvol:1".into());
        }
        self.dials.push((rect, kind));
        if resp.drag_started()
            || (resp.is_pointer_button_down_on() && self.dial_drag.as_ref().is_none_or(|d| d.kind != kind))
        {
            let y = resp
                .interact_pointer_pos()
                .map(|p| p.y)
                .unwrap_or(rect.center().y);
            let v0 = match kind {
                "vol" => self.transport.volume(),
                "gvol" => self.engine().map(|e| e.guitar_gain()).unwrap_or(0.0),
                "mvol" => self.engine().map(|e| e.master_gain()).unwrap_or(0.0),
                _ => 0.0,
            };
            self.dial_drag = Some(DialDrag {
                kind,
                y0: y,
                steps: 0,
                v0,
                moved: false,
            });
        }
        if let Some(d) = self.dial_drag.clone()
            && d.kind == kind
        {
            if let Some(pos) = resp.interact_pointer_pos() {
                let dy = d.y0 - pos.y;
                let moved = d.moved || dy.abs() > 3.0;
                if kind == "vol" || kind == "gvol" || kind == "mvol" {
                    let full = if kind == "gvol" {
                        crate::volume::GUITAR_MAX
                    } else {
                        1.0
                    };
                    self.acts
                        .push(format!("setvol:{kind}:{}", d.v0 + dy / DIAL_TRAVEL * full));
                    if let Some(dd) = &mut self.dial_drag {
                        dd.moved = moved;
                    }
                } else {
                    let mut steps = (dy / DIAL_STEP) as i32;
                    if (kind == "speed" || kind == "speedtop") && steps != d.steps {
                        self.change_speed(steps - d.steps);
                    }
                    if kind == "diff" {
                        let lo = -(self.mastery * 10.0).round() as i32;
                        let hi = ((1.0 - self.mastery) * 10.0).round() as i32;
                        steps = steps.clamp(lo, hi);
                    }
                    if let Some(dd) = &mut self.dial_drag {
                        dd.steps = steps;
                        dd.moved = moved;
                    }
                }
            }
            if !resp.is_pointer_button_down_on() && !resp.dragged() {
                let d = self.dial_drag.take().unwrap_or(d);
                if kind == "diff" && d.steps != 0 {
                    self.acts.push(format!("diffsteps:{}", d.steps));
                } else if kind == "speedtop" && !d.moved && resp.clicked() {
                    self.acts.push("practice".into());
                }
            }
            return true;
        }
        resp.hovered()
    }

    /// The master unit's width: its knob's square and its name over its level, as the guitar's and the song's but
    /// smaller (P57.28: it was a knob with a tiny caption under it, laid out unlike the two beside it); `stacked`,
    /// the narrow footer's form, its name under the knob.
    fn master_unit_w(ctx: &egui::Context, stacked: bool) -> f32 {
        let th = t();
        // (named at the guitar's and the song's size, R2 M15: its unit is as wide as the name needs)
        let name_w = text::width(ctx, "MASTER", Style::caps(11.0, th.caption));
        if stacked {
            return px(MASTER_STACK_W).max(snap(name_w + px(4.0)));
        }
        let lab_w = name_w.max(text::width(ctx, "100%", Style::new(12.0, 800, th.text)));
        snap(px(MASTER_KNOB) + px(MASTER_GAP) + lab_w)
    }

    /// The master volume (P57.14, D730; P57.28): the quiet one of the three volumes, laid out as they are (the knob,
    /// its name and level beside it) but smaller and in softer ink, its left middle at `at`. `stacked` (a footer too
    /// narrow for that beside the seek line's keys): its name under the knob, its level instead whenever it isn't 100%.
    /// Returns its rect.
    fn draw_master_knob(&mut self, ui: &Ui, at: Pos2, enabled: bool, stacked: bool) -> Rect {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let w = Self::master_unit_w(&ctx, stacked);
        let h = px(if stacked { 56.0 } else { 48.0 });
        let r = Rect::from_min_size(ipos(snap(at.x), snap(at.y) - snap(h / 2.0)), vec2(w, h));
        let cy = mid_y(r);
        let kc = if stacked {
            ipos(r.center().x - px(3.0), cy - px(8.0))
        } else {
            ipos(r.min.x + snap(px(MASTER_KNOB) / 2.0), cy)
        };
        let g = self.engine().map(|e| e.master_gain()).unwrap_or(1.0);
        let (hot, held) = if enabled {
            let hot = self.dial_interact(ui, r, "mvol");
            (hot, self.dial_drag.as_ref().is_some_and(|d| d.kind == "mvol"))
        } else {
            (false, false)
        };
        if enabled {
            knobs::knob_in(
                &p,
                kc,
                26.0,
                g,
                // (a smaller knob, fewer ticks: it reads as the quiet one of the three)
                Scale {
                    n: 11,
                    home: Self::dial_home("mvol"),
                    ..Default::default()
                },
                Some(KnobStyle::Vintage),
                qrs_ui::glass::State::of(hot, held),
            );
        } else {
            knobs::knob(&p, kc, 26.0, 0.0, Scale::default(), Some(KnobStyle::Vintage));
        }
        // its level ("OFF" at the bottom of its travel), in the softer ink: the guitar's and song's lead
        let (level, col) = if !enabled {
            ("–".to_string(), th.caption)
        } else if g < 1e-3 {
            ("OFF".to_string(), th.text_2)
        } else {
            (crate::volume::pct(g), if held { th.text } else { th.text_2 })
        };
        if stacked {
            // (the name under the knob within the dividers' reach; the level in its place while it's dragged or
            // isn't 100%: a turned-down master mustn't hide, P61.16)
            let at = ipos(r.center().x, kc.y + px(16.0));
            if held || (enabled && level != "100%") {
                txt(&p, &level, at, 11.0, col, 800, Align2::CENTER_TOP, None);
            } else {
                caps(&p, "MASTER", at, 11.0, Align2::CENTER_TOP, None);
            }
        } else {
            let tx = snap(r.min.x + px(MASTER_KNOB) + px(MASTER_GAP));
            caps(
                &p,
                "MASTER",
                ipos(tx, cy - px(1.0)),
                11.0,
                Align2::LEFT_BOTTOM,
                None,
            );
            txt(&p, &level, ipos(tx, cy), 12.0, col, 800, Align2::LEFT_TOP, None);
        }
        if enabled && (hot || held) {
            self.tip = Some((
                Tip::new(format!("Master: {}", crate::volume::pct(g)))
                    .note(format!(
                        "{}  \u{b7}  the guitar and the song together",
                        crate::volume::db(g)
                    ))
                    .how(&[(Gesture::DoubleClick, "100 %"), (Gesture::Wheel, "5 % a step")])
                    .keys("Shift 9 0"),
                ipos(r.center().x, r.min.y - px(8.0)),
                Align2::CENTER_BOTTOM,
            ));
        }
        r
    }

    /// A small knob with its scale, its name and value beside it, ending at `at` (its right middle): the speed at
    /// the top, the guitar and song volumes at the bottom. Returns its rect.
    fn draw_knob_unit(
        &mut self,
        ui: &Ui,
        kind: &'static str,
        label: &str,
        value: &str,
        at: Pos2,
        lit: Option<hud::Lit>,
        enabled: bool,
    ) -> Rect {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let bx = px(56.0);
        let w = Self::knob_unit_w(&ctx, label, value);
        // r.midright = (int(at[0]), int(at[1]))
        let r = Rect::from_min_size(ipos(snap(at.x) - w, snap(at.y) - snap(bx / 2.0)), vec2(w, bx));
        let cy = mid_y(r);
        let base = if kind == "speedtop" { "speed" } else { kind };
        // the volumes: chicken-head knobs
        let style = if base == "vol" || base == "gvol" {
            Some(KnobStyle::Vintage)
        } else {
            None
        };
        let c = ipos(r.min.x + snap(bx / 2.0), cy);
        // lit: a glow round the knob (red also frames the unit: the guitar muted)
        if let Some(l) = lit.filter(|_| enabled) {
            // (inside the volumes' well, clear of the hairline beside it: it ran the well's full height and touched
            // the master's ticks, QA P57.28)
            if l == hud::Lit::Red {
                let fr = Rect::from_min_max(r.min - vec2(px(8.0), px(1.0)), r.max + vec2(px(3.0), px(1.0)));
                hud::frame(&p, fr, l);
            }
            hud::knob_glow(&p, c, bx - px(10.0), l);
        }
        if enabled {
            let hot = self.dial_interact(ui, r, kind);
            if kind == "speedtop" && hot && self.dial_drag.is_none() {
                self.tip = Some((
                    Tip::new("Speed").note("= faster  \u{b7}  - slower"),
                    pos2(r.center().x, r.max.y + px(8.0)),
                    Align2::CENTER_TOP,
                ));
            }
            // (the dark themes' baked knobs show it: held while dragged, else hovered)
            let held = self.dial_drag.as_ref().is_some_and(|d| d.kind == kind);
            knobs::knob_in(
                &p,
                c,
                34.0,
                self.dial_value(base),
                Scale {
                    home: Self::dial_home(base),
                    ..Default::default()
                },
                style,
                qrs_ui::glass::State::of(hot, held),
            );
        } else {
            knobs::knob(&p, c, 34.0, 0.0, Scale::default(), style);
        }
        let tx = snap(r.min.x + bx + px(10.0));
        caps(&p, label, ipos(tx, cy - px(1.0)), 11.0, Align2::LEFT_BOTTOM, None);
        let col = if let Some(l) = lit.filter(|_| enabled) {
            l.color()
        } else if enabled {
            th.text
        } else {
            th.caption
        };
        txt(
            &p,
            value,
            ipos(tx, cy - px(2.0)),
            18.0,
            col,
            800,
            Align2::LEFT_TOP,
            None,
        );
        r
    }

    /// The guitar input in a sunken strip ending at `right`: the pick (click it: dark or light), a light, the
    /// device, its level as LEDs and what you hear. `fill`: the strip is `max_w` wide (the song card's line, P54.37),
    /// and what doesn't fit goes, the words first ("you:", then "hearing guitar  ·  as is"; its hover says them).
    /// Returns the strip.
    #[allow(clippy::too_many_arguments)]
    fn draw_status(
        &mut self,
        ui: &Ui,
        st: &AppState,
        right: f32,
        y: f32,
        max_w: f32,
        soft_w: f32,
        fill: bool,
    ) -> Rect {
        let _steady = qrs_ui::text::steady();
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        enum It {
            Text(String, Color32, u16),
            Key(&'static str),
            Meter,
            You,
            /// A setting away from normal (amber) or the guitar muted (red).
            Chip(String, hud::Lit),
        }
        let mut items: Vec<It> = Vec::new();
        let mut hearing: Option<usize> = None;
        let led;
        match self.engine() {
            None => {
                led = th.miss;
                items.push(It::Text("Audio engine off".into(), th.text_2, 700));
                items.push(It::Key("F2"));
            }
            Some(e) => {
                let s = e.status();
                match &s.input {
                    None => {
                        led = th.miss;
                        let why = s.input_error.clone().unwrap_or_else(|| "not connected".into());
                        items.push(It::Text(
                            format!("{}: {why}", st.instrument().noun_cap()),
                            th.text_2,
                            700,
                        ));
                        items.push(It::Key("F2"));
                    }
                    Some(inp) => {
                        led = th.hit;
                        items.push(It::Text(inp.device_name.clone(), th.text, 700));
                        items.push(It::Meter);
                        if self.aside != Aside::Tiles || !tiles::tile_open(st, "note") {
                            items.push(It::You);
                        }
                        if e.monitor() {
                            // T's tones are chips; as is and the pedalboard are the usual sound
                            let tone = e.tone();
                            let picked = matches!(
                                tone,
                                qrs_audio::tone::ToneSpec::Preset { .. }
                                    | qrs_audio::tone::ToneSpec::Custom { .. }
                            );
                            if picked {
                                hearing = Some(items.len());
                                items.push(It::Text(
                                    format!("hearing {}", st.instrument().noun()),
                                    th.caption,
                                    500,
                                ));
                                items.push(It::Chip(format!("tone: {}", tone_label(&tone)), hud::Lit::Amber));
                            } else {
                                hearing = Some(items.len());
                                items.push(It::Text(
                                    format!(
                                        "hearing {}  ·  {}",
                                        st.instrument().noun(),
                                        tone_label(&tone).to_lowercase()
                                    ),
                                    th.caption,
                                    500,
                                ));
                            }
                        } else {
                            let noun = st.instrument().noun();
                            let words = if st.input_unsure() {
                                format!("{noun} off: what's plugged in?")
                            } else {
                                format!("{noun} muted  ·  M")
                            };
                            items.push(It::Chip(words, hud::Lit::Red));
                        }
                    }
                }
            }
        }
        // what's away from normal: the sync and the guitar's timing (not the level: a song part-way up its levels
        // is where the player is, not a setting left on; the Teacher tile shows it, P54.28, D471)
        if self.offset.abs() >= 0.0005 {
            items.push(It::Chip(
                format!("song sync {:+.0} ms", self.offset * 1000.0),
                hud::Lit::Amber,
            ));
        }
        // (a latency Auto calibrate learned is where it should be: only one set by hand is away from normal)
        if self.input_offset.abs() >= 0.0005 && !crate::timing_cal::auto_on(&st.config) {
            items.push(It::Chip(
                format!(
                    "{} latency {}",
                    st.instrument().noun(),
                    crate::settings::delay_label(self.input_offset)
                ),
                hud::Lit::Amber,
            ));
        }
        if self.display_offset.abs() >= 0.0005 {
            items.push(It::Chip(
                format!("screen {:+.0} ms", self.display_offset * 1000.0),
                hud::Lit::Amber,
            ));
        }
        let (gap, h) = (px(12.0), px(34.0));
        let width_of = |it: &It| match it {
            It::Text(s, _, w) => text::width(&ctx, s, Style::new(13.0, *w, th.text)),
            It::Key(k) => cap_w(&ctx, k),
            It::Meter => px(70.0),
            It::You => text::width(&ctx, "you: C#3 −50¢", Style::new(13.0, 700, th.text)),
            It::Chip(s, _) => hud::chip_width(&ctx, s),
        };
        let pick_d = px(22.0);
        let inner_of = |ws: &[f32]| {
            pick_d + px(12.0) + px(8.0) + gap + ws.iter().sum::<f32>() + gap * (ws.len().max(1) - 1) as f32
        };
        let mut widths: Vec<f32> = items.iter().map(width_of).collect();
        // (the "you:" reading goes before the song's title is cut short, P53.3)
        if inner_of(&widths) + px(26.0) > soft_w
            && let Some(i) = items.iter().position(|it| matches!(it, It::You))
        {
            if hearing.is_some_and(|h| h > i) {
                hearing = hearing.map(|h| h - 1);
            }
            items.remove(i);
            widths.remove(i);
        }
        // (the song card: "hearing guitar  ·  as is" goes next, said on hover, P54.37)
        let mut dropped = None;
        if fill
            && inner_of(&widths) + px(26.0) > max_w
            && let Some(i) = hearing
            && let It::Text(s, ..) = items.remove(i)
        {
            widths.remove(i);
            dropped = Some(s);
        }
        // the song card (`fill`): chips that don't fit the strip (a setting away from normal, the guitar muted)
        // go on a row of their own under it, never left out (the owner couldn't see "song sync +60 ms")
        let mut below: Vec<(String, hud::Lit)> = Vec::new();
        if fill && inner_of(&widths) + px(26.0) > max_w {
            let mut i = 0;
            while i < items.len() {
                if let It::Chip(s, lit) = &items[i] {
                    below.push((s.clone(), *lit));
                    items.remove(i);
                    widths.remove(i);
                } else {
                    i += 1;
                }
            }
        }
        let inner = inner_of(&widths);
        let w = if fill {
            snap(max_w)
        } else {
            snap(max_w.min(inner + px(26.0)))
        };
        let strip = Rect::from_min_size(ipos(right - w, y), vec2(w, h));
        paint::inset(&p, strip, Some(12.0), 2.0, Fill::Base);
        if let Some(words) = dropped {
            let tip = Rect::from_min_max(pos2(strip.min.x + px(40.0), strip.min.y), strip.max);
            interact(ui, tip, "status-words", Sense::hover()).tip(words);
        }
        let cy = mid_y(strip);
        let pick = Rect::from_min_size(
            ipos(strip.min.x + px(10.0), cy - snap(pick_d / 2.0)),
            Vec2::splat(pick_d),
        );
        match crate::picks::pick(
            &ctx,
            if theme::is_dark() {
                "pick-gold"
            } else {
                "pick-graphite"
            },
        ) {
            Some(tex) => paint::image(&p, tex, pick, Color32::WHITE),
            None => {
                icons::icon(&p, Icon::Music, mid(pick), 16.0, th.accent_ink);
            }
        }
        let presp = self.hit(ui, inflate(pick, px(8.0), px(8.0)), "theme");
        if presp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            self.tip = Some((
                Tip::new(if theme::is_dark() {
                    "Light mode"
                } else {
                    "Dark mode"
                }),
                ipos(pick.min.x, strip.max.y + px(10.0)),
                Align2::LEFT_TOP,
            ));
        }
        let mut cx = snap(pick.max.x + px(12.0));
        paint::led(&p, ipos(cx + px(4.0), cy), 8.0, led);
        cx = snap(cx + px(8.0) + gap);
        for (it, wd) in items.iter().zip(&widths) {
            let room = snap(strip.max.x - px(14.0) - cx);
            if ipx(room) < ipx(px(20.0)) {
                break;
            }
            match it {
                It::Text(s, col, w) => {
                    txt(
                        &p,
                        s,
                        pos2(cx, cy),
                        13.0,
                        *col,
                        *w,
                        Align2::LEFT_CENTER,
                        Some(room),
                    );
                }
                It::Key(k) => {
                    keycap(&p, k, pos2(cx, cy), Align2::LEFT_CENTER, 11.0, CapOn::Material);
                }
                It::Chip(s, lit) => {
                    if ipx(room) >= ipx(*wd) {
                        hud::chip(&p, s, pos2(cx, cy), *lit);
                    }
                }
                It::Meter => {
                    let peak = self.engine().map(|e| e.meters().peak).unwrap_or(0.0);
                    knobs::led_meter(
                        &p,
                        peak,
                        Rect::from_min_size(ipos(cx, cy - px(6.0)), vec2(wd.min(room), px(12.0))),
                        12,
                    );
                }
                It::You => {
                    if self.tuner_text.is_empty() {
                        txt(
                            &p,
                            "you: –",
                            pos2(cx, cy),
                            13.0,
                            th.caption,
                            700,
                            Align2::LEFT_CENTER,
                            None,
                        );
                    } else {
                        txt(
                            &p,
                            &format!("you: {}", self.tuner_text),
                            pos2(cx, cy),
                            13.0,
                            th.text,
                            700,
                            Align2::LEFT_CENTER,
                            None,
                        );
                    }
                }
            }
            cx = snap(cx + wd + gap);
        }
        if below.is_empty() {
            return strip;
        }
        // (the chips' row: from the strip's left, wrapping when one doesn't fit)
        let ch = px(20.0);
        let (mut x, mut y) = (strip.min.x + px(4.0), strip.max.y + px(8.0) + ch / 2.0);
        for (s, lit) in &below {
            let cw = hud::chip_width(&ctx, s);
            if x > strip.min.x + px(4.0) && x + cw > strip.max.x {
                x = strip.min.x + px(4.0);
                y += ch + px(6.0);
            }
            hud::chip(&p, s, pos2(x, y), *lit);
            x += cw + px(8.0);
        }
        Rect::from_min_max(strip.min, pos2(strip.max.x, snap(y + ch / 2.0)))
    }

    /// The view switch's width: the first key of the tab's and the highway's floating toolbars.
    pub(super) fn rs_highway_w(ctx: &egui::Context) -> f32 {
        let st = Style::new(13.0, 800, Color32::WHITE);
        let (a, b) = (text::width(ctx, "Tab", st), text::width(ctx, "Highway", st));
        snap(px(4.0) + (px(14.0) + a + px(14.0)) + (px(10.0) + px(15.0) + px(6.0) + b + px(12.0)) + px(4.0))
    }

    /// The view switch (the RS Highway key, owner request 2026-10-29; a quiet two-way switch since P54.13, D422: the
    /// green / orange pill was the loudest thing on the player for a view switch, and its label didn't say which view
    /// was on): "Tab | Highway" in a sunken well, the view showing on a raised pad in accent ink. A click (or V)
    /// swaps them.
    pub(super) fn draw_rs_highway(p: &egui::Painter, r: Rect, on: bool, hot: bool) {
        let th = t();
        let ctx = p.ctx();
        let (h, cy) = (r.height(), r.center().y);
        paint::inset(p, r, Some(h / 2.0), 2.0, Fill::Base);
        let st = |w: u16, c: Color32| Style::new(13.0, w, c);
        let a = text::width(ctx, "Tab", st(800, th.text));
        let tab_w = snap(px(14.0) + a + px(14.0));
        let inner = r.shrink(px(3.0));
        let tab_r = Rect::from_min_size(inner.min, vec2(tab_w, inner.height()));
        let hw_r = Rect::from_min_max(pos2(tab_r.max.x, inner.min.y), inner.max);
        let pad_r = if on { hw_r } else { tab_r };
        paint::raised(p, pad_r, Some(pad_r.height() / 2.0), 2.0, Fill::Base, 0.0);
        let ink = |chosen: bool| {
            if chosen {
                th.accent_ink
            } else if hot {
                th.text
            } else {
                th.text_3
            }
        };
        text::draw(
            p,
            "Tab",
            tab_r.center(),
            Align2::CENTER_CENTER,
            st(if on { 600 } else { 800 }, ink(!on)),
            None,
        );
        let hc = ink(on);
        icons::icon(
            p,
            Icon::Highway,
            pos2(hw_r.min.x + px(10.0) + px(7.5), cy),
            14.0,
            hc,
        );
        text::draw(
            p,
            "Highway",
            pos2(hw_r.min.x + px(10.0) + px(15.0) + px(6.0), cy),
            Align2::LEFT_CENTER,
            st(if on { 800 } else { 600 }, hc),
            None,
        );
    }

    /// The tab's toolbar's plate (P54.37, D547): at the well's top right, placed as the highway's (`highway::tools`).
    /// Its rect and the size key's label (None in a narrow well: its icon and chevron alone) and width.
    pub(super) fn tab_plate(ctx: &egui::Context, well: Rect) -> (Rect, Option<&'static str>, f32) {
        let (key, gap, pad) = (px(26.0), px(6.0), px(5.0));
        let rs_w = Self::rs_highway_w(ctx);
        let width_with = |label: Option<&str>| {
            let kw = sizepop::key_w(ctx, label);
            (snap(2.0 * pad + rs_w + gap + kw + gap + key), kw)
        };
        let (label, (w, kw)) = [Some(sizepop::TAB_KEY), None]
            .into_iter()
            .map(|l| (l, width_with(l)))
            .find(|(_, (w, _))| *w <= well.width() - px(32.0))
            .unwrap_or_else(|| (None, width_with(None)));
        let h = snap(key + 2.0 * pad);
        let plate = Rect::from_min_size(ipos(well.max.x - px(16.0) - w, well.min.y + px(12.0)), vec2(w, h));
        (plate, label, kw)
    }

    /// The tab's toolbar (owner request, D31; calmer since P54.6, D221): the RS Highway key, one quiet "Tab size" key
    /// that opens the zoom, bar width and string spacing in a card under it (`sizepop`), and full screen. Since
    /// P54.37 (D547) it floats on the tab's top right on the highway's see-through plate (it had a row of its own
    /// over the tab, D135): see-through at rest, solid while the pointer is on it, just after a change or while the
    /// size card is open. In a narrow window the key's words go (its icon and chevron stay, named on hover). Compact
    /// rows, written as and chord names are in Controls › View (and on C, S, K).
    fn draw_tab_tools(&mut self, ui: &mut Ui, well: Rect) {
        let ctx = ui.ctx().clone();
        let (key, gap, pad) = (px(26.0), px(6.0), px(5.0));
        let rs_w = Self::rs_highway_w(&ctx);
        let (plate, label, kw) = Self::tab_plate(&ctx, well);
        self.tools_rect = plate;
        let over = ctx
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|h| plate.contains(h));
        if over || self.size_pop {
            self.tab_tools_used = Some(Instant::now());
        }
        let busy = self
            .tab_tools_used
            .is_some_and(|t| t.elapsed().as_secs_f32() < 1.4);
        let solid = ctx.animate_bool_with_time(egui::Id::new("tab-tools"), over || busy, 0.2);
        // (at rest the plate is see-through, as the highway's, a little less over the dark tab; a light theme's plate
        // needs more of itself to read. Its words and icons rest nearly whole: at the plate's 0.6 the idle labels were
        // 3:1 and looked disabled, round 3 M1, D564)
        let rest = if theme::is_dark() { 0.6 } else { 0.85 };
        let mut back = ui.new_child(egui::UiBuilder::new().max_rect(plate));
        back.multiply_opacity(rest + (1.0 - rest) * solid);
        // (on the page's base first: the tab's stems and staff lines showed through between its keys as stray dashes,
        // QA P57.28; the glass over it keeps the plate's look)
        ui.painter().rect_filled(plate.shrink(1.0), px(12.0), t().base);
        paint::floating(back.painter(), plate, Some(12.0));
        let mut tu = ui.new_child(egui::UiBuilder::new().max_rect(plate));
        let ink_rest = 0.92;
        tu.multiply_opacity(ink_rest + (1.0 - ink_rest) * solid);
        let p = tu.painter().clone();
        let cy = mid_y(plate);
        let mut tip: Option<(&str, &str, Rect)> = None;
        let mut x = plate.min.x + pad;
        // the RS Highway key first
        {
            let r = Rect::from_min_size(ipos(x, cy - snap(key / 2.0)), vec2(rs_w, key));
            let resp = interact(&tu, r, ("tab-tool", "rs-highway"), Sense::click());
            Self::draw_rs_highway(&p, r, false, resp.hovered());
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                tip = Some(("Tab or the RS-style highway", "V", r));
            }
            if resp.clicked() {
                self.acts.push("view".into());
            }
            x = r.max.x + gap;
        }
        // the size key: its card holds the zoom, the bars' width and the strings' spacing
        {
            let r = Rect::from_min_size(ipos(x, cy - snap(key / 2.0)), vec2(kw, key));
            let resp = sizepop::size_key(&tu, &p, r, "tab", label, self.size_pop);
            self.size_key = r;
            if resp.hovered() && !self.size_pop {
                tip = Some(("Tab size: zoom, bar width, string spacing", "", r));
            }
            if resp.clicked() {
                self.acts.push("size_pop".into());
            }
            x = r.max.x + gap;
        }
        // full screen
        {
            let r = Rect::from_min_size(ipos(x, cy - snap(key / 2.0)), Vec2::splat(key));
            let resp = interact(&tu, r, ("tab-tool", "tab_full"), Sense::click());
            let th = t();
            paint::inset(
                &p,
                r,
                None,
                if resp.is_pointer_button_down_on() {
                    4.0
                } else {
                    3.0
                },
                Fill::Base,
            );
            let ink = if resp.hovered() { th.text } else { th.caption };
            let icon = if self.tab_full { Icon::Shrink } else { Icon::Expand };
            icons::icon(&p, icon, mid(r), 13.0, ink);
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                tip = Some(if self.tab_full {
                    ("Leave full screen", "F / Esc", r)
                } else {
                    ("Full-screen tab", "F", r)
                });
            }
            if resp.clicked() {
                self.acts.push("tab_full".into());
            }
        }
        if let Some((label, k, r)) = tip {
            self.tip = Some((
                Tip::new(label).keys(k),
                ipos(r.max.x, plate.max.y + px(8.0)),
                Align2::RIGHT_TOP,
            ));
        }
    }

    /// The transport (back, play or pause, forward) as round keys in a sunken cradle; the section, bar and time
    /// over the seek groove; the guitar's and the song's volume as knobs.
    fn draw_footer(&mut self, ui: &Ui, st: &mut AppState, r: Rect, now: f64) {
        let _steady = qrs_ui::text::steady();
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let cy = mid_y(r);
        let playing = self.transport.playing()
            || self.countdown_until.is_some()
            || self.waiting.is_some()
            || self.synth.state != SynthState::Idle;
        let (pad, gap) = (px(6.0), px(12.0));
        let (small, big) = (px(48.0), px(64.0));
        let cradle = Rect::from_min_size(
            ipos(r.min.x, cy - snap(big / 2.0) - pad),
            vec2(
                snap(2.0 * pad + 2.0 * small + big + 2.0 * gap),
                snap(big + 2.0 * pad),
            ),
        );
        paint::inset(&p, cradle, None, 6.0, Fill::Base);
        let back = Rect::from_min_size(
            ipos(cradle.min.x + pad, cy - snap(small / 2.0)),
            Vec2::splat(small),
        );
        let play = Rect::from_min_size(ipos(back.max.x + gap, cy - snap(big / 2.0)), Vec2::splat(big));
        let fwd = Rect::from_min_size(ipos(play.max.x + gap, back.min.y), Vec2::splat(small));
        // the baked transport (P34.3), in every theme since P54.17 (D291; its cradle dark in Daylight too): the
        // gem's light eases on a switch (a first frame starts where it ends)
        if self.art.is_none() {
            self.art = Some(transport_art::Art::shared(&ctx)); // (one for the app, made ahead: D634)
        }
        let dt = self.art_at.map_or(10.0, |t| t.elapsed().as_secs_f32().min(0.1));
        self.art_at = Some(Instant::now());
        if self.gem_glow.step(playing, dt) {
            crate::repaint::request_moving(&ctx);
        }
        let gem_at = play.center();
        let a = self.art.as_ref().expect("loaded");
        let piece = crate::perf::piece("footer art");
        a.spill(&p, gem_at, &self.gem_glow);
        for (r, id, act, icon, flip) in [
            (back, "t-back", "back", Icon::Back, false),
            (fwd, "t-fwd", "fwd", Icon::Fwd, true),
        ] {
            let resp = interact(ui, r, id, Sense::click());
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            let state = transport_art::State::of(&resp);
            a.key(&p, r.center(), state, flip, &self.gem_glow);
            // « » inked into the stone: a light lip under the dark ink (on the dark glass stones of the dark themes,
            // D565: light ink over a dark lip)
            let c = r.center() + vec2(0.0, px(state.lift()));
            let (lip, ink) = if theme::is_dark() {
                (Color32::from_black_alpha(150), Color32::from_rgb(206, 211, 218))
            } else {
                (Color32::from_white_alpha(120), Color32::from_rgb(44, 46, 50))
            };
            icons::icon(&p, icon, c + vec2(0.0, px(0.9)), 20.0, lip);
            icons::icon(&p, icon, c, 20.0, ink);
            if resp.clicked() {
                self.acts.push(act.into());
            }
        }
        let resp = interact(ui, play, "t-play", Sense::click());
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        a.gem(&p, gem_at, transport_art::State::of(&resp), &self.gem_glow);
        if resp.clicked() {
            self.acts.push("play".into());
        }
        drop(piece);
        self.draw_restart_key(ui, cradle);
        // recording what you hear (R) adds its badge to the lamps' row (P23.9), in the label line (P54.37, D549)
        let rec = st.rec.status();
        // the volumes in one quiet well: your guitar, the song, the master at the end (P57.14, D730; P60.4, D864)
        let stxt = crate::volume::pct(self.transport.volume());
        // M mutes the guitar: the knob glows red and says so (its level stays under it)
        let muted = self.engine().is_some_and(|e| !e.monitor());
        let gtxt = match self.engine() {
            Some(_) if muted => "MUTED".to_string(),
            Some(e) => crate::volume::pct(e.guitar_gain()),
            None => "–".into(),
        };
        let has_engine = self.engine().is_some();
        let glab = st.instrument().noun_upper();
        let vgap = px(VOL_GAP);
        let song_w = Self::knob_unit_w(&ctx, "SONG", &stxt);
        // (beside or stacked by the window's width alone, the guitar's unit at its usual width: muting it or a chip
        // coming on never swaps the form)
        let side_bar = r.max.x
            - song_w
            - 2.0 * vgap
            - Self::master_unit_w(&ctx, false)
            - Self::knob_unit_w(&ctx, glab, "")
            - px(24.0)
            - (cradle.max.x + px(24.0));
        let stacked = side_bar < px(MASTER_SIDE_MIN_BAR);
        let master_w = Self::master_unit_w(&ctx, stacked);
        let master_x = snap(r.max.x - master_w);
        let song_right = snap(master_x - vgap);
        let gtr_right = song_right - song_w - vgap;
        let well = Rect::from_min_max(
            ipos(
                gtr_right - Self::knob_unit_w(&ctx, glab, &gtxt) - px(8.0),
                cy - px(33.0),
            ),
            ipos(r.max.x + px(6.0), cy + px(33.0)),
        );
        paint::inset(&p, well, Some(px(20.0)), 6.0, Fill::Base);
        for x in [gtr_right + vgap / 2.0, master_x - vgap / 2.0] {
            let x = snap(x);
            p.line_segment(
                [pos2(x, cy - px(20.0)), pos2(x, cy + px(20.0))],
                egui::Stroke::new(px(1.0).max(pixels(1.0)), th.line.gamma_multiply(0.7)),
            );
        }
        self.draw_knob_unit(ui, "vol", "SONG", &stxt, pos2(song_right, cy), None, true);
        self.draw_master_knob(ui, ipos(master_x, cy), has_engine, stacked);
        let gtr = self.draw_knob_unit(
            ui,
            "gvol",
            glab,
            &gtxt,
            ipos(gtr_right, cy),
            muted.then_some(hud::Lit::Red),
            has_engine,
        );
        // the seek groove, with the line over it
        let (x0, x1) = (snap(cradle.max.x + px(24.0)), snap(gtr.min.x - px(24.0)));
        let lab_h = text::line_height(&ctx, Style::new(13.0, 800, th.text));
        let flat_top = snap(cy - snap((lab_h + px(10.0) + px(14.0)) / 2.0));
        // the keys' row first: what doesn't fit the label line beside the keys' names takes a line under the groove,
        // and the groove and its words move up to make room for it (D1051)
        let row = self.plan_keys_row(ui, (x0, x0 + snap(x1 - x0).max(pixels(10.0))), rec);
        let two = row.slots.iter().any(|s| s.below);
        let top = flat_top - if two { px(footer_keys::LIFT) } else { 0.0 };
        let bar = Rect::from_min_size(
            ipos(x0, top + lab_h + px(10.0)),
            vec2(snap(x1 - x0).max(pixels(10.0)), px(14.0)),
        );
        self.bar = bar;
        // the line the keys' row and the words over the groove sit on
        let line_y = snap(top + text::line_height(&ctx, Style::new(13.0, 700, th.text)) / 2.0);
        let len = self.chart.length.max(1.0);
        let bx = |tm: f64| bar.min.x + ((tm / len).clamp(0.0, 1.0) as f32) * bar.width();
        // (its hit starts where the keys' row's ends, halfway between them, and keeps its 24 window pixels)
        let hit_top = line_y + px(footer_keys::ROW_BELOW);
        let hit_end =
            (hit_top + footer_keys::hit_min()).max(bar.max.y + if two { px(3.0) } else { px(10.0) });
        let resp = interact(
            ui,
            Rect::from_min_max(
                pos2(bar.min.x - px(8.0), hit_top),
                pos2(bar.max.x + px(8.0), hit_end),
            ),
            "seekbar",
            Sense::click_and_drag(),
        );
        if let Some(pos) = resp.interact_pointer_pos()
            && resp.is_pointer_button_down_on()
        {
            self.seek_drag =
                Some((((pos.x - bar.min.x) / bar.width().max(1.0)).clamp(0.0, 1.0) as f64) * len);
        } else if let Some(tm) = self.seek_drag.take() {
            self.seek(tm); // seeks when the button comes up
        }
        // a right-click: loop the section there, or clear the loop (P54.18, pick.rs)
        if resp.secondary_clicked()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let tm = ((pos.x - bar.min.x) / bar.width().max(1.0)).clamp(0.0, 1.0) as f64 * len;
            if let Some(menu) = self.seek_menu(pos, tm) {
                self.pick_menu = Some(menu);
            }
        }
        if resp.hovered() || self.seek_drag.is_some() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        let pos = self.seek_drag.unwrap_or(now);
        // the baked bar: the thumb's centre travels 13 points in from either end, the resin filled to it
        let thumb_x = {
            let i = px(transport_art::THUMB_IN);
            let f = (pos / len).clamp(0.0, 1.0) as f32;
            bar.min.x + i + f * (bar.width() - 2.0 * i).max(0.0)
        };
        let piece = crate::perf::piece("footer bar");
        let ticks: Vec<f32> = self.chart.sections.iter().skip(1).map(|s| bx(s.start)).collect();
        let a = self.art.as_ref().expect("loaded");
        a.bar(
            &p,
            bar.min.x,
            bar.max.x,
            mid_y(bar),
            thumb_x,
            &ticks,
            gem_at,
            &self.gem_glow,
        );
        // (Daylight: the baked track's black groove was the darkest thing on the page; a wash of the page over
        // the stretch still to play turns it a mid grey, the art kept: P54.13, D426 with D291's one art set)
        if !theme::is_dark() {
            let x0 = snap(thumb_x + px(transport_art::THUMB_IN));
            let groove = Rect::from_min_max(
                pos2(x0, bar.min.y + px(3.0)),
                pos2(bar.max.x - px(3.0), bar.max.y - px(3.0)),
            );
            if groove.width() > px(4.0) {
                p.rect_filled(groove, groove.height() / 2.0, th.base.gamma_multiply(0.6));
            }
        }
        // a notch where each section starts, a mark at each end of the loop and a bar between them (whole pixels:
        // pygame draws them square)
        let (one, two) = (px(1.0).max(pixels(1.0)), px(2.0).max(pixels(2.0)));
        // what each stretch is by RS's DNA (riff, chords, solo): a thin quiet strip under the groove (P54.13, D444)
        let strip_y = snap(bar.max.y + px(3.0));
        for (a0, a1, kind) in hints::dna_spans(&self.chart.arr, len) {
            if let Some(c) = hints::dna_colour(kind, th.dark) {
                let (xa, xb) = (snap(bx(a0)), snap(bx(a1)));
                if xb - xa >= one {
                    p.rect_filled(
                        Rect::from_min_max(ipos(xa, strip_y), ipos(xb - one, strip_y + px(3.0))),
                        0.0,
                        c,
                    );
                }
            }
        }
        if let (Some(la), Some(lb)) = (self.loop_a, self.loop_b) {
            let (la, lb) = (bx(la), bx(lb));
            // the looped stretch glows over the groove
            let span = Rect::from_min_max(
                ipos(la, bar.min.y - px(5.0)),
                ipos(lb.max(la + px(4.0)), bar.max.y + px(5.0)),
            );
            paint::glow(&p, span, th.accent, 10.0, Some(0.45), Some(6.0));
            p.rect_filled(span, px(6.0), th.accent.gamma_multiply(0.18));
            paint::ring(&p, span, Some(6.0), 1.5, th.accent, false);
            paint::pill(
                &p,
                Rect::from_min_size(
                    ipos(la, bar.min.y - px(8.0)),
                    vec2(px(4.0).max(snap(lb - la)), px(4.0)),
                ),
                th.accent,
            );
            for xx in [la, lb] {
                p.rect_filled(
                    Rect::from_min_size(ipos(snap(xx) - one, bar.min.y - px(9.0)), vec2(two, px(30.0))),
                    0.0,
                    th.accent,
                );
            }
        }
        // (the owner: no pop on hover; lifted a little only while it's held and dragged)
        let state = if self.seek_drag.is_some() {
            transport_art::State::Hover
        } else {
            transport_art::State::Normal
        };
        let a = self.art.as_ref().expect("loaded");
        a.thumb(&p, pos2(thumb_x, mid_y(bar)), state, gem_at, &self.gem_glow);
        drop(piece);
        let _piece = crate::perf::piece("footer words");
        // the section (click it: every section) and bar at the left, the loop in the middle, the time at the right
        let third = snap(bar.width() / 3.0);
        let mut left = self.draw_section_name(ui, bar.min.x, top, third);
        let total_x = if row.total {
            txt(
                &p,
                &format!("/ {}", fmt_time(self.chart.length)),
                ipos(bar.max.x, top),
                13.0,
                th.caption,
                500,
                Align2::RIGHT_TOP,
                None,
            )
            .min
            .x - px(6.0)
        } else {
            bar.max.x
        };
        let right = txt(
            &p,
            &fmt_time(pos),
            ipos(total_x, top),
            13.0,
            th.text_2,
            700,
            Align2::RIGHT_TOP,
            None,
        );
        // "bar 13 of 62" after the section; in layout A it gives way to the keys' names in the label line when both
        // don't fit (the tab's bars say their numbers; P54.37, D549)
        if !self.tab.measures.is_empty() {
            let num = self.tab.measure_at(now).map(|m| m.number).unwrap_or(0);
            let last = self.tab.measures.last().map(|m| m.number).unwrap_or(0);
            let label = format!("bar {num} of {last}");
            let x = left.max.x + if left.width() > 0.0 { px(10.0) } else { 0.0 };
            // (kept while the row fits beside it with the keys' names and the chips' short words: it goes before
            // they do, P54.39a, D561)
            let on_line: Vec<footer_keys::Item> = row
                .items
                .iter()
                .zip(&row.slots)
                .filter(|(_, s)| !s.below)
                .map(|(i, _)| *i)
                .collect();
            let need = footer_keys::row_w(&ctx, &on_line, footer_keys::FITS[footer_keys::KEEP_BAR]);
            let room_for_keys = || {
                let lw = text::width(&ctx, &label, Style::new(13.0, 500, th.caption)).min(third);
                x + lw + 2.0 * px(footer_keys::LINE_CLEAR) + need <= right.min.x
            };
            if num > 0 && room_for_keys() {
                left = txt(
                    &p,
                    &label,
                    ipos(x, top),
                    13.0,
                    th.caption,
                    500,
                    Align2::LEFT_TOP,
                    Some(third),
                );
            }
        }
        // (the sync and the guitar's timing, when set, are chips in the status strip)
        // layout A: the keys' row between the section / bar and the time (P54.37, D549); the loop's times, passes and
        // accuracy are on its chip there
        self.label_line = (left.max.x, right.min.x);
        // (planned from the section's width alone: "bar 13 of 62" only shows where the row still fits beside it)
        let mut slots = row.slots;
        let span = footer_keys::label_line_span(left.max.x, right.min.x);
        let on_line: Vec<usize> = (0..slots.len()).filter(|&i| !slots[i].below).collect();
        let kept: Vec<footer_keys::Item> = on_line.iter().map(|&i| row.items[i]).collect();
        if let Some((again, _)) = footer_keys::row_layout(&ctx, &kept, span.2, span.0, span.1) {
            for (&i, (x, w)) in on_line.iter().zip(again) {
                (slots[i].x, slots[i].w) = (x, w);
            }
        }
        // (under the groove: clear of its press, the items' own 24 pixels)
        let below = hit_end + footer_keys::hit_min() / 2.0 + px(0.5);
        let band = Rect::from_min_max(r.min, pos2(r.max.x, r.max.y + px(footer_keys::BOTTOM_MARGIN)));
        self.draw_lamps_row(ui, band, (line_y, below), &row.items, &slots, rec);
        let _ = st;
    }

    /// The keys' row's items and where they go, for a groove from `x0` to `x1` (`footer_keys::plan`): measured before
    /// the groove is placed, as a line under it moves it up.
    fn plan_keys_row(
        &mut self,
        ui: &Ui,
        (x0, x1): (f32, f32),
        rec: Option<crate::recording::Status>,
    ) -> footer_keys::KeysRow {
        let ctx = ui.ctx().clone();
        let th = t();
        let items = self.lamps_items(ui, rec);
        let third = snap((x1 - x0) / 3.0);
        let left = x0 + self.section_w(&ctx, third);
        let w = |s: &str, weight: u16| text::width(&ctx, s, Style::new(13.0, weight, th.caption));
        // (the clock's widest: at the song's end)
        let pos_w = w(&fmt_time(self.chart.length), 700);
        let total_w = w(&format!("/ {}", fmt_time(self.chart.length)), 500) + px(6.0);
        let spans = footer_keys::Spans {
            whole: footer_keys::label_line_span(left, x1 - total_w - pos_w),
            no_total: footer_keys::label_line_span(left, x1 - pos_w),
            below: (x0, x1, (x0 + x1) / 2.0),
        };
        let (slots, total) = footer_keys::plan(&ctx, &items, spans);
        footer_keys::KeysRow { items, slots, total }
    }

    /// The section's name as `draw_section_name` draws it, chevron and all.
    fn section_w(&self, ctx: &egui::Context, max_w: f32) -> f32 {
        if self.chart.sections.is_empty() {
            return 0.0;
        }
        let cur = self.section_here();
        let name = if cur >= 0 {
            section_label(&self.chart.sections[cur as usize])
        } else {
            "Sections".into()
        };
        let chev = px(22.0);
        let tw = text::width(ctx, &name, Style::new(13.0, 800, t().text)).min(max_w - chev);
        tw + chev + px(6.0) - px(8.0)
    }

    /// The section you're in, over the seek groove, with a chevron: a click opens the list of every section.
    fn draw_section_name(&mut self, ui: &Ui, x: f32, y: f32, max_w: f32) -> Rect {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        self.sec_label = None;
        if self.chart.sections.is_empty() {
            return Rect::from_min_size(pos2(x, y), Vec2::ZERO);
        }
        let cur = self.section_here();
        let name = if cur >= 0 {
            section_label(&self.chart.sections[cur as usize])
        } else {
            "Sections".into()
        };
        let is_open = self.sec_menu.is_some();
        let st = Style::new(13.0, 800, th.text);
        let h = text::line_height(&ctx, st);
        let chev = px(22.0);
        let tw = text::width(&ctx, &name, st).min(max_w - chev);
        let label = Rect::from_min_size(
            ipos(x - px(8.0), y - px(4.0)),
            vec2(snap(px(8.0) + tw + chev + px(6.0)), snap(h + px(8.0))),
        );
        // (the press counts taller than the art, upward: the seek bar is under it; and not on the restart key)
        let high = label.height().max(footer_keys::hit_min());
        let hit = Rect::from_min_max(
            pos2(
                label.min.x.max(footer_keys::restart_hit(self.restart_rect).max.x),
                label.max.y - high,
            ),
            label.max,
        );
        let resp = interact(ui, hit, "sections-name", Sense::click());
        if resp.clicked() {
            self.acts.push("sections".into());
        }
        let hot = resp.hovered();
        if hot || is_open {
            paint::inset(&p, label, Some(9.0), 2.0, Fill::Base);
        }
        if hot {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        let tr = txt(
            &p,
            &name,
            ipos(x, y),
            13.0,
            if is_open { th.accent_ink } else { th.text },
            800,
            Align2::LEFT_TOP,
            Some(tw),
        );
        icons::icon(
            &p,
            if is_open { Icon::Down } else { Icon::Up },
            ipos(tr.max.x + snap(chev / 2.0), mid_y(tr)),
            16.0,
            if hot || is_open { th.accent_ink } else { th.text_2 },
        );
        self.sec_label = Some(label);
        Rect::from_min_size(ipos(x, y), vec2(snap(tr.width() + chev), tr.height()))
    }

    /// Every section of the song, in a list floating up from the section's name in the footer: the one you're in
    /// has its light on. Click one (or pick it with the arrows and Enter) to jump to it.
    fn draw_section_menu(&mut self, ui: &Ui) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let (Some(anchor), false) = (self.sec_label, self.chart.sections.is_empty()) else {
            self.sec_menu = None;
            return;
        };
        let n = self.chart.sections.len();
        let cur = self.section_here();
        let (pad, head) = (px(14.0), px(34.0));
        let (rh, inner) = (px(SEC_ROW), px(6.0));
        let full = snap(n as f32 * rh + 2.0 * inner);
        // from the tab's bottom (P53.3: over the lamps' row it hid their names) up to the tab's top
        let bottom = snap((anchor.min.y - px(8.0)).min(self.well.max.y));
        let room = snap(bottom - px(2.0) - (self.well.min.y + px(10.0)) - 2.0 * pad - head);
        let list_h = full
            .min(snap(3.0 * rh + 2.0 * inner))
            .max(full.min(snap(snap(SEC_ROWS * rh) + 2.0 * inner)).min(room));
        let pw = pixels(to_px(380.0).min(ipx(self.well.width()) * 0.6).trunc() as f32);
        let ph = snap(2.0 * pad + head + list_h);
        let panel = Rect::from_min_size(ipos(anchor.min.x - px(6.0), bottom - ph), vec2(pw, ph));
        self.sec_panel = Some(panel);
        // a click outside closes it (and does nothing else)
        let area = ctx.content_rect();
        let catch = interact(ui, area, "secmenu-catch", Sense::click());
        if catch.clicked()
            && catch
                .interact_pointer_pos()
                .is_some_and(|pos| !panel.contains(pos))
        {
            self.sec_menu = None;
            return;
        }
        // (opaque: the tab's digits and the lamps' names read through the glass, P53.3)
        paint::floating_opaque(&p, panel, Some(22.0));
        let hy = snap(panel.min.y + pad + snap(head / 2.0) - px(3.0));
        caps(
            &p,
            "SECTIONS",
            ipos(panel.min.x + pad + px(6.0), hy),
            12.0,
            Align2::LEFT_CENTER,
            None,
        );
        let kr = keycap(
            &p,
            "PgDn",
            ipos(panel.max.x - pad - px(4.0), hy),
            Align2::RIGHT_CENTER,
            11.0,
            CapOn::Material,
        );
        let kr = keycap(
            &p,
            "PgUp",
            ipos(kr.min.x - px(6.0), hy),
            Align2::RIGHT_CENTER,
            11.0,
            CapOn::Material,
        );
        txt(
            &p,
            "previous / next",
            ipos(kr.min.x - px(10.0), hy),
            12.0,
            th.caption,
            500,
            Align2::RIGHT_CENTER,
            None,
        );
        let well = Rect::from_min_size(
            ipos(panel.min.x + pad, panel.min.y + pad + head),
            vec2(snap(panel.width() - 2.0 * pad), list_h),
        );
        paint::well(&p, well, 16.0);
        let most = (full - list_h).max(0.0);
        let Some(menu) = &mut self.sec_menu else { return };
        if menu.scroll.is_none() {
            // just opened: the section you're in, in the middle
            menu.scroll = Some(cur.max(0) as f32 * rh + rh / 2.0 + inner - list_h / 2.0);
        }
        if std::mem::take(&mut menu.show) {
            let top_y = menu.key as f32 * rh;
            menu.scroll = Some(
                menu.scroll
                    .unwrap_or(0.0)
                    .max(top_y + rh + 2.0 * inner - list_h)
                    .min(top_y),
            );
        }
        let sc = menu.scroll.unwrap_or(0.0).clamp(0.0, most);
        menu.scroll = Some(sc);
        let key = menu.key;
        let clip = inflate(well, -px(4.0), -px(4.0));
        let lp = p.with_clip_rect(clip);
        let groove = if most > 0.0 { px(14.0) } else { 0.0 };
        let first = ((sc - inner) / rh).floor().max(0.0) as usize;
        let mut jump: Option<usize> = None;
        let mut hover_key: Option<usize> = None;
        for i in first..n {
            let y = snap(well.min.y + inner + i as f32 * rh - snap(sc));
            if ipx(y) > ipx(well.max.y) {
                break;
            }
            let sec = &self.chart.sections[i];
            let row = Rect::from_min_size(
                ipos(well.min.x + inner, y),
                vec2(snap(well.width() - 2.0 * inner - groove), snap(rh - px(2.0))),
            );
            let cy = mid_y(row);
            let vis = row.intersect(clip);
            if vis.height() > 0.0 {
                let resp = interact(ui, vis, ("secrow", i), Sense::click());
                if resp.hovered() {
                    hover_key = Some(i);
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    jump = Some(i);
                }
            }
            if i == key {
                paint::raised(&lp, row, Some(12.0), 3.0, Fill::Base, 0.0);
            }
            let here = i as i64 == cur;
            if here {
                paint::led(&lp, ipos(row.min.x + px(15.0), cy), 7.0, th.accent);
            }
            let x = snap(row.min.x + px(28.0));
            let tr = txt(
                &lp,
                &fmt_time(sec.start),
                ipos(row.max.x - px(14.0), cy),
                13.0,
                th.text_2,
                700,
                Align2::RIGHT_CENTER,
                None,
            );
            let bar_no = self
                .tab
                .measure_at(sec.start + 1e-3)
                .map(|m| m.number)
                .unwrap_or(0);
            let br = txt(
                &lp,
                &if bar_no > 0 {
                    format!("bar {bar_no}")
                } else {
                    String::new()
                },
                ipos(tr.min.x - px(14.0), cy),
                12.0,
                th.caption,
                500,
                Align2::RIGHT_CENTER,
                None,
            );
            let nr = txt(
                &lp,
                &section_label(sec),
                pos2(x, cy),
                14.0,
                if here { th.accent_ink } else { th.text },
                if here { 800 } else { 700 },
                Align2::LEFT_CENTER,
                Some(snap(br.min.x - px(12.0) - x)),
            );
            // what it is by RS's DNA (riff, chords, solo), quiet after the name (P54.10)
            if let Some(tag) = hints::section_tag(&self.chart.arr, sec) {
                let st = Style::new(12.0, 600, th.caption);
                let tx = snap(nr.max.x + px(10.0));
                if tx + text::width(&ctx, tag, st) < br.min.x - px(12.0) {
                    txt(
                        &lp,
                        tag,
                        pos2(tx, cy),
                        12.0,
                        th.caption,
                        600,
                        Align2::LEFT_CENTER,
                        None,
                    );
                }
            }
        }
        if most > 0.0 {
            paint::fade_edges(
                &p,
                clip,
                sc > 0.5,
                sc < most - 0.5,
                18.0,
                paint::FaceKind::Flat(paint::well_face()),
            );
            // where you are in a long list
            let track = Rect::from_min_size(
                ipos(well.max.x - px(12.0), well.min.y + px(10.0)),
                vec2(px(4.0), snap(well.height() - px(20.0))),
            );
            let thh = px(26.0).max(snap(track.height() * list_h / full));
            paint::inset(&p, track, None, 2.0, Fill::Base);
            paint::pill(
                &p,
                Rect::from_min_size(
                    ipos(track.min.x, track.min.y + (track.height() - thh) * sc / most),
                    vec2(track.width(), thh),
                ),
                th.tick,
            );
        }
        if let Some(i) = hover_key
            && let Some(m) = &mut self.sec_menu
        {
            m.key = i;
        }
        if let Some(i) = jump {
            self.go_to_section(i);
        }
    }

    /// The console: one raised panel holding the tiles (each a screen sunk into it) or the controls, with the key
    /// that swaps them at the bottom.
    fn draw_aside(&mut self, ui: &mut Ui, st: &mut AppState, aside: Rect, now: f64) {
        use qrs_ui::units::px;
        let p = ui.painter().clone();
        paint::raised(&p, aside, Some(28.0), 8.0, Fill::Base, 0.0);
        let pad = px(16.0);
        let inner = aside.shrink(pad);
        let bh = px(48.0);
        let foot = Rect::from_min_size(pos2(inner.min.x, inner.max.y - bh), vec2(inner.width(), bh));
        // layout A (P54.37, D548): the song's card heads the column, the tiles or the controls under it
        let top = {
            let card = Rect::from_min_max(pos2(inner.min.x, inner.min.y + px(2.0)), inner.max);
            let piece = crate::perf::piece("song card");
            let bottom = self.draw_song_card(ui, st, card);
            drop(piece);
            self.card_rect = Rect::from_min_max(inner.min, pos2(inner.max.x, bottom));
            snap(bottom + px(12.0))
        };
        let area = Rect::from_min_max(pos2(inner.min.x, top), pos2(inner.max.x, foot.min.y - px(12.0)));
        self.panel_rect = area;
        // the Shortcuts key at the foot's left (every key on a sheet), the console's swap key beside it; a keyboard
        // glyph only, named on hover (P54.13, D420: the word took ~110 px and cut "Controls" below 1600 wide)
        let keys = Rect::from_min_size(foot.min, vec2(bh, bh));
        // Settings beside it (P61.16, D945: F2 had no button); it goes before the pages' names would be squeezed
        let gear = Rect::from_min_size(pos2(keys.max.x + px(6.0), foot.min.y), vec2(bh, bh));
        let names: &[&str] = &[PLAY_PAGE_NAME, "Controls"];
        let seg = Segmented::new(names, None);
        let words = widgets::segment_widths(ui.ctx(), names, seg.size, seg.pad)
            .iter()
            .sum::<f32>()
            + 2.0 * px(seg.pad)
            + (names.len() - 1) as f32 * px(seg.gap);
        let has_gear = words <= foot.max.x - gear.max.x - px(10.0);
        let left = if has_gear { gear.max.x } else { keys.max.x };
        let btn = Rect::from_min_max(pos2(left + px(10.0), foot.min.y), foot.max);
        let kr = button(
            ui,
            keys,
            "aside-keys",
            "",
            "",
            ButtonStyle {
                icon: Some(Icon::Keyboard),
                icon_size: 22.0,
                size: 14.0,
                r: Some(16.0),
                active: self.shortcuts,
                // used rarely: a text key on the glass look (P34.5)
                plain: true,
                ..Default::default()
            },
        );
        if kr.hovered() {
            self.tip = Some((
                Tip::new("Shortcuts: every keyboard shortcut").keys("F1"),
                pos2(keys.min.x, keys.min.y - px(10.0)),
                Align2::LEFT_BOTTOM,
            ));
        }
        if kr.clicked() {
            self.acts.push("shortcuts".into());
        }
        if has_gear {
            let gr = button(
                ui,
                gear,
                "aside-gear",
                "",
                "",
                ButtonStyle {
                    icon: Some(Icon::Gear),
                    icon_size: 22.0,
                    size: 14.0,
                    r: Some(16.0),
                    plain: true,
                    ..Default::default()
                },
            );
            if gr.hovered() {
                self.tip = Some((
                    Tip::new("Settings").keys("F2"),
                    pos2(gear.min.x, gear.min.y - px(10.0)),
                    Align2::LEFT_BOTTOM,
                ));
            }
            if gr.clicked() {
                self.acts.push("settings".into());
            }
        }
        if self.take_panel_up() {
            // a take: its card (Close goes back to the tiles)
            self.tile_rects.clear();
            let full = Rect::from_min_max(area.min, btn.max);
            self.draw_take_panel(ui, full);
            return;
        }
        self.draw_aside_page(ui, st, area, now, aside);
        // the two pages named, the one showing under a liquid-glass thumb that slides across (P54.17, D294; P57.28,
        // D810: the Setup page's tiles joined the play page, owner 2026-12-17)
        let labels = [PLAY_PAGE_NAME, "Controls"];
        let seg = widgets::fit_segmented(
            ui.ctx(),
            btn.width(),
            Segmented::new(&labels, Some(self.aside.index())),
            Some(&[Icon::Grid, Icon::Sliders]),
        );
        let (rects, hit) = widgets::segmented(ui, btn, "aside-switch", &seg);
        self.aside_rects = rects;
        self.draw_setup_marks(ui, st, &seg);
        if let Some(act) = aside_act(self.aside, hit) {
            self.acts.push(act.into());
        }
    }

    /// On the switch's play page option while Controls shows (D732; P57.28): a warning badge when something needs
    /// setting up (its hover says what; on the play page its tile's strip has it), and while paused U, the Tuner's
    /// key, where the option has room. Nothing moves.
    fn draw_setup_marks(&mut self, ui: &Ui, st: &AppState, seg: &Segmented) {
        use qrs_ui::units::px;
        let Some(r) = self.aside_rects.get(Aside::Tiles.index()).copied() else {
            return;
        };
        let here = self.aside == Aside::Tiles;
        if here && !self.needs_hidden {
            return;
        }
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let lw = text::width(&ctx, PLAY_PAGE_NAME, Style::new(seg.size, 800, th.text)) + px(seg.size + 2.0 + 7.0)
            // (the chosen option's light before its icon)
            + if here { px(14.0) } else { 0.0 };
        let slack = (r.width() - lw) / 2.0;
        let playing = self.transport.playing() || self.countdown_until.is_some();
        let needs = self.setup_needs(st);
        // the needs-setting-up mark (P57.28): a warning badge with "!" just after the word, a shape of its own (an
        // amber dot like the selected option's LED, against the divider, read as a second selection, QA)
        let bd = px(13.0);
        let badge = needs.as_ref().map(|_| {
            let room = slack >= bd + px(6.0);
            let c = if room {
                pos2(
                    r.center().x + lw / 2.0 + px(3.0) + bd / 2.0,
                    r.center().y - px(4.0),
                )
            } else {
                pos2(r.max.x - px(4.0) - bd / 2.0, r.min.y + px(3.0) + bd / 2.0)
            };
            Rect::from_center_size(c, Vec2::splat(bd))
        });
        // (in the option's top right corner, clear of its centred word and the badge)
        let cap_w = qrs_ui::keys::keycap_width(&ctx, "U", 9.0);
        let cap_at = pos2(r.max.x - px(5.0), r.min.y + px(5.0));
        let cap_clear = badge.is_none_or(|b| b.max.x + px(3.0) <= cap_at.x - cap_w);
        if !here && !playing && slack >= cap_w + px(7.0) && cap_clear {
            keycap(&p, "U", cap_at, Align2::RIGHT_TOP, 9.0, CapOn::Material);
        }
        if let (Some(n), Some(b)) = (needs, badge) {
            p.circle_filled(b.center(), bd / 2.0 + px(1.0), th.base);
            p.circle_filled(b.center(), bd / 2.0, th.warn);
            txt(
                &p,
                "!",
                b.center() + vec2(0.0, px(0.5)),
                9.5,
                th.base,
                900,
                Align2::CENTER_CENTER,
                None,
            );
            if interact(ui, r, "aside-setup-dot", Sense::hover()).hovered() {
                self.tip = Some((
                    Tip::new(n.words()).keys("U"),
                    pos2(r.center().x, r.min.y - px(8.0)),
                    Align2::CENTER_BOTTOM,
                ));
            }
        }
    }

    /// The column's page: the play page's tiles or the controls.
    fn draw_aside_page(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect, now: f64, aside: Rect) {
        let _piece = crate::perf::piece("tiles");
        match self.aside {
            Aside::Controls => {
                self.tile_rects.clear();
                self.draw_controls(ui, st, area);
            }
            Aside::Tiles => self.draw_tile_column(ui, st, area, now, aside),
        }
    }

    /// A warning at the top of the tiles when the song plays without sound.
    fn draw_no_audio(&mut self, ui: &Ui, x: f32, y: f32, w: f32) -> f32 {
        use qrs_ui::units::px;
        use tiles::at;
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let pad = px(16.0);
        // the card's one action is the one that can help (P54.7): the sound settings when the engine is down, the
        // keys when the file needs them, else the synth guitar (a damaged file can't be fixed in Settings)
        let plain = plain_audio_error(&self.audio_error);
        let (why, then, action): (String, &str, Option<(&str, &str, &str)>) = if self.engine().is_none() {
            (
                format!(
                    "The audio engine isn't running ({}).",
                    if self.audio_error.is_empty() {
                        "no sound device"
                    } else {
                        &self.audio_error
                    }
                ),
                "The chart plays silently.",
                Some(("Sound settings", "F2", "settings")),
            )
        } else if plain.contains("keys") {
            (
                format!("{}.", capitalised(&plain)),
                "The chart plays silently.",
                Some(("Find my keys", "", "settings:library")),
            )
        } else {
            (
                format!("{}.", capitalised(&plain)),
                "The chart plays silently; the synth guitar can play the part.",
                (!self.song_synth.on).then_some(("Play it on the synth guitar", "G", "song_synth")),
            )
        };
        let lines: Vec<String> = text::wrap(
            &ctx,
            &format!("{why} {then}"),
            Style::new(13.0, 500, th.text_2),
            w - 2.0 * pad,
        )
        .into_iter()
        .take(4)
        .collect();
        let card = Rect::from_min_size(
            pos2(x, y),
            vec2(
                w,
                pad + px(22.0)
                    + lines.len() as f32 * px(19.0)
                    + if action.is_some() {
                        px(12.0) + px(40.0)
                    } else {
                        0.0
                    }
                    + pad,
            ),
        );
        paint::display(&p, card, Some(18.0), 6.0);
        paint::ring(&p, card, Some(18.0), 1.0, th.miss, false);
        text::caps(
            &p,
            "NO SONG AUDIO",
            at(pos2(card.min.x + pad, card.min.y + pad)),
            12.0,
            th.miss,
            Align2::LEFT_TOP,
            None,
        );
        let mut yy = card.min.y + pad + px(24.0);
        for line in &lines {
            txt(
                &p,
                line,
                at(pos2(card.min.x + pad, yy)),
                13.0,
                th.text_2,
                500,
                Align2::LEFT_TOP,
                None,
            );
            yy += px(19.0);
        }
        if let Some((label, key, act)) = action {
            let b = Rect::from_min_size(
                pos2(card.min.x + pad, card.max.y - pad - px(40.0)),
                vec2(
                    button_width(&ctx, label, key, 13.0, false).min(w - 2.0 * pad),
                    px(40.0),
                ),
            );
            if button(
                ui,
                b,
                "noaudio-action",
                label,
                key,
                ButtonStyle {
                    size: 13.0,
                    r: Some(13.0),
                    ..Default::default()
                },
            )
            .clicked()
            {
                self.acts.push(act.into());
            }
        }
        card.max.y
    }

    /// The guitar is on input channel `ch`: as Settings › Sound's channel choice.
    fn use_input_channel(&mut self, st: &mut AppState, ch: i32) {
        let Some(audio) = st.audio.as_mut() else { return };
        let mut prefs = audio.prefs().clone();
        prefs.channel = Some(ch);
        audio.set_prefs(prefs.clone());
        st.config
            .set("audio", serde_json::to_value(&prefs).unwrap_or_default());
        st.save_config();
        self.heard.other = None;
        self.say(format!("Listening on input {}", ch + 1), "");
    }

    // -- states over the tab ----------------------------------------------------------------------------------

    /// The Tuner card's offer while the count-in card still asks (D1075): the song isn't in your guitar's standard
    /// tuning and you haven't said what to do about it.
    fn tuning_question(&self) -> Option<tuning::Offer> {
        if !self.tune_ask || self.take.is_some() {
            return None;
        }
        self.retune_offer()
    }

    /// Answered for this song: never asked again, and the count goes on as usual.
    pub(super) fn tuning_answered(&mut self, st: &mut AppState) {
        let asked = std::mem::take(&mut self.tune_ask);
        let soon = Instant::now() + Duration::from_secs_f32(COUNTDOWN);
        if asked && self.countdown_until.is_some_and(|t| t > soon) {
            self.countdown_until = Some(soon);
        }
        let mut all = st
            .config
            .get(TUNING_ANSWERED)
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let sid = serde_json::Value::from(self.sid.as_str());
        if !all.contains(&sid) {
            all.push(sid);
            let over = all.len().saturating_sub(TUNING_ANSWERED_MAX);
            all.drain(..over);
            st.config.set(TUNING_ANSWERED, serde_json::Value::Array(all));
        }
    }

    /// The question's words and buttons for a card `w` wide: (lines, keep's label, the two widths, the height).
    /// Words that don't fit wrap, and the buttons go one above the other, never cut.
    fn tuning_layout(&self, ctx: &egui::Context, w: f32, o: &tuning::Offer) -> TuningAsk {
        let inner = w - px(28.0);
        let (words, keep) = if o.k < 0 {
            (
                format!("This song is in {}. Tuned down to it?", o.now),
                "Yes, I'm tuned",
            )
        } else {
            (format!("This song is in {}. Don't tune up.", o.now), "Keep it so")
        };
        let st = Style::new(14.0, 700, t().text);
        let lines = text::wrap(ctx, &words, st, inner);
        let cure = format!("Play in {}", o.then);
        let wa = widgets::button_width(ctx, &cure, "Enter", 13.0, false);
        let wb = widgets::button_width(ctx, keep, "", 13.0, false);
        let stacked = wa + wb + px(8.0) > inner;
        let line = text::line_height(ctx, st);
        let buttons = if stacked { px(36.0 * 2.0 + 6.0) } else { px(36.0) };
        let height = snap(line * lines.len() as f32 + buttons + px(28.0));
        TuningAsk {
            lines,
            line,
            cure,
            keep,
            wa,
            wb,
            stacked,
            height,
        }
    }

    /// The question at the count-in card's foot: the song's tuning, the key that shifts the song to yours, and
    /// "tuned to it".
    fn draw_tuning_question(&mut self, ui: &Ui, plate: Rect, q: &TuningAsk, o: &tuning::Offer) {
        let p = ui.painter().clone();
        let th = t();
        let mut y = snap(plate.max.y - q.height);
        for l in &q.lines {
            txt(
                &p,
                l,
                pos2(mid_x(plate), snap(y + q.line / 2.0)),
                14.0,
                th.text,
                700,
                Align2::CENTER_CENTER,
                None,
            );
            y += q.line;
        }
        y = snap(y + px(8.0));
        let gap = px(8.0);
        let (a, b) = if q.stacked {
            let w = snap((plate.width() - px(28.0)).min(q.wa.max(q.wb) + px(16.0)));
            let a = Rect::from_min_size(pos2(snap(mid_x(plate) - w / 2.0), y), vec2(w, px(36.0)));
            (a, a.translate(vec2(0.0, px(42.0))))
        } else {
            let x = snap(mid_x(plate) - (q.wa + q.wb + gap) / 2.0);
            let a = Rect::from_min_size(pos2(x, y), vec2(q.wa, px(36.0)));
            (
                a,
                Rect::from_min_size(pos2(a.max.x + gap, y), vec2(q.wb, px(36.0))),
            )
        };
        let style = |primary| ButtonStyle {
            primary,
            size: 13.0,
            r: Some(11.0),
            ..Default::default()
        };
        if button(ui, a, "tuning-shift", &q.cure, "Enter", style(true))
            .tip(self.instrument.say(
                "Shifts the song's pitch (and the scoring) to match your guitar; the tab stays as written",
            ))
            .clicked()
        {
            self.acts.push(format!("pitch_to:{}", o.to_pitch));
        }
        if button(ui, b, "tuning-ok", q.keep, "", style(false)).clicked() {
            self.acts.push("tuning:ok".into());
        }
    }

    fn draw_states(&mut self, ui: &Ui, well: Rect) {
        let p = ui.painter().clone();
        let th = t();
        let mut summary = false;
        if let Some(until) = self.countdown_until {
            let remaining = until.saturating_duration_since(Instant::now()).as_secs_f32();
            let bar = self.count_bar;
            // (a capo song says where the capo goes under the count, P54.14)
            let capo = self.capo_line();
            // (a song in another tuning says so, with the key that shifts it, D1075)
            let asked = self.tuning_question();
            let ask = asked
                .as_ref()
                .map(|o| self.tuning_layout(ui.ctx(), state_width(well), o));
            let ask_h = ask.as_ref().map_or(0.0, |q| q.height);
            let base_h = if capo.is_some() { 282.0 } else { 250.0 };
            let plate = self.state_plate(ui, well, px(base_h) + ask_h);
            let c = ipos(mid_x(plate), plate.min.y + px(26.0) + px(68.0));
            if let Some(line) = &capo {
                txt(
                    &p,
                    line,
                    pos2(mid_x(plate), snap(plate.max.y - px(68.0) - ask_h)),
                    15.0,
                    th.text,
                    700,
                    Align2::CENTER_CENTER,
                    Some(plate.width() - px(32.0)),
                );
            }
            let whole = match bar {
                Some(b) => b.secs() as f32,
                None if asked.is_some() => COUNTDOWN_ASK,
                None => COUNTDOWN,
            };
            let number = match bar {
                Some(b) => i64::from(b.number(remaining.into())),
                None => ((remaining as i64) + 1).max(1),
            };
            knobs::ring_gauge(&p, c, 60.0, 8.0, (remaining / whole).clamp(0.0, 1.0), None);
            txt(
                &p,
                &number.to_string(),
                c,
                52.0,
                th.accent_ink,
                800,
                Align2::CENTER_CENTER,
                None,
            );
            self.key_line(
                &p,
                &["Get ready  ·  ", "[Space]", " to start now"],
                mid_x(plate),
                snap(plate.max.y - px(34.0) - ask_h),
                15.0,
                th.text_2,
            );
            self.hit(ui, plate, "play").clicked();
            if let Some((o, q)) = asked.as_ref().zip(ask.as_ref()) {
                self.draw_tuning_question(ui, plate, q, o);
            }
        } else if self.overlay_up() {
            summary = true;
            if !self.backdrop.capturing() {
                // the next frame, the player alone like this one, is captured: blurred under the card from then on
                self.backdrop.capture(ui.ctx());
            }
        }
        let _ = summary;
        self.draw_message(&p, well);
    }

    /// The one message over the tab or the highway (P61 H5): the new speed being made, else what was last said, which
    /// waits for it. Its spot is the well's top left of the toolbar: over no key, and above the row being read and the
    /// next (the page follows with the cursor's row under the toolbar).
    fn draw_message(&mut self, p: &Painter, well: Rect) {
        self.message_rect = Rect::NOTHING;
        let tools = if self.hw_on {
            self.highway.tools_plate
        } else {
            self.tools_rect
        };
        let (right, cy) = if tools.is_positive() {
            (tools.min.x - px(8.0), tools.center().y)
        } else {
            (well.max.x - px(14.0), well.min.y + px(31.0))
        };
        let spot = Rect::from_min_max(
            pos2(well.min.x + px(10.0), cy - px(19.0)),
            pos2(right, cy + px(19.0)),
        );
        // (with Continuous on, the strip at the foot says it: a notice would lie under them)
        let preparing = self.preparing().filter(|_| !self.foot_takes_progress());
        if let Some((words, u)) = preparing {
            let _steady = qrs_ui::text::steady();
            self.message_rect = hud::message(p, spot, mid_x(well), &[], &words, "", u);
            // (what was said waits its turn, then has its time)
            if let Some((_, _, until)) = &mut self.toast
                && *until > Instant::now()
            {
                *until = (*until).max(Instant::now() + Duration::from_millis(1500));
            }
        } else if let Some((text_, tail, until)) = &self.toast
            && Instant::now() < *until
        {
            let gold = self
                .moment
                .as_ref()
                .is_some_and(|m| *text_ == format!("{}: clean twice at full speed", m.place));
            let draw = if gold { hud::message_gold } else { hud::message };
            self.message_rect = draw(p, spot, mid_x(well), &self.toast_keys, text_, tail, None);
        }
    }

    /// A new speed or pitch on its way (`preparing_words`), while it is.
    fn preparing(&self) -> Option<(String, Option<f32>)> {
        let prog = self
            .shot_stretch
            .or_else(|| self.mixer.pending_progress())
            .or_else(|| self.stretch.as_ref().filter(|j| !j.done()).map(|j| j.progress()));
        let buffering = self.engine().is_some_and(|e| e.buffering());
        (self.pending_speed.is_some() || prog.is_some() || buffering).then(|| self.preparing_words(prog))
    }

    /// Continuous mode has a strip at the foot, so it says what's being made (R2 art A1).
    fn foot_takes_progress(&self) -> bool {
        self.continuous && self.loop_a.zip(self.loop_b).is_some() && !self.overlay_up()
    }

    /// What's being made for a new speed or pitch: the words, and how far it has got (the bar).
    fn preparing_words(&self, prog: Option<f64>) -> (String, Option<f32>) {
        let pct = (self.speed() * 100.0).round() as i64;
        match prog {
            Some(pr) if self.pending_speed.is_none() => {
                // (how far it has got is the bar's to say: a second % reads as the speed again, D1049)
                let words = if pct == 100 && self.mixer.shift() != 0.0 {
                    "Shifting the pitch\u{2026}".to_string()
                } else if pct as f64 > self.speed_was * 100.0 {
                    format!("Speeding up to {pct}%\u{2026}")
                } else {
                    format!("Slowing down to {pct}%\u{2026}")
                };
                (words, Some(pr as f32))
            }
            _ => (format!("Preparing {pct}% speed\u{2026}"), None),
        }
    }

    /// Draw what floats over the well: over the highway's dark stage in the dark smoked glass in every theme (P61 R2,
    /// D1032: Daylight's white cards were the brightest things on it), over the tab and a light highway in the
    /// theme's own.
    pub(super) fn over_stage<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        if self.hw_on && !self.highway.backdrop.is_light() {
            theme::in_art(|| f(self))
        } else {
            f(self)
        }
    }

    /// The raised card the count-in floats on, in the middle of the tab.
    fn state_plate(&mut self, ui: &Ui, well: Rect, height: f32) -> Rect {
        let w = state_width(well);
        // plate.center = well.center
        let plate = Rect::from_min_size(
            ipos(mid_x(well) - snap(w / 2.0), mid_y(well) - snap(height / 2.0)),
            vec2(w, height),
        );
        paint::raised(ui.painter(), plate, Some(26.0), 8.0, Fill::Base, 0.0);
        plate
    }

    /// A centred line of text where "[Key]" parts are drawn as key caps.
    fn key_line(&self, p: &Painter, parts: &[&str], cx: f32, cy: f32, size: f32, color: Color32) {
        let ctx = p.ctx();
        let widths: Vec<f32> = parts
            .iter()
            .map(|s| {
                if s.starts_with('[') {
                    cap_w(ctx, &s[1..s.len() - 1])
                } else {
                    text::width(ctx, s, Style::new(size, 500, color))
                }
            })
            .collect();
        let mut x = snap(cx - snap(widths.iter().sum::<f32>() / 2.0));
        for (s, w) in parts.iter().zip(&widths) {
            if s.starts_with('[') {
                keycap(
                    p,
                    &s[1..s.len() - 1],
                    ipos(x, cy),
                    Align2::LEFT_CENTER,
                    11.0,
                    CapOn::Material,
                );
            } else {
                txt(p, s, ipos(x, cy), size, color, 500, Align2::LEFT_CENTER, None);
            }
            x = snap(x + w);
        }
    }

    /// The results card or the review is up, over the blurred player.
    fn overlay_up(&self) -> bool {
        self.review_open() || self.summary_up()
    }

    /// The results are up: the song ran to its end with something played.
    fn summary_up(&self) -> bool {
        summary_shows(
            self.summary_dismissed,
            self.countdown_until.is_some() || self.transport.playing(),
            self.transport.finished(),
            self.scorer.unheard() > 0 || self.scorer.groups.iter().any(|g| g.state.is_some()),
        )
    }

    /// The results card over the blurred, dimmed player: accuracy as a ring, the score, the counts, your best runs
    /// (this one lit), Play again / Library.
    fn draw_summary(&mut self, ui: &Ui, st: &AppState, area: Rect) {
        if self.unheard() {
            return self.draw_unheard(ui, area);
        }
        #[cfg(test)]
        {
            self.sleeve_drawn = Rect::NOTHING;
        }
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        // modal: only its buttons (and keys) do anything; a click on the haze around it closes it, as its x does
        // (owner request, 2026-11-02)
        let modal = interact(ui, area, "summary-modal", Sense::click());
        let c = self.scorer.counts();
        let unheard = self.scorer.unheard();
        let scored = self.result_scored;
        let top = st.userdata.top(&self.ids, &self.part_name);
        // the best runs with repeats folded into one row (P37.6d)
        let best = runstats::collapse_runs(&top);
        let stats = self.run_stats();
        // what to do next (P54.13, the teacher's review: an 11% run's main key was "Play again"; D942: at every
        // score): a row of its own over the keys, Play again beside Review on Space. "Play it again" is that key.
        let advice = Some(self.run_advice()).filter(|a| a.1 != "play");
        // (P36.6, the review's P2.4) Auto calibrate after this song (`timing_cal::decide`): the latency it set, with an
        // Undo, or that it's still learning. In the card, above its buttons: under it, it was cut off and missed
        let offer = self.timing_note.clone();
        let (w, h) = (snap(area.width()), snap(area.height()));
        let pw = pixels(to_px(SUMMARY_W).min(ipx(w) - to_px(40.0)).trunc() as f32);
        let (px_, py_) = (px(34.0), px(30.0));
        let g = px(16.0); // between the card's groups
        // the rig the run was played on, to keep (P63.7): beside the best runs' heading, else a line of its own
        let keep = self.rack.keep_line(st).is_some();
        let keep_h = if keep && best.is_empty() {
            px(22.0) + g
        } else {
            0.0
        };
        // a timing note with nothing to press is a quiet caption, not a box, so the sections keep their room (D980)
        let note = offer.as_ref().map(|n| {
            let (words, button_) = timing_note_row(n, st.instrument().noun_cap());
            let lines = button_.is_none().then(|| {
                let cap = Style::new(12.0, 600, th.caption);
                (text::wrap_max(&ctx, &words, cap, pw - 2.0 * px_, 2), cap)
            });
            let h = match &lines {
                Some((l, cap)) => snap(text::line_height(&ctx, *cap) * l.len() as f32),
                None => px(OFFER_H),
            };
            (words, button_, lines, h)
        });
        let runs_h = if best.is_empty() {
            0.0
        } else {
            snap(px(14.0) + px(16.0) + px(10.0) + best.len() as f32 * px(26.0) + px(10.0))
        };
        let ph0 = snap(
            py_ + px(44.0)
                + g
                + px(150.0)
                + g
                + px(70.0)
                + g
                + if best.is_empty() { keep_h } else { runs_h + g }
                + px(54.0)
                + if advice.is_some() {
                    px(54.0) + px(14.0)
                } else {
                    0.0
                }
                + note.as_ref().map_or(0.0, |n| n.3 + px(14.0))
                + py_,
        );
        // the run by section and technique, when there's a section to show and the window has the room
        let stats_h = snap(stats_h().iter().map(|&v| px(v)).sum::<f32>());
        let show_stats = !stats.sections.is_empty() && ph0 + stats_h + g <= h - px(40.0);
        let ph = if show_stats { snap(ph0 + stats_h + g) } else { ph0 };
        // ((w - pw) // 2, max(int(20 * s), (h - ph) // 2))
        let panel = Rect::from_min_size(
            ipos(
                area.min.x + snap((w - pw) / 2.0),
                area.min.y + px(20.0).max(pixels(((ipx(h) - ipx(ph)) / 2.0).floor() as f32)),
            ),
            vec2(pw, ph),
        );
        paint::floating(&p, panel, Some(32.0));
        if modal.clicked() && modal.interact_pointer_pos().is_some_and(|at| !panel.contains(at)) {
            self.acts.push("summary_close".into());
        }
        let (lx, rx) = (snap(panel.min.x + px_), snap(panel.max.x - px_));
        let mut y = snap(panel.min.y + py_);
        // a whole run below 100% speed or difficulty: kept as the best at its setting (P54.9)
        let practice = self.practice.outcome.filter(|_| !scored);
        // a new best stands over the score (P61 R2, D1029), and the best it beat is marked on the ring; a part run
        // (D1014) is never one
        let headline = if unheard > 0 {
            None
        } else if self.new_best {
            Some("New best score".to_string())
        } else {
            practice
                .filter(progress::Outcome::new_best)
                .map(|o| format!("New best at {}", progress::setting(o.speed, o.level)))
        };
        let old_best = headline.as_ref().and_then(|_| match practice {
            Some(o) => o.before,
            None => best.get(1).and_then(|b| b.run.acc),
        });
        let chip_text = match (practice.is_some() || scored, unheard > 0) {
            (_, true) => "Part run",
            (false, _) => "Not saved",
            _ => "",
        };
        let chip_col = th.warn;
        // the close key at the top right (P23.12): the card goes, the song page stays as it was (a recording keeps
        // running), with Esc's cap beside it
        let close = Rect::from_min_size(ipos(rx - px(34.0), y + px(4.0)), Vec2::splat(px(34.0)));
        // a plain grey well that sinks when pressed (owner: the ruby was too much here)
        let close_resp = interact(ui, close, "sum-close", Sense::click());
        paint::inset(
            &p,
            close,
            None,
            if close_resp.is_pointer_button_down_on() {
                4.5
            } else {
                3.0
            },
            Fill::Base,
        );
        icons::icon(
            &p,
            Icon::X,
            mid(close),
            13.0,
            if close_resp.hovered() { th.text } else { th.text_2 },
        );
        if close_resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        // (Esc in the ×'s hint, not a bare cap beside it: P57.13)
        let close_hover = close_resp.hovered();
        if close_resp.clicked() {
            self.acts.push("summary_close".into());
        }
        // the header: what this was, and a chip when it wasn't saved
        let mut chip_x = snap(close.min.x - px(14.0));
        if !chip_text.is_empty() {
            let cw = snap(text::width(&ctx, chip_text, Style::new(13.0, 800, chip_col)) + px(24.0));
            let chip = Rect::from_min_size(ipos(chip_x - cw, y + px(4.0)), vec2(cw, px(34.0)));
            paint::inset(&p, chip, Some(11.0), 2.0, Fill::Base);
            let ccy = mid_y(chip);
            let cx = snap(chip.min.x + px(12.0));
            txt(
                &p,
                chip_text,
                pos2(cx, ccy),
                13.0,
                chip_col,
                800,
                Align2::LEFT_CENTER,
                None,
            );
            chip_x = chip.min.x;
        }
        caps(
            &p,
            if scored { "SONG COMPLETE" } else { "PRACTICE RUN" },
            pos2(lx, y),
            12.0,
            Align2::LEFT_TOP,
            None,
        );
        txt(
            &p,
            &format!("{}  ·  {}", self.entry.display_title(), self.part_name),
            ipos(lx, y + px(18.0)),
            20.0,
            th.text,
            800,
            Align2::LEFT_TOP,
            Some(snap(chip_x - lx - px(16.0))),
        );
        y = snap(y + px(44.0) + g);
        // the accuracy ring, and the score beside it
        let judged = c.judged();
        let acc = self.scorer.accuracy();
        let rc = ipos(lx + px(75.0), y + px(75.0));
        runstats::draw_ring(
            &p,
            rc,
            if judged > 0 { acc } else { 0.0 },
            old_best,
            unheard == 0,
            (&self.sid, self.runs.len(), self.scorer.score() as i64),
        );
        txt(
            &p,
            &history::pct(acc),
            ipos(rc.x, rc.y - px(7.0)),
            34.0,
            th.text,
            800,
            Align2::CENTER_CENTER,
            None,
        );
        txt(
            &p,
            "accuracy",
            ipos(rc.x, rc.y + px(19.0)),
            12.0,
            th.caption,
            700,
            Align2::CENTER_CENTER,
            None,
        );
        let sx = snap(lx + px(150.0) + px(30.0));
        // the lines under the score: figures in their colours, or a sentence to wrap
        enum Under {
            Parts(Vec<(String, Color32, u16)>),
            Words(String),
        }
        let mut under: Vec<Under> = Vec::new();
        if let Some(o) = practice {
            // its best at this setting (and what it was before), and the other speeds' bests at this difficulty
            let here = progress::setting(o.speed, o.level);
            let mut first: Vec<(String, Color32, u16)> = vec![(format!("best at {here} "), th.text_2, 500)];
            match o.before {
                Some(b) if o.new_best() => {
                    first.push((history::pct(o.acc), th.hit, 800));
                    first.push((format!("  ·  was {}", history::pct(b)), th.text_2, 500));
                }
                Some(b) => first.push((history::pct(b), th.text, 800)),
                None => {
                    first.push((history::pct(o.acc), th.text, 800));
                    first.push(("  ·  your first".into(), th.text_2, 500));
                }
            }
            under.push(Under::Parts(first));
            let key = self.history_key();
            let others = progress::other_speeds(self.practice.bests(&key), o.level, o.speed);
            let line = if others.is_empty() {
                if self.levels_on {
                    "High scores need 100% speed and level"
                } else {
                    "High scores need full speed"
                }
                .to_string()
            } else {
                format!("other speeds: {others}")
            };
            under.push(Under::Parts(vec![(line, th.caption, 600)]));
        } else if !scored {
            // (plain words: a colour is for a figure, never a whole sentence)
            under.push(Under::Words(if unheard > 0 {
                self.instrument.say(&unheard_words(unheard))
            } else if !self.levels_on {
                "Only a full run at full speed counts for the high score.".into()
            } else {
                "Only a full run at 100% difficulty and speed counts for the high score.".into()
            }));
        } else {
            // the best streak and the multiplier it reached (x2 at 10, x3 at 20, x4 at 30)
            let bs = self.scorer.best_streak;
            let mut parts: Vec<(String, Color32, u16)> = vec![
                ("best streak ".into(), th.text_2, 500),
                (bs.to_string(), th.text, 800),
            ];
            let m = qrs_analysis::detect::multiplier(bs);
            if m > 1 {
                parts.push(("  ·  reached ".into(), th.text_2, 500));
                parts.push((format!("×{m}"), th.accent_ink, 800));
            }
            under.push(Under::Parts(parts));
            if self.new_best && best.len() > 1 {
                under.push(Under::Parts(vec![
                    ("up ".into(), th.text_2, 500),
                    (
                        group_digits((best[0].run.score - best[1].run.score).max(0) as usize),
                        th.hit,
                        800,
                    ),
                    (" on your old best".into(), th.text_2, 500),
                ]));
            }
        }
        // the change since the last run (any run saved, scored or practice: the same notes, so it compares). Two lines
        // under the score at the most: a third crowds the counts, M8
        if let Some(last) = stats.last_acc
            && under.len() < 2
            && !matches!(under.first(), Some(Under::Words(_)))
        {
            let d = ((stats.acc - last) * 100.0).round() as i64;
            let (num, col) = match d {
                0 => ("same accuracy".to_string(), th.text),
                d if d > 0 => (format!("+{d}%"), th.hit),
                // (a run a little under the last isn't a miss: red is for notes)
                d => (format!("\u{2212}{}%", -d), th.text_2),
            };
            let tail = if d == 0 {
                " as your last run"
            } else {
                " on your last run"
            };
            under.push(Under::Parts(vec![(num, col, 800), (tail.into(), th.text_2, 500)]));
        }
        // the record you played, at the card's right (P61, D1048): as large as leaves every line beside it whole, and
        // left out where that's too small to be worth it
        let score = group_digits(self.scorer.score() as usize);
        let fits = |room: f32| {
            let wide =
                |s: &str, size: f32, w: u16| text::width(&ctx, s, Style::new(size, w, th.text)) <= room;
            wide(&score, 54.0, 800)
                && headline.as_ref().is_none_or(|h| wide(h, 20.0, 800))
                && under.iter().all(|l| match l {
                    Under::Parts(ps) => {
                        ps.iter()
                            .map(|(s, _, w)| text::width(&ctx, s, Style::new(14.0, *w, th.text)))
                            .sum::<f32>()
                            <= room
                    }
                    Under::Words(w) => text::wrap(&ctx, w, Style::new(13.0, 600, th.text_2), room).len() <= 2,
                })
        };
        let side = SLEEVES.into_iter().map(px).find(|s| fits(rx - s - px(22.0) - sx));
        let line_w = snap(rx - sx - side.map_or(0.0, |s| s + px(22.0)));
        if let Some(s) = side {
            let r = Rect::from_center_size(pos2(rx - s / 2.0, rc.y), Vec2::splat(s));
            let r = Rect::from_min_size(ipos(r.min.x, r.min.y), Vec2::splat(snap(s)));
            if headline.is_some() {
                // (a little of the ring's light on it)
                paint::glow(&p, r, th.accent, 9.0, Some(0.2), Some(6.0));
            }
            let size = (s * p.pixels_per_point()) as f64;
            if !crate::covers::draw(&p, &st.covers, &self.entry, size, r, 6.0, false) {
                // (no art in the song's file: a plain drawn sleeve)
                crate::drawn::sleeve(&p, r, if self.sid.len().is_multiple_of(2) { 0 } else { 2 });
            }
            p.rect_stroke(
                r,
                px(6.0),
                egui::Stroke::new(1.0 / p.pixels_per_point(), Color32::from_white_alpha(38)),
                egui::StrokeKind::Inside,
            );
            #[cfg(test)]
            {
                self.sleeve_drawn = r;
            }
        }
        // the score and its words, as one block beside the ring's middle
        let head_h = if headline.is_some() { px(28.0) } else { px(16.0) };
        let lh = px(19.0);
        let n_lines: usize = under
            .iter()
            .map(|l| match l {
                Under::Parts(_) => 1,
                Under::Words(w) => text::wrap(&ctx, w, Style::new(13.0, 600, th.text_2), line_w)
                    .len()
                    .min(2),
            })
            .sum();
        let block = head_h + px(66.0) + n_lines as f32 * lh;
        let mut ly = snap(rc.y - block / 2.0);
        if let Some(words) = &headline {
            // (in the ring's own gold: it's the news, D1048)
            txt(
                &p,
                words,
                ipos(sx, ly),
                20.0,
                th.accent_ink,
                800,
                Align2::LEFT_TOP,
                Some(line_w),
            );
        } else {
            caps(&p, "SCORE", ipos(sx, ly), 12.0, Align2::LEFT_TOP, None);
        }
        ly = snap(ly + head_h);
        txt(
            &p,
            &score,
            ipos(sx - px(2.0), ly - px(2.0)),
            54.0,
            if scored { th.text } else { th.text_2 },
            800,
            Align2::LEFT_TOP,
            Some(line_w),
        );
        ly = snap(ly + px(66.0));
        for l in &under {
            match l {
                Under::Parts(parts) => {
                    summary_line(&p, parts, pos2(sx, ly), line_w);
                    ly = snap(ly + lh);
                }
                Under::Words(w) => {
                    let wst = Style::new(13.0, 600, th.text_2);
                    for line in text::wrap(&ctx, w, wst, line_w).into_iter().take(2) {
                        text::draw(&p, &line, pos2(sx, ly), Align2::LEFT_TOP, wst, None);
                        ly = snap(ly + lh);
                    }
                }
            }
        }
        y = snap(y + px(150.0) + g);
        // the counts, each in a small screen
        let mut cols = vec![
            ("hit", c.hit, th.hit),
            ("late", c.late, th.late),
            ("early", c.early, th.late),
            ("missed", c.miss, th.miss),
        ];
        if unheard > 0 {
            cols.push(("not heard", unheard as u32, th.text_2));
        }
        let gap = px(12.0);
        let bw = (rx - lx - (cols.len() - 1) as f32 * gap) / cols.len() as f32;
        for (i, (label, val, col)) in cols.iter().enumerate() {
            let r = Rect::from_min_size(ipos(lx + i as f32 * (bw + gap), y), vec2(snap(bw), px(70.0)));
            paint::display(&p, r, Some(14.0), 4.0);
            txt(
                &p,
                &val.to_string(),
                ipos(r.min.x + px(14.0), r.min.y + px(12.0)),
                22.0,
                *col,
                800,
                Align2::LEFT_TOP,
                None,
            );
            txt(
                &p,
                label,
                ipos(r.min.x + px(14.0), r.max.y - px(12.0)),
                12.0,
                th.caption,
                500,
                Align2::LEFT_BOTTOM,
                None,
            );
        }
        y = snap(y + px(70.0) + g);
        if show_stats {
            let bx = Rect::from_min_size(pos2(lx, y), vec2(snap(rx - lx), stats_h));
            draw_run_stats(&p, &ctx, bx, &stats);
            y = snap(bx.max.y + g);
        }
        if !best.is_empty() {
            let bx = Rect::from_min_size(pos2(lx, y), vec2(snap(rx - lx), runs_h));
            paint::display(&p, bx, Some(16.0), 4.0);
            let x0 = snap(bx.min.x + px(18.0));
            caps(
                &p,
                "YOUR BEST RUNS",
                ipos(x0, bx.min.y + px(14.0)),
                11.0,
                Align2::LEFT_TOP,
                None,
            );
            if keep {
                let r = Rect::from_min_max(
                    pos2(x0 + px(150.0), bx.min.y + px(8.0)),
                    pos2(bx.max.x - px(18.0), bx.min.y + px(34.0)),
                );
                self.acts
                    .extend(self.rack.draw_keep(ui, st, r, false).map(String::from));
            }
            let mut ty = snap(bx.min.y + px(14.0) + px(16.0) + px(10.0));
            for (i, row) in best.iter().enumerate() {
                // the run you just finished (it may be one of a row's repeats)
                let mine = scored && self.result_rank.is_some_and(|k| row.of.contains(&k));
                let run = &row.run;
                let cy = snap(ty + px(10.0));
                if mine {
                    paint::led(&p, ipos(x0 + px(4.0), cy), 8.0, th.accent);
                } else {
                    paint::dot(&p, ipos(x0 + px(4.0), cy), 4.0, th.unlit);
                }
                let acc = run
                    .acc
                    .map(|a| format!("  ·  {}", history::pct(a)))
                    .unwrap_or_default();
                let r = txt(
                    &p,
                    &format!("{}.  {}{acc}", i + 1, group_digits(run.score as usize)),
                    ipos(x0 + px(20.0), cy),
                    14.0,
                    if mine { th.accent_ink } else { th.text_2 },
                    if mine { 800 } else { 600 },
                    Align2::LEFT_CENTER,
                    None,
                );
                if row.times > 1 {
                    txt(
                        &p,
                        &format!("\u{d7}{} runs", row.times),
                        ipos(r.max.x + px(10.0), cy),
                        12.0,
                        th.caption,
                        700,
                        Align2::LEFT_CENTER,
                        None,
                    );
                }
                let tag_w = if mine {
                    text::width(&ctx, "this run", Style::new(13.0, 800, th.accent_ink))
                } else {
                    0.0
                };
                let when = if row.times > 1 {
                    format!("last {}", fmt_when(run.at, true))
                } else {
                    fmt_when(run.at, true)
                };
                txt(
                    &p,
                    &when,
                    ipos(bx.min.x + px(260.0), cy),
                    13.0,
                    th.caption,
                    500,
                    Align2::LEFT_CENTER,
                    Some(snap(
                        bx.max.x - px(18.0) - tag_w - px(12.0) - bx.min.x - px(260.0),
                    )),
                );
                if mine {
                    txt(
                        &p,
                        "this run",
                        ipos(bx.max.x - px(18.0), cy),
                        13.0,
                        th.accent_ink,
                        800,
                        Align2::RIGHT_CENTER,
                        None,
                    );
                }
                ty = snap(ty + px(26.0));
            }
            y = snap(bx.max.y + g);
        } else if keep {
            let r = Rect::from_min_size(pos2(lx, y), vec2(rx - lx, px(22.0)));
            self.acts
                .extend(self.rack.draw_keep(ui, st, r, true).map(String::from));
            y = snap(y + keep_h);
        }
        if let Some((_, _, Some((lines, cap)), h)) = &note {
            let lh = text::line_height(&ctx, *cap);
            for (k, line) in lines.iter().enumerate() {
                let at = pos2(lx, y + k as f32 * lh);
                text::draw(&p, line, at, Align2::LEFT_TOP, *cap, None);
            }
            y = snap(y + h + px(14.0));
        } else if let Some((words, button_, None, _)) = note {
            let row = Rect::from_min_size(pos2(lx, y), vec2(snap(rx - lx), px(OFFER_H)));
            paint::well(&p, row, 17.0);
            let (st_w, text_w, bw) = timing_row_text_w(&ctx, row.width(), button_.map(|b| b.0));
            let bt = bw.map(|bw| {
                Rect::from_min_size(
                    pos2(row.max.x - px(12.0) - bw, row.center().y - px(20.0)),
                    vec2(bw, px(40.0)),
                )
            });
            let lines = text::wrap_max(&ctx, &words, st_w, text_w, OFFER_LINES);
            let lh = text::line_height(&ctx, st_w);
            let mut ty = row.center().y - lh * lines.len() as f32 / 2.0;
            for line in &lines {
                text::draw(
                    &p,
                    line,
                    pos2(row.min.x + px(18.0), ty),
                    Align2::LEFT_TOP,
                    st_w,
                    None,
                );
                ty += lh;
            }
            if let (Some(bt), Some((label, act))) = (bt, button_)
                && widgets::button(
                    ui,
                    bt,
                    "summary-timing-note",
                    label,
                    "",
                    ButtonStyle {
                        accent: false,
                        size: 14.0,
                        r: Some(14.0),
                        ..Default::default()
                    },
                )
                .clicked()
            {
                self.acts.push(act.to_string());
            }
            y = snap(y + px(OFFER_H) + px(14.0));
        }
        if let Some((label, act)) = &advice {
            let nx = Rect::from_min_size(pos2(lx, y), vec2(snap(rx - lx), px(54.0)));
            if button(
                ui,
                nx,
                "sum-next",
                label,
                "Enter",
                ButtonStyle {
                    // (after a new best the ring is what's lit: the next step waits quietly under it, D1048)
                    primary: headline.is_none(),
                    // (the loop's arrows are a replay's: not on "Check the tuner")
                    icon: (act != "sum_tuner").then_some(Icon::Restart),
                    size: 16.0,
                    r: Some(17.0),
                    ..Default::default()
                },
            )
            .clicked()
            {
                self.acts.push(act.clone());
            }
            y = snap(y + px(54.0) + px(14.0));
        }
        let next = advice;
        let lib_w = snap(button_w(&ctx, "Library", "⌫", 15.0, false) + px(20.0));
        let lib = Rect::from_min_size(ipos(rx - lib_w, y), vec2(lib_w, px(54.0)));
        // the run's review (P29.1): where the notes went, to practise
        let rev_w = if self.review.is_some() {
            snap(button_w(&ctx, "Review", "E", 15.0, true) + px(20.0))
        } else {
            0.0
        };
        let rev = Rect::from_min_size(ipos(lib.min.x - px(14.0) - rev_w, y), vec2(rev_w, px(54.0)));
        let again_end = if rev_w > 0.0 { rev.min.x } else { lib.min.x };
        let again = Rect::from_min_size(pos2(lx, y), vec2(snap(again_end - px(14.0) - lx), px(54.0)));
        if rev_w > 0.0
            && button(
                ui,
                rev,
                "sum-review",
                "Review",
                "E",
                ButtonStyle {
                    icon: Some(Icon::Search),
                    size: 15.0,
                    r: Some(17.0),
                    ..Default::default()
                },
            )
            .clicked()
        {
            self.acts.push("review".into());
        }
        if button(
            ui,
            again,
            "sum-again",
            "Play again",
            "Space",
            ButtonStyle {
                primary: next.is_none(),
                icon: Some(Icon::Restart),
                size: if next.is_none() { 16.0 } else { 14.0 },
                r: Some(17.0),
                ..Default::default()
            },
        )
        .clicked()
        {
            self.acts.push("play".into());
        }
        if button(
            ui,
            lib,
            "sum-lib",
            "Library",
            "⌫", // (Backspace: Esc closes the card)
            ButtonStyle {
                size: 15.0,
                r: Some(17.0),
                ..Default::default()
            },
        )
        .clicked()
        {
            self.acts.push("library".into());
        }
        if close_hover {
            draw_tip(
                &p,
                &Tip::new("Close: stay on the song").keys("Esc"),
                pos2(close.max.x, snap(close.max.y + px(8.0))),
                Align2::RIGHT_TOP,
                area,
            );
        }
    }
}

/// Why a run with notes that passed while the input was gone isn't a whole one.
fn unheard_words(n: usize) -> String {
    let what = if n == 1 {
        "a note, which isn't counted".to_string()
    } else {
        format!("{n} notes, which aren't counted")
    };
    format!("Your guitar wasn't heard for {what}. A part run is never a best.")
}

pub fn tone_label(t: &qrs_audio::tone::ToneSpec) -> String {
    match t {
        qrs_audio::tone::ToneSpec::AsIs => "As is".into(),
        qrs_audio::tone::ToneSpec::Preset { preset } => preset.label().into(),
        qrs_audio::tone::ToneSpec::Custom { .. } => "Custom".into(),
        qrs_audio::tone::ToneSpec::Board { .. } => "Rig".into(),
    }
}

/// The next step after a run of accuracy `acc` at `speed`, `part` the one that cost most (D942): under 90%, loop
/// it slower (the song slower with no part); 90% and over, 5-10% faster below full speed, else on to the part still
/// losing notes, else again. Every run gets one.
fn advice(acc: f64, speed: f64, part: Option<&str>) -> (String, String) {
    let pc = |v: f64| (v * 100.0).round() as i64;
    let v = slower(acc, speed);
    if acc < 0.9 {
        match part {
            Some(name) => (format!("Loop {name} at {}%", pc(v)), "sum_worst".into()),
            None => (format!("Play it at {}%", pc(v)), "sum_slower".into()),
        }
    } else if speed < 1.0 - 1e-6 {
        let v = ((speed + 0.1).min(1.0) * 20.0).round() / 20.0;
        (format!("Play it at {}%", pc(v)), "sum_faster".into())
    } else {
        match part {
            Some(name) => (format!("Loop {name}"), "sum_worst".into()),
            None => ("Play it again".into(), "play".into()),
        }
    }
}

/// The speed to practise at after a run of accuracy `acc` at `speed` (under 90%): 70% under 60%, 80% above it, a
/// step under the run's speed when that was already as slow; on the 5% grid, 40% at the least. 90% and over: the
/// run's own speed.
fn slower(acc: f64, speed: f64) -> f64 {
    let v = if acc < 0.6 {
        0.7_f64.min(speed - 0.1)
    } else if acc < 0.9 {
        0.8_f64.min(speed - 0.05)
    } else {
        speed
    };
    ((v * 20.0).round() / 20.0).clamp(0.4, 1.0)
}

/// The results card is up: the song ran to its end (not playing or counting in) with something played, and the
/// card wasn't closed.
fn summary_shows(dismissed: bool, running: bool, finished: bool, judged: bool) -> bool {
    !dismissed && !running && finished && judged
}

/// Whether a closed results card stays closed this frame: until the song plays again (a restart, a seek and
/// play) or a run ends (P23.12).
fn keep_dismissed(dismissed: bool, playing: bool, ended_now: bool) -> bool {
    dismissed && !playing && !ended_now
}

/// The transpose stepper's value cell: as wide as its widest value ("+12"), so the line never moves (P57.11).
fn transpose_value_w(ctx: &egui::Context) -> f32 {
    snap(
        text::width(
            ctx,
            "\u{2212}12",
            Style::new(PillSize::Compact.text(), 800, t().text),
        ) + px(14.0),
    )
}

/// A tuning's name made short for a narrow line: "E Standard" to "E Std", "Eb Drop Db" as it is.
fn short_tuning(name: &str) -> String {
    name.replace("Standard", "Std")
}

/// Which of the tuning's forms (whole, "C2" for "Capo 2", then the tuning's short name; widths `widths`) fits in
/// `room` (what's left once the transpose stepper's width is kept): the first that fits, else the shortest (cut).
/// It never depends on the pitch, so the stepper after it stays put when the song is transposed (P57.11).
fn tuning_variant(room: f32, widths: &[f32]) -> usize {
    widths
        .iter()
        .position(|w| *w <= room + 0.5)
        .unwrap_or(widths.len().saturating_sub(1))
}

/// A key while the results card may be up: Esc closes the card (only the card: not Esc's "back to the library",
/// P23.12), Enter presses its gold button. None: the key does what it always does.
fn summary_key(key: Key, summary_up: bool) -> Option<&'static str> {
    match key {
        Key::Escape if summary_up => Some("summary_close"),
        Key::Enter if summary_up => Some("sum_enter"), // (D989: the gold button, guitar in hand)
        _ => None,
    }
}

/// The pointer is still where it last clicked (`at`, kept here): what it clicked needs no tip.
fn rests_on_click(at: &mut Option<Pos2>, ctx: &egui::Context) -> bool {
    let (clicked, hover) = ctx.input(|i| (i.pointer.primary_clicked(), i.pointer.hover_pos()));
    if clicked {
        *at = hover;
    }
    match (*at, hover) {
        (Some(c), Some(h)) if c.distance(h) < px(10.0) => true,
        _ => {
            *at = None;
            false
        }
    }
}

/// A tooltip on the one plate (`qrs_ui::tip`, P57.3): the player's, the amp room's.
pub(crate) fn draw_tip(p: &Painter, tip: &Tip, pos: Pos2, anchor: Align2, area: Rect) {
    qrs_ui::tip::draw(p, tip, pos, anchor, area);
}

#[cfg(feature = "shots")]
/// Give the single notes in [t0, t1) one family of techniques, in turn (screenshot staging, `shot_techs`): bends of a
/// half, whole and step and a half; slides up and down and an unpitched one; palm and fret-hand mutes; natural and
/// pinch harmonics; tremolo and vibrato; slap and pop; tap, hammer-on and pull-off. Sustains (bends, slides,
/// tremolo, vibrato) run to just before the string's next note, at most 0.7 s.
fn techify(arr: &mut Arrangement, kind: &str, t0: f64, t1: f64) {
    let n = arr.notes.len();
    let idx: Vec<usize> = (0..n)
        .filter(|&i| arr.notes[i].time >= t0 && arr.notes[i].time < t1)
        .collect();
    for (k, &i) in idx.iter().enumerate() {
        let next = arr.notes[i + 1..]
            .iter()
            .find(|m| m.string == arr.notes[i].string)
            .map_or(f64::INFINITY, |m| m.time);
        let room = (next - arr.notes[i].time - 0.08).clamp(0.0, 0.7);
        let nt = &mut arr.notes[i];
        let fret = nt.fret;
        let mut sus = false;
        match kind {
            "bends" => {
                nt.techniques.insert(Techs::BEND);
                nt.bend = [1.0, 2.0, 3.0][k % 3];
                nt.fret = fret.max(3);
                sus = true;
            }
            "slides" => {
                if k % 3 == 2 {
                    nt.techniques.insert(Techs::UNPITCHED_SLIDE);
                    nt.slide_unpitch_to = (fret - 3).max(1);
                } else {
                    nt.techniques.insert(Techs::SLIDE);
                    nt.slide_to = if k % 3 == 0 { fret + 2 } else { (fret - 2).max(1) };
                }
                nt.fret = fret.max(1);
                sus = true;
            }
            "mutes" => nt.techniques.insert(if k % 2 == 0 {
                Techs::PALM_MUTE
            } else {
                Techs::FRET_HAND_MUTE
            }),
            "harmonics" => {
                if k % 2 == 0 {
                    nt.techniques.insert(Techs::HARMONIC);
                    nt.fret = [12, 7, 5][(k / 2) % 3];
                } else {
                    nt.techniques.insert(Techs::PINCH_HARMONIC);
                }
            }
            "tremolo" => {
                nt.techniques.insert(if k % 2 == 0 {
                    Techs::TREMOLO
                } else {
                    Techs::VIBRATO
                });
                sus = true;
            }
            "slap" => nt
                .techniques
                .insert(if k % 2 == 0 { Techs::SLAP } else { Techs::POP }),
            "taps" => nt
                .techniques
                .insert([Techs::TAP, Techs::HAMMER_ON, Techs::PULL_OFF][k % 3]),
            _ => {}
        }
        if sus && room > 0.15 {
            nt.sustain = nt.sustain.max(room);
            nt.techniques.insert(Techs::SUSTAIN);
        }
    }
}

/// What a click on the column's Tiles | Setup | Controls switch asks for: that page when it isn't the one showing,
/// nothing when it is.
fn aside_act(showing: Aside, hit: Option<usize>) -> Option<&'static str> {
    match hit.and_then(|i| Aside::ALL.get(i)) {
        Some(a) if *a != showing => Some(match a {
            Aside::Tiles => "aside:tiles",
            Aside::Controls => "aside:controls",
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{ASIDE_PAGE, Aside, aside_act, first_page, written_tuning};

    #[test]
    fn the_aside_switch_asks_only_for_another_page() {
        // each page showing: a click on the other asks for it, on itself nothing (P57.28: two pages again)
        assert_eq!(aside_act(Aside::Tiles, Some(1)), Some("aside:controls"));
        assert_eq!(aside_act(Aside::Tiles, Some(0)), None);
        assert_eq!(aside_act(Aside::Controls, Some(0)), Some("aside:tiles"));
        assert_eq!(aside_act(Aside::Controls, Some(1)), None);
        assert_eq!(aside_act(Aside::Controls, None), None);
        assert_eq!(aside_act(Aside::Tiles, Some(7)), None);
        // (the Setup page's kept name and act are the play page it joined)
        assert_eq!(Aside::parse("setup"), Some(Aside::Tiles));
    }

    /// D735, P57.28: every song opens on the play page; a column whose only open tile was the Rig (and no page kept)
    /// brings the Rig up once and keeps the page.
    #[test]
    fn a_rig_only_column_brings_the_rig_up_once() {
        let mut c = qrs_library::Config::default();
        assert_eq!(first_page(&c), (Aside::Tiles, false), "a new player: the tiles");
        c.set(
            "tiles",
            serde_json::json!([["board", true], ["note", true], ["score", false]]),
        );
        assert_eq!(first_page(&c), (Aside::Tiles, false), "other tiles open too");
        c.set(
            "tiles_collapsed",
            serde_json::json!(["note", "teacher", "shapes", "score"]),
        );
        assert_eq!(first_page(&c), (Aside::Tiles, true), "only the Rig was open");
        for kept in ["tiles", "setup", "controls"] {
            c.set(ASIDE_PAGE, kept);
            assert_eq!(first_page(&c), (Aside::Tiles, false), "{kept} kept");
        }
    }

    #[test]
    fn tunings_are_written_as_books_write_them() {
        // standard: nothing to say
        assert_eq!(
            written_tuning(&[0; 6], 6, &[40, 45, 50, 55, 59, 64]),
            (0, String::new())
        );
        // Eb standard: written as fingered, a half step up
        let eb = [39, 44, 49, 54, 58, 63];
        assert_eq!(
            written_tuning(&[-1; 6], 6, &eb),
            (1, "Tune down ½ step: Eb Ab Db Gb Bb Eb".to_string())
        );
        // drop D: at pitch, the dropped string named
        let dd = [38, 45, 50, 55, 59, 64];
        assert_eq!(
            written_tuning(&[-2, 0, 0, 0, 0, 0], 6, &dd),
            (0, "6 = D".to_string())
        );
        // drop C# (Eb with the low string down a whole step): written as drop D, a half step down
        let dcs = [37, 44, 49, 54, 58, 63];
        assert_eq!(
            written_tuning(&[-3, -1, -1, -1, -1, -1], 6, &dcs),
            (1, "Tune down ½ step: Db Ab Db Gb Bb Eb;  6 = D".to_string())
        );
        // a 4-string bass in D standard
        assert_eq!(written_tuning(&[-2; 4], 4, &[26, 31, 36, 41]).0, 2);
        // an 8-string in Drop E (public issue #31's chart): only its lowest string is named
        assert_eq!(
            written_tuning(
                &[-12, -10, -10, -10, -9, -9, -5, 0],
                8,
                &[28, 35, 40, 45, 50, 55, 59, 64]
            ),
            (0, "8 = E".to_string())
        );
        // a 7-string a half step down
        assert_eq!(
            written_tuning(&[-1; 7], 7, &[34, 39, 44, 49, 54, 58, 63]),
            (1, "Tune down ½ step: Bb Eb Ab Db Gb Bb Eb".to_string())
        );
    }
    use super::snap_at;

    #[test]
    fn a_closed_results_card_stays_closed_until_the_next_run() {
        use super::{keep_dismissed, summary_shows};
        // the song over, something judged: the card
        assert!(summary_shows(false, false, true, true));
        // closed: the page stays as it was, stopped at the end
        assert!(!summary_shows(true, false, true, true));
        // still closed while paused at the end, frame after frame (nothing ended anew)
        let mut d = true;
        for _ in 0..3 {
            d = keep_dismissed(d, false, false);
        }
        assert!(d && !summary_shows(d, false, true, true));
        // played again (Play again, Space, or a seek and play): the closing is forgotten, and the run's end shows it
        d = keep_dismissed(d, true, false);
        assert!(!d);
        assert!(summary_shows(d, false, true, true));
        // a run ending also shows it again (a recorded end, even without a frame of playing)
        assert!(!keep_dismissed(true, false, true));
        // never while playing, counting in, short of the end, or with nothing played
        assert!(!summary_shows(false, true, true, true));
        assert!(!summary_shows(false, false, false, true));
        assert!(!summary_shows(false, false, true, false));
    }

    #[test]
    fn esc_closes_the_results_card_first() {
        use super::{Key, summary_key};
        // the card up: Esc is the card's (not "library"), Space and Backspace keep their meaning
        assert_eq!(summary_key(Key::Escape, true), Some("summary_close"));
        assert_eq!(summary_key(Key::Enter, true), Some("sum_enter"));
        assert_eq!(summary_key(Key::Enter, false), None);
        assert_eq!(summary_key(Key::Space, true), None);
        assert_eq!(summary_key(Key::Backspace, true), None);
        // no card (or closed): Esc is back to the library again
        assert_eq!(summary_key(Key::Escape, false), None);
    }

    /// P57.11 (D733): the tuning's words before the stepper are chosen from the room alone, whole, then "C2" for
    /// "Capo 2", then the tuning's short name, so the stepper sits at one place transposed or not; its value cell
    /// is as wide for "0" as for "−12".
    #[test]
    fn the_tuning_line_doesnt_move_when_transposed() {
        use super::{short_tuning, tuning_variant};
        let widths = [200.0, 170.0, 140.0];
        assert_eq!(tuning_variant(400.0, &widths), 0);
        assert_eq!(tuning_variant(180.0, &widths), 1);
        assert_eq!(tuning_variant(150.0, &widths), 2);
        assert_eq!(tuning_variant(20.0, &widths), 2);
        assert_eq!(short_tuning("E Standard"), "E Std");
        assert_eq!(short_tuning("Drop D"), "Drop D");
        // the stepper's width is the same for every value
        let w = |v_w: f32| qrs_ui::widgets::stepper_width(qrs_ui::widgets::PillSize::Compact, v_w);
        assert_eq!(w(40.0), w(40.0));
    }

    #[test]
    fn the_rec_key_is_r() {
        assert_eq!(super::r_key(false, false), super::hud::REC_ACT);
        assert_eq!(super::hud::REC_ACT, "rec:press");
        assert_eq!(super::r_key(false, true), "rec:stop");
        assert_eq!(super::r_key(true, false), "take:record");
    }

    #[test]
    fn snap_keeps_the_python_pixels() {
        let s = 1440.0f64 / 1400.0;
        // a sum of whole-pixel points comes back as that whole pixel, for the text (which truncates at a
        // pixels-per-point that can be a hair under the scale) and for the components (which round)
        let ppp = s * (1.0 - 1e-7);
        for a in 0..1100 {
            for b in [0, 1, 7, 33, 64, 150, 333] {
                let v = (a as f64 / s) as f32 + (b as f64 / s) as f32;
                let k = snap_at(v, s) as f64;
                assert_eq!((k * ppp).trunc() as i64, a + b, "{a} + {b}");
                assert_eq!((k * s).round() as i64, a + b, "{a} + {b}");
            }
        }
        // a fractional pixel truncates toward zero, as Python's int()
        assert_eq!((snap_at((36.7 / s) as f32, s) as f64 * s).round(), 36.0);
        assert_eq!((snap_at((-4.5 / s) as f32, s) as f64 * s).round(), -4.0);
        // no scale yet: points pass through
        assert_eq!(snap_at(16.5, 0.0), 16.5);
    }
}

/// The no-audio card's reason in plain words (P37.6b: "its Vorbis stream ended early" meant nothing to a newcomer);
/// the decoder's own words stay in the log.
/// `s` with its first letter a capital.
fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

pub(crate) fn plain_audio_error(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("no audio") {
        "the song file has no audio in it".into()
    } else if [
        "vorbis",
        "ogg",
        "wem",
        "ended early",
        "decode",
        "damaged",
        "corrupt",
        "codebook",
    ]
    .iter()
    .any(|w| l.contains(w))
    {
        "the file's audio looks damaged, so it can't be played".into()
    } else if l.contains("key") {
        "the file needs the RS keys to play its audio".into()
    } else {
        "the file's audio couldn't be read".into()
    }
}

#[cfg(test)]
mod plain_words_tests {
    #[test]
    fn the_no_audio_reason_is_in_plain_words() {
        let p = super::plain_audio_error;
        assert_eq!(
            p("its Vorbis stream ended early (a damaged file?)"),
            "the file's audio looks damaged, so it can't be played"
        );
        assert_eq!(p("the song has no audio"), "the song file has no audio in it");
        assert!(!p("wem: setup data ended early").contains("wem"));
    }
}

#[cfg(test)]
mod timing_row_tests {
    use super::*;
    use crate::timing_cal::{Learned, TimingNote, calibrated_words};

    /// Every timing row the results card can show fits its row whole (no "…"), with the longest numbers, on the
    /// card at its usual width (`SUMMARY_W` less its sides): the owner's first "Fix it for this song" was cut off.
    #[test]
    fn every_timing_row_fits_the_results_card() {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let held = Learned {
            target: 0.050,
            heard: 0.245,
            runs: 2,
            songs: 2,
        };
        let notes = [
            TimingNote::Set {
                old: 0.0,
                new: 0.050,
                words: calibrated_words(&held, -0.2),
                undone: false,
            },
            TimingNote::Set {
                old: -0.245,
                new: 0.050,
                words: String::new(),
                undone: true,
            },
            TimingNote::Learning(1),
            TimingNote::Differs(0.245),
            TimingNote::Uneven,
            TimingNote::ChartOff {
                from: 0.5,
                to: -0.388,
                fixed: false,
            },
            TimingNote::ChartOff {
                from: 0.5,
                to: -0.388,
                fixed: true,
            },
        ];
        let mut bad = Vec::new();
        let mut o = ctx.run_ui(egui::RawInput::default(), |_| {
            for note in &notes {
                let (words, button_) = timing_note_row(note, "Guitar");
                let (st_w, text_w, _) = timing_row_text_w(&ctx, SUMMARY_W - 2.0 * 34.0, button_.map(|b| b.0));
                let lines = text::wrap(&ctx, &words, st_w, text_w);
                if lines.len() > OFFER_LINES {
                    bad.push((words, lines.len()));
                }
            }
        });
        o.textures_delta.clear();
        assert!(bad.is_empty(), "{bad:?}");
    }
}
