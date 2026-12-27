//! The loop, Record and the takes (P63.5 with P63.8's and P63.9's own parts): their keys at the middle of the foot, and the
//! takes' own page: each to hear, to loop through the rig that's on, to name and to delete. The one that's open shows its
//! playing as a picture: a click goes there, a drag along it marks a part to loop.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui::{self, Align2, Color32, CornerRadius, CursorIcon, Rect, Sense, WidgetType, pos2, vec2};
use qrs_audio::recorder;
use qrs_ui::icons::Icon;
use qrs_ui::text;
use qrs_ui::tip::Tip;

use super::look::{self, Type, px};
use super::parts::{self, Key, Mark, St};
use super::{Ask, Cx, Menu, Page, View, Which, keys};
use crate::recording::clock;
use crate::room::riff::{self, State};
use crate::room::takes::{self as shelf, Take};

/// Record as it reads now, or Stop with its time.
fn rec_words(cx: &Cx) -> String {
    match cx.st.rec.status() {
        Some(s) => format!("Stop {}", clock(s.seconds)),
        None => "Record".into(),
    }
}

/// How many takes there are, after the word.
fn takes_words(page: &Page) -> String {
    match page.takes.list() {
        Some(Ok(v)) if !v.is_empty() => format!("Takes {}", v.len()),
        _ => "Takes".into(),
    }
}

fn gap(cx: &Cx) -> f32 {
    cx.n(6.0, 14.0)
}

/// How wide the three keys are (the last take is there when there's room for it too).
pub(super) fn width(page: &Page, cx: &Cx) -> f32 {
    loop_w(cx) + rec_w(cx) + parts::key_w(cx.ctx(), &takes_words(page), Mark::None) + 2.0 * gap(cx)
}

/// (As wide for either of its words: nothing moves under the pointer that starts it.)
fn loop_w(cx: &Cx) -> f32 {
    let w = |s: &str| parts::key_w(cx.ctx(), &cx.st.instrument().say(s), Mark::None);
    w(riff::LABEL).max(w(riff::LAST)).max(w(riff::END))
}

fn rec_w(cx: &Cx) -> f32 {
    let w = |s: &str| parts::key_w(cx.ctx(), s, Mark::Lamp(look::RED));
    w(&rec_words(cx)).max(w("Stop 0:00"))
}

