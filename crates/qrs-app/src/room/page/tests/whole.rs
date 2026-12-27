//! The room round its page (P63.12): a song's tones and their levels in it, Hear guitar over it, its pictures, its words.

use qrs_audio::board::level;

use super::*;
use crate::pedalboard::ToneSlot;
use crate::player::board::{Pick, SongCtx};

/// A two-tone song of its own (its notes from fret `fret`: nothing of it measured before), opened on its first tone.
fn fresh_song(d: &mut Desk, name: &str, fret: i32, guitar: Option<f32>) {
    let mut arr = qrs_formats::Arrangement::new("Lead");
    arr.rig = vec![
        songs::tone(&format!("{name}_clean"), "Amp_TW22"),
        songs::tone(&format!("{name}_dist"), "Amp_MarshallJCM800"),
    ];
    arr.base_tone = format!("{name}_clean");
    for i in 0..60 {
        arr.notes.push(qrs_formats::model::Note::new(
            i as f64 * 0.5,
            3 + i % 3,
            fret + i % 7,
        ));
    }
    qrs_audio::board::played::mark(&mut arr);
    let song = SongCtx {
        title: name.into(),
        sid: format!("{name}.psarc|{name}"),
        part_name: "Lead".into(),
        arr,
        ..Default::default()
    };
    d.room = RoomView::open_song(&mut d.st, song, Some(Pick::Tone(0)), 0, None);
    d.room.rack.board.test_input = guitar;
}

fn slot(d: &Desk) -> ToneSlot {
    d.room.rack.board.rig.as_ref().unwrap().tones[0].clone()
}

/// Round 3 M1: a tone of a song levelled while it's on the screen, then a knob turned and undone. Undo put quickRS's
/// stand-in level back and kept it as the player's own, so the tone was never levelled again.
#[test]
fn undo_after_a_level_landed_keeps_the_level() {
    let mut d = Desk::new("r3-undo");
    fresh_song(&mut d, "R3undo", 5, None);
    d.until("the tone's level", |d| !slot(d).near);
    d.frames(1);
    let right = slot(&d);
    let uid = d.uid(Kind::Amp);
    d.act(Ask::Knob(uid, 0, 8.0));
    d.act(Ask::Turned);
    assert!(slot(&d).edited);
    d.act(Ask::Undo);
    let after = slot(&d);
    assert!(!after.edited, "undoing the only change left the tone changed");
    assert_eq!(after.board.level_db, right.board.level_db, "undo moved the level");
    // the song opened again: still quickRS's level, not a stand-in kept as the player's
    let song = d.room.rack.song.clone();
    d.room = RoomView::open_song(&mut d.st, song, Some(Pick::Tone(0)), 0, None);
    d.frames(2);
    let again = slot(&d);
    assert!(again.level_app.is_some() && !again.edited);
    assert_eq!(again.board.level_db, right.board.level_db);
}

/// Round 3: a tone reached before it was measured kept its stand-in level, up to 4.6 dB off, for as long as it sounded
/// (a loop kept it there for good). Its level lands in the first half second the guitar rests, and never while it rings.
#[test]
fn a_tone_measured_while_it_plays_gets_its_level_in_the_first_rest() {
    let mut d = Desk::new("r3-rest");
    fresh_song(&mut d, "R3rest", 4, Some(0.1));
    d.room.rack.song.playing = true;
    d.room.rack.song.pos = 0.2;
    d.frames(1);
    if slot(&d).near {
        // (measured with the guitar ringing: kept back)
        d.until("it's measured", |d| {
            d.room.rack.board.rig.as_ref().is_some_and(|g| g.held.is_some())
        });
        d.frames(5);
        assert!(slot(&d).near, "the level moved under a ringing note");
        // the guitar rests
        d.room.rack.board.test_input = Some(0.0);
        d.frames(1);
        std::thread::sleep(Duration::from_millis(600));
        d.frames(2);
    }
    let t = slot(&d);
    assert!(!t.near && t.level_app.is_some(), "still on its stand-in level");
}

