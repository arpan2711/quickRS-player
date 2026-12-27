//! What a player never loses (P61 R2), tested as they'd meet it: a take whichever way it ends (B1, M2), a fair score
//! with the guitar's input gone (H3), the count-in after a long pause (M6), why a song is paused after sleep (M7).

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::Key;
use qrs_analysis::Judgement;
use qrs_audio::backend::{Backend, BufferSize, DeviceId};
use qrs_audio::{InputRoute, Route};

use super::scenarios::H;
use super::sign::Sign;

fn dev(id: &str) -> DeviceId {
    DeviceId {
        backend: Backend::Null,
        id: id.into(),
    }
}

/// The interface on `id`, or gone.
fn plug(h: &H, id: Option<&str>) {
    let e = h.p.engine().expect("an engine");
    e.open(Route {
        input: id.map(|id| InputRoute {
            device: dev(id),
            channel: 0,
        }),
        output: Some(dev("null")),
        exclusive: false,
        buffer: BufferSize::Frames(256),
        base_channel: 0,
    });
    assert!(e.settle(Duration::from_secs(10)));
    assert_eq!(e.status().input.is_some(), id.is_some());
}

/// `n` more samples in from the input (a busy PC can take its time over them).
fn hear(h: &H, n: u64) {
    let written = || h.p.engine().map_or(0, |e| e.capture().written());
    let was = written();
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while written() < was + n {
        assert!(std::time::Instant::now() < until, "no samples from the input");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The input back, and its first samples in.
fn plug_back(h: &H) {
    plug(h, Some("null"));
    hear(h, 1);
}

/// The takes written (WAV), once they all are.
fn takes(h: &H) -> Vec<PathBuf> {
    assert!(h.st.takes.wait(Duration::from_secs(20)));
    let mut out = Vec::new();
    let Ok(songs) = std::fs::read_dir(h.st.data.root.join("takes")) else {
        return out;
    };
    for song in songs.flatten() {
        let files = std::fs::read_dir(song.path()).unwrap().flatten();
        out.extend(
            files
                .map(|f| f.path())
                .filter(|p| p.extension().is_some_and(|x| x == "wav")),
        );
    }
    out
}

/// Part way through a take of bars 5-8.
fn recording() -> H {
    let mut h = H::new();
    h.settle();
    assert!(h.p.take_begin(16.0, 32.0), "{}", h.toast());
    h.settle();
    h.tick(4.0);
    hear(&h, 2400); // (some guitar in the ring, and then in the take)
    h.tick(0.05);
    assert!(h.p.take.as_ref().is_some_and(|s| s.recording()));
    assert!(h.now() > 18.0 && h.now() < 31.0, "{}", h.now());
    h
}

type Exit = (&'static str, fn(&mut H));

#[test]
fn every_way_out_of_a_take_keeps_it() {
    let exits: &[Exit] = &[
        ("the app closing", |h| h.p.take_keep(true)),
        ("sleep", |h| {
            h.p.take_keep(false);
            h.p.sleeping();
        }),
        ("Settings, a panel, another page", |h| h.p.hold()),
        ("a pause", |h| {
            h.key(Key::Space);
            h.tick(0.1);
        }),
        ("a seek", |h| {
            h.p.seek(50.0);
            h.tick(0.1);
        }),
        ("Ctrl R", |h| h.ctrl(Key::R)),
        ("the speed changed", |h| {
            h.act("slower");
            h.settle();
        }),
        ("another take", |h| assert!(h.p.take_begin(40.0, 44.0))),
        // (the song left, another opened, a panic caught: the player goes, whatever was or wasn't called)
        ("the player dropped", |h| h.p.take = None),
        ("the guitar's input gone", |h| {
            plug(h, None);
            h.tick(0.1);
        }),
    ];
    for (name, exit) in exits {
        let mut h = recording();
        exit(&mut h);
        let got = takes(&h);
        assert_eq!(got.len(), 1, "{name}: {got:?}");
        let bytes = std::fs::metadata(&got[0]).unwrap().len();
        assert!(bytes > 44 + 2 * 48, "{name}: {bytes} bytes");
        assert!(got[0].to_string_lossy().contains("-part-"), "{name}: {got:?}");
        // and it's told where: the notice, or the next start's
        assert_eq!(h.st.takes.kept(), got, "{name}");
    }
}

#[test]
fn a_panel_over_a_take_says_its_kept() {
    let mut h = recording();
    h.p.hold();
    assert!(h.toast().contains("kept as far as it got"), "{}", h.toast());
    assert!(h.p.take.is_none() && !h.playing());
}

#[test]
fn a_take_stopped_before_its_stretch_leaves_nothing() {
    let mut h = H::new();
    h.settle();
    assert!(h.p.take_begin(16.0, 32.0));
    h.tick(0.5);
    h.ctrl(Key::R);
    assert!(takes(&h).is_empty(), "{}", h.toast());
    assert!(!h.toast().contains("kept"), "{}", h.toast());
}

// -- the input gone (H3) ----------------------------------------------------------------------------------------

/// The first bars heard and hit, the input gone at about 12 s, 10 s of the song without it.
fn gone_mid_song() -> (H, u32) {
    let mut h = H::new();
    h.settle();
    let left = 12.0 - h.now();
    h.tick(left);
    h.played_to(12.0, (0.0, 0.0));
    h.strum(0.0, 12.0);
    h.p.scorer.streak = 17;
    h.p.tuner_text = "E2 +3\u{a2}".into();
    h.p.tuner_midi = Some(40.03);
    let missed = h.p.scorer.counts().miss;
    plug(&h, None);
    h.tick(0.05);
    assert!(
        h.p.tuner_midi.is_none() && h.p.tuner_text.is_empty(),
        "the tuner clears at once"
    );
    h.tick(10.0);
    (h, missed)
}

#[test]
fn nothing_is_judged_while_the_input_is_gone() {
    let (mut h, missed) = gone_mid_song();
    assert_eq!(h.p.scorer.counts().miss, missed);
    assert!(h.p.scorer.unheard() >= 8, "{}", h.p.scorer.unheard());
    assert_eq!(h.p.scorer.streak, 17, "the streak stands");
    // back: judged again
    plug_back(&h);
    let gap = h.p.scorer.unheard();
    h.tick(4.0);
    assert!(h.p.scorer.counts().miss > missed, "judged again");
    assert!(h.p.scorer.unheard() <= gap + 1);
}

#[test]
fn a_device_swapped_for_another_is_a_gap_too() {
    // (the status names an input all along: what tells is that no samples come)
    let mut ears = super::sign::Ears::new();
    let t0 = std::time::Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    assert_eq!(ears.frame(Some(100), 10.0, at(0)), None);
    assert_eq!(ears.frame(Some(100), 10.3, at(300)), None, "a hitch");
    assert_eq!(ears.frame(Some(100), 10.6, at(600)), Some(10.0));
    assert_eq!(ears.frame(Some(100), 11.0, at(1000)), Some(10.0));
    assert_eq!(ears.frame(Some(160), 11.1, at(1100)), None, "the other one");
    assert!(!ears.deaf);
}

#[test]
fn a_loop_pass_or_a_phrase_with_a_gap_changes_nothing() {
    let mut h = H::with_ladder(|_| {});
    h.settle();
    h.p.set_range(8.0, 16.0, super::rules::RangeFrom::Marks);
    h.settle();
    plug(&h, None);
    h.pass("down");
    assert_eq!(h.p.loop_acc, None);
    plug_back(&h);
    let levels = |h: &H| h.p.dd.as_ref().map(|d| d.engine.levels());
    let was = levels(&h);
    // (the guitar is back half way: heard after it, but the pass has a gap)
    h.strum(8.0, 16.0);
    h.p.scorer.deafen(8.0, 11.0);
    h.pass("wrong");
    h.tick(0.1);
    assert_eq!(levels(&h), was);
}

fn end(h: &mut H) {
    let d = h.p.transport.duration();
    h.tick(d - h.now() + 1.0);
    assert!(h.p.recorded);
    assert!(super::progress::flush(Duration::from_secs(5)));
    h.tick(0.1);
}

#[test]
fn a_run_with_a_gap_is_a_part_run() {
    let (mut h, _) = gone_mid_song();
    let heard = h.p.scorer.counts().judged();
    plug_back(&h);
    end(&mut h);
    let c = h.p.scorer.counts();
    assert!(c.judged() > heard && c.judged() as usize + h.p.scorer.unheard() <= h.p.scorer.groups.len());
    assert!(h.p.summary_up() && !h.p.result_scored && !h.p.new_best);
    // no best, no score; the review has the judged notes only, and says so
    assert!(!h.p.practice.path.exists());
    assert!(h.st.userdata.top(&h.p.ids, &h.p.part_name).is_empty());
    let runs = super::history::load(&h.p.reviews_path, &h.p.history_key());
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].unheard, h.p.scorer.unheard());
    assert_eq!(runs[0].notes.len(), c.judged() as usize);
    let words = h.p.review.as_ref().unwrap().write_up.clone();
    assert!(words.contains("aren't counted"), "{words}");
}

#[test]
fn the_sign_stands_while_the_input_is_gone_and_goes_by_itself() {
    let (mut h, _) = gone_mid_song();
    std::thread::sleep(Duration::from_millis(1300));
    h.tick(0.05);
    assert_eq!(h.p.sign(), Some(Sign::NoInput));
    assert!(
        !h.toast().contains("No guitar input"),
        "no toast besides: {}",
        h.toast()
    );
    plug_back(&h);
    h.tick(0.05);
    assert_eq!(h.p.sign(), None);
}

/// Only the output gone: the guitar is heard, so it's judged, and the run is a whole one.
#[test]
fn a_lost_output_alone_changes_nothing_in_the_score() {
    let mut h = H::new();
    h.settle();
    h.p.ears.staged = Some(Sign::NoSound);
    h.p.heard.plucks(super::heard::PLUCKS);
    end(&mut h);
    assert_eq!(h.p.scorer.unheard(), 0);
    assert!(h.p.practice.path.exists());
}

// -- pausing (M6, M7) ---------------------------------------------------------------------------------------------

#[test]
fn a_long_pause_is_counted_in_and_a_quick_one_isnt() {
    let mut h = H::new();
    h.settle();
    h.tick(5.0);
    h.key(Key::Space);
    h.tick(1.0);
    h.key(Key::Space);
    assert!(h.playing() && !h.counting(), "a quick pause");
    h.tick(1.0);
    h.key(Key::Space);
    let at = h.now();
    h.tick(2.5);
    h.key(Key::Space);
    assert!(h.counting() && !h.playing(), "a long one");
    h.tick(0.5);
    assert!((h.now() - at).abs() < 0.01, "the song waits");
    h.key(Key::Space);
    assert!(h.playing() && !h.counting(), "again: at once");
    // with the count-in off, at once
    h.p.toggle_countdown(&mut h.st);
    h.key(Key::Space);
    h.tick(3.0);
    h.key(Key::Space);
    assert!(h.playing() && !h.counting());
}

#[test]
fn after_sleep_the_song_says_why_its_paused_until_played() {
    let mut h = H::new();
    h.settle();
    h.p.sleeping();
    h.tick(0.1);
    assert_eq!(h.p.sign(), Some(Sign::Slept));
    h.key(Key::Space);
    h.settle();
    assert_eq!(h.p.sign(), None);
    // paused already when it slept: nothing to say
    h.key(Key::Space);
    h.tick(0.1);
    h.p.sleeping();
    h.tick(0.1);
    assert_eq!(h.p.sign(), None);
}

/// The sign's chip and each of its forms in every state has words, and a way on.
#[test]
fn every_sign_has_its_chip() {
    let mut h = H::new();
    for s in [Sign::Slept, Sign::NoInput, Sign::NoSound] {
        h.p.ears.staged = Some(s);
        let c = h.p.sign_chip().unwrap();
        assert!(c.name.len() > c.short.len() && c.short.len() >= c.tag.len() && !c.tip.is_empty());
        // (the check is the screenshot harness's: the public build has neither)
        #[cfg(feature = "shots")]
        assert!(!crate::layoutcheck::drops_the_status(&c.tag, &c.name));
    }
}

// -- what to do next (M4) -------------------------------------------------------------------------------------------

#[test]
fn a_run_with_next_to_nothing_right_is_sent_to_the_tuner() {
    for (right, tuner) in [(0, true), (2, true), (8, false)] {
        let mut h = H::new();
        h.settle();
        h.strum(0.0, 64.0);
        for (i, g) in h.p.scorer.groups.iter_mut().enumerate() {
            g.state = Some(if i < right {
                Judgement::Hit
            } else {
                Judgement::Miss
            });
        }
        let n = h.p.scorer.groups.len();
        assert!(n >= 60, "{n}");
        h.p.record_review_run();
        let to_tuner = h.p.run_advice().1 == "sum_tuner";
        assert_eq!(to_tuner, tuner, "{right} of {n}");
        let words = &h.p.review.as_ref().unwrap().write_up;
        assert_eq!(words.contains("tuning"), tuner, "{words}");
    }
}

/// Low 9: on the review page Enter follows the arrow keys, also with the mouse left lying on a row.
#[test]
fn a_resting_mouse_doesnt_take_enter_from_the_arrow_keys() {
    use eframe::egui::{self, Pos2, Rect, vec2};
    let mut h = H::new();
    h.settle();
    h.played_to(100.0, (8.0, 40.0));
    h.p.make_review();
    h.p.review.as_mut().unwrap().open = true;
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1366.0, 768.0));
    qrs_ui::text::install(&h.st.ctx);
    let mut t = 0.0;
    let mut frame = |h: &mut H, events: Vec<egui::Event>| {
        t += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(area),
            time: Some(t),
            events,
            ..Default::default()
        };
        let mut out = h.st.ctx.clone().run_ui(input, |ui| h.p.draw_review(ui, area));
        out.textures_delta.clear();
    };
    frame(&mut h, vec![]);
    assert!(h.p.review.as_ref().unwrap().list.len() > 1);
    let row =
        h.st.ctx
            .read_response(egui::Id::new(("review-row", 0usize)))
            .expect("drawn")
            .rect;
    for _ in 0..3 {
        frame(&mut h, vec![egui::Event::PointerMoved(row.center())]);
    }
    assert_eq!(h.p.review.as_ref().unwrap().key, 0);
    h.key(Key::ArrowDown);
    for _ in 0..3 {
        frame(&mut h, vec![]);
    }
    assert_eq!(h.p.review.as_ref().unwrap().key, 1);
}
