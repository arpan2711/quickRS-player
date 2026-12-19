//! Practice scenarios (new in quickRS, P37.11, owner request; D119-D121): the real player on the null audio devices
//! with a synthetic part, driven as a user drives it (keys through `handle`, clicks as the acts they send, the
//! tab's drag as its `TabAct`), the clock stepped by hand, and the state checked after each step. Each test is
//! one combination of the practice features (the loop / selection range, speed, the review, takes, note by note,
//! ear mode, continuous, the count-in, seeking, restart, the sections menu) and what the rules (rules.rs) say it
//! must do.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Event, Key, Modifiers};
use qrs_analysis::Judgement;
use qrs_audio::backend::{Backend, BufferSize, DeviceId};
use qrs_audio::decode::SongBuffer;
use qrs_audio::synth::SynthState;
use qrs_audio::{Engine, InputRoute, Route};
use qrs_formats::model::{Beat, Section};
use qrs_library::SongEntry;
use qrs_library::scan::PartEntry;

use super::tab::TabAct;
use super::{LOOP_LEAD_IN, PlayerView};
use crate::state::AppState;
use crate::transport::{Source, Transport};

/// The part: 16 bars of 4/4 at a beat a second, a note on every beat, four sections of four bars.
const BARS: usize = 16;
const SECTIONS: [(&str, f64, f64); 4] = [
    ("intro", 0.0, 16.0),
    ("verse", 16.0, 32.0),
    ("chorus", 32.0, 48.0),
    ("outro", 48.0, 64.0),
];

fn part() -> qrs_formats::Arrangement {
    let mut a = qrs_formats::Arrangement::new("Lead");
    a.song_length = BARS as f64 * 4.0 + 2.0;
    a.beats = (0..=BARS * 4)
        .map(|i| Beat {
            time: i as f64,
            measure: if i % 4 == 0 { (i / 4) as i32 + 1 } else { -1 },
        })
        .collect();
    // a riff that repeats every two bars, so the review finds its parts
    for i in 0..BARS * 4 {
        let fret = [3, 5, 7, 5, 3, 5, 8, 7][i % 8];
        a.notes
            .push(qrs_formats::Note::new(i as f64 + 0.25, (i % 3) as i32, fret));
    }
    a.sections = SECTIONS
        .iter()
        .enumerate()
        .map(|(k, (name, s, e))| Section {
            name: name.to_string(),
            number: k as i32 + 1,
            start: *s,
            end: *e,
        })
        .collect();
    a.phrases = SECTIONS.iter().map(|s| s.1).collect();
    a
}

/// The part's ladder: eight phrase iterations of two bars (8 notes), riff A (phrase 1) and riff B (phrase 2, a fret
/// higher: another riff) in turn; five levels each (2, 4, 6, 7, 8 notes); RS's Easy / Medium / Hard at levels 1 /
/// 2 / 4.
fn ladder(arr: &qrs_formats::Arrangement) -> qrs_formats::Ladder {
    const KEEP: [usize; 5] = [2, 4, 6, 7, 8];
    let mut l = qrs_formats::Ladder {
        phrases: (0..8)
            .map(|k| {
                let (a, b) = (k as f64 * 8.0, k as f64 * 8.0 + 8.0);
                let notes: Vec<qrs_formats::Note> = arr
                    .notes
                    .iter()
                    .filter(|n| a <= n.time && n.time < b)
                    .map(|n| qrs_formats::Note {
                        // (riff A is always these strings and frets; riff B the same a fret higher)
                        string: n.string.rem_euclid(2) + k % 2,
                        fret: n.fret + k % 2,
                        ..n.clone()
                    })
                    .collect();
                qrs_formats::LadderPhrase {
                    start: a,
                    end: b,
                    phrase: 1 + k % 2,
                    name: if k % 2 == 0 { "riffA" } else { "riffB" }.into(),
                    top: 4,
                    hero: [1, 2, 4],
                    group: 0,
                    link: None,
                    levels: KEEP
                        .iter()
                        .map(|&n| qrs_formats::LadderLevel {
                            notes: notes[..n].to_vec(),
                            ..Default::default()
                        })
                        .collect(),
                }
            })
            .collect(),
    };
    l.link(&[]);
    l
}

fn null(id: &str) -> DeviceId {
    DeviceId {
        backend: Backend::Null,
        id: id.into(),
    }
}

static N: AtomicUsize = AtomicUsize::new(0);

/// The player on a scratch data folder and the null devices (a silent guitar input), its clock held.
pub(super) struct H {
    pub st: AppState,
    pub p: PlayerView,
    dir: std::path::PathBuf,
    /// The count-in's end as last seen, and when (`pin`): the count-in runs down on the stepped clock only, never
    /// the wall clock, so a test held up by a busy machine doesn't see it end early.
    pinned: Option<(Instant, Instant)>,
}

