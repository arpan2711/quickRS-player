//! A rig on trial over a song (P63.4), on a real engine on the null devices.

use qrs_audio::board::{Block, Kind, loudness};
use serde_json::{Value, json};

use super::*;
use crate::player::board::change::To;
use crate::player::scenarios::H;
use crate::room::bench::list;
use crate::room::rigs::{self, same_sound};

const PART: &str = "Lead";

/// The player on a song with a clean and a lead tone, or on one with none.
struct T {
    h: H,
}

impl T {
    fn new(tones: bool) -> T {
        let tone = |key: &str, amp: &str| {
            let v = json!({"Key": key, "GearList": {
                "Amp": {"Key": amp, "KnobValues": {}}, "Cabinet": {"Key": "Cab_Marshall1960a_57_Edge"}}});
            qrs_formats::rig::RigTone::from_json(&v).unwrap()
        };
        let mut arr = qrs_formats::Arrangement::new(PART);
        arr.song_length = 60.0;
        if tones {
            arr.rig = vec![tone("S_clean", "Amp_TW22"), tone("S_lead", "Amp_MarshallJCM800")];
            arr.base_tone = "S_clean".into();
        }
        let mut h = H::with_part(|_| {}, arr);
        h.st.config.set("tone_v2", "board");
        h.p.rack_sync();
        let mut t = T { h };
        t.h.p.board_update(&mut t.h.st);
        t.in_step("opened");
        t
    }

    fn r(&mut self) -> &mut Rack {
        &mut self.h.p.rack
    }

    fn now(&mut self) -> Board {
        self.h.p.rack.board_now(&self.h.st)
    }

    fn source(&mut self) -> Source {
        self.h.p.rack.source(&self.h.st)
    }

    fn try_on(&mut self, p: Picked) {
        assert!(self.h.p.rack.try_rig(&mut self.h.st, p));
    }

    fn turn(&mut self, v: f32) {
        let b = self.now();
        let amp = b.blocks.iter().find(|x| x.def().kind == Kind::Amp).unwrap();
        let k = amp.def().knob_index(loudness::gain_key(amp.def())).unwrap();
        self.h.p.rack.set_knob(&mut self.h.st, amp.uid, k, v);
        self.h.p.rack.board_commit(&mut self.h.st);
    }

    /// The rig to draw is the board the engine was given, to the piece.
    #[track_caller]
    fn in_step(&mut self, when: &str) {
        self.h.p.board_update(&mut self.h.st);
        let drawn = self.h.p.rack.heard(&self.h.st);
        let sent = self.r().board.sent.clone();
        assert_eq!(sent.as_ref(), Some(&drawn), "{when}");
        let e = self.r().engine.clone().unwrap();
        assert_eq!(e.tone().board(), Some(&drawn), "{when}");
        assert!(e.flush_tone(), "{when}");
    }

    /// What is saved, but for the drafts a trial leaves in Mine.
    fn files(&self) -> (Vec<Option<Value>>, Vec<Option<Value>>) {
        let c = &self.h.st.config;
        let u = &self.h.st.userdata.other;
        (
            [
                "tone_board",
                "tone_board_level_app",
                "room",
                "board_follow",
                "tone_v2",
            ]
            .map(|k| c.get(k).cloned())
            .into(),
            ["rigs", "rig_sounds"].map(|k| u.get(k).cloned()).into(),
        )
    }

    /// A rig of yours, saved.
    fn mine(&mut self, name: &str) -> Rig {
        let r = Rig {
            name: name.into(),
            board: Board::new(vec![
                Block::of("blues").unwrap(),
                Block::of("amp_tweed").unwrap().with("treble", 6.5),
                Block::of("cab_1x12").unwrap(),
            ]),
            ..Default::default()
        };
        rigs::store(&mut self.h.st.userdata, &r);
        soundlinks::sound(&self.h.st.userdata, name).unwrap()
    }
}

