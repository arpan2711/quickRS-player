//! The browser's Sounds tab (PLAN.md P22.3, Room-Library; since P54.24 a tab of the room's one browser, not a page of
//! its own): the starting rigs, your sounds (favourite slots first), this song's tones and every song's own tone
//! (the gear index: search by song, artist, part or tone). Selecting one previews it (you play through it; your rig
//! is kept), Esc goes back to yours, Enter loads it, Shift 1-4 loads it into a scene.

use eframe::egui;
use egui::{Align2, Color32, CursorIcon, Key, Modifiers, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use qrs_audio::board::{self, Board};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, Segmented, interact};

use super::draw::{self, KeyLook};
use super::rigs::{self, COLOURS};
use super::save::tag_colour;
use super::{RoomView, Typing};
use crate::ampbutton::rgb;
use crate::gearindex::{self, SongTone};
use crate::player::board::{Pick, Rack};
use crate::state::AppState;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Filter {
    #[default]
    All,
    Mine,
    Start,
    Songs,
}

/// A sound in the list.
#[derive(Clone, Debug)]
pub enum Item {
    Song(SongTone),
    /// One of your sounds (its index in the room's list).
    Mine(usize),
    /// A starting rig (its index in `board::presets()`).
    Start(usize),
}

pub struct Sounds {
    pub query: String,
    pub(super) filter: Filter,
    tag: Option<&'static str>,
    items: Vec<Item>,
    /// (song tones found, your sounds, starting rigs) before the filter.
    counts: (usize, usize, usize),
    built: Option<(String, Filter, Option<&'static str>, u64, u64)>,
    sel: Option<usize>,
    /// What you're hearing instead of your rig: (name, its board, a line about it).
    preview: Option<(String, Board, String)>,
    scroll: f32,
    list: Rect,
    /// Rows' rects this frame (to keep the selection in view).
    rows: Vec<(usize, Rect)>,
    /// Delete was clicked once on this sound (a second click deletes it).
    confirm: Option<String>,
    /// The first visit (P41.3, D171): the starters come first, as big cards over the list and first in it.
    pub starters_first: bool,
}

impl Default for Sounds {
    fn default() -> Self {
        Sounds {
            query: String::new(),
            filter: Filter::All,
            tag: None,
            items: Vec::new(),
            counts: (0, 0, 0),
            built: None,
            sel: None,
            preview: None,
            scroll: 0.0,
            list: Rect::NOTHING,
            rows: Vec::new(),
            confirm: None,
            starters_first: false,
        }
    }
}

fn chars_of(label: &str) -> Vec<&'static str> {
    let l = label.to_lowercase();
    let mut v: Vec<&'static str> = Vec::new();
    for (w, tag) in [
        ("clean", "Clean"),
        ("crunch", "Crunch"),
        ("drive", "Crunch"),
        ("dist", "Lead"),
        ("lead", "Lead"),
        ("solo", "Lead"),
        ("ambient", "Ambient"),
        ("verb", "Ambient"),
        ("delay", "Ambient"),
        ("bass", "Bass"),
    ] {
        if l.contains(w) && !v.contains(&tag) {
            v.push(tag);
        }
    }
    v
}

impl Sounds {
    /// The search or a filter changed: build the list again.
    pub fn moved(&mut self) {
        self.built = None;
        self.scroll = 0.0;
    }

    /// The list's first sound (tests).
    #[cfg(test)]
    pub fn first_item(&self) -> Option<&Item> {
        self.items.first()
    }

    pub fn previewing(&self) -> bool {
        self.preview.is_some()
    }

    /// Back to your rig.
    pub fn stop(&mut self, rack: &mut Rack, st: &AppState) {
        self.preview = None;
        self.sel = None;
        rack.board.audition = None;
        rack.board_send(st);
    }

    pub fn poll(&mut self, _st: &AppState) {}

    pub fn wheel(&mut self, pos: Pos2, notches: f32) {
        if self.list.contains(pos) {
            self.scroll = (self.scroll - notches * px(52.0)).max(0.0);
        }
    }

