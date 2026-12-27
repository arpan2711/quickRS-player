//! One piece open, and the gear (P63.6): with nothing but our own gear first, then with captures beside it.

use qrs_audio::board::picture::{Picture, picture};
use qrs_audio::board::{MODELS, catalog, nam};

use super::super::piece::to_try;
use super::*;
use crate::captures::{self, Item, Kind as CKind};
use crate::player::board::change::To;
use crate::player::gearinfo;
use crate::room::catalogue;

/// The first `k` of the ready-made rig `rig`, open.
pub(super) fn opened(d: &mut Desk, rig: &str, k: Kind) -> u32 {
    d.ready(rig);
    let u = d.uid(k);
    d.act(Ask::View(View::Piece(u)));
    u
}

fn rig(d: &mut Desk, ids: &[&str]) {
    d.act(Ask::PutOn(Box::new(Picked::empty())));
    let b = Board::new(ids.iter().map(|i| Block::of(i).unwrap()).collect());
    d.room.rack.rig_step(&mut d.st, b, "A rig");
    d.frames(2);
}

/// Two amps in one place, the one that isn't heard open.
pub(super) fn twins(d: &mut Desk) {
    d.act(Ask::PutOn(Box::new(Picked::empty())));
    let mut b = Board::new(
        ["amp_crunch", "amp_clean", "cab_4x12", "room"]
            .iter()
            .map(|i| Block::of(i).unwrap())
            .collect(),
    );
    b.blocks[1].on = false;
    let u = b.blocks[0].uid;
    d.room.rack.rig_step(&mut d.st, b, "Two amps");
    d.act(Ask::View(View::Piece(u)));
}

fn model(id: &str) -> To {
    To::Model(catalog::find(id).unwrap())
}

fn at(d: &mut Desk, u: u32) -> Block {
    let b = d.board();
    b.blocks[b.index_of(u).expect("still in the rig")]
}

fn steps(d: &Desk) -> usize {
    d.room.rack.hist_len()
}

fn undo(d: &mut Desk) {
    d.key_with(K::Z, egui::Modifiers::COMMAND);
}

fn ours() -> impl Iterator<Item = usize> {
    (0..MODELS.len()).filter(|m| !MODELS[*m].file)
}

// -- one piece -----------------------------------------------------------------------------------------------------------

#[test]
fn every_piece_can_be_opened_turned_changed_in_place_and_taken_out() {
    captures::OF_TEST.set(Some(Default::default()));
    let mut d = Desk::new("every");
    for m in ours() {
        let id = MODELS[m].id;
        d.act(Ask::Put(To::Model(m), gear::Into::NewRig));
        let u = d.page().sel.expect("the new piece is chosen");
        assert_eq!(at(&mut d, u).def().id, id);
        d.act(Ask::View(View::Piece(u)));
        // every knob on its front has its name and value, and can be turned
        for (k, kd) in MODELS[m].knobs.iter().enumerate() {
            let said = format!("{}, {}", kd.label, kd.text(at(&mut d, u).v[k]));
            assert!(kd.back || d.has(&said), "{id}: no {said:?}");
            let far = if at(&mut d, u).v[k] == kd.hi { kd.lo } else { kd.hi };
            let n = steps(&d);
            d.act(Ask::Knob(u, k, far));
            d.act(Ask::Turned);
            assert_eq!(at(&mut d, u).v[k], far, "{id}: {}", kd.label);
            assert_eq!(steps(&d), n + 1, "{id}: {} is one step", kd.label);
        }
        // another in its place: the same place, one step
        let of = MODELS[m].kind;
        let other = ours().find(|o| *o != m && MODELS[*o].kind == of).unwrap();
        let (n, len) = (steps(&d), d.board().blocks.len());
        d.act(Ask::Put(To::Model(other), gear::Into::Place(u)));
        assert_eq!(
            (at(&mut d, u).model, steps(&d), d.board().blocks.len()),
            (other, n + 1, len)
        );
        assert_eq!(
            d.page().view,
            View::Piece(u),
            "{id}: its knobs are where you land"
        );
        d.push("Take out");
        assert!(d.board().index_of(u).is_none(), "{id} is still there");
        assert_eq!(d.page().view, View::Rig);
    }
}

