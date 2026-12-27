//! The whole rig (P63.5): the line that says what it's for, the gear on its wall, and the deck under it with the six easy
//! knobs and "Make it". An empty rig has a place for each kind of piece instead, and the ready-made ones to begin from.

use std::time::{Duration, Instant};

use eframe::egui::{Align2, CursorIcon, Pos2, Rect, Sense, WidgetType, pos2, vec2};
use qrs_audio::board::{MAX_BLOCKS, presets};
use qrs_library::Config;
use qrs_ui::text::{self, Style};
use qrs_ui::tip::{Gesture, Tip};

use super::look::{self, Type, px};
use super::parts::{self, Key, Mark, St};
use super::places::PlaceKind;
use super::{Ask, Cx, Make, Page, Picked, View, Want, Which, bench, easy, keys, name, songs};
use crate::room::backdrop::{self, Kind, Place};
use crate::room::stand::Row;
use crate::room::{plain, ready};
use crate::soundlinks;

/// The parts of the line that says how the gear is used: each goes once it has been done.
pub const HINT_OPEN: usize = 0;
pub const HINT_MOVE: usize = 1;
pub const HINT_SWITCH: usize = 2;
const HINTS: [&str; 3] = [
    "Click a piece for its knobs",
    "drag to move it",
    "double-click to turn it off",
];

pub fn hints_left(cfg: &Config) -> [bool; 3] {
    let a = cfg
        .get("room_hints")
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    std::array::from_fn(|i| a.get(i).and_then(|v| v.as_bool()).unwrap_or(true))
}

/// What the pointer is doing with the gear.
#[derive(Default)]
pub struct Hands {
    /// The piece under it.
    pub over: Option<u32>,
    /// Where each piece is.
    pub boxes: Vec<(u32, Rect)>,
    /// One being carried: how far from its middle it was taken.
    carried: Option<(u32, f32)>,
    /// One that was clicked, and when: it opens once it's clear there's no second click coming.
    clicked: Option<(u32, f64)>,
}

/// Rounded rects of the view: the line over the stage, the stage, the deck.
fn cut(cx: &Cx, r: Rect, empty: bool) -> (Rect, Rect, Rect) {
    let k = look::text_room().max(1.0);
    let head = cx.n(32.0, 41.0) * k.min(1.12);
    let deck = if empty {
        cx.n(52.0, 61.0) * k
    } else if cx.narrow {
        // (only the two lines under a knob grow)
        px(103.0 + 36.0 * (k - 1.0))
    } else {
        px(136.0) * k
    };
    let edge = px(1.0);
    let head = Rect::from_min_size(r.min, vec2(r.width(), head));
    let deck = Rect::from_min_max(pos2(r.min.x + edge, r.max.y - deck), r.max - vec2(edge, edge));
    let stage = Rect::from_min_max(pos2(r.min.x + edge, head.max.y), pos2(r.max.x - edge, deck.min.y));
    (head, stage, deck)
}

pub(super) fn draw(page: &mut Page, cx: &mut Cx, r: Rect) -> Option<Ask> {
    parts::panel(&cx.p, r);
    let empty = page.drawn.blocks.is_empty();
    let (head, stage, deck) = cut(cx, r, empty);
    let mut ask = line(page, cx, head, empty);
    ask = ask.or(gear(page, cx, stage));
    parts::deck(&cx.p, deck);
    ask.or(if empty {
        begin(page, cx, deck)
    } else {
        easy_knobs(page, cx, deck)
    })
}

// -- the line over the stage -------------------------------------------------------------------------------------------

/// What the rig is for, and something to play through it.
fn words(page: &Page) -> (String, String) {
    use bench::From;
    let ready = match &page.bench.from {
        From::Ready(n) => ready::words(n),
        _ => None,
    };
    match ready {
        Some((line, try_)) => (line.to_string(), format!("Try: {try_}")),
        None => (plain::chain_words(&page.heard), String::new()),
    }
}

