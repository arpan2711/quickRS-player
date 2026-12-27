//! Settings' pages, their ids (the old ones kept as aliases), the folds and the panel's own keys (P35.3, D92; new
//! in quickRS: the Python app's settingsview.py had five pages and no folds). Pure, so it's tested here.

use eframe::egui::{Key, Modifiers};
use qrs_ui::icons::Icon;

/// The pages, in the side list's order: (id, name, the one-line hint under it; short, as a symbol stands beside it).
/// NAM is a section of Tone since P54.5 (D208). The note widget was a card on Display then, and is a page of its own
/// again since P62.7 (D1103, owner); Experimental, too, since P62.11 (D1107, owner: "after about").
pub const PAGES: [(&str, &str, &str); 8] = [
    ("sound", "Sound", "devices, levels"),
    ("timing", "Timing", "late notes, delay"),
    ("tone", "Tone", "what you hear"),
    ("display", "Display", "look, highway, tuner"),
    ("widget", "Widget", "notes on top"),
    ("library", "Library", "folders, keys, takes"),
    ("about", "About", "updates, bugs, setup"),
    ("experimental", "Experimental", "features to try"),
];

/// A page's symbol in the side list (P62.7, D1103).
pub fn icon(page: &str) -> Icon {
    match page {
        "sound" => Icon::Speaker,
        "timing" => Icon::Clock,
        "tone" => Icon::Knob,
        "display" => Icon::Screen,
        "widget" => Icon::Widget,
        "library" => Icon::Records,
        "experimental" => Icon::Flask,
        _ => Icon::Info,
    }
}

/// A NAM build's pages: the same, Tone's hint naming its amp captures.
pub const PAGES_NAM: [(&str, &str, &str); 8] = [
    PAGES[0],
    PAGES[1],
    ("tone", "Tone", "what you hear, NAM"),
    PAGES[3],
    PAGES[4],
    PAGES[5],
    PAGES[6],
    PAGES[7],
];

pub fn pages() -> &'static [(&'static str, &'static str, &'static str)] {
    pages_for(crate::captures::ON)
}

pub fn pages_for(nam: bool) -> &'static [(&'static str, &'static str, &'static str)] {
    if nam { &PAGES_NAM } else { &PAGES }
}

/// The page an id opens: the page itself, or the page an old id now lives on (audio is Sound, practice is Timing,
/// updates is About). None when it's no page.
pub fn resolve(id: &str) -> Option<&'static str> {
    let id = match id {
        "audio" => "sound",
        "practice" => "timing",
        "updates" => "about",
        "notewidget" | "note_widget" => "widget",
        // (NAM's page is a part of Tone since P54.5, D208)
        "nam" | "captures" | "tone3000" | "nam_setup" => "tone",
        x => x,
    };
    pages().iter().find(|p| p.0 == id).map(|p| p.0)
}

/// Asked for in a page's place by the routes that name none (F2, Home's gear and Settings keys): the page last shown
/// this session, Sound the first time (P61.12, D939).
pub const LAST: &str = "";

/// The Sound page's id (the guided setup and the level tool run there).
pub const SOUND: &str = "sound";

/// The page `by` pages on from `cur` (wrapping round).
pub fn step(cur: &str, by: i32) -> &'static str {
    let list = pages();
    let n = list.len() as i32;
    let i = list.iter().position(|p| p.0 == cur).unwrap_or(0) as i32;
    list[(i + by).rem_euclid(n) as usize].0
}

/// What one of the panel's own keys does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nav {
    Close,
    /// Scroll the page by this many points (down is positive).
    Scroll(f32),
    /// Another page, this many on (-1 the one above).
    Page(i32),
    /// The cursor to the row above (-1) or below (P61.19).
    Move(i32),
    /// The chosen row's value down (-1) or up.
    Change(i32),
    /// Switch or open the chosen row.
    Activate,
}

/// The panel's keys: Esc closes (Backspace doesn't: it's a text key), Up / Down choose a row, Left / Right change it,
/// Enter or Space switches or opens it, Page Up / Down scroll a screen, Tab / Shift+Tab and Ctrl+Up / Ctrl+Down
/// switch pages (P61.19, D949; `cursor.rs`).
pub fn nav_key(key: Key, m: Modifiers) -> Option<Nav> {
    match key {
        Key::Escape => Some(Nav::Close),
        Key::Tab => Some(Nav::Page(if m.shift { -1 } else { 1 })),
        Key::ArrowUp if m.command => Some(Nav::Page(-1)),
        Key::ArrowDown if m.command => Some(Nav::Page(1)),
        Key::ArrowUp => Some(Nav::Move(-1)),
        Key::ArrowDown => Some(Nav::Move(1)),
        Key::ArrowLeft if !m.command => Some(Nav::Change(-1)),
        Key::ArrowRight if !m.command => Some(Nav::Change(1)),
        Key::Enter | Key::Space if !m.command => Some(Nav::Activate),
        Key::PageUp => Some(Nav::Scroll(-400.0)),
        Key::PageDown => Some(Nav::Scroll(400.0)),
        _ => None,
    }
}

