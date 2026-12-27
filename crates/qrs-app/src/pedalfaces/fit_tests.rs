//! P37.13: every model's open unit drawn headless at the room's sizes, and what it draws checked: no two controls on
//! top of each other, no label over another label or over a control, everything inside the face it's given.

use eframe::egui;
use egui::{Context, LayerId, Pos2, Rect, Shape, vec2};
use qrs_audio::board::Block;
use qrs_audio::board::catalog::MODELS;

use super::{Detail, Hot, Layout, draw, layout};

/// What a face drew: its control rects (knob discs, faders, switches) and its text boxes (glyphs' boxes, a little
/// inside the line box so two rows of small print may touch).
pub(crate) struct Drawn {
    pub l: Layout,
    pub controls: Vec<(usize, Rect)>,
    pub texts: Vec<(String, Rect)>,
}

fn collect(shape: &Shape, out: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
        Shape::Text(t) if t.angle.abs() < 1e-3 => {
            let r = t.galley.rect.translate(t.pos.to_vec2());
            let txt = t.galley.job.text.clone();
            if !txt.trim().is_empty() && r.width() > 0.5 {
                // (the line box carries the ascent and descent; the glyphs sit in about its middle 70%)
                out.push((txt, r.shrink2(vec2(0.5, r.height() * 0.15))));
            }
        }
        _ => {}
    }
}

/// Every pedal, rack unit and graphic EQ of ours has a face drawn for it: one without is the plain silver unit
/// (P62.12: the generic faces under it went).
#[test]
fn every_model_has_its_own_face() {
    use super::{Family, family};
    for m in MODELS.iter().filter(|m| !m.file) {
        assert!(family(m) != Family::Silver, "{} has no face of its own", m.id);
    }
}

/// Draw `b` in `r` (Full detail) on a headless context and return what went where.
pub(crate) fn drawn(ctx: &Context, b: &Block, r: Rect) -> Drawn {
    let l = layout(b, r, Detail::Full);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(4000.0, 3000.0))),
        ..Default::default()
    };
    let mut texts = Vec::new();
    let mut out = ctx.run_ui(input, |ui| {
        let p = ui.ctx().layer_painter(LayerId::background());
        draw(&p, r, b, &l, Detail::Full, Hot::default());
    });
    out.textures_delta.clear();
    for cs in &out.shapes {
        collect(&cs.shape, &mut texts);
    }
    let mut controls: Vec<(usize, Rect)> = l
        .knobs
        .iter()
        .chain(&l.extra)
        .map(|&(k, c, d)| (k, Rect::from_center_size(c, vec2(d, d))))
        .collect();
    controls.extend(l.faders.iter().copied());
    controls.extend(l.choices.iter().copied());
    Drawn { l, controls, texts }
}

/// The overlap of two rects (zero when they only touch).
pub(crate) fn overlap(a: Rect, b: Rect) -> f32 {
    let i = a.intersect(b);
    if i.width() <= 0.75 || i.height() <= 0.75 {
        0.0
    } else {
        i.area()
    }
}

/// What's wrong with a drawn face in `r`: each problem in words.
pub(crate) fn problems(id: &str, d: &Drawn, r: Rect) -> Vec<String> {
    let mut bad = Vec::new();
    let inside = r.expand(1.0);
    for (i, &(k, a)) in d.controls.iter().enumerate() {
        if !inside.contains_rect(a) {
            bad.push(format!("{id}: control {k} {a:?} outside the face {r:?}"));
        }
        for &(k2, b) in &d.controls[i + 1..] {
            if overlap(a, b) > 0.0 {
                bad.push(format!("{id}: controls {k} and {k2} overlap"));
            }
        }
    }
    for (i, (s, a)) in d.texts.iter().enumerate() {
        if !inside.contains_rect(*a) {
            bad.push(format!("{id}: \"{s}\" {a:?} outside the face {r:?}"));
        }
        for (s2, b) in &d.texts[i + 1..] {
            // (a word printed twice a hair apart is an emboss: its shadow or its light)
            let emboss = s == s2 && overlap(*a, *b) > 0.6 * a.area().min(b.area());
            // (a skirted knob's own numbers turn with it, round its edge)
            let skirt = d.l.knobs.iter().any(|&(_, c, dd)| {
                let k = Rect::from_center_size(c, vec2(dd, dd) * 1.15);
                k.contains_rect(*a) && k.contains_rect(*b)
            });
            if !emboss && !skirt && overlap(*a, *b) > 0.0 {
                bad.push(format!("{id}: \"{s}\" and \"{s2}\" collide"));
            }
        }
        // a label on a knob's disc (a segmented switch holds its own words)
        for &(k, c, dd) in d.l.knobs.iter().chain(&d.l.extra) {
            let disc = Rect::from_center_size(c, vec2(dd, dd) * 0.8);
            // (numbers printed on a knob's own skirt are part of it)
            let on_skirt = Rect::from_center_size(c, vec2(dd, dd) * 1.15).contains_rect(*a);
            if !on_skirt && overlap(*a, disc) > 0.0 {
                bad.push(format!("{id}: \"{s}\" over knob {k}"));
            }
        }
    }
    bad
}

pub(crate) fn ctx() -> Context {
    let ctx = Context::default();
    qrs_ui::text::install(&ctx);
    ctx
}