fn line(page: &mut Page, cx: &mut Cx, r: Rect, empty: bool) -> Option<Ask> {
    let ctx = cx.ctx().clone();
    let y = r.center().y;
    let (x0, x1) = (r.min.x + cx.n(14.0, 18.0), r.max.x - cx.n(10.0, 18.0));
    let small = Type::Key.style(look::CAPTION);
    let mut ask = None;
    let mut right = x1;
    if cx.narrow && !empty {
        // (the deck has no row for them here)
        let h = parts::key_h().min(r.height() - px(4.0));
        let words = "Make it\u{2026}";
        let w = parts::key_w(&ctx, words, Mark::None);
        let kr = Rect::from_min_size(pos2(x1 - w, y - 0.5 * h), vec2(w, h));
        let open = page.menu.is_some_and(|m| m.which == Which::Make);
        let resp = page.key(
            cx,
            kr,
            "stage-make",
            words,
            Mark::None,
            Key::Quiet,
            Some(open),
            "Make it dirtier, cleaner, brighter",
        );
        if resp.clicked() {
            ask = Some(Ask::Menu(Which::Make, kr));
        }
        right = kr.min.x - px(12.0);
    }
    let state = page.state_words();
    let state = (!state.is_empty()).then_some(state.as_str());
    if let Some(s) = page.said().or(state) {
        text::draw(
            &cx.p,
            s,
            pos2(x0, y),
            Align2::LEFT_CENTER,
            Type::Key.style(look::TEXT),
            Some(right - x0),
        );
        return ask;
    }
    if empty {
        let a = Type::Head.style(look::TEXT);
        let t = text::draw(&cx.p, "Build your own", pos2(x0, y), Align2::LEFT_CENTER, a, None);
        let x = t.max.x + px(10.0);
        let more = "Start with the amp. You hear it as soon as it's in.";
        text::draw(
            &cx.p,
            more,
            pos2(x, y),
            Align2::LEFT_CENTER,
            small,
            Some(right - x),
        );
        return ask;
    }
    let (what, try_) = words(page);
    let w = |s: &str| text::width(&ctx, s, small);
    let gap = px(22.0);
    let used = text::draw(
        &cx.p,
        &what,
        pos2(x0, y),
        Align2::LEFT_CENTER,
        small,
        Some(right - x0),
    )
    .max
    .x;
    let mut left = used;
    if !try_.is_empty() && left + gap + w(&try_) <= right {
        let st = Type::Key.style(look::TEXT_2);
        left = text::draw(&cx.p, &try_, pos2(left + gap, y), Align2::LEFT_CENTER, st, None)
            .max
            .x;
    }
    // (how to use the gear, till it has been: whole or not at all)
    let hints: Vec<&str> = (HINTS.iter().zip(hints_left(&cx.st.config)))
        .filter_map(|(s, left)| left.then_some(*s))
        .collect();
    if hints.is_empty() {
        let r = Rect::from_min_max(pos2(left + gap, r.min.y), pos2(right, r.max.y));
        return ask.or(songs::in_your_songs(page, cx, r));
    }
    let mut s = hints.join(" \u{b7} ");
    if let Some(c) = s.get(..1) {
        s = c.to_uppercase() + &s[1..];
    }
    if !cx.narrow && left + gap + w(&s) <= right {
        text::draw(&cx.p, &s, pos2(right, y), Align2::RIGHT_CENTER, small, None);
    }
    ask
}

// -- the gear ----------------------------------------------------------------------------------------------------------

/// The rig laid out in `r`, `order` its pieces' places in `Page::drawn`.
pub(super) fn row(page: &Page, cx: &Cx, r: Rect, kind: Kind) -> Row {
    let used = |i: usize| page.drawn.blocks.get(i).is_none_or(|b| page.used(b.uid));
    Row::new(cx.ctx(), &page.drawn, r, kind, cx.narrow, &name, &used)
}

