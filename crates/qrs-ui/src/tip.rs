//! One hover hint for every control (P57.3, P57.12, D739; new in quickRS). A [`Tip`] is up to three parts on one
//! raised plate: what the thing is (line 1, with key caps for a real shortcut at its right), a quieter note when it
//! needs one, and how to use it as "Verb: result" pairs that [`Tip::how`] writes ("Click: show  ·  Double-click:
//! turn off  ·  Drag: reorder"). Words never go in the key slot: before P57 a usage hint passed there was drawn as
//! one sunken key cap per word (the "indented" look the owner named). [`is_keys`] says what the slot accepts; a
//! debug build stops on anything else, and the app's tests scan the sources for literal key strings.
//!
//! The plate is the one the player and the amp room always drew (`paint::raised`, the Base fill), now left-aligned,
//! padded 12 x 8, at most 360 pt wide (longer lines wrap). [`TipExt::tip`] puts egui widgets' hints (the library,
//! home, Settings) on the same plate in place of egui's own tooltip, so every theme shows one look.

use egui::{Align2, Id, LayerId, Order, Painter, Pos2, Rect, Response, Vec2, pos2, vec2};

use crate::keys::{CapOn, keycap, keycap_width};
use crate::paint::{self, Fill};
use crate::text::{self, Style};
use crate::theme::t;
use crate::units::{px, snap};

/// A gesture a hint's second line names, in the order they are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gesture {
    Click,
    DoubleClick,
    RightClick,
    Drag,
    ShiftDrag,
    Wheel,
}

impl Gesture {
    pub fn word(self) -> &'static str {
        match self {
            Gesture::Click => "Click",
            Gesture::DoubleClick => "Double-click",
            Gesture::RightClick => "Right-click",
            Gesture::Drag => "Drag",
            Gesture::ShiftDrag => "Shift-drag",
            Gesture::Wheel => "Wheel",
        }
    }
}

/// The separator between a hint's gesture pairs (two spaces each side, as the header and HUD write it).
pub const SEP: &str = "  \u{b7}  ";

/// The widest a plate's text runs before it wraps (points).
pub const MAX_W: f32 = 360.0;

/// A hover hint: what it is, an optional note, how to use it, and its keys (real shortcuts only).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tip {
    pub what: String,
    /// A second sentence in caption ink ("Settings › Sound changes it"): context, not a gesture.
    pub note: String,
    /// The gesture line, written by [`Tip::how`].
    pub how: String,
    /// A shortcut as [`crate::keys::keycap`] draws it ("Ctrl Z", "F / Esc", "1-4"); empty for none.
    pub keys: String,
}

impl Tip {
    pub fn new(what: impl Into<String>) -> Tip {
        Tip {
            what: what.into(),
            ..Tip::default()
        }
    }

    /// The shortcut. Only key names: a debug build stops on words ([`is_keys`]).
    pub fn keys(mut self, keys: impl Into<String>) -> Tip {
        let k: String = keys.into();
        debug_assert!(is_keys(&k), "not a shortcut, words go in what/note/how: {k:?}");
        self.keys = k;
        self
    }

    /// The gesture line: "Verb: result" pairs, in [`Gesture`]'s order, results lower case.
    pub fn how(mut self, pairs: &[(Gesture, &str)]) -> Tip {
        self.how = how_line(pairs);
        self
    }

    /// A quieter sentence under line 1.
    pub fn note(mut self, note: impl Into<String>) -> Tip {
        self.note = note.into();
        self
    }

    /// A one-line hint written as parts with " · " between them, its gesture parts ("click: off", "click to clear
    /// it", "double-click: name it") moved to the gesture line in the one grammar, the rest kept as line 1.
    pub fn parse(line: &str) -> Tip {
        let mut what: Vec<&str> = Vec::new();
        let mut how: Vec<(Gesture, String)> = Vec::new();
        for seg in line.split('\u{b7}').map(str::trim).filter(|s| !s.is_empty()) {
            let low = seg.to_lowercase();
            let g = [
                ("double-click: ", Gesture::DoubleClick),
                ("double-click to ", Gesture::DoubleClick),
                ("right-click: ", Gesture::RightClick),
                ("right-click for ", Gesture::RightClick),
                ("click: ", Gesture::Click),
                ("click to ", Gesture::Click),
                ("drag: ", Gesture::Drag),
                ("drag to ", Gesture::Drag),
            ]
            .into_iter()
            .find(|(p, _)| low.starts_with(p));
            match g {
                Some((p, g)) => how.push((g, seg[p.len()..].to_string())),
                None => what.push(seg),
            }
        }
        let pairs: Vec<(Gesture, &str)> = how.iter().map(|(g, s)| (*g, s.as_str())).collect();
        Tip::new(what.join(SEP)).how(&pairs)
    }