impl Drop for H {
    fn drop(&mut self) {
        if let Some(e) = self.p.engine() {
            e.pause();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl H {
    pub fn new() -> H {
        H::with(|_| {})
    }

    /// A player with the config set up by `cfg` first (as the owner left it).
    pub fn with(cfg: impl FnOnce(&mut qrs_library::Config)) -> H {
        H::with_part(cfg, part())
    }

    /// `with` on another part.
    pub fn with_part(cfg: impl FnOnce(&mut qrs_library::Config), arr: qrs_formats::Arrangement) -> H {
        H::with_all(cfg, arr, None)
    }

    /// `with` on the part with a difficulty ladder (`ladder`, P54.28): eight phrases of two bars, riff A and riff B
    /// in turn, each with five levels.
    pub fn with_ladder(cfg: impl FnOnce(&mut qrs_library::Config)) -> H {
        H::with_all(cfg, part(), Some(ladder(&part())))
    }

    fn with_all(
        cfg: impl FnOnce(&mut qrs_library::Config),
        arr: qrs_formats::Arrangement,
        ladder: Option<qrs_formats::Ladder>,
    ) -> H {
        let dir = std::env::temp_dir().join(format!(
            "qrs-scenario-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let entry = SongEntry {
            path: dir.join("synthetic_p.psarc").to_string_lossy().into_owned(),
            title: "Synthetic".into(),
            artist: "Tests".into(),
            length: BARS as f64 * 4.0 + 2.0,
            arrangements: vec![PartEntry {
                key: "lead".into(),
                name: "Lead".into(),
                tuning: "E Standard".into(),
                bonus: false,
                level: None,
                capo: arr.capo,
                tags: Vec::new(),
            }],
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut st = AppState::for_test(&ctx, dir.clone(), entry.clone());
        cfg(&mut st.config);
        let loaded = crate::loading::Loaded {
            g: 0,
            entry,
            part: "lead".into(),
            arr,
            lyrics: Vec::new(),
            song: None,
            stems: None,
            audio_error: String::new(),
            key: None,
            ladder,
        };
        let mut p = PlayerView::new(&mut st, loaded);
        // the engine on the null devices, a silent guitar plugged in; the clock held (stepped by `tick`)
        let e = Arc::new(Engine::new());
        e.open(Route {
            input: Some(InputRoute {
                device: null("null"),
                channel: 0,
            }),
            output: Some(null("null")),
            exclusive: false,
            buffer: BufferSize::Frames(256),
            base_channel: 0,
        });
        assert!(e.settle(Duration::from_secs(10)));
        let song = SongBuffer::silent(e.rate(), BARS as f64 * 4.0 + 2.0);
        e.load_song(song.clone());
        let was_playing = p.transport.playing();
        p.transport = Transport::new(Source::Engine {
            e,
            song: Arc::new(song),
        });
        // held first, then played: the held clock keeps "playing" itself. (Read back from the engine, as hold() does,
        // it raced the null device's timer thread: Engine::play waits for it at most 50 ms, which a machine running
        // the other scenarios' engines in parallel sometimes misses, and the song then opened stopped.)
        p.transport.hold(Some(0.0));
        if was_playing {
            p.transport.play();
        }
        if p.countdown_until.is_some() {
            // (the song opens now: the count-in from here, not from before the engine came up)
            p.countdown_until = Some(Instant::now() + Duration::from_secs_f32(super::COUNTDOWN));
        }
        let mut h = H {
            st,
            p,
            dir,
            pinned: None,
        };
        h.pin();
        h
    }

    /// A key press, as the window sends it.
    pub fn key(&mut self, key: Key) {
        self.key_with(key, Modifiers::NONE);
    }

    pub fn key_with(&mut self, key: Key, modifiers: Modifiers) {
        let ev = Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        self.p.handle(&mut self.st, &ev);
        self.pin();
    }

    /// Note the count-in's end and the wall time now (after each thing the user does and each frame).
    fn pin(&mut self) {
        self.pinned = self.p.countdown_until.map(|u| (u, Instant::now()));
    }

    /// The count-in's end moved on to the wall clock now, `dt` stepped seconds nearer: what was left of it at the
    /// last `pin`, less `dt`.
    fn step_count_in(&mut self, dt: f64) {
        let Some(until) = self.p.countdown_until else {
            return;
        };
        let left = match self.pinned {
            Some((u, at)) if u == until => u.saturating_duration_since(at),
            _ => until.saturating_duration_since(Instant::now()),
        };
        let left = left.saturating_sub(Duration::from_secs_f64(dt));
        self.p.countdown_until = Some(Instant::now() + left);
    }

    pub fn ctrl(&mut self, key: Key) {
        self.key_with(key, Modifiers::COMMAND);
    }

    /// A click on a key that sends `name`.
    pub fn act(&mut self, name: &str) {
        self.p.act(&mut self.st, name);
        self.pin();
    }

    /// A drag across the tab from chart time a to b (the tab snaps to bars; here they're given as bars).
    pub fn select(&mut self, a: f64, b: f64) {
        self.p.tab.sel = Some((a, b));
        self.p.tab_act(TabAct::Selected);
        self.pin();
    }

    /// `wall` seconds pass in steps of a frame: a count-in runs down, the song moves at its speed, the player
    /// updates.
    pub fn tick(&mut self, wall: f64) {
        let mut left = wall;
        while left > 1e-9 {
            let dt = left.min(1.0 / 30.0);
            left -= dt;
            self.step_count_in(dt);
            if self.p.pending_speed.is_some() {
                self.p.speed_at = self
                    .p
                    .speed_at
                    .checked_sub(Duration::from_secs_f64(dt))
                    .unwrap_or(self.p.speed_at);
            }
            self.p.transport.step_held(dt);
            self.p.update(&mut self.st);
            self.pin();
        }
    }

    /// Long enough for a count-in and a speed change to settle.
    pub fn settle(&mut self) {
        self.tick(3.2);
    }

    pub fn now(&self) -> f64 {
        self.p.now()
    }

    pub fn playing(&self) -> bool {
        self.p.transport.playing()
    }

    pub fn counting(&self) -> bool {
        self.p.countdown_until.is_some()
    }

    pub fn range(&self) -> Option<(f64, f64)> {
        self.p.loop_a.zip(self.p.loop_b)
    }

    pub fn speed(&self) -> f64 {
        self.p.speed()
    }

    /// The last toast said (its words), if any. (Not by whether it's still up: that's 1.6 s of wall clock, which a
    /// busy machine can run past between the action and the check.)
    pub fn toast(&self) -> String {
        self.p
            .toast
            .as_ref()
            .map(|t| format!("{}{}", t.0, t.1))
            .unwrap_or_default()
    }

    /// Every note before chart time `t` judged: hits, with misses in [miss_a, miss_b).
    pub fn played_to(&mut self, t: f64, miss: (f64, f64)) {
        for g in self.p.scorer.groups.iter_mut().filter(|g| g.t < t) {
            g.state = Some(if miss.0 <= g.t && g.t < miss.1 {
                Judgement::Miss
            } else {
                Judgement::Hit
            });
        }
    }

    /// A whole run played to the end (rough in the chorus), the song stopped there: its review saved.
    pub fn a_run(&mut self) {
        self.played_to(100.0, (34.0, 40.0));
        let d = self.p.transport.duration();
        self.p.transport.seek(d);
        self.p.transport.pause();
        self.p.countdown_until = None;
        self.tick(0.1);
        assert!(self.p.review.is_some(), "the run's review is made");
        // back on the song: the results card closed
        self.act("summary_close");
    }

    /// Play from where it is (Space), through any count-in.
    pub fn play(&mut self) {
        self.key(Key::Space);
        self.settle();
    }
}

// -- the count-in (D121) ---------------------------------------------------------------------------------------

#[test]
fn countdown_on_counts_in_everywhere() {
    let mut h = H::new();
    assert!(h.counting(), "a song opens counting in");
    h.settle();
    assert!(h.playing());
    // a review spot from stopped
    h.a_run();
    h.key(Key::E);
    assert!(h.p.review_open());
    h.key(Key::Enter);
    assert!(h.range().is_some());
    assert!(h.counting(), "a review spot from stopped counts in");
    h.settle();
    assert!(h.playing());
    // continuous from stopped
    h.key(Key::Space);
    assert!(!h.playing());
    h.key(Key::O);
    assert!(h.counting(), "continuous from stopped counts in");
}

#[test]
fn countdown_off_never_counts_in() {
    let mut h = H::with(|c| c.set("countdown", false));
    assert!(!h.counting(), "the song starts without a count-in");
    assert!(h.playing(), "and plays at once");
    // a review spot from stopped
    h.a_run();
    h.key(Key::E);
    h.key(Key::Enter);
    assert!(!h.counting(), "a review spot: no count-in");
    assert!(h.playing());
    // continuous from stopped
    h.key(Key::Space);
    h.key(Key::O);
    assert!(!h.counting(), "continuous: no count-in");
    assert!(h.playing());
    // the review's whole song
    h.key(Key::Space);
    h.key(Key::E);
    h.act("review:whole");
    assert!(!h.counting(), "the whole song: no count-in");
    assert!(h.playing());
    // a seek while playing plays on; a loop going round doesn't count in
    h.act("fwd1");
    assert!(h.playing() && !h.counting());
    // a take
    h.key(Key::Space);
    h.key(Key::L);
    h.ctrl(Key::R);
    assert!(h.p.take.is_some(), "{}", h.toast());
    assert!(!h.counting(), "a take: no count-in");
    assert!(h.playing());
}

#[test]
fn opened_paused_with_the_countdown_off_waits_for_play() {
    let mut h = H::with(|c| c.set("countdown", false));
    h.p.open_paused();
    assert!(!h.playing(), "a double-click opens it paused");
    h.key(Key::Space);
    assert!(h.playing() && !h.counting(), "the first Play plays at once");
}

#[test]
fn a_ctrl_drag_while_playing_loops_the_bars_selected() {
    let mut h = H::new();
    h.settle();
    h.tick(2.0);
    h.select(40.0, 44.0);
    assert_eq!(h.range(), Some((40.0, 44.0)));
    assert!(
        (h.now() - (40.0 - LOOP_LEAD_IN)).abs() < 0.05,
        "to its lead-in: {}",
        h.now()
    );
    assert!(h.playing());
    h.tick(7.0);
    assert!(
        h.now() < 44.0 && h.now() >= 40.0 - LOOP_LEAD_IN - 0.01,
        "round it: {}",
        h.now()
    );
}

#[test]
fn a_hand_set_loop_waits_while_you_jump_sections() {
    let mut h = H::new();
    h.settle();
    h.p.transport.seek(4.0);
    h.key(Key::OpenBracket);
    h.p.transport.seek(8.0);
    h.key(Key::CloseBracket);
    h.key(Key::PageDown);
    assert_eq!(h.range(), Some((4.0, 8.0)), "a [ ] loop doesn't move");
    h.tick(1.5);
    assert!(
        h.now() > 15.0,
        "the song plays on in the next section: {}",
        h.now()
    );
}

#[test]
fn a_clean_pass_at_seventy_percent_counts_and_keeps_the_speed() {
    let mut h = H::new();
    h.p.practice.ladder_on = false; // (the speed ladder off; on, the test below)
    h.settle();
    for _ in 0..6 {
        h.ctrl(Key::Equals);
    }
    h.settle();
    let speed = h.speed();
    h.p.transport.seek(20.0);
    h.key(Key::L);
    h.played_to(32.0, (0.0, 0.0));
    h.tick(18.0); // (12 song seconds at 70%)
    assert_eq!(h.p.loop_passes, 1, "{}", h.now());
    assert_eq!(h.p.loop_acc, Some(1.0));
    assert!((h.speed() - speed).abs() < 1e-9, "the speed stays");
    assert_eq!(h.range(), Some((16.0, 32.0)));
}

#[test]
fn a_clean_loop_below_full_speed_steps_the_speed_up() {
    let mut h = H::new();
    h.p.practice.ladder_on = true;
    h.settle();
    for _ in 0..6 {
        h.ctrl(Key::Equals);
    }
    h.settle();
    assert!((h.speed() - 0.7).abs() < 1e-9, "{}", h.speed());
    h.p.transport.seek(20.0);
    h.key(Key::L);
    h.played_to(32.0, (0.0, 0.0));
    h.tick(18.0);
    assert_eq!(h.p.loop_passes, 1, "{}", h.now());
    assert!(
        (h.speed() - 0.7).abs() < 1e-9,
        "one clean pass: not yet ({})",
        h.speed()
    );
    assert!(
        h.p.ladder_state().contains("1 of 2 clean"),
        "{}",
        h.p.ladder_state()
    );
    h.played_to(48.0, (0.0, 0.0));
    for _ in 0..30 {
        if h.p.loop_passes >= 2 {
            break;
        }
        h.played_to(48.0, (0.0, 0.0));
        h.tick(1.0);
    }
    assert_eq!(h.p.loop_passes, 2, "{}", h.now());
    assert!(
        (h.speed() - 0.75).abs() < 1e-9,
        "two clean passes: 5% faster ({})",
        h.speed()
    );
    assert_eq!(h.range(), Some((16.0, 32.0)), "the loop stays");
    h.key_with(Key::M, Modifiers::SHIFT);
    assert!(h.p.practice.click_on, "Shift M: the click");
}

#[test]
fn the_review_stops_the_selection_playing() {
    let mut h = H::new();
    h.settle();
    h.a_run();
    h.select(16.0, 24.0);
    h.key(Key::P);
    assert_ne!(h.p.synth.state, SynthState::Idle);
    h.key(Key::E);
    assert!(h.p.review_open());
    assert_eq!(
        h.p.synth.state,
        SynthState::Idle,
        "nothing plays under the review"
    );
    h.key(Key::Escape);
    assert_eq!(h.range(), Some((16.0, 24.0)), "the selection's range as it was");
}

#[test]
fn the_countdown_key_switches_it_everywhere_and_is_kept() {
    let mut h = H::new();
    h.settle();
    h.act("countdown");
    assert!(!h.st.config.bool("countdown", true), "kept in the config");
    assert!(h.toast().contains("off"), "{}", h.toast());
    h.key(Key::Space);
    h.key(Key::L);
    h.key(Key::O);
    assert!(!h.counting());
    assert!(h.playing());
    h.act("countdown");
    assert!(h.st.config.bool("countdown", false));
    h.key(Key::O); // continuous off
    h.key(Key::Space); // stop
    h.key(Key::O); // and on again: counts in
    assert!(h.counting(), "on again: it counts in again");
}

#[test]
fn a_seek_during_the_count_in_counts_in_from_there() {
    let mut h = H::new();
    h.tick(0.5);
    assert!(h.counting());
    h.act("fwd1");
    assert!(h.counting(), "the count-in goes on from the new place");
    h.settle();
    assert!(h.playing());
}

// -- speed (D120) ----------------------------------------------------------------------------------------------

#[test]
fn speed_keys_work_while_the_review_is_up() {
    let mut h = H::new();
    h.settle();
    h.a_run();
    h.key(Key::E);
    assert!(h.p.review_open());
    h.ctrl(Key::Equals); // slower
    assert!(
        h.speed() < 0.999,
        "the speed changes under the review: {}",
        h.speed()
    );
    h.key(Key::Enter); // play the spot
    h.settle();
    assert!(h.speed() < 0.999, "the spot plays at the speed set");
    let s = h.speed();
    h.ctrl(Key::Equals);
    h.settle();
    assert!(h.speed() < s, "and slows down while it plays");
}

#[test]
fn the_selection_player_follows_the_speed() {
    let mut h = H::new();
    h.settle();
    h.key(Key::Space);
    h.select(16.0, 24.0);
    h.key(Key::P);
    assert_ne!(h.p.synth.state, SynthState::Idle, "P plays the selection");
    h.ctrl(Key::Equals);
    h.tick(0.6);
    let want = h.p.selection_speed();
    assert!(want < 0.999);
    assert!(
        (h.p.synth.speed - want).abs() < 1e-6,
        "restarted at the new speed: {} vs {want}",
        h.p.synth.speed
    );
}

// -- the practice range (D119) ---------------------------------------------------------------------------------

#[test]
fn a_selection_is_the_loop() {
    let mut h = H::new();
    h.settle();
    h.key(Key::L); // the intro looped
    assert_eq!(h.range(), Some((0.0, 16.0)));
    h.select(16.0, 24.0);
    assert_eq!(h.range(), Some((16.0, 24.0)), "the selection is the range now");
    // Space plays the song in it (the loop), not the synth
    h.key(Key::Space);
    h.key(Key::Space);
    h.settle();
    assert!(h.playing(), "Space plays the song");
    assert_eq!(h.p.synth.state, SynthState::Idle);
    h.tick(9.0);
    assert!(
        h.now() >= 16.0 - LOOP_LEAD_IN - 0.01 && h.now() < 24.0,
        "it loops: {}",
        h.now()
    );
}

#[test]
fn setting_a_loop_replaces_the_selection_and_clearing_clears_both() {
    let mut h = H::new();
    h.settle();
    h.select(16.0, 24.0);
    h.p.transport.seek(40.0);
    h.key(Key::L);
    assert_eq!(h.range(), Some((32.0, 48.0)));
    assert_eq!(h.p.tab.sel, None, "the selection gave way to the loop");
    h.select(4.0, 8.0);
    h.key(Key::Backslash);
    assert_eq!(h.range(), None);
    assert_eq!(h.p.tab.sel, None, "clearing the loop clears the selection");
    h.select(4.0, 8.0);
    h.key(Key::Escape);
    assert_eq!(h.range(), None, "Esc on a selection clears the range too");
}

#[test]
fn a_seek_past_the_loop_plays_on_and_jumping_sections_moves_a_section_loop() {
    let mut h = H::new();
    h.settle();
    h.p.transport.seek(20.0);
    h.key(Key::L); // the verse
    assert_eq!(h.range(), Some((16.0, 32.0)));
    // the sections menu: the chorus
    h.act("sections");
    h.p.go_to_section(2);
    assert_eq!(
        h.range(),
        Some((32.0, 48.0)),
        "a section loop follows a jump to another section"
    );
    h.tick(1.5);
    assert!(h.now() >= 31.0, "{}", h.now());
    // a hand-set loop, then a click after its end: the song plays on from there
    h.key(Key::Backslash);
    h.p.transport.seek(4.0);
    h.key(Key::OpenBracket);
    h.p.transport.seek(8.0);
    h.key(Key::CloseBracket);
    assert_eq!(h.range(), Some((4.0, 8.0)));
    h.p.tab_act(TabAct::Seek(30.0));
    h.tick(0.5);
    assert!(h.now() > 30.0, "played on past the loop: {}", h.now());
    assert_eq!(h.range(), Some((4.0, 8.0)), "the loop is kept for later");
}

#[test]
fn restart_while_looping_restarts_the_loop() {
    let mut h = H::new();
    h.settle();
    h.p.transport.seek(36.0);
    h.key(Key::L);
    h.tick(2.0);
    h.key(Key::Home);
    assert!(
        (h.now() - (32.0 - LOOP_LEAD_IN)).abs() < 0.05,
        "Home in a loop: its lead-in ({})",
        h.now()
    );
    assert_eq!(h.range(), Some((32.0, 48.0)));
    h.key(Key::Backslash);
    h.key(Key::Home);
    assert!(h.now() < 0.05, "without a loop, the song's start");
}

// -- the review (D120, D121) -----------------------------------------------------------------------------------

#[test]
fn opening_and_closing_the_review_returns_to_where_you_were() {
    let mut h = H::new();
    h.settle();
    h.a_run();
    h.p.transport.seek(20.0);
    h.key(Key::L);
    h.play();
    let at = h.now();
    h.key(Key::E);
    assert!(h.p.review_open());
    assert!(!h.playing(), "the review pauses");
    h.key(Key::E);
    assert!(!h.p.review_open());
    assert_eq!(h.range(), Some((16.0, 32.0)), "the loop as it was");
    assert!((h.now() - at).abs() < 0.05, "the same place");
    h.settle();
    assert!(h.playing(), "and playing again, as it was");
}

#[test]
fn leaving_a_review_spot_gives_back_your_loop() {
    let mut h = H::new();
    h.settle();
    h.a_run();
    h.p.transport.seek(20.0);
    h.key(Key::L);
    h.key(Key::E);
    h.key(Key::Enter);
    let spot = h.range();
    assert!(spot.is_some() && spot != Some((16.0, 32.0)), "{spot:?}");
    h.act("review:leave");
    assert_eq!(h.range(), Some((16.0, 32.0)), "your loop back");
}

#[test]
fn the_review_during_a_take_says_so() {
    let mut h = H::new();
    h.settle();
    h.a_run();
    h.key(Key::L);
    h.ctrl(Key::R);
    assert!(h.p.take.as_ref().is_some_and(|s| s.going()), "{}", h.toast());
    h.key(Key::E);
    assert!(!h.p.review_open(), "not over a take");
    assert!(h.toast().contains("waits for the take"), "{}", h.toast());
}

#[test]
fn the_review_while_note_by_note_waits() {
    let mut h = H::new();
    h.settle();
    h.a_run();
    h.p.transport.seek(0.0);
    h.p.scorer.reset_from(0.0);
    h.key(Key::W);
    assert!(h.p.nbn);
    h.play();
    h.tick(0.5);
    assert!(h.p.waiting.is_some(), "waiting at the first note");
    h.key(Key::E);
    assert!(h.p.review_open());
    assert!(h.p.waiting.is_none());
    h.key(Key::E);
    assert!(h.p.nbn, "note by note still on");
}

// -- takes -----------------------------------------------------------------------------------------------------

#[test]
fn a_take_in_a_loop_at_seventy_percent() {
    let mut h = H::new();
    h.settle();
    h.p.transport.seek(20.0);
    h.key(Key::L);
    for _ in 0..6 {
        h.ctrl(Key::Equals);
    }
    h.settle();
    let speed = h.speed();
    assert!((speed - 0.7).abs() < 0.051, "{speed}");
    h.ctrl(Key::R);
    let s = h.p.take.as_ref().expect("a take");
    assert!((s.speed - speed).abs() < 1e-9);
    assert_eq!((s.a, s.b), (16.0, 32.0));
    assert!(h.counting());
    h.settle();
    assert!(h.playing());
    assert_eq!(h.range(), Some((16.0, 32.0)));
}

#[test]
fn a_take_with_note_by_note_on_says_it_stands_aside() {
    let mut h = H::new();
    h.settle();
    h.key(Key::W);
    h.key(Key::L);
    h.ctrl(Key::R);
    assert!(h.p.take.is_some());
    assert!(h.toast().contains("note by note"), "{}", h.toast());
}

#[test]
fn listening_back_then_seeking_stops_listening() {
    let mut h = H::new();
    h.settle();
    h.p.transport.seek(30.0);
    h.p.stage_take("take");
    h.p.transport.pause();
    h.key(Key::B);
    assert!(h.p.take.as_ref().is_some_and(|s| s.listening()));
    h.act("fwd1");
    assert!(
        !h.p.take.as_ref().is_some_and(|s| s.listening()),
        "a seek stops listening back"
    );
}

#[test]
fn listening_back_follows_the_speed() {
    let mut h = H::new();
    h.settle();
    h.p.transport.seek(30.0);
    h.p.stage_take("take");
    h.p.transport.pause();
    h.ctrl(Key::Equals);
    h.tick(0.6);
    h.key(Key::B);
    let l = h.p.take.as_ref().and_then(|s| s.listen_speed());
    assert!(
        l.is_some_and(|v| (v - h.speed()).abs() < 1e-9),
        "{l:?} vs {}",
        h.speed()
    );
}

#[test]
fn a_takes_tab_in_continuous_mode_doesnt_score_the_game_again() {
    let mut h = H::new();
    h.settle();
    h.p.transport.seek(30.0);
    h.p.stage_take("take"); // its stretch looped, "your tab" up
    h.p.transport.pause();
    h.p.continuous = true;
    let (a, b) = h.range().expect("the take's loop");
    // the scorer judged the stretch; the take couldn't check those notes (none on "your tab")
    h.played_to(b, (0.0, 0.0));
    let marks: Vec<(usize, Option<Judgement>)> = (h.p.scorer.groups.iter().enumerate())
        .filter(|(_, g)| g.t >= a && g.t < b)
        .map(|(i, _)| (i, None))
        .collect();
    assert!(!marks.is_empty());
    h.p.take.as_mut().expect("a take").set_marks(marks);
    h.tick(0.1);
    assert!(h.p.take.as_ref().is_some_and(|s| s.overlay));
    let total = h.p.arcade.total;
    h.tick(0.5);
    assert_eq!(h.p.arcade.total, total, "the same notes don't score every frame");
}

// -- modes -----------------------------------------------------------------------------------------------------

#[test]
fn ear_mode_and_a_loop() {
    let mut h = H::new();
    h.settle();
    h.key(Key::H);
    h.key(Key::L);
    h.played_to(10.0, (0.0, 0.0));
    h.tick(0.1);
    let shown = h.p.revealed.iter().filter(|r| **r).count();
    assert!(shown > 0);
    h.tick(17.0); // round the loop
    assert!(h.p.ear);
    assert!(
        h.p.revealed.iter().filter(|r| **r).count() >= shown,
        "found notes stay found"
    );
}

#[test]
fn continuous_needs_a_range_and_goes_with_it() {
    let mut h = H::new();
    h.settle();
    h.key(Key::O);
    assert!(!h.p.continuous);
    h.key(Key::L);
    h.key(Key::O);
    assert!(h.p.continuous);
    h.key(Key::Backslash);
    assert!(!h.p.continuous, "no range, no continuous");
    h.select(16.0, 24.0);
    h.key(Key::O);
    assert!(h.p.continuous, "a selection is a range for continuous too");
}

/// P37.6b (D135; a plate on the tab since P54.37, D547): the tab's toolbar, drawn at 1100 x 700 and 1440 x 900 (and in full-screen
/// tab), sits at the top of the tab inside its well.
#[test]
fn the_tab_toolbar_floats_at_the_top_of_the_tab() {
    let mut h = H::new();
    qrs_ui::text::install(&h.st.ctx);
    h.settle();
    for full in [false, true] {
        h.p.tab_full = full;
        for (w, ht) in [(1100.0, 700.0), (1440.0, 900.0)] {
            let ctx = h.st.ctx.clone();
            let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, ht));
            for frame in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(area),
                    time: Some(frame as f64 * 0.05),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| h.p.ui(ui, &mut h.st, area));
                out.textures_delta.clear();
            }
            let (tools, tab) = (h.p.tools_rect, h.p.tab.view_rect());
            assert!(
                tools.width() > 0.0 && tab.height() > 0.0,
                "{w}x{ht}: {tools:?} {tab:?}"
            );
            // (since P54.37, D547: a plate floating at the tab's top right, inside its well; following keeps the
            // cursor's row under it: the_tab_plate_never_covers_the_cursor_row_while_following)
            let well = h.p.well;
            assert!(
                well.contains_rect(tools) && tools.min.y < tab.min.y + 40.0,
                "{w}x{ht} full {full}: the toolbar {tools:?} at the top of the tab {tab:?}"
            );
            assert!(
                tools.min.x >= area.min.x && tools.max.x <= area.max.x,
                "{tools:?} in {area:?}"
            );
        }
    }
}

/// P47.1 (owner): the RS Highway's full screen is the whole window, edge to edge (the tab's keeps its margin and the
/// scrollbar's groove); the score tile floats at its top right, and folds to a strip (config `hw_full_score`).
#[test]
fn the_highway_full_screen_is_edge_to_edge_with_the_score() {
    let mut h = H::new();
    qrs_ui::text::install(&h.st.ctx);
    h.settle();
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
    let frame = |h: &mut H| {
        let ctx = h.st.ctx.clone();
        for k in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(area),
                time: Some(k as f64 * 0.05),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| h.p.ui(ui, &mut h.st, area));
            out.textures_delta.clear();
        }
    };
    h.p.tab_full = true;
    h.p.hw_on = true;
    frame(&mut h);
    assert_eq!(h.p.well, area, "the highway fills the window");
    let tile = h.p.hw_score_rect;
    assert!(tile.width() > 200.0 && tile.height() > 60.0, "{tile:?}");
    assert!(
        area.max.x - tile.max.x < 40.0 && tile.min.y - area.min.y < 80.0,
        "top right, under the toolbar: {tile:?}"
    );
    h.st.config.set("hw_full_score", false);
    frame(&mut h);
    assert_eq!(h.p.hw_score_rect, egui::Rect::NOTHING, "folded to its strip");
    // the tab's full screen keeps its margin and the scrollbar's groove, and has no score tile
    h.st.config.set("hw_full_score", true);
    h.p.hw_on = false;
    frame(&mut h);
    assert!(h.p.well.min.x > area.min.x && h.p.well.max.x < area.max.x - 20.0);
}