fn gear(page: &mut Page, cx: &mut Cx, r: Rect) -> Option<Ask> {
    let mut ask = None;
    page.stage.over = None;
    let pointer = cx.ctx().input(|i| i.pointer.interact_pos());
    let now = cx.ctx().input(|i| i.time);
    let still_down = cx.ctx().input(|i| i.pointer.primary_down());
    // one being carried: the others make room for it
    let mut dropped = None;
    if let Some((u, grab)) = page.stage.carried
        && let (Some(i), Some(at)) = (page.drawn.index_of(u), pointer)
    {
        let was = row(page, cx, r, Kind::Stage);
        let x = at.x - grab;
        let to = (was.pieces.iter())
            .filter(|s| s.uid != u && s.r.center().x < x)
            .count();
        if to != i {
            let b = page.drawn.blocks.remove(i);
            page.drawn.blocks.insert(to, b);
        }
        if !still_down {
            page.stage.carried = None;
            dropped = Some(Ask::Move(u, page.drawn.blocks.get(to + 1).map(|b| b.uid)));
        }
    } else if !still_down {
        page.stage.carried = None;
    }
    let mut row = row(page, cx, r, Kind::Stage);
    let feet = row.feet();
    page.tick(cx, &feet);
    let lamps = page.light.lamps();
    let p = cx.p.with_clip_rect(r.intersect(cx.p.clip_rect()));
    backdrop::draw(&p, &row.place, &lamps);
    if page.drawn.blocks.is_empty() {
        page.stage.boxes.clear();
        row.draw(&p, &page.drawn, &lamps, &page.signal);
        return ask.or(places(page, cx, &row.place));
    }
    // the pieces' controls, under the rings'
    let mut at: Vec<(u32, Rect)> = row.pieces.iter().map(|s| (s.uid, s.hit())).collect();
    for i in 1..at.len() {
        // (names close together share what's between them)
        let (a, b) = (at[i - 1].1.max.x, at[i].1.min.x);
        if a > b {
            (at[i - 1].1.max.x, at[i].1.min.x) = (0.5 * (a + b), 0.5 * (a + b));
        }
    }
    page.stage.boxes.clone_from(&at);
    let carried = page.stage.carried.map(|c| c.0);
    let mut frames = Vec::new();
    for (i, (u, hit)) in at.iter().enumerate() {
        let b = page.drawn.blocks[i];
        let n = name(&b);
        let what = if b.on { n.clone() } else { format!("{n}, off") };
        let resp = page.control(
            cx.ui,
            hit.intersect(r),
            ("stage-piece", *u),
            &what,
            Sense::click_and_drag(),
            (WidgetType::Button, None),
        );
        if resp.hovered() {
            page.stage.over = Some(*u);
        }
        if resp.drag_started()
            && let Some(at) = resp.interact_pointer_pos()
        {
            page.stage.carried = Some((*u, at.x - row.pieces[i].r.center().x));
            page.stage.clicked = None;
        }
        if resp.double_clicked() {
            page.stage.clicked = None;
            ask = Some(Ask::Switch(*u));
        } else if resp.clicked() {
            page.stage.clicked = Some((*u, now));
            page.sel = Some(*u);
        }
        if carried.is_none() {
            let st = St::of(&resp).on(page.sel == Some(*u));
            frames.push((*hit, st));
            let why = page.places.iter().find(|p| p.shown == *u).and_then(|p| p.unused);
            // (over it: under it are the knobs the hand is on its way to)
            cx.tip(&resp, true, || tip(&b, &n, why));
        }
    }
    if let Some((u, t)) = page.stage.clicked {
        // (a second click turns it off: this one waits for as long as that may take, and while it's being made)
        let ctx = cx.ctx();
        let second = ctx.options(|o| o.input_options.max_double_click_delay);
        let down = ctx.input(|i| i.pointer.any_down());
        let left = t + second - now;
        if down {
            cx.ctx().request_repaint();
        } else if left > 0.0 {
            cx.ctx().request_repaint_after(Duration::from_secs_f64(left));
        } else {
            page.stage.clicked = None;
            ask = ask.or(Some(Ask::View(View::Piece(u))));
        }
    }
    // (the carried one rides with the pointer, a little off the floor)
    if let (Some((u, grab)), Some(at)) = (page.stage.carried, pointer)
        && let Some(s) = row.pieces.iter_mut().find(|s| s.uid == u)
    {
        let by = vec2(at.x - grab - s.r.center().x, -px(7.0));
        s.r = s.r.translate(by);
        s.name_r = s.name_r.translate(vec2(by.x, 0.0));
        cx.ctx().set_cursor_icon(CursorIcon::Grabbing);
        cx.ctx().request_repaint();
    }
    for (hit, st) in &frames {
        parts::around(&p, *hit, *st);
    }
    row.draw(&p, &page.drawn, &lamps, &page.signal);
    if carried.is_none()
        && let Some(a) = rings(page, cx, &row)
    {
        ask = Some(a);
    }
    dropped.or(ask)
}

