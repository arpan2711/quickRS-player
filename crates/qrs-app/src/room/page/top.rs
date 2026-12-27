//! The page's top line (P63.5): the way out, the rig's name with what it is and where it plays, and what can be done with
//! it as a whole. Undo, Compare, Put back and Save are there only when there is something for them to do.

use eframe::egui::{Align2, Pos2, Rect, Sense, WidgetType, pos2, vec2};
use qrs_ui::icons::Icon;
use qrs_ui::text;
use qrs_ui::tip::Tip;

use super::look::{self, Type, px};
use super::parts::{self, Key, Mark, St};
use super::{Ask, Cx, Page, Which, bench};
use crate::room::{AB_KEY, compare};

/// What the rig is, and where it plays or what Save does with it: the second line under its name.
fn about(page: &mut Page, cx: &mut Cx, changed: bool) -> (String, String) {
    use bench::From;
    let b = &page.bench;
    if page.comparing() {
        return ("Compare".into(), "this is how it was put on".into());
    }
    if cx.room.song {
        return super::insong::about(cx, changed);
    }
    let new = b.from == From::New;
    if new {
        let empty = page.heard.blocks.is_empty();
        let what = if empty {
            "nothing in it yet, your guitar plays as it is"
        } else {
            "Save keeps it in Mine"
        };
        return ("not saved".into(), what.into());
    }
    if changed {
        return match &b.from {
            From::Mine(_) => (
                "Save keeps it like this".into(),
                "Put back has it as it was".into(),
            ),
            From::Song { .. } => (
                "Save keeps yours in Mine".into(),
                "the song stays as it was".into(),
            ),
            _ => (
                "Save keeps yours in Mine".into(),
                format!("the ready-made {} stays as it was", b.name),
            ),
        };
    }
    // (nothing is said of songs to somebody who has none; another tone picked in Settings is what plays outside the room)
    let other = crate::tones::outside(&cx.st.config) != "board";
    let plays = match (other, cx.st.songs.is_empty()) {
        (true, _) => {
            let now = crate::tones::outside_label(&cx.st.config);
            &format!("heard in here; everywhere else \u{201c}{now}\u{201d} plays")
        }
        (_, true) => "it's what your guitar plays through",
        _ => "plays when no song is open",
    };
    match &b.from {
        From::Ready(_) => ("Ready-made".into(), plays.into()),
        From::Song { .. } => ("From a song".into(), plays.into()),
        _ => {
            let used = page.list.used(cx.st, &page.bench.name);
            let where_ = if used.is_empty() { plays.into() } else { used };
            ("Yours".into(), where_)
        }
    }
}

