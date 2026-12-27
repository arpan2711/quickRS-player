//! Picking a stretch to loop or hear, found without being told (P54.18, owner 2026-12-05; D300-D303; new in quickRS,
//! no Python source). The tab's selection used to need Ctrl held while dragging, which nobody found by themselves:
//! - a plain drag across the tab selects (a click still seeks; Ctrl+click still takes the whole bar), and a press on
//!   the selection's edge drags that edge (`press_outcome`, the tab's page);
//! - the bar under the pointer is outlined and a small line says "drag across bars to loop them · right-click for
//!   more" in the first `HINT_SONGS` songs, until the selection has been used once (`Hint`, config `tab_select_hint`);
//! - going back to the same bar twice in a short while says once how to loop it (`Again`);
//! - a right-click on a bar, the selection or the seek bar opens a menu of what can be done there, each row with its
//!   key, so the menu teaches the keys too (`Menu`, `items`, `draw_menu`).

use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Align2, CursorIcon, Pos2, Rect, Sense, Ui, pos2, vec2};
use qrs_formats::model::Dna;
use qrs_ui::keys::{CapOn, keycaps, keycaps_width};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::interact;

/// How far (points) a press must move before it's a drag that selects; less is a click (a seek, or with Ctrl the
/// whole bar), however long the button was held.
pub const DRAG_MIN: f32 = 6.0;

/// What a press on the tab's page did, by whether Ctrl was held and how far it moved (points).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// To the beat under it.
    Seek,
    /// The whole bar under it selected (Ctrl+click).
    Bar,
    /// The stretch dragged across selected (with or without Ctrl).
    Stretch,
}

pub fn press_outcome(ctrl: bool, moved: f32) -> Press {
    if moved >= DRAG_MIN {
        Press::Stretch
    } else if ctrl {
        Press::Bar
    } else {
        Press::Seek
    }
}

/// The config key of the hint's state: the songs it has been shown in, or -1 once the selection has been used.
pub const HINT_KEY: &str = "tab_select_hint";
/// The hint shows in this many songs (then never again; at once never again once a selection is made).
pub const HINT_SONGS: i64 = 3;
/// How long a resting pointer keeps the hint up (s).
const HINT_REST: f64 = 5.0;

/// The "drag across bars" hint: shown in the first few songs the pointer rests on the tab, gone for good once the
/// selection has been used (a drag, Ctrl+click or the right-click menu).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hint {
    songs: i64,
    learned: bool,
    /// Shown in this song already (it stays for the rest of the song).
    this_song: bool,
    /// Where the pointer came to rest (points) and when (s).
    rest: Option<(Pos2, f64)>,
}

impl Hint {
    /// From config's value (see `HINT_KEY`; missing is 0) at a song's start.
    pub fn from_config(v: i64) -> Hint {
        Hint {
            songs: v.max(0),
            learned: v < 0,
            this_song: false,
            rest: None,
        }
    }

    /// The value config keeps.
    pub fn config_value(&self) -> i64 {
        if self.learned { -1 } else { self.songs }
    }

    /// Whether the hint shows (when the pointer is on the tab).
    pub fn active(&self) -> bool {
        !self.learned && (self.this_song || self.songs < HINT_SONGS)
    }

    pub fn learned(&self) -> bool {
        self.learned
    }

    /// Whether the pointer at `at` hasn't been resting there too long for the hint to stay over the notes.
    pub fn fresh(&mut self, at: Pos2, now: f64) -> bool {
        match self.rest {
            Some((p, since)) if p.distance(at) < 3.0 => now - since < HINT_REST,
            _ => {
                self.rest = Some((at, now));
                true
            }
        }
    }

    /// The hint was drawn: the first time in a song counts that song.
    pub fn shown(&mut self) {
        if self.active() && !self.this_song {
            self.this_song = true;
            self.songs += 1;
        }
    }

    /// The selection was used: no more hints.
    pub fn learn(&mut self) {
        self.learned = true;
    }
}

/// Clicking back to the same bar again within this is "going over a hard bit": time to say how to loop it.
pub const AGAIN_WITHIN: Duration = Duration::from_secs(20);