/// P61, D923: from the list a rig played at whatever level it was kept at.
#[test]
fn walking_the_list_never_jumps_in_loudness() {
    let mut d = Desk::new("walk-level");
    // (quickRS's own levels say so, round 3; None is a level set by hand)
    let all = [
        ("Quiet", 1.0, 0.0, Some(0.0)),
        ("Loud", 9.0, 9.5, Some(9.5)),
        ("By hand", 9.0, -10.0, None),
    ];
    let mut heard = Vec::new();
    for (name, gain, level_db, level_app) in all {
        let mut board = Board::new(vec![
            Block::of("amp_lead").unwrap().with("gain", gain),
            Block::of("cab_4x12").unwrap(),
        ]);
        board.level_db = level_db;
        rigs::store(
            &mut d.st.userdata,
            &rigs::Rig {
                name: name.into(),
                board,
                level_app,
                ..Default::default()
            },
        );
        // (one kept without its loudness is measured when the room opens)
        crate::soundlinks::measure_missing(&d.st.userdata);
        d.until("its loudness", |d| {
            rigs::saved(&d.st.userdata).iter().all(|r| r.lufs.is_some())
        });
        let r = rigs::saved(&d.st.userdata).pop().unwrap();
        d.act(Ask::PutOn(Box::new(Picked::mine(&r))));
        let b = d.room.rack.heard(&d.st);
        heard.push((b.level_db, level::board_lufs(&b, false) + b.level_db));
    }
    for (_, l) in &heard[..2] {
        assert!((l - level::TARGET_LUFS).abs() < 0.2, "{heard:?}");
    }
    assert_eq!(heard[2].0, -10.0, "a level set by hand is played as it is");
}

/// A rig put away and one deleted: the song that plays it keeps its own copy.
#[test]
fn deleting_a_rig_in_the_room_leaves_the_song_its_copy() {
    let mut d = Desk::new("song-delete");
    saved(&mut d, "Sunday blues", "Blues");
    songs::from_a_song(&mut d);
    let r = rigs::saved(&d.st.userdata).pop().unwrap();
    d.act(Ask::PutOn(Box::new(Picked::mine(&r))));
    d.act(Ask::UseInSong(true));
    assert_eq!(slot(&d).sound.as_deref(), Some("Sunday blues"));
    d.act(Ask::Delete(r.name.clone()));
    assert!(rigs::saved(&d.st.userdata).is_empty());
    let t = slot(&d);
    assert!(t.sound.is_none() && t.edited);
    // (its level is quickRS's to set, D922: it moves when the measuring behind lands, now or later)
    assert!(rigs::same_but_level(&t.board, &r.board), "the song plays on");
}

/// Hear guitar turned off over the room (in Settings) stays off, in the room and after it (P61.12, D939).
#[test]
fn hear_guitar_turned_off_over_the_room_stays_off() {
    let mut d = Desk::engine("mute");
    let e = d.st.audio.as_ref().unwrap().engine.clone();
    assert!(e.monitor(), "heard by default");
    d.st.set_monitor_choice(false);
    e.set_monitor(false);
    d.room.settings_closed(&mut d.st);
    d.frames(2);
    assert!(!e.monitor(), "switched back on");
    d.leave();
    assert!(!e.monitor());
    d.reopen();
    assert!(!e.monitor(), "opening switched it on");
}

/// P61 (usability 4, 5): the room says it's silent, and M and the key beside that switch it, as the player's M does:
/// your choice, saved.
#[test]
fn hear_guitar_is_switched_and_said_in_the_room() {
    let mut d = Desk::engine("m-key");
    let e = d.st.audio.as_ref().unwrap().engine.clone();
    d.st.set_monitor_choice(false);
    e.set_monitor(false);
    d.reopen();
    let silent = "You can't hear your guitar";
    assert!(d.says(silent), "{:?}", d.texts);
    d.key(K::M);
    assert!(e.monitor() && d.st.monitor_on() && !d.says(silent));
    d.key(K::M);
    assert!(!e.monitor() && !d.st.monitor_on() && d.says(silent));
    d.push(silent);
    assert!(e.monitor() && d.st.monitor_on());
}

