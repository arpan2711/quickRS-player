//! The Rig tile driven through real egui frames on the player (P56.4): the Save key, the name field, the list of
//! sounds, the tone held while it's in use, and what each writes to userdata.json and config.json.

use egui::{Modifiers, PointerButton, RawInput};
use qrs_formats::model::ToneChange;
use qrs_formats::rig::RigTone;
use serde_json::Value;

use super::savechip::{Act, Around, Busy, LIT, Naming, Plays, Typed, acts_for, holds, lit};
use super::*;
use crate::player::scenarios::H;
use crate::room::rigs;
use crate::soundlinks::{self, ANY_TONE};

fn tone(key: &str, desc: &str, amp: &str) -> RigTone {
    let v: Value = serde_json::from_str(&format!(
        r#"{{"Key":"{key}","ToneDescriptors":["$[1]{desc}"],"GearList":{{"Amp":{{"Key":"{amp}","KnobValues":{{}}}},"Cabinet":{{"Key":"Cab_Marshall1960a_57_Edge"}}}}}}"#
    ))
    .unwrap();
    RigTone::from_json(&v).unwrap()
}

/// The amp's first real dial (some have a channel switch first, 0 or 1).
fn dial(amp: &qrs_audio::board::Block) -> usize {
    let dials = amp.def().knobs.iter();
    dials.clone().position(|k| k.clamp(7.5) == 7.5).expect("a dial")
}

/// The player on a song with a clean tone, and a lead tone from 30 s; or on one with no tones of its own.
struct Tile {
    h: H,
    time: f64,
}

impl Tile {
    fn new(tones: bool) -> Tile {
        let mut arr = qrs_formats::Arrangement::new("Lead");
        arr.song_length = 60.0;
        if tones {
            arr.rig = vec![
                tone("Song_clean", "CLEAN", "Amp_TW22"),
                tone("Song_lead", "LEAD", "Amp_MarshallJCM800"),
            ];
            arr.base_tone = "Song_clean".into();
            arr.tones = vec![ToneChange {
                time: 30.0,
                name: "Song_lead".into(),
            }];
        }
        let h = H::with_part(|_| {}, arr);
        qrs_ui::text::install(&h.st.ctx);
        let mut t = Tile { h, time: 0.0 };
        t.h.p.rack_sync();
        t.h.st.config.set("tone_v2", "board");
        let e = t.h.p.rack.engine.clone().expect("an engine");
        e.set_tone(ToneSpec::Board {
            board: Board::default(),
        });
        t.frame(Vec::new());
        t.frame(Vec::new());
        t
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 60.0;
        let ctx = self.h.st.ctx.clone();
        ctx.begin_pass(RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 900.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        });
        let (p, st) = (&mut self.h.p, &mut self.h.st);
        p.board_update(st);
        egui::Area::new(egui::Id::new("tile-test"))
            .fixed_pos(Pos2::ZERO)
            .show(&ctx, |ui| {
                ui.set_min_size(vec2(900.0, 900.0));
                p.draw_board_tile(ui, st, 100.0, 100.0, 420.0, false);
            });
        ctx.end_pass().textures_delta.clear();
    }

    fn spot(&self, name: &str) -> Option<Pos2> {
        self.h
            .p
            .rack
            .board
            .spots
            .last
            .get(name)
            .map(|&(x, y)| pos2(x as f32, y as f32))
    }

    fn click(&mut self, name: &str) {
        let pos = self.spot(name).unwrap_or_else(|| {
            panic!(
                "no {name} on the tile: {:?}",
                self.h.p.rack.board.spots.last.keys()
            )
        });
        let b = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![b(true)]);
        self.frame(vec![b(false)]);
        self.frame(Vec::new());
    }

    /// Off the tile.
    fn away(&mut self) {
        self.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
        self.frame(Vec::new());
    }

    fn at(&mut self, secs: f64) {
        self.h.p.transport.hold(Some(secs));
        self.frame(Vec::new());
        self.frame(Vec::new());
    }

    /// Turn the amp's gain, as a drag does, and let go.
    fn turn(&mut self, to: f32) {
        let (r, st) = (&mut self.h.p.rack, &mut self.h.st);
        let b = r.board_now(st);
        let amp = b
            .blocks
            .iter()
            .find(|x| x.def().kind == Kind::Amp)
            .expect("an amp");
        r.set_knob(st, amp.uid, dial(amp), to);
        r.board_commit(st);
        self.frame(Vec::new());
        self.frame(Vec::new());
    }

    fn gain(&mut self) -> f32 {
        let b = self.h.p.rack.board_now(&self.h.st);
        let amp = b.blocks.iter().find(|x| x.def().kind == Kind::Amp).unwrap();
        amp.v[dial(amp)]
    }

    fn plays(&mut self) -> Plays {
        self.h.p.rack.plays(&self.h.st)
    }

    fn type_name(&mut self, s: &str) {
        self.h.p.handle(&mut self.h.st, &Event::Text(s.into()));
        self.h.key(Key::Enter);
        self.frame(Vec::new());
        self.frame(Vec::new());
    }

    fn sid(&self) -> String {
        self.h.p.rack.song.sid.clone()
    }

    fn link(&self, tone: &str) -> Option<String> {
        soundlinks::linked(&self.h.st.userdata, &self.sid(), "Lead", tone)
    }

    fn change(&self, tone: &str) -> bool {
        soundlinks::entry(&self.h.st.userdata, "rigs", &self.sid(), "Lead", tone).is_some()
    }

    fn names(&self) -> Vec<String> {
        rigs::saved(&self.h.st.userdata)
            .into_iter()
            .map(|r| r.name)
            .collect()
    }

    /// The song opened again, as it's kept.
    fn reopen(&mut self) {
        self.h.p.rack.reload_song(&self.h.st, None);
        self.frame(Vec::new());
        self.frame(Vec::new());
    }
}

