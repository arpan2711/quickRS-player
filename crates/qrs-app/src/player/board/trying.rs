//! A rig on trial over a song (PLAN.md P63.4): it plays in place of the song's own, and nothing that is saved knows of it
//! until it's accepted. New code (no Python source).
//!
//! The trial is one more board the `Rack` can play, beside the song's tones and your own rig. `Rack::source` alone says
//! which of them it is, so what's drawn, edited, saved and sent to the engine is always the same one. While there's a
//! trial it is that. It ends by `try_back` (the song's rig again), `try_keep` (the song plays it from now on), or by
//! picking anything else on the Rig card, opening another song or leaving the player.

use qrs_audio::board::Board;

use super::savechip::Plays;
use super::sounds::What;
use super::{Pick, Rack, SongRig, Source, pb};
use crate::room::bench::{self, Bench, From, InSong, Named, NotSaved, Now, Picked, Steps};
use crate::room::rigs::{Rig, same_but_level};
use crate::soundlinks::{self, ANY_TONE, Taken};
use crate::state::AppState;

#[cfg(test)]
mod tests;

/// The rig on trial.
#[derive(Clone, Debug)]
pub struct Trial {
    /// As it sounds now, your changes too.
    pub board: Board,
    /// The level quickRS gave it (D922).
    pub level_app: Option<f32>,
    /// Where it came from and what it was: "changed", Compare and Put back are against `bench.base`.
    pub bench: Bench,
    /// The song's tone it would be used for (None: the song has none, so for all of it).
    pub tone: Option<usize>,
    /// Which trial this is (`Source::Trying`).
    pub(super) no: u32,
    /// The undo list of what played before, by `source_key`: it's back with it.
    under: (String, Steps, Steps),
}

impl Trial {
    fn now(&self) -> Now<'_> {
        Now {
            board: &self.board,
            level_app: self.level_app,
        }
    }

    pub fn changed(&self) -> bool {
        self.bench.changed(&self.board)
    }
}

impl Rack {
    /// The rig on trial, if there is one.
    pub fn trying(&self) -> Option<&Trial> {
        self.board.trying.as_ref()
    }

    /// Put a rig on trial over the song that is open (`Picked::ready`, `mine`, `song`, `earlier`): heard at once, at the
    /// loudness rigs have, written nowhere. One already on trial goes, and is kept in Mine if you changed it. False: no
    /// song is open here (outside songs a rig is simply put on, `bench::put_on_page`).
    pub(crate) fn try_rig(&mut self, st: &mut AppState, picked: Picked) -> bool {
        let song = format!("{}|{}", self.song.sid, self.song.part_name);
        if self.song.sid.is_empty() || self.board.rig_for != song {
            return false;
        }
        self.board_commit(st);
        let t = soundlinks::now_secs();
        let was = self.board.trying.take();
        let page = was.as_ref().map(|w| (&w.bench, w.now()));
        let Some(on) = bench::put_on(&bench::list(&st.userdata), page, picked, t) else {
            // (it's the one on trial)
            self.board.trying = was;
            return true;
        };
        bench::write(&mut st.userdata, &on.writes, t);
        let (tone, under) = match was {
            Some(w) => (w.tone, w.under),
            None => {
                self.history_here(st);
                let last = self.board.rig.as_ref().map(|r| r.tones.len().saturating_sub(1));
                let tone = match self.source(st) {
                    Source::Song(i) => Some(i),
                    _ => last.map(|n| self.board.song_tone.min(n)),
                };
                let steps = (
                    self.source_key(st),
                    std::mem::take(&mut self.board.hist),
                    std::mem::take(&mut self.board.redo),
                );
                (tone, steps)
            }
        };
        self.board.trying = Some(Trial {
            board: on.board,
            level_app: on.level_app,
            bench: on.bench,
            tone,
            no: qrs_audio::board::new_uid(),
            under,
        });
        self.trial_moved(st);
        true
    }

    /// The trial goes with you into the amp room (it's the same song there); `trial_in` has it.
    pub(crate) fn trial_out(&mut self) -> Option<Trial> {
        self.board.trying.take()
    }

    pub(crate) fn trial_in(&mut self, st: &AppState, trial: Option<Trial>) {
        if trial.is_some() {
            self.board.trying = trial;
            self.history_here(st);
        }
    }

    /// The rig on trial was deleted (it's under "Earlier" as it sounds): nothing of it is to be kept when it goes. False:
    /// there's no trial.
    pub(crate) fn trial_done_with(&mut self) -> bool {
        let Some(x) = self.board.trying.as_mut() else {
            return false;
        };
        x.bench = Bench {
            from: From::Ready(String::new()),
            base: x.board.clone(),
            ..Bench::default()
        };
        true
    }

    /// Back to the song's rig. A trial you changed is kept in Mine, "not saved": its name there.
    pub(crate) fn try_back(&mut self, st: &mut AppState) -> Option<String> {
        let (key, hist, redo) = self.board.trying.as_ref()?.under.clone();
        let draft = self.trial_off(st);
        self.trial_moved(st);
        if self.source_key(st) == key {
            (self.board.hist, self.board.redo) = (hist, redo);
        }
        draft
    }

    /// The trial ends (nothing is sent): its changes kept as a draft.
    pub(super) fn trial_off(&mut self, st: &mut AppState) -> Option<String> {
        self.board.trying.as_ref()?;
        self.board_commit(st);
        let x = self.board.trying.take()?;
        let t = soundlinks::now_secs();
        let (draft, w) = bench::park(&bench::list(&st.userdata), &x.bench, x.now(), t);
        bench::write(&mut st.userdata, &w, t);
        draft
    }