/// What a piece is, in a few words: what it does before what it's called.
fn tip(b: &qrs_audio::board::Block, n: &str, why: Option<&str>) -> Tip {
    let (does, _) = ready::gear_words(b.def());
    let t = Tip::new(format!("{n}: {}", plain::unit_words(b))).how(&[
        (Gesture::Click, "its knobs"),
        (Gesture::DoubleClick, if b.on { "off" } else { "on" }),
    ]);
    t.note(why.unwrap_or(does))
}

/// The + between the pieces: another one goes in there.
pub(super) fn rings(page: &mut Page, cx: &mut Cx, row: &Row) -> Option<Ask> {
    if page.heard.blocks.len() >= MAX_BLOCKS {
        return None;
    }
    let mut ask = None;
    for (i, at) in row.gaps.iter().enumerate() {
        let r = Rect::from_center_size(*at, vec2(px(24.0), px(28.0)));
        let before = row.pieces.get(i).map(|s| s.uid);
        let to = match row.pieces.get(i) {
            Some(s) => format!("Put a piece in before {}", s.name.join(" ")),
            None => "Put a piece in at the end".to_string(),
        };
        let resp = page.control(
            cx.ui,
            r,
            ("stage-ring", i),
            &to,
            Sense::click(),
            (WidgetType::Button, None),
        );
        cx.tip(&resp, false, || Tip::new("Put a piece in here"));
        parts::plus(&cx.p, *at, St::of(&resp));
        if resp.clicked() {
            ask = Some(Ask::View(View::Gear(Want::Add { before, kind: None })));
        }
    }
    ask
}

// -- a rig with nothing in it --------------------------------------------------------------------------------------------

/// A place for each kind of piece; the amp's is the one to fill first.
fn places(page: &mut Page, cx: &mut Cx, at: &Place) -> Option<Ask> {
    let bass = cx.st.instrument().is_bass();
    let all = [
        (
            PlaceKind::Pedal,
            205.0,
            153.0,
            "+ Pedals",
            if bass {
                "compressor, drive\nas many as you like"
            } else {
                "overdrive, fuzz, wah\nas many as you like"
            },
        ),
        (PlaceKind::Amp, 319.0, 205.0, "+ Amp", "start here"),
        (PlaceKind::Cab, 287.0, 307.0, "+ Cab", "the speaker"),
        (
            PlaceKind::Effect,
            205.0,
            153.0,
            "+ Effects",
            "echo, reverb, chorus\nif you want any",
        ),
    ];
    let gap = cx.n(14.0, 31.0);
    let side = look::SIDE[usize::from(!cx.narrow)];
    let room = at.rect.width() - 2.0 * px(side) - 3.0 * gap;
    let wide: f32 = all.iter().map(|a| px(a.1)).sum();
    let high = at.base - at.top;
    let k = (room / wide).min(high / px(330.0)).min(1.0);
    let mut x = at.rect.center().x - 0.5 * (wide * k + 3.0 * gap);
    let mut ask = None;
    for (kind, w, h, head, more) in all {
        // (a small one keeps the height its words need)
        let h = (px(h) * k).max(px(92.0) * look::text_room().max(1.0));
        let r = Rect::from_min_size(pos2(x, at.base - h), vec2(px(w) * k, h));
        x = r.max.x + gap;
        let resp = page.control(
            cx.ui,
            r,
            ("stage-place", head),
            &format!("{head}: {}", more.replace('\n', ", ")),
            Sense::click(),
            (WidgetType::Button, None),
        );
        parts::place(&cx.p, r, head, more, St::of(&resp).on(kind == PlaceKind::Amp));
        if resp.clicked() {
            ask = Some(Ask::View(View::Gear(Want::Add {
                before: None,
                kind: Some(kind),
            })));
        }
    }
    ask
}

