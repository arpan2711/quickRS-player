//! The one text field behind quickRS's own search boxes and name fields (P61.R3 M2): a caret, a selection and the
//! keys a Windows text box has. The text stays where each box keeps it (a `String`); this holds where you are in it.
//! Both places are counted from the END, so text set or cleared from outside leaves the caret at its end.

use eframe::egui;
use egui::{Event, Key};
use qrs_ui::units::{pixels, px};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Field {
    /// Characters after the caret.
    back: usize,
    /// Characters after the selection's other end (the same as `back`: nothing is selected).
    anchor: usize,
}

/// What an event did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// The text is another now.
    Changed,
    /// The field's, the text as it was (the caret or the selection moved, or it was copied).
    Kept,
}

fn len(s: &str) -> usize {
    s.chars().count()
}

/// The byte where character `i` starts (the text's end past it).
fn byte(s: &str, i: usize) -> usize {
    s.char_indices().nth(i).map_or(s.len(), |(b, _)| b)
}

/// The word boundary before character `at` (Ctrl+Left, Ctrl+Backspace): past the spaces, then past the word.
fn word_before(s: &str, at: usize) -> usize {
    let c: Vec<char> = s.chars().collect();
    let mut i = at.min(c.len());
    while i > 0 && c[i - 1].is_whitespace() {
        i -= 1;
    }
    let word = i > 0 && c[i - 1].is_alphanumeric();
    while i > 0 && !c[i - 1].is_whitespace() && c[i - 1].is_alphanumeric() == word {
        i -= 1;
    }
    i
}

/// The next word's start after character `at` (Ctrl+Right, Ctrl+Delete).
fn word_after(s: &str, at: usize) -> usize {
    let c: Vec<char> = s.chars().collect();
    let mut i = at.min(c.len());
    let word = i < c.len() && c[i].is_alphanumeric();
    while i < c.len() && !c[i].is_whitespace() && c[i].is_alphanumeric() == word {
        i += 1;
    }
    while i < c.len() && c[i].is_whitespace() {
        i += 1;
    }
    i
}

impl Field {
    /// The caret, in characters from the start.
    pub fn at(&self, text: &str) -> usize {
        len(text).saturating_sub(self.back)
    }

    /// The selection (from, to), in characters; None with nothing selected.
    pub fn selection(&self, text: &str) -> Option<(usize, usize)> {
        let n = len(text);
        let (a, b) = (n.saturating_sub(self.anchor), n.saturating_sub(self.back));
        (a != b).then(|| (a.min(b), a.max(b)))
    }

    /// All of a text that isn't empty is selected (typing replaces it).
    pub fn all_selected(&self, text: &str) -> bool {
        !text.is_empty() && self.selection(text) == Some((0, len(text)))
    }

    pub fn select_all(&mut self, text: &str) {
        self.anchor = len(text);
        self.back = 0;
    }

    /// The caret at the end, nothing selected.
    pub fn end(&mut self) {
        *self = Field::default();
    }

    fn go(&mut self, text: &str, to: usize, select: bool) {
        self.back = len(text).saturating_sub(to);
        if !select {
            self.anchor = self.back;
        }
    }

    /// Characters `from..to` become `with`, the caret after it.
    fn splice(&mut self, text: &mut String, from: usize, to: usize, with: &str) {
        let after = len(text).saturating_sub(to);
        text.replace_range(byte(text, from)..byte(text, to), with);
        self.back = after;
        self.anchor = after;
    }

    /// Typed or pasted: it takes the selection's place; `max` characters in all.
    pub fn insert(&mut self, text: &mut String, add: &str, max: usize) -> bool {
        let at = self.at(text);
        let (from, to) = self.selection(text).unwrap_or((at, at));
        let free = max.saturating_sub(len(text) - (to - from));
        let add: String = add.chars().filter(|c| !c.is_control()).take(free).collect();
        if add.is_empty() {
            return false;
        }
        self.splice(text, from, to, &add);
        true
    }

    /// An event for the field, as a Windows text box takes it: typing and pasting, Backspace and Delete (with Ctrl, a
    /// word), the arrows, Home and End (with Shift, selecting), Ctrl+A, copy and cut. None: not the field's (a key it
    /// has nothing to do with, or one with nothing to act on: the list around it may have a use for it).
    pub fn event(&mut self, ctx: &egui::Context, text: &mut String, ev: &Event, max: usize) -> Option<Edit> {
        let changed = |yes: bool| Some(if yes { Edit::Changed } else { Edit::Kept });
        match ev {
            Event::Text(s) | Event::Paste(s) => changed(self.insert(text, s, max)),
            Event::Copy | Event::Cut => {
                let (from, to) = self.selection(text)?;
                ctx.copy_text(text[byte(text, from)..byte(text, to)].to_string());
                let cut = matches!(ev, Event::Cut);
                if cut {
                    self.splice(text, from, to, "");
                }
                changed(cut)
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if text.is_empty() {
                    return None;
                }
                let (ctrl, shift) = (modifiers.command || modifiers.ctrl, modifiers.shift);
                let (at, sel) = (self.at(text), self.selection(text));
                match key {
                    Key::A if ctrl => self.select_all(text),
                    Key::Backspace | Key::Delete => {
                        let back = *key == Key::Backspace;
                        let (from, to) = sel.unwrap_or_else(|| match (back, ctrl) {
                            (true, true) => (word_before(text, at), at),
                            (true, false) => (at.saturating_sub(1), at),
                            (false, true) => (at, word_after(text, at)),
                            (false, false) => (at, (at + 1).min(len(text))),
                        });
                        if from == to {
                            return None;
                        }
                        self.splice(text, from, to, "");
                        return changed(true);
                    }
                    Key::ArrowLeft => {
                        let to = match sel {
                            Some((from, _)) if !shift && !ctrl => from,
                            _ if ctrl => word_before(text, at),
                            _ => at.saturating_sub(1),
                        };
                        self.go(text, to, shift);
                    }
                    Key::ArrowRight => {
                        let to = match sel {
                            Some((_, to)) if !shift && !ctrl => to,
                            _ if ctrl => word_after(text, at),
                            _ => at + 1,
                        };
                        self.go(text, to, shift);
                    }
                    // (Ctrl with them is left to the list around the box: its first and last rows)
                    Key::Home if !ctrl => self.go(text, 0, shift),
                    Key::End if !ctrl => self.go(text, len(text), shift),
                    _ => return None,
                }
                changed(false)
            }
            _ => None,
        }
    }

