//! The page's keys, its wheel and its three small menus (P63.5): "..." (what's done with a rig as a whole), "Make it" where
//! the deck has no row for it, and "?", every key of the page.

use std::time::Instant;

use eframe::egui::{Align2, Context, Event, Key as K, Modifiers, Pos2, Rect, Sense, WidgetType, pos2, vec2};
use qrs_ui::text;

use super::look::{self, Type, px};
use super::parts::{self, St};
use super::{Ask, Cx, Make, Page, Tab, View, Want, Which, bench, gear, naming, songs, takes};
use crate::room::compare;
use crate::room::riff::State;
use crate::room::{AB_KEY, RoomView, easy, strip};
use crate::state::AppState;

/// What the wheel turns where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wheel {
    /// An easy knob.
    Easy(usize),
    Volume,
}

/// + or - pressed this frame, for the knob or fader the keyboard is on (the arrows go from one control to the next).
pub(super) fn by(ctx: &Context) -> i32 {
    ctx.input(|i| {
        i32::from(i.key_pressed(K::Plus) || i.key_pressed(K::Equals)) - i32::from(i.key_pressed(K::Minus))
    })
}

pub(super) fn handle(page: &mut Page, room: &mut RoomView, st: &mut AppState, ev: &Event) {
    if typed(page, st, ev) {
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
        let at = st.ctx.input(|i| i.pointer.hover_pos()).unwrap_or_default();
        wheel(page, room, st, at, notches, modifiers.shift);
        return;
    }
    let Event::Key {
        key,
        pressed: true,
        repeat,
        modifiers,
        ..
    } = ev
    else {
        return;
    };
    if page.naming.is_some() {
        match key {
            K::Escape => page.act(room, st, Ask::NoName),
            // (on Cancel with the keyboard, Enter is Cancel's)
            K::Enter if !page.focused => page.act(room, st, Ask::Name),
            _ => {}
        }
        return;
    }
    if page.takes.asked().is_some() {
        if *key == K::Escape {
            page.act(room, st, Ask::DeleteTake(false));
        }
        return;
    }
    let typing = page.typing();
    // (a control has the keyboard: Enter and Space press it, the arrows go to the next one, Esc lets go of it)
    let its = matches!(
        key,
        K::Escape | K::Enter | K::Space | K::ArrowUp | K::ArrowDown | K::ArrowLeft | K::ArrowRight
    );
    if page.focused && !typing && its {
        return;
    }
    if let View::Gear(want) = page.view
        && !page.list.finding
        && page.menu.is_none()
        && let Some(ask) = gear::key(page, st, want, ev)
    {
        if let Some(a) = ask {
            page.act(room, st, a);
        }
        return;
    }
    if *key == K::Escape {
        escape(page, room, st);
        return;
    }
    if let Some(a) = asked(page, room, st, *key, *modifiers, *repeat) {
        page.act(room, st, a);
    }
}

/// A box that's being typed in takes the event.
fn typed(page: &mut Page, st: &AppState, ev: &Event) -> bool {
    let done = if let Some(n) = &mut page.naming {
        n.field.event(&st.ctx, &mut n.text, ev, naming::MAX)
    } else if page.list.finding {
        let l = &mut page.list;
        l.field.event(&st.ctx, &mut l.query, ev, 40)
    } else {
        return matches!(page.view, View::Gear(_)) && gear::typed(page, st, ev);
    };
    if done.is_some() {
        return true;
    }
    // (letters are the text's; what's left for the page: the way out, Enter, the arrows, Ctrl with a letter)
    match ev {
        Event::Key { key, modifiers, .. } => {
            let page_key = matches!(
                key,
                K::Escape | K::Enter | K::ArrowUp | K::ArrowDown | K::PageUp | K::PageDown
            );
            !(page_key || modifiers.command)
        }
        Event::Text(_) => true,
        _ => false,
    }
}

fn wheel(page: &mut Page, room: &mut RoomView, st: &mut AppState, at: Pos2, notches: f32, fine: bool) {
    if page.naming.is_some() || page.takes.asked().is_some() || page.menu.is_some() || notches == 0.0 {
        return;
    }
    if page.list.area.contains(at) {
        page.list.wheel(notches);
        return;
    }
    if page.view == View::Takes {
        if page.shelf.area.is_some_and(|r| r.contains(at)) {
            page.shelf.wheel(notches);
        }
        return;
    }
    if let View::Gear(_) = page.view {
        gear::wheel(page, at, notches);
        return;
    }
    if room.rack.board_wheel(st, at, notches, fine) {
        return;
    }
    let Some(w) = page.wheels.iter().find(|w| w.0.contains(at)).map(|w| w.1) else {
        return;
    };
    let step = notches * if fine { 0.01 } else { 0.04 };
    match w {
        Wheel::Easy(i) => {
            let b = room.rack.board_now(st);
            let all = easy::easy(&b);
            if let Some(u) = all.get(i).and_then(|q| easy::turn(&b, q)) {
                page.act(room, st, Ask::Turn(i, (u + step).clamp(0.0, 1.0)));
                page.wheeled = Some(Instant::now());
            }
        }
        Wheel::Volume => {
            let now = room.rack.engine().map_or(0.8, |e| e.guitar_gain());
            let to = strip::output_level((strip::output_frac(now) + step).clamp(0.0, 1.0));
            page.act(room, st, Ask::Volume(to));
        }
    }
}