/// Clicks back to the same bar (a just-in-time hint, said once a song).
#[derive(Clone, Copy, Debug, Default)]
pub struct Again {
    last: Option<(usize, Instant)>,
    told: bool,
}

impl Again {
    /// A click sought into `bar` at `at`: true the first time this song it's the bar sought last, within
    /// `AGAIN_WITHIN`.
    pub fn seek(&mut self, bar: usize, at: Instant) -> bool {
        let again = self
            .last
            .is_some_and(|(b, t)| b == bar && at.saturating_duration_since(t) <= AGAIN_WITHIN);
        self.last = Some((bar, at));
        if again && !self.told {
            self.told = true;
            return true;
        }
        false
    }
}

/// A row of the right-click menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// Select the bar (it becomes the loop).
    LoopBar,
    /// Hear the bar or the selection (the synth guitar or the song's track, as its toolbar has it).
    Hear,
    /// The same at 70%.
    HearSlow,
    SaveLick,
    /// Practise it: looped from 70%, the ladder on (P54.13, the teacher's review: the menu is where students meet the
    /// practice tools).
    Practise,
    /// Record a take of it: played once and checked note by note (Ctrl R).
    Take,
    /// Loop the section the bar is in ("Loop the solo" / "Loop this riff" when RS's DNA says so, P54.13).
    LoopSection,
    /// The seek bar's menu away from a solo: loop the song's solo (the next one, else the last; P54.13, D444).
    LoopSolo,
    /// Clear the selection (and its loop).
    Clear,
    /// Clear the loop (the seek bar's menu, or a bar outside a loop).
    ClearLoop,
}

/// What the menu is about: a bar on the tab, the selection, or a place on the seek bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    /// Where it was opened (points): its top left corner, moved into the window.
    pub at: Pos2,
    /// The bar right-clicked (chart seconds) and its number; None on the seek bar.
    pub bar: Option<((f64, f64), i32)>,
    /// Right-clicked on the selection.
    pub on_sel: bool,
    /// The section there (its index and name).
    pub section: Option<(usize, String)>,
    /// What that section is by RS's DNA (riff, chords, solo), when the chart says.
    pub kind: Option<Dna>,
    /// The seek bar's menu: the solo `LoopSolo` loops (its index and name).
    pub solo: Option<(usize, String)>,
    pub items: Vec<Item>,
}

/// The rows, in order, for a menu on the selection, on a bar outside it, or on the seek bar (`bar` false).
pub fn items(on_sel: bool, bar: bool, section: bool, has_loop: bool) -> Vec<Item> {
    let mut v = Vec::new();
    if bar {
        if !on_sel {
            v.push(Item::LoopBar);
        }
        v.extend([
            Item::Hear,
            Item::HearSlow,
            Item::Practise,
            Item::Take,
            Item::SaveLick,
        ]);
    }
    if section {
        v.push(Item::LoopSection);
    }
    if on_sel {
        v.push(Item::Clear);
    } else if has_loop {
        v.push(Item::ClearLoop);
    }
    v
}

impl Menu {
    /// The words of a row; `track`: the selection plays the song's track (else the synth guitar).
    pub fn label(&self, item: Item, track: bool) -> String {
        let it = if self.on_sel { "it" } else { "this bar" };
        match item {
            Item::LoopBar => "Loop this bar".into(),
            Item::Hear if track => format!("Hear {it} from the song"),
            Item::Hear => format!("Hear {it} on the synth guitar"),
            Item::HearSlow => format!("Hear {it} slowly (70%)"),
            Item::SaveLick => format!("Save {it} as a lick"),
            Item::Practise => "Practise it: from 70%, faster as it gets clean".into(),
            Item::Take => "Play it once and get feedback".into(),
            Item::LoopSection => {
                let what = match self.kind {
                    Some(Dna::Solo) => "Loop the solo",
                    Some(Dna::Riff) => "Loop this riff",
                    _ => "Loop the section",
                };
                // (a name that says it already: "Loop Riff 3", not "Loop this riff: Riff 3")
                let says = |name: &str| {
                    let word = self.kind.map_or("", |k| k.word()).to_lowercase();
                    !word.is_empty() && name.trim().to_lowercase().starts_with(&word)
                };
                match &self.section {
                    Some((_, name)) if says(name) => format!("Loop {name}"),
                    Some((_, name)) => format!("{what}: {name}"),
                    None => what.into(),
                }
            }
            Item::LoopSolo => match &self.solo {
                Some((_, name)) => format!("Loop the solo: {name}"),
                None => "Loop the solo".into(),
            },
            Item::Clear => "Clear the selection".into(),
            Item::ClearLoop => "Clear the loop".into(),
        }
    }

