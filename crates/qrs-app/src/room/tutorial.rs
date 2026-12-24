//! The amp room's Tutorial (P54.24, the round-2 review's §6.5; owner: "it has to be nicely usable ... a Tutorial
//! button"). Two, from the header's Tutorial key, never started by themselves:
//! - **Build your first sound**: eight steps, each done by doing it (play, load Crunch, more drive, undo and redo,
//!   add a delay, set its mix, save, use it in songs); a step that can't be detected has a small "Got it".
//! - **Quick tour**: five cards (Next / Back).
//!
//! Each step lights its target (a spotlight in a backdrop dimmed to 55% of the theme's base, an amber ring that
//! pulses once) and puts a card beside it: a short title, one sentence, "x / N · Back · Skip". The target stays
//! clickable and the rest of the room is blocked; Esc skips. config.json `room_tutorial` = {"build": the last step
//! reached, "tour": true once finished} (a new key, additive).

use std::time::Instant;

use eframe::egui;
use egui::{Align2, Color32, CursorIcon, Rect, Sense, Stroke, Ui, pos2, vec2};
use qrs_audio::board::Kind as UnitKind;
use qrs_library::Config;
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::interact;

use super::RoomView;
use crate::state::AppState;

/// config.json's key.
pub const KEY: &str = "room_tutorial";

/// Which tutorial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Build,
    Tour,
}

/// What happened in the room, for the step waiting on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The input peaked over -40 dBFS for half a second.
    InputHeard,
    /// A starting rig was put on.
    StarterLoaded,
    /// Drive turned (the Whole sound knob) or a goal chip used.
    DriveChanged,
    Undo,
    Redo,
    /// The browser went into its add mode (the + or a Swap).
    SlotOpened,
    /// A unit of this family was added.
    Added(UnitKind),
    /// A delay's or reverb's mix was turned.
    MixChanged,
    /// A sound was saved.
    Saved,
}

/// A step: what it lights, its card, how it ends.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    /// The room's anchor it lights (`RoomView::anchor`).
    pub anchor: &'static str,
    pub title: &'static str,
    pub text: &'static str,
    /// Waits for something done (no Next): the small link that passes it anyway, if any.
    pub pass: Option<&'static str>,
}

/// Build your first sound (the review's table).
pub const BUILD: [Step; 8] = [
    Step {
        anchor: "room-input",
        title: "Play something",
        text: "The bar should move. Too quiet? Click Calibrate.",
        pass: Some("It moves"),
    },
    Step {
        anchor: "room-starter-crunch",
        title: "Start from a sound",
        text: "Load Crunch. Hear it first if you like.",
        pass: None,
    },
    Step {
        // (the whole knob panel: Drive and the goal chips must take clicks; lighting only the Whole sound tab
        // blocked both and the card covered Drive, so the step couldn't be done; 0.6.0 QA)
        anchor: "room-inspector",
        title: "Make it yours",
        text: "Turn Drive up, or click More crunch.",
        pass: None,
    },
    Step {
        anchor: "room-undo",
        title: "Changed your mind?",
        text: "Undo takes back the last change. Try it, then Redo.",
        pass: Some("Got it"),
    },
    Step {
        anchor: "room-chain-plus",
        title: "Add a delay",
        text: "Click +, then pick a delay from the list.",
        pass: Some("Do it for me"),
    },
    Step {
        anchor: "room-inspector",
        title: "Set how much echo",
        text: "Turn its Mix: about a quarter is a good start.",
        pass: Some("Got it"),
    },
    Step {
        anchor: "room-save",
        title: "Keep it",
        text: "Save it and give it a name.",
        pass: None,
    },
    Step {
        anchor: "room-songs",
        title: "Use it in songs",
        text: "Songs set to \u{201c}Your sound\u{201d} play this. In a song: Pedalboard tile, Yours.",
        pass: None,
    },
];

/// The quick tour: five cards.
pub const TOUR: [Step; 5] = [
    Step {
        anchor: "room-sound",
        title: "Your sound",
        text: "Pick one here, or step through them with \u{25c0} \u{25b6}.",
        pass: None,
    },
    Step {
        anchor: "room-tools",
        title: "Undo, compare, save",
        text: "Undo a change, hear the saved version, save.",
        pass: None,
    },
    Step {
        anchor: "room-chain-band",
        title: "Your chain",
        text: "Your gear in order. Scenes are four versions of it.",
        pass: None,
    },
    Step {
        anchor: "room-inspector",
        title: "The knobs",
        text: "Knobs for the whole sound, or for the unit you clicked.",
        pass: None,
    },
    Step {
        anchor: "room-browser",
        title: "The browser",
        text: "Sounds to load, gear to add. Search finds either.",
        pass: None,
    },
];