/// Esc: the newest thing open ends; with nothing open, the room is left.
fn escape(page: &mut Page, room: &mut RoomView, st: &mut AppState) {
    if page.menu.take().is_some() {
    } else if page.list.finding {
        page.list.found(false);
    } else if let View::Gear(w) = page.view {
        if let Some(a) = gear::escape(page, st, w) {
            page.act(room, st, a);
        }
    } else if page.view != View::Rig {
        page.act(room, st, Ask::View(View::Rig));
    } else if page.cmp.on() {
        page.hear_mine(room, st);
    } else if page.looper.end() {
    } else {
        page.act(room, st, Ask::Back);
    }
}

/// What a key asks for.
fn asked(
    page: &mut Page,
    room: &mut RoomView,
    st: &AppState,
    key: K,
    m: Modifiers,
    repeat: bool,
) -> Option<Ask> {
    let to = |page: &mut Page, room: &RoomView, by: i32| {
        let p = match page.list.tab {
            Tab::Songs => songs::next(page, room, by)?,
            _ => page.list.next(page, by).and_then(|r| r.picked())?,
        };
        page.list.find_on();
        Some(Ask::PutOn(Box::new(p)))
    };
    // (these go on while they're held)
    match key {
        K::PageUp | K::ArrowUp => return to(page, room, -1),
        K::PageDown | K::ArrowDown => return to(page, room, 1),
        K::ArrowLeft => return beside(page, -1),
        K::ArrowRight => return beside(page, 1),
        K::Z if m.command && m.shift => return room.rack.can_redo().then_some(Ask::Redo),
        K::Z if m.command => {
            let any = room.rack.can_undo() || room.rack.hearing().is_some();
            return any.then_some(Ask::Undo);
        }
        K::Y if m.command => return room.rack.can_redo().then_some(Ask::Redo),
        _ => {}
    }
    if repeat {
        return None;
    }
    if m.command {
        return match key {
            K::S if m.shift => Some(Ask::SaveAs),
            K::S if page.unsaved(room, st) => Some(Ask::Save),
            K::F => Some(Ask::Find),
            _ => None,
        };
    }
    if m.alt {
        return None;
    }
    match key {
        K::Enter if page.list.finding => {
            page.list.found(true);
            None
        }
        K::Enter if page.view == View::Rig => page.sel.map(|u| Ask::View(View::Piece(u))),
        // (on the takes' page these are the open take's)
        K::Space if page.view == View::Takes => page.shelf.open.clone().map(Ask::PlayTake),
        K::Delete if page.view == View::Takes => page.shelf.open.clone().map(Ask::DropTake),
        K::Space => page.sel.map(Ask::Switch),
        K::Delete => page.sel.map(Ask::TakeOut),
        K::Backtick if page.cmp.on() || page.changed(room, st) => Some(Ask::Compare),
        K::C => Some(Ask::View(match page.view {
            View::Gear(w) => gear::back(w),
            _ => View::Gear(Want::Look),
        })),
        K::Questionmark => page.keys_at.map(|r| Ask::Menu(Which::Keys, r)),
        K::Slash if m.shift => page.keys_at.map(|r| Ask::Menu(Which::Keys, r)),
        K::M => Some(Ask::HearGuitar),
        K::L => Some(Ask::Loop),
        K::R => Some(Ask::Record),
        _ => None,
    }
}

/// The piece `by` along from the chosen one: chosen, or opened where one is open.
fn beside(page: &mut Page, by: i32) -> Option<Ask> {
    let n = page.drawn.blocks.len() as i32;
    if n == 0 {
        return None;
    }
    let at = match page.sel.and_then(|u| page.drawn.index_of(u)) {
        Some(i) => (i as i32 + by).clamp(0, n - 1),
        None if by > 0 => 0,
        None => n - 1,
    };
    let u = page.drawn.blocks[at as usize].uid;
    let was = page.sel.replace(u);
    (matches!(page.view, View::Piece(_)) && was != Some(u)).then_some(Ask::View(View::Piece(u)))
}

// -- the menus ---------------------------------------------------------------------------------------------------------

