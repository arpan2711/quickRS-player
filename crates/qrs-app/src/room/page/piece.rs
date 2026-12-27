//! One piece open (P63.6): the rig small on its own card, the piece large under it with every knob live. Over it what it
//! is in plain words, its name and what it does; at its feet one thing to try, which the key does. A second page in the
//! same card shows what's behind it, and another what it is and who played one.

use std::time::Instant;

use eframe::egui::{Align2, CursorIcon, Rect, Sense, Shape, WidgetType, pos2, vec2};
use qrs_audio::board::{Block, Board, Kind as Gear, KnobDef, Unit};
use qrs_ui::icons::Icon;
use qrs_ui::text::{self, Style};
use qrs_ui::tip::{Gesture, Tip};

use super::look::{self, Type, px};
use super::parts::{self, Key, Mark, St};
use super::{Ask, Cx, Page, View, Want, keys, name, stage};
use crate::gearindex;
use crate::pedalfaces::{self, Detail};
use crate::player::board::captures;
use crate::player::gearinfo;
use crate::room::backdrop::{self, Kind, Place};
use crate::room::{line, plain, ready, stand};

/// What's shown of the open piece in place of its face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    /// Behind it: its tubes and its power.
    Back,
    About,
}

#[derive(Default)]
pub struct Open {
    pub side: Option<Side>,
    /// A knob on its back in the hand, and where the hand has it.
    held: Option<(usize, f32)>,
    /// The knob on its face that's under the pointer.
    over: Option<usize>,
}

// -- something to try ---------------------------------------------------------------------------------------------------

/// Something to try on a piece: what to do, and the knobs its key turns (none: it's for the hands).
#[derive(Clone, Debug, PartialEq)]
pub struct Try {
    pub words: String,
    /// Each knob, and what it's turned to.
    pub turns: Vec<(usize, f32)>,
}

impl Try {
    /// The key's words: "Gain to 8".
    fn key(&self, b: &Block) -> String {
        let all = self.turns.iter().map(|&(k, v)| {
            let kd = &b.def().knobs[k];
            format!("{} to {}", kd.label, told(kd, v))
        });
        all.collect::<Vec<_>>().join(", ")
    }

    /// The piece with it done, and what moved: "Gain 5 \u{2192} 8".
    pub fn done(&self, b: &Block) -> (Block, String) {
        let mut out = *b;
        out.on = true;
        let mut said = Vec::new();
        for &(k, v) in &self.turns {
            let kd = &b.def().knobs[k];
            out.v[k] = kd.clamp(v);
            said.push(format!(
                "{} {} \u{2192} {}",
                kd.label,
                told(kd, b.v[k]),
                told(kd, out.v[k])
            ));
        }
        (out, said.join(", "))
    }
}

/// A knob's value in a sentence: "8", not "8.0".
fn told(kd: &KnobDef, v: f32) -> String {
    let s = kd.text(v);
    match s.strip_suffix(".0") {
        Some(n) => n.to_string(),
        None => s.replace(".0 ", " "),
    }
}