/// The tutorial's state.
#[derive(Default)]
pub struct Tutorial {
    pub kind: Option<Kind>,
    /// The step (0-based).
    pub step: usize,
    /// The Tutorial key's menu is open; where the key is.
    pub menu: bool,
    pub menu_at: Option<Rect>,
    /// Step 4: an undo seen, waiting for the redo.
    pub(super) undid: bool,
    /// Step 5: the add mode is open (the light moves to the browser).
    pub slot_open: bool,
    /// Step 1: since when the input has been over the line.
    pub(super) heard_since: Option<Instant>,
    /// When the step began (the ring's one pulse).
    pub(super) since: Option<Instant>,
    /// Screenshots: hold still.
    pub shot: bool,
}

impl Tutorial {
    pub fn running(&self) -> bool {
        self.kind.is_some()
    }

    pub fn steps(&self) -> &'static [Step] {
        match self.kind {
            Some(Kind::Tour) => &TOUR,
            _ => &BUILD,
        }
    }

    pub fn current(&self) -> Option<&'static Step> {
        self.kind?;
        self.steps().get(self.step)
    }

    pub fn start(&mut self, k: Kind) {
        self.kind = Some(k);
        self.step = 0;
        self.menu = false;
        self.undid = false;
        self.slot_open = false;
        self.heard_since = None;
        self.since = Some(Instant::now());
    }

    /// Go to step `n` (Back, a step done).
    pub fn go(&mut self, n: usize) {
        self.step = n;
        self.undid = false;
        self.slot_open = false;
        self.heard_since = None;
        self.since = Some(Instant::now());
    }

    /// Stop (Skip, Esc, Done): how far it got is kept.
    pub fn stop(&mut self, cfg: &mut Config) {
        if let Some(k) = self.kind.take() {
            let done = self.step + 1 >= self.steps_of(k).len();
            remember(cfg, k, self.step + 1, done);
        }
        self.menu = false;
    }

    fn steps_of(&self, k: Kind) -> &'static [Step] {
        match k {
            Kind::Tour => &TOUR,
            Kind::Build => &BUILD,
        }
    }

    /// Next (a passive card, a passed step); past the last it finishes.
    pub fn next(&mut self, cfg: &mut Config) {
        if self.step + 1 >= self.steps().len() {
            self.stop(cfg);
        } else {
            let n = self.step + 1;
            self.go(n);
        }
    }

    /// Something happened: the step waiting on it is done. Returns whether it moved on.
    pub fn on(&mut self, ev: Event) -> bool {
        if self.kind != Some(Kind::Build) {
            return false;
        }
        let done = match (self.step, ev) {
            (0, Event::InputHeard) => true,
            (1, Event::StarterLoaded) => true,
            (2, Event::DriveChanged) => true,
            (3, Event::Undo) => {
                self.undid = true;
                false
            }
            (3, Event::Redo) => self.undid,
            (4, Event::SlotOpened) => {
                self.slot_open = true;
                false
            }
            (4, Event::Added(UnitKind::Delay)) => true,
            (5, Event::MixChanged) => true,
            (6, Event::Saved) => true,
            _ => false,
        };
        if done {
            let n = self.step + 1;
            self.go(n);
        }
        done
    }

    /// The input level each frame (step 1): over -40 dBFS for half a second is "heard".
    pub fn level(&mut self, peak_db: f32, now: Instant) -> bool {
        if self.kind != Some(Kind::Build) || self.step != 0 {
            return false;
        }
        if peak_db > -40.0 {
            let since = *self.heard_since.get_or_insert(now);
            if now.duration_since(since).as_secs_f32() >= 0.5 {
                return self.on(Event::InputHeard);
            }
        } else {
            self.heard_since = None;
        }
        false
    }

    /// The anchor the step lights now (step 5 moves to the browser once the add mode is open).
    pub fn anchor(&self) -> Option<&'static str> {
        let s = self.current()?;
        if self.kind == Some(Kind::Build) && self.step == 4 && self.slot_open {
            return Some("room-browser");
        }
        Some(s.anchor)
    }
}