    /// A sentence that ends with its shortcut in brackets ("Open a random song (Ctrl+R)"): the words as line 1, the
    /// shortcut as caps. Without one, the sentence as it is.
    pub fn with_keys_in_brackets(line: &str) -> Tip {
        if let Some(head) = line.strip_suffix(')')
            && let Some((what, k)) = head.rsplit_once(" (")
        {
            let k = k.replace('+', " ");
            if is_keys(&k) && !k.trim().is_empty() {
                return Tip::new(what.trim_end()).keys(k);
            }
        }
        Tip::new(line)
    }

    pub fn is_empty(&self) -> bool {
        self.what.is_empty() && self.note.is_empty() && self.how.is_empty()
    }
}

impl From<&str> for Tip {
    fn from(s: &str) -> Tip {
        Tip::new(s)
    }
}

impl From<String> for Tip {
    fn from(s: String) -> Tip {
        Tip::new(s)
    }
}

impl From<&String> for Tip {
    fn from(s: &String) -> Tip {
        Tip::new(s.as_str())
    }
}

/// The gesture pairs as one line: sorted into the gestures' order, "Verb: result" joined by [`SEP`].
pub fn how_line(pairs: &[(Gesture, &str)]) -> String {
    let mut v: Vec<&(Gesture, &str)> = pairs.iter().collect();
    v.sort_by_key(|p| p.0);
    v.iter()
        .map(|(g, r)| format!("{}: {r}", g.word()))
        .collect::<Vec<_>>()
        .join(SEP)
}

/// One key's name as a shortcut may write it: a letter or digit, a symbol key, an arrow, F1-F12, a named key or a
/// modifier.
fn is_key_token(k: &str) -> bool {
    let mut cs = k.chars();
    match (cs.next(), cs.next()) {
        (None, _) => false,
        (Some(c), None) => {
            c.is_ascii_uppercase()
                || c.is_ascii_digit()
                || "=[]\\,.;'`-/+<>?!#*\u{2190}\u{2192}\u{2191}\u{2193}\u{2212}\u{21e7}\u{21b5}\u{232b}\u{2318}\u{2325}\u{21e5}"
                    .contains(c)
        }
        _ => {
            matches!(
                k,
                "Space"
                    | "Esc"
                    | "Escape"
                    | "Tab"
                    | "Enter"
                    | "Return"
                    | "Home"
                    | "End"
                    | "PgUp"
                    | "PgDn"
                    | "PageUp"
                    | "PageDown"
                    | "Del"
                    | "Delete"
                    | "Backspace"
                    | "Ins"
                    | "Ctrl"
                    | "Cmd"
                    | "Shift"
                    | "Alt"
                    | "Option"
                    | "Left"
                    | "Right"
                    | "Up"
                    | "Down"
                    | "Wheel"
            ) || k
                .strip_prefix('F')
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| (1..=12).contains(&n))
                // a range of number keys ("1-4", "7-0")
                || k.split_once('-').is_some_and(|(a, b)| {
                    a.len() == 1 && b.len() == 1 && a.chars().all(|c| c.is_ascii_digit()) && b.chars().all(|c| c.is_ascii_digit())
                })
                // a chord written with pluses ("Ctrl+S", "Ctrl++")
                || (k.contains('+') && {
                    let head = k.strip_suffix("++").unwrap_or(k);
                    head.split('+').filter(|p| !p.is_empty()).all(is_key_token)
                })
        }
    }
}

/// Whether `keys` is a shortcut and nothing else: key names separated by spaces, "/" between alternatives ("F /
/// Esc"). Empty is fine (no keys). Words ("click", "to", "show", "asked once") are not.
pub fn is_keys(keys: &str) -> bool {
    keys.split_whitespace().all(|k| k == "/" || is_key_token(k))
}

