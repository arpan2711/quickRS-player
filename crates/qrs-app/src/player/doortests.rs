//! The doors between a song and the amp room, on the real player (P63.7): the song waits at its bar and goes on from it,
//! with its own rig; and "Keep this sound" on Song complete.

use std::time::{Duration, Instant};

use eframe::egui::{self, Key};
use qrs_audio::board::Board;
use serde_json::{Value, json};

use super::PlayerReq;
use super::board::Pick;
use super::board::keep::Line;
use super::held::{BarCount, FADE};
use super::scenarios::H;
use crate::app::app_doors::{song_again, song_room};
use crate::room::RoomView;
use crate::room::bench::{self, Picked};
use crate::room::door::Door;
use crate::room::rigs::same_sound;
use crate::soundlinks;

fn tone(key: &str, amp: &str) -> qrs_formats::rig::RigTone {
    let v = json!({"Key": key, "GearList": {
        "Amp": {"Key": amp, "KnobValues": {}}, "Cabinet": {"Key": "Cab_Marshall1960a_57_Edge"}}});
    qrs_formats::rig::RigTone::from_json(&v).unwrap()
}

/// The player on a song with a clean and a lead tone, its rig what's heard.
fn with_rigs() -> H {
    let mut arr = super::scenarios::part();
    arr.rig = vec![tone("S_clean", "Amp_TW22"), tone("S_lead", "Amp_MarshallJCM800")];
    arr.base_tone = "S_clean".into();
    let mut h = H::with_part(|_| {}, arr);
    h.st.config.set("tone_v2", "board");
    h.p.board_update(&mut h.st);
    h
}

/// Into the room, the song's fade over.
fn into(h: &mut H) -> RoomView {
    let r = song_room(&mut h.st, &mut h.p, None);
    let until = Instant::now() + Duration::from_secs(5);
    while h.p.held_tick() {
        assert!(Instant::now() < until, "the fade ends");
        std::thread::sleep(Duration::from_millis(5));
    }
    r
}

fn out(h: &mut H, mut r: RoomView) {
    r.leave(&mut h.st);
    song_again(&mut h.st, &mut h.p, &r, Duration::ZERO);
}

#[test]
fn the_song_waits_at_its_bar_and_goes_on_from_there_after_one_bar() {
    let mut h = with_rigs();
    h.settle();
    h.tick(20.0 - h.now() + 2.6); // (a bar is four seconds: in the sixth)
    assert!(h.playing());
    h.played_to(h.now(), (8.0, 9.5));
    let score = (h.p.scorer.score(), h.p.scorer.streak, h.p.scorer.best_streak);
    let volume = h.p.transport.volume();
    let r = into(&mut h);
    assert!(!h.playing() && !h.counting());
    assert_eq!(h.p.transport.volume(), volume, "its own volume again");
    assert_eq!(
        (r.bar, r.door.back().as_str()),
        (Some(6), "Back to Synthetic, bar 6")
    );
    out(&mut h, r);
    assert!(h.counting() && !h.playing());
    assert!((h.now() - 20.0).abs() < 0.05, "{}", h.now());
    assert_eq!(h.toast(), "Bar 6");
    h.tick(3.8);
    assert!(h.counting());
    h.tick(0.4);
    assert!(h.playing());
    assert_eq!(
        (h.p.scorer.score(), h.p.scorer.streak, h.p.scorer.best_streak),
        score
    );
}

#[test]
fn a_paused_song_stays_paused_where_it_was() {
    let mut h = with_rigs();
    h.settle();
    h.tick(6.0);
    h.p.transport.pause();
    let at = h.now();
    let r = into(&mut h);
    out(&mut h, r);
    h.tick(1.0);
    assert!(!h.playing() && !h.counting());
    assert!((h.now() - at).abs() < 1e-6);
}

