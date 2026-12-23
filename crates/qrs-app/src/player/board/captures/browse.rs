//! The capture browser: every NAM capture and IR you have, over the room or the player's board. Tabs by what they
//! are (Amps, Pedals, Cabs, Reverbs, Studio), a search you just type into, one row per TONE3000 tone (its photo, its
//! name, who made it) with its settings inside, and beside the list the picked one's picture, words and settings. A
//! click plays it on the unit it was opened for; with none, the first one is added to your sound and the next ones
//! take its place, so you can click your way through until one sounds right.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use eframe::egui;
use egui::{Align2, Color32, CursorIcon, Event, Key, Painter, Rect, Sense, Ui, pos2, vec2};
use qrs_audio::board::{Block, Board, Kind};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle, interact};

use super::super::Rack;
use super::kind_of;
use crate::captures::{self, Item, Kind as CKind, tone3000};
use crate::state::AppState;

/// A row of the list: a tone with its captures, or a capture on its own.
#[derive(Clone, Debug, PartialEq)]
struct Group {
    /// The first of its captures (what the row is known by).
    id: u32,
    ids: Vec<u32>,
    title: String,
    sub: String,
    image: Option<PathBuf>,
}

/// The browser: what it shows, the unit it chooses for, a TONE3000 pick under way.
pub struct Dialog {
    pub kind: CKind,
    pub for_uid: Option<u32>,
    query: String,
    /// The row picked (its `Group::id`).
    sel: Option<u32>,
    scroll: f32,
    dscroll: f32,
    /// Where the list and the words beside it were, and how tall their contents: for the wheel.
    list: Rect,
    list_h: f32,
    side: Rect,
    side_h: f32,
    cols: usize,
    /// The rows, made again when the library, the tab or the search changes.
    groups: Vec<Group>,
    counts: [usize; 5],
    made_for: Option<(u64, CKind, String)>,
    /// The download started here (`crate::downloads`; it carries on if the browser closes).
    pick: Option<u64>,
    note: Option<String>,
    /// A take-off asked for (a second click does it).
    removing: Option<u32>,
    /// The publishable key being typed, and whether its box shows (TONE3000 asked for with no key yet).
    key: String,
    ask_key: bool,
    close: bool,
    /// Enter was pressed: use the picked row.
    enter: bool,
    /// Keep the picked row in view (it was moved to with the arrows, or the browser just opened on it).
    follow: bool,
}

impl Dialog {
    pub fn new(kind: CKind, for_uid: Option<u32>) -> Dialog {
        captures::folder::glance();
        Dialog {
            kind,
            for_uid,
            query: String::new(),
            sel: None,
            scroll: 0.0,
            dscroll: 0.0,
            list: Rect::NOTHING,
            list_h: 0.0,
            side: Rect::NOTHING,
            side_h: 0.0,
            cols: 1,
            groups: Vec::new(),
            counts: [0; 5],
            made_for: None,
            pick: None,
            note: None,
            removing: None,
            key: String::new(),
            ask_key: false,
            close: false,
            enter: false,
            follow: true,
        }
    }

    fn show(&mut self, kind: CKind) {
        self.kind = kind;
        self.sel = None;
        self.scroll = 0.0;
        self.dscroll = 0.0;
        self.removing = None;
        self.for_uid = None;
        self.note = None;
    }

    fn make(&mut self, playing: Option<u32>) {
        let now = (captures::revision(), self.kind, self.query.clone());
        if self.made_for.as_ref() == Some(&now) {
            return;
        }
        captures::with(|l| {
            self.counts = CKind::ALL.map(|k| l.of(k).count());
            self.groups = groups(l, self.kind, &self.query);
        });
        self.made_for = Some(now);
        if !self.sel.is_some_and(|s| self.groups.iter().any(|g| g.id == s)) {
            self.sel = self
                .groups
                .iter()
                .find(|g| playing.is_some_and(|p| g.ids.contains(&p)))
                .or(self.groups.first())
                .map(|g| g.id);
        }
    }

    fn step(&mut self, by: isize) {
        let at = self
            .groups
            .iter()
            .position(|g| Some(g.id) == self.sel)
            .unwrap_or(0) as isize;
        let to = (at + by).clamp(0, self.groups.len().saturating_sub(1) as isize);
        self.sel = self.groups.get(to as usize).map(|g| g.id);
        self.dscroll = 0.0;
        self.follow = true;
    }
}