/// The plate's lines, laid out: each line's text and style, the text's size, each line's height.
struct Lay {
    lines: Vec<(String, Style)>,
    w: f32,
    h: f32,
    line_h: Vec<f32>,
}

const KEY_SIZE: f32 = 11.0;

fn lay(ctx: &egui::Context, tip: &Tip) -> Lay {
    let th = t();
    let st1 = Style::new(13.0, 700, th.text);
    let st2 = Style::new(11.5, 600, th.caption);
    let keys_w = if tip.keys.is_empty() {
        0.0
    } else {
        keycap_width(ctx, &tip.keys, KEY_SIZE) + px(10.0)
    };
    let max = px(MAX_W);
    let mut lines: Vec<(String, Style)> = Vec::new();
    // line 1 leaves the keys their room; it wraps under them
    let first = text::wrap(ctx, &tip.what, st1, (max - keys_w).max(px(120.0)));
    for l in first {
        lines.push((l, st1));
    }
    for part in [&tip.note, &tip.how] {
        if !part.is_empty() {
            for l in text::wrap(ctx, part, st2, max) {
                lines.push((l, st2));
            }
        }
    }
    let mut w: f32 = 0.0;
    let mut h: f32 = 0.0;
    let mut line_h = Vec::with_capacity(lines.len());
    for (i, (l, st)) in lines.iter().enumerate() {
        let lw = text::width(ctx, l, *st) + if i == 0 { keys_w } else { 0.0 };
        w = w.max(lw);
        let lh = text::line_height(ctx, *st);
        line_h.push(lh);
        h += lh + if i > 0 { px(3.0) } else { 0.0 };
    }
    if lines.is_empty() {
        w = keys_w;
        h = text::line_height(ctx, st1);
    }
    Lay { lines, w, h, line_h }
}

/// The plate's size for `tip` (points).
pub fn size(ctx: &egui::Context, tip: &Tip) -> Vec2 {
    let l = lay(ctx, tip);
    vec2(snap(l.w + px(24.0)), snap(l.h + px(16.0)))
}

/// Draw `tip` on its plate, the plate placed by `anchor` at `pos` and then moved into `area`. Returns the plate.
pub fn draw(p: &Painter, tip: &Tip, pos: Pos2, anchor: Align2, area: Rect) -> Rect {
    let ctx = p.ctx();
    let l = lay(ctx, tip);
    let (w, h) = (snap(l.w + px(24.0)), snap(l.h + px(16.0)));
    let (x, y) = (snap(pos.x), snap(pos.y));
    let x = match anchor.x() {
        egui::Align::Min => x,
        egui::Align::Center => x - snap(w / 2.0),
        egui::Align::Max => x - w,
    };
    let y = match anchor.y() {
        egui::Align::Min => y,
        egui::Align::Center => y - snap(h / 2.0),
        egui::Align::Max => y - h,
    };
    let mut plate = Rect::from_min_size(pos2(x, y), vec2(w, h));
    // (8 clear of the window's edges, D1053; a plate too big for that uses them)
    let area = if area.width() >= w + px(16.0) && area.height() >= h + px(16.0) {
        area.shrink(px(8.0))
    } else {
        area
    };
    let dx = (area.min.x - plate.min.x).max(0.0) + (area.max.x - plate.max.x).min(0.0);
    let dy = (area.min.y - plate.min.y).max(0.0) + (area.max.y - plate.max.y).min(0.0);
    plate = plate.translate(vec2(snap(dx), snap(dy)));
    paint::raised(p, plate, Some(12.0), 4.0, Fill::Base, 0.0);
    let x0 = plate.min.x + px(12.0);
    let mut y = plate.min.y + px(8.0);
    for (i, ((line, st), lh)) in l.lines.iter().zip(&l.line_h).enumerate() {
        if i > 0 {
            y += px(3.0);
        }
        let cy = snap(y + lh / 2.0);
        text::draw(p, line, pos2(x0, cy), Align2::LEFT_CENTER, *st, None);
        if i == 0 && !tip.keys.is_empty() {
            keycap(
                p,
                &tip.keys,
                pos2(plate.max.x - px(12.0), cy),
                Align2::RIGHT_CENTER,
                KEY_SIZE,
                CapOn::Material,
            );
        }
        y += lh;
    }
    if l.lines.is_empty() && !tip.keys.is_empty() {
        keycap(
            p,
            &tip.keys,
            plate.center(),
            Align2::CENTER_CENTER,
            KEY_SIZE,
            CapOn::Material,
        );
    }
    plate
}

