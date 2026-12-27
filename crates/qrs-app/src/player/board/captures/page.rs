//! The captures in the amp room's gear (P62.22, D1119; P63.6): every NAM capture and cab IR you have. Tabs by what they
//! are, a search, one row for each pack with its settings beside the list; the room says what a pick does. After Sam
//! Charchian's capture browser (public PR #33), on this library as it is: no photos and no folder of your own yet.
//!
//! Somebody who has none is there for the first time: it doesn't call them captures.

use std::time::Duration;

use eframe::egui;
use egui::{
    Align2, CursorIcon, Event, Key, Painter, Rect, Response, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use qrs_ui::icons::Icon;
use qrs_ui::text::{self, Style};
use qrs_ui::tip::Tip;

use super::super::Rack;
use super::{heard_asset, kind_of};
use crate::captures::{self, Item, Kind as CKind, tone3000};
use crate::room::look::{self, Type, px};
use crate::room::parts::{self, Key as Look, Mark, St};
use crate::state::AppState;
use crate::textfield::{Edit, Field};

/// The tabs.
const TABS: [CKind; 3] = [CKind::Nam, CKind::Pedal, CKind::Ir];
/// What the page is called for somebody who has none yet.
pub(crate) const MORE: &str = "More amps and pedals";
/// The most a search holds, and TONE3000's key.
const QUERY_MAX: usize = 60;
const KEY_MAX: usize = 200;

/// A tab's name.
fn shelf(k: CKind) -> &'static str {
    match k {
        CKind::Nam => "Amps",
        CKind::Pedal => "Pedals",
        CKind::Ir => "Cab IRs",
    }
}

/// Its captures, in a sentence.
fn many(k: CKind) -> &'static str {
    match k {
        CKind::Nam => "amps",
        CKind::Pedal => "pedals",
        CKind::Ir => "cab IRs",
    }
}

/// A row: a pack (one TONE3000 tone) with its settings, or a capture by itself.
#[derive(Clone, Debug, PartialEq)]
struct Pack {
    title: String,
    sub: String,
    ids: Vec<u32>,
}

/// What the rows were made from: the tab, the search, how many captures there are and the sum of their ids.
type Made = (CKind, String, usize, u64);

/// The captures' side of the gear: the tab, the unit it chooses for, a TONE3000 pick under way.
pub struct Dialog {
    pub kind: CKind,
    pub for_uid: Option<u32>,
    query: String,
    field: Field,
    /// The capture picked (its row is lit, its words are beside the list).
    sel: Option<u32>,
    packs: Vec<Pack>,
    /// What the cab paired with the unit plays (a cab IR beside another).
    mate: Option<u32>,
    counts: [usize; 3],
    made: Option<Made>,
    /// Where the list and the words beside it are, how tall their contents, how far scrolled: for the wheel.
    list: Rect,
    list_h: f32,
    row_h: f32,
    scroll: f32,
    side: Rect,
    side_h: f32,
    side_scroll: f32,
    /// Bring the picked row into view (the page just opened, or the arrows moved to it).
    follow: bool,
    /// The download started here (`crate::downloads`; it carries on if the page closes).
    pick: Option<u64>,
    note: Option<String>,
    /// Files asked to be deleted (a second click does it).
    deleting: Vec<u32>,
    /// The publishable key being typed (no key yet), and whether its box has the keyboard.
    key: String,
    key_field: Field,
    in_key: bool,
    /// Letters are the search's only once it has been clicked.
    pub finding: bool,
    /// One of its controls has the keyboard.
    pub focused: bool,
    /// Its controls this frame: a box and a name each (the tests' eyes).
    #[cfg(test)]
    pub controls: Vec<(Rect, String)>,
}

/// The room has its own keys for the picked one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Room {
    /// How tall its keys are.
    pub keys: f32,
    /// The capture in the place that's being changed.
    pub playing: Option<u32>,
}

impl Dialog {
    pub fn new(kind: CKind, for_uid: Option<u32>) -> Dialog {
        Dialog {
            kind,
            for_uid,
            query: String::new(),
            field: Field::default(),
            sel: None,
            packs: Vec::new(),
            mate: None,
            counts: [0; 3],
            made: None,
            list: Rect::NOTHING,
            list_h: 0.0,
            row_h: px(50.0),
            scroll: 0.0,
            side: Rect::NOTHING,
            side_h: 0.0,
            side_scroll: 0.0,
            follow: true,
            pick: None,
            note: None,
            deleting: Vec::new(),
            key: String::new(),
            key_field: Field::default(),
            in_key: false,
            finding: false,
            focused: false,
            #[cfg(test)]
            controls: Vec::new(),
        }
    }

    /// Opened on the capture that plays, or on one by its name.
    pub fn at(mut self, sel: Option<u32>, query: &str) -> Dialog {
        (self.sel, self.query) = (sel, query.to_string());
        self
    }

    /// The picked one.
    pub fn picked(&self) -> Option<u32> {
        self.sel
    }

    /// One of its boxes is being typed in.
    pub fn typing(&self) -> bool {
        self.finding || self.in_key
    }

    /// There's none of any kind: the page is for getting the first.
    fn first_time(&self) -> bool {
        self.counts == [0; 3]
    }

    /// A control: its box, its name for a screen reader, and Tab stops at it.
    fn control(
        &mut self,
        ui: &Ui,
        r: Rect,
        id: impl egui::AsId,
        name: &str,
        kind: WidgetType,
        on: Option<bool>,
    ) -> Response {
        let resp = ui.interact(r, egui::Id::new(id), Sense::click() | Sense::FOCUSABLE);
        resp.widget_info(|| match on {
            Some(on) => WidgetInfo::selected(kind, true, on, name),
            None => WidgetInfo::labeled(kind, true, name),
        });
        self.focused |= resp.has_focus();
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        #[cfg(test)]
        self.controls.push((r, name.to_string()));
        resp
    }

    /// A new frame of it.
    fn begin(&mut self) {
        self.focused = false;
        #[cfg(test)]
        self.controls.clear();
    }

    /// Quiet words that do something, their foot at `at`.
    fn link(&mut self, ui: &Ui, at: egui::Pos2, id: &'static str, words: &str) -> Response {
        let ctx = ui.ctx();
        let st = Type::Small.style(look::CAPTION);
        let size = vec2(text::width(ctx, words, st), text::line_height(ctx, st));
        let r = Rect::from_min_size(pos2(at.x, at.y - size.y), size);
        let resp = self.control(
            ui,
            r.expand2(vec2(px(4.0), px(3.0))),
            id,
            words,
            WidgetType::Link,
            None,
        );
        let ink = if resp.hovered() { look::TEXT } else { look::CAPTION };
        text::draw(
            ui.painter(),
            words,
            r.min,
            Align2::LEFT_TOP,
            Style { color: ink, ..st },
            None,
        );
        if resp.has_focus() {
            parts::focus(ui.painter(), r);
        }
        resp
    }

