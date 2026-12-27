//! Your sounds on the Rig tile (P23.3, owner request; P56.4, D721): the header's drop-down (or Shift T) lists them in
//! place of the block's face, searched by typing. The sounds are the amp room's (userdata.json `room_rigs`, D47);
//! a click (or Enter) puts one on what the tile shows and closes the list:
//! - a song's tone: the sound is that tone's from now on, in this song (`soundlinks`);
//! - your own board (YOURS): it's your board, the way the room loads it, so the room opens on it too.
//!
//! With another tone than the rig on, the list is two rows: the song's own tone and the tone on (`two_tones`, D1112).
//! THIS SONG puts RS's own tone back; READY-MADE are the amp room's first rigs (a search: all of them); the foot puts the sound on the whole song and
//! opens the amp room. Every pick can be taken back while the song is open (`steps`). The board reaches the engine as
//! any whole new board does (its 30 ms crossfade). New code.

use super::savechip::Plays;
use super::*;
use crate::ampbutton::rgb;
use crate::room::rigs::{self, COLOURS, Rig, RoomState};
use crate::soundlinks::{self, ANY_TONE};
use qrs_library::Config;
use qrs_ui::icons;
use qrs_ui::tip::Tip;
use serde_json::Value;

use crate::textfield::{Edit, Field};

/// How many of the ready-made rigs the list shows by themselves: clean to heavy, the rest by a word.
const FIRST: usize = 5;

/// The ready-made rigs on the tile's own keys.
pub(super) const STARTERS: [&str; 4] = ["Clean", "Crunch", "Lead", "Metal"];

/// The list while it's open.
#[derive(Default)]
pub struct SoundPick {
    pub query: String,
    field: Field,
    /// The row picked with the arrows (None: the one on now).
    pub sel: Option<usize>,
    scroll: f32,
    /// Bring the picked row into view.
    seek: bool,
    /// Your sounds, read again when the user data changes, and what each needs that isn't here.
    rigs: Vec<Rig>,
    needs: Vec<Option<String>>,
    ver: Option<u64>,
    list: Option<Rect>,
}

/// A pick that can be taken back.
#[derive(Clone, Debug)]
pub struct Step {
    what: What,
    /// What it goes back to, as words.
    pub label: String,
    at: Instant,
    /// What was shown when it was picked (`source_key`).
    key: String,
}

#[derive(Clone, Debug)]
pub(super) enum What {
    /// Tones of the song, as they were.
    Tones {
        was: Vec<(usize, pb::Was)>,
        pick: Option<Pick>,
        follow: bool,
    },
    /// The song's one sound, put on (it had none): taken off again.
    Whole { pick: Option<Pick> },
    /// The song's one sound, taken off: put back.
    NoWhole {
        rig: Box<SongRig>,
        was: pb::Was,
        pick: Option<Pick>,
    },
    /// Your board and the amp room's state, as they were.
    Mine {
        pick: Option<Pick>,
        title: Option<String>,
        mine: Option<Value>,
        room: Option<Value>,
        preset: Option<usize>,
    },
}

/// A row of the list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    /// A heading (not a pick).
    Head(&'static str),
    /// The last pick, taken back.
    Undo,
    /// The song's own tone (on your board: the song's tones again).
    Own,
    /// The tone outside songs, when it isn't the rig (D1112).
    Outside,
    /// A sound (its index in the saved list).
    Sound(usize),
    /// A ready-made rig (its index in `rigs::starters`).
    Starter(usize),
}

impl Row {
    fn picks(&self) -> bool {
        !matches!(self, Row::Head(_))
    }
}

/// The rows: the last pick taken back, THIS SONG (with the tone outside songs under it, when it's another than the rig:
/// `outside`), YOUR SOUNDS (see `rigs::listed`), READY-MADE. A search looks through the sounds and starters only.
pub fn rows(undo: bool, song: bool, outside: bool, list: &[Rig], query: &str) -> Vec<Row> {
    let q = query.trim().to_lowercase();
    let mut out = Vec::new();
    if q.is_empty() {
        if undo {
            out.push(Row::Undo);
        }
        if song {
            out.push(Row::Head("THIS SONG"));
            out.push(Row::Own);
            if outside {
                out.push(Row::Outside);
            }
        }
    }
    let mine: Vec<Row> = rigs::listed(list, query).into_iter().map(Row::Sound).collect();
    if q.is_empty() || !mine.is_empty() {
        out.push(Row::Head("YOUR SOUNDS"));
    }
    out.extend(mine);
    // (the clean-to-heavy five; a word finds any of them, as in the amp room: "edge" found nothing here, P63.11)
    let of = rigs::starters();
    let starters: Vec<Row> = (0..of.len())
        .filter(|&i| match q.is_empty() {
            true => i < FIRST,
            false => {
                let n = of[i].0;
                n.to_lowercase().contains(&q) || crate::room::ready::also(n).contains(&q)
            }
        })
        .map(Row::Starter)
        .collect();
    if !starters.is_empty() {
        out.push(Row::Head("READY-MADE"));
        out.extend(starters);
    }
    out
}

/// The next row that can be picked from `at`, down or up (it stays when there's none).
pub fn step_row(rows: &[Row], at: usize, down: bool) -> usize {
    let mut i = at;
    loop {
        let next = if down { i + 1 } else { i.wrapping_sub(1) };
        match rows.get(next) {
            Some(r) if r.picks() => return next,
            Some(_) => i = next,
            None => return at,
        }
    }
}

fn put_key(cfg: &mut Config, key: &str, was: &Option<Value>) {
    match was {
        Some(v) => cfg.set(key, v.clone()),
        None => {
            cfg.remove(key);
        }
    }
}

/// A sound put on in config.json: your board is the sound (at its first scene), the room's state names it.
/// Returns the board.
fn put_on(cfg: &mut Config, r: &Rig) -> Board {
    let b = rigs::sound_board(r).renewed();
    pb::set_my_board(cfg, &b);
    pb::set_my_level_app(cfg, soundlinks::fit(r).level_app);
    rigs::state_for(r).save(cfg);
    b
}