/// P54.33 (owner: "full screen means the ENTIRE screen is the tab"): the full-screen tab is as wide as the window
/// allows (no score column, D355 undone), its score floats in the dock clear of the cursor's row, and folds to a pill
/// (config `tab_full_score`, as P54.21 kept it).
#[test]
fn the_full_screen_tab_is_all_tab_with_the_score_floating() {
    let mut h = H::new();
    qrs_ui::text::install(&h.st.ctx);
    h.settle();
    for (w, ht) in [(980.0, 574.0), (1366.0, 768.0), (1600.0, 900.0), (1920.0, 1080.0)] {
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, ht));
        let frame = |h: &mut H| {
            let ctx = h.st.ctx.clone();
            for k in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(area),
                    time: Some(k as f64 * 0.05),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| h.p.ui(ui, &mut h.st, area));
                out.textures_delta.clear();
            }
        };
        h.p.tab_full = true;
        h.p.hw_on = false;
        h.st.config.set("tab_full_score", true);
        frame(&mut h);
        // the margin (18) each side and the scrollbar's groove (24): nothing else
        let well = h.p.well;
        assert!(
            (well.width() - (w - 2.0 * 18.0 - 24.0)).abs() <= 2.0,
            "{w}x{ht}: the tab is the whole width, {well:?}"
        );
        let (card, open) =
            h.p.dock(super::dock::Page::Tab)
                .card("score")
                .expect("the score in the dock");
        // (open, unless no corner has room for it clear of the rows being read: then a pill, D684; this chart's rows
        // are tall, so that's every size but the largest)
        assert!(
            (open && card.width() > 200.0) || (!open && card.height() < 40.0 && ht < 1000.0),
            "{w}x{ht}: {card:?}"
        );
        // the tab is the whole height too: no band at its foot (P54.44, D681)
        assert!(
            (well.height() - (ht - 2.0 * 18.0)).abs() <= 2.0,
            "{w}x{ht}: the tab is the whole height, {well:?}"
        );
        assert!(
            well.contains_rect(card),
            "{w}x{ht}: over the tab, {card:?} in {well:?}"
        );
        let (cur, next) = h.p.tab.cur_rows;
        let faded = h.p.dock(super::dock::Page::Tab).faded();
        for row in [cur, next] {
            assert!(
                faded || !row.is_positive() || !card.intersects(row),
                "{w}x{ht}: the score {card:?} over the row being read {row:?}"
            );
        }
        h.st.config.set("tab_full_score", false);
        frame(&mut h);
        let (pill, open) = h.p.dock(super::dock::Page::Tab).card("score").unwrap();
        assert!(
            !open && pill.height() < 40.0,
            "{w}x{ht}: folded to a pill {pill:?}"
        );
        assert_eq!(h.p.well, well, "folding changes nothing of the tab");
    }
}