    /// The search.
    fn find_box(&mut self, ui: &Ui, r: Rect) {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let hint = format!("Find one of your {}", many(self.kind));
        let resp = self.control(ui, r, "captures-find", &hint, WidgetType::TextEdit, None);
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::Text);
        }
        if resp.clicked() {
            self.finding = true;
            self.field.select_all(&self.query);
        } else if ctx.input(|i| i.pointer.any_pressed()) && !resp.contains_pointer() {
            self.finding = false;
        }
        let empty = self.query.is_empty();
        let st = St {
            focus: self.finding || resp.has_focus(),
            ..St::of(&resp)
        };
        let mut at = parts::field(
            &p,
            r,
            Some(Icon::Search),
            (empty && !self.finding).then_some(hint.as_str()),
            st,
        );
        let style = Type::Key.style(look::TEXT);
        if !empty {
            let c = Rect::from_center_size(pos2(r.max.x - px(16.0), r.center().y), vec2(px(26.0), px(26.0)));
            let resp = self.control(
                ui,
                c,
                "captures-find-clear",
                "Clear what's typed",
                WidgetType::Button,
                None,
            );
            let ink = if resp.hovered() { look::TEXT } else { look::CAPTION };
            qrs_ui::icons::icon(&p, Icon::X, c.center(), px(10.0), ink);
            if resp.clicked() {
                self.clear();
            }
            at.max.x -= px(24.0);
        }
        if self.finding {
            self.field
                .paint(&p, &self.query, style, at.min.x, at.center().y, 15.0, at.width());
        }
        text::draw(
            &p,
            &self.query,
            pos2(at.min.x, at.center().y),
            Align2::LEFT_CENTER,
            style,
            Some(at.width()),
        );
    }

    /// A key of the room's look.
    fn key(&mut self, ui: &Ui, r: Rect, id: &'static str, words: &str, look: Look, off: bool) -> Response {
        let resp = self.control(ui, r, id, words, WidgetType::Button, None);
        crate::layoutcheck::control(ui.ctx(), ui.layer_id(), r, words);
        let st = St { off, ..St::of(&resp) };
        parts::key(ui.painter(), r, words, Mark::None, look, st);
        resp
    }

    /// Another tab (what it chose for is another kind's).
    fn show(&mut self, kind: CKind) {
        self.kind = kind;
        self.for_uid = None;
        self.sel = None;
        self.note = None;
        self.scroll = 0.0;
        self.pick_row();
    }

    /// A row was picked: its words from their top, nothing half asked.
    fn pick_row(&mut self) {
        self.side_scroll = 0.0;
        self.deleting.clear();
    }

    /// The rows, made again when the library, the tab or the search changed; something is always picked: what's
    /// playing, else the first.
    fn make(&mut self, playing: Option<u32>) {
        captures::with(|l| {
            let sum = l.items.iter().map(|i| i.id as u64).sum();
            let now: Made = (self.kind, self.query.clone(), l.items.len(), sum);
            if self.made.as_ref() == Some(&now) {
                return;
            }
            // (as many as there are rows: "Amps 8" stood over four)
            self.counts = TABS.map(|k| packs(l.of(k), "").len());
            self.packs = packs(l.of(self.kind), &self.query);
            self.made = Some(now);
        });
        let has = |id: u32| self.packs.iter().any(|g| g.ids.contains(&id));
        if !self.sel.is_some_and(has) {
            self.sel = playing
                .filter(|p| has(*p))
                .or(self.packs.first().map(|g| g.ids[0]));
            self.pick_row();
        }
    }

    fn row(&self) -> Option<usize> {
        self.packs
            .iter()
            .position(|g| self.sel.is_some_and(|s| g.ids.contains(&s)))
    }

    /// The arrows: `by` rows on.
    fn step(&mut self, by: isize) {
        let at = self.row().unwrap_or(0) as isize;
        let to = (at + by).clamp(0, self.packs.len().saturating_sub(1) as isize) as usize;
        if let Some(g) = self.packs.get(to).filter(|_| to as isize != at) {
            self.sel = Some(g.ids[0]);
            self.pick_row();
        }
        self.follow = true;
    }

    /// A key for the search, the key's box, the list or the delete question (`room_event` says which are).
    fn event(&mut self, ctx: &egui::Context, ev: &Event) {
        if self.in_key {
            let done = self.key_field.event(ctx, &mut self.key, ev, KEY_MAX);
            if done.is_none()
                && matches!(
                    ev,
                    Event::Key {
                        key: Key::Escape | Key::Enter,
                        pressed: true,
                        ..
                    }
                )
            {
                self.in_key = false;
            }
            return;
        }
        // (a control has the keyboard: these are its own, or go to the next one)
        if self.focused
            && let Event::Key {
                key: Key::Enter | Key::Space | Key::ArrowUp | Key::ArrowDown | Key::Escape,
                ..
            } = ev
        {
            return;
        }
        match ev {
            Event::Key {
                key, pressed: true, ..
            } if matches!(key, Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown) => {
                let page = (self.list.height() / self.row_h).floor().max(1.0) as isize;
                self.step(match key {
                    Key::ArrowUp => -1,
                    Key::ArrowDown => 1,
                    Key::PageUp => -page,
                    _ => page,
                });
            }
            Event::Key {
                key: Key::Escape,
                pressed: true,
                ..
            } => self.deleting.clear(),
            _ => {
                if self.field.event(ctx, &mut self.query, ev, QUERY_MAX) == Some(Edit::Changed) {
                    self.searched();
                }
            }
        }
    }

    /// Its keys: whether it took the event. The arrows and Enter are the picked one's,
    /// letters only the search's or the key's box's.
    pub(crate) fn room_event(&mut self, ctx: &egui::Context, ev: &Event) -> bool {
        let Event::Key {
            key, pressed: true, ..
        } = ev
        else {
            let typing = self.finding || self.in_key;
            if typing && !matches!(ev, Event::MouseWheel { .. }) {
                self.event(ctx, ev);
            }
            return typing;
        };
        match key {
            Key::Escape if self.deleting.is_empty() && !self.in_key => {
                let was = self.finding || !self.query.is_empty();
                self.finding = false;
                if was {
                    self.clear();
                }
                was
            }
            // (what's found stays; the next Enter is the picked one's)
            Key::Enter if self.finding => {
                self.finding = false;
                true
            }
            Key::Enter if self.deleting.is_empty() && !self.in_key => false,
            Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown | Key::Escape => {
                self.event(ctx, ev);
                true
            }
            _ if self.finding || self.in_key => {
                self.event(ctx, ev);
                true
            }
            _ => false,
        }
    }

    pub(crate) fn wheel(&mut self, at: egui::Pos2, notches: f32) {
        let by = notches * px(60.0);
        if self.side.contains(at) {
            self.side_scroll -= by;
        } else if self.list.contains(at) {
            self.scroll -= by;
        }
    }

    fn clear(&mut self) {
        self.query.clear();
        self.field.end();
        self.searched();
    }

    /// The search changed: the list from its top, or at what's picked once it's whole again.
    fn searched(&mut self) {
        self.scroll = 0.0;
        self.deleting.clear();
        self.follow = self.query.is_empty();
    }

    /// A capture just came in (a file, TONE3000): its tab and its row. It waits to be picked.
    fn came(&mut self, it: &Item) {
        if it.kind != self.kind {
            let note = self.note.take();
            self.show(it.kind);
            self.note = note;
        }
        self.query.clear();
        self.field.end();
        self.sel = Some(it.id);
        self.pick_row();
        self.follow = true;
    }
}