/// A starting rig put on as your board.
fn put_starter_on(cfg: &mut Config, name: &str, b: &Board) -> Board {
    let b = b.renewed();
    pb::set_my_board(cfg, &b);
    pb::set_my_level_app(cfg, Some(b.level_db));
    RoomState {
        based_on: name.to_string(),
        ..Default::default()
    }
    .save(cfg);
    b
}

impl Rack {
    pub fn sounds_open(&self) -> bool {
        self.board.sounds.is_some()
    }

    /// Show or hide the list (the sound's name on the tile, Shift T).
    pub fn sounds_toggle(&mut self) {
        if self.board.sounds.take().is_none() {
            self.board.sounds = Some(SoundPick {
                seek: true,
                ..Default::default()
            });
            self.board.picker = None;
            self.board.naming = None;
        }
    }

    fn sounds_refresh(&mut self, st: &AppState) {
        let Some(sp) = self.board.sounds.as_mut() else {
            return;
        };
        if sp.ver != Some(st.userdata.version) {
            sp.ver = Some(st.userdata.version);
            sp.rigs = rigs::saved(&st.userdata);
            sp.needs = sp.rigs.iter().map(soundlinks::needs_line).collect();
        }
    }

    fn sound_rows(&self, st: &AppState) -> Vec<Row> {
        match &self.board.sounds {
            Some(_) if !self.board_mode() => vec![Row::Own, Row::Outside],
            Some(sp) => rows(
                !self.board.steps.is_empty(),
                self.board.rig.is_some(),
                crate::tones::outside(&st.config) != "board",
                &sp.rigs,
                &sp.query,
            ),
            None => Vec::new(),
        }
    }

    /// The row that's on now.
    fn row_on(&self, rows: &[Row], plays: &Plays) -> Option<usize> {
        let sp = self.board.sounds.as_ref()?;
        if !self.board_mode() {
            return rows.iter().position(|r| *r == Row::Outside);
        }
        rows.iter().position(|r| match (r, plays) {
            (Row::Own, Plays::Own) => true,
            (Row::Sound(i), Plays::Sound { name, .. }) => soundlinks::same_name(&sp.rigs[*i].name, name),
            (Row::Starter(i), Plays::Starter(n)) => rigs::starters()[*i].0.eq_ignore_ascii_case(n),
            _ => false,
        })
    }

    /// The row the keys are on: the one picked with the arrows, else the one on now, else the first sound.
    fn row_sel(&self, rows: &[Row], plays: &Plays) -> usize {
        let sp = self.board.sounds.as_ref();
        let searching = sp.is_some_and(|s| !s.query.trim().is_empty());
        sp.and_then(|s| s.sel)
            .filter(|&i| rows.get(i).is_some_and(Row::picks))
            .or_else(|| self.row_on(rows, plays).filter(|_| !searching))
            .or_else(|| {
                rows.iter()
                    .position(|r| matches!(r, Row::Sound(_) | Row::Starter(_)))
            })
            .unwrap_or(0)
    }

    // -- picking ----------------------------------------------------------------------------------------------------

    /// What plays now, as words for "Back to ...".
    fn now_words(&mut self, st: &AppState) -> String {
        let plays = self.plays(st);
        match (&plays, self.source(st)) {
            (Plays::Changed, Source::Song(i)) => match self.tone_words(i) {
                w if w.is_empty() => "this song's changed sound".into(),
                w => format!("your changed {w} tone"),
            },
            (Plays::Own, Source::Song(i)) => format!("the song's own {} tone", self.tone_words(i)),
            (
                Plays::Sound {
                    name, edited: true, ..
                },
                _,
            ) => format!("{name}, changed"),
            (Plays::Yours, _) => "your own sound".into(),
            _ => self.plays_name(st, &plays),
        }
    }

    /// Before a pick: the edits so far kept, and the step that takes it back begun.
    pub(super) fn step_begin(&mut self, st: &mut AppState) -> String {
        self.trial_off(st);
        self.board_commit(st);
        self.now_words(st)
    }

    /// The pick is made: it can be taken back.
    pub(super) fn step_end(&mut self, st: &mut AppState, label: String, what: What) {
        self.sound_changed(st);
        let key = self.source_key(st);
        self.board.steps.push(Step {
            what,
            label,
            at: Instant::now(),
            key,
        });
        if self.board.steps.len() > 50 {
            self.board.steps.remove(0);
        }
    }

    /// Another sound is on: its own history of edits, and the engine on it.
    fn sound_changed(&mut self, st: &mut AppState) {
        self.board.sel = None;
        self.board.picker = None;
        self.board.audition = None;
        self.board.naming = None;
        self.board.offer = None;
        self.board.saved_mine = None;
        self.board.edited_at = None;
        self.board.tile_preset = None;
        self.board.kept_for.clear();
        self.tone_in_step(st);
    }

    /// A sound picked a moment ago for what's shown: how long since.
    pub(super) fn pick_here(&self, st: &AppState) -> Option<Duration> {
        let s = self.board.steps.last()?;
        (s.key == self.source_key(st)).then(|| s.at.elapsed())
    }

    /// Put a saved sound on what the tile shows: a song's tone (its own from now on), or your board.
    pub fn put_sound(&mut self, st: &mut AppState, r: &Rig) {
        let begun = self.step_begin(st);
        self.park_now(st);
        let pick = self.board.pick;
        let (what, tail) = match self.source(st) {
            Source::Song(i) => {
                let follow = pb::follow(&st.config);
                let Some(was) = self
                    .board
                    .rig
                    .as_mut()
                    .and_then(|rig| rig.use_sound(i, r, &mut st.userdata))
                else {
                    return;
                };
                pb::set_follow(&mut st.config, true);
                let tail = match self.tone_words(i) {
                    w if w.is_empty() => "this song's sound from now on".to_string(),
                    w => format!("this song's {w} tone from now on"),
                };
                let was = vec![(i, was)];
                (What::Tones { was, pick, follow }, tail)
            }
            Source::Mine => {
                let what = self.mine_was(st);
                self.board.pick = Some(Pick::Mine);
                self.board.mine = Some(put_on(&mut st.config, r));
                self.title = Some(r.name.clone());
                (what, "your sound".to_string())
            }
            // (`step_begin` ended it)
            Source::Trying(_) => return,
        };
        st.save_config();
        self.step_end(st, begun, what);
        self.say(format!("{} on", r.name), format!("  \u{b7}  {tail}"));
    }

