//! The songs' side of the page (P63.7): the Songs tab, with every song of the library that has a rig, and "In your songs"
//! over the stage, the songs the rig on the page would suit.
//!
//! A library has thousands of songs and tens of thousands of rigs. So the list is of names, read on a thread each time
//! the index has more; a row is made when it comes into view, and its board with it.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{Align2, Rect, Sense, WidgetType, pos2, vec2};
use qrs_audio::board::{Board, Kind};
use qrs_ui::text;
use qrs_ui::tip::Tip;

use super::list::{self, Pick, Row};
use super::look::{self, Type, px};
use super::parts::{self, Key, Mark};
use super::{Ask, Cx, Page, Picked, bench, rigs};
use crate::gearindex::{self, Names, ToneName};
use crate::room::{RoomView, WantSong};
use crate::state::AppState;

/// How many of the songs played last come first.
const LAST: usize = 12;
/// How many songs are named beside the rig.
const FITS: usize = 3;
/// Rows kept made.
const KEPT: usize = 200;

/// A line of the list.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    Head(String),
    /// A tone of the part the room was opened from, by its number there.
    Own(usize),
    /// One of the index's.
    Tone(usize),
}

/// What the lines were made from.
#[derive(Clone, PartialEq)]
struct Made {
    query: String,
    names: u64,
    /// The song the room is over, its part and how many tones it has.
    over: (String, String, usize),
    recent: u64,
}

/// A song the rig on the page would suit.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    pub sid: String,
    /// The part's name.
    pub part: String,
    pub title: String,
}

impl Fit {
    pub(super) fn want(self) -> WantSong {
        WantSong {
            sid: self.sid,
            part: self.part,
            picked: Picked::default(),
        }
    }
}

#[derive(Default)]
pub struct Songs {
    names: Arc<Names>,
    /// The version of the index they were read at.
    at: Option<u64>,
    reading: Option<Receiver<(u64, Names)>>,
    lines: Vec<Line>,
    made: Option<Made>,
    /// The rows made, by their line, at this width.
    rows: HashMap<usize, Row>,
    wide: (u32, u32, bool),
    fits: Vec<Fit>,
    fits_of: Option<(String, bool, u64, u64, String)>,
    /// How many rows the last frame drew.
    #[cfg(test)]
    pub drawn: usize,
}

#[cfg(test)]
impl Songs {
    pub fn read_at(&self) -> Option<u64> {
        self.at
    }

    /// How many rigs it lists.
    pub fn len(&self) -> usize {
        self.lines.iter().filter(|l| !matches!(l, Line::Head(_))).count()
    }
}