/// The words a capture is found by.
fn words_of(i: &Item) -> String {
    let skin = i
        .skin
        .as_deref()
        .and_then(qrs_audio::board::catalog::find)
        .map(|m| qrs_audio::board::MODELS[m].shown_name());
    [
        Some(i.name.as_str()),
        i.gear.as_deref(),
        i.creator.as_deref(),
        skin.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
    .to_lowercase()
}

/// A name to sort by: numbers in order ("2" before "10"), case aside.
fn natural(s: &str) -> String {
    let (mut out, mut num) = (String::new(), String::new());
    for c in s.to_lowercase().chars().chain([' ']) {
        if c.is_ascii_digit() {
            num.push(c);
            continue;
        }
        if !num.is_empty() {
            out.push_str(&format!("{num:0>8}"));
            num.clear();
        }
        out.push(c);
    }
    out
}

/// How much of the front of a pack's names is the same, up to a separator: its title (its settings go without it).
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

/// The rows of a tab: a TONE3000 tone's files together, the rest by themselves, by name; every word of the search in
/// each capture shown.
fn packs<'a>(items: impl Iterator<Item = &'a Item>, query: &str) -> Vec<Pack> {
    let q = query.to_lowercase();
    let q: Vec<&str> = q.split_whitespace().collect();
    let mut items: Vec<&Item> = items
        .filter(|i| {
            q.is_empty() || {
                let w = words_of(i);
                q.iter().all(|x| w.contains(x))
            }
        })
        .collect();
    items.sort_by_cached_key(|i| natural(&i.name));
    let mut of: Vec<(Option<u64>, Vec<&Item>)> = Vec::new();
    let mut at: std::collections::HashMap<u64, usize> = Default::default();
    for i in items {
        match i.tone_id.and_then(|t| at.get(&t).copied()) {
            Some(k) => of[k].1.push(i),
            None => {
                if let Some(t) = i.tone_id {
                    at.insert(t, of.len());
                }
                of.push((i.tone_id, vec![i]));
            }
        }
    }
    let mut out: Vec<Pack> = of
        .into_iter()
        .map(|(_, v)| {
            let names: Vec<&str> = v.iter().map(|i| i.name.as_str()).collect();
            let cut = shared(&names);
            Pack {
                title: match cut {
                    0 => names[0].to_string(),
                    n => names[0][..n]
                        .trim_end_matches([' ', '-', '\u{b7}', '|'])
                        .to_string(),
                },
                sub: if v.len() == 1 {
                    v[0].detail()
                } else {
                    let n = count(v[0].kind, v.len());
                    match &v[0].creator {
                        Some(c) => format!("{n} \u{b7} by {c}"),
                        None => n,
                    }
                },
                ids: v.iter().map(|i| i.id).collect(),
            }
        })
        .collect();
    out.sort_by_cached_key(|g| natural(&g.title));
    out
}

/// What's known of a capture, a line each.
fn facts(i: &Item) -> Vec<String> {
    let mut v = Vec::new();
    v.extend(i.creator.as_ref().map(|c| format!("By {c}")));
    v.extend(
        i.gear
            .as_ref()
            .filter(|g| !i.name.to_lowercase().contains(&g.to_lowercase()))
            .cloned(),
    );
    if i.kind == CKind::Nam {
        v.extend(i.cab.map(|c| {
            if c {
                "Its cab is in it: it plays without one"
            } else {
                "The amp alone: it plays through a cab"
            }
            .to_string()
        }));
    }
    if i.kind != CKind::Ir {
        v.extend(i.drives().map(|g| format!("Gain about {g:.0} of 10")));
    }
    v.push(if i.source == "tone3000" {
        match &i.licence {
            Some(l) => format!("From TONE3000 \u{b7} {}", captures::licence_name(l)),
            None => "From TONE3000".into(),
        }
    } else {
        "Added from your files".into()
    });
    v
}

/// `facts` of a capture by its id.
pub(crate) fn facts_of(asset: u32) -> Vec<String> {
    captures::with(|l| l.get(asset).map(facts)).unwrap_or_default()
}

/// The rigs of yours that play one of these captures.
fn using(st: &AppState, ids: &[u32]) -> Vec<String> {
    let has = |b: &qrs_audio::board::Board| {
        b.blocks
            .iter()
            .any(|x| x.def().file && ids.contains(&heard_asset(x)))
    };
    (crate::room::rigs::saved(&st.userdata).into_iter())
        .filter(|r| r.draft.is_none() && has(&crate::soundlinks::shown(r)))
        .map(|r| r.name)
        .collect()
}

