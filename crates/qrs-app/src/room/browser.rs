//! The amp room's one browser (P54.24, the round-2 review's §6.2): everything you bring into the rig, in one panel
//! at the right of the knobs, as Helix and Guitar Rig keep theirs. Two tabs: Sounds (Starters · Mine · This song ·
//! Songs, `sounds::tab`) and Gear (the catalogue, `catalogue::gear`). The chain's + and a unit's Swap open Gear in an
//! add mode that says so ("Adding after Mean Green · pick a unit · Esc cancels"), filtered to a family that fits the
//! slot, with the + lit amber while it lasts. A key folds the browser to a rail of two icons, giving the knobs the
//! width. Replaces the Catalogue key and page, the drawer's gear shelf, the Sounds drawer and the Sounds page.

use eframe::egui;
use egui::{Align2, Color32, Pos2, Rect, Ui, pos2, vec2};
use qrs_audio::board::{Board, Kind};
use qrs_ui::units::px;
use qrs_ui::widgets::{self, Segmented};

use super::catalogue::{self, Cat};
use super::draw::{self, KeyLook};
use super::sounds::{self, Seg};
use super::{RoomView, Source};
use crate::state::AppState;

/// The browser's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Sounds,
    Gear,
}

/// The add mode: where a picked unit goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Into the chain at this index (the + said where).
    Add { at: usize },
    /// In place of this unit (its Swap).
    Swap { uid: u32 },
}

pub struct Browser {
    pub tab: Tab,
    /// Folded to its rail.
    pub folded: bool,
    pub seg: Seg,
    /// The Gear tab's search, filters, group, selection and scroll.
    pub cat: Cat,
    pub slot: Option<Slot>,
    /// The Gear tab shows the suggested captures (TONE3000) instead of the cards.
    pub suggest: bool,
    /// The keys go to the browser (arrows move in it, Enter loads or adds): a click in it, L / C, the add mode.
    pub focus: bool,
}

impl Browser {
    pub fn new(bass: bool) -> Browser {
        Browser {
            tab: Tab::Sounds,
            folded: false,
            seg: Seg::Mine,
            cat: Cat::new(bass),
            slot: None,
            suggest: false,
            focus: false,
        }
    }

    /// Where an add goes: the add mode's slot, else after the open unit, else at the end.
    pub fn add_at(&self, b: &Board, sel: Option<u32>) -> usize {
        match self.slot {
            Some(Slot::Add { at }) => at.min(b.blocks.len()),
            _ => sel
                .and_then(|u| b.index_of(u))
                .map(|i| i + 1)
                .unwrap_or(b.blocks.len()),
        }
    }

    /// The unit the add mode swaps out, if it's swapping.
    pub fn swap_target(&self) -> Option<u32> {
        match self.slot {
            Some(Slot::Swap { uid }) => Some(uid),
            _ => None,
        }
    }
}

/// The catalogue group that fits a slot (the review's §6.2): after an amp its cab; a chain with no amp, the amps;
/// at the end of a whole rig (amp and cab in), the delays; else everything (None).
pub fn slot_group(b: &Board, at: usize, bass: bool) -> Option<usize> {
    let has = |k: Kind| b.blocks.iter().any(|x| x.def().family() == k);
    let before = at.checked_sub(1).and_then(|i| b.blocks.get(i));
    if before.is_some_and(|x| x.def().family() == Kind::Amp) && !has(Kind::Cab) {
        return Some(if bass { 13 } else { 2 });
    }
    if !has(Kind::Amp) {
        return Some(if bass { 1 } else { 0 });
    }
    if at >= b.blocks.len() && has(Kind::Cab) {
        return Some(10);
    }
    None
}

/// The add mode's line: "Adding after Mean Green · pick a unit · Esc cancels", "Adding at the start", "Replacing
/// Perspex 100 · Esc cancels".
pub fn slot_line(b: &Board, slot: Slot) -> String {
    let name = |i: usize| b.blocks.get(i).map(|x| x.def().shown_name().to_string());
    match slot {
        Slot::Add { at } => match at.checked_sub(1).and_then(name) {
            Some(n) => format!("Adding after {n}  \u{b7}  pick a unit  \u{b7}  Esc cancels"),
            None if b.blocks.is_empty() => {
                "Adding your first unit  \u{b7}  pick one  \u{b7}  Esc cancels".into()
            }
            None => "Adding at the start  \u{b7}  pick a unit  \u{b7}  Esc cancels".into(),
        },
        Slot::Swap { uid } => match b.index_of(uid).and_then(name) {
            Some(n) => format!("Replacing {n}  \u{b7}  Esc cancels"),
            None => "Replacing a unit  \u{b7}  Esc cancels".into(),
        },
    }
}

