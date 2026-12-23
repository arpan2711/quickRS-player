//! The amp room's one knob panel (P54.24, the round-2 review's §6.2): two tabs, "Whole sound" (the six quick
//! controls and the goal chips, `rig::quick`) and the selected unit ("Mean Green · Overdrive pedal"), whose pages are
//! its Face (every control on it turns; its controls as a list on a toggle) and what the editor overlay had: Back
//! panel, Info, Starting points, Tempo, Mic. Selecting a unit opens its tab; Esc or a click on the chain's empty
//! well goes back to Whole sound. Replaces the Quick controls card, the Open unit card and the editor overlay with
//! its own A/B and Undo pair (one history serves the header, the keys and the toast).

use eframe::egui;
use egui::{Align2, Color32, Rect, Ui, pos2, vec2};
use qrs_audio::board::{Block, Face, Kind};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, Segmented};

use super::RoomView;
use super::stage::Entry;
use crate::pedalfaces as faces;
use crate::player::board::{Rack, UnitPage};
use crate::state::AppState;

/// Where a unit's face starts under the inspector's top (its tabs, then its pages' row).
pub const UNIT_TOP: f32 = 96.0;

/// A unit's page in the inspector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Face,
    Unit(UnitPage),
}

/// The knob panel's own state.
pub struct Insp {
    /// "Whole sound" chosen while a unit is selected (the unit stays lit in the chain).
    pub whole: bool,
    /// The unit page shown.
    pub page: Page,
    /// The selection last frame (a new one opens its tab on its face).
    last_sel: Option<u32>,
}

impl Default for Insp {
    fn default() -> Self {
        Insp {
            whole: true,
            page: Page::Face,
            last_sel: None,
        }
    }
}

impl Insp {
    /// Follow the chain's selection: a new unit opens its tab on its face; none goes back to Whole sound.
    pub fn follow(&mut self, sel: Option<u32>) {
        if sel != self.last_sel {
            self.last_sel = sel;
            self.whole = sel.is_none();
            self.page = Page::Face;
        }
    }

    #[cfg(feature = "shots")]
    /// Show a unit's page (screenshots).
    pub fn show(&mut self, sel: Option<u32>, page: Page) {
        self.last_sel = sel;
        self.whole = sel.is_none();
        self.page = page;
    }

    /// Whether the Whole sound tab is showing.
    pub fn showing_whole(&self, sel: Option<u32>) -> bool {
        self.whole || sel.is_none()
    }
}

/// A unit's pages, in order, by what it has.
pub fn pages(blk: &Block) -> Vec<(Page, &'static str, &'static str)> {
    let def = blk.def();
    let mut v = vec![(Page::Face, "Face", "Face")];
    if def.has_back() {
        v.push((Page::Unit(UnitPage::Back), "Back panel", "Back"));
    }
    v.push((Page::Unit(UnitPage::Info), "Info", "Info"));
    if !def.file {
        v.push((Page::Unit(UnitPage::Starts), "Starting points", "Starts"));
    }
    if Rack::tempo_knob(def).is_some() {
        v.push((Page::Unit(UnitPage::Tempo), "Tempo", "Tempo"));
    }
    if def.face == Face::Cab && def.knob_index("mic_type").is_some() {
        v.push((Page::Unit(UnitPage::Mic), "Mic", "Mic"));
    }
    v
}

/// The unit tab's words: its name and what it is ("Mean Green · Overdrive pedal"); a capture by its short name.
pub fn unit_tab_label(blk: &Block) -> String {
    let def = blk.def();
    let name = match Rack::file_name(blk) {
        Some(n) if def.file => super::rig::short_capture_name(&n),
        _ => def.shown_name().to_string(),
    };
    format!("{name} \u{b7} {}", super::plain::unit_words(blk))
}