    pub(super) fn build(&mut self, room_saved: &[rigs::Rig], st: &AppState) {
        let key = (
            self.query.clone(),
            self.filter,
            self.tag,
            gearindex::version(),
            st.userdata.version,
        );
        if self.built.as_ref() == Some(&key) {
            return;
        }
        self.built = Some(key);
        let q = self.query.trim().to_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();
        let tag_ok = |labels: &[&str]| {
            self.tag
                .is_none_or(|t| labels.iter().any(|l| l.eq_ignore_ascii_case(t)))
        };
        // song tones: the search's, else the songs you played last
        let songs: Vec<SongTone> = if q.is_empty() {
            let mut recent: Vec<(&String, &f64)> = st.userdata.recent.iter().collect();
            recent.sort_by(|a, b| b.1.total_cmp(a.1));
            let sids: Vec<String> = recent.into_iter().take(40).map(|(s, _)| s.clone()).collect();
            let mut v = gearindex::tones_of(&sids, 24);
            if v.is_empty() {
                v = gearindex::find_tones("", 24).0;
            }
            v
        } else {
            gearindex::find_tones(&q, 200).0
        };
        let songs: Vec<SongTone> = songs
            .into_iter()
            .filter(|s| tag_ok(&chars_of(&s.label)))
            .collect();
        let mine: Vec<usize> = (0..room_saved.len())
            .filter(|&i| {
                let r = &room_saved[i];
                rigs::matches(r, &words) && tag_ok(&r.tags.iter().map(String::as_str).collect::<Vec<_>>())
            })
            .collect();
        let presets = board::presets();
        let start: Vec<usize> = (0..presets.len())
            .filter(|&i| {
                let (n, b) = &presets[i];
                let hay = format!("{n} {}", rigs::chain_text(b)).to_lowercase();
                words.iter().all(|w| hay.contains(w)) && tag_ok(&chars_of(n))
            })
            .collect();
        self.counts = (songs.len(), mine.len(), start.len());
        self.items.clear();
        // (the first visit, or no sounds of your own: the starting rigs first, P41.3)
        let start_first = self.starters_first || room_saved.is_empty();
        if start_first && matches!(self.filter, Filter::All | Filter::Start) {
            self.items.extend(start.iter().copied().map(Item::Start));
        }
        if matches!(self.filter, Filter::All | Filter::Songs) {
            self.items.extend(songs.into_iter().map(Item::Song));
        }
        if matches!(self.filter, Filter::All | Filter::Mine) {
            self.items.extend(mine.into_iter().map(Item::Mine));
        }
        if !start_first && matches!(self.filter, Filter::All | Filter::Start) {
            self.items.extend(start.into_iter().map(Item::Start));
        }
        if self.sel.is_some_and(|s| s >= self.items.len()) {
            self.sel = None;
        }
    }
}

/// An item's name, board and a line about it.
fn about(room: &RoomView, it: &Item) -> (String, Board, String) {
    match it {
        Item::Song(s) => (
            format!("{} \u{b7} {}", s.title, s.part),
            s.board.clone(),
            format!("{} \u{b7} the song's own tone from RS ({})", s.artist, s.label),
        ),
        Item::Mine(i) => {
            let r = &room.saved[*i];
            (
                r.name.clone(),
                r.board.clone(),
                if r.based_on.is_empty() {
                    "one of your sounds".to_string()
                } else {
                    format!("one of your sounds \u{b7} based on {}", r.based_on)
                },
            )
        }
        Item::Start(i) => {
            let (n, b) = board::presets().swap_remove(*i);
            (
                n.to_string(),
                b,
                format!(
                    "a starting rig: {}",
                    starter_line(n).unwrap_or("a good place to begin")
                ),
            )
        }
    }
}

/// A starter's one line, for a newcomer (P41.3; every starter has one, P53.6).
pub fn starter_line(name: &str) -> Option<&'static str> {
    Some(match name {
        "Clean" => "bright and clean, for chords and picking",
        "Crunch" => "a classic rock crunch, for riffs",
        "Lead" => "smooth and singing, for solos",
        "Bass" => "warm and round, under the band",
        "Metal" => "tight and heavy, for chugging riffs",
        "Blues" => "warm, a little hairy, for bends",
        "Ambient" => "clean with long echoes, for swells",
        "Fuzz" => "thick, woolly fuzz, for big riffs and solos",
        "Acoustic" => "an acoustic guitar's body, for strumming",
        "Jangle" => "chiming and bright, for open chords",
        "Dotted 8th" => "clean with a dotted-eighth echo, for rhythmic delays",
        "Bass Motown" => "warm and thumpy, for fingerstyle grooves",
        "Bass Rock pick" => "punchy and growling, for picked rock lines",
        "Bass Slap" => "bright and snappy, for slap and pop",
        "Bass Metal grind" => "gritty and tight, for heavy riffs",
        "Bass Funk" => "a quacking envelope filter, for funk",
        "Bass Dub" => "deep and dark with echoes, for dub",
        "Bass Octave fuzz" => "an octave down into fuzz, for huge lines",
        _ => return None,
    })
}

/// A starting rig's mark in its row's well: a small amp (a cabinet, its control strip and two knobs), where your
/// sounds have a star and song tones a note (P53.6: it was a bare bar).
fn starter_glyph(p: &egui::Painter, c: Pos2, col: Color32) {
    let r = Rect::from_center_size(c, vec2(px(18.0), px(13.0)));
    p.rect_stroke(r, px(2.0), Stroke::new(px(1.4), col), egui::StrokeKind::Inside);
    let y = r.min.y + px(4.5);
    p.line_segment(
        [pos2(r.min.x + px(1.5), y), pos2(r.max.x - px(1.5), y)],
        Stroke::new(px(1.0), col),
    );
    for dx in [-3.5, 0.5] {
        p.circle_filled(pos2(c.x + px(dx), r.min.y + px(2.4)), px(0.9), col);
    }
    for i in 0..3 {
        let gy = y + px(2.2) + px(2.2) * i as f32;
        p.line_segment(
            [pos2(r.min.x + px(3.5), gy), pos2(r.max.x - px(3.5), gy)],
            Stroke::new(px(0.7), col.gamma_multiply(0.6)),
        );
    }
}