/// "Or begin from one of these and change it": as many of the ready-made as there's room for.
fn begin(page: &mut Page, cx: &mut Cx, r: Rect) -> Option<Ask> {
    let ctx = cx.ctx().clone();
    let bass = cx.st.instrument().is_bass();
    let h = parts::key_h();
    let st = Type::Key.style(look::CAPTION);
    let lead = if cx.narrow {
        "Or begin from"
    } else {
        "Or begin from one of these and change it"
    };
    let lead_w = text::width(&ctx, lead, st) + px(14.0);
    let mut all: Vec<_> = presets();
    all.retain(|(n, b)| (soundlinks::is_bass(b, &[]) || n.to_lowercase().contains("bass")) == bass);
    let gap = px(8.0);
    let mut keys = Vec::new();
    let mut w = lead_w - gap;
    for (n, _) in all {
        let kw = parts::key_w(&ctx, n, Mark::None);
        if keys.len() == 7 || w + gap + kw > r.width() - px(28.0) {
            break;
        }
        w += gap + kw;
        keys.push((n, kw));
    }
    let y = r.center().y;
    let mut x = r.center().x - 0.5 * w;
    text::draw(&cx.p, lead, pos2(x, y), Align2::LEFT_CENTER, st, None);
    x += lead_w;
    let mut ask = None;
    for (n, kw) in keys {
        let kr = Rect::from_min_size(pos2(x, y - 0.5 * h), vec2(kw, h));
        x = kr.max.x + gap;
        let resp = page.control(
            cx.ui,
            kr,
            ("begin", n),
            &format!("Begin from {n}"),
            Sense::click(),
            (WidgetType::Button, None),
        );
        parts::key(&cx.p, kr, n, Mark::None, Key::Main, St::of(&resp));
        cx.tip(&resp, true, || Tip::new(ready::words(n).map_or(n, |w| w.0)));
        if resp.clicked() {
            ask = Picked::ready(n).map(|p| Ask::PutOn(Box::new(p)));
        }
    }
    ask
}

// -- the easy knobs ----------------------------------------------------------------------------------------------------

/// The widest an easy knob's number gets.
const WIDEST: [&str; 6] = ["10.0", "10.0", "10.0", "10.0", "100%", "+12.0 dB"];

/// A knob's number as it's drawn: a tone knob's dB go without saying so.
fn shown(q: &easy::Easy, reads: String) -> String {
    match (&q.target, reads.strip_suffix(" dB")) {
        (easy::Target::Knobs(_), Some(n)) => n.to_string(),
        _ => reads,
    }
}