/// Draw `tip` for a control at `rect`: centred under it, 6 pt below, above it when that would leave the window; on
/// the tooltip layer, so it's over everything.
pub fn below(ctx: &egui::Context, tip: &Tip, rect: Rect) -> Rect {
    let screen = ctx.content_rect();
    let p = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("qrs-tip")));
    let sz = size(ctx, tip);
    let gap = px(6.0);
    let (pos, anchor) = if rect.max.y + gap + sz.y > screen.max.y {
        (pos2(rect.center().x, rect.min.y - gap), Align2::CENTER_BOTTOM)
    } else {
        (pos2(rect.center().x, rect.max.y + gap), Align2::CENTER_TOP)
    };
    draw(&p, tip, pos, anchor, screen)
}

/// egui widgets' hints on the one plate (in place of `on_hover_text`).
pub trait TipExt {
    /// Show `tip` while the pointer is over this response (not while a drag runs). Returns the response.
    fn tip(self, tip: impl Into<Tip>) -> Response;
}

impl TipExt for Response {
    fn tip(self, tip: impl Into<Tip>) -> Response {
        if self.hovered() && !self.ctx.dragged_id().is_some_and(|d| d != self.id) {
            let tip = tip.into();
            if !tip.is_empty() || !tip.keys.is_empty() {
                below(&self.ctx, &tip, self.rect);
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_keys_and_words_are_not() {
        for k in [
            "",
            "Ctrl Z",
            "F / Esc",
            "Shift T",
            "1-4",
            "Shift Y",
            "F1",
            "Ctrl+S",
            "Ctrl++",
            "PgUp PgDn",
            "7 8",
            "[",
            "Shift \u{2191}",
            "\u{2190} \u{2192}",
            "Home",
            "E",
            "Ctrl Shift S",
            "Space",
        ] {
            assert!(is_keys(k), "{k:?} is a shortcut");
        }
        for w in [
            "click to show \u{b7} double-click: off \u{b7} drag: reorder",
            "asked once",
            "Ctrl Z brings it back",
            "Settings > Sound changes it",
            "1-4 \u{b7} double-click to name",
            "drag",
            "off",
            "playing now",
        ] {
            assert!(!is_keys(w), "{w:?} is words");
        }
    }

    #[test]
    fn the_how_line_is_verb_colon_result_in_order() {
        let l = how_line(&[
            (Gesture::Drag, "reorder"),
            (Gesture::Click, "show"),
            (Gesture::DoubleClick, "turn off"),
        ]);
        assert_eq!(
            l,
            "Click: show  \u{b7}  Double-click: turn off  \u{b7}  Drag: reorder"
        );
        let t = Tip::new("Perspex 100")
            .keys("Ctrl Z")
            .how(&[(Gesture::Wheel, "fine")]);
        assert_eq!(t.how, "Wheel: fine");
        assert_eq!(t.keys, "Ctrl Z");
    }

    #[test]
    fn an_old_one_line_hint_splits_into_what_and_how() {
        let t = Tip::parse("Ear mode: notes hidden until you play them  \u{b7}  click: off");
        assert_eq!(t.what, "Ear mode: notes hidden until you play them");
        assert_eq!(t.how, "Click: off");
        let t = Tip::parse("Phrase 3  \u{b7}  level 2 of 4  \u{b7}  click to go there");
        assert_eq!(t.what, "Phrase 3  \u{b7}  level 2 of 4");
        assert_eq!(t.how, "Click: go there");
        assert_eq!(Tip::parse("Just words").how, "");
        let t = Tip::with_keys_in_brackets("Open a random song (Ctrl+R)");
        assert_eq!(
            (t.what.as_str(), t.keys.as_str()),
            ("Open a random song", "Ctrl R")
        );
        assert_eq!(
            Tip::with_keys_in_brackets("A thing (an aside)").what,
            "A thing (an aside)"
        );
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "not a shortcut")]
    fn words_in_the_key_slot_stop_a_debug_build() {
        let _ = Tip::new("Scene 2").keys("double-click to name");
    }
}