fn sound(name: &str, edited: bool) -> Plays {
    Plays::Sound {
        name: name.into(),
        edited,
        missing: 0,
    }
}

#[test]
fn the_keys_follow_what_plays() {
    let none = Around::default();
    let undo = Around {
        can_undo: true,
        ..none
    };
    // nothing to save: no keys
    assert!(acts_for(&Plays::Own, none).is_empty());
    assert!(acts_for(&Plays::Own, undo).is_empty());
    assert!(acts_for(&sound("A", false), undo).is_empty());
    assert!(acts_for(&Plays::Starter("Clean".into()), none).is_empty());
    // a changed song tone, or your own board: a new name; a changed sound: over it, or a new one
    assert_eq!(acts_for(&Plays::Changed, undo), [Act::Undo, Act::SaveAs]);
    assert_eq!(acts_for(&Plays::Yours, none), [Act::SaveAs]);
    assert_eq!(
        acts_for(&sound("A", true), undo),
        [Act::Undo, Act::SaveAs, Act::Save]
    );
    // playing our models for captures that aren't here: never over the sound
    let missing = Plays::Sound {
        name: "A".into(),
        edited: true,
        missing: 1,
    };
    assert_eq!(acts_for(&missing, none), [Act::SaveAs]);
    // a sound just picked can be taken back; one just saved from your board can go on the song
    let a = Around {
        picked: true,
        saved: true,
        over_song: true,
        ..none
    };
    assert_eq!(acts_for(&sound("A", false), a), [Act::Undo]);
    assert_eq!(
        acts_for(&sound("A", false), Around { picked: false, ..a }),
        [Act::UseHere]
    );
    // lit for a while after an edit, then quiet; never with nothing to save
    let s = Duration::from_secs;
    assert!(lit(true, Some(s(1))) && lit(true, Some(LIT - s(1))));
    assert!(!lit(true, Some(LIT)) && !lit(true, None) && !lit(false, Some(s(1))));
}

#[test]
fn the_tile_holds_its_tone_while_it_is_in_use() {
    let b = Busy::default();
    let s = |n| Some(Duration::from_secs(n));
    assert!(!holds(b));
    assert!(holds(Busy { control: true, ..b }));
    assert!(holds(Busy { open: true, ..b }));
    // the pointer over the tile: only just after an edit
    let over = Busy {
        pointer_over: true,
        ..b
    };
    assert!(!holds(over));
    assert!(holds(Busy {
        since_edit: s(3),
        ..over
    }));
    assert!(!holds(Busy {
        since_edit: s(4),
        ..over
    }));
    assert!(!holds(Busy {
        since_edit: s(1),
        ..b
    }));
}