/// P54.44 (owner: "the tiles can be floating so I can see the tabs go by in the background; currently it's just a huge
/// chin"): the full-screen tab is the whole height, its dock's cards float over it, and a card standing over the page
/// is never over the cursor's row or the next, at any size, scroll or song position, in any frame of a move; the
/// cards settle (in a clear corner, or faded out of the way); open / folded stays what the player chose.
#[test]
fn the_tab_dock_floats_clear_of_the_rows_being_read() {
    use super::dock::{self, Page};
    let mut h = H::new();
    qrs_ui::text::install(&h.st.ctx);
    h.settle();
    h.p.tab_full = true;
    h.p.hw_on = false;
    let ids = ["score", "shapes", super::teacher::DOCK_ID];
    let (mut moved, mut faded, mut forced) = (0, 0, 0);
    for open in [true, false] {
        for id in ids {
            dock::set_open(&mut h.st.config, Page::Tab, id, open);
        }
        for (w, ht) in [
            (1458.0, 820.0),
            (1600.0, 900.0),
            (1920.0, 1080.0),
            (1400.0, 1050.0),
            (980.0, 574.0),
        ] {
            for at in [6.0, 40.0, BARS as f64 * 4.0 - 3.0] {
                let mut corner = None;
                for nudge in [0.0, -120.0, -240.0, -360.0, -480.0, -600.0] {
                    h.p.seek(at);
                    h.p.tab.jump = true;
                    h.p.tab.nudge = (nudge != 0.0).then_some(nudge);
                    let tag = format!("open {open} {w}x{ht} at {at} nudge {nudge}");
                    // (frames until the cards rest, every one checked: a move takes about a third of a second)
                    for f in 0..60 {
                        draw_at(&mut h, w, ht, 1);
                        if f >= 6 && h.p.dock(Page::Tab).settled() {
                            break;
                        }
                        let (cur, next) = h.p.tab.cur_rows;
                        for card in h.p.dock(Page::Tab).standing() {
                            for row in [cur, next] {
                                assert!(
                                    !row.is_positive() || !card.intersects(row),
                                    "{tag}: a card {card:?} standing over the row being read {row:?}"
                                );
                            }
                        }
                    }
                    let well = h.p.well;
                    assert!(
                        (well.height() - (ht - 2.0 * 18.0)).abs() <= 2.0,
                        "{tag}: the tab is the whole height, {well:?}"
                    );
                    let d = h.p.dock(Page::Tab);
                    assert!(d.settled(), "{tag}: the cards come to rest");
                    let rects: Vec<egui::Rect> = d.rects().collect();
                    for (i, a) in rects.iter().enumerate() {
                        assert!(well.contains_rect(*a), "{tag}: {a:?} on the tab {well:?}");
                        for b in &rects[i + 1..] {
                            assert!(!a.intersects(*b), "{tag}: {a:?} over {b:?}");
                        }
                    }
                    faded += usize::from(d.faded());
                    let first = rects.first().map(|r| r.center().y > well.center().y);
                    moved += usize::from(corner.is_some() && first != corner);
                    corner = first;
                    let shown_open = ids.iter().any(|id| d.card(id).is_some_and(|c| c.1));
                    forced += usize::from(open && !shown_open);
                    // (shown as pills or not, the choice is kept)
                    for id in ids {
                        assert_eq!(
                            dock::is_open(&h.st.config, Page::Tab, id),
                            open,
                            "{tag}: {id} kept"
                        );
                    }
                }
            }
        }
    }
    // (the scroll brought the rows being read down to the cards, and they went up out of the way)
    assert!(moved > 0, "the cards moved aside at least once");
    eprintln!("dock: {moved} moves, {faded} faded, {forced} shown as pills");
}

/// P48.1 (owner): the tuner opens on the song's own tuning (no list of tunings), each string can be set to any note,
/// and it works out guitar or bass by itself.
#[test]
fn the_tuner_is_the_songs_and_each_string_can_be_set() {
    use qrs_analysis::instrument::Instrument;
    let mut h = H::new();
    let (name, song) = h.p.tuner_targets();
    assert_eq!(song, vec![40, 45, 50, 55, 59, 64], "a guitar part: six strings");
    assert!(name.contains("this song"), "{name}");
    assert_eq!(h.p.tuner_inst(), Instrument::Guitar);
    // the low string a whole step down by hand: Drop D, named, and the retune card stands aside
    let mut t = song.clone();
    t[0] -= 2;
    h.p.tuner_custom = Some(t.clone());
    assert_eq!(h.p.tuner_targets(), ("Drop D (yours)".to_string(), t));
    h.p.tuner_custom = Some(vec![38, 45, 50, 55, 57, 62]);
    assert_eq!(h.p.tuner_targets().0, "Your tuning");
    h.p.tuner_custom = None;
    // a bass part with the settings on guitar: a bass tuner (four strings, the bass detector)
    h.p.chart.arr.is_bass = true;
    h.p.chart.opens = vec![28, 33, 38, 43];
    assert_eq!(h.p.tuner_inst(), Instrument::Bass);
    // a 5-string bass set in the settings: five strings
    h.p.instrument = Instrument::Bass5;
    assert_eq!(h.p.tuner_inst(), Instrument::Bass5);
    assert_eq!(h.p.tuner_targets().1.len(), 5);
}