    /// The selection's ground and the caret, painted before the text is (they're under its letters): the text starts at
    /// `x`, centred on `cy`; the caret is `h` points tall and blinks; nothing past `x + room`.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &self,
        p: &egui::Painter,
        text: &str,
        style: qrs_ui::text::Style,
        x: f32,
        cy: f32,
        h: f32,
        room: f32,
    ) {
        use crate::library::line_w;
        use qrs_ui::units::snap;
        let width = |n: usize| qrs_ui::text::width(p.ctx(), &text[..byte(text, n)], style).min(room);
        let th = qrs_ui::theme::t();
        let top = snap(cy - px(h / 2.0));
        let h = snap(px(h));
        if let Some((from, to)) = self.selection(text) {
            let r = egui::Rect::from_min_max(
                egui::pos2(snap(x + width(from)), top),
                egui::pos2(snap(x + width(to)), top + h),
            );
            p.rect_filled(r, 2.0, th.accent.gamma_multiply(0.35));
        }
        p.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
        if (p.ctx().input(|i| i.time) * 2.0) as i64 % 2 != 0 {
            return;
        }
        let at = self.at(text);
        // (past the last letter, clear of it)
        let gap = if at == len(text) && at > 0 { px(2.0) } else { 0.0 };
        let w = pixels(line_w().max(2) as f32);
        let r = egui::Rect::from_min_size(egui::pos2(snap(x + width(at) + gap), top), egui::vec2(w, h));
        p.rect_filled(r, 0.0, th.accent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    fn key(k: Key, m: Modifiers) -> Event {
        Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: m,
        }
    }

    struct Box_(egui::Context, Field, String);

    impl Box_ {
        fn of(s: &str) -> Box_ {
            Box_(egui::Context::default(), Field::default(), s.into())
        }

        fn key(&mut self, k: Key, m: Modifiers) -> Option<Edit> {
            self.1.event(&self.0, &mut self.2, &key(k, m), 40)
        }

        fn typed(&mut self, s: &str) -> &str {
            self.1.event(&self.0, &mut self.2, &Event::Text(s.into()), 40);
            &self.2
        }
    }

    #[test]
    fn select_all_and_type_replaces() {
        let mut b = Box_::of("drone");
        b.key(Key::A, Modifiers::COMMAND);
        assert!(b.1.all_selected(&b.2));
        assert_eq!(b.typed("mixed"), "mixed");
        assert_eq!(b.typed(" one"), "mixed one");
    }

    #[test]
    fn home_end_arrows_and_shift_select() {
        let mut b = Box_::of("drone");
        b.key(Key::Home, Modifiers::NONE);
        assert_eq!(b.typed("a "), "a drone");
        b.key(Key::End, Modifiers::NONE);
        assert_eq!(b.typed("!"), "a drone!");
        b.key(Key::ArrowLeft, Modifiers::NONE);
        b.key(Key::ArrowLeft, Modifiers::SHIFT);
        b.key(Key::ArrowLeft, Modifiers::SHIFT);
        assert_eq!(b.1.selection(&b.2), Some((5, 7)));
        assert_eq!(b.typed("A"), "a droA!");
        b.key(Key::Home, Modifiers::SHIFT);
        b.key(Key::Delete, Modifiers::NONE);
        assert_eq!(b.2, "!");
    }

    #[test]
    fn words_go_whole() {
        let mut b = Box_::of("the last verse ");
        b.key(Key::Backspace, Modifiers::COMMAND);
        assert_eq!(b.2, "the last ");
        b.key(Key::ArrowLeft, Modifiers::COMMAND);
        assert_eq!(b.1.at(&b.2), 4);
        b.key(Key::Delete, Modifiers::COMMAND);
        assert_eq!(b.2, "the ");
    }

    #[test]
    fn what_it_has_no_use_for_is_left_alone() {
        let mut b = Box_::of("");
        assert_eq!(b.key(Key::Backspace, Modifiers::NONE), None);
        assert_eq!(b.key(Key::Home, Modifiers::NONE), None);
        let mut b = Box_::of("é drone");
        assert_eq!(
            b.key(Key::Delete, Modifiers::NONE),
            None,
            "nothing after the caret"
        );
        assert_eq!(b.key(Key::Home, Modifiers::COMMAND), None);
        assert_eq!(b.key(Key::F5, Modifiers::NONE), None);
        b.2.clear(); // cleared from outside
        assert_eq!(b.typed("x"), "x");
    }

    #[test]
    fn the_limit_counts_what_the_typing_replaces() {
        let mut b = Box_::of(&"y".repeat(40));
        assert_eq!(b.typed("z").len(), 40);
        b.key(Key::A, Modifiers::COMMAND);
        assert_eq!(b.typed("z"), "z");
    }
}
