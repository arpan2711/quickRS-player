//! The list of rigs (P63.5): the songs', ours and yours, found by a word, put on with a click. All your gear at its foot.

use std::collections::HashMap;

use eframe::egui::{Align2, Color32, Mesh, Rect, Sense, Shape, WidgetType, pos2, vec2};
use qrs_audio::board::{Block, Board, Kind, presets};
use qrs_ui::icons::Icon;
use qrs_ui::text;
use qrs_ui::tip::Tip;

use super::look::{self, Type, px};
use super::parts::{self, Key, Mark, St};
use super::{Ask, Cx, Page, Picked, View, Want, bench, earlier, rigs, songs, top};
use crate::pedalfaces;
use crate::room::{ready, stand};
use crate::soundlinks;
use crate::state::AppState;
use crate::textfield::Field;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    Songs,
    #[default]
    Ready,
    Mine,
}

pub const TABS: [(Tab, &str); 3] = [
    (Tab::Songs, "Songs"),
    (Tab::Ready, "Ready-made"),
    (Tab::Mine, "Mine"),
];

/// What a row puts on.
#[derive(Clone, Debug)]
pub enum Pick {
    /// A heading: nothing.
    Head,
    /// The rig on the page, changed and not saved: it's on.
    OnPage,
    Ready(String),
    Mine(Box<rigs::Rig>),
    Earlier(Box<earlier::Earlier>),
    Song(bench::From, Box<rigs::Rig>),
}

#[derive(Clone, Debug)]
pub struct Row {
    pub pick: Pick,
    pub head: String,
    pub line: String,
    pub board: Board,
    /// Its line on as many lines as it takes, and how tall it all is (`List::fit`).
    pub(super) lines: Vec<String>,
    pub(super) h: f32,
}

impl Row {
    pub fn new(pick: Pick, head: impl Into<String>, line: impl Into<String>, board: Board) -> Row {
        Row {
            pick,
            head: head.into(),
            line: line.into(),
            board,
            lines: Vec::new(),
            h: 0.0,
        }
    }

    /// The rig, ready to put on.
    pub fn picked(&self) -> Option<Picked> {
        match &self.pick {
            Pick::Head | Pick::OnPage => None,
            Pick::Ready(n) => Picked::ready(n),
            Pick::Mine(r) => Some(Picked::mine(r)),
            Pick::Earlier(e) => Some(Picked::earlier(e)),
            Pick::Song(from, r) => Some(Picked::song(from.clone(), r)),
        }
    }

    fn from(&self) -> Option<bench::From> {
        match &self.pick {
            Pick::Ready(n) => Some(bench::From::Ready(n.clone())),
            Pick::Mine(r) if r.draft.is_none() => Some(bench::From::Mine(r.name.clone())),
            Pick::Song(f, _) => Some(f.clone()),
            _ => None,
        }
    }

    /// It's the rig on the page.
    pub(super) fn on(&self, page: &Page) -> bool {
        match &self.pick {
            Pick::OnPage => true,
            Pick::Mine(r) if r.draft.is_some() => page.bench.draft.as_deref() == Some(r.name.as_str()),
            Pick::Earlier(_) | Pick::Head => false,
            // (changed and nowhere yet: that has a row of its own over this one)
            Pick::Mine(_) if page.list.own_row => false,
            _ => page.bench.draft.is_none() && self.from().is_some_and(|f| f.same(&page.bench.from)),
        }
    }
}

/// What the rows were made from: made again when any of it changes.
#[derive(Clone, PartialEq)]
struct Made {
    tab: Tab,
    query: String,
    data: (u64, u64, u64),
    page: (bench::From, Option<String>, bool, Board),
    bass: bool,
    wide: (u32, u32, bool),
}