impl Songs {
    /// The names follow the index: read on a thread, taken when they're there.
    fn follow(&mut self, st: &AppState) {
        // (the songs may have been found, or added, since the room was opened)
        gearindex::follow(st);
        if let Some(rx) = &self.reading {
            match rx.try_recv() {
                Ok((v, n)) => {
                    (self.names, self.at) = (Arc::new(n), Some(v));
                    self.reading = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => self.reading = None,
            }
        }
        let now = gearindex::version();
        if self.at == Some(now) {
            return;
        }
        let (tx, rx) = channel();
        let ctx = st.ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("song-rigs".into())
            .spawn(move || {
                let _ = tx.send((now, gearindex::names()));
                ctx.request_repaint();
            });
        if spawned.is_ok() {
            self.reading = Some(rx);
        } else {
            self.at = Some(now);
        }
    }

    /// The lines for what's typed (lower case): the song the room is over, the ones played last, then every other.
    fn build(&mut self, room: &RoomView, st: &AppState, query: &str) {
        let own = room.rack.board.rig.as_ref().filter(|_| room.song);
        let song = &room.rack.song;
        let made = Made {
            query: query.to_string(),
            names: self.at.unwrap_or(0),
            over: match own {
                Some(r) => (song.sid.clone(), song.part_name.clone(), r.tones.len()),
                None => Default::default(),
            },
            recent: st.userdata.version,
        };
        if self.made.as_ref() == Some(&made) {
            return;
        }
        self.lines.clear();
        self.rows.clear();
        let words: Vec<&str> = query.split_whitespace().collect();
        let hit = |find: &str| words.iter().all(|w| find.contains(w));
        let names = &self.names;
        let mut there = vec![false; names.list.len()];
        let section = |head: String, lines: Vec<Line>, out: &mut Vec<Line>| {
            if !lines.is_empty() {
                out.push(Line::Head(head));
                out.extend(lines);
            }
        };
        if let Some(rig) = own {
            let part = &song.part_name;
            let find = |label: &str| format!("{} {} {part} {label}", song.title, song.artist).to_lowercase();
            let mut v: Vec<Line> = (0..rig.tones.len())
                .filter(|i| hit(&find(&rig.tones[*i].label)))
                .map(Line::Own)
                .collect();
            for i in names.of.get(&song.sid).cloned().into_iter().flatten() {
                there[i] = true;
                let t = &names.list[i];
                // (the part's own are above, as they play here)
                if !t.part.eq_ignore_ascii_case(part) && hit(&t.find) {
                    v.push(Line::Tone(i));
                }
            }
            section(song.title.clone(), v, &mut self.lines);
        }
        if words.is_empty() {
            let mut recent: Vec<(&String, &f64)> = st.userdata.recent.iter().collect();
            recent.sort_by(|a, b| b.1.total_cmp(a.1));
            let mut v = Vec::new();
            for (sid, _) in recent
                .into_iter()
                .filter(|(s, _)| names.of.contains_key(*s))
                .take(LAST)
            {
                for i in names.of[sid].clone().filter(|i| !there[*i]).collect::<Vec<_>>() {
                    there[i] = true;
                    v.push(Line::Tone(i));
                }
            }
            section("Played last".into(), v, &mut self.lines);
        }
        let rest = (names.list.iter().enumerate())
            .filter(|(i, t)| !there[*i] && hit(&t.find))
            .map(|(i, _)| Line::Tone(i))
            .collect();
        section("All songs".into(), rest, &mut self.lines);
        // (one kind only: a heading says nothing)
        if self.lines.iter().filter(|l| matches!(l, Line::Head(_))).count() == 1 && own.is_none() {
            self.lines.remove(0);
        }
        self.made = Some(made);
    }

    /// A line's row, made if it isn't.
    fn row(&mut self, i: usize, room: &RoomView, fit: impl FnOnce(&mut Row)) -> Option<&Row> {
        if self.rows.len() > KEPT && !self.rows.contains_key(&i) {
            self.rows.clear();
        }
        if !self.rows.contains_key(&i) {
            let mut r = made(self.lines.get(i)?, &self.names, room)?;
            fit(&mut r);
            self.rows.insert(i, r);
        }
        self.rows.get(&i)
    }

    /// The line of the rig on the page.
    fn on(&self, page: &bench::Bench, room: &RoomView) -> Option<usize> {
        let bench::From::Song { sid, part, key, .. } = &page.from else {
            return None;
        };
        if page.draft.is_some() {
            return None;
        }
        self.lines.iter().position(|l| match l {
            Line::Head(_) => false,
            Line::Own(i) => {
                let s = &room.rack.song;
                let t = room.rack.board.rig.as_ref().and_then(|r| r.tones.get(*i));
                *sid == s.sid && part.eq_ignore_ascii_case(&s.part_name) && t.is_some_and(|t| t.key == *key)
            }
            Line::Tone(i) => {
                let t = &self.names.list[*i];
                t.sid == *sid && t.key == *key && t.part.eq_ignore_ascii_case(part)
            }
        })
    }
}

/// The row of a line, its board with it.
fn made(l: &Line, names: &Names, room: &RoomView) -> Option<Row> {
    let row = |t: &ToneName, board: Board, name: String, line: String| {
        let title = format!("{} \u{b7} {}", t.title, t.label);
        let from = bench::From::Song {
            sid: t.sid.clone(),
            part: t.part.to_lowercase(),
            key: t.key.clone(),
            title: title.clone(),
        };
        let rig = rigs::Rig {
            name: title,
            board: board.clone(),
            level_app: Some(board.level_db),
            ..Default::default()
        };
        Row::new(Pick::Song(from, Box::new(rig)), name, line, board)
    };
    Some(match l {
        Line::Head(h) => Row::new(Pick::Head, h.clone(), "", Board::default()),
        Line::Own(i) => {
            let s = &room.rack.song;
            let t = room.rack.board.rig.as_ref()?.tones.get(*i)?;
            let name = ToneName {
                sid: s.sid.clone(),
                key: t.key.clone(),
                title: s.title.clone(),
                part: s.part_name.clone(),
                label: t.label.clone(),
                ..Default::default()
            };
            let what = match (&t.sound, t.edited) {
                (Some(n), false) => format!("plays your {n}"),
                (_, true) => "the song's own, changed".into(),
                _ => "the song's own".into(),
            };
            // (the song's name is the heading over them)
            row(
                &name,
                t.board.clone(),
                format!("{}, {}", s.part_name, t.label),
                what,
            )
        }
        Line::Tone(i) => {
            let t = names.list.get(*i)?;
            let board = gearindex::board_of(&t.sid, &t.part, &t.key)?;
            let mut line = format!("{}, {}", t.part, t.label);
            if !t.artist.is_empty() {
                line = format!("{} \u{b7} {line}", t.artist);
            }
            row(t, board, t.title.clone(), line)
        }
    })
}

/// The rig `by` along from the one on the page, as listed.
pub(super) fn next(page: &mut Page, room: &RoomView, by: i32) -> Option<Picked> {
    let s = &mut page.songs;
    let n = s.lines.len() as i32;
    let mut at = match s.on(&page.bench, room) {
        Some(i) => i as i32 + by,
        None if by > 0 => 0,
        None => n - 1,
    };
    for _ in 0..n {
        let i = at.rem_euclid(n.max(1)) as usize;
        if !matches!(s.lines[i], Line::Head(_)) {
            // (made for this alone: the list makes its own as they come into view)
            return made(&s.lines[i], &s.names, room)?.picked();
        }
        at += by;
    }
    None
}

/// What the tab says when it has nothing to list, and whether songs can be added from it.
fn nothing(cx: &Cx, query: &str) -> (String, bool) {
    if cx.st.songs.is_empty() && !cx.st.scanning() {
        return (
            "Add your songs and each one's own rig is here, ready to play through.".into(),
            true,
        );
    }
    if cx.st.scanning() || gearindex::reading().is_some() {
        return ("Reading your songs. Their rigs come up here.".into(), false);
    }
    if !query.is_empty() {
        return (
            format!("No song, artist or part with \u{201c}{query}\u{201d}"),
            false,
        );
    }
    ("None of your songs has a rig in its file.".into(), false)
}

/// The Songs tab, in the list's place for its rows.
pub(super) fn draw(page: &mut Page, cx: &mut Cx, r: Rect) -> Option<Ask> {
    let query = page.list.query.trim().to_lowercase();
    let mut s = std::mem::take(&mut page.songs);
    s.follow(cx.st);
    s.build(cx.room, cx.st, &query);
    let ask = rows(page, &mut s, cx, r, &query);
    page.songs = s;
    ask
}

fn rows(page: &mut Page, s: &mut Songs, cx: &mut Cx, r: Rect, query: &str) -> Option<Ask> {
    let k = look::text_room().max(1.0);
    let wide = (r.width().to_bits(), px(100.0).to_bits(), cx.narrow);
    // (an own tone is as it is now, whenever it's drawn)
    let own: Vec<usize> = (s.lines.iter().take(12).enumerate())
        .filter_map(|(i, l)| matches!(l, Line::Own(_)).then_some(i))
        .collect();
    if s.wide != wide {
        (s.wide, s.rows) = (wide, HashMap::new());
    }
    for i in own {
        s.rows.remove(&i);
    }
    let thumbs = if cx.narrow { 0.0 } else { px(36.0) };
    let (head_h, row_h, gap) = (px(34.0) * k, px(47.0) * k + thumbs + px(7.0), px(1.0));
    let tall = |l: &Line| gap + if matches!(l, Line::Head(_)) { head_h } else { row_h };
    let t = page.list.tab as usize;
    page.list.area = r;
    if s.lines.is_empty() {
        let (words, add) = nothing(cx, query);
        let st = Type::Small.style(look::CAPTION);
        let mut y = r.min.y + px(10.0);
        for l in text::wrap(cx.ctx(), &words, st, r.width() - px(22.0)) {
            text::draw(&cx.p, &l, pos2(r.min.x + px(11.0), y), Align2::LEFT_TOP, st, None);
            y += px(17.0) * k;
        }
        if add {
            let words = "Add songs\u{2026}";
            let size = vec2(parts::key_w(cx.ctx(), words, Mark::None), parts::key_h());
            let kr = Rect::from_min_size(pos2(r.min.x + px(11.0), y + px(8.0)), size);
            let resp = page.key(
                cx,
                kr,
                "songs-add",
                words,
                Mark::None,
                Key::Main,
                None,
                "Add songs: opens Settings",
            );
            cx.tip(&resp, false, || {
                Tip::new("Opens Settings, where your folders of songs are")
            });
            if resp.clicked() {
                return Some(Ask::AddSongs);
            }
        }
        return None;
    }
    // (the headings are few, and all near the top: how far down a line is needs no walk through thousands)
    let heads: Vec<usize> = (s.lines.iter().enumerate())
        .filter_map(|(i, l)| matches!(l, Line::Head(_)).then_some(i))
        .collect();
    let top = |i: usize| {
        let h = heads.iter().filter(|x| **x < i).count();
        h as f32 * (head_h + gap) + (i - h) as f32 * (row_h + gap)
    };
    let all = top(s.lines.len());
    let most = (all - r.height() + px(10.0)).max(0.0);
    if std::mem::take(&mut page.list.to_on)
        && let Some(i) = s.on(&page.bench, cx.room)
    {
        let (y, now) = (top(i), page.list.scroll[t]);
        if y < now || y + row_h > now + r.height() {
            page.list.scroll[t] = y - 0.35 * r.height();
        }
    }
    let scroll = page.list.scroll[t].clamp(0.0, most);
    page.list.scroll[t] = scroll;
    crate::layoutcheck::scroll_view(cx.ctx(), r);
    let page_p = cx.p.clone();
    cx.p = page_p.with_clip_rect(r);
    let mut ask = None;
    let first = (0..=heads.len())
        .map(|h| ((scroll - h as f32 * (head_h + gap)) / (row_h + gap)).max(0.0) as usize)
        .min()
        .unwrap_or(0);
    #[cfg(test)]
    {
        s.drawn = 0;
    }
    for i in first..s.lines.len() {
        let y = r.min.y - scroll + top(i);
        let h = tall(&s.lines[i]) - gap;
        if y > r.max.y {
            break;
        }
        if y + h < r.min.y {
            continue;
        }
        let ctx = cx.ctx().clone();
        let fit = |x: &mut Row| {
            let st = Type::Small.style(look::CAPTION);
            x.lines = vec![text::fit_tipped(&ctx, &x.line, st, r.width() - px(48.0))];
            x.h = h;
        };
        #[cfg(test)]
        {
            s.drawn += 1;
        }
        let Some(x) = s.row(i, cx.room, fit) else { continue };
        let c = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), h));
        if let Some(a) = list::row(page, cx, i, x, c, r) {
            ask = Some(a);
        }
    }
    cx.p = page_p;
    list::edges(cx, r, scroll, most);
    ask
}