/// What to try on `b`. The first knob goes to whichever of its two ends is farther from where it is, so the key is
/// pressed again to hear the other; a switch goes to its next. (`ready::gear_words` has the words where a kind has one
/// thing to try, this the ones that need a model's own; `{}` is the first knob's name.)
pub fn to_try(b: &Block) -> Try {
    type Turns = &'static [(&'static [&'static str], f32, f32)];
    const GAIN: &[&str] = &["gain", "drive", "dist", "distortion", "volume"];
    const LEVEL: &[&str] = &["level", "output", "volume"];
    const DEPTH: &[&str] = &["depth", "intensity"];
    const HOLD: &[&str] = &["sustain", "compress", "peak"];
    const MIDDLE: &[&str] = &["b750", "b800", "b460", "hi_mid"];
    let d = b.def();
    let (own, turns): (&str, Turns) = match (d.id, d.kind) {
        (_, Gear::Cab) if d.file => ("", &[]),
        _ if d.file => (
            "Turn {} from \u{2212}6 to +6 dB: it's how hard you play into it.",
            &[(&["input"], -6.0, 6.0)],
        ),
        ("gate", _) => ("", &[(&["threshold"], -56.0, -44.0)]),
        ("boost", _) => ("", &[(&["gain"], 2.0, 10.0)]),
        ("treble_boost", _) => (
            "Turn {} from 2 to 9 in front of an amp: it bites, and sings.",
            &[(&["boost"], 2.0, 9.0)],
        ),
        ("rodent", _) => (
            "Turn {} from 2 to 8: the fizz goes and the weight stays.",
            &[(&["filter"], 2.0, 8.0)],
        ),
        ("big_pi" | "bass_muff", _) => (
            "Turn {} from 2 to 8: from thick and dark to thin and sharp.",
            &[(&["tone"], 2.0, 8.0)],
        ),
        ("acoustic", _) => ("", &[(&["body"], 3.0, 9.0)]),
        ("lofi", _) => ("", &[(&["type"], 0.0, 0.0)]),
        ("octaver", _) => ("", &[(&["sub"], 0.0, 7.0)]),
        ("studio_comp", _) => (
            "Turn {} down, play one note and listen to how long it holds.",
            &[(&["threshold"], -12.0, -36.0)],
        ),
        ("wah", _) => (
            "Set {} to Auto, pick softly, then hard, and hear it open.",
            &[(&["mode"], 0.0, 1.0)],
        ),
        ("env_filter", _) => (
            "Turn {} from 3 to 8, and pick softly, then hard: it opens.",
            &[(&["sens"], 3.0, 8.0)],
        ),
        (_, Gear::Dynamics) => (
            "Turn {} up high, play one note and listen to how long it holds.",
            &[(HOLD, 3.0, 8.0)],
        ),
        (_, Gear::Drive) => ("", &[(GAIN, 7.0, 1.0), (LEVEL, 5.0, 8.0)]),
        (_, Gear::Amp) => (
            "Turn {} from 3 to 8, playing the same chord each time.",
            &[(GAIN, 3.0, 8.0)],
        ),
        (_, Gear::Cab) => ("", &[(&["mic"], 0.0, 10.0)]),
        (_, Gear::Eq) => ("", &[(MIDDLE, 0.0, -12.0)]),
        (_, Gear::Modulation) => (
            "Hold a clean chord and turn {} from 2 to 9.",
            &[(DEPTH, 2.0, 9.0)],
        ),
        (_, Gear::Delay) => ("", &[(&["repeats"], 2.0, 8.0)]),
        (_, Gear::Reverb) => ("", &[(&["mix"], 10.0, 50.0)]),
        _ => ("", &[]),
    };
    let find = |keys: &[&str]| keys.iter().find_map(|k| d.knob_index(k));
    let mut far = false;
    let mut out = Vec::new();
    for (i, &(keys, lo, hi)) in turns.iter().enumerate() {
        let Some(k) = find(keys) else { continue };
        let kd = &d.knobs[k];
        if let Unit::Choice(c) = kd.unit {
            out.push((k, (b.v[k].round() + 1.0) % c.len() as f32));
            continue;
        }
        if i == 0 {
            far = (b.v[k] - lo).abs() >= (hi - b.v[k]).abs();
        }
        out.push((k, kd.clamp(if far { lo } else { hi })));
    }
    let label = out.first().map_or("", |t| d.knobs[t.0].label);
    Try {
        words: match own {
            "" => ready::gear_words(d).1.to_string(),
            w => w.replace("{}", label),
        },
        turns: out,
    }
}

// -- the page -----------------------------------------------------------------------------------------------------------

/// The piece `uid` in `r`. What was asked for is done by `Page::act`; its knobs are played where they stand.
pub(super) fn draw(page: &mut Page, cx: &mut Cx, r: Rect, uid: u32) -> Option<Ask> {
    let blk = page.drawn.index_of(uid).map(|i| page.drawn.blocks[i])?;
    let (chain, card) = cut(cx, r);
    let ask = small(page, cx, chain, uid);
    ask.or(open(page, cx, card, blk))
}

/// The small chain's card, and the one under it.
pub(super) fn cut(cx: &Cx, r: Rect) -> (Rect, Rect) {
    let k = look::text_room().max(1.0);
    let chain = Rect::from_min_size(
        r.min,
        vec2(r.width(), cx.n(132.0 * k.min(1.05), 186.0 * k.min(1.15))),
    );
    (
        chain,
        Rect::from_min_max(pos2(r.min.x, chain.max.y + cx.n(8.0, 10.0)), r.max),
    )
}

/// The rig, small: a click opens that piece, a double click turns it off, the + puts one in.
pub(super) fn small(page: &mut Page, cx: &mut Cx, r: Rect, uid: u32) -> Option<Ask> {
    parts::panel(&cx.p, r);
    let row = stage::row(page, cx, r.shrink(px(1.0)), Kind::Chain);
    page.tick(cx, &row.feet());
    let lamps = page.light.lamps();
    let p = cx.p.with_clip_rect(r.intersect(cx.p.clip_rect()));
    backdrop::draw(&p, &row.place, &lamps);
    backdrop::corners(&p, row.place.rect, px(look::RADIUS - 1.0), true, look::PAGE);
    let mut ask = None;
    for (i, s) in row.pieces.iter().enumerate() {
        let b = page.drawn.blocks[i];
        let n = name(&b);
        let resp = page.control(
            cx.ui,
            s.hit().intersect(r),
            ("chain-piece", s.uid),
            &n,
            Sense::click(),
            (WidgetType::RadioButton, Some(s.uid == uid)),
        );
        if resp.hovered() {
            page.stage.over = Some(s.uid);
        }
        parts::around(&p, s.hit(), St::of(&resp).on(s.uid == uid));
        cx.tip(&resp, false, || {
            Tip::new(n).how(&[
                (Gesture::Click, "its knobs"),
                (Gesture::DoubleClick, if b.on { "off" } else { "on" }),
            ])
        });
        if resp.double_clicked() {
            ask = Some(Ask::Switch(s.uid));
        } else if resp.clicked() && s.uid != uid {
            ask = Some(Ask::View(View::Piece(s.uid)));
        }
    }
    row.draw(&p, &page.drawn, &lamps, &page.signal);
    ask.or(stage::rings(page, cx, &row))
}

fn open(page: &mut Page, cx: &mut Cx, r: Rect, b: Block) -> Option<Ask> {
    parts::panel(&cx.p, r);
    let k = look::text_room().max(1.0);
    let head = Rect::from_min_size(r.min, vec2(r.width(), cx.n(46.0, 54.0) * k.min(1.2)));
    let mut ask = heading(page, cx, head, &b);
    let edge = px(1.0);
    let mut body = Rect::from_min_max(pos2(r.min.x + edge, head.max.y), r.max - vec2(edge, edge));
    if let Some(side) = page.piece.side {
        parts::deck(&cx.p, body);
        let r = body.shrink2(vec2(cx.n(14.0, 22.0), cx.n(12.0, 18.0)));
        return ask.or(match side {
            Side::Back => back(page, cx, r, &b),
            Side::About => about(page, cx, r, &b),
        });
    }
    for a in also(page, &b) {
        let h = parts::key_h() + px(12.0);
        let row = Rect::from_min_size(body.min, vec2(body.width(), h));
        body.min.y = row.max.y;
        ask = ask.or(also_row(page, cx, row, a));
    }
    // (the floor in front of it is where the thing to try is: it has to have room for two lines, or the key)
    let l = page.light.lamps();
    let mut at = Place::new(body, Kind::Piece, cx.narrow, false);
    let floor = parts::key_h() + cx.n(10.0, 14.0);
    at = at.raised((floor - (body.max.y - at.line)).max(0.0));
    let p = cx.p.with_clip_rect(body.intersect(cx.p.clip_rect()));
    backdrop::draw(&p, &at, &l);
    backdrop::corners(&p, body, px(look::RADIUS - 1.0), true, look::PAGE);
    let face = stand::alone(&at, &b, Detail::Full);
    stand::shadow(&p, &at, pedalfaces::standing_in(&b, face), &l);
    // (under the face's own hands: these are for the keyboard and a screen reader)
    ask = ask.or(knobs(page, cx, &b, face));
    cx.room.rack.unit_face(cx.ui, cx.st, b, face, "page-unit");
    let run = line::Run {
        x0: body.min.x + px(12.0),
        x1: body.max.x - px(12.0),
        y: at.line,
        drop: 0.0,
        clear: 1.0,
        tall: px(look::LINE_TALL),
    };
    let one = 1.0 / p.pixels_per_point();
    p.add(Shape::mesh(line::mesh(&run, &page.signal, &[], one)));
    let floor = Rect::from_min_max(pos2(body.min.x, at.line + px(6.0)), body.max);
    ask.or(something(page, cx, floor, &b))
}

/// What the piece is, its name and what it does (or why it isn't heard), and what can be done with it.
fn heading(page: &mut Page, cx: &mut Cx, r: Rect, b: &Block) -> Option<Ask> {
    let ctx = cx.ctx().clone();
    let k = look::text_room().max(1.0);
    let (y, h) = (r.center().y, parts::key_h());
    let at = |x: f32, w: f32| Rect::from_min_size(pos2(x, y - 0.5 * h), vec2(w, h));
    let side = page.piece.side;
    let lamp = Mark::Lamp(if b.on { look::GREEN } else { look::CAPTION_FLOOR });
    // (from the right the keys every piece has, each in its one place: Change moved from piece to piece, and a click
    // meant for it turned the next one off)
    let mut all = Vec::new();
    if b.def().has_back() {
        let on = side == Some(Side::Back);
        let says = "Back panel: the parts inside that colour it";
        all.push((
            "piece-panel",
            "Back panel",
            Mark::None,
            Key::Quiet,
            Some(on),
            says,
        ));
    }
    let on = side == Some(Side::About);
    all.push((
        "piece-about",
        "About",
        Mark::None,
        Key::Quiet,
        Some(on),
        "About it: what it is, and who played one",
    ));
    all.push((
        "piece-out",
        "Take out",
        Mark::None,
        Key::Quiet,
        None,
        "Take out of the rig",
    ));
    all.push((
        "piece-on",
        if b.on { "On" } else { "Off" },
        lamp,
        Key::Main,
        Some(b.on),
        if b.on { "On, or off" } else { "Off, or on" },
    ));
    all.push((
        "piece-change",
        "Change\u{2026}",
        Mark::None,
        Key::Main,
        None,
        "Change it for another, in its place",
    ));
    let wide = |words: &str, mark: Mark| match words {
        "On" | "Off" => parts::key_w(&ctx, "On", mark).max(parts::key_w(&ctx, "Off", mark)),
        _ => parts::key_w(&ctx, words, mark),
    };
    let gap = px(8.0);
    let w: f32 = all.iter().map(|k| wide(k.1, k.2) + gap).sum::<f32>() - gap;
    let from = r.max.x - cx.n(10.0, 14.0) - w;
    // the way back (its arrow alone where its words would leave none for the piece's)
    let mark = Mark::Icon(Icon::Left);
    let x = r.min.x + cx.n(10.0, 14.0);
    let whole = parts::key_w(&ctx, "Whole rig", mark);
    let words = if from - x - whole >= px(190.0) * k {
        "Whole rig"
    } else {
        ""
    };
    let kr = at(x, if words.is_empty() { h } else { whole });
    let mut ask = None;
    let resp = page.key(
        cx,
        kr,
        "piece-back",
        words,
        mark,
        Key::Main,
        None,
        "Back to the whole rig",
    );
    cx.tip(&resp, false, || Tip::new("Back to the whole rig").keys("Esc"));
    if resp.clicked() {
        ask = Some(Ask::View(View::Rig));
    }
    let mut kx = from;
    for (id, words, mark, look_, on, says) in all {
        let kr = at(kx, wide(words, mark));
        kx = kr.max.x + gap;
        let resp = page.key(cx, kr, id, words, mark, look_, on, says);
        cx.tip(&resp, false, || match id {
            "piece-on" => Tip::new("On, or off")
                .keys("Space")
                .note("Hold W to hear the rig without it."),
            "piece-out" => Tip::new(says).keys("Del"),
            _ => Tip::new(says),
        });
        if !resp.clicked() {
            continue;
        }
        let turn = |s: Side| (side != Some(s)).then_some(s);
        match id {
            "piece-on" => ask = Some(Ask::Switch(b.uid)),
            "piece-out" => ask = Some(Ask::TakeOut(b.uid)),
            "piece-panel" => page.piece.side = turn(Side::Back),
            "piece-about" => page.piece.side = turn(Side::About),
            _ => ask = Some(Ask::View(View::Gear(Want::Change(b.uid)))),
        }
    }
    let left = kr.max.x + px(12.0);
    let room = from - px(14.0) - left;
    let n = name(b);
    let mut what = plain::cap(&plain::unit_words(b));
    let head = Type::Head.style(look::TEXT);
    let small = Type::Small.style(look::CAPTION);
    // (what's read out: whole, whatever there's room for)
    let (does, _) = ready::gear_words(b.def());
    let state = state(page, b);
    let line = state.map_or_else(|| does.to_string(), String::from);
    if !room.is_finite() || room < px(40.0) {
        return ask;
    }
    if text::width(&ctx, &what, head) > room {
        // (its name says enough where this doesn't fit)
        what = text::fit_tipped(&ctx, &what, head, room);
    }
    let (y0, y1) = (y - px(10.5) * k.min(1.15), y + px(10.5) * k.min(1.15));
    text::draw(&cx.p, &what, pos2(left, y0), Align2::LEFT_CENTER, head, None);
    let ink = if state.is_some() {
        look::TEXT
    } else {
        look::CAPTION
    };
    let own = Type::Small.style(look::TEXT_2);
    let both = [
        (n.as_str(), own),
        ("  \u{b7}  ", small),
        (line.as_str(), Style { color: ink, ..small }),
    ];
    let wide: f32 = both.iter().map(|r| text::width(&ctx, r.0, r.1)).sum();
    if wide <= room {
        text::draw_runs(&cx.p, &both, pos2(left, y1), Align2::LEFT_CENTER);
    } else {
        // (a reason goes before the name; what it does is in About too)
        let (s, st) = if state.is_some() {
            (&line, both[2].1)
        } else {
            (&n, own)
        };
        let s = text::fit_tipped(&ctx, s, st, room);
        text::draw(&cx.p, &s, pos2(left, y1), Align2::LEFT_CENTER, st, None);
    }
    let words = Rect::from_min_max(
        pos2(left, r.min.y + px(4.0)),
        pos2(left + room, r.max.y - px(4.0)),
    );
    let said = format!("{}, {n}. {line}", plain::cap(&plain::unit_words(b)));
    let resp = page.control(
        cx.ui,
        words,
        "piece-words",
        &said,
        Sense::hover(),
        (WidgetType::Label, None),
    );
    if wide > room {
        cx.tip(&resp, false, || Tip::new(n.clone()).note(line.clone()));
    }
    ask
}

/// Why it isn't heard as it is, if it isn't.
fn state(page: &Page, b: &Block) -> Option<&'static str> {
    if page.held_out == Some(b.uid) {
        return Some("You're hearing the rig without it: let go of W");
    }
    let why = page
        .places
        .iter()
        .find(|p| p.shown == b.uid)
        .and_then(|p| p.unused);
    if let Some(w) = why {
        return Some(match w {
            crate::room::places::OWN_CAB => "Not used: the amp brings its own cab",
            w => w,
        });
    }
    (!b.on).then_some("It's off: your guitar goes past it")
}

