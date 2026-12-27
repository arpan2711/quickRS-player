//! The rig on the amp room's page (PLAN.md P63.5): another one put on with the undo list it has, and a whole-rig edit that
//! keeps it as loud; and what the page and the player's Rig card do with a song's rig (P63.7). New code (no Python source).

use qrs_audio::board::{Board, Kind};

use super::savechip::Plays;
use super::{Pick, Rack, Source, pb};
use crate::room::bench::{self, Bench, Now, Undo};
use crate::soundlinks::now_secs;
use crate::state::AppState;

impl Rack {
    /// Another rig is on the page, already written where it's kept (`bench::put_on_page`): it plays, with its own undo
    /// steps. No step of its own: what was there is in the list. Returns the one that was there with its steps. (After
    /// `board_commit`.)
    pub(crate) fn rig_on(&mut self, st: &AppState, board: Board, steps: Undo) -> Undo {
        let was = Undo {
            board: self.board_now(st),
            undo: std::mem::take(&mut self.board.hist),
            redo: std::mem::take(&mut self.board.redo),
        };
        let b = &mut self.board;
        b.pick = Some(Pick::Mine);
        b.audition = None;
        b.without = None;
        b.dirty = false;
        b.mine = Some(board);
        // (what was remembered of the other rig)
        (b.sel, b.evening) = (None, None);
        b.hearing = None;
        b.kept_for.clear();
        self.history_here(st);
        (self.board.hist, self.board.redo) = (steps.undo, steps.redo);
        self.board_send(st);
        was
    }

    /// The rig becomes `after`, one undo step called `label`, as loud as it was unless its level was set by hand
    /// (`piece_in`).
    pub(crate) fn rig_step(&mut self, st: &mut AppState, after: Board, label: &str) {
        self.board_commit(st);
        let before = self.board_now(st);
        // (nothing changed places: it's measured by the rig's own amp)
        let one = |b: &Board| {
            b.first(Kind::Amp)
                .or(b.blocks.iter().position(|x| x.on))
                .map(|i| b.blocks[i])
        };
        let Some(of) = one(&after).or(one(&before)) else {
            return;
        };
        self.piece_in(st, before, after, (of, of));
        if let Some(h) = self.board.hist.last_mut() {
            h.1 = label.to_string();
        }
    }

    /// (None: it was set by hand.)
    pub(crate) fn set_level_app(&mut self, st: &mut AppState, l: Option<f32>) {
        match self.source(st) {
            Source::Song(i) => {
                if let Some(t) = self.board.rig.as_mut().and_then(|r| r.tones.get_mut(i)) {
                    t.level_app = l;
                }
            }
            Source::Mine => pb::set_my_level_app(&mut st.config, l),
            Source::Trying(_) => {
                if let Some(x) = self.board.trying.as_mut() {
                    x.level_app = l;
                }
            }
        }
    }

    /// Where the rig that plays over a song came from and what it was: the song's own tone (as it is, or the rig of yours
    /// it's on), or the one on trial. None: it's your rig from outside songs, whose bench is config.json's.
    pub(crate) fn song_bench(&self, st: &AppState) -> Option<Bench> {
        match self.source(st) {
            Source::Song(i) => {
                let rig = self.board.rig.as_ref()?;
                let b = Bench::of_song(rig, i, &self.song.title)?;
                Some(match &rig.tones[i].sound {
                    Some(n) => Bench { name: n.clone(), ..b },
                    None => b,
                })
            }
            Source::Mine => None,
            Source::Trying(_) => self.trying().map(|x| x.bench.clone()),
        }
    }

    /// The rig of yours the song's tone is on, while that's what plays.
    pub(crate) fn song_sound(&self, st: &AppState) -> Option<String> {
        let Source::Song(i) = self.source(st) else {
            return None;
        };
        self.board.rig.as_ref()?.tones[i].sound.clone()
    }

    /// The song's tone `i` is the one that plays: a trial over it ends, and is kept in Mine if you changed it.
    pub(crate) fn tone_on(&mut self, st: &mut AppState, i: usize) {
        self.try_back(st);
        if self.source(st) != Source::Song(i) {
            self.pick_tone(st, Pick::Tone(i));
            self.history_here(st);
        }
        self.rig_plays(st);
    }

    /// The rig of yours that Save saves over: the one that plays, whole on this PC.
    pub(crate) fn saves_over(&mut self, st: &AppState) -> Option<String> {
        match self.plays(st) {
            Plays::Sound { name, missing: 0, .. } => Some(name),
            _ => None,
        }
    }

    /// The song plays something else than its own rig there, which it still has.
    pub(crate) fn own_waits(&self, st: &AppState) -> bool {
        let rig = self.board.rig.as_ref();
        match self.source(st) {
            Source::Song(i) => rig.is_some_and(|r| {
                let t = &r.tones[i];
                t.from.is_some() && (t.edited || t.sound.is_some())
            }),
            Source::Mine | Source::Trying(_) => false,
        }
    }

    /// Another rig is picked on the Rig card in this one's place: if you changed this one, it waits in Mine, "not saved"
    /// (as it does when the amp room puts another on).
    pub(super) fn park_now(&mut self, st: &mut AppState) {
        self.board_commit(st);
        let t = now_secs();
        match self.source(st) {
            Source::Mine => {
                let mut b = bench::open(&mut st.userdata, &mut st.config, t);
                bench::leave(&mut st.userdata, &mut st.config, &mut b, t);
            }
            Source::Song(_) => {
                let Some(b) = self.song_bench(st) else { return };
                let board = self.board_now(st);
                let now = Now {
                    board: &board,
                    level_app: self.level_app(st),
                };
                let w = bench::park(&bench::list(&st.userdata), &b, now, t).1;
                bench::write(&mut st.userdata, &w, t);
            }
            Source::Trying(_) => {}
        }
    }
}