/// The starters as cards (Clean, Crunch, Lead, Bass; Bass first on a bass): the name, its line, Hear. A click on one
/// previews it as a row of the list does (Enter loads it).
fn starter_cards(room: &mut RoomView, ui: &Ui, st: &AppState, x0: f32, x1: f32, y: f32) -> f32 {
    let p = ui.painter().clone();
    let th = t();
    let hr = draw::caps(
        &p,
        "START HERE",
        pos2(x0, y),
        10.5,
        th.caption,
        Align2::LEFT_CENTER,
    );
    // (after the heading's own width, whole or shorter or not at all: a fixed offset ran it into the heading at
    // some sizes, P54.35)
    let ls = Style::new(11.0, 600, th.caption);
    let lx = hr.max.x + px(10.0);
    if let Some(line) = [
        "four sounds to begin with \u{b7} Hear one, then Load",
        "Hear one, then Load",
    ]
    .into_iter()
    .find(|l| text::width(ui.ctx(), l, ls) <= x1 - lx)
    {
        text::draw(&p, line, pos2(lx, y), Align2::LEFT_CENTER, ls, None);
    }
    let mut names = ["Clean", "Crunch", "Lead", "Bass"];
    if st.instrument().is_bass() {
        names.rotate_right(1);
    }
    let presets = rigs::starters();
    let y = y + px(14.0);
    // (four across when there's room, else two by two: the browser is narrower than the old page, P54.24)
    let cols = if x1 - x0 > px(620.0) { 4 } else { 2 };
    let sw = (x1 - x0 - (cols - 1) as f32 * px(10.0)) / cols as f32;
    let mut bottom = y;
    for (n, name) in names.iter().enumerate() {
        let Some(k) = presets.iter().position(|(x, _)| x == name) else {
            continue;
        };
        let (c, row) = (n % cols, n / cols);
        let cr = Rect::from_min_size(
            pos2(x0 + c as f32 * (sw + px(10.0)), y + row as f32 * px(66.0)),
            vec2(sw, px(58.0)),
        );
        bottom = cr.max.y;
        if *name == "Crunch" {
            room.anchor("room-starter-crunch", cr);
        }
        let at = room
            .sounds
            .items
            .iter()
            .position(|it| matches!(it, Item::Start(j) if *j == k));
        let hearing = room.sounds.preview.as_ref().is_some_and(|pv| pv.0 == *name);
        let resp = interact(ui, cr, ("room-starter", n), Sense::click());
        let col = tag_colour(name);
        p.rect_filled(cr, px(14.0), col.gamma_multiply(if hearing { 0.2 } else { 0.1 }));
        p.rect_stroke(
            cr,
            px(14.0),
            Stroke::new(
                if hearing { 2.0 } else { 1.0 },
                if hearing {
                    th.accent
                } else {
                    col.gamma_multiply(0.6)
                },
            ),
            egui::StrokeKind::Inside,
        );
        draw::label_w(
            &p,
            name,
            pos2(cr.min.x + px(14.0), cr.min.y + px(17.0)),
            15.0,
            800,
            th.text,
            Align2::LEFT_CENTER,
            cr.width() - px(70.0),
        );
        draw::label_w(
            &p,
            starter_line(name).unwrap_or(""),
            pos2(cr.min.x + px(14.0), cr.min.y + px(40.0)),
            11.0,
            600,
            th.text_2,
            Align2::LEFT_CENTER,
            cr.width() - px(22.0),
        );
        draw::label(
            &p,
            if hearing { "Hearing" } else { "Hear \u{203a}" },
            pos2(cr.max.x - px(12.0), cr.min.y + px(17.0)),
            11.5,
            800,
            if hearing || resp.hovered() {
                th.accent_ink
            } else {
                th.caption
            },
            Align2::RIGHT_CENTER,
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            match at {
                Some(i) => select(room, st, i),
                None => {
                    // (a search or a filter has it off the list: heard all the same)
                    let b = presets[k].1.clone();
                    room.rack.board.audition = Some(b.renewed());
                    room.rack.board_send(st);
                    room.sounds.sel = None;
                    room.sounds.preview = Some((
                        name.to_string(),
                        b,
                        format!("a starting rig: {}", starter_line(name).unwrap_or("")),
                    ));
                }
            }
        }
    }
    bottom
}

pub(super) fn select(room: &mut RoomView, st: &AppState, i: usize) {
    let Some(it) = room.sounds.items.get(i).cloned() else {
        return;
    };
    room.sounds.sel = Some(i);
    let (name, b, line) = about(room, &it);
    room.rack.board.audition = Some(b.renewed());
    room.rack.board_send(st);
    room.sounds.preview = Some((name, b, line));
    room.ab = false;
}