/// Something to try, on the floor in front of the piece, and the key that does it.
fn something(page: &mut Page, cx: &mut Cx, r: Rect, b: &Block) -> Option<Ask> {
    let ctx = cx.ctx().clone();
    let t = to_try(b);
    let h = parts::key_h();
    let y = r.center().y;
    let mut right = r.max.x - cx.n(10.0, 14.0);
    let mut ask = None;
    if !t.turns.is_empty() {
        let words = t.key(b);
        let w = parts::key_w(&ctx, &words, Mark::None);
        let kr = Rect::from_min_size(pos2(right - w, y - 0.5 * h), vec2(w, h));
        let resp = page.key(
            cx,
            kr,
            "piece-try",
            &words,
            Mark::None,
            Key::Main,
            None,
            &format!("Try this: turn {words}"),
        );
        cx.tip(&resp, true, || {
            Tip::new("Turns it there for you").note("Press it again for the other end. Undo takes it back.")
        });
        if resp.clicked() {
            ask = Some(Ask::Try(b.uid));
        }
        right = kr.min.x - px(16.0);
    }
    let x = r.min.x + cx.n(12.0, 18.0);
    // (a knob under the pointer: what it does, in the same place, P63.11)
    let knob = page.piece.over.and_then(|k| b.def().knobs.get(k));
    let does = knob.and_then(|kd| Some((kd.label, gearinfo::tip(b.def().id, kd.key)?.text)));
    let (head, says) = does.map_or(("TRY THIS".to_string(), t.words.as_str()), |(n, d)| {
        (n.to_uppercase(), d)
    });
    let cap = parts::caps(&cx.p, &head, pos2(x, y), Align2::LEFT_CENTER);
    let x = cap.max.x + px(12.0);
    let st = Type::Key.style(look::TEXT_2);
    let st = if text::width(&ctx, says, st) > right - x {
        Type::Small.style(look::TEXT_2)
    } else {
        st
    };
    let lines = super::gear::sentences(&ctx, says, st, right - x, 2);
    let step = text::line_height(&ctx, st);
    for (i, l) in lines.iter().enumerate() {
        let y = y + step * (i as f32 - 0.5 * (lines.len() as f32 - 1.0));
        text::draw(&cx.p, l, pos2(x, y), Align2::LEFT_CENTER, st, None);
    }
    ask
}