// -- "In your songs" -----------------------------------------------------------------------------------------------------

/// What kind of sound a rig is: the model its amp is (or stands for), and whether there's dirt before it. None: it has no
/// amp we know.
fn kind(b: &Board) -> Option<(String, bool)> {
    let amps = || b.blocks.iter().filter(|x| x.def().kind == Kind::Amp);
    let on = amps().find(|x| x.on)?;
    let amp = if on.def().file {
        // (a capture: the amp of ours it's kept beside, else the one it's of)
        match amps().find(|x| !x.def().file) {
            Some(x) => x.def().id.to_string(),
            None => crate::captures::with(|l| l.get(on.asset).and_then(|i| i.skin.clone()))?,
        }
    } else {
        on.def().id.to_string()
    };
    let dirt = b
        .blocks
        .iter()
        .any(|x| x.on && matches!(x.def().kind, Kind::Drive | Kind::Fuzz));
    Some((amp, dirt))
}

impl Songs {
    /// The songs a rig like `b` plays in: the same amp, clean or dirty as it is, the ones played last first. `from`: the
    /// song it's of, which isn't told about itself.
    fn suits(&mut self, st: &AppState, b: &Board, from: &bench::From) -> &[Fit] {
        let own = match from {
            bench::From::Song { sid, .. } => sid.as_str(),
            _ => "",
        };
        let Some((amp, dirt)) = kind(b) else { return &[] };
        let of = (
            amp,
            dirt,
            self.at.unwrap_or(0),
            st.userdata.version,
            own.to_string(),
        );
        if self.fits_of.as_ref() == Some(&of) {
            return &self.fits;
        }
        let mut v: Vec<&ToneName> = Vec::new();
        for t in self
            .names
            .list
            .iter()
            .filter(|t| t.amp == of.0 && t.dirt == dirt && t.sid != own)
        {
            // (a song once, by the first of its parts)
            if v.last().is_none_or(|l| l.sid != t.sid) {
                v.push(t);
            }
        }
        v.sort_by(|a, b| {
            let at = |t: &ToneName| st.userdata.recent.get(&t.sid).copied().unwrap_or(0.0);
            at(b).total_cmp(&at(a))
        });
        self.fits = (v.into_iter().take(FITS))
            .map(|t| Fit {
                sid: t.sid.clone(),
                part: t.part.clone(),
                title: t.title.clone(),
            })
            .collect();
        self.fits_of = Some(of);
        &self.fits
    }
}