pub struct List {
    pub tab: Tab,
    pub query: String,
    pub field: Field,
    /// What's typed goes in Find.
    pub finding: bool,
    pub rows: Vec<Row>,
    /// The rig on the page has a row that is neither saved nor waiting yet (`Pick::OnPage`).
    own_row: bool,
    made: Option<Made>,
    /// Each tab's own.
    pub(super) scroll: [f32; 3],
    /// Bring the rig on the page into view at the next frame.
    pub(super) to_on: bool,
    /// Where the rows are, and how tall they are in all.
    pub area: Rect,
    tall: f32,
    used: HashMap<String, String>,
    used_at: Option<(u64, u64)>,
}

impl List {
    pub fn new(tab: Tab) -> List {
        List {
            tab,
            query: String::new(),
            field: Field::default(),
            finding: false,
            rows: Vec::new(),
            own_row: false,
            made: None,
            scroll: [0.0; 3],
            to_on: true,
            area: Rect::NOTHING,
            tall: 0.0,
            used: HashMap::new(),
            used_at: None,
        }
    }

    /// The rows are made again (a star, a save).
    pub fn stale(&mut self) {
        self.made = None;
    }

    pub fn go(&mut self, tab: Tab) {
        self.tab = tab;
        self.to_on = true;
    }

    /// Bring the rig on the page into view.
    pub fn find_on(&mut self) {
        self.to_on = true;
    }

    pub fn find(&mut self) {
        self.finding = true;
        self.field = Field::default();
        self.field.select_all(&self.query);
    }

    /// Find is left: its word goes, unless something was picked by it (`keep`).
    pub fn found(&mut self, keep: bool) {
        self.finding = false;
        if !keep {
            self.query.clear();
        }
    }

    pub fn wheel(&mut self, notches: f32) {
        self.scroll[self.tab as usize] -= notches * px(56.0);
    }

    /// The songs that play a rig of yours ("plays in Reptilia (lead)"), "" when none does.
    pub fn used(&mut self, st: &AppState, name: &str) -> String {
        let at = (st.userdata.version, st.version);
        if self.used_at != Some(at) {
            self.used_at = Some(at);
            let titles = soundlinks::titles(&st.userdata, &st.songs);
            self.used = (rigs::saved(&st.userdata).into_iter())
                .map(|r| {
                    let l = soundlinks::used_line(&st.userdata, &r.name, &titles);
                    (r.name.to_lowercase(), top::plays_in(&l))
                })
                .collect();
        }
        self.used.get(&name.to_lowercase()).cloned().unwrap_or_default()
    }

    /// The row `by` away from the rig on the page, as listed.
    pub fn next(&self, page: &Page, by: i32) -> Option<&Row> {
        let of: Vec<&Row> = self
            .rows
            .iter()
            .filter(|r| !matches!(r.pick, Pick::Head))
            .collect();
        if of.is_empty() {
            return None;
        }
        let at = match of.iter().position(|r| r.on(page)) {
            Some(i) => (i as i32 + by).rem_euclid(of.len() as i32),
            None if by > 0 => 0,
            None => of.len() as i32 - 1,
        };
        of.get(at as usize).copied()
    }
}