// -- what else the place has ---------------------------------------------------------------------------------------------

/// A line over the piece: something the rig keeps for it, and the key that uses it.
struct Also {
    id: &'static str,
    words: String,
    key: &'static str,
    ask: Ask,
}

fn also(page: &Page, b: &Block) -> Vec<Also> {
    let mut v = Vec::new();
    let place = page.places.iter().find(|p| p.shown == b.uid);
    let kept = place
        .and_then(|p| p.kept.first())
        .and_then(|u| page.heard.index_of(*u));
    if let Some(x) = kept.map(|i| page.heard.blocks[i]) {
        v.push(Also {
            id: "piece-twin",
            words: format!("Also in this rig: {}", name(&x)),
            key: "Switch to it",
            ask: Ask::SwitchTo(x.uid),
        });
    }
    if let Some(ir) = captures::own_ir(&page.heard, b.uid) {
        let n = crate::captures::name_of(ir).unwrap_or_default();
        v.push(Also {
            id: "piece-ir",
            words: format!("It came with a cab IR of its own: {n}"),
            key: "Use the cab IR it came with",
            ask: Ask::OwnIr(b.uid),
        });
    }
    v
}

fn also_row(page: &mut Page, cx: &mut Cx, r: Rect, a: Also) -> Option<Ask> {
    parts::rule(&cx.p, r.left_top(), r.right_top());
    let ctx = cx.ctx().clone();
    let h = parts::key_h();
    let w = parts::key_w(&ctx, a.key, Mark::None);
    let kr = Rect::from_min_size(
        pos2(r.max.x - cx.n(9.0, 13.0) - w, r.center().y - 0.5 * h),
        vec2(w, h),
    );
    let resp = page.key(cx, kr, a.id, a.key, Mark::None, Key::Main, None, "");
    let x = r.min.x + cx.n(12.0, 18.0);
    let st = Type::Key.style(look::TEXT_2);
    let words = text::fit_tipped(&ctx, &a.words, st, kr.min.x - px(16.0) - x);
    if words != a.words {
        cx.tip(&resp, false, || Tip::new(a.words.clone()));
    }
    text::draw(
        &cx.p,
        &words,
        pos2(x, r.center().y),
        Align2::LEFT_CENTER,
        st,
        None,
    );
    resp.clicked().then_some(a.ask)
}