    fn mine_was(&self, st: &AppState) -> What {
        What::Mine {
            pick: self.board.pick,
            title: self.title.clone(),
            mine: st.config.get("tone_board").cloned(),
            room: st.config.get("room").cloned(),
            preset: self.board.tile_preset,
        }
    }

    /// Put a starting rig on what the tile shows: a song's tone (as your change to it), or your board.
    pub(crate) fn put_starter(&mut self, st: &mut AppState, name: &str) {
        let Some((name, b)) = rigs::starters().iter().find(|(n, _)| *n == name) else {
            return;
        };
        let begun = self.step_begin(st);
        self.park_now(st);
        let what = match self.source(st) {
            Source::Song(i) => {
                let (pick, follow) = (self.board.pick, pb::follow(&st.config));
                let Some(rig) = self.board.rig.as_mut() else {
                    return;
                };
                // (off the sound it was on: Save would write the starter over it)
                let Some(was) = rig.own_again(i, &mut st.userdata) else {
                    return;
                };
                // (the starting rigs' levels are quickRS's: evened in the song like its own tones, D922)
                rig.tones[i].level_app = Some(b.level_db);
                rig.keep(i, &b.renewed(), &mut st.userdata);
                let was = vec![(i, was)];
                What::Tones { was, pick, follow }
            }
            Source::Mine => {
                let what = self.mine_was(st);
                self.board.pick = Some(Pick::Mine);
                self.board.mine = Some(put_starter_on(&mut st.config, name, b));
                self.title = None;
                what
            }
            Source::Trying(_) => return,
        };
        st.save_config();
        self.step_end(st, begun, what);
        self.say(format!("{name} on"), "  \u{b7}  a starting rig");
    }

    /// THIS SONG's row: RS's own tone back on the tone shown; from your board, the song's tones again.
    pub(crate) fn own_row(&mut self, st: &mut AppState) {
        self.try_back(st);
        let Source::Song(i) = self.source(st) else {
            self.set_follow(st, true);
            return;
        };
        let begun = self.step_begin(st);
        if self.plays(st) == Plays::Own {
            return;
        }
        let (pick, follow) = (self.board.pick, pb::follow(&st.config));
        let any = self.any_tone();
        let Some(rig) = self.board.rig.as_mut() else {
            return;
        };
        let before = any.then(|| Box::new(rig.clone()));
        let Some(was) = rig.own_again(i, &mut st.userdata) else {
            return;
        };
        let what = match before {
            // (a song with no tones of its own: your board plays again)
            Some(rig) => {
                self.board.rig = None;
                self.board.pick = None;
                What::NoWhole { rig, was, pick }
            }
            None => {
                let was = vec![(i, was)];
                What::Tones { was, pick, follow }
            }
        };
        self.step_end(st, begun, what);
        self.say(
            if any {
                format!("{} again", crate::tones::outside_label(&st.config))
            } else {
                "The song's own tone again".into()
            },
            "  \u{b7}  Undo puts yours back",
        );
    }

    /// The sound that could be put on the whole song: the one on now, while there are tones not on it yet.
    fn can_go_on_song(&mut self, st: &AppState) -> Option<String> {
        let source = self.source(st);
        let Plays::Sound { name, edited, .. } = self.plays(st) else {
            return None;
        };
        let more = self.board.rig.as_ref().is_none_or(|r| {
            r.tones
                .iter()
                .any(|t| t.sound.as_ref().is_none_or(|s| !soundlinks::same_name(s, &name)))
        });
        // (your board, changed since: it's saved first)
        (more && !(edited && !matches!(source, Source::Song(_)))).then_some(name)
    }

    /// The sound on now is every tone's of this song from now on (or the song's one sound, when it has no tones).
    pub(super) fn use_for_song(&mut self, st: &mut AppState) {
        let Some(r) = self
            .can_go_on_song(st)
            .and_then(|n| soundlinks::sound(&st.userdata, &n))
        else {
            return;
        };
        let begun = self.step_begin(st);
        let (pick, follow) = (self.board.pick, pb::follow(&st.config));
        let from_mine = self.source(st) == Source::Mine;
        let what = match self.board.rig.as_mut() {
            Some(rig) => {
                let mut was = Vec::new();
                for i in 0..rig.tones.len() {
                    let on = rig.tones[i].sound.as_ref();
                    if on.is_some_and(|s| soundlinks::same_name(s, &r.name)) {
                        continue;
                    }
                    was.extend(rig.use_sound(i, &r, &mut st.userdata).map(|w| (i, w)));
                }
                What::Tones { was, pick, follow }
            }
            None => {
                soundlinks::link(
                    &mut st.userdata,
                    &self.song.sid,
                    &self.song.part_name,
                    ANY_TONE,
                    &r.name,
                );
                self.board.rig =
                    SongRig::new(&self.song.arr, &self.song.sid, &self.song.part_name, &st.userdata);
                What::Whole { pick }
            }
        };
        let many = matches!(&what, What::Tones { .. });
        // (from your board to the song's tones, all on the sound now)
        if from_mine {
            self.set_follow(st, true);
        } else {
            pb::set_follow(&mut st.config, true);
            st.save_config();
        }
        self.step_end(st, begun, what);
        self.say(
            format!("{} is this song's sound", r.name),
            if many {
                "  \u{b7}  on every tone, from now on"
            } else {
                "  \u{b7}  from now on"
            },
        );
    }

