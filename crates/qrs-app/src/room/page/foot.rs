//! The page's foot (P63.5): how the guitar comes in, the gate, the tuner, the loop and Record (`takes`), the volume. What's
//! wrong with the guitar is said here, in words, with the key that puts it right.

use eframe::egui::{Align2, CursorIcon, Rect, Sense, WidgetType, pos2, vec2};
use qrs_ui::text;
use qrs_ui::tip::{Gesture, Tip};

use super::look::{self, Type, px};
use super::parts::{self, Key, Mark, St};
use super::{Ask, Cx, Guitar, Page, keys, strip, takes};

/// The gate's key: on, off, or offered because the rig hisses.
fn gate(page: &Page) -> (&'static str, bool, bool) {
    let b = &page.heard;
    let on = strip::gate_of(b).is_some_and(|i| b.blocks[i].on);
    if on {
        ("Noise gate on", true, false)
    } else if strip::hissy(b).is_some() {
        ("Less noise", false, true)
    } else {
        ("Noise gate off", false, false)
    }
}

pub(super) fn draw(page: &mut Page, cx: &mut Cx, r: Rect) -> Option<Ask> {
    let mut ask = None;
    let ctx = cx.ctx().clone();
    let k = look::text_room().max(1.0);
    parts::panel(&cx.p, r);
    let y = r.min.y + cx.n(7.0, 10.0);
    let under = y + px(16.0) * k;
    // (large text: the line over the keys grows, so they stand lower)
    let low = if cx.narrow { px(32.0) * (k - 1.0) } else { 0.0 };
    let mid = r.center().y + low;
    let h = parts::key_h();
    let bass = cx.st.instrument().is_bass();
    let guitar = page.guitar(cx.room, cx.st);

    // the volume, at the right
    let vw = cx.n(96.0, 170.0);
    let v = Rect::from_min_size(
        pos2(r.max.x - cx.n(12.0, 22.0) - vw, mid - px(8.0)),
        vec2(vw, px(30.0)),
    );
    ask = ask.or(volume(page, cx, v, y));
    let right = v.min.x - cx.n(12.0, 26.0);

    // the meter
    let mut x = r.min.x + cx.n(12.0, 22.0);
    let m = Rect::from_min_size(pos2(x, under), vec2(cx.n(124.0, 212.0), cx.n(27.0, 32.0)));
    let cap = parts::caps(
        &cx.p,
        if bass { "YOUR BASS" } else { "YOUR GUITAR" },
        pos2(x, y),
        Align2::LEFT_TOP,
    );
    let (level, peak) = (cx.room.listen.peak_db, cx.room.listen.peak_shown());
    let there = !matches!(guitar, Guitar::None | Guitar::Silent) && peak > -90.0;
    let (level, peak) = if there {
        (level, Some(peak))
    } else {
        (-120.0, None)
    };
    let reads = peak.map_or("\u{2013}".to_string(), |d| format!("{d:.0} dB"));
    text::draw(
        &cx.p,
        &reads,
        pos2(cap.max.x + px(10.0), cap.center().y),
        Align2::LEFT_CENTER,
        Type::Number.style(look::TEXT),
        None,
    );
    parts::meter(&cx.p, m, level, peak, cx.narrow, k < 1.05);
    let hr = Rect::from_min_max(pos2(x, y), m.max);
    let resp = page.control(
        cx.ui,
        hr,
        "foot-meter",
        &format!("Your input: {reads}"),
        Sense::hover(),
        (WidgetType::ProgressIndicator, None),
    );
    if resp.hovered() {
        let tip = crate::inputguard::level_doubt(cx.st).map(|l| l.short().to_string());
        let tip = tip.or_else(|| crate::inputguard::tip(cx.st)).unwrap_or_else(|| "How loud you come in. The top of the light is your hardest note: just short of the red is right".into());
        cx.tip(&resp, true, || Tip::new(tip));
    }
    x = m.max.x + cx.n(12.0, 20.0);

    // what's wrong, or the keys for how it sounds
    let gap = cx.n(8.0, 16.0);
    let mid_w = takes::width(page, cx);
    let tuner_w = cx.n(150.0, 214.0);
    let rule_w = cx.n(12.0, 18.0);
    if guitar == Guitar::Fine {
        let (words, on, hiss) = gate(page);
        // (as wide as its widest words)
        let gate_w = ["Noise gate on", "Noise gate off"]
            .map(|s| parts::key_w(&ctx, s, Mark::None))
            .into_iter()
            .fold(0.0, f32::max);
        let set_w = parts::key_w(&ctx, "Set level", Mark::None);
        let rest = right - x - gate_w - gap - rule_w - tuner_w - gap - mid_w;
        if !cx.narrow && rest > set_w + gap {
            let kr = Rect::from_min_size(pos2(x, mid - 0.5 * h), vec2(set_w, h));
            let resp = page.key(
                cx,
                kr,
                "foot-level",
                "Set level",
                Mark::None,
                Key::Quiet,
                None,
                "Set your input's level",
            );
            cx.tip(&resp, true, || {
                Tip::new("Play for ten seconds and quickRS sets how loud you come in")
            });
            if resp.clicked() {
                ask = Some(Ask::SetLevel("audio_level"));
            }
            x = kr.max.x + gap;
        }
        let kr = Rect::from_min_size(pos2(x, mid - 0.5 * h), vec2(gate_w, h));
        let resp = page.key(
            cx,
            kr,
            "foot-gate",
            words,
            Mark::None,
            Key::Quiet,
            Some(on),
            "Noise gate",
        );
        cx.tip(&resp, true, || match (on, hiss) {
            (true, _) => Tip::new("It shuts out the hiss when you stop playing")
                .how(&[(Gesture::Click, "turn it off")]),
            (_, true) => {
                Tip::new("Hiss when you stop is normal with this much gain. This puts a noise gate on")
            }
            _ => Tip::new("Shuts out the hiss when you stop playing").how(&[(Gesture::Click, "turn it on")]),
        });
        if resp.clicked() {
            ask = Some(Ask::Gate);
        }
        x = kr.max.x + gap;
    } else {
        let (words, key, a) = match guitar {
            Guitar::None => ("No guitar plugged in", "Set it up", Ask::SetLevel("audio")),
            Guitar::Silent => (
                "Nothing heard from your guitar",
                "Set it up",
                Ask::SetLevel("audio"),
            ),
            _ => ("You can't hear your guitar", "Turn it on", Ask::HearGuitar),
        };
        let words = if bass {
            words.replace("guitar", "bass")
        } else {
            words.into()
        };
        let kw = parts::key_w(&ctx, key, Mark::None);
        let st = Type::Key.style(look::TEXT);
        let most = (right - x - kw - px(10.0) - gap - mid_w - gap).max(px(60.0));
        let lines = text::wrap_max(&ctx, &words, st, most.min(cx.n(120.0, 260.0)), 2);
        let step = px(17.0) * k;
        let mut ly = mid - 0.5 * step * (lines.len() as f32 - 1.0);
        let mut w: f32 = 0.0;
        for l in &lines {
            w = w.max(text::draw(&cx.p, l, pos2(x, ly), Align2::LEFT_CENTER, st, None).width());
            ly += step;
        }
        let kr = Rect::from_min_size(pos2(x + w + px(12.0), mid - 0.5 * h), vec2(kw, h));
        let resp = page.key(
            cx,
            kr,
            "foot-fix",
            key,
            Mark::None,
            Key::Main,
            None,
            &format!("{words}: {key}"),
        );
        let muted = guitar == Guitar::Muted;
        cx.tip(&resp, true, || {
            if muted {
                Tip::new("Hear yourself through the rig").keys("M")
            } else {
                Tip::new("Choose where your guitar comes in, in Settings. The page works without it")
            }
        });
        if resp.clicked() {
            ask = Some(a);
        }
        x = kr.max.x + gap;
    }

    // the tuner (with no guitar there's nothing to tune)
    let fits = right - x - rule_w - tuner_w - gap >= mid_w;
    if !matches!(guitar, Guitar::None) && fits {
        parts::rule(&cx.p, pos2(x, r.min.y + px(18.0)), pos2(x, r.max.y - px(18.0)));
        x += rule_w;
        let t = Rect::from_min_size(pos2(x, under), vec2(tuner_w, cx.n(36.0, 42.0)));
        parts::caps(&cx.p, "TUNER", pos2(x, y), Align2::LEFT_TOP);
        let note = cx.room.listen.note().filter(|_| there);
        let name = note
            .as_ref()
            .map_or("Tuner".into(), |n| format!("Tuner: {}, {:+} cents", n.0, n.2));
        parts::tuner(&cx.p, t, note.as_ref().map(|n| (letter(&n.0), n.2 as f32)));
        page.control(
            cx.ui,
            t,
            "foot-tuner",
            &name,
            Sense::hover(),
            (WidgetType::Label, None),
        );
        x = t.max.x + gap;
    }
    // the loop, Record and the takes, in the middle of what's left
    // (and to the right of them, where there's room, the last take)
    let at = (x + 0.36 * (right - x - mid_w)).max(x);
    let t = Rect::from_min_max(pos2(at, r.min.y), pos2(right, r.max.y));
    ask.or(takes::draw(page, cx, t.translate(vec2(0.0, low))))
}