// -- the knobs, for the keyboard -----------------------------------------------------------------------------------------

/// Every control on the face by its name and value: Tab goes to it, + and - turn it.
fn knobs(page: &mut Page, cx: &mut Cx, b: &Block, face: Rect) -> Option<Ask> {
    let l = pedalfaces::layout(b, face, Detail::Full);
    let mut all: Vec<(usize, Rect)> = Vec::new();
    for &(k, c, d) in l.knobs.iter().chain(&l.extra) {
        all.push((k, Rect::from_center_size(c, vec2(d, d))));
    }
    all.extend(l.faders.iter().copied());
    all.extend(l.choices.iter().map(|c| (c.0, c.1)));
    let mut ask = None;
    page.piece.over = None;
    for (k, r) in all {
        let kd = &b.def().knobs[k];
        let said = format!("{}, {}", kd.label, kd.text(b.v[k]));
        let resp = page.control(
            cx.ui,
            r,
            ("piece-knob", k),
            &said,
            Sense::hover(),
            (WidgetType::Slider, None),
        );
        if resp.hovered() || resp.has_focus() {
            page.piece.over = Some(k);
        }
        if resp.has_focus() {
            parts::focus(&cx.p, r);
            ask = nudged(page, cx, b, k).or(ask);
        }
    }
    ask
}