#[test]
fn trying_a_rig_in_a_song_leaves_the_song_and_your_own_rig_alone() {
    let mut t = T::new(true);
    let (song, files, before) = (t.source(), t.files(), t.now());
    assert_eq!(song, Source::Song(0));
    t.try_on(Picked::ready("Lead").unwrap());
    assert!(matches!(t.source(), Source::Trying(_)));
    assert_eq!(t.r().trying().unwrap().tone, Some(0));
    t.in_step("on trial");
    assert!(!same_sound(&t.now(), &before));
    // an unchanged one leaves nothing behind
    assert_eq!(t.h.p.rack.try_back(&mut t.h.st), None);
    assert_eq!((t.source(), t.now()), (song, before.clone()));
    t.in_step("back");
    // changed: a knob, a piece, an undo of its own
    t.try_on(Picked::ready("Lead").unwrap());
    t.turn(9.0);
    let amp = t
        .now()
        .blocks
        .iter()
        .find(|x| x.def().kind == Kind::Amp)
        .unwrap()
        .uid;
    let m = qrs_audio::board::catalog::find("amp_surrey").unwrap();
    t.h.p.rack.change_piece(&mut t.h.st, amp, To::Model(m)).unwrap();
    assert_eq!(t.r().hist_len(), 2);
    t.in_step("changed");
    let tried = t.now();
    assert_eq!(t.files(), files, "nothing is written while it's tried");
    let draft = t.h.p.rack.try_back(&mut t.h.st).expect("kept in Mine");
    assert_eq!(t.files(), files, "nor after");
    assert_eq!(t.now(), before);
    let kept = list(&t.h.st.userdata)
        .into_iter()
        .find(|r| r.name == draft)
        .unwrap();
    assert!(kept.draft.is_some() && same_sound(&kept.board, &tried));
    // another song: the trial was over the one before
    t.try_on(Picked::ready("Metal").unwrap());
    t.r().song.sid = "another".into();
    t.h.p.rack.board_update(&mut t.h.st);
    assert!(t.r().trying().is_none());
}

/// The song's own undo list is there again after a trial.
#[test]
fn undo_after_a_trial_is_the_songs_own() {
    let mut t = T::new(true);
    let before = t.now();
    t.turn(9.0);
    t.in_step("turned");
    t.try_on(Picked::ready("Lead").unwrap());
    assert!(!t.r().can_undo(), "nothing was done to the trial");
    t.try_on(Picked::ready("Metal").unwrap());
    t.h.p.rack.try_back(&mut t.h.st);
    assert_eq!(t.r().hist_len(), 1);
    t.h.p.rack.undo_edit(&mut t.h.st);
    assert!(same_sound(&t.now(), &before));
    t.in_step("undone");
}

#[test]
fn use_in_this_song_links_a_mine_rig_and_copies_any_other() {
    let mut t = T::new(true);
    let own = t.now();
    let yours = t.files().0[0].clone();
    // yours, as saved: linked
    let r = t.mine("Edge of it");
    t.try_on(Picked::mine(&r));
    t.in_step("mine on trial");
    let heard = t.now();
    assert_eq!(t.h.p.rack.try_keep(&mut t.h.st, false), Some(0));
    assert_eq!(t.source(), Source::Song(0));
    let slot = t.r().board.rig.as_ref().unwrap().tones[0].clone();
    assert_eq!((slot.sound.as_deref(), slot.edited), (Some("Edge of it"), false));
    let ids = |b: &Board| b.blocks.iter().map(|x| x.uid).collect::<Vec<_>>();
    assert_eq!(ids(&t.now()), ids(&heard), "it goes on playing");
    t.in_step("used");
    // and one Undo gives the song its own again
    t.h.p.rack.pick_undo(&mut t.h.st);
    assert!(same_sound(&t.now(), &own));
    t.in_step("taken back");
    // ours, changed: copied, the ready-made one and the other tone untouched
    t.try_on(Picked::ready("Crunch").unwrap());
    t.turn(8.0);
    let heard = t.now();
    let level = t.r().trying().unwrap().level_app;
    assert_eq!(t.h.p.rack.try_keep(&mut t.h.st, false), Some(0));
    assert_eq!(t.now(), heard);
    let tones = t.r().board.rig.as_ref().unwrap().tones.clone();
    assert_eq!((tones[0].sound.clone(), tones[0].edited), (None, true));
    assert_eq!(tones[0].level_app, level);
    assert!(!tones[1].edited);
    t.in_step("copied");
    assert_eq!(t.files().0[0], yours, "your own rig is what it was");
    assert_eq!(t.h.p.rack.try_keep(&mut t.h.st, false), None, "no trial");
}

/// "Use in this song" is for the song: every tone it has plays it, and one Undo has them all back.
#[test]
fn used_in_the_song_it_is_what_every_tone_of_it_plays() {
    for linked in [true, false] {
        let mut t = T::new(true);
        let was: Vec<Board> = (t.r().board.rig.as_ref().unwrap().tones.iter())
            .map(|x| x.board.clone())
            .collect();
        assert!(was.len() > 1);
        let r = t.mine("Edge of it");
        t.try_on(match linked {
            true => Picked::mine(&r),
            false => Picked::ready("Lead").unwrap(),
        });
        let heard = t.now();
        assert_eq!(t.h.p.rack.try_keep(&mut t.h.st, true), Some(0));
        t.in_step("used");
        let check = |t: &mut T| {
            for x in &t.r().board.rig.as_ref().unwrap().tones {
                assert!(rigs::same_but_level(&x.board, &heard), "{}", x.key);
            }
        };
        check(&mut t);
        // (one Undo has them all back; used again, it's still so when the song is next opened)
        t.h.p.rack.pick_undo(&mut t.h.st);
        for (x, w) in t.r().board.rig.as_ref().unwrap().tones.iter().zip(&was) {
            assert!(same_sound(&x.board, w), "{}", x.key);
        }
        t.try_on(match linked {
            true => Picked::mine(&r),
            false => Picked::ready("Lead").unwrap(),
        });
        t.h.p.rack.try_keep(&mut t.h.st, true);
        t.h.p.rack.reload_song(&t.h.st, None);
        check(&mut t);
    }
}

