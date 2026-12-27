//! The amp room (PLAN.md P22, rebuilt in P63): plug in and play a rig with no song, or change a song's. Reached from Home (A),
//! from the lists and a song (F3). New code (no Python source).
//!
//! `RoomView` is the room as the app holds it: the door it was opened by (`door`), the rack it plays through
//! (`player::board::Rack`, shared with the player: every edit, undo and the engine send are its), and the page that's
//! drawn (`page`). The other files are what the page is made of: where a rig is from and what's kept of it (`bench`,
//! `rigs`), the wall, the light and the gear on it (`backdrop`, `light`, `line`, `stand`, `parts`, `look`), the easy knobs
//! (`easy`), Compare, the loop and the takes (`compare`, `riff`, `takes`), our gear and what's said of it (`catalogue`,
//! `ready`, `plain`).
//!
//! Outside a song the rig is your own board (config.json `tone_board`, the player's YOURS). You hear your guitar as your
//! own setting has it (a microphone is off until you turn it on), in the room and after it. Leaving puts the tone back.

pub(crate) mod backdrop;
pub mod bench;
mod catalogue;
pub mod compare;
pub mod door;
mod easy;
pub(crate) mod light;
pub(crate) mod line;
pub(crate) mod look;
pub mod page;
pub(crate) mod parts;
pub mod places;
pub(crate) mod plain;
pub(crate) mod ready;
pub mod riff;
pub mod rigs;
pub(crate) mod stand;
mod strip;
pub mod takes;

use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Event, Pos2, Rect, Ui};
use qrs_audio::board::{self, Board, Kind};
use qrs_audio::tone::ToneSpec;
use qrs_library::Config;

use crate::listen::Listen;
use crate::pedalboard as pb;
use crate::player::board::{Pick, Rack, SongCtx, Trial};
use crate::soundlinks;
use crate::state::AppState;
use page::Page;
use rigs::RoomState;
#[cfg(feature = "shots")]
use rigs::{Rig, SCENES};

/// The compare key (the one left of 1) in words (P41.3, D172): its glyph, a lone backtick, read as a stray mark, so no
/// text of the room prints it (`no_text_prints_the_backtick`).
pub(crate) const AB_KEY: &str = "the key left of 1";

/// Under this (LUFS on the reference DI) a board is silent: nothing to match to.
const SILENT_LUFS: f32 = -70.0;

/// `other` trimmed to `now`'s loudness (P57.7, D741): both measured on the reference DI with their level
/// (`board_lufs`, kept per board), the difference put on `other`'s level (after its amp: its sound is unchanged), within
/// 24 dB. Nothing done when either is silent.
pub fn level_matched(now: &Board, mut other: Board, bass: bool) -> Board {
    let loud = |b: &Board| board::level::board_lufs(b, bass) + b.level_db;
    let (a, b) = (loud(now), loud(&other));
    let d = if a.is_finite() && b.is_finite() && a > SILENT_LUFS && b > SILENT_LUFS {
        (a - b).clamp(-24.0, 24.0)
    } else {
        0.0
    };
    other.level_db += d;
    other
}

/// A board with a capture or an IR on it (its measurement renders the file: slow, so not on the UI thread).
fn on_captures(b: &Board) -> bool {
    b.blocks.iter().any(|x| x.def().file && x.asset != 0)
}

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
    if s.is_empty() { "Your sound".into() } else { s }
}

pub struct RoomView {
    /// What's drawn, and takes the keys. (Out of here only while it's at work: `on_page`.)
    page: Option<Page>,
    pub rack: Rack,
    pub listen: Listen,
    pub closed: bool,
    /// Screenshots: hold still (no engine, no clock).
    pub shot: bool,
    /// Settings asked for: the app opens that page over the room.
    pub want_settings: Option<&'static str>,
    /// Opened over a song: the song's tones are here, and leaving goes back to it.
    pub song: bool,
    /// The bar that song is held at, and the pick it was playing by.
    pub bar: Option<i32>,
    came: Option<Pick>,
    /// Where the room was opened from (P63.7).
    pub door: door::Door,
    /// A song asked for, to try this rig over: the app opens it.
    pub want_song: Option<WantSong>,
    /// Where the TONE3000 badge goes this frame, and how wide: the foot of the page's list.
    pub t3k_at: Option<(Pos2, f32)>,
    /// Its units' pictures: being made since then, or done (`coming`).
    pictures: Pictures,
}

