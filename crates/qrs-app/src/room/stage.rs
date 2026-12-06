//! The room's shared pieces (P37.1): the big knob the quick controls use, a shelf cell (`Entry`), a capture's
//! family, the open unit's wheel places.

use eframe::egui;
use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, pos2};
use qrs_audio::board::{Block, Unit};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;

use super::RoomView;
use crate::state::AppState;

/// Where the wheel turns something of the room's: (where, block, knob).
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub rect: Rect,
    pub uid: u32,
    pub knob: usize,
}

/// A big knob (the selected card's): its scale as an arc, the value's arc in the accent, a black cap and its
/// pointer; the name above (in at most `name_w`, its column), the value under.
#[allow(clippy::too_many_arguments)]
pub(super) fn big_knob(
    p: &Painter,
    c: Pos2,
    r: f32,
    u: f32,
    name: &str,
    value: &str,
    name_w: f32,
    hot: bool,
    held: bool,
) {
    let th = t();
    if hot {
        p.circle_filled(c, r + px(16.0), th.accent.gamma_multiply(0.07));
    }
    let arc = |a0: f32, a1: f32, col: Color32| {
        let n = 32;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
                pos2(c.x + (r + px(9.0)) * a.sin(), c.y - (r + px(9.0)) * a.cos())
            })
            .collect();
        p.add(egui::Shape::line(pts, Stroke::new(px(4.0), col)));
    };
    arc(-135.0, 135.0, th.track);
    let a = -135.0 + 270.0 * u.clamp(0.0, 1.0);
    if u > 0.004 {
        arc(-135.0, a, th.accent);
    }
    // the knob pack's pedal black, the room in it (P34.8)
    qrs_ui::knobs::knob_in(
        p,
        c,
        2.0 * r,
        u,
        qrs_ui::knobs::Scale {
            ticks: false,
            ..Default::default()
        },
        Some(qrs_ui::knobs::KnobStyle::Pedal),
        qrs_ui::glass::State::of(hot, held),
    );
    text::caps(
        p,
        name,
        pos2(c.x, c.y - r - px(22.0)),
        10.5,
        th.caption,
        Align2::CENTER_CENTER,
        // (its column, not three radii: a small knob cut "EFFECTS" to "EFFEC…", P54.15)
        Some(name_w.max(r * 3.2)),
    );
    text::draw(
        p,
        value,
        pos2(c.x, c.y + r + px(25.0)),
        Align2::CENTER_CENTER,
        Style::new(15.0, 800, th.text),
        Some(r * 3.4),
    );
}

/// A cell on the shelf: one of our models, or one of your captures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Entry {
    Model(usize),
    Capture(u32),
}

impl Entry {
    pub(super) fn key(self) -> (usize, u32) {
        match self {
            Entry::Model(m) => (m, 0),
            Entry::Capture(id) => (usize::MAX, id),
        }
    }

    /// The block it adds (a capture: its file model with the capture on it).
    pub(super) fn block(self) -> Block {
        match self {
            Entry::Model(m) => Block::new(m),
            Entry::Capture(id) => {
                let kind = crate::captures::with(|l| l.get(id).map(|i| i.kind))
                    .unwrap_or(crate::captures::Kind::Nam);
                let mut b = Block::of(kind.model()).expect("file model");
                b.set_asset(id);
                b
            }
        }
    }
}

/// The wheel over a knob of the selected card.
pub fn wheel(room: &mut RoomView, st: &mut AppState, pos: Pos2, notches: f32, shift: bool) -> bool {
    let Some(s) = room.spots.iter().rev().find(|s| s.rect.contains(pos)).copied() else {
        return false;
    };
    let b = room.rack.board_now(st);
    let Some(i) = b.index_of(s.uid) else { return false };
    let blk = b.blocks[i];
    let Some(kd) = blk.def().knobs.get(s.knob) else {
        return false;
    };
    let v = match kd.unit {
        Unit::Choice(c) => (blk.v[s.knob] + notches.signum()).rem_euclid(c.len() as f32),
        _ => kd.from_u(kd.to_u(blk.v[s.knob]) + notches * if shift { 0.005 } else { 0.025 }),
    };
    room.rack.set_knob(st, s.uid, s.knob, v);
    room.wheel_at = Some(std::time::Instant::now());
    true
}