    /// The last pick taken back.
    pub fn pick_undo(&mut self, st: &mut AppState) {
        self.trial_off(st);
        self.board_commit(st);
        let Some(s) = self.board.steps.pop() else {
            return;
        };
        let mut lit = None;
        match s.what {
            What::Tones { was, pick, follow } => {
                if let Some(rig) = self.board.rig.as_mut() {
                    for (i, w) in &was {
                        rig.put_back(*i, w, &mut st.userdata);
                    }
                }
                self.board.pick = pick;
                pb::set_follow(&mut st.config, follow);
            }
            What::Whole { pick } => {
                if let Some(rig) = self.board.rig.as_mut() {
                    rig.own_again(0, &mut st.userdata);
                }
                self.board.rig = None;
                self.board.pick = pick;
            }
            What::NoWhole { mut rig, was, pick } => {
                rig.put_back(0, &was, &mut st.userdata);
                self.board.rig = Some(*rig);
                self.board.pick = pick;
            }
            What::Mine {
                pick,
                title,
                mine,
                room,
                preset,
            } => {
                put_key(&mut st.config, "tone_board", &mine);
                put_key(&mut st.config, "room", &room);
                self.board.mine = None;
                self.board.pick = pick;
                self.title = title;
                lit = preset;
            }
        }
        st.save_config();
        self.sound_changed(st);
        self.board.tile_preset = lit;
        self.say(format!("Back to {}", s.label), "");
    }

    /// A song or part changed: the picks can't be taken back any more.
    pub(super) fn sounds_forget(&mut self) {
        self.board.steps.clear();
        self.board.sounds = None;
        self.board.naming = None;
        self.board.offer = None;
        self.board.saved_mine = None;
        self.board.tile_preset = None;
        self.board.known = None;
    }

    #[cfg(feature = "shots")]
    /// Screenshot mode: the tile in one of its states (P56.4). "sounds": the list open, the tone shown on a sound;
    /// "changed": a knob just turned; "naming": its name asked for; "taken": a name that's taken; "saved": on a saved
    /// sound; "edited": that sound changed.
    pub(crate) fn sounds_shot(&mut self, st: &mut AppState, what: &str) {
        // (the shot before this one left its changes in the user data: the next starts from what was there)
        if let Some(was) = self.board.shot_was.take() {
            for (k, v) in ["rigs", "rig_sounds"].into_iter().zip(was) {
                match v {
                    Some(v) => st.userdata.other.insert(k.into(), v),
                    None => st.userdata.other.remove(k),
                };
            }
            st.userdata.save();
            if let Some(rig) = self.board.rig.as_mut() {
                rig.resolve(&st.userdata);
            }
        }
        self.sounds_forget();
        if what.is_empty() {
            return;
        }
        self.board.shot_was = Some(["rigs", "rig_sounds"].map(|k| st.userdata.other.get(k).cloned()));
        let list = rigs::saved(&st.userdata);
        let sound = list.iter().find(|r| r.slot == 2).or(list.first()).cloned();
        if matches!(what, "sounds" | "saved" | "edited")
            && let Some(r) = &sound
        {
            self.put_sound(st, r);
            // (as when the song is opened again: nothing to take back)
            self.board.steps.clear();
            self.board_update(st);
        }
        if matches!(what, "changed" | "naming" | "taken" | "edited") {
            self.history_here(st);
            let b = self.board_now(st);
            // (the amp, or the first thing on for a tone without one)
            let on = |amp: bool| {
                b.blocks
                    .iter()
                    .find(move |x| x.on && (!amp || x.def().kind == Kind::Amp))
            };
            if let Some(x) = on(true).or_else(|| on(false)) {
                let v = x.v[0];
                self.set_knob(st, x.uid, 0, if v > 5.0 { v - 1.5 } else { v + 1.5 });
                self.board_commit(st);
            }
        }
        match what {
            "sounds" => self.sounds_toggle(),
            "other_list" | "songs_own" => {
                self.board_update(st); // (the song's rig first: a new one shuts the list)
                self.sounds_toggle();
            }
            "naming" => self.name_it(st),
            "taken" => {
                self.name_it(st);
                if let (Some(n), Some(r)) = (self.board.naming.as_mut(), &sound) {
                    n.text = r.name.clone();
                    n.field.end();
                }
                self.name_done(st);
            }
            _ => {}
        }
        self.said.clear();
    }

    pub(super) fn sounds_pick_row(&mut self, st: &mut AppState, row: Row) {
        let r = match row {
            Row::Sound(i) => self.board.sounds.as_ref().and_then(|sp| sp.rigs.get(i).cloned()),
            _ => None,
        };
        // (a pick closes the list: while it's open the tone is held, D721)
        self.board.sounds = None;
        match row {
            Row::Head(_) => {}
            Row::Undo => self.pick_undo(st),
            Row::Own if self.board_mode() => self.own_row(st),
            Row::Own if self.board.rig.is_some() => {
                self.songs_own(st, true);
                let back = crate::tones::outside_label(&st.config);
                self.say(
                    "The song's tone on",
                    format!("  \u{b7}  {back} again outside songs"),
                );
            }
            Row::Own => self.board_use(st),
            Row::Outside => {
                if self.board_mode() {
                    self.songs_own(st, false);
                    let on = crate::tones::outside_label(&st.config);
                    self.say(format!("{on} on"), "  \u{b7}  in songs too");
                }
            }
            Row::Sound(_) => {
                if let Some(r) = r {
                    self.put_sound(st, &r);
                }
            }
            Row::Starter(i) => self.put_starter(st, rigs::starters()[i].0),
        }
    }

