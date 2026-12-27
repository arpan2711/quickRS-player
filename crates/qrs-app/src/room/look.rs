//! The amp room's look as one table (P63.3): every colour, size and time of the room. The room is one art set, dark in
//! every theme (PLAN.md 10), so nothing of it reads the theme's colours; a change of look is a change here.
//!
//! Sizes are the look's own pixels: a pixel of its drawings at 1600 x 900. `px` turns them into points. A window smaller
//! than that keeps them (its text would be too small to read; the layout goes narrow instead), a larger one grows them.

use eframe::egui::{Color32, Id};
use qrs_ui::text::{self, Style};
use qrs_ui::units;

const fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// White at `a` of 255 (a hairline, a top light).
pub const fn white(a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(a, a, a, a)
}

// -- colours ----------------------------------------------------------------------------------------------------------

pub const PAGE: Color32 = c(0x070708);
pub const PANEL: Color32 = c(0x17181a);
/// The strip under the stage that the easy knobs stand on.
pub const DECK: Color32 = c(0x131416);
pub const WELL: Color32 = c(0x0b0b0c);
pub const KEY: Color32 = c(0x232427);
pub const KEY_HOT: Color32 = c(0x2d2e32);
pub const KEY_DOWN: Color32 = c(0x1b1c1e);

pub const TEXT: Color32 = c(0xf0efeb);
pub const TEXT_2: Color32 = c(0xc4c3be);
/// Quiet words: captions, second lines.
pub const CAPTION: Color32 = c(0x9a9994);
/// A caption on the floor in front of the gear (lighter: the floor is lit).
pub const CAPTION_FLOOR: Color32 = c(0xb3b2ad);
/// A key that can't be pressed now. Not for reading: under 4.5:1 on purpose.
pub const FAINT: Color32 = c(0x6b6a67);
pub const STAR: Color32 = c(0x8f8e89);

/// The signal's light, and the thin core of its line.
pub const SIGNAL: Color32 = c(0xffd9a3);
pub const SIGNAL_CORE: Color32 = c(0xfff3df);
/// The one amber thing on a page: its main key, or the word "changed".
pub const AMBER: Color32 = c(0xf5b83d);
pub const AMBER_TOP: Color32 = c(0xf8c458);
pub const AMBER_FOOT: Color32 = c(0xeaa92b);
pub const AMBER_INK: Color32 = c(0x1c1300);
/// On, in tune.
pub const GREEN: Color32 = c(0x7ed6a2);
/// Recording, clipping.
pub const RED: Color32 = c(0xff5b4d);

/// A hairline round a panel; a stronger one; one round what is chosen.
pub const LINE: Color32 = white(0x1f);
pub const LINE_2: Color32 = white(0x33);
pub const LINE_3: Color32 = white(0x80);
/// The ring round what the keyboard is on.
pub const FOCUS: Color32 = white(0xd8);

/// The meter's lit and unlit colours: below, near and at the top.
pub const METER_LIT: [Color32; 3] = [SIGNAL, AMBER, RED];
pub const METER_DARK: [Color32; 3] = [c(0x2a2722), c(0x4a3a14), c(0x4a1c17)];

// -- the wall and its lamps (art/G) -----------------------------------------------------------------------------------

/// The wall pictures: this many rows, the wall's first, the rest the floor (`assets/room/wall*.webp`).
pub const PIC_ROWS: f32 = 512.0;
pub const PIC_WALL: f32 = 384.0;
/// How bright each picture's full white is on the page (`art/G/art/layers.json`): the room with its lamps down, then
/// each lamp full up.
pub const PLATE: f32 = 0.102;
pub const PEAK_COVE: f32 = 0.3515;
pub const PEAK_LOW: f32 = 0.4959;
pub const PEAK_ROOM: f32 = 0.3925;
pub const PEAK_SEAM: f32 = 0.9703;

/// The lamps' colours by how driven the sound is: clean (white, a trace warm: look D's own), crunch (warm), heavy (amber). Clean is
/// the wall as the owner chose it (look D).
pub const TINT: [[f32; 3]; 3] = [[1.0, 0.972, 0.925], [1.0, 0.910, 0.812], [1.0, 0.761, 0.557]];
/// The wide lamp's colour, for space: a cool grey blue.
pub const TINT_SPACE: [f32; 3] = [0.808, 0.878, 0.957];
/// The line in the shadow gap while recording.
pub const TINT_REC: [f32; 3] = [0.94, 0.25, 0.18];
/// The lamps' mix (`light::Lamps::of`): the head clean, and how far it goes down for a heavy sound and for space; the
/// foot at its fullest; the wide lamp dry and washed.
pub const COVE: (f32, f32, f32) = (1.0, 0.76, 0.60);
pub const LOW: f32 = 0.80;
pub const ROOM: (f32, f32) = (0.03, 0.74);
/// A piece that is off, and one that isn't used, stand in this much of the light.
pub const OFF_LIGHT: f32 = 0.36;
/// How strong that line's light is, and the line itself.
pub const REC_GLOW: f32 = 0.42;
pub const REC_LINE: f32 = 1.0;