/// Every key of the page, and what it does.
fn all_keys() -> [(String, &'static str); 19] {
    let k = |s: &str| s.to_string();
    [
        (k("\u{2191}  \u{2193}"), "The rig before, the next one"),
        (k("\u{2190}  \u{2192}"), "The piece before, the next one"),
        (k("Enter"), "Open the piece: its knobs"),
        (k("Space"), "Turn the piece off, or on"),
        (k("Hold W"), "Hear the rig without the piece"),
        (k("Del"), "Take the piece out"),
        (k("Ctrl Z"), "Undo"),
        (k("Ctrl Y"), "Redo"),
        (cap(AB_KEY), "Compare with how it was put on"),
        (k("Ctrl S"), "Save"),
        (k("Ctrl Shift S"), "Save as a new rig"),
        (k("Ctrl F"), "Find a rig, or gear on its page"),
        (k("C"), "All your gear"),
        (k("L"), "Loop the last thing you played"),
        (k("R"), "Record, or stop"),
        (k("M"), "Hear your guitar, or not"),
        (k("Tab"), "Every key and knob in turn; + and - turn it"),
        (k("?"), "This list"),
        (k("Esc"), "Back"),
    ]
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |a| {
        a.to_uppercase().collect::<String>() + c.as_str()
    })
}

/// One row of a menu.
struct Item {
    words: String,
    /// The key that does it too, or what it's at now.
    more: &'static str,
    ask: Ask,
}

fn more(page: &mut Page, cx: &mut Cx) -> Vec<Item> {
    let item = |words: &str, more: &'static str, ask: Ask| Item {
        words: words.into(),
        more,
        ask,
    };
    let mut v = vec![item("Save as a new rig\u{2026}", "Ctrl Shift S", Ask::SaveAs)];
    if page.looper.state() != State::Off && page.changed(cx.room, cx.st) {
        let going = if page.cmp.going() { "on" } else { "off" };
        v.push(item(compare::BACK_AND_FORTH, going, Ask::BackAndForth));
    }
    if cx.room.rack.can_redo() {
        let what = cx.room.rack.redo_label().unwrap_or_default();
        v.push(item(&format!("Redo: {what}"), "Ctrl Y", Ask::Redo));
    }
    if cx.narrow {
        v.push(item(
            "Set your input's level\u{2026}",
            "",
            Ask::SetLevel("audio_level"),
        ));
    }
    if cx.room.song && cx.room.rack.own_waits(cx.st) {
        v.push(item("The song's own rig", "", Ask::OwnRig));
    }
    if !cx.room.song && crate::tones::outside(&cx.st.config) != "board" {
        v.push(item("Play it outside this room too", "", Ask::Outside));
    }
    let own = match (&page.bench.draft, &page.bench.from) {
        (Some(d), _) => Some(d.clone()),
        (None, bench::From::Mine(n)) => Some(n.clone()),
        _ => None,
    };
    // (over a song the name is the song's too: it's changed in the room itself)
    if !cx.room.song && page.own_name(cx.st).is_some() {
        v.push(item("Rename\u{2026}", "", Ask::Rename));
    }
    if let Some(n) = own {
        v.push(item("Delete this rig", "", Ask::Delete(n)));
    }
    let on = |yes: bool| if yes { "on" } else { "off" };
    let still = cx.st.config.bool("room_still_line", false);
    v.push(item(
        "The light in the cable",
        on(!still),
        Ask::Setting("room_still_line", !still),
    ));
    let calm = crate::motion::less(&cx.st.config);
    v.push(item(
        "Less motion",
        on(calm),
        Ask::Setting(crate::motion::KEY, !calm),
    ));
    v
}