/// The rows of the tab that's shown, made again when something they say changed.
fn build(page: &mut Page, cx: &mut Cx, w: f32) {
    if page.list.tab == Tab::Songs {
        return; // (`songs` has its own: there are thousands)
    }
    let bass = cx.st.instrument().is_bass();
    let changed = page.changed(cx.room, cx.st);
    let tab = page.list.tab;
    let now = if tab == Tab::Mine {
        cx.room.rack.board_now(cx.st)
    } else {
        Board::default()
    };
    let made = Made {
        tab,
        query: page.list.query.trim().to_lowercase(),
        data: (cx.st.userdata.version, cx.st.version, crate::gearindex::version()),
        page: (page.bench.from.clone(), page.bench.draft.clone(), changed, now),
        bass,
        wide: (w.to_bits(), px(100.0).to_bits(), cx.narrow),
    };
    if page.list.made.as_ref() == Some(&made) {
        return;
    }
    let words: Vec<&str> = made.query.split_whitespace().collect();
    let hit = |hay: &str| {
        let hay = hay.to_lowercase();
        words.iter().all(|w| hay.contains(w))
    };
    let mut rows = match tab {
        Tab::Songs => Vec::new(),
        Tab::Ready => {
            // (a bass player's own come first: `ready` words them all)
            let mut all: Vec<(&str, Board)> = presets();
            all.sort_by_key(|(n, b)| {
                (soundlinks::is_bass(b, &[]) || n.to_lowercase().contains("bass")) != bass
            });
            all.into_iter()
                .map(|(n, b)| {
                    let line = ready::words(n).map_or(String::new(), |w| w.0.to_string());
                    Row::new(Pick::Ready(n.to_string()), n, line, b)
                })
                .filter(|r| {
                    let more = ready::also(&r.head);
                    hit(&format!(
                        "{} {} {more} {}",
                        r.head,
                        r.line,
                        rigs::found_by(&r.board)
                    ))
                })
                .collect()
        }
        Tab::Mine => mine(page, cx, &made, &hit),
    };
    // (the starred first, in their order)
    let star = |r: &Row| r.from().is_some_and(|f| bench::starred(&cx.st.userdata, &f));
    let end = rows
        .iter()
        .position(|r| matches!(r.pick, Pick::Head))
        .unwrap_or(rows.len());
    rows[..end].sort_by_key(|r| !(star(r) || matches!(r.pick, Pick::OnPage)));
    let small = Type::Small.style(look::CAPTION);
    let k = look::text_room().max(1.0);
    for r in &mut rows {
        let thumbs = if cx.narrow || r.board.blocks.is_empty() {
            0.0
        } else {
            px(36.0)
        };
        r.lines = text::wrap_max(cx.ctx(), &r.line, small, w - px(48.0), 2);
        r.h = match r.pick {
            Pick::Head => px(34.0) * k,
            _ => px(31.0 + 16.0 * r.lines.len() as f32) * k + thumbs + px(7.0),
        };
    }
    page.list.own_row = rows.iter().any(|r| matches!(r.pick, Pick::OnPage));
    page.list.rows = rows;
    page.list.made = Some(made);
}

/// Yours: the one on the page if it's changed and nowhere yet, what you saved and what waits unsaved, newest first; what
/// sounded earlier under them.
fn mine(page: &mut Page, cx: &mut Cx, made: &Made, hit: &dyn Fn(&str) -> bool) -> Vec<Row> {
    let (from, draft, changed, now) = &made.page;
    let mut all = bench::list(&cx.st.userdata);
    let mut out = Vec::new();
    let there = draft.as_ref().is_some_and(|d| all.iter().any(|r| r.name == *d));
    if *changed && !there && !now.blocks.is_empty() {
        out.push(Row::new(
            Pick::OnPage,
            page.bench.name.clone(),
            "changed, not saved",
            now.clone(),
        ));
    }
    let _ = from;
    let t = soundlinks::now_secs();
    all.sort_by(|a, b| b.saved.total_cmp(&a.saved));
    for r in &all {
        let line = match &r.draft {
            Some(_) => "changed, not saved".to_string(),
            None => match page.list.used(cx.st, &r.name) {
                l if l.is_empty() => format!("saved {}", ago(t - r.saved)),
                l => l,
            },
        };
        let head = r.draft.as_ref().map_or(r.name.clone(), |d| d.name.clone());
        let mut b = rigs::scene_of(r, 0);
        if draft.as_deref() == Some(r.name.as_str()) {
            // (the one on the page, as it is now)
            b = now.clone();
        }
        if hit(&format!("{head} {} {}", r.tags.join(" "), rigs::found_by(&b))) {
            out.push(Row::new(Pick::Mine(Box::new(r.clone())), head, line, b));
        }
    }
    let old = earlier::rows(earlier::kept(&cx.st.userdata, t), &all, now);
    let old: Vec<Row> = (old.into_iter())
        .filter(|e| hit(&e.label))
        .map(|e| {
            let (b, line) = (e.rig.board.clone(), ago(t - e.at));
            Row::new(Pick::Earlier(Box::new(e.clone())), e.label, line, b)
        })
        .collect();
    if !old.is_empty() {
        out.push(Row::new(Pick::Head, "Earlier", "", Board::default()));
        out.extend(old);
    }
    out
}