/// + or - on knob `k` while the keyboard is on it.
fn nudged(page: &mut Page, cx: &Cx, b: &Block, k: usize) -> Option<Ask> {
    let by = keys::by(cx.ctx());
    if by == 0 {
        return None;
    }
    page.wheeled = Some(Instant::now());
    let kd = &b.def().knobs[k];
    let v = match kd.unit {
        Unit::Choice(c) => (b.v[k].round() + by as f32).clamp(0.0, c.len() as f32 - 1.0),
        _ => kd.from_u((kd.to_u(b.v[k]) + 0.05 * by as f32).clamp(0.0, 1.0)),
    };
    Some(Ask::Knob(b.uid, k, v))
}

// -- behind it -----------------------------------------------------------------------------------------------------------

/// What's behind the piece: a knob or a list for each part that colours it, with what it does.
fn back(page: &mut Page, cx: &mut Cx, r: Rect, b: &Block) -> Option<Ask> {
    let ctx = cx.ctx().clone();
    let k = look::text_room().max(1.0);
    let def = b.def();
    let all: Vec<usize> = (0..def.knobs.len()).filter(|i| def.knobs[*i].back).collect();
    let n = all.len().max(1) as f32;
    let gap = cx.n(12.0, 26.0);
    let w = ((r.width() - gap * (n - 1.0)) / n).min(px(300.0));
    let mut ask = None;
    let mut x = r.min.x;
    let (name_st, small) = (Type::Name.style(look::TEXT), Type::Small.style(look::CAPTION));
    let step = text::line_height(&ctx, small);
    for i in all {
        let kd = &def.knobs[i];
        let c = Rect::from_min_size(pos2(x, r.min.y), vec2(w, r.height()));
        x += w + gap;
        text::draw(&cx.p, kd.label, c.left_top(), Align2::LEFT_TOP, name_st, Some(w));
        let mut y = c.min.y + px(26.0) * k;
        if let Unit::Choice(of) = kd.unit {
            // (they're all in sight, whatever the size)
            let h = (cx.n(26.0, 30.0) * k).min((c.max.y - y) / of.len() as f32 - px(2.0));
            for (j, o) in of.iter().enumerate() {
                let rr = Rect::from_min_size(pos2(c.min.x, y), vec2(w, h));
                y += h + px(2.0);
                let on = b.v[i].round() as usize == j;
                let said = format!("{}: {o}", kd.label);
                let resp = page.control(
                    cx.ui,
                    rr,
                    ("piece-back", i, j),
                    &said,
                    Sense::click(),
                    (WidgetType::RadioButton, Some(on)),
                );
                parts::row(&cx.p, rr, St::of(&resp).on(on));
                let st = Type::Key.style(if on { look::TEXT } else { look::TEXT_2 });
                text::draw(
                    &cx.p,
                    o,
                    pos2(rr.min.x + px(10.0), rr.center().y),
                    Align2::LEFT_CENTER,
                    st,
                    None,
                );
                if resp.clicked() && !on {
                    page.wheeled = Some(Instant::now());
                    ask = Some(Ask::Knob(b.uid, i, j as f32));
                }
            }
            y += px(6.0);
        } else {
            let d = px(if cx.narrow { look::KNOB_NARROW } else { look::KNOB });
            let cell = Rect::from_min_size(pos2(c.min.x, y), vec2(w, d + px(20.0)));
            let said = format!("{}, {}", kd.label, kd.text(b.v[i]));
            let resp = page.control(
                cx.ui,
                cell,
                ("piece-back", i),
                &said,
                Sense::click_and_drag(),
                (WidgetType::Slider, None),
            );
            let at = pos2(c.min.x + 0.5 * d + px(9.0), cell.center().y);
            parts::knob(&cx.p, at, d, kd.to_u(b.v[i]), St::of(&resp));
            let vx = at.x + 0.5 * d + px(16.0);
            text::draw(
                &cx.p,
                &kd.text(b.v[i]),
                pos2(vx, at.y),
                Align2::LEFT_CENTER,
                Type::Number.style(look::TEXT),
                None,
            );
            cx.tip(&resp, true, || {
                Tip::new(kd.label).how(&[
                    (Gesture::Drag, "up or down"),
                    (Gesture::DoubleClick, "as the real one has it"),
                ])
            });
            ask = turned(page, cx, b, i, &resp).or(ask);
            y = cell.max.y + px(6.0);
        }
        if let Some(t) = gearinfo::tip(def.id, kd.key) {
            let most = ((c.max.y - y) / step).floor().max(0.0) as usize;
            for l in super::gear::sentences(&ctx, t.text, small, w, most)
                .iter()
                .take(most)
            {
                text::draw(&cx.p, l, pos2(c.min.x, y), Align2::LEFT_TOP, small, None);
                y += step;
            }
        }
    }
    ask
}