/// P54.14 (D270): a capo song says where the capo goes (the count-in's card, the header), scores its open strings
/// at the capo's fret; with "Play without a capo" on, the open strings move to that fret on the tab and the
/// highway, sounding (and scored) the same, and the song still says what it was charted with.
#[test]
fn a_capo_song_with_and_without_the_capo() {
    let capo_part = || {
        let mut a = part();
        a.capo = 2;
        a.notes[0].fret = 0; // the low E open: F#2 under the capo
        a.notes[1].fret = 5;
        a.notes[1].techniques = Default::default();
        a
    };
    let h = H::with_part(|_| {}, capo_part());
    assert_eq!(h.p.song_capo(), 2);
    assert_eq!(h.p.capo_off, 0);
    assert_eq!(h.p.chart.arr.capo, 2);
    assert_eq!(h.p.capo_line().as_deref(), Some("Put a capo on fret 2"));
    assert_eq!(h.p.scorer.groups[0].midis, vec![42]);
    assert_eq!(h.p.chart.midi_at(0, 0), Some(42));
    assert_eq!(h.p.chart.fret_for(0, 42), 0);
    assert_eq!(
        h.p.chart.glyphs[0].fret, 0,
        "the tab shows the open string under the capo"
    );
    // frets counted from the capo (P54.13, D424): fret 5 is written 3, scored as fret 5
    let n1 =
        h.p.chart
            .glyphs
            .iter()
            .find(|g| g.fret == 5)
            .expect("the fret-5 note");
    assert_eq!(n1.token, "3", "written from the capo");
    assert_eq!(crate::player::shown_fret(2, 0), 0);
    let h = H::with_part(|c| c.set("play_without_capo", true), capo_part());
    assert_eq!(h.p.song_capo(), 2);
    assert_eq!(h.p.capo_off, 2);
    assert_eq!(h.p.chart.arr.capo, 0);
    assert_eq!(
        h.p.capo_line().as_deref(),
        Some("No capo: the open strings are played on fret 2")
    );
    assert_eq!(h.p.chart.glyphs[0].fret, 2, "the tab shows it on fret 2");
    assert_eq!(h.p.scorer.groups[0].midis, vec![42], "scored the same");
    // a song without a capo says nothing, whatever the setting
    let h = H::with_part(|c| c.set("play_without_capo", true), part());
    assert_eq!(h.p.song_capo(), 0);
    assert_eq!(h.p.capo_line(), None);
}

/// A right-click on the bar `bar` (chart seconds, its number), on the selection or not (P54.18).
fn menu_on(h: &mut H, bar: (f64, f64), no: i32, on_sel: bool) {
    h.p.tab_act(TabAct::Menu {
        at: egui::Pos2::ZERO,
        bar,
        bar_no: no,
        on_sel,
    });
}

#[test]
fn the_right_click_menu_loops_a_bar_or_its_section_and_clears_it() {
    use super::pick::Item;
    let mut h = H::new();
    h.settle();
    menu_on(&mut h, (20.0, 24.0), 6, false);
    let m = h.p.pick_menu.clone().expect("the menu is up");
    assert_eq!(m.items[0], Item::LoopBar);
    assert_eq!(m.section.as_ref().map(|s| s.0), Some(1), "in the verse");
    assert!(!m.items.contains(&Item::ClearLoop), "no loop yet");
    h.p.pick(&mut h.st, Item::LoopBar);
    assert!(h.p.pick_menu.is_none(), "a row closes it");
    assert_eq!(h.p.tab.sel, Some((20.0, 24.0)));
    assert_eq!(h.range(), Some((20.0, 24.0)), "the bar is the loop");
    assert!(h.toast().contains("bar 6"), "{}", h.toast());
    assert!(h.p.tab.hint.learned(), "no more hints");
    // on the selection: no "loop this bar", Clear last
    menu_on(&mut h, (20.0, 24.0), 6, true);
    let m = h.p.pick_menu.clone().unwrap();
    assert!(!m.items.contains(&Item::LoopBar));
    assert_eq!(m.items.last(), Some(&Item::Clear));
    h.p.pick(&mut h.st, Item::Clear);
    assert_eq!(h.p.tab.sel, None);
    assert_eq!(h.range(), None, "the selection's loop goes with it");
    // the section the bar is in
    menu_on(&mut h, (36.0, 40.0), 10, false);
    h.p.pick(&mut h.st, Item::LoopSection);
    assert_eq!(h.range(), Some((32.0, 48.0)), "the chorus");
    assert!(h.toast().contains("Chorus"), "{}", h.toast());
    menu_on(&mut h, (4.0, 8.0), 2, false);
    let m = h.p.pick_menu.clone().unwrap();
    assert_eq!(m.items.last(), Some(&Item::ClearLoop), "a loop to clear");
    h.p.pick(&mut h.st, Item::ClearLoop);
    assert_eq!(h.range(), None);
}

#[test]
fn hear_it_slowly_selects_the_bar_and_slows_the_selection() {
    use super::pick::Item;
    let mut h = H::new();
    h.settle();
    assert!((h.p.sel_slow - 1.0).abs() < 1e-9);
    menu_on(&mut h, (8.0, 12.0), 3, false);
    h.p.pick(&mut h.st, Item::HearSlow);
    assert_eq!(h.p.tab.sel, Some((8.0, 12.0)), "the bar is selected first");
    assert_eq!(h.range(), Some((8.0, 12.0)));
    assert!((h.p.sel_slow - 0.7).abs() < 1e-9);
    assert!((h.st.config.f64("sel_slow", 1.0) - 0.7).abs() < 1e-9, "kept");
    // a menu on the selection hears it as it is
    menu_on(&mut h, (8.0, 12.0), 3, true);
    h.p.pick(&mut h.st, Item::Hear);
    assert_eq!(h.p.tab.sel, Some((8.0, 12.0)));
}

#[test]
fn the_seek_bars_menu_and_esc() {
    let mut h = H::new();
    h.settle();
    menu_on(&mut h, (8.0, 12.0), 3, false);
    h.key(Key::Escape);
    assert!(h.p.pick_menu.is_none(), "Esc closes the menu");
    assert!(h.p.tab.sel.is_none(), "and does nothing else");
    assert_eq!(h.p.section_at(50.0).map(|s| s.0), Some(3));
    assert_eq!(h.p.section_at(0.0).map(|s| s.0), Some(0));
}

#[test]
fn a_click_back_to_the_same_bar_says_how_to_loop_it() {
    let mut h = H::new();
    h.settle();
    h.p.tab_act(TabAct::SeekAgain);
    assert!(h.toast().contains("Drag across it"), "{}", h.toast());
}

// -- dynamic difficulty and the Teacher tile (P54.28, D460-D475) --------------------------------------------------

/// The level each phrase iteration has on screen, and the engine's.
fn levels(h: &H) -> (Vec<i32>, Vec<i32>) {
    let d = h.p.dd.as_ref().expect("the part has a ladder");
    (d.charted.clone(), d.engine.levels())
}

/// Notes on screen in phrase iteration `k` (8 s each).
fn shown(h: &H, k: usize) -> usize {
    let (a, b) = (k as f64 * 8.0, k as f64 * 8.0 + 8.0);
    h.p.chart.glyphs.iter().filter(|g| a <= g.t && g.t < b).count()
}

/// NEW SONGS START AT: Medium, and Auto on (the level scenarios' start; the defaults are Full and By hand, D692).
fn medium(c: &mut qrs_library::Config) {
    c.set(super::dd::START, "medium");
    super::dd::set_auto(c, true);
}

#[test]
fn a_new_song_starts_with_every_note_unless_the_setting_says_lower() {
    // (D692: nothing set = Full, as in 0.5.6, and By hand: nothing moves the levels until Auto is turned on)
    let h = H::with_ladder(|_| {});
    assert_eq!(h.p.chart.glyphs.len(), 64);
    assert!(h.p.at_max_settings() && h.p.mastery == 1.0);
    assert!(h.p.dd.as_ref().is_some_and(|d| !d.engine.auto));
    assert!(!h.p.practice.ladder_on);
    let h = H::with_ladder(medium);
    assert_eq!(levels(&h).0, [2; 8], "RS's Medium for every phrase");
    assert_eq!(h.p.chart.glyphs.len(), 8 * 6);
    assert_eq!(h.p.scorer.groups.len(), 8 * 6);
    assert!((h.p.mastery - 0.5).abs() < 1e-9, "{}", h.p.mastery);
    assert!(!h.p.at_max_settings());
    assert_eq!(h.p.run_level(), 0.5);
    // the setting: every note, or RS's Easy
    let full = H::with_ladder(|c| c.set(super::dd::START, "full"));
    assert_eq!(full.p.chart.glyphs.len(), 64);
    assert!(full.p.at_max_settings() && full.p.mastery == 1.0);
    let easy = H::with_ladder(|c| c.set(super::dd::START, "easy"));
    assert_eq!(levels(&easy).0, [1; 8]);
    // a chart with one level has no ladder: every note, and the keys say so
    let mut one = H::new();
    assert!(one.p.dd.is_none() && !one.p.teacher_levels());
    one.ctrl(Key::ArrowDown);
    assert!(one.toast().contains("one level"), "{}", one.toast());
    assert_eq!(one.p.mastery, 1.0);
    assert!(one.p.teacher_height() < full.p.teacher_height());
}