/// The words a capture is found by.
pub(crate) fn hay(i: &Item) -> String {
    [
        Some(i.name.as_str()),
        i.tone.as_deref(),
        i.gear.as_deref(),
        i.creator.as_deref(),
        i.tags.as_deref(),
        i.path.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
    .to_lowercase()
}

/// What makes captures one row: their TONE3000 tone, or the folder they came in.
#[derive(Clone, Copy, PartialEq)]
enum Of<'a> {
    Tone(u64),
    Folder(&'a str),
}

/// The folder a capture came in, inside the player's (None: loose in it).
fn pack(i: &Item) -> Option<&str> {
    i.path.as_deref()?.rsplit_once('/').map(|p| p.0)
}

/// A pack's folder as a title: "1971 Fender Twin Reverb - dahmanmusic" without who made it, "w_ Dumble" as it was.
fn folder_title(dir: &str) -> String {
    let d = dir.rsplit('/').next().unwrap_or(dir);
    let d = d.rsplit_once(" - ").map_or(d, |x| x.0);
    d.replace("_ ", "/ ").replace('_', " ")
}

/// How much of the front of a row's names is the same words, up to a separator: what its settings can go without.
fn shared(names: &[&str]) -> usize {
    let Some((a, rest)) = names.split_first().filter(|(_, r)| !r.is_empty()) else {
        return 0;
    };
    [" - ", " \u{b7} ", " | "]
        .iter()
        .flat_map(|s| a.match_indices(s).map(|(n, m)| n + m.len()))
        .filter(|n| rest.iter().all(|b| b.starts_with(&a[..*n]) && b.len() > *n))
        .max()
        .unwrap_or(0)
}

/// A kind's captures as rows: one per tone, those just found first, then by name.
fn groups(l: &captures::Library, kind: CKind, query: &str) -> Vec<Group> {
    let q = query.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    // (a pack without TONE3000's note: a folder whose captures are all by one maker is one row too)
    let mut makers: HashMap<&str, Option<&str>> = HashMap::new();
    for i in l.here().filter(|i| i.tone_id.is_none()) {
        if let Some(d) = pack(i) {
            makers
                .entry(d)
                .and_modify(|m| {
                    if *m != i.creator.as_deref() {
                        *m = None;
                    }
                })
                .or_insert(i.creator.as_deref());
        }
    }
    let mut out: Vec<(Option<Of>, Group)> = Vec::new();
    let mut items: Vec<&Item> = l.of(kind).collect();
    items.sort_by_cached_key(|i| natural(&i.name));
    for i in items {
        if !words.is_empty() {
            let h = hay(i);
            if !words.iter().all(|w| h.contains(w)) {
                continue;
            }
        }
        let of = i.tone_id.map(Of::Tone).or_else(|| {
            pack(i)
                .filter(|d| makers.get(d).is_some_and(Option::is_some))
                .map(Of::Folder)
        });
        if of.is_some()
            && let Some((_, g)) = out.iter_mut().find(|(k, _)| *k == of)
        {
            g.ids.push(i.id);
            if g.image.is_none() {
                g.image = l.picture(i);
            }
            continue;
        }
        // (the folder it's in says something when nothing else does)
        let from = i
            .path
            .as_deref()
            .and_then(|p| p.rsplit('/').nth(1))
            .map(|d| d.replace('_', " "));
        out.push((
            of,
            Group {
                id: i.id,
                ids: vec![i.id],
                title: i.tone.clone().unwrap_or_else(|| i.name.clone()),
                sub: match (&i.creator, from) {
                    (Some(c), _) => format!("by {c}"),
                    (None, Some(d)) => format!("in {d}"),
                    (None, None) => i.gear.clone().unwrap_or_default(),
                },
                image: l.picture(i),
            },
        ));
    }
    // (a folder of several goes by the folder's name, one alone by its own)
    let mut out: Vec<Group> = out
        .into_iter()
        .map(|(of, mut g)| {
            if let Some(Of::Folder(d)) = of
                && g.ids.len() > 1
            {
                g.title = folder_title(d);
            }
            g
        })
        .collect();
    out.sort_by_cached_key(|g| {
        (
            !g.ids.iter().any(|i| captures::folder::is_fresh(*i)),
            natural(&g.title),
        )
    });
    out
}

/// A name to sort by: numbers in order ("2" before "10"), case aside.
fn natural(s: &str) -> String {
    let mut out = String::new();
    let mut num = String::new();
    for c in s.to_lowercase().chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            num.push(c);
        } else {
            if !num.is_empty() {
                out.push_str(&format!("{num:0>8}"));
                num.clear();
            }
            out.push(c);
        }
    }
    out
}

/// A capture's name inside its tone: what's left when the tone's own title is taken off its front.
fn setting(name: &str, tone: &str) -> String {
    let cut = name
        .get(..tone.len())
        .filter(|p| p.eq_ignore_ascii_case(tone))
        .map(|_| name[tone.len()..].trim_matches([' ', '\u{b7}', '-', '|', ':']))
        .filter(|r| !r.is_empty());
    cut.unwrap_or(name).to_string()
}

/// A line of a maker's words without the emoji our fonts don't have (they'd be boxes).
fn plain(l: &str) -> String {
    let l: String = l
        .chars()
        .filter(|c| !matches!(*c as u32, 0x2190..=0x2BFF | 0xFE00..=0xFE0F | 0x200D | 0xE000..=0xF8FF | 0x1F000..))
        .collect();
    l.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where a new unit of a kind goes on a board: a pedal before the amp, an amp beside the one there, a cab after the
/// amps and cabs, a reverb and studio gear at the end.
fn place_for(b: &Board, kind: CKind) -> usize {
    let first = |k: Kind| b.blocks.iter().position(|x| x.def().kind == k);
    let last = |ks: &[Kind]| {
        b.blocks
            .iter()
            .rposition(|x| ks.contains(&x.def().kind))
            .map(|i| i + 1)
    };
    match kind {
        CKind::Pedal => first(Kind::Amp).or(first(Kind::Cab)),
        CKind::Nam => last(&[Kind::Amp]).or(first(Kind::Cab)),
        CKind::Ir => last(&[Kind::Amp, Kind::Cab]),
        CKind::Space | CKind::Studio => None,
    }
    .unwrap_or(b.blocks.len())
}

/// A capture's photo in `r`, or the kind of gear it is when it has none.
pub(crate) fn thumb(p: &Painter, r: Rect, rad: f32, image: Option<&std::path::Path>, kind: CKind) {
    p.rect_filled(r, rad, Color32::from_black_alpha(60));
    let s = p.pixels_per_point();
    let (w, h) = ((r.width() * s).round() as u32, (r.height() * s).round() as u32);
    if let Some(tex) = image.and_then(|i| captures::pictures::art(p.ctx(), i, w, h, (rad * s) as u32)) {
        paint::image(p, tex, r, Color32::WHITE);
        return;
    }
    if let Some(b) = Block::of(kind.model()) {
        let h = r.height().min(r.width()) * 0.5;
        let w = match b.def().kind {
            Kind::Amp => 28.0,
            Kind::Cab => 22.0,
            _ => 13.0,
        } * h
            / 26.0;
        crate::room::draw::chain_icons(
            p,
            &Board::new(vec![b]),
            r.center().x - w / 2.0,
            r.center().y,
            h,
            1,
        );
    }
}

/// The folder's name as people know it: its last two parts.
pub(crate) fn short_path(p: &std::path::Path) -> String {
    let parts: Vec<_> = p
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .filter(|c| c != "/")
        .collect();
    parts[parts.len().saturating_sub(2)..].join("/")
}

/// Said when the folder picked is the one quickRS keeps its own files in.
pub(crate) const NOT_THAT_FOLDER: &str =
    "That's where quickRS keeps its own files. Pick the folder you keep yours in.";

/// Ask for the player's NAM folder and use it from now on: whether one was picked, or why it can't be that one.
pub(crate) fn choose_folder(st: &mut AppState) -> Result<bool, &'static str> {
    let now = captures::folder();
    let Some(f) = crate::dialogs::pick_folder_titled("Choose your NAM folder", now.as_deref()) else {
        return Ok(false);
    };
    if captures::folder::is_quickrs_own(&f) {
        return Err(NOT_THAT_FOLDER);
    }
    st.config.set(
        "nam_folder",
        serde_json::Value::from(f.to_string_lossy().into_owned()),
    );
    st.save_config();
    captures::set_folder(Some(f));
    Ok(true)
}