/// How long ago, in words.
fn ago(secs: f64) -> String {
    let m = (secs / 60.0).max(0.0) as u32;
    let many = |n: u32, w: &str| {
        if n == 1 {
            format!("{n} {w} ago")
        } else {
            format!("{n} {w}s ago")
        }
    };
    match m {
        0 => "just now".into(),
        1..60 => many(m, "minute"),
        60..1440 => many(m / 60, "hour"),
        _ => many(m / 1440, "day"),
    }
}

/// The list in its panel.
pub(super) fn draw(page: &mut Page, cx: &mut Cx, r: Rect) -> Option<Ask> {
    let mut ask = None;
    let ctx = cx.ctx().clone();
    parts::panel(&cx.p, r);
    let k = look::text_room().max(1.0);
    let r = r.shrink(cx.n(10.0, 14.0));
    let h = parts::key_h();
    text::draw(
        &cx.p,
        "Rigs",
        pos2(r.min.x, r.min.y + 0.5 * h),
        Align2::LEFT_CENTER,
        Type::Head.style(look::TEXT),
        None,
    );
    let w = parts::key_w(&ctx, "New", Mark::Icon(Icon::Plus));
    let nr = Rect::from_min_size(pos2(r.max.x - w, r.min.y), vec2(w, h));
    let resp = page.key(
        cx,
        nr,
        "list-new",
        "New",
        Mark::Icon(Icon::Plus),
        Key::Main,
        None,
        "New rig, with nothing in it",
    );
    cx.tip(&resp, false, || {
        Tip::new("Build one of your own, a piece at a time")
    });
    if resp.clicked() {
        ask = Some(Ask::PutOn(Box::new(Picked::empty())));
    }
    // the tabs
    let mut y = r.min.y + h + px(10.0);
    let tr = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), px(32.0) * k));
    let words = TABS.map(|t| t.1);
    let mut sts = [St::default(); 3];
    for (i, b) in parts::tab_rects(&ctx, tr, &words).into_iter().enumerate() {
        let on = page.list.tab == TABS[i].0;
        let resp = page.control(
            cx.ui,
            b,
            ("list-tab", i),
            words[i],
            Sense::click(),
            (WidgetType::RadioButton, Some(on)),
        );
        sts[i] = St::of(&resp);
        if resp.clicked() {
            ask = Some(Ask::Tab(TABS[i].0));
        }
    }
    parts::tabs(&cx.p, tr, &words, page.list.tab as usize, |i| sts[i]);
    y = tr.max.y + px(9.0);
    // Find
    let f = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), px(36.0) * k));
    let resp = page.control(
        cx.ui,
        f,
        "list-find",
        "Find a rig",
        Sense::click(),
        (WidgetType::TextEdit, None),
    );
    // (while it's typed in, its first find is right under it)
    if !page.list.finding && page.list.query.is_empty() {
        cx.tip(&resp, false, || {
            Tip::new("By its name, its gear or how it sounds").keys("Ctrl F")
        });
    }
    if resp.hovered() {
        ctx.set_cursor_icon(eframe::egui::CursorIcon::Text);
    }
    if resp.clicked() {
        ask = Some(Ask::Find);
    }
    let finding = page.list.finding;
    let empty = page.list.query.is_empty();
    let st = St {
        focus: finding || resp.has_focus(),
        ..St::of(&resp)
    };
    let at = parts::field(
        &cx.p,
        f,
        Some(Icon::Search),
        (empty && !finding).then_some("Find a rig"),
        st,
    );
    if !empty || finding {
        let style = Type::Key.style(look::TEXT);
        let mut room = at.width();
        if !empty {
            let c = Rect::from_center_size(pos2(f.max.x - px(16.0), f.center().y), vec2(px(26.0), px(26.0)));
            let resp = page.control(
                cx.ui,
                c,
                "list-find-clear",
                "Clear what's typed",
                Sense::click(),
                (WidgetType::Button, None),
            );
            let ink = if resp.hovered() { look::TEXT } else { look::CAPTION };
            qrs_ui::icons::icon(&cx.p, Icon::X, c.center(), px(10.0), ink);
            if resp.clicked() {
                page.list.query.clear();
            }
            room -= px(24.0);
        }
        if finding {
            page.list.field.paint(
                &cx.p,
                &page.list.query,
                style,
                at.min.x,
                at.center().y,
                15.0 * k,
                room,
            );
        }
        text::draw(
            &cx.p,
            &page.list.query,
            pos2(at.min.x, at.center().y),
            Align2::LEFT_CENTER,
            style,
            Some(room),
        );
    }
    y = f.max.y + px(9.0);
    // the gear, at the foot
    let g = Rect::from_min_max(pos2(r.min.x, r.max.y - px(39.0) * k), r.max);
    let open = matches!(page.view, View::Gear(_));
    let resp = page.key(
        cx,
        g,
        "list-gear",
        "All your gear",
        Mark::None,
        Key::Main,
        open.then_some(true),
        "",
    );
    cx.tip(&resp, true, || {
        Tip::new("Every amp, pedal, cab and effect you can put in a rig").keys("C")
    });
    if resp.clicked() {
        ask = Some(Ask::View(if open { View::Rig } else { View::Gear(Want::Look) }));
    }
    let area = Rect::from_min_max(pos2(r.min.x, y), pos2(r.max.x, g.min.y - px(8.0)));
    build(page, cx, area.width());
    ask.or(match page.list.tab {
        Tab::Songs => songs::draw(page, cx, area),
        _ => rows(page, cx, area),
    })
}