#[test]
fn the_name_field_takes_every_key() {
    let key = |key, pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let ctx = egui::Context::default();
    let mut n = Naming::offer("Song lead".into());
    // typing over the name offered
    assert_eq!(n.key(&ctx, &Event::Text("W".into())), Typed::Yes);
    assert_eq!(n.text, "W");
    // the player's own keys do nothing but type
    for k in [Key::Space, Key::S, Key::R, Key::F1, Key::PageUp] {
        assert_eq!(n.key(&ctx, &key(k, true)), Typed::Yes);
        assert_eq!(n.key(&ctx, &key(k, false)), Typed::Yes);
    }
    assert_eq!(n.text, "W");
    assert_eq!(n.key(&ctx, &Event::Text(" x".into())), Typed::Yes);
    assert_eq!(n.key(&ctx, &key(Key::Backspace, true)), Typed::Yes);
    assert_eq!(n.text, "W ");
    n.key(&ctx, &Event::Text("y".repeat(60)));
    assert_eq!(n.text.chars().count(), soundlinks::NAME_MAX);
    assert_eq!(n.key(&ctx, &key(Key::Enter, true)), Typed::Enter);
    assert_eq!(n.key(&ctx, &key(Key::Escape, true)), Typed::Cancel);
    assert_eq!(n.key(&ctx, &Event::PointerGone), Typed::No);
    // an arrow first keeps the name offered, to add to it
    let mut n = Naming::offer("Song lead".into());
    n.key(&ctx, &key(Key::End, true));
    n.key(&ctx, &Event::Text("2".into()));
    assert_eq!(n.text, "Song lead2");
    // Backspace on it clears it
    let mut n = Naming::offer("Song lead".into());
    n.key(&ctx, &key(Key::Backspace, true));
    assert_eq!(n.text, "");
}

#[test]
fn a_changed_song_tone_is_saved_named_and_back_next_time() {
    let mut t = Tile::new(true);
    assert_eq!(t.plays(), Plays::Own);
    assert!(t.spot("saveas").is_none());
    let own = t.gain();
    t.turn(8.5);
    // the key is there, lit, and nothing else happened: the keys are still the song's
    assert_eq!(t.plays(), Plays::Changed);
    assert!(t.spot("saveas").is_some() && t.spot("lit").is_some());
    assert!(t.h.p.rack.board.naming.is_none());
    let ev = Event::Text("x".into());
    assert!(!t.h.p.board_key(&mut t.h.st, &ev));
    assert!(t.change("Song_clean") && t.names().is_empty());
    // named
    t.click("saveas");
    let offered = t.h.p.rack.board.naming.clone().expect("the name field");
    assert_eq!(offered.text, "Synthetic clean");
    t.type_name("Warm one");
    assert_eq!(t.names(), ["Warm one"]);
    assert_eq!(t.link("Song_clean").as_deref(), Some("Warm one"));
    assert!(!t.change("Song_clean"), "the change is the sound now");
    assert_eq!(t.link("Song_lead"), None);
    assert_eq!(t.plays(), sound("Warm one", false));
    assert!(t.spot("saveas").is_none());
    // opened again: the tone is on the sound; the other tone is RS's
    t.reopen();
    assert_eq!(t.plays(), sound("Warm one", false));
    assert_eq!(t.gain(), 8.5);
    t.away();
    t.at(40.0);
    assert_eq!(t.plays(), Plays::Own);
    t.at(5.0);
    // changed again: Save writes over it
    t.turn(3.0);
    assert_eq!(t.plays(), sound("Warm one", true));
    assert!(t.spot("save").is_some() && t.spot("saveas").is_some());
    t.click("save");
    assert_eq!(t.names(), ["Warm one"]);
    assert_eq!(t.plays(), sound("Warm one", false));
    t.reopen();
    assert_eq!(t.gain(), 3.0);
    // the song's own tone back, and Undo
    t.click("sounds");
    t.click("row-own");
    assert_eq!((t.plays(), t.gain()), (Plays::Own, own));
    assert!(t.link("Song_clean").is_none() && !t.change("Song_clean"));
    t.click("undo");
    assert_eq!(t.plays(), sound("Warm one", false));
    assert_eq!(t.gain(), 3.0);
}

#[test]
fn a_name_that_is_taken_asks_before_it_replaces() {
    let mut t = Tile::new(true);
    t.turn(8.0);
    t.click("saveas");
    t.type_name("Mine");
    t.turn(2.0);
    t.click("saveas");
    t.type_name("mine");
    let n = t.h.p.rack.board.naming.clone().expect("still asking");
    assert_eq!(n.taken.as_deref(), Some("Mine"));
    t.reopen();
    assert_eq!(t.plays(), sound("Mine", true));
    assert!(t.h.p.rack.board.naming.is_none(), "closed with the song");
    t.turn(1.0);
    t.click("saveas");
    t.type_name("MINE");
    t.h.key(Key::Enter);
    t.frame(Vec::new());
    assert_eq!(t.names(), ["Mine"]);
    assert_eq!(t.plays(), sound("Mine", false));
}

