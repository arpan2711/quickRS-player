//! The page over a song, the Songs tab and "In your songs" (P63.7).

use qrs_formats::rig::RigTone;
use serde_json::{Value, json};

use super::*;
use crate::gearindex;
use crate::player::board::{Pick, SongCtx};
use crate::room::door::Door;
use crate::soundlinks;

const SID: &str = "rep.psarc|Reptilia";

pub(super) fn tone(key: &str, amp: &str) -> RigTone {
    let v = json!({"Key": key, "GearList": {
        "Amp": {"Key": amp, "KnobValues": {}}, "Cabinet": {"Key": "Cab_Marshall1960a_57_Edge"}}});
    RigTone::from_json(&v).unwrap()
}

/// The page opened from Reptilia, its lead part, which has two tones; the song waits at bar 18.
pub(super) fn from_a_song(d: &mut Desk) {
    crate::tones::set_songs_own(&mut d.st.config, true);
    let mut arr = qrs_formats::Arrangement::new("Lead");
    arr.rig = vec![
        tone("Rep_clean", "Amp_TW22"),
        tone("Rep_dist", "Amp_MarshallJCM800"),
    ];
    arr.base_tone = "Rep_clean".into();
    let song = SongCtx {
        title: "Reptilia".into(),
        display_title: "Reptilia".into(),
        artist: "The Strokes".into(),
        sid: SID.into(),
        part_name: "Lead".into(),
        arr,
        ..Default::default()
    };
    d.room = RoomView::open_song(&mut d.st, song, None, 0, None);
    d.room.bar = Some(18);
    d.room.door = Door::Song {
        title: "Reptilia".into(),
        bar: Some(18),
    };
    d.frames(3);
}

/// What's saved of the rigs you play through outside songs, and of the songs'.
fn kept(d: &Desk) -> Vec<Option<Value>> {
    let c = &d.st.config;
    let mut v: Vec<_> = [
        "tone_board",
        "tone_board_level_app",
        "room",
        "board_follow",
        "tone_v2",
    ]
    .map(|k| c.get(k).cloned())
    .into();
    v.extend(["rigs", "rig_sounds", "room_rigs"].map(|k| d.st.userdata.other.get(k).cloned()));
    v
}

fn entry(d: &Desk, map: &str) -> bool {
    soundlinks::entry(&d.st.userdata, map, SID, "Lead", "Rep_clean").is_some()
}

/// Songs in the index that nobody else's test looks for: `n` of them by `artist`, each of these parts on `ids`.
fn library(artist: &str, n: usize, parts: &[&str], ids: &[&str]) {
    let b = Board::new(ids.iter().map(|i| Block::of(i).unwrap()).collect());
    gearindex::stage(
        (0..n)
            .flat_map(|i| {
                let song = format!("{artist} song {i:04}");
                let one = |part: &&str| {
                    let part = part.to_string();
                    (
                        song.clone(),
                        artist.to_string(),
                        part,
                        "Main".to_string(),
                        b.clone(),
                    )
                };
                parts.iter().map(one).collect::<Vec<_>>()
            })
            .collect(),
    );
}

/// The Songs tab with `words` typed, its names read.
fn find(d: &mut Desk, words: &str) {
    d.act(Ask::Tab(Tab::Songs));
    d.page().list.query = words.into();
    let v = gearindex::version();
    d.until("the names are read", |d| d.page().songs.read_at() >= Some(v));
    d.frames(2);
}

#[test]
fn a_room_opened_from_a_song_is_on_the_rig_it_plays() {
    let mut d = Desk::new("song-open");
    crate::tones::set_songs_own(&mut d.st.config, true);
    let before = kept(&d);
    from_a_song(&mut d);
    assert_eq!(d.page().list.tab, Tab::Songs);
    assert!(matches!(&d.page().bench.from, From::Song { key, .. } if key == "Rep_clean"));
    assert!(
        d.says("Plays in Reptilia, lead") && d.says("held at bar 18"),
        "{:?}",
        d.texts
    );
    assert!(d.has("Back to Reptilia, bar 18"));
    // its own part is what the list starts with
    let first = d
        .texts
        .iter()
        .position(|t| t.contains("Lead, "))
        .expect("its tones");
    assert!(d.texts[..first].iter().any(|t| t.to_lowercase() == "reptilia"));
    // seen, and left as it was
    d.leave();
    assert_eq!(kept(&d), before);
}

/// The player is on As is: the page doesn't say its rig is what the song plays.
#[test]
fn a_song_that_plays_as_is_is_not_said_to_play_its_rig() {
    let mut d = Desk::new("song-as-is");
    from_a_song(&mut d);
    crate::tones::set_songs_own(&mut d.st.config, false);
    d.frames(2);
    assert!(
        d.says("Reptilia's own rig, but it plays As is now"),
        "{:?}",
        d.texts
    );
    d.ready("Lead");
    assert!(d.says("On trial in Reptilia, lead"));
}