    /// Its heading.
    pub fn title(&self) -> String {
        match self.bar {
            Some((_, n)) if self.on_sel => format!("SELECTION  \u{b7}  FROM BAR {n}"),
            Some((_, n)) => format!("BAR {n}"),
            None => "LOOP".into(),
        }
    }

    /// The quiet line under the rows: how to pick any stretch (not on the selection: that's known by then).
    pub fn foot(&self) -> Option<&'static str> {
        match self.bar {
            Some(_) if !self.on_sel => Some("Or drag across the tab to pick any bars"),
            None => Some("On the tab: drag across bars to loop them"),
            _ => None,
        }
    }
}

/// The key that does a row's job (shown on its right).
pub fn key(item: Item) -> &'static str {
    match item {
        Item::LoopBar => "",
        Item::Hear => "P",
        Item::HearSlow => "S",
        Item::SaveLick => "Ctrl S",
        Item::Practise => "",
        Item::Take => "Ctrl R",
        Item::LoopSection | Item::LoopSolo => "",
        Item::Clear => "Esc",
        Item::ClearLoop => "\\",
    }
}

/// What the menu did this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuOut {
    Open,
    Close,
    Pick(Item),
}

const ROW: f32 = 34.0;
const HEAD: f32 = 30.0;
const FOOT: f32 = 26.0;
const PAD: f32 = 6.0;

/// The menu's card for `menu` inside `area` (points): its rows' rects too.
pub fn menu_rects(ctx: &egui::Context, menu: &Menu, track: bool, area: Rect) -> (Rect, Vec<Rect>) {
    let th = t();
    let st = Style::new(14.0, 700, th.text);
    let w = menu
        .items
        .iter()
        .map(|&i| {
            let k = key(i);
            text::width(ctx, &menu.label(i, track), st)
                + if k.is_empty() {
                    0.0
                } else {
                    keycaps_width(ctx, k, 11.0) + px(18.0)
                }
        })
        .fold(0.0, f32::max)
        .max(
            menu.foot()
                .map_or(0.0, |f| text::width(ctx, f, Style::new(12.0, 500, th.caption))),
        )
        + px(2.0 * (PAD + 12.0));
    let w = w.max(px(220.0)).round();
    let h = (px(HEAD) + menu.items.len() as f32 * px(ROW) + px(PAD) + menu.foot().map_or(0.0, |_| px(FOOT)))
        .round();
    let x = menu.at.x.min(area.max.x - w - px(8.0)).max(area.min.x + px(8.0));
    let y = menu.at.y.min(area.max.y - h - px(8.0)).max(area.min.y + px(8.0));
    let card = Rect::from_min_size(pos2(x.round(), y.round()), vec2(w, h));
    let rows = (0..menu.items.len())
        .map(|k| {
            Rect::from_min_size(
                pos2(card.min.x + px(PAD), card.min.y + px(HEAD) + k as f32 * px(ROW)),
                vec2(w - 2.0 * px(PAD), px(ROW) - px(2.0)),
            )
        })
        .collect();
    (card, rows)
}