#[test]
fn the_tone_in_use_stays_until_the_pointer_leaves() {
    let mut t = Tile::new(true);
    t.click("sounds");
    t.at(40.0);
    assert!(t.h.p.rack.board.holding);
    assert_eq!(t.h.p.rack.board.song_tone, 0);
    // the list closed: the song's tone again
    t.h.key(Key::Escape);
    t.frame(Vec::new());
    t.frame(Vec::new());
    assert!(!t.h.p.rack.board.holding);
    assert_eq!(t.h.p.rack.board.song_tone, 1);
    // an edit, the pointer still over the tile
    let over = t.spot("sounds").unwrap();
    t.frame(vec![Event::PointerMoved(over)]);
    t.turn(9.0);
    t.at(5.0);
    assert_eq!(t.h.p.rack.board.song_tone, 1);
    t.away();
    assert_eq!(t.h.p.rack.board.song_tone, 0);
    assert_eq!(t.plays(), Plays::Own);
    // the change is kept, and there to save when its tone is shown
    assert!(t.change("Song_lead"));
    t.click("tone-1");
    assert_eq!(t.plays(), Plays::Changed);
    assert!(t.spot("saveas").is_some() && t.spot("lit").is_none());
}

#[test]
fn the_list_puts_a_sound_on_the_tone_shown() {
    let mut t = Tile::new(true);
    t.turn(8.0);
    t.click("saveas");
    t.type_name("One");
    // on every tone
    t.click("sounds");
    t.click("every");
    assert_eq!(t.link("Song_lead").as_deref(), Some("One"));
    t.click("undo");
    assert_eq!(t.link("Song_lead"), None);
    assert_eq!(t.link("Song_clean").as_deref(), Some("One"));
    // a starter: your change to the tone, never over the sound it was on
    let was = t.h.p.rack.board_now(&t.h.st);
    let (r, st) = (&mut t.h.p.rack, &mut t.h.st);
    r.put_starter(st, "Metal");
    assert_eq!(t.plays(), Plays::Changed);
    assert!(t.link("Song_clean").is_none());
    t.frame(Vec::new());
    t.frame(Vec::new());
    t.click("undo");
    assert_eq!(t.plays(), sound("One", false));
    // (its level is quickRS's, evened once it's measured: D922)
    let mut now = t.h.p.rack.board_now(&t.h.st);
    now.level_db = was.level_db;
    assert!(rigs::same_sound(&now, &was));
}

#[test]
fn your_own_board_is_saved_and_put_on_the_song() {
    for tones in [true, false] {
        let mut t = Tile::new(tones);
        if tones {
            t.click("tone-2");
        }
        assert_eq!(t.plays(), Plays::Starter(rigs::starters()[0].0.into()));
        t.turn(7.5);
        assert_eq!(t.plays(), Plays::Yours);
        t.click("saveas");
        t.type_name("Gig");
        assert_eq!(t.plays(), sound("Gig", false));
        assert!(t.link("Song_clean").is_none(), "the song is as it was");
        assert_eq!(
            rigs::RoomState::load(&t.h.st.config).rig.as_deref(),
            Some("Gig"),
            "the amp room opens on it"
        );
        t.click("usehere");
        if tones {
            assert_eq!(t.link("Song_clean").as_deref(), Some("Gig"));
            assert_eq!(t.link("Song_lead").as_deref(), Some("Gig"));
            assert!(pb::follow(&t.h.st.config));
        } else {
            assert_eq!(t.link(ANY_TONE).as_deref(), Some("Gig"));
        }
        t.reopen();
        assert_eq!((t.plays(), t.gain()), (sound("Gig", false), 7.5));
        // changed on the song only: your own board isn't
        t.turn(1.5);
        assert_eq!(t.plays(), sound("Gig", true));
        t.click(if tones { "tone-2" } else { "tone-1" });
        assert_eq!((t.plays(), t.gain()), (sound("Gig", false), 7.5));
        t.click("tone-0");
        // saved over: your own board, on the same sound, goes along
        t.click("save");
        t.click(if tones { "tone-2" } else { "tone-1" });
        assert_eq!((t.plays(), t.gain()), (sound("Gig", false), 1.5));
        t.click("tone-0");
        // off again
        t.click("sounds");
        t.click("row-own");
        if tones {
            assert_eq!(t.plays(), Plays::Own);
        } else {
            assert!(t.h.p.rack.board.rig.is_none() && t.link(ANY_TONE).is_none());
            t.click("undo");
            assert_eq!(t.link(ANY_TONE).as_deref(), Some("Gig"));
        }
    }
}