/// The plan's words, the one amber key, and nothing of yours or the song's touched while a rig is tried.
#[test]
fn trying_a_rig_in_a_song_leaves_the_song_and_your_own_rig_alone() {
    let mut d = Desk::new("song-try");
    from_a_song(&mut d);
    let (own, before) = (d.board(), kept(&d));
    d.ready("Lead");
    assert!(!rigs::same_sound(&d.board(), &own));
    assert!(
        d.says("You're trying Lead. Reptilia still plays its own rig."),
        "{:?}",
        d.texts
    );
    assert!(d.has("Use in Reptilia, lead") && d.has("Back to the song's rig"));
    assert!(d.says("On trial in Reptilia, lead"));
    assert_eq!(kept(&d), before, "nothing is written");
    d.push("Back to the song's rig");
    assert!(rigs::same_sound(&d.board(), &own));
    assert!(!d.has("Use in Reptilia"));
    assert_eq!(kept(&d), before);
    // changed, it waits in Mine when it's put down
    d.ready("Lead");
    d.act(Ask::Turn(0, 0.9));
    d.act(Ask::Turned);
    d.push("Back to the song's rig");
    let drafts: Vec<_> = (bench::list(&d.st.userdata).into_iter())
        .filter(|r| r.draft.is_some())
        .collect();
    assert_eq!(drafts.len(), 1);
    assert!(!entry(&d, "rigs") && !entry(&d, "rig_sounds"));
    assert!(rigs::same_sound(&d.board(), &own));
}

/// One of yours: the song plays it from then on, and follows it. Any other: the song has a copy of its own.
#[test]
fn use_in_this_song_links_a_mine_rig_and_copies_any_other() {
    let mut d = Desk::new("song-use");
    saved(&mut d, "Sunday", "Blues");
    from_a_song(&mut d);
    let mine = (bench::list(&d.st.userdata).iter())
        .find(|r| r.name == "Sunday")
        .map(Picked::mine)
        .unwrap();
    d.act(Ask::PutOn(Box::new(mine)));
    d.push("Use in Reptilia, lead");
    assert!(entry(&d, "rig_sounds") && !entry(&d, "rigs"), "linked");
    assert!(d.room.rack.trying().is_none() && !d.has("Use in Reptilia"));
    assert!(d.says("plays Sunday from now on"), "{:?}", d.texts);
    d.ready("Metal");
    let tried = d.board();
    d.push("Use in Reptilia, lead");
    assert!(entry(&d, "rigs"), "a copy");
    assert!(rigs::same_but_level(&d.board(), &tried));
    // the song's own is a menu's row away, and what was there is kept
    d.push("More to do");
    d.push("The song's own rig");
    assert!(!entry(&d, "rigs") && !entry(&d, "rig_sounds"));
    assert!(d.says("The song's own rig again"));
}

#[test]
fn leaving_the_room_ends_a_trial() {
    let mut d = Desk::new("song-leave");
    from_a_song(&mut d);
    let (own, before) = (d.board(), kept(&d));
    d.ready("Metal");
    d.leave();
    assert!(d.room.rack.trying().is_none());
    assert_eq!(kept(&d), before);
    assert!(rigs::same_sound(&d.board(), &own));
    assert_eq!(d.room.song_pick(), None, "the player goes on following the song");
}

/// The song's other tones are a step away in the list, and none of them is a trial. A song that was changing them itself
/// goes on doing so; one held on a tone is held on the one the room was left on.
#[test]
fn the_song_goes_on_with_the_tone_picked_in_the_room() {
    for held in [false, true] {
        let mut d = Desk::new(if held { "song-held" } else { "song-follows" });
        from_a_song(&mut d);
        d.room.came = held.then_some(Pick::Tone(0));
        d.key(K::PageDown);
        assert!(matches!(&d.page().bench.from, From::Song { key, .. } if key == "Rep_dist"));
        assert!(d.room.rack.trying().is_none());
        d.leave();
        assert_eq!(d.room.song_pick(), held.then_some(Pick::Tone(1)));
    }
}

/// A change to the song's own rig is the song's, and Save keeps it as a rig the song plays.
#[test]
fn a_change_to_the_songs_rig_is_the_songs() {
    let mut d = Desk::new("song-change");
    from_a_song(&mut d);
    let yours = d.st.config.get("tone_board").cloned();
    d.act(Ask::Turn(0, 0.9));
    d.act(Ask::Turned);
    assert!(entry(&d, "rigs"));
    assert!(d.says("Reptilia keeps it like this"), "{:?}", d.texts);
    assert_eq!(d.st.config.get("tone_board").cloned(), yours);
    let changed = d.board();
    d.leave();
    from_a_song(&mut d);
    assert!(rigs::same_sound(&d.board(), &changed));
}

