//! Library screen (port of rsplay/libview.py): a sidebar of views (all songs, favourites, recently played, tunings,
//! playlists) under the app's pick (click it: dark or light), a searchable song list on one screen (the selected
//! song raised out of it, opening up with its cover and preview), a toolbar under it, and dialogs for choosing a
//! part and managing playlists. One row per song: a psarc and its converted feedpak share a row (PLAN.md section 5).
//!
//! Every layout number is the Python app's, in its whole pixels (`px(n)` = `int(n * s)`, `snap(v)` = `int(v)`), so
//! each edge lands on the pixel it has there.

use crate::textfield::{Edit, Field};
use qrs_ui::tip::TipExt;
use std::collections::HashMap;
use std::time::Instant;

use eframe::egui;
use egui::{Align2, Color32, Event, Key, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use qrs_ui::icons::{self, Icon};
use qrs_ui::keys::{CapOn, keycap, keycap_width};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::{self, fmt_time, t};
use qrs_ui::units::{self, pixels, px, to_px};
use qrs_ui::widgets::{self, ButtonStyle, RoundKind, button, button_width, interact};

use crate::state::{AppState, SongRef};

pub mod levels;
mod licks;

// -- the Python app's whole pixels ----------------------------------------------------------------------------------

/// The Python app's scale (1 until the app sets one).
pub fn scale() -> f64 {
    let s = units::scale();
    if s > 0.0 { s } else { 1.0 }
}

/// `int(v)` of a position or length in points: the whole pixel the Python app has there (rounded toward zero). As
/// `units::snap`, but a number that is a whole pixel to within f32's error stays on that pixel: an f32 sum of
/// layout numbers is off by up to ~1e-4 px at window size, more than `units::snap`'s 1e-6 px allowance, so it would
/// drop such a number a pixel about half the time.
pub fn snap(v: f32) -> f32 {
    let s = units::scale();
    if s <= 0.0 {
        return v;
    }
    let x = v as f64 * s;
    let near = x.round();
    let k = if (x - near).abs() < 1e-3 { near } else { x.trunc() };
    (k / s) as f32
}

/// A whole-pixel position or length (points) as the Python app's integer, for its integer arithmetic
/// (`main.width * 0.34`, `(w - pw) // 2`, comparisons).
pub fn ipx(v: f32) -> f64 {
    to_px(v).round()
}

/// Python pixels (a float, e.g. `min(380 * s, main.width * 0.34)`) cut to a whole one, `int(...)`, as points.
pub fn trunc_px(v: f64) -> f32 {
    pixels(v.trunc() as f32)
}

/// pygame's `r.centerx`: `r.x + r.w // 2`.
pub fn centerx(r: Rect) -> f32 {
    r.min.x + snap(r.width() / 2.0)
}

/// pygame's `r.centery`: `r.y + r.h // 2`.
pub fn centery(r: Rect) -> f32 {
    r.min.y + snap(r.height() / 2.0)
}

/// pygame's `r.inflate(dx, dy)` (whole pixels): `dx` wider and `dy` taller, its left and top moving out by half of
/// them (C's integer halves, toward zero).
pub fn inflate(r: Rect, dx: f32, dy: f32) -> Rect {
    let half = |d: f32| pixels(((ipx(d) as i64) / 2) as f32);
    Rect::from_min_size(
        pos2(r.min.x - half(dx), r.min.y - half(dy)),
        vec2(r.width() + dx, r.height() + dy),
    )
}

/// The Python app's thin lines: `max(1, int(s))` pixels.
pub fn line_w() -> i64 {
    (scale().trunc() as i64).max(1)
}

/// `pygame.draw.line` across (y fixed) or down (x fixed), `w` pixels thick: every pixel from `a` to `b` inclusive,
/// thickened as pygame does (`w // 2` either side, one fewer before it when `w` is even).
pub fn line(p: &Painter, a: Pos2, b: Pos2, w: i64, color: Color32) {
    let one = pixels(1.0);
    let (before, after) = (pixels((w / 2 - (1 - w % 2)) as f32), pixels((w / 2) as f32));
    let r = if a.y == b.y {
        Rect::from_min_max(
            pos2(a.x.min(b.x), a.y - before),
            pos2(a.x.max(b.x) + one, a.y + after + one),
        )
    } else {
        Rect::from_min_max(
            pos2(a.x - before, a.y.min(b.y)),
            pos2(a.x + after + one, a.y.max(b.y) + one),
        )
    };
    paint::rrect(p, r, 0.0, color);
}

pub const SORTS: [&str; 8] = [
    "artist",
    "title",
    "recently added",
    "recently played",
    "best score",
    "most played",
    "difficulty",
    "length",
];

/// The sort a column's header picks (P37.6b): SONG artist / title, LEVEL difficulty, BEST best score, LENGTH length.
pub fn sort_index(name: &str) -> usize {
    SORTS.iter().position(|s| *s == name).unwrap_or(0)
}
const EXPAND: f32 = 100.0;
const ROW_H: f32 = 52.0;
const PREVIEW_DELAY: f32 = 0.5;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum View {
    Home,
    /// Saved licks (stretches of songs saved from the player).
    Licks,
    All,
    Fav,
    Recent,
    Played,
    Unplayed,
    /// Played before, not for two weeks, not yet at 90% at full speed: oldest first, to rotate a repertoire (P54.39c,
    /// round-3 long-term review #8, D599; `UserData::due_again`).
    Due,
    Tuning(String),
    /// Songs with a bass part (P37.6a: listed when the input is a bass).
    Bass,
    Playlist(String),
    /// An automatic playlist (owner request, 2026-11-02): every song with a run at full speed of at least this
    /// accuracy (70, 80 or 90 percent), so 70% holds the 80% and 90% songs too.
    Over(u8),
    /// Songs by difficulty (P37.6b, D137): a band of `levels::BANDS` (Easy, Medium, Hard).
    Level(usize),
    /// Songs played with a capo (P54.14): a guitar part with one (a bass part on a bass).
    Capo,
    /// Songs whose part (a bass part on a bass, else a guitar part) has a technique or is a bonus / alternate part
    /// (P54.10, D252): a `qrs_library::parttags::TAGS` id.
    Tag(String),
}

fn now_s() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// The automatic playlists' thresholds (percent), shown above your own playlists (65 / 80 / 90: owner, 2026-11-03).
pub const OVER: [u8; 3] = [65, 80, 90];

/// The fewest items a sidebar group folds with (P54.20, D344): a smaller group shows flat, no fold arrow.
pub const FOLD_MIN: usize = 5;

/// Whether a sidebar group of `n` items folds.
pub fn folds(n: usize) -> bool {
    n >= FOLD_MIN
}

/// An automatic playlist's rank mark (`tier` 0, 1, 2 for `OVER`'s thresholds), centred at `c`: one bronze chevron,
/// two silver, three gold (deeper metals on a light theme, where the pale silver and gold were lost: P37.10).
pub fn draw_rank(p: &Painter, c: Pos2, tier: usize) {
    let col = if theme::is_dark() {
        [
            Color32::from_rgb(0xcd, 0x86, 0x4e),
            Color32::from_rgb(0xd4, 0xdb, 0xe3),
            Color32::from_rgb(0xf5, 0xc5, 0x42),
        ]
    } else {
        [
            Color32::from_rgb(0xa8, 0x5c, 0x26),
            Color32::from_rgb(0x6e, 0x7a, 0x88),
            Color32::from_rgb(0xb8, 0x82, 0x0a),
        ]
    }[tier.min(2)];
    let n = tier.min(2) + 1;
    let (w, h, gap) = (px(5.0), px(3.0), px(4.0));
    let top = c.y - (n as f32 - 1.0) * gap / 2.0;
    for i in 0..n {
        let y = top + i as f32 * gap + h / 2.0;
        let pts = vec![pos2(c.x - w, y), pos2(c.x, y - h), pos2(c.x + w, y)];
        p.add(egui::Shape::line(pts, Stroke::new(px(1.8), col)));
    }
}

/// Whether an accuracy (0 to 1) reaches a threshold in percent (as the results card rounds it: 69.6% shows 70%).
pub fn reached(acc: f64, pc: u8) -> bool {
    (acc * 100.0).round() >= pc as f64
}

/// The rank tier an accuracy (0 to 1) has reached: 0, 1, 2 for `OVER`'s 65 / 80 / 90%, None under 65% (P37.10).
pub fn rank_tier(acc: f64) -> Option<usize> {
    OVER.iter().rposition(|&pc| reached(acc, pc))
}

/// A song's rank badge (P37.10, D117): (tier, its best accuracy at full speed, the part it was on), by the automatic
/// playlists' own rule, so a song in "80% and up" shows the 80% mark everywhere. None: never played at full speed,
/// or under 65%.
pub fn song_rank(ud: &qrs_library::UserData, ids: &[String]) -> Option<(usize, f64, String)> {
    let (acc, part) = ud.best_full_speed(ids)?;
    Some((rank_tier(acc)?, acc, part))
}

/// A badge's tooltip: "Best at full speed: 89% (Lead). Rank marks: one chevron 65%, two 80%, three 90%" (P37.6b:
/// the marks were never explained).
pub fn rank_tip(acc: f64, part: &str) -> String {
    let mut name: String = part.chars().take(1).flat_map(char::to_uppercase).collect();
    name.push_str(&part.chars().skip(1).collect::<String>());
    format!(
        "Best at full speed: {}% ({name}). Rank marks: one chevron 65%, two 80%, three 90% and up",
        (acc * 100.0).round() as i64
    )
}

/// The room a rank badge takes after a title (its gap and the chevrons; points at scale 1).
pub const RANK_W: f32 = 18.0;

/// A random pick of one of `cands` (P37.10): not one of `avoid` while another is left, the last of `avoid` given up
/// first when every candidate is in it (so `[just played, selected]` keeps away from the song just played the
/// longest). `seed`: any number (`random_seed` in the app, fixed in tests).
pub fn pick_random(cands: &[usize], avoid: &[usize], seed: u64) -> Option<usize> {
    if cands.is_empty() {
        return None;
    }
    let mut x = seed.wrapping_add(0x9E37_79B9_7F4A_7C15); // splitmix64
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    for keep in (0..=avoid.len()).rev() {
        let pool: Vec<usize> = cands
            .iter()
            .copied()
            .filter(|c| !avoid[..keep].contains(c))
            .collect();
        if !pool.is_empty() {
            return Some(pool[(x % pool.len() as u64) as usize]);
        }
    }
    None
}

/// A fresh seed for `pick_random`: the clock's nanoseconds and a count of the calls.
pub fn random_seed() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    t ^ N
        .fetch_add(1, Ordering::Relaxed)
        .wrapping_mul(0x2545_F491_4F6C_DD1D)
}

/// A list's Random key (P37.10): the shuffle icon, quiet (secondary ink, a plate only under the pointer, as the
/// toolbar's tools), with its tooltip.
pub fn random_key(ui: &Ui, rect: Rect, id: impl egui::AsId, tip: &str) -> egui::Response {
    let th = t();
    let resp = interact(ui, rect, id, Sense::click());
    let hot = resp.hovered();
    let p = ui.painter();
    if hot {
        paint::raised(p, rect, Some(10.0), 2.0, Fill::Base, 0.0);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let down = resp.is_pointer_button_down_on();
    let c = rect.center() + vec2(0.0, if down { pixels(1.0) } else { 0.0 });
    icons::icon(p, Icon::Shuffle, c, 17.0, if hot { th.text } else { th.text_2 });
    resp.tip(qrs_ui::tip::Tip::with_keys_in_brackets(tip))
}

impl View {
    pub fn title(&self) -> String {
        match self {
            View::Home => "Home".into(),
            View::Licks => "Saved licks".into(),
            View::All => "All songs".into(),
            View::Fav => "Favourites".into(),
            View::Recent => "Recently played".into(),
            View::Played => "Finished".into(),
            View::Unplayed => "Not played yet".into(),
            View::Due => "Due again".into(),
            View::Tuning(t) => t.clone(),
            View::Bass => "Has a bass part".into(),
            View::Playlist(n) => n.clone(),
            View::Over(pc) => format!("{pc}% and up"),
            View::Level(b) => format!("{} songs", levels::BANDS[(*b).min(2)].0),
            View::Capo => "Capo songs".into(),
            View::Tag(id) => qrs_library::parttags::label(id).to_string(),
        }
    }
}

/// What the screen asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Req {
    /// Open the player on row g's part `part` (its key).
    Play {
        g: usize,
        part: String,
    },
    /// Open the player on row g's part paused, at the start, without counting in (a double-click on a song: owner
    /// request, 2026-11-02); its first Play counts in as ever.
    Open {
        g: usize,
        part: String,
    },
    /// Open the player on row g's part paused, its last review up (Home's Carry on card, P34.6: as E there).
    Review {
        g: usize,
        part: String,
    },
    /// Open the player on a saved lick: row g's part `part` (its key), the stretch start..end looped.
    Lick {
        g: usize,
        part: String,
        start: f64,
        end: f64,
        name: String,
        /// The speed it was left at (Home's "Loop bars … again", D1074).
        speed: Option<f64>,
    },
    Settings(&'static str),
    /// The system's folder picker, and the folder picked joins the library (the empty library's key, P54.7).
    AddFolder,
    /// The first-time setup (P23.14; the getting-started welcome's place, P20.2).
    Setup,
    Fullscreen,
    /// The amp room (P22.2).
    Room,
}

/// Which of the library's layers `Library::ui_part` draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    All,
    Page,
    Dialogs,
}

pub struct TextBox {
    pub title: String,
    pub text: String,
    pub verb: String,
    pub skip: Option<char>,
    pub then: TextThen,
    pub field: Field,
}

#[derive(Clone, Debug)]
pub enum TextThen {
    NewPlaylist {
        add: Option<SongRef>,
    },
    Rename(String),
    /// "Delete Warm-ups?": a question, not a name box (P53.2: Delete playlist went at one click, no undo).
    Delete(String),
}

impl TextBox {
    /// Asks a yes or no question (nothing typed).
    fn asks(&self) -> bool {
        matches!(self.then, TextThen::Delete(_))
    }
}

/// The main part of a song's tuning (its first guitar part's).
pub fn main_tuning(e: &qrs_library::SongEntry) -> String {
    e.arrangements
        .iter()
        .find(|a| a.name.to_lowercase() != "bass")
        .or(e.arrangements.first())
        .map(|a| a.tuning.clone())
        .unwrap_or_else(|| "?".into())
}

/// The tuning a row shows: on a bass (P37.6a) its bass part's, when it has one; else `main_tuning`.
pub fn shown_tuning(st: &AppState, e: &qrs_library::SongEntry) -> String {
    tuning_for(e, st.instrument().is_bass())
}

/// `shown_tuning` for an instrument that is (`bass`) or isn't a bass.
pub fn tuning_for(e: &qrs_library::SongEntry, bass: bool) -> String {
    match bass_part(e).filter(|_| bass) {
        Some(b) => b.tuning.clone(),
        None => main_tuning(e),
    }
}

/// What a row opens up by: its song's file and its song in that file. Not `SongEntry::id` (file name and song key):
/// the same file in two library folders is two rows of one id, and both opened, the unselected one a plain row in an
/// empty block (P53.2). Not the file alone either: a multi-song pack (rs1compatibilitydlc_p.psarc, songs.psarc) is one
/// file for many songs, and opening one opened every other song of the pack in the list (P54.40, owner report).
fn row_key(st: &AppState, g: usize) -> String {
    song_row_key(st.song(g))
}

fn song_row_key(e: &qrs_library::SongEntry) -> String {
    format!("{}|{}", e.path, e.song_key)
}

/// The part you'd play by default: the kind you played last (lead, rhythm, bass...), else the first that isn't a
/// bonus. On a bass (P32.1) the song's bass part first.
pub fn last_part<'a>(st: &AppState, e: &'a qrs_library::SongEntry) -> Option<&'a qrs_library::PartEntry> {
    if st.instrument().is_bass()
        && let Some(b) = bass_part(e)
    {
        return Some(b);
    }
    let want = st.config.str("last_arrangement", "lead");
    e.arrangements
        .iter()
        .find(|a| a.name.to_lowercase() == want)
        .or_else(|| e.arrangements.iter().find(|a| !a.bonus))
        .or(e.arrangements.first())
}

/// A song's bass part (its main one: not a bonus, when there's one).
/// The capo a row shows (P54.14): its shown part's (`tuning_for`'s), 0 for none.
pub fn capo_for(e: &qrs_library::SongEntry, bass: bool) -> i32 {
    let main = || {
        e.arrangements
            .iter()
            .find(|a| a.name.to_lowercase() != "bass")
            .or(e.arrangements.first())
    };
    bass_part(e)
        .filter(|_| bass)
        .or_else(main)
        .map_or(0, |a| a.capo.max(0))
}

/// Whether a song is played with a capo (P54.14, the Capo songs page): one of its guitar parts has one, or on a bass,
/// its bass part.
pub fn has_capo(e: &qrs_library::SongEntry, bass: bool) -> bool {
    match bass_part(e).filter(|_| bass) {
        Some(b) => b.capo > 0,
        None => e
            .arrangements
            .iter()
            .any(|a| a.capo > 0 && !a.name.to_lowercase().starts_with("bass")),
    }
}

/// A row's tuning with its capo: "E Standard · capo 2" (P54.14).
pub fn tuning_with_capo(e: &qrs_library::SongEntry, bass: bool) -> String {
    match capo_for(e, bass) {
        0 => tuning_for(e, bass),
        c => format!("{} · capo {c}", tuning_for(e, bass)),
    }
}

/// Whether the song's part has a technique tag (`parttags::TAGS`, P54.10): on a bass its bass parts, otherwise its
/// guitar parts.
pub fn has_tag(e: &qrs_library::SongEntry, tag: &str, bass: bool) -> bool {
    e.arrangements
        .iter()
        .filter(|a| a.name.to_lowercase().starts_with("bass") == bass)
        .any(|a| a.tags.iter().any(|t| t == tag))
}

pub fn bass_part(e: &qrs_library::SongEntry) -> Option<&qrs_library::PartEntry> {
    let bass = |a: &&qrs_library::PartEntry| a.name.to_lowercase().starts_with("bass");
    e.arrangements
        .iter()
        .filter(bass)
        .find(|a| !a.bonus)
        .or_else(|| e.arrangements.iter().find(bass))
}

/// The sidebar well and the main column, for Home and the library pages.
pub fn page_rects(area: Rect) -> (Rect, Rect) {
    let pad = px(28.0);
    let side = Rect::from_min_size(
        area.min + vec2(pad, pad),
        vec2(px(250.0), area.height() - 2.0 * pad),
    );
    let main = Rect::from_min_max(
        pos2(side.max.x + px(32.0), area.min.y + pad),
        pos2(area.max.x - pad, area.max.y - pad),
    );
    (side, main)
}

/// A text anchor at its whole pixel (`int`, as pygame's `Rect` takes it), a hundredth of a pixel inside it (away
/// from zero): `text::draw` truncates the anchor with the window's `pixels_per_point`, which can sit a hair under
/// the Python scale, and would put a point exactly on a pixel boundary a whole pixel up or left.
fn anchor_at(at: Pos2) -> Pos2 {
    let nudge = |v: f32| {
        let v = snap(v);
        v + pixels(0.01).copysign(v)
    };
    pos2(nudge(at.x), nudge(at.y))
}

/// A text's room with the same allowance: `blit_text` cuts a line only when it is wider than `max_w`, and a room
/// of whole pixels can come out a hair short of them in f32.
fn room(max_w: Option<f32>) -> Option<f32> {
    max_w.map(|m| m + pixels(0.01))
}

/// `blit_text`: the anchor point taken to its whole pixel, as pygame's `Rect` does.
pub fn txt(
    p: &Painter,
    s: &str,
    at: Pos2,
    size: f32,
    color: Color32,
    weight: u16,
    anchor: Align2,
    max_w: Option<f32>,
) -> Rect {
    text::draw(
        p,
        s,
        anchor_at(at),
        anchor,
        Style::new(size, weight, color),
        room(max_w),
    )
}

/// Row g's format (P20.2: people asked which they're looking at): "feedpak" or "psarc", the one that plays first
/// when the song is there as both ("feedpak + psarc").
pub fn format_label(st: &AppState, g: usize) -> String {
    let grp = &st.groups[g];
    let first = if st.song(g).is_feedpak() {
        "feedpak"
    } else {
        "psarc"
    };
    if grp.has_psarc(&st.songs) && grp.has_feedpak(&st.songs) {
        let other = if first == "feedpak" { "psarc" } else { "feedpak" };
        format!("{first} + {other}")
    } else {
        first.to_string()
    }
}

/// The width of `format_mark` for `label`.
pub fn format_mark_width(ctx: &egui::Context, label: &str, size: f32) -> f32 {
    text::width(ctx, label, Style::new(size, 700, Color32::WHITE)) + px(12.0)
}

/// A song's format as a small outlined mark, its left edge's middle at `at`; returns where it went.
pub fn format_mark(p: &Painter, label: &str, at: Pos2, size: f32) -> Rect {
    let th = t();
    let w = format_mark_width(p.ctx(), label, size);
    let h = (size + px(7.0)).round();
    let r = Rect::from_min_size(pos2(at.x, at.y - snap(h / 2.0)), vec2(w, h));
    p.rect_stroke(
        r,
        h * 0.5,
        egui::Stroke::new(pixels(1.0), th.caption.gamma_multiply(0.6)),
        egui::StrokeKind::Inside,
    );
    text::draw(
        p,
        label,
        r.center(),
        Align2::CENTER_CENTER,
        Style::new(size, 700, th.caption),
        None,
    );
    r
}

pub fn caps(p: &Painter, s: &str, at: Pos2, size: f32, anchor: Align2, max_w: Option<f32>) -> Rect {
    text::caps(p, s, anchor_at(at), size, t().caption, anchor, room(max_w))
}