/// Where the wall's joints are: two uprights (of the width), one level (of the wall's height).
pub const JOINTS_X: [f32; 2] = [0.268, 0.732];
pub const JOINT_Y: f32 = 0.2838;

// -- the stage (the look's pixels) -------------------------------------------------------------------------------------

/// The floor in front of the gear: this much of the stage's height, never under or over (narrow, wide, most), and
/// this much of it again behind the gear, up to the wall's foot.
pub const FLOOR: (f32, [f32; 3]) = (0.155, [64.0, 80.0, 190.0]);
pub const FLOOR_BEHIND: f32 = 0.19;
/// The same two of the small chain and of the open piece's view, narrow and wide.
pub const CHAIN_FLOOR: [(f32, f32); 2] = [(40.0, 7.0), (50.0, 9.0)];
pub const PIECE_FLOOR: [(f32, f32); 2] = [(46.0, 14.0), (66.0, 22.0)];
/// A second line of names needs this much more floor.
pub const NAME_LINE: f32 = 16.0;
/// The signal line under the gear's feet.
pub const LINE_UNDER: f32 = 4.5;
/// The tallest piece stays this far under the top (narrow, wide).
pub const HEADROOM: [f32; 2] = [10.0, 18.0];
/// The dark gap at the wall's foot.
pub const GAP: f32 = 6.0;
/// Between two pieces: at least, and with room to spare at most (narrow, wide).
pub const PIECE_GAP: [(f32, f32); 2] = [(24.0, 56.0), (30.0, 76.0)];
/// From the stage's side to the first piece: GUITAR or OUT is in there (narrow, wide).
pub const SIDE: [f32; 2] = [52.0, 70.0];

// -- times (seconds) --------------------------------------------------------------------------------------------------

/// The light goes over to a new rig.
pub const GLIDE: f32 = 2.4;
/// The light follows a knob: its time constant.
pub const FOLLOW: f32 = 0.18;
/// The room wakes at a note (time constant), waits this long after the last, and settles (time constant).
pub const WAKE: f32 = 0.5;
pub const QUIET: f32 = 8.0;
pub const DOZE: f32 = 5.0;
/// A guitar louder than this (peak, 0 to 1: about -28 dB) is somebody playing.
pub const HEARD: f32 = 0.04;
/// The lamps while the room dozes.
pub const DOZE_LEVEL: f32 = 0.62;
/// The lamps come up on arriving (after a breath), and go down on leaving.
pub const ARRIVE_WAIT: f32 = 0.05;
pub const ARRIVE: f32 = 0.32;
pub const LEAVE: f32 = 0.18;
/// The recording line comes on, and goes off.
pub const REC_ON: f32 = 1.2;
pub const REC_OFF: f32 = 0.6;
/// Any of those with "Less motion": a plain fade.
pub const CALM: f32 = 0.09;
/// Frames while the room settles: too slow a change to need more.
pub const DOZE_FRAME: f32 = 0.066;

/// The signal: from GUITAR to OUT, up with a note, down after it.
pub const TRANSIT: f32 = 1.8;
pub const SIGNAL_UP: f32 = 0.010;
pub const SIGNAL_DOWN: f32 = 0.28;
/// The line steps round a piece switched off; a new piece's foot catches its light once.
pub const STEP_ROUND: f32 = 0.09;
pub const CATCH: f32 = 0.30;

// -- sizes (the look's pixels) ----------------------------------------------------------------------------------------

/// A window narrower than this is laid out narrow (`narrow`).
pub const NARROW: f32 = 1150.0;
pub const RADIUS: f32 = 6.0;
pub const RADIUS_KEY: f32 = 4.0;
/// The knob's cap on the page's easy row, and in a narrow window.
pub const KNOB: f32 = 46.0;
pub const KNOB_NARROW: f32 = 36.0;
pub const JACK: f32 = 44.0;
pub const JACK_NARROW: f32 = 36.0;
pub const RING: f32 = 18.0;
/// The signal line at its fullest, whole height; in the small chain.
pub const LINE_TALL: f32 = 14.0;
pub const LINE_TALL_CHAIN: f32 = 9.0;

/// Physical pixels to one of the look's: 1 up to 1600 x 900, then as the window grows.
fn unit(scale: f64) -> f64 {
    const AT_900: f64 = 900.0 / 820.0; // (`units::scale` at 1600 x 900)
    (scale / AT_900).max(1.0)
}

/// `n` of the look's pixels in points, on whole physical pixels (at least one, for a line).
pub fn px(n: f32) -> f32 {
    let s = units::scale();
    if s <= 0.0 {
        return n;
    }
    let v = (n as f64 * unit(s)).round();
    let v = if v == 0.0 && n > 0.0 { 1.0 } else { v };
    (v / s) as f32
}