#[test]
fn what_a_piece_says_to_try_is_done_said_and_undone_as_one() {
    // every piece of ours names a knob it has, and the key goes back and forth between its two ends
    for m in ours() {
        let b = Block::new(m);
        let t = to_try(&b);
        assert!(!t.words.contains("{}"), "{}: {}", b.def().id, t.words);
        if t.turns.is_empty() {
            continue;
        }
        let one = t.done(&b).0;
        assert_ne!(one.v, b.v, "{}: nothing turned", b.def().id);
        let two = to_try(&one).done(&one).0;
        assert_ne!(two.v, one.v, "{}: only one end", b.def().id);
    }
    let without: Vec<&str> = ours()
        .filter(|m| to_try(&Block::new(*m)).turns.is_empty())
        .map(|m| MODELS[m].id)
        .collect();
    // (a fuzz is tried with the guitar's own volume: nothing of the pedal's to press)
    assert_eq!(without, ["round_fuzz", "bender", "octave_fuzz"]);
    let mut d = Desk::new("try");
    let u = opened(&mut d, "Crunch", Kind::Amp);
    let (was, n) = (at(&mut d, u), steps(&d));
    let k = was.def().knob_index("gain").unwrap();
    d.push("Try this: turn");
    let now = at(&mut d, u);
    assert!(now.v[k] == 3.0 || now.v[k] == 8.0, "{}", now.v[k]);
    assert!(d.page().said().is_some_and(|s| s.contains("Gain")));
    assert_eq!(steps(&d), n + 1);
    d.push("Try this: turn");
    assert_ne!(at(&mut d, u).v[k], now.v[k], "the other end");
    undo(&mut d);
    undo(&mut d);
    assert_eq!(at(&mut d, u), was);
}

/// Where a mic is bright is where the picture has the middle of the speaker, and what the words say.
#[test]
fn a_cabs_mic_is_bright_where_its_words_say() {
    let cab = Block::of("cab_4x12").unwrap();
    let t = to_try(&cab);
    assert!(t.words.ends_with("to its middle, bright."), "{}", t.words);
    let tilt = |v: f32| {
        let Picture::Response(all) = picture(&cab.with("mic", v)) else {
            panic!("a cab's picture is its response")
        };
        let at = |hz: f32| all.iter().find(|p| p.0 >= hz).unwrap().1;
        at(4000.0) - at(300.0)
    };
    assert!(tilt(10.0) > tilt(0.0) + 1.0, "10 is the bright end");
}

#[test]
fn a_knob_on_the_face_is_turned_with_the_keyboard() {
    let mut d = Desk::new("plus");
    let u = opened(&mut d, "Crunch", Kind::Amp);
    let was = at(&mut d, u);
    for _ in 0..60 {
        d.key(K::Tab);
        d.key(K::Plus);
        if at(&mut d, u).v != was.v {
            break;
        }
    }
    assert_ne!(at(&mut d, u).v, was.v, "Tab goes to its knobs, and + turns one");
    d.until("it's a step", |d| d.room.rack.can_undo());
}

#[test]
fn a_piece_that_isnt_heard_says_why() {
    let mut d = Desk::new("why");
    let u = opened(&mut d, "Crunch", Kind::Cab);
    assert!(!d.says("It's off"));
    d.push("On");
    assert!(
        !at(&mut d, u).on && d.says("It's off: your guitar goes past it"),
        "{:?}",
        d.texts
    );
    d.push("Off");
    assert!(at(&mut d, u).on && !d.says("It's off"));
}