/// Load what's previewed (or selected) as the rig.
fn load_sel(room: &mut RoomView, st: &mut AppState) {
    let Some(it) = room.sounds.sel.and_then(|i| room.sounds.items.get(i).cloned()) else {
        return;
    };
    room.sounds.preview = None;
    room.rack.board.audition = None;
    match it {
        Item::Mine(i) => {
            let r = room.saved[i].clone();
            room.load_saved(st, &r);
        }
        Item::Start(i) => {
            let (n, b) = board::presets().swap_remove(i);
            room.load(st, b, Default::default(), None, n.to_string());
        }
        Item::Song(s) => {
            let based = format!("{} \u{b7} {} {}", s.title, s.part, s.label);
            room.load(st, s.board, Default::default(), None, based);
        }
    }
    room.sounds.sel = None;
}

/// The previewed sound into scene `n` of your rig (it plays at once if that's the scene you're on).
pub fn load_into_scene(room: &mut RoomView, st: &mut AppState, n: usize) {
    let Some((name, b, _)) = room.sounds.preview.clone() else {
        return;
    };
    room.rack.board_commit(st);
    room.keep_scene(st);
    room.state.scenes[n] = Some(b.clone());
    room.sounds.stop(&mut room.rack, st);
    if n == room.state.scene {
        let cur = room.rack.board_now(st);
        let out = rigs::scene_board(&cur, &b);
        room.rack.board_edit(st, |x| *x = out);
        room.rack.board_commit(st);
        room.rack.said.clear();
    }
    room.state.save(&mut st.config);
    st.save_config();
    room.say(
        format!("{name} in {}", rigs::scene_label(&room.state.names, n)),
        "  \u{b7}  save to keep it with the sound",
    );
}

pub fn key(room: &mut RoomView, st: &mut AppState, key: Key, _m: Modifiers) {
    let n = room.sounds.items.len();
    if n == 0 {
        return;
    }
    match key {
        Key::ArrowDown => {
            let i = room.sounds.sel.map(|i| (i + 1).min(n - 1)).unwrap_or(0);
            select(room, st, i);
            keep_in_view(room, i);
        }
        Key::ArrowUp => {
            let i = room.sounds.sel.map(|i| i.saturating_sub(1)).unwrap_or(0);
            select(room, st, i);
            keep_in_view(room, i);
        }
        Key::Enter => load_sel(room, st),
        _ => {}
    }
}

fn keep_in_view(room: &mut RoomView, i: usize) {
    if let Some((_, r)) = room.sounds.rows.iter().find(|(j, _)| *j == i) {
        let l = room.sounds.list;
        if r.max.y > l.max.y {
            room.sounds.scroll += r.max.y - l.max.y + px(8.0);
        } else if r.min.y < l.min.y {
            room.sounds.scroll = (room.sounds.scroll - (l.min.y - r.min.y) - px(8.0)).max(0.0);
        }
    }
}

// -- the browser's Sounds tab (P54.24) --------------------------------------------------------------------------------

/// The Sounds tab's lists, one set of names (the review's §6.3): Starters · Mine · This song · Songs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seg {
    Starters,
    Mine,
    Song,
    Songs,
}

impl Seg {
    pub(super) fn filter(self) -> Filter {
        match self {
            Seg::Starters => Filter::Start,
            Seg::Mine => Filter::Mine,
            Seg::Song | Seg::Songs => Filter::Songs,
        }
    }
}