pub(super) fn draw(page: &mut Page, cx: &mut Cx, r: Rect) -> Option<Ask> {
    let mut ask = None;
    let ctx = cx.ctx().clone();
    let y = r.center().y;
    let k = cx.n(36.0, 40.0) * look::text_room().clamp(1.0, 1.12);
    let h = parts::key_h();
    let square = |x: f32| Rect::from_center_size(pos2(x, y), vec2(k, k));
    let changed = page.changed(cx.room, cx.st);
    let comparing = page.comparing();

    // the right end first: what's left is the name's
    let q = square(r.max.x - 0.5 * k - px(2.0));
    let resp = page.key(
        cx,
        q,
        "top-keys",
        "?",
        Mark::None,
        Key::Main,
        None,
        "Every key of this page",
    );
    cx.tip(&resp, false, || Tip::new("Every key of this page").keys("?"));
    page.keys_at = Some(q);
    if resp.clicked() {
        ask = Some(Ask::Menu(Which::Keys, q));
    }
    let mut x = q.min.x - px(8.0);
    let mut next = |w: f32| {
        x -= w;
        let k = Rect::from_min_size(pos2(x, y - 0.5 * h), vec2(w, h));
        x -= px(8.0);
        k
    };
    if page.unsaved(cx.room, cx.st) {
        let w = parts::key_w(&ctx, "Save", Mark::None) + cx.n(8.0, 24.0);
        let kr = next(w);
        // (one key of the page is amber: while the name is asked for, it's that one's Save; over a song, "Use in ...")
        let trial = cx.room.rack.trying().is_some();
        let look_ = if page.naming.is_some() || trial {
            Key::Main
        } else {
            Key::Amber
        };
        let resp = page.key(
            cx,
            kr,
            "top-save",
            "Save",
            Mark::None,
            look_,
            None,
            "Save this rig in Mine",
        );
        cx.tip(&resp, false, || Tip::new("Keep this rig in Mine").keys("Ctrl S"));
        if resp.clicked() {
            ask = Some(Ask::Save);
        }
    }
    if changed {
        let kr = next(parts::key_w(&ctx, "Put back", Mark::None));
        let resp = page.key(cx, kr, "top-back", "Put back", Mark::None, Key::Main, None, "");
        cx.tip(&resp, false, || {
            Tip::new(
                "The rig as it was put on. What you made of it is kept under \u{201c}Earlier\u{201d} in Mine",
            )
        });
        if resp.clicked() {
            ask = Some(Ask::PutBack);
        }
    }
    if changed || page.cmp.on() {
        // (one width for both its words, so nothing moves under the pointer)
        let words = [compare::LABEL, "Back to yours"];
        let w = words
            .map(|s| parts::key_w(&ctx, s, Mark::None))
            .into_iter()
            .fold(0.0, f32::max);
        let kr = next(if cx.narrow && !comparing {
            parts::key_w(&ctx, words[0], Mark::None)
        } else {
            w
        });
        let resp = page.key(
            cx,
            kr,
            "top-compare",
            words[usize::from(comparing)],
            Mark::None,
            Key::Main,
            Some(comparing),
            "Compare with the rig as it was put on",
        );
        cx.tip(&resp, false, || {
            Tip::new("Hear and see the rig as it was put on, at the same loudness")
                .note(format!("Or press {AB_KEY}"))
        });
        if resp.clicked() {
            ask = Some(Ask::Compare);
        }
    }
    if cx.room.rack.can_undo() && !comparing {
        let what = cx.room.rack.undo_label().unwrap_or_default();
        let whole = format!("Undo: {what}");
        let most = px(230.0);
        let (words, w) = match parts::key_w(&ctx, &whole, Mark::Icon(Icon::Undo)) {
            w if !cx.narrow && w <= most => (whole.clone(), w),
            _ => (
                "Undo".to_string(),
                parts::key_w(&ctx, "Undo", Mark::Icon(Icon::Undo)),
            ),
        };
        let kr = next(w);
        let resp = page.key(
            cx,
            kr,
            "top-undo",
            &words,
            Mark::Icon(Icon::Undo),
            Key::Main,
            None,
            &whole,
        );
        cx.tip(&resp, false, || Tip::new(whole).keys("Ctrl Z"));
        if resp.clicked() {
            ask = Some(Ask::Undo);
        }
    }
    let right = x;

    // the way out
    let b = square(r.min.x + 0.5 * k + px(2.0));
    let back = cx.room.door.back();
    let resp = page.key(
        cx,
        b,
        "top-out",
        "",
        Mark::Icon(Icon::Left),
        Key::Main,
        None,
        &back,
    );
    cx.tip(&resp, false, || Tip::new(back).keys("Esc"));
    if resp.clicked() {
        ask = Some(Ask::Back);
    }

    // the name, "changed", the star; under it what it is
    let x0 = b.max.x + cx.n(14.0, 16.0);
    let dots = parts::key_w(&ctx, "\u{2022}\u{2022}\u{2022}", Mark::None);
    let room = right - x0 - dots - px(24.0);
    let (up, down) = (
        y - px(10.0) * look::text_room().max(1.0),
        y + px(12.0) * look::text_room().max(1.0),
    );
    let mut nx = x0;
    let quiet = Type::Key.style(look::TEXT_2);
    let word = if changed && page.bench.from != bench::From::New {
        "changed"
    } else {
        ""
    };
    let word_w = if word.is_empty() {
        0.0
    } else {
        text::width(&ctx, word, quiet) + px(9.0)
    };
    let star = star_of(page, cx);
    let star_w = if star.is_some() { px(22.0) } else { 0.0 };
    let st = Type::Title.style(look::TEXT);
    let name = text::fit_tipped(&ctx, &page.bench.name, st, room - word_w - star_w);
    let nr = text::draw(&cx.p, &name, pos2(nx, up), Align2::LEFT_CENTER, st, None);
    nx = nr.max.x;
    if !word.is_empty() {
        let at = pos2(nx + px(9.0), up + px(1.0));
        nx = text::draw(&cx.p, word, at, Align2::LEFT_CENTER, quiet, None)
            .max
            .x;
    }
    if let Some(from) = star {
        let at = pos2(nx + px(15.0), up);
        if let Some(a) = star_key(page, cx, at, &from, "top-star") {
            ask = Some(a);
        }
        nx = at.x + px(8.0);
    }
    let (what, where_) = about(page, cx, changed);
    let (a, c) = (Type::Small.style(look::CAPTION), Type::Small.style(look::TEXT_2));
    let lead = format!("{what} \u{b7} ");
    let lead_w = text::width(&ctx, &lead, a);
    let mut end = nx;
    if lead_w + text::width(&ctx, &where_, c) <= room {
        end = end.max(
            text::draw_runs(
                &cx.p,
                &[(&lead, a), (&where_, c)],
                pos2(x0, down),
                Align2::LEFT_CENTER,
            )
            .max
            .x,
        );
    } else {
        // (the half that says more)
        let s = text::fit_tipped(&ctx, &where_, c, room);
        end = end.max(
            text::draw(&cx.p, &s, pos2(x0, down), Align2::LEFT_CENTER, c, None)
                .max
                .x,
        );
    }
    let dr = Rect::from_min_size(pos2(end + px(14.0), y - 0.5 * h), vec2(dots, h));
    let resp = page.key(
        cx,
        dr,
        "top-more",
        "\u{2022}\u{2022}\u{2022}",
        Mark::None,
        Key::Main,
        None,
        "More to do with this rig",
    );
    if resp.clicked() {
        ask = Some(Ask::Menu(Which::More, dr));
    }
    ask
}