#[test]
fn the_other_amp_a_place_keeps_is_one_key_away() {
    let mut d = Desk::new("twin");
    twins(&mut d);
    let u = d.uid(Kind::Amp);
    let other = d.board().blocks[1].uid;
    assert_eq!(d.page().view, View::Piece(u));
    assert!(d.says("Also in this rig: Gemini Twin"), "{:?}", d.texts);
    let n = steps(&d);
    d.push("Switch to it");
    assert!(at(&mut d, other).on && !at(&mut d, u).on);
    assert_eq!((steps(&d), d.page().view), (n + 1, View::Piece(other)));
    assert!(d.says("Also in this rig: Perspex 100"));
}

#[test]
fn w_held_is_the_rig_without_it() {
    let mut d = Desk::new("without");
    let u = opened(&mut d, "Crunch", Kind::Amp);
    let (was, n) = (d.board(), steps(&d));
    let w = |pressed| Event::Key {
        key: K::W,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Default::default(),
    };
    d.frame(vec![w(true)]);
    d.frames(2);
    assert_eq!(d.page().held_out, Some(u));
    assert!(d.says("You're hearing the rig without it"), "{:?}", d.texts);
    d.frame(vec![w(false)]);
    d.frames(2);
    assert_eq!(d.page().held_out, None);
    assert_eq!((d.board(), steps(&d)), (was, n), "the rig is as it was");
    // (said in the keys as well)
    let r = d.at("Every key");
    d.act(Ask::Menu(Which::Keys, r));
    assert!(d.texts.iter().any(|t| t.contains("without")), "{:?}", d.texts);
}

#[test]
fn a_start_sets_its_knobs_in_one_step() {
    let mut d = Desk::new("start");
    let u = opened(&mut d, "Crunch", Kind::Amp);
    d.push("About");
    // (the shared build names no brands)
    assert_eq!(d.says("Marshall 1959 Super Lead"), catalog::SHOW_BRANDS);
    let what = gearinfo::real_unit(gearinfo::about("amp_crunch").unwrap());
    assert!(d.says(what), "{what}: {:?}", d.texts);
    let (was, n) = (at(&mut d, u), steps(&d));
    d.push("Start from AC/DC rhythm");
    assert!(at(&mut d, u).v != was.v && steps(&d) == n + 1);
}

/// Round a small amp's knobs the numbers ran into each other; at a size they can be read they're there.
#[test]
fn a_small_windows_amp_has_no_numbers_round_its_knobs() {
    for (size, there) in [(vec2(980.0, 574.0), false), (vec2(2560.0, 1440.0), true)] {
        let mut d = Desk::sized(&format!("numbers-{}", size.x), size);
        opened(&mut d, "Clean", Kind::Amp);
        let n = d
            .texts
            .iter()
            .filter(|t| matches!(t.as_str(), "3" | "7" | "8"))
            .count();
        assert_eq!(n > 4, there, "{size:?}: {n}");
    }
}

// -- the gear -----------------------------------------------------------------------------------------------------------

/// The page on what's in the place of the amp of Crunch.
fn changing(d: &mut Desk) -> u32 {
    let u = opened(d, "Crunch", Kind::Amp);
    d.push("Change");
    assert_eq!(d.page().view, View::Gear(Want::Change(u)));
    u
}

#[test]
fn a_card_is_heard_in_its_place_and_esc_has_yours_back() {
    captures::OF_TEST.set(Some(Default::default()));
    let mut d = Desk::new("hear");
    let u = changing(&mut d);
    let (was, n) = (d.board(), steps(&d));
    // (pointed at, it has its play key)
    d.push("Clementine 50");
    assert_eq!(d.board(), was, "a click only shows it");
    d.push("Hear Clementine 50 in its place");
    assert_eq!(at(&mut d, u).def().id, "amp_tangerine");
    assert!(d.says("You're hearing Clementine 50") && d.says("in place of Perspex 100"));
    assert_eq!(steps(&d), n, "no step on the way");
    d.key(K::Escape);
    assert_eq!((d.board(), steps(&d)), (was.clone(), n), "yours is back");
    assert_eq!(d.page().view, View::Piece(u));
    // the way back on the page does the same, and so does Undo, which takes nothing else with it
    d.push("Change");
    d.key(K::ArrowRight);
    assert_ne!(at(&mut d, u).model, was.blocks[was.index_of(u).unwrap()].model);
    d.push("Back to the piece you had");
    assert_eq!(d.board(), was);
    d.act(Ask::Turn(0, 0.9));
    d.act(Ask::Turned);
    let mine = d.board();
    d.act(Ask::View(View::Gear(Want::Change(u))));
    d.key(K::ArrowRight);
    undo(&mut d);
    assert_eq!(d.board(), mine);
}