impl RoomView {
    /// The add mode's line for the board as it is (None when there's no add mode).
    pub(super) fn slot_words(&mut self, st: &AppState) -> Option<String> {
        let slot = self.browser.slot?;
        let b = self.rack.board_now(st);
        Some(slot_line(&b, slot))
    }

    /// Start the add mode (the chain's +, a unit's Swap): the browser on Gear, unfolded, its group the one that fits.
    pub(super) fn start_slot(&mut self, st: &mut AppState, slot: Slot) {
        let b = self.rack.board_now(st);
        let bass = st.instrument().is_bass();
        self.browser.slot = Some(slot);
        self.browser.tab = Tab::Gear;
        self.browser.folded = false;
        self.browser.suggest = false;
        self.browser.focus = true;
        self.browser.cat.query.clear();
        self.browser.cat.sel = 0;
        self.browser.cat.scroll = 0.0;
        self.browser.cat.group = match slot {
            Slot::Add { at } => slot_group(&b, at, bass),
            Slot::Swap { uid } => b.index_of(uid).map(|i| {
                let blk = b.blocks[i];
                match catalogue::block_group(&blk) {
                    Some(g) => g,
                    None => catalogue::model_group(blk.model),
                }
            }),
        };
        self.typing = None;
        self.tut_event(super::tutorial::Event::SlotOpened);
    }

    /// The browser on Sounds (the name picker, L): the list that fits what plays.
    pub(super) fn open_sounds(&mut self, st: &mut AppState) {
        self.browser.tab = Tab::Sounds;
        self.browser.folded = false;
        self.browser.focus = true;
        self.browser.slot = None;
        self.browser.seg = if self.source_now(st) == Source::Song {
            Seg::Song
        } else if self.saved.is_empty() {
            Seg::Starters
        } else {
            Seg::Mine
        };
        self.sounds.moved();
    }

    /// The browser on Gear (C).
    pub(super) fn open_gear(&mut self) {
        self.browser.tab = Tab::Gear;
        self.browser.folded = false;
        self.browser.focus = true;
    }
}

/// The browser in `r`: its tabs and fold key, then the tab; folded, a rail of two icons.
pub fn panel(room: &mut RoomView, ui: &Ui, st: &mut AppState, r: Rect) {
    draw::card(ui.painter(), r, px(18.0));
    if room.browser.folded {
        rail(room, ui, st, r);
        return;
    }
    if ui.ctx().input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(r) {
        room.browser.focus = true;
    }
    let inner = r.shrink2(vec2(px(14.0), px(12.0)));
    let tabs = Rect::from_min_size(inner.min, vec2(inner.width() - px(40.0), px(36.0)));
    let labels = ["Sounds", "Gear"];
    let sel = Some(if room.browser.tab == Tab::Sounds { 0 } else { 1 });
    let o = Segmented {
        size: 13.0,
        r: 15.0,
        inner_r: 11.0,
        pad: 4.0,
        ..Segmented::new(&labels, sel)
    };
    let (rects, hit) = widgets::segmented(ui, tabs, "room-browser-tabs", &o);
    if let Some(gr) = rects.get(1) {
        room.anchor("room-browser-gear", *gr);
    }
    if let Some(sr) = rects.first() {
        room.anchor("room-browser-sounds", *sr);
    }
    if let Some(i) = hit {
        let t_ = if i == 0 { Tab::Sounds } else { Tab::Gear };
        if t_ != room.browser.tab {
            room.browser.tab = t_;
            room.typing = None;
            if t_ == Tab::Sounds {
                room.browser.slot = None;
            }
        }
    }
    let fold = Rect::from_min_size(
        pos2(inner.max.x - px(32.0), inner.min.y + px(2.0)),
        vec2(px(32.0), px(32.0)),
    );
    let icon = |p: &egui::Painter, c: Pos2, s: f32, col: Color32| draw::icon_chev(p, c, s * 0.8, col, 1.0);
    let resp = draw::key(ui, fold, "room-browser-fold", KeyLook::Dark, "", "", Some(&icon));
    if resp.hovered() {
        room.rack.tip = Some((
            "Fold the browser: the knobs get the width".into(),
            String::new(),
            pos2(fold.center().x, fold.max.y + px(4.0)),
            Align2::RIGHT_TOP,
        ));
    }
    if resp.clicked() {
        room.browser.folded = true;
        room.browser.slot = None;
        room.typing = None;
    }
    let body = Rect::from_min_max(pos2(inner.min.x, tabs.max.y + px(10.0)), inner.max);
    room.anchor("room-browser", r);
    match room.browser.tab {
        Tab::Sounds => sounds::tab(room, ui, st, body),
        Tab::Gear => catalogue::gear(room, ui, st, body),
    }
}