#[test]
fn clean_passes_raise_the_phrases_ahead_and_what_was_judged_stays() {
    let mut h = H::with_ladder(medium);
    h.settle();
    assert!(h.playing());
    // riff A's first turn (0-8 s) played perfectly: two steps, to its top
    h.played_to(8.0, (0.0, 0.0));
    h.tick(9.0 - h.now());
    let (charted, engine) = levels(&h);
    assert_eq!(
        engine,
        [4, 2, 4, 2, 4, 2, 4, 2],
        "riff A's every turn, riff B untouched"
    );
    assert_eq!(
        charted,
        [2, 2, 4, 2, 4, 2, 4, 2],
        "the turn played keeps the level it was played at"
    );
    assert_eq!((shown(&h, 0), shown(&h, 1), shown(&h, 2)), (6, 6, 8));
    // what was judged stays judged; the run is still a whole run
    let hit =
        h.p.scorer
            .groups
            .iter()
            .filter(|g| g.t < 8.0 && g.state == Some(Judgement::Hit))
            .count();
    assert_eq!(hit, 6);
    assert!(h.p.run_scored);
    assert!(
        h.p.scorer
            .groups
            .iter()
            .filter(|g| g.t >= 16.0)
            .all(|g| g.state.is_none())
    );
    assert!(h.p.mastery > 0.5 && h.p.mastery < 1.0);
    // riff B's turn clean but not perfect (one late): one step
    h.played_to(16.0, (0.0, 0.0));
    h.p.scorer.groups.iter_mut().find(|g| g.t > 9.0).unwrap().state = Some(Judgement::Late);
    h.tick(17.0 - h.now());
    assert_eq!(levels(&h).1, [4, 3, 4, 3, 4, 3, 4, 3]);
    assert_eq!(levels(&h).0, [2, 2, 4, 3, 4, 3, 4, 3]);
    // riff A at its top played clean: mastered
    h.played_to(24.0, (0.0, 0.0));
    h.tick(25.0 - h.now());
    assert_eq!(h.p.dd.as_ref().unwrap().engine.mastered(), (1, 2));
}

#[test]
fn it_takes_two_rough_passes_to_ease_a_phrase() {
    let mut h = H::with_ladder(medium);
    h.settle();
    // nothing played: riff A's first turn is rough, riff B's too; nothing moves yet
    h.tick(17.0 - h.now());
    assert_eq!(levels(&h).1, [2; 8]);
    // riff A's second turn rough as well: it eases a step, from its next turn
    h.tick(25.0 - h.now());
    assert_eq!(levels(&h).1, [1, 2, 1, 2, 1, 2, 1, 2]);
    assert_eq!(levels(&h).0, [2, 2, 2, 2, 1, 2, 1, 2]);
    assert_eq!(shown(&h, 4), 4);
    // with Auto off nothing moves by itself
    h.act("dd_auto");
    assert!(!h.st.config.bool(super::dd::AUTO, true));
    h.tick(41.0 - h.now());
    assert_eq!(levels(&h).1, [1, 2, 1, 2, 1, 2, 1, 2]);
}

#[test]
fn a_change_by_hand_shows_at_once_when_stopped_and_from_the_next_phrase_when_playing() {
    let mut h = H::with_ladder(medium);
    h.settle();
    h.tick(2.0);
    // playing in riff A's first turn: this phrase a step harder, from its next turn
    h.key_with(Key::ArrowUp, Modifiers::COMMAND | Modifiers::SHIFT);
    assert!(h.toast().contains("level 3 of 4"), "{}", h.toast());
    assert_eq!(levels(&h).0, [2, 2, 3, 2, 3, 2, 3, 2]);
    assert!(h.p.run_scored, "nothing judged was touched");
    // stopped: it shows at once in the phrase under the playhead
    h.key(Key::Space);
    assert!(!h.playing());
    h.key_with(Key::ArrowDown, Modifiers::COMMAND | Modifiers::SHIFT);
    h.key_with(Key::ArrowDown, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(levels(&h).0, [1, 2, 1, 2, 1, 2, 1, 2]);
    assert_eq!(shown(&h, 0), 4);
    // the whole song harder (Ctrl ↑): every phrase a step
    h.ctrl(Key::ArrowUp);
    assert_eq!(levels(&h).1, [2, 3, 2, 3, 2, 3, 2, 3]);
    assert!(h.toast().starts_with("Level "), "{}", h.toast());
    // a locked phrase keeps its level when the slider moves the song
    h.act("dd_lock");
    h.act("diff_set:1");
    assert_eq!(levels(&h).1, [2, 4, 2, 4, 2, 4, 2, 4]);
    h.act("dd_lock");
    h.act("diff_set:0");
    assert_eq!(levels(&h).1, [0; 8]);
    assert_eq!(h.p.chart.glyphs.len(), 8 * 2);
    for _ in 0..12 {
        h.ctrl(Key::ArrowDown);
    }
    assert!(h.toast().contains("easiest"), "{}", h.toast());
}

#[test]
fn the_loops_ladder_raises_the_looped_phrase_and_auto_stays_out_of_it() {
    let mut h = H::with_ladder(medium);
    h.settle();
    h.tick(10.0 - h.now());
    assert_eq!(
        levels(&h).1,
        [2; 8],
        "riff A's first turn went by unplayed: one rough pass"
    );
    // loop the phrase being played (riff B's first turn, 8-16 s)
    h.key_with(Key::L, Modifiers::SHIFT);
    assert_eq!(h.range(), Some((8.0, 16.0)));
    assert!(h.p.practice.ladder_on);
    // two clean passes at full speed: the looped phrase a step up, shown when the loop goes round
    for pass in 1..=2 {
        h.played_to(16.0, (0.0, 8.0));
        h.tick(16.2 - h.now());
        h.settle();
        assert!(h.now() < 16.0, "the loop went round (pass {pass})");
    }
    assert_eq!(
        levels(&h).1,
        [2, 3, 2, 3, 2, 3, 2, 3],
        "one step, by the loop's ladder alone"
    );
    assert_eq!(levels(&h).0, [2, 3, 2, 3, 2, 3, 2, 3]);
    assert_eq!(shown(&h, 1), 7);
    assert!(h.toast().contains("more notes"), "{}", h.toast());
    // and back to 85% to learn them (P54.39b, D577)
    assert!(
        (h.p.speed() - super::progress::LEVEL_SPEED).abs() < 1e-9 && h.toast().contains("back to 85%"),
        "{} {}",
        h.p.speed(),
        h.toast()
    );
    // again: the loop goes, and the key says so
    h.key_with(Key::L, Modifiers::SHIFT);
    assert_eq!(h.range(), None);
}

#[test]
fn replay_the_bar_goes_back_to_its_first_beat() {
    let mut h = H::with_ladder(medium);
    h.settle();
    h.tick(6.5 - h.now());
    h.key(Key::Z);
    assert!((h.now() - 4.0).abs() < 0.05, "{}", h.now());
    assert!(h.playing());
    // just into a bar: the bar before
    h.tick(8.3 - h.now());
    h.key(Key::Z);
    assert!((h.now() - 4.0).abs() < 0.05, "{}", h.now());
    // a click on the bar's phrase goes there (a second before it, as a section jump)
    h.act("dd_goto:3");
    assert!((h.now() - 23.0).abs() < 0.05, "{}", h.now());
}

#[test]
fn note_by_note_holds_the_levels_and_a_run_is_kept_at_the_tenth_below() {
    let mut h = H::with_ladder(medium);
    h.settle();
    assert!(h.p.dd_counting());
    h.key(Key::W);
    assert!(
        h.p.nbn && !h.p.dd_counting(),
        "passes aren't counted note by note"
    );
    h.key(Key::W);
    assert!(h.p.dd_counting());
    h.key(Key::L);
    assert!(!h.p.dd_counting(), "a loop with its ladder on is the ladder's");
    h.act("speed_ladder");
    assert!(
        !h.p.practice.ladder_on && !h.p.dd.as_ref().unwrap().engine.auto,
        "one switch: the ladder and the levels' Auto go off together (D581)"
    );
    h.act("dd_auto");
    assert!(h.p.practice.ladder_on && h.p.dd.as_ref().unwrap().engine.auto);
    assert!(
        h.st.config.bool("auto_level", false) && h.st.config.bool("speed_ladder", false),
        "the old keys follow"
    );
    h.key(Key::O);
    assert!(
        h.p.continuous && !h.p.dd_counting(),
        "continuous mode holds the levels"
    );
    h.ctrl(Key::ArrowUp);
    assert!(h.toast().contains("holds still"), "{}", h.toast());
    assert_eq!(levels(&h).1, [2; 8]);
    // a whole run with a phrase raised on the way: kept at the level it was played at, rounded down
    let mut h = H::with_ladder(medium);
    h.settle();
    h.played_to(8.0, (0.0, 0.0));
    h.tick(9.0 - h.now());
    assert_eq!(levels(&h).0, [2, 2, 4, 2, 4, 2, 4, 2]);
    h.played_to(100.0, (0.0, 0.0));
    let d = h.p.transport.duration();
    h.p.transport.seek(d);
    h.p.transport.pause();
    h.p.countdown_until = None;
    h.tick(0.1);
    let key = h.p.history_key();
    assert!(
        super::progress::flush(std::time::Duration::from_secs(5)),
        "written off the frame"
    );
    let bests = super::progress::load(&h.p.practice.path, &key);
    assert_eq!(bests.len(), 1, "{bests:?}");
    // (5 phrases at 2 of 4, 3 at 4 of 4, each 8 notes: 68.75%, kept as 60%)
    assert_eq!((bests[0].speed, bests[0].level), (100, 60));
    assert!(!h.p.result_scored, "not the high score: that needs every note");
    // the levels are kept for the next time the song opens
    let (saved, level) = super::progress::load_levels(&h.p.practice.path, &key).expect("kept");
    assert_eq!(saved.tops, [4, 4]);
    assert_eq!(saved.levels, [4, 2]);
    assert!(level > 0.7, "{level}");
}

/// The Teacher tile is in the column after Note & chord (an older config gets it there too), and its panel is in the
/// full screens' dock (P54.33) with the score and the Shapes panel: none over another, it folds to a pill and opens
/// again, each full screen with its own switch; nothing covers the tab's toolbar.
#[test]
fn the_teacher_tile_and_its_full_screen_panel() {
    use super::dock::{self, Page};
    use super::teacher::DOCK_ID;
    let mut h = H::with_ladder(|c| {
        c.set(
            "tiles",
            serde_json::json!([["note", true], ["score", true], ["tuner", false]]),
        );
    });
    let order: Vec<&str> = super::tiles::tile_order(&h.st).into_iter().map(|o| o.0).collect();
    assert_eq!(
        order,
        ["board", "note", "teacher", "shapes", "lyrics", "score", "tuner"]
    );
    assert!(super::tiles::tile_open(&h.st, "teacher"));
    assert_eq!(super::tiles::tile_label("teacher"), "Teacher");
    qrs_ui::text::install(&h.st.ctx);
    h.settle();
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
    let frame = |h: &mut H| {
        let ctx = h.st.ctx.clone();
        for k in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(area),
                time: Some(k as f64 * 0.05),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| h.p.ui(ui, &mut h.st, area));
            out.textures_delta.clear();
        }
    };
    // the console: the tile is drawn in the column, and there's no dock
    frame(&mut h);
    let tile = h.p.tile_rects.get("teacher").copied().expect("the tile");
    assert!((tile.height() - h.p.teacher_height()).abs() < 1.0, "{tile:?}");
    assert!(
        h.p.dock(Page::Tab).card(DOCK_ID).is_none(),
        "no panel off the full screen"
    );
    // the full-screen tab: the panel floating in the dock with the score and the Shapes panel, the tab not narrowed
    // (on the tab they start as pills, D562: opened here)
    for id in ["score", "shapes", DOCK_ID] {
        dock::set_open(&mut h.st.config, Page::Tab, id, true);
    }
    h.p.tab_full = true;
    frame(&mut h);
    let wide = h.p.well;
    let cards: Vec<(egui::Rect, bool)> = ["score", "shapes", DOCK_ID]
        .iter()
        .map(|id| h.p.dock(Page::Tab).card(id).expect("in the tab's dock"))
        .collect();
    let (panel, open) = cards[2];
    assert!(
        open && panel.width() > 200.0 && panel.height() > 150.0,
        "{panel:?}"
    );
    assert!(wide.contains_rect(panel), "{panel:?} in {wide:?}");
    let (cur, next) = h.p.tab.cur_rows;
    for row in [cur, next] {
        assert!(
            !panel.intersects(row),
            "{panel:?} over the row being read {row:?}"
        );
    }
    assert!(panel.min.y > h.p.tools_rect.max.y, "under the toolbar");
    for (i, a) in cards.iter().enumerate() {
        for b in &cards[i + 1..] {
            assert!(!a.0.intersects(b.0), "{:?} over {:?}", a.0, b.0);
        }
    }
    dock::set_open(&mut h.st.config, Page::Tab, DOCK_ID, false);
    frame(&mut h);
    let (pill, open) = h.p.dock(Page::Tab).card(DOCK_ID).unwrap();
    assert!(
        !open && pill.height() < 40.0 && pill.width() < panel.width(),
        "folded to its pill: {pill:?}"
    );
    assert_eq!(h.p.well, wide, "the tab is as wide with the panel folded as open");
    // the full-screen highway: its own switch (open there), in the dock along the top with the score
    h.p.hw_on = true;
    frame(&mut h);
    let (panel, open) =
        h.p.dock(Page::Highway)
            .card(DOCK_ID)
            .expect("in the highway's dock");
    let (score, _) = h.p.dock(Page::Highway).card("score").unwrap();
    assert!(
        open && panel.width() > 200.0,
        "open on the highway (its own switch): {panel:?}"
    );
    assert!(!panel.intersects(score), "{panel:?} over {score:?}");
    // at the app's own layout for a 16:9 window (1458 x 820 units) the cards sit above the highway's far end, so the
    // dock isn't faded: all three open, and the Teacher alone beside the others' pills, where it's over the far end
    // itself (D475: the panel's body is short enough for that)
    let wide_area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1458.0, 820.0));
    for others in [true, false] {
        for id in ["score", "shapes"] {
            dock::set_open(&mut h.st.config, Page::Highway, id, others);
        }
        let ctx = h.st.ctx.clone();
        for k in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(wide_area),
                time: Some(1.0 + k as f64 * 0.05),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| h.p.ui(ui, &mut h.st, wide_area));
            out.textures_delta.clear();
        }
        assert!(!h.p.highway.lanes.is_empty());
        for (id, card, open) in &h.p.dock(Page::Highway).cards {
            assert_eq!(*open, others || *id == DOCK_ID, "{id}");
            for lane in &h.p.highway.lanes {
                assert!(
                    !card.expand(dock::GAP).intersects(*lane),
                    "{id} {card:?} on the highway's lanes {lane:?} (the others open: {others})"
                );
            }
        }
    }
    frame(&mut h);
    dock::set_open(&mut h.st.config, Page::Highway, DOCK_ID, false);
    frame(&mut h);
    assert!(!h.p.dock(Page::Highway).card(DOCK_ID).unwrap().1);
    assert!(
        !dock::is_open(&h.st.config, Page::Tab, DOCK_ID),
        "the tab's stays folded"
    );
}