#[test]
fn the_one_thats_kept_is_one_step_named_for_both() {
    captures::OF_TEST.set(Some(Default::default()));
    let mut d = Desk::new("keep");
    let u = changing(&mut d);
    let (was, n) = (d.board(), steps(&d));
    for _ in 0..3 {
        d.key(K::ArrowRight);
    }
    let on = at(&mut d, u).model;
    d.key(K::Enter);
    assert_eq!((at(&mut d, u).model, steps(&d)), (on, n + 1));
    assert_eq!(d.page().view, View::Piece(u));
    assert_eq!(
        d.room.rack.undo_label().unwrap(),
        format!("Perspex 100 \u{2192} {}", MODELS[on].name)
    );
    undo(&mut d);
    assert_eq!(d.board(), was);
    // Save while one is heard saves what's heard
    d.act(Ask::View(View::Gear(Want::Change(u))));
    d.key(K::ArrowRight);
    let heard = d.board();
    d.act(Ask::Save);
    assert_eq!(d.board(), heard);
    assert!(d.room.rack.hearing().is_none());
}

#[test]
fn a_piece_goes_in_where_it_belongs_or_where_you_pointed() {
    let mut d = Desk::new("where");
    let put = |d: &mut Desk, id: &str, into: gear::Into| {
        rig(d, &["squeeze", "amp_crunch", "cab_4x12", "room"]);
        let n = steps(d);
        d.act(Ask::Put(model(id), into));
        assert_eq!(steps(d), n + 1, "{id}: one step");
        assert!(d.page().said().is_some_and(|s| s.contains("is in")), "{id}");
        d.ids()
    };
    let to = gear::Into::Belongs;
    assert_eq!(put(&mut d, "green", to)[..3], ["squeeze", "green", "amp_crunch"]);
    assert_eq!(put(&mut d, "wah", to)[..2], ["wah", "squeeze"]);
    assert_eq!(put(&mut d, "chorus", to)[3..], ["chorus", "room"]);
    assert_eq!(put(&mut d, "hall", to)[3..], ["room", "hall"]);
    assert_eq!(
        put(&mut d, "amp_clean", to),
        ["squeeze", "amp_clean", "cab_4x12", "room"]
    );
    assert_eq!(
        put(&mut d, "cab_2x12", to),
        ["squeeze", "amp_crunch", "cab_2x12", "room"]
    );
    // the + before a piece, and the one at the end, with the keyboard: Enter
    for (before, i) in [(Some(2), 2), (None, 4)] {
        rig(&mut d, &["squeeze", "amp_crunch", "cab_4x12", "room"]);
        let before = before.map(|i: usize| d.board().blocks[i].uid);
        let kind = Some(PlaceKind::Effect);
        d.act(Ask::View(View::Gear(Want::Add { before, kind })));
        assert!(d.says("An effect to"), "{:?}", d.texts);
        d.key(K::Enter);
        assert_eq!(d.board().blocks.len(), 5);
        let put = d.board().blocks[i].uid;
        assert_eq!(d.page().sel, Some(put));
    }
}

#[test]
fn a_new_rig_is_begun_with_any_piece_and_the_old_one_waits() {
    let mut d = Desk::new("begun");
    for id in ["green", "amp_lead", "cab_1x12", "hall"] {
        d.ready("Clean");
        d.act(Ask::View(View::Gear(Want::Look)));
        d.act(Ask::Put(model(id), gear::Into::NewRig));
        let ids = d.ids();
        assert!(ids.contains(&id), "{id}: {ids:?}");
        let has = |k: Kind| ids.iter().any(|i| Block::of(i).unwrap().def().kind == k);
        assert!(has(Kind::Amp) && has(Kind::Cab), "{id}: it can be heard: {ids:?}");
        assert_eq!(d.page().bench.name, "New rig");
        assert_eq!(d.page().view, View::Rig);
        undo(&mut d);
        assert!(d.board().blocks.is_empty(), "{id}: one step");
    }
}