/// A knob on the back in the hand.
fn turned(page: &mut Page, cx: &Cx, b: &Block, k: usize, resp: &eframe::egui::Response) -> Option<Ask> {
    let kd = &b.def().knobs[k];
    if resp.hovered() || resp.dragged() {
        cx.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    if resp.double_clicked() {
        page.wheeled = Some(Instant::now());
        return Some(Ask::Knob(b.uid, k, kd.def));
    }
    if resp.dragged() {
        let (dy, fine) = cx.ctx().input(|i| (i.pointer.delta().y, i.modifiers.shift));
        let by = -dy / px(if fine { 760.0 } else { 170.0 });
        let at = page
            .piece
            .held
            .filter(|h| h.0 == k)
            .map_or(kd.to_u(b.v[k]), |h| h.1)
            + by;
        let at = at.clamp(0.0, 1.0);
        page.piece.held = Some((k, at));
        return (by != 0.0).then(|| Ask::Knob(b.uid, k, kd.from_u(at)));
    }
    if resp.drag_stopped() {
        page.piece.held = None;
        return Some(Ask::Turned);
    }
    if resp.has_focus() {
        nudged(page, cx, b, k)
    } else {
        None
    }
}

// -- what it is ---------------------------------------------------------------------------------------------------------

/// The facts there are about a piece: a word for each, and what it says.
fn facts(b: &Block) -> (String, Vec<(&'static str, String)>) {
    let d = b.def();
    let does = ready::gear_words(d).0;
    if d.file {
        let of = captures::facts_of(b.asset);
        return (does.to_string(), of.into_iter().map(|f| ("", f)).collect());
    }
    let mut v = Vec::new();
    let Some(a) = gearinfo::about(d.id) else {
        return (does.to_string(), v);
    };
    v.push(("THE REAL ONE", gearinfo::real_unit(a).to_string()));
    v.push(("MADE", a.facts.to_string()));
    if !a.try_for.is_empty() {
        v.push(("GOOD FOR", a.try_for.join(", ")));
    }
    let heard: Vec<String> = a
        .heard
        .iter()
        .map(|h| format!("{} ({})", h.song, h.artist))
        .collect();
    if !heard.is_empty() {
        v.push(("HEARD ON", heard.join(", ")));
    }
    let songs = gearindex::songs_with(d.id);
    if !songs.is_empty() {
        let mut s: Vec<String> = songs.iter().take(3).map(|s| s.1.clone()).collect();
        if songs.len() > 3 {
            s.push(format!("{} more", songs.len() - 3));
        }
        v.push(("IN YOUR SONGS", s.join(", ")));
    }
    (a.what.to_string(), v)
}

/// What it is and what it sounds like, the real one, the records it's on, and settings to start from.
fn about(page: &mut Page, cx: &mut Cx, r: Rect, b: &Block) -> Option<Ask> {
    let ctx = cx.ctx().clone();
    let k = look::text_room().max(1.0);
    let d = b.def();
    let starts = gearinfo::about(d.id).map_or(&[][..], |a| a.starts);
    let mut ask = None;
    let mut wide = r.width().min(px(760.0));
    if !starts.is_empty() && !d.file {
        let w = starts
            .iter()
            .map(|s| parts::key_w(&ctx, s.name, Mark::None))
            .fold(px(150.0), f32::max)
            .min(0.36 * r.width());
        let x = r.max.x - w;
        wide = wide.min(r.width() - w - cx.n(18.0, 34.0));
        parts::caps(&cx.p, "START FROM", pos2(x, r.min.y + px(2.0)), Align2::LEFT_TOP);
        let mut y = r.min.y + px(24.0) * k;
        for (i, s) in starts.iter().enumerate() {
            let kr = Rect::from_min_size(pos2(x, y), vec2(w, parts::key_h()));
            y = kr.max.y + px(6.0);
            if kr.max.y > r.max.y {
                break;
            }
            let said = format!("Start from {}", s.name);
            let resp = page.control(
                cx.ui,
                kr,
                ("piece-start", i),
                &said,
                Sense::click(),
                (WidgetType::Button, None),
            );
            parts::key(&cx.p, kr, s.name, Mark::None, Key::Quiet, St::of(&resp));
            cx.tip(&resp, false, || {
                Tip::new("Its knobs set like this. Undo takes it back")
            });
            if resp.clicked() {
                ask = Some(Ask::Start(b.uid, i));
            }
        }
    }
    let (what, facts) = facts(b);
    let st = Type::Key.style(look::TEXT_2);
    let step = text::line_height(&ctx, st);
    let mut y = r.min.y;
    for l in text::wrap(&ctx, &what, st, wide) {
        text::draw(&cx.p, &l, pos2(r.min.x, y), Align2::LEFT_TOP, st, None);
        y += step;
    }
    y += cx.n(8.0, 14.0);
    let caps = Type::Caps.style(look::CAPTION);
    let col = facts
        .iter()
        .map(|f| text::width(&ctx, f.0, caps))
        .fold(0.0, f32::max);
    let col = if col > 0.0 { col + px(18.0) } else { 0.0 };
    let st = Type::Key.style(look::TEXT);
    for (w, f) in &facts {
        let lines = text::wrap_max(&ctx, f, st, wide - col, 2);
        // (what there's no room for is left out whole)
        if y + step * lines.len() as f32 > r.max.y + px(2.0) {
            break;
        }
        parts::caps(&cx.p, w, pos2(r.min.x, y + 0.5 * step), Align2::LEFT_CENTER);
        for l in &lines {
            text::draw(&cx.p, l, pos2(r.min.x + col, y), Align2::LEFT_TOP, st, None);
            y += step;
        }
        y += cx.n(3.0, 7.0);
    }
    ask
}

/// The rig with `b` in the place of the piece it was.
pub(super) fn with(rig: &Board, b: Block) -> Board {
    let mut out = rig.clone();
    if let Some(i) = out.index_of(b.uid) {
        out.blocks[i] = b;
    }
    out
}