/// A song to be opened with a rig on trial over it.
#[derive(Clone, Debug)]
pub struct WantSong {
    pub sid: String,
    /// The part's name.
    pub part: String,
    pub picked: bench::Picked,
}

/// Where the pictures the room opens with are.
#[derive(Clone, Copy, PartialEq)]
enum Pictures {
    Unasked,
    Making(Instant),
    Done,
}

/// The room is shown after this long, whatever is still being made (its first frame then waits for the rest).
const PICTURES_WAIT: Duration = Duration::from_millis(600);

impl RoomView {
    /// Open the room: the engine plays your board and hears the guitar.
    pub fn open(st: &mut AppState) -> RoomView {
        let mut v = RoomView::bare(st);
        if let Some(e) = v.rack.engine() {
            e.set_tone(ToneSpec::Board {
                board: pb::my_board(&st.config),
            });
        }
        v.page = Some(Page::open(&mut v, st));
        v
    }

    /// The room over a song (D102): the song's tones beside your rigs, the tone the player had playing, or the rig that was
    /// on trial there. What sounded goes on sounding (P63.7).
    pub fn open_song(
        st: &mut AppState,
        song: SongCtx,
        pick: Option<Pick>,
        song_tone: usize,
        trial: Option<Trial>,
    ) -> RoomView {
        let mut v = RoomView::bare(st);
        (v.song, v.came) = (true, pick);
        v.rack.for_song(st, song, pick, song_tone);
        v.rack.trial_in(st, trial);
        v.rack.rig_plays(st);
        v.page = Some(Page::open_song(&mut v, st));
        v
    }

    /// The room before its page. (Its rig goes to the engine from `open` or `open_song`.)
    fn bare(st: &mut AppState) -> RoomView {
        let engine = st.audio.as_ref().map(|a| a.engine.clone());
        let mut rack = Rack::new(engine.clone());
        rack.board.pick = Some(Pick::Mine);
        rack.board.in_room = true;
        if let Some(e) = &engine {
            // (as your own setting has it: never switched on over your choice, and a microphone, heard through the
            // speakers it feeds back, only if you've turned its sound on)
            e.set_monitor(st.monitor_on());
        }
        // (P56.3: the boards saved before the room had a list, once)
        if soundlinks::import_old(&mut st.config, &mut st.userdata) > 0 {
            st.save_config();
        }
        // the songs' tones for the Songs tab (read in the background, once a session)
        crate::gearindex::follow(st);
        RoomView {
            page: None,
            rack,
            listen: Listen::default(),
            closed: false,
            shot: false,
            want_settings: None,
            song: false,
            bar: None,
            came: None,
            door: door::Door::default(),
            want_song: None,
            t3k_at: None,
            pictures: Pictures::Unasked,
        }
    }