    /// The keys while the list is open: typing searches, the arrows pick, Enter puts it on, Esc (or Shift T)
    /// closes. The seeking keys still go to the song, and Space too until something is typed. True: the event was the
    /// list's.
    pub(super) fn sounds_key(&mut self, st: &mut AppState, ev: &Event) -> bool {
        let two = !self.board_mode();
        let Some(sp) = self.board.sounds.as_mut() else {
            return false;
        };
        // (two rows and no search: the other keys stay the song's)
        if two {
            let nav = [Key::ArrowDown, Key::ArrowUp, Key::Enter, Key::Escape];
            match ev {
                Event::Key { key, .. } if nav.contains(key) => {}
                Event::Key {
                    key: Key::T,
                    modifiers,
                    ..
                } if modifiers.shift => {}
                _ => return false,
            }
        }
        match ev {
            Event::Text(s) => {
                if s.trim().is_empty() && sp.query.is_empty() {
                    return false;
                }
                sp.field.insert(&mut sp.query, s, 40);
                sp.sel = None;
                sp.scroll = 0.0;
                true
            }
            Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } => {
                if *key == Key::Space {
                    return !sp.query.is_empty();
                }
                // (the search's own keys, once something is typed: the arrows are the song's until then)
                if let Some(done) = sp.field.event(&st.ctx, &mut sp.query, ev, 40) {
                    if done == Edit::Changed {
                        sp.sel = None;
                        sp.scroll = 0.0;
                    }
                    return true;
                }
                if matches!(
                    key,
                    Key::ArrowLeft | Key::ArrowRight | Key::PageUp | Key::PageDown | Key::F1
                ) {
                    return false;
                }
                if !pressed {
                    return true;
                }
                match key {
                    Key::Escape => self.board.sounds = None,
                    Key::T if modifiers.shift && sp.query.is_empty() => self.board.sounds = None,
                    Key::ArrowDown | Key::ArrowUp | Key::Enter => {
                        self.sounds_refresh(st);
                        let rows = self.sound_rows(st);
                        let plays = self.plays(st);
                        let sel = self.row_sel(&rows, &plays);
                        if *key == Key::Enter {
                            if let Some(row) = rows.get(sel).copied().filter(Row::picks) {
                                self.sounds_pick_row(st, row);
                            }
                        } else if let Some(sp) = self.board.sounds.as_mut() {
                            sp.sel = Some(step_row(&rows, sel, *key == Key::ArrowDown));
                            sp.seek = true;
                        }
                    }
                    _ => {}
                }
                true
            }
            Event::Paste(_) | Event::Copy | Event::Cut => {
                if sp.field.event(&st.ctx, &mut sp.query, ev, 40) == Some(Edit::Changed) {
                    sp.sel = None;
                    sp.scroll = 0.0;
                }
                true
            }
            _ => false,
        }
    }

    /// The wheel over the list scrolls it (true: it was over the list).
    pub(super) fn sounds_wheel(&mut self, pos: Pos2, notches: f32) -> bool {
        let Some(sp) = self.board.sounds.as_mut() else {
            return false;
        };
        if !sp.list.is_some_and(|r| r.contains(pos)) {
            return false;
        }
        sp.scroll = (sp.scroll - notches * px(36.0)).max(0.0);
        true
    }

    /// A row's two lines.
    fn row_words(&self, st: &AppState, row: Row, on: bool, plays: &Plays, undo: &str) -> (String, String) {
        let tone = match self.source(st) {
            Source::Song(i) => Some(self.tone_words(i)),
            Source::Mine | Source::Trying(_) => None,
        };
        let tones = || self.board.rig.iter().flat_map(|r| &r.tones).enumerate();
        match row {
            Row::Outside => (
                crate::tones::outside_label(&st.config).into(),
                if on {
                    "on now, your tone outside songs"
                } else {
                    "your tone outside songs"
                }
                .into(),
            ),
            Row::Own if !self.board_mode() => match self.board.rig {
                Some(_) if !self.any_tone() => (
                    "The song's tone".into(),
                    "its own amps and pedals, changing as it does".into(),
                ),
                Some(_) => ("This song's sound".into(), "the one you put on it".into()),
                None => (
                    "Your sound".into(),
                    "your rig: this song has no tones of its own".into(),
                ),
            },
            Row::Head(h) => (h.into(), String::new()),
            Row::Undo => (format!("Back to {undo}"), "takes back your last pick".into()),
            Row::Own => match tone {
                None if self.any_tone() => (
                    tones()
                        .next()
                        .and_then(|(_, t)| t.sound.clone())
                        .unwrap_or_else(|| "This song's sound".into()),
                    "this song's own sound".into(),
                ),
                None => ("The song's tones".into(), "changing as the song does".into()),
                Some(w) if w.is_empty() => (
                    crate::tones::outside_label(&st.config).into(),
                    "this song stops having its own".into(),
                ),
                Some(w) => (
                    format!("Song's own: {w}"),
                    match plays {
                        Plays::Own => "on now, as it came from RS",
                        Plays::Changed => "as it came from RS: takes your changes off",
                        _ => "as it came from RS",
                    }
                    .into(),
                ),
            },
            Row::Starter(i) => (
                rigs::starters()[i].0.into(),
                if on { "on now" } else { "ready-made" }.into(),
            ),
            Row::Sound(k) => {
                let Some(sp) = self.board.sounds.as_ref() else {
                    return Default::default();
                };
                let rg = &sp.rigs[k];
                let mut sub: Vec<String> = Vec::new();
                let here: Vec<String> = tones()
                    .filter(|(_, t)| {
                        t.sound
                            .as_ref()
                            .is_some_and(|s| soundlinks::same_name(s, &rg.name))
                    })
                    .map(|(i, _)| self.tone_words(i))
                    .collect();
                if on && plays.unsaved() {
                    sub.push("on now, changed: click for it as saved".into());
                } else {
                    if on {
                        sub.push("on now".into());
                    }
                    match here.as_slice() {
                        [] => {}
                        [w] if w.is_empty() => sub.push("this song's sound".into()),
                        w => sub.push(format!("this song's {}", w.join(", "))),
                    }
                }
                sub.extend(sp.needs[k].clone());
                if sub.is_empty() {
                    sub.push(if !rg.tags.is_empty() {
                        rg.tags.join(", ").to_lowercase()
                    } else if !rg.based_on.is_empty() {
                        format!("from {}", rg.based_on)
                    } else {
                        "your sound".into()
                    });
                }
                (rg.name.clone(), sub.join(" \u{b7} "))
            }
        }
    }

    /// A row's height, and how far apart its two lines are (they touched at the largest text size).
    fn row_size(ctx: &egui::Context) -> (f32, f32) {
        let line = |size, w| text::line_height(ctx, Style::new(size, w, t().text));
        let apart = ((line(12.5, 800) + line(10.5, 600)) * 0.46).max(px(15.0));
        (px(19.0) + apart, apart)
    }

    pub(super) fn two_tones_h(&self, ctx: &egui::Context) -> f32 {
        2.0 * Self::row_size(ctx).0 + px(2.0)
    }

    /// The list while another tone than the rig plays (D1112): the song's own tone (your sound, for a song with none)
    /// and the tone that's on, nothing else.
    pub(super) fn two_tones(&mut self, ui: &Ui, st: &mut AppState, area: Rect) {
        let (p, th) = (ui.painter().clone(), t());
        let ctx = ui.ctx().clone();
        let rows = self.sound_rows(st);
        let plays = self.plays(st);
        let (on, sel) = (self.row_on(&rows, &plays), self.row_sel(&rows, &plays));
        let (h, apart) = Self::row_size(&ctx);
        let mut picked = None;
        for (i, row) in rows.iter().enumerate() {
            let y = area.min.y + i as f32 * (h + px(2.0));
            let rr = Rect::from_min_size(pos2(area.min.x, y), vec2(area.width(), h));
            let resp = interact(ui, rr, ("board-two", i), Sense::click());
            if sel == i {
                p.rect_filled(rr, px(9.0), th.accent.gamma_multiply(0.10));
            } else if resp.hovered() {
                p.rect_filled(rr, px(9.0), th.base_hi.gamma_multiply(0.5));
            }
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                picked = Some(*row);
            }
            let on = on == Some(i);
            let (icon, spot) = match row {
                Row::Own => (Icon::Music, "row-own"),
                _ => (Icon::Home, "row-outside"),
            };
            self.spot(&p, spot, rr);
            let at = pos2(rr.min.x + px(17.0), rr.center().y);
            icons::icon(&p, icon, at, 14.0, if on { th.accent_ink } else { th.caption });
            let (name, sub) = self.row_words(st, *row, on, &plays, "");
            let (tx, ny) = (rr.min.x + px(37.0), rr.center().y - apart * 0.47);
            let room = Some(rr.max.x - px(8.0) - tx);
            let ns = Style::new(12.5, 800, if on { th.accent_ink } else { th.text });
            text::draw(&p, &name, pos2(tx, ny), Align2::LEFT_CENTER, ns, room);
            let ss = Style::new(10.5, 600, th.caption);
            text::draw(&p, &sub, pos2(tx, ny + apart), Align2::LEFT_CENTER, ss, room);
        }
        if let Some(row) = picked {
            self.sounds_pick_row(st, row);
        }
    }

    /// The list, in `area` (where the block's face is).
    pub(super) fn sounds_ui(&mut self, ui: &Ui, st: &mut AppState, area: Rect) {
        self.sounds_refresh(st);
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let rows = self.sound_rows(st);
        let plays = self.plays(st);
        let on_row = self.row_on(&rows, &plays);
        let sel = self.row_sel(&rows, &plays);
        let undo = self
            .board
            .steps
            .last()
            .map(|s| s.label.clone())
            .unwrap_or_default();
        let words: Vec<(String, String)> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| self.row_words(st, *r, on_row == Some(i), &plays, &undo))
            .collect();
        let whole = self.can_go_on_song(st).map(|_| {
            if self.board.rig.as_ref().is_some_and(|r| r.tones.len() > 1) {
                "Use for every tone"
            } else {
                "Use for this song"
            }
        });
        let Some(sp) = self.board.sounds.as_mut() else {
            return;
        };
        // the search, and the close key
        let head_h = px(28.0);
        let ks = px(22.0);
        let close = Rect::from_min_size(
            pos2(area.max.x - ks, area.min.y + (head_h - ks) / 2.0),
            Vec2::splat(ks),
        );
        let sr = Rect::from_min_max(area.min, pos2(close.min.x - px(8.0), area.min.y + head_h));
        paint::inset(&p, sr, Some(px(10.0)), 2.0, Fill::Base);
        icon_search(&p, pos2(sr.min.x + px(16.0), sr.center().y), px(14.0), th.caption);
        let tx = sr.min.x + px(30.0);
        let room = sr.max.x - tx - px(10.0);
        if sp.query.is_empty() {
            caret(&p, tx, sr.center().y, px(15.0), th.accent);
            let hint = Style::new(12.0, 600, th.caption);
            let words = ["Type to search your sounds", "Type to search"];
            text::draw(
                &p,
                &text::first_fit(&ctx, &words, hint, room - px(6.0)),
                pos2(tx + px(6.0), sr.center().y),
                Align2::LEFT_CENTER,
                hint,
                None,
            );
        } else {
            let style = Style::new(13.0, 800, th.text);
            sp.field
                .paint(&p, &sp.query, style, tx, sr.center().y, 15.0, room);
            text::draw(
                &p,
                &sp.query,
                pos2(tx, sr.center().y),
                Align2::LEFT_CENTER,
                style,
                Some(room),
            );
        }
        let mut shut = widgets::round_button(
            ui,
            close,
            "board-sounds-close",
            Icon::X,
            9.0,
            RoundKind::Ivory,
            false,
        )
        .clicked();
        // the rows
        let foot_h = px(24.0);
        let list = Rect::from_min_max(
            pos2(area.min.x, sr.max.y + px(4.0)),
            pos2(area.max.x, area.max.y - foot_h),
        );
        sp.list = Some(list);
        let lp = p.with_clip_rect(list.intersect(p.clip_rect()));
        let (row_h, apart) = Self::row_size(&ctx);
        let (sep_h, gap) = (px(20.0), px(2.0));
        let high = |r: &Row| if r.picks() { row_h } else { sep_h };
        let mut tops = Vec::with_capacity(rows.len());
        let mut content = 0.0;
        for r in &rows {
            tops.push(content);
            content += high(r) + gap;
        }
        if std::mem::take(&mut sp.seek)
            && let Some(top) = tops.get(sel)
        {
            // (with its heading, when it's the first under one)
            let lead = if sel > 0 && !rows[sel - 1].picks() {
                sep_h + gap
            } else {
                0.0
            };
            sp.scroll = sp.scroll.min(top - lead).max(top + row_h - list.height());
        }
        sp.scroll = sp.scroll.min(content - gap - list.height()).max(0.0);
        let scroll = sp.scroll;
        let mut picked: Option<Row> = None;
        let mut spots: Vec<(String, Rect)> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let rr = Rect::from_min_size(
                pos2(list.min.x, list.min.y - scroll + tops[i]),
                vec2(list.width() - px(6.0), high(row)),
            );
            if rr.max.y <= list.min.y || rr.min.y >= list.max.y {
                continue;
            }
            let (name, sub) = &words[i];
            if let Row::Head(h) = row {
                caps(
                    &lp,
                    h,
                    pos2(rr.min.x + px(4.0), rr.center().y),
                    9.5,
                    th.caption,
                    Align2::LEFT_CENTER,
                );
                if *h == "YOUR SOUNDS" && sp.rigs.is_empty() {
                    text::draw(
                        &lp,
                        "none yet: change something, then Save",
                        pos2(rr.max.x - px(6.0), rr.center().y),
                        Align2::RIGHT_CENTER,
                        Style::new(10.5, 600, th.caption),
                        Some(rr.width() * 0.7),
                    );
                }
                continue;
            }
            let hit = rr.intersect(list);
            let resp = interact(ui, hit, ("board-sound", i), Sense::click());
            let on = on_row == Some(i);
            if sel == i {
                lp.rect_filled(rr, px(9.0), th.accent.gamma_multiply(0.10));
            } else if resp.hovered() {
                lp.rect_filled(rr, px(9.0), th.base_hi.gamma_multiply(0.5));
            }
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                picked = Some(*row);
            }
            spots.push((
                match row {
                    Row::Undo => "row-undo".to_string(),
                    Row::Own => "row-own".to_string(),
                    Row::Outside => "row-outside".to_string(),
                    _ => format!("row:{}", name.replace(' ', "_")),
                },
                hit,
            ));
            // the mark: a sound's colour (its favourite number in it), the song's note, a starter's sliders
            let well =
                Rect::from_center_size(pos2(rr.min.x + px(17.0), rr.center().y), Vec2::splat(px(22.0)));
            let ink = if on { th.accent_ink } else { th.caption };
            let mut board = None;
            match row {
                Row::Sound(k) => {
                    let rg = &sp.rigs[*k];
                    let col = rgb(COLOURS[rg.color.min(COLOURS.len() - 1)]);
                    lp.rect_filled(well, px(6.0), col.gamma_multiply(if on { 0.45 } else { 0.18 }));
                    lp.rect_stroke(well, px(6.0), Stroke::new(1.2, col), egui::StrokeKind::Inside);
                    if rg.slot > 0 {
                        text::draw(
                            &lp,
                            &rg.slot.to_string(),
                            well.center(),
                            Align2::CENTER_CENTER,
                            Style::new(11.0, 800, th.text),
                            None,
                        );
                    } else {
                        icons::icon(&lp, Icon::Sliders, well.center(), 12.0, th.text);
                    }
                    board = Some((&rg.board, sp.needs[*k].is_none()));
                }
                Row::Undo => {
                    icons::icon(&lp, Icon::ArrowLeft, well.center(), 13.0, th.accent_ink);
                }
                Row::Own => {
                    icons::icon(&lp, Icon::Music, well.center(), 14.0, ink);
                }
                Row::Outside => {
                    icons::icon(&lp, Icon::Home, well.center(), 14.0, ink);
                }
                _ => {
                    icons::icon(&lp, Icon::Sliders, well.center(), 14.0, ink);
                }
            }
            let tx = well.max.x + px(9.0);
            let mut rx = rr.max.x - px(8.0);
            let name_y = rr.center().y - apart * 0.47;
            let ns = Style::new(12.5, 800, if on { th.accent_ink } else { th.text });
            if let Some((b, true)) = board
                && savechip::on_nam(b)
            {
                let w = qrs_ui::capmark::badge_width(&ctx, 13.0);
                if rx - w - px(8.0) >= tx + text::width(&ctx, name, ns) {
                    let at = pos2(rx, name_y);
                    qrs_ui::capmark::badge(&lp, at, Align2::RIGHT_CENTER, 13.0);
                    rx -= w + px(8.0);
                }
            }
            let cut = text::fit_tipped(&ctx, name, ns, rx - tx);
            text::draw(&lp, &cut, pos2(tx, name_y), Align2::LEFT_CENTER, ns, None);
            let ss = Style::new(10.5, 600, th.caption);
            let cut_sub = text::fit_tipped(&ctx, sub, ss, rr.max.x - px(8.0) - tx);
            text::draw(
                &lp,
                &cut_sub,
                pos2(tx, name_y + apart),
                Align2::LEFT_CENTER,
                ss,
                None,
            );
            if resp.hovered() {
                // (what was cut, and the chain)
                let chain = board.map(|(b, _)| rigs::chain_text(b));
                let tip: Vec<&str> = [
                    (cut != *name).then_some(name.as_str()),
                    (cut_sub != *sub).then_some(sub.as_str()),
                    chain.as_deref(),
                ]
                .into_iter()
                .flatten()
                .collect();
                if !tip.is_empty() {
                    self.tip = Some((
                        Tip::new(tip.join(" \u{b7} ")),
                        pos2(rr.center().x, rr.max.y + px(4.0)),
                        Align2::CENTER_TOP,
                    ));
                }
            }
        }
        if rows.is_empty() {
            text::draw(
                &p,
                "No sound matches",
                list.center(),
                Align2::CENTER_CENTER,
                Style::new(12.5, 600, th.caption),
                Some(list.width() - px(20.0)),
            );
        }
        // how far down the list is
        if content - gap > list.height() + 1.0 {
            let h = list.height() * list.height() / content;
            let u = scroll / (content - gap - list.height());
            let y = list.min.y + (list.height() - h) * u;
            let bar = Rect::from_min_size(pos2(list.max.x - px(3.0), y), vec2(px(3.0), h));
            p.rect_filled(bar, px(1.5), th.tick);
        }
        // the foot: the sound on the whole song, the amp room
        let ly = area.max.y - foot_h;
        p.hline(
            area.min.x..=area.max.x,
            ly + px(2.0),
            Stroke::new(1.0, th.divider),
        );
        let cy = ly + foot_h / 2.0 + px(3.0);
        let ls = Style::new(11.5, 700, th.text_2);
        let left = whole.map_or(0.0, |l| text::width(&ctx, l, ls) + px(20.0));
        let to_room = text::first_fit(
            &ctx,
            &["Open the amp room", "Amp room"],
            ls,
            area.width() - left - px(8.0),
        );
        let mut clicked = [false; 2];
        for (k, label, id) in [(0, whole, "every"), (1, Some(to_room.as_str()), "room")] {
            let Some(label) = label else { continue };
            let w = text::width(&ctx, label, ls) + px(8.0);
            let x = if k == 1 { area.max.x - w } else { area.min.x };
            let lr = Rect::from_min_size(pos2(x, cy - px(9.0)), vec2(w, px(18.0)));
            let resp = interact(ui, lr, ("board-sounds-foot", k), Sense::click());
            let color = if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                th.accent_ink
            } else {
                th.text_2
            };
            text::draw(
                &p,
                label,
                lr.center(),
                Align2::CENTER_CENTER,
                Style { color, ..ls },
                None,
            );
            spots.push((id.to_string(), lr));
            clicked[k] = resp.clicked();
        }
        for (n, r) in spots {
            self.spot(&p, n, r);
        }
        if let Some(row) = picked {
            self.sounds_pick_row(st, row);
        } else if clicked[0] {
            self.board.sounds = None;
            self.use_for_song(st);
        } else if clicked[1] {
            self.board_commit(st);
            self.reqs.push(crate::player::PlayerReq::Room);
            shut = true;
        }
        if shut {
            self.board.sounds = None;
        }
    }
}

