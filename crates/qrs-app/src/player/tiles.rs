//! The tiles in the console (port of the tile half of rsplay/app.py `PlayerView`): Note & chord (with a piano or
//! the guitar neck, and a chord diagram), Teacher (new in quickRS, P54.28: `teacher.rs`), Shapes and Score,
//! each a screen sunk into the console: the things you read while playing. The Tuner and the Rig, things you set up,
//! are on the Setup page since P57.16 (D735, `setup_page.rs`); the tuner's tile is still drawn here. They're
//! ordered in Settings > Display or by dragging their top edge; none can be deleted (P35.2): beside
//! its grab bar, a key that folds it to a slim strip (a click on the strip opens it again).
//! Every layout number is the Python app's, in its whole pixels (`qrs_ui::units`).

use eframe::egui;
use egui::{Align2, Color32, CursorIcon, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use qrs_formats::Techs;
use qrs_formats::model::{BASS_OPEN_MIDI, HandShape};
use qrs_ui::anim;
use qrs_ui::icons::{self, Icon};
use qrs_ui::keys::{CapOn, keycap};
use qrs_ui::paint::{self, Fill};
use qrs_ui::raster::mix;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::{STRING_PALETTE, string_color, string_colors_on, string_highlight, string_slot, t};
use qrs_ui::tip::{Tip, TipExt};
use qrs_ui::units::{pixels, px, pxr, scale, to_px};
use qrs_ui::widgets::{self, PillSize, Segmented, interact};
use qrs_ui::{knobs, molten};
use serde_json::{Value, json};

use super::highway::lyric_ink::LyricInk;
use super::tab::lyrics;
use super::{PlayerView, TileDrag};
use crate::state::AppState;
use qrs_library::Config;

/// The play cards in their first order. The setting-up cards (Tuner, Input, Rig, Output: `setup_page::SECTIONS`)
/// follow them; since P60.1 all nine are in one order (`tile_order`, saved in `tiles`) and each moves by its top edge.
pub const TILES: &[(&str, &str)] = &[
    ("note", "Note & chord"),
    ("teacher", "Teacher"),
    (super::shapes_tile::KEY, "Shapes"),
    ("score", "Score"),
];
const TILE_GAP: f32 = 12.0;
/// The open Score card's height before it's first drawn (with no practice line under it): its whole body, always,
/// since P60.1 (D862; it was one line that grew while the pointer was on it, P57.19/P57.28).
const SCORE_H: f32 = 14.0 + 96.0 + 10.0 + 30.0 + 14.0;

/// The top right of every tile, kept free (it held the close key until P35.2; the tiles' layouts keep the slot).
pub const CLOSE_SLOT: f32 = 40.0;
/// (an 8-string's; a 7-string and a six-string have its top strings)
const STD_GUITAR: [&str; 8] = ["F#", "B", "E", "A", "D", "G", "B", "e"];
const STD_BASS: [&str; 6] = ["E", "A", "D", "G", "B", "C"];
const TECH_TAGS: [(Techs, &str); 11] = [
    (Techs::HAMMER_ON, "H"),
    (Techs::PULL_OFF, "P"),
    (Techs::TAP, "T"),
    (Techs::PALM_MUTE, "PM"),
    (Techs::HARMONIC, "Harm"),
    (Techs::PINCH_HARMONIC, "PH"),
    (Techs::VIBRATO, "~"),
    (Techs::TREMOLO, "tr"),
    (Techs::SLAP, "S"),
    (Techs::POP, "Pop"),
    (Techs::ACCENT, ">"),
];
const INLAY_FRETS: [(i32, i32); 10] = [
    (3, 1),
    (5, 1),
    (7, 1),
    (9, 1),
    (12, 2),
    (15, 1),
    (17, 1),
    (19, 1),
    (21, 1),
    (24, 2),
];

// -- the Python app's whole pixels ----------------------------------------------------------------------------------

/// The Python app's `int(v)` of a pixel position or length (`v` in points), as `units::snap`, except that a value
/// within f32 rounding of a whole pixel stays on it: a whole pixel kept as f32 points can come back up to ~1e-4 px
/// under it near x = 1000, more than snap's 1e-6 px allowance.
pub(super) fn whole(v: f32) -> f32 {
    if scale() <= 0.0 {
        return v;
    }
    let x = to_px(v);
    let r = x.round();
    pixels(if (x - r).abs() < 1e-3 { r } else { x.trunc() } as f32)
}

/// A whole-pixel length or position (points) as the Python app's int, in its pixels.
fn ipx(v: f32) -> f64 {
    to_px(v).round()
}

/// `a // 2` of a whole-pixel length `a` (points).
pub(super) fn half(a: f32) -> f32 {
    pixels((ipx(a) / 2.0).floor() as f32)
}

/// A pygame Rect's centre: `(r.x + r.w // 2, r.y + r.h // 2)`.
fn center(r: Rect) -> Pos2 {
    pos2(r.min.x + half(r.width()), r.min.y + half(r.height()))
}

/// A position as the Python app's whole pixel (`int` of each coordinate).
fn on_px(p: Pos2) -> Pos2 {
    pos2(whole(p.x), whole(p.y))
}

/// A text anchor as `blit_text` takes it (`int` of each coordinate), set in the middle of that pixel: text
/// placement truncates the anchor's pixels at egui's pixels_per_point, which can be a hair under the app's scale
/// (1.0285713673 against 1.0285714286 at 1440 x 900 on a 125% display), so a whole pixel would land one pixel off.
pub(super) fn at(p: Pos2) -> Pos2 {
    let mid = pixels(0.5);
    pos2(whole(p.x) + mid, whole(p.y) + mid)
}

/// `blit_text`: a line of text with its `anchor` point at `pos`.
pub(super) fn txt(
    p: &Painter,
    s: &str,
    pos: Pos2,
    size: f32,
    color: Color32,
    weight: u16,
    anchor: Align2,
    max_w: Option<f32>,
) -> Rect {
    crate::library::txt(p, s, at(pos), size, color, weight, anchor, max_w)
}

/// `caps`: a small-caps title in the caption colour.
pub(super) fn caps(p: &Painter, s: &str, pos: Pos2, size: f32, anchor: Align2, max_w: Option<f32>) -> Rect {
    text::caps(p, s, at(pos), size, t().caption, anchor, max_w)
}

/// `caps` in a colour.
pub(super) fn caps_in(
    p: &Painter,
    s: &str,
    pos: Pos2,
    size: f32,
    color: Color32,
    anchor: Align2,
    max_w: Option<f32>,
) -> Rect {
    text::caps(p, s, at(pos), size, color, anchor, max_w)
}

/// The font's ascent (points) as pygame's `get_ascent`: ceil(1.066 em) at the font's whole-pixel size.
fn ascent(ctx: &egui::Context, size: f32) -> f32 {
    let ppp = ctx.pixels_per_point();
    let em = (text::quantize(size, ppp) as f64 * ppp as f64).round();
    pixels((em * 2132.0 / 2000.0 - 1e-9).ceil() as f32)
}

/// `pygame.draw.line` upright, on whole pixels: the column at `x` from y0 to y1, both ends in, `w` pixels thick.
fn vline(p: &Painter, x: f32, y0: f32, y1: f32, w: f64, color: Color32) {
    let x0 = pixels((ipx(x) - ((w - 1.0) / 2.0).floor()) as f32);
    let r = Rect::from_min_max(pos2(x0, y0), pos2(x0 + pixels(w as f32), y1 + pixels(1.0)));
    p.rect_filled(r, 0.0, color);
}

/// A pygame line width (`max(1, int(n * s))` and the like) as a whole number of pixels.
fn line_px(n: f32, least: f64) -> f64 {
    ipx(px(n)).max(least)
}

fn static_key(k: &str) -> Option<&'static str> {
    TILES
        .iter()
        .chain(super::setup_page::SECTIONS)
        .map(|t| t.0)
        .find(|x| *x == k)
}

/// Whether a card is one of the setting-up ones (Tuner, Input, Rig, Output): folded in `setup_folded`, not by its
/// bit in "tiles" (P60.1).
pub fn is_setup_card(k: &str) -> bool {
    super::setup_page::SECTIONS.iter().any(|t| t.0 == k)
}

/// Every card on the Live page in its first order: the play cards, then the setting-up ones (P60.1, D860).
pub fn all_cards() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    TILES.iter().chain(super::setup_page::SECTIONS)
}

/// The Live page's cards in order (all of them since P60.1: the setting-up cards move too), with their saved bit
/// ("tiles", the Python app's shape `[key, on]`); cards added in later versions go in their default place. Off means
/// folded for a play card (`tile_collapsed`); a setting-up card's bit is only kept (its fold is `setup_folded`).
/// Without the ones switched off in Settings › Experimental (the Teacher, D1097).
pub fn tile_order(st: &AppState) -> Vec<(&'static str, bool)> {
    let mut order = order_in(&st.config);
    order.retain(|o| in_use(&st.config, o.0));
    order
}

fn in_use(cfg: &Config, key: &str) -> bool {
    key != "teacher" || crate::experimental::teacher(cfg)
}

fn order_in(cfg: &Config) -> Vec<(&'static str, bool)> {
    let mut order: Vec<(&'static str, bool)> = Vec::new();
    let saved_order = matches!(cfg.get("tiles"), Some(Value::Array(_)));
    let saved: Vec<(&str, bool)> = match cfg.get("tiles") {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|i| Some((i.get(0)?.as_str()?, i.get(1)?.as_bool()?)))
            .collect(),
        _ => Vec::new(),
    };
    // (a list arranged since P60.1 names the Input or the Output, never tiles before; in an older one the Rig's and
    // the Tuner's entries are left from when they were tiles (P57.16): the setting-up cards go after the play ones
    // in their first order, D861)
    let live = saved.iter().any(|(k, _)| matches!(*k, "input" | "output"));
    for (k, on) in &saved {
        if let Some(k) = static_key(k)
            && (live || !is_setup_card(k))
            && !order.iter().any(|o| o.0 == k)
        {
            order.push((k, *on));
        }
    }
    let defaults: Vec<&'static str> = all_cards().map(|t| t.0).collect();
    for (i, k) in defaults.iter().enumerate() {
        if order.iter().any(|o| o.0 == *k) {
            continue;
        }
        if is_setup_card(k) {
            // (its old bit kept for an older build reading the list; it doesn't fold the card)
            let bit = saved.iter().find(|s| s.0 == *k).is_none_or(|s| s.1);
            if !live {
                order.push((k, bit));
                continue;
            }
        }
        let pos = defaults[..i]
            .iter()
            .rev()
            .find_map(|prev| order.iter().position(|o| o.0 == *prev).map(|p| p + 1))
            .unwrap_or(0);
        // (a tile new since the column was arranged comes folded, a strip in its place: P54.30, D490; any tile but
        // the ones that came open before P54.39c, D601)
        let on = is_setup_card(k) || !(saved_order && !OPEN_WHEN_NEW.contains(k));
        order.insert(pos, (k, on));
    }
    order
}

/// Whether a saved "tiles" value is the first one: every card in its first place, no play card saved off (Settings'
/// reset, which lists what's changed).
pub fn tiles_are_default(v: &Value) -> bool {
    let mut cfg = Config::default();
    cfg.set("tiles", v.clone());
    let order = order_in(&cfg);
    let saved_off = v.as_array().is_some_and(|a| {
        a.iter().any(|i| {
            i.get(0)
                .and_then(Value::as_str)
                .is_some_and(|k| TILES.iter().any(|t| t.0 == k))
                && i.get(1).and_then(Value::as_bool) == Some(false)
        })
    });
    order.iter().map(|o| o.0).eq(all_cards().map(|t| t.0)) && !saved_off
}

/// Whether the saved column had the Rig open and every play tile folded (the owner's column before P57.16, D735): the
/// Rig was what the column was for, so the first song after opens on Setup.
pub fn rig_was_the_open_tile(cfg: &Config) -> bool {
    let named = |list: &str, on: Option<bool>| {
        matches!(cfg.get(list), Some(Value::Array(a)) if a.iter().any(|i| match on {
            Some(on) => i.get(0).and_then(Value::as_str) == Some("board") && i.get(1).and_then(Value::as_bool) == Some(on),
            None => i.as_str() == Some("board"),
        }))
    };
    named("tiles", Some(true))
        && !named("tiles_collapsed", None)
        && TILES.iter().all(|t| collapsed_in(cfg, t.0))
}

/// Tiles that come in open even in a column arranged before they existed: the ones that did so before P54.39c
/// (kept, so no one's column changes). Every tile added from now on comes folded in an arranged column by itself
/// (D601; it was a list of the folded ones, D490, which each new tile had to remember to join).
const OPEN_WHEN_NEW: &[&str] = &["note", "teacher", "score"];

fn bit_in(cfg: &Config, key: &str) -> bool {
    order_in(cfg).iter().any(|(k, on)| *k == key && *on)
}