/// Every model as the room's open piece, at the sizes it's drawn at there (`stand::alone`: one and a half times its own
/// size, down to 1.29 for a wide amp in the smallest window): nothing overlaps, nothing outside.
#[test]
fn every_open_unit_is_clean_at_every_size() {
    let ctx = ctx();
    let mut bad = Vec::new();
    for (m, def) in MODELS.iter().enumerate() {
        let b = Block::new(m);
        for k in [1.25, 1.35, 1.5] {
            let r = Rect::from_min_size(Pos2::new(40.0, 30.0), super::unit_size(&b) * k);
            let d = drawn(&ctx, &b, r);
            bad.extend(problems(def.id, &d, r).into_iter().map(|s| format!("{k}: {s}")));
        }
    }
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
}

/// P61 R3: a unit's small picture in the catalogue has no print too small to be letters (Grin Fuzz's names came out
/// 2.8 px high at 980x574), whichever way it's printed: straight, turned, or a name fitted to its room.
#[test]
fn a_small_picture_has_no_smudges_for_print() {
    fn sizes(shape: &Shape, out: &mut Vec<(String, f32)>) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| sizes(s, out)),
            Shape::Text(t) => {
                let j = &t.galley.job;
                out.extend(j.sections.iter().map(|s| (j.text.clone(), s.format.font_id.size)));
            }
            _ => {}
        }
    }
    let ctx = ctx();
    let mut small = Vec::new();
    for (i, m) in MODELS.iter().enumerate() {
        let b = Block::new(i);
        let r = Rect::from_min_size(Pos2::new(20.0, 20.0), vec2(110.0, 80.0));
        for _ in 0..2 {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                let l = layout(&b, r, Detail::Full);
                let p = ui.ctx().layer_painter(LayerId::background());
                draw(&p, r, &b, &l, Detail::Full, Hot::default());
            });
            out.textures_delta.clear();
            small.clear();
            out.shapes.iter().for_each(|s| sizes(&s.shape, &mut small));
        }
        small.retain(|s| (s.1 < super::SMUDGE_PX || s.0.contains('\u{2026}')) && !s.0.trim().is_empty());
        assert!(small.is_empty(), "{}: {small:?}", m.id);
    }
}

/// P61 R4: an added knob is never larger than the unit's own, and the bracket's arm starts at the unit (Top Shelf's
/// hung in the air at the sizes where rounding put the body's edge a hair outside the face).
#[test]
fn an_added_knob_is_the_quieter_one_and_its_bracket_holds_on() {
    let mut seen = 0;
    for (i, m) in MODELS.iter().enumerate() {
        let b = Block::new(i);
        for n in 0..60 {
            let r = Rect::from_min_size(
                Pos2::new(33.3, 21.7),
                super::unit_size(&b) * (0.7 + 0.031 * n as f32),
            );
            let l = layout(&b, r, Detail::Full);
            if l.extra.is_empty() {
                continue;
            }
            let own = l.knobs.iter().map(|k| k.2).fold(0.0, f32::max);
            assert!(
                own == 0.0 || l.extra.iter().all(|k| k.2 <= own + 0.01),
                "{}",
                m.id
            );
            if super::family(m) == super::Family::Pedal && l.panel.is_positive() {
                assert_eq!(super::standing_in(&b, r), l.panel, "{} at {n}", m.id);
                seen += 1;
            }
        }
    }
    assert!(seen > 0);
}

/// P63.6: a small face names every knob or none. Some named and some not looked broken (the Gemini on the stage: VOL TREB
/// _ BASS _ _ INT).
#[test]
fn a_small_face_names_every_knob_or_none() {
    let ctx = ctx();
    let mut bad = Vec::new();
    let (mut named, mut bare) = (0, 0);
    for (i, m) in MODELS.iter().enumerate() {
        if m.file || matches!(super::family(m), super::Family::Cab) {
            continue;
        }
        let b = Block::new(i);
        let size = super::board_size(&b);
        for n in 0..28 {
            let h = 24.0 + 7.0 * n as f32;
            let r = Rect::from_min_size(Pos2::new(20.0, 20.0), size * (h / size.y));
            let mut texts = Vec::new();
            for _ in 0..2 {
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    let l = layout(&b, r, Detail::Board);
                    let p = ui.ctx().layer_painter(LayerId::background());
                    draw(&p, r, &b, &l, Detail::Board, Hot::default());
                });
                out.textures_delta.clear();
                texts.clear();
                out.shapes.iter().for_each(|s| collect(&s.shape, &mut texts));
            }
            // (each knob that has a name on this face, and whether it's printed beside it)
            let l = layout(&b, r, Detail::Board);
            let has: Vec<(String, bool)> = l
                .knobs
                .iter()
                .filter_map(|&(k, c, d)| {
                    let w = match super::pedals::printed(&b, k).or_else(|| super::racks::printed(&b, k)) {
                        Some(w) => w?,
                        None => m.knobs[k].label.to_string(),
                    };
                    let any = [&w, super::abbrev(&w), super::abbrev2(&w)].map(str::to_uppercase);
                    let by = |r: &Rect| r.distance_to_pos(c) < d * 1.5 + 6.0;
                    let there = texts
                        .iter()
                        .any(|t| any.contains(&t.0.to_uppercase()) && by(&t.1));
                    Some((w, there))
                })
                .collect();
            let some = has.iter().filter(|h| h.1).count();
            if some > 0 && some < has.len() {
                bad.push(format!("{} at {h}: {has:?}", m.id));
            }
            *(if some > 0 { &mut named } else { &mut bare }) += 1;
        }
    }
    assert!(named > 0 && bare > 0);
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
}