/// With the player's own count-in off the song just goes on.
#[test]
fn with_the_count_in_off_the_song_goes_on_at_once() {
    let mut h = with_rigs();
    h.settle();
    h.tick(6.0);
    h.p.countdown_on = false;
    let r = into(&mut h);
    out(&mut h, r);
    assert!(h.playing() && !h.counting());
}

#[test]
fn a_songs_sound_goes_down_in_a_quarter_of_a_second() {
    let mut h = with_rigs();
    h.settle();
    h.tick(6.0);
    let v = h.p.transport.volume();
    let _r = song_room(&mut h.st, &mut h.p, None);
    let t = Instant::now();
    std::thread::sleep(Duration::from_millis(60));
    assert!(h.p.held_tick());
    if t.elapsed() < FADE {
        let now = h.p.transport.volume();
        assert!(h.playing() && now < v && now > 0.0, "{now} of {v}");
    }
}

#[test]
fn one_bar_is_counted_by_its_beats() {
    let of = |secs, beats, speed| {
        let c = BarCount::of(secs, beats, speed);
        (c.beats, (c.secs() * 100.0).round() / 100.0)
    };
    assert_eq!(of(2.0, 4, 1.0), (4, 2.0));
    assert_eq!(of(2.0, 4, 0.5), (4, 4.0), "as slow as it's practised");
    assert_eq!(of(8.0, 4, 1.0), (2, 4.0), "half of a very long one");
    assert_eq!(of(0.9, 3, 1.0), (6, 1.8), "two of a very short one");
    let c = BarCount::of(2.0, 4, 1.0);
    assert_eq!((c.number(2.0), c.number(1.4), c.number(0.01)), (4, 3, 1));
}

/// F3 and the Rig card's key ask for the room; the song goes on till it's there.
#[test]
fn f3_asks_for_the_room() {
    let mut h = with_rigs();
    h.key(Key::F3);
    assert!(matches!(h.p.reqs[..], [PlayerReq::Room]));
}

/// journey.md: the player is handed the song's own pick, never yours, whatever was tried.
#[test]
fn leaving_while_trying_gives_the_player_the_songs_rig() {
    let mut h = with_rigs();
    h.settle();
    let (own, pick) = (h.p.rack.board_now(&h.st), h.p.rack.board.pick);
    let mut r = into(&mut h);
    assert!(r.rack.try_rig(&mut h.st, Picked::ready("Metal").unwrap()));
    out(&mut h, r);
    assert!(h.p.rack.trying().is_none());
    assert_eq!(h.p.rack.board.pick, pick);
    assert!(same_sound(&h.p.rack.board_now(&h.st), &own));
    let heard = h.p.rack.engine().unwrap().tone();
    assert!(
        same_sound(heard.board().expect("a rig"), &own),
        "and it's what sounds"
    );
    assert_eq!(h.toast(), "Bar 1");
}

/// A trial begun on the Rig card is on trial in the room too, and a rig the song uses from there on is said.
#[test]
fn a_rig_the_song_uses_from_now_on_is_said() {
    let mut h = with_rigs();
    h.settle();
    assert!(h.p.rack.try_rig(&mut h.st, Picked::ready("Metal").unwrap()));
    let mut r = into(&mut h);
    assert_eq!(r.rack.trying().map(|t| t.bench.name.as_str()), Some("Metal"));
    assert!(r.rack.try_keep(&mut h.st, false).is_some());
    out(&mut h, r);
    assert!(h.toast().starts_with("Now playing "), "{}", h.toast());
    let amp = |b: &Board| b.first(qrs_audio::board::Kind::Amp).map(|i| b.blocks[i].def().id);
    assert_eq!(
        amp(&h.p.rack.board_now(&h.st)),
        amp(&Picked::ready("Metal").unwrap().board)
    );
}

#[test]
fn the_player_goes_on_with_the_songs_own_pick() {
    use crate::app::app_doors::pick_back;
    let (mine, one, two) = (Some(Pick::Mine), Some(Pick::Tone(0)), Some(Pick::Tone(1)));
    assert_eq!(pick_back(None, mine), None, "following stays following");
    assert_eq!(pick_back(one, mine), one);
    assert_eq!(pick_back(one, two), two);
    assert_eq!(pick_back(mine, mine), mine, "it was playing yours already");
}