/// Points as the look's pixels (`px` the other way, unrounded).
pub fn of_points(v: f32) -> f32 {
    let s = units::scale();
    if s <= 0.0 {
        return v;
    }
    (v as f64 * s / unit(s)) as f32
}

/// Whether a page `w` points wide is laid out narrow.
pub fn narrow(w: f32) -> bool {
    of_points(w) < NARROW
}

/// A type size. (A hair over: `text` rounds down to whole pixels.)
fn type_size(n: f32) -> f32 {
    let s = units::scale();
    if s <= 0.0 {
        return n;
    }
    ((n as f64 * unit(s) + 0.02) / s) as f32
}

/// The room's text. Nothing in it is smaller than 11.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    /// The rig's name.
    Title,
    /// A panel's heading, the open piece's name.
    Head,
    /// A list row's or a card's name.
    Name,
    /// A key's words, a piece's name on the floor.
    Key,
    /// A second line, a description.
    Small,
    /// The smallest: a knob's "Gemini: Volume".
    Tiny,
    /// Engraved capitals: GUITAR, PEDAL, TUNER (give it capitals).
    Caps,
    /// A number beside its control.
    Number,
    /// The small numbers on a scale.
    Scale,
    /// The tuner's note.
    Note,
}

impl Type {
    pub fn style(self, color: Color32) -> Style {
        let (size, weight) = match self {
            Type::Title => (20.0, 800),
            Type::Head => (17.0, 800),
            Type::Name => (14.0, 800),
            Type::Key => (13.0, 700),
            Type::Small => (12.0, 600),
            Type::Tiny => (11.0, 600),
            Type::Caps => (12.0, text::CAPTION),
            Type::Number => (13.0, text::MONO),
            Type::Scale => (11.0, text::MONO),
            Type::Note => (22.0, 800),
        };
        let st = Style::new(type_size(size), weight, color);
        if self == Type::Caps { st.tracked(0.13) } else { st }
    }
}

/// How much taller than their design boxes with words in them have to be for the text size asked for (1 at 100 %).
pub fn text_room() -> f32 {
    text::text_size() as f32 / 100.0
}

/// An id of the room's.
pub fn id(of: impl std::hash::Hash + std::fmt::Debug) -> Id {
    Id::new(("amp-room-look", of))
}

#[cfg(test)]
/// WCAG contrast of two opaque colours.
pub fn contrast(a: Color32, b: Color32) -> f64 {
    let l = |c: Color32| {
        let f = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    };
    let (a, b) = (l(a), l(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_can_be_read_on_what_it_stands_on() {
        for on in [PAGE, PANEL, DECK, WELL, KEY, KEY_HOT, KEY_DOWN] {
            for ink in [TEXT, TEXT_2, CAPTION, CAPTION_FLOOR] {
                let k = contrast(ink, on);
                assert!(k >= 4.5, "{ink:?} on {on:?}: {k:.2}");
            }
        }
        for ink in [AMBER, GREEN, RED, STAR] {
            assert!(
                contrast(ink, PANEL) >= 4.5,
                "{ink:?}: {:.2}",
                contrast(ink, PANEL)
            );
        }
        assert!(contrast(AMBER_INK, AMBER_FOOT) >= 4.5);
    }

    /// The look keeps its drawn size down to the smallest window and grows with a big one; no type under 11 pixels.
    #[test]
    fn sizes_hold_in_a_small_window_and_grow_in_a_big_one() {
        let at = |w: f64, h: f64, f: &dyn Fn(f64)| {
            let s = (w / 1400.0).min(h / 820.0).clamp(0.7, 2.2);
            units::with_scale(s, || f(s))
        };
        let px_of = |v: f32, s: f64| (v as f64 * s).round() as i32;
        at(980.0, 574.0, &|s| {
            assert_eq!(px_of(px(100.0), s), 100);
            assert!(narrow((980.0 / s) as f32));
        });
        at(1600.0, 900.0, &|s| {
            assert_eq!(px_of(px(100.0), s), 100);
            assert_eq!(px_of(px(0.3), s), 1, "a line never vanishes");
            assert!(!narrow((1600.0 / s) as f32));
        });
        at(2560.0, 1440.0, &|s| assert_eq!(px_of(px(100.0), s), 160));
        let all = [
            Type::Title,
            Type::Head,
            Type::Name,
            Type::Key,
            Type::Small,
            Type::Tiny,
            Type::Caps,
            Type::Number,
            Type::Scale,
            Type::Note,
        ];
        for (w, h) in [(980.0, 574.0), (1366.0, 768.0), (1600.0, 900.0), (2560.0, 1440.0)] {
            at(w, h, &|s| {
                for t in all {
                    let q = text::quantize(t.style(TEXT).size, s as f32) as f64 * s;
                    assert!(q > 10.99, "{t:?} at {w}x{h}: {q}");
                }
            });
        }
    }
}