/// Draws the menu over everything (a click outside it, or a right-click anywhere, closes it).
pub fn draw_menu(ui: &Ui, menu: &Menu, track: bool, area: Rect) -> MenuOut {
    let ctx = ui.ctx().clone();
    let th = t();
    let (card, rows) = menu_rects(&ctx, menu, track, area);
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("pick-menu"));
    let p = ctx.layer_painter(layer);
    // the catch over the window: a click outside closes it and does nothing else
    let catch = interact(ui, area, "pick-menu-catch", Sense::click());
    if (catch.clicked() || catch.secondary_clicked())
        && !catch.interact_pointer_pos().is_some_and(|q| card.contains(q))
    {
        return MenuOut::Close;
    }
    let _ = interact(ui, card, "pick-menu-card", Sense::click());
    paint::floating_opaque(&p, card, Some(14.0));
    text::caps(
        &p,
        &menu.title(),
        pos2(card.min.x + px(PAD + 10.0), card.min.y + px(HEAD / 2.0 + 1.0)),
        11.0,
        th.caption,
        Align2::LEFT_CENTER,
        Some(card.width() - px(2.0 * PAD + 20.0)),
    );
    let mut out = MenuOut::Open;
    for (k, (&item, row)) in menu.items.iter().zip(&rows).enumerate() {
        let resp = interact(ui, *row, ("pick-menu-row", k), Sense::click());
        if resp.hovered() {
            paint::raised(&p, *row, Some(10.0), 2.0, Fill::Base, 0.0);
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            out = MenuOut::Pick(item);
        }
        let cy = row.center().y;
        text::draw(
            &p,
            &menu.label(item, track),
            pos2(row.min.x + px(10.0), cy),
            Align2::LEFT_CENTER,
            Style::new(14.0, 700, th.text),
            None,
        );
        let kk = key(item);
        if !kk.is_empty() {
            keycaps(
                &p,
                kk,
                pos2(row.max.x - px(10.0), cy),
                Align2::RIGHT_CENTER,
                11.0,
                CapOn::Material,
            );
        }
    }
    if let Some(foot) = menu.foot() {
        text::draw(
            &p,
            foot,
            pos2(
                card.min.x + px(PAD + 10.0),
                card.max.y - px(FOOT / 2.0 + PAD / 2.0),
            ),
            Align2::LEFT_CENTER,
            Style::new(12.0, 500, th.caption),
            Some(card.width() - px(2.0 * PAD + 20.0)),
        );
    }
    out
}

