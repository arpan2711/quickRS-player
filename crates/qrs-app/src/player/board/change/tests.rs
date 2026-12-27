//! A piece changed in place (P63.4). The first tests are what everyone has: only our own gear, no library of captures.

use super::*;
use crate::player::scenarios::H;
use crate::room::rigs::same_sound;
use qrs_audio::board::{BoardProcessor, level};
use qrs_audio::rt::ToneProcessor;

/// A one-layer capture that makes sound, that says it is `gear` ("amp": no cab in it, "amp_cab": with one).
fn capture(id: u32, gear: &str) {
    let json = format!(
        r#"{{"version":"0.5.4","architecture":"WaveNet","sample_rate":48000,
        "metadata":{{"name":"Tiny","gear_type":"{gear}"}},
        "config":{{"layers":[{{"input_size":1,"condition_size":1,"channels":1,"head_size":1,"kernel_size":1,
        "dilations":[1],"activation":"ReLU","gated":false,"head_bias":false}}],"head":null,"head_scale":1.0}},
        "weights":[1.0,2.0,0.0,0.0,1.0,0.0,1.0,1.0]}}"#
    );
    nam::register_nam(id, &json).unwrap();
    assert_eq!(captures::has_cab(id), Some(gear == "amp_cab"));
}

fn b(id: &str) -> Block {
    Block::of(id).unwrap()
}

fn off(mut x: Block) -> Block {
    x.on = false;
    x
}

fn file(id: &str, asset: u32) -> Block {
    let mut x = b(id);
    x.set_asset(asset);
    x
}

fn model(id: &str) -> To {
    To::Model(catalog::find(id).unwrap())
}

/// The player on a song with no tones, `board` as your own rig at the level quickRS gives it, on the null devices.
struct T {
    h: H,
}

impl T {
    fn new(blocks: Vec<Block>) -> T {
        let mut h = H::new();
        h.st.config.set("tone_v2", "board");
        let mut board = Board::new(blocks);
        let l = level::board_lufs(&board, false);
        board.level_db = tenth(level::TARGET_LUFS - l);
        pb::set_my_board(&mut h.st.config, &board);
        pb::set_my_level_app(&mut h.st.config, Some(board.level_db));
        h.p.rack_sync();
        let mut t = T { h };
        let e = t.r().engine.clone().unwrap();
        e.set_tone(qrs_audio::tone::ToneSpec::Board {
            board: Board::default(),
        });
        t.frame();
        t
    }

    fn r(&mut self) -> &mut Rack {
        &mut self.h.p.rack
    }

    fn frame(&mut self) {
        self.h.p.rack.board_update(&mut self.h.st);
    }

    fn now(&mut self) -> Board {
        self.h.p.rack.board_now(&self.h.st)
    }

    fn uid(&mut self, id: &str) -> u32 {
        let b = self.now();
        b.blocks.iter().find(|x| x.def().id == id).expect(id).uid
    }

    fn change(&mut self, uid: u32, to: To) -> Option<Changed> {
        self.h.p.rack.change_piece(&mut self.h.st, uid, to)
    }

    fn undo(&mut self) {
        self.h.p.rack.undo_edit(&mut self.h.st);
    }