/// The rig's own star, when it has one to give (one built here has none till it's saved).
fn star_of(page: &Page, cx: &Cx) -> Option<bench::From> {
    match &page.bench.from {
        bench::From::New => None,
        // (the song plays a rig of yours: the star is that rig's, as its card in Mine shows it)
        bench::From::Song { .. } if cx.room.song && cx.room.rack.trying().is_none() => {
            let its = cx.room.rack.song_sound(cx.st).map(bench::From::Mine);
            its.or_else(|| Some(page.bench.from.clone()))
        }
        f => Some(f.clone()),
    }
}

/// A star that can be given and taken.
pub(super) fn star_key(
    page: &mut Page,
    cx: &mut Cx,
    at: Pos2,
    from: &bench::From,
    id: impl std::hash::Hash + std::fmt::Debug,
) -> Option<Ask> {
    let on = bench::starred(&cx.st.userdata, from);
    let r = Rect::from_center_size(at, vec2(px(24.0), px(24.0))).intersect(cx.p.clip_rect());
    if !r.is_positive() {
        return None;
    }
    let name = if on {
        "Take the star away"
    } else {
        "Give it a star"
    };
    let resp = page.control(
        cx.ui,
        r,
        look::id(("star", id)),
        name,
        Sense::click(),
        (WidgetType::Checkbox, Some(on)),
    );
    cx.tip(&resp, false, || {
        Tip::new(if on {
            "Starred: it's at the top of its list"
        } else {
            "Star it: it goes to the top of its list"
        })
    });
    parts::star(&cx.p, at, St::of(&resp).on(on));
    resp.clicked().then(|| Ask::Star(from.clone(), !on))
}

/// "plays in Reptilia (lead)" of a rig of yours; "" when no song plays it.
pub(super) fn plays_in(used: &str) -> String {
    used.replacen("used in", "plays in", 1)
}