/// What the delete key's question says.
/// (`rigs`: the names of yours that have it in them.)
fn delete_words(n: usize, name: &str, playing: bool, rigs: &[String]) -> String {
    let them = if n == 1 { "it" } else { "them" };
    let what = if n == 1 {
        format!("Delete \u{201c}{name}\u{201d}?")
    } else {
        format!("Delete these {n} files?")
    };
    let then = if playing {
        format!(
            "This rig is playing {}.",
            if n == 1 { "it" } else { "one of them" }
        )
    } else {
        match rigs {
            [] => format!("None of your rigs has {them} in it."),
            [a] => format!(
                "\u{201c}{a}\u{201d} will play the nearest of ours in {} place.",
                if n == 1 { "its" } else { "their" }
            ),
            [a, b] => {
                format!("\u{201c}{a}\u{201d} and \u{201c}{b}\u{201d} will play the nearest of ours instead.")
            }
            [a, b @ ..] => format!(
                "\u{201c}{a}\u{201d} and {} more of your rigs will play the nearest of ours instead.",
                b.len()
            ),
        }
    };
    format!("{what} {then} quickRS's copy goes for good; a file you added is still in its own folder.")
}

/// A scroll kept inside what there is.
fn held(at: f32, content: f32, view: f32) -> f32 {
    at.clamp(0.0, (content - view).max(0.0))
}

impl Rack {
    /// The captures in `r`. The room is told where its own keys for the picked one go.
    pub(crate) fn captures_in(
        &mut self,
        ui: &Ui,
        st: &mut AppState,
        r: Rect,
        d: &mut Dialog,
        room: Room,
    ) -> Option<Rect> {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let k = look::text_room().max(1.0);
        d.begin();
        let b = self.board_now(st);
        let for_blk = d
            .for_uid
            .and_then(|u| b.index_of(u))
            .map(|i| b.blocks[i])
            .filter(|x| x.def().file && kind_of(x) == d.kind);
        let playing = room.playing;
        d.make(playing);
        d.mate = for_blk.and_then(|x| super::pair_of(&b, x.uid)).map(|x| x.asset);
        let first = d.first_time();
        let gap = px(14.0);
        let side_w = if first {
            0.0
        } else {
            (r.width() * 0.36).clamp(px(230.0), px(360.0))
        };
        let left = r.width() - side_w - if first { 0.0 } else { gap };

        // -- what they are, and the search
        let h = parts::key_h();
        let labels: Vec<String> = TABS
            .iter()
            .zip(d.counts)
            .map(|(k, n)| {
                if first {
                    shelf(*k).to_string()
                } else {
                    format!("{} {n}", shelf(*k))
                }
            })
            .collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let ks = Type::Key.style(look::TEXT);
        let tw = labels
            .iter()
            .map(|w| text::width(&ctx, w, ks) + px(24.0))
            .sum::<f32>()
            .min(left);
        let tr = Rect::from_min_size(r.min, vec2(tw, h));
        let on = TABS.iter().position(|k| *k == d.kind).unwrap_or(0);
        let mut sts = [St::default(); 3];
        for (i, tab) in parts::tab_rects(&ctx, tr, &labels).into_iter().enumerate() {
            let resp = d.control(
                ui,
                tab,
                ("captures-tab", i),
                labels[i],
                WidgetType::RadioButton,
                Some(on == i),
            );
            sts[i] = St::of(&resp);
            if resp.clicked() && on != i {
                d.show(TABS[i]);
                d.make(None);
            }
        }
        parts::tabs(&p, tr, &labels, on, |i| sts[i]);
        let find = Rect::from_min_max(pos2(tr.max.x + px(8.0), r.min.y), pos2(r.min.x + left, tr.max.y));
        if !first {
            d.find_box(ui, find);
        }

        // -- the list, and the picked one beside it
        let foot_h = if tone3000::client_id(&st.config).is_none() {
            px(104.0)
        } else {
            px(66.0)
        } * k;
        let body = Rect::from_min_max(
            pos2(r.min.x, tr.max.y + px(10.0)),
            pos2(r.max.x, r.max.y - foot_h),
        );
        d.list = Rect::from_min_max(body.min, pos2(r.min.x + left, body.max.y));
        if let Some(id) = self.captures_list(ui, &p, d, playing) {
            d.sel = Some(id);
            d.pick_row();
        }
        let mut keys = None;
        if !first {
            let side = Rect::from_min_max(pos2(d.list.max.x + gap, r.min.y), body.max);
            keys = self.captures_side(ui, &p, st, side, d, room);
        }
        let foot = Rect::from_min_max(pos2(r.min.x, body.max.y + px(10.0)), r.max);
        self.captures_foot(ui, &p, st, foot, d);
        keys
    }