    /// Frames until the change is measured and its glide is over: every level on the way.
    fn settle(&mut self) -> Vec<f32> {
        let mut seen = vec![self.now().level_db];
        let from = Instant::now();
        while self.h.p.rack.board.evening.is_some() {
            assert!(from.elapsed() < Duration::from_secs(60), "never measured");
            self.frame();
            let l = self.now().level_db;
            if seen.last() != Some(&l) {
                seen.push(l);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        seen
    }

    /// Nothing sounds that isn't the rig on the screen.
    fn in_step(&mut self) {
        let want = self.h.p.rack.heard(&self.h.st);
        assert_eq!(self.r().board.sent.as_ref(), Some(&want));
        let tone = self.r().engine.clone().unwrap().tone();
        assert_eq!(tone.board(), Some(&want));
    }
}

fn loud(b: &Board) -> f32 {
    level::board_lufs(b, false) + b.level_db
}

/// Every kind of piece, ours for ours.
#[test]
fn any_piece_changes_in_its_place_with_no_captures_at_all() {
    let mut t = T::new(vec![
        b("green").with("drive", 6.0),
        b("amp_crunch").with("gain", 4.0).with("treble", 7.0),
        b("cab_4x12"),
        b("analog_delay").with("mix", 40.0),
        b("room"),
    ]);
    for (from, to) in [
        ("green", "rodent"),
        ("amp_crunch", "amp_lead"),
        ("cab_4x12", "cab_2x12"),
        ("analog_delay", "digital_delay"),
        ("room", "hall"),
    ] {
        let (was, uid, steps) = (t.now(), t.uid(from), t.r().hist_len());
        let done = t.change(uid, model(to)).expect("changed");
        assert_eq!(done.own_ir, None);
        let now = t.now();
        for (i, (x, y)) in was.blocks.iter().zip(&now.blocks).enumerate() {
            assert_eq!(x.uid, y.uid, "{to}: every piece keeps its id and place");
            if x.uid == uid {
                assert_eq!((y.def().id, y.on), (to, true));
            } else {
                assert_eq!(x, y, "{to}: piece {i} was not the one changed");
            }
        }
        t.in_step();
        assert_eq!(t.r().hist_len(), steps + 1, "{to}: one step");
        let words = t.r().undo_label().unwrap();
        let (a, b) = (b(from).def().name, b(to).def().name);
        assert_eq!(words, format!("{a} \u{2192} {b}"));
        t.undo();
        assert!(same_sound(&t.now(), &was), "{to}: undone");
        t.in_step();
        t.h.p.rack.redo_edit(&mut t.h.st);
        assert!(same_sound(&t.now(), &now), "{to}: redone");
        t.settle();
    }
    // knobs both have are carried
    let b = t.now();
    assert_eq!(b.blocks[1].get("gain"), Some(4.0));
    assert_eq!(b.blocks[1].get("treble"), Some(7.0));
    assert_eq!(b.blocks[3].get("mix"), Some(40.0));
    // the same again is no change
    let steps = t.r().hist_len();
    let amp = b.blocks[1].uid;
    assert_eq!(t.change(amp, model("amp_lead")), None);
    assert_eq!(t.change(4_000_000_000, model("amp_lead")), None);
    assert_eq!(t.r().hist_len(), steps);
}

/// It's kept: the rig read again is the changed one, its level still quickRS's.
#[test]
fn a_change_is_kept_and_its_level_stays_quickrss() {
    let mut t = T::new(vec![b("amp_clean").with("gain", 3.0), b("cab_2x12")]);
    let was = t.now();
    let uid = t.uid("amp_clean");
    let done = t.change(uid, model("amp_modern")).unwrap();
    assert!(done.moved < -3.0, "a loud amp for a quiet one: {}", done.moved);
    assert!(same_sound(&pb::my_board(&t.h.st.config), &t.now()));
    assert_eq!(pb::my_level_app(&t.h.st.config), Some(t.now().level_db));
    // undone, and that level is quickRS's too: the next change is matched as well
    t.undo();
    assert_eq!(pb::my_level_app(&t.h.st.config), Some(was.level_db));
    assert!(t.change(uid, model("amp_modern")).unwrap().moved < -3.0);
}

/// A piece that's off stays off, and a cab you switched off isn't switched on by another amp.
#[test]
fn a_change_switches_nothing_on() {
    let mut t = T::new(vec![off(b("green")), b("amp_clean"), off(b("cab_2x12"))]);
    let (d, a) = (t.uid("green"), t.uid("amp_clean"));
    t.change(d, model("blues")).unwrap();
    t.change(a, model("amp_chime")).unwrap();
    let on: Vec<bool> = t.now().blocks.iter().map(|x| x.on).collect();
    assert_eq!(on, [false, true, false]);
}

/// A knob turned on the piece in between goes with it; one that wasn't comes back as it was left.
#[test]
fn a_piece_that_comes_back_is_as_it_was_left_but_for_what_was_turned() {
    let mut t = T::new(vec![
        b("amp_crunch").with("gain", 7.0).with("treble", 3.0),
        b("cab_4x12"),
    ]);
    let uid = t.uid("amp_crunch");
    t.change(uid, model("amp_lead")).unwrap();
    let gain = b("amp_lead").def().knob_index("gain").unwrap();
    t.h.p.rack.set_knob(&mut t.h.st, uid, gain, 2.0);
    t.change(uid, model("amp_crunch")).unwrap();
    let amp = t.now().blocks[0];
    assert_eq!((amp.get("gain"), amp.get("treble")), (Some(2.0), Some(3.0)));
}

#[test]
fn an_amp_changed_for_a_capture_keeps_its_place_its_uid_and_one_undo_step() {
    capture(963_001, "amp");
    let mut t = T::new(vec![b("green"), b("amp_crunch"), b("cab_4x12"), b("room")]);
    let was = t.now();
    let uid = was.blocks[1].uid;
    t.change(uid, To::Capture(963_001)).unwrap();
    let now = t.now();
    let ids: Vec<(u32, &str, bool)> = now.blocks.iter().map(|x| (x.uid, x.def().id, x.on)).collect();
    assert_eq!(ids[1], (uid, "amp_nam", true));
    assert_eq!(now.blocks[1].asset, 963_001);
    // (it has no cab in it: ours goes on playing)
    assert_eq!(ids[2], (was.blocks[2].uid, "cab_4x12", true));
    assert_eq!((now.blocks[0], now.blocks[3]), (was.blocks[0], was.blocks[3]));
    assert_eq!(t.r().hist_len(), 1);
    t.in_step();
    t.undo();
    assert_eq!(t.now(), was);
    t.in_step();
    nam::unregister(963_001);
}

/// The walk of the old MODELLED | NAM key, there and back: ours, a capture, ours; and from a capture.
#[test]
fn capture_to_ours_and_back_is_the_rig_you_started_with() {
    capture(963_011, "amp");
    capture(963_012, "amp_cab");
    let starts = [
        vec![
            b("green"),
            b("amp_crunch").with("gain", 6.5),
            b("cab_4x12"),
            b("room"),
        ],
        vec![b("green"), file("amp_nam", 963_011), b("cab_4x12"), b("room")],
        // (the capture has its cab, so ours is there and off; and one with no other cab at all)
        vec![file("amp_nam", 963_012).with("output", -3.0), off(b("cab_4x12"))],
        vec![file("amp_nam", 963_012), b("room")],
    ];
    for (k, start) in starts.into_iter().enumerate() {
        let mut t = T::new(start);
        let was = t.now();
        let amp = was
            .blocks
            .iter()
            .find(|x| x.def().kind == Kind::Amp)
            .copied()
            .unwrap();
        let home = match amp.def().file {
            true => To::Capture(amp.asset),
            false => To::Model(amp.model),
        };
        for there in [
            To::Capture(963_011),
            To::Capture(963_012),
            model("amp_lead"),
            model("amp_clean"),
        ] {
            if there == home {
                continue;
            }
            t.change(amp.uid, there).expect("changed");
            let now = t.now();
            // whatever it is, it has a cab: its own, or one that's on
            let x = now.blocks[now.index_of(amp.uid).unwrap()];
            let cabs = now
                .blocks
                .iter()
                .filter(|x| x.on && x.def().kind == Kind::Cab)
                .count();
            let own = x.def().file && captures::has_cab(x.asset) == Some(true);
            assert_eq!(cabs, if own { 0 } else { 1 }, "start {k}, {there:?}");
            assert!(
                x.def().file || x.get("gain").unwrap() > 1.0,
                "a gain it can be heard at"
            );
            t.settle();
            t.change(amp.uid, home).expect("changed back");
            assert_eq!(t.now(), was, "start {k}, by {there:?}");
            t.in_step();
        }
    }
    nam::unregister(963_011);
    nam::unregister(963_012);
}

/// D153: a song's board with the capture on and the song's own amp beside it.
#[test]
fn changing_the_amp_on_a_two_amp_board_leaves_the_kept_one() {
    capture(963_021, "amp_cab");
    let mut t = T::new(vec![
        file("pedal_nam", 963_021),
        off(b("green")),
        file("amp_nam", 963_021),
        off(b("amp_crunch").with("gain", 6.5)),
        off(b("cab_4x12")),
        b("hall"),
    ]);
    let was = t.now();
    let uid = was.blocks[2].uid;
    t.change(uid, model("amp_chime")).unwrap();
    let now = t.now();
    assert_eq!(now.blocks[2].def().id, "amp_chime");
    assert!(now.blocks[4].on, "our cab with our amp");
    for i in [0, 1, 3, 5] {
        assert_eq!(now.blocks[i], was.blocks[i], "piece {i}");
    }
    // "Switch to it" is one step too, as loud, and back
    let kept = was.blocks[3].uid;
    let steps = t.r().hist_len();
    t.h.p.rack.switch_to(&mut t.h.st, kept).expect("kept there");
    let on: Vec<bool> = t.now().blocks.iter().map(|x| x.on).collect();
    assert_eq!(on[2..5], [false, true, true]);
    assert_eq!(t.r().hist_len(), steps + 1);
    t.in_step();
    assert!(
        t.h.p.rack.switch_to(&mut t.h.st, kept).is_none(),
        "it plays already"
    );
    nam::unregister(963_021);
}

#[test]
fn a_changed_amp_is_within_1_db_of_the_one_before() {
    capture(963_031, "amp");
    let mut t = T::new(vec![
        b("green").with("drive", 4.0),
        b("amp_clean").with("gain", 3.0),
        b("cab_2x12"),
    ]);
    let want = loud(&t.now());
    assert!((want - level::TARGET_LUFS).abs() < 0.3, "{want}");
    let (d, a, c) = (t.uid("green"), t.uid("amp_clean"), t.uid("cab_2x12"));
    for (uid, to) in [
        (a, model("amp_modern")),
        (a, To::Capture(963_031)),
        (d, model("big_pi")),
        (c, model("cab_1x15")),
        (a, model("amp_tweed")),
    ] {
        t.change(uid, to).unwrap();
        let seen = t.settle();
        let now = t.now();
        let l = loud(&now);
        println!("{to:?}: {:+.1} dB at once, then {:?}", seen[0], seen.last());
        assert!((l - want).abs() <= 1.05, "{to:?}: {l:.1} LUFS, was {want:.1}");
        // one glide at most, one way
        let up = seen.windows(2).all(|w| w[1] > w[0]);
        let down = seen.windows(2).all(|w| w[1] < w[0]);
        assert!(up || down, "{seen:?}");
        assert_eq!(pb::my_level_app(&t.h.st.config), Some(now.level_db));
        assert!(same_sound(&pb::my_board(&t.h.st.config), &now), "kept");
        t.in_step();
    }
    assert_eq!(
        t.r().hist_len(),
        5,
        "putting the level right is no step of its own"
    );
    // measured before: right at once, nothing to wait for
    t.change(a, To::Capture(963_031)).unwrap();
    t.settle();
    t.change(a, model("amp_tweed")).unwrap();
    assert!(t.r().board.evening.is_none());
    nam::unregister(963_031);
}

#[test]
fn a_level_set_by_hand_is_never_touched() {
    let mut t = T::new(vec![b("amp_clean").with("gain", 3.0), b("cab_2x12")]);
    t.h.p.rack.board_edit(&mut t.h.st, |b| b.level_db = -9.5);
    t.h.p.rack.board_commit(&mut t.h.st);
    let uid = t.uid("amp_clean");
    for id in ["amp_modern", "amp_tweed"] {
        assert_eq!(t.change(uid, model(id)).unwrap().moved, 0.0);
        assert_eq!(t.settle(), [-9.5]);
    }
    assert_eq!(pb::my_level_app(&t.h.st.config), None, "still yours");
}

/// Anything turned after the change: the level stays where it was put at once.
#[test]
fn a_knob_turned_meanwhile_ends_the_putting_right() {
    capture(963_041, "amp");
    let mut t = T::new(vec![b("amp_clean").with("gain", 3.0), b("cab_2x12")]);
    let uid = t.uid("amp_clean");
    t.change(uid, To::Capture(963_041)).unwrap();
    assert!(t.r().board.evening.is_some());
    let at = t.now().level_db;
    let bass = b("amp_nam").def().knob_index("bass").unwrap();
    t.h.p.rack.set_knob(&mut t.h.st, uid, bass, 3.0);
    t.h.p.rack.board_commit(&mut t.h.st);
    assert_eq!(t.settle(), [at]);
    nam::unregister(963_041);
}

/// The capture's own IR: in when the rig has none, offered when it has, and gone again with the capture.
#[test]
fn a_captures_ir_comes_only_where_there_is_none() {
    let new = New {
        model: catalog::find("amp_nam").unwrap(),
        asset: 963_051,
        ir: Some(963_052),
        drive: None,
    };
    let no_cab: &dyn Fn(u32) -> Option<bool> = &|_| Some(false);
    let ours = Board::new(vec![b("amp_crunch").with("gain", 6.5), b("cab_4x12")]);
    let uid = ours.blocks[0].uid;
    let (now, left) = swapped(&ours, uid, &new, false, &[], no_cab).unwrap();
    let ids: Vec<(&str, bool, u32)> = now.blocks.iter().map(|x| (x.def().id, x.on, x.asset)).collect();
    assert_eq!(
        ids,
        [
            ("amp_nam", true, 963_051),
            ("cab_ir", true, 963_052),
            ("cab_4x12", false, 0)
        ]
    );
    let back = New {
        model: ours.blocks[0].model,
        asset: 0,
        ir: None,
        drive: None,
    };
    let (home, _) = swapped(&now, uid, &back, false, &[left], no_cab).unwrap();
    assert_eq!(home, ours);
    // two of yours on together: neither is written over, and both are back on after a turn of ours
    let mine = Board::new(vec![
        file("amp_nam", 963_053),
        file("cab_ir", 963_054),
        file("cab_ir", 963_055),
        off(b("cab_4x12")),
    ]);
    let uid = mine.blocks[0].uid;
    let (now, left) = swapped(&mine, uid, &new, false, &[], no_cab).unwrap();
    assert_eq!(now.blocks[1..], mine.blocks[1..]);
    let (ours, l2) = swapped(&now, uid, &back, false, std::slice::from_ref(&left), no_cab).unwrap();
    let on: Vec<bool> = ours.blocks.iter().map(|x| x.on).collect();
    assert_eq!(on, [true, false, false, true]);
    let (again, _) = swapped(&ours, uid, &new, false, &[left, l2], no_cab).unwrap();
    assert_eq!(again, now);
    // only IRs on the board: ours plays into them rather than bare
    let irs = Board::new(vec![file("amp_nam", 963_053), file("cab_ir", 963_054)]);
    let (ours, _) = swapped(&irs, irs.blocks[0].uid, &back, false, &[], no_cab).unwrap();
    assert!(ours.blocks[1].on && ours.blocks.len() == 2);
}

/// The same from the library's word: yours stays, the page has the other to offer, and taking it is one step.
#[test]
fn the_ir_a_capture_came_with_is_offered_beside_yours() {
    capture(963_081, "amp");
    let item = crate::captures::Item {
        id: 963_081,
        name: "Tiny".into(),
        ir: Some(963_082),
        ..crate::captures::blank(crate::captures::Kind::Nam)
    };
    crate::captures::with(|l| l.items.push(item));
    let mut t = T::new(vec![b("amp_crunch"), file("cab_ir", 963_083), off(b("cab_4x12"))]);
    let (amp, cab) = (t.now().blocks[0].uid, t.now().blocks[1].uid);
    let done = t.change(amp, To::Capture(963_081)).unwrap();
    assert_eq!(done.own_ir, Some(963_082));
    assert_eq!(t.now().blocks[1].asset, 963_083, "yours is still there");
    assert_eq!(
        t.r().undo_label().unwrap(),
        format!("{} \u{2192} Tiny", b("amp_crunch").def().name)
    );
    let (was, steps) = (t.now(), t.r().hist_len());
    t.h.p.rack.use_own_ir(&mut t.h.st, amp).unwrap();
    let now = t.now();
    assert_eq!((now.blocks[1].uid, now.blocks[1].asset), (cab, 963_082));
    assert_eq!((t.r().hist_len(), captures::own_ir(&now, amp)), (steps + 1, None));
    t.in_step();
    t.undo();
    assert!(same_sound(&t.now(), &was));
    // and a rig with no IR has it at once
    let mut t = T::new(vec![b("amp_crunch"), b("cab_4x12")]);
    let amp = t.uid("amp_crunch");
    assert_eq!(t.change(amp, To::Capture(963_081)).unwrap().own_ir, None);
    let cabs: Vec<(u32, bool)> = t.now().blocks[1..].iter().map(|x| (x.asset, x.on)).collect();
    assert_eq!(cabs, [(963_082, true), (0, false)]);
    crate::captures::with(|l| l.items.retain(|i| i.id != 963_081));
    nam::unregister(963_081);
}

#[test]
fn a_cab_that_flips_with_the_amp_crosses_over_whole() {
    let one = Board::new(vec![b("green"), b("amp_crunch"), b("cab_4x12"), b("room")]);
    let same = |f: &dyn Fn(&mut Board)| {
        let mut x = one.clone();
        f(&mut x);
        fade_for(&one, &x)
    };
    let nam = file("amp_nam", 1);
    let to = |x: &mut Block, n: &Block| *x = Block { uid: x.uid, ..*n };
    assert_eq!(same(&|x| to(&mut x.blocks[1], &nam)), ToneFade::Edit);
    assert_eq!(
        same(&|x| {
            to(&mut x.blocks[1], &nam);
            x.blocks[2].on = false;
        }),
        ToneFade::Rig
    );
    assert_eq!(
        same(&|x| {
            to(&mut x.blocks[1], &b("amp_modern"));
            x.level_db = -8.0;
        }),
        ToneFade::Rig
    );
    assert_eq!(same(&|x| x.blocks[2].on = false), ToneFade::Edit);
    assert_eq!(same(&|x| x.blocks[1].on = false), ToneFade::Edit);
    assert_eq!(same(&|x| x.level_db = -8.0), ToneFade::Edit);
    assert_eq!(same(&|x| *x = x.renewed()), ToneFade::Rig);
    assert_eq!(same(&|x| x.blocks.clear()), ToneFade::Rig);
}

/// Loudness above 4 kHz of every 128 samples (dB).
fn fizz(y: &[f32]) -> Vec<f32> {
    let w = std::f32::consts::TAU * 4000.0 / 48000.0;
    let mut y = y.to_vec();
    for q in [0.54f32, 1.31] {
        let (c, a) = (w.cos(), w.sin() / (2.0 * q));
        let k = 1.0 + a;
        let (b0, b1) = ((1.0 + c) / 2.0 / k, -(1.0 + c) / k);
        let (a1, a2) = (-2.0 * c / k, (1.0 - a) / k);
        let (mut z1, mut z2) = (0.0, 0.0);
        for v in y.iter_mut() {
            let o = b0 * *v + z1;
            (z1, z2) = (b1 * *v - a1 * o + z2, b0 * *v - a2 * o);
            *v = o;
        }
    }
    let e = |c: &[f32]| c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32;
    y.chunks(128).map(|c| 10.0 * e(c).max(1e-9).log10()).collect()
}

#[test]
fn changing_to_a_capture_with_its_cab_makes_no_burst() {
    capture(963_061, "amp_cab");
    // (the 1x15 is the darkest of ours, 12 dB down over 4 kHz: with most cabs there's hardly a burst to hear)
    let amp = b("amp_modern")
        .with("gain", 9.0)
        .with("treble", 9.0)
        .with("presence", 9.0);
    let mut t = T::new(vec![amp, b("cab_1x15")]);
    let was = t.now();
    t.change(was.blocks[0].uid, To::Capture(963_061)).unwrap();
    let now = t.now();
    assert!(!now.blocks[1].on);
    assert_eq!(fade_for(&was, &now), ToneFade::Rig);
    assert_eq!(fade_for(&now, &was), ToneFade::Rig, "and undone the same way");
    // (a low note held: all there is over 4 kHz is what the amps make, and the cab takes that away)
    let note = |i: usize| 0.2 * (std::f32::consts::TAU * 110.0 * i as f32 / 48000.0).sin();
    let x: Vec<f32> = (0..375 * 128).map(note).collect();
    let at = 187 * 128;
    let mut in_place = -99.0f32;
    let run = |p: &mut BoardProcessor, x: &[f32]| {
        let mut y = x.to_vec();
        y.chunks_mut(128).for_each(|c| p.process(c));
        y
    };
    let whole = |b: &Board| run(&mut BoardProcessor::new(b, 48000), &x);
    for (from, to) in [(&was, &now), (&now, &was)] {
        let (a, b) = (whole(from), whole(to));
        // (as the engine does it: the new rig made at the change, the two side by side)
        let fresh = run(&mut BoardProcessor::new(to, 48000), &x[at..]);
        let n = (ToneFade::Rig.secs() * 48000.0) as usize;
        let mut y = a.clone();
        for (i, v) in y[at..].iter_mut().enumerate() {
            let (out, into) = ToneFade::Rig.gains((i as f32 / n as f32).min(1.0));
            *v = *v * out + fresh[i] * into;
        }
        // (in place, for the size of what this avoids)
        let mut p = BoardProcessor::new(from, 48000);
        let mut z = run(&mut p, &x[..at]);
        for c in qrs_audio::board::diff(from, to, 48000).unwrap() {
            drop(p.board(c));
        }
        z.extend(run(&mut p, &x[at..]));
        let (a, b) = (fizz(&a), fizz(&b));
        let over = |y: &[f32]| {
            let y = fizz(y);
            let end = (at + n) / 128 + 8;
            // (either end, a turn of the note round about: a block is a third of one)
            let ends = |i: usize| {
                a[i - 2..i + 3]
                    .iter()
                    .chain(&b[i - 2..i + 3])
                    .fold(-70.0f32, |m, v| m.max(*v))
            };
            (at / 128..end).map(|i| y[i] - ends(i)).fold(-99.0f32, f32::max)
        };
        println!(
            "over both ends: whole {:+.1} dB, in place {:+.1} dB",
            over(&y),
            over(&z)
        );
        assert!(over(&y) < 3.0, "{:+.1} dB", over(&y));
        in_place = in_place.max(over(&z));
    }
    assert!(
        in_place > 3.0,
        "(in place it does, or this test hears nothing) {in_place:+.1} dB"
    );
    nam::unregister(963_061);
}

/// A capture is read, built and measured somewhere else: the frame that asked for it, and those after, go straight on.
#[test]
fn the_window_does_not_wait_for_a_capture() {
    capture(963_071, "amp");
    let mut t = T::new(vec![b("green"), b("amp_crunch"), b("cab_4x12"), b("room")]);
    let uid = t.uid("amp_crunch");
    // (the lowest of five there and back: another test's load isn't this one's)
    let mut best = Duration::MAX;
    for _ in 0..5 {
        let at = Instant::now();
        t.change(uid, To::Capture(963_071)).unwrap();
        t.frame();
        best = best.min(at.elapsed());
        t.in_step();
        t.change(uid, model("amp_crunch")).unwrap();
    }
    println!("asked for, sent and drawn on in {best:?}");
    assert!(best < Duration::from_millis(16), "{best:?}");
    assert!(t.r().engine.clone().unwrap().flush_tone(), "and it does arrive");
    nam::unregister(963_071);
}

/// Hold W: heard without the piece, and nothing else happens.
#[test]
fn a_piece_held_out_is_only_not_heard() {
    let mut t = T::new(vec![b("green"), b("amp_crunch"), b("cab_4x12")]);
    let (was, uid) = (t.now(), t.uid("green"));
    let saved = pb::my_board(&t.h.st.config);
    for _ in 0..3 {
        t.h.p.rack.without(&t.h.st, Some(uid));
        t.frame();
    }
    let heard = t.h.p.rack.heard(&t.h.st);
    assert!(!heard.blocks[0].on && heard.blocks[1].on);
    t.in_step();
    assert_eq!(fade_for(&was, &heard), ToneFade::Edit, "as its own switch");
    assert_eq!(t.now(), was);
    t.h.p.rack.without(&t.h.st, None);
    t.in_step();
    assert_eq!(t.h.p.rack.heard(&t.h.st), was);
    assert_eq!(t.r().hist_len(), 0);
    assert!(same_sound(&pb::my_board(&t.h.st.config), &saved));
}

/// Heard before it's chosen: every one from the rig you had, as loud, and no step until it's kept.
#[test]
fn a_piece_is_heard_in_place_and_only_the_one_kept_is_a_step() {
    let mut t = T::new(vec![b("green"), b("amp_clean").with("gain", 3.0), b("cab_2x12")]);
    let (uid, drive) = (t.uid("amp_clean"), t.uid("green"));
    // (a step, and one to redo)
    t.change(drive, model("rodent")).unwrap();
    t.change(drive, model("blues")).unwrap();
    t.undo();
    t.settle();
    let was = t.now();
    let want = loud(&was);
    let hear = |t: &mut T, id: &str| t.h.p.rack.hear_piece(&mut t.h.st, uid, model(id));
    for id in ["amp_modern", "amp_tweed", "amp_lead"] {
        hear(&mut t, id).expect("heard");
        t.settle();
        let now = t.now();
        assert_eq!(now.blocks[1].def().id, id);
        assert!(
            (loud(&now) - want).abs() <= 1.05,
            "{id}: {:.1} for {want:.1}",
            loud(&now)
        );
        assert_eq!((now.blocks[0], now.blocks[2]), (was.blocks[0], was.blocks[2]));
        assert_eq!(t.r().hist_len(), 1, "{id}: no step on the way");
        assert_eq!(t.r().hearing().map(|h| h.1.def().id), Some("amp_clean"));
        t.in_step();
        assert_eq!(hear(&mut t, id), None, "it's the one heard");
    }
    // back: the rig you had, with its steps and what could be redone
    assert!(t.h.p.rack.hear_back(&mut t.h.st));
    assert_eq!(t.now(), was);
    assert_eq!(
        pb::my_level_app(&t.h.st.config),
        Some(was.level_db),
        "its level is still quickRS's"
    );
    assert!(same_sound(&pb::my_board(&t.h.st.config), &was));
    assert_eq!(
        t.r().redo_label(),
        Some(format!(
            "{} \u{2192} {}",
            b("rodent").def().name,
            b("blues").def().name
        ))
    );
    assert_eq!(t.r().hist_len(), 1);
    t.in_step();
    assert!(!t.h.p.rack.hear_back(&mut t.h.st), "nothing's being tried");
    // kept: one step, from the piece you had
    hear(&mut t, "amp_modern").unwrap();
    hear(&mut t, "amp_lead").unwrap();
    assert!(t.h.p.rack.hear_keep(&mut t.h.st));
    let kept = t.now();
    assert_eq!(t.r().hist_len(), 2);
    let words = format!(
        "{} \u{2192} {}",
        b("amp_clean").def().name,
        b("amp_lead").def().name
    );
    assert_eq!(t.r().undo_label(), Some(words));
    assert!(!t.r().can_redo());
    t.undo();
    assert_eq!(t.now(), was);
    t.h.p.rack.redo_edit(&mut t.h.st);
    assert!(same_sound(&t.now(), &kept));
}

/// Walking past the piece you had is having it back, off if it was off; then there's nothing to keep.
#[test]
fn hearing_the_piece_you_had_again_is_the_rig_you_had() {
    let mut t = T::new(vec![off(b("green")), b("amp_clean"), b("cab_2x12")]);
    let was = t.now();
    let uid = t.uid("green");
    t.h.p.rack.hear_piece(&mut t.h.st, uid, model("rodent")).unwrap();
    assert!(t.now().blocks[0].on, "one that's tried can be heard");
    t.settle();
    t.h.p.rack.hear_piece(&mut t.h.st, uid, model("green")).unwrap();
    t.settle();
    assert_eq!(t.now(), was);
    assert_eq!(t.r().hearing(), None);
    assert!(!t.h.p.rack.hear_keep(&mut t.h.st));
    assert_eq!(t.r().hist_len(), 0);
    // and another piece asked for ends the first trial
    t.h.p.rack.hear_piece(&mut t.h.st, uid, model("rodent")).unwrap();
    let cab = t.uid("cab_2x12");
    t.h.p
        .rack
        .hear_piece(&mut t.h.st, cab, model("cab_4x12"))
        .unwrap();
    assert_eq!(t.now().blocks[0], was.blocks[0]);
    assert!(t.h.p.rack.hear_back(&mut t.h.st));
    assert_eq!(t.now(), was);
}