/// A magnifier (search).
fn icon_search(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let w = s * 0.12;
    p.circle_stroke(c + vec2(-s * 0.08, -s * 0.08), s * 0.28, Stroke::new(w, col));
    p.line_segment(
        [c + vec2(s * 0.13, s * 0.13), c + vec2(s * 0.36, s * 0.36)],
        Stroke::new(w, col),
    );
}

/// The text box's cursor, blinking.
fn caret(p: &Painter, x: f32, cy: f32, h: f32, col: Color32) {
    let t = p.ctx().input(|i| i.time);
    if (t * 2.0).fract() < 0.6 {
        p.line_segment(
            [pos2(x + 1.0, cy - h / 2.0), pos2(x + 1.0, cy + h / 2.0)],
            Stroke::new(1.5, col),
        );
    }
    p.ctx()
        .request_repaint_after(std::time::Duration::from_millis(250));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig(name: &str, slot: u8) -> Rig {
        let b = board::preset("Crunch").unwrap();
        Rig {
            name: name.into(),
            tags: vec!["Clean".into()],
            color: 1,
            slot,
            board: b,
            ..Default::default()
        }
    }

    #[test]
    fn the_list_is_the_song_then_my_sounds_then_starters() {
        let list = vec![rig("Bravo", 0), rig("Alpha", 3), rig("Charlie", 1)];
        let r = rows(true, true, false, &list, "");
        assert_eq!(
            r[..4],
            [
                Row::Undo,
                Row::Head("THIS SONG"),
                Row::Own,
                Row::Head("YOUR SOUNDS")
            ]
        );
        assert_eq!(r[4..7], [Row::Sound(2), Row::Sound(1), Row::Sound(0)]);
        assert_eq!(r[7], Row::Head("READY-MADE"));
        assert_eq!(r.len(), 8 + FIRST);
        // nothing to take back, no song with tones
        assert_eq!(rows(false, false, false, &list, "")[0], Row::Head("YOUR SOUNDS"));
        // a search looks through the sounds and starters
        assert_eq!(
            rows(true, true, false, &list, "alpha"),
            [Row::Head("YOUR SOUNDS"), Row::Sound(1)]
        );
        assert_eq!(
            rows(true, true, false, &list, "metal"),
            [
                Row::Head("READY-MADE"),
                Row::Starter(4),
                Row::Starter(10),
                Row::Starter(27)
            ]
        );
        assert_eq!(rows(true, true, false, &list, "edge")[1], Row::Starter(1));
        assert!(rows(true, true, false, &list, "nothing like it").is_empty());
    }

    #[test]
    fn the_arrows_pass_over_the_headings() {
        // Undo, (THIS SONG), Own, (YOUR SOUNDS), A, (STARTERS), Clean
        let r = rows(true, true, false, &[rig("A", 0)], "");
        assert_eq!(step_row(&r, 0, true), 2);
        assert_eq!(step_row(&r, 2, true), 4);
        assert_eq!(step_row(&r, 4, true), 6);
        assert_eq!(step_row(&r, 2, false), 0);
        assert_eq!(step_row(&r, 0, false), 0);
        assert_eq!(step_row(&r, r.len() - 1, true), r.len() - 1);
    }

    #[test]
    fn a_sound_put_on_and_taken_back_leaves_config_as_it_was() {
        let mut cfg = Config::default();
        let mine = board::preset("Clean").unwrap();
        pb::set_my_board(&mut cfg, &mine);
        let mut r = rig("Glass clean", 1);
        let mut s = r.board.clone();
        s.blocks[0].on = !s.blocks[0].on;
        r.scenes[0] = Some(s.clone());
        let b = put_on(&mut cfg, &r);
        // your board is the sound at its first scene, and the room's state names it
        assert!(rigs::same_sound(&pb::my_board(&cfg), &b));
        assert_eq!(b.blocks[0].on, s.blocks[0].on);
        assert_eq!(RoomState::load(&cfg).rig.as_deref(), Some("Glass clean"));
        // back: no `room` key, as there was none
        put_key(&mut cfg, "room", &None);
        assert!(cfg.get("room").is_none());
        // a starting rig isn't the sound that was on: saving it can't write over that sound
        put_on(&mut cfg, &r);
        put_starter_on(&mut cfg, "Crunch", &board::preset("Crunch").unwrap());
        let s = RoomState::load(&cfg);
        assert_eq!((s.rig, s.based_on.as_str()), (None, "Crunch"));
    }
}