pub fn set_tiles(st: &mut AppState, order: &[(&'static str, bool)]) {
    set_order_in(&mut st.config, order);
}

fn set_order_in(cfg: &mut Config, order: &[(&'static str, bool)]) {
    // (entries for keys this build doesn't know (a newer one's card) stay at the end as they were saved: the Python
    // app's shape, and the other build still finds them; the setting-up cards are in the order since P60.1)
    let gone: Vec<Value> = match cfg.get("tiles") {
        Some(Value::Array(saved)) => saved
            .iter()
            .filter(|i| {
                i.get(0)
                    .and_then(Value::as_str)
                    .is_some_and(|k| static_key(k).is_none())
            })
            .cloned()
            .collect(),
        _ => Vec::new(),
    };
    // (a card that's switched off keeps its place, after the card it followed)
    let old = order_in(cfg);
    let mut order = order.to_vec();
    for (i, o) in old.iter().enumerate() {
        if order.iter().all(|x| x.0 != o.0) {
            let at = old[..i]
                .iter()
                .rev()
                .find_map(|b| order.iter().position(|x| x.0 == b.0))
                .map_or(0, |p| p + 1);
            order.insert(at, *o);
        }
    }
    let mut items: Vec<Value> = order.iter().map(|(k, on)| json!([k, on])).collect();
    items.extend(gone);
    cfg.set("tiles", Value::Array(items));
}

/// `tile:<k>` folds a tile or opens it (a device's tile: on or off); `tileup:` / `tiledown:` move it.
pub fn tile_action(st: &mut AppState, name: &str) {
    action_in(&mut st.config, name);
}

fn action_in(cfg: &mut Config, name: &str) {
    let mut order = order_in(cfg);
    order.retain(|o| in_use(cfg, o.0));
    let Some((verb, key)) = name.split_once(':') else {
        return;
    };
    let Some(i) = order.iter().position(|o| o.0 == key) else {
        return;
    };
    match verb {
        "tile" => {
            let folded = collapsed_in(cfg, key);
            set_collapsed_in(cfg, key, !folded);
            return;
        }
        "tileup" if i > 0 => order.swap(i - 1, i),
        "tiledown" if i + 1 < order.len() => order.swap(i, i + 1),
        _ => {}
    }
    set_order_in(cfg, &order);
}

/// Tiles folded to a slim strip (owner request, 2026-10-26): still in the column, their name showing, a click opens
/// them again. Kept apart from "tiles" so that list keeps the Python app's shape. A tile hidden in an older version
/// (off in "tiles") reads as folded, so it's never lost (P35.2).
pub fn tile_collapsed(st: &AppState, key: &str) -> bool {
    collapsed_in(&st.config, key)
}

/// The play cards folded at first: the Score's the one open (D1116).
pub const FOLDED_AT_FIRST: &[&str] = &["note", super::shapes_tile::KEY];

/// The play cards folded (config `tiles_collapsed`).
fn collapsed_keys(cfg: &Config) -> Vec<String> {
    match cfg.get("tiles_collapsed") {
        Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        _ => FOLDED_AT_FIRST.iter().map(|k| k.to_string()).collect(),
    }
}

fn collapsed_in(cfg: &Config, key: &str) -> bool {
    if is_setup_card(key) {
        return super::setup_page::folded(cfg, key);
    }
    collapsed_keys(cfg).iter().any(|k| k == key) || !bit_in(cfg, key)
}

pub fn set_tile_collapsed(st: &mut AppState, key: &str, on: bool) {
    set_collapsed_in(&mut st.config, key, on);
}

fn set_collapsed_in(cfg: &mut Config, key: &str, on: bool) {
    if is_setup_card(key) {
        super::setup_page::set_folded(cfg, key, on);
        return;
    }
    let mut keys = collapsed_keys(cfg);
    keys.retain(|k| k != key);
    if on {
        keys.push(key.to_string());
    } else if !bit_in(cfg, key) {
        // opened: an old "off" goes too
        let order: Vec<(&'static str, bool)> = order_in(cfg)
            .into_iter()
            .map(|(k, b)| (k, b || k == key))
            .collect();
        set_order_in(cfg, &order);
    }
    cfg.set("tiles_collapsed", json!(keys));
}

/// Whether a tile shows open in the column (in it, and not folded to a strip).
pub fn tile_open(st: &AppState, key: &str) -> bool {
    !collapsed_in(&st.config, key)
}
/// A folded tile's height.
const STRIP_H: f32 = 34.0;

/// A tile's name, or a Setup section's (their folded strips are drawn alike).
pub fn tile_label(key: &str) -> &'static str {
    TILES
        .iter()
        .chain(super::setup_page::SECTIONS)
        .find(|t| t.0 == key)
        .map(|t| t.1)
        .unwrap_or("")
}

/// What the fretting hand should be doing now, or next.
enum Target {
    Chord(usize, bool),
    Note(usize, bool),
}

impl PlayerView {
    fn play_target(&self, now: f64) -> Option<Target> {
        let c = &self.chart;
        let notes = &c.single_notes;
        let i = c.ntimes.partition_point(|&x| x <= now + 0.05) as i64 - 1;
        let note = if i >= 0 && now - notes[i as usize].time <= notes[i as usize].sustain.max(0.5) {
            Some((i as usize, true))
        } else if ((i + 1) as usize) < notes.len() {
            Some(((i + 1) as usize, false))
        } else {
            None
        };
        let k = c.shape_starts.partition_point(|&x| x <= now + 0.05) as i64 - 1;
        if k >= 0 && now <= c.shapes[k as usize].end + 0.15 {
            return Some(Target::Chord(k as usize, true)); // a held shape wins
        }
        let chord = if ((k + 1) as usize) < c.shapes.len() && c.shapes[(k + 1) as usize].start - now < 12.0 {
            Some(((k + 1) as usize, false))
        } else {
            None
        };
        if let Some((ni, true)) = note {
            return Some(Target::Note(ni, true));
        }
        if let Some((ci, _)) = chord
            && note.is_none_or(|(ni, _)| c.shapes[ci].start <= notes[ni].time)
        {
            return Some(Target::Chord(ci, false));
        }
        note.map(|(ni, on)| Target::Note(ni, on))
    }

    /// A hand shape's name as the chord tile shows it (P54.9): the chart's, or when it has none or names a root
    /// the shape doesn't play, the chord its notes make (in flats for a flat tuning); "" for no chord.
    pub(super) fn shape_name(&self, sh: &HandShape) -> String {
        let held: Vec<(usize, i32)> = sh
            .frets
            .iter()
            .enumerate()
            .filter(|(_, f)| **f >= 0)
            .map(|(s, &f)| (s, f))
            .collect();
        super::chord_label(&sh.name, &held, &self.chart.opens, self.chart.arr.capo)
    }

    /// What a shape sounds as when it's named as the shape (frets from the capo): "F#m7"; None otherwise.
    pub(super) fn shape_sounding(&self, sh: &HandShape) -> Option<String> {
        let capo = self.chart.arr.capo;
        if !super::from_capo() || capo <= 0 {
            return None;
        }
        let midis: Vec<i32> = sh
            .frets
            .iter()
            .enumerate()
            .filter(|(_, f)| **f >= 0)
            .filter_map(|(s, &f)| {
                self.chart
                    .opens
                    .get(s)
                    .map(|o| o + qrs_formats::model::sounding_fret(capo, f))
            })
            .collect();
        let flats = qrs_formats::model::prefers_flats(&self.chart.opens);
        let n = qrs_analysis::chordname::shown_name(&sh.name, &midis, flats);
        (!n.is_empty() && n != self.shape_name(sh)).then_some(n)
    }

    /// A note's name with its octave as the song spells it ("Db3" in a flat tuning, P54.9).
    pub(super) fn note_here(&self, midi: f64) -> String {
        let m = midi.round() as i32;
        let flats = qrs_formats::model::prefers_flats(&self.chart.opens);
        format!(
            "{}{}",
            qrs_formats::model::note_name_in(m, flats),
            m.div_euclid(12) - 1
        )
    }

    /// "A string" in standard tuning, "A string (Ab)" when it's tuned to Ab.
    pub(super) fn string_label(&self, string: i32) -> String {
        let std: &[&str] = match (self.chart.arr.is_bass, self.chart.n_strings) {
            (true, _) => &STD_BASS,
            (false, n) => &STD_GUITAR[8 - n.clamp(6, 8)..],
        };
        let name = std.get(string as usize).copied().unwrap_or("?");
        let tuned = self
            .chart
            .string_names
            .get(string as usize)
            .copied()
            .unwrap_or(name);
        if tuned.eq_ignore_ascii_case(name) {
            format!("{name} string")
        } else {
            format!("{name} string ({tuned})")
        }
    }

    /// (big text, detail, colour) for a single note.
    fn note_label(&self, n: &qrs_formats::Note) -> (String, String, Color32) {
        let col = string_color(n.string as usize, self.chart.n_strings);
        if n.techniques.has(Techs::FRET_HAND_MUTE) {
            return (
                "Mute".into(),
                format!("muted  ·  {}", self.string_label(n.string)),
                col,
            );
        }
        // (as it sounds: with the song transposed, the tuner and the "you" chip name the shifted pitch, P53.3)
        // (and under a capo, an open string sounds the capo's fret, P54.14)
        let midi = self
            .chart
            .midi_at(n.string, n.fret)
            .map(|m| m + self.mixer.pitch)
            .unwrap_or(0);
        let tags: Vec<&str> = TECH_TAGS
            .iter()
            .filter(|(tc, _)| n.techniques.has(*tc))
            .map(|t| t.1)
            .collect();
        // (the fret first: it's what the card is for, and a cut takes the end, D1053)
        let mut detail = format!("fret {}  ·  {}", n.fret, self.string_label(n.string));
        if !tags.is_empty() {
            detail += &format!("  ·  {}", tags.join(" "));
        }
        (self.note_here(midi as f64), detail, col)
    }

    /// The instrument the tuner listens for and draws strings for (P48.1, owner: it works out guitar or bass by
    /// itself): the settings' bass (4 or 5 strings) when it's set; else a bass part means a bass in hand (its bass
    /// detector, not the guitar's: a guitar's reading of a low E1 came out an octave or more off); else a guitar.
    pub(super) fn tuner_inst(&self) -> qrs_analysis::instrument::Instrument {
        use qrs_analysis::instrument::Instrument;
        if self.instrument.is_bass() {
            self.instrument
        } else if self.chart.arr.is_bass {
            Instrument::Bass
        } else {
            Instrument::Guitar
        }
    }

    /// (name, MIDI note of each open string) the tuner tunes to: the strings set by hand (P48.1) when there are,
    /// else the song's own tuning as it sounds. On a bass (P32.5): a 5-string's low B under a bass part's four, and a
    /// guitar part's low four strings an octave down (what a bass plays it on); a guitar's are the part's.
    pub(super) fn tuner_targets(&self) -> (String, Vec<i32>) {
        if let Some(c) = &self.tuner_custom {
            return (self.custom_tuning_name(c), c.clone());
        }
        self.song_tuner_targets()
    }

    /// The song's strings for the tuner (what its editor starts from and goes back to).
    pub(super) fn song_tuner_targets(&self) -> (String, Vec<i32>) {
        let name = if self.mixer.pitch == 0 {
            format!("{} (this song)", self.chart.arr.tuning_name())
        } else {
            // the song is pitch-shifted: tune to what it sounds like
            format!(
                "{} (song {})",
                self.sounding_tuning_name(),
                super::songaudio::pitch_short(self.mixer.pitch)
            )
        };
        let opens = self.sounding_opens();
        let inst = self.tuner_inst();
        if !inst.is_bass() {
            return (name, opens);
        }
        if self.chart.arr.is_bass {
            (name, inst.strings_for(&opens))
        } else {
            let low: Vec<i32> = opens.iter().take(4).map(|o| o - 12).collect();
            (format!("{name}, on bass"), inst.strings_for(&low))
        }
    }

    /// A hand-set tuning's name: a known one when it is ("Drop D (yours)"), else "Your tuning".
    fn custom_tuning_name(&self, c: &[i32]) -> String {
        let (std, bass): (&[i32], bool) = match c.len() {
            6..=8 => (qrs_formats::model::standard_opens(c.len(), false), false),
            4 => (&BASS_OPEN_MIDI[..4], true),
            _ => (&[], false),
        };
        if !std.is_empty() {
            let offs: Vec<i32> = c.iter().zip(std).map(|(a, b)| a - b).collect();
            let n = qrs_formats::model::tuning_name(&offs, bass);
            if n != "Custom" {
                return format!("{n} (yours)");
            }
        }
        "Your tuning".into()
    }

    /// C below the part's lowest note to B above its highest (at least two octaves).
    fn piano_range(&self) -> (i32, i32) {
        let ms: Vec<i32> = self
            .chart
            .glyphs
            .iter()
            .filter_map(|g| self.chart.midi_at(g.string, g.fret).map(|m| m + self.mixer.pitch))
            .collect();
        let (lo_m, hi_m) = if ms.is_empty() {
            (48, 72)
        } else {
            (*ms.iter().min().unwrap(), *ms.iter().max().unwrap())
        };
        let lo = 12 * lo_m.div_euclid(12);
        let mut hi = 12 * (hi_m.div_euclid(12) + 1) - 1;
        if hi - lo < 23 {
            hi = lo + 23;
        }
        (lo, hi)
    }

    /// The play page's column (P57.28, D810-D811, superseding D735's Setup page and D763's three-tile budget): every
    /// card in one column (Note, Teacher, Shapes, Score, Tuner, Input, Rig, Output at first, then in the order
    /// you've dragged them, any card anywhere: P60.1, D860); each open, or folded to a strip that still says its key
    /// information. It scrolls when they don't all fit: the wheel, a thin track in the console's edge, a fade at a
    /// clipped edge, nothing drawn over the tiles (the old "more ↓" pill, J2). `setup_focus` brings a tile to the
    /// column's top (U: the Tuner; the Rig; something to set up; "end": the foot).
    pub(super) fn draw_tile_column(
        &mut self,
        ui: &mut Ui,
        st: &mut AppState,
        area: Rect,
        now: f64,
        aside: Rect,
    ) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let gap = px(TILE_GAP);
        if let Some(k) = self.setup_focus.filter(|k| *k != "end") {
            if let Some(off) = self.col_tops.get(k).copied() {
                self.panel_scroll = off;
                self.setup_focus = None;
            }
            crate::repaint::request_moving(&ctx);
        }
        let clip = Rect::from_min_size(
            pos2(aside.min.x + px(4.0), area.min.y),
            vec2(aside.width() - px(8.0), area.height()),
        );
        let (fade_top, fade_bottom) = (self.panel_scroll > 0.5, self.panel_scroll < self.panel_max - 0.5);
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(clip));
        cui.set_clip_rect(clip.intersect(ui.clip_rect()));
        crate::layoutcheck::scroll_view(ui.ctx(), clip);
        let (x, w) = (area.min.x, area.width());
        let top = area.min.y - whole(self.panel_scroll);
        let mut y = top;
        if !self.audio_error.is_empty() || self.engine().is_none() {
            y = self.draw_no_audio(&cui, x, y, w) + gap;
        }
        // (what needs setting up marks its tile's strip)
        self.needs_strip = self.setup_needs(st).map(|n| n.section());
        if tile_collapsed(st, super::shapes_tile::KEY) {
            self.prepare_shapes_panel(st);
        }
        let order: Vec<&'static str> = tile_order(st).into_iter().map(|(k, _)| k).collect();
        let mut c = y;
        for k in &order {
            self.col_tops.insert(k, c - top);
            c += self.slot_h(st, k) + gap;
        }
        let bottom = self.draw_tiles(&cui, st, x, y, w, now, clip, &order) - gap;
        let content = bottom - top;
        // (in points, whole pixels: `pixels()` here read it as pixels, too far at a window scale under 1)
        self.panel_max = whole((content - area.height()).max(0.0));
        if self.setup_focus == Some("end") {
            self.panel_scroll = self.panel_max;
            self.setup_focus = None;
        }
        self.panel_scroll = self.panel_scroll.clamp(0.0, self.panel_max);
        // (a card that needs setting up but is scrolled out of sight: the Live segment carries the mark too)
        self.needs_hidden = self
            .needs_strip
            .and_then(|k| self.col_tops.get(k))
            .is_some_and(|off| {
                let at = off - self.panel_scroll;
                at < -0.5 || at + px(STRIP_H) > area.height() + 0.5
            });
        if fade_top || fade_bottom {
            paint::fade_edges(
                &p,
                clip,
                fade_top,
                fade_bottom,
                24.0,
                paint::FaceKind::Flat(paint::pad_face()),
            );
        }
        // where you are in the column, in the console's edge (the gutter, clear of the tiles)
        if self.panel_max > 0.0 {
            let track = Rect::from_min_size(
                pos2(aside.max.x - px(10.0), area.min.y + px(8.0)),
                vec2(px(4.0), area.height() - px(16.0)),
            );
            let thh = px(30.0).max(qrs_ui::units::snap(
                track.height() * area.height() / content.max(1.0),
            ));
            let ty = track.min.y + (track.height() - thh) * self.panel_scroll / self.panel_max;
            paint::inset(&p, track, None, 2.0, Fill::Base);
            paint::pill(
                &p,
                Rect::from_min_size(pos2(track.min.x, whole(ty)), vec2(track.width(), thh)),
                th.tick,
            );
        }
    }

    /// A card's slot in the column: its strip folded, else its height.
    fn slot_h(&self, st: &AppState, key: &str) -> f32 {
        if tile_collapsed(st, key) {
            px(STRIP_H)
        } else {
            self.tile_est(key)
        }
    }

    /// A tile's height: as last drawn, else what it will be (so a new song's column doesn't glide into place).
    fn tile_est(&self, key: &str) -> f32 {
        if let Some(h) = self.tile_h.get(key) {
            return *h;
        }
        match key {
            "note" => px(216.0),
            "teacher" => self.teacher_height(),
            "score" => px(SCORE_H),
            _ => px(240.0),
        }
    }

    /// Open a tile (Y, a tile act), in its place in the column (the three-tile budget that folded another is gone,
    /// P57.28).
    pub(super) fn open_tile(&mut self, st: &mut AppState, key: &'static str) {
        set_tile_collapsed(st, key, false);
    }

    /// Draw the cards (`shown`, in the column's order) stacked from y, each open or as its strip; each glides
    /// to its slot, the dragged one follows the mouse. Returns the y below the last tile and its gap.
    #[allow(clippy::too_many_arguments)]
    fn draw_tiles(
        &mut self,
        ui: &Ui,
        st: &mut AppState,
        x: f32,
        y: f32,
        w: f32,
        now: f64,
        panel: Rect,
        shown: &[&'static str],
    ) -> f32 {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let th = t();
        let order: Vec<&'static str> = shown.to_vec();
        let gap = px(TILE_GAP);
        let mut slots = std::collections::HashMap::new();
        let mut cursor = y;
        for k in &order {
            slots.insert(*k, cursor);
            cursor += self.slot_h(st, k) + gap;
        }
        // (a new song's tiles start in their slots: the glide's last values were the song before's, J6)
        let placed = std::mem::replace(&mut self.tiles_placed, true);
        self.tile_rects.clear();
        self.tiles_top = y;
        let drag_key = self.tile_drag.as_ref().map(|d| d.key);
        self.output_now = if self.shot_turbo {
            Some(("Speakers".into(), true))
        } else {
            crate::settings::fastout::output_now(st)
        };
        // (in the order the Python app draws them)
        let mut drawn: Vec<(&'static str, Rect)> = Vec::new();
        for k in &order {
            if drag_key == Some(*k) {
                continue;
            }
            // glide to its slot (whole pixels; the last half pixel snaps, so it never settles a pixel late, J6)
            let target = slots[k] - y;
            if !placed {
                anim::forget(("tile", *k));
            }
            let rel = anim::smooth(&ctx, ("tile", *k), target, 0.05, Some(target));
            let rel = if (rel - target).abs() < pixels(0.5) {
                target
            } else {
                rel
            };
            let ty = whole(y + rel);
            let bottom = if tile_collapsed(st, k) {
                self.draw_tile_strip(ui, k, x, ty, w, false)
            } else {
                let b = self.draw_tile(ui, st, k, x, ty, w, now, false);
                self.tile_h.insert(k, b - ty);
                b
            };
            drawn.push((k, Rect::from_min_size(pos2(x, ty), vec2(w, bottom - ty))));
        }
        if let Some(d) = self.tile_drag.clone()
            && order.contains(&d.key)
        {
            let ty = whole(d.y);
            let bottom = if tile_collapsed(st, d.key) {
                self.draw_tile_strip(ui, d.key, x, ty, w, true)
            } else {
                let b = self.draw_tile(ui, st, d.key, x, ty, w, now, true);
                self.tile_h.insert(d.key, b - ty);
                b
            };
            drawn.push((d.key, Rect::from_min_size(pos2(x, ty), vec2(w, bottom - ty))));
            ctx.set_cursor_icon(CursorIcon::Move);
        }
        self.tile_rects.extend(drawn.iter().copied());
        // the grab bar and fold key on the tile under the mouse; dragging a tile's top edge reorders
        let mouse = ctx.input(|i| i.pointer.hover_pos());
        for (k, r) in drawn {
            let grab = Self::tile_grab_rect(r);
            let folded = tile_collapsed(st, k);
            // (a strip opens its tile with a click anywhere on it; its top edge still drags it)
            if folded {
                let sresp = interact(ui, r.intersect(panel), ("tile-strip", k), Sense::click());
                if sresp.hovered() {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
                if sresp.clicked() {
                    set_tile_collapsed(st, k, false);
                }
            }
            let gresp = interact(
                ui,
                grab.intersect(panel),
                ("tile-grab", k),
                Sense::click_and_drag(),
            );
            if folded && gresp.clicked() {
                set_tile_collapsed(st, k, false);
            }
            if gresp.drag_started()
                && let Some(pos) = gresp.interact_pointer_pos()
            {
                self.tile_drag = Some(TileDrag {
                    key: k,
                    grab: pos.y - r.min.y,
                    y: r.min.y,
                });
            }
            if let Some(d) = &mut self.tile_drag
                && d.key == k
            {
                if let Some(pos) = gresp.interact_pointer_pos()
                    && gresp.dragged()
                {
                    d.y = pos.y - d.grab;
                    let centre = d.y + self.tile_h.get(k).copied().unwrap_or(0.0) / 2.0;
                    // (the tiles in the column, reordered; each keeps its saved bit: an old "off" is a fold)
                    let all = tile_order(st);
                    let shown = all;
                    let others: Vec<(&'static str, bool)> =
                        shown.iter().copied().filter(|o| o.0 != k).collect();
                    let idx = others
                        .iter()
                        .filter(|o| self.tile_rects.get(o.0).is_some_and(|rr| rr.center().y < centre))
                        .count();
                    let mut new_shown = others.clone();
                    if let Some(mine) = shown.iter().find(|o| o.0 == k) {
                        new_shown.insert(idx.min(new_shown.len()), *mine);
                    }
                    if new_shown != shown {
                        set_tiles(st, &new_shown);
                    }
                }
                if gresp.drag_stopped() {
                    let dy = d.y - self.tiles_top;
                    anim::forget(("tile", k));
                    let _ = anim::smooth(&ctx, ("tile", k), dy, 0.05, Some(dy)); // settle from where it was dropped
                    self.tile_drag = None;
                }
            }
            let hovering = mouse.is_some_and(|m| r.contains(m) && panel.contains(m));
            if !(hovering || drag_key == Some(k)) {
                continue;
            }
            let bw = px(36.0);
            let bar = Rect::from_min_size(
                pos2(r.min.x + half(r.width()) - half(bw), r.min.y + px(5.0)),
                vec2(bw, px(5.0)),
            );
            paint::pill(&p, bar, th.tick);
            // beside the grab bar, in its style: a grey pill with an arrow that folds the tile to a strip (or opens
            // it again), kept inside the tile
            let fold = Rect::from_center_size(
                pos2(bar.min.x - px(22.0), bar.center().y + px(1.0)),
                vec2(px(26.0), px(13.0)),
            );
            let fresp = interact(ui, fold, ("tile-fold", k), Sense::click());
            paint::pill(&p, fold, if fresp.hovered() { th.caption } else { th.tick });
            icons::icon(
                &p,
                if folded { Icon::Down } else { Icon::Up },
                fold.center(),
                9.0,
                th.base,
            );
            if fresp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if fresp.hovered() {
                self.tip = Some((
                    Tip::new(if folded {
                        "Open the card"
                    } else {
                        "Fold the card away"
                    }),
                    pos2(fold.center().x, fold.min.y - px(6.0)),
                    Align2::CENTER_BOTTOM,
                ));
            }
            if fresp.clicked() {
                set_tile_collapsed(st, k, !folded);
            }
            // (no close key: a tile can't be deleted, only folded, P35.2)
            if mouse.is_some_and(|m| grab.contains(m) && !fold.contains(m)) && self.tile_drag.is_none() {
                ctx.set_cursor_icon(CursorIcon::Move);
            }
        }
        if self.aside != super::Aside::Tiles {
            self.tile_drag = None;
        }
        cursor
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tile(
        &mut self,
        ui: &Ui,
        st: &mut AppState,
        key: &str,
        x: f32,
        y: f32,
        w: f32,
        now: f64,
        lifting: bool,
    ) -> f32 {
        match key {
            "note" => self.draw_note_tile(ui, st, x, y, w, now, lifting),
            "teacher" => self.draw_teacher_tile(ui, x, y, w, lifting),
            super::shapes_tile::KEY => self.draw_shapes_tile(ui, st, x, y, w, now, lifting),
            "score" => self.draw_score_tile(ui, st, x, y, w, lifting),
            "tuner" | "input" | "board" | "output" => self.draw_setup_card(ui, st, key, x, y, w, lifting),
            _ => y,
        }
    }

    /// A folded tile: a slim screen with its name and an arrow that says it opens. Returns its bottom.
    pub(super) fn draw_tile_strip(
        &mut self,
        ui: &Ui,
        key: &str,
        x: f32,
        y: f32,
        w: f32,
        lifting: bool,
    ) -> f32 {
        let p = ui.painter().clone();
        let th = t();
        let card = Rect::from_min_size(pos2(x, y), vec2(w, px(STRIP_H)));
        self.tile_card(&p, card, lifting);
        let cy = card.center().y;
        let name = tile_label(key).to_uppercase();
        let mut ink = [th.caption, th.text, th.text_2];
        if key == "score" {
            // on a streak the strip is molten glass (P62.8)
            let words = px(28.0)
                + text::width(p.ctx(), &name, Style::caps(11.0, th.caption))
                + text::width(p.ctx(), &self.score_summary(), Style::new(13.0, 700, th.text));
            ink = self.melt_strip(&p, card, 18.0, words, qrs_ui::molten::Kind::Fold, ink);
        }
        let nr = caps_in(
            &p,
            &name,
            pos2(card.min.x + px(18.0), cy),
            11.0,
            ink[0],
            Align2::LEFT_CENTER,
            Some(w - px(90.0)),
        );
        // folded, a tile still says what it's for (P54.28; P57.28: the score, the next shape, the tuning)
        let mut after = nr.max.x;
        if self.needs_strip == Some(key) {
            // (something here needs setting up: the column switch's badge, P57.28)
            let c = pos2(nr.max.x + px(12.0), cy);
            p.circle_filled(c, px(7.5), th.base);
            p.circle_filled(c, px(6.5), th.warn);
            txt(
                &p,
                "!",
                c + vec2(0.0, px(0.5)),
                9.5,
                th.base,
                900,
                Align2::CENTER_CENTER,
                None,
            );
            after = c.x + px(7.0);
        }
        let summary = match key {
            "teacher" => self
                .dd
                .as_ref()
                .filter(|_| self.teacher_levels())
                .map(|d| format!("{}%", (d.level() * 100.0).round() as i64)),
            "score" => Some(self.score_summary()),
            super::shapes_tile::KEY => Some(self.shapes_pill.clone()),
            "tuner" => Some(self.tuner_targets().0),
            "output" => self.output_now.as_ref().map(|o| o.0.clone()),
            _ => None,
        }
        .filter(|s| !s.is_empty() && s != "\u{2013}");
        // turbo running: its stamp by the arrow, so on and off move nothing (D1102)
        let mut right = card.max.x - px(48.0);
        if key == "output" && self.output_now.as_ref().is_some_and(|o| o.1) {
            let r = crate::settings::fastout::turbo_stamp(&p, pos2(card.max.x - px(38.0), cy));
            right = r.min.x;
        }
        if let Some(s) = summary {
            let room = right - after - px(10.0);
            // (whole or not at all; a tuning's "(this song)" goes first)
            let s = match s.split_once(" (") {
                Some((short, _))
                    if text::width(&p.ctx().clone(), &s, Style::new(13.0, 700, th.text)) > room =>
                {
                    short.to_string()
                }
                _ => s,
            };
            if text::width(&p.ctx().clone(), &s, Style::new(13.0, 700, th.text)) <= room {
                txt(
                    &p,
                    &s,
                    pos2(after + px(10.0), cy),
                    13.0,
                    ink[1],
                    700,
                    Align2::LEFT_CENTER,
                    None,
                );
            }
        }
        icons::icon(&p, Icon::Down, pos2(card.max.x - px(24.0), cy), 13.0, ink[2]);
        card.max.y
    }

    /// The melt in a folded Score card (P62.8), its words ending `words` in from its left; the colours of its name,
    /// its words and its arrow (`ink`, the theme's), as they read on it.
    pub(super) fn melt_strip(
        &mut self,
        p: &egui::Painter,
        rect: Rect,
        radius: f32,
        words: f32,
        kind: qrs_ui::molten::Kind,
        ink: [Color32; 3],
    ) -> [Color32; 3] {
        use qrs_ui::molten;
        let look = self.melt_look(p.ctx());
        if !look.lit() {
            return ink;
        }
        let light = !qrs_ui::theme::is_dark();
        self.melt.card(
            p,
            &molten::Card {
                kind,
                rect,
                radius,
                words,
                foot: 0.0,
                light,
                calm: self.melt_dock.is_some_and(|d| d.1),
            },
        );
        let i = molten::ink(&look, light);
        let to = [i.label, i.strong, i.arrow];
        std::array::from_fn(|k| molten::tint(ink[k], to[k], look.glass))
    }

    /// A tile's top edge, where it's picked up to drag.
    fn tile_grab_rect(r: Rect) -> Rect {
        Rect::from_min_size(r.min, vec2(r.width() - px(40.0), px(16.0)))
    }

    /// A tile: a screen sunk into the console (on a raised plate while it's being dragged).
    pub(super) fn tile_card(&self, p: &egui::Painter, card: Rect, lifting: bool) {
        tile_card(p, card, lifting);
    }
}

/// A tile: a screen sunk into the console (on a raised plate while it's being dragged).
pub(super) fn tile_card(p: &egui::Painter, card: Rect, lifting: bool) {
    if lifting {
        lift_plate(p, card);
    }
    paint::display(p, card, Some(18.0), 6.0);
}

/// The raised plate a card is lifted on while it's dragged.
pub(super) fn lift_plate(p: &egui::Painter, card: Rect) {
    let d = px(10.0);
    let plate = Rect::from_min_size(card.min - Vec2::splat(half(d)), card.size() + Vec2::splat(d));
    paint::raised(p, plate, Some(22.0), 8.0, Fill::Base, 0.0);
}

impl PlayerView {
    /// Text placed by its baseline (so different sizes line up): its top at the baseline less the font's ascent.
    fn text_base(
        &self,
        p: &egui::Painter,
        s: &str,
        x: f32,
        base: f32,
        size: f32,
        color: Color32,
        weight: u16,
        anchor: Align2,
        max_w: Option<f32>,
    ) -> Rect {
        let top = base - ascent(p.ctx(), size);
        let a = match anchor.x() {
            egui::Align::Min => Align2::LEFT_TOP,
            egui::Align::Max => Align2::RIGHT_TOP,
            egui::Align::Center => Align2::CENTER_TOP,
        };
        text::draw(p, s, at(pos2(x, top)), a, Style::new(size, weight, color), max_w)
    }

    /// The note or chord shape to play now (or next), whichever comes first, what follows it and what you're
    /// playing; underneath, where it is on a piano or on the guitar neck (click to switch).
    #[allow(clippy::too_many_arguments)]
    fn draw_note_tile(
        &mut self,
        ui: &Ui,
        st: &mut AppState,
        x: f32,
        y: f32,
        w: f32,
        now: f64,
        lifting: bool,
    ) -> f32 {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let piano = st.config.str("note_view", "guitar") != "guitar";
        let (pad_x, pad_y) = (px(16.0), px(12.0));
        let inst_h = if piano { px(92.0) } else { px(104.0) };
        let main_h = px(60.0);
        let card = Rect::from_min_size(
            pos2(x, y),
            vec2(w, pad_y + px(24.0) + px(8.0) + main_h + px(8.0) + inst_h + pad_y),
        );
        self.tile_card(&p, card, lifting);
        let (lx, tw) = (card.min.x + pad_x, card.width() - 2.0 * pad_x);
        let hy = card.min.y + pad_y + px(12.0); // the header row's middle
        // (P57.13b: a Compact choice pill, its words in small caps)
        let view_labels = ["PIANO", "NECK"];
        let view_seg = Segmented {
            caps: true,
            size: 10.0,
            ..Segmented::pill(&view_labels, Some(if piano { 0 } else { 1 }), PillSize::Compact)
        };
        let sw = widgets::pill_width(&ctx, &view_seg);
        let mode = Rect::from_min_size(
            pos2(card.max.x - px(CLOSE_SLOT) - sw, hy - px(12.0)),
            vec2(sw, px(24.0)),
        );
        // (the switch and what you're playing show only when they're wanted, P57.19: the switch under the pointer,
        // "you" while paused, a click on it opening Setup's tuner)
        let hover = ctx
            .pointer_hover_pos()
            .is_some_and(|m| card.contains(m) && ui.clip_rect().contains(m));
        let paused = !(self.transport.playing() || self.countdown_until.is_some());
        let main_y = card.min.y + pad_y + px(24.0) + px(8.0);
        let mid = main_y + half(main_h);
        let strip = Rect::from_min_size(pos2(lx, main_y + main_h + px(8.0)), vec2(tw, inst_h));
        // a click on the instrument swaps them; on the switch (drawn after, so on top) the other one picks it
        let inst = interact(ui, strip.union(mode), "note-inst", Sense::click());
        if inst.clicked() {
            self.acts.push("noteview".into());
        }
        if hover {
            let r = widgets::pill(ui, mode, "note-view", &view_seg);
            if r.clicked.is_some_and(|i| i != view_seg.sel.unwrap_or(0)) {
                self.acts.push("noteview".into());
            }
        }
        let title_w = mode.min.x - lx - px(12.0);
        let mut spots: Vec<(i32, i32)> = Vec::new();
        let mut muted: Vec<i32> = Vec::new();
        let mut col = th.accent;
        let mut now_on = false;
        let has_input = self.has_input();
        let you = if !self.tuner_text.is_empty() {
            self.tuner_text.clone()
        } else if has_input {
            "–".into()
        } else {
            "no input".into()
        };
        let you_col = if self.tuner_text.is_empty() {
            th.caption
        } else {
            th.text
        };
        let target = if self.ear { None } else { self.play_target(now) };
        match target {
            None if self.ear => {
                // ear mode (P13.1): only what you're playing; the song's notes would give it away
                caps(
                    &p,
                    "NOTE  ·  HIDDEN",
                    pos2(lx, hy),
                    12.0,
                    Align2::LEFT_CENTER,
                    Some(title_w),
                );
                let big = self
                    .tuner_midi
                    .map(qrs_analysis::pitch::note_label)
                    .unwrap_or_else(|| "–".into());
                let nr = self.text_base(
                    &p,
                    &big,
                    lx,
                    mid + px(14.0),
                    40.0,
                    if self.tuner_midi.is_some() {
                        th.text
                    } else {
                        th.caption
                    },
                    800,
                    Align2::LEFT_TOP,
                    None,
                );
                let dx = nr.max.x + px(12.0);
                let dw = card.max.x - pad_x - dx;
                txt(
                    &p,
                    if has_input { "you're playing" } else { "no input" },
                    pos2(dx, mid - px(9.0)),
                    14.0,
                    th.text_2,
                    700,
                    Align2::LEFT_CENTER,
                    Some(dw),
                );
                txt(
                    &p,
                    "notes hidden  ·  H shows them",
                    pos2(dx, mid + px(11.0)),
                    12.0,
                    th.caption,
                    500,
                    Align2::LEFT_CENTER,
                    Some(dw),
                );
            }
            None => {
                caps(&p, "NOTE", pos2(lx, hy), 12.0, Align2::LEFT_CENTER, None);
                txt(
                    &p,
                    "nothing left to play",
                    pos2(lx, mid),
                    14.0,
                    th.caption,
                    500,
                    Align2::LEFT_CENTER,
                    None,
                );
            }
            Some(Target::Chord(k, on)) => {
                now_on = on;
                let sh: HandShape = self.chart.shapes[k].clone();
                let new = self.chart.shape_new[k];
                // (no "NOW": the lit keys say it; only a coming shape says when, P57.19)
                let when = if on {
                    String::new()
                } else {
                    format!("IN {:.1}s", (sh.start - now).max(0.0))
                };
                // (a narrow tile drops whole words: "NEW · IN 0.7s", "NEW · 0.7s", P54.36)
                // (a new shape: amber is its border's and its keys', the words in the ink, R1 M19)
                let head_col = if new { th.text } else { th.caption };
                let name_col = if new { th.text } else { th.accent_ink };
                let forms = head_forms(if new { &["NEW SHAPE", "NEW"] } else { &["CHORD"] }, &when);
                let head = text::first_fit(
                    &ctx,
                    &forms.iter().map(String::as_str).collect::<Vec<_>>(),
                    Style::caps(12.0, head_col),
                    title_w,
                );
                caps_in(
                    &p,
                    &head,
                    pos2(lx, hy),
                    12.0,
                    head_col,
                    Align2::LEFT_CENTER,
                    Some(title_w),
                );
                if new {
                    paint::ring(&p, card, Some(18.0), 2.0, th.accent, false);
                }
                // the chord's box, as the Shapes tile draws it; none while the Shapes tile is open (it shows this
                // shape large: one box for one chord, and the Teacher below comes nearer, P54.39b, D583)
                let boxed = !tile_open(st, super::shapes_tile::KEY);
                let box_w = if boxed { px(64.0) } else { 0.0 };
                let bx = Rect::from_min_size(pos2(card.max.x - pad_x - box_w, main_y), vec2(box_w, main_h));
                if boxed {
                    super::shapes_tile::draw_hand_box(&p, bx, &sh, self.chart.n_strings, self.chart.arr.capo);
                }
                let shown = self.shape_name(&sh);
                let name = if shown.is_empty() { "Chord" } else { &shown };
                // (a long name gets smaller, then two lines, never cut: "A7sus4" at 125% text, P54.36)
                let name_w = pixels(((ipx(bx.min.x) - ipx(lx)) * 0.5).trunc() as f32);
                let name_st = Style::new(34.0, 800, name_col);
                let (size, lines) = name_lines(&ctx, name, name_st, name_w, 22.0, 15.0);
                let nr = if let [one] = lines.as_slice() {
                    self.text_base(
                        &p,
                        one,
                        lx,
                        mid + px(12.0),
                        size,
                        name_col,
                        800,
                        Align2::LEFT_TOP,
                        Some(name_w),
                    )
                } else {
                    let st = Style { size, ..name_st };
                    let lh = text::line_height(&ctx, st);
                    let mut r = Rect::NOTHING;
                    for (k, l) in lines.iter().enumerate() {
                        let top = mid - lh + k as f32 * lh;
                        r = r.union(text::draw(
                            &p,
                            l,
                            at(pos2(lx, top)),
                            Align2::LEFT_TOP,
                            st,
                            Some(name_w),
                        ));
                    }
                    r
                };
                // (the lines beside the name start at a fixed place, as wide as "F#m7": they don't jump sideways
                // with each chord's name, J1)
                let slot = text::width(&ctx, "F#m7", Style { size, ..name_st }).min(name_w);
                let dx = nr.max.x.max(lx + slot) + px(12.0);
                let dw = bx.min.x - px(10.0) - dx;
                let capo = self.chart.arr.capo;
                let shape: Vec<String> = sh
                    .frets
                    .iter()
                    .take(self.chart.n_strings)
                    .map(|f| {
                        if *f < 0 {
                            "x".into()
                        } else {
                            super::shown_fret(capo, *f).to_string()
                        }
                    })
                    .collect();
                // (named as the shape, what it sounds as after it when it fits, P54.13)
                let mut shape_line = shape.join(" ");
                if let Some(snd) = self.shape_sounding(&sh) {
                    let with = format!("{shape_line}  ·  sounds {snd}");
                    if text::width(&ctx, &with, Style::new(14.0, 700, th.text_2)) <= dw {
                        shape_line = with;
                    }
                }
                let picked = self.chart.shape_picked[k];
                let mut how = if picked {
                    // (the longest form that fits whole)
                    let forms = ["hold it, pick through", "hold, pick through", "pick through"];
                    text::first_fit(&ctx, &forms, Style::new(12.0, 600, th.text), dw)
                } else {
                    "strum".to_string()
                };
                if let Some(next) = self.chart.shapes.get(k + 1) {
                    let next_name = self.shape_name(next);
                    let then = format!(
                        "{how}  ·  then {}",
                        if next_name.is_empty() { "chord" } else { &next_name }
                    );
                    // (the next chord only when it fits: cut short, the line lost its own point, P53.3)
                    let st = Style::new(12.0, if picked { 600 } else { 500 }, th.text);
                    if text::width(&ctx, &then, st) <= dw {
                        how = then;
                    }
                }
                // (in a small window the two lines alone: three at 12 points stood on each other, R1 M19)
                let you_line = paused && qrs_ui::units::scale() >= 0.8;
                let (y1, y2) = if you_line {
                    (mid - px(17.0), mid + px(1.0))
                } else {
                    (mid - px(9.0), mid + px(11.0))
                };
                txt(
                    &p,
                    &shape_line,
                    pos2(dx, y1),
                    14.0,
                    th.text_2,
                    700,
                    Align2::LEFT_CENTER,
                    Some(dw),
                );
                txt(
                    &p,
                    &how,
                    pos2(dx, y2),
                    12.0,
                    if picked { th.text } else { th.caption },
                    if picked { 600 } else { 500 },
                    Align2::LEFT_CENTER,
                    Some(dw),
                );
                if you_line {
                    let r = txt(
                        &p,
                        &format!("you: {you}"),
                        pos2(dx, mid + px(18.0)),
                        12.0,
                        you_col,
                        700,
                        Align2::LEFT_CENTER,
                        Some(dw),
                    );
                    self.you_opens_setup(ui, r.expand(px(3.0)));
                }
                for (s_, f) in sh.frets.iter().take(self.chart.n_strings).enumerate() {
                    if *f >= 0 {
                        spots.push((s_ as i32, *f));
                    } else {
                        muted.push(s_ as i32);
                    }
                }
            }
            Some(Target::Note(i, on)) => {
                now_on = on;
                let ev = self.chart.single_notes[i].clone();
                let after = self.chart.single_notes.get(i + 1).cloned();
                let when = if on {
                    String::new()
                } else {
                    format!("IN {:.1}s", (ev.time - now).max(0.0))
                };
                let forms = head_forms(&["NOTE"], &when);
                let head = text::first_fit(
                    &ctx,
                    &forms.iter().map(String::as_str).collect::<Vec<_>>(),
                    Style::caps(12.0, th.caption),
                    title_w,
                );
                caps(&p, &head, pos2(lx, hy), 12.0, Align2::LEFT_CENTER, Some(title_w));
                // what you're playing, in a small sunken chip at the right
                let yw = text::width(&ctx, "you", Style::new(12.0, 700, th.caption))
                    + px(6.0)
                    + text::width(&ctx, &you, Style::new(12.0, 800, th.text));
                let (chip_w, chip_h) = (yw + px(18.0), px(30.0));
                let chip = Rect::from_min_size(
                    pos2(card.max.x - pad_x - chip_w, mid - half(chip_h)),
                    vec2(chip_w, chip_h),
                );
                if paused {
                    paint::inset(&p, chip, Some(9.0), 2.0, Fill::Base);
                    let yr = txt(
                        &p,
                        "you",
                        pos2(chip.min.x + px(9.0), mid),
                        12.0,
                        th.caption,
                        700,
                        Align2::LEFT_CENTER,
                        None,
                    );
                    txt(
                        &p,
                        &you,
                        pos2(yr.max.x + px(6.0), mid),
                        12.0,
                        you_col,
                        800,
                        Align2::LEFT_CENTER,
                        None,
                    );
                    self.you_opens_setup(ui, chip);
                }
                let (big, detail, scol) = self.note_label(&ev);
                let nr = self.text_base(
                    &p,
                    &big,
                    lx,
                    mid + px(14.0),
                    40.0,
                    if string_colors_on() { scol } else { th.text },
                    800,
                    Align2::LEFT_TOP,
                    None,
                );
                // (a fixed slot as wide as "G#5": "B3", "Ab3" and "G#5" leave the lines beside them where they
                // are, J1)
                let right = if paused {
                    chip.min.x - px(10.0)
                } else {
                    card.max.x - pad_x
                };
                // (narrow, the string by its short name: "e string (eb)  ·  fret 3" was cut to "e string (eb)  ·  fre…"
                // at 980 wide, P54.13)
                let ds = Style::new(14.0, 700, th.text_2);
                let slot = note_lines_x(&ctx, lx, &big).max(nr.max.x + px(12.0));
                let detail = if text::width(&ctx, &detail, ds) > right - slot {
                    let short = self
                        .chart
                        .string_names
                        .get(ev.string as usize)
                        .copied()
                        .unwrap_or("?");
                    detail.replacen(&self.string_label(ev.string), short, 1)
                } else {
                    detail
                };
                // (still too wide: the lines move up to 12 past the note, not left in their slot with 40 px empty, D1053)
                let dx = if text::width(&ctx, &detail, ds) > right - slot {
                    nr.max.x + px(12.0)
                } else {
                    slot
                };
                let dw = right - dx;
                txt(
                    &p,
                    &detail,
                    pos2(dx, mid - px(9.0)),
                    14.0,
                    th.text_2,
                    700,
                    Align2::LEFT_CENTER,
                    Some(dw),
                );
                if let Some(a) = after {
                    let (ab, ad, _) = self.note_label(&a);
                    let first = ad.split("  ").next().unwrap_or("").to_string();
                    let then = format!("then {ab}  ·  {first}");
                    let then = if text::width(&ctx, &then, Style::new(12.0, 500, th.caption)) > dw {
                        format!("then {ab}")
                    } else {
                        then
                    };
                    txt(
                        &p,
                        &then,
                        pos2(dx, mid + px(11.0)),
                        12.0,
                        th.caption,
                        500,
                        Align2::LEFT_CENTER,
                        Some(dw),
                    );
                }
                col = string_highlight(ev.string as usize, self.chart.n_strings);
                if ev.techniques.has(Techs::FRET_HAND_MUTE) {
                    now_on = false;
                } else {
                    spots.push((ev.string, ev.fret));
                }
            }
        }
        if piano {
            let midis: Vec<i32> = spots
                .iter()
                .filter_map(|(s_, f)| self.chart.midi_at(*s_, *f).map(|m| m + self.mixer.pitch))
                .collect();
            self.draw_piano(&p, strip, &midis, now_on, col);
        } else {
            self.draw_neck(&p, strip, &spots, now_on, col, &muted);
        }
        card.max.y
    }

    /// What you're playing, on the Note tile while paused: a click opens Setup on its tuner (P57.19).
    fn you_opens_setup(&mut self, ui: &Ui, r: Rect) {
        let resp = interact(ui, r, "note-you", Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            self.tip = Some((
                Tip::new("Setup: the tuner and your input").keys("U"),
                pos2(r.center().x, r.min.y - px(6.0)),
                Align2::CENTER_BOTTOM,
            ));
        }
        if resp.clicked() {
            self.acts.push("setup".into());
        }
    }

    /// Every note the part can reach, C to B, in a sunken box: the keys to play light up with a marker above them
    /// (outlined while they're still coming), and a dot marks the pitch you're playing.
    fn draw_piano(&self, p: &egui::Painter, rect: Rect, midis: &[i32], now_on: bool, col: Color32) {
        let th = t();
        paint::inset(p, rect, Some(12.0), 2.0, Fill::Base);
        let keys_r = Rect::from_min_size(
            pos2(rect.min.x + px(6.0), rect.min.y + px(12.0)),
            vec2(rect.width() - px(12.0), rect.height() - px(18.0)),
        );
        let (lo, hi) = self.piano_range();
        let white = |m: i32| matches!(m.rem_euclid(12), 0 | 2 | 4 | 5 | 7 | 9 | 11);
        let whites: Vec<i32> = (lo..=hi).filter(|m| white(*m)).collect();
        // the keys' left edge and a white key's width in the Python app's pixels (a float, as it has it)
        let kx = ipx(keys_r.min.x);
        let ww = ipx(keys_r.width()) / whites.len().max(1) as f64;
        let rad = px(3.0).max(pixels(1.0));
        let line = px(2.0).max(pixels(1.0));
        let shade_h = px(3.0).max(pixels(2.0));
        let shade = mix(th.key_white, Color32::BLACK, 0.12);
        let label_col = mix(th.key_white, th.key_black, 0.55);
        let mut edge: std::collections::HashMap<i32, f64> = std::collections::HashMap::new();
        let mut key_x: std::collections::HashMap<i32, f32> = std::collections::HashMap::new();
        let r8 = rad.round() as u8;
        let bottom_round = egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: r8,
            se: r8,
        };
        for (i, m) in whites.iter().enumerate() {
            let (xa, xb) = ((kx + i as f64 * ww).trunc(), (kx + (i + 1) as f64 * ww).trunc());
            let r = Rect::from_min_size(
                pos2(pixels((xa + 1.0) as f32), keys_r.min.y),
                vec2(pixels((xb - xa - 1.0).max(2.0) as f32), keys_r.height()),
            );
            key_x.insert(*m, center(r).x);
            edge.insert(*m, kx + (i + 1) as f64 * ww);
            let lit = midis.contains(m);
            if lit && now_on {
                paint::glow(p, r, col, 6.0, None, None);
            }
            p.rect_filled(r, bottom_round, if lit && now_on { col } else { th.key_white });
            if !(lit && now_on) {
                p.rect_filled(
                    Rect::from_min_max(pos2(r.min.x, r.max.y - shade_h), r.max),
                    bottom_round,
                    shade,
                );
            }
            if lit && !now_on {
                p.rect_stroke(r, rad, Stroke::new(line, col), egui::StrokeKind::Inside);
            } else if !lit && !qrs_ui::theme::is_dark() {
                // (Daylight: a white key on the cream panel had no edge, the tile read as black bars, P54.13)
                p.rect_stroke(
                    r,
                    bottom_round,
                    Stroke::new(pixels(1.0), mix(th.key_white, th.key_black, 0.28)),
                    egui::StrokeKind::Inside,
                );
            }
            // (a C's name only where it fits its key: with the 10 px floor and the text size it spilled out of
            // the keys of a small tile, P54.15)
            // (the octave's number alone where "C4" would touch the key's edges, nothing where even that would,
            // R1 L6)
            let octave = m.div_euclid(12) - 1;
            let fits =
                |s: &str| text::width(p.ctx(), s, Style::new(7.0, 800, label_col)) <= r.width() - px(4.0);
            let c_name = [format!("C{octave}"), octave.to_string()]
                .into_iter()
                .find(|s| fits(s));
            if m.rem_euclid(12) == 0
                && ww >= to_px(9.0)
                && let Some(c_name) = c_name
            {
                txt(
                    p,
                    &c_name,
                    pos2(center(r).x, r.max.y - px(4.0)),
                    7.0,
                    label_col,
                    800,
                    Align2::CENTER_BOTTOM,
                    None,
                );
            }
        }
        let (bw, bh) = (ww * 0.62, ipx(keys_r.height()) * 0.6);
        for m in lo..=hi {
            if white(m) || !edge.contains_key(&(m - 1)) {
                continue;
            }
            // centred on the edge after the white key below it, at a whole pixel
            let cx = edge[&(m - 1)].trunc();
            let r = Rect::from_min_size(
                pos2(pixels((cx - (bw.trunc() / 2.0).floor()) as f32), keys_r.min.y),
                vec2(pixels(bw.trunc() as f32), pixels(bh.trunc() as f32)),
            );
            key_x.insert(m, pixels(cx as f32));
            let lit = midis.contains(&m);
            if lit && now_on {
                paint::glow(p, r, col, 6.0, None, None);
            } else {
                p.rect_filled(
                    r.translate(vec2(0.0, px(2.0).max(pixels(1.0)))),
                    bottom_round,
                    mix(th.key_black, Color32::BLACK, 0.5),
                );
            }
            p.rect_filled(r, bottom_round, if lit && now_on { col } else { th.key_black });
            if lit && !now_on {
                p.rect_stroke(r, rad, Stroke::new(line, col), egui::StrokeKind::Inside);
            }
        }
        if now_on {
            // a marker above each key to play: pygame fills (cx - 5s, y - 9s), (cx + 5s, y - 9s), (cx, y - 2s) on
            // whole pixels, its edge pixels in
            let (y0, y1) = (whole(keys_r.min.y - 9.0), whole(keys_r.min.y - 2.0));
            for m in midis {
                if let Some(&cx) = key_x.get(m) {
                    p.add(Shape::convex_polygon(
                        vec![
                            pos2(whole(cx - 5.0), y0),
                            pos2(whole(cx + 5.0) + pixels(1.0), y0),
                            pos2(cx + pixels(0.5), y1 + pixels(1.0)),
                        ],
                        col,
                        Stroke::NONE,
                    ));
                }
            }
        }
        if let Some(tm) = self.tuner_midi {
            let m = tm.round_ties_even() as i32;
            if let Some(&cx) = key_x.get(&m) {
                let black = !white(m);
                let cy = keys_r.min.y
                    + if black {
                        pixels(bh as f32) - 7.0
                    } else {
                        keys_r.height() - 14.0
                    };
                paint::dot(
                    p,
                    pos2(cx, cy),
                    if black { 3.2 } else { 3.5 },
                    if black { th.key_white } else { th.key_black },
                );
            }
        }
    }

    /// The whole neck, nut to fret 24, low E at the bottom like the tab, on a dark sunken board: each (string, fret)
    /// to play lights up (a ring while it's still coming), muted strings get an x at the nut.
    fn draw_neck(
        &self,
        p: &egui::Painter,
        rect: Rect,
        spots: &[(i32, i32)],
        now_on: bool,
        col: Color32,
        muted: &[i32],
    ) {
        let th = t();
        let n = self.chart.n_strings.max(1) as i32;
        let num_h = px(16.0);
        let board = Rect::from_min_size(rect.min, vec2(rect.width(), rect.height() - num_h));
        paint::inset(p, board, Some(10.0), 3.0, Fill::Color(th.neck));
        let nut_w = pixels((ipx(board.width()) * 0.034).trunc().max(6.0) as f32);
        let fw = (board.width() - nut_w) / 24.0;
        let x0 = board.min.x + nut_w;
        let m_ = px(8.0);
        let gap = (board.height() - 2.0 * m_) / (n - 1).max(1) as f32;
        let sy = |s_: i32| board.min.y + m_ + (n - 1 - s_) as f32 * gap;
        let fx = |f: i32| {
            if f == 0 {
                board.min.x + nut_w / 2.0
            } else {
                x0 + (f as f32 - 0.5) * fw
            }
        };
        let mid = board.min.y + half(board.height());
        for (f, dots) in INLAY_FRETS {
            for j in 0..dots {
                let cy = mid + (j as f32 - (dots - 1) as f32 / 2.0) * gap * 2.0;
                paint::dot(p, pos2(fx(f), cy), 3.0, th.inlay);
            }
        }
        let lw = line_px(1.0, 1.0);
        for k in 1..=24 {
            let xx = whole(x0 + k as f32 * fw);
            vline(p, xx, board.min.y + px(4.0), board.max.y - px(5.0), lw, th.fret);
        }
        p.rect_filled(
            Rect::from_min_size(
                pos2(board.min.x + px(2.0), board.min.y + px(4.0)),
                vec2(nut_w - px(2.0), board.height() - px(8.0)),
            ),
            px(3.0).max(pixels(1.0)),
            th.nut,
        );
        // (a 7- or 8-string's extra strings are wound ones, a little thicker than the low E; P62.18)
        let extra = (n - 6).max(0);
        let widths = [2.4, 2.1, 1.8, 1.4, 1.2, 1.0];
        for s_ in 0..n {
            let thk = match s_ - extra {
                k if k < 0 => 2.4 - 0.2 * k as f32,
                k => widths[(k as usize).min(5)],
            };
            let thk = pxr(thk).max(pixels(1.0));
            let c = if string_colors_on() {
                mix(STRING_PALETTE[string_slot(s_ as usize, n as usize)], th.neck, 0.2)
            } else if s_ < 3 + extra || self.chart.arr.is_bass {
                th.wound
            } else {
                th.plain
            };
            p.rect_filled(
                Rect::from_min_size(
                    pos2(board.min.x + nut_w, whole(sy(s_) - thk / 2.0)),
                    vec2(board.width() - nut_w - px(3.0), thk),
                ),
                0.0,
                c,
            );
        }
        for s_ in muted {
            if *s_ < n {
                txt(
                    p,
                    "×",
                    pos2(fx(0), sy(*s_)),
                    11.0,
                    th.base,
                    800,
                    Align2::CENTER_CENTER,
                    None,
                );
            }
        }
        for f in [3, 5, 7, 9, 12, 15, 17, 19, 21, 24] {
            txt(
                p,
                &f.to_string(),
                pos2(fx(f), board.max.y + px(2.0)),
                9.0,
                th.caption,
                700,
                Align2::CENTER_TOP,
                None,
            );
        }
        let r = 6.0;
        for &(s_, f) in spots {
            if s_ >= n || f > 24 {
                continue;
            }
            let c = if spots.len() == 1 {
                string_highlight(s_ as usize, n as usize)
            } else {
                col
            };
            let (cx, cy) = (fx(f), sy(s_));
            if now_on {
                paint::halo(p, pos2(cx, cy), 11.0, c, 72);
                paint::dot(p, pos2(cx, cy), r + 1.5, Color32::WHITE);
                paint::dot(p, pos2(cx, cy), r, c);
            } else {
                // pygame.draw.circle: a ring max(2, int(2 s)) px thick inside radius int(r + s), round the whole
                // pixel (int(cx), int(cy))
                let (ro, wd) = (px(7.0), pixels(line_px(2.0, 2.0) as f32));
                p.circle_stroke(pos2(whole(cx), whole(cy)), ro - wd / 2.0, Stroke::new(wd, c));
            }
        }
    }

    /// Tuner: the target tuning's strings, a dial with a needle in cents to the nearest string, and the note you're
    /// playing. Click the tuning's name for the next tuning.
    pub(super) fn draw_tuner_tile(&mut self, ui: &Ui, x: f32, y: f32, w: f32, lifting: bool) -> f32 {
        let _steady = qrs_ui::text::steady();
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let (pad_x, pad_y) = (px(16.0), px(12.0));
        // the face (P48.3): Digital's arc as it was, the others at their own proportions
        let face = self.tuner_face;
        let gauge_h = if face == super::tuner_face::Face::Digital {
            px(100.0)
        } else {
            face.height(w - 2.0 * pad_x)
        };
        // the tuning card (D136): a song in another standard tuning offers to be shifted into E's
        let offer = self.retune_offer();
        // (sized to its wrapped words, P57.28: a fixed three lines let the fourth fall under the key at 980 wide)
        let offer_h = offer
            .as_ref()
            .map_or(0.0, |o| px(8.0) + Self::retune_card_h(&ctx, o, w - 2.0 * pad_x));
        // the string editor (P48.1): a row of up keys over the strings and down keys under them
        let edit = self.tuner_edit;
        let arrow_h = px(20.0);
        let edit_h = if edit { 2.0 * (arrow_h + px(3.0)) } else { 0.0 };
        let card = Rect::from_min_size(
            pos2(x, y),
            vec2(
                w,
                pad_y
                    + px(18.0)
                    + px(10.0)
                    + px(28.0)
                    + edit_h
                    + px(6.0)
                    + gauge_h
                    + px(4.0)
                    + px(30.0)
                    + pad_y
                    + offer_h,
            ),
        );
        self.tile_card(&p, card, lifting);
        let (lx, tw) = (card.min.x + pad_x, card.width() - 2.0 * pad_x);
        let (name, targets) = self.tuner_targets();
        if self.tuner_lock.is_some_and(|i| i >= targets.len()) {
            self.tuner_lock = None;
        }
        let hy = card.min.y + pad_y + px(9.0);
        let tt = caps(&p, "TUNER", pos2(lx, hy), 12.0, Align2::LEFT_CENTER, None);
        // (its face is chosen in Settings › Display, P62.7: the dots that picked one stood here)
        // the tuning's name (the song's, P48.1: no list of tunings), then a key that opens the string editor (a tick
        // while it's open) and, for strings set by hand, one that goes back to the song's
        let key = px(24.0);
        let ek = Rect::from_center_size(on_px(pos2(card.max.x - pad_x - half(key), hy)), Vec2::splat(key));
        let eresp = interact(ui, ek, "tuner-edit", Sense::click());
        if eresp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            self.tip = Some((
                Tip::new(if edit {
                    "Done"
                } else {
                    "Set each string to any note"
                }),
                pos2(ek.center().x, ek.min.y - px(6.0)),
                Align2::CENTER_BOTTOM,
            ));
        }
        if edit {
            paint::inset(&p, ek, Some(8.0), 2.0, Fill::Base);
        } else {
            paint::raised(&p, ek, Some(8.0), 2.0, Fill::Base, 0.0);
        }
        let ek_col = if edit {
            th.accent_ink
        } else if eresp.hovered() {
            th.text
        } else {
            th.text_2
        };
        icons::icon(
            &p,
            if edit { Icon::Check } else { Icon::Sliders },
            ek.center(),
            12.0,
            ek_col,
        );
        if eresp.clicked() {
            self.tuner_edit = !edit;
        }
        let mut name_right = ek.min.x - px(8.0);
        if self.tuner_custom.is_some() {
            let rk = Rect::from_center_size(pos2(ek.min.x - px(6.0) - half(key), hy), Vec2::splat(key));
            let rresp = interact(ui, rk, "tuner-reset", Sense::click());
            paint::raised(&p, rk, Some(8.0), 2.0, Fill::Base, 0.0);
            let rk_col = if rresp.hovered() { th.text } else { th.text_2 };
            icons::icon(&p, Icon::Restart, rk.center(), 12.0, rk_col);
            if rresp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                self.tip = Some((
                    Tip::new("Back to the song's tuning"),
                    pos2(rk.center().x, rk.min.y - px(6.0)),
                    Align2::CENTER_BOTTOM,
                ));
            }
            if rresp.clicked() {
                self.tuner_custom = None;
                let n = self.tuner_targets().0;
                self.say(format!("Tuner: {n}"), "");
            }
            name_right = rk.min.x - px(8.0);
        }
        // (the bracket goes before the name is cut: "Eb Standard (this s…" at 980 wide, P54.13)
        let name_max = name_right - tt.max.x - px(12.0);
        let name = match name.split_once(" (") {
            Some((short, _)) if text::width(&ctx, &name, Style::new(13.0, 700, th.text_2)) > name_max => {
                short.to_string()
            }
            _ => name,
        };
        txt(
            &p,
            &name,
            pos2(name_right, hy),
            13.0,
            th.text_2,
            700,
            Align2::RIGHT_CENTER,
            Some(name_max),
        );
        let m = self.tuner_midi;
        // (P37.6b, D136: measured as the header's readout, cents to the nearest note; a string more than half a
        // semitone off says so in semitones, where it read "+203¢"; P48.1: a string clicked is tuned to, however far)
        let reading = m.map(|m| match self.tuner_lock {
            Some(i) => super::tuning::read_string(m, &targets, i),
            None => super::tuning::read(m, &targets),
        });
        // (while the song plays: against the notes due, and no string lit for "tune")
        let song = m.and_then(|m| self.tuner_in_song(m));
        let near = reading.as_ref().and_then(|r| r.string).filter(|_| song.is_none());
        if let Some(o) = &offer {
            let r = Rect::from_min_max(
                pos2(card.min.x + pad_x, card.max.y - pad_y - offer_h + px(8.0)),
                pos2(card.max.x - pad_x, card.max.y - pad_y),
            );
            self.draw_retune_card(ui, r, o);
        }
        let n = targets.len() as f32;
        let gap = px(6.0);
        let cw = (tw - gap * (n - 1.0)) / n.max(1.0);
        let row0 = card.min.y + pad_y + px(18.0) + px(10.0);
        let cy0 = if edit { row0 + arrow_h + px(3.0) } else { row0 };
        let mut step: Option<(usize, i32)> = None;
        // (the strings spelled as one tuning: Eb Ab Db, not Eb Ab C#, P53.3)
        let spelled = qrs_formats::model::open_names(&targets);
        for (i, tg) in targets.iter().enumerate() {
            let tname = qrs_formats::model::spelled_label(spelled[i], *tg);
            let r = Rect::from_min_size(
                pos2(whole(lx + i as f32 * (cw + gap)), cy0),
                vec2(whole(cw), px(28.0)),
            );
            let on = near == Some(i);
            let locked = self.tuner_lock == Some(i);
            if on || locked {
                paint::inset(&p, r, Some(9.0), 2.0, Fill::Base);
            } else {
                paint::raised(&p, r, Some(9.0), 3.0, Fill::Base, 0.0);
            }
            if locked {
                paint::ring(&p, r, Some(9.0), 1.5, th.accent, true);
            }
            let tcol = if on {
                th.accent_ink
            } else if string_colors_on() {
                STRING_PALETTE[string_slot(i, targets.len())]
            } else {
                th.text_2
            };
            txt(
                &p,
                &tname,
                center(r),
                12.0,
                tcol,
                800,
                Align2::CENTER_CENTER,
                None,
            );
            // a click on a string tunes to it alone (again: back to finding the string by itself)
            let kresp = interact(ui, r, ("tuner-string", i), Sense::click());
            if kresp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                self.tip = Some((
                    Tip::new(if locked {
                        "Back to finding the string by itself".to_string()
                    } else {
                        format!("Tune this string ({tname})")
                    }),
                    pos2(r.center().x, r.max.y + px(6.0) + if edit { arrow_h } else { 0.0 }),
                    Align2::CENTER_TOP,
                ));
            }
            if kresp.clicked() {
                self.tuner_lock = if locked { None } else { Some(i) };
            }
            if !edit {
                continue;
            }
            for (dir, ay, icon) in [(1, row0, Icon::Up), (-1, cy0 + px(28.0) + px(3.0), Icon::Down)] {
                let ar = Rect::from_min_size(pos2(r.min.x, ay), vec2(r.width(), arrow_h));
                let aresp = interact(ui, ar, ("tuner-step", i, dir), Sense::click());
                paint::pill(&p, ar, if aresp.hovered() { th.caption } else { th.tick });
                icons::icon(&p, icon, ar.center(), 10.0, th.base);
                if aresp.hovered() {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
                if aresp.clicked() {
                    step = Some((i, dir));
                }
            }
        }
        if let Some((i, d)) = step {
            let mut t = targets.clone();
            // (from a low A under a 5-string's B to an octave over a guitar's high E)
            t[i] = (t[i] + d).clamp(21, 76);
            let song = self.song_tuner_targets().1;
            let label = qrs_analysis::pitch::note_label(t[i] as f64);
            self.tuner_custom = if t == song { None } else { Some(t) };
            self.say(format!("Tuner: string {} to {label}", targets.len() - i), "");
        }
        let below = if edit {
            cy0 + px(28.0) + px(3.0) + arrow_h
        } else {
            cy0 + px(28.0)
        };
        let gauge = Rect::from_min_size(pos2(lx, below + px(6.0)), vec2(tw, gauge_h));
        let base = gauge.max.y + px(4.0) + px(24.0); // the bottom row's baseline
        let (Some(m), Some(reading)) = (m, reading) else {
            if face == super::tuner_face::Face::Digital {
                knobs::arc_gauge(&p, gauge, None, th.text_2);
            } else {
                let rd = super::tuner_face::Reading {
                    cents: None,
                    in_tune: false,
                    heard: None,
                    semis: 0,
                };
                super::tuner_face::draw(&p, gauge, face, &mut self.tuner_anim, &rd);
            }
            self.text_base(
                &p,
                "play an open string",
                card.min.x + half(card.width()),
                base - px(4.0),
                14.0,
                th.caption,
                600,
                Align2::CENTER_TOP,
                None,
            );
            return card.max.y;
        };
        let cents = song.as_ref().map_or_else(|| reading.needle(), |s| s.cents);
        // (green only on a string: "+3¢ · not near a string" was green, the guitarist's review)
        let in_tune = song.as_ref().map_or_else(
            || reading.string.is_some() && reading.semis == 0 && cents.abs() <= 5.0,
            |s| s.right,
        );
        let col = match &song {
            _ if in_tune => th.hit,
            Some(s) if !s.out => th.text_2,
            _ => th.warn,
        };
        let heard = self.note_here(m);
        if face == super::tuner_face::Face::Digital {
            knobs::arc_gauge(&p, gauge, Some(cents as f32), col);
        } else {
            let rd = super::tuner_face::Reading {
                cents: Some(cents as f32),
                in_tune,
                heard: Some(&heard),
                semis: song.as_ref().map_or(reading.semis, |s| s.semis),
            };
            super::tuner_face::draw(&p, gauge, face, &mut self.tuner_anim, &rd);
        }
        // (the pedal and the lamps show the note themselves)
        let label_w = if face.shows_note() {
            0.0
        } else {
            self.text_base(&p, &heard, lx, base, 26.0, th.text, 800, Align2::LEFT_TOP, None);
            text::width(&ctx, &heard, Style::new(26.0, 800, th.text))
        };
        let no_tune_up = offer.as_ref().is_some_and(|o| o.k > 0);
        self.text_base(
            &p,
            &song.map_or_else(|| reading.verdict(no_tune_up), |s| s.words),
            card.max.x - pad_x,
            base,
            14.0,
            col,
            800,
            Align2::RIGHT_TOP,
            Some(tw - label_w - px(12.0)),
        );
        card.max.y
    }

    /// The tuning card's offer for the song as it sounds now (the tuner on "this song"'s tuning, not hidden).
    pub(super) fn retune_offer(&self) -> Option<super::tuning::Offer> {
        if self.retune_hidden || self.tuner_custom.is_some() {
            return None;
        }
        super::tuning::offer(
            &self.chart.arr.tuning,
            self.chart.arr.is_bass,
            self.mixer.pitch,
            qrs_audio::stretch::MAX_SEMITONES,
        )
    }

    /// The tuning card's words, wrapped to a card `w` wide.
    fn retune_lines(ctx: &egui::Context, o: &super::tuning::Offer, w: f32) -> (Vec<String>, Style) {
        let st = Style::new(12.0, 600, t().text_2);
        (text::wrap(ctx, &o.words(), st, w - px(24.0) - px(20.0)), st)
    }

    /// The tuning card's height at `w` wide: its wrapped words, a gap, the key.
    fn retune_card_h(ctx: &egui::Context, o: &super::tuning::Offer, w: f32) -> f32 {
        let (lines, st) = Self::retune_lines(ctx, o, w);
        px(16.0) + lines.len() as f32 * text::line_height(ctx, st) + px(6.0) + px(30.0)
    }

    /// The tuning card in `r`: the line, the key that shifts the song, a × that hides it for this song.
    fn draw_retune_card(&mut self, ui: &Ui, r: Rect, o: &super::tuning::Offer) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        paint::inset(&p, r, Some(12.0), 2.0, Fill::Base);
        let inner = r.shrink2(vec2(px(12.0), px(8.0)));
        let close = Rect::from_center_size(
            pos2(inner.max.x - px(6.0), inner.min.y + px(7.0)),
            Vec2::splat(px(18.0)),
        );
        let mut ly = inner.min.y;
        let (lines, st) = Self::retune_lines(&ctx, o, r.width());
        for l in &lines {
            ly = text::draw(&p, l, pos2(inner.min.x, ly), Align2::LEFT_TOP, st, None)
                .max
                .y;
        }
        let cresp = interact(ui, close, "retune-close", Sense::click());
        icons::icon(
            &p,
            Icon::X,
            close.center(),
            11.0,
            if cresp.hovered() { th.text } else { th.caption },
        );
        if cresp.clicked() {
            self.retune_hidden = true;
            self.acts.push("tuning:ok".into());
        }
        cresp.tip("Hide this for the song");
        let label = o.key();
        let bw = qrs_ui::widgets::button_width(&ctx, &label, "", 12.0, false).min(inner.width());
        let b = Rect::from_min_size(pos2(inner.min.x, inner.max.y - px(30.0)), vec2(bw, px(30.0)));
        if qrs_ui::widgets::button(
            ui,
            b,
            "retune-shift",
            &label,
            "",
            qrs_ui::widgets::ButtonStyle {
                size: 12.0,
                r: Some(10.0),
                ..Default::default()
            },
        )
        .tip(
            self.instrument.say(
                "Shifts the song's pitch (and the scoring) to match your guitar; the tab stays as written",
            ),
        )
        .clicked()
        {
            self.acts.push(format!("pitch_to:{}", o.to_pitch));
        }
    }

    /// The highway's lyric band (P54.21, D356, owner request): RS's karaoke line over the stage at the top of the
    /// highway, in the full screen too. The line being sung (sung syllables lit, the one being sung in the accent, two
    /// rows at most) and the next line under it, smaller and dim, centred under the toolbar: the words alone, no plate
    /// (P60.2, D865-D866), their colours picked by the sky behind them and haloed in the other tone. It keeps above the
    /// highway's far end (`sky`) and, in the full screen, left of the score, so it never covers a lane, the hit line or
    /// the score. Nothing with the band off (`hw_lyrics`), in a song without lyrics, in an instrumental gap or where
    /// there's no room for one row.
    pub(super) fn draw_hw_lyrics(&mut self, ui: &Ui, well: Rect, sky: f32, now: f64, avoid: Option<Rect>) {
        if !self.hw_lyrics || self.lyrics.is_empty() {
            return;
        }
        let sung = lyrics::sung_at(&self.lyrics, &self.lyric_starts, now);
        let Some(m) = sung.main.map(|i| &self.lyrics[i]) else {
            return;
        };
        let ctx = ui.ctx().clone();
        let th = t();
        let ink = LyricInk::on(self.highway.sky_ground(), th.accent, th.accent_ink);
        let p = ui.painter().with_clip_rect(well);
        let r = keep_left_of(
            keep_right_of(
                hw_lyric_room(well, sky, self.dock(super::dock::Page::Highway).rects()),
                avoid,
            ),
            // (the size card, while it's open: it covered the line's end, R1 L9)
            self.size_pop_rect.is_positive().then_some(self.size_pop_rect),
        );
        let (pad_x, pad_y) = (px(6.0), px(7.0));
        let avail_w = r.width().min(px(760.0)) - 2.0 * pad_x;
        let (size, line_h) = if well.height() >= px(480.0) {
            (22.0, px(30.0))
        } else {
            (18.0, px(25.0))
        };
        let (n_size, n_h) = (15.0, px(22.0));
        let room = r.height() - 2.0 * pad_y;
        if avail_w < px(160.0) || room < line_h {
            return;
        }
        let max_rows = if room >= 2.0 * line_h + n_h { 2 } else { 1 };
        // the sung line on one row at its size, or down to 85% of it, before it breaks (R1 M18)
        let size = [1.0f32, 0.925, 0.85]
            .into_iter()
            .map(|k| size * k)
            .find(|&s| karaoke_rows(&ctx, m, s, avail_w, 2, now).len() == 1)
            .unwrap_or(size * 0.85);
        let rows = karaoke_rows(&ctx, m, size, avail_w, max_rows, now);
        let used = rows.len() as f32 * line_h;
        let next = sung
            .line
            .and(sung.next)
            .map(|n| self.lyrics[n].text().trim().to_string())
            .filter(|n| !n.is_empty());
        let cx = snap_px(r.center().x);
        let top0 = r.min.y + pad_y;
        let top = top0 + half(line_h - px(size + 4.0));
        paint_karaoke(
            &p,
            m,
            &rows,
            sung.line.is_some(),
            (cx, top),
            (size, line_h),
            now,
            avail_w,
            &ink,
        );
        if let Some(n) = next {
            // never cut: smaller (to 85%), then in two lines; not shown when there's no room for it whole
            let width = |s: &str, size: f32| text::width(&ctx, s, Style::new(size, 700, ink.to_come));
            let n_size = [1.0f32, 0.925, 0.85]
                .into_iter()
                .map(|k| n_size * k)
                .find(|&s| width(&n, s) <= avail_w)
                .unwrap_or(n_size * 0.85);
            let lines = whole_words(&n, |s| width(s, n_size) <= avail_w);
            if let Some(lines) = lines.filter(|l| l.len() <= 2 && room >= used + l.len() as f32 * n_h) {
                for (k, line) in lines.iter().enumerate() {
                    let at = pos2(cx, top0 + used + px(2.0) + k as f32 * n_h);
                    halo(&p, line, at, n_size, 700, Align2::CENTER_TOP, None, &ink);
                    txt(&p, line, at, n_size, ink.to_come, 700, Align2::CENTER_TOP, None);
                }
            }
        }
    }

    /// The folded score's few words (P54.21, the dock's pill since P54.33): "12,345 · 87%", "no input" or "–".
    pub(super) fn score_summary(&self) -> String {
        let c = self.scorer.counts();
        if !self.has_input() {
            "no input".to_string()
        } else if c.judged() > 0 {
            format!(
                "{}  ·  {}%",
                crate::home::group_digits(self.scorer.score() as usize),
                (self.scorer.accuracy() * 100.0).round_ties_even() as i64
            )
        } else {
            "–".to_string()
        }
    }

    /// Accuracy as a ring; the score with its multiplier and streak, the counts, and your best three runs along the
    /// bottom (a practice run says why it won't be saved). The dock's score card, and the Live page's Score card when
    /// it's open (always the whole of it, P60.1, D862: hovering changes nothing; folded, its strip says the score).
    pub(super) fn draw_score_tile(
        &mut self,
        ui: &Ui,
        st: &AppState,
        x: f32,
        y: f32,
        w: f32,
        lifting: bool,
    ) -> f32 {
        let _steady = qrs_ui::text::steady();
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let c = self.scorer.counts();
        let (pad_x, pad_y) = (px(16.0), px(14.0));
        let top = st.userdata.top(&self.ids, &self.part_name);
        let practice = !self.run_scored || !self.at_max_settings();
        if !self.has_input() {
            let card = Rect::from_min_size(pos2(x, y), vec2(w, px(72.0)));
            self.tile_card(&p, card, lifting);
            caps(
                &p,
                "SCORE",
                pos2(card.min.x + pad_x, card.min.y + pad_y),
                12.0,
                Align2::LEFT_TOP,
                None,
            );
            let r = txt(
                &p,
                "Scoring is off: no input",
                pos2(card.min.x + pad_x, card.min.y + pad_y + px(24.0)),
                13.0,
                th.caption,
                500,
                Align2::LEFT_TOP,
                None,
            );
            keycap(
                &p,
                "F2",
                on_px(pos2(r.max.x + px(10.0), center(r).y)),
                Align2::LEFT_CENTER,
                11.0,
                CapOn::Material,
            );
            return card.max.y;
        }
        let ring_d = px(96.0);
        let mut lines: Vec<String> = Vec::new();
        let mut line_col = th.warn;
        let box_h = if practice {
            let why = if self.nbn {
                "note by note"
            } else if self.mastery < 0.999 {
                "below 100% difficulty"
            } else if (self.speed() - 1.0).abs() > 1e-6 {
                "slowed down"
            } else {
                "changed mid-song"
            };
            let then = if self.nbn {
                "W turns it off"
            } else {
                "restart at 100% to score"
            };
            // a whole run below 100% is kept as the best at its speed and difficulty (P54.9): said calmly
            let kept = self.run_scored && !self.nbn;
            let line = if kept {
                let (sp, lv) = (
                    (self.speed() * 100.0).round() as i64,
                    (self.run_level() * 100.0).round() as i64,
                );
                let at = super::progress::setting(sp as u32, lv as u32);
                let key = self.history_key();
                let best = self
                    .practice
                    .bests(&key)
                    .iter()
                    .find(|b| b.speed as i64 == sp && b.level as i64 == lv)
                    .map(|b| b.acc);
                // ("kept as": the run's level rounded down to a tenth, D467, so it can read lower than the Teacher's
                // level; said as what it's filed under, not as a second difficulty, round 3)
                match best {
                    Some(b) => format!(
                        "Kept as a run at {at}: best there {}%",
                        (b * 100.0).round() as i64
                    ),
                    None => format!("Kept as a run at {at}"),
                }
            } else {
                format!("Practice run ({why}): not saved  ·  {then}")
            };
            if kept {
                line_col = th.text_2;
            }
            lines = text::wrap(
                &ctx,
                &line,
                Style::new(12.0, 700, if kept { th.text_2 } else { th.warn }),
                w - 2.0 * pad_x - px(24.0),
            )
            .into_iter()
            .take(2)
            .collect();
            px(14.0) + lines.len() as f32 * practice_step(&ctx)
        } else {
            px(30.0)
        };
        let card = Rect::from_min_size(pos2(x, y), vec2(w, pad_y + ring_d + px(10.0) + box_h + pad_y));
        self.tile_card(&p, card, lifting);
        let (lx, rx) = (card.min.x + pad_x, card.max.x - pad_x);
        let rc = pos2(lx + half(ring_d), card.min.y + pad_y + half(ring_d));
        let judged = c.judged();
        let acc = self.scorer.accuracy();
        let lit = if judged > 0 { acc as f32 } else { 0.0 };
        // on a streak the whole card is molten glass, the ring a tube of the same melt (P62.8); in a full screen it
        // fills the card's plate
        let streak = self.shot_streak.unwrap_or(self.scorer.streak);
        let look = self.melt_look(&ctx);
        let light = !qrs_ui::theme::is_dark();
        let calm = self.melt_dock.is_some_and(|d| d.1);
        // (the plain ring first: the glass covers it as it comes, the tube takes its place)
        knobs::ring_gauge(&p, rc, 40.0, 8.0, lit, None);
        let (plate, radius) = self.melt_dock.map_or((card, 18.0), |d| (d.0, 22.0));
        self.melt.card(
            &p,
            &molten::Card {
                kind: molten::Kind::Open,
                rect: plate,
                radius,
                words: rc.x + half(ring_d) - plate.min.x,
                foot: pad_y + ring_d + px(10.0) + card.min.y - plate.min.y,
                light,
                calm,
            },
        );
        let band = knobs::ring_band(ctx.pixels_per_point(), rc, 40.0, 8.0, lit);
        self.melt.ring(&p, &band, th.accent, light, calm);
        let ink = molten::ink(&look, light);
        let warm = |base, to| molten::tint(base, to, look.glass);
        let caption = warm(th.caption, ink.caption);
        let text_c = warm(th.text, ink.strong);
        // (a recess in the glass: the BEST row, the multiplier)
        let recess = |r: Rect, radius: f32| {
            if look.lit() {
                let c = if light { [252, 240, 226] } else { [17, 8, 8] };
                let k = look.glass * if light { 0.78 } else { 0.89 };
                let a = (k * 255.0) as u8;
                p.rect_filled(
                    r,
                    px(radius),
                    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a),
                );
            }
        };
        txt(
            &p,
            &if judged > 0 {
                format!("{}%", (acc * 100.0).round_ties_even() as i64)
            } else {
                "–".into()
            },
            pos2(rc.x, rc.y - px(5.0)),
            21.0,
            text_c,
            800,
            Align2::CENTER_CENTER,
            None,
        );
        txt(
            &p,
            "accuracy",
            pos2(rc.x, rc.y + px(14.0)),
            10.0,
            caption,
            700,
            Align2::CENTER_CENTER,
            None,
        );
        let cx0 = lx + ring_d + px(16.0);
        let ty = card.min.y + pad_y;
        caps_in(
            &p,
            "SCORE",
            pos2(cx0, ty + px(8.0)),
            12.0,
            caption,
            Align2::LEFT_CENTER,
            None,
        );
        if !practice {
            let sr = txt(
                &p,
                &streak.to_string(),
                pos2(card.max.x - px(CLOSE_SLOT), ty + px(8.0)),
                12.0,
                warm(th.text, ink.heat),
                800,
                Align2::RIGHT_CENTER,
                None,
            );
            txt(
                &p,
                "streak",
                pos2(sr.min.x - px(6.0), ty + px(8.0)),
                12.0,
                warm(if light { th.text_2 } else { th.caption }, ink.heat),
                500,
                Align2::RIGHT_CENTER,
                None,
            );
        }
        let r = self.text_base(
            &p,
            &crate::home::group_digits(self.scorer.score() as usize),
            cx0,
            ty + px(48.0),
            28.0,
            if practice {
                warm(th.text_2, ink.caption)
            } else {
                text_c
            },
            800,
            Align2::LEFT_TOP,
            Some(rx - cx0),
        );
        // the multiplier (x2 at 10, x3 at 20, x4 at 30: the streak's first tiers, D113, D144), a small recessed badge
        // beside the score in the streak's heat; a practice run has no score, so no multiplier
        let mult = qrs_analysis::detect::multiplier(streak);
        if mult > 1 && !practice {
            let label = format!("×{mult}");
            let tw = text::width(&ctx, &label, Style::new(13.0, 800, th.text));
            let badge = Rect::from_min_size(
                pos2(whole(r.max.x + px(8.0)), whole(ty + px(31.0))),
                vec2(whole(tw + px(12.0)), px(20.0)),
            );
            if badge.max.x <= rx {
                paint::inset(&p, badge, Some(7.0), 2.0, Fill::Base);
                recess(badge, 7.0);
                txt(
                    &p,
                    &label,
                    center(badge),
                    13.0,
                    warm(th.accent_ink, ink.heat),
                    800,
                    Align2::CENTER_CENTER,
                    None,
                );
            }
        }
        let colw = (rx - cx0) / 3.0;
        let col_max = whole(colw) - px(4.0);
        for (i, (val, col, label)) in [
            (c.hit, warm(th.hit, ink.hit), "hit"),
            // ("late/early" was cut to "late/ea…" at 980 wide: the short word when it doesn't fit, P54.13)
            (
                c.late + c.early,
                warm(th.late, ink.late),
                if text::width(&ctx, "late/early", Style::new(11.0, 500, th.caption)) <= col_max {
                    "late/early"
                } else {
                    "late"
                },
            ),
            (c.miss, warm(th.miss, ink.miss), "missed"),
        ]
        .iter()
        .enumerate()
        {
            let xx = whole(cx0 + i as f32 * colw);
            txt(
                &p,
                &val.to_string(),
                pos2(xx, ty + px(58.0)),
                15.0,
                *col,
                800,
                Align2::LEFT_TOP,
                Some(col_max),
            );
            txt(
                &p,
                label,
                pos2(xx, ty + px(78.0)),
                11.0,
                caption,
                500,
                Align2::LEFT_TOP,
                Some(col_max),
            );
        }
        let bx = Rect::from_min_size(
            pos2(lx, card.min.y + pad_y + ring_d + px(10.0)),
            vec2(rx - lx, box_h),
        );
        paint::inset(&p, bx, Some(10.0), 2.0, Fill::Base);
        recess(bx, 10.0);
        if practice {
            let mut yy = bx.min.y + px(7.0);
            for ln in &lines {
                txt(
                    &p,
                    ln,
                    pos2(bx.min.x + px(12.0), yy),
                    12.0,
                    line_col,
                    700,
                    Align2::LEFT_TOP,
                    Some(bx.width() - px(24.0)),
                );
                yy += practice_step(&ctx);
            }
            return card.max.y;
        }
        let bcy = center(bx).y;
        let bxx = caps_in(
            &p,
            "BEST",
            pos2(bx.min.x + px(12.0), bcy),
            10.0,
            caption,
            Align2::LEFT_CENTER,
            None,
        )
        .max
        .x + px(14.0);
        let end = bx.max.x - px(12.0);
        if top.is_empty() {
            txt(
                &p,
                "none yet: finish the song to set one",
                pos2(bxx, bcy),
                12.0,
                caption,
                500,
                Align2::LEFT_CENTER,
                Some(end - bxx),
            );
            return card.max.y;
        }
        // the best runs, repeats folded (three "38,900" said no more than one), each after its place in small
        // letters ("2nd", "3rd") so the row reads (P37.6d: "38,900 · 84%  38,900  38,900" had no labels)
        let runs = super::runstats::collapse_runs(&top);
        let first = format!(
            "{}{}",
            crate::home::group_digits(runs[0].run.score as usize),
            runs[0]
                .run
                .acc
                .map(|a| format!("  ·  {}%", (a * 100.0).round_ties_even() as i64))
                .unwrap_or_default()
        );
        let fr = txt(
            &p,
            &first,
            pos2(bxx, bcy),
            12.0,
            warm(th.accent_ink, ink.best),
            800,
            Align2::LEFT_CENTER,
            Some(end - bxx),
        );
        let mut xx = whole(fr.max.x + px(14.0));
        for (k, run) in runs.iter().enumerate().skip(1) {
            let place = super::runstats::ordinal(k + 1);
            let score = crate::home::group_digits(run.run.score as usize);
            let need = text::width(&ctx, &place, Style::new(10.0, 600, th.caption))
                + px(6.0)
                + text::width(&ctx, &score, Style::new(12.0, 700, th.text_2));
            if xx + need > end {
                break;
            }
            let pr = txt(
                &p,
                &place,
                pos2(xx, bcy),
                10.0,
                caption,
                600,
                Align2::LEFT_CENTER,
                None,
            );
            let rr = txt(
                &p,
                &score,
                pos2(whole(pr.max.x + px(6.0)), bcy),
                12.0,
                warm(th.text_2, ink.caption),
                700,
                Align2::LEFT_CENTER,
                None,
            );
            xx = whole(rr.max.x + px(14.0));
        }
        card.max.y
    }
}

/// A tile header's forms, longest first, for `text::first_fit` (P54.36, D546): each of `kinds` ("NEW SHAPE", "NEW")
/// with `when` ("IN 0.7s"), then the shortest kind with the time alone ("NEW  ·  0.7s"), then the time alone.
/// Where the Note tile's lines start beside the big note at `lx` (P57.19, J1): after a slot as wide as "G#5", so
/// "B3", "Ab3" and "G#5" leave them in place; only a wider label pushes them.
pub fn note_lines_x(ctx: &egui::Context, lx: f32, big: &str) -> f32 {
    let st = Style::new(40.0, 800, t().text);
    lx + text::width(ctx, big, st).max(text::width(ctx, "G#5", st)) + px(12.0)
}

pub fn head_forms(kinds: &[&str], when: &str) -> Vec<String> {
    if when.is_empty() {
        return kinds.iter().map(|k| k.to_string()).collect();
    }
    let mut out: Vec<String> = kinds.iter().map(|k| format!("{k}  ·  {when}")).collect();
    let bare = when
        .strip_prefix("IN ")
        .or_else(|| when.strip_prefix("in "))
        .unwrap_or(when);
    if bare != when
        && let Some(k) = kinds.last()
    {
        out.push(format!("{k}  ·  {bare}"));
    }
    out.push(bare.to_string());
    out
}

/// Where a chord name breaks onto two lines (P54.36, D545): before its bass ("Dsus4" / "/F#"), else before a word-like
/// suffix ("A7" / "sus4", "C" / "maj7"), else at a space ("Position" / "12"); None for a name that has no such place.
pub fn name_break(name: &str) -> Option<(&str, &str)> {
    let at = name.find('/').filter(|&i| i > 0).or_else(|| {
        ["sus", "add", "maj", "dim", "aug", "no", "("]
            .iter()
            .filter_map(|w| name.find(w).filter(|&i| i > 0))
            .min()
    });
    if let Some(i) = at {
        return Some((&name[..i], &name[i..]));
    }
    name.split_once(' ').map(|(a, b)| (a, b.trim_start()))
}

/// How a chord name is shown in `max_w` (P54.36, D545): at `st`'s size if it fits, else smaller down to `min_one`,
/// else on two lines (at `name_break`) at the largest size from `min_one` down to `min_two` they fit, else at `min_one`
/// cut. Returns the size and the lines.
pub fn name_lines(
    ctx: &egui::Context,
    name: &str,
    st: Style,
    max_w: f32,
    min_one: f32,
    min_two: f32,
) -> (f32, Vec<String>) {
    if let Some(size) = text::fit_size(ctx, name, st, max_w, min_one) {
        return (size, vec![name.to_string()]);
    }
    if let Some((a, b)) = name_break(name) {
        let wide = if text::width(ctx, a, st) >= text::width(ctx, b, st) {
            a
        } else {
            b
        };
        let two = Style { size: min_one, ..st };
        if let Some(size) = text::fit_size(ctx, wide, two, max_w, min_two) {
            return (size, vec![a.to_string(), b.to_string()]);
        }
    }
    let one = Style { size: min_one, ..st };
    (min_one, vec![text::fit(ctx, name, one, max_w)])
}

/// A lyric line laid out in at most `max` rows `width` wide at `size` (the rows holding the syllable being sung):
/// each row's syllables with their widths, in the Python app's pixels.
fn karaoke_rows(
    ctx: &egui::Context,
    line: &qrs_formats::lyrics::Line,
    size: f32,
    width: f32,
    max: usize,
    now: f64,
) -> Vec<Vec<(usize, f64)>> {
    let st = Style::new(size, 800, t().text);
    let widths: Vec<f64> = line
        .syllables
        .iter()
        .map(|s| ipx(text::width(ctx, &s.text, st)))
        .collect();
    let rows = lyrics::wrap_syllables(line, &widths, ipx(width));
    let shown = lyrics::rows_in_view(line, &rows, max, now);
    rows[shown]
        .iter()
        .map(|r| r.clone().map(|i| (i, widths[i])).collect())
        .collect()
}

/// Paints `rows` of a lyric line, each centred on `cx`, the first's top at `top`, `line_h` apart: syllables sung
/// lit, the one being sung in the accent, those to come dim (`sung` false, the line after a gap: all dim), in `ink`'s
/// colours for the highway's stage with a halo (P60.2), every halo laid before any word so none covers a neighbour.
#[allow(clippy::too_many_arguments)]
fn paint_karaoke(
    p: &Painter,
    line: &qrs_formats::lyrics::Line,
    rows: &[Vec<(usize, f64)>],
    sung: bool,
    (cx, top): (f32, f32),
    (size, line_h): (f32, f32),
    now: f64,
    clip_w: f32,
    ink: &LyricInk,
) {
    let (lit, dim, hot) = (ink.sung, ink.to_come, ink.now);
    let mut words = Vec::new();
    let mut yy = top;
    for r in rows {
        let mut xx = ipx(cx) - r.iter().map(|p| p.1).sum::<f64>() / 2.0;
        for &(i, wd) in r {
            let syl = &line.syllables[i];
            let col = if !sung {
                dim
            } else if syl.time <= now && now < syl.end {
                hot
            } else if syl.time <= now {
                lit
            } else {
                dim
            };
            words.push((syl.text.as_str(), pos2(pixels(xx.trunc() as f32), yy), col));
            xx += wd;
        }
        yy += line_h;
    }
    for &(s, at, _) in &words {
        halo(p, s, at, size, 800, Align2::LEFT_TOP, Some(clip_w), ink);
    }
    for (s, at, col) in words {
        txt(p, s, at, size, col, 800, Align2::LEFT_TOP, Some(clip_w));
    }
}

/// A word's halo over the stage (P60.2, D866): the word in the halo's tone, offset round it, a tight ring then a
/// soft, wider one, so it reads on anything under it with no plate.
#[allow(clippy::too_many_arguments)]
fn halo(
    p: &Painter,
    s: &str,
    pos: Pos2,
    size: f32,
    weight: u16,
    anchor: Align2,
    clip_w: Option<f32>,
    k: &LyricInk,
) {
    let ring = |r: f32, n: usize, a: f32| {
        for i in 0..n {
            let ang = i as f32 * std::f32::consts::TAU / n as f32;
            let off = vec2(ang.cos(), ang.sin()) * px(r);
            let col = Color32::from_rgba_unmultiplied(
                k.halo.r(),
                k.halo.g(),
                k.halo.b(),
                (a.clamp(0.0, 1.0) * 255.0).round() as u8,
            );
            crate::library::txt(p, s, at(pos) + off, size, col, weight, anchor, clip_w);
        }
    };
    ring(2.8, 12, k.halo_a * 0.12);
    ring(1.4, 8, k.halo_a * 0.42);
}

/// Where the highway's lyric band may go (P54.21, D356): under the toolbar (12 + 36 + 10 from the well's top), above
/// the highway's far end (`sky`, 10 clear of it), 16 in from the well's sides and, in the full screen, left of the
/// dock's cards along the top (`dock`, P54.33).
pub(super) fn hw_lyric_room(well: Rect, sky: f32, dock: impl Iterator<Item = Rect>) -> Rect {
    let top = well.min.y + px(12.0 + 36.0 + 10.0);
    let right = dock
        .filter(|r| r.min.y < sky)
        .map(|r| r.min.x - px(16.0))
        .fold(well.max.x - px(16.0), f32::min);
    Rect::from_min_max(
        pos2(well.min.x + px(16.0), top),
        pos2(right.max(well.min.x + px(16.0)), (sky - px(10.0)).max(top)),
    )
}

/// The lyric band's room with a card at its left (the highway's marks card, paused) kept out: it starts right of
/// the card where they share rows (0.6.0 QA: the card covered the start of the line).
pub(super) fn keep_right_of(room: Rect, card: Option<Rect>) -> Rect {
    match card {
        Some(c) if c.min.y < room.max.y && c.max.y > room.min.y => {
            let left = (c.max.x + px(16.0)).min(room.max.x);
            Rect::from_min_max(pos2(left.max(room.min.x), room.min.y), room.max)
        }
        _ => room,
    }
}

/// The room with a card at its right kept out (it ends left of the card where they share rows).
fn keep_left_of(room: Rect, card: Option<Rect>) -> Rect {
    match card {
        Some(c) if c.min.y < room.max.y && c.max.y > room.min.y && c.max.x > room.center().x => {
            let right = (c.min.x - px(16.0)).max(room.min.x);
            Rect::from_min_max(room.min, pos2(right.min(room.max.x), room.max.y))
        }
        _ => room,
    }
}

/// `s` as lines that `fits`, broken between words only; None when a word alone doesn't fit.
fn whole_words(s: &str, fits: impl Fn(&str) -> bool) -> Option<Vec<String>> {
    let mut lines: Vec<String> = Vec::new();
    for w in s.split_whitespace() {
        if !fits(w) {
            return None;
        }
        match lines.last_mut() {
            Some(l) if fits(&format!("{l} {w}")) => {
                l.push(' ');
                l.push_str(w);
            }
            _ => lines.push(w.to_string()),
        }
    }
    Some(lines)
}

/// A length or position (points) on a whole pixel.
fn snap_px(v: f32) -> f32 {
    pixels(to_px(v).round() as f32)
}

/// From one line of the practice run's note to the next.
fn practice_step(ctx: &egui::Context) -> f32 {
    text::line_step(ctx, Style::new(12.0, 700, t().text_2), px(16.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R1 M18: the next lyric line breaks between words or isn't shown, never cut.
    #[test]
    fn a_line_breaks_between_words_only() {
        let fits = |s: &str| s.chars().count() <= 12;
        assert_eq!(
            whole_words("but you're still on my mind", fits),
            Some(vec!["but you're".into(), "still on my".into(), "mind".into()])
        );
        assert_eq!(whole_words("supercalifragilistic", fits), None);
    }

    fn cfg(tiles: Value, collapsed: Value) -> Config {
        let mut c = Config::default();
        c.set("tiles", tiles);
        c.set("tiles_collapsed", collapsed);
        c
    }

    #[test]
    fn the_lyric_band_keeps_right_of_the_marks_card() {
        let well = Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 750.0));
        let room = hw_lyric_room(well, 400.0, std::iter::empty());
        // the paused highway's marks card: top left, down past the band's top
        let card = Rect::from_min_size(pos2(16.0, 16.0), vec2(360.0, 160.0));
        let r = keep_right_of(room, Some(card));
        assert!(r.min.x >= card.max.x + 16.0, "starts right of the card: {r:?}");
        assert_eq!((r.max.x, r.min.y, r.max.y), (room.max.x, room.min.y, room.max.y));
        assert!(!r.intersects(card));
        // no card, or one that ends above the band: the band keeps its room
        assert_eq!(keep_right_of(room, None), room);
        let high = Rect::from_min_size(pos2(16.0, 0.0), vec2(360.0, room.min.y - 1.0));
        assert_eq!(keep_right_of(room, Some(high)), room);
        // a card as wide as the well leaves an empty room (the band then stays hidden), never an inverted one
        let wide = Rect::from_min_size(pos2(0.0, 16.0), vec2(1100.0, 160.0));
        let r = keep_right_of(room, Some(wide));
        assert!(r.width() >= 0.0 && r.width() < 1.0);
    }

    #[test]
    fn a_tile_hidden_before_shows_folded() {
        // (hidden with the old close key: off in "tiles")
        let mut c = cfg(json!([["score", false], ["note", true]]), json!([]));
        assert!(collapsed_in(&c, "score"), "folded");
        assert!(!collapsed_in(&c, "note"));
        // opening it clears the old off for good
        set_collapsed_in(&mut c, "score", false);
        assert!(!collapsed_in(&c, "score"));
        assert!(bit_in(&c, "score"));
        // folding it again is a fold, not an off
        set_collapsed_in(&mut c, "score", true);
        assert!(collapsed_in(&c, "score") && bit_in(&c, "score"));
    }

    #[test]
    fn the_tile_switch_folds_and_opens() {
        let mut c = cfg(json!([["score", true]]), json!([]));
        action_in(&mut c, "tile:score");
        assert!(collapsed_in(&c, "score"));
        action_in(&mut c, "tile:score");
        assert!(!collapsed_in(&c, "score"));
        // an old off opens with it
        let mut c = cfg(json!([["shapes", false]]), json!([]));
        action_in(&mut c, "tile:shapes");
        assert!(!collapsed_in(&c, "shapes") && bit_in(&c, "shapes"));
        // moving keeps each tile's bit
        let mut c = cfg(json!([["shapes", false], ["score", true]]), json!([]));
        action_in(&mut c, "tiledown:shapes");
        let o = order_in(&c);
        let i = o.iter().position(|x| x.0 == "shapes").unwrap();
        assert!(!o[i].1 && o[i - 1].0 == "score");
    }

    fn keys(c: &Config) -> Vec<&'static str> {
        order_in(c).iter().map(|o| o.0).collect()
    }

    /// P60.1 (D861): a list saved before the setting-up cards moved (no Input or Output in it; the Rig's and the
    /// Tuner's entries left from when they were tiles, P57.16) reads as the play cards in their saved order, then
    /// Tuner, Input, Rig, Output in their first order; the old entries' bits are kept for an older build, and a key
    /// this build doesn't know (a newer one's card) stays at the end when the list is written.
    #[test]
    fn an_old_list_gets_the_setup_cards_after_the_play_ones() {
        let mut c = cfg(
            json!([
                ["board", true],
                ["score", true],
                ["tuner", false],
                ["note", true],
                ["later", true],
                ["lyrics", true]
            ]),
            json!([]),
        );
        assert_eq!(
            keys(&c),
            [
                "score", "note", "teacher", "shapes", "tuner", "input", "board", "output"
            ]
        );
        // (the Tuner's old off isn't a fold: its fold is setup_folded, none in a config from then: `keep_player_look`)
        c.set("setup_folded", json!([]));
        assert!(!collapsed_in(&c, "tuner") && !collapsed_in(&c, "board"));
        assert!(order_in(&c).contains(&("tuner", false)));
        c.set(crate::experimental::TEACHER, true);
        action_in(&mut c, "tiledown:score");
        let saved: Vec<(String, bool)> = c
            .get("tiles")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|i| (i[0].as_str().unwrap().to_string(), i[1].as_bool().unwrap()))
            .collect();
        assert_eq!(saved.len(), all_cards().count() + 2, "{saved:?}");
        // (the Lyrics card, gone since P62.9, is kept like any key this build doesn't know)
        assert_eq!(
            saved[saved.len() - 2..],
            [("later".to_string(), true), ("lyrics".to_string(), true)]
        );
        assert!(saved.contains(&("tuner".into(), false)) && saved.contains(&("board".into(), true)));
        assert_eq!(keys(&c)[..2], ["note", "score"]);
        assert_eq!(keys(&c)[4..], ["tuner", "input", "board", "output"], "unmoved");
        // no list at all: the first order
        assert!(
            keys(&Config::default())
                .iter()
                .copied()
                .eq(all_cards().map(|t| t.0))
        );
        assert!(tiles_are_default(&json!([["note", true], ["tuner", false]])));
        assert!(!tiles_are_default(c.get("tiles").unwrap()));
        assert_eq!(tile_label("board"), "Rig");
        assert_eq!(tile_label("tuner"), "Tuner");
    }

    /// P60.1 (D860): every card moves among all of them, play and setting-up cards mixed: the Tuner to the top, Note
    /// & chord under the Output; the order is saved and read back the same after a restart (the config's JSON).
    #[test]
    fn a_setup_card_moves_among_the_play_cards_and_is_kept() {
        let mut c = Config::default();
        c.set(crate::experimental::TEACHER, true);
        while keys(&c)[0] != "tuner" {
            action_in(&mut c, "tileup:tuner");
        }
        while keys(&c).last() != Some(&"note") {
            action_in(&mut c, "tiledown:note");
        }
        let want = [
            "tuner", "teacher", "shapes", "score", "input", "board", "output", "note",
        ];
        assert_eq!(keys(&c), want);
        // folding a setting-up card still goes to setup_folded, and the play cards' folds to tiles_collapsed
        c.set("setup_folded", json!([]));
        c.set("tiles_collapsed", json!([]));
        action_in(&mut c, "tile:input");
        action_in(&mut c, "tile:score");
        assert_eq!(c.get("setup_folded"), Some(&json!(["input"])));
        assert_eq!(c.get("tiles_collapsed"), Some(&json!(["score"])));
        // restart: the saved JSON read back
        let text = serde_json::to_string(c.get("tiles").unwrap()).unwrap();
        let mut back = Config::default();
        back.set("tiles", serde_json::from_str::<Value>(&text).unwrap());
        back.set("setup_folded", json!(["input"]));
        assert_eq!(keys(&back), want);
        assert!(collapsed_in(&back, "input") && !collapsed_in(&back, "tuner"));
        // a card missing from a new list (a later version's) goes in its first place, after its neighbour
        let mut part = Config::default();
        part.set(
            "tiles",
            json!([["output", true], ["input", true], ["note", true]]),
        );
        assert_eq!(
            keys(&part),
            [
                "output", "input", "board", "note", "teacher", "shapes", "score", "tuner"
            ]
        );
    }

    /// D1097: the Teacher switched off isn't in the column; the cards round it still move, and it has its place when
    /// it's switched on again.
    #[test]
    fn a_card_switched_off_keeps_its_place() {
        let mut c = Config::default();
        c.set(
            "tiles",
            json!([
                ["note", true],
                ["teacher", false],
                ["shapes", true],
                ["score", true]
            ]),
        );
        action_in(&mut c, "tileup:shapes"); // (over the note card, the one above it on screen)
        let play: Vec<&str> = keys(&c).into_iter().filter(|k| !is_setup_card(k)).collect();
        assert_eq!(play, ["shapes", "note", "teacher", "score"]);
        let bit = |c: &Config| order_in(c).iter().find(|o| o.0 == "teacher").map(|o| o.1);
        assert_eq!(bit(&c), Some(false));
        assert!(!in_use(&c, "teacher"));
        c.set(crate::experimental::TEACHER, true);
        assert!(in_use(&c, "teacher"));
    }

    /// D1116: a new user's column: the Score and the Rig open, the rest strips; opening one keeps the others folded.
    #[test]
    fn a_new_column_opens_the_score_and_the_rig() {
        let mut c = Config::default();
        let open = |c: &Config| -> Vec<&str> {
            keys(c)
                .into_iter()
                .filter(|k| *k != "teacher" && !collapsed_in(c, k))
                .collect()
        };
        assert_eq!(open(&c), ["score", "board"]);
        set_collapsed_in(&mut c, "shapes", false);
        assert_eq!(open(&c), ["shapes", "score", "board"]);
        set_collapsed_in(&mut c, "tuner", false);
        set_collapsed_in(&mut c, "score", true);
        assert_eq!(open(&c), ["shapes", "tuner", "board"]);
    }

    /// D490: the Shapes tile after Note & chord (the Teacher between the two, D471), folded for a new user (D1116) and
    /// where the column was already arranged (opening it then keeps it open).
    #[test]
    fn the_shapes_tile_is_folded_at_first_and_in_an_arranged_column() {
        let fresh = Config::default();
        let o = order_in(&fresh);
        let i = o.iter().position(|x| x.0 == "shapes").unwrap();
        assert_eq!((o[i - 2].0, o[i - 1].0), ("note", "teacher"));
        assert!(collapsed_in(&fresh, "shapes"));
        let mut old = cfg(json!([["note", true], ["score", true]]), json!([]));
        assert!(collapsed_in(&old, "shapes"));
        let o = order_in(&old);
        let i = o.iter().position(|x| x.0 == "shapes").unwrap();
        assert_eq!((o[i - 2].0, o[i - 1].0), ("note", "teacher"));
        set_collapsed_in(&mut old, "shapes", false);
        assert!(!collapsed_in(&old, "shapes"));
        // the tiles that came open before keep doing so; a tile added later would come folded (D601)
        let old = cfg(json!([["score", true]]), json!([]));
        assert!(!collapsed_in(&old, "teacher") && !collapsed_in(&old, "note"));
        assert!(!OPEN_WHEN_NEW.contains(&"shapes"));
    }
}