impl Rack {
    /// The browser's keys while it's open (typing searches): whether it took the event.
    pub(crate) fn captures_key(&mut self, ev: &Event) -> bool {
        let Some(d) = &mut self.board.captures else {
            return false;
        };
        match ev {
            // (the key's own box has the letters while it shows)
            Event::Text(s) if !d.ask_key => {
                if d.query.len() < 60 {
                    d.query.extend(s.chars().filter(|c| !c.is_control()));
                }
                d.scroll = 0.0;
                d.dscroll = 0.0;
            }
            Event::MouseWheel { unit, delta, .. } => {
                let by = crate::library::wheel_notches(*unit, delta.y) * px(66.0);
                let over = d.side.contains(self.mouse);
                let (at, h, view) = if over {
                    (&mut d.dscroll, d.side_h, d.side.height())
                } else {
                    (&mut d.scroll, d.list_h, d.list.height())
                };
                *at = (*at - by).clamp(0.0, (h - view).max(0.0));
            }
            Event::Key {
                key, pressed: true, ..
            } => match key {
                Key::Escape if d.ask_key => d.ask_key = false,
                Key::Escape if !d.query.is_empty() => d.query.clear(),
                Key::Escape => d.close = true,
                Key::Backspace if !d.ask_key => {
                    d.query.pop();
                }
                Key::ArrowDown => d.step(d.cols as isize),
                Key::ArrowUp => d.step(-(d.cols as isize)),
                Key::ArrowRight => d.step(1),
                Key::ArrowLeft => d.step(-1),
                Key::Enter if !d.ask_key => d.enter = true,
                _ => {}
            },
            _ => {}
        }
        true
    }

    /// The browser, over `area` (a click outside or Esc closes it).
    pub(crate) fn captures_ui(&mut self, ui: &Ui, st: &mut AppState, area: Rect) {
        let Some(mut d) = self.board.captures.take() else {
            return;
        };
        // (what's behind it says nothing while it's open)
        self.tip = None;
        if let Some(m) = ui.ctx().input(|i| i.pointer.hover_pos()) {
            self.mouse = m;
        }
        if self.browse(ui, st, area, &mut d) && !d.close {
            self.board.captures = Some(d);
        }
    }

    /// Play a capture: on the unit the browser is for, else on a new one that it's for from now on.
    fn use_capture(&mut self, st: &mut AppState, d: &mut Dialog, id: u32) {
        d.removing = None;
        d.note = None;
        let b = self.board_now(st);
        if let Some(u) = d.for_uid.filter(|u| b.index_of(*u).is_some()) {
            self.set_asset(st, u, id);
            return;
        }
        let n = b.blocks.len();
        self.add_capture(st, place_for(&b, d.kind), id);
        let now = self.board_now(st);
        if now.blocks.len() > n {
            d.for_uid = self.board.sel;
        }
    }

    fn browse(&mut self, ui: &Ui, st: &mut AppState, area: Rect, d: &mut Dialog) -> bool {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        // (the downloads chip would sit over these keys: the pick shows here)
        crate::downloads::hide_this_frame();
        paint::dim(&p, area, Some(215));
        let panel = Rect::from_center_size(
            area.center(),
            vec2(
                px(1380.0).min(area.width() - px(48.0)),
                px(900.0).min(area.height() - px(48.0)),
            ),
        );
        let back = interact(ui, area, "captures-back", Sense::click());
        if back.clicked() && back.interact_pointer_pos().is_some_and(|q| !panel.contains(q)) {
            return false;
        }
        let _ = interact(ui, panel, "captures-panel", Sense::click());
        p.rect_filled(panel, px(24.0), th.base);
        paint::floating(&p, panel, Some(24.0));
        let inner = panel.shrink(px(22.0));

        let b = self.board_now(st);
        let for_blk = d
            .for_uid
            .and_then(|u| b.index_of(u))
            .map(|i| b.blocks[i])
            .filter(|x| kind_of(x) == d.kind);
        let playing = for_blk.map(|x| x.asset).filter(|a| *a != 0);
        d.make(playing);

        // -- the top: the title, the tabs, the search, close
        text::draw(
            &p,
            "Your captures",
            pos2(inner.min.x, inner.min.y + px(17.0)),
            Align2::LEFT_CENTER,
            Style::new(20.0, 800, th.text),
            None,
        );
        let xr = Rect::from_min_size(
            pos2(inner.max.x - px(34.0), inner.min.y),
            vec2(px(34.0), px(34.0)),
        );
        if widgets::button(
            ui,
            xr,
            "captures-close",
            "",
            "",
            ButtonStyle::default().icon(qrs_ui::icons::Icon::X),
        )
        .clicked()
        {
            return false;
        }
        let mut x = inner.min.x + px(170.0);
        for (k, kind) in CKind::ALL.into_iter().enumerate() {
            let label = format!("{} {}", kind.shelf(), d.counts[k]);
            let w = crate::room::draw::chip_w(&ctx, &label, false, 12.5) + px(10.0);
            let r = Rect::from_min_size(pos2(x, inner.min.y + px(2.0)), vec2(w, px(30.0)));
            x = r.max.x + px(6.0);
            if crate::room::draw::chip(ui, r, ("captures-tab", k), &label, None, kind == d.kind, 12.5)
                .clicked()
                && kind != d.kind
            {
                d.show(kind);
                d.make(None);
            }
        }
        let find = Rect::from_min_max(
            pos2(x + px(10.0), inner.min.y + px(1.0)),
            pos2(xr.min.x - px(12.0), inner.min.y + px(33.0)),
        );
        paint::inset(&p, find, Some(px(12.0)), 1.5, paint::Fill::Base);
        crate::room::draw::icon_search(
            &p,
            pos2(find.min.x + px(16.0), find.center().y),
            px(14.0),
            th.caption,
        );
        let at = pos2(find.min.x + px(32.0), find.center().y);
        if d.query.is_empty() {
            text::draw(
                &p,
                "Type to search: an amp, a maker, a sound",
                at,
                Align2::LEFT_CENTER,
                Style::new(12.5, 600, th.caption),
                Some(find.width() - px(44.0)),
            );
        } else {
            let r = text::draw(
                &p,
                &d.query,
                at,
                Align2::LEFT_CENTER,
                Style::new(12.5, 700, th.text),
                Some(find.width() - px(44.0)),
            );
            crate::room::draw::caret(&p, r.max.x, find.center().y, px(16.0), th.accent);
        }

        // -- the body: the list, and the picked one beside it
        let foot_h = px(if d.ask_key { 136.0 } else { 70.0 });
        let body = Rect::from_min_max(
            pos2(inner.min.x, inner.min.y + px(48.0)),
            pos2(inner.max.x, inner.max.y - foot_h),
        );
        let side_w = (body.width() * 0.32).clamp(px(280.0), px(420.0));
        let list = Rect::from_min_max(body.min, pos2(body.max.x - side_w - px(16.0), body.max.y));
        let side = Rect::from_min_max(pos2(list.max.x + px(16.0), body.min.y), body.max);
        d.list = list;
        if let Some(id) = self.list(ui, &p, d, playing) {
            // (on a unit: heard at once; else picked, to read about and add)
            if for_blk.is_some() {
                self.use_capture(st, d, id);
            }
        }
        if std::mem::take(&mut d.enter)
            && let Some(g) = d.groups.iter().find(|g| Some(g.id) == d.sel)
        {
            let id = g.id;
            self.use_capture(st, d, id);
        }
        self.side(ui, &p, st, side, d, for_blk);

        // -- the foot
        let fy = body.max.y + px(16.0);
        self.foot(
            ui,
            &p,
            st,
            Rect::from_min_max(pos2(inner.min.x, fy), inner.max),
            d,
            for_blk,
        );
        true
    }