pub(super) fn draw(page: &mut Page, cx: &mut Cx, r: Rect) -> Option<Ask> {
    let mut ask = None;
    let h = parts::key_h();
    let y = r.center().y - 0.5 * h;
    let mut x = r.min.x;
    let mut next = |w: f32| {
        let k = Rect::from_min_size(pos2(x, y), vec2(w, h));
        x = k.max.x + gap(cx);
        k
    };
    let (lr, rr) = (next(loop_w(cx)), next(rec_w(cx)));
    let words = takes_words(page);
    let tr = next(parts::key_w(cx.ctx(), &words, Mark::None));
    // the loop: how far round it is runs along the key's foot
    let v = page.loop_view();
    let on = v.state != State::Off;
    let last = page.offers_last();
    let label = cx.st.instrument().say(match (on, last) {
        (true, _) => riff::END,
        (_, true) => riff::LAST,
        _ => riff::LABEL,
    });
    let resp = page.key(cx, lr, "foot-loop", &label, Mark::None, Key::Main, Some(on), "");
    if on {
        let k = lr.shrink2(vec2(px(6.0), px(4.0)));
        let y = k.max.y;
        let to = k.min.x + v.round.clamp(0.0, 1.0) * k.width();
        let lit = if v.state == State::On {
            look::TEXT
        } else {
            look::CAPTION
        };
        let bar = |a: f32, b: f32, c: Color32| {
            let r = Rect::from_min_max(pos2(a, y - px(2.0)), pos2(b, y));
            cx.p.rect_filled(r, CornerRadius::ZERO, c);
        };
        bar(k.min.x, k.max.x, look::LINE_3);
        bar(k.min.x, to, lit);
    }
    cx.tip(&resp, true, || {
        if on {
            Tip::new("Let it go: you hear only yourself again").keys("L")
        } else if last {
            Tip::new("The riff you looped last, round and round while you change the rig").keys("L")
        } else {
            Tip::new("The last thing you played, round and round while you change the rig")
                .keys("L")
                .note("Play again and it waits for you")
        }
    });
    if resp.clicked() {
        ask = Some(Ask::Loop);
    }
    // Record
    let going = cx.st.rec.status().is_some();
    let words_r = rec_words(cx);
    let resp = page.key(
        cx,
        rr,
        "foot-record",
        &words_r,
        Mark::Lamp(look::RED),
        Key::Main,
        Some(going),
        "Record what you hear",
    );
    cx.tip(&resp, true, || {
        Tip::new(if going {
            "Stop, and keep it"
        } else {
            "Record what you hear, to a file"
        })
        .keys("R")
    });
    if resp.clicked() {
        ask = Some(Ask::Record);
    }
    // the takes, and the last one to hear again
    let open = page.view == View::Takes;
    let resp = page.key(
        cx,
        tr,
        "foot-takes",
        &words,
        Mark::None,
        Key::Quiet,
        open.then_some(true),
        "Your takes",
    );
    cx.tip(&resp, true, || {
        Tip::new("Everything you've recorded: play it, or loop it through this rig")
    });
    if resp.clicked() {
        ask = Some(Ask::View(if open { View::Rig } else { View::Takes }));
    }
    let newest = page.takes.list().and_then(|l| l.ok()?.first().cloned());
    if let Some(t) = newest.filter(|_| !going) {
        let playing = page.takes.playing().is_some_and(|p| p.path == t.path);
        let st = Type::Key.style(look::TEXT_2);
        let icon = if playing { Icon::Pause } else { Icon::Play };
        let head = px(26.0);
        let left = r.max.x - tr.max.x - gap(cx);
        let line = [t.length(), format!("{} \u{b7} {}", t.length(), t.title())];
        let w = |s: &String| text::width(cx.ctx(), s, st) + head + px(8.0);
        if let Some(words) = line.iter().rev().find(|s| w(s) <= left) {
            let k = Rect::from_min_size(pos2(tr.max.x + gap(cx) * 0.5, y), vec2(w(words), h));
            let what = if playing {
                "Stop the last take"
            } else {
                "Hear the last take"
            };
            let resp = page.control(
                cx.ui,
                k,
                "foot-last",
                what,
                Sense::click(),
                (WidgetType::Button, Some(playing)),
            );
            parts::row(&cx.p, k, St::of(&resp));
            let ink = if resp.hovered() { look::TEXT } else { look::TEXT_2 };
            let c = k.center().y;
            qrs_ui::icons::icon(&cx.p, icon, pos2(k.min.x + px(14.0), c), px(11.0), ink);
            text::draw(
                &cx.p,
                words,
                pos2(k.min.x + head, c),
                Align2::LEFT_CENTER,
                Type::Key.style(ink),
                None,
            );
            cx.tip(&resp, true, || Tip::new(what));
            if resp.clicked() {
                ask = Some(Ask::PlayTake(t.path));
            }
        }
    }
    ask
}

// -- the takes' own page -----------------------------------------------------------------------------------------------

/// How many bars a take's picture has.
const BARS: usize = 400;

/// A take's picture, filled in on a thread as it's read; dropping it stops the thread.
struct Wave {
    peaks: Arc<Mutex<Vec<f32>>>,
    stop: Arc<AtomicBool>,
}

impl Wave {
    fn read(ctx: &egui::Context, path: &Path, seconds: f64) -> Wave {
        let w = Wave {
            peaks: Arc::new(Mutex::new(Vec::with_capacity(BARS))),
            stop: Arc::default(),
        };
        let (peaks, stop, wake, path) = (w.peaks.clone(), w.stop.clone(), ctx.clone(), path.to_path_buf());
        // (no picture is no loss: the bar works without)
        let _ = std::thread::Builder::new()
            .name("qrs-take-look".into())
            .spawn(move || {
                let step = seconds / BARS as f64;
                // (some bars at a time, never more than half a minute of it)
                let many = ((30.0 / step.max(1e-6)) as usize).clamp(1, 20);
                for i in (0..BARS).step_by(many) {
                    let n = many.min(BARS - i);
                    let Ok((wav, x)) = recorder::read_part(&path, step * i as f64, step * n as f64) else {
                        return;
                    };
                    let frames = (x.len() / usize::from(wav.channels).max(1)).max(1);
                    let mut v = vec![0.0f32; n];
                    for (j, f) in x.chunks_exact(usize::from(wav.channels).max(1)).enumerate() {
                        let b = &mut v[(j * n / frames).min(n - 1)];
                        *b = f.iter().fold(*b, |a, s| a.max(s.abs()));
                    }
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    peaks.lock().unwrap_or_else(PoisonError::into_inner).extend(v);
                    wake.request_repaint();
                }
            });
        w
    }