#[cfg(test)]
mod name_fit_tests {
    use super::*;

    #[test]
    fn a_chord_name_breaks_before_its_bass_or_suffix() {
        assert_eq!(name_break("A7sus4"), Some(("A7", "sus4")));
        assert_eq!(name_break("Dsus4/F#"), Some(("Dsus4", "/F#")));
        assert_eq!(name_break("Cmaj7"), Some(("C", "maj7")));
        assert_eq!(name_break("Gadd9"), Some(("G", "add9")));
        assert_eq!(name_break("Position 12"), Some(("Position", "12")));
        assert_eq!(name_break("Em7"), None);
        assert_eq!(name_break("/E"), None, "a bass alone has nothing before it");
    }

    /// J1 (P57.19): the Note tile's lines beside the big note don't jump sideways from note to note.
    #[test]
    fn the_note_tiles_line_stays_put() {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let x: Vec<f32> = ["B3", "Ab3", "G#5", "E2"]
            .iter()
            .map(|n| note_lines_x(&ctx, 100.0, n))
            .collect();
        assert!(x.iter().all(|v| (v - x[0]).abs() < 0.01), "{x:?}");
        // the lines are clear of the widest of them
        let st = Style::new(40.0, 800, t().text);
        assert!(x[0] >= 100.0 + text::width(&ctx, "Ab3", st) + 1.0);
        // and the header says when only for what's coming: no "NOW"
        assert_eq!(head_forms(&["NOTE"], ""), ["NOTE"]);
    }