fn easy_knobs(page: &mut Page, cx: &mut Cx, d: Rect) -> Option<Ask> {
    let ctx = cx.ctx().clone();
    let k = look::text_room().max(1.0);
    let all = easy::easy(&page.heard);
    let n = all.len();
    let (a, tiny) = (Type::Key.style(look::TEXT), Type::Tiny.style(look::CAPTION));
    let num = Type::Number.style(look::TEXT_2);
    let w = |s: &str, st: Style| text::width(&ctx, s, st);
    let sp = px(7.0);
    let mut ask = None;
    // (in a window that isn't wide enough for a line of words beside each: its name over its number)
    let mut bare = false;
    let mut beside = px(40.0);
    // where each knob's middle and its words are
    let mut cells: Vec<(Pos2, f32, Rect)> = Vec::new();
    if cx.narrow {
        let cw = d.width() / n as f32;
        for i in 0..n {
            let c = pos2(d.min.x + cw * (i as f32 + 0.5), d.min.y + px(34.0));
            let cell = Rect::from_min_max(
                pos2(c.x - 0.5 * cw, d.min.y + px(4.0)),
                pos2(c.x + 0.5 * cw, d.max.y - px(4.0)),
            );
            cells.push((c, cw - px(8.0), cell));
        }
    } else {
        let label = "EASY\nKNOBS";
        let label_w = w("KNOBS", Type::Caps.style(look::CAPTION)) + px(24.0);
        // (a rig that shapes its tone with an EQ alone: its knobs read in dB)
        let words = |bare: bool| -> Vec<f32> {
            (all.iter().zip(WIDEST))
                .map(|(q, wide)| {
                    let reads = w(wide, num).max(w(&shown(q, easy::reading(&page.heard, q)), num));
                    if bare {
                        w(q.label, a).max(reads)
                    } else {
                        w(q.label, a) + sp + reads
                    }
                })
                .collect()
        };
        let mut first = words(false);
        let mut says: Vec<f32> = all.iter().map(|q| w(&q.says, tiny)).collect();
        // (a knob and its ticks, the least between two, and the least at the two ends)
        let (mut knob, mut least, mut ends) = (px(74.0), px(10.0), px(48.0));
        let left =
            |knob: f32, least: f32, ends: f32| d.width() - ends - knob * n as f32 - least * (n as f32 - 1.0);
        let widest = |first: &[f32]| first.iter().map(|f| f.max(px(40.0))).sum::<f32>();
        if widest(&first) > left(knob, least, ends) {
            (knob, least, ends, beside) = (px(68.0), px(6.0), px(20.0), px(37.0));
        }
        if widest(&first) > left(knob, least, ends) {
            bare = true;
            first = words(true);
            says = vec![0.0; n];
        }
        let room = left(knob, least, ends);
        // (long names under the knobs are cut before anything touches)
        let fits = |most: f32| {
            (first.iter().zip(&says))
                .map(|(f, s)| f.max(s.min(most)))
                .sum::<f32>()
        };
        let mut most = px(190.0);
        while fits(most) > room && most > px(40.0) {
            most -= px(6.0);
        }
        let words: Vec<f32> = first.iter().zip(&says).map(|(f, s)| f.max(s.min(most))).collect();
        let spare = room - words.iter().sum::<f32>();
        let named = spare > label_w;
        let gap = least + ((spare - if named { label_w } else { 0.0 }) / n as f32).clamp(0.0, px(22.0));
        let all_w = if named { label_w } else { 0.0 }
            + knob * n as f32
            + words.iter().sum::<f32>()
            + gap * (n as f32 - 1.0);
        let mut x = d.center().x - 0.5 * all_w;
        let y = d.min.y + px(43.0) * k.min(1.1);
        if named {
            for (i, l) in label.lines().enumerate() {
                parts::caps(
                    &cx.p,
                    l,
                    pos2(x, y + px(16.0) * k * (i as f32 - 0.5)),
                    Align2::LEFT_CENTER,
                );
            }
            x += label_w;
        }
        for i in 0..n {
            let cell = Rect::from_min_max(pos2(x, y - px(36.0)), pos2(x + knob + words[i], y + px(36.0)));
            cells.push((pos2(x + beside - px(6.0), y), words[i], cell));
            x = cell.max.x + gap;
        }
    }
    for (i, q) in all.iter().enumerate() {
        let (c, ww, cell) = cells[i];
        let u = easy::turn(&page.heard, q);
        let reads = easy::reading(&page.heard, q);
        let said = format!("{}, {reads}: {}", q.label, q.says);
        let reads = shown(q, reads);
        let resp = page.control(
            cx.ui,
            cell,
            ("easy", i),
            &said,
            Sense::click_and_drag(),
            (WidgetType::Slider, None),
        );
        let st = St {
            off: u.is_none(),
            ..St::of(&resp)
        };
        let dia = px(if cx.narrow { look::KNOB_NARROW } else { look::KNOB });
        parts::knob(&cx.p, c, dia, u.unwrap_or(0.0), st);
        let ink = if u.is_none() { look::CAPTION } else { look::TEXT };
        // (what it turns: the piece and its knob, or where that doesn't fit the knob alone, never half a name)
        let knob = q.says.split_once(": ").map_or(q.says.as_str(), |s| s.1);
        let even = matches!(q.target, easy::Target::Level) && cx.room.rack.level_app(cx.st).is_some();
        let turns = if even {
            text::first_fit(cx.ctx(), &["whole rig, kept even", "kept even", knob], tiny, ww)
        } else {
            text::first_fit(cx.ctx(), &[&q.says, knob], tiny, ww)
        };
        let runs: [(&str, Style); 3] = [(q.label, Type::Key.style(ink)), ("  ", a), (&reads, num)];
        if cx.narrow {
            text::draw_runs(&cx.p, &runs, pos2(c.x, c.y + px(27.0)), Align2::CENTER_TOP);
            let at = pos2(c.x, c.y + px(27.0) + px(17.0) * k);
            text::draw(&cx.p, &turns, at, Align2::CENTER_TOP, tiny, Some(ww));
        } else if bare {
            let x = c.x + px(37.0);
            let (up, down) = (pos2(x, c.y - px(9.0) * k), pos2(x, c.y + px(9.0) * k));
            text::draw(
                &cx.p,
                q.label,
                up,
                Align2::LEFT_CENTER,
                Type::Key.style(ink),
                None,
            );
            text::draw(&cx.p, &reads, down, Align2::LEFT_CENTER, num, Some(ww));
        } else {
            let x = c.x + beside;
            text::draw_runs(&cx.p, &runs, pos2(x, c.y - px(9.0) * k), Align2::LEFT_CENTER);
            text::draw(
                &cx.p,
                &turns,
                pos2(x, c.y + px(9.0) * k),
                Align2::LEFT_CENTER,
                tiny,
                Some(ww),
            );
        }
        if let Some(a) = hand(page, cx, i, u, &resp) {
            ask = Some(a);
        }
        if u.is_none() {
            // (its words may be cut short under it)
            cx.tip(&resp, true, || Tip::new(crate::room::plain::cap(&q.says)));
        } else {
            page.wheels.push((cell, keys::Wheel::Easy(i)));
            cx.tip(&resp, true, || {
                let turns = match &q.target {
                    easy::Target::Level => {
                        "How loud the whole rig is. quickRS keeps it even until you turn it".into()
                    }
                    _ => format!("Turns {}", q.says),
                };
                Tip::new(turns).how(&[(Gesture::Drag, "up or down"), (Gesture::DoubleClick, "as it was")])
            });
        }
    }
    if cx.narrow {
        return ask;
    }
    ask.or(make_it(page, cx, d))
}