/// A note's letter without its octave.
fn letter(n: &str) -> &str {
    n.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-')
}

/// The guitar's volume: the player's knob of that name, 0 to 200 %.
fn volume(page: &mut Page, cx: &mut Cx, f: Rect, y: f32) -> Option<Ask> {
    let g = match cx.room.rack.engine() {
        Some(e) => e.guitar_gain(),
        None => cx.st.config.f64("guitar_volume", 0.8) as f32,
    };
    let cap = parts::caps(&cx.p, "VOLUME", pos2(f.min.x, y), Align2::LEFT_TOP);
    let reads = crate::volume::pct(g);
    text::draw(
        &cx.p,
        &reads,
        pos2(cap.max.x + px(10.0), cap.center().y),
        Align2::LEFT_CENTER,
        Type::Number.style(look::TEXT),
        None,
    );
    let hit = Rect::from_min_max(pos2(f.min.x - px(8.0), f.min.y), pos2(f.max.x + px(8.0), f.max.y));
    let name = format!("Your volume, {reads}");
    let resp = page.control(
        cx.ui,
        hit,
        "foot-volume",
        &name,
        Sense::click_and_drag(),
        (WidgetType::Slider, None),
    );
    if resp.hovered() || resp.dragged() {
        cx.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    page.wheels.push((hit, keys::Wheel::Volume));
    parts::fader(&cx.p, f, strip::output_frac(g), St::of(&resp));
    let noun = cx.st.instrument().noun();
    cx.tip(&resp, true, || {
        Tip::new(format!("How loud your {noun} is: 100% is as the rig was made"))
            .note("The same as the volume beside a song")
            .how(&[(Gesture::DoubleClick, "100%")])
    });
    if resp.double_clicked() {
        return Some(Ask::Volume(1.0));
    }
    if (resp.dragged() || resp.is_pointer_button_down_on())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let mut u = ((pos.x - f.min.x) / f.width()).clamp(0.0, 1.0);
        // (it catches at 100 %, where the rig was made)
        if (u - 0.5).abs() * f.width() < px(4.0) {
            u = 0.5;
        }
        return Some(Ask::Volume(strip::output_level(u)));
    }
    if resp.drag_stopped() || resp.clicked() {
        return Some(Ask::VolumeSet);
    }
    let by = keys::by(cx.ctx());
    if resp.has_focus() && by != 0 {
        return Some(Ask::Volume(g + 0.05 * by as f32));
    }
    None
}