    /// The rows. Returns the capture of the one clicked.
    fn captures_list(&mut self, ui: &Ui, p: &Painter, d: &mut Dialog, playing: Option<u32>) -> Option<u32> {
        let ctx = ui.ctx().clone();
        let list = d.list;
        parts::well(p, list);
        let view = list.shrink(px(6.0));
        let (ns, ds) = (Type::Name.style(look::TEXT), Type::Small.style(look::CAPTION));
        let (lh, dh) = (text::line_height(&ctx, ns), text::line_height(&ctx, ds));
        if d.packs.is_empty() {
            let (a, b) = if d.first_time() {
                (
                    "Recordings of real gear, free to download".to_string(),
                    "Each is one real amp, pedal or speaker at one setting, and plays like it. Pick them on TONE3000, \
                     which needs a free account, or add files you have.",
                )
            } else if d.query.is_empty() {
                (
                    format!("No {} yet", many(d.kind)),
                    "Pick one on TONE3000 below, or add a file you have.",
                )
            } else {
                (
                    format!("None of your {} is called that", many(d.kind)),
                    "Try fewer letters, or another tab.",
                )
            };
            let lines = text::wrap(&ctx, b, ds, (list.width() - px(48.0)).min(px(460.0)));
            let c = list.center();
            let mut y = c.y - 0.5 * (lh + px(6.0) + dh * lines.len() as f32);
            text::draw(p, &a, pos2(c.x, y), Align2::CENTER_TOP, ns, None);
            y += lh + px(6.0);
            for l in &lines {
                text::draw(p, l, pos2(c.x, y), Align2::CENTER_TOP, ds, None);
                y += dh;
            }
            d.list_h = 0.0;
            return None;
        }
        // (two lines at the text size, and the gap under them)
        let pad = px(6.0);
        let row = (lh + dh + 2.0 * pad + px(3.0)).round();
        d.row_h = row;
        d.list_h = d.packs.len() as f32 * row;
        if std::mem::take(&mut d.follow)
            && let Some(at) = d.row()
        {
            let y = at as f32 * row;
            // (a row's worth of the ones round it too)
            // (in a list under three rows high there's no room for both: P63.11, it closed the app)
            let least = (y + 2.0 * row - view.height()).min(y);
            d.scroll = d.scroll.max(least).min((y - row).max(0.0).max(least));
        }
        d.scroll = held(d.scroll, d.list_h, view.height());
        crate::layoutcheck::scroll_view(&ctx, view);
        let clip = p.with_clip_rect(view.intersect(ui.clip_rect()));
        let long = d.list_h > view.height();
        let first = (d.scroll / row) as usize;
        let mut hit = None;
        let packs = std::mem::take(&mut d.packs);
        for (n, g) in packs.iter().enumerate().skip(first) {
            let r = Rect::from_min_size(
                pos2(view.min.x, view.min.y + n as f32 * row - d.scroll),
                vec2(view.width() - px(if long { 8.0 } else { 0.0 }), row - px(3.0)),
            );
            if r.min.y >= view.max.y {
                break;
            }
            let vis = r.intersect(view);
            if vis.height() < 1.0 {
                continue;
            }
            let sel = d.sel.is_some_and(|s| g.ids.contains(&s));
            let id = ("captures-row", g.ids[0]);
            let resp = d.control(
                ui,
                vis,
                id,
                &format!("{}: {}", g.title, g.sub),
                WidgetType::RadioButton,
                Some(sel),
            );
            parts::row(&clip, r, St::of(&resp).on(sel));
            let mut right = r.max.x - px(10.0);
            if let Some(s) = tag(d, &g.ids, playing) {
                right = tagged(&clip, s, pos2(right, r.center().y));
            }
            let x = r.min.x + px(11.0);
            let room = right - x;
            let mut cut = false;
            for (s, y, sty) in [(&g.title, pad, ns), (&g.sub, pad + lh, ds)] {
                let shown = text::fit_tipped(&ctx, s, sty, room);
                cut |= shown != *s;
                text::draw(&clip, &shown, pos2(x, r.min.y + y), Align2::LEFT_TOP, sty, None);
            }
            if resp.hovered() && cut {
                self.tip = Some((
                    Tip::new(g.title.clone()).note(g.sub.clone()),
                    pos2(r.min.x + px(24.0), vis.max.y + px(4.0)),
                    Align2::LEFT_TOP,
                ));
            }
            if resp.clicked() {
                // (a pack that's picked keeps its setting; the keys after it are the list's)
                hit = d.sel.filter(|s| g.ids.contains(s)).or(Some(g.ids[0]));
                resp.surrender_focus();
            }
        }
        d.packs = packs;
        if long {
            bar(p, view, d.scroll, d.list_h);
        }
        parts::soft_edges(
            &clip,
            view,
            d.scroll > 0.5,
            d.scroll < d.list_h - view.height() - 0.5,
            look::WELL,
        );
        hit
    }

    /// The picked one: its name, what's known of it, its settings, and what can be done with it. Returns where the
    /// room's keys go.
    fn captures_side(
        &mut self,
        ui: &Ui,
        p: &Painter,
        st: &AppState,
        r: Rect,
        d: &mut Dialog,
        room: Room,
    ) -> Option<Rect> {
        d.side = Rect::NOTHING;
        let g = d.row().map(|i| d.packs[i].clone())?;
        let items: Vec<Item> = captures::with(|l| g.ids.iter().filter_map(|i| l.get(*i).cloned()).collect());
        let it = items.iter().find(|i| Some(i.id) == d.sel).cloned()?;
        let ctx = ui.ctx().clone();
        let playing = room.playing;
        // (the delete question takes the lines it needs)
        let qs = Type::Small.style(look::TEXT_2);
        let ask = if d.deleting.is_empty() {
            Vec::new()
        } else {
            let hot = playing.is_some_and(|a| d.deleting.contains(&a));
            let name = text::fit_tipped(&ctx, &it.name, qs, r.width() * 0.8);
            text::wrap(
                &ctx,
                &delete_words(d.deleting.len(), &name, hot, &using(st, &d.deleting)),
                qs,
                r.width(),
            )
        };
        let qh = text::line_height(&ctx, qs);
        let key = parts::key_h();
        let links = qh + px(10.0);
        let foot = if ask.is_empty() {
            room.keys + links
        } else {
            qh * ask.len() as f32 + key + px(8.0)
        };
        let view = Rect::from_min_max(r.min, pos2(r.max.x, r.max.y - foot - px(8.0)));
        d.side = view;
        d.side_scroll = held(d.side_scroll, d.side_h, view.height());
        crate::layoutcheck::scroll_view(&ctx, view);
        let clip = p.with_clip_rect(view.intersect(ui.clip_rect()));
        let w = r.width() - px(10.0);
        let mut y = r.min.y - d.side_scroll;
        let para = |s: &str, sty: Style, y: &mut f32, max: usize| {
            let lh = text::line_height(&ctx, sty);
            for l in text::wrap_max(&ctx, s, sty, w, max) {
                if *y + lh > view.min.y && *y < view.max.y {
                    text::draw(&clip, &l, pos2(r.min.x, *y), Align2::LEFT_TOP, sty, None);
                }
                *y += lh;
            }
        };
        y += px(5.0);
        para(&g.title, Type::Head.style(look::TEXT), &mut y, 4);
        y += px(6.0);
        for f in facts(&it) {
            para(&f, qs, &mut y, 2);
            y += px(2.0);
        }
        let mut pick = None;
        if items.len() > 1 {
            y += px(10.0);
            para(
                &count(d.kind, items.len()),
                Type::Small.style(look::CAPTION),
                &mut y,
                1,
            );
            y += px(4.0);
            let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
            let cut = shared(&names);
            let rh = px(29.0) * look::text_room().max(1.0);
            for i in &items {
                let rr = Rect::from_min_size(pos2(r.min.x, y), vec2(w, rh));
                y += rh + px(2.0);
                let vis = rr.intersect(view);
                if vis.height() < 1.0 || !vis.is_positive() {
                    continue;
                }
                let sel = i.id == it.id;
                let id = ("captures-setting", i.id);
                let resp = d.control(ui, vis, id, &i.name[cut..], WidgetType::RadioButton, Some(sel));
                parts::row(&clip, rr, St::of(&resp).on(sel));
                let mut right = rr.max.x - px(10.0);
                if let Some(s) = tag(d, &[i.id], playing) {
                    right = tagged(&clip, s, pos2(right, rr.center().y));
                }
                let sty = Type::Key.style(if sel { look::TEXT } else { look::TEXT_2 });
                let shown = text::fit_tipped(&ctx, &i.name[cut..], sty, right - rr.min.x - px(10.0));
                let at = pos2(rr.min.x + px(10.0), rr.center().y);
                text::draw(&clip, &shown, at, Align2::LEFT_CENTER, sty, None);
                if resp.hovered() && shown != i.name[cut..] {
                    self.tip = Some((
                        Tip::new(i.name.clone()),
                        pos2(rr.center().x, vis.max.y + px(4.0)),
                        Align2::CENTER_TOP,
                    ));
                }
                if resp.clicked() {
                    pick = Some(i.id);
                    resp.surrender_focus();
                }
            }
        }
        d.side_h = y + d.side_scroll - r.min.y;
        if d.side_h > view.height() {
            let most = d.side_h - view.height();
            parts::soft_edges(
                p,
                view,
                d.side_scroll > 0.5,
                d.side_scroll < most - 0.5,
                look::PANEL,
            );
            bar(p, view, d.side_scroll, d.side_h);
        }

        // what can be done with it
        let fy = view.max.y + px(8.0);
        let mut keys = None;
        if d.deleting.is_empty() {
            keys = Some(Rect::from_min_size(pos2(r.min.x, fy), vec2(r.width(), room.keys)));
            self.captures_links(ui, pos2(r.min.x, r.max.y), d, &it, g.ids.len());
        } else {
            let n = d.deleting.len();
            for (k, l) in ask.iter().enumerate() {
                let at = pos2(r.min.x, fy + qh * k as f32);
                text::draw(p, l, at, Align2::LEFT_TOP, qs, None);
            }
            let gap = px(8.0);
            let bw = (r.width() - gap) / 2.0;
            let keep = Rect::from_min_size(pos2(r.min.x, r.max.y - key), vec2(bw, key));
            let del = keep.translate(vec2(bw + gap, 0.0));
            if d.key(ui, keep, "captures-keep", "Keep", Look::Quiet, false)
                .clicked()
            {
                d.deleting.clear();
            }
            let label = if n == 1 {
                "Delete it".to_string()
            } else {
                format!("Delete all {n}")
            };
            if d.key(ui, del, "captures-delete-yes", &label, Look::Main, false)
                .clicked()
            {
                let ids = std::mem::take(&mut d.deleting);
                captures::with(|l| ids.iter().for_each(|i| l.remove(*i)));
                d.note = Some(if n == 1 {
                    format!("Deleted {}", it.name)
                } else {
                    format!("Deleted {n} files")
                });
            }
        }
        if let Some(id) = pick {
            d.sel = Some(id);
            d.deleting.clear();
        }
        keys
    }