/// Another rig put on from the Rig card: the one you'd changed waits in Mine.
#[test]
fn a_changed_rig_put_away_on_the_rig_card_waits_in_mine() {
    let mut h = with_rigs();
    h.settle();
    let amp = {
        let b = h.p.rack.board_now(&h.st);
        b.blocks[b.first(qrs_audio::board::Kind::Amp).unwrap()]
    };
    let k = amp.def().knobs.iter().position(|k| k.clamp(7.5) == 7.5).unwrap();
    h.p.rack.set_knob(&mut h.st, amp.uid, k, 9.0);
    h.p.rack.board_commit(&mut h.st);
    let mine = h.p.rack.board_now(&h.st);
    h.p.rack.put_starter(&mut h.st, "Metal");
    let list = bench::list(&h.st.userdata);
    let kept: Vec<_> = list.iter().filter(|r| r.draft.is_some()).collect();
    assert_eq!(
        kept.len(),
        1,
        "{:?}",
        list.iter().map(|r| &r.name).collect::<Vec<_>>()
    );
    assert!(same_sound(&crate::room::rigs::scene_of(kept[0], 0), &mine));
}

/// Song complete: the rig that was heard goes to your rigs in one press. The song isn't linked to it, no page changes.
#[test]
fn keep_this_sound_copies_the_rig_and_leaves_the_song_alone() {
    let mut h = with_rigs();
    h.settle();
    let of_song = |h: &H| -> Vec<Option<Value>> {
        ["rigs", "rig_sounds"]
            .map(|m| h.st.userdata.other.get(m).cloned())
            .into()
    };
    let (before, heard) = (of_song(&h), h.p.rack.board_now(&h.st));
    let Some(Line::Offer(name)) = h.p.rack.keep_line(&h.st) else {
        panic!("it's offered")
    };
    assert!(name.starts_with("Song's own"), "{name}");
    h.act("keep_sound");
    let list = bench::list(&h.st.userdata);
    assert_eq!(
        list.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["Synthetic, lead"]
    );
    assert!(list[0].draft.is_none() && same_sound(&crate::room::rigs::scene_of(&list[0], 0), &heard));
    assert_eq!(of_song(&h), before, "the song plays its own");
    assert_eq!(h.p.rack.keep_line(&h.st), Some(Line::Kept));
    assert!(h.p.reqs.is_empty());
    // pressed again it does nothing; the next time the song ends there's nothing to offer
    h.act("keep_sound");
    assert_eq!(bench::list(&h.st.userdata).len(), 1);
    h.p.rack.pick_tone(&mut h.st, Pick::Tone(1));
    assert!(
        matches!(h.p.rack.keep_line(&h.st), Some(Line::Offer(_))),
        "another of its tones"
    );
    h.p.rack.pick_tone(&mut h.st, Pick::Tone(0));
    assert_eq!(h.p.rack.keep_line(&h.st), None);
}

#[test]
fn keep_this_sound_is_only_for_a_rig_you_dont_have() {
    let mut h = with_rigs();
    h.settle();
    // one of yours, whatever it's called here
    let board = h.p.rack.board_now(&h.st);
    soundlinks::save_sound(&mut h.st.userdata, "Sunday", &board, None, false).unwrap();
    assert_eq!(h.p.rack.keep_line(&h.st), None);
    // As is and the amp's presets are no rig
    let mut h = with_rigs();
    assert!(h.p.rack.keep_line(&h.st).is_some());
    h.p.rack
        .engine()
        .unwrap()
        .set_tone(qrs_audio::tone::ToneSpec::AsIs);
    assert_eq!(h.p.rack.keep_line(&h.st), None);
}