    fn peaks(&self) -> Vec<f32> {
        self.peaks.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Wave {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// What the takes' page has open.
#[derive(Default)]
pub struct Shelf {
    /// The take whose picture is shown.
    pub open: Option<PathBuf>,
    wave: Option<Wave>,
    /// The part of it that's marked (s), and where a drag that marks one began.
    pub part: Option<Range<f64>>,
    from: Option<f64>,
    /// The take the small menu is for.
    menu: Option<PathBuf>,
    scroll: f32,
    tall: f32,
    /// Where the rows are, for the wheel.
    pub area: Option<Rect>,
}

/// The shortest part a drag marks (s).
const SHORTEST: f64 = 0.5;

impl Shelf {
    /// This take's picture is shown from now on.
    pub fn show(&mut self, ctx: &egui::Context, t: &Take) {
        if self.open.as_ref() != Some(&t.path) {
            self.open = Some(t.path.clone());
            self.wave = t.seconds.map(|s| Wave::read(ctx, &t.path, s));
            (self.part, self.from) = (None, None);
        }
    }

    /// It has another name now.
    pub fn renamed(&mut self, was: &Path, now: PathBuf) {
        if self.open.as_deref() == Some(was) {
            self.open = Some(now);
        }
    }

    pub fn wheel(&mut self, notches: f32) {
        self.scroll -= notches * px(56.0);
    }
}

/// What the small menu of a take has.
pub(super) fn items(page: &Page) -> Vec<(&'static str, Ask)> {
    let Some(p) = page.shelf.menu.clone() else {
        return Vec::new();
    };
    vec![
        ("Name it\u{2026}", Ask::NameTake(p.clone())),
        ("Show it in its folder", Ask::ShowTake(Some(p.clone()))),
        ("Delete it\u{2026}", Ask::DropTake(p)),
    ]
}

/// The takes' own page, in `r`: the newest first, the folder they're in, and what's kept of the next one.
pub(super) fn page(page: &mut Page, cx: &mut Cx, r: Rect) -> Option<Ask> {
    let mut ask = None;
    let ctx = cx.ctx().clone();
    parts::panel(&cx.p, r);
    let (h, m) = (parts::key_h(), cx.n(10.0, 14.0));
    let small = Type::Key.style(look::CAPTION);
    // the head: back, how many, the folder
    let y = r.min.y + px(8.0) + 0.5 * h;
    let mark = Mark::Icon(Icon::Left);
    let kr = Rect::from_min_size(
        pos2(r.min.x + m, y - 0.5 * h),
        vec2(parts::key_w(&ctx, "Whole rig", mark), h),
    );
    if page
        .key(
            cx,
            kr,
            "takes-back",
            "Whole rig",
            mark,
            Key::Main,
            None,
            "Back to your rig",
        )
        .clicked()
    {
        ask = Some(Ask::View(View::Rig));
    }
    let folder = "Open the folder";
    let w = parts::key_w(&ctx, folder, Mark::None);
    let fr = Rect::from_min_size(pos2(r.max.x - m - w, y - 0.5 * h), vec2(w, h));
    if page
        .key(cx, fr, "takes-folder", folder, Mark::None, Key::Quiet, None, "")
        .clicked()
    {
        ask = Some(Ask::ShowTake(None));
    }
    let x = kr.max.x + px(12.0);
    let end = text::draw(
        &cx.p,
        "Takes",
        pos2(x, y),
        Align2::LEFT_CENTER,
        Type::Head.style(look::TEXT),
        None,
    )
    .max
    .x;
    let total = page.takes.total();
    text::draw(
        &cx.p,
        &total,
        pos2(end + px(12.0), y),
        Align2::LEFT_CENTER,
        small,
        Some(fr.min.x - end - px(24.0)),
    );
    // the foot: whether the next one can be looped too
    let foot = Rect::from_min_max(pos2(r.min.x + m, r.max.y - m - h), pos2(r.max.x - m, r.max.y - m));
    let on = crate::recording::keeps_dry(&cx.st.config);
    let inst = cx.st.instrument();
    let words = inst.say(shelf::KEEP_DRY);
    let lamp = Mark::Lamp(if on { look::GREEN } else { look::FAINT });
    let dr = Rect::from_min_size(foot.min, vec2(parts::key_w(&ctx, &words, lamp), h));
    let resp = page.key(cx, dr, "takes-dry", &words, lamp, Key::Quiet, Some(on), "");
    if resp.clicked() {
        ask = Some(Ask::KeepDry(!on));
    }
    let note = inst.say(&shelf::keep_dry_note(cx.room.rack.engine().map(|e| &**e)));
    let left = foot.max.x - dr.max.x - px(12.0);
    if text::width(&ctx, &note, small) <= left {
        text::draw(
            &cx.p,
            &note,
            pos2(dr.max.x + px(12.0), dr.center().y),
            Align2::LEFT_CENTER,
            small,
            None,
        );
    } else {
        cx.tip(&resp, true, || Tip::new(note));
    }
    let rule = foot.min.y - px(10.0);
    parts::rule(
        &cx.p,
        pos2(r.min.x + px(1.0), rule),
        pos2(r.max.x - px(1.0), rule),
    );
    // the list
    let body = Rect::from_min_max(
        pos2(r.min.x + m, y + 0.5 * h + px(10.0)),
        pos2(r.max.x - m, rule - px(6.0)),
    );
    page.shelf.area = Some(body);
    let list = match page.takes.list() {
        None => return ask,
        Some(Err(why)) => Err(why.to_string()),
        Some(Ok([])) => Err(inst.say(shelf::EMPTY)),
        Some(Ok(v)) => Ok(v.to_vec()),
    };
    match list {
        Ok(v) => ask.or(rows(page, cx, body, &v)),
        Err(why) => {
            text::draw(
                &cx.p,
                &why,
                body.center(),
                Align2::CENTER_CENTER,
                Type::Key.style(look::TEXT_2),
                Some(body.width()),
            );
            ask
        }
    }
}

fn rows(page: &mut Page, cx: &mut Cx, r: Rect, list: &[Take]) -> Option<Ask> {
    let k = look::text_room().max(1.0);
    let (row_h, bar_h, gap) = (px(54.0) * k, px(62.0), px(3.0));
    let tall = |page: &Page, t: &Take| {
        let open = t.seconds.is_some() && page.shelf.open.as_ref() == Some(&t.path);
        row_h + if open { bar_h } else { 0.0 }
    };
    page.shelf.tall = list.iter().map(|t| tall(page, t) + gap).sum();
    page.shelf.scroll = page
        .shelf
        .scroll
        .clamp(0.0, (page.shelf.tall - r.height()).max(0.0));
    crate::layoutcheck::scroll_view(cx.ctx(), r);
    let page_p = cx.p.clone();
    cx.p = page_p.with_clip_rect(r);
    let now = chrono::Local::now().naive_local();
    let mut y = r.min.y - page.shelf.scroll;
    let mut ask = None;
    for (i, t) in list.iter().enumerate() {
        let c = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), tall(page, t)));
        y = c.max.y + gap;
        if c.max.y < r.min.y || c.min.y > r.max.y {
            continue;
        }
        let top = Rect::from_min_size(c.min, vec2(c.width(), row_h));
        if let Some(a) = row(page, cx, i, t, (c, top, r), &t.line(now)) {
            ask = Some(a);
        }
        if t.seconds.is_some() && page.shelf.open.as_ref() == Some(&t.path) {
            let bar = Rect::from_min_max(
                pos2(c.min.x + px(14.0), top.max.y),
                c.max - vec2(px(14.0), px(9.0)),
            );
            if let Some(a) = picture(page, cx, t, bar, r) {
                ask = Some(a);
            }
        }
    }
    cx.p = page_p;
    ask
}