#[test]
fn gear_is_found_by_what_it_is_who_played_it_and_where() {
    captures::OF_TEST.set(Some(Default::default()));
    let mut d = Desk::new("found");
    d.act(Ask::View(View::Gear(Want::Look)));
    for (q, id) in [
        ("gemini", "amp_clean"),
        ("twin reverb", "amp_clean"),
        ("fuzz", "round_fuzz"),
        ("jack white", "big_pi"),
        ("back in black", "amp_crunch"),
        ("klon", "gold"),
    ] {
        d.key_with(K::F, egui::Modifiers::COMMAND);
        assert!(d.page().gear.finding, "{q}");
        d.frame(vec![Event::Text(q.into())]);
        d.frames(2);
        let c = catalog::find(id)
            .map(|m| format!("{}: ", MODELS[m].name))
            .unwrap();
        // (a real one's name finds it only where those are shown)
        let there = catalog::SHOW_BRANDS || !["twin reverb", "klon"].contains(&q);
        assert_eq!(d.has(&c), there, "{q} and {c}: {:?}", d.texts);
        d.key(K::Enter);
        assert!(
            !d.page().gear.finding,
            "Enter ends the typing, and puts nothing in"
        );
        assert_eq!(d.page().view, View::Gear(Want::Look));
    }
    // nothing: it says so, with a way out
    d.push("Clear what's typed");
    d.key_with(K::F, egui::Modifiers::COMMAND);
    d.frame(vec![Event::Text("xylophone".into())]);
    d.frames(2);
    assert!(d.says("Nothing here for \u{201c}xylophone\u{201d}"));
    d.push("Show everything");
    assert!(d.page().gear.query.is_empty() && d.has("Gemini Twin: "));
}

#[test]
fn a_starred_piece_is_on_its_shelf_after_a_restart() {
    let mut d = Desk::new("starred");
    d.act(Ask::View(View::Gear(Want::Look)));
    d.push("Give Gemini Twin a star");
    d.leave();
    d.reopen();
    d.act(Ask::View(View::Gear(Want::Look)));
    d.push("Starred");
    assert!(d.has("Gemini Twin: ") && !d.has("Surrey 103: "));
    d.push("Take the star off Gemini Twin");
    assert!(d.says("Nothing starred yet"));
    d.push("Show everything");
    assert!(d.has("Surrey 103: "));
}

/// Everything of ours is on one shelf, with a few words of its own that fit its card.
#[test]
fn every_piece_of_ours_is_on_a_shelf_once() {
    let mut said = std::collections::HashSet::new();
    let all = catalogue::ours(false, "");
    for m in ours() {
        let id = MODELS[m].id;
        assert_eq!(all.iter().filter(|g| g.2.contains(&m)).count(), 1, "{id}");
        let few = catalogue::few_words(id);
        assert!(!few.is_empty() && few.chars().count() <= 24, "{id}: {few:?}");
        assert!(said.insert(few), "{id}: {few:?} is another's too");
    }
    assert!(
        all.iter().all(|g| g.2.iter().all(|m| !MODELS[*m].file)),
        "ours only"
    );
    // a bass player's come first on their shelf
    let heads = |bass| {
        catalogue::ours(bass, "")
            .iter()
            .map(|g| (g.0, g.1))
            .collect::<Vec<_>>()
    };
    assert_eq!((heads(false)[0], heads(true)[0]), ((0, "Clean"), (0, "Bass")));
}

// -- captures, apart -----------------------------------------------------------------------------------------------------