    /// Do it with the page: it's out of the room meanwhile, so that it can have the room's own things.
    fn on_page<T>(&mut self, f: impl FnOnce(&mut Page, &mut RoomView) -> T) -> T {
        let mut page = self.page.take().expect("a room has its page");
        // (put back whatever happens: what's saved after a crash is the page's rig, by its name, P63.11)
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut page, self)));
        self.page = Some(page);
        out.unwrap_or_else(|e| std::panic::resume_unwind(e))
    }

    /// What the song goes on with (`pick_back`).
    pub fn song_pick(&self) -> Option<Pick> {
        crate::app::app_doors::pick_back(self.came, self.rack.board.pick)
    }

    /// The room is there from this frame: its lamps come up.
    pub fn arrive(&mut self) {
        self.on_page(|page, _| page.arrive());
    }

    /// A recording made here is finished.
    pub fn recorded(&mut self, st: &mut AppState) {
        self.on_page(|page, _| page.recorded(st));
    }

    /// It's being left: its lamps go down.
    pub fn light_down(&mut self) {
        self.on_page(|page, _| page.light_down());
    }

    /// Settings closed over the room (P61.12, D939): the rig goes on playing. A tone picked there is what's heard once
    /// the room is left. Hear guitar stays as you left it: never switched on here.
    pub fn settings_closed(&mut self, st: &mut AppState) {
        self.on_page(|page, room| page.settings_closed(room, st));
    }

    /// Leave: the edits kept, the room's state saved, the engine back on the tone outside songs, Hear guitar as you
    /// last set it (for the input there is now: it may have changed while you were here).
    pub fn leave(&mut self, st: &mut AppState) {
        self.on_page(|page, room| page.leave(room, st));
    }

    /// All your gear, found on a capture by its name (the downloads card's Open the amp room, P38.3).
    pub fn show_capture(&mut self, st: &mut AppState, name: &str) {
        self.on_page(|page, room| page.show_capture(room, st, name));
    }

    /// Hear guitar is off: the room is silent.
    fn hear_off(&self, st: &AppState) -> bool {
        self.rack.engine().map_or(!st.monitor_on(), |e| !e.monitor())
    }

    /// Hear guitar on or off from the room, and what to say of it.
    fn toggle_hear(&mut self, st: &mut AppState) -> Option<String> {
        let e = self.rack.engine().cloned()?;
        let said = st.toggle_monitor(&e);
        st.save_config();
        Some(said)
    }

    pub fn handle(&mut self, st: &mut AppState, ev: &Event) {
        self.on_page(|page, room| page.event(room, st, ev));
    }

    /// Just opened, with its units' pictures being made on other threads (D1068): don't draw it yet, but the page it
    /// was opened from. The first call lays the room out unseen, to ask for them.
    pub fn coming(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect) -> bool {
        use crate::pedalfaces::ahead;
        self.pictures = match self.pictures {
            Pictures::Unasked => {
                let mut unseen = ui.new_child(egui::UiBuilder::new().max_rect(area));
                unseen.set_invisible();
                ahead::gather(ui.ctx(), || self.ui(&mut unseen, st, area));
                Pictures::Making(Instant::now())
            }
            p => p,
        };
        if let Pictures::Making(since) = self.pictures {
            if ahead::waiting() && since.elapsed() < PICTURES_WAIT {
                // (they ask for a frame when they're done)
                ui.ctx().request_repaint_after(Duration::from_millis(100));
                return true;
            }
            self.pictures = Pictures::Done;
        }
        false
    }

    pub fn ui(&mut self, ui: &mut Ui, st: &mut AppState, area: Rect) {
        self.on_page(|page, room| page.ui(room, ui, st, area));
    }

    /// Screenshot mode: the page in the state `what` (`page::shots::ALL`).
    #[cfg(feature = "shots")]
    pub fn stage_shot(&mut self, st: &mut AppState, what: &str) {
        self.page = Some(Page::stage(self, st, what));
    }

    /// Screenshot mode: where a shot of something under the pointer puts it.
    #[cfg(feature = "shots")]
    pub fn shot_pointer(&self, page: crate::shots::Page) -> Option<egui::Pos2> {
        match page {
            crate::shots::Page::Room("page_hover") => self.page.as_ref()?.shot_pointer(),
            _ => None,
        }
    }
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
            saved: soundlinks::now_secs() - 86_400.0 * slot as f64,
            ..Default::default()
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
    // (P56.3: two songs on one of them, and two tones changed but not named)
    let sids: Vec<String> = st.songs.iter().take(4).map(|e| e.id()).collect();
    if st.userdata.other.get("rig_sounds").is_none() {
        for (sid, tone) in sids.iter().zip(["shot_lead", "shot_clean"]) {
            soundlinks::link(&mut st.userdata, sid, "lead", tone, "Glass clean");
        }
        for (sid, tone) in sids.iter().rev().zip(["shot_wahsolo", "shot_dist"]) {
            soundlinks::put(&mut st.userdata, "rigs", sid, "lead", tone, lead.to_json());
        }
        st.userdata.save();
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
    stage_tones(st);
}

#[cfg(feature = "shots")]
/// Screenshot mode: songs' tones made up from the library's first songs, when none have been read.
fn stage_tones(st: &mut AppState) {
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