/// The index has thousands: found by song, artist or part, and only what's on the screen is drawn.
#[test]
fn every_song_with_a_rig_is_there_and_only_the_rows_on_screen_are_drawn() {
    library(
        "Zz Quill",
        3000,
        &["Lead", "Bass"],
        &["green", "amp_crunch", "cab_4x12"],
    );
    let mut d = Desk::new("songs-many");
    find(&mut d, "zz quill");
    assert_eq!(d.page().songs.len(), 6000);
    assert!(
        (1..20).contains(&d.page().songs.drawn),
        "{}",
        d.page().songs.drawn
    );
    find(&mut d, "quill song 2950");
    assert_eq!(d.page().songs.len(), 2);
    find(&mut d, "quill song 2950 bass");
    assert_eq!(d.page().songs.len(), 1);
    // a click puts it on, as it's kept
    let r = d.at("Zz Quill song 2950");
    d.click(r.center());
    assert_eq!(d.ids(), ["green", "amp_crunch", "cab_4x12"]);
    assert!(matches!(&d.page().bench.from, From::Song { part, .. } if part == "bass"));
    // and the last of six thousand is as near as the first
    find(&mut d, "zz quill");
    let t = Instant::now();
    for y in [1e9, 0.0, 150_000.0] {
        d.page().list.scroll[Tab::Songs as usize] = y;
        d.frames(3);
    }
    assert!(
        d.page().songs.drawn > 3 && t.elapsed() < Duration::from_secs(3),
        "{:?}",
        t.elapsed()
    );
}

/// From a song, a rig of another song is on trial like any other.
#[test]
fn another_songs_rig_goes_on_trial_from_a_song() {
    library("Zz Other", 1, &["Lead"], &["green", "amp_surrey", "cab_4x12"]);
    let mut d = Desk::new("songs-trial");
    from_a_song(&mut d);
    find(&mut d, "zz other song 0000 lead");
    let r = d.at("Zz Other song 0000");
    d.click(r.center());
    assert!(d.says("You're trying Zz Other song 0000"), "{:?}", d.texts);
    assert!(!entry(&d, "rigs"));
}

/// Somebody new: one line says what will be there and how to add songs, and nothing else on the page speaks of songs.
#[test]
fn with_no_songs_the_tab_says_how_to_add_them_and_nothing_else_does() {
    let mut d = Desk::new("songs-none");
    d.st.songs = Default::default();
    d.ready("Clean");
    d.st.config.set("room_hints", json!([false, false, false]));
    for tab in [Tab::Ready, Tab::Mine] {
        d.act(Ask::Tab(tab));
        let of_songs = |t: &&String| t.to_lowercase().contains("song") && t.as_str() != "Songs";
        assert_eq!(d.texts.iter().find(of_songs), None);
    }
    d.act(Ask::Tab(Tab::Songs));
    assert!(d.says("Add your songs"), "{:?}", d.texts);
    d.push("Add songs");
    assert_eq!(d.room.want_settings, Some("library"));
}

/// Real matches only: the same amp, clean or dirty as the rig is; a click asks for that song with this rig to try.
#[test]
fn in_your_songs_names_songs_that_play_such_an_amp_and_opens_one() {
    // (an amp none of the other tests' songs have)
    library("Zz Fit", 1, &["Lead"], &["amp_tangerine", "cab_4x12"]);
    library("Zz Dirty", 1, &["Lead"], &["green", "amp_tangerine", "cab_4x12"]);
    let mut d = Desk::new("songs-fit");
    d.st.config.set("room_hints", json!([false, false, false]));
    d.act(Ask::PutOn(Box::new(Picked {
        board: Board::new(vec![
            Block::of("amp_tangerine").unwrap(),
            Block::of("cab_1x12").unwrap(),
        ]),
        ..Picked::empty()
    })));
    find(&mut d, "");
    assert!(
        d.has("Try this rig in Zz Fit song 0000"),
        "{:?}",
        d.page().controls
    );
    assert!(!d.has("Try this rig in Zz Dirty song 0000"));
    d.push("Try this rig in Zz Fit song 0000");
    let w = d.room.want_song.clone().expect("the song");
    assert_eq!(
        (w.sid.as_str(), w.part.as_str()),
        ("shot-Zz Fit song 0000|Zz Fit", "Lead")
    );
    assert!(d.room.closed);
    d.leave();
    let w = d.room.want_song.as_ref().unwrap();
    assert_eq!(w.picked.board.blocks.len(), 2, "with the rig as it is");
}