/// The knob panel in `r`.
pub fn panel(room: &mut RoomView, ui: &Ui, st: &mut AppState, r: Rect) {
    let p = ui.painter().clone();
    let th = t();
    let ctx = ui.ctx().clone();
    super::draw::card(&p, r, px(18.0));
    room.anchor("room-inspector", r);
    let b = room.rack.board_now(st);
    let sel = room.rack.board.sel.filter(|u| b.index_of(*u).is_some());
    room.insp.follow(sel);
    let blk = sel.and_then(|u| b.index_of(u)).map(|i| b.blocks[i]);
    let whole = room.insp.showing_whole(sel);
    // the tabs: Whole sound, the unit (or, with none selected, a way to open one)
    let tabs = Rect::from_min_size(
        r.min + vec2(px(14.0), px(12.0)),
        vec2((r.width() - px(28.0)).min(px(560.0)), px(36.0)),
    );
    let second = match &blk {
        Some(x) => unit_tab_label(x),
        None => "A unit: click one in the chain".into(),
    };
    let labels = ["Whole sound", second.as_str()];
    let widths = {
        let w = widgets::segment_widths(&ctx, &labels, 13.0, 4.0);
        let first = w[0].max(px(130.0));
        Some(vec![first, (tabs.width() - first - px(12.0)).max(px(60.0))])
    };
    let o = Segmented {
        size: 13.0,
        r: 15.0,
        inner_r: 11.0,
        pad: 4.0,
        widths,
        ..Segmented::new(&labels, Some(if whole { 0 } else { 1 }))
    };
    let (rects, hit) = widgets::segmented(ui, tabs, "room-insp-tabs", &o);
    if let Some(wr) = rects.first() {
        room.anchor("room-whole", *wr);
    }
    match hit {
        Some(0) => room.insp.whole = true,
        Some(1) => match sel {
            Some(_) => room.insp.whole = false,
            // (no unit: the amp, else the first unit, opens)
            None => {
                let first = b.first(Kind::Amp).or((!b.blocks.is_empty()).then_some(0));
                if let Some(i) = first {
                    room.rack.board.sel = Some(b.blocks[i].uid);
                }
            }
        },
        _ => {}
    }
    if let (Some(x), Some(ur)) = (&blk, rects.get(1)) {
        super::plain::hover(&mut room.rack.tip, ui, *ur, x.def().family().label());
    }
    // a first visit's hint, never a tour that starts by itself (the review's §6.4)
    let hint_x = tabs.max.x + px(16.0);
    if whole
        && !room.tutorial.running()
        && st.config.get(super::tutorial::KEY).is_none()
        && r.max.x - hint_x > px(250.0)
    {
        let resp = super::rig::link(
            ui,
            pos2(hint_x, tabs.center().y),
            "room-tutorial-hint",
            "New here? Tutorial builds your first sound \u{203a}",
            Align2::LEFT_CENTER,
            11.5,
        );
        if resp.clicked() {
            room.tutorial.start(super::tutorial::Kind::Build);
        }
    }
    let body = Rect::from_min_max(pos2(r.min.x, tabs.max.y), r.max);
    match blk {
        Some(blk) if !whole => unit(room, ui, st, r, body, blk),
        _ => super::rig::quick(room, ui, st, body),
    }
    let _ = th;
}

/// The unit tab: its pages' row (with the MODELLED / NAM switch and its "i"), the page, its actions along the foot.
fn unit(room: &mut RoomView, ui: &Ui, st: &mut AppState, card: Rect, body: Rect, blk: Block) {
    unit_card(room, ui, st, card, body, blk);
    // a delay's or reverb's knob turned: the tutorial's mix step (P54.24)
    if matches!(blk.def().kind, Kind::Delay | Kind::Reverb) {
        let b = room.rack.board_now(st);
        if b.index_of(blk.uid).is_some_and(|i| b.blocks[i].v != blk.v) {
            room.tut_event(super::tutorial::Event::MixChanged);
        }
    }
}