/// Which folds are open (one level deep; kept while the panel is open, closed again the next time).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folds(Vec<String>);

impl Folds {
    pub fn is_open(&self, id: &str) -> bool {
        self.0.iter().any(|f| f == id)
    }

    pub fn toggle(&mut self, id: &str) {
        if let Some(i) = self.0.iter().position(|f| f == id) {
            self.0.remove(i);
        } else {
            self.0.push(id.to_string());
        }
    }

    pub fn open(&mut self, id: &str) {
        if !self.is_open(id) {
            self.0.push(id.to_string());
        }
    }

    pub fn close(&mut self, id: &str) {
        self.0.retain(|f| f != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_ids_open_the_new_pages() {
        assert_eq!(resolve("audio"), Some("sound"));
        assert_eq!(resolve("practice"), Some("timing"));
        assert_eq!(resolve("updates"), Some("about"));
        for (id, ..) in pages().iter().copied() {
            assert_eq!(resolve(id), Some(id));
        }
        assert_eq!(resolve("nope"), None);
        assert_eq!(resolve(LAST), None);
        assert_eq!(pages_for(false).len(), 8);
        assert_eq!(resolve("notewidget"), Some("widget"));
        assert_eq!(step("about", 1), "experimental");
        // NAM's old page opens the page it's on now
        assert_eq!(resolve("nam"), Some("tone"));
        assert_eq!(resolve("captures"), Some("tone"));
        assert_eq!(resolve("tone3000"), Some("tone"));
        assert_eq!(pages_for(true).len(), 8);
        // no two pages share a symbol
        for (i, a) in PAGES.iter().enumerate() {
            assert!(PAGES[..i].iter().all(|b| icon(a.0) != icon(b.0)), "{}", a.0);
        }
        assert!(PAGES.iter().all(|p| !p.2.is_empty()));
        assert_eq!(resolve(SOUND), Some("sound"));
    }

    #[test]
    fn pages_step_round() {
        assert_eq!(step("sound", 1), "timing");
        let last = pages().last().unwrap().0;
        assert_eq!(step("sound", -1), last);
        assert_eq!(step(last, 1), "sound");
    }

    #[test]
    fn keys_choose_scroll_and_switch_pages() {
        let none = Modifiers::NONE;
        let ctrl = Modifiers::COMMAND;
        let shift = Modifiers::SHIFT;
        assert_eq!(nav_key(Key::Escape, none), Some(Nav::Close));
        assert_eq!(nav_key(Key::Backspace, none), None);
        assert_eq!(nav_key(Key::ArrowDown, none), Some(Nav::Move(1)));
        assert_eq!(nav_key(Key::ArrowUp, none), Some(Nav::Move(-1)));
        assert_eq!(nav_key(Key::ArrowLeft, none), Some(Nav::Change(-1)));
        assert_eq!(nav_key(Key::ArrowRight, shift), Some(Nav::Change(1)));
        assert_eq!(nav_key(Key::Enter, none), Some(Nav::Activate));
        assert_eq!(nav_key(Key::Space, none), Some(Nav::Activate));
        assert_eq!(nav_key(Key::ArrowDown, ctrl), Some(Nav::Page(1)));
        assert_eq!(nav_key(Key::ArrowUp, ctrl), Some(Nav::Page(-1)));
        assert_eq!(nav_key(Key::Tab, none), Some(Nav::Page(1)));
        assert_eq!(nav_key(Key::Tab, shift), Some(Nav::Page(-1)));
        assert_eq!(nav_key(Key::PageDown, none), Some(Nav::Scroll(400.0)));
        assert_eq!(nav_key(Key::M, none), None);
    }

    #[test]
    fn folds_open_and_close() {
        let mut f = Folds::default();
        assert!(!f.is_open("trim"));
        f.toggle("trim");
        assert!(f.is_open("trim"));
        f.open("trim");
        f.open("keys");
        assert!(f.is_open("keys"));
        f.toggle("trim");
        assert!(!f.is_open("trim"));
        assert!(f.is_open("keys"));
        f.close("keys");
        assert_eq!(f, Folds::default());
    }
}