#[test]
fn the_starter_pills_give_your_board_back() {
    let mut t = Tile::new(false);
    t.turn(7.5);
    t.click("tone-2");
    assert_eq!(t.plays(), Plays::Starter("Crunch".into()));
    t.click("tone-3");
    assert_eq!(t.plays(), Plays::Starter("Lead".into()));
    // BACK: what was there before the first of them
    t.click("tone-0");
    assert_eq!((t.plays(), t.gain()), (Plays::Yours, 7.5));
}

/// P63.7: the way to the amp room is a word key on the card, and what was being turned is kept first.
#[test]
fn change_this_sound_asks_for_the_room() {
    let mut t = Tile::new(true);
    t.turn(7.5);
    t.click("change");
    assert!(matches!(t.h.p.reqs[..], [crate::player::PlayerReq::Room]));
    assert_eq!(t.gain(), 7.5);
}

/// D1112: Clean picked in Settings plays in the song too, and the card has the way to the song's own tone and back.
/// Only those two are offered; the tone outside songs is never lost.
#[test]
fn a_song_on_another_tone_offers_its_own_and_goes_back() {
    let clean = |t: &Tile| crate::tones::name_of(&t.h.p.rack.engine.as_ref().unwrap().tone()) == "clean";
    let picked = |t: &Tile| t.h.st.config.str("tone_v2", "");
    let mut t = Tile::new(true);
    let spec = crate::tones::spec_for(&t.h.st.config, "clean");
    crate::tones::store(&mut t.h.st.config, &spec);
    t.h.p.rack.tone_picked(&mut t.h.st);
    t.frame(Vec::new());
    assert!(clean(&t));
    // the list: two rows, by mouse
    t.click("sounds");
    assert!(t.spot("row-own").is_some() && t.spot("row-outside").is_some() && t.spot("room").is_none());
    t.click("row-own");
    assert!(!clean(&t));
    assert_eq!((t.plays(), picked(&t).as_str()), (Plays::Own, "clean"));
    assert_eq!(t.gain(), {
        let i = t.h.p.rack.board.rig.as_ref().unwrap().tones[0].board.clone();
        let amp = i.blocks.iter().find(|x| x.def().kind == Kind::Amp).unwrap();
        amp.v[dial(amp)]
    });
    // the engine has the song's board, and follows its lead tone
    let on = |t: &mut Tile| {
        let b = t.h.p.rack.board_now(&t.h.st);
        assert_eq!(
            t.h.p.rack.engine.as_ref().unwrap().tone(),
            ToneSpec::Board { board: b }
        );
    };
    on(&mut t);
    t.away();
    t.at(31.0);
    assert_eq!(t.h.p.rack.board.song_tone, 1);
    on(&mut t);
    // the song is left: Clean in the menus; the next song (or part) plays its own
    t.h.p.board_leave(&mut t.h.st);
    assert!(clean(&t));
    t.h.p.rack.board.rig_for.clear();
    t.frame(Vec::new());
    assert!(!clean(&t));
    // back to Clean from the full list; then the song's own by the keys alone
    t.click("sounds");
    t.click("row-outside");
    assert!(clean(&t) && !crate::tones::songs_own(&t.h.st.config));
    t.h.p.rack.sounds_toggle();
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let (r, st) = (&mut t.h.p.rack, &mut t.h.st);
    assert!(!r.board_key(st, &key(Key::P)), "the song's keys stay the song's");
    assert!(r.board_key(st, &key(Key::ArrowUp)) && r.board_key(st, &key(Key::Enter)));
    assert!(!clean(&t) && !t.h.p.rack.sounds_open());
    // YOURS and FOLLOW in this song leave what songs play alone
    let (r, st) = (&mut t.h.p.rack, &mut t.h.st);
    r.set_follow(st, false);
    assert!(matches!(r.board.pick, Some(Pick::Mine)) && crate::tones::songs_own(&st.config));
    r.set_follow(st, true);
    // another tone picked (T, Settings): in songs too
    crate::tones::store(&mut st.config, &spec);
    r.tone_picked(st);
    assert!(clean(&t));
}

/// A song with no tones of its own keeps the tone picked, whatever songs play.
#[test]
fn a_song_without_tones_plays_the_tone_picked() {
    let mut t = Tile::new(false);
    let spec = crate::tones::spec_for(&t.h.st.config, "crunch");
    crate::tones::store(&mut t.h.st.config, &spec);
    crate::tones::set_songs_own(&mut t.h.st.config, true);
    t.h.p.rack.board.rig_for.clear();
    t.frame(Vec::new());
    assert_eq!(t.h.p.rack.engine.as_ref().unwrap().tone(), spec);
}
