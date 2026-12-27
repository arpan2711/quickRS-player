//! The numbers behind the page's foot: the rig's noise gate, whether it hisses, and the volume's slider.

use qrs_audio::board;

use super::RoomView;
use crate::state::AppState;

/// The board's noise gate: the first "gate" block (its index).
pub(super) fn gate_of(b: &board::Board) -> Option<usize> {
    b.blocks.iter().position(|x| x.def().id == "gate")
}

pub(super) fn gate_model() -> usize {
    board::catalog::find("gate").unwrap_or(0)
}

/// Over this many dB of hiss gain (`board::hiss_gain_db`) a board hisses audibly between notes: the strip offers its
/// gate (P38.2). The song tones get a gate from the same figure (`rs_gear::board_keyed`).
pub const HISS_HINT_DB: f32 = board::GATE_HISS_DB;

/// How much louder a board makes an idle input's hiss (dB), measured off the UI thread (a NAM board takes a moment);
/// None until it's known. The last board's figure is kept.
pub fn hiss_gain(b: &board::Board) -> Option<f32> {
    use std::sync::Mutex;
    static HISS: Mutex<Option<(String, Option<f32>)>> = Mutex::new(None);
    let sig = b.to_json().to_string();
    let mut g = HISS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((s, v)) = g.as_ref()
        && *s == sig
    {
        return *v;
    }
    *g = Some((sig.clone(), None));
    let b = b.clone();
    std::thread::spawn(move || {
        let v = board::hiss_gain_db(&b);
        let mut g = HISS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((s, slot)) = g.as_mut()
            && *s == sig
        {
            *slot = Some(v);
        }
    });
    None
}

/// Whether to offer the gate: the board hisses between notes and no gate is on.
pub(super) fn hissy(b: &board::Board) -> Option<f32> {
    if b.blocks.iter().any(|x| x.on && x.def().id == "gate") {
        return None;
    }
    hiss_gain(b).filter(|g| *g > HISS_HINT_DB)
}

/// Where a level sits on the OUTPUT slider (0-200 %, 100 % in the middle).
pub(super) fn output_frac(g: f32) -> f32 {
    (g / crate::volume::GUITAR_MAX).clamp(0.0, 1.0)
}

/// The level at a place on the OUTPUT slider.
pub(super) fn output_level(frac: f32) -> f32 {
    crate::volume::level(frac * crate::volume::GUITAR_MAX, crate::volume::GUITAR_MAX)
}

/// The guitar's output level (the engine's guitar gain, config.json `guitar_volume`: the player's GUITAR knob,
/// 0-200 %).
pub(super) fn set_output(room: &mut RoomView, st: &mut AppState, g: f32) {
    let g = crate::volume::level(g, crate::volume::GUITAR_MAX);
    if let Some(e) = room.rack.engine() {
        e.set_guitar_gain(g);
    }
    st.config.set("guitar_volume", serde_json::json!(g));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P57.5: the OUTPUT slider covers the guitar's whole range: a level over 100 % stays where it is (it used to be
    /// clamped to 100 %, so touching the slider took a 150 % guitar down).
    #[test]
    fn the_rooms_output_keeps_a_level_over_100() {
        for g in [0.0, 0.35, 0.8, 1.0, 1.5, 2.0] {
            let f = output_frac(g);
            assert!((0.0..=1.0).contains(&f), "{g}: {f}");
            assert!(
                (output_level(f) - g).abs() < 1e-6,
                "{g} came back as {}",
                output_level(f)
            );
        }
        assert!(output_frac(1.5) < 1.0, "150 % isn't at the end");
        assert_eq!(output_frac(1.0), 0.5, "100 % in the middle, at the tick");
        assert_eq!(output_level(1.0), 2.0);
        assert_eq!(crate::volume::level(3.0, crate::volume::GUITAR_MAX), 2.0);
    }

    /// P57.5 / D730: the room's OUTPUT and the player's GUITAR knob are one level on one scale: the same place
    /// along their travel, and the same words.
    #[test]
    fn the_room_and_the_footer_say_the_same_level() {
        for g in [0.0f32, 0.5, 0.8, 1.0, 1.37, 2.0] {
            // the footer's knob turns g / GUITAR_MAX of its way (`PlayerView::dial_value("gvol")`)
            assert_eq!(output_frac(g), g / crate::volume::GUITAR_MAX);
            assert_eq!(
                crate::volume::pct(output_level(output_frac(g))),
                crate::volume::pct(g)
            );
        }
        assert_eq!(crate::volume::pct(1.5), "150%");
    }
}