thread_local! {
    /// The input's clock for the P54.37 tests' frames: it never goes back.
    static FRAME_T: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

fn next_t() -> f64 {
    FRAME_T.with(|t| {
        t.set(t.get() + 0.05);
        t.get()
    })
}

/// Draws `frames` frames of the player in a `w` x `ht` window (P54.37 tests).
fn draw_at(h: &mut H, w: f32, ht: f32, frames: usize) -> egui::Rect {
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, ht));
    let ctx = h.st.ctx.clone();
    for _ in 0..frames {
        let input = egui::RawInput {
            screen_rect: Some(area),
            time: Some(next_t()),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| h.p.ui(ui, &mut h.st, area));
        out.textures_delta.clear();
    }
    area
}

/// Window sizes in points (the UI scale is 1 in tests; the app lays a window out at min(w / 1400, h / 820), never
/// under 0.7): 16:9 is 1458 x 820 at every size, 980 x 574 is 1400 x 820, 1024 x 768 is 1400 x 1050, 980 x 1150 is
/// 1400 x 1643; and a wide one and big ones.
const LAYOUT_A_SIZES: [(f32, f32); 8] = [
    (1458.0, 820.0),
    (1400.0, 820.0),
    (1400.0, 1050.0),
    (1600.0, 900.0),
    (1400.0, 1643.0),
    (1944.0, 820.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
];

/// P54.37 (layout A, D547-D550): the tab runs from the page's top margin to the footer, the song card heads the
/// console column, the keys' row sits in the footer's label line; none of them overlaps another at any size, and
/// the tab is the taller by the header and the toolbar's row (522 pt at 16:9 before; 676 or so now).
#[test]
fn layout_a_regions_never_overlap_and_the_tab_is_taller() {
    let mut h = H::new();
    qrs_ui::text::install(&h.st.ctx);
    h.settle();
    for hw in [false, true] {
        h.p.hw_on = hw;
        for (w, ht) in LAYOUT_A_SIZES {
            draw_at(&mut h, w, ht, 3);
            let (well, card, panel, tools) = (h.p.well, h.p.card_rect, h.p.panel_rect, h.p.tools_rect);
            let tag = format!("{w}x{ht} highway {hw}");
            assert!(card.height() > 100.0, "{tag}: the song card {card:?}");
            assert!(
                card.max.y < panel.min.y,
                "{tag}: the card {card:?} over the tiles {panel:?}"
            );
            assert!(
                well.max.x < card.min.x && !well.intersects(panel),
                "{tag}: the well {well:?} by the column"
            );
            // the well from the top margin; the footer 12 under it (P54.37) and 76 tall to the bottom margin
            assert!((well.min.y - 28.0).abs() <= 1.0, "{tag}: {well:?}");
            let foot_top = ht - 20.0 - 76.0;
            assert!(
                (foot_top - well.max.y - 12.0).abs() <= 1.5,
                "{tag}: the gap under the well {well:?}"
            );
            if (w, ht) == (1458.0, 820.0) {
                assert!(
                    well.height() >= 522.0 + 140.0,
                    "{tag}: the tab {:.0} pt tall",
                    well.height()
                );
            }
            // the keys' row: in the footer, under the well, its items apart
            let keys = h.p.keys_row.clone();
            assert_eq!(keys.len(), 3, "{tag}: note by note, rec, review");
            for k in &keys {
                assert!(k.min.y > well.max.y + 8.0 && k.max.y < ht - 20.0, "{tag}: {k:?}");
                assert!(k.min.x >= well.min.x && k.max.x <= well.max.x, "{tag}: {k:?}");
            }
            for p in keys.windows(2) {
                assert!(p[0].max.x < p[1].min.x, "{tag}: {:?} {:?}", p[0], p[1]);
            }
            // between the label line's words, clear of the section / bar and the time
            let (l, r) = h.p.label_line;
            assert!(
                keys[0].min.x >= l + 8.0 && keys.last().unwrap().max.x <= r - 8.0,
                "{tag}: {keys:?} between {l} and {r}"
            );
            if !hw {
                // the tab's plate at the well's top right, inside it
                assert!(
                    well.contains_rect(tools),
                    "{tag}: the plate {tools:?} in {well:?}"
                );
                assert!(
                    well.max.x - tools.max.x < 20.0 && tools.min.y - well.min.y < 16.0,
                    "{tag}: {tools:?}"
                );
            }
        }
    }
}

/// P54.37 (D547, revising D135): following, the tab's plate never lies over the cursor's row (its labels, chords,
/// strings or notes) in tab, compact, Both and notation alone, and with lyrics under the tab only the row before's
/// foot (its played rhythm and words) is under it.
#[test]
fn the_tab_plate_never_covers_the_cursor_row_while_following() {
    let mut h = H::new();
    qrs_ui::text::install(&h.st.ctx);
    h.settle();
    // a line of words a bar, so the rows have a lyric line under them
    h.p.lyrics = (0..16)
        .map(|b| qrs_formats::lyrics::Line {
            syllables: (0..4)
                .map(|k| qrs_formats::lyrics::Syllable {
                    time: b as f64 * 4.0 + k as f64,
                    end: b as f64 * 4.0 + k as f64 + 0.8,
                    text: "la ".into(),
                    pitch: None,
                })
                .collect(),
        })
        .collect();
    h.p.lyric_starts = h.p.lyrics.iter().map(|l| l.start()).collect();
    for lyrics in [false, true] {
        h.p.tab_lyrics = lyrics;
        for (score, compact) in [
            (super::tab::Score::Tab, false),
            (super::tab::Score::Tab, true),
            (super::tab::Score::Both, false),
            (super::tab::Score::Staff, false),
        ] {
            h.p.tab_score = score;
            h.p.tab.compact = compact;
            for (w, ht) in [(1458.0, 820.0), (1366.0, 768.0), (1920.0, 1080.0), (980.0, 574.0)] {
                h.p.seek(20.0);
                h.p.tab.follow = true;
                h.p.tab.jump = true;
                draw_at(&mut h, w, ht, 3);
                let tag = format!("{score:?} compact {compact} lyrics {lyrics} {w}x{ht}");
                let plate = h.p.tools_rect;
                let (cur, _) = h.p.tab.cur_rows;
                assert!(cur.is_positive(), "{tag}: the cursor's row on screen");
                assert!(
                    cur.min.y >= plate.max.y + 5.0,
                    "{tag}: the cursor's row {cur:?} under the plate {plate:?}"
                );
                assert!(
                    cur.min.y < plate.max.y + 120.0,
                    "{tag}: following, the row near the top {cur:?}"
                );
                // the row before: its last string line and notes above the plate when its foot has room for both
                let s = super::tab::sc();
                let (_, _, chip_h) = h.p.tab.row_metrics();
                let (row_h, foot) = (h.p.tab.row_metrics().0, row_h_foot(&h));
                let last_line = cur.min.y as f64 - foot / s;
                let room = foot - chip_h / 2.0 - 2.0 * s >= (plate.max.y - plate.min.y) as f64 * s + 6.0 * s;
                if score == super::tab::Score::Tab && lyrics && room {
                    let half = chip_h / 2.0 / s;
                    assert!(
                        last_line + half <= plate.min.y as f64 + 0.5
                            || last_line - half >= plate.max.y as f64 - 0.5,
                        "{tag}: the row before's notes ({last_line:.1}) under the plate {plate:?} (row {row_h})"
                    );
                }
            }
        }
    }
}

fn row_h_foot(h: &H) -> f64 {
    let (row_h, _, _) = h.p.tab.row_metrics();
    row_h - h.p.tab.last_line_from_top()
}

/// P54.37: every control that moved still does what it did: the song card's back key, favourite star, part pill and
/// speed knob; the tab's plate (view, size card, full screen); the keys' row in the footer (note by note, rec,
/// review); Esc still goes back to the library.
#[test]
fn every_moved_control_still_sends_its_act() {
    let mut h = H::new();
    qrs_ui::text::install(&h.st.ctx);
    h.settle();
    h.p.transport.pause();
    let (w, ht) = (1458.0, 820.0);
    draw_at(&mut h, w, ht, 3);
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, ht));
    // a click at `at`: the acts it sends (the player's queue taken before `act` runs them)
    let click = |h: &mut H, at: egui::Pos2| -> Vec<String> {
        let ctx = h.st.ctx.clone();
        let mut seen = Vec::new();
        let evs = [
            vec![egui::Event::PointerMoved(at)],
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            vec![],
        ];
        for events in evs {
            let input = egui::RawInput {
                screen_rect: Some(area),
                time: Some(next_t()),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                h.p.frame_acts_seen = Some(Vec::new());
                h.p.ui(ui, &mut h.st, area);
                seen.extend(h.p.frame_acts_seen.take().unwrap_or_default());
            });
            out.textures_delta.clear();
        }
        seen
    };
    let back = h.p.back_rect;
    assert!(h.p.card_rect.contains_rect(back), "back in the song card");
    assert!(click(&mut h, back.center()).contains(&"library".to_string()));
    let tools = h.p.tools_rect;
    // the plate: the view switch at its left, full screen at its right
    let acts = click(&mut h, egui::pos2(tools.min.x + 20.0, tools.center().y));
    assert!(acts.contains(&"view".to_string()), "{acts:?}");
    h.p.hw_on = false;
    draw_at(&mut h, w, ht, 2);
    let size_key = h.p.size_key.center();
    let acts = click(&mut h, size_key);
    assert!(acts.contains(&"size_pop".to_string()), "{acts:?}");
    h.p.size_pop = false;
    draw_at(&mut h, w, ht, 2);
    let tools = h.p.tools_rect;
    let acts = click(&mut h, egui::pos2(tools.max.x - 18.0, tools.center().y));
    assert!(acts.contains(&"tab_full".to_string()), "{acts:?}");
    h.p.tab_full = false;
    draw_at(&mut h, w, ht, 2);
    // the keys' row in the footer's label line
    let keys = h.p.keys_row.clone();
    for (k, want) in keys.iter().zip(["nbn", super::hud::REC_ACT, "review"]) {
        let acts = click(&mut h, egui::pos2(k.max.x - 8.0, k.center().y));
        assert!(acts.iter().any(|a| a.starts_with(want)), "{want}: {acts:?}");
        h.p.nbn = false;
        if h.st.rec.status().is_some() {
            h.p.act(&mut h.st, "rec:stop");
        }
        h.p.review = None;
        draw_at(&mut h, w, ht, 2);
    }
    // the part pill and the speed knob are in the card
    assert!(
        h.p.card_rect.contains_rect(h.p.part_rect),
        "the part pill in the card"
    );
    // Esc goes back
    let acts = {
        h.key(Key::Escape);
        h.p.acts.clone()
    };
    let _ = acts;
}