    /// Its quiet ones, their foot at `at`: its page on TONE3000, delete.
    fn captures_links(&mut self, ui: &Ui, at: egui::Pos2, d: &mut Dialog, it: &Item, settings: usize) {
        let mut x = at.x;
        let mut link = |d: &mut Dialog, label: &str, tag: &'static str| {
            let resp = d.link(ui, pos2(x, at.y), tag, label);
            x = resp.rect.max.x + px(18.0);
            resp.clicked()
        };
        if let Some(u) = &it.tone_url
            && link(d, "On TONE3000", "captures-link-site")
        {
            crate::update::open_url(u);
        }
        if link(d, "Delete\u{2026}", "captures-link-delete") {
            d.deleting = vec![it.id];
        }
        if settings > 1
            && link(
                d,
                &format!("Delete all {settings}\u{2026}"),
                "captures-link-delete-all",
            )
            && let Some(k) = d.row()
        {
            d.deleting = d.packs[k].ids.clone();
        }
    }

    /// Getting more: files, TONE3000 and its key, what's happening, the credit.
    fn captures_foot(&mut self, ui: &Ui, p: &Painter, st: &mut AppState, r: Rect, d: &mut Dialog) {
        let ctx = ui.ctx().clone();
        let h = parts::key_h();
        let small = Type::Small.style(look::CAPTION);
        let label = if d.kind == CKind::Ir {
            "Add .wav files\u{2026}"
        } else {
            "Add .nam files\u{2026}"
        };
        let w = |l: &str| parts::key_w(&ctx, l, Mark::None);
        let key = tone3000::client_id(&st.config);
        let busy = d
            .pick
            .and_then(crate::downloads::view)
            .is_some_and(|v| v.phase == tone3000::Phase::InBrowser);
        const PICK: &str = "Pick on TONE3000\u{2026}";
        // (the way to the first ones comes first)
        let mut at = [0.0, 0.0];
        let (wa, wt) = (w(label), w(PICK));
        if d.first_time() {
            at[1] = r.min.x;
            at[0] = r.min.x + wt + px(8.0);
        } else {
            at[0] = r.min.x;
            at[1] = r.min.x + wa + px(8.0);
        }
        let add = Rect::from_min_size(pos2(at[0], r.min.y), vec2(wa, h));
        let t3 = Rect::from_min_size(pos2(at[1], r.min.y), vec2(wt, h));
        if d.key(ui, add, "captures-add", label, Look::Main, false).clicked() {
            self.add_files(d);
        }
        if d.key(
            ui,
            t3,
            "captures-t3k",
            if busy { "Cancel" } else { PICK },
            Look::Main,
            false,
        )
        .clicked()
        {
            if busy {
                if let Some(id) = d.pick {
                    crate::downloads::cancel(id);
                }
            } else if let Some(k) = key.clone() {
                d.pick = Some(crate::downloads::start(k, d.kind, None));
                d.note = None;
            } else {
                d.note = Some("TONE3000 needs your key first: the box below.".into());
            }
        }
        self.captures_pick(st, &ctx, d, key.as_deref());
        let wrapped = |s: &str, sty: Style, x: f32, cy: f32, w: f32| {
            let lines = text::wrap_max(&ctx, s, sty, w, 2);
            let lh = text::line_height(&ctx, sty);
            for (k, l) in lines.iter().enumerate() {
                let y = cy + lh * (k as f32 - lines.len() as f32 / 2.0);
                text::draw(p, l, pos2(x, y), Align2::LEFT_TOP, sty, None);
            }
        };
        let x = add.max.x.max(t3.max.x) + px(14.0);
        // (what's happening)
        if let Some(said) = &d.note {
            let w = r.max.x - x;
            wrapped(said, Type::Small.style(look::TEXT_2), x, t3.center().y, w);
        }
        // (the downloads chip would sit over these keys: this page shows the pick itself)
        crate::downloads::hide_this_frame();
        d.in_key &= key.is_none();
        if key.is_none() {
            self.captures_key(
                ui,
                p,
                st,
                Rect::from_min_size(pos2(r.min.x, add.max.y + px(8.0)), vec2(r.width(), h)),
                d,
            );
        }
        // the free tier's credit (a click opens the site)
        let resp = d.link(
            ui,
            pos2(r.min.x, r.max.y),
            "captures-t3k-site",
            "Powered by TONE3000",
        );
        if resp.clicked() {
            crate::update::open_url(tone3000::SITE);
        }
        let x = resp.rect.max.x + px(14.0);
        let credit = text::first_fit(
            &ctx,
            &[
                "Each keeps its creator and licence. They run on Neural Amp Modeler (MIT).",
                "They run on Neural Amp Modeler (MIT).",
            ],
            small,
            r.max.x - x,
        );
        text::draw(
            p,
            &credit,
            pos2(x, resp.rect.center().y),
            Align2::LEFT_CENTER,
            small,
            None,
        );
    }

    /// Files of theirs, as many as they pick (P54.16, D314); the first one is picked.
    fn add_files(&mut self, d: &mut Dialog) {
        let (title, what, ext) = match d.kind {
            CKind::Nam => ("Add NAM captures of amps", "NAM captures", "nam"),
            CKind::Pedal => ("Add NAM captures of pedals", "NAM captures", "nam"),
            CKind::Ir => ("Add cab IRs", "Cab IRs", "wav"),
        };
        let picked = crate::dialogs::pick_capture_files_of(title, Some((what, ext)));
        if picked.is_empty() {
            return;
        }
        let rep = captures::add_files(&picked, Some(d.kind));
        d.note = Some(rep.words());
        if let Some(it) = rep.added.first() {
            d.came(it);
        }
    }

    /// The pick's progress (the card over the page shows it; here a line, and the capture is picked).
    fn captures_pick(&mut self, st: &mut AppState, ctx: &egui::Context, d: &mut Dialog, key: Option<&str>) {
        let Some(id) = d.pick else { return };
        let known = st
            .config
            .get("tone3000_key_ok")
            .and_then(serde_json::Value::as_str)
            .map(String::from);
        let proven = key.is_some() && known.as_deref() == key;
        match crate::downloads::view(id).map(|v| (v.short(), v.phase)) {
            Some((_, tone3000::Phase::Done(it))) => {
                d.note = Some(format!("Added {} from TONE3000", it.name));
                // (the key works: no more "check your key" hints)
                if let Some(k) = key.filter(|_| !proven) {
                    st.config.set("tone3000_key_ok", serde_json::Value::from(k));
                    st.save_config();
                }
                d.came(&it);
                d.pick = None;
            }
            Some((_, tone3000::Phase::Failed(_, e))) => {
                d.note = Some(format!("Didn't download: {e}"));
                d.pick = None;
            }
            Some((_, tone3000::Phase::Cancelled { .. })) | None => {
                // (a key that has never worked: TONE3000's page would have said if it's wrong; quickRS can't
                // check a key by itself, P54.13)
                d.note = Some(if proven {
                    "Nothing picked.".into()
                } else {
                    "Nothing picked. If TONE3000's page said the key is wrong, copy it again from \
                     TONE3000 \u{203a} Settings \u{203a} API Keys."
                        .into()
                });
                d.pick = None;
            }
            Some((_, tone3000::Phase::InBrowser)) => d.note = Some(
                "Pick the tone on TONE3000's page (sign in there the first time); quickRS downloads it here."
                    .into(),
            ),
            Some((short, _)) => d.note = Some(format!("TONE3000: {short}")),
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }

    /// No key yet: where to get it, and a field for it (P54.16, D313).
    fn captures_key(&mut self, ui: &Ui, p: &Painter, st: &mut AppState, r: Rect, d: &mut Dialog) {
        let ctx = ui.ctx().clone();
        let w = |l: &str| parts::key_w(&ctx, l, Mark::None);
        let half = (r.width() * 0.44).floor();
        let ks = Type::Small.style(look::TEXT_2);
        let how = [
            "First, a free key (once): TONE3000 \u{203a} Settings \u{203a} API Keys \u{203a} Create. Copy the publishable \
             key (t3k_pub_\u{2026}) and paste it here.",
            "First, a free key (once): Settings \u{203a} API Keys \u{203a} Create on TONE3000. Paste it here.",
            "First, a free key from TONE3000 (once). Paste it here.",
        ];
        // (a short one where large text would cut the end off)
        let fits = |s: &&&str| text::wrap(&ctx, s, ks, half - px(12.0)).len() <= 2;
        let how = how.iter().find(fits).unwrap_or(&how[2]);
        let lines = text::wrap_max(&ctx, how, ks, half - px(12.0), 2);
        let lh = text::line_height(&ctx, ks);
        for (k, l) in lines.iter().enumerate() {
            let y = r.center().y + lh * (k as f32 - lines.len() as f32 / 2.0);
            text::draw(p, l, pos2(r.min.x, y), Align2::LEFT_TOP, ks, None);
        }
        let site = Rect::from_min_size(
            pos2(r.min.x + half, r.min.y),
            vec2(w("Open TONE3000"), r.height()),
        );
        if d.key(ui, site, "captures-key-site", "Open TONE3000", Look::Quiet, false)
            .clicked()
        {
            crate::update::open_url(tone3000::KEYS_PAGE);
        }
        let save_w = w("Save key");
        let save = Rect::from_min_size(pos2(r.max.x - save_w, r.min.y), vec2(save_w, r.height()));
        let fr = Rect::from_min_max(
            pos2(site.max.x + px(8.0), r.min.y),
            pos2(save.min.x - px(8.0), r.max.y),
        );
        // (a click types into it, a click anywhere else goes back to the search)
        let resp = d.control(
            ui,
            fr,
            "captures-key-field",
            "Your TONE3000 key",
            WidgetType::TextEdit,
            None,
        );
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::Text);
        }
        if ctx.input(|i| i.pointer.any_pressed()) || resp.clicked() {
            d.in_key = resp.contains_pointer() || resp.clicked();
            d.finding &= !d.in_key;
        }
        let empty = d.key.is_empty() && !d.in_key;
        let sty = Type::Key.style(look::TEXT);
        let state = St {
            focus: d.in_key || resp.has_focus(),
            ..St::of(&resp)
        };
        let at = parts::field(p, fr, None, empty.then_some("t3k_pub_\u{2026}"), state);
        if !empty {
            // (a key is longer than its box: its end is the part to check, and where the caret is)
            let kp = p.with_clip_rect(at.intersect(ui.clip_rect()));
            let full = text::width(&ctx, &d.key, sty);
            let x = at.min.x - (full - at.width() + px(4.0)).max(0.0);
            if d.in_key {
                d.key_field
                    .paint(&kp, &d.key, sty, x, fr.center().y, 15.0, full + px(4.0));
            }
            text::draw(
                &kp,
                &d.key,
                pos2(x, fr.center().y),
                Align2::LEFT_CENTER,
                sty,
                None,
            );
        }
        let k = tone3000::clean_key(&d.key).unwrap_or_default();
        if d.key(ui, save, "captures-key", "Save key", Look::Main, k.is_empty())
            .clicked()
            && !k.is_empty()
        {
            st.config.set("tone3000_client_id", serde_json::Value::from(k));
            st.save_config();
            // (TONE3000 has no way to check a key without a sign-in: its page says if it's wrong, P54.13)
            d.note = Some("Key saved. TONE3000 checks it when you pick: its page says if it's wrong.".into());
        }
    }
}