    /// The rows. Returns the capture a click picked.
    fn list(&mut self, ui: &Ui, p: &Painter, d: &mut Dialog, playing: Option<u32>) -> Option<u32> {
        let th = t();
        let list = d.list;
        paint::inset(p, list, Some(14.0), 2.0, paint::Fill::Base);
        let view = list.shrink(px(6.0));
        if d.groups.is_empty() {
            let (a, b) = if !d.query.is_empty() {
                (
                    format!(
                        "Nothing in {} matches \u{201c}{}\u{201d}",
                        d.kind.shelf(),
                        d.query
                    ),
                    "Try fewer letters, or another tab.",
                )
            } else if captures::folder::progress().is_some() {
                (
                    "Looking through your NAM folder\u{2026}".into(),
                    "This takes a moment the first time only.",
                )
            } else if captures::folder().is_none() {
                (
                    "Where do you keep your captures?".into(),
                    "Choose your NAM folder below: quickRS finds everything in it.",
                )
            } else {
                (
                    format!("No {} here yet", d.kind.shelf().to_lowercase()),
                    "Get some on TONE3000 below, or put files in your NAM folder.",
                )
            };
            for (n, (s, st)) in [
                (a.as_str(), Style::new(15.0, 800, th.text)),
                (b, Style::new(12.5, 600, th.caption)),
            ]
            .into_iter()
            .enumerate()
            {
                text::draw(
                    p,
                    s,
                    list.center() + vec2(0.0, px(24.0) * n as f32 - px(12.0)),
                    Align2::CENTER_CENTER,
                    st,
                    Some(list.width() - px(40.0)),
                );
            }
            d.list_h = 0.0;
            return None;
        }
        let gap = px(6.0);
        let cols = (((view.width() + gap) / (px(330.0) + gap)) as usize).max(1);
        let w = (view.width() - gap * (cols - 1) as f32) / cols as f32;
        let h = px(64.0);
        d.cols = cols;
        d.list_h = d.groups.len().div_ceil(cols) as f32 * (h + gap) + px(12.0);
        if std::mem::take(&mut d.follow)
            && let Some(at) = d.groups.iter().position(|g| Some(g.id) == d.sel)
        {
            let top = (at / cols) as f32 * (h + gap);
            if top < d.scroll {
                d.scroll = top;
            } else if top + h > d.scroll + view.height() {
                d.scroll = top + h - view.height();
            }
        }
        d.scroll = d.scroll.clamp(0.0, (d.list_h - list.height()).max(0.0));
        let clip = p.with_clip_rect(view.intersect(ui.clip_rect()));
        let mut hit = None;
        for (n, g) in d.groups.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(
                    view.min.x + (n % cols) as f32 * (w + gap),
                    view.min.y + (n / cols) as f32 * (h + gap) - d.scroll,
                ),
                vec2(w, h),
            );
            if r.max.y < view.min.y {
                continue;
            }
            if r.min.y > view.max.y {
                break;
            }
            let vis = r.intersect(view);
            let resp = interact(ui, vis, ("captures-row", g.id), Sense::click());
            let on = playing.is_some_and(|a| g.ids.contains(&a));
            let sel = d.sel == Some(g.id);
            if sel {
                clip.rect_filled(r, px(10.0), th.accent.gamma_multiply(0.12));
                clip.rect_stroke(
                    r.shrink(0.75),
                    px(10.0),
                    egui::Stroke::new(1.5, th.accent),
                    egui::StrokeKind::Inside,
                );
            } else if resp.hovered() {
                clip.rect_filled(r, px(10.0), th.screen_hi);
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            let tr = Rect::from_min_size(r.min + vec2(px(5.0), px(5.0)), vec2(px(72.0), h - px(10.0)));
            thumb(&clip, tr, px(7.0), g.image.as_deref(), d.kind);
            // (at the right: playing, new, or how many settings are inside)
            let tag = if on {
                Some(("PLAYING".to_string(), th.accent_ink))
            } else if g.ids.iter().any(|i| captures::folder::is_fresh(*i)) {
                Some(("NEW".to_string(), th.accent_ink))
            } else if g.ids.len() > 1 {
                Some((g.ids.len().to_string(), th.caption))
            } else {
                None
            };
            let mut right = r.max.x - px(12.0);
            if let Some((s, c)) = &tag {
                let st = Style::new(if s.len() > 3 { 9.5 } else { 11.5 }, 800, *c);
                right = text::draw(
                    &clip,
                    s,
                    pos2(right, r.center().y),
                    Align2::RIGHT_CENTER,
                    st,
                    None,
                )
                .min
                .x - px(8.0);
            }
            let tx = tr.max.x + px(10.0);
            let ns = Style::new(13.0, 800, th.text);
            let lines = text::wrap_max(ui.ctx(), &g.title, ns, right - tx, 2);
            let two = lines.len() > 1;
            for (k, l) in lines.iter().enumerate() {
                let y = r.min.y + px(if two { 15.0 } else { 23.0 }) + px(16.0) * k as f32;
                text::draw(&clip, l, pos2(tx, y), Align2::LEFT_CENTER, ns, Some(right - tx));
            }
            text::draw(
                &clip,
                &g.sub,
                pos2(tx, r.min.y + px(if two { 49.0 } else { 43.0 })),
                Align2::LEFT_CENTER,
                Style::new(11.0, 600, th.caption),
                Some(right - tx),
            );
            if resp.clicked() {
                d.sel = Some(g.id);
                d.dscroll = 0.0;
                hit = Some(g.id);
            }
        }
        // where you are in a long list
        if d.list_h > list.height() {
            let k = list.height() / d.list_h;
            let bar = Rect::from_min_size(
                pos2(
                    list.max.x - px(5.0),
                    list.min.y + px(6.0) + d.scroll * k * (1.0 - px(12.0) / list.height()),
                ),
                vec2(px(3.0), (list.height() - px(12.0)) * k),
            );
            p.rect_filled(bar, px(1.5), th.caption.gamma_multiply(0.7));
        }
        hit
    }

    /// The picked one: its picture, its name and maker, its settings, its words, what can be done with it.
    fn side(
        &mut self,
        ui: &Ui,
        p: &Painter,
        st: &mut AppState,
        r: Rect,
        d: &mut Dialog,
        for_blk: Option<Block>,
    ) {
        let th = t();
        let ctx = ui.ctx().clone();
        let Some(g) = d.groups.iter().find(|g| Some(g.id) == d.sel).cloned() else {
            d.side = Rect::NOTHING;
            return;
        };
        let playing = for_blk.map(|b| b.asset);
        let items: Vec<Item> = captures::with(|l| g.ids.iter().filter_map(|i| l.get(*i).cloned()).collect());
        let Some(first) = items
            .iter()
            .find(|i| Some(i.id) == playing)
            .or(items.first())
            .cloned()
        else {
            return;
        };
        // what can be done, at the foot
        let foot = px(112.0);
        let view = Rect::from_min_max(r.min, pos2(r.max.x, r.max.y - foot));
        d.side = view;
        let clip = p.with_clip_rect(view.intersect(ui.clip_rect()));
        let w = r.width() - px(8.0);
        let mut y = r.min.y - d.dscroll;
        let pic = Rect::from_min_size(
            pos2(r.min.x, y),
            vec2(
                w,
                if g.image.is_some() {
                    (w * 0.6).min(px(230.0))
                } else {
                    px(92.0)
                },
            ),
        );
        thumb(&clip, pic, px(12.0), g.image.as_deref(), d.kind);
        y = pic.max.y + px(12.0);
        let para = |s: &str, st: Style, y: &mut f32, max: usize| {
            let lh = text::line_height(&ctx, st);
            for l in text::wrap_max(&ctx, s, st, w, max) {
                if *y + lh > view.min.y && *y < view.max.y {
                    text::draw(&clip, &l, pos2(r.min.x, *y), Align2::LEFT_TOP, st, Some(w));
                }
                *y += lh;
            }
        };
        para(&g.title, Style::new(18.0, 800, th.text), &mut y, 3);
        y += px(4.0);
        let mut by = Vec::new();
        by.extend(first.creator.as_ref().map(|c| format!("by {c}")));
        if first.kind == CKind::Nam {
            by.extend(
                first
                    .cab
                    .map(|c| if c { "with its cab" } else { "amp only: add a cab" }.to_string()),
            );
        }
        by.extend(first.licence.as_deref().map(captures::licence_name));
        para(&by.join(" \u{b7} "), Style::new(12.0, 700, th.text_2), &mut y, 2);
        if items.len() > 1 {
            y += px(12.0);
            para(
                &format!("{} settings: click one to hear it", items.len()),
                Style::new(11.5, 800, th.caption),
                &mut y,
                1,
            );
            y += px(4.0);
            let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
            let cut = shared(&names);
            for i in &items {
                let rr = Rect::from_min_size(pos2(r.min.x, y), vec2(w, px(30.0)));
                y += px(32.0);
                let vis = rr.intersect(view);
                if !vis.is_positive() {
                    continue;
                }
                let resp = interact(ui, vis, ("captures-setting", i.id), Sense::click());
                let on = playing == Some(i.id);
                paint::inset(&clip, rr, Some(px(8.0)), 1.0, paint::Fill::Base);
                if on || resp.hovered() {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                    clip.rect_stroke(
                        rr.shrink(0.5),
                        px(8.0),
                        egui::Stroke::new(1.0, th.accent.gamma_multiply(if on { 1.0 } else { 0.5 })),
                        egui::StrokeKind::Inside,
                    );
                }
                text::draw(
                    &clip,
                    &setting(&i.name[cut..], &g.title),
                    pos2(rr.min.x + px(10.0), rr.center().y),
                    Align2::LEFT_CENTER,
                    Style::new(12.0, 700, if on { th.accent_ink } else { th.text }),
                    Some(w - px(if on { 84.0 } else { 20.0 })),
                );
                if on {
                    text::draw(
                        &clip,
                        "PLAYING",
                        pos2(rr.max.x - px(10.0), rr.center().y),
                        Align2::RIGHT_CENTER,
                        Style::new(9.5, 800, th.accent_ink),
                        None,
                    );
                }
                if resp.clicked() {
                    self.use_capture(st, d, i.id);
                }
            }
        }
        y += px(12.0);
        match &first.about {
            Some(a) => {
                for l in a.lines() {
                    if l.trim().is_empty() {
                        y += px(8.0);
                    } else {
                        para(&plain(l), Style::new(12.5, 600, th.text_2), &mut y, 60);
                    }
                }
            }
            None if first.tone_url.is_none() => {
                para(
                    "No description: this file came without one.",
                    Style::new(12.0, 600, th.caption),
                    &mut y,
                    2,
                );
            }
            None => {}
        }
        if let Some(tags) = &first.tags {
            y += px(10.0);
            para(tags, Style::new(11.0, 600, th.caption), &mut y, 3);
        }
        d.side_h = y + d.dscroll - r.min.y + px(8.0);
        d.dscroll = d.dscroll.clamp(0.0, (d.side_h - view.height()).max(0.0));
        if d.side_h > view.height() {
            let k = view.height() / d.side_h;
            let bar = Rect::from_min_size(
                pos2(r.max.x - px(3.0), view.min.y + d.dscroll * k),
                vec2(px(3.0), view.height() * k),
            );
            p.rect_filled(bar, px(1.5), th.caption.gamma_multiply(0.7));
        }

        // use it
        let fy = view.max.y + px(10.0);
        let mut main = Rect::from_min_size(pos2(r.min.x, fy), vec2(r.width(), px(38.0)));
        // (opened for a unit, a click changes what it plays: this is the way to a second one beside it)
        if for_blk.is_some() {
            let label = format!("Add another {}", d.kind.one().to_lowercase());
            let w = widgets::button_width(&ctx, &label, "", 13.0, false).min(r.width() * 0.5);
            let ar = Rect::from_min_size(pos2(r.max.x - w, fy), vec2(w, main.height()));
            main.max.x = ar.min.x - px(8.0);
            if widgets::button(ui, ar, "captures-another", &label, "", ButtonStyle::default()).clicked() {
                d.for_uid = None;
                d.note = Some("Pick one, then Add to my sound: it goes in beside the one you have.".into());
            }
        }
        let on = playing.is_some_and(|a| g.ids.contains(&a));
        let words = match (on, for_blk.is_some()) {
            (true, _) => "Playing",
            (false, true) => "Play this one",
            (false, false) => "Add to my sound",
        };
        let mut style = if on {
            ButtonStyle::default()
        } else {
            ButtonStyle::primary()
        };
        style.enabled = !on;
        if widgets::button(ui, main, "captures-use", words, "", style).clicked() && !on {
            self.use_capture(st, d, first.id);
        }
        // what it is (put right by a click when quickRS guessed wrong)
        let ky = main.max.y + px(20.0);
        let lr = text::draw(
            p,
            "This is:",
            pos2(r.min.x, ky),
            Align2::LEFT_CENTER,
            Style::new(11.0, 700, th.caption),
            None,
        );
        let mut x = lr.max.x + px(8.0);
        for k in CKind::ALL.into_iter().filter(|k| k.is_ir() == d.kind.is_ir()) {
            let wd = crate::room::draw::chip_w(&ctx, k.one(), false, 11.0);
            let cr = Rect::from_min_size(pos2(x, ky - px(11.0)), vec2(wd, px(22.0)));
            x = cr.max.x + px(4.0);
            if crate::room::draw::chip(
                ui,
                cr,
                ("captures-kind", k.key()),
                k.one(),
                None,
                k == d.kind,
                11.0,
            )
            .clicked()
                && k != d.kind
            {
                captures::with(|l| g.ids.iter().for_each(|i| l.set_kind(*i, k)));
                d.note = Some(format!("Moved to {}", k.shelf()));
                d.for_uid = None;
            }
        }
        // its links
        let mut x = r.min.x;
        let ly = ky + px(26.0);
        let mut link = |label: &str, tag: &str, col: Color32| {
            let s = Style::new(11.5, 800, col);
            let lr = Rect::from_min_size(
                pos2(x, ly - px(10.0)),
                vec2(text::width(&ctx, label, s), px(20.0)),
            );
            x = lr.max.x + px(18.0);
            let resp = interact(ui, lr, ("captures-link", tag), Sense::click());
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            let s = if resp.hovered() {
                Style { color: th.text, ..s }
            } else {
                s
            };
            text::draw(p, label, lr.left_center(), Align2::LEFT_CENTER, s, None);
            resp.clicked()
        };
        if let Some(u) = &first.tone_url
            && link("See it on TONE3000", "site", th.text_2)
        {
            crate::update::open_url(u);
        }
        if let Some(dir) = first.at.as_deref().and_then(std::path::Path::parent)
            && first.path.is_some()
            && link("Show the file", "file", th.text_2)
        {
            crate::recording::open_dir(dir);
        }
        let sure = d.removing == Some(g.id);
        if link(
            if sure { "Sure? Click again" } else { "Hide it" },
            "hide",
            if sure { th.miss } else { th.text_2 },
        ) {
            if sure {
                captures::with(|l| g.ids.iter().for_each(|i| l.remove(*i)));
                d.removing = None;
                d.note = Some(match first.path {
                    Some(_) => format!("{} is off the list. Your files are untouched.", g.title),
                    None => format!("Removed {}", g.title),
                });
            } else {
                d.removing = Some(g.id);
            }
        }
    }

    /// Getting more: TONE3000, files; the folder; what's happening.
    fn foot(
        &mut self,
        ui: &Ui,
        p: &Painter,
        st: &mut AppState,
        r: Rect,
        d: &mut Dialog,
        for_blk: Option<Block>,
    ) {
        let th = t();
        let ctx = ui.ctx().clone();
        let key = tone3000::client_id(&st.config);
        let busy = d
            .pick
            .and_then(crate::downloads::view)
            .is_some_and(|v| v.phase == tone3000::Phase::InBrowser);
        let h = px(36.0);
        let mut x = r.min.x;
        let mut button = |label: &str, id: &str, style: ButtonStyle| {
            let w = widgets::button_width(&ctx, label, "", 13.0, false);
            let br = Rect::from_min_size(pos2(x, r.min.y), vec2(w, h));
            x = br.max.x + px(8.0);
            widgets::button(ui, br, id, label, "", style).clicked()
        };
        let more = if busy {
            "Cancel".to_string()
        } else {
            format!("Get more {} on TONE3000", d.kind.shelf().to_lowercase())
        };
        if button(&more, "captures-t3k", ButtonStyle::primary()) {
            if busy {
                if let Some(id) = d.pick {
                    crate::downloads::cancel(id);
                }
            } else if let Some(k) = key.clone() {
                d.pick = Some(crate::downloads::start(k, d.kind, None));
                d.note = None;
            } else {
                d.ask_key = !d.ask_key;
            }
        }
        if button("Add files\u{2026}", "captures-add", ButtonStyle::default()) {
            let picked = crate::dialogs::pick_capture_files();
            if !picked.is_empty() {
                let rep = captures::add_files(&picked, None);
                if !(rep.added.is_empty() && rep.failed.is_empty() && rep.already == 0) {
                    d.note = Some(rep.words());
                }
                if let Some(it) = rep.added.first() {
                    if it.kind != d.kind {
                        d.show(it.kind);
                    } else if let Some(f) = for_blk {
                        self.set_asset(st, f.uid, it.id);
                    }
                    d.sel = Some(it.id);
                    d.follow = true;
                }
            }
        }
        let filling = tone3000::filling();
        let lacking = captures::lacking_words();
        if lacking > 0
            && !matches!(
                filling,
                tone3000::Filling::InBrowser | tone3000::Filling::Going(..)
            )
            && button("Get their pictures", "captures-fill", ButtonStyle::default())
        {
            match key.clone() {
                Some(k) => tone3000::start_fill(k),
                None => d.ask_key = !d.ask_key,
            }
        }
        // the folder at the right: which, or choosing one; a look through it as it goes
        let folder = captures::folder();
        let label = if folder.is_some() {
            "Change\u{2026}"
        } else {
            "Choose your NAM folder\u{2026}"
        };
        let w = widgets::button_width(&ctx, label, "", 13.0, false);
        let fr = Rect::from_min_size(pos2(r.max.x - w, r.min.y), vec2(w, h));
        let style = if folder.is_some() {
            ButtonStyle::default()
        } else {
            ButtonStyle::primary()
        };
        if widgets::button(ui, fr, "captures-folder", label, "", style).clicked() {
            match choose_folder(st) {
                Ok(true) => d.note = None,
                Ok(false) => {}
                Err(e) => d.note = Some(e.into()),
            }
        }
        let mut left = fr.min.x - px(12.0);
        if let Some(f) = &folder {
            let away = captures::with(|l| l.offline);
            let line = if away {
                "Your NAM folder can't be reached".to_string()
            } else {
                format!("Your NAM folder: {}", short_path(f))
            };
            left = text::draw(
                p,
                &line,
                pos2(left, r.min.y + h / 2.0),
                Align2::RIGHT_CENTER,
                Style::new(12.0, 600, if away { th.miss } else { th.caption }),
                Some(px(300.0)),
            )
            .min
            .x - px(16.0);
        }

        // what's happening
        if let Some(id) = d.pick {
            match crate::downloads::view(id).map(|v| (v.short(), v.phase)) {
                Some((_, tone3000::Phase::Done(it))) => {
                    d.note = Some(format!("Added {} to {}", it.name, it.kind.shelf()));
                    if let Some(k) = key.as_ref()
                        && st
                            .config
                            .get("tone3000_key_ok")
                            .and_then(serde_json::Value::as_str)
                            != Some(k)
                    {
                        st.config
                            .set("tone3000_key_ok", serde_json::Value::from(k.as_str()));
                        st.save_config();
                    }
                    if it.kind != d.kind {
                        d.show(it.kind);
                    } else if let Some(f) = for_blk {
                        self.set_asset(st, f.uid, it.id);
                    }
                    // (its row: the tone's first capture)
                    d.query.clear();
                    d.made_for = None;
                    d.make(Some(it.id));
                    d.sel = d.groups.iter().find(|g| g.ids.contains(&it.id)).map(|g| g.id);
                    d.follow = true;
                    d.pick = None;
                }
                Some((_, tone3000::Phase::Failed(_, e))) => {
                    d.note = Some(format!("Didn't download: {e}"));
                    d.pick = None;
                }
                Some((_, tone3000::Phase::Cancelled { .. })) | None => {
                    // (a key that has never worked: TONE3000's page would have said if it's wrong, P54.13)
                    let proven = key.as_deref().is_some_and(|k| {
                        st.config
                            .get("tone3000_key_ok")
                            .and_then(serde_json::Value::as_str)
                            == Some(k)
                    });
                    d.note = Some(if proven {
                        "Nothing picked.".into()
                    } else {
                        "Nothing picked. If TONE3000's page said the key is wrong, copy it again from its settings."
                            .into()
                    });
                    d.pick = None;
                }
                Some((_, tone3000::Phase::InBrowser)) => {
                    d.note = Some("Pick one in your browser: quickRS downloads it here.".into())
                }
                Some((short, _)) => d.note = Some(format!("TONE3000: {short}")),
            }
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        let looking = captures::folder::progress();
        if let Some(n) = captures::folder::news() {
            d.note = Some(n.words());
        }
        let line = match (&filling, looking) {
            (_, Some((n, of))) => Some(format!("Looking through your folder: {n} of {of}")),
            (tone3000::Filling::InBrowser, _) => Some("Sign in on TONE3000 in your browser.".into()),
            (tone3000::Filling::Going(n, of), _) => Some(format!("Getting pictures: {n} of {of}")),
            _ => d.note.clone(),
        };
        if looking.is_some()
            || matches!(
                filling,
                tone3000::Filling::InBrowser | tone3000::Filling::Going(..)
            )
        {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        if let Some(n) = line {
            let ns = Style::new(12.0, 600, th.text_2);
            let lines = text::wrap_max(&ctx, &n, ns, (left - x - px(8.0)).max(px(60.0)), 2);
            let lh = text::line_height(&ctx, ns);
            for (k, l) in lines.iter().enumerate() {
                let y = r.min.y + h / 2.0 + lh * (k as f32 - lines.len() as f32 / 2.0);
                text::draw(p, l, pos2(x + px(6.0), y), Align2::LEFT_TOP, ns, None);
            }
        }
        if d.ask_key {
            self.key_box(ui, p, st, r, d);
        }
        // the free tier's credit (a click opens the site)
        let pr = text::draw(
            p,
            "Powered by TONE3000",
            pos2(r.min.x, panel_foot(r)),
            Align2::LEFT_CENTER,
            Style::new(10.5, 800, th.caption),
            None,
        );
        let resp = interact(ui, pr, "captures-t3k-site", Sense::click());
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            crate::update::open_url(tone3000::SITE);
        }
    }

    /// TONE3000 asked for with no key yet: how to get one, and its box.
    fn key_box(&mut self, ui: &Ui, p: &Painter, st: &mut AppState, r: Rect, d: &mut Dialog) {
        let th = t();
        let ctx = ui.ctx().clone();
        let y = r.min.y + px(48.0);
        text::draw(
            p,
            "TONE3000 needs a free key, once: sign in there, open Settings \u{203a} API Keys \u{203a} Create, and paste \
             the publishable key here.",
            pos2(r.min.x, y + px(6.0)),
            Align2::LEFT_CENTER,
            Style::new(12.0, 600, th.text_2),
            Some(r.width()),
        );
        let site = Rect::from_min_size(pos2(r.min.x, y + px(20.0)), vec2(px(150.0), px(32.0)));
        if widgets::button(
            ui,
            site,
            "captures-key-site",
            "Open TONE3000",
            "",
            ButtonStyle::default(),
        )
        .clicked()
        {
            crate::update::open_url(tone3000::KEYS_PAGE);
        }
        let fr = Rect::from_min_size(pos2(site.max.x + px(10.0), site.min.y), vec2(px(360.0), px(32.0)));
        // (a text field of egui's own, in an area over the browser: it draws with a shared `Ui`)
        egui::Area::new(egui::Id::new("captures-key-field"))
            .fixed_pos(fr.min)
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                ui.add_sized(
                    fr.size(),
                    egui::TextEdit::singleline(&mut d.key)
                        .hint_text("t3k_pub_...")
                        .font(egui::FontId::proportional(13.0)),
                );
            });
        let k = tone3000::clean_key(&d.key).unwrap_or_default();
        let sr = Rect::from_min_size(pos2(fr.max.x + px(10.0), fr.min.y), vec2(px(110.0), px(32.0)));
        let style = ButtonStyle {
            enabled: !k.is_empty(),
            primary: !k.is_empty(),
            ..Default::default()
        };
        if widgets::button(ui, sr, "captures-key", "Save key", "", style).clicked() && !k.is_empty() {
            st.config.set("tone3000_client_id", serde_json::Value::from(k));
            st.save_config();
            d.ask_key = false;
            d.note = Some("Key saved. TONE3000 checks it the first time you pick something.".into());
        }
    }
}