/// A one-layer capture that makes sound ("amp": no cab in it), in this test's own library.
fn capture(id: u32, name: &str, kind: CKind, ir: Option<u32>) {
    let json = r#"{"version":"0.5.4","architecture":"WaveNet","sample_rate":48000,
        "metadata":{"name":"Tiny","gear_type":"amp"},
        "config":{"layers":[{"input_size":1,"condition_size":1,"channels":1,"head_size":1,"kernel_size":1,
        "dilations":[1],"activation":"ReLU","gated":false,"head_bias":false}],"head":null,"head_scale":1.0},
        "weights":[1.0,2.0,0.0,0.0,1.0,0.0,1.0,1.0]}"#;
    nam::register_nam(id, json).unwrap();
    let item = Item {
        id,
        name: name.into(),
        ir,
        ..captures::blank(kind)
    };
    captures::with(|l| l.items.push(item));
}

#[test]
fn captures_have_a_tab_of_their_own_only_for_somebody_who_has_some() {
    captures::OF_TEST.set(Some(Default::default()));
    let mut d = Desk::new("tabs");
    d.act(Ask::View(View::Gear(Want::Look)));
    assert!(!d.has("quickRS gear") && !d.has("Your captures"));
    // the one quiet row at the end, in a build that can play them
    d.page().gear.show_foot();
    d.frames(2);
    assert_eq!(d.says("More amps and pedals"), captures::ON);
    assert_eq!(d.has("Add files"), captures::ON, "{:?}", d.page().controls);
    if !captures::ON {
        return;
    }
    let said = d.texts.join(" ");
    assert!(said.contains("free TONE3000 account"), "{said}");
    d.push("Get some");
    assert!(d.has("Pick on TONE3000") && d.says("Recordings of real gear"));
    d.key(K::Escape);
    assert!(!d.page().gear.theirs, "back at ours");
    // with some: two tabs, ours still only ours, and no row
    capture(963_601, "Tiny Plexi", CKind::Nam, None);
    capture(963_602, "Tiny Drive", CKind::Pedal, None);
    d.frames(2);
    assert!(d.has("quickRS gear") && !d.has("Tiny Plexi"));
    d.page().gear.show_foot();
    d.frames(2);
    assert!(!d.says("More amps and pedals"));
    d.push("Your captures");
    assert!(
        d.has("Tiny Plexi") && !d.has("Gemini Twin: "),
        "{:?}",
        d.page().controls
    );
    d.push("quickRS gear");
    d.key(K::Home);
    assert!(d.has("Gemini Twin: "));
}

#[test]
fn a_change_opens_on_the_side_and_the_kind_the_piece_comes_from() {
    captures::OF_TEST.set(Some(Default::default()));
    capture(963_611, "Tiny Plexi", CKind::Nam, None);
    capture(963_612, "Tiny Drive", CKind::Pedal, None);
    let mut d = Desk::new("sides");
    let u = changing(&mut d);
    assert!(!d.page().gear.theirs);
    assert_eq!(d.page().gear.shelf, gear::Shelf::Of(0));
    // the same place's captures: the amps
    d.push("Your captures");
    assert_eq!(d.page().gear.lib.as_ref().unwrap().kind, CKind::Nam);
    assert!(d.has("Tiny Plexi") && !d.has("Tiny Drive"));
    let (was, n) = (d.board(), steps(&d));
    d.push("Tiny Plexi");
    d.push("Hear it there first");
    assert_eq!(at(&mut d, u).asset, 963_611);
    d.key(K::Escape);
    assert_eq!((d.board(), steps(&d)), (was, n));
    // one that is a capture opens on theirs, picked
    d.act(Ask::Put(To::Capture(963_611), gear::Into::Place(u)));
    d.act(Ask::View(View::Gear(Want::Change(u))));
    assert!(d.page().gear.theirs);
    assert_eq!(d.page().gear.lib.as_ref().unwrap().picked(), Some(963_611));
    assert!(
        d.says("You have it in") || d.says("In place of Tiny Plexi"),
        "{:?}",
        d.texts
    );
    // and says it is one, where ours say nothing
    d.act(Ask::View(View::Piece(u)));
    assert!(
        d.texts.iter().any(|t| t.to_lowercase().contains("capture")),
        "{:?}",
        d.texts
    );
}