/// The Sounds tab in `r` (under the browser's tabs): its lists, the search, the START HERE cards on a first visit,
/// your favourite slots over Mine, the rows (a click hears one, Load or a double-click puts it on), and what you're
/// hearing at its foot with Load / Into scene / Yours.
pub fn tab(room: &mut RoomView, ui: &Ui, st: &mut AppState, r: Rect) {
    let p = ui.painter().clone();
    let th = t();
    let ctx = ui.ctx().clone();
    let n_song = room.rack.board.rig.as_ref().map(|x| x.tones.len()).unwrap_or(0);
    if room.browser.seg == Seg::Song && n_song == 0 {
        room.browser.seg = Seg::Mine;
    }
    let seg = room.browser.seg;
    if room.sounds.filter != seg.filter() {
        room.sounds.filter = seg.filter();
        room.sounds.moved();
    }
    let saved = room.saved.clone();
    room.sounds.build(&saved, st);
    let (cs, cm, cst) = room.sounds.counts;
    // the lists, as a segmented control (counts dropped when they don't fit)
    let mut segs: Vec<(Seg, String, String)> = vec![
        (Seg::Starters, "Starters".into(), "Starters".into()),
        (Seg::Mine, format!("Mine ({cm})"), "Mine".into()),
    ];
    if n_song > 0 {
        segs.push((Seg::Song, format!("This song ({n_song})"), "This song".into()));
    }
    segs.push((Seg::Songs, format!("Songs ({cs})"), "Songs".into()));
    let _ = cst;
    let row = Rect::from_min_size(r.min, vec2(r.width(), px(32.0)));
    let long: Vec<&str> = segs.iter().map(|s| s.1.as_str()).collect();
    let short: Vec<&str> = segs.iter().map(|s| s.2.as_str()).collect();
    let need: f32 = widgets::segment_widths(&ctx, &long, 11.5, 5.0)
        .iter()
        .sum::<f32>()
        + px(16.0);
    let labels = if need <= row.width() { long } else { short };
    let sel = segs.iter().position(|s| s.0 == seg);
    let o = Segmented {
        size: 11.5,
        r: 14.0,
        inner_r: 10.0,
        pad: 4.0,
        gap: 3.0,
        ..Segmented::new(&labels, sel)
    };
    let (rects, hit) = widgets::segmented(ui, row, "room-sounds-seg", &o);
    if let Some(i) = hit
        && Some(i) != sel
    {
        room.browser.seg = segs[i].0;
        room.sounds.stop(&mut room.rack, st);
        room.sounds.moved();
    }
    if let Some(i) = segs.iter().position(|s| s.0 == Seg::Starters)
        && let Some(sr) = rects.get(i)
    {
        room.anchor("room-browser-starters", *sr);
    }
    let mut y = row.max.y + px(10.0);
    if seg == Seg::Song {
        song_rows(room, ui, st, Rect::from_min_max(pos2(r.min.x, y), r.max));
        return;
    }
    // the search
    let sr = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), px(32.0)));
    let typing = room.typing == Some(Typing::Sounds);
    let resp = interact(ui, sr, "room-sounds-find", Sense::click());
    paint::inset(&p, sr, Some(px(12.0)), 1.5, Fill::Base);
    if typing {
        p.rect_stroke(
            sr,
            px(12.0),
            Stroke::new(1.5, th.accent),
            egui::StrokeKind::Inside,
        );
    }
    if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::Text);
    }
    if resp.clicked() {
        room.typing = Some(Typing::Sounds);
    }
    draw::icon_search(
        &p,
        pos2(sr.min.x + px(16.0), sr.center().y),
        px(14.0),
        if typing { th.accent } else { th.caption },
    );
    let tx = sr.min.x + px(32.0);
    if room.sounds.query.is_empty() && !typing {
        draw::label_w(
            &p,
            match seg {
                Seg::Songs => "Find a song's tone: song, artist or part",
                _ => "Find a sound: name, tag or gear",
            },
            pos2(tx, sr.center().y),
            12.0,
            600,
            th.caption,
            Align2::LEFT_CENTER,
            sr.width() - px(44.0),
        );
    } else {
        let qr = draw::label_w(
            &p,
            &room.sounds.query,
            pos2(tx, sr.center().y),
            13.0,
            800,
            th.text,
            Align2::LEFT_CENTER,
            sr.width() - px(44.0),
        );
        if typing {
            draw::caret(
                &p,
                if room.sounds.query.is_empty() {
                    tx
                } else {
                    qr.max.x
                },
                sr.center().y,
                px(16.0),
                th.accent,
            );
        }
    }
    y = sr.max.y + px(10.0);
    // the foot: what you're hearing (Load, Into scene, Yours)
    let foot_h = if room.sounds.preview.is_some() {
        px(78.0)
    } else {
        0.0
    };
    let bottom = r.max.y - foot_h;
    // START HERE (a first visit, the room tall enough), or your favourite slots over Mine
    if seg == Seg::Starters && room.sounds.starters_first && bottom - y > px(330.0) {
        y = starter_cards(room, ui, st, r.min.x, r.max.x, y + px(6.0)) + px(12.0);
    } else if seg == Seg::Mine && room.saved.iter().any(|x| x.slot > 0) && bottom - y > px(220.0) {
        y = slots(room, ui, st, r.min.x, r.max.x, y) + px(10.0);
    }
    list(
        room,
        ui,
        st,
        Rect::from_min_max(pos2(r.min.x - px(4.0), y), pos2(r.max.x + px(4.0), bottom)),
    );
    if foot_h > 0.0 {
        foot(
            room,
            ui,
            st,
            Rect::from_min_max(pos2(r.min.x, bottom + px(6.0)), r.max),
        );
    }
}