fn panel_foot(r: Rect) -> f32 {
    r.max.y - px(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_sort_as_people_count() {
        let mut v = ["delay 10", "delay 2", "Delay 1"];
        v.sort_by_key(|s| natural(s));
        assert_eq!(v, ["Delay 1", "delay 2", "delay 10"]);
    }

    #[test]
    fn a_setting_is_named_without_its_tone() {
        assert_eq!(
            setting("Roland Re-301 \u{b7} reverb 1", "Roland Re-301"),
            "reverb 1"
        );
        assert_eq!(setting("Plexi", "Plexi"), "Plexi");
        assert_eq!(setting("JCM crunch", "Marshall JCM800"), "JCM crunch");
        assert_eq!(
            setting("\u{e9}t\u{e9}", "abc"),
            "\u{e9}t\u{e9}",
            "cut only at whole letters"
        );
    }

    #[test]
    fn no_boxes_for_emoji() {
        assert_eq!(
            plain("\u{1F50A} IRs: \u{2B07}\u{FE0F}  caf\u{e9} \u{2014} 4x12"),
            "IRs: caf\u{e9} \u{2014} 4x12"
        );
    }

    #[test]
    fn a_pack_is_named_by_its_folder() {
        assert_eq!(
            folder_title("Amps/1971 Fender Twin Reverb - dahmanmusic"),
            "1971 Fender Twin Reverb"
        );
        assert_eq!(folder_title("1976 Deluxe w_ Mod"), "1976 Deluxe w/ Mod");
        let n = ["15 Hot Rod - Clean", "15 Hot Rod - Bright"];
        assert_eq!(&n[0][shared(&n)..], "Clean");
        assert_eq!(
            shared(&["Re-301 \u{b7} delay 1", "Re-301 \u{b7} delay 2"]),
            "Re-301 \u{b7} ".len()
        );
        assert_eq!(shared(&["Plexi - hot"]), 0);
        assert_eq!(shared(&["a - b", "c - b"]), 0);
    }

    #[test]
    fn new_units_go_where_they_belong() {
        let b = Board::new(
            ["green", "amp_clean", "cab_2x12", "plate"]
                .iter()
                .map(|i| Block::of(i).unwrap())
                .collect(),
        );
        let at = |k| place_for(&b, k);
        assert_eq!([at(CKind::Pedal), at(CKind::Nam), at(CKind::Ir)], [1, 2, 3]);
        assert_eq!([at(CKind::Space), at(CKind::Studio)], [4, 4]);
        assert_eq!(place_for(&Board::new(vec![]), CKind::Nam), 0);
    }
}