/// The folded browser: Sounds and Gear as icons, a key to unfold.
fn rail(room: &mut RoomView, ui: &Ui, st: &mut AppState, r: Rect) {
    let x = r.center().x;
    let k = px(32.0);
    let mut y = r.min.y + px(12.0);
    let unfold = Rect::from_center_size(pos2(x, y + k / 2.0), vec2(k, k));
    let icon = |p: &egui::Painter, c: Pos2, s: f32, col: Color32| draw::icon_chev(p, c, s * 0.8, col, -1.0);
    if draw::key(
        ui,
        unfold,
        "room-browser-unfold",
        KeyLook::Dark,
        "",
        "",
        Some(&icon),
    )
    .clicked()
    {
        room.browser.folded = false;
    }
    y += k + px(14.0);
    for (tab_, label, id) in [
        (Tab::Sounds, "Sounds", "room-rail-sounds"),
        (Tab::Gear, "Gear", "room-rail-gear"),
    ] {
        let kr = Rect::from_center_size(pos2(x, y + k / 2.0), vec2(k, k));
        let look = if room.browser.tab == tab_ {
            KeyLook::Lit
        } else {
            KeyLook::Dark
        };
        let resp = match tab_ {
            Tab::Sounds => draw::key(ui, kr, id, look, "", "", Some(&draw::icon_list)),
            Tab::Gear => draw::key(ui, kr, id, look, "", "", Some(&draw::icon_grid)),
        };
        if resp.hovered() {
            room.rack.tip = Some((
                format!("{label}: open the browser on it"),
                if tab_ == Tab::Sounds { "L" } else { "C" }.into(),
                pos2(kr.min.x - px(6.0), kr.center().y),
                Align2::RIGHT_CENTER,
            ));
        }
        if resp.clicked() {
            match tab_ {
                Tab::Sounds => room.open_sounds(st),
                Tab::Gear => room.open_gear(),
            }
        }
        y += k + px(10.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_audio::board::Block;

    fn board(ids: &[&str]) -> Board {
        Board::new(ids.iter().map(|i| Block::of(i).expect("model")).collect()).renewed()
    }

    #[test]
    fn the_add_mode_says_where_and_how_to_leave() {
        let b = board(&["green", "amp_crunch", "cab_4x12"]);
        let after = slot_line(&b, Slot::Add { at: 1 });
        assert!(after.starts_with("Adding after Mean Green"), "{after}");
        assert!(after.ends_with("Esc cancels"), "{after}");
        assert!(slot_line(&b, Slot::Add { at: 0 }).starts_with("Adding at the start"));
        assert!(slot_line(&Board::default(), Slot::Add { at: 0 }).starts_with("Adding your first unit"));
        let swap = slot_line(&b, Slot::Swap { uid: b.blocks[1].uid });
        assert!(swap.starts_with("Replacing "), "{swap}");
        assert!(swap.contains(&b.blocks[1].def().shown_name()), "{swap}");
    }

    #[test]
    fn the_add_mode_opens_on_a_family_that_fits() {
        // after an amp with no cab: the cabs
        let b = board(&["green", "amp_crunch"]);
        assert_eq!(slot_group(&b, 2, false), Some(2));
        assert_eq!(slot_group(&b, 2, true), Some(13));
        // no amp yet: the amps
        assert_eq!(slot_group(&board(&["green"]), 1, false), Some(0));
        assert_eq!(slot_group(&Board::default(), 0, true), Some(1));
        // at the end of a whole rig: the delays
        let whole = board(&["green", "amp_crunch", "cab_4x12"]);
        assert_eq!(slot_group(&whole, 3, false), Some(10));
        // in the middle: everything
        assert_eq!(slot_group(&whole, 1, false), None);
    }

    #[test]
    fn an_add_goes_into_the_slot_else_after_the_open_unit() {
        let b = board(&["green", "amp_crunch", "cab_4x12"]);
        let mut br = Browser::new(false);
        assert_eq!(br.add_at(&b, None), 3);
        assert_eq!(br.add_at(&b, Some(b.blocks[0].uid)), 1);
        br.slot = Some(Slot::Add { at: 2 });
        assert_eq!(br.add_at(&b, Some(b.blocks[0].uid)), 2);
        br.slot = Some(Slot::Add { at: 9 });
        assert_eq!(br.add_at(&b, None), 3, "never past the end");
        assert_eq!(br.swap_target(), None);
        br.slot = Some(Slot::Swap { uid: 7 });
        assert_eq!(br.swap_target(), Some(7));
    }
}