/// "In your songs: Reptilia, ...", at the right of the line over the stage (once its hints are done with): a click opens
/// the song with this rig on trial. Only songs that do use such an amp; nothing when there are none.
pub(super) fn in_your_songs(page: &mut Page, cx: &mut Cx, r: Rect) -> Option<Ask> {
    if cx.room.song || cx.st.songs.is_empty() {
        return None;
    }
    let mut s = std::mem::take(&mut page.songs);
    s.follow(cx.st);
    let fits = s.suits(cx.st, &page.heard, &page.bench.from).to_vec();
    page.songs = s;
    let ctx = cx.ctx().clone();
    let (a, b) = (Type::Key.style(look::CAPTION), Type::Key.style(look::TEXT_2));
    let lead = "In your songs: ";
    let mut w = text::width(&ctx, lead, a);
    let mut n = 0;
    for f in &fits {
        let more = text::width(&ctx, &f.title, b) + if n > 0 { text::width(&ctx, ", ", a) } else { 0.0 };
        if w + more > r.width() {
            break;
        }
        w += more;
        n += 1;
    }
    if n == 0 {
        return None;
    }
    let y = r.center().y;
    let mut x = text::draw(&cx.p, lead, pos2(r.max.x - w, y), Align2::LEFT_CENTER, a, None)
        .max
        .x;
    let mut ask = None;
    for (i, f) in fits.into_iter().take(n).enumerate() {
        if i > 0 {
            x = text::draw(&cx.p, ", ", pos2(x, y), Align2::LEFT_CENTER, a, None)
                .max
                .x;
        }
        let tw = text::width(&ctx, &f.title, b);
        let c = Rect::from_min_max(pos2(x, r.min.y), pos2(x + tw, r.max.y));
        let says = format!("Try this rig in {}", f.title);
        let resp = page.control(
            cx.ui,
            c,
            ("in-song", i),
            &says,
            Sense::click(),
            (WidgetType::Link, None),
        );
        cx.tip(&resp, false, || {
            Tip::new(says).note("The song opens with this rig on it. It keeps its own")
        });
        let st = if resp.hovered() || resp.has_focus() {
            Type::Key.style(look::TEXT)
        } else {
            b
        };
        let tr = text::draw(&cx.p, &f.title, pos2(x, y), Align2::LEFT_CENTER, st, None);
        cx.p.hline(
            tr.x_range(),
            tr.max.y,
            eframe::egui::Stroke::new(px(1.0), st.color.gamma_multiply(0.5)),
        );
        x = tr.max.x;
        if resp.clicked() {
            ask = Some(Ask::OpenSong(f));
        }
    }
    ask
}