fn unit_card(room: &mut RoomView, ui: &Ui, st: &mut AppState, card: Rect, body: Rect, blk: Block) {
    let p = ui.painter().clone();
    let th = t();
    let ctx = ui.ctx().clone();
    let def = blk.def();
    let list = pages(&blk);
    if !list.iter().any(|x| x.0 == room.insp.page) {
        room.insp.page = Page::Face;
    }
    // the pages, as chips; the switch at the right (amps, when captures are on)
    let ry = body.min.y + px(22.0);
    let sw_w = if crate::captures::ON && def.kind == Kind::Amp {
        px(220.0)
    } else {
        0.0
    };
    let room_w = card.width() - px(28.0) - sw_w - px(40.0);
    let long: f32 = list
        .iter()
        .map(|x| super::draw::chip_w(&ctx, x.1, false, 11.0) + px(5.0))
        .sum();
    let short = long > room_w;
    let mut x = card.min.x + px(14.0);
    for (pg, l_long, l_short) in &list {
        let l = if short { *l_short } else { *l_long };
        let w = super::draw::chip_w(&ctx, l, false, 11.0);
        let cr = Rect::from_min_size(pos2(x, ry - px(12.0)), vec2(w, px(24.0)));
        x = cr.max.x + px(5.0);
        if super::draw::chip(
            ui,
            cr,
            ("room-unit-page", l),
            l,
            None,
            room.insp.page == *pg,
            11.0,
        )
        .clicked()
        {
            room.insp.page = *pg;
        }
    }
    let entry = match Rack::file_name(&blk) {
        Some(_) if def.file && blk.asset != 0 => Entry::Capture(blk.asset),
        _ => Entry::Model(blk.model),
    };
    // (a unit with an Info page says it there: one way in, not two side by side)
    if !list.iter().any(|x| x.0 == Page::Unit(UnitPage::Info))
        && super::catalogue::info_dot(ui, pos2(x + px(12.0), ry), "room-unit-i").clicked()
    {
        room.info = Some(entry);
    }
    if sw_w > 0.0 {
        let sw = Rect::from_min_size(
            pos2(card.max.x - px(14.0) - sw_w, ry - px(13.0)),
            vec2(sw_w, px(26.0)),
        );
        if room.rack.amp_switch(ui, st, sw, blk) && ui.rect_contains_pointer(sw) && room.rack.tip.is_none() {
            room.rack.tip = Some((
                if def.file {
                    "MODELLED plays our amp and turns this capture off".into()
                } else {
                    format!("NAM plays a capture and turns {} off", def.name)
                },
                String::new(),
                pos2(sw.center().x, sw.max.y + px(6.0)),
                Align2::CENTER_TOP,
            ));
        }
    }
    // the page
    let ay = card.max.y - px(20.0);
    match room.insp.page {
        Page::Face => {
            let base = Rect::from_min_max(pos2(card.min.x, card.min.y + px(UNIT_TOP - 42.0)), card.max);
            let (fr, side) = super::rig::unit_rects(base, &blk, room.rig_ui.list_open);
            let hot = room.rack.unit_face(ui, st, blk, fr, "room-unit");
            if !blk.on {
                paint::wash(&p, fr, Color32::BLACK, 0.35);
            }
            if let Some(l) = side {
                super::rig::knob_list(room, ui, st, l, blk, hot);
            }
            if faces::silver::missing(&blk) {
                text::draw(
                    &p,
                    "No capture loaded: you hear yourself dry. Choose capture\u{2026} below picks one.",
                    pos2(card.min.x + px(20.0), ay - px(24.0)),
                    Align2::LEFT_CENTER,
                    Style::new(11.0, 700, th.accent_ink),
                    Some(card.width() - px(40.0)),
                );
            }
        }
        Page::Unit(up) => {
            let pr = Rect::from_min_max(
                pos2(card.min.x + px(14.0), ry + px(20.0)),
                pos2(card.max.x - px(14.0), ay - px(18.0)),
            );
            room.rack.unit_page(ui, st, pr, blk, up);
        }
    }
    // the actions along the foot, as keys, at the left; the list toggle at the right on the face
    let mut acts: Vec<(&str, &str)> = vec![(if blk.on { "Turn off" } else { "Turn on" }, "on")];
    if def.file {
        acts.push((
            if matches!(def.id, "cab_ir" | "space_ir") {
                "Choose IR\u{2026}"
            } else {
                "Choose capture\u{2026}"
            },
            "choose",
        ));
    } else {
        acts.push(("Defaults", "defaults"));
    }
    acts.push(("Swap\u{2026}", "swap"));
    acts.push(("Remove", "remove"));
    let mut ax = card.min.x + px(14.0);
    let mut hit = None;
    for (s, id) in &acts {
        let w = super::draw::key_w(&ctx, s, "", false) - px(4.0);
        let kr = Rect::from_min_size(pos2(ax, ay - px(15.0)), vec2(w, px(28.0)));
        // (an empty unit's one job is to be given a capture: the lit key)
        let look = if *id == "choose" && faces::silver::missing(&blk) {
            super::draw::KeyLook::Amber
        } else {
            super::draw::KeyLook::Dark
        };
        let resp = super::draw::key(ui, kr, ("room-unit-act", *id), look, s, "", None);
        ax = kr.max.x + px(6.0);
        if *id == "swap" && resp.hovered() {
            room.rack.tip = Some((
                format!(
                    "Put another unit in place of {}: the browser opens on its family",
                    def.shown_name()
                ),
                String::new(),
                pos2(resp.rect.center().x, resp.rect.min.y - px(4.0)),
                Align2::CENTER_BOTTOM,
            ));
        }
        if resp.clicked() {
            hit = Some(*id);
        }
    }
    match hit {
        Some("on") => room.rack.toggle_block(st, blk.uid),
        Some("choose") => room.rack.choose_file(blk),
        Some("defaults") => room.rack.block_defaults(st, blk),
        Some("remove") => room.rack.remove_block(st, blk.uid),
        Some("swap") => room.start_slot(st, super::browser::Slot::Swap { uid: blk.uid }),
        _ => {}
    }
    if room.insp.page == Page::Face {
        let l = if room.rig_ui.list_open {
            "Hide the list"
        } else {
            "Controls as a list"
        };
        let lw = text::width(&ctx, l, Style::new(11.5, 700, th.accent_ink));
        if card.max.x - px(20.0) - lw > ax + px(12.0)
            && super::rig::link(
                ui,
                pos2(card.max.x - px(20.0), ay),
                "room-unit-list",
                l,
                Align2::RIGHT_CENTER,
                11.5,
            )
            .clicked()
        {
            room.rig_ui.list_open = !room.rig_ui.list_open;
        }
    }
}