/// What an empty list says.
fn nothing(page: &Page) -> String {
    let q = page.list.query.trim();
    if !q.is_empty() {
        return format!("Nothing here with \u{201c}{q}\u{201d}");
    }
    match page.list.tab {
        Tab::Songs | Tab::Ready => "",
        Tab::Mine => "Nothing here yet. Change any rig and press Save, or build one with New.",
    }
    .into()
}

/// The tab's rows in `r`, scrolled; a click on one puts it on.
pub(super) fn rows(page: &mut Page, cx: &mut Cx, r: Rect) -> Option<Ask> {
    let gap = px(1.0);
    page.list.area = r;
    page.list.tall = page.list.rows.iter().map(|x| x.h + gap).sum();
    let t = page.list.tab as usize;
    let rows = std::mem::take(&mut page.list.rows);
    if std::mem::take(&mut page.list.to_on) {
        let mut y = 0.0;
        for x in &rows {
            if x.on(page) {
                let s = page.list.scroll[t];
                if y < s || y + x.h > s + r.height() {
                    page.list.scroll[t] = y - 0.35 * r.height();
                }
                break;
            }
            y += x.h + gap;
        }
    }
    let most = (page.list.tall - r.height() + px(10.0)).max(0.0);
    let scroll = page.list.scroll[t].clamp(0.0, most);
    page.list.scroll[t] = scroll;
    if rows.is_empty() {
        let st = Type::Small.style(look::CAPTION);
        let mut y = r.min.y + px(10.0);
        for l in text::wrap(cx.ctx(), &nothing(page), st, r.width() - px(22.0)) {
            text::draw(&cx.p, &l, pos2(r.min.x + px(11.0), y), Align2::LEFT_TOP, st, None);
            y += px(17.0) * look::text_room().max(1.0);
        }
    }
    crate::layoutcheck::scroll_view(cx.ctx(), r);
    let page_p = cx.p.clone();
    cx.p = page_p.with_clip_rect(r);
    let mut ask = None;
    let mut y = r.min.y - scroll;
    for (i, x) in rows.iter().enumerate() {
        let c = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), x.h));
        y += x.h + gap;
        if c.max.y < r.min.y || c.min.y > r.max.y {
            continue;
        }
        if let Some(a) = row(page, cx, i, x, c, r) {
            ask = Some(a);
        }
    }
    cx.p = page_p;
    edges(cx, r, scroll, most);
    page.list.rows = rows;
    ask
}