/// How far a tutorial got, kept in config.json `room_tutorial` (additive: other keys kept).
pub fn remember(cfg: &mut Config, k: Kind, reached: usize, done: bool) {
    let mut m = cfg
        .get(KEY)
        .and_then(serde_json::Value::as_object)
        .cloned()
        .unwrap_or_default();
    match k {
        Kind::Build => {
            let had = m.get("build").and_then(serde_json::Value::as_u64).unwrap_or(0) as usize;
            m.insert("build".into(), serde_json::json!(had.max(reached)));
        }
        Kind::Tour => {
            if done {
                m.insert("tour".into(), serde_json::json!(true));
            }
        }
    }
    cfg.set(KEY, serde_json::Value::Object(m));
}

/// The step a tutorial last reached (the menu says it).
pub fn reached(cfg: &Config, k: Kind) -> usize {
    let m = cfg.get(KEY);
    match k {
        Kind::Build => m
            .and_then(|m| m.get("build"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as usize,
        Kind::Tour => {
            usize::from(m.and_then(|m| m.get("tour")).and_then(serde_json::Value::as_bool) == Some(true))
        }
    }
}

impl RoomView {
    /// A place the tutorial can light, by its id (laid out this frame).
    pub(super) fn anchor(&mut self, id: &'static str, r: Rect) {
        self.anchors.retain(|a| a.0 != id);
        self.anchors.push((id, r));
    }

    pub(super) fn anchor_rect(&self, id: &str) -> Option<Rect> {
        self.anchors.iter().find(|a| a.0 == id).map(|a| a.1)
    }

    /// Something happened, for the tutorial.
    pub(super) fn tut_event(&mut self, ev: Event) {
        self.tutorial.on(ev);
    }

    /// The tutorial each frame: the input level, a step's start (step 2 opens the starters, step 3 the Whole sound
    /// tab), its menu and its overlay, over everything.
    pub(super) fn tutorial_ui(&mut self, ui: &Ui, st: &mut AppState, area: Rect) {
        if self.tutorial.menu {
            self.tutorial_menu(ui, st, area);
        }
        if !self.tutorial.running() {
            return;
        }
        if !self.tutorial.shot {
            self.tutorial.level(self.listen.peak_db, Instant::now());
        }
        if self.tutorial.kind == Some(Kind::Build) {
            match self.tutorial.step {
                1 if self.browser.tab != super::browser::Tab::Sounds
                    || self.browser.seg != super::sounds::Seg::Starters
                    || self.browser.folded =>
                {
                    self.browser.tab = super::browser::Tab::Sounds;
                    self.browser.seg = super::sounds::Seg::Starters;
                    self.browser.folded = false;
                    self.sounds.moved();
                }
                2 => self.insp.whole = true,
                _ => {}
            }
        }
        let Some(step) = self.tutorial.current() else {
            self.tutorial.stop(&mut st.config);
            st.save_config();
            return;
        };
        let id = self.tutorial.anchor().unwrap_or(step.anchor);
        // (the save step with the sheet open: the sheet is what takes the name and the Save, so it's lit)
        let id = if id == "room-save" && self.save.is_some() {
            "room-save-sheet"
        } else {
            id
        };
        // (a target not on screen this frame (the Crunch card in a short window): the list it's in, else the
        // card alone in the middle)
        let target = self
            .anchor_rect(id)
            .or_else(|| match id {
                "room-starter-crunch" => self.anchor_rect("room-browser"),
                _ => None,
            })
            .map(|r| r.expand(px(8.0)));
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        // the backdrop: 55% of the base, around the light
        let dim = th.base.gamma_multiply(0.55);
        let hole = target.unwrap_or(Rect::from_center_size(area.center(), vec2(0.0, 0.0)));
        let bands = [
            Rect::from_min_max(area.min, pos2(area.max.x, hole.min.y)),
            Rect::from_min_max(pos2(area.min.x, hole.max.y), area.max),
            Rect::from_min_max(pos2(area.min.x, hole.min.y), pos2(hole.min.x, hole.max.y)),
            Rect::from_min_max(pos2(hole.max.x, hole.min.y), pos2(area.max.x, hole.max.y)),
        ];
        for (k, b) in bands.iter().enumerate() {
            if b.width() > 0.0 && b.height() > 0.0 {
                p.rect_filled(*b, 0.0, dim);
                // (the rest of the room is blocked: only the light and the card take clicks)
                let _ = interact(ui, *b, ("room-tut-block", k), Sense::click());
            }
        }
        if let Some(h) = target {
            let pulse = self
                .tutorial
                .since
                .filter(|_| !self.tutorial.shot)
                .map(|s| s.elapsed().as_secs_f32())
                .unwrap_or(1.0);
            if pulse < 0.9 {
                let k = (pulse / 0.9 * std::f32::consts::PI).sin();
                paint::glow(&p, h, th.accent, 10.0 * k, Some(0.5 * k), Some(px(12.0)));
                ctx.request_repaint();
            }
            p.rect_stroke(
                h,
                px(12.0),
                Stroke::new(2.0, th.accent),
                egui::StrokeKind::Outside,
            );
        }
        // the card beside the light
        let cw = px(310.0);
        let tw = cw - px(32.0);
        let lines = text::wrap(&ctx, step.text, Style::new(12.5, 600, th.text_2), tw);
        let ch = px(36.0) + lines.len() as f32 * px(18.0) + px(44.0);
        let card = match target {
            Some(h) => place_card(area, h, vec2(cw, ch)),
            None => Rect::from_center_size(area.center(), vec2(cw, ch)),
        };
        let _ = interact(ui, card, "room-tut-card", Sense::click());
        paint::floating(&p, card, Some(px(16.0)));
        p.rect_filled(card, px(16.0), th.base);
        p.rect_stroke(
            card,
            px(16.0),
            Stroke::new(1.0, th.accent.gamma_multiply(0.6)),
            egui::StrokeKind::Inside,
        );
        let x0 = card.min.x + px(16.0);
        text::draw(
            &p,
            step.title,
            pos2(x0, card.min.y + px(22.0)),
            Align2::LEFT_CENTER,
            Style::new(15.0, 800, th.text),
            Some(tw),
        );
        for (i, l) in lines.iter().enumerate() {
            text::draw(
                &p,
                l,
                pos2(x0, card.min.y + px(46.0) + i as f32 * px(18.0)),
                Align2::LEFT_CENTER,
                Style::new(12.5, 600, th.text_2),
                None,
            );
        }
        // the foot: x / N · Back · Skip, and Next / Done / the pass link at the right
        let fy = card.max.y - px(20.0);
        let n = self.tutorial.steps().len();
        let count = format!("{} / {n}", self.tutorial.step + 1);
        let cr = text::draw(
            &p,
            &count,
            pos2(x0, fy),
            Align2::LEFT_CENTER,
            Style::new(11.5, 700, th.caption),
            None,
        );
        let mut lx = cr.max.x + px(14.0);
        let mut back = false;
        if self.tutorial.step > 0 {
            let r = foot_link(ui, pos2(lx, fy), "room-tut-back", "Back", false);
            lx = r.rect.max.x + px(14.0);
            back = r.clicked();
        }
        let skip = foot_link(ui, pos2(lx, fy), "room-tut-skip", "Skip", false).clicked();
        let last = self.tutorial.step + 1 >= n;
        let passive = self.tutorial.kind == Some(Kind::Tour) || last;
        let right = if passive {
            Some(if last { "Done" } else { "Next" })
        } else {
            step.pass
        };
        let mut forward = false;
        if let Some(w) = right {
            let ww = text::width(&ctx, w, Style::new(12.0, 800, th.accent_ink));
            forward = foot_link(ui, pos2(card.max.x - px(16.0) - ww, fy), "room-tut-next", w, true).clicked();
        }
        if back {
            let s = self.tutorial.step - 1;
            self.tutorial.go(s);
        } else if skip {
            self.tutorial.stop(&mut st.config);
            st.save_config();
        } else if forward {
            // ("Do it for me" adds the delay at the end; the others pass the step)
            if self.tutorial.kind == Some(Kind::Build) && self.tutorial.step == 4 {
                let b = self.rack.board_now(st);
                if let Some(m) = qrs_audio::board::catalog::find("analog_delay") {
                    self.rack.add_block(st, b.blocks.len(), m);
                    let now = self.rack.board_now(st);
                    self.rack.board.sel = now.blocks.last().map(|x| x.uid);
                    self.browser.slot = None;
                }
            }
            self.tutorial.next(&mut st.config);
            if !self.tutorial.running() {
                st.save_config();
            }
        }
    }

    /// The Tutorial key's menu: the two tutorials, how long each takes, how far you got.
    fn tutorial_menu(&mut self, ui: &Ui, st: &mut AppState, area: Rect) {
        let p = ui.painter().clone();
        let th = t();
        let Some(at) = self.tutorial.menu_at else {
            return;
        };
        let w = px(300.0);
        let r = Rect::from_min_size(
            pos2((at.max.x - w).max(area.min.x + px(10.0)), at.max.y + px(6.0)),
            vec2(w, px(128.0)),
        );
        paint::floating(&p, r, Some(px(14.0)));
        p.rect_filled(r, px(14.0), th.base);
        let _ = interact(ui, r, "room-tut-menu", Sense::click());
        let rows = [
            (
                Kind::Build,
                "Build your first sound",
                match reached(&st.config, Kind::Build) {
                    0 => "about 2 minutes \u{b7} 8 steps, each done by doing it".to_string(),
                    n if n >= BUILD.len() => "done \u{b7} again any time".to_string(),
                    n => format!("you got to step {n} of 8 \u{b7} starts over"),
                },
            ),
            (
                Kind::Tour,
                "Quick tour",
                if reached(&st.config, Kind::Tour) > 0 {
                    "seen \u{b7} 5 stops, about 40 seconds".to_string()
                } else {
                    "5 stops, about 40 seconds".to_string()
                },
            ),
        ];
        let mut picked = None;
        for (i, (k, title, sub)) in rows.iter().enumerate() {
            let rr = Rect::from_min_size(
                pos2(r.min.x + px(6.0), r.min.y + px(6.0) + i as f32 * px(58.0)),
                vec2(r.width() - px(12.0), px(56.0)),
            );
            let resp = interact(ui, rr, ("room-tut-pick", i), Sense::click());
            if resp.hovered() {
                p.rect_filled(rr, px(10.0), th.screen_hi);
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            text::draw(
                &p,
                title,
                pos2(rr.min.x + px(12.0), rr.min.y + px(19.0)),
                Align2::LEFT_CENTER,
                Style::new(13.5, 800, th.text),
                Some(rr.width() - px(24.0)),
            );
            text::draw(
                &p,
                sub,
                pos2(rr.min.x + px(12.0), rr.min.y + px(39.0)),
                Align2::LEFT_CENTER,
                Style::new(11.0, 600, th.caption),
                Some(rr.width() - px(24.0)),
            );
            if resp.clicked() {
                picked = Some(*k);
            }
        }
        if let Some(k) = picked {
            self.tutorial.start(k);
            if k == Kind::Build {
                self.insp.whole = true;
            }
        } else if ui.ctx().input(|i| i.pointer.any_click())
            && ui
                .ctx()
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|q| !r.contains(q) && !at.contains(q))
        {
            self.tutorial.menu = false;
        }
    }
}

/// Where the card goes beside the light: under it, else over it, else at its side, inside the room.
pub fn place_card(area: Rect, hole: Rect, size: egui::Vec2) -> Rect {
    let m = px(12.0);
    let clamp_x = |x: f32| x.min(area.max.x - m - size.x).max(area.min.x + m);
    let clamp_y = |y: f32| y.min(area.max.y - m - size.y).max(area.min.y + m);
    if hole.max.y + m + size.y <= area.max.y - m {
        return Rect::from_min_size(
            pos2(clamp_x(hole.center().x - size.x / 2.0), hole.max.y + m),
            size,
        );
    }
    if hole.min.y - m - size.y >= area.min.y + m {
        return Rect::from_min_size(
            pos2(clamp_x(hole.center().x - size.x / 2.0), hole.min.y - m - size.y),
            size,
        );
    }
    if hole.min.x - m - size.x >= area.min.x + m {
        return Rect::from_min_size(
            pos2(hole.min.x - m - size.x, clamp_y(hole.center().y - size.y / 2.0)),
            size,
        );
    }
    if hole.max.x + m + size.x <= area.max.x - m {
        return Rect::from_min_size(
            pos2(hole.max.x + m, clamp_y(hole.center().y - size.y / 2.0)),
            size,
        );
    }
    // (a light as big as the room: the card over its middle)
    Rect::from_center_size(hole.center(), size)
}

/// A link in the card's foot.
fn foot_link(ui: &Ui, pos: egui::Pos2, id: &str, s: &str, strong: bool) -> egui::Response {
    let th = t();
    let st = Style::new(12.0, 800, if strong { th.accent_ink } else { th.text_2 });
    let w = text::width(ui.ctx(), s, st);
    let r = Rect::from_min_size(pos2(pos.x, pos.y - px(11.0)), vec2(w, px(22.0)));
    let resp = interact(ui, r, id, Sense::click());
    let hot = resp.hovered();
    if hot {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    text::draw(
        ui.painter(),
        s,
        r.left_center(),
        Align2::LEFT_CENTER,
        if hot { Style::new(12.0, 800, th.text) } else { st },
        None,
    );
    if strong {
        let _ = Color32::TRANSPARENT;
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn each_build_step_moves_on_when_its_thing_is_done() {
        let mut t = Tutorial::default();
        assert!(!t.on(Event::Saved), "nothing runs until started");
        t.start(Kind::Build);
        // 1: play: half a second over -40 dBFS
        let t0 = Instant::now();
        assert!(!t.level(-55.0, t0));
        assert!(!t.level(-30.0, t0));
        assert!(!t.level(-30.0, t0 + Duration::from_millis(300)));
        assert!(t.level(-30.0, t0 + Duration::from_millis(600)));
        assert_eq!(t.step, 1);
        // the wrong thing doesn't move it
        assert!(!t.on(Event::Saved));
        assert!(t.on(Event::StarterLoaded));
        // 3: what it asks for (Drive, More crunch) is in the knob panel, so that's what it lights: the rest of the
        // room is blocked while a step runs
        assert_eq!(t.anchor(), Some("room-inspector"));
        assert!(t.on(Event::DriveChanged));
        // 4: undo then redo (a redo alone isn't enough)
        assert!(!t.on(Event::Redo));
        assert!(!t.on(Event::Undo));
        assert!(t.on(Event::Redo));
        assert_eq!(t.step, 4);
        // 5: the + opens the add mode (the light moves to the browser), then a delay is added (a drive isn't)
        assert_eq!(t.anchor(), Some("room-chain-plus"));
        assert!(!t.on(Event::SlotOpened));
        assert_eq!(t.anchor(), Some("room-browser"));
        assert!(!t.on(Event::Added(UnitKind::Drive)));
        assert!(t.on(Event::Added(UnitKind::Delay)));
        assert!(t.on(Event::MixChanged));
        assert!(t.on(Event::Saved));
        assert_eq!(t.step, 7, "the last card, Done");
        assert_eq!(t.current().unwrap().anchor, "room-songs");
    }

    #[test]
    fn the_tour_is_cards_and_both_are_remembered() {
        let mut cfg = Config::default();
        let mut t = Tutorial::default();
        t.start(Kind::Tour);
        assert!(!t.on(Event::Saved), "the tour's cards wait for Next");
        for _ in 0..TOUR.len() {
            t.next(&mut cfg);
        }
        assert!(!t.running());
        assert_eq!(reached(&cfg, Kind::Tour), 1);
        t.start(Kind::Build);
        t.go(3);
        t.stop(&mut cfg);
        assert_eq!(reached(&cfg, Kind::Build), 4);
        // replayable: starting again begins at step 1, and a shorter run keeps the furthest step
        t.start(Kind::Build);
        assert_eq!(t.step, 0);
        t.stop(&mut cfg);
        assert_eq!(reached(&cfg, Kind::Build), 4);
    }

    #[test]
    fn every_card_is_short() {
        for s in BUILD.iter().chain(TOUR.iter()) {
            let words = s.text.split_whitespace().count();
            assert!(words <= 15, "{}: {words} words", s.text);
            let tw = s.title.split_whitespace().count();
            assert!((2..=5).contains(&tw), "{}", s.title);
        }
        assert_eq!(BUILD.len(), 8);
        assert_eq!(TOUR.len(), 5);
    }

    #[test]
    fn the_card_stays_in_the_room_beside_its_light() {
        let area = Rect::from_min_size(egui::Pos2::ZERO, vec2(1000.0, 600.0));
        let size = vec2(300.0, 120.0);
        for hole in [
            Rect::from_min_size(pos2(20.0, 20.0), vec2(100.0, 40.0)),
            Rect::from_min_size(pos2(800.0, 500.0), vec2(180.0, 80.0)),
            Rect::from_min_size(pos2(10.0, 10.0), vec2(980.0, 580.0)),
        ] {
            let c = place_card(area, hole, size);
            assert!(area.contains_rect(c), "{c:?}");
        }
        let c = place_card(
            area,
            Rect::from_min_size(pos2(20.0, 20.0), vec2(100.0, 40.0)),
            size,
        );
        assert!(c.min.y >= 60.0, "under the light");
    }
}
