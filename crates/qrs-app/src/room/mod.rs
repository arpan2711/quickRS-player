//! The amp room (PLAN.md P22.2-P22.3, D47): plug in and play through the pedalboard with no song. Reached from the
//! home screen's AMP ROOM button (key A). From the owner-approved mockups (Room-Main, Room-Library, Room-Save). New
//! code (no Python source).
//!
//! The rig is your own board (config.json `tone_board`, the player's MINE), played and edited with the
//! pedalboard's own UI (`player::board::Rack`, shared with the player): the stage is its board, the editor its
//! editor. The room adds the selected unit's knobs, a gear shelf, the strip (input, gate, tuner, scenes, rig
//! stepping, master), scenes on keys 1-4, your saved sounds (`rigs`), and the Sounds tab. While you're in it the
//! engine plays the board and hears the guitar; leaving puts the tone and monitoring back as they were.
//!
//! R (or the Record key) records what you hear to a file, R pauses, Shift R stops and saves (`crate::recording`, P23.9); leaving the
//! room stops and saves it. The Rig tab's key is G.

mod browser;
mod catalogue;
pub(crate) mod draw;
mod header;
mod inspector;
pub mod noise;
pub(crate) mod plain;
pub mod rig;
pub mod rigs;
mod save;
mod sounds;
mod stage;
mod strip;
#[cfg(test)]
mod tests;
pub(crate) mod tutorial;

use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Event, Key, Pos2, Rect, Ui, pos2, vec2};
use qrs_audio::board::{self, Board, Kind};
use qrs_audio::tone::ToneSpec;
use qrs_library::Config;
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets;

use crate::listen::Listen;
use crate::pedalboard as pb;
#[cfg(feature = "shots")]
use crate::player::board::UnitPage;
use crate::player::board::{Pick, Rack};
use crate::state::AppState;
use rigs::{Rig, RoomState, SCENES};

/// Where typed text goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Typing {
    /// The browser's Gear search.
    Gear,
    /// The browser's Sounds search.
    Sounds,
    SaveName,
    /// A scene's name (double-click on it in the strip).
    Scene(usize),
}

/// The compare key (the one left of 1) in words (P41.3, D172): its glyph, a lone backtick, read as a stray mark in
/// the room's caps and toasts, so no text of the room prints it (`no_text_prints_the_backtick`).
pub(crate) const AB_KEY: &str = "the key left of 1";
/// A toast's tail naming it.
const AB_TAIL: &str = "  \u{b7}  the key left of 1 flips back";

/// The rig as the home screen's button names it: the saved sound it is, else its chain ("Perspex 100 · Mean
/// Green · 2 more").
pub fn rig_label(cfg: &Config) -> String {
    let st = RoomState::load(cfg);
    if let Some(n) = st.rig {
        return n;
    }
    let b = pb::my_board(cfg);
    let mut names: Vec<&str> = b
        .blocks
        .iter()
        .filter(|x| matches!(x.def().kind, Kind::Amp | Kind::Drive | Kind::Fuzz))
        .map(|x| x.def().name)
        .collect();
    if names.is_empty() {
        names = b.blocks.iter().map(|x| x.def().name).collect();
    }
    let more = b.blocks.len().saturating_sub(names.len().min(2));
    let mut s = names.iter().take(2).copied().collect::<Vec<_>>().join(" \u{b7} ");
    if more > 0 {
        s.push_str(&format!(" \u{b7} {more} more"));
    }
    if s.is_empty() { "Your rig".into() } else { s }
}