#[test]
fn a_song_with_no_tones_of_its_own_takes_the_trial_for_all_of_it() {
    for linked in [true, false] {
        let mut t = T::new(false);
        assert_eq!(t.source(), Source::Mine);
        let r = t.mine("Edge of it");
        let p = if linked {
            Picked::mine(&r)
        } else {
            Picked::ready("Lead").unwrap()
        };
        t.try_on(p);
        assert_eq!(t.r().trying().unwrap().tone, None);
        let heard = t.now();
        assert_eq!(t.h.p.rack.try_keep(&mut t.h.st, false), Some(0));
        assert_eq!(t.source(), Source::Song(0));
        assert!(rigs::same_but_level(&t.now(), &heard));
        t.in_step("used");
        // (read again, as when the song is next opened)
        t.h.p.rack.reload_song(&t.h.st, None);
        assert!(rigs::same_but_level(&t.now(), &heard));
        t.h.p.rack.pick_undo(&mut t.h.st);
    }
}

/// Outside a song there's nothing to try a rig over.
#[test]
fn a_trial_needs_a_song() {
    let mut t = T::new(true);
    t.r().song.sid.clear();
    let p = Picked::ready("Lead").unwrap();
    assert!(!t.h.p.rack.try_rig(&mut t.h.st, p));
    assert_eq!(t.source(), Source::Song(0));
}

/// The player is left with a trial on: the rig outside songs plays, the song has its own, the change is in Mine.
#[test]
fn leaving_while_trying_gives_back_what_was_there() {
    let mut t = T::new(true);
    let files = t.files();
    t.try_on(Picked::ready("Lead").unwrap());
    t.turn(9.0);
    t.h.p.board_leave(&mut t.h.st);
    assert!(t.r().trying().is_none());
    assert_eq!(t.files(), files);
    assert!(list(&t.h.st.userdata).iter().any(|r| r.draft.is_some()));
    let e = t.r().engine.clone().unwrap();
    let yours = pb::my_board(&t.h.st.config);
    assert!(same_sound(e.tone().board().unwrap(), &yours));
}

/// The old room's worst fault, for good: whatever is done, in whatever order, what's drawn is what sounds.
#[test]
fn the_stage_draws_the_board_the_engine_was_sent() {
    let mut t = T::new(true);
    let r = t.mine("Edge of it");
    let mut seed = 63u32;
    let mut roll = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) % n
    };
    let amps = ["amp_clean", "amp_lead", "amp_chime", "amp_modern"];
    for i in 0..160 {
        let b = t.now();
        let what = roll(14);
        let any = (!b.blocks.is_empty()).then(|| b.blocks[roll(b.blocks.len() as u32) as usize].uid);
        let amp = b.blocks.iter().find(|x| x.def().kind == Kind::Amp).map(|x| x.uid);
        let (r_, st) = (&mut t.h.p.rack, &mut t.h.st);
        match (what, any) {
            (0, _) => assert!(r_.try_rig(st, Picked::ready("Lead").unwrap())),
            (1, _) => assert!(r_.try_rig(st, Picked::mine(&r))),
            (2, _) => drop(r_.try_back(st)),
            (3, _) => drop(r_.try_keep(st, false)),
            (4, Some(u)) => r_.toggle_block(st, u),
            (5, Some(u)) => r_.without(st, Some(u)),
            (6, _) => r_.without(st, None),
            (7, _) => {
                // (compare, on and off)
                r_.board.audition = match r_.board.audition.take() {
                    Some(_) => None,
                    None => Some(b.renewed()),
                };
            }
            (8, _) => r_.undo_edit(st),
            (9, _) => r_.redo_edit(st),
            (10 | 11, _) => {
                if let Some(u) = amp {
                    let m = qrs_audio::board::catalog::find(amps[roll(4) as usize]).unwrap();
                    r_.change_piece(st, u, To::Model(m));
                }
            }
            (12, _) => r_.pick_undo(st),
            (13, Some(u)) => r_.move_block(st, u, 0),
            _ => {}
        }
        t.in_step(&format!("step {i}, {what}"));
    }
}