/// Your four favourite slots as small cards (a click hears it, as a row does).
fn slots(room: &mut RoomView, ui: &Ui, st: &AppState, x0: f32, x1: f32, y: f32) -> f32 {
    let p = ui.painter().clone();
    let th = t();
    draw::caps(
        &p,
        "FAVOURITE SLOTS",
        pos2(x0, y + px(6.0)),
        10.0,
        th.caption,
        Align2::LEFT_CENTER,
    );
    let y = y + px(16.0);
    let sw = (x1 - x0 - px(3.0) * px(8.0)) / 4.0;
    for slot in 1..=4u8 {
        let cr = Rect::from_min_size(
            pos2(x0 + (slot - 1) as f32 * (sw + px(8.0)), y),
            vec2(sw, px(36.0)),
        );
        let Some(i) = room.saved.iter().position(|r| r.slot == slot) else {
            paint::inset(&p, cr, Some(px(10.0)), 1.5, Fill::Base);
            draw::label(
                &p,
                &format!("{slot} \u{b7} empty"),
                cr.center(),
                11.0,
                700,
                th.caption,
                Align2::CENTER_CENTER,
            );
            continue;
        };
        let rg = room.saved[i].clone();
        let col = rgb(COLOURS[rg.color.min(COLOURS.len() - 1)]);
        let current = room
            .state
            .rig
            .as_ref()
            .is_some_and(|n| n.eq_ignore_ascii_case(&rg.name));
        let resp = interact(ui, cr, ("room-slot", slot), Sense::click());
        // (the slot's colour as a 3 pt edge at its left, the one on now ringed in the text colour, not amber: amber is
        // the room's Save and its selected unit, P54.39a, D567; round 3 M7)
        p.rect_filled(cr, px(10.0), col.gamma_multiply(0.08));
        p.rect_filled(
            Rect::from_min_max(
                pos2(cr.min.x + px(3.0), cr.min.y + px(6.0)),
                pos2(cr.min.x + px(6.0), cr.max.y - px(6.0)),
            ),
            px(1.5),
            col,
        );
        p.rect_stroke(
            cr,
            px(10.0),
            Stroke::new(
                if current { 1.5 } else { 1.0 },
                if current { th.text_2 } else { th.line },
            ),
            egui::StrokeKind::Inside,
        );
        // (the name as wide as the card leaves beside its number, on one line, cut with its whole name in the card's
        // tooltip: P54.35 wrapped a long one onto two ~9 px lines, too small to read, round 3 M6, D572)
        let nw = text::width(ui.ctx(), &slot.to_string(), Style::new(10.5, 800, col));
        let room_w = cr.width() - px(14.0) - px(9.0) - nw - px(6.0);
        draw::name_w(
            ui,
            &p,
            &mut room.rack.tip,
            cr,
            &rg.name,
            pos2(cr.min.x + px(14.0), cr.center().y),
            Style::new(12.0, 800, th.text),
            Align2::LEFT_CENTER,
            room_w,
        );
        draw::label(
            &p,
            &slot.to_string(),
            pos2(cr.max.x - px(9.0), cr.center().y),
            10.5,
            800,
            col,
            Align2::RIGHT_CENTER,
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked()
            && let Some(j) = room
                .sounds
                .items
                .iter()
                .position(|it| matches!(it, Item::Mine(k) if *k == i))
        {
            select(room, st, j);
        }
    }
    y + px(36.0)
}

/// The list's rows in `r`: an icon, the name and a line under it, Load at the right. A click hears it (your rig is
/// kept), a double-click or Load puts it on.
fn list(room: &mut RoomView, ui: &Ui, st: &mut AppState, r: Rect) {
    let p = ui.painter().clone();
    let th = t();
    let ctx = ui.ctx().clone();
    room.sounds.list = r;
    room.sounds.rows.clear();
    let lp = p.with_clip_rect(r.intersect(ui.clip_rect()));
    let items = room.sounds.items.clone();
    if items.is_empty() {
        draw::label_w(
            &p,
            match room.sounds.filter {
                Filter::Mine if room.sounds.query.is_empty() => {
                    "No sounds saved yet: Save (Ctrl S) keeps the rig as one."
                }
                Filter::Songs if gearindex::reading().is_some() => "Your songs' tones are still being read",
                _ => "No sound matches",
            },
            r.center(),
            12.5,
            600,
            th.caption,
            Align2::CENTER_CENTER,
            r.width() - px(30.0),
        );
        return;
    }
    let rh = px(46.0);
    let mut load: Option<usize> = None;
    let mut yy = r.min.y - room.sounds.scroll;
    for (i, it) in items.iter().enumerate() {
        let row = Rect::from_min_size(pos2(r.min.x + px(4.0), yy), vec2(r.width() - px(8.0), rh));
        yy += rh + px(4.0);
        room.sounds.rows.push((i, row));
        if row.max.y < r.min.y || row.min.y > r.max.y {
            continue;
        }
        let vis = row.intersect(r);
        let resp = interact(ui, vis, ("room-sound", i), Sense::click());
        let sel = room.sounds.sel == Some(i);
        if sel {
            lp.rect_filled(row, px(12.0), th.accent.gamma_multiply(0.08));
            lp.rect_stroke(
                row,
                px(12.0),
                Stroke::new(1.5, th.accent),
                egui::StrokeKind::Inside,
            );
        } else if resp.hovered() {
            lp.rect_filled(row, px(12.0), th.base_hi.gamma_multiply(0.5));
        }
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        let ir = Rect::from_center_size(
            pos2(row.min.x + px(22.0), row.center().y),
            vec2(px(30.0), px(30.0)),
        );
        paint::inset(&lp, ir, Some(px(8.0)), 1.5, Fill::Base);
        let (title, sub) = match it {
            Item::Song(s) => {
                text::draw(
                    &lp,
                    "\u{266b}",
                    ir.center(),
                    Align2::CENTER_CENTER,
                    Style::new(14.0, 700, th.text_2),
                    None,
                );
                (
                    format!("{} \u{b7} {}", s.title, s.part),
                    format!("{} \u{b7} {}", s.label, super::plain::chain_words(&s.board)),
                )
            }
            Item::Mine(k) => {
                let rg = &room.saved[*k];
                let col = rgb(COLOURS[rg.color.min(COLOURS.len() - 1)]);
                lp.rect_stroke(ir, px(8.0), Stroke::new(1.5, col), egui::StrokeKind::Inside);
                text::draw(
                    &lp,
                    "\u{2605}",
                    ir.center(),
                    Align2::CENTER_CENTER,
                    Style::new(13.0, 700, col),
                    None,
                );
                let mut sub = super::plain::chain_words(&rg.board);
                if !rg.tags.is_empty() {
                    sub = format!("{} \u{b7} {sub}", rg.tags.join(", ").to_lowercase());
                }
                (rg.name.clone(), sub)
            }
            Item::Start(k) => {
                let (n, b) = rigs::starters()[*k].clone();
                starter_glyph(&lp, ir.center(), th.text_2);
                (
                    n.to_string(),
                    starter_line(n).map_or_else(|| super::plain::chain_words(&b), str::to_string),
                )
            }
        };
        let hearing = sel && room.sounds.preview.is_some();
        let lw = text::width(&ctx, "Load", Style::new(11.5, 800, th.accent_ink));
        let lr = Rect::from_min_size(
            pos2(row.max.x - px(12.0) - lw, row.center().y - px(11.0)),
            vec2(lw, px(22.0)),
        );
        let tx = ir.max.x + px(10.0);
        let tw = (lr.min.x - px(12.0) - tx).max(px(20.0));
        draw::name_w(
            ui,
            &lp,
            &mut room.rack.tip,
            vis,
            &title,
            pos2(tx, row.center().y - px(8.0)),
            Style::new(13.0, 800, th.text),
            Align2::LEFT_CENTER,
            tw,
        );
        draw::label_w(
            &lp,
            &if hearing {
                format!("hearing \u{b7} {sub}")
            } else {
                sub
            },
            pos2(tx, row.center().y + px(10.0)),
            10.5,
            600,
            if hearing { th.accent_ink } else { th.caption },
            Align2::LEFT_CENTER,
            tw,
        );
        if vis.contains_rect(lr) {
            let lresp = interact(ui, lr, ("room-sound-load", i), Sense::click());
            let hot = lresp.hovered();
            if hot {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            text::draw(
                &lp,
                "Load",
                lr.left_center(),
                Align2::LEFT_CENTER,
                Style::new(11.5, 800, if hot || sel { th.accent_ink } else { th.text_2 }),
                None,
            );
            if lresp.clicked() {
                load = Some(i);
            }
        }
        if resp.double_clicked() {
            load = Some(i);
        } else if resp.clicked() && !sel {
            select(room, st, i);
        }
    }
    let content = yy + room.sounds.scroll - r.min.y;
    room.sounds.scroll = room.sounds.scroll.min((content - r.height()).max(0.0));
    if let Some(i) = load {
        room.sounds.sel = Some(i);
        load_sel(room, st);
    }
}

/// What you're hearing, at the tab's foot: its name and line; Load, Into scene N, Yours; Delete for yours.
fn foot(room: &mut RoomView, ui: &Ui, st: &mut AppState, r: Rect) {
    let p = ui.painter().clone();
    let th = t();
    let ctx = ui.ctx().clone();
    let Some((name, _, line)) = room.sounds.preview.clone() else {
        return;
    };
    paint::inset(&p, r, Some(px(12.0)), 1.5, Fill::Base);
    let x0 = r.min.x + px(12.0);
    let x1 = r.max.x - px(12.0);
    let green = Color32::from_rgb(0x3e, 0xc4, 0x6d);
    let hr = draw::caps(
        &p,
        "HEARING",
        pos2(x0, r.min.y + px(14.0)),
        9.5,
        green,
        Align2::LEFT_CENTER,
    );
    draw::label_w(
        &p,
        &format!("{name} \u{b7} {line}"),
        pos2(hr.max.x + px(8.0), r.min.y + px(14.0)),
        11.5,
        700,
        th.text,
        Align2::LEFT_CENTER,
        x1 - hr.max.x - px(8.0),
    );
    let ky = r.min.y + px(28.0);
    let kh = px(34.0);
    let mut x = x0;
    let mut place = |label: &str, cap: &str| {
        let w = draw::key_w(&ctx, label, cap, false);
        let kr = Rect::from_min_size(pos2(x, ky), vec2(w, kh));
        x = kr.max.x + px(6.0);
        (kr, kr.max.x <= x1 + 0.5)
    };
    let (lr, _) = place("Load", "Enter");
    let n = room.state.scene;
    let sl = format!("Into scene {}", n + 1);
    let (sr, s_fits) = place(&sl, "");
    let (br, b_fits) = place("Yours", "Esc");
    if draw::key(ui, lr, "room-preview-load", KeyLook::Ivory, "Load", "Enter", None).clicked() {
        load_sel(room, st);
        return;
    }
    if s_fits {
        let resp = draw::key(ui, sr, "room-preview-scene", KeyLook::Dark, &sl, "", None);
        if resp.hovered() {
            room.rack.tip = Some((
                format!(
                    "Put it in scene {} of your sound (Shift 1-4 picks the scene)",
                    n + 1
                ),
                String::new(),
                pos2(sr.center().x, sr.min.y - px(4.0)),
                Align2::CENTER_BOTTOM,
            ));
        }
        if resp.clicked() {
            load_into_scene(room, st, n);
            return;
        }
    }
    if b_fits && draw::key(ui, br, "room-preview-back", KeyLook::Dark, "Yours", "Esc", None).clicked() {
        room.sounds.stop(&mut room.rack, st);
        return;
    }
    // one of your sounds can be forgotten (click twice)
    let mine = room
        .sounds
        .sel
        .and_then(|i| room.sounds.items.get(i))
        .and_then(|it| match it {
            Item::Mine(k) => room.saved.get(*k).map(|r| r.name.clone()),
            _ => None,
        });
    if let Some(n) = mine {
        let asking = room.sounds.confirm.as_deref() == Some(n.as_str());
        let label = if asking { "Delete it?" } else { "Delete\u{2026}" };
        let w = draw::key_w(&ctx, label, "", false);
        let dr = Rect::from_min_size(pos2(x1 - w, ky), vec2(w, kh));
        if dr.min.x >= x - px(2.0)
            && draw::key(
                ui,
                dr,
                "room-sound-delete",
                if asking { KeyLook::Lit } else { KeyLook::Dark },
                label,
                "",
                None,
            )
            .clicked()
        {
            if asking {
                rigs::delete(&mut st.userdata, &n);
                if room
                    .state
                    .rig
                    .as_ref()
                    .is_some_and(|x| x.eq_ignore_ascii_case(&n))
                {
                    room.state.based_on = n.clone();
                    room.state.rig = None;
                }
                room.sounds.confirm = None;
                room.sounds.stop(&mut room.rack, st);
                room.sounds.moved();
                room.say(format!("Deleted \u{201c}{n}\u{201d}"), "");
                return;
            }
            room.sounds.confirm = Some(n);
        }
    }
}

/// This song's tones (a song-opened room): each a row with where it plays, Hear, Load and RS gear › (song tone
/// explained).
fn song_rows(room: &mut RoomView, ui: &Ui, st: &mut AppState, r: Rect) {
    let p = ui.painter().clone();
    let th = t();
    let ctx = ui.ctx().clone();
    let Some(rig) = room.rack.board.rig.clone() else {
        return;
    };
    let rh = px(48.0);
    let playing = match room.rack.board.pick {
        Some(Pick::Tone(i)) => Some(i),
        Some(Pick::Mine) => None,
        None => Some(room.rack.board.song_tone),
    };
    let end = room.rack.song.btimes.last().copied().unwrap_or(0.0);
    let spans = super::rig::tone_spans(&rig, end);
    for (i, tone) in rig.tones.iter().enumerate() {
        let rr = Rect::from_min_size(
            pos2(r.min.x, r.min.y + i as f32 * (rh + px(4.0))),
            vec2(r.width(), rh),
        );
        if rr.max.y > r.max.y + px(2.0) {
            break;
        }
        paint::inset(&p, rr, Some(px(10.0)), 1.0, Fill::Base);
        if playing == Some(i) {
            p.rect_stroke(
                rr,
                px(10.0),
                Stroke::new(1.5, th.accent),
                egui::StrokeKind::Inside,
            );
        }
        let from = spans.iter().find(|c| c.2 == i).map(|c| c.0).unwrap_or(0.0);
        let ls = Style::new(11.5, 800, th.accent_ink);
        let links = ["RS gear \u{203a}", "Load", "Hear"];
        let mut lx = rr.max.x - px(12.0);
        let mut hits = [false; 3];
        for (k, l) in links.iter().enumerate() {
            let w = text::width(&ctx, l, ls);
            let lr = Rect::from_min_size(pos2(lx - w, rr.center().y - px(11.0)), vec2(w, px(22.0)));
            lx = lr.min.x - px(12.0);
            let resp = interact(ui, lr, ("song-row", i, k), Sense::click());
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            text::draw(&p, l, lr.left_center(), Align2::LEFT_CENTER, ls, None);
            hits[k] = resp.clicked();
        }
        let tw = (lx - rr.min.x - px(14.0)).max(px(20.0));
        let label = format!(
            "{}{}{}",
            tone.label,
            if tone.edited { " \u{b7} yours" } else { "" },
            if playing == Some(i) { " \u{b7} playing" } else { "" }
        );
        draw::label_w(
            &p,
            &label,
            pos2(rr.min.x + px(12.0), rr.center().y - px(8.0)),
            12.5,
            800,
            th.text,
            Align2::LEFT_CENTER,
            tw,
        );
        draw::label_w(
            &p,
            &format!(
                "from {}:{:02}{} \u{b7} {}",
                (from / 60.0) as u32,
                (from % 60.0) as u32,
                super::rig::tone_source(&tone.board),
                super::plain::chain_words(&tone.board)
            ),
            pos2(rr.min.x + px(12.0), rr.center().y + px(10.0)),
            10.5,
            600,
            th.caption,
            Align2::LEFT_CENTER,
            tw,
        );
        if hits[0] {
            room.rig_ui.explain = Some(i);
        }
        if hits[1] {
            room.rack.board.pick = Some(Pick::Tone(i));
            room.rack.board.sel = None;
        }
        if hits[2] {
            room.rack.board.audition = Some(tone.board.renewed());
            room.rack.board_send(st);
        }
    }
}