pub struct RoomView {
    pub rack: Rack,
    pub listen: Listen,
    pub state: RoomState,
    /// Your saved sounds (read again when the user data changes).
    saved: Vec<Rig>,
    saved_ver: u64,
    /// What the engine had when the room opened (put back on leaving).
    tone_before: Option<ToneSpec>,
    monitor_before: Option<bool>,
    toast: Option<(String, String, Instant)>,
    /// The toast says a unit was removed: a click on it undoes that (P41.3).
    toast_undo: bool,
    /// A/B: hearing the saved sound instead of the rig as it is now.
    pub ab: bool,
    /// The one browser (Sounds and Gear, P54.24), the knob panel, the tutorial.
    pub browser: browser::Browser,
    pub insp: inspector::Insp,
    pub tutorial: tutorial::Tutorial,
    /// Where the tutorial's targets are this frame (by id).
    anchors: Vec<(&'static str, Rect)>,
    /// How much the header dropped to fit this frame.
    header_fit: header::Fit,
    typing: Option<Typing>,
    pub save: Option<save::Sheet>,
    pub sounds: sounds::Sounds,
    pub closed: bool,
    /// Screenshots: hold still (no engine, no clock).
    pub shot: bool,
    area: Rect,
    /// The wheel's places this frame (the selected card's knobs; the strip's trim, gate and master).
    spots: Vec<stage::Spot>,
    strip_spots: Vec<(Rect, strip::What)>,
    /// When the wheel last turned one of the room's own knobs (the edit is kept once it rests).
    wheel_at: Option<Instant>,
    /// The Record key (the recording's badge hangs under it).
    rec_at: Rect,
    /// The one screen's own state (the drawer, quick controls, song tone explained: `rig`).
    pub rig_ui: rig::RigUi,
    /// A strip knob being dragged: (which, where it started, its turn there).
    strip_drag: Option<(&'static str, f32, f32)>,
    /// Settings asked for (the strip's Calibrate...): the app opens that page over the room.
    pub want_settings: Option<&'static str>,
    /// Opened from a song's Pedalboard tile: the song's tones are here (SONG TONE), and leaving goes back to it.
    pub song: bool,
    /// The "i" dot's info card over the room.
    pub info: Option<stage::Entry>,
    /// Where the recording badge's right end goes this frame (the chain card's header), when there's a chain.
    pub badge_at: Option<Pos2>,
    /// The strip's "Learn noise" listening (P41.1).
    pub noise: noise::LearnNoise,
    /// The room's own undo steps (`room_step`): (tag, its state before, after), newest last.
    marks: Vec<(u64, RoomState, RoomState)>,
    next_mark: u64,
    /// Your sound as it was when Blank went on (the My sound chip gives it back, P53.6).
    before_blank: Option<(Board, RoomState)>,
    #[cfg_attr(not(feature = "shots"), allow(dead_code))]
    /// Screenshots: the staged sound, put back before each shot (P53.6: one shot's rig leaked into the next).
    shot_base: Option<(Board, RoomState)>,
    /// Where the TONE3000 badge goes this frame (left centre: the Sounds drawer's header, past its tabs), when there.
    pub t3k_at: Option<Pos2>,
}

impl RoomView {
    /// Open the room: the engine plays your board and hears the guitar.
    pub fn open(st: &mut AppState) -> RoomView {
        crate::captures::folder::glance();
        let engine = st.audio.as_ref().map(|a| a.engine.clone());
        let mut rack = Rack::new(engine.clone());
        rack.board.pick = Some(Pick::Mine);
        rack.board.open = true;
        rack.board.stage = true;
        let state = RoomState::load(&st.config);
        let mut v = RoomView {
            rack,
            listen: Listen::default(),
            state,
            saved: Vec::new(),
            saved_ver: u64::MAX,
            tone_before: None,
            monitor_before: None,
            toast: None,
            noise: noise::LearnNoise::default(),
            marks: Vec::new(),
            next_mark: 0,
            before_blank: None,
            shot_base: None,
            t3k_at: None,
            toast_undo: false,
            ab: false,
            browser: browser::Browser::new(st.instrument().is_bass()),
            insp: inspector::Insp::default(),
            tutorial: tutorial::Tutorial::default(),
            anchors: Vec::new(),
            header_fit: header::Fit(0),
            typing: None,
            save: None,
            sounds: sounds::Sounds::default(),
            closed: false,
            shot: false,
            area: Rect::NOTHING,
            spots: Vec::new(),
            strip_spots: Vec::new(),
            wheel_at: None,
            rec_at: Rect::NOTHING,
            rig_ui: rig::RigUi::default(),
            info: None,
            badge_at: None,
            strip_drag: None,
            want_settings: None,
            song: false,
        };
        if let Some(e) = &engine {
            v.tone_before = Some(e.tone());
            v.monitor_before = Some(e.monitor());
            e.set_monitor(true);
            e.set_tone(ToneSpec::Board {
                board: pb::my_board(&st.config),
            });
        }
        v.refresh_saved(st);
        // (no sounds of your own: the browser opens on the starters)
        v.browser.seg = if v.saved.is_empty() {
            sounds::Seg::Starters
        } else {
            sounds::Seg::Mine
        };
        // (P37.6c, P54.24: the first time the browser opens on Sounds › Starters with the START HERE cards on top;
        // the room no longer jumps to another page, and the knob panel says the Tutorial is there)
        if st.config.get("room_seen").is_none() {
            v.sounds.starters_first = true;
            v.browser.seg = sounds::Seg::Starters;
            st.config.set("room_seen", serde_json::json!(true));
            st.save_config();
        }
        v.rack.title = Some(v.title());
        // the songs' tones for the Sounds tab (read in the background, once a session)
        if st.audio_mode != crate::state::AudioMode::Shots {
            crate::gearindex::start(
                st.songs.clone(),
                st.keys.clone(),
                st.data.cache().join("gear.json"),
            );
        }
        v
    }

    /// The room in a song's context (the player's Pedalboard tile, D102): the song's tones beside your sounds, the
    /// tone the player had playing.
    pub fn open_song(
        st: &mut AppState,
        song: crate::player::board::SongCtx,
        pick: Option<Pick>,
        song_tone: usize,
    ) -> RoomView {
        let mut v = RoomView::open(st);
        v.song = true;
        v.rack.for_song(st, song, pick, song_tone);
        v.browser.seg = sounds::Seg::Song;
        v.rack.board_send(st);
        v
    }

    /// Leave: the edits kept, the room's state saved, the engine's tone and monitoring as they were.
    pub fn leave(&mut self, st: &mut AppState) {
        self.rack.board.audition = None;
        self.rack.board_commit(st);
        if self.source_now(st) != Source::Song {
            self.keep_scene(st);
        }
        self.state.save(&mut st.config);
        if let Some(e) = self.rack.engine().cloned() {
            match self.tone_before.take() {
                // (the board the engine had is your board as it was: it's your board as it is now)
                Some(ToneSpec::Board { .. }) | None => e.set_tone(ToneSpec::Board {
                    board: pb::my_board(&st.config),
                }),
                Some(t) => e.set_tone(t),
            }
            if let Some(m) = self.monitor_before.take() {
                e.set_monitor(m);
            }
        }
        st.save_config();
    }

    fn refresh_saved(&mut self, st: &AppState) {
        if self.saved_ver != st.userdata.version {
            self.saved_ver = st.userdata.version;
            self.saved = rigs::saved(&st.userdata);
        }
    }

    /// The saved sound the rig is.
    fn saved_rig(&self) -> Option<&Rig> {
        let n = self.state.rig.as_ref()?;
        self.saved.iter().find(|r| r.name.eq_ignore_ascii_case(n))
    }

    /// The rig's name: the saved sound, else what it's based on, else "My rig".
    pub fn title(&self) -> String {
        if let Some(n) = &self.state.rig {
            return n.clone();
        }
        if !self.state.based_on.is_empty() {
            return self.state.based_on.clone();
        }
        "My rig".into()
    }

    /// The rig differs from the saved sound (or isn't one).
    fn edited(&mut self, st: &AppState) -> bool {
        let now = self.rack.board_now(st);
        match self.saved_rig() {
            Some(r) => !rigs::unedited(r, self.state.scene, &now),
            None => true,
        }
    }

    pub fn say(&mut self, text: impl Into<String>, tail: impl Into<String>) {
        self.toast_undo = false;
        self.toast = Some((
            text.into(),
            tail.into(),
            Instant::now() + Duration::from_millis(1800),
        ));
    }

    // -- the rig ------------------------------------------------------------------------------------------------------

    /// Put a whole rig on (a saved sound, a starting rig, a song's tone): undo has the one before.
    pub fn load(
        &mut self,
        st: &mut AppState,
        b: Board,
        scenes: [Option<Board>; SCENES],
        rig: Option<String>,
        based_on: String,
    ) {
        self.load_named(st, b, scenes, Default::default(), rig, based_on);
    }

    /// `load` with the sound's scene names.
    fn load_named(
        &mut self,
        st: &mut AppState,
        b: Board,
        scenes: [Option<Board>; SCENES],
        names: [String; SCENES],
        rig: Option<String>,
        based_on: String,
    ) {
        // (P38.2: a capture whose file is gone gives way to a model of ours, never the guitar dry)
        let mut b = b;
        let healed = crate::captures::heal(&mut b);
        // (edits so far kept where they were made, before the source changes)
        self.rack.board_commit(st);
        self.ab = false;
        self.rack.board.audition = None;
        self.before_blank = None;
        // (a whole rig goes on your sound, never over a song's tone)
        self.rack.board.pick = Some(Pick::Mine);
        let name = rig.clone().unwrap_or_else(|| based_on.clone());
        // (one undo step that puts the board and the room's state back, P53.6)
        self.room_step(st, format!("putting on {name}"), |room, st| {
            room.rack.load_board(st, &name, b);
            room.state.rig = rig;
            room.state.based_on = based_on;
            room.state.scenes = scenes;
            room.state.names = names;
            room.state.scene = 0;
            // the first scene the sound has, if it has one, is what plays
            if let Some(s) = room.state.scenes[0].clone() {
                let cur = room.rack.board_now(st);
                let out = rigs::scene_board(&cur, &s);
                room.rack.board_edit(st, |x| *x = out);
                room.rack.board_commit(st);
            }
        });
        self.rack.said.clear();
        self.rack.board.sel = None;
        self.rack.title = Some(self.title());
        if healed > 0 {
            self.rack.say(
                "A capture's file is missing",
                "  \u{b7}  playing the model of ours in its place",
            );
        }
        self.state.save(&mut st.config);
        st.save_config();
        self.say(format!("{name} on"), "  \u{b7}  Ctrl Z takes it back");
        if self.state.rig.is_none() && rigs::starters().iter().any(|(n, _)| *n == self.state.based_on) {
            self.tut_event(tutorial::Event::StarterLoaded);
        }
    }

    pub fn load_saved(&mut self, st: &mut AppState, r: &Rig) {
        self.load_named(
            st,
            r.board.clone(),
            r.scenes.clone(),
            r.names.clone(),
            Some(r.name.clone()),
            r.based_on.clone(),
        );
    }

    /// A step of the room's own (a whole rig put on, a scene switch, your sound back from Blank) as one undo step
    /// that puts the room's state back with the board (P53.6: undo put only the board back, so after undoing a
    /// load Ctrl S saved the old chain under the new sound's name, and an undone scene switch left the room on the
    /// new scene, whose slot the next switch then overwrote). The source (`pick`) is set before.
    fn room_step(&mut self, st: &mut AppState, label: String, f: impl FnOnce(&mut Self, &mut AppState)) {
        self.rack.board_commit(st);
        // (a sound put on over a song's tone: the step goes on your board's history, not into one cleared next frame)
        self.rack.history_here(st);
        let from = self.rack.hist_len();
        let board_before = self.rack.board_now(st);
        let before = self.state.clone();
        f(self, st);
        self.rack.board_commit(st);
        let after = self.state.clone();
        if after == before && rigs::same_sound(&board_before, &self.rack.board_now(st)) {
            return;
        }
        self.next_mark += 1;
        let tag = self.next_mark;
        self.marks.push((tag, before, after));
        if self.marks.len() > 100 {
            self.marks.remove(0);
        }
        self.rack.step_as_one(st, from, board_before, label, tag);
    }

    /// A room step just undone or redone (by any undo: the keys, the top line, the toast, the editor's): the
    /// room's state as it was before it, or after.
    fn restore_step(&mut self, st: &mut AppState) {
        let Some((tag, redo)) = self.rack.board.stepped.take() else {
            return;
        };
        let Some((_, before, after)) = self.marks.iter().find(|m| m.0 == tag) else {
            return;
        };
        // (a scene name the step didn't change keeps what's typed since: P53.9, undoing a scene switch wiped a
        // rename made after it)
        let mut next = if redo { after.clone() } else { before.clone() };
        for (i, name) in next.names.iter_mut().enumerate() {
            if before.names[i] == after.names[i] {
                *name = self.state.names[i].clone();
            }
        }
        self.state = next;
        self.ab = false;
        self.state.save(&mut st.config);
        st.save_config();
        self.rack.title = Some(self.title());
    }

    pub fn undo(&mut self, st: &mut AppState) {
        if !self.rack.can_undo() {
            return;
        }
        self.rack.undo_edit(st);
        self.restore_step(st);
        self.tut_event(tutorial::Event::Undo);
    }

    pub fn redo(&mut self, st: &mut AppState) {
        if !self.rack.can_redo() {
            return;
        }
        self.rack.redo_edit(st);
        self.restore_step(st);
        self.tut_event(tutorial::Event::Redo);
    }

    /// The playing scene's settings into it (before switching away, saving, leaving).
    fn keep_scene(&mut self, st: &AppState) {
        let cur = self.rack.board_now(st);
        self.state.scenes[self.state.scene] = Some(cur);
    }

    /// Scene `n` (0-3): its on/off and knobs on the rig, in place (no gap: the engine changes knobs and bypasses).
    /// One undo step, which puts the scene back too.
    pub fn scene(&mut self, st: &mut AppState, n: usize) {
        if n >= SCENES || n == self.state.scene {
            return;
        }
        self.rack.board_commit(st);
        self.keep_scene(st);
        let label = format!("the switch to {}", rigs::scene_label(&self.state.names, n));
        self.room_step(st, label, |room, st| {
            if let Some(s) = room.state.scenes[n].clone() {
                let cur = room.rack.board_now(st);
                let out = rigs::scene_board(&cur, &s);
                room.rack.board_edit(st, |x| *x = out);
                room.rack.board_commit(st);
            }
            room.state.scene = n;
        });
        self.state.save(&mut st.config);
        st.save_config();
        self.rack.said.clear();
    }

    /// Save the rig as the sound it is (Ctrl S); a rig that isn't one yet opens the save sheet.
    pub fn save_now(&mut self, st: &mut AppState) {
        let Some(mut r) = self.saved_rig().cloned() else {
            self.open_save(st);
            return;
        };
        self.rack.board_commit(st);
        self.keep_scene(st);
        r.board = self.rack.board_now(st);
        r.scenes = self.state.scenes.clone();
        r.names = self.state.names.clone();
        r.saved = now_secs();
        rigs::store(&mut st.userdata, &r);
        self.refresh_saved(st);
        self.say(format!("Saved \u{201c}{}\u{201d}", r.name), "");
        self.tut_event(tutorial::Event::Saved);
    }

    pub fn open_save(&mut self, st: &mut AppState) {
        self.rack.board_commit(st);
        self.keep_scene(st);
        let base = self.saved_rig().cloned();
        let now = self.rack.board_now(st);
        self.save = Some(save::Sheet::new(
            &self.title(),
            base,
            &self.state.based_on,
            &self.saved,
            &now,
        ));
        self.typing = Some(Typing::SaveName);
    }

    /// Every rig you can step through: your sounds, then the starting rigs.
    fn rig_list(&self) -> Vec<(String, Board, Option<Rig>)> {
        let mut v: Vec<(String, Board, Option<Rig>)> = self
            .saved
            .iter()
            .map(|r| (r.name.clone(), r.board.clone(), Some(r.clone())))
            .collect();
        for (n, b) in board::presets() {
            v.push((n.to_string(), b, None));
        }
        v
    }

    /// Where the rig is in that list.
    fn rig_index(&self, list: &[(String, Board, Option<Rig>)]) -> Option<usize> {
        let name = self
            .state
            .rig
            .clone()
            .unwrap_or_else(|| self.state.based_on.clone());
        list.iter().position(|(n, _, saved)| {
            n.eq_ignore_ascii_case(&name) && (saved.is_some() == self.state.rig.is_some())
        })
    }

    fn step_rig(&mut self, st: &mut AppState, dir: i32) {
        let list = self.rig_list();
        if list.is_empty() {
            return;
        }
        let n = list.len() as i32;
        let i = match self.rig_index(&list) {
            Some(i) => (i as i32 + dir).rem_euclid(n),
            None => {
                if dir > 0 {
                    0
                } else {
                    n - 1
                }
            }
        } as usize;
        let (name, b, saved) = list[i].clone();
        match saved {
            Some(r) => self.load_saved(st, &r),
            None => self.load(st, b, Default::default(), None, name),
        }
    }

    /// The browser's Gear tab found on a capture by its name (the downloads card's Open in the amp room, P38.3).
    pub fn show_capture(&mut self, st: &mut AppState, name: &str) {
        self.browser.cat = catalogue::Cat::new(st.instrument().is_bass());
        self.browser.cat.query = name.to_string();
        self.browser.slot = None;
        self.open_gear();
    }

    /// The compare stopped by an edit (`board_edit` drops the audition): the room hears Now again (P53.6: it kept
    /// showing Last saved, and the next press only flipped it back).
    fn sync_ab(&mut self) {
        if self.ab && self.rack.board.audition.is_none() {
            self.ab = false;
        }
    }

    fn toggle_ab(&mut self, st: &mut AppState) {
        // a song's tone: A/B against RS's original (the tone before your edits)
        if self.source_now(st) == Source::Song {
            if self.rack.board.audition.take().is_some() {
                self.say("Hearing the tone as it is now", AB_TAIL);
            } else {
                let i = match self.rack.board.pick {
                    Some(Pick::Tone(i)) => i,
                    _ => self.rack.board.song_tone,
                };
                let orig = crate::pedalboard::SongRig::new(
                    &self.rack.song.arr,
                    &self.rack.song.sid,
                    &self.rack.song.part_name,
                    &qrs_library::UserData::default(),
                )
                .and_then(|r| r.tones.get(i).map(|t| t.board.clone()));
                match orig {
                    Some(b) => {
                        self.rack.board.audition = Some(b.renewed());
                        self.say("Hearing the song's original tone", AB_TAIL);
                    }
                    None => self.say("No original to compare with", ""),
                }
            }
            self.rack.board_send(st);
            return;
        }
        let Some(r) = self.saved_rig().cloned() else {
            self.say("Nothing saved to compare with", "  \u{b7}  save the rig first");
            return;
        };
        self.sync_ab();
        self.ab = !self.ab;
        self.rack.board.audition = if self.ab {
            Some(rigs::scene_sound(&r, self.state.scene).renewed())
        } else {
            None
        };
        self.rack.board_send(st);
        self.say(
            if self.ab {
                "Hearing the saved sound"
            } else {
                "Hearing your rig"
            },
            AB_TAIL,
        );
    }

    /// The page of all your captures (`browse`): on `kind`, or on what the open unit plays, for that unit.
    pub(crate) fn browse_captures(&mut self, st: &mut AppState, kind: Option<crate::captures::Kind>) {
        use crate::player::board::captures::{Dialog, kind_of};
        let b = self.rack.board_now(st);
        let open = self
            .rack
            .board
            .sel
            .and_then(|u| b.index_of(u))
            .map(|i| b.blocks[i])
            .filter(|x| x.def().file && kind.is_none_or(|k| k == kind_of(x)));
        let kind = kind
            .or(open.as_ref().map(kind_of))
            .unwrap_or(crate::captures::Kind::Nam);
        self.typing = None;
        self.rack.board.captures = Some(Dialog::new(kind, open.map(|x| x.uid)));
    }

    // -- keys ---------------------------------------------------------------------------------------------------------

    /// The room's keys (P54.24 moved them with the controls, D380): L the browser's Sounds, C its Gear, G back to the
    /// rig (the add mode and the browser's focus end), E steps through the open unit's pages (it opened the editor
    /// overlay), Esc ends the newest thing (typing, the info card, the tutorial, the add mode, a sound heard, the
    /// open unit) before it leaves the room. PgUp / PgDn are ◀ ▶.
    pub fn handle(&mut self, st: &mut AppState, ev: &Event) {
        // the captures page takes every key while it's open (typing searches it)
        if self.rack.captures_key(ev) {
            return;
        }
        // the info card takes the keys while it's open
        if self.info.is_some() {
            catalogue::info_handle(self, ev);
            return;
        }
        // typing first
        if let Some(t) = self.typing {
            match ev {
                Event::Text(s) => {
                    let s = s.clone();
                    match t {
                        Typing::Gear => catalogue::gear_type(self, &s),
                        Typing::Sounds => {
                            push_text(&mut self.sounds.query, &s, 40);
                            self.sounds.moved();
                        }
                        Typing::SaveName => {
                            if let Some(sh) = &mut self.save {
                                push_text(&mut sh.name, &s, 40);
                            }
                        }
                        Typing::Scene(n) => push_text(&mut self.state.names[n], &s, 24),
                    }
                    return;
                }
                Event::Key {
                    key: Key::Backspace,
                    pressed: true,
                    ..
                } => {
                    match t {
                        Typing::Gear => {
                            self.browser.cat.query.pop();
                            self.browser.cat.sel = 0;
                        }
                        Typing::Sounds => {
                            self.sounds.query.pop();
                            self.sounds.moved();
                        }
                        Typing::SaveName => {
                            if let Some(sh) = &mut self.save {
                                sh.name.pop();
                            }
                        }
                        Typing::Scene(n) => {
                            self.state.names[n].pop();
                        }
                    }
                    return;
                }
                // (letters and digits typed are the text's, not keys)
                Event::Key { key, modifiers, .. }
                    if !matches!(
                        key,
                        Key::Escape
                            | Key::Enter
                            | Key::ArrowUp
                            | Key::ArrowDown
                            | Key::ArrowLeft
                            | Key::ArrowRight
                    ) && !modifiers.command =>
                {
                    return;
                }
                _ => {}
            }
        }
        if let Event::MouseWheel {
            unit,
            delta,
            modifiers,
            ..
        } = ev
        {
            let notches = crate::library::wheel_notches(*unit, delta.y);
            let pos = st.ctx.input(|i| i.pointer.hover_pos()).unwrap_or_default();
            if self.rack.board_wheel(st, pos, notches, modifiers.shift) {
                return;
            }
            if self.wheel(st, pos, notches, modifiers.shift) {
                return;
            }
            if !self.browser.folded {
                if self.browser.tab == browser::Tab::Gear {
                    catalogue::gear_wheel(self, pos, notches);
                } else {
                    self.sounds.wheel(pos, notches);
                }
            }
            return;
        }
        let Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = ev
        else {
            return;
        };
        let ctrl = modifiers.command;
        // the save sheet is modal
        if self.save.is_some() {
            match key {
                Key::Escape => {
                    self.save = None;
                    self.typing = None;
                }
                Key::Enter => self.finish_save(st),
                _ => {}
            }
            return;
        }
        if let Some(Typing::Scene(_)) = self.typing
            && matches!(key, Key::Enter | Key::Escape)
        {
            self.typing = None;
            self.state.save(&mut st.config);
            st.save_config();
            return;
        }
        // the browser's own keys while it has the focus: arrows move, Enter loads or adds
        let browsing = !self.browser.folded
            && (self.browser.focus || self.browser.slot.is_some() || self.typing.is_some())
            && matches!(
                key,
                Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight | Key::Enter | Key::I
            );
        if browsing {
            match self.browser.tab {
                browser::Tab::Gear => {
                    if catalogue::gear_key(self, st, *key, *modifiers) {
                        return;
                    }
                }
                browser::Tab::Sounds if !matches!(key, Key::I | Key::ArrowLeft | Key::ArrowRight) => {
                    sounds::key(self, st, *key, *modifiers);
                    return;
                }
                _ => {}
            }
        }
        match key {
            Key::Escape => self.escape(st),
            Key::S if ctrl && modifiers.shift => self.open_save(st),
            Key::S if ctrl => self.save_now(st),
            Key::Z if ctrl => self.undo(st),
            Key::Y if ctrl => self.redo(st),
            // R records what you hear, pauses, resumes; Shift R stops and saves (P23.9)
            Key::R if !ctrl => {
                let said = if modifiers.shift {
                    crate::recording::finish(st)
                } else {
                    crate::recording::press(st, crate::recording::Page::Room, &self.title())
                };
                if let Some((a, b)) = said {
                    self.say(a, b);
                }
            }
            // (G was the Rig tab: the rig is always there now, so G hands the keys back to it)
            Key::G if !ctrl => {
                self.browser.slot = None;
                self.browser.focus = false;
                self.typing = None;
            }
            Key::L if !ctrl => self.open_sounds(st),
            Key::C if !ctrl => self.open_gear(),
            Key::F if ctrl => {
                if self.browser.tab == browser::Tab::Gear && !self.browser.folded {
                    self.typing = Some(Typing::Gear);
                } else {
                    self.open_sounds(st);
                    self.typing = Some(Typing::Sounds);
                }
            }
            Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 => {
                let n = match key {
                    Key::Num1 => 0,
                    Key::Num2 => 1,
                    Key::Num3 => 2,
                    _ => 3,
                };
                if self.sounds.previewing() && modifiers.shift {
                    sounds::load_into_scene(self, st, n);
                } else {
                    self.scene(st, n);
                }
            }
            Key::Backtick => self.toggle_ab(st),
            Key::E if !ctrl => {
                let b = self.rack.board_now(st);
                if let Some(i) = self.rack.board.sel.and_then(|u| b.index_of(u)) {
                    self.insp.whole = false;
                    self.insp.page = inspector::next_page(&b.blocks[i], self.insp.page);
                }
            }
            Key::Tab => {
                let b = self.rack.board_now(st);
                if !b.blocks.is_empty() {
                    let i = self.rack.board.sel.and_then(|u| b.index_of(u)).unwrap_or(0);
                    let n = b.blocks.len();
                    let j = if modifiers.shift {
                        (i + n - 1) % n
                    } else {
                        (i + 1) % n
                    };
                    self.rack.board.sel = Some(b.blocks[j].uid);
                    self.browser.focus = false;
                }
            }
            Key::Space => {
                if let Some(u) = self.rack.board.sel {
                    self.rack.toggle_block(st, u);
                }
            }
            // (Page Up / Down are ◀ ▶: the previous or next sound; the arrows used to, and threw edits away: B13)
            Key::PageUp => self.step_sound(st, -1),
            Key::PageDown => self.step_sound(st, 1),
            _ => {}
        }
        self.rack.said.clear();
    }

    /// Esc: the newest thing ends; with nothing left, the room closes.
    fn escape(&mut self, st: &mut AppState) {
        if self.typing.is_some() {
            self.typing = None;
            if !self.sounds.query.is_empty() {
                self.sounds.query.clear();
                self.sounds.moved();
            }
        } else if self.tutorial.menu {
            self.tutorial.menu = false;
        } else if self.tutorial.running() {
            // (Esc is Skip: it asks nothing, the tutorial can be played again)
            self.tutorial.stop(&mut st.config);
            st.save_config();
        } else if self.rig_ui.explain.is_some() {
            self.rig_ui.explain = None;
        } else if self.browser.slot.is_some() {
            self.browser.slot = None;
        } else if self.sounds.previewing() {
            self.sounds.stop(&mut self.rack, st);
            self.say("Back to your rig", "");
        } else if self.rack.board.audition.is_some() && !self.ab {
            // (a song tone heard from its row)
            self.rack.board.audition = None;
            self.rack.board_send(st);
        } else if self.rack.board.sel.is_some() {
            self.rack.board.sel = None;
            self.browser.focus = false;
        } else {
            self.closed = true;
        }
    }

    fn finish_save(&mut self, st: &mut AppState) {
        let Some(sh) = self.save.take() else { return };
        self.typing = None;
        let name = sh.name.trim().to_string();
        if name.is_empty() {
            self.say("A sound needs a name", "");
            self.save = Some(sh);
            self.typing = Some(Typing::SaveName);
            return;
        }
        self.keep_scene(st);
        let r = Rig {
            name: if sh.overwrite {
                sh.base.as_ref().map(|b| b.name.clone()).unwrap_or(name.clone())
            } else {
                name.clone()
            },
            tags: sh.tags.clone(),
            color: sh.color,
            slot: sh.slot,
            based_on: sh.based_on.clone(),
            board: self.rack.board_now(st),
            scenes: self.state.scenes.clone(),
            names: self.state.names.clone(),
            saved: now_secs(),
        };
        rigs::store(&mut st.userdata, &r);
        self.refresh_saved(st);
        self.state.rig = Some(r.name.clone());
        self.state.based_on = r.based_on.clone();
        self.state.save(&mut st.config);
        st.save_config();
        self.rack.title = Some(self.title());
        self.say(
            format!("Saved \u{201c}{}\u{201d}", r.name),
            "  \u{b7}  in your sounds",
        );
        self.tut_event(tutorial::Event::Saved);
    }

    /// The wheel over the room's own controls (the selected unit's knobs, the gate, the trim, the master).
    fn wheel(&mut self, st: &mut AppState, pos: Pos2, notches: f32, shift: bool) -> bool {
        if stage::wheel(self, st, pos, notches, shift) || rig::wheel(self, st, pos, notches, shift) {
            return true;
        }
        strip::wheel(self, st, pos, notches, shift)
    }

    // -- drawing ------------------------------------------------------------------------------------------------------

    pub fn ui(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect) {
        self.area = area;
        self.refresh_saved(st);
        let p = ui.painter().clone();
        let th = t();
        p.rect_filled(area, 0.0, th.base);
        // the engine in step: the board sent when it changes, edits kept when the mouse lets go
        self.rack.engine = st.audio.as_ref().map(|a| a.engine.clone());
        self.rack.title = Some(self.title());
        self.rack.begin_frame(ui.ctx());
        self.rack.board_update(st);
        // (an undo from the rack's own keys, the editor's, last frame: the room's state with it)
        self.restore_step(st);
        self.sync_ab();
        self.t3k_at = None;
        self.listen.set_instrument(st.instrument());
        let live = self.listen.update(self.rack.engine.as_deref());
        if live || self.tutorial.running() {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        self.sounds.poll(st);
        // a wheel turned on the room's own knobs: kept once it rests
        if self
            .wheel_at
            .is_some_and(|w| w.elapsed() > Duration::from_millis(700))
        {
            self.wheel_at = None;
            self.rack.board_commit(st);
        }
        self.anchors.clear();
        let (top, body, strip_r) = room_rects(area);
        self.header(ui, st, top);
        rig::page(self, ui, st, body);
        noise::update(self, st);
        strip::strip(self, ui, st, strip_r);
        // the captures dialog (NAM captures and IR cabs, P31), over the room
        self.rack.captures_ui(ui, st, area);
        catalogue::info_card(self, ui, area);
        if let Some(sh) = &mut self.save {
            self.anchors.push(("room-save-sheet", save::panel_rect(area)));
            let act = sh.ui(ui, st, area);
            match act {
                save::Act::None => {}
                save::Act::Cancel => {
                    self.save = None;
                    self.typing = None;
                }
                save::Act::Save => self.finish_save(st),
                save::Act::Type => self.typing = Some(Typing::SaveName),
            }
        }
        // recording: the lamp, time and keys under the Record key (a click stops it)
        if let Some(s) = st.rec.status() {
            let w = crate::recording::badge_width(ui, s);
            // (in the chain card's header at its right, P37.13: hung under the key it sat on the card's edge)
            let at = match self.badge_at.take() {
                Some(right) => pos2(right.x - w, right.y),
                None => pos2(
                    (self.rec_at.center().x - w / 2.0).min(area.max.x - px(20.0) - w),
                    body.min.y + px(20.0),
                ),
            };
            if crate::recording::badge(ui, at, s).clicked()
                && let Some((a, b)) = crate::recording::toggle(st, crate::recording::Page::Room, "")
            {
                self.say(a, b);
            }
        }
        // what the rack said, as the room's toast; its tooltip (its requests are the player's: none here)
        self.rack.reqs.clear();
        for (a, b) in std::mem::take(&mut self.rack.said) {
            // (a unit removed: "Removed Mean Green · Undo", the toast itself the undo, longer on screen, P41.3)
            let removed = a.starts_with("Removed ") && self.rack.can_undo();
            self.say(a, b);
            if removed {
                self.toast_undo = true;
                if let Some(t) = &mut self.toast {
                    t.2 = Instant::now() + Duration::from_millis(4500);
                }
            }
        }
        if let Some((msg, tail, until)) = self.toast.clone() {
            if Instant::now() < until {
                let at = pos2(body.center().x, body.max.y - px(40.0));
                let tr = widgets::toast(&p, &msg, at, &tail);
                if self.toast_undo {
                    let resp = widgets::interact(ui, tr, "room-toast-undo", egui::Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        self.undo(st);
                        self.toast = None;
                        self.toast_undo = false;
                    }
                }
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            } else {
                self.toast = None;
                self.toast_undo = false;
            }
        }
        // the tutorial over everything (its card and light), then the tooltip
        self.tutorial_ui(ui, st, area);
        if let Some((text_, key, pos, anchor)) = self.rack.tip.take() {
            crate::player::draw_tip(&p, &text_, &key, pos, anchor, area);
        }
    }

    /// Where the sound now comes from (the top line's chips).
    fn source_now(&mut self, st: &AppState) -> Source {
        if self.rack.board.rig.is_some() && self.rack.board.pick != Some(Pick::Mine) {
            return Source::Song;
        }
        if self.rack.board_now(st).blocks.is_empty() {
            Source::Blank
        } else {
            Source::Mine
        }
    }

    /// Change where the sound comes from (the top line's chips).
    fn set_source(&mut self, st: &mut AppState, s: Source) {
        let from = self.source_now(st);
        self.rack.board_commit(st);
        self.rack.board.audition = None;
        self.ab = false;
        match s {
            Source::Song => {
                self.rack.board.pick = None;
                self.rack.board.sel = None;
            }
            Source::Mine => {
                self.rack.board.pick = Some(Pick::Mine);
                self.rack.board.sel = None;
                // (from Blank: the sound you had before it, P53.6; the chip did nothing there)
                if from == Source::Blank {
                    match self.before_blank.take() {
                        Some((b, state)) => {
                            self.room_step(st, "your sound back".into(), |room, st| {
                                room.rack.board_edit(st, |x| *x = b);
                                room.rack.board_commit(st);
                                room.state = state;
                            });
                            self.state.save(&mut st.config);
                            st.save_config();
                            self.rack.title = Some(self.title());
                            self.say("Your sound is back", "  \u{b7}  Ctrl Z takes it back");
                        }
                        None => self.say(
                            "Your sound is this blank rig",
                            "  \u{b7}  load a sound, or + adds a unit",
                        ),
                    }
                }
            }
            Source::Blank => {
                self.rack.board.pick = Some(Pick::Mine);
                let mine = self.rack.board_now(st);
                let kept = (!mine.blocks.is_empty()).then(|| (mine, self.state.clone()));
                self.load(st, Board::default(), Default::default(), None, "Blank".into());
                self.before_blank = kept;
            }
        }
    }
}

/// The room's three bands in `area` (P37.13): the top line, the body, the strip.
pub fn room_rects(area: Rect) -> (Rect, Rect, Rect) {
    let m = px(20.0);
    let top = Rect::from_min_size(
        pos2(area.min.x + m, area.min.y + px(18.0)),
        vec2(area.width() - 2.0 * m, px(44.0)),
    );
    let strip = Rect::from_min_max(
        pos2(area.min.x + m, area.max.y - px(12.0) - strip::HEIGHT),
        pos2(area.max.x - m, area.max.y - px(12.0)),
    );
    let body = Rect::from_min_max(
        pos2(area.min.x + m, top.max.y + px(22.0)),
        pos2(area.max.x - m, strip.min.y - px(10.0)),
    );
    (top, body, strip)
}

/// Where the room's sound comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Song,
    Mine,
    Blank,
}

#[cfg(feature = "shots")]
/// Screenshot mode: four saved sounds (in the favourite slots) and the room on one of them with an edit, as the
/// mockups; songs' tones from the library's first songs when none have been read.
pub fn stage_data(st: &mut AppState) {
    let b = |id: &str| board::Block::of(id).expect("catalogue model");
    let lead = Board::new(vec![
        b("squeeze").with("sustain", 4.0),
        b("green").with("drive", 3.8).with("tone", 5.5).with("level", 7.2),
        b("amp_crunch").with("gain", 7.0).with("treble", 6.0),
        b("cab_4x12"),
        {
            let mut x = b("phaser");
            x.on = false;
            x
        },
        b("analog_delay").with("mix", 22.0),
        b("spring").with("dwell", 4.0).with("mix", 20.0),
    ]);
    if rigs::saved(&st.userdata).is_empty() {
        let presets = board::presets();
        let p = |n: &str| {
            presets
                .iter()
                .find(|(x, _)| x.eq_ignore_ascii_case(n))
                .map(|x| x.1.clone())
                .unwrap_or_default()
        };
        let mk = |name: &str, tags: &[&str], color: usize, slot: u8, based: &str, board: Board| Rig {
            name: name.into(),
            tags: tags.iter().map(|s| s.to_string()).collect(),
            color,
            slot,
            based_on: based.into(),
            board,
            scenes: Default::default(),
            names: Default::default(),
            saved: now_secs() - 86_400.0 * slot as f64,
        };
        let mut scenes: [Option<Board>; SCENES] = Default::default();
        let mut clean = lead.clone();
        for x in clean.blocks.iter_mut() {
            if x.def().id == "green" || x.def().id == "analog_delay" {
                x.on = false;
            }
        }
        scenes[0] = Some(clean);
        scenes[2] = Some(lead.clone());
        let mut warm = mk(
            "Reptilia lead, warmer",
            &["Indie", "Lead"],
            2,
            2,
            "Reptilia \u{b7} Lead",
            lead.clone(),
        );
        warm.scenes = scenes;
        for r in [
            mk("Glass clean", &["Pop", "Clean"], 0, 1, "Clean", p("Clean")),
            warm,
            mk("Bletchley lead", &["Rock", "Lead"], 3, 3, "Lead", p("Lead")),
            mk("Shimmer pad", &["Ambient"], 4, 4, "Ambient", p("Ambient")),
            mk(
                "Strokes rhythm, tight",
                &["Indie", "Crunch"],
                1,
                0,
                "Reptilia \u{b7} Rhythm",
                p("Crunch"),
            ),
        ] {
            rigs::store(&mut st.userdata, &r);
        }
    }
    // the room on the warmer lead, scene 3, with its Drive turned up a little since it was saved
    let mut now = lead.renewed();
    if let Some(g) = now.blocks.iter_mut().find(|x| x.def().id == "green") {
        g.set("drive", 4.6);
    }
    pb::set_my_board(&mut st.config, &now);
    let saved = rigs::saved(&st.userdata);
    let warm = saved.iter().find(|r| r.name == "Reptilia lead, warmer");
    RoomState {
        rig: warm.map(|r| r.name.clone()),
        based_on: warm.map(|r| r.based_on.clone()).unwrap_or_default(),
        scene: 2,
        scenes: warm.map(|r| r.scenes.clone()).unwrap_or_default(),
        names: ["Verse".into(), "Chorus".into(), "Solo".into(), String::new()],
    }
    .save(&mut st.config);
    if crate::gearindex::version() == 0 {
        let presets = board::presets();
        let mut tones = Vec::new();
        let rows: Vec<usize> = (0..st.groups.len())
            .filter(|&g| st.song(g).playable())
            .take(8)
            .collect();
        for (i, g) in rows.into_iter().enumerate() {
            let e = st.song(g);
            let (pn, pbrd) = &presets[i % presets.len()];
            let part = e
                .arrangements
                .first()
                .map(|a| a.name.clone())
                .unwrap_or_else(|| "Lead".into());
            tones.push((
                e.display_title(),
                e.artist.clone(),
                part,
                pn.to_lowercase(),
                pbrd.clone(),
            ));
            if i % 3 == 0 {
                tones.push((
                    e.display_title(),
                    e.artist.clone(),
                    "Rhythm".into(),
                    "crunch".into(),
                    presets[1].1.clone(),
                ));
            }
        }
        crate::gearindex::stage(tones);
    }
}

impl RoomView {
    #[cfg(feature = "shots")]
    /// Screenshot mode: the room in a state ("rig", "sounds", "save", "editor"), the guitar heard at a good
    /// level playing A2.
    pub fn stage_shot(&mut self, st: &mut AppState, what: &str) {
        self.shot = true;
        // (each shot starts with the browser on your sounds, the knob panel on the whole sound, no tutorial)
        self.browser = browser::Browser::new(false);
        self.insp = inspector::Insp::default();
        self.tutorial = tutorial::Tutorial {
            shot: true,
            ..Default::default()
        };
        self.sounds.starters_first = false;
        self.listen.stage(-16.0, 45.04, false);
        self.save = None;
        self.typing = None;
        // (each shot starts on the guitar's room, the drawer on your sounds)
        self.rig_ui = rig::RigUi::default();
        // (no shot's A/B or scenes leak into the next)
        self.ab = false;
        self.rack.board.audition = None;
        // (each shot starts on the staged sound: an earlier shot's rig, a blank one or a bass chain, never leaks
        // into the next, P53.6)
        match self.shot_base.clone() {
            None => self.shot_base = Some((self.rack.board_now(st), self.state.clone())),
            Some((b, s)) => {
                self.rack.board.pick = Some(Pick::Mine);
                self.rack.board_edit(st, |x| *x = b);
                self.rack.board_commit(st);
                self.state = s;
                self.rack.said.clear();
                self.toast = None;
            }
        }
        self.state.names = Default::default();
        self.state.scenes = Default::default();
        self.state.scene = 0;
        self.info = None;
        if let Some((id, _)) = crate::calibrate::current_input(st) {
            let mut cal = crate::calibrate::load(&st.config, &id);
            // (the data's own instrument, P37.6a: a bass player's data shows a bass room; "bass" on a guitar's)
            let own = crate::calibrate::default_instrument(&st.config);
            cal.instrument = if what == "bass" && !own.is_bass() {
                qrs_analysis::instrument::Instrument::Bass
            } else {
                own
            };
            crate::calibrate::save(&mut st.config, &id, &cal);
        }
        let b = self.rack.board_now(st);
        self.rack.board.sel = b
            .blocks
            .iter()
            .find(|x| x.def().id == if what == "editor" { "amp_crunch" } else { "green" })
            .map(|x| x.uid);
        match what {
            "sounds" => {
                self.open_sounds(st);
                self.browser.seg = sounds::Seg::Mine;
                self.sounds.moved();
                let saved = self.saved.clone();
                self.sounds.filter = sounds::Seg::Mine.filter();
                self.sounds.build(&saved, st);
                sounds::select(self, st, 0);
            }
            "save" => self.open_save(st),
            // (the editor overlay is the knob panel's pages now: the amp's back panel)
            "editor" => self
                .insp
                .show(self.rack.board.sel, inspector::Page::Unit(UnitPage::Back)),
            "silver" | "silver_empty" => {
                let newest = |k| {
                    crate::captures::ready();
                    crate::captures::with(|l| {
                        l.of(k).max_by(|a, c| a.added.total_cmp(&c.added)).map(|i| i.id)
                    })
                    .unwrap_or(0)
                };
                let empty = what == "silver_empty";
                let b = |id: &str| board::Block::of(id).expect("catalogue model");
                let mut amp = b("amp_nam");
                let mut cab = b("cab_ir");
                if !empty {
                    amp.set_asset(newest(crate::captures::Kind::Nam));
                    cab.set_asset(newest(crate::captures::Kind::Ir));
                }
                let rig = Board::new(vec![
                    b("gate"),
                    b("green"),
                    amp,
                    cab,
                    b("analog_delay"),
                    b("spring"),
                ])
                .renewed();
                let uid = rig.blocks[2].uid;
                self.rack.board_edit(st, |x| *x = rig);
                self.rack.board_commit(st);
                self.rack.board.sel = Some(uid);
                self.state.rig = None;
                self.state.based_on = String::new();
            }
            "gear" | "bass" => {
                if what == "bass"
                    && let Some((_, b)) = board::presets()
                        .into_iter()
                        .find(|(n, _)| n.eq_ignore_ascii_case("bass"))
                {
                    let b = b.renewed();
                    let sel = b.first(Kind::Amp).map(|i| b.blocks[i].uid);
                    self.rack.board_edit(st, |x| *x = b);
                    self.rack.board_commit(st);
                    self.rack.board.sel = sel;
                    // (the bass chain isn't the staged guitar sound: its name went with it)
                    self.state.rig = None;
                    self.state.based_on = "Bass".into();
                }
                self.open_gear();
                self.browser.cat.group = Some(if what == "bass" { 1 } else { 0 });
            }
            "modeller" => {
                if let Some((id, _)) = crate::calibrate::current_input(st) {
                    let mut cal = crate::calibrate::load(&st.config, &id);
                    cal.kind = crate::calibrate::Kind::Modeller;
                    crate::calibrate::save(&mut st.config, &id, &cal);
                }
            }
            // P37.13: a rig of this model (a gate and it, it open); a capture with the newest file of its kind
            w if w.starts_with("unit:") || w == "cab" || w == "gate" || w == "empty" => {
                let b = |id: &str| board::Block::of(id).expect("catalogue model");
                let blocks = match w {
                    "empty" => vec![],
                    "cab" => vec![b("green"), b("amp_crunch"), b("cab_4x12")],
                    "gate" => vec![b("gate"), b("green"), b("amp_crunch"), b("cab_2x12")],
                    _ => {
                        let id = &w[5..];
                        let mut m = b(id);
                        if m.def().file {
                            let kind = crate::player::board::captures::kind_of(&m);
                            crate::captures::ready();
                            let newest = crate::captures::with(|l| {
                                l.of(kind)
                                    .max_by(|a, c| a.added.total_cmp(&c.added))
                                    .map(|i| i.id)
                            });
                            if let Some(n) = newest {
                                m.set_asset(n);
                            }
                        }
                        let mut v = vec![b("green"), m];
                        if m.def().kind == Kind::Amp {
                            v.push(b("cab_2x12"));
                        }
                        v
                    }
                };
                let rig = Board::new(blocks).renewed();
                let sel = match w {
                    "empty" => None,
                    "cab" => rig.blocks.get(2).map(|x| x.uid),
                    "gate" => rig.blocks.get(2).map(|x| x.uid),
                    _ => rig.blocks.get(1).map(|x| x.uid),
                };
                self.rack.board_edit(st, |x| *x = rig);
                self.rack.board_commit(st);
                self.rack.board.sel = sel;
                self.state.rig = None;
                self.state.based_on = String::new();
            }
            "scenes" | "ab" => {
                self.state.names = [
                    "Verse".into(),
                    "Big chorus lead".into(),
                    String::new(),
                    String::new(),
                ];
                let now = self.rack.board_now(st);
                self.state.scenes = [Some(now.clone()), Some(now.clone()), Some(now), None];
                self.state.scene = 1;
                if what == "ab" {
                    self.ab = true;
                }
            }
            // the Catalogue: everything, the amps, a search; the info card for a model and for a capture
            w if w.starts_with("catalogue") || w.starts_with("info") => {
                if w.starts_with("catalogue") {
                    let mut c = catalogue::Cat::new(false);
                    match w {
                        "catalogue_amps" => c.group = Some(0),
                        "catalogue_search" => c.query = "fuzz".into(),
                        "catalogue_captures" => c.mode = rig::ShelfMode::Captures,
                        _ => {}
                    }
                    self.browser.cat = c;
                    self.open_gear();
                    // (QUICKRS_ROOM_CAPTURES=space: the captures page, on that tab; "=space:plate" searches it)
                    if let Ok(k) = std::env::var("QUICKRS_ROOM_CAPTURES") {
                        crate::captures::ready();
                        let (k, q) = k.split_once(':').unwrap_or((&k, ""));
                        let kind = crate::captures::Kind::ALL.into_iter().find(|x| x.key() == k);
                        self.browse_captures(st, kind);
                        self.rack.captures_key(&Event::Text(q.into()));
                    }
                } else if w == "info_capture" {
                    crate::captures::ready();
                    let id = crate::captures::with(|l| {
                        l.items
                            .iter()
                            .find(|i| i.skin.is_some())
                            .or(l.items.first())
                            .map(|i| i.id)
                    });
                    // (no captures in the library: the capture unit's own card)
                    self.info = id
                        .map(stage::Entry::Capture)
                        .or_else(|| board::catalog::find("amp_nam").map(stage::Entry::Model));
                } else {
                    self.info = board::catalog::find("amp_crunch").map(stage::Entry::Model);
                }
            }
            // P54.24: the knob panel's tabs and pages, the browser's add mode, folded, a first visit, the tutorial
            "whole" => {
                self.insp.show(self.rack.board.sel, inspector::Page::Face);
                self.insp.whole = true;
            }
            "unit_info" => self
                .insp
                .show(self.rack.board.sel, inspector::Page::Unit(UnitPage::Info)),
            "unit_starts" => self
                .insp
                .show(self.rack.board.sel, inspector::Page::Unit(UnitPage::Starts)),
            "unit_list" => self.rig_ui.list_open = true,
            "slot" | "swap" => {
                let b = self.rack.board_now(st);
                let slot = match (what, self.rack.board.sel.and_then(|u| b.index_of(u))) {
                    ("swap", Some(i)) => browser::Slot::Swap { uid: b.blocks[i].uid },
                    (_, Some(i)) => browser::Slot::Add { at: i + 1 },
                    _ => browser::Slot::Add { at: b.blocks.len() },
                };
                self.start_slot(st, slot);
            }
            "folded" => self.browser.folded = true,
            "first" => {
                self.sounds.starters_first = true;
                self.browser.seg = sounds::Seg::Starters;
                self.rack.board.sel = None;
            }
            w if w.starts_with("tutorial_") || w.starts_with("tour_") || w == "tutorial_menu" => {
                self.rack.board.sel = None;
                if w == "tutorial_menu" {
                    self.tutorial.menu = true;
                } else {
                    let (kind, n) = match w.strip_prefix("tour_") {
                        Some(n) => (tutorial::Kind::Tour, n),
                        None => (tutorial::Kind::Build, &w[9..]),
                    };
                    let n: usize = n.trim_end_matches('b').parse::<usize>().unwrap_or(1).max(1) - 1;
                    self.tutorial.start(kind);
                    self.tutorial.go(n);
                    if kind == tutorial::Kind::Build {
                        match n {
                            1 => self.sounds.starters_first = true,
                            // (step 5 with the add mode open: the light on the browser)
                            4 if w.ends_with("5b") => {
                                let b = self.rack.board_now(st);
                                self.start_slot(st, browser::Slot::Add { at: b.blocks.len() });
                            }
                            5 => {
                                let b = self.rack.board_now(st);
                                self.rack.board.sel = b.first(Kind::Delay).map(|i| b.blocks[i].uid);
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
        // (QUICKRS_BOARD_CHAIN / QUICKRS_BOARD_SEL: a board of these models on the stage, one selected, as the player's)
        if std::env::var("QUICKRS_BOARD_CHAIN").is_ok() {
            let sel = std::env::var("QUICKRS_BOARD_SEL").ok();
            self.rack.board_shot(st, None, sel.as_deref());
            self.rack.board.editing = false;
        }
        // recording (P23.9): "rec", "rec_paused", "rec_saved"
        if let Some(w) = what.strip_prefix("rec") {
            let dir = st.config.recordings_dir(&st.data.root);
            let w = match w.trim_start_matches('_') {
                "" => "recording",
                x => x,
            };
            st.rec
                .stage_for(crate::recording::Page::Room, &dir, w, &self.title());
        }
    }
}

fn push_text(s: &mut String, add: &str, max: usize) {
    for ch in add.chars() {
        if s.chars().count() < max && !ch.is_control() {
            s.push(ch);
        }
    }
}

pub fn now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}