/// A take's row: a click plays it, or stops it; beside that, its loop and its menu.
fn row(
    page: &mut Page,
    cx: &mut Cx,
    i: usize,
    t: &Take,
    (c, r, clip): (Rect, Rect, Rect),
    line: &str,
) -> Option<Ask> {
    let ctx = cx.ctx().clone();
    let k = look::text_room().max(1.0);
    let h = parts::key_h();
    let mid = r.center().y;
    let playing = page.takes.playing().is_some_and(|p| p.path == t.path);
    let open = page.shelf.open.as_ref() == Some(&t.path);
    let mut ask = None;
    // (from the right: the menu, the loop, and what's left is the row's own)
    let dots = "\u{2022}\u{2022}\u{2022}";
    let dw = parts::key_w(&ctx, dots, Mark::None);
    let mr = Rect::from_min_size(pos2(r.max.x - px(8.0) - dw, mid - 0.5 * h), vec2(dw, h));
    let part = page.shelf.part.clone().filter(|_| open);
    let words = if part.is_some() {
        "Loop this part"
    } else {
        shelf::LOOP
    };
    let lw =
        parts::key_w(&ctx, shelf::LOOP, Mark::None).max(parts::key_w(&ctx, "Loop this part", Mark::None));
    let lr = Rect::from_min_size(pos2(mr.min.x - px(8.0) - lw, mr.min.y), vec2(lw, h));
    let hit = Rect::from_min_max(r.min, pos2(lr.min.x - px(6.0), r.max.y));
    let says = format!("{}, {line}", t.title());
    let says = if playing {
        format!("Stop {says}")
    } else {
        format!("Hear {says}")
    };
    let resp = page.control(
        cx.ui,
        hit.intersect(clip),
        ("take", i),
        &says,
        Sense::click(),
        (WidgetType::Button, Some(playing)),
    );
    parts::row(&cx.p, c, St::of(&resp).on(open));
    let at = pos2(r.min.x + px(28.0), mid);
    let ink = if resp.hovered() || playing {
        look::TEXT
    } else {
        look::TEXT_2
    };
    cx.p.circle_filled(
        at,
        px(15.0),
        if resp.hovered() || open {
            look::KEY_HOT
        } else {
            look::KEY
        },
    );
    qrs_ui::icons::icon(
        &cx.p,
        if playing { Icon::Pause } else { Icon::Play },
        at,
        px(11.0),
        ink,
    );
    let x = r.min.x + px(54.0);
    let most = hit.max.x - x - px(6.0);
    let (a, b) = (Type::Name.style(look::TEXT), Type::Small.style(look::CAPTION));
    let title = text::fit_tipped(&ctx, t.title(), a, most);
    text::draw(
        &cx.p,
        &title,
        pos2(x, mid - px(10.0) * k),
        Align2::LEFT_CENTER,
        a,
        None,
    );
    let line = text::fit_tipped(&ctx, line, b, most);
    text::draw(
        &cx.p,
        &line,
        pos2(x, mid + px(11.0) * k),
        Align2::LEFT_CENTER,
        b,
        None,
    );
    if resp.clicked() {
        ask = Some(Ask::PlayTake(t.path.clone()));
    }
    let why = page.takes.no_loop(&t.path);
    let kr = lr.intersect(clip);
    if kr.is_positive() {
        let resp = page.control(
            cx.ui,
            kr,
            ("take-loop", i),
            &format!("{words}: {}", t.title()),
            Sense::click(),
            (WidgetType::Button, None),
        );
        let st = St {
            off: why.is_some(),
            ..St::of(&resp)
        };
        parts::key(&cx.p, lr, words, Mark::None, Key::Quiet, st);
        let inst = cx.st.instrument();
        cx.tip(&resp, true, || {
            Tip::new(inst.say(why.unwrap_or("Your playing in it, round and round through the rig that's on")))
        });
        if resp.clicked() && why.is_none() {
            ask = Some(match part {
                Some(p) => Ask::LoopPart(t.path.clone(), p),
                None => Ask::LoopTake(t.path.clone()),
            });
        }
    }
    let kr = mr.intersect(clip);
    if kr.is_positive() {
        let what = format!("Name, find or delete {}", t.title());
        let resp = page.control(
            cx.ui,
            kr,
            ("take-more", i),
            &what,
            Sense::click(),
            (WidgetType::Button, None),
        );
        let this = page.menu.is_some_and(|m: Menu| m.which == Which::Take)
            && page.shelf.menu.as_ref() == Some(&t.path);
        parts::key(&cx.p, mr, dots, Mark::None, Key::Quiet, St::of(&resp).on(this));
        if resp.clicked() {
            page.shelf.menu = Some(t.path.clone());
            ask = Some(Ask::Menu(Which::Take, mr));
        }
    }
    ask
}