/// The tab's hint by the bar under the pointer: a small quiet plate above the bar's band, centred on the pointer.
pub fn draw_hint(p: &egui::Painter, band: Rect, pointer_x: f32, clip: Rect) {
    let th = t();
    let ctx = p.ctx().clone();
    let words = "Drag across bars to loop them  \u{b7}  right-click for more";
    let st = Style::new(12.0, 600, th.caption);
    let w = (text::width(&ctx, words, st) + px(24.0)).round();
    let h = px(26.0);
    let x = (pointer_x - w / 2.0)
        .min(clip.max.x - w - px(6.0))
        .max(clip.min.x + px(6.0));
    let y = (band.min.y - h - px(4.0)).max(clip.min.y + px(4.0));
    let plate = Rect::from_min_size(pos2(x.round(), y.round()), vec2(w, h));
    paint::floating_opaque(p, plate, Some(13.0));
    text::draw(p, words, plate.center(), Align2::CENTER_CENTER, st, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_seeks_a_drag_selects_and_ctrl_click_takes_the_bar() {
        assert_eq!(press_outcome(false, 0.0), Press::Seek);
        assert_eq!(press_outcome(false, DRAG_MIN - 0.5), Press::Seek);
        assert_eq!(press_outcome(false, DRAG_MIN), Press::Stretch);
        assert_eq!(press_outcome(true, 1.0), Press::Bar);
        assert_eq!(press_outcome(true, 40.0), Press::Stretch);
    }

    #[test]
    fn the_hint_shows_in_three_songs_then_stops() {
        let mut v = 0;
        for song in 0..5 {
            let mut h = Hint::from_config(v);
            assert_eq!(h.active(), song < 3, "song {song}");
            h.shown();
            h.shown(); // (drawn every frame: one song counted once)
            if song < 3 {
                assert!(h.active(), "stays up for the rest of that song");
            }
            v = h.config_value();
        }
        assert_eq!(v, 3);
    }

    #[test]
    fn the_hint_stops_for_good_once_a_selection_is_made() {
        let mut h = Hint::from_config(1);
        assert!(h.active());
        h.shown();
        h.learn();
        assert!(!h.active());
        assert_eq!(h.config_value(), -1);
        let h = Hint::from_config(-1);
        assert!(h.learned() && !h.active());
        // a config without the key: a new player
        assert!(Hint::from_config(0).active());
    }

    #[test]
    fn going_back_to_a_bar_twice_tells_once() {
        let t0 = Instant::now();
        let mut a = Again::default();
        assert!(!a.seek(4, t0));
        assert!(!a.seek(5, t0 + Duration::from_secs(2)), "another bar");
        assert!(a.seek(5, t0 + Duration::from_secs(8)), "the same bar again");
        assert!(!a.seek(5, t0 + Duration::from_secs(10)), "said once");
        let mut b = Again::default();
        assert!(!b.seek(2, t0));
        assert!(
            !b.seek(2, t0 + AGAIN_WITHIN + Duration::from_secs(1)),
            "too long after"
        );
    }

    #[test]
    fn the_menu_offers_what_fits_where_it_was_opened() {
        use Item::*;
        assert_eq!(
            items(false, true, true, false),
            vec![LoopBar, Hear, HearSlow, Practise, Take, SaveLick, LoopSection]
        );
        assert_eq!(
            items(false, true, false, true),
            vec![LoopBar, Hear, HearSlow, Practise, Take, SaveLick, ClearLoop]
        );
        assert_eq!(
            items(true, true, true, true),
            vec![Hear, HearSlow, Practise, Take, SaveLick, LoopSection, Clear]
        );
        // the seek bar
        assert_eq!(items(false, false, true, true), vec![LoopSection, ClearLoop]);
        assert_eq!(items(false, false, false, false), Vec::<Item>::new());
    }

    #[test]
    fn the_rows_say_what_plays_it_and_name_its_keys() {
        let m = Menu {
            at: Pos2::ZERO,
            bar: Some(((4.0, 8.0), 2)),
            on_sel: false,
            section: Some((1, "Verse 1".into())),
            kind: None,
            solo: None,
            items: items(false, true, true, false),
        };
        assert_eq!(m.label(Item::Hear, false), "Hear this bar on the synth guitar");
        assert_eq!(m.label(Item::Hear, true), "Hear this bar from the song");
        assert_eq!(m.label(Item::LoopSection, false), "Loop the section: Verse 1");
        // RS's DNA names what's looped (P54.13)
        let riff = Menu {
            kind: Some(Dna::Riff),
            ..m.clone()
        };
        assert_eq!(riff.label(Item::LoopSection, false), "Loop this riff: Verse 1");
        let solo = Menu {
            kind: Some(Dna::Solo),
            section: Some((4, "Bridge".into())),
            ..m.clone()
        };
        assert_eq!(solo.label(Item::LoopSection, false), "Loop the solo: Bridge");
        let named = Menu {
            kind: Some(Dna::Riff),
            section: Some((2, "Riff 3".into())),
            ..m.clone()
        };
        assert_eq!(named.label(Item::LoopSection, false), "Loop Riff 3");
        let away = Menu {
            solo: Some((4, "Bridge".into())),
            ..m.clone()
        };
        assert_eq!(away.label(Item::LoopSolo, false), "Loop the solo: Bridge");
        assert_eq!(key(Item::LoopSolo), "");
        assert_eq!(m.title(), "BAR 2");
        assert!(m.foot().is_some());
        let s = Menu {
            on_sel: true,
            ..m.clone()
        };
        assert_eq!(s.label(Item::HearSlow, false), "Hear it slowly (70%)");
        assert!(s.foot().is_none());
        assert_eq!(key(Item::Hear), "P");
        assert_eq!(key(Item::SaveLick), "Ctrl S");
        assert_eq!(key(Item::Clear), "Esc");
    }
}

#[cfg(test)]
mod rest_tests {
    use super::*;

    /// P61.R3: the hint leaves a pointer that just rests there, and comes back when it moves.
    #[test]
    fn a_resting_pointer_loses_the_hint() {
        let mut h = Hint::from_config(0);
        let at = pos2(10.0, 10.0);
        assert!(h.fresh(at, 0.0) && h.fresh(at, 4.0));
        assert!(!h.fresh(at, 6.0));
        assert!(h.fresh(pos2(40.0, 10.0), 6.5));
    }
}