/// The page an E steps to (P54.24: E opened the editor overlay; now it steps through the unit's pages).
pub fn next_page(blk: &Block, now: Page) -> Page {
    let list = pages(blk);
    let i = list.iter().position(|x| x.0 == now).unwrap_or(0);
    list[(i + 1) % list.len()].0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_selection_opens_its_tab_and_none_goes_back_to_the_whole_sound() {
        let mut i = Insp::default();
        assert!(i.showing_whole(None));
        i.follow(Some(3));
        assert!(!i.showing_whole(Some(3)));
        i.page = Page::Unit(UnitPage::Info);
        // Whole sound chosen while the unit stays selected
        i.whole = true;
        i.follow(Some(3));
        assert!(i.showing_whole(Some(3)), "the same selection keeps the choice");
        // another unit: its tab, on its face
        i.follow(Some(4));
        assert!(!i.showing_whole(Some(4)));
        assert_eq!(i.page, Page::Face);
        i.follow(None);
        assert!(i.showing_whole(None));
    }

    #[test]
    fn a_units_pages_are_what_it_has() {
        let amp = Block::of("amp_crunch").unwrap();
        let p: Vec<&str> = pages(&amp).iter().map(|x| x.1).collect();
        assert_eq!(p[0], "Face");
        assert!(p.contains(&"Info") && p.contains(&"Starting points"));
        let delay = Block::of("analog_delay").unwrap();
        assert!(
            pages(&delay).iter().any(|x| x.1 == "Tempo"),
            "a delay's time follows a tempo"
        );
        let nam = Block::of("amp_nam").unwrap();
        assert!(
            !pages(&nam).iter().any(|x| x.1 == "Starting points"),
            "a capture has no starting points"
        );
        // E steps round them
        let mut pg = Page::Face;
        for _ in 0..pages(&amp).len() {
            pg = next_page(&amp, pg);
        }
        assert_eq!(pg, Page::Face);
    }

    #[test]
    fn the_unit_tab_says_what_it_is() {
        let g = Block::of("green").unwrap();
        let l = unit_tab_label(&g);
        assert!(l.starts_with(&g.def().shown_name()), "{l}");
        assert!(l.contains(" \u{b7} "), "{l}");
    }
}