    #[test]
    fn a_long_chord_name_shrinks_then_takes_two_lines_never_cut() {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let st = Style::new(34.0, 800, Color32::WHITE);
        let w = |s: &str, size: f32| text::width(&ctx, s, Style { size, ..st });
        // room for it: as it is
        assert_eq!(
            name_lines(&ctx, "A7sus4", st, 999.0, 22.0, 15.0),
            (34.0, vec!["A7sus4".to_string()])
        );
        // a little short: smaller, one line, whole
        let (size, lines) = name_lines(&ctx, "A7sus4", st, w("A7sus4", 28.0), 22.0, 15.0);
        assert_eq!(lines, ["A7sus4"]);
        assert!((22.0..34.0).contains(&size));
        // too narrow for one line at the floor: two lines, each whole in the room
        let room = w("sus4", 20.0) + 0.5;
        assert!(w("A7sus4", 22.0) > room);
        let (size, lines) = name_lines(&ctx, "A7sus4", st, room, 22.0, 15.0);
        assert_eq!(lines, ["A7", "sus4"]);
        assert!((15.0..=22.0).contains(&size));
        assert!(lines.iter().all(|l| w(l, size) <= room + 1e-3));
        // no room at all: cut at the floor (the last resort)
        let (size, lines) = name_lines(&ctx, "A7sus4", st, 10.0, 22.0, 15.0);
        assert_eq!(size, 22.0);
        assert!(lines[0].ends_with('…'));
    }

    #[test]
    fn a_tile_header_drops_whole_words() {
        assert_eq!(
            head_forms(&["NEW SHAPE", "NEW"], "IN 0.7s"),
            ["NEW SHAPE  ·  IN 0.7s", "NEW  ·  IN 0.7s", "NEW  ·  0.7s", "0.7s"]
        );
        assert_eq!(
            head_forms(&["NEXT SHAPE", "NEXT"], "AT 1:05"),
            ["NEXT SHAPE  ·  AT 1:05", "NEXT  ·  AT 1:05", "AT 1:05"]
        );
        assert_eq!(head_forms(&["SHAPE"], "NOW"), ["SHAPE  ·  NOW", "NOW"]);
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let st = Style::caps(12.0, Color32::WHITE);
        let forms = head_forms(&["NEXT SHAPE", "NEXT"], "IN 0.7 S");
        let refs: Vec<&str> = forms.iter().map(String::as_str).collect();
        let room = text::width(&ctx, "NEXT  ·  IN 0.7 S", st) + 0.5;
        assert_eq!(text::first_fit(&ctx, &refs, st, room), "NEXT  ·  IN 0.7 S");
    }
}