/// An easy knob in the hand: dragged up and down, or turned with + and - while the keyboard is on it.
fn hand(page: &mut Page, cx: &Cx, i: usize, u: Option<f32>, resp: &eframe::egui::Response) -> Option<Ask> {
    let u = u?;
    if resp.hovered() || resp.dragged() {
        cx.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    if resp.double_clicked() {
        return Some(Ask::Unturn(i));
    }
    if resp.dragged() {
        let (dy, fine) = cx.ctx().input(|i| (i.pointer.delta().y, i.modifiers.shift));
        let by = -dy / px(if fine { 760.0 } else { 170.0 });
        // (a knob that steps keeps what the hand has moved, not what it showed)
        let at = page.held.filter(|h| h.0 == i).map_or(u, |h| h.1) + by;
        page.held = Some((i, at.clamp(0.0, 1.0)));
        return (by != 0.0).then_some(Ask::Turn(i, at.clamp(0.0, 1.0)));
    }
    if resp.drag_stopped() {
        page.held = None;
        return Some(Ask::Turned);
    }
    match keys::by(cx.ctx()) {
        0 => None,
        _ if !resp.has_focus() => None,
        by => {
            page.wheeled = Some(Instant::now());
            Some(Ask::Turn(i, (u + 0.05 * by as f32).clamp(0.0, 1.0)))
        }
    }
}

/// Make it: three things to hear, each both ways.
fn make_it(page: &mut Page, cx: &mut Cx, d: Rect) -> Option<Ask> {
    let ctx = cx.ctx().clone();
    let h = parts::key_h();
    let ws: Vec<f32> = Make::ALL
        .iter()
        .map(|m| parts::key_w(&ctx, m.label(), Mark::None))
        .collect();
    let (near, far) = (px(6.0), px(22.0));
    let all = ws.iter().sum::<f32>() + 3.0 * near + 2.0 * far;
    let small = Type::Key.style(look::CAPTION);
    let lead = text::width(&ctx, "Make it", small) + px(14.0);
    let mut x = d.center().x - 0.5 * (all + lead);
    let y = d.max.y - px(16.0) - h;
    text::draw(
        &cx.p,
        "Make it",
        pos2(x, y + 0.5 * h),
        Align2::LEFT_CENTER,
        small,
        None,
    );
    x += lead;
    let mut ask = None;
    for (i, (m, w)) in Make::ALL.into_iter().zip(ws).enumerate() {
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        let resp = page.control(
            cx.ui,
            r,
            ("make", i),
            &format!("Make it: {}", m.label()),
            Sense::click(),
            (WidgetType::Button, None),
        );
        parts::key(&cx.p, r, m.label(), Mark::None, Key::Main, St::of(&resp));
        cx.tip(&resp, true, || Tip::new(m.tip()));
        if resp.clicked() {
            ask = Some(Ask::Make(m));
        }
        x = r.max.x + if i % 2 == 0 { near } else { far };
        if i % 2 == 1 && i < 5 {
            let mx = r.max.x + 0.5 * far;
            parts::rule(&cx.p, pos2(mx, y + px(7.0)), pos2(mx, y + h - px(7.0)));
        }
    }
    ask
}