#[test]
fn a_capture_with_an_ir_of_its_own_offers_it() {
    captures::OF_TEST.set(Some(Default::default()));
    capture(963_621, "Tiny Plexi", CKind::Nam, Some(963_622));
    capture(963_622, "Greenbacks", CKind::Ir, None);
    capture(963_623, "V30s", CKind::Ir, None);
    let mut d = Desk::new("own-ir");
    rig(&mut d, &["amp_crunch", "cab_ir"]);
    let mut b = d.board();
    b.blocks[1].set_asset(963_623);
    d.room.rack.rig_step(&mut d.st, b, "An IR");
    let (amp, cab) = (d.board().blocks[0].uid, d.board().blocks[1].uid);
    d.act(Ask::Put(To::Capture(963_621), gear::Into::Place(amp)));
    assert!(d.says("Greenbacks"), "{:?}", d.texts);
    let n = steps(&d);
    d.push("Use the cab IR it came with");
    assert_eq!((at(&mut d, cab).asset, steps(&d)), (963_622, n + 1));
    assert!(!d.has("Use the cab IR it came with"), "it's used now");
}

#[cfg(feature = "shots")]
#[test]
fn the_room_with_captures_fits_too() {
    layoutcheck::turn_on();
    captures::OF_TEST.set(Some(Default::default()));
    for (i, n) in [
        "Tiny Plexi",
        "Tiny Twin",
        "A very long name that somebody gave a capture of an amp once",
    ]
    .into_iter()
    .enumerate()
    {
        capture(963_631 + i as u32, n, CKind::Nam, None);
    }
    let mut bad = Vec::new();
    let low = vec2(1280.0, 720.0);
    for size in [vec2(980.0, 574.0), low, WIDE, vec2(2560.0, 1440.0)] {
        for look in [false, true] {
            let mut d = Desk::sized(&format!("theirs-{}-{look}", size.x), size);
            let u = opened(&mut d, "Crunch", Kind::Amp);
            let want = if look { Want::Look } else { Want::Change(u) };
            d.act(Ask::View(View::Gear(want)));
            d.push("Your captures");
            d.push("Tiny Twin");
            d.check = true;
            d.frames(2);
            let words = |f: &&String| f.contains("Tiny") || f.contains("very long");
            bad.extend(d.found.iter().filter(words).map(|f| format!("{size:?}: {f}")));
            let s = d.scale() as f32;
            let win = Rect::from_min_size(Pos2::ZERO, d.size / s).expand(0.5);
            let all = d.page().controls.clone();
            for (j, (r, n)) in all.iter().enumerate() {
                assert!(win.contains_rect(*r), "{size:?}: {n:?}");
                for (q, m) in &all[j + 1..] {
                    let o = r.intersect(*q);
                    if o.width() > 1.5
                        && o.height() > 1.5
                        && !n.contains("star")
                        && !m.contains("star")
                        && !n.contains("Put a piece in")
                        && !m.contains("Put a piece in")
                    {
                        bad.push(format!("{size:?}: {n:?} and {m:?}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn a_second_amp_takes_the_firsts_place_wherever_its_put_in() {
    let mut d = Desk::new("one-amp");
    rig(&mut d, &["squeeze", "amp_crunch", "cab_4x12", "room"]);
    let first = d.board().blocks[0].uid;
    for (id, want) in [
        ("amp_lead", ["squeeze", "amp_lead", "cab_4x12", "room"]),
        ("cab_2x12", ["squeeze", "amp_lead", "cab_2x12", "room"]),
    ] {
        for before in [Some(first), None] {
            d.act(Ask::Put(model(id), gear::Into::Before(before)));
            assert_eq!(d.ids(), want, "{id}");
            assert!(d.page().said().is_some_and(|s| s.contains("in place of")));
        }
        assert!(d.board().blocks.iter().all(|b| b.on));
    }
}

#[test]
fn a_cabs_two_mic_knobs_agree() {
    let mut d = Desk::new("one-mic");
    rig(&mut d, &["amp_crunch", "cab_4x12"]);
    let u = d.board().blocks[1].uid;
    let def = d.board().blocks[1].def();
    let k = |key: &str| def.knob_index(key).unwrap();
    let mics = |d: &mut Desk| {
        let b = d.board().blocks[1];
        (
            b.v[k("mic_type")],
            b.v[k("mic_model")],
            crate::pedalfaces::mic_kind(&b),
        )
    };
    d.act(Ask::Knob(u, k("mic_type"), 2.0));
    assert_eq!(mics(&mut d), (2.0, 0.0, 2));
    d.act(Ask::Knob(u, k("mic_model"), 1.0));
    assert_eq!(mics(&mut d), (0.0, 1.0, 0), "a named dynamic is a dynamic");
    d.act(Ask::Knob(u, k("mic_model"), 2.0));
    assert_eq!(mics(&mut d), (1.0, 2.0, 1));
    d.act(Ask::Knob(u, k("mic_type"), 2.0));
    assert_eq!(mics(&mut d), (2.0, 0.0, 2), "another type is that type's own mic");
    // and in ours
    for (n, b) in rigs::starters() {
        for c in b
            .blocks
            .iter()
            .filter(|b| b.def().knob_index("mic_model").is_some())
        {
            assert_eq!(c.v[k("mic_type")] as usize, crate::pedalfaces::mic_kind(c), "{n}");
        }
    }
}

#[test]
fn nam_and_cab_ir_lead_to_where_they_are() {
    let mut d = Desk::new("nam-words");
    for q in ["nam", "IR", "tone3000"] {
        d.act(Ask::View(View::Gear(Want::Look)));
        d.page().gear.find();
        d.frame(vec![Event::Text(q.into())]);
        d.frames(2);
        assert!(d.says("recordings of real gear"), "{q}: {:?}", d.texts);
        d.push("Get some\u{2026}");
        assert!(d.page().gear.theirs, "{q}");
        d.act(Ask::View(View::Rig));
    }
}

/// The window it closed the app in: a capture picked far down a list that's low.
#[test]
fn a_captures_change_opens_in_every_window_with_its_list() {
    captures::OF_TEST.set(Some(Default::default()));
    for i in 0..9 {
        capture(963_701 + i, &format!("Tiny {i}"), CKind::Nam, None);
    }
    for size in [
        vec2(980.0, 574.0),
        vec2(1280.0, 720.0),
        vec2(1366.0, 768.0),
        vec2(1100.0, 574.0),
        WIDE,
    ] {
        for i in 0..9 {
            let mut d = Desk::sized(&format!("low-{}-{i}", size.x), size);
            let u = opened(&mut d, "Crunch", Kind::Amp);
            d.act(Ask::Put(To::Capture(963_701 + i), gear::Into::Place(u)));
            d.act(Ask::View(View::Gear(Want::Change(u))));
            assert!(d.page().gear.theirs);
            let n = d
                .page()
                .controls
                .iter()
                .filter(|c| c.1.starts_with("Tiny "))
                .count();
            assert!(n >= 3, "{size:?}: {n} rows of the list");
            let its = format!("Tiny {i}: ");
            assert!(d.has(&its), "{size:?}: {its} isn't in sight");
        }
    }
}

#[test]
fn the_keys_of_a_piece_stay_where_they_are_from_one_to_the_next() {
    let mut d = Desk::new("still-keys");
    d.ready("Clean");
    let all: Vec<u32> = d.board().blocks.iter().map(|b| b.uid).collect();
    let mut was = None;
    for u in all {
        d.act(Ask::View(View::Piece(u)));
        for _ in 0..2 {
            let now = (d.at("Change it for another"), d.at("Take out of the rig"));
            let was: &(Rect, Rect) = was.get_or_insert(now);
            let far = |a: Rect, b: Rect| (a.min - b.min).length() + (a.max - b.max).length();
            assert!(far(was.0, now.0) + far(was.1, now.1) < 0.1, "{was:?} {now:?}");
            d.act(Ask::Switch(u));
        }
    }
}