/// A take's playing as a picture: a click goes there, a drag marks the part to loop.
fn picture(page: &mut Page, cx: &mut Cx, t: &Take, r: Rect, clip: Rect) -> Option<Ask> {
    let seconds = t.seconds?;
    let ctx = cx.ctx().clone();
    let tiny = Type::Tiny.style(look::CAPTION);
    let p = page.takes.playing().filter(|p| p.path == t.path);
    // its time at its left, its length at its right
    let tw = text::width(&ctx, "00:00", tiny).max(text::width(&ctx, &clock(seconds), tiny)) + px(8.0);
    let w = Rect::from_min_max(pos2(r.min.x + tw, r.min.y), pos2(r.max.x - tw, r.max.y));
    let mid = w.center().y;
    let at = p.as_ref().map_or(0.0, |p| p.at);
    text::draw(
        &cx.p,
        &clock(at),
        pos2(r.min.x, mid),
        Align2::LEFT_CENTER,
        tiny,
        None,
    );
    text::draw(
        &cx.p,
        &t.length(),
        pos2(r.max.x, mid),
        Align2::RIGHT_CENTER,
        tiny,
        None,
    );
    parts::well(&cx.p, w);
    let hit = w.intersect(clip);
    if !hit.is_positive() {
        return None;
    }
    let says = format!(
        "{} of {}: click to go there, drag to mark a part",
        clock(at),
        t.length()
    );
    let resp = page.control(
        cx.ui,
        hit,
        "take-picture",
        &says,
        Sense::click_and_drag(),
        (WidgetType::Slider, None),
    );
    let inside = w.shrink2(vec2(px(5.0), px(6.0)));
    let x_of = |s: f64| inside.min.x + (s / seconds) as f32 * inside.width();
    let s_of = |x: f32| f64::from(((x - inside.min.x) / inside.width()).clamp(0.0, 1.0)) * seconds;
    let mut ask = None;
    // the part
    if let Some(pos) = resp.interact_pointer_pos() {
        if resp.drag_started() {
            // (from where it was pressed, not from where it was clear that it's a drag)
            let from = ctx.input(|i| i.pointer.press_origin()).unwrap_or(pos);
            page.shelf.from = Some(s_of(from.x));
        }
        if let Some(a) = page.shelf.from.filter(|_| resp.dragged()) {
            let b = s_of(pos.x);
            page.shelf.part = ((a - b).abs() >= SHORTEST).then(|| a.min(b)..a.max(b));
        }
        if resp.clicked() {
            ask = Some(Ask::SeekTake(t.path.clone(), s_of(pos.x)));
        }
    }
    if resp.drag_stopped() {
        page.shelf.from = None;
    }
    if let (true, by @ (-1 | 1)) = (resp.has_focus(), keys::by(&ctx)) {
        ask = Some(Ask::SeekTake(t.path.clone(), at + 5.0 * f64::from(by)));
    }
    if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::Text);
    }
    let part = page.shelf.part.clone();
    if let Some(s) = &part {
        let m = Rect::from_min_max(
            pos2(x_of(s.start), w.min.y + px(1.0)),
            pos2(x_of(s.end), w.max.y - px(1.0)),
        );
        cx.p.rect_filled(m, CornerRadius::ZERO, look::white(0x1c));
        for x in [m.min.x, m.max.x] {
            cx.p.vline(x, m.y_range(), egui::Stroke::new(px(1.0), look::LINE_3));
        }
    }
    // the bars (as many of them as there's room for)
    let peaks = page.shelf.wave.as_ref().map(Wave::peaks).unwrap_or_default();
    let most = peaks.iter().fold(0.02f32, |a, b| a.max(*b));
    let n = ((inside.width() / px(3.0)) as usize).clamp(1, BARS);
    let step = inside.width() / n as f32;
    let head = p.as_ref().map(|p| x_of(p.at));
    for i in 0..n {
        let (a, b) = (i * BARS / n, ((i + 1) * BARS / n).max(i * BARS / n + 1));
        if b > peaks.len() {
            break;
        }
        let v = peaks[a..b].iter().fold(0.0f32, |a, b| a.max(*b)) / most;
        let x = inside.min.x + step * (i as f32 + 0.5);
        let s = f64::from(x - inside.min.x) / f64::from(inside.width()) * seconds;
        let lit = part.as_ref().is_none_or(|p| p.contains(&s));
        let ink = match (lit, head.is_some_and(|h| x <= h)) {
            (true, true) => look::TEXT,
            (true, false) => look::CAPTION,
            _ => look::FAINT.gamma_multiply(0.6),
        };
        let half = (0.5 * inside.height() * v.powf(0.7)).max(px(0.5));
        let bar = Rect::from_center_size(pos2(x, mid), vec2(step * 0.6, 2.0 * half));
        cx.p.rect_filled(bar, CornerRadius::ZERO, ink);
    }
    if let Some(x) = head {
        cx.p.vline(
            x,
            w.shrink(px(2.0)).y_range(),
            egui::Stroke::new(px(1.5), look::TEXT),
        );
    }
    // the mark can be taken away
    if let Some(s) = part {
        let c = pos2(
            (x_of(s.end) - px(11.0)).max(w.min.x + px(11.0)),
            w.min.y + px(11.0),
        );
        let b = Rect::from_center_size(c, vec2(px(20.0), px(20.0))).intersect(clip);
        if b.is_positive() {
            let resp = page.control(
                cx.ui,
                b,
                "take-unmark",
                "Take the mark away",
                Sense::click(),
                (WidgetType::Button, None),
            );
            let ink = if resp.hovered() { look::TEXT } else { look::TEXT_2 };
            cx.p.circle_filled(c, px(8.0), look::PANEL);
            qrs_ui::icons::icon(&cx.p, Icon::X, c, px(8.0), ink);
            cx.tip(&resp, true, || Tip::new("Take the mark away"));
            if resp.clicked() {
                page.shelf.part = None;
                ask = None;
            }
        }
    } else if !resp.dragged() {
        cx.tip(&resp, true, || {
            Tip::new("Click to go there. Drag along it to loop only that part")
        });
    }
    ask
}