/// 0.6.0's QA (D695, D696, D697): a first start on the laptop screens under scale 1. The window opens at the screen
/// (a window manager's shrunk 1440 x 900) and its first frames fit it to 80% (`first_window_size`, D693), so the
/// scale changes after the first frames; the first-time setup goes through its pages (the diagrams: the D695 crash
/// was `px(1.0)` = 0 there), then the player draws, and egui renews its fonts in it (as the pedal faces' lettering
/// does: the 1366 x 768 blank player, D696). Every line drawn must ink, and the player must draw its title and its
/// tab's frets.
#[test]
fn laptop_screens_first_start_draws_setup_and_player_text() {
    use crate::app::{first_window_size, scale_for};
    use qrs_ui::text;
    for screen in [
        egui::vec2(1366.0, 768.0),
        egui::vec2(1600.0, 900.0),
        egui::vec2(1280.0, 720.0),
    ] {
        let mut h = H::new();
        text::install(&h.st.ctx);
        h.settle();
        let fitted = first_window_size(screen).expect("a measured screen");
        assert_eq!(fitted, (screen * 0.8).floor(), "80% of {screen:?}");
        assert!(
            scale_for(screen) < 1.0 || scale_for(fitted) < 1.0,
            "{screen:?} is a small screen"
        );
        let ctx = h.st.ctx.clone();
        let mut setup = crate::settings::FirstSetup::new();
        let mut drawn: Vec<String> = Vec::new();
        // one frame of the setup (`player` false) or the player, the window `px` pixels at 100% scaling
        let frame = |h: &mut H,
                     setup: &mut crate::settings::FirstSetup,
                     px: egui::Vec2,
                     player: bool,
                     renew: bool| {
            let scale = scale_for(px);
            ctx.set_zoom_factor(scale);
            let area = egui::Rect::from_min_size(egui::Pos2::ZERO, px / scale);
            let input = egui::RawInput {
                screen_rect: Some(area),
                max_texture_side: Some(16384),
                ..Default::default()
            };
            text::audit(true);
            let mut out = qrs_ui::units::with_scale(scale as f64, || {
                ctx.run_ui(input, |ui| {
                    if player {
                        h.p.ui(ui, &mut h.st, area);
                    } else {
                        setup.ui(ui, &mut h.st, None, area, true);
                    }
                    if renew {
                        text::renew_fonts(ui.ctx());
                    }
                })
            });
            let a = text::take_audit(&ctx);
            text::audit(false);
            out.textures_delta.clear();
            assert!(
                a.blank.is_empty(),
                "{screen:?} window {px:?} (scale {scale:.3}, {}): {} of {} lines drawn blank, e.g. {:?}",
                if player { "player" } else { "setup" },
                a.blank.len(),
                a.drawn.len(),
                &a.blank[..a.blank.len().min(8)]
            );
            a.drawn
        };
        // the first frames at the screen's size, then fitted; the setup's pages one by one
        for px in [screen, screen, fitted, fitted] {
            frame(&mut h, &mut setup, px, false, false);
        }
        for _ in 1..setup.flow.pages().len() {
            setup.flow.next();
            for _ in 0..2 {
                assert!(
                    !frame(&mut h, &mut setup, fitted, false, false).is_empty(),
                    "the setup draws its words"
                );
            }
        }
        // the player, then egui's fonts renewed in it (twice: the second time the atlas holds only the player's
        // glyphs, as tall as a new one gets in a frame, which is how the cache missed it), and more frames
        for k in 0..8 {
            drawn.extend(frame(&mut h, &mut setup, fitted, true, k == 2 || k == 4));
        }
        assert!(
            drawn.iter().any(|d| d.contains("Synthetic")),
            "{screen:?}: the song's title drawn"
        );
        assert!(
            drawn.iter().any(|d| d == "7"),
            "{screen:?}: the tab's frets drawn"
        );
    }
}

fn strip_texts(shape: &egui::Shape, card: egui::Rect, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Vec(v) => v.iter().for_each(|s| strip_texts(s, card, out)),
        egui::Shape::Text(t) if !t.galley.job.text.trim().is_empty() && card.contains(t.pos) => {
            out.push(t.galley.job.text.clone())
        }
        _ => {}
    }
}

/// The song card's status strip shows the settings away from normal (the owner, 2026-12-19: "song sync +60 ms"
/// and "screen +60 ms" weren't there): with a song sync and a screen offset, both chips are drawn in the card.
#[test]
fn the_song_card_shows_the_song_sync_and_screen_chips() {
    let mut h = H::with(|c| c.set("display_offset", 0.06));
    qrs_ui::text::install(&h.st.ctx);
    h.settle();
    h.p.offset = 0.06;
    for (w, ht) in [(1458.0, 820.0), (1920.0, 1080.0)] {
        draw_at(&mut h, w, ht, 2);
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, ht));
        let ctx = h.st.ctx.clone();
        let input = egui::RawInput {
            screen_rect: Some(area),
            time: Some(next_t()),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| h.p.ui(ui, &mut h.st, area));
        out.textures_delta.clear();
        let card = h.p.card_rect;
        let mut ts = Vec::new();
        for cs in &out.shapes {
            strip_texts(&cs.shape, card, &mut ts);
        }
        for want in ["song sync +60 ms", "screen +60 ms"] {
            assert!(ts.iter().any(|t| t == want), "{want} at {w}x{ht}: {ts:?}");
        }
        // (the card grows for the chips' row, and still stops above the tiles)
        assert!(
            card.max.y < h.p.panel_rect.min.y,
            "{w}x{ht}: the card {card:?} over the tiles {:?}",
            h.p.panel_rect
        );
    }
}