/// A song that is closed while it waits leaves nothing behind.
#[test]
fn a_song_closed_while_it_waits_has_its_volume_again() {
    let mut h = with_rigs();
    h.settle();
    h.tick(5.0);
    let v = h.p.transport.volume();
    let _r = song_room(&mut h.st, &mut h.p, Some(Door::Settings("tone")));
    std::thread::sleep(Duration::from_millis(40));
    h.p.held_tick();
    h.p.held_drop();
    assert!(!h.playing());
    assert_eq!(h.p.transport.volume(), v);
}

/// Where the words `s` are painted.
fn at(shapes: &[egui::epaint::ClippedShape], s: &str) -> Option<egui::Rect> {
    fn walk(x: &egui::Shape, s: &str, out: &mut Option<egui::Rect>) {
        match x {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, s, out)),
            egui::Shape::Text(t) if t.galley.text().contains(s) => {
                *out = Some(egui::Rect::from_min_size(t.pos, t.galley.size()));
            }
            _ => {}
        }
    }
    let mut out = None;
    shapes.iter().for_each(|c| walk(&c.shape, s, &mut out));
    out
}

/// The line is on the card at every size, with best runs over it or with none, and says what the press did.
#[test]
fn song_complete_has_the_line_that_keeps_the_sound() {
    for (w, tall) in [(980.0f32, 574.0f32), (1600.0, 900.0), (2560.0, 1440.0)] {
        for scored in [false, true] {
            let mut h = with_rigs();
            h.settle();
            h.strum(0.0, 64.0);
            let d = h.p.transport.duration();
            h.tick(d - h.now() + 1.0);
            assert!(h.p.summary_up() && !h.p.unheard());
            h.p.result_scored = scored;
            if scored {
                let runs: Vec<Value> = (0..5)
                    .map(|i| json!({"score": 900 - 100 * i, "acc": 0.9 - 0.1 * f64::from(i), "at": 1e9}))
                    .collect();
                let of = h.st.userdata.scores.entry(h.p.ids[0].clone()).or_default();
                of.insert("lead".into(), json!({"top": runs}));
            }
            qrs_ui::text::install(&h.st.ctx);
            let scale = (w / 1400.0).min(tall / 820.0).clamp(0.7, 2.2);
            h.st.ctx.set_zoom_factor(scale);
            let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, tall) / scale);
            let ctx = h.st.ctx.clone();
            let mut time = 0.0;
            let mut draw = |h: &mut H, events: Vec<egui::Event>| {
                time += 0.05;
                let input = egui::RawInput {
                    screen_rect: Some(area),
                    time: Some(time),
                    events,
                    ..Default::default()
                };
                qrs_ui::units::with_scale(f64::from(scale), || {
                    let mut out = ctx.run_ui(input, |ui| h.p.draw_summary(ui, &h.st, area));
                    out.textures_delta.clear();
                    out.shapes
                })
            };
            let shapes = draw(&mut h, Vec::new());
            let r = at(&shapes, "Keep this sound").expect("the line");
            let what = format!("{w}x{tall}, scored {scored}: {r:?}");
            assert!(area.contains_rect(r), "{what}");
            assert!(at(&shapes, "Sound: Song's own").is_some(), "{what}");
            let again = at(&shapes, "Play again").expect("its keys");
            assert!(
                r.max.y < again.min.y && again.max.y < area.max.y,
                "{what}, {again:?}"
            );
            let pos = r.center();
            let press = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            draw(&mut h, vec![egui::Event::PointerMoved(pos)]);
            draw(&mut h, vec![egui::Event::PointerMoved(pos)]);
            draw(&mut h, vec![press(true)]);
            draw(&mut h, vec![press(false)]);
            assert_eq!(h.p.acts, ["keep_sound"], "{what}");
            for a in std::mem::take(&mut h.p.acts) {
                h.act(&a);
            }
            let shapes = draw(&mut h, Vec::new());
            assert!(at(&shapes, "Kept in your rigs").is_some() && at(&shapes, "Open").is_some());
            assert!(h.p.summary_up(), "and the card is still there");
        }
    }
}