/// A favourite star: the accent when on, a dim outline when off. r in points; its rect (for clicks) is
/// `Rect(cx - r, cy - r, 2r, 2r)` in whole pixels, as the Python app's.
pub fn draw_star(p: &Painter, c: Pos2, r: f32, on: bool) -> Rect {
    let th = t();
    icons::icon(
        p,
        if on { Icon::Star } else { Icon::StarOff },
        c,
        2.0 * r,
        if on { th.accent } else { th.star_off },
    );
    Rect::from_min_size(pos2(snap(c.x - r), snap(c.y - r)), Vec2::splat(snap(2.0 * r)))
}

fn fmt_int(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// A song has a whole run kept below full speed (progress.json), so it counts as played (P54.13, D429).
fn slow_played(st: &AppState, ids: &[String]) -> bool {
    crate::player::progress::slow_best(&st.data.root.join("progress.json"), ids).is_some()
}

pub fn best_text(best: Option<(i64, f64, f64)>) -> String {
    match best {
        Some((score, acc, _)) => format!("{}  ·  {}%", fmt_int(score), (acc * 100.0).round() as i64),
        None => "–".into(),
    }
}

pub struct LibView {
    /// Screenshots: the library drawn as if it had no songs (the empty card, P54.7; the shots' library is staged).
    pub shot_empty: bool,
    pub query: String,
    pub skip_text: Option<char>,
    /// Where you are in the search (P61.R3 M2), and the pass it was last drawn in: coming back to it selects the old
    /// words, so typing replaces them.
    field: Field,
    drawn_pass: Option<u64>,
    pub sort: usize,
    pub view: View,
    pub items: Vec<usize>,
    key: Option<(u64, String, usize, View)>,
    pub sel: usize,
    pub top: usize,
    pub picker: Option<usize>,
    /// The library's row generation (`AppState::regroups`) the picker's row is of: it's followed from there, not from
    /// `rows_of` (a picker opened on Home, before the library page ever drew, has rows of now, and following it from
    /// the page's start lost it: the first click on a song after a start did nothing. Owner report, 2026-11-03).
    picker_rows: u64,
    /// With the preview switch off, the song a click opened (its row key, `row_key`): its row opens as with the
    /// switch on, its preview waiting for its key (owner request, 2026-11-03).
    opened: Option<String>,
    pub picker_sel: usize,
    /// The picker's and the playlist menu's lists scrolled (rows; P53.2: they grew past the window); the picker's
    /// scrolled to its selection when that moves (`picker_follow`).
    picker_scroll: f32,
    picker_follow: bool,
    menu_scroll: f32,
    pub menu: Option<usize>,
    /// The `AppState::regroups` the row numbers here belong to.
    rows_of: u64,
    pub text_box: Option<TextBox>,
    /// How far each row is open, by `row_key`.
    grow: HashMap<String, f32>,
    sel_song: Option<usize>,
    sel_since: Instant,
    quiet: Option<String>,
    pub side_scroll: f32,
    side_max: f32,
    /// The sidebar's folding groups unfolded, by config key (`side_progress` P54.6, `side_techniques` P54.10,
    /// `side_difficulty` and `side_tuning` P54.20; read the first time each is drawn, folded by default).
    side_open: HashMap<&'static str, bool>,
    /// When the song list was last scrolled (its group bubble shows a moment after).
    scroll_at: Option<Instant>,
    /// Smooth scrolling (P27.2): where the list is drawn (rows, fractional), where it's going, and the `top` it
    /// last saw (a `top` set elsewhere, by keys or a search, is a new target).
    scroll: f32,
    target: f32,
    top_seen: usize,
    side_rect: Rect,
    list: Option<Rect>,
    counts: Option<(u64, Counts)>,
    tunings: Option<(u64, Vec<(String, usize)>)>,
    /// The Saved licks page: indices into `userdata.licks` (newest first, searched), and each one's row.
    pub lick_items: Vec<usize>,
    lick_rows: Vec<Option<usize>>,
    /// The AMP ROOM button pinned at the sidebar's foot (P22.1).
    pub amp: crate::ampbutton::Amp,
    pub reqs: Vec<Req>,
}

#[derive(Clone, Debug, Default)]
pub struct Counts {
    pub all: usize,
    pub fav: usize,
    pub recent: usize,
    pub played: usize,
    pub unplayed: usize,
    /// Songs due again (`View::Due`).
    pub due: usize,
    pub licks: usize,
    pub playlists: Vec<(String, usize)>,
    /// Songs in each automatic playlist (`OVER`).
    pub over: [usize; 3],
    /// Songs in each difficulty band (`levels::BANDS`).
    pub level: [usize; 3],
    /// Songs with a bass part.
    pub bass: usize,
    /// Songs played with a capo (`has_capo`).
    pub capo: usize,
    /// Songs with each technique tag (`parttags::TAGS` order, only the ones some song has).
    pub tags: Vec<(String, usize)>,
}

impl Default for LibView {
    fn default() -> Self {
        LibView {
            shot_empty: false,
            query: String::new(),
            skip_text: None,
            field: Field::default(),
            drawn_pass: None,
            sort: 0,
            view: View::Home,
            items: Vec::new(),
            key: None,
            sel: 0,
            top: 0,
            picker: None,
            picker_rows: 0,
            opened: None,
            picker_sel: 0,
            picker_scroll: 0.0,
            picker_follow: true,
            menu_scroll: 0.0,
            menu: None,
            rows_of: 0,
            text_box: None,
            grow: HashMap::new(),
            sel_song: None,
            sel_since: Instant::now(),
            quiet: None,
            side_scroll: 0.0,
            side_max: 0.0,
            side_open: HashMap::new(),
            scroll_at: None,
            scroll: 0.0,
            target: 0.0,
            top_seen: 0,
            side_rect: Rect::NOTHING,
            list: None,
            counts: None,
            tunings: None,
            lick_items: Vec::new(),
            lick_rows: Vec::new(),
            amp: Default::default(),
            reqs: Vec::new(),
        }
    }
}

impl LibView {
    // -- data ---------------------------------------------------------------------------------------------------

    fn rows(st: &AppState) -> impl Iterator<Item = usize> + '_ {
        (0..st.groups.len()).filter(|&g| st.listed(g))
    }

    pub fn tuning_counts(&mut self, st: &AppState) -> Vec<(String, usize)> {
        // (a bass shows its parts' tunings: the key holds which, P37.6a)
        let key = st.version.wrapping_mul(2) | st.instrument().is_bass() as u64;
        if let Some((v, tc)) = &self.tunings
            && *v == key
        {
            return tc.clone();
        }
        let mut m: HashMap<String, usize> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        for g in Self::rows(st) {
            let tn = shown_tuning(st, st.song(g));
            if tn == "?" {
                continue; // (a song waiting for keys has no tuning to filter by)
            }
            if !m.contains_key(&tn) {
                order.push(tn.clone());
            }
            *m.entry(tn).or_default() += 1;
        }
        let mut tc: Vec<(String, usize)> = order.into_iter().map(|k| (k.clone(), m[&k])).collect();
        tc.sort_by_key(|t| std::cmp::Reverse(t.1)); // Counter.most_common: by count, ties in first-seen order
        self.tunings = Some((key, tc.clone()));
        tc
    }

    pub fn counts(&mut self, st: &AppState) -> Counts {
        // (the instrument too: the difficulty bands count a bass's parts on a bass, P53.2)
        let key = st.version.wrapping_mul(1_000_003)
            ^ st.userdata.version
            ^ ((st.instrument().is_bass() as u64) << 63);
        if let Some((k, c)) = &self.counts
            && *k == key
        {
            return c.clone();
        }
        let ud = &st.userdata;
        let mut c = Counts {
            licks: ud.licks.len(),
            ..Default::default()
        };
        let mut row_ids: Vec<Vec<String>> = Vec::new();
        let bass = st.instrument().is_bass();
        let mut tag_n = vec![0usize; qrs_library::parttags::TAGS.len()];
        let now = now_s();
        for g in Self::rows(st) {
            let ids = st.ids(g);
            c.all += 1;
            c.due += ud.due_again(&ids, now) as usize;
            if ud.is_favorite(&ids) {
                c.fav += 1;
            }
            if ud.last_played(&ids).is_some() {
                c.recent += 1;
            } else {
                c.unplayed += 1;
            }
            if ud.best(&ids, None).is_some() || slow_played(st, &ids) {
                c.played += 1;
            }
            if bass_part(st.song(g)).is_some() {
                c.bass += 1;
            }
            if has_capo(st.song(g), bass) {
                c.capo += 1;
            }
            if let Some(acc) = ud.best_full_speed_acc(&ids) {
                for (n, pc) in c.over.iter_mut().zip(OVER) {
                    *n += reached(acc, pc) as usize;
                }
            }
            if let Some(lv) = levels::song_level(st.song(g), bass) {
                for (n, b) in c.level.iter_mut().zip(levels::BANDS) {
                    *n += (b.1..=b.2).contains(&lv) as usize;
                }
            }
            for (k, (id, _)) in qrs_library::parttags::TAGS.iter().enumerate() {
                tag_n[k] += has_tag(st.song(g), id, bass) as usize;
            }
            row_ids.push(ids);
        }
        c.tags = qrs_library::parttags::TAGS
            .iter()
            .zip(tag_n)
            .filter(|(_, n)| *n > 0)
            .map(|((id, _), n)| (id.to_string(), n))
            .collect();
        for (name, members) in &ud.playlists {
            let n = row_ids
                .iter()
                .filter(|ids| ids.iter().any(|i| members.contains(i)))
                .count();
            c.playlists.push((name.clone(), n));
        }
        self.counts = Some((key, c.clone()));
        c
    }

    pub fn refresh(&mut self, st: &AppState) {
        // the rows were rebuilt (the library read again): the songs held here, on their rows now
        let mut current = self.items.get(self.sel).copied();
        if self.picker_rows != st.regroups {
            let since = self.picker_rows;
            self.picker = self.picker.and_then(|g| st.follow(g, since));
            self.picker_rows = st.regroups;
        }
        if self.rows_of != st.regroups {
            let since = self.rows_of;
            let follow = |g: Option<usize>| g.and_then(|g| st.follow(g, since));
            current = follow(current);
            self.menu = follow(self.menu);
            self.sel_song = follow(self.sel_song);
            self.rows_of = st.regroups;
        }
        let key = (
            st.version.wrapping_mul(1_000_003)
                ^ st.userdata.version
                ^ ((st.instrument().is_bass() as u64) << 63),
            self.query.clone(),
            self.sort,
            self.view.clone(),
        );
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key);
        if self.view == View::Licks {
            self.refresh_licks(st);
            return;
        }
        let ud = &st.userdata;
        let bass = st.instrument().is_bass();
        let top_tunings: Vec<String> = self.tuning_counts(st).into_iter().take(6).map(|t| t.0).collect();
        let now = now_s();
        let mut items: Vec<usize> = Self::rows(st)
            .filter(|&g| {
                let ids = st.ids(g);
                match &self.view {
                    View::Fav => ud.is_favorite(&ids),
                    View::Recent => ud.last_played(&ids).is_some(),
                    View::Played => ud.best(&ids, None).is_some() || slow_played(st, &ids),
                    View::Unplayed => ud.last_played(&ids).is_none(),
                    View::Due => ud.due_again(&ids, now),
                    View::Bass => bass_part(st.song(g)).is_some(),
                    View::Capo => has_capo(st.song(g), bass),
                    View::Tag(id) => has_tag(st.song(g), id, bass),
                    View::Tuning(tn) => {
                        let mt = shown_tuning(st, st.song(g));
                        mt == *tn || (tn == "Other" && !top_tunings.contains(&mt))
                    }
                    View::Playlist(name) => ud.in_playlist(name, &ids),
                    View::Over(pc) => ud.best_full_speed_acc(&ids).is_some_and(|a| reached(a, *pc)),
                    View::Level(b) => {
                        let (_, lo, hi) = levels::BANDS[(*b).min(2)];
                        levels::song_level(st.song(g), bass).is_some_and(|l| (lo..=hi).contains(&l))
                    }
                    _ => true,
                }
            })
            .collect();
        let words: Vec<String> = self
            .query
            .to_lowercase()
            .split_whitespace()
            .map(String::from)
            .collect();
        if !words.is_empty() {
            items.retain(|&g| {
                let st_text = st.song(g).search_text();
                words.iter().all(|w| st_text.contains(w.as_str()))
            });
        }
        let mode = SORTS[self.sort];
        let recent = |g: usize| ud.last_played(&st.ids(g)).unwrap_or(0.0);
        if let View::Playlist(name) = &self.view
            && self.query.is_empty()
        {
            let order: Vec<String> = ud
                .playlists
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            let pos = |g: usize| {
                st.ids(g)
                    .iter()
                    .filter_map(|i| order.iter().position(|o| o == i))
                    .min()
                    .unwrap_or(usize::MAX)
            };
            items.sort_by_key(|&g| pos(g));
        } else if self.view == View::Due && self.query.is_empty() {
            // (the longest unplayed first)
            items.sort_by(|&a, &b| recent(a).total_cmp(&recent(b)));
        } else if self.view == View::Recent || mode == "recently played" {
            items.sort_by(|&a, &b| recent(b).total_cmp(&recent(a)));
        } else if mode == "artist" {
            let k = |g: usize| {
                let s = st.song(g);
                let a = s.artist.to_lowercase();
                (
                    a.strip_prefix("the ").map(String::from).unwrap_or(a),
                    s.display_title().to_lowercase(),
                )
            };
            items.sort_by_cached_key(|&g| k(g));
        } else if mode == "title" {
            items.sort_by_cached_key(|&g| st.song(g).display_title().to_lowercase());
        } else if mode == "recently added" {
            items.sort_by(|&a, &b| st.song(b).mtime.total_cmp(&st.song(a).mtime));
        } else if mode == "best score" {
            let acc = |g: usize| ud.best(&st.ids(g), None).map(|b| b.1).unwrap_or(-1.0);
            items.sort_by(|&a, &b| acc(b).total_cmp(&acc(a)));
        } else if mode == "most played" {
            items.sort_by_key(|&g| -ud.plays(&st.ids(g)));
        } else if mode == "difficulty" {
            // easiest first, songs not worked out yet last; then by artist and title
            items.sort_by_cached_key(|&g| {
                let s = st.song(g);
                (
                    levels::song_level(s, bass).unwrap_or(u8::MAX),
                    s.artist.to_lowercase(),
                    s.display_title().to_lowercase(),
                )
            });
        } else if mode == "length" {
            items.sort_by(|&a, &b| st.song(a).length.total_cmp(&st.song(b).length));
        }
        self.items = items;
        if let Some(c) = current
            && let Some(i) = self.items.iter().position(|&g| g == c)
        {
            self.sel = i;
        }
        self.sel = self.sel.min(self.items.len().saturating_sub(1));
        self.top = first_row(self.top, self.items.len());
    }

    pub fn selected(&self) -> Option<usize> {
        self.items.get(self.sel).copied()
    }

    fn expanding(st: &AppState) -> bool {
        st.config.bool("select_preview", true)
    }

    /// Where the rows are (inside the song list's well, under its column header).
    fn list_rect(&self, area: Rect) -> Rect {
        if let Some(r) = self.list {
            return r;
        }
        let (_, main) = page_rects(area);
        Rect::from_min_size(
            main.min + vec2(px(12.0), px(114.0)),
            vec2(main.width() - px(24.0), main.height() - px(190.0)),
        )
    }

    /// How much taller a row is while it opens up (smoothstep of its grow), in whole pixels.
    fn extra(&self, st: &AppState, g: usize) -> f32 {
        let gr = self.grow.get(&row_key(st, g)).copied().unwrap_or(0.0) as f64;
        trunc_px(EXPAND as f64 * scale() * (gr * gr * (3.0 - 2.0 * gr)))
    }

    /// (index, y, height) of the rows on screen, from the smooth scroll position (the first row may sit partly above
    /// the list, under its clip); the selected row is taller.
    fn row_layout(&self, st: &AppState, r: Rect) -> Vec<(usize, f32, f32)> {
        let rh = px(ROW_H);
        let mut out = Vec::new();
        let first = (self.scroll.max(0.0).floor() as usize).min(self.items.len().saturating_sub(1));
        let frac = (self.scroll - first as f32).clamp(0.0, 1.0);
        let (mut y, mut i) = (snap(r.min.y - frac * rh), first);
        while i < self.items.len() && ipx(y) < ipx(r.max.y) {
            let h = rh + self.extra(st, self.items[i]);
            out.push((i, y, h));
            y = snap(y + h);
            i += 1;
        }
        out
    }

    /// The list's smooth scroll (P27.2): a `top` set elsewhere becomes the target (a jump of more than 30 rows is
    /// taken at once, not scrolled through), and the drawn position eases toward the target over about 60 ms.
    fn ease_scroll(&mut self, st: &AppState) {
        if self.top != self.top_seen {
            let t = self.top as f32;
            if (t - self.scroll).abs() > 30.0 {
                self.scroll = t;
            }
            self.target = t;
            self.top_seen = self.top;
        }
        let dt = st.ctx.input(|i| i.stable_dt).min(0.1);
        self.scroll = eased(self.scroll, self.target, dt);
        if self.scroll != self.target {
            st.ctx.request_repaint();
        }
    }

    /// Scroll the list to `t` rows (fractional) at once, or eased (`now` false).
    fn scroll_to(&mut self, t: f32, now: bool) {
        self.target = t;
        self.top = t.round().max(0.0) as usize;
        self.top_seen = self.top;
        if now {
            self.scroll = t;
        }
    }

    fn visible_rows(&self, st: &AppState, area: Rect) -> usize {
        let extra = if Self::expanding(st) || self.opened.is_some() {
            ipx(px(EXPAND))
        } else {
            0.0
        };
        let n = ((ipx(self.list_rect(area).height()) - extra) / ipx(px(ROW_H))).floor();
        (n as i64).max(1) as usize
    }

    /// Sort the list by `SORTS[i]` now, the selected song kept and scrolled to the middle (P53.2: it was left where
    /// it was, maybe hundreds of rows off screen, still opened and previewing).
    fn sort_by(&mut self, st: &AppState, area: Rect, i: usize) {
        if i == self.sort {
            return;
        }
        self.sort = i;
        self.refresh(st);
        let n = self.visible_rows(st, area);
        self.top = self
            .sel
            .saturating_sub(n / 2)
            .min(self.items.len().saturating_sub(n));
    }

    fn ensure_visible(&mut self, st: &AppState, area: Rect) {
        let n = self.visible_rows(st, area);
        if self.sel < self.top {
            self.top = self.sel;
        } else if self.sel >= self.top + n {
            self.top = self.sel + 1 - n;
        }
        self.top = self.top.min(self.items.len().saturating_sub(n));
    }

    // -- actions ------------------------------------------------------------------------------------------------

    pub fn open_picker(&mut self, st: &AppState, g: usize) {
        self.picker = Some(g);
        self.picker_rows = st.regroups;
        let last = st.config.str("last_arrangement", "lead");
        self.picker_sel = st
            .song(g)
            .arrangements
            .iter()
            .position(|a| a.name.to_lowercase() == last)
            .unwrap_or(0);
        self.picker_scroll = 0.0;
        self.picker_follow = true;
    }

    fn choose(&mut self, st: &mut AppState, i: usize) {
        let Some(g) = self.picker.take() else { return };
        let Some(a) = st.song(g).arrangements.get(i).cloned() else {
            return;
        };
        st.config.set("last_arrangement", a.name.to_lowercase());
        self.reqs.push(Req::Play { g, part: a.key });
    }

    fn toggle_favorite(&mut self, st: &mut AppState, g: Option<usize>) {
        let Some(g) = g else { return };
        let ids = st.ids(g);
        let canon = st.groups[g].canonical.clone();
        let on = st.userdata.toggle_favorite(&ids);
        if let Some(first) = ids.first() {
            st.userdata.alias(&canon, first);
        }
        let title = st.song(g).display_title();
        st.say(format!(
            "{} {title} {} favourites",
            if on { "Added" } else { "Removed" },
            if on { "to" } else { "from" }
        ));
    }

    fn new_playlist(&mut self, add: Option<SongRef>, skip: Option<char>) {
        self.text_box = Some(TextBox {
            title: "New playlist name".into(),
            text: String::new(),
            verb: "Create".into(),
            skip,
            field: Field::default(),
            then: TextThen::NewPlaylist { add },
        });
    }

    fn text_ok(&mut self, st: &mut AppState, tb: TextBox) {
        let text = tb.text.trim().to_string();
        if text.is_empty() && !tb.asks() {
            return;
        }
        match tb.then {
            TextThen::Delete(name) => {
                st.userdata.delete_playlist(&name);
                st.say(format!("Deleted playlist {name}"));
                if self.view == View::Playlist(name) {
                    self.view = View::All;
                }
            }
            TextThen::NewPlaylist { add } => {
                let name = st.userdata.create_playlist(&text);
                if let Some(g) = add.and_then(|s| st.row_of_ref(&s)) {
                    let ids = st.ids(g);
                    st.userdata.toggle_in_playlist(&name, &ids);
                    let title = st.song(g).display_title();
                    st.say(format!("Added {title} to {name}"));
                }
            }
            TextThen::Rename(old) => {
                let new = st.userdata.rename_playlist(&old, &text);
                self.view = View::Playlist(new);
            }
        }
    }

    pub fn act(&mut self, st: &mut AppState, area: Rect, name: &str) {
        let song = self.selected();
        match name {
            "play" => {
                if let Some(g) = song {
                    self.open_picker(st, g);
                }
            }
            "play_now" => {
                if let Some(g) = song
                    && let Some(a) = last_part(st, st.song(g)).cloned()
                {
                    st.config.set("last_arrangement", a.name.to_lowercase());
                    self.reqs.push(Req::Play { g, part: a.key });
                }
            }
            "preview" => {
                if let Some(g) = song {
                    let e = st.song(g).clone();
                    if st.previewer.want().as_deref() == Some(e.id().as_str()) {
                        st.previewer.stop();
                        self.quiet = Some(e.id());
                    } else {
                        self.quiet = None;
                        st.previewer.request(&e);
                    }
                }
            }
            "sort" => self.sort_by(st, area, (self.sort + 1) % SORTS.len()),
            "findkeys" => st.find_keys(None, false),
            "fav" => self.toggle_favorite(st, song),
            "addto" => self.menu = song,
            "remove" => {
                if let (Some(g), View::Playlist(name)) = (song, self.view.clone()) {
                    let ids = st.ids(g);
                    st.userdata.toggle_in_playlist(&name, &ids);
                    let title = st.song(g).display_title();
                    st.say(format!("Removed {title} from {name}"));
                }
            }
            "rename_pl" => {
                if let View::Playlist(name) = &self.view {
                    let mut field = Field::default();
                    field.select_all(name);
                    self.text_box = Some(TextBox {
                        field,
                        title: "Rename playlist".into(),
                        text: name.clone(),
                        verb: "Rename".into(),
                        skip: None,
                        then: TextThen::Rename(name.clone()),
                    });
                }
            }
            "delete_pl" => {
                if let View::Playlist(name) = self.view.clone() {
                    self.text_box = Some(TextBox {
                        title: format!("Delete {name}?"),
                        text: "The playlist goes; its songs stay in the library.".into(),
                        verb: "Delete".into(),
                        skip: None,
                        field: Field::default(),
                        then: TextThen::Delete(name),
                    });
                }
            }
            "rescan" => {
                st.library
                    .rescan(st.keys.clone(), st.dirs.clone(), st.data.index());
            }
            "select_preview" => {
                let on = !Self::expanding(st);
                st.config.set("select_preview", on);
                st.save_config();
                self.opened = None;
                if !on {
                    st.previewer.stop();
                }
                self.ensure_visible(st, area);
            }
            "settings" => self.reqs.push(Req::Settings(crate::settings::nav::LAST)),
            "fullscreen" => self.reqs.push(Req::Fullscreen),
            "lick_open" => self.open_lick(st),
            "lick_delete" => self.delete_lick(st),
            _ => {}
        }
    }

    /// The Random key (P37.10): select a random row of the list on screen, as a click on it would (the search's
    /// matches only, when there is a search), scrolled to the middle; not the song played last (nor the row
    /// selected) while the list has others. On Saved licks a random lick, one whose song is in the library first.
    pub fn random(&mut self, st: &mut AppState, area: Rect) {
        let seed = random_seed();
        if self.view == View::Licks {
            let all: Vec<usize> = (0..self.lick_items.len()).collect();
            let here: Vec<usize> = all
                .iter()
                .copied()
                .filter(|&i| self.lick_rows.get(i).copied().flatten().is_some())
                .collect();
            let cands = if here.is_empty() { all } else { here };
            let Some(i) = pick_random(&cands, &[self.sel], seed) else {
                return;
            };
            self.sel = i;
            let n = self.lick_visible_rows(area);
            self.top = i
                .saturating_sub(n / 2)
                .min(self.lick_items.len().saturating_sub(n));
            if let Some(l) = self.lick_items.get(i).and_then(|&li| st.userdata.licks.get(li)) {
                let name = l.name.clone();
                st.say(format!("Random lick: {name}"));
            }
            return;
        }
        if self.view == View::Home {
            return;
        }
        let ud = &st.userdata;
        let last_t = ud.recent.values().copied().reduce(f64::max);
        let last = self
            .items
            .iter()
            .position(|&g| last_t.is_some() && ud.last_played(&st.ids(g)) == last_t);
        let cands: Vec<usize> = (0..self.items.len()).collect();
        let avoid: Vec<usize> = last.into_iter().chain([self.sel]).collect();
        let Some(i) = pick_random(&cands, &avoid, seed) else {
            return;
        };
        self.sel = i;
        let g = self.items[i];
        if !Self::expanding(st) {
            self.opened = Some(row_key(st, g));
        }
        let n = self.visible_rows(st, area);
        self.top = i.saturating_sub(n / 2).min(self.items.len().saturating_sub(n));
        let e = st.song(g);
        let msg = if e.artist.is_empty() {
            format!("Random pick: {}", e.display_title())
        } else {
            format!("Random pick: {} by {}", e.display_title(), e.artist)
        };
        st.say(msg);
    }

    /// The Random key's tooltip for the list on screen.
    fn random_tip(&self) -> String {
        let (n, noun) = if self.view == View::Licks {
            (self.lick_items.len(), "lick")
        } else {
            (self.items.len(), "song")
        };
        let from = if self.query.is_empty() {
            "this list".to_string()
        } else {
            format!(
                "the {} matching your search",
                if n == 1 {
                    format!("1 {noun}")
                } else {
                    format!("{} {noun}s", fmt_int(n as i64))
                }
            )
        };
        format!("Random {noun}: pick one from {from} (Ctrl R)")
    }

    /// Open a sidebar page (Home included).
    pub fn go(&mut self, st: &mut AppState, v: View) {
        if v == View::Home {
            self.query.clear();
            st.previewer.stop();
        }
        self.view = v;
        self.sel = 0;
        self.top = 0;
    }

    // -- keys ---------------------------------------------------------------------------------------------------

    /// Keyboard and wheel input for the library page (and its dialogs). Returns true if it was used.
    pub fn handle(&mut self, st: &mut AppState, area: Rect, ev: &Event) -> bool {
        // (the library may have been read again since the last frame drew: the rows held here follow first)
        // (nothing to follow before the list was first worked out)
        if self.key.is_some() {
            self.refresh(st);
        }
        if self.text_box.is_some() {
            self.handle_text(st, ev);
            return true;
        }
        if self.menu.is_some() {
            self.handle_menu(st, ev);
            return true;
        }
        if self.picker.is_some() {
            self.handle_picker(st, ev);
            return true;
        }
        match ev {
            Event::Text(s) => {
                let mut skip = self.skip_text.take(); // (the first letter only: "Reptilia" lost its l)
                let mut typed: String = s
                    .chars()
                    // (the letter of the key that opened the library: L on Home)
                    .filter(|c| !skip.take().is_some_and(|k| c.to_ascii_lowercase() == k))
                    .collect();
                // (a Space for play or preview isn't a search, P53.2: nor over words that are selected)
                if self.query.is_empty() || self.field.all_selected(&self.query) {
                    typed = typed.trim_start().to_string();
                }
                if self.field.insert(&mut self.query, &typed, QUERY_MAX) {
                    self.sel = 0;
                    self.top = 0;
                }
                true
            }
            Event::Paste(_) | Event::Copy | Event::Cut => self.search_key(st, ev),
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let ctrl = modifiers.command;
                self.skip_text = None;
                // (the search box's own keys first; Ctrl F opens it: the old words selected)
                if *key == Key::F && ctrl {
                    self.field.select_all(&self.query);
                    return true;
                }
                if self.search_key(st, ev) {
                    return true;
                }
                if self.view == View::Licks {
                    return self.handle_licks_key(st, area, *key, *modifiers);
                }
                let n = self.items.len();
                match key {
                    Key::Backspace if self.query.is_empty() => self.view = View::All,
                    Key::Escape => {
                        if !self.query.is_empty() {
                            self.query.clear();
                        } else if self.view != View::All {
                            self.view = View::All;
                        } else {
                            st.previewer.stop();
                            self.view = View::Home;
                        }
                    }
                    Key::D if ctrl => self.act(st, area, "fav"),
                    Key::R if ctrl => self.random(st, area),
                    Key::P if ctrl => self.act(st, area, "addto"),
                    Key::Delete => self.act(st, area, "remove"),
                    Key::ArrowDown => self.sel = (self.sel + 1).min(n.saturating_sub(1)),
                    Key::ArrowUp => self.sel = self.sel.saturating_sub(1),
                    Key::PageDown => {
                        self.sel = (self.sel + self.visible_rows(st, area)).min(n.saturating_sub(1))
                    }
                    Key::PageUp => self.sel = self.sel.saturating_sub(self.visible_rows(st, area)),
                    Key::Home if ctrl => self.sel = 0,
                    Key::End if ctrl => self.sel = n.saturating_sub(1),
                    Key::Enter => self.act(st, area, if modifiers.shift { "play" } else { "play_now" }),
                    Key::Tab => self.act(st, area, "sort"),
                    Key::F5 => self.act(st, area, "rescan"),
                    _ => return false,
                }
                self.sel = self.sel.min(self.items.len().saturating_sub(1));
                self.ensure_visible(st, area);
                true
            }
            Event::MouseWheel { unit, delta, .. } => {
                let notches = wheel_notches(*unit, delta.y);
                let pos = st.ctx.input(|i| i.pointer.hover_pos()).unwrap_or_default();
                if self.side_rect.contains(pos) {
                    self.side_scroll = (self.side_scroll - notches * 40.0).clamp(0.0, self.side_max);
                } else {
                    let n = if self.view == View::Licks {
                        self.lick_items.len()
                    } else {
                        self.items.len()
                    };
                    // (every delta kept, fractions too: a touchpad's small ones were cut to nothing. P27.2)
                    let max_top = n.saturating_sub(self.visible_rows(st, area)) as f32;
                    if self.top != self.top_seen {
                        self.target = self.top as f32;
                    }
                    let t = (self.target - notches * 3.0).clamp(0.0, max_top.max(0.0));
                    self.scroll_to(t, false);
                    self.scroll_at = Some(Instant::now());
                }
                true
            }
            _ => false,
        }
    }

    /// An event for the search box (the songs' and the licks'). True: it took it.
    fn search_key(&mut self, st: &mut AppState, ev: &Event) -> bool {
        let done = self.field.event(&st.ctx, &mut self.query, ev, QUERY_MAX);
        if done == Some(Edit::Changed) {
            self.sel = 0;
            self.top = 0;
        }
        done.is_some()
    }

    fn handle_picker(&mut self, st: &mut AppState, ev: &Event) {
        let Some(g) = self.picker else { return };
        let n = st.song(g).arrangements.len().max(1);
        if let Event::MouseWheel { unit, delta, .. } = ev {
            self.picker_scroll -= wheel_notches(*unit, delta.y);
        }
        if let Event::Key {
            key, pressed: true, ..
        } = ev
        {
            match key {
                Key::Escape | Key::Backspace => self.picker = None,
                Key::ArrowDown | Key::ArrowRight => {
                    self.picker_sel = (self.picker_sel + 1) % n;
                    self.picker_follow = true;
                }
                Key::ArrowUp | Key::ArrowLeft => {
                    self.picker_sel = (self.picker_sel + n - 1) % n;
                    self.picker_follow = true;
                }
                Key::Enter | Key::Space => self.choose(st, self.picker_sel),
                Key::F => self.toggle_favorite(st, Some(g)),
                Key::P => self.menu = Some(g),
                k => {
                    if let Some(d) = digit(*k)
                        && d >= 1
                        && d <= n
                    {
                        self.choose(st, d - 1);
                    }
                }
            }
        }
    }

    fn handle_menu(&mut self, st: &mut AppState, ev: &Event) {
        let Some(g) = self.menu else { return };
        if let Event::MouseWheel { unit, delta, .. } = ev {
            self.menu_scroll -= wheel_notches(*unit, delta.y);
        }
        if let Event::Key {
            key, pressed: true, ..
        } = ev
        {
            match key {
                Key::Escape | Key::Enter | Key::Backspace => self.menu = None,
                Key::N => {
                    self.menu = None;
                    self.new_playlist(Some(SongRef::of(st.song(g))), Some('n'));
                }
                k => {
                    let names: Vec<String> = st.userdata.playlists.iter().map(|p| p.0.clone()).collect();
                    if let Some(d) = digit(*k)
                        && d >= 1
                        && d <= names.len().min(9)
                    {
                        let ids = st.ids(g);
                        st.userdata.toggle_in_playlist(&names[d - 1], &ids);
                    }
                }
            }
        }
    }

    fn handle_text(&mut self, st: &mut AppState, ev: &Event) {
        let Some(tb) = &mut self.text_box else { return };
        match ev {
            Event::Key {
                key: Key::Escape,
                pressed: true,
                ..
            } => self.text_box = None,
            Event::Key {
                key: Key::Enter,
                pressed: true,
                ..
            } => {
                if let Some(tb) = self.text_box.take() {
                    self.text_ok(st, tb);
                }
            }
            _ if tb.asks() => {}
            Event::Text(s) => {
                let mut skip = tb.skip.take();
                let typed: String = s
                    .chars()
                    .filter(|c| !skip.take().is_some_and(|k| c.to_ascii_lowercase() == k))
                    .collect();
                tb.field.insert(&mut tb.text, &typed, QUERY_MAX);
            }
            _ => {
                tb.field.event(&st.ctx, &mut tb.text, ev, QUERY_MAX);
            }
        }
    }

    // -- drawing ------------------------------------------------------------------------------------------------

    /// Animate the selected row open, and play its preview once it has stayed selected for a moment (unless its
    /// preview key stopped it).
    fn update_selection(&mut self, st: &mut AppState) {
        let on = Self::expanding(st);
        let dt = st.ctx.input(|i| i.stable_dt).min(0.1);
        // (with the switch off, only a row a click opened opens; its preview waits for its key)
        let song = if self.menu.is_none() && self.text_box.is_none() {
            self.selected()
        } else {
            None
        }
        .filter(|&g| on || self.opened.as_deref() == Some(row_key(st, g).as_str()));
        let target = song.map(|g| st.song(g).id());
        // rows open by their file, not the song id: the same file in two library folders is two rows of one id
        let row = song.map(|g| row_key(st, g));
        let mut keys: Vec<String> = self.grow.keys().cloned().collect();
        if let Some(r) = &row
            && !keys.contains(r)
        {
            keys.push(r.clone());
        }
        for sid in keys {
            let g = self.grow.get(&sid).copied().unwrap_or(0.0);
            let g = if Some(&sid) == row.as_ref() {
                (g + dt * 5.0).min(1.0)
            } else {
                (g - dt * 6.0).max(0.0)
            };
            if g <= 0.0 {
                self.grow.remove(&sid);
            } else {
                if g < 1.0 {
                    st.ctx.request_repaint();
                }
                self.grow.insert(sid, g);
            }
        }
        if let Some(pg) = self.picker {
            if on {
                let e = st.song(pg).clone();
                st.previewer.request(&e);
            }
            return;
        }
        if song != self.sel_song {
            self.sel_song = song;
            self.sel_since = Instant::now();
            self.quiet = None;
            if let Some(w) = st.previewer.want()
                && Some(&w) != target.as_ref()
            {
                st.previewer.stop();
            }
        } else if let Some(g) = song {
            let e = st.song(g).clone();
            if on
                && self.sel_since.elapsed().as_secs_f32() >= PREVIEW_DELAY
                && self.quiet.as_ref() != target.as_ref()
            {
                st.previewer.request(&e);
            } else if self.sel_since.elapsed().as_secs_f32() < PREVIEW_DELAY {
                st.ctx
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }

    /// Drawn in this pass. Coming back from elsewhere selects the old search.
    fn seen(&mut self, pass: u64) {
        if self.drawn_pass.is_some_and(|was| pass > was + 1) {
            self.field.select_all(&self.query);
        }
        self.drawn_pass = Some(pass);
    }

    pub fn ui(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect) {
        self.seen(ui.ctx().cumulative_pass_nr());
        self.ui_part(ui, st, area, Part::All);
    }

    /// A dialog (picker, playlist menu, name box) is up.
    pub fn has_dialog(&self) -> bool {
        self.picker.is_some() || self.menu.is_some() || self.text_box.is_some()
    }

    /// The page, its dialogs, or both (glass dialogs go over a captured copy of the page, see `App::pages`).
    pub fn ui_part(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect, part: Part) {
        self.refresh(st);
        self.update_selection(st);
        if part == Part::Dialogs {
            self.draw_dialogs(ui, st, area);
            return;
        }
        let p = ui.painter().clone();
        let th = t();
        let (side, main) = page_rects(area);
        self.draw_sidebar(ui, st, side);
        // header: title and count, the search box, the sort
        let hy = main.min.y + px(26.0);
        let title = self.view.title();
        let tr = txt(
            &p,
            &title,
            pos2(main.min.x, hy),
            28.0,
            th.text,
            800,
            Align2::LEFT_CENTER,
            Some(snap(main.width() / 3.0)),
        );
        let licks = self.view == View::Licks;
        let total = if licks {
            st.userdata.licks.len()
        } else {
            self.counts(st).all
        };
        let shown = if licks {
            self.lick_items.len()
        } else {
            self.items.len()
        };
        let noun = if licks { "licks" } else { "songs" };
        let mut count = if shown != total {
            format!("{} of {}", fmt_int(shown as i64), fmt_int(total as i64))
        } else if licks && total == 1 {
            "1 lick".to_string()
        } else if licks {
            format!("{} {noun}", fmt_int(total as i64))
        } else {
            crate::home::songs(total) // ("1 song", P53.2)
        };
        if st.scanning() {
            use std::sync::atomic::Ordering::Relaxed;
            count += &format!(
                "  ·  scanning {}/{}",
                fmt_int(st.library.done.load(Relaxed) as i64),
                fmt_int(st.library.total.load(Relaxed) as i64)
            );
            st.ctx
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        let sort_label = format!("Sort: {}", SORTS[self.sort]);
        let sw = button_width(&st.ctx, &sort_label, "Tab", 14.0, false);
        let sort = Rect::from_min_size(pos2(main.max.x - sw, hy - px(24.0)), vec2(sw, px(48.0)));
        if !licks
            && button(
                ui,
                sort,
                "lib-sort",
                &sort_label,
                "Tab",
                ButtonStyle {
                    size: 14.0,
                    r: Some(16.0),
                    ..Default::default()
                },
            )
            .clicked()
        {
            self.act(st, area, "sort");
        }
        let bw = trunc_px((380.0 * scale()).min(ipx(main.width()) * 0.34));
        let box_right = if licks { main.max.x } else { sort.min.x - px(18.0) };
        let boxr = Rect::from_min_size(pos2(box_right - bw, hy - px(26.0)), vec2(bw, px(52.0)));
        {
            // a click on Clear empties the search (as Esc does)
            let mut hot = (false, false);
            if !self.query.is_empty() {
                let cr = search_clear_rect(ui.ctx(), boxr);
                let resp = interact(ui, cr, "lib-search-clear", Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                hot = (resp.hovered(), resp.is_pointer_button_down_on());
                if resp.clicked() {
                    self.query.clear();
                    self.sel = 0;
                    self.top = 0;
                }
            }
            draw_search(
                &p,
                boxr,
                &self.query,
                &self.field,
                // (the songs it searches: this view's, not the whole library's, P53.2; the hint shows only with
                // nothing typed, when the list is the whole view)
                &match (licks, shown) {
                    (true, 1) => "Type to search 1 lick".to_string(),
                    (true, _) => format!("Type to search {} {noun}", fmt_int(shown as i64)),
                    (false, _) => format!("Type to search {}", crate::home::songs(shown)),
                },
                &[],
                hot,
            );
        }
        txt(
            &p,
            &count,
            pos2(tr.max.x + px(14.0), hy + px(2.0)),
            15.0,
            th.caption,
            600,
            Align2::LEFT_CENTER,
            Some(boxr.min.x - tr.max.x - px(28.0)),
        );
        // the toolbar along the bottom, then the list in a screen between
        let bar = Rect::from_min_size(
            pos2(main.min.x, main.max.y - px(64.0)),
            vec2(main.width(), px(64.0)),
        );
        self.draw_toolbar(ui, st, area, bar);
        let top = hy + px(26.0) + px(20.0);
        let well = Rect::from_min_max(pos2(main.min.x, top), pos2(main.max.x, bar.min.y - px(20.0)));
        if licks {
            self.draw_licks(ui, st, area, well);
        } else {
            self.draw_list(ui, st, area, well);
        }
        if let Some((msg, at)) = &st.toast {
            if at.elapsed().as_secs_f32() < 5.0 {
                widgets::toast(&p, msg, pos2(centerx(well), well.max.y - px(36.0)), "");
                st.ctx
                    .request_repaint_after(std::time::Duration::from_millis(250));
            } else {
                st.toast = None;
            }
        }
        if part == Part::All {
            self.draw_dialogs(ui, st, area);
        }
    }

    fn draw_dialogs(&mut self, ui: &Ui, st: &mut AppState, area: Rect) {
        if self.picker.is_some() {
            self.draw_picker(ui, st, area);
        }
        if self.menu.is_some() {
            self.draw_menu(ui, st, area);
        }
        if self.text_box.is_some() {
            self.draw_text_box(ui, st, area);
        }
    }

    fn draw_toolbar(&mut self, ui: &Ui, st: &mut AppState, area: Rect, bar: Rect) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = st.ctx.clone();
        paint::raised(&p, bar, Some(22.0), 6.0, Fill::Base, 0.0);
        let fav_on = self
            .selected()
            .is_some_and(|g| st.userdata.is_favorite(&st.ids(g)));
        let mut left: Vec<(&str, Vec<&str>, &str, &str)> = if self.view == View::Licks {
            vec![
                ("Play the lick", vec!["Enter"], "lick_open", ""),
                ("Delete", vec!["Del"], "lick_delete", "danger"),
            ]
        } else {
            vec![
                (
                    "Favourite",
                    vec!["Ctrl", "D"],
                    "fav",
                    if fav_on { "fav" } else { "fav_off" },
                ),
                ("Add to playlist", vec!["Ctrl", "P"], "addto", ""),
            ]
        };
        if matches!(self.view, View::Playlist(_)) {
            left.push(("Remove", vec!["Del"], "remove", ""));
            left.push(("Rename", vec![], "rename_pl", ""));
            left.push(("Delete playlist", vec![], "delete_pl", "danger"));
        }
        if self.view != View::Licks {
            left.push(("Preview the selected song", vec![], "select_preview", "switch"));
        }
        let mut right: Vec<(&str, Vec<&str>, &str, &str)> = vec![
            ("Rescan", vec!["F5"], "rescan", "dim"),
            ("Fullscreen", vec!["F11"], "fullscreen", "dim"),
            ("Settings", vec!["F2"], "settings", "dim"),
        ];
        let h = px(46.0);
        let cy = centery(bar);
        let width = |label: &str, keys: &[&str], kind: &str| -> f32 {
            let mut w = text::width(&ctx, label, Style::new(14.0, 700, th.text)) + px(28.0);
            // a chord's keys on one cap (P54.19)
            w += if keys.is_empty() {
                0.0
            } else {
                keycap_width(&ctx, &keys.join(" "), 11.0) + px(8.0)
            };
            if kind.starts_with("fav") {
                w += px(22.0);
            }
            if kind == "switch" {
                w += px(48.0) + px(12.0);
            }
            w
        };
        // a narrow window (or a playlist's five keys): give way step by step until both ends fit with a gap
        // (P37.4: at 1440 a playlist's switch ran under Rescan): a shorter preview label, the right's keycaps, no
        // Fullscreen key (F11 still works), the left's keycaps, shorter labels
        type Tool<'a> = (&'a str, Vec<&'a str>, &'a str, &'a str);
        let need = |l: &[Tool<'_>], r: &[Tool<'_>]| -> f32 {
            let side = |v: &[Tool<'_>]| -> f32 {
                v.iter()
                    .map(|(lb, k, _, kind)| {
                        width(lb, k, kind) + px(4.0) + if *kind == "switch" { px(12.0) } else { 0.0 }
                    })
                    .sum()
            };
            side(l) + side(r) + px(20.0) + px(24.0)
        };
        for step in 0..5 {
            if need(&left, &right) <= bar.width() {
                break;
            }
            match step {
                0 => {
                    for t in left.iter_mut().filter(|t| t.3 == "switch") {
                        t.0 = "Preview";
                    }
                }
                1 => right.iter_mut().for_each(|t| t.1.clear()),
                2 => right.retain(|t| t.2 != "fullscreen"),
                3 => left.iter_mut().for_each(|t| t.1.clear()),
                _ => {
                    for t in left.iter_mut() {
                        t.0 = match t.0 {
                            "Add to playlist" => "Add to…",
                            "Start the riff over" => "Start over",
                            l => l,
                        };
                    }
                }
            }
        }
        let mut acts: Vec<&str> = Vec::new();
        let tool = |x: f32,
                    label: &str,
                    keys: &[&str],
                    action: &'static str,
                    kind: &str,
                    acts: &mut Vec<&str>|
         -> f32 {
            let r = Rect::from_min_size(pos2(x, cy - snap(h / 2.0)), vec2(width(label, keys, kind), h));
            let resp = interact(ui, r, ("lib-tool", action), Sense::click());
            let hot = resp.hovered();
            if hot && kind != "switch" {
                paint::raised(&p, r, Some(14.0), 3.0, Fill::Base, 0.0);
            }
            if hot {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let mut tx = r.min.x + px(14.0);
            if kind.starts_with("fav") {
                draw_star(&p, pos2(tx + px(7.0), cy), 7.0, kind == "fav");
                tx += px(22.0);
            }
            let col = match kind {
                "danger" => th.miss,
                "dim" => th.text_2,
                _ => th.text,
            };
            let tr = txt(
                &p,
                label,
                pos2(tx, cy),
                14.0,
                col,
                if kind == "dim" { 600 } else { 700 },
                Align2::LEFT_CENTER,
                None,
            );
            if !keys.is_empty() {
                let kx = tr.max.x + px(8.0);
                keycap(
                    &p,
                    &keys.join(" "),
                    pos2(kx, cy),
                    Align2::LEFT_CENTER,
                    11.0,
                    CapOn::Material,
                );
            }
            if kind == "switch" {
                // sw.midleft = (t.right + 12, cy)
                let (sw_w, sw_h) = (px(48.0), px(26.0));
                let sw =
                    Rect::from_min_size(pos2(tr.max.x + px(12.0), cy - snap(sw_h / 2.0)), vec2(sw_w, sw_h));
                widgets::draw_switch(&p, sw, egui::Id::new("libpreview"), LibView::expanding(st));
            }
            if resp.clicked() {
                acts.push(action);
            }
            r.max.x
        };
        let mut x = bar.min.x + px(10.0);
        for (label, keys, action, kind) in &left {
            if *kind == "switch" {
                // a thin line before the switch
                let lx = x + px(6.0);
                line(
                    &p,
                    pos2(lx, cy - px(14.0)),
                    pos2(lx, cy + px(14.0)),
                    line_w(),
                    th.line,
                );
                x += px(12.0);
            }
            x = tool(x, label, keys, static_str(action), kind, &mut acts) + px(4.0);
        }
        let total: f32 = right
            .iter()
            .map(|(l, k, _, kind)| width(l, k, kind) + px(4.0))
            .sum();
        let mut x = bar.max.x - px(10.0) - total + px(4.0);
        for (label, keys, action, kind) in &right {
            x = tool(x, label, keys, static_str(action), kind, &mut acts) + px(4.0);
        }
        for a in acts {
            self.act(st, area, a);
        }
    }

    /// x of each column in the song list: star, cover, song, parts, tuning, level, best, length (at its right
    /// edge). The parts (L R C B) and the level (P37.6b) give way in a narrow list: the parts first.
    /// The library with no songs (P54.7, the UX review's empty state): a centred card saying what songs are and
    /// where they go, an "Add a folder…" key (the system's folder picker) and the drop hint; not the red error line
    /// it was, as an empty library is where everyone starts.
    fn draw_empty_library(&mut self, ui: &Ui, st: &AppState, r: Rect) {
        let p = ui.painter();
        let th = t();
        let ctx = &st.ctx;
        let pad = px(28.0);
        let w = r.width().min(px(620.0));
        let inner = w - 2.0 * pad;
        let body = Style::new(14.0, 500, th.text_2);
        let lines = text::wrap(ctx, &crate::home::songs_note(st), body, inner);
        let lh = text::line_height(ctx, body) + px(3.0);
        let head = Style::new(20.0, 800, th.text);
        let head_h = text::line_height(ctx, head);
        let bh = px(44.0);
        let hint = if st.dirs.is_empty() {
            "or drop a folder of songs on this window"
        } else {
            "or drop a song file or a folder on this window"
        };
        // (a crate of records over the words, D1033, where the window has room for it)
        let words_h =
            pad + head_h + px(10.0) + lines.len() as f32 * lh + px(18.0) + bh + px(12.0) + px(18.0) + pad;
        let pic_h = (r.height() - px(40.0) - words_h - px(20.0)).min(px(130.0));
        let pic_h = if pic_h >= px(60.0) { pic_h } else { 0.0 };
        let h = words_h + if pic_h > 0.0 { pic_h + px(20.0) } else { 0.0 };
        let card = Rect::from_min_size(
            pos2(r.center().x - w / 2.0, r.min.y + px(30.0)),
            vec2(w, h.min(r.height() - px(40.0)).max(px(160.0))),
        );
        paint::card(p, card, 20.0, false);
        let mut y = card.min.y + pad;
        if pic_h > 0.0 {
            let at = pos2(card.center().x - pic_h * 0.65, y);
            crate::drawn::crate_of_records(p, Rect::from_min_size(at, vec2(pic_h * 1.3, pic_h)));
            y += pic_h + px(20.0);
        }
        text::draw(
            p,
            "No songs yet",
            pos2(card.center().x, y),
            Align2::CENTER_TOP,
            head,
            Some(inner),
        );
        y += head_h + px(10.0);
        for l in &lines {
            text::draw(p, l, pos2(card.center().x, y), Align2::CENTER_TOP, body, None);
            y += lh;
        }
        y += px(18.0);
        let label = "Add a folder…";
        let bw = button_width(ctx, label, "", 15.0, true);
        let b = Rect::from_min_size(pos2(card.center().x - bw / 2.0, y), vec2(bw, bh));
        if button(
            ui,
            b,
            "lib-empty-add",
            label,
            "",
            ButtonStyle {
                primary: true,
                icon: Some(Icon::Plus),
                size: 15.0,
                r: Some(14.0),
                ..Default::default()
            },
        )
        .clicked()
        {
            self.reqs.push(Req::AddFolder);
        }
        text::draw(
            p,
            hint,
            pos2(card.center().x, b.max.y + px(12.0)),
            Align2::CENTER_TOP,
            Style::new(13.0, 600, th.caption),
            Some(inner),
        );
    }

    fn columns(r: Rect) -> [f32; 8] {
        let s = scale();
        let x = r.min.x + px(12.0);
        let inner = r.width() - px(24.0);
        let (tun_w, best_w, len_w) = (
            trunc_px((150.0 * s).min(ipx(inner) * 0.17)),
            trunc_px((140.0 * s).min(ipx(inner) * 0.16)),
            px(70.0),
        );
        let level_w = if inner > px(560.0) { px(84.0) } else { 0.0 };
        let parts_w = match inner {
            w if w > px(PARTS_WORDS_FROM) => px(PARTS_WORDS_W),
            w if w > px(720.0) => px(PARTS_LETTERS_W),
            _ => 0.0,
        };
        let length = x + inner;
        let best = length - len_w - best_w;
        let level = best - level_w;
        let tuning = level - tun_w;
        let parts = tuning - parts_w;
        let art = x + px(30.0);
        [x, art, art + px(56.0), parts, tuning, level, best, length]
    }

    /// The songs on a screen: a header of columns, then a row each (a star for favourites, the cover, title and
    /// artist, tuning, your best, length); the selected song raised out of it, opened up with its cover, preview and
    /// Play when expanding is on.
    fn draw_list(&mut self, ui: &Ui, st: &mut AppState, area: Rect, well: Rect) {
        let _steady = qrs_ui::text::steady();
        let p = ui.painter().clone();
        let th = t();
        let bass_input = st.instrument().is_bass();
        paint::display(&p, well, Some(24.0), 6.0);
        let mut r = Rect::from_min_size(
            pos2(well.min.x + px(12.0), well.min.y + px(10.0) + px(34.0)),
            vec2(well.width() - px(24.0), well.height() - px(10.0) - px(34.0)),
        );
        let [c_star, c_art, c_song, c_parts, c_tun, c_lvl, c_best, c_len] = Self::columns(r);
        // the part badges' legend in a band at the well's foot, while the PARTS column shows (P54.6)
        // (not over an empty list: nothing for it to explain, P54.13)
        let empty = self.items.is_empty() || self.shot_empty;
        // (names in every row or letters in every row, by whether three names fit the column at this text size)
        let room = c_tun - c_parts - px(CHIP_GAP * 2.0);
        let words = words_width(&st.ctx, &['L', 'R', 'B']) <= room;
        let legend_h = if c_tun > c_parts && !words && !empty {
            px(LEGEND_H)
        } else {
            0.0
        };
        r.max.y -= legend_h;
        self.list = Some(r);
        let bass = st.instrument().is_bass();
        let hy = well.min.y + px(10.0) + px(17.0);
        // the column heads: a click on SONG, LEVEL, BEST or LENGTH sorts by it (SONG: artist, again: title)
        let mut sort_to: Option<usize> = None;
        let mode = SORTS[self.sort];
        let mut head = |label: &str, x: f32, align: Align2, sorts: Option<(&str, &str)>, tip: &str| {
            let on = sorts.is_some_and(|(a, b)| mode == a || mode == b);
            let col = if on { th.accent_ink } else { th.caption };
            let tr = text::caps(&p, label, anchor_at(pos2(x, hy)), 11.0, col, align, None);
            let hit = tr.expand2(vec2(px(6.0), px(8.0)));
            let resp = interact(ui, hit, ("lib-head", label), Sense::click());
            let Some((a, b)) = sorts else {
                if !tip.is_empty() {
                    resp.tip(tip);
                }
                return;
            };
            if on {
                let cx = if align == Align2::RIGHT_CENTER {
                    tr.min.x - px(9.0)
                } else {
                    tr.max.x + px(9.0)
                };
                icons::icon(&p, Icon::Down, pos2(cx, hy), 11.0, col);
            }
            let then = if mode == a && a != b { b } else { a };
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.tip(format!("Sort by {then}")).clicked() {
                sort_to = Some(sort_index(then));
            }
        };
        head("SONG", c_song, Align2::LEFT_CENTER, Some(("artist", "title")), "");
        if c_tun > c_parts {
            head(
                "PARTS",
                c_parts,
                Align2::LEFT_CENTER,
                None,
                "The parts a song has: L lead, R rhythm, C combo, B bass",
            );
        }
        head("TUNING", c_tun, Align2::LEFT_CENTER, None, "");
        if c_best > c_lvl {
            head(
                "LEVEL",
                c_lvl,
                Align2::LEFT_CENTER,
                Some(("difficulty", "difficulty")),
                "",
            );
        }
        head(
            "BEST",
            c_best,
            Align2::LEFT_CENTER,
            Some(("best score", "best score")),
            "",
        );
        head(
            "LENGTH",
            c_len,
            Align2::RIGHT_CENTER,
            Some(("length", "length")),
            "",
        );
        if let Some(i) = sort_to {
            self.sort_by(st, area, i);
        }
        // the Random key over the covers, just left of SONG (P37.10)
        let rk = Rect::from_center_size(pos2(c_art + px(20.0), hy), vec2(px(36.0), px(28.0)));
        let random = !self.items.is_empty() && random_key(ui, rk, "lib-random", &self.random_tip()).clicked();
        let rh = px(ROW_H);
        // (the rows stop 14 pt above the well's foot, clear of its shaded edge and round corners, and fade out into
        // its screen there: cut off at the edge, the last row met the page's lighter grey. Owner report, 2026-11-03)
        let clip = inflate(r, px(8.0), 0.0).intersect(Rect::from_min_max(
            well.min + vec2(px(6.0), px(6.0)),
            pos2(well.max.x - px(6.0), snap(well.max.y - px(14.0) - legend_h)),
        ));
        let lp = p.with_clip_rect(clip);
        // (never past the end while there are rows above: songs found later left the list scrolled past its first,
        // half of it empty)
        self.top = self
            .top
            .min(self.items.len().saturating_sub(self.visible_rows(st, area)));
        self.ease_scroll(st);
        let layout = self.row_layout(st, r);
        let mut acts: Vec<String> = Vec::new();
        let mut clicked_row: Option<(usize, bool)> = None;
        let mut star_hit: Option<usize> = None;
        for (n, &(i, ry, row_height)) in layout.iter().enumerate() {
            let g = self.items[i];
            let e = st.song(g).clone();
            let ids = st.ids(g);
            let extra = row_height - rh;
            let row = Rect::from_min_size(pos2(r.min.x, ry), vec2(r.width(), row_height));
            let chosen = i == self.sel;
            // (hover and clicks: the row inside the list, as row_at and `row and r collide`)
            let resp = interact(ui, row.intersect(r), ("lib-row", g), Sense::click());
            if resp.clicked() {
                clicked_row = Some((i, false));
            }
            if resp.double_clicked() {
                clicked_row = Some((i, true));
            }
            if chosen && ipx(extra) > ipx(px(8.0)) {
                // (its buttons drawn and clicked inside the list only: scrolled half out of it, they ran over the
                // list's foot. Owner report, 2026-11-03)
                let mut cui = egui::Ui::new(
                    ui.ctx().clone(),
                    ui.id().with(("lib-open-clip", g)),
                    egui::UiBuilder::new().layer_id(ui.layer_id()).max_rect(clip),
                );
                cui.set_clip_rect(clip);
                let a = self.draw_open_row(
                    &cui,
                    &lp,
                    st,
                    inflate(row, 0.0, -px(12.0)),
                    g,
                    extra / EXPAND,
                    &mut star_hit,
                );
                acts.extend(a);
                continue;
            }
            let next_chosen = layout.get(n + 1).is_some_and(|l| l.0 == self.sel);
            let hot = resp.hovered();
            if chosen {
                paint::raised(&lp, inflate(row, 0.0, -px(4.0)), Some(12.0), 3.0, Fill::Base, 0.0);
            } else if hot {
                paint::rrect(&lp, inflate(row, 0.0, -px(4.0)), px(12.0), th.screen_hi);
            }
            if !chosen && !next_chosen {
                let y = row.max.y - pixels(1.0);
                line(
                    &lp,
                    pos2(row.min.x + px(12.0), y),
                    pos2(row.max.x - px(12.0), y),
                    line_w(),
                    th.line,
                );
            }
            let cy = centery(row);
            let fav = st.userdata.is_favorite(&ids);
            let star = Rect::from_min_size(pos2(c_star, cy - px(9.0)), Vec2::splat(px(18.0)));
            let star_c = pos2(centerx(star), centery(star));
            if fav {
                paint::glow(&lp, inflate(star, -px(6.0), -px(6.0)), th.accent, 6.0, None, None);
                draw_star(&lp, star_c, 7.0, true);
            } else if hot {
                draw_star(&lp, star_c, 7.0, false);
            }
            if interact(
                ui,
                inflate(star, pixels(8.0), pixels(8.0)).intersect(clip),
                ("lib-star", g),
                Sense::click(),
            )
            .clicked()
            {
                star_hit = Some(g);
            }
            let art_r = Rect::from_min_size(pos2(c_art, cy - px(20.0)), Vec2::splat(px(40.0)));
            if !crate::covers::draw(&lp, &st.covers, &e, ipx(art_r.width()), art_r, 9.0, false) {
                paint::rrect(&lp, art_r, px(9.0), th.screen_hi);
            }
            let tw = c_parts - px(16.0) - c_song;
            // the title, then its rank badge (P37.10): the titles keep their line
            let rank = song_rank(&st.userdata, &ids);
            let tr = txt(
                &lp,
                &e.display_title(),
                pos2(c_song, cy - px(9.0)),
                14.0,
                th.text,
                800,
                Align2::LEFT_CENTER,
                Some(if rank.is_some() { tw - px(RANK_W) } else { tw }),
            );
            if let Some((tier, acc, part)) = &rank {
                let bc = pos2(tr.max.x + px(11.0), cy - px(9.0));
                draw_rank(&lp, bc, *tier);
                let hit = Rect::from_center_size(bc, vec2(px(20.0), px(20.0)));
                if hot && ui.rect_contains_pointer(hit.intersect(clip)) {
                    resp.clone().tip(rank_tip(*acc, part));
                }
            }
            // the album and year on the title (P37.6b: review 3 #8)
            if hot && ui.rect_contains_pointer(tr.intersect(clip)) {
                let about: Vec<String> = [
                    e.album.clone(),
                    if e.year > 0 {
                        e.year.to_string()
                    } else {
                        String::new()
                    },
                ]
                .into_iter()
                .filter(|v| !v.is_empty())
                .collect();
                if !about.is_empty() {
                    resp.clone().tip(about.join("  ·  "));
                }
            }
            let sub = if e.needs_keys {
                "needs keys".to_string()
            } else {
                e.artist.clone()
            };
            // the artist, then the format's mark
            let fmt = format_label(st, g);
            let fw = format_mark_width(&st.ctx, &fmt, 10.0) + px(8.0);
            // (the name has the whole cell: the mark shows after it where there's still room, D1002)
            let sr = txt(
                &lp,
                &sub,
                pos2(c_song, cy + px(10.0)),
                12.0,
                if e.needs_keys { th.miss } else { th.caption },
                500,
                Align2::LEFT_CENTER,
                Some(tw.max(px(40.0))),
            );
            let mx = if sub.is_empty() {
                c_song
            } else {
                sr.max.x + px(8.0)
            };
            // the file's format only on the row under the pointer or the selected one (P37.6b: on every row it was
            // noise to a newcomer); on a bass (P37.6a, D134) NO BASS on the few songs without a bass part
            let mut mx = mx;
            if (hot || chosen) && mx + fw <= c_song + tw + px(8.0) {
                mx = format_mark(&lp, &fmt, pos2(mx, cy + px(10.0)), 10.0).max.x + px(6.0);
            }
            let bw = format_mark_width(&st.ctx, "NO BASS", 10.0);
            if bass_input && bass_part(&e).is_none() && mx + bw <= c_song + tw + px(8.0) {
                format_mark(&lp, "NO BASS", pos2(mx, cy + px(10.0)), 10.0);
            }
            if c_tun > c_parts {
                // the parts it has, by name where the column holds them, else as letters (P61.22)
                let (letters, mut lx) = (levels::part_letters(&e), c_parts);
                // (four names are too many: that row keeps letters, its tip names them)
                let spell = words && words_width(&st.ctx, &letters) <= room;
                for ch in letters {
                    lx = part_chip(&lp, ch, spell, pos2(lx, cy)) + px(CHIP_GAP);
                }
                let cell = Rect::from_min_max(pos2(c_parts, row.min.y), pos2(c_tun - px(6.0), row.max.y));
                if hot && ui.rect_contains_pointer(cell.intersect(clip)) {
                    resp.clone().tip(levels::parts_tip(&e));
                }
            }
            txt(
                &lp,
                &tuning_with_capo(&e, bass_input),
                pos2(c_tun, cy),
                13.0,
                th.text_2,
                500,
                Align2::LEFT_CENTER,
                Some(c_lvl - c_tun - px(14.0)),
            );
            if c_best > c_lvl {
                let cell = Rect::from_min_max(pos2(c_lvl, row.min.y), pos2(c_best - px(6.0), row.max.y));
                match levels::song_level(&e, bass) {
                    Some(lv) => {
                        let pr = levels::draw_pips(&lp, pos2(c_lvl, cy), lv);
                        txt(
                            &lp,
                            &lv.to_string(),
                            pos2(pr.max.x + px(8.0), cy),
                            12.0,
                            levels::level_color(lv),
                            800,
                            Align2::LEFT_CENTER,
                            None,
                        );
                    }
                    None => {
                        txt(
                            &lp,
                            "–",
                            pos2(c_lvl, cy),
                            13.0,
                            th.caption,
                            500,
                            Align2::LEFT_CENTER,
                            None,
                        );
                    }
                }
                if hot && ui.rect_contains_pointer(cell.intersect(clip)) {
                    resp.clone().tip(levels::level_tip(
                        &e,
                        bass,
                        crate::experimental::levels(&st.config),
                    ));
                }
            }
            let best = st.userdata.best(&ids, None);
            // (no full-speed best: the best slow run, with its speed, P54.13, D429)
            let slow = best
                .is_none()
                .then(|| crate::player::progress::slow_best(&st.data.root.join("progress.json"), &ids))
                .flatten();
            let btxt = match slow {
                Some(s) => s.text(),
                None => best_text(best),
            };
            let bcol = if best.is_some() || slow.is_some() {
                th.text
            } else {
                th.caption
            };
            if chosen {
                // the selected row (when it doesn't open up): Play at its end
                let pw = button_width(&st.ctx, "Play", "Enter", 13.0, true);
                let play =
                    Rect::from_min_size(pos2(row.max.x - px(8.0) - pw, cy - px(18.0)), vec2(pw, px(36.0)));
                if button(
                    ui,
                    play,
                    ("lib-play", g),
                    "Play",
                    "Enter",
                    ButtonStyle {
                        primary: true,
                        icon: Some(Icon::Play),
                        size: 13.0,
                        r: Some(12.0),
                        ..Default::default()
                    },
                )
                .clicked()
                {
                    acts.push("play_now".into());
                }
                txt(
                    &lp,
                    &btxt,
                    pos2(c_best, cy),
                    13.0,
                    bcol,
                    700,
                    Align2::LEFT_CENTER,
                    Some(play.min.x - px(10.0) - c_best),
                );
            } else {
                txt(
                    &lp,
                    &btxt,
                    pos2(c_best, cy),
                    13.0,
                    bcol,
                    700,
                    Align2::LEFT_CENTER,
                    Some(c_len - px(70.0) - c_best),
                );
                txt(
                    &lp,
                    &if e.needs_keys {
                        "\u{2013}".to_string()
                    } else {
                        fmt_time(e.length)
                    },
                    pos2(c_len, cy),
                    13.0,
                    th.text_2,
                    500,
                    Align2::RIGHT_CENTER,
                    None,
                );
            }
            if hot {
                st.ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        // the list fades out at the bottom of the screen
        let fade = Rect::from_min_size(
            pos2(well.min.x + px(6.0), well.max.y - px(46.0) - legend_h),
            vec2(well.width() - px(12.0), px(40.0)),
        );
        draw_fade(&p, fade, th.screen);
        if legend_h > 0.0 {
            draw_parts_legend(&p, pos2(c_parts, well.max.y - px(14.0) - legend_h / 2.0));
        }
        // no songs at all (no folder, or folders with nothing in them): one card with the way in (P54.7)
        let no_songs = (!st.scanning() && st.songs.is_empty()) || self.shot_empty;
        if no_songs {
            self.draw_empty_library(ui, st, r);
        } else if self.items.is_empty() {
            let msg = if st.scanning() && st.songs.is_empty() {
                "Reading your library…".to_string()
            } else if !self.query.is_empty() {
                "No songs match your search.".to_string()
            } else {
                match self.view {
                    View::Fav => "No favourites yet: click a song's star (or Ctrl D) to add it.".into(),
                    View::Playlist(_) => {
                        "This playlist is empty: select a song and press Ctrl P (or Add to playlist).".into()
                    }
                    View::Recent => "Nothing played yet.".into(),
                    View::Played => "No finished songs yet.".into(),
                    View::Due => "Nothing due: every song you've played is either recent or at 90%.".into(),
                    View::Over(pc) => {
                        format!("No song played to {pc}% or more at full speed yet: keep going!")
                    }
                    _ => "No songs.".into(),
                }
            };
            txt(
                &p,
                &msg,
                pos2(centerx(well), r.min.y + px(40.0)),
                16.0,
                th.caption,
                600,
                Align2::CENTER_TOP,
                None,
            );
        }
        if layout
            .last()
            .is_some_and(|&(i, y, h)| i + 1 < self.items.len() || y + h > clip.max.y)
        {
            paint::fade_edges(
                &p,
                Rect::from_min_max(pos2(clip.min.x, clip.max.y - px(30.0)), clip.max),
                false,
                true,
                30.0,
                paint::FaceKind::Flat(th.screen),
            );
        }
        self.draw_scrollbar(ui, st, area, r);
        if random {
            self.random(st, area);
        } else if let Some(g) = star_hit {
            self.toggle_favorite(st, Some(g));
        } else if let Some((i, double)) = clicked_row {
            self.sel = i;
            if !Self::expanding(st) {
                self.opened = self.items.get(i).map(|&g| row_key(st, g));
            }
            // a double-click opens the song's page (the part played last), paused: Play starts it
            if double
                && let Some(g) = self.items.get(i).copied()
                && let Some(a) = last_part(st, st.song(g)).cloned()
            {
                st.config.set("last_arrangement", a.name.to_lowercase());
                self.reqs.push(Req::Open { g, part: a.key });
            }
        }
        for a in acts {
            self.act(st, area, &a);
        }
    }

    /// The song list's scroll indicator (owner request, 2026-11-03): a thumb down the right of the well showing where
    /// the rows on screen are in the list; drag it, or click the track, to go there. While it scrolls, a bubble beside
    /// the thumb names the group the top row is in by the sort (`group_of`), fading a second after.
    fn draw_scrollbar(&mut self, ui: &Ui, st: &AppState, area: Rect, r: Rect) {
        let n = self.items.len();
        let vis = self.visible_rows(st, area);
        if n <= vis {
            return;
        }
        let th = t();
        let p = ui.painter();
        let track = Rect::from_min_max(
            pos2(r.max.x + px(2.0), r.min.y + px(4.0)),
            pos2(r.max.x + px(7.0), r.max.y - px(4.0)),
        );
        let max_top = n - vis;
        let th_h = (track.height() * vis as f32 / n as f32).max(px(28.0));
        let span = (track.height() - th_h).max(1.0);
        let resp = interact(
            ui,
            Rect::from_min_max(
                pos2(track.min.x - px(4.0), track.min.y),
                pos2(track.max.x + px(4.0), track.max.y),
            ),
            "lib-scroll",
            Sense::click_and_drag(),
        );
        if (resp.dragged() || resp.clicked())
            && let Some(at) = resp.interact_pointer_pos()
        {
            let f = ((at.y - track.min.y - th_h / 2.0) / span).clamp(0.0, 1.0);
            self.scroll_to(f * max_top as f32, true);
            self.scroll_at = Some(Instant::now());
        }
        let hot = resp.hovered() || resp.dragged();
        if hot {
            st.ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let y = track.min.y + span * self.scroll.clamp(0.0, max_top as f32) / max_top as f32;
        let thumb = Rect::from_min_size(pos2(track.min.x, y), vec2(track.width(), th_h));
        paint::pill(p, thumb, if hot { th.text_2 } else { th.tick });
        // the group bubble
        let Some(at) = self.scroll_at else { return };
        let age = at.elapsed().as_secs_f32();
        let a = if resp.dragged() {
            1.0
        } else {
            (1.0 - (age - 0.9).max(0.0) / 0.35).clamp(0.0, 1.0)
        };
        if a <= 0.0 {
            self.scroll_at = None;
            return;
        }
        st.ctx.request_repaint();
        let Some(label) = self.items.get(self.top).and_then(|&g| self.group_of(st, g)) else {
            return;
        };
        let style = text::Style::new(18.0, 800, th.text.gamma_multiply(a));
        let w = text::width(&st.ctx, &label, style) + px(32.0);
        let h = px(40.0);
        let cy = thumb.center().y.clamp(r.min.y + h / 2.0, r.max.y - h / 2.0);
        let bubble = Rect::from_min_size(pos2(track.min.x - px(14.0) - w, cy - h / 2.0), vec2(w, h));
        p.rect_filled(
            bubble.translate(vec2(0.0, px(3.0))),
            px(14.0),
            Color32::from_black_alpha((60.0 * a) as u8),
        );
        p.rect_filled(bubble, px(14.0), th.screen.gamma_multiply(a));
        p.rect_stroke(
            bubble,
            px(14.0),
            Stroke::new(1.0, th.rim.gamma_multiply(a)),
            egui::StrokeKind::Inside,
        );
        text::draw(p, &label, bubble.center(), Align2::CENTER_CENTER, style, None);
    }

    /// The group a song is in by the list's order, for the scroll bubble: its first letter by artist or title (a
    /// leading "The" skipped, digits as #), the month it was added, when it was last played, its best score's band,
    /// how often it's been played. None in a playlist's own order.
    fn group_of(&self, st: &AppState, g: usize) -> Option<String> {
        if matches!(self.view, View::Playlist(_)) && self.query.is_empty() {
            return None;
        }
        let ud = &st.userdata;
        let s = st.song(g);
        let ids = st.ids(g);
        let letter = |t: &str| -> String {
            let t = t.trim().to_lowercase();
            let t = t.strip_prefix("the ").unwrap_or(&t);
            match t.chars().find(|c| c.is_alphanumeric()) {
                Some(c) if c.is_alphabetic() => c.to_uppercase().collect(),
                _ => "#".into(),
            }
        };
        let month = |secs: f64| {
            use chrono::TimeZone;
            chrono::Local
                .timestamp_opt(secs as i64, 0)
                .single()
                .map(|d| d.format("%B %Y").to_string())
        };
        let mode = if self.view == View::Recent {
            "recently played"
        } else {
            SORTS[self.sort]
        };
        Some(match mode {
            "artist" => letter(&s.artist),
            "title" => letter(&s.display_title()),
            "recently added" => month(s.mtime)?,
            "recently played" => match ud.last_played(&ids) {
                None => "Not played yet".into(),
                Some(t) => {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(t);
                    let days = (now - t) / 86400.0;
                    if days < 1.0 {
                        "Today".into()
                    } else if days < 7.0 {
                        "This week".into()
                    } else {
                        month(t)?
                    }
                }
            },
            "best score" => match ud.best(&ids, None) {
                None => "No score yet".into(),
                Some((_, acc, _)) => match (acc * 100.0).round() as i64 {
                    90.. => "90% and up".into(),
                    80..=89 => "80 to 89%".into(),
                    70..=79 => "70 to 79%".into(),
                    50..=69 => "50 to 69%".into(),
                    _ => "Under 50%".into(),
                },
            },
            "most played" => match ud.plays(&ids) {
                50.. => "50 plays and up".into(),
                10..=49 => "10 to 49 plays".into(),
                1..=9 => "1 to 9 plays".into(),
                _ => "Never played".into(),
            },
            "difficulty" => match levels::song_level(s, st.instrument().is_bass()) {
                Some(l) => format!("{} ({l}/10)", qrs_library::PartLevel::word(l)),
                None => "Not worked out yet".into(),
            },
            "length" => match s.length {
                l if l < 180.0 => "Under 3 minutes".into(),
                l if l < 300.0 => "3 to 5 minutes".into(),
                _ => "Over 5 minutes".into(),
            },
            _ => return None,
        })
    }

    /// The selected song opened up: raised out of the screen, a big cover, its details, the preview with a key to
    /// stop it, and Play (the part you played last) and Pick a part. Returns the actions clicked.
    fn draw_open_row(
        &self,
        ui: &Ui,
        p: &Painter,
        st: &AppState,
        block: Rect,
        g: usize,
        grow: f32,
        star_hit: &mut Option<usize>,
    ) -> Vec<String> {
        let th = t();
        let ctx = &st.ctx;
        let e = st.song(g);
        let ids = st.ids(g);
        let mut acts = Vec::new();
        paint::raised(p, block, Some(20.0), 4.0, Fill::Base, 0.0);
        let pad = px(14.0);
        let size = (block.height() - 2.0 * pad).min(px(124.0));
        let bcy = centery(block);
        let art_r = Rect::from_min_size(pos2(block.min.x + pad, bcy - snap(size / 2.0)), Vec2::splat(size));
        crate::covers::draw(p, &st.covers, e, ipx(size), art_r, 16.0, true);
        let part = last_part(st, e).map(|a| a.name.clone()).unwrap_or_default();
        let play_label = format!("Play {part}");
        let bw = button_width(ctx, &play_label, "Enter", 15.0, true).max(button_width(
            ctx,
            "Pick a part",
            "Shift+Enter",
            14.0,
            false,
        ));
        let play = Rect::from_min_size(
            pos2(block.max.x - pad - px(6.0) - bw, bcy - px(48.0) - px(5.0)),
            vec2(bw, px(48.0)),
        );
        let pick = Rect::from_min_size(pos2(play.min.x, bcy + px(5.0)), vec2(bw, px(44.0)));
        if grow > 0.6 && !e.needs_keys {
            if button(
                ui,
                play,
                ("lib-open-play", g),
                &play_label,
                "Enter",
                ButtonStyle {
                    primary: true,
                    icon: Some(Icon::Play),
                    size: 15.0,
                    r: Some(15.0),
                    ..Default::default()
                },
            )
            .clicked()
            {
                acts.push("play_now".into());
            }
            if button(
                ui,
                pick,
                ("lib-open-pick", g),
                "Pick a part",
                "Shift+Enter",
                ButtonStyle {
                    size: 14.0,
                    r: Some(14.0),
                    ..Default::default()
                },
            )
            .clicked()
            {
                acts.push("play".into());
            }
        }
        let x = art_r.max.x + px(20.0);
        let tw = play.min.x - px(20.0) - x;
        let y = block.min.y + pad + px(4.0);
        let fav = st.userdata.is_favorite(&ids);
        let fmt = format_label(st, g);
        let fw = format_mark_width(ctx, &fmt, 11.0) + px(12.0);
        let rank = song_rank(&st.userdata, &ids);
        let rw = if rank.is_some() { px(RANK_W + 4.0) } else { 0.0 };
        let tr = txt(
            p,
            &e.display_title(),
            pos2(x, y),
            22.0,
            th.text,
            800,
            Align2::LEFT_TOP,
            Some(tw - px(28.0) - fw - rw),
        );
        if let Some((tier, acc, part)) = &rank {
            let bc = pos2(tr.max.x + px(13.0), centery(tr));
            draw_rank(p, bc, *tier);
            let hit = Rect::from_center_size(bc, vec2(px(22.0), px(22.0)));
            interact(ui, hit, ("lib-open-rank", g), Sense::hover()).tip(rank_tip(*acc, part));
        }
        let tr = tr.union(Rect::from_min_size(tr.min, vec2(tr.width() + rw, tr.height())));
        let star = draw_star(p, pos2(tr.max.x + px(16.0), centery(tr)), 8.0, fav);
        format_mark(p, &fmt, pos2(star.max.x + px(12.0), centery(tr)), 11.0);
        if interact(
            ui,
            inflate(star, pixels(8.0), pixels(8.0)),
            ("lib-open-star", g),
            Sense::click(),
        )
        .clicked()
        {
            *star_hit = Some(g);
        }
        if grow < 0.6 {
            return acts;
        }
        let year = if e.year != 0 {
            e.year.to_string()
        } else {
            String::new()
        };
        // (a locked song's length isn't known: no "0:00")
        let length = if e.needs_keys {
            String::new()
        } else {
            fmt_time(e.length)
        };
        let details: Vec<String> = [e.artist.clone(), e.album.clone(), year, length]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect();
        txt(
            p,
            &details.join("  ·  "),
            pos2(x, tr.max.y + px(4.0)),
            14.0,
            th.text_2,
            600,
            Align2::LEFT_TOP,
            Some(tw),
        );
        let parts: Vec<&str> = e.arrangements.iter().map(|a| a.name.as_str()).collect();
        let mut bits = vec![parts.join(", "), tuning_with_capo(e, st.instrument().is_bass())];
        if let Some(lv) = levels::song_level(e, st.instrument().is_bass()) {
            bits.push(format!("{} {lv}/10", qrs_library::PartLevel::word(lv)));
        }
        if let Some((score, acc, _)) = st.userdata.best(&ids, None) {
            bits.push(format!(
                "best {} ({}%)",
                fmt_int(score),
                (acc * 100.0).round() as i64
            ));
        }
        let plays = st.userdata.plays(&ids);
        bits.push(if plays > 0 {
            format!("played {plays}×")
        } else {
            "not played yet".into()
        });
        // (nor its parts, level or plays: the line under them says why)
        if e.needs_keys {
            bits.clear();
        }
        txt(
            p,
            &bits.join("  ·  "),
            pos2(x, tr.max.y + px(26.0)),
            13.0,
            th.caption,
            500,
            Align2::LEFT_TOP,
            Some(tw),
        );
        if e.needs_keys {
            // (what's wrong and, as on Home, the quiet key that fixes it, D1080)
            let looking = st.key_find.running();
            let label = if looking { "Looking…" } else { "Find my keys" };
            let fw = button_width(ctx, "Find my keys", "", 13.0, false);
            let at = pos2(x, tr.max.y + px(52.0));
            let br = Rect::from_min_size(at, vec2(fw, px(30.0)));
            let style = ButtonStyle {
                size: 13.0,
                r: Some(10.0),
                plain: true,
                enabled: !looking,
                ..Default::default()
            };
            if button(ui, br, ("lib-findkeys", g), label, "", style).clicked() {
                acts.push("findkeys".into());
            }
            txt(
                p,
                "This psarc needs RS's keys",
                pos2(br.max.x + px(12.0), br.center().y),
                13.0,
                th.miss,
                700,
                Align2::LEFT_CENTER,
                Some((tw - fw - px(12.0)).max(px(40.0))),
            );
            return acts;
        }
        if !st.previewer.has_engine() {
            return acts;
        }
        let cy = tr.max.y + px(66.0);
        let key = Rect::from_min_size(pos2(x, cy - px(15.0)), Vec2::splat(px(30.0)));
        let playing = st.previewer.want().as_deref() == Some(e.id().as_str());
        if widgets::round_button(
            ui,
            key,
            ("lib-pv", g),
            if playing { Icon::Pause } else { Icon::Play },
            12.0,
            RoundKind::Ivory,
            false,
        )
        .clicked()
        {
            acts.push("preview".into());
        }
        let groove = Rect::from_min_size(
            pos2(key.max.x + px(12.0), cy - px(5.0)),
            vec2(trunc_px((220.0 * scale()).min(ipx(tw) * 0.4)), px(10.0)),
        );
        paint::inset(p, groove, None, 2.0, Fill::Base);
        let pos = if playing { st.previewer.position() } else { None };
        let label = if playing && st.previewer.loading.load(std::sync::atomic::Ordering::Acquire) {
            "loading the preview…".to_string()
        } else if let Some((at, len)) = pos.filter(|(_, l)| *l > 0.0) {
            let u = (at / len).min(1.0);
            let m = px(2.0).max(pixels(1.0));
            let w = trunc_px(ipx(groove.width() - 2.0 * m) * u).max(groove.height() - 2.0 * m);
            paint::pill(
                p,
                Rect::from_min_size(groove.min + vec2(m, m), vec2(w, groove.height() - 2.0 * m)),
                th.accent,
            );
            st.ctx
                .request_repaint_after(std::time::Duration::from_millis(100));
            format!("preview {} / {}", fmt_time(at), fmt_time(len))
        } else if st.previewer.none.lock().ok().and_then(|n| n.clone()).as_deref() == Some(e.id().as_str()) {
            "no preview".to_string()
        } else {
            "preview".to_string()
        };
        txt(
            p,
            &label,
            pos2(groove.max.x + px(12.0), cy),
            12.0,
            th.caption,
            500,
            Align2::LEFT_CENTER,
            Some(play.min.x - groove.max.x - px(30.0)),
        );
        acts
    }

    // -- sidebar ------------------------------------------------------------------------------------------------

    #[cfg(feature = "shots")]
    /// The sidebar's folds read from the config again when next drawn (the screenshots open them).
    pub fn reread_side_folds(&mut self) {
        self.side_open.clear();
    }

    /// The sunken sidebar: the pick (click it: dark or light) and the app's name, Home, the library views, tunings
    /// and playlists, each with its count; the page you're on is raised, in the accent.
    pub fn draw_sidebar(&mut self, ui: &Ui, st: &mut AppState, rect: Rect) {
        let p = ui.painter().clone();
        let th = t();
        self.side_rect = rect;
        // the AMP ROOM button at the foot, on the page itself; the sidebar's well (the list, which scrolls) ends above
        // it (owner request, 2026-11-03: two separate things)
        let amp_h = px(62.0);
        let amp = Rect::from_min_size(pos2(rect.min.x, rect.max.y - amp_h), vec2(rect.width(), amp_h));
        let list = Rect::from_min_max(rect.min, pos2(rect.max.x, snap(amp.min.y - px(16.0))));
        paint::well(&p, list, 26.0);
        let counts = self.counts(st);
        let tc = self.tuning_counts(st);
        let (x0, wd) = (rect.min.x + px(12.0), rect.width() - px(24.0));
        let clip = inflate(list, -px(6.0), -px(6.0));
        let sp = p.with_clip_rect(clip);
        let mut y = rect.min.y + px(14.0) - snap(self.side_scroll);
        let top_y = y;
        let mark = Rect::from_min_size(pos2(x0 + px(6.0), y + px(5.0)), Vec2::splat(px(46.0)));
        draw_pick(&sp, st, mark);
        // (the pick and its name: the theme's key, its next theme named on hover; also Settings › Display)
        let pick_area = Rect::from_min_max(mark.min, pos2(rect.max.x - px(10.0), mark.max.y));
        let pick_resp = interact(ui, pick_area.intersect(clip), "side-pick", Sense::click());
        let hot = pick_resp.hovered();
        if hot {
            st.ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        txt(
            &sp,
            "quickRS",
            pos2(mark.max.x + px(12.0), centery(mark) - px(9.0)),
            17.0,
            th.text,
            800,
            Align2::LEFT_CENTER,
            None,
        );
        let sub = if hot {
            format!(
                "theme: {} \u{2192} {}",
                theme::theme().label(),
                crate::state::next_theme().label()
            )
        } else {
            "Bristol 2026".into()
        };
        txt(
            &sp,
            &sub,
            pos2(mark.max.x + px(12.0), centery(mark) + px(11.0)),
            12.0,
            if hot { th.accent_ink } else { th.caption },
            if hot { 700 } else { 500 },
            Align2::LEFT_CENTER,
            None,
        );
        y = mark.max.y + px(15.0);
        let mut go: Option<View> = None;
        let mut new_pl = false;
        let mut toggle: Option<&'static str> = None;
        let header = |y: &mut f32, label: &str| {
            *y += px(10.0);
            caps(&sp, label, pos2(x0 + px(14.0), *y), 11.0, Align2::LEFT_TOP, None);
            *y += px(20.0);
        };
        // h: the row's height (scale 1); the next row starts int((h + 2) * s) below it
        let mut item = |y: &mut f32,
                        label: &str,
                        view: Option<View>,
                        count: Option<usize>,
                        icon: Option<Icon>,
                        h: f32| {
            let r = Rect::from_min_size(pos2(x0, *y), vec2(wd, px(h)));
            let active = view.as_ref() == Some(&self.view);
            let resp = interact(
                ui,
                r.intersect(clip),
                ("side", label, view.is_none()),
                Sense::click(),
            );
            let hot = resp.hovered();
            if active {
                paint::raised(&sp, r, Some(14.0), 3.0, Fill::Base, 0.0);
            } else if hot {
                paint::raised(&sp, r, Some(12.0), 2.0, Fill::Base, 0.0);
            }
            if hot {
                st.ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let col = if active {
                th.accent_ink
            } else if hot {
                th.text
            } else {
                th.text_2
            };
            let rcy = centery(r);
            let mut x = r.min.x + px(14.0);
            if let Some(View::Over(pc)) = &view {
                let tier = OVER.iter().position(|o| o == pc).unwrap_or(0);
                draw_rank(&sp, pos2(x + px(8.0), rcy), tier);
            }
            if let Some(View::Level(b)) = &view {
                // the band's colour as a dot (the rows' pips in that colour)
                let lv = levels::BANDS[(*b).min(2)].1;
                sp.circle_filled(pos2(x + px(8.0), rcy), px(4.5), levels::level_color(lv));
            }
            // one slot for every row's mark, filled or not, so the words start on one line (R1 L2)
            match icon {
                Some(Icon::Star) => {
                    draw_star(&sp, pos2(x + px(8.0), rcy), 7.0, true);
                }
                Some(ic) => {
                    let icol = if ic == Icon::Plus { th.accent_ink } else { col };
                    icons::icon(&sp, ic, pos2(x + px(8.0), rcy), 16.0, icol);
                }
                None => {}
            }
            x = r.min.x + px(14.0) + px(SIDE_SLOT);
            let count_w = count
                .map(|n| qrs_ui::text::width(&st.ctx, &fmt_int(n as i64), Style::new(12.0, 700, th.caption)));
            txt(
                &sp,
                label,
                pos2(x, rcy),
                14.0,
                col,
                if active { 800 } else { 600 },
                Align2::LEFT_CENTER,
                Some(side_label_w(r.max.x - x, count_w)),
            );
            if let Some(n) = count {
                txt(
                    &sp,
                    &fmt_int(n as i64),
                    pos2(r.max.x - px(14.0), rcy),
                    12.0,
                    th.caption,
                    700,
                    Align2::RIGHT_CENTER,
                    None,
                );
            }
            let resp = match &view {
                Some(View::Over(pc)) => resp.tip(format!(
                    "Songs you've played to {pc}% or more at full speed (the chevrons by their titles: one 65%, two 80%, three 90%)"
                )),
                Some(View::Due) => resp.tip(
                    "Songs you've played before but not for two weeks, not yet at 90% at full speed: the longest unplayed first",
                ),
                Some(View::Level(_)) => resp.tip(
                    "By difficulty, worked out from each part's chart: notes a second, chords, techniques, how high up the neck, tempo (1 easiest, 10 hardest)",
                ),
                Some(View::Tag(_)) => resp.tip(if st.instrument().is_bass() {
                    "Songs whose bass part has it: RS's own list for the part, or what its chart holds"
                } else {
                    "Songs whose guitar part has it: RS's own list for the part, or what its chart holds"
                }),
                _ => resp,
            };
            if resp.clicked() {
                match view {
                    Some(v) => go = Some(v),
                    None => new_pl = true,
                }
            }
            *y += px(h + 2.0);
        };
        item(&mut y, "Home", Some(View::Home), None, Some(Icon::Home), 44.0);
        item(
            &mut y,
            "Saved licks",
            Some(View::Licks),
            Some(counts.licks),
            Some(Icon::Note),
            36.0,
        );
        y += px(6.0);
        header(&mut y, "LIBRARY");
        item(
            &mut y,
            "All songs",
            Some(View::All),
            Some(counts.all),
            Some(Icon::Records),
            36.0,
        );
        item(
            &mut y,
            "Favourites",
            Some(View::Fav),
            Some(counts.fav),
            Some(Icon::Star),
            36.0,
        );
        item(
            &mut y,
            "Recently played",
            Some(View::Recent),
            Some(counts.recent),
            Some(Icon::Clock),
            36.0,
        );
        if st.instrument().is_bass() {
            item(
                &mut y,
                "Has a bass part",
                Some(View::Bass),
                Some(counts.bass),
                None,
                36.0,
            );
        }
        // your own playlists right under LIBRARY, so a new one is easy to spot (P54.20, D344); then the groups
        header(&mut y, "PLAYLISTS");
        for (name, n) in &counts.playlists {
            item(
                &mut y,
                name,
                Some(View::Playlist(name.clone())),
                Some(*n),
                None,
                36.0,
            );
        }
        item(&mut y, "New playlist", None, None, Some(Icon::Plus), 36.0);
        // a group's heading: a fold (click it) when it has FOLD_MIN items or more, open while one of them is the page;
        // a smaller group is a plain heading, always open (P54.20, D344). True: draw its items.
        let mut fold =
            |y: &mut f32, label: &str, key: &'static str, n: usize, on: bool, folded: Option<String>| {
                if !folds(n) {
                    header(y, label);
                    return true;
                }
                let open = on
                    || *self
                        .side_open
                        .entry(key)
                        .or_insert_with(|| st.config.bool(key, false));
                *y += px(10.0);
                let band = Rect::from_min_size(pos2(x0, *y - px(4.0)), vec2(wd, px(24.0)));
                let resp = interact(ui, band.intersect(clip), ("side-fold", key), Sense::click());
                let hot = resp.hovered() && !on;
                let col = if hot { th.text } else { th.caption };
                let cr = text::caps(
                    &sp,
                    label,
                    pos2(x0 + px(14.0), *y),
                    11.0,
                    col,
                    Align2::LEFT_TOP,
                    None,
                );
                icons::icon(
                    &sp,
                    if open { Icon::Down } else { Icon::Right },
                    pos2(cr.max.x + px(10.0), cr.center().y),
                    10.0,
                    col,
                );
                if let Some(f) = folded.filter(|_| !open) {
                    txt(
                        &sp,
                        &f,
                        pos2(band.max.x - px(14.0), cr.center().y),
                        12.0,
                        th.caption,
                        700,
                        Align2::RIGHT_CENTER,
                        None,
                    );
                }
                if hot {
                    st.ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() && !on {
                    toggle = Some(key);
                }
                // (a folded group's heading has no rows under it: the next heading keeps the others' gap, R1 L2)
                *y += px(if open { 20.0 } else { 28.0 });
                open
            };
        // PROGRESS (P54.6, D224): played or not, and the automatic 65 / 80 / 90% playlists; folded, it says how many
        // are played
        let progress_on = matches!(
            self.view,
            View::Played | View::Unplayed | View::Due | View::Over(_)
        );
        let played = format!("{} finished", fmt_int(counts.played as i64));
        if fold(
            &mut y,
            "PROGRESS",
            "side_progress",
            3 + OVER.len(),
            progress_on,
            Some(played),
        ) {
            item(
                &mut y,
                "Finished",
                Some(View::Played),
                Some(counts.played),
                None,
                36.0,
            );
            item(
                &mut y,
                "Not played yet",
                Some(View::Unplayed),
                Some(counts.unplayed),
                None,
                36.0,
            );
            item(&mut y, "Due again", Some(View::Due), Some(counts.due), None, 36.0);
            for (pc, n) in OVER.into_iter().zip(counts.over) {
                item(
                    &mut y,
                    &format!("{pc}% and up"),
                    Some(View::Over(pc)),
                    Some(n),
                    None, // (its rank mark: `draw_rank`)
                    36.0,
                );
            }
        }
        let level_on = matches!(self.view, View::Level(_));
        if fold(
            &mut y,
            "DIFFICULTY",
            "side_difficulty",
            levels::BANDS.len(),
            level_on,
            None,
        ) {
            for (b, (name, lo, hi)) in levels::BANDS.iter().enumerate() {
                item(
                    &mut y,
                    &format!("{name} ({lo}-{hi})"),
                    Some(View::Level(b)),
                    Some(counts.level[b]),
                    None, // (its colour: a dot)
                    36.0,
                );
            }
        }
        // TUNING: the six commonest, the rest as one, the capo songs
        let other: usize = tc.iter().skip(6).map(|t| t.1).sum();
        let tuning_n = tc.len().min(6) + usize::from(other > 0) + usize::from(counts.capo > 0);
        let tuning_on = matches!(self.view, View::Tuning(_) | View::Capo);
        if tuning_n > 0 && fold(&mut y, "TUNING", "side_tuning", tuning_n, tuning_on, None) {
            for (tn, n) in tc.iter().take(6) {
                item(&mut y, tn, Some(View::Tuning(tn.clone())), Some(*n), None, 36.0);
            }
            if other > 0 {
                item(
                    &mut y,
                    "Other tunings",
                    Some(View::Tuning("Other".into())),
                    Some(other),
                    None,
                    36.0,
                );
            }
            if counts.capo > 0 {
                item(
                    &mut y,
                    "Capo songs",
                    Some(View::Capo),
                    Some(counts.capo),
                    None,
                    36.0,
                );
            }
        }
        // TECHNIQUES (P54.10, D252): RS's arrangement properties (or the chart's techniques) as filters
        let tech_on = matches!(self.view, View::Tag(_));
        if !counts.tags.is_empty()
            && fold(
                &mut y,
                "TECHNIQUES",
                "side_techniques",
                counts.tags.len(),
                tech_on,
                None,
            )
        {
            for (id, n) in &counts.tags {
                item(
                    &mut y,
                    qrs_library::parttags::label(id),
                    Some(View::Tag(id.clone())),
                    Some(*n),
                    None,
                    36.0,
                );
            }
        }
        // (side_scroll and side_max in points; the Python app's are pixels, hence its 0.5 and 1 px margins)
        let content = y - top_y + px(12.0);
        self.side_max = snap(content - list.height()).max(0.0);
        self.side_scroll = self.side_scroll.clamp(0.0, self.side_max);
        if self.side_max > 0.0 {
            // the shared fade where rows run on (R2 H2: a heading lost its bottom pixels to the clip). Kept in from
            // the well's sides: the full width showed past its round corners (owner report, 2026-11-03)
            paint::fade_edges_in(
                &p,
                clip.shrink2(vec2(px(4.0), 0.0)),
                self.side_scroll > 0.5,
                self.side_scroll < self.side_max - 0.5,
                24.0,
                paint::FaceKind::Flat(paint::well_face()),
                Some((list, px(26.0))),
            );
            // where in the sidebar you are: a slim thumb down its right
            let track = Rect::from_min_max(
                pos2(list.max.x - px(9.0), list.min.y + px(18.0)),
                pos2(list.max.x - px(5.0), list.max.y - px(18.0)),
            );
            let th_h = (track.height() * list.height() / (list.height() + self.side_max)).max(px(24.0));
            let ty = track.min.y + (track.height() - th_h) * self.side_scroll / self.side_max;
            paint::pill(
                &p,
                Rect::from_min_size(pos2(track.min.x, ty), vec2(track.width(), th_h)),
                th.tick,
            );
        }
        if self.amp.ui(ui, st, amp, self.view == View::Home) {
            self.reqs.push(Req::Room);
        }
        if pick_resp.clicked() {
            st.toggle_theme();
        }
        if let Some(key) = toggle {
            let open = !self.side_open.get(key).copied().unwrap_or(false);
            self.side_open.insert(key, open);
            st.config.set(key, open);
            st.save_config();
        }
        if let Some(v) = go {
            self.go(st, v);
        }
        if new_pl {
            if self.view == View::Home {
                self.view = View::All; // the name box is drawn by the library page
            }
            self.new_playlist(None, None);
        }
    }

    // -- dialogs ------------------------------------------------------------------------------------------------

    /// A full-window catch for clicks outside a dialog; true when one landed outside `panel`.
    fn modal(ui: &Ui, area: Rect, panel: Rect, id: &str) -> bool {
        let p = ui.painter();
        paint::dim(p, area, None);
        let resp = interact(ui, area, ("modal", id), Sense::click());
        resp.clicked()
            && resp
                .interact_pointer_pos()
                .is_some_and(|pos| !panel.contains(pos))
    }

    /// Pick a part: the cover and title, every part with its tuning, best score and plays; Play, favourite, add to
    /// a playlist, back.
    fn draw_picker(&mut self, ui: &Ui, st: &mut AppState, area: Rect) {
        let Some(g) = self.picker else { return };
        let th = t();
        let ctx = st.ctx.clone();
        let e = st.song(g).clone();
        let ids = st.ids(g);
        let rows = e.arrangements.clone();
        let s = scale();
        let (w, h) = (ipx(area.width()), ipx(area.height()));
        let (pad, rh, gap) = (px(28.0), px(62.0), px(6.0));
        let pw = trunc_px((560.0 * s).min(w - 40.0 * s));
        let rest = pad + px(96.0) + px(18.0) + px(16.0) + px(14.0) + px(20.0) + px(52.0) + pad;
        // (as many parts as fit the window; the rest scroll)
        let vis = rows_that_fit(rows.len(), rh, gap, pixels(h as f32) - 2.0 * px(16.0) - rest);
        let max_first = rows.len().saturating_sub(vis);
        if self.picker_follow {
            let first = first_shown(self.picker_scroll, rows.len(), vis, Some(self.picker_sel));
            self.picker_scroll = first as f32;
            self.picker_follow = false;
        }
        self.picker_scroll = self.picker_scroll.clamp(0.0, max_first as f32);
        let first = first_shown(self.picker_scroll, rows.len(), vis, None);
        let n = vis as f32;
        let list_h = 2.0 * px(8.0) + n * rh + (n - 1.0) * gap;
        let ph = rest + list_h;
        let panel = Rect::from_min_size(
            area.min
                + vec2(
                    pixels(((w - ipx(pw)) / 2.0).floor() as f32),
                    pixels(ipx(px(16.0)).max(((h - ipx(ph)) / 2.0).floor()) as f32),
                ),
            vec2(pw, ph),
        );
        let outside = Self::modal(ui, area, panel, "picker");
        let p = ui.painter().clone();
        paint::floating(&p, panel, Some(28.0));
        let art_r = Rect::from_min_size(panel.min + vec2(pad, pad), Vec2::splat(px(96.0)));
        crate::covers::draw(&p, &st.covers, &e, ipx(art_r.width()), art_r, 18.0, true);
        let tx = art_r.max.x + px(18.0);
        let tw = panel.max.x - pad - tx;
        txt(
            &p,
            &e.display_title(),
            pos2(tx, centery(art_r) - px(4.0)),
            24.0,
            th.text,
            800,
            Align2::LEFT_BOTTOM,
            Some(tw),
        );
        let sub: Vec<String> = [e.artist.clone(), e.album.clone(), fmt_time(e.length)]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect();
        let fmt = format_label(st, g);
        let fw = format_mark_width(&ctx, &fmt, 11.0) + px(10.0);
        let sr = txt(
            &p,
            &sub.join("  ·  "),
            pos2(tx, centery(art_r) + px(2.0)),
            15.0,
            th.text_2,
            600,
            Align2::LEFT_TOP,
            Some(tw - fw),
        );
        format_mark(
            &p,
            &fmt,
            pos2(if sub.is_empty() { tx } else { sr.max.x + px(10.0) }, centery(sr)),
            11.0,
        );
        let mut y = art_r.max.y + px(18.0);
        caps(
            &p,
            "CHOOSE A PART",
            pos2(panel.min.x + pad, y),
            12.0,
            Align2::LEFT_TOP,
            None,
        );
        y += px(16.0) + px(14.0);
        let well = Rect::from_min_size(pos2(panel.min.x + pad, y), vec2(pw - 2.0 * pad, list_h));
        paint::well(&p, well, 20.0);
        list_thumb(&p, well, first, vis, rows.len());
        let mut ry = well.min.y + px(8.0);
        let mut chose: Option<usize> = None;
        for (i, a) in rows.iter().enumerate().skip(first).take(vis) {
            let rect = Rect::from_min_size(pos2(well.min.x + px(8.0), ry), vec2(well.width() - px(16.0), rh));
            let resp = interact(ui, rect, ("picker-row", i), Sense::click());
            let on = i == self.picker_sel;
            let hot = resp.hovered();
            if on {
                paint::raised(&p, rect, Some(14.0), 4.0, Fill::Base, 0.0);
            } else if hot {
                paint::raised(&p, rect, Some(14.0), 2.0, Fill::Base, 0.0);
            }
            if hot {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                chose = Some(i);
            }
            let mid = centery(rect) + px(1.0);
            keycap(
                &p,
                &(i + 1).to_string(),
                pos2(rect.min.x + px(14.0), centery(rect)),
                Align2::LEFT_CENTER,
                11.0,
                CapOn::Material,
            );
            let label = format!("{}{}", a.name, if a.bonus { "  (bonus)" } else { "" });
            txt(
                &p,
                &label,
                pos2(rect.min.x + px(52.0), mid),
                17.0,
                if on { th.accent_ink } else { th.text },
                800,
                Align2::LEFT_BOTTOM,
                Some(rect.width() * 0.5),
            );
            let tuning = match a.capo {
                c if c > 0 => format!("{}  ·  capo on fret {c}", a.tuning),
                _ => a.tuning.clone(),
            };
            txt(
                &p,
                &tuning,
                pos2(rect.min.x + px(52.0), mid),
                13.0,
                th.caption,
                500,
                Align2::LEFT_TOP,
                Some(rect.width() * 0.5),
            );
            let best = st.userdata.best(&ids, Some(&a.name));
            let plays = st.userdata.part_plays(&ids, &a.name);
            let rx = rect.max.x - px(16.0);
            if let Some((score, acc, sp)) = best {
                let mut best_s = format!("best {}  ·  {}%", fmt_int(score), (acc * 100.0).round() as i64);
                if sp != 1.0 {
                    best_s += &format!(" at {}%", (sp * 100.0).round() as i64);
                }
                txt(
                    &p,
                    &best_s,
                    pos2(rx, mid),
                    14.0,
                    // (amber for the chosen row only, so it has an edge, R1 L7)
                    if on { th.accent_ink } else { th.text_2 },
                    700,
                    Align2::RIGHT_BOTTOM,
                    None,
                );
            } else {
                txt(
                    &p,
                    if plays > 0 {
                        "no score yet"
                    } else {
                        "not played yet"
                    },
                    pos2(rx, mid),
                    14.0,
                    th.caption,
                    700,
                    Align2::RIGHT_BOTTOM,
                    None,
                );
            }
            if plays > 0 {
                txt(
                    &p,
                    &format!("played {plays}×"),
                    pos2(rx, mid),
                    12.0,
                    th.caption,
                    500,
                    Align2::RIGHT_TOP,
                    None,
                );
            }
            ry += rh + gap;
        }
        let fav = st.userdata.is_favorite(&ids);
        let by = well.max.y + px(20.0);
        let bh = px(52.0);
        let others: [(&str, &str, &str, Option<Icon>); 3] = [
            ("", "F", "fav", Some(if fav { Icon::Star } else { Icon::StarOff })),
            ("Playlist", "P", "addto", None),
            ("Back", "Esc", "back", None),
        ];
        let ow: Vec<f32> = others
            .iter()
            .map(|o| button_width(&ctx, o.0, o.1, 14.0, o.3.is_some()))
            .collect();
        let play_w = pw - 2.0 * pad - ow.iter().sum::<f32>() - px(12.0) * others.len() as f32;
        let play = Rect::from_min_size(pos2(panel.min.x + pad, by), vec2(play_w, bh));
        let part_name = rows
            .get(self.picker_sel)
            .map(|a| a.name.clone())
            .unwrap_or_default();
        let mut act: Option<&str> = None;
        // (narrow: the key cap goes, then the part's name, before the words are cut, P54.13)
        let full = format!("Play {part_name}");
        let fits = |l: &str, k: &str| button_width(&ctx, l, k, 16.0, true) <= play_w;
        let (play_label, play_key) = if fits(&full, "Enter") {
            (full, "Enter")
        } else if fits(&full, "") {
            (full, "")
        } else {
            ("Play".to_string(), "")
        };
        if button(
            ui,
            play,
            "picker-play",
            &play_label,
            play_key,
            ButtonStyle {
                primary: true,
                icon: Some(Icon::Play),
                size: 16.0,
                r: Some(16.0),
                ..Default::default()
            },
        )
        .clicked()
        {
            act = Some("play");
        }
        let mut x = play.max.x + px(12.0);
        for (o, wd) in others.iter().zip(&ow) {
            let r = Rect::from_min_size(pos2(x, by), vec2(*wd, bh));
            let stl = ButtonStyle {
                active: o.2 == "fav" && fav,
                icon: o.3,
                size: 14.0,
                r: Some(16.0),
                ..Default::default()
            };
            if button(ui, r, ("picker-btn", o.2), o.0, o.1, stl).clicked() {
                act = Some(o.2);
            }
            x += wd + px(12.0);
        }
        match act {
            Some("play") => self.choose(st, self.picker_sel),
            Some("fav") => self.toggle_favorite(st, Some(g)),
            Some("addto") => self.menu = Some(g),
            Some(_) => self.picker = None,
            None => {
                if let Some(i) = chose {
                    self.choose(st, i);
                } else if outside {
                    self.picker = None;
                }
            }
        }
    }

    /// Add to playlist: every playlist with a tick where the song already is (1-9 toggle), and a new one.
    fn draw_menu(&mut self, ui: &Ui, st: &mut AppState, area: Rect) {
        let Some(g) = self.menu else { return };
        let th = t();
        let ctx = st.ctx.clone();
        let ids = st.ids(g);
        let names: Vec<String> = st.userdata.playlists.iter().map(|p| p.0.clone()).collect();
        let s = scale();
        let (w, h) = (ipx(area.width()), ipx(area.height()));
        let (pad, rh, gap) = (px(22.0), px(44.0), px(4.0));
        let rest = pad + px(26.0) + px(12.0) + px(18.0) + px(12.0) + px(16.0) + px(48.0) + pad;
        // (as many playlists as fit the window, New playlist under them; the playlists scroll)
        let vis = (rows_that_fit(names.len() + 1, rh, gap, pixels(h as f32) - 2.0 * px(16.0) - rest) - 1)
            .max(names.len().min(1));
        self.menu_scroll = self
            .menu_scroll
            .clamp(0.0, names.len().saturating_sub(vis) as f32);
        let first = first_shown(self.menu_scroll, names.len(), vis, None);
        let n_rows = (vis + 1) as f32;
        let list_h = 2.0 * px(8.0) + n_rows * rh + (n_rows - 1.0) * gap;
        let pw = trunc_px((420.0 * s).min(w - 40.0 * s));
        let ph = rest + list_h;
        let panel = Rect::from_min_size(
            area.min
                + vec2(
                    pixels(((w - ipx(pw)) / 2.0).floor() as f32),
                    pixels(ipx(px(16.0)).max(((h - ipx(ph)) / 2.0).floor()) as f32),
                ),
            vec2(pw, ph),
        );
        let outside = Self::modal(ui, area, panel, "menu");
        let p = ui.painter().clone();
        paint::floating(&p, panel, Some(26.0));
        txt(
            &p,
            "Add to playlist",
            panel.min + vec2(pad, pad),
            18.0,
            th.text,
            800,
            Align2::LEFT_TOP,
            None,
        );
        txt(
            &p,
            &st.song(g).display_title(),
            panel.min + vec2(pad, pad + px(34.0)),
            13.0,
            th.caption,
            500,
            Align2::LEFT_TOP,
            Some(pw - 2.0 * pad),
        );
        let well = Rect::from_min_size(
            panel.min + vec2(pad, pad + px(68.0)),
            vec2(pw - 2.0 * pad, list_h),
        );
        paint::well(&p, well, 18.0);
        list_thumb(&p, well, first, vis, names.len());
        let mut y = well.min.y + px(8.0);
        let mut toggle: Option<String> = None;
        for (i, name) in names.iter().enumerate().skip(first).take(vis) {
            let rect = Rect::from_min_size(pos2(well.min.x + px(8.0), y), vec2(well.width() - px(16.0), rh));
            let resp = interact(ui, rect, ("menu-row", i), Sense::click());
            if resp.hovered() {
                paint::raised(&p, rect, Some(12.0), 3.0, Fill::Base, 0.0);
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                toggle = Some(name.clone());
            }
            let inside = st.userdata.in_playlist(name, &ids);
            let rcy = centery(rect);
            let mut x = rect.min.x + px(14.0);
            if i < 9 {
                x = keycap(
                    &p,
                    &(i + 1).to_string(),
                    pos2(x, rcy),
                    Align2::LEFT_CENTER,
                    11.0,
                    CapOn::Material,
                )
                .max
                .x + px(12.0);
            }
            txt(
                &p,
                name,
                pos2(x, rcy),
                14.0,
                th.text,
                700,
                Align2::LEFT_CENTER,
                Some(rect.max.x - x - px(60.0)),
            );
            if inside {
                icons::icon(
                    &p,
                    Icon::Check,
                    pos2(rect.max.x - px(24.0), rcy),
                    18.0,
                    th.accent_ink,
                );
            } else {
                txt(
                    &p,
                    "add",
                    pos2(rect.max.x - px(14.0), rcy),
                    14.0,
                    th.caption,
                    700,
                    Align2::RIGHT_CENTER,
                    None,
                );
            }
            y += rh + gap;
        }
        let new = Rect::from_min_size(pos2(well.min.x + px(8.0), y), vec2(well.width() - px(16.0), rh));
        let new_resp = interact(ui, new, "menu-new", Sense::click());
        if new_resp.hovered() {
            paint::raised(&p, new, Some(12.0), 3.0, Fill::Base, 0.0);
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let ncy = centery(new);
        icons::icon(
            &p,
            Icon::Plus,
            pos2(new.min.x + px(22.0), ncy),
            16.0,
            th.accent_ink,
        );
        let tr = txt(
            &p,
            "New playlist…",
            pos2(new.min.x + px(38.0), ncy),
            14.0,
            th.text,
            700,
            Align2::LEFT_CENTER,
            None,
        );
        keycap(
            &p,
            "N",
            pos2(tr.max.x + px(10.0), ncy),
            Align2::LEFT_CENTER,
            11.0,
            CapOn::Material,
        );
        let dw = button_width(&ctx, "Done", "Esc", 14.0, false);
        let done = Rect::from_min_size(
            pos2(panel.max.x - pad - dw, well.max.y + px(16.0)),
            vec2(dw, px(48.0)),
        );
        let done_click = button(
            ui,
            done,
            "menu-done",
            "Done",
            "Esc",
            ButtonStyle {
                size: 14.0,
                r: Some(14.0),
                ..Default::default()
            },
        )
        .clicked();
        if let Some(name) = toggle {
            st.userdata.toggle_in_playlist(&name, &ids);
        } else if new_resp.clicked() {
            self.menu = None;
            self.new_playlist(Some(SongRef::of(st.song(g))), None);
        } else if done_click || outside {
            self.menu = None;
        }
    }

    /// A name box: the text in a sunken field ringed in the accent; Cancel / Create.
    fn draw_text_box(&mut self, ui: &Ui, st: &mut AppState, area: Rect) {
        let th = t();
        let ctx = st.ctx.clone();
        let s = scale();
        let (w, h) = (ipx(area.width()), ipx(area.height()));
        let pad = px(24.0);
        let pw = trunc_px((520.0 * s).min(w - 40.0 * s));
        let ph = pad + px(28.0) + px(16.0) + px(52.0) + px(16.0) + px(48.0) + pad;
        let panel = Rect::from_min_size(
            area.min
                + vec2(
                    pixels(((w - ipx(pw)) / 2.0).floor() as f32),
                    pixels(((h - ipx(ph)) / 2.0).floor() as f32),
                ),
            vec2(pw, ph),
        );
        let _ = Self::modal(ui, area, panel, "text");
        let p = ui.painter().clone();
        paint::floating(&p, panel, Some(26.0));
        let Some(tb) = &self.text_box else { return };
        txt(
            &p,
            &tb.title,
            panel.min + vec2(pad, pad),
            20.0,
            th.text,
            800,
            Align2::LEFT_TOP,
            None,
        );
        let boxr = Rect::from_min_size(
            panel.min + vec2(pad, pad + px(44.0)),
            vec2(pw - 2.0 * pad, px(52.0)),
        );
        if tb.asks() {
            txt(
                &p,
                &tb.text,
                pos2(boxr.min.x, centery(boxr)),
                15.0,
                th.text_2,
                600,
                Align2::LEFT_CENTER,
                Some(boxr.width()),
            );
        } else {
            paint::inset(&p, boxr, Some(16.0), 3.0, Fill::Base);
            paint::ring(&p, boxr, Some(16.0), 2.0, th.accent, true);
            let x = pos2(boxr.min.x + px(18.0), centery(boxr));
            let room = boxr.width() - px(42.0);
            tb.field
                .paint(&p, &tb.text, Style::new(17.0, 600, th.text), x.x, x.y, 20.0, room);
            txt(
                &p,
                &tb.text,
                x,
                17.0,
                th.text,
                600,
                Align2::LEFT_CENTER,
                Some(room),
            );
        }
        let verb = tb.verb.clone();
        let ow = button_width(&ctx, &verb, "Enter", 14.0, false);
        let cw = button_width(&ctx, "Cancel", "Esc", 14.0, false);
        let by = boxr.max.y + px(16.0);
        let ok = Rect::from_min_size(pos2(panel.max.x - pad - ow, by), vec2(ow, px(48.0)));
        let cancel = Rect::from_min_size(pos2(ok.min.x - px(12.0) - cw, by), vec2(cw, px(48.0)));
        let c = button(
            ui,
            cancel,
            "text-cancel",
            "Cancel",
            "Esc",
            ButtonStyle {
                size: 14.0,
                r: Some(14.0),
                ..Default::default()
            },
        )
        .clicked();
        let o = button(
            ui,
            ok,
            "text-ok",
            &verb,
            "Enter",
            ButtonStyle {
                primary: true,
                size: 14.0,
                r: Some(14.0),
                ..Default::default()
            },
        )
        .clicked();
        if c {
            self.text_box = None;
        } else if o && let Some(tb) = self.text_box.take() {
            self.text_ok(st, tb);
        }
    }
}

fn static_str(s: &str) -> &'static str {
    match s {
        "fav" => "fav",
        "addto" => "addto",
        "remove" => "remove",
        "rename_pl" => "rename_pl",
        "delete_pl" => "delete_pl",
        "select_preview" => "select_preview",
        "rescan" => "rescan",
        "fullscreen" => "fullscreen",
        "settings" => "settings",
        "lick_open" => "lick_open",
        "lick_delete" => "lick_delete",
        _ => "",
    }
}

/// How many of a dialog's `n` rows (`rh` tall, `gap` apart, in a well with 8 points above and below) fit in `room`
/// points: all of them, else as many as fit, one at least.
fn rows_that_fit(n: usize, rh: f32, gap: f32, room: f32) -> usize {
    let mut k = n.max(1);
    while k > 1 && 2.0 * px(8.0) + k as f32 * rh + (k as f32 - 1.0) * gap > room {
        k -= 1;
    }
    k
}

/// A wheel movement in notches of a mouse wheel (trackpads send points, some mice pages).
/// The first row a list of `n` showing `vis` at a time shows, scrolled `scroll` rows, moved so row `keep` is in it.
fn first_shown(scroll: f32, n: usize, vis: usize, keep: Option<usize>) -> usize {
    let max = n.saturating_sub(vis);
    let mut f = (scroll.max(0.0).round() as usize).min(max);
    if let Some(k) = keep {
        if k < f {
            f = k;
        } else if k >= f + vis {
            f = k + 1 - vis;
        }
    }
    f.min(max)
}

/// A dialog list's slim scroll thumb down the right of its well, when not all `n` rows show.
fn list_thumb(p: &Painter, well: Rect, first: usize, vis: usize, n: usize) {
    if vis >= n {
        return;
    }
    let track = Rect::from_min_max(
        pos2(well.max.x - px(7.0), well.min.y + px(12.0)),
        pos2(well.max.x - px(3.0), well.max.y - px(12.0)),
    );
    let h = (track.height() * vis as f32 / n as f32).max(px(20.0));
    let y = track.min.y + (track.height() - h) * first as f32 / (n - vis) as f32;
    paint::pill(
        p,
        Rect::from_min_size(pos2(track.min.x, y), vec2(track.width(), h)),
        t().tick,
    );
}

pub fn wheel_notches(unit: egui::MouseWheelUnit, dy: f32) -> f32 {
    match unit {
        egui::MouseWheelUnit::Line => dy,
        egui::MouseWheelUnit::Point => dy / 40.0,
        egui::MouseWheelUnit::Page => dy * 10.0,
    }
}

pub fn digit(k: Key) -> Option<usize> {
    Some(match k {
        Key::Num0 => 0,
        Key::Num1 => 1,
        Key::Num2 => 2,
        Key::Num3 => 3,
        Key::Num4 => 4,
        Key::Num5 => 5,
        Key::Num6 => 6,
        Key::Num7 => 7,
        Key::Num8 => 8,
        Key::Num9 => 9,
        _ => return None,
    })
}

/// A sunken search field with a magnifier (and the keys that open it at the right); a 2 px accent ring while
/// there's a search.
/// The Clear key at the search field's right end (shown while something is typed; owner request, 2026-10-29).
pub fn search_clear_rect(ctx: &egui::Context, boxr: Rect) -> Rect {
    let w = button_width(ctx, "Clear", "Esc", 12.0, true);
    let h = px(30.0).min(boxr.height() - px(12.0));
    Rect::from_min_size(
        pos2(boxr.max.x - px(11.0) - w, centery(boxr) - h / 2.0),
        vec2(w, h),
    )
}

/// The search field; `clear` is the Clear key's (hovered, pressed) while something is typed.
pub fn draw_search(
    p: &Painter,
    boxr: Rect,
    query: &str,
    field: &Field,
    hint: &str,
    keys: &[&str],
    clear: (bool, bool),
) {
    let th = t();
    paint::inset(p, boxr, None, 6.0, Fill::Base);
    if !query.is_empty() {
        paint::ring(p, boxr, None, 2.0, th.accent, true);
    }
    let bcy = centery(boxr);
    icons::icon(
        p,
        Icon::Search,
        pos2(boxr.min.x + px(29.0), bcy),
        18.0,
        th.caption,
    );
    let x = boxr.min.x + px(48.0);
    let mut right = boxr.max.x - px(18.0);
    if !query.is_empty() {
        let cr = search_clear_rect(p.ctx(), boxr);
        widgets::draw_button(
            p,
            cr,
            "Clear",
            "Esc",
            ButtonStyle {
                size: 12.0,
                sunk: true,
                icon: Some(Icon::X),
                icon_size: 11.0,
                r: Some(15.0),
                ..Default::default()
            },
            clear.0,
            clear.1,
        );
        right = cr.min.x - px(4.0);
    }
    if !keys.is_empty() && query.is_empty() {
        for k in keys.iter().rev() {
            right = keycap(
                p,
                k,
                pos2(right, bcy),
                Align2::RIGHT_CENTER,
                11.0,
                CapOn::Material,
            )
            .min
            .x - px(3.0);
        }
    }
    let room = right - px(8.0) - x;
    if !query.is_empty() {
        let w = room - px(6.0);
        field.paint(p, query, Style::new(15.0, 600, th.text), x, bcy, 18.0, w);
        txt(
            p,
            query,
            pos2(x, bcy),
            15.0,
            th.text,
            600,
            Align2::LEFT_CENTER,
            Some(w),
        );
    } else {
        txt(
            p,
            hint,
            pos2(x, bcy),
            15.0,
            th.caption,
            600,
            Align2::LEFT_CENTER,
            Some(room),
        );
    }
}

/// The part badges' legend band at the song list's foot (points).
const LEGEND_H: f32 = 24.0;

/// The most a search or a name holds.
const QUERY_MAX: usize = 80;

/// Space between two part chips in a row.
const CHIP_GAP: f32 = 4.0;
/// The PARTS column wide enough for three part names, and narrow, for letters.
const PARTS_WORDS_W: f32 = 184.0;
const PARTS_LETTERS_W: f32 = 78.0;
/// The list's inner width from which the PARTS column spells the names (the titles keep their room under it).
const PARTS_WORDS_FROM: f32 = 940.0;

/// A part's name, from its letter ([`levels::part_letters`]).
fn part_word(letter: char) -> &'static str {
    match letter {
        'L' => "Lead",
        'R' => "Rhythm",
        'C' => "Combo",
        _ => "Bass",
    }
}

fn chip_style() -> Style {
    Style::new(10.5, 700, t().text_2)
}

/// A spelled chip's width.
fn word_width(ctx: &egui::Context, letter: char) -> f32 {
    snap(text::width(ctx, part_word(letter), chip_style()) + px(12.0))
}

/// The spelled chips of `letters` in a row.
fn words_width(ctx: &egui::Context, letters: &[char]) -> f32 {
    let gaps = letters.len().saturating_sub(1) as f32 * px(CHIP_GAP);
    letters.iter().map(|&c| word_width(ctx, c)).sum::<f32>() + gaps
}

/// A part chip from `at` (its left middle): a recessed fill with no outline (P61.22: outlined, it read as a key cap,
/// and L is a key), its name or its letter. Returns its right edge.
fn part_chip(p: &Painter, letter: char, word: bool, at: Pos2) -> f32 {
    let th = t();
    let name = if word {
        part_word(letter).to_string()
    } else {
        letter.to_string()
    };
    let st = chip_style();
    let size = levels::letter_size();
    let w = if word { word_width(p.ctx(), letter) } else { size.x };
    let r = Rect::from_min_size(pos2(at.x, at.y - snap(size.y / 2.0)), vec2(w, size.y));
    p.rect_filled(r, px(8.0), th.text.gamma_multiply(0.09));
    text::draw(p, &name, r.center(), Align2::CENTER_CENTER, st, None);
    r.max.x
}

/// What the PARTS column's letters mean (P54.6; review-ux #10: "L R B" badges with no legend), as chips like the
/// rows', each named, from `at` (its left middle). Only where the column is too narrow for the names.
fn draw_parts_legend(p: &Painter, at: Pos2) {
    let th = t();
    let mut x = at.x;
    for (ch, word) in [('L', "lead"), ('R', "rhythm"), ('C', "combo"), ('B', "bass")] {
        let right = part_chip(p, ch, false, pos2(x, at.y));
        let wr = txt(
            p,
            word,
            pos2(right + px(5.0), at.y),
            11.0,
            th.caption,
            600,
            Align2::LEFT_CENTER,
            None,
        );
        x = snap(wr.max.x + px(12.0));
    }
}

/// The width a sidebar row's words have, of the `room` from their start to the row's end: all of it but the count
/// (`count_w` wide), its inset and a small gap. (A fixed 56 for any count cut "Recently played" at 125% text.)
fn side_label_w(room: f32, count_w: Option<f32>) -> f32 {
    match count_w {
        Some(w) => room - px(14.0) - w - px(6.0),
        None => room - px(10.0),
    }
}

/// The sidebar's mark slot: every row's words start this far in (scale 1).
const SIDE_SLOT: f32 = 31.0;

/// The screen's colour from clear to solid, top to bottom, over `rect` (whole pixels): rows slide out under it. Each
/// pixel row has its own alpha, `(k / (h - 1)) ** 1.6`, as the Python app's fade surface.
pub(crate) fn draw_fade(p: &Painter, rect: Rect, color: Color32) {
    let h = ipx(rect.height()).max(0.0) as usize;
    if h == 0 || rect.width() <= 0.0 {
        return;
    }
    let one = pixels(1.0);
    let mut mesh = egui::Mesh::default();
    for k in 0..h {
        let f = if h > 1 {
            (k as f64 / (h - 1) as f64) as f32
        } else {
            0.0
        };
        let a = (f.powf(1.6) * 255.0) as u8;
        let y = rect.min.y + k as f32 * one;
        mesh.add_colored_rect(
            Rect::from_min_max(pos2(rect.min.x, y), pos2(rect.max.x, y + one)),
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a),
        );
    }
    p.add(egui::Shape::mesh(mesh));
}

/// The pick: gold in the dark themes, graphite in Daylight.
fn draw_pick(p: &Painter, st: &AppState, rect: Rect) {
    let dark = theme::is_dark();
    let name = if dark { "pick-gold" } else { "pick-graphite" };
    let tex = crate::picks::pick(&st.ctx, name);
    match tex {
        Some(t) => paint::image(p, t, rect, Color32::WHITE),
        None => {
            let c = pos2(centerx(rect), centery(rect));
            icons::icon(p, Icon::Music, c, 20.0, t().accent_ink);
        }
    }
}

/// The list's first row on screen once it holds `len` rows: a list that got shorter (a search, a rescan, a song taken
/// out) while it was scrolled down would otherwise start past its end and draw no rows at all.
/// One frame of the list's smooth scroll: `pos` eased toward `target` over `dt` seconds (63% of the way every
/// 60 ms), there once within 0.002 rows (P27.2).
fn eased(pos: f32, target: f32, dt: f32) -> f32 {
    let d = target - pos;
    if d.abs() < 0.002 {
        target
    } else {
        pos + d * (1.0 - (-dt / 0.06).exp())
    }
}

fn first_row(top: usize, len: usize) -> usize {
    top.min(len.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use eframe::egui;

    /// P54.20 (D344): a group folds only with 5 items or more: PROGRESS (played, not played, the three 65 / 80 / 90%
    /// lists) folds; DIFFICULTY's three bands, a library's two tunings, a few techniques show flat.
    #[test]
    fn groups_fold_from_five_items() {
        assert!(super::folds(2 + super::OVER.len()));
        assert!(!super::folds(super::levels::BANDS.len()));
        assert!(!super::folds(4) && super::folds(5) && super::folds(8));
        assert!(!super::folds(0));
    }

    /// P61: "Recently played" (the longest of the fixed rows with a count), in bold at 125% text, is whole.
    #[test]
    fn recently_played_is_whole_at_the_largest_text() {
        use qrs_ui::text::{self, Style};
        let ctx = egui::Context::default();
        text::install(&ctx);
        ctx.set_pixels_per_point(0.7);
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        qrs_ui::units::with_scale(0.7, || {
            // the row's words start 14 + the mark's slot in, in a row 250 - 24 wide
            let room = super::px(250.0 - 24.0 - 14.0 - super::SIDE_SLOT);
            let big = |s: &str, size: f32, weight| {
                text::width(&ctx, s, Style::new(size * 1.25, weight, egui::Color32::WHITE))
            };
            let count = big("24", 12.0, 700);
            let label = big("Recently played", 14.0, 800);
            assert!(
                label <= super::side_label_w(room, Some(count)),
                "{label} in {}",
                super::side_label_w(room, Some(count))
            );
        });
    }

    /// P53.2: a Space typed in the song list isn't a search; inside one it is.
    #[test]
    fn a_space_alone_is_not_a_search() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("qrs-lib-space-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = crate::state::AppState::for_test(&ctx, dir.clone(), Default::default());
        let mut lv = super::LibView {
            view: super::View::All,
            sel: 3,
            ..Default::default()
        };
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
        lv.handle(&mut st, area, &egui::Event::Text(" ".into()));
        assert_eq!((lv.query.as_str(), lv.sel), ("", 3));
        for t in ["the", " ", "b"] {
            lv.handle(&mut st, area, &egui::Event::Text(t.into()));
        }
        assert_eq!(lv.query, "the b");
        // the key that opened the library is dropped once, not from every place it is in the words
        (lv.query, lv.skip_text) = (String::new(), Some('l'));
        lv.handle(&mut st, area, &egui::Event::Text("lola".into()));
        assert_eq!(lv.query, "ola");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P61.R3 M2: Ctrl F and coming back select the old search, so typing replaces it; the keys of a text box work.
    #[test]
    fn the_search_is_a_text_box() {
        use egui::{Event, Key, Modifiers};
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("qrs-lib-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = crate::state::AppState::for_test(&ctx, dir.clone(), Default::default());
        let mut lv = super::LibView {
            view: super::View::All,
            ..Default::default()
        };
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let mut go = |lv: &mut super::LibView, ev: Event| {
            lv.handle(&mut st, area, &ev);
        };
        let text = |s: &str| Event::Text(s.into());
        go(&mut lv, text("drone"));
        go(&mut lv, key(Key::F, Modifiers::COMMAND));
        go(&mut lv, text("mixed"));
        assert_eq!(lv.query, "mixed", "Ctrl F selects the old words");
        go(&mut lv, key(Key::A, Modifiers::COMMAND));
        go(&mut lv, text("two words"));
        assert_eq!(lv.query, "two words", "Ctrl A selects");
        go(&mut lv, key(Key::Backspace, Modifiers::COMMAND));
        assert_eq!(lv.query, "two ", "Ctrl Backspace takes a word");
        go(&mut lv, key(Key::Home, Modifiers::NONE));
        go(&mut lv, text("a "));
        go(&mut lv, key(Key::End, Modifiers::SHIFT));
        go(&mut lv, text("b"));
        assert_eq!(lv.query, "a b", "Home, then Shift End");
        // drawn, away for a while, drawn again
        lv.seen(5);
        lv.seen(6);
        go(&mut lv, text("c"));
        lv.seen(40);
        go(&mut lv, text("new"));
        assert_eq!(lv.query, "new", "coming back selects");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P53.2: the picker's and the playlist menu's lists stop growing at the window and scroll, the selection kept
    /// in view.
    #[test]
    fn dialog_lists_fit_the_window() {
        use super::{first_shown, rows_that_fit};
        // 16 + k * 44 + (k - 1) * 4 <= 300: k = 6
        assert_eq!(rows_that_fit(14, 44.0, 4.0, 300.0), 6);
        assert_eq!(rows_that_fit(3, 44.0, 4.0, 300.0), 3);
        assert_eq!(rows_that_fit(14, 44.0, 4.0, 10.0), 1);
        assert_eq!(first_shown(0.0, 14, 6, None), 0);
        assert_eq!(first_shown(20.0, 14, 6, None), 8);
        assert_eq!(first_shown(0.0, 14, 6, Some(9)), 4);
        assert_eq!(first_shown(8.0, 14, 6, Some(2)), 2);
        assert_eq!(first_shown(3.0, 14, 6, Some(5)), 3);
    }

    /// P53.2: no text in the app has a run of spaces mid-sentence (a string wrapped by hand inside its quotes kept the
    /// next line's indent: tooltips with a 22-space gap), nor an escaped newline followed by an indent.
    #[test]
    fn no_text_has_an_indent_inside_it() {
        fn walk(d: &std::path::Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let s = std::fs::read_to_string(&p).unwrap();
                    for (i, l) in s.lines().enumerate() {
                        let code = l.trim_start();
                        if code.starts_with("//") {
                            continue;
                        }
                        // the parts inside quotes (a line's odd pieces, split at its quotes)
                        let bad = code.split('"').skip(1).step_by(2).any(|q| {
                            q.contains(&format!("{}n    ", '\\'))
                                || q.trim().contains("      ")
                                    && !q.trim().chars().all(|c| c == ' ' || c == '|')
                        });
                        if bad {
                            out.push(format!("{}:{}", p.display(), i + 1));
                        }
                    }
                }
            }
        }
        let mut bad = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut bad,
        );
        assert!(bad.is_empty(), "spaces inside text: {bad:#?}");
    }

    /// P53.2: a sort from the mouse keeps the selected song on screen.
    #[test]
    fn a_sort_keeps_the_selected_song_in_view() {
        use qrs_library::SongEntry;
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("qrs-lib-sort-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = crate::state::AppState::for_test(&ctx, dir.clone(), Default::default());
        let n = 100;
        st.songs = std::sync::Arc::new(
            (0..n)
                .map(|i| SongEntry {
                    path: format!("s{i}.feedpak"),
                    artist: format!("A{i:03}"),
                    title: "T".into(),
                    length: (n - i) as f64,
                    ..SongEntry::default()
                })
                .collect(),
        );
        let g = st.groups[0].clone();
        st.groups = (0..n)
            .map(|i| qrs_library::Group {
                members: vec![i],
                preferred: i,
                canonical: format!("a{i:03}|t"),
            })
            .collect();
        let _ = g;
        let mut lv = super::LibView {
            view: super::View::All,
            ..Default::default()
        };
        lv.refresh(&st);
        assert_eq!(lv.selected(), Some(0));
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
        lv.sort_by(&st, area, super::sort_index("length"));
        assert_eq!(lv.selected(), Some(0));
        assert_eq!(lv.sel, n - 1);
        let rows = lv.visible_rows(&st, area);
        assert!(
            lv.top <= lv.sel && lv.sel < lv.top + rows,
            "top {} rows {rows}",
            lv.top
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn two_songs(
        tag: &str,
    ) -> (
        crate::state::AppState,
        std::path::PathBuf,
        [qrs_library::SongEntry; 2],
    ) {
        let dir = std::env::temp_dir().join(format!("qrs-lib-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let songs = ["a", "b"].map(|n| qrs_library::SongEntry {
            path: format!("{n}.feedpak"),
            artist: n.into(),
            title: n.into(),
            ..Default::default()
        });
        let ctx = egui::Context::default();
        let mut st = crate::state::AppState::for_test(&ctx, dir.clone(), songs[0].clone());
        st.set_songs_for_test(songs.to_vec());
        (st, dir, songs)
    }

    fn press(lv: &mut super::LibView, st: &mut crate::state::AppState, key: egui::Key) {
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
        let ev = egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        lv.handle(st, area, &ev);
    }

    /// P61: the library read again while "New playlist..." is up: the song it was opened for goes in, not the one
    /// now on its row.
    #[test]
    fn new_playlist_keeps_its_song_when_the_rows_move() {
        let (mut st, dir, [a, b]) = two_songs("newpl");
        let mut lv = super::LibView {
            view: super::View::All,
            ..Default::default()
        };
        lv.refresh(&st);
        lv.menu = Some(0);
        press(&mut lv, &mut st, egui::Key::N);
        st.set_songs_for_test(vec![b.clone(), a.clone()]);
        lv.text_box.as_mut().unwrap().text = "Warm".into();
        press(&mut lv, &mut st, egui::Key::Enter);
        assert!(st.userdata.in_playlist("Warm", &[a.id()]));
        assert!(!st.userdata.in_playlist("Warm", &[b.id()]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P61: a key pressed after the list got shorter, before it was drawn again, doesn't reach past its end.
    #[test]
    fn a_key_after_the_list_shrank_is_safe() {
        let (mut st, dir, [a, _]) = two_songs("shrink");
        let mut lv = super::LibView {
            view: super::View::All,
            ..Default::default()
        };
        lv.refresh(&st);
        lv.sel = 1;
        st.set_songs_for_test(vec![a]);
        press(&mut lv, &mut st, egui::Key::Enter);
        assert!(lv.picker.is_none_or(|g| g == 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P53.2: Delete playlist asks first; Cancel keeps it, Delete takes it.
    #[test]
    fn delete_playlist_asks_first() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("qrs-lib-delpl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = crate::state::AppState::for_test(&ctx, dir.clone(), Default::default());
        let name = st.userdata.create_playlist("Warm-ups");
        let mut lv = super::LibView {
            view: super::View::Playlist(name.clone()),
            ..Default::default()
        };
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
        lv.act(&mut st, area, "delete_pl");
        assert!(st.userdata.playlists.iter().any(|p| p.0 == name));
        let tb = lv.text_box.take().expect("a question");
        assert_eq!(tb.title, "Delete Warm-ups?");
        lv.text_ok(&mut st, tb);
        assert!(!st.userdata.playlists.iter().any(|p| p.0 == name));
        assert_eq!(lv.view, super::View::All);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P53.2: the sidebar's difficulty counts follow a switch to bass (they kept the guitar's).
    #[test]
    fn difficulty_counts_follow_the_instrument() {
        use qrs_library::{PartEntry, PartLevel, SongEntry};
        let part = |name: &str, level: u8| PartEntry {
            key: name.to_lowercase(),
            name: name.into(),
            level: Some(PartLevel {
                level,
                ..Default::default()
            }),
            ..PartEntry::default()
        };
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("qrs-lib-bass-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let e = SongEntry {
            path: "a/song.feedpak".into(),
            arrangements: vec![part("Lead", 2), part("Bass", 8)],
            ..SongEntry::default()
        };
        let mut st = crate::state::AppState::for_test(&ctx, dir.clone(), e);
        let mut lv = super::LibView::default();
        assert_eq!(lv.counts(&st).level, [1, 0, 0]);
        st.config.set("instrument", "bass");
        assert_eq!(lv.counts(&st).level, [0, 0, 1]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P53.2: the same file in two library folders is two rows of one song id; selecting one opens only it.
    #[test]
    fn only_the_selected_copy_of_a_song_opens() {
        use qrs_library::SongEntry;
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("qrs-lib-dup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let e = |path: &str| SongEntry {
            path: path.into(),
            song_key: "k".into(),
            title: "T".into(),
            ..SongEntry::default()
        };
        let mut st = crate::state::AppState::for_test(&ctx, dir.clone(), e("a/song.feedpak"));
        st.songs = std::sync::Arc::new(vec![e("a/song.feedpak"), e("b/song.feedpak")]);
        let g = st.groups[0].clone();
        st.groups = vec![
            g.clone(),
            qrs_library::Group {
                members: vec![1],
                preferred: 1,
                ..g
            },
        ];
        assert_eq!(st.song(0).id(), st.song(1).id());
        let mut lv = super::LibView {
            items: vec![0, 1],
            ..Default::default()
        };
        for _ in 0..60 {
            lv.update_selection(&mut st);
        }
        assert!(lv.extra(&st, 0) > 0.0);
        assert_eq!(lv.extra(&st, 1), 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P54.40 (owner report): the songs of one multi-song pack (rs1compatibilitydlc_p.psarc) are one file; opening one
    /// left the others of the pack below it opened too, tall empty rows. Only the selected song's row grows, every other
    /// row keeps the normal height, and the rows don't stretch to fill a list longer than they are.
    #[test]
    fn only_the_selected_song_of_a_pack_opens() {
        use qrs_library::SongEntry;
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("qrs-lib-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let e = |key: &str| SongEntry {
            path: "dlc/rs1compatibilitydlc_p.psarc".into(),
            song_key: key.into(),
            title: key.into(),
            ..SongEntry::default()
        };
        let mut st = crate::state::AppState::for_test(&ctx, dir.clone(), e("Kryptonite"));
        st.songs = std::sync::Arc::new(vec![e("Kryptonite"), e("Loser"), e("WhenImGone")]);
        let g = st.groups[0].clone();
        st.groups = (0..3)
            .map(|i| qrs_library::Group {
                members: vec![i],
                preferred: i,
                ..g.clone()
            })
            .collect();
        assert_ne!(super::row_key(&st, 0), super::row_key(&st, 1));
        let mut lv = super::LibView {
            items: vec![0, 1, 2],
            ..Default::default()
        };
        for _ in 0..60 {
            lv.update_selection(&mut st);
        }
        assert!(lv.extra(&st, 0) > 0.0);
        assert_eq!(lv.extra(&st, 1), 0.0);
        assert_eq!(lv.extra(&st, 2), 0.0);
        // a list well far taller than the three rows: the open row and two normal ones, nothing stretched
        let r = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 2000.0));
        let rh = super::px(super::ROW_H);
        let heights: Vec<f32> = lv.row_layout(&st, r).iter().map(|&(_, _, h)| h).collect();
        assert_eq!(heights.len(), 3);
        assert!(heights[0] > rh);
        assert_eq!(&heights[1..], &[rh, rh]);
        // the next song selected: it opens and the first closes again
        lv.sel = 1;
        for _ in 0..60 {
            lv.update_selection(&mut st);
        }
        assert_eq!(lv.extra(&st, 0), 0.0);
        assert!(lv.extra(&st, 1) > 0.0);
        assert_eq!(lv.extra(&st, 2), 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P32.1: a song's bass part (its main one before a bonus bass), none in a song without one.
    #[test]
    fn a_songs_bass_part() {
        use qrs_library::{PartEntry, SongEntry};
        let part = |key: &str, name: &str, bonus: bool| PartEntry {
            key: key.into(),
            name: name.into(),
            bonus,
            ..PartEntry::default()
        };
        let mut e = SongEntry {
            arrangements: vec![
                part("lead", "Lead", false),
                part("bass2", "Bass", true),
                part("bass", "Bass", false),
            ],
            ..SongEntry::default()
        };
        assert_eq!(super::bass_part(&e).map(|a| a.key.as_str()), Some("bass"));
        e.arrangements.truncate(2);
        assert_eq!(super::bass_part(&e).map(|a| a.key.as_str()), Some("bass2"));
        e.arrangements.truncate(1);
        assert!(super::bass_part(&e).is_none());
    }

    /// P54.14: a capo shows on the row with the part it's for, and a song with any guitar part on a capo is a capo
    /// song (on a bass, only its bass part counts).
    #[test]
    fn capo_songs_are_known() {
        use qrs_library::{PartEntry, SongEntry};
        let part = |key: &str, name: &str, capo: i32| PartEntry {
            key: key.into(),
            name: name.into(),
            tuning: "E Standard".into(),
            capo,
            ..PartEntry::default()
        };
        let e = SongEntry {
            arrangements: vec![
                part("lead", "Lead", 0),
                part("rhythm", "Rhythm", 3),
                part("bass", "Bass", 0),
            ],
            ..SongEntry::default()
        };
        assert_eq!(super::tuning_with_capo(&e, false), "E Standard");
        assert!(super::has_capo(&e, false), "the rhythm part has one");
        assert!(!super::has_capo(&e, true), "not its bass part");
        let e = SongEntry {
            arrangements: vec![part("lead", "Lead", 2), part("bass", "Bass", 2)],
            ..SongEntry::default()
        };
        assert_eq!(super::tuning_with_capo(&e, false), "E Standard · capo 2");
        assert_eq!(super::tuning_with_capo(&e, true), "E Standard · capo 2");
        assert!(super::has_capo(&e, true));
        assert_eq!(super::View::Capo.title(), "Capo songs");
    }

    /// P37.6a: on a bass the row's tuning is its bass part's; a song without one shows its guitar part's.
    #[test]
    fn a_bass_sees_the_bass_parts_tuning() {
        use qrs_library::{PartEntry, SongEntry};
        let part = |key: &str, name: &str, tuning: &str| PartEntry {
            key: key.into(),
            name: name.into(),
            tuning: tuning.into(),
            ..PartEntry::default()
        };
        let mut e = SongEntry {
            arrangements: vec![part("lead", "Lead", "Drop D"), part("bass", "Bass", "E Standard")],
            ..SongEntry::default()
        };
        assert_eq!(super::tuning_for(&e, false), "Drop D");
        assert_eq!(super::tuning_for(&e, true), "E Standard");
        e.arrangements.truncate(1);
        assert_eq!(super::tuning_for(&e, true), "Drop D");
    }

    /// P27.2: the smooth scroll gets there without overshooting, and a touchpad's small deltas add up instead of
    /// being cut to nothing.
    #[test]
    fn the_list_scrolls_smoothly() {
        let (mut pos, target) = (0.0f32, 3.0f32);
        let mut steps = 0;
        while pos != target {
            let next = super::eased(pos, target, 1.0 / 60.0);
            assert!(next > pos && next <= target, "{pos} -> {next}");
            pos = next;
            steps += 1;
            assert!(steps < 120, "settles within 2 s");
        }
        assert!(steps > 5, "eased, not a jump: {steps}");
        // twenty touchpad nudges of a twentieth of a notch each: three rows, as one notch
        let t = (0..20).fold(0.0f32, |t, _| t + 0.05 * 3.0);
        assert!((t - 3.0).abs() < 1e-4);
    }

    /// P37.10: the badge's tier at and around the playlists' 65 / 80 / 90% (rounded as the results card: 64.51% is 65%).
    #[test]
    fn rank_tiers_at_the_thresholds() {
        use super::rank_tier;
        for (acc, tier) in [
            (0.0, None),
            (0.6449, None),
            (0.6451, Some(0)),
            (0.65, Some(0)),
            (0.79, Some(0)),
            (0.7949, Some(0)),
            (0.7951, Some(1)),
            (0.89, Some(1)),
            (0.8949, Some(1)),
            (0.8951, Some(2)),
            (0.9, Some(2)),
            (1.0, Some(2)),
        ] {
            assert_eq!(rank_tier(acc), tier, "{acc}");
        }
    }

    /// P37.10: a song's badge is its best at full speed (any part), named in the tooltip; never played or under 65%:
    /// none.
    #[test]
    fn a_songs_rank_and_its_tip() {
        let p = std::env::temp_dir().join(format!("qrs-rank-{}.json", std::process::id()));
        std::fs::write(
            &p,
            r#"{"scores": {"r|": {"lead": {"best": 700, "best_acc": 0.89, "speed": 1.0},
                                 "rhythm": {"best": 990, "best_acc": 0.97, "speed": 0.7}},
                          "l|": {"lead": {"best": 100, "best_acc": 0.6, "speed": 1.0}},
                          "g|": {"bass": {"best": 900, "best_acc": 0.93, "speed": 1.0}}}}"#,
        )
        .unwrap();
        let ud = qrs_library::UserData::load(&p);
        let ids = |s: &str| vec![s.to_string()];
        let (tier, acc, part) = super::song_rank(&ud, &ids("r|")).unwrap();
        assert_eq!(
            (tier, part.as_str()),
            (1, "lead"),
            "Reptilia at 89%: the 80% mark, its slowed 97% not counted"
        );
        assert!(
            super::rank_tip(acc, &part)
                .starts_with("Best at full speed: 89% (Lead). Rank marks: one chevron 65%")
        );
        assert_eq!(super::song_rank(&ud, &ids("g|")).map(|r| r.0), Some(2));
        assert!(super::song_rank(&ud, &ids("l|")).is_none(), "under 65%");
        assert!(super::song_rank(&ud, &ids("never|")).is_none(), "never played");
        let _ = std::fs::remove_file(&p);
    }

    /// P37.10: a random pick is one of the list's (the search's matches) rows, not the song played last nor the
    /// selected row while there are others, spread over the rest; a list of one gives that one.
    #[test]
    fn a_random_pick_keeps_to_the_list() {
        use super::pick_random;
        let matches = [2usize, 5, 7, 9]; // rows the search left
        let mut seen = std::collections::HashSet::new();
        for seed in 0..400u64 {
            let i = pick_random(&matches, &[5, 7], seed).unwrap();
            assert!(matches.contains(&i) && i != 5 && i != 7, "{i}");
            seen.insert(i);
        }
        assert_eq!(seen.len(), 2, "both of the others come up");
        // two rows, one just played and the other selected: the other (the selected one gives way first)
        for seed in 0..50u64 {
            assert_eq!(pick_random(&[3, 4], &[3, 4], seed), Some(4));
        }
        assert_eq!(pick_random(&[3], &[3], 1), Some(3));
        assert_eq!(pick_random(&[], &[], 1), None);
        // the same seed, the same pick
        assert_eq!(pick_random(&matches, &[], 42), pick_random(&matches, &[], 42));
    }

    use super::first_row;

    #[test]
    fn a_shorter_list_is_not_scrolled_past_its_end() {
        assert_eq!(first_row(7, 5), 4);
        assert_eq!(first_row(7, 0), 0);
        assert_eq!(first_row(3, 100), 3);
        assert_eq!(first_row(0, 0), 0);
    }
}