/// Before a take is deleted: what goes, and that it doesn't come back.
pub(super) fn question(page: &mut Page, cx: &mut Cx, area: Rect) -> Option<Ask> {
    let q = page.takes.asked()?.clone();
    let ctx = cx.ctx().clone();
    let k = look::text_room().max(1.0);
    page.control(
        cx.ui,
        area,
        "delete-under",
        "Deleting a take",
        Sense::click(),
        (WidgetType::Label, None),
    );
    if cx.ui.rect_contains_pointer(area) {
        ctx.set_cursor_icon(CursorIcon::Default);
    }
    cx.p.rect_filled(area, 0.0, Color32::from_black_alpha(150));
    let (m, h) = (px(22.0), parts::key_h());
    let wide = px(430.0);
    let st = Type::Key.style(look::TEXT_2);
    let lines = text::wrap(&ctx, &q.body, st, wide - 2.0 * m);
    let step = px(20.0) * k;
    let size = vec2(
        wide,
        2.0 * m + px(36.0) * k + step * lines.len() as f32 + px(16.0) + h,
    );
    let r = Rect::from_center_size(pos2(area.center().x, area.min.y + 0.4 * area.height()), size);
    keys::lifted(cx, r);
    let i = r.shrink(m);
    let head = Type::Head.style(look::TEXT);
    let title = text::fit_tipped(&ctx, &q.title, head, i.width());
    text::draw(&cx.p, &title, i.min, Align2::LEFT_TOP, head, None);
    for (j, l) in lines.iter().enumerate() {
        let at = pos2(i.min.x, i.min.y + px(36.0) * k + step * j as f32);
        text::draw(&cx.p, l, at, Align2::LEFT_TOP, st, None);
    }
    let mut ask = None;
    let w = parts::key_w(&ctx, shelf::DELETE, Mark::None);
    let kr = Rect::from_min_size(pos2(i.max.x - w, i.max.y - h), vec2(w, h));
    if page
        .key(
            cx,
            kr,
            "take-delete",
            shelf::DELETE,
            Mark::None,
            Key::Quiet,
            None,
            "Delete the take",
        )
        .clicked()
    {
        ask = Some(Ask::DeleteTake(true));
    }
    let w = parts::key_w(&ctx, shelf::KEEP, Mark::None);
    let kr = Rect::from_min_size(pos2(kr.min.x - px(8.0) - w, kr.min.y), vec2(w, h));
    if page
        .key(
            cx,
            kr,
            "take-keep",
            shelf::KEEP,
            Mark::None,
            Key::Main,
            None,
            "Keep the take",
        )
        .clicked()
    {
        ask = Some(Ask::DeleteTake(false));
    }
    ask
}