/// There's more: the edge it goes under is soft.
pub(super) fn edges(cx: &Cx, r: Rect, scroll: f32, most: f32) {
    let soft = |a: f32, b: f32| {
        let mut m = Mesh::default();
        m.colored_vertex(pos2(r.min.x, a), look::PANEL);
        m.colored_vertex(pos2(r.max.x, a), look::PANEL);
        m.colored_vertex(pos2(r.min.x, b), Color32::TRANSPARENT);
        m.colored_vertex(pos2(r.max.x, b), Color32::TRANSPARENT);
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 2, 3);
        cx.p.add(Shape::mesh(m));
    };
    if scroll < most - 1.0 {
        soft(r.max.y, r.max.y - px(26.0));
    }
    if scroll > 1.0 {
        soft(r.min.y, r.min.y + px(18.0));
    }
}

pub(super) fn row(page: &mut Page, cx: &mut Cx, i: usize, x: &Row, c: Rect, clip: Rect) -> Option<Ask> {
    let k = look::text_room().max(1.0);
    if matches!(x.pick, Pick::Head) {
        parts::caps(
            &cx.p,
            &x.head.to_uppercase(),
            pos2(c.min.x + px(11.0), c.max.y - px(6.0)),
            Align2::LEFT_BOTTOM,
        );
        return None;
    }
    let mut ask = None;
    let on = x.on(page);
    let hit = c.intersect(clip);
    let said = if x.line.is_empty() {
        x.head.clone()
    } else {
        format!("{}: {}", x.head, x.line)
    };
    let resp = page.control(
        cx.ui,
        hit,
        ("list-row", i),
        &said,
        Sense::click(),
        (WidgetType::RadioButton, Some(on)),
    );
    parts::row(&cx.p, c, St::of(&resp).on(on));
    let left = c.min.x + px(11.0);
    text::draw(
        &cx.p,
        &x.head,
        pos2(left, c.min.y + px(9.0)),
        Align2::LEFT_TOP,
        Type::Name.style(look::TEXT),
        Some(c.width() - px(44.0)),
    );
    for (j, l) in x.lines.iter().enumerate() {
        let at = pos2(left, c.min.y + px(9.0) + px(19.0 + 16.0 * j as f32) * k);
        text::draw(
            &cx.p,
            l,
            at,
            Align2::LEFT_TOP,
            Type::Small.style(look::CAPTION),
            None,
        );
    }
    if !cx.narrow {
        thumbs(cx, &x.board, pos2(left, c.max.y - px(10.0)), c.max.x - px(8.0));
    }
    // (its star over it: a click on that is the star's)
    if let Some(from) = x.from() {
        ask = top::star_key(page, cx, pos2(c.max.x - px(17.0), c.min.y + px(24.0)), &from, i);
    }
    if resp.clicked() && ask.is_none() {
        page.list.found(true);
        ask = match x.picked() {
            Some(p) if !on => Some(Ask::PutOn(Box::new(p))),
            _ => Some(Ask::View(View::Rig)),
        };
    }
    ask
}

/// The rig's gear, small, standing on `at` from its left.
fn thumbs(cx: &Cx, b: &Board, at: eframe::egui::Pos2, right: f32) {
    let mut x = at.x;
    for b in b.blocks.iter().filter(|x| x.on) {
        let m = thumb(b);
        let r = Rect::from_min_size(pos2(x, at.y - m.y), m);
        if r.max.x > right {
            break;
        }
        stand::thumb(&cx.p, r, b);
        x += m.x + px(8.0);
    }
}

fn thumb(b: &Block) -> eframe::egui::Vec2 {
    let sz = pedalfaces::board_size(b);
    let tall = match b.def().kind {
        Kind::Cab => 27.0,
        _ if sz.x > sz.y * 1.4 => 17.0,
        _ => 18.0,
    };
    px(tall) / sz.y.max(1.0) * sz
}