/// The menu that's open, over everything; a click outside it closes it.
pub(super) fn menu(page: &mut Page, cx: &mut Cx, area: Rect) -> Option<Ask> {
    let m = page.menu?;
    let resp = page.control(
        cx.ui,
        area,
        "menu-out",
        "Close the menu",
        Sense::click(),
        (WidgetType::Button, None),
    );
    let mut ask = resp.clicked().then_some(Ask::CloseMenu);
    if resp.hovered() {
        cx.ctx().set_cursor_icon(eframe::egui::CursorIcon::Default);
    }
    if m.which == Which::Keys {
        key_list(cx, m.at, area);
        return ask;
    }
    let items = match m.which {
        Which::Make => (Make::ALL.iter())
            .map(|m| Item {
                words: m.label().into(),
                more: "",
                ask: Ask::Make(*m),
            })
            .collect(),
        Which::Take => (takes::items(page).into_iter())
            .map(|(words, ask)| Item {
                words: words.into(),
                more: "",
                ask,
            })
            .collect(),
        _ => more(page, cx),
    };
    let ctx = cx.ctx().clone();
    let (a, b) = (Type::Key.style(look::TEXT), Type::Small.style(look::CAPTION));
    let wide = |i: &Item| {
        let more = text::width(&ctx, i.more, b);
        text::width(&ctx, &i.words, a).min(px(300.0)) + if more > 0.0 { more + px(28.0) } else { 0.0 }
    };
    let w = items.iter().map(wide).fold(px(130.0), f32::max) + px(36.0);
    let h = px(34.0) * look::text_room().max(1.0);
    let r = hung(m.at, vec2(w, h * items.len() as f32 + px(12.0)), area);
    page.control(
        cx.ui,
        r,
        "menu-in",
        "Menu",
        Sense::click(),
        (WidgetType::Label, None),
    );
    lifted(cx, r);
    for (i, it) in items.into_iter().enumerate() {
        let c = Rect::from_min_size(
            pos2(r.min.x + px(6.0), r.min.y + px(6.0) + h * i as f32),
            vec2(w - px(12.0), h),
        );
        let said = format!("{} {}", it.words, it.more);
        let resp = page.control(
            cx.ui,
            c,
            ("menu", i),
            said.trim(),
            Sense::click(),
            (WidgetType::Button, None),
        );
        parts::row(&cx.p, c, St::of(&resp));
        let y = c.center().y;
        text::draw(
            &cx.p,
            &it.words,
            pos2(c.min.x + px(12.0), y),
            Align2::LEFT_CENTER,
            a,
            Some(px(300.0)),
        );
        text::draw(
            &cx.p,
            it.more,
            pos2(c.max.x - px(12.0), y),
            Align2::RIGHT_CENTER,
            b,
            None,
        );
        if resp.clicked() {
            ask = Some(it.ask);
        }
    }
    ask
}

/// A box of this size by the key that opened it: under it, or over it where there's no room, and on the page.
fn hung(at: Rect, size: eframe::egui::Vec2, area: Rect) -> Rect {
    let gap = px(6.0);
    let x = (at.min.x)
        .min(area.max.x - size.x - px(14.0))
        .max(area.min.x + px(8.0));
    let y = if at.max.y + gap + size.y < area.max.y {
        at.max.y + gap
    } else {
        (at.min.y - gap - size.y).max(area.min.y + px(8.0))
    };
    Rect::from_min_size(pos2(x, y), size)
}

/// A panel that floats: a soft shadow under it.
pub(super) fn lifted(cx: &Cx, r: Rect) {
    crate::layoutcheck::popover(cx.ctx(), r, "menu");
    crate::layoutcheck::floating(cx.ctx(), cx.p.layer_id(), r, "menu", true);
    let shadow = eframe::egui::epaint::Shadow {
        offset: [0, px(8.0) as i8],
        blur: px(28.0) as u8,
        spread: 0,
        color: eframe::egui::Color32::from_black_alpha(150),
    };
    cx.p.add(shadow.as_shape(r, px(look::RADIUS).round() as u8));
    parts::panel(&cx.p, r);
}

fn key_list(cx: &Cx, at: Rect, area: Rect) {
    let ctx = cx.ctx();
    let (a, b) = (Type::Key.style(look::TEXT), Type::Key.style(look::TEXT_2));
    let all = all_keys();
    let kw = all.iter().map(|k| text::width(ctx, &k.0, a)).fold(0.0, f32::max);
    let ww = all.iter().map(|k| text::width(ctx, k.1, b)).fold(0.0, f32::max);
    let h = px(27.0) * look::text_room().max(1.0);
    let head = px(40.0);
    // (two columns where one would run off the page)
    let one = head + h * all.len() as f32 + px(16.0);
    let cols = if one > area.height() - px(24.0) { 2 } else { 1 };
    let rows = all.len().div_ceil(cols);
    let (wide, gap) = (kw + ww + px(22.0), px(36.0));
    let size = vec2(
        wide * cols as f32 + gap * (cols - 1) as f32 + px(44.0),
        head + h * rows as f32 + px(16.0),
    );
    let r = hung(at, size, area);
    lifted(cx, r);
    let x = r.min.x + px(22.0);
    text::draw(
        &cx.p,
        "Keys",
        pos2(x, r.min.y + px(24.0)),
        Align2::LEFT_CENTER,
        Type::Head.style(look::TEXT),
        None,
    );
    for (i, (k, what)) in all.iter().enumerate() {
        let x = x + (wide + gap) * (i / rows) as f32;
        let y = r.min.y + head + h * ((i % rows) as f32 + 0.5);
        text::draw(&cx.p, k, pos2(x, y), Align2::LEFT_CENTER, a, None);
        let at = pos2(x + kw + px(22.0), y);
        text::draw(&cx.p, what, at, Align2::LEFT_CENTER, b, None);
    }
}