    /// Use it in the song, from now on: a rig of yours as you saved it is linked (the song follows it), any other is
    /// copied into the song: for every tone the song has (`all`), or the one it was tried over. One pick that `pick_undo`
    /// takes back. The tone it's for (0 for a whole song); None: there's
    /// no trial.
    pub(crate) fn try_keep(&mut self, st: &mut AppState, all: bool) -> Option<usize> {
        self.board_commit(st);
        let x = self.board.trying.take()?;
        let begun = self.step_begin(st);
        let how = bench::use_in_song(&bench::list(&st.userdata), &x.bench, x.now());
        let how = match how {
            InSong::Link(n) => soundlinks::sound(&st.userdata, &n).ok_or(x.level_app),
            InSong::Copy(_, l) => Err(l),
        };
        let (pick, follow) = (self.board.pick, pb::follow(&st.config));
        let i = x.tone.unwrap_or(0);
        let what = match self.board.rig.as_mut().filter(|_| x.tone.is_some()) {
            Some(rig) => {
                // (the one that's playing last: it's the one that goes on)
                let others = (0..rig.tones.len()).filter(|k| all && *k != i);
                let mut was = Vec::new();
                for k in others.chain([i]).collect::<Vec<_>>() {
                    let w = match &how {
                        Ok(r) => rig.use_sound(k, r, &mut st.userdata),
                        Err(_) => rig.own_again(k, &mut st.userdata),
                    };
                    was.push((k, w?));
                    if let (Err(level), true) = (&how, k != i) {
                        rig.tones[k].level_app = *level;
                        rig.keep(k, &x.board.renewed(), &mut st.userdata);
                    }
                }
                What::Tones { was, pick, follow }
            }
            None => {
                // (a song with no tones of its own: it has one sound from now on)
                let (sid, part) = (&self.song.sid, &self.song.part_name);
                match &how {
                    Ok(r) => soundlinks::link(&mut st.userdata, sid, part, ANY_TONE, &r.name),
                    Err(_) => {
                        soundlinks::put(&mut st.userdata, "rigs", sid, part, ANY_TONE, x.board.to_json())
                    }
                }
                self.board.rig = SongRig::new(&self.song.arr, sid, part, &st.userdata);
                What::Whole { pick }
            }
        };
        let rig = self.board.rig.as_mut()?;
        if let Err(level) = how {
            rig.tones.get_mut(i)?.level_app = level;
            rig.keep(i, &x.board, &mut st.userdata);
        }
        // (the same rig goes on playing: the engine has nothing to change)
        let now = &mut rig.tones.get_mut(i)?.board;
        if same_but_level(now, &x.board) {
            for (b, o) in now.blocks.iter_mut().zip(&x.board.blocks) {
                b.uid = o.uid;
            }
        }
        // (the song's own rig is what plays, now and the next time it opens)
        crate::tones::set_songs_own(&mut st.config, true);
        st.save_config();
        self.board.pick = pick.filter(|p| *p != Pick::Mine);
        self.step_end(st, begun, what);
        self.history_here(st);
        Some(i)
    }

    /// The trial saved as a rig of yours (the Rig card's Save); it's that rig from then on.
    pub(super) fn trial_saved(&mut self, st: &mut AppState, name: &str, replace: bool) -> Result<Rig, Taken> {
        let gone = || Taken(name.to_string());
        let x = self.board.trying.as_mut().ok_or_else(gone)?;
        let named = Named {
            name: name.to_string(),
            tags: vec![soundlinks::character(&x.board).into()],
            color: 2,
            star: false,
            replace,
        };
        let t = soundlinks::now_secs();
        let rigs = bench::list(&st.userdata);
        let saved = match bench::save(&rigs, &x.bench, x.now(), Some(&named), t) {
            Ok(s) => s,
            Err(NotSaved::Taken(n)) => return Err(Taken(n)),
            Err(NotSaved::NoName | NotSaved::Empty) => return Err(gone()),
        };
        x.bench = saved.bench;
        bench::write(&mut st.userdata, &saved.writes, t);
        soundlinks::sound(&st.userdata, &saved.name).ok_or_else(gone)
    }

    /// What the Rig card says plays: the rig as its own list has it.
    pub(super) fn trial_plays(&self, st: &AppState) -> Plays {
        match self.trying() {
            Some(x) => match &x.bench.from {
                From::Mine(n) => Plays::Sound {
                    name: n.clone(),
                    edited: x.changed(),
                    missing: soundlinks::sound(&st.userdata, n).map_or(0, |r| soundlinks::needs(&r)),
                },
                From::Ready(n) if !x.changed() => Plays::Starter(n.clone()),
                _ => Plays::Yours,
            },
            None => Plays::Yours,
        }
    }

    /// Another board plays: nothing on the screen is of the one before.
    fn trial_moved(&mut self, st: &AppState) {
        self.board.sel = None;
        self.board.picker = None;
        self.board.audition = None;
        self.board.naming = None;
        self.board.offer = None;
        self.board.without = None;
        self.history_here(st);
        // (the amp room always plays the rig; the player, what the song is on)
        if self.board.in_room {
            self.board_send(st);
        } else {
            self.tone_in_step(st);
        }
    }
}