/// Just opened, the room lays itself out unseen, asks for its units' pictures, and is drawn once they're made (P61.R3).
#[test]
fn the_room_is_drawn_once_its_pictures_are_made() {
    // (another size than the other tests draw it at: none of its pictures are there)
    let mut d = Desk::sized("coming", vec2(1234.0, 777.0));
    d.room = RoomView::open(&mut d.st);
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1190.0, 741.0));
    let mut frame = |unseen: bool| {
        d.ctx.begin_pass(RawInput {
            screen_rect: Some(area),
            ..Default::default()
        });
        let (room, st) = (&mut d.room, &mut d.st);
        let shown = egui::Area::new(egui::Id::new("room-coming"))
            .fixed_pos(Pos2::ZERO)
            .show(&d.ctx, |ui| {
                let coming = room.coming(ui, st, area);
                if !coming {
                    room.ui(ui, st, area);
                }
                coming
            });
        let mut out = d.ctx.end_pass();
        out.textures_delta.clear();
        if unseen {
            let drawn = |s: &egui::epaint::ClippedShape| !matches!(s.shape, egui::Shape::Noop);
            assert_eq!(out.shapes.iter().filter(|s| drawn(s)).count(), 0);
        }
        shown.inner
    };
    assert!(frame(true), "its pictures were made as it was drawn");
    let t = Instant::now();
    while frame(false) {
        assert!(t.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!frame(false));
}

/// P41.3, D172: the compare key's glyph read as a stray mark ("THE ` KEY FLIPS BACK"), and it came back once: no string
/// in the room's or the Rig card's code may hold it. The key is named in words (`AB_KEY`).
#[test]
fn no_text_prints_the_backtick() {
    for (name, src) in [
        ("mod.rs", include_str!("../../mod.rs")),
        ("strip.rs", include_str!("../../strip.rs")),
        ("catalogue.rs", include_str!("../../catalogue.rs")),
        ("plain.rs", include_str!("../../plain.rs")),
        ("easy.rs", include_str!("../../easy.rs")),
        ("ready.rs", include_str!("../../ready.rs")),
        ("compare.rs", include_str!("../../compare.rs")),
        ("riff.rs", include_str!("../../riff.rs")),
        ("takes.rs", include_str!("../../takes.rs")),
        ("parts.rs", include_str!("../../parts.rs")),
        ("door.rs", include_str!("../../door.rs")),
        ("board.rs", include_str!("../../../player/board.rs")),
        ("board/sounds.rs", include_str!("../../../player/board/sounds.rs")),
        (
            "board/savechip.rs",
            include_str!("../../../player/board/savechip.rs"),
        ),
        ("board/keep.rs", include_str!("../../../player/board/keep.rs")),
        (
            "board/captures.rs",
            include_str!("../../../player/board/captures.rs"),
        ),
        (
            "board/captures/page.rs",
            include_str!("../../../player/board/captures/page.rs"),
        ),
        ("page/mod.rs", include_str!("../mod.rs")),
        ("page/top.rs", include_str!("../top.rs")),
        ("page/list.rs", include_str!("../list.rs")),
        ("page/stage.rs", include_str!("../stage.rs")),
        ("page/foot.rs", include_str!("../foot.rs")),
        ("page/keys.rs", include_str!("../keys.rs")),
        ("page/piece.rs", include_str!("../piece.rs")),
        ("page/gear.rs", include_str!("../gear.rs")),
        ("page/songs.rs", include_str!("../songs.rs")),
        ("page/takes.rs", include_str!("../takes.rs")),
        ("page/naming.rs", include_str!("../naming.rs")),
    ] {
        for (n, line) in src.lines().enumerate() {
            let code = line.trim_start();
            if code.starts_with("//") {
                continue;
            }
            // (the parts inside string quotes)
            for (k, part) in code.split('"').enumerate() {
                assert!(
                    k % 2 == 0 || !part.contains('`'),
                    "{name}:{}: a backtick in the text: {line}",
                    n + 1
                );
            }
        }
    }
}