/// "PLAYING" on the row whose capture the unit has, or "OTHER CAB" on the one the cab it's paired with has.
fn tag(d: &Dialog, ids: &[u32], playing: Option<u32>) -> Option<&'static str> {
    if playing.is_some_and(|a| ids.contains(&a)) {
        Some("PLAYING")
    } else if d.mate.is_some_and(|a| ids.contains(&a)) {
        Some("OTHER CAB")
    } else {
        None
    }
}

/// `tag`, drawn with its right end at `at`: returns where it starts.
fn tagged(p: &Painter, words: &str, at: egui::Pos2) -> f32 {
    let r = parts::caps(p, words, at, Align2::RIGHT_CENTER);
    let x = r.min.x - px(9.0);
    let ink = if words == "PLAYING" {
        look::GREEN
    } else {
        look::CAPTION_FLOOR
    };
    parts::led(p, pos2(x, at.y), px(6.0), ink);
    x - px(12.0)
}

/// How many files a pack has, in its own word.
fn count(k: CKind, n: usize) -> String {
    format!("{n} {}", if k == CKind::Ir { "IRs" } else { "settings" })
}

/// Where you are in a long list: a thin bar at the right edge of `view`.
fn bar(p: &Painter, view: Rect, at: f32, content: f32) {
    let k = view.height() / content;
    let r = Rect::from_min_size(
        pos2(view.max.x - px(3.0), view.min.y + at * k),
        vec2(px(3.0), view.height() * k),
    );
    p.rect_filled(r, px(1.5), look::white(0x40));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u32, name: &str, tone: Option<u64>, creator: &str) -> Item {
        let mut i = captures::blank(CKind::Nam);
        i.id = id;
        i.name = name.into();
        i.tone_id = tone;
        i.creator = Some(creator.into());
        i
    }

    fn some() -> Vec<Item> {
        vec![
            item(1, "Twin 10", None, "Ann"),
            item(2, "Twin 2", None, "Ann"),
            item(3, "Plexi \u{b7} bright", Some(7), "Bo"),
            item(4, "Plexi \u{b7} normal", Some(7), "Bo"),
        ]
    }

    #[test]
    fn a_pack_is_one_row_and_numbers_sort_as_people_count() {
        let v = some();
        let g = packs(v.iter(), "");
        let titles: Vec<&str> = g.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(titles, ["Plexi", "Twin 2", "Twin 10"]);
        assert_eq!(g[0].ids, [3, 4]);
        assert_eq!(g[0].sub, "2 settings \u{b7} by Bo");
    }

    #[test]
    fn every_word_of_a_search_has_to_be_there() {
        let v = some();
        let ids = |q: &str| -> Vec<u32> { packs(v.iter(), q).into_iter().flat_map(|g| g.ids).collect() };
        assert_eq!(ids("ANN twin"), [2, 1]);
        assert_eq!(ids("bo bright"), [3]);
        assert!(ids("bo twin").is_empty());
    }

    #[test]
    fn a_settings_name_goes_without_the_packs() {
        assert_eq!(shared(&["Re-301 - delay 1", "Re-301 - delay 2"]), 9);
        assert_eq!(shared(&["Plexi - hot"]), 0);
        assert_eq!(shared(&["a - b", "c - b"]), 0);
        assert_eq!(
            shared(&["\u{e9} \u{b7} a", "\u{e9} \u{b7} b"]),
            "\u{e9} \u{b7} ".len()
        );
    }

    /// The delete key's words say delete, how many, and what it does to a rig (PR #33's said "Hide it" and deleted).
    #[test]
    fn deleting_says_so() {
        assert!(delete_words(1, "Twin", false, &[]).starts_with("Delete \u{201c}Twin\u{201d}?"));
        let two = ["Porch".to_string(), "Kitchen".to_string()];
        assert!(
            delete_words(6, "Twin", false, &two)
                .contains("\u{201c}Porch\u{201d} and \u{201c}Kitchen\u{201d}")
        );
        assert!(delete_words(1, "Twin", true, &[]).contains("This rig is playing it"));
    }

    #[test]
    fn typing_searches_and_esc_ends_the_newest_thing() {
        let ctx = egui::Context::default();
        let mut d = Dialog::new(CKind::Nam, None);
        d.packs = packs(some().iter(), "");
        d.sel = Some(4);
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        assert!(d.room_event(&ctx, &key(Key::ArrowDown)));
        assert_eq!(d.sel, Some(2));
        d.room_event(&ctx, &key(Key::ArrowUp));
        assert_eq!(d.sel, Some(3));
        // (letters are the search's once it was clicked, else the room's)
        assert!(!d.room_event(&ctx, &Event::Text("t".into())) && d.query.is_empty());
        d.finding = true;
        d.room_event(&ctx, &Event::Text("twin 3".into()));
        d.room_event(&ctx, &key(Key::Backspace));
        assert_eq!(d.query, "twin ");
        d.deleting = vec![3];
        assert!(d.room_event(&ctx, &key(Key::Escape)));
        assert!(d.deleting.is_empty() && !d.query.is_empty());
        assert!(d.room_event(&ctx, &key(Key::Escape)));
        assert!(d.query.is_empty() && !d.finding);
        assert!(!d.room_event(&ctx, &key(Key::Escape)), "the next is the room's");
        // (the key's own box keeps its letters)
        d.in_key = true;
        d.room_event(&ctx, &Event::Paste("t3k_pub_x".into()));
        assert!(d.query.is_empty() && d.key == "t3k_pub_x");
        assert!(d.room_event(&ctx, &key(Key::Escape)) && !d.in_key);
    }
}
