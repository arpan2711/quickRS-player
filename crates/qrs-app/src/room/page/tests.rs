//! The page driven through real egui frames (P63.5), with our own gear only: nobody in these has a capture.

use std::path::PathBuf;

use eframe::egui::{self, Event, Key as K, PointerButton, Pos2, RawInput, Rect, Vec2, pos2, vec2};
use qrs_audio::board::{Block, Kind};
use qrs_ui::units;

use super::*;
#[cfg(feature = "shots")]
use crate::layoutcheck;

mod pieces;
mod songs;
mod whole;

/// The page in its own data folder, in a window `size` pixels large.
struct Desk {
    ctx: egui::Context,
    st: AppState,
    room: RoomView,
    dir: PathBuf,
    time: f64,
    size: Vec2,
    /// What the last frame painted, and when it wants the next.
    texts: Vec<String>,
    wait: Duration,
    /// What the layout checker found in the last frame it was asked about.
    #[cfg(feature = "shots")]
    found: Vec<String>,
    #[cfg(feature = "shots")]
    check: bool,
}

const WIDE: Vec2 = vec2(1600.0, 900.0);

fn device() -> qrs_audio::Choice {
    qrs_audio::Choice::Device(qrs_audio::DevicePref {
        backend: qrs_audio::backend::Backend::Null,
        id: "null:sine".into(),
        name: "Test signal".into(),
    })
}

impl Desk {
    fn new(name: &str) -> Desk {
        Desk::sized(name, WIDE)
    }

    fn sized(name: &str, size: Vec2) -> Desk {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let dir = std::env::temp_dir().join(format!("qrs-page-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = AppState::for_test(&ctx, dir.clone(), Default::default());
        // (never the recordings of whoever runs the tests)
        st.config
            .set("recordings_dir", serde_json::json!(dir.join("recordings")));
        let room = RoomView::open(&mut st);
        let mut d = Desk {
            ctx,
            st,
            room,
            dir,
            time: 0.0,
            size,
            texts: Vec::new(),
            wait: Duration::ZERO,
            #[cfg(feature = "shots")]
            found: Vec::new(),
            #[cfg(feature = "shots")]
            check: false,
        };
        d.frames(3);
        d
    }

    /// With a real engine on the null devices: what it's sent is what would be heard.
    fn engine(name: &str) -> Desk {
        let mut d = Desk::new(name);
        d.st.audio = Some(qrs_audio::Audio::start(
            qrs_audio::AudioPrefs {
                input: device(),
                channel: Some(0),
                output: device(),
                use_rs_setup: false,
                ..Default::default()
            },
            Vec::new(),
        ));
        let until = Instant::now() + Duration::from_secs(30);
        while crate::calibrate::current_input(&d.st).is_none() {
            assert!(Instant::now() < until, "no input");
            std::thread::sleep(Duration::from_millis(10));
        }
        d.reopen();
        d
    }

    fn reopen(&mut self) {
        self.room = RoomView::open(&mut self.st);
        self.frames(3);
    }

    fn page(&mut self) -> &mut Page {
        self.room.page.as_mut().expect("the page")
    }

    fn scale(&self) -> f64 {
        (f64::from(self.size.x) / 1400.0)
            .min(f64::from(self.size.y) / 820.0)
            .clamp(0.7, 2.2)
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 60.0;
        let s = self.scale();
        units::with_scale(s, || self.draw(events, s as f32));
    }

    fn draw(&mut self, events: Vec<Event>, s: f32) {
        self.ctx.set_pixels_per_point(s);
        let area = Rect::from_min_size(Pos2::ZERO, self.size / s);
        let input = RawInput {
            screen_rect: Some(area),
            time: Some(self.time),
            events: events.clone(),
            ..Default::default()
        };
        self.ctx.begin_pass(input);
        let (room, st) = (&mut self.room, &mut self.st);
        for ev in &events {
            room.handle(st, ev);
        }
        egui::Area::new(egui::Id::new("page-test"))
            .fixed_pos(Pos2::ZERO)
            .show(&self.ctx, |ui| {
                ui.set_min_size(area.size());
                room.ui(ui, st, area);
            });
        #[cfg(feature = "shots")]
        if self.check {
            let path = self.dir.join("layout.json");
            layoutcheck::check(&self.ctx, &path);
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            self.found = (v["problems"].as_array().unwrap().iter())
                .map(|p| p.to_string())
                .collect();
        }
        let mut out = self.ctx.end_pass();
        out.textures_delta.clear();
        self.wait = (out.viewport_output.values())
            .map(|v| v.repaint_delay)
            .min()
            .unwrap_or(Duration::MAX);
        self.texts.clear();
        for c in &out.shapes {
            words(&c.shape, &mut self.texts);
        }
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(Vec::new());
        }
    }

    fn key(&mut self, key: K) {
        self.key_with(key, Default::default());
    }

    fn key_with(&mut self, key: K, modifiers: egui::Modifiers) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        self.frames(2);
    }

    fn button(&self, pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    fn press(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Event::PointerMoved(at)]);
        let (down, up) = (self.button(at, true), self.button(at, false));
        self.frame(vec![down]);
        self.frame(vec![up]);
    }

    fn click(&mut self, at: Pos2) {
        self.press(at);
        self.frames(30); // (longer than a second click is waited for)
    }

    fn double_click(&mut self, at: Pos2) {
        self.press(at);
        self.press(at);
        self.frames(30);
    }

    fn drag(&mut self, a: Pos2, b: Pos2) {
        self.frame(vec![Event::PointerMoved(a)]);
        self.frame(vec![Event::PointerMoved(a)]);
        let down = self.button(a, true);
        self.frame(vec![down]);
        for k in 1..=15 {
            self.frame(vec![Event::PointerMoved(a + (b - a) * (k as f32 / 15.0))]);
        }
        let up = self.button(b, false);
        self.frame(vec![up]);
        self.frames(3);
    }

    /// The control whose name starts so.
    fn at(&mut self, name: &str) -> Rect {
        let all = &self.page().controls;
        let found = all.iter().find(|c| c.1.starts_with(name)).map(|c| c.0);
        found.unwrap_or_else(|| {
            panic!(
                "no {name:?} among {:?}",
                all.iter().map(|c| &c.1).collect::<Vec<_>>()
            )
        })
    }

    fn has(&mut self, name: &str) -> bool {
        self.page().controls.iter().any(|c| c.1.starts_with(name))
    }

    fn push(&mut self, name: &str) {
        let at = self.at(name).center();
        self.click(at);
    }

    fn act(&mut self, a: Ask) {
        let mut p = self.room.page.take().unwrap();
        p.act(&mut self.room, &mut self.st, a);
        self.room.page = Some(p);
        self.frames(2);
    }

    fn ready(&mut self, name: &str) {
        self.act(Ask::PutOn(Box::new(
            Picked::ready(name).expect("a ready-made rig"),
        )));
    }

    fn board(&mut self) -> Board {
        self.room.rack.board_now(&self.st)
    }

    fn ids(&mut self) -> Vec<&'static str> {
        self.board().blocks.iter().map(|b| b.def().id).collect()
    }

    fn uid(&mut self, k: Kind) -> u32 {
        let b = self.board();
        b.blocks[b.first(k).unwrap()].uid
    }

    fn piece(&mut self, u: u32) -> Rect {
        let b = &self.page().stage.boxes;
        b.iter().find(|x| x.0 == u).expect("on the stage").1
    }

    fn says(&self, words: &str) -> bool {
        self.texts.iter().any(|t| t.contains(words))
    }

    fn takes(&mut self) -> Vec<crate::room::takes::Take> {
        let l = self.page().takes.list();
        l.and_then(Result::ok).map(<[_]>::to_vec).unwrap_or_default()
    }

    /// Frames go by till `f` (a thread's work).
    fn until(&mut self, what: &str, mut f: impl FnMut(&mut Desk) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !f(self) {
            assert!(Instant::now() < end, "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
            self.frame(Vec::new());
        }
    }

    fn leave(&mut self) {
        self.room.leave(&mut self.st);
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn words(s: &egui::Shape, out: &mut Vec<String>) {
    match s {
        egui::Shape::Text(t) => out.push(t.galley.job.text.clone()),
        egui::Shape::Vec(v) => v.iter().for_each(|s| words(s, out)),
        _ => {}
    }
}

/// The page as somebody can have it.
type Put = fn(&mut Desk);
const STATES: [(&str, Put); 31] = [
    ("ready", |d| d.ready("Clean")),
    ("empty", |d| d.act(Ask::PutOn(Box::new(Picked::empty())))),
    ("changed", |d| {
        d.ready("Crunch");
        d.act(Ask::Turn(0, 0.9));
        d.act(Ask::Turned);
    }),
    ("eight", |d| {
        d.act(Ask::PutOn(Box::new(Picked::empty())));
        let ids = [
            "wah",
            "opto_comp",
            "green",
            "amp_crunch",
            "cab_4x12",
            "chorus",
            "analog_delay",
            "hall",
        ];
        let b = Board::new(ids.iter().map(|i| Block::of(i).unwrap()).collect());
        d.room.rack.rig_step(&mut d.st, b, "eight");
        d.frames(2);
    }),
    ("no guitar", |d| {
        d.ready("Clean");
        d.page().staged = Some(Guitar::None);
        d.frames(2);
    }),
    ("nothing heard", |d| {
        d.ready("Clean");
        d.page().staged = Some(Guitar::Silent);
        d.frames(2);
    }),
    ("not heard", |d| {
        d.ready("Clean");
        d.page().staged = Some(Guitar::Muted);
        d.frames(2);
    }),
    ("comparing", |d| {
        d.ready("Crunch");
        d.act(Ask::Turn(0, 0.9));
        d.act(Ask::Turned);
        d.act(Ask::Compare);
    }),
    ("mine", |d| {
        saved(d, "Sunday blues", "Blues");
        d.act(Ask::Tab(Tab::Mine));
    }),
    ("a piece off", |d| {
        d.ready("Clean");
        let u = d.uid(Kind::Amp);
        d.act(Ask::Switch(u));
    }),
    ("a piece open", |d| {
        d.ready("Clean");
        let u = d.uid(Kind::Amp);
        d.act(Ask::View(View::Piece(u)));
    }),
    ("behind a piece", |d| {
        let u = pieces::opened(d, "Crunch", Kind::Amp);
        assert_eq!(d.page().view, View::Piece(u));
        d.push("Back panel");
    }),
    ("about a piece", |d| {
        pieces::opened(d, "Crunch", Kind::Amp);
        d.push("About");
    }),
    ("a piece open that's off, and its twin", pieces::twins),
    ("the gear", |d| d.act(Ask::View(View::Gear(Want::Look)))),
    ("a shelf", |d| {
        d.act(Ask::View(View::Gear(Want::Look)));
        d.push("Pedals");
    }),
    ("changing a piece", |d| {
        let u = pieces::opened(d, "Crunch", Kind::Amp);
        d.act(Ask::View(View::Gear(Want::Change(u))));
        d.key(K::ArrowRight);
        assert!(d.room.rack.hearing().is_some());
    }),
    ("a pedal to put in", |d| {
        let before = Some(d.uid(Kind::Amp));
        let kind = Some(PlaceKind::Pedal);
        d.act(Ask::View(View::Gear(Want::Add { before, kind })));
    }),
    ("nothing found", |d| {
        d.act(Ask::View(View::Gear(Want::Look)));
        d.page().gear.query = "xylophone".into();
        d.frames(2);
    }),
    ("nothing starred", |d| {
        d.act(Ask::View(View::Gear(Want::Look)));
        d.push("Starred");
    }),
    ("the last of the gear", |d| {
        d.act(Ask::View(View::Gear(Want::Look)));
        d.page().gear.show_foot();
        d.frames(2);
    }),
    ("the first of their own", |d| {
        d.act(Ask::View(View::Gear(Want::Look)));
        d.page().gear.theirs = true;
        d.frames(2);
    }),
    ("songs", |d| d.act(Ask::Tab(Tab::Songs))),
    ("from a song", |d| songs::from_a_song(d)),
    ("on trial", |d| {
        songs::from_a_song(d);
        d.ready("Lead");
    }),
    ("on trial, a piece open", |d| {
        songs::from_a_song(d);
        d.ready("Lead");
        let u = d.uid(Kind::Amp);
        d.act(Ask::View(View::Piece(u)));
    }),
    ("more", |d| {
        let r = d.at("More to do");
        d.act(Ask::Menu(Which::More, r));
    }),
    ("keys", |d| {
        let r = d.at("Every key");
        d.act(Ask::Menu(Which::Keys, r));
    }),
    ("naming", |d| {
        d.ready("Crunch");
        d.act(Ask::SaveAs);
    }),
    ("takes", |d| {
        some_takes(d);
        d.act(Ask::View(View::Takes));
        let first = d.takes()[0].clone();
        let ctx = d.st.ctx.clone();
        let shelf = &mut d.page().shelf;
        shelf.show(&ctx, &first);
        shelf.part = Some(0.5..1.6);
        d.frames(2);
    }),
    ("no takes", |d| d.act(Ask::View(View::Takes))),
];

/// A take of a riff with its dry guitar, and one from before there were any.
fn some_takes(d: &mut Desk) {
    use crate::room::takes::tests::wav;
    let dir = d.dir.join("recordings");
    std::fs::create_dir_all(&dir).unwrap();
    let riff = qrs_audio::riff::test_phrase(48000);
    let crunch = dir.join("quickRS 2026-10-29 14-03-22 Crunch.wav");
    wav(&crunch, &riff);
    wav(&qrs_audio::recorder::dry_beside(&crunch), &riff);
    wav(&dir.join("quickRS 2026-10-28 09-00-00 Lead.wav"), &riff);
    d.page().takes.refresh();
    d.until("two takes", |d| d.takes().len() == 2);
}

/// A rig of yours on the page: `of`, with its gain turned up, saved as `name`.
fn saved(d: &mut Desk, name: &str, of: &str) {
    d.ready(of);
    d.act(Ask::Turn(0, 0.8));
    d.act(Ask::Turned);
    d.act(Ask::Save);
    assert!(d.page().naming.is_some(), "its name is asked for");
    // (what's there is selected: typing takes its place)
    d.frame(vec![Event::Text(name.into())]);
    d.key(K::Enter);
    assert!(d.page().naming.is_none());
}

/// What's on the stage is what the engine plays, whatever the page is doing.
#[test]
fn the_stage_draws_the_board_the_engine_was_sent() {
    for (i, (what, put)) in STATES.iter().enumerate() {
        let mut d = Desk::engine(&format!("sent-{i}"));
        put(&mut d);
        d.frames(3);
        let e = d.st.audio.as_ref().unwrap().engine.clone();
        e.flush_tone();
        let ToneSpec::Board { board } = e.tone() else {
            panic!("{what}: {:?}", e.tone());
        };
        let p = d.page();
        let ids = |b: &Board| {
            b.blocks
                .iter()
                .map(|x| (x.uid, x.model, x.on))
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&p.heard), ids(&board), "{what}: another rig is played");
        assert!(rigs::same_sound(&p.heard, &board), "{what}: at other settings");
        // (each place's piece is on the stage, and every piece has a place)
        let places: usize = p.places.iter().map(|x| 1 + x.kept.len() + x.gone.len()).sum();
        assert_eq!(places, board.blocks.len(), "{what}");
        assert_eq!(p.drawn.blocks.len(), p.places.len(), "{what}");
        if p.view == View::Rig {
            assert_eq!(p.stage.boxes.len(), p.drawn.blocks.len(), "{what}");
        }
    }
}

#[test]
fn a_click_on_a_rig_puts_it_on_seen_and_heard() {
    let mut d = Desk::engine("click");
    d.push("Lead");
    assert_eq!(d.page().bench.name, "Lead");
    let lead = Picked::ready("Lead").unwrap().board;
    let ids: Vec<_> = lead.blocks.iter().map(|b| b.def().id).collect();
    assert_eq!(d.ids(), ids);
    let e = d.st.audio.as_ref().unwrap().engine.clone();
    e.flush_tone();
    let ToneSpec::Board { board } = e.tone() else {
        panic!()
    };
    assert_eq!(board.blocks.iter().map(|b| b.def().id).collect::<Vec<_>>(), ids);
    // and a rig from Songs' neighbour tab: yours
    saved(&mut d, "Mine alone", "Clean");
    d.ready("Lead");
    d.push("Mine");
    d.push("Mine alone");
    assert_eq!(d.page().bench.from, From::Mine("Mine alone".into()));
}

#[test]
fn next_and_previous_walk_the_list_on_screen() {
    let mut d = Desk::new("walk");
    d.ready("Clean");
    d.act(Ask::Tab(Tab::Ready));
    let heads: Vec<String> = d.page().list.rows.iter().map(|r| r.head.clone()).collect();
    let at = heads.iter().position(|h| h == "Clean").unwrap();
    d.key(K::ArrowDown);
    assert_eq!(d.page().bench.name, heads[at + 1]);
    d.key(K::PageDown);
    assert_eq!(d.page().bench.name, heads[at + 2]);
    d.key(K::ArrowUp);
    d.key(K::ArrowUp);
    d.key(K::ArrowUp);
    assert_eq!(d.page().bench.name, heads[(at + heads.len() - 1) % heads.len()]);
}

#[test]
fn compare_works_for_every_origin_and_shows_what_it_plays() {
    let origins: [(&str, Put); 3] = [
        ("ready", |d| d.ready("Crunch")),
        ("mine", |d| saved(d, "Loud one", "Crunch")),
        ("new", |d| {
            d.act(Ask::PutOn(Box::new(Picked::empty())));
            let b = Board::new(vec![
                Block::of("amp_crunch").unwrap(),
                Block::of("cab_4x12").unwrap(),
            ]);
            d.room.rack.rig_step(&mut d.st, b, "Added");
            d.frames(2);
        }),
    ];
    for (what, put) in origins {
        let mut d = Desk::new(&format!("compare-{what}"));
        put(&mut d);
        let gain = |b: &Board| b.first(Kind::Amp).map(|i| b.blocks[i].v[0]);
        let was = gain(&d.page().bench.base.clone());
        d.act(Ask::Turn(0, 0.15));
        d.act(Ask::Turned);
        let mine = d.board();
        d.push("Compare");
        assert_eq!(gain(&d.page().heard.clone()), was, "{what}: how it was put on");
        assert_eq!(d.board(), mine, "{what}: yours is as it was");
        d.push("Compare");
        assert_eq!(gain(&d.page().heard.clone()), gain(&mine), "{what}: yours again");
        // (an edit while the other side is on is an edit of yours)
        d.push("Compare");
        d.act(Ask::Turn(0, 0.5));
        assert!(!d.page().comparing(), "{what}");
    }
}

#[test]
fn an_empty_place_says_what_goes_there() {
    for size in [WIDE, vec2(1280.0, 720.0), vec2(980.0, 574.0)] {
        let mut d = Desk::sized(&format!("places-{}", size.x), size);
        d.push("New rig");
        for w in [
            "+ Pedals",
            "+ Amp",
            "+ Cab",
            "+ Effects",
            "start here",
            "the speaker",
        ] {
            assert!(d.says(w), "{w} at {size:?}: {:?}", d.texts);
        }
        // the amp's place, an amp from it, and its speaker comes too: it's a rig
        d.push("+ Amp");
        assert!(matches!(
            d.page().view,
            View::Gear(Want::Add {
                kind: Some(PlaceKind::Amp),
                ..
            })
        ));
        d.key(K::Enter);
        assert_eq!(d.page().view, View::Rig, "back at the rig");
        let kinds: Vec<Kind> = d.board().blocks.iter().map(|b| b.def().family()).collect();
        assert_eq!(kinds, [Kind::Amp, Kind::Cab]);
        // one step, and nothing's left of it when it's undone
        d.key_with(K::Z, egui::Modifiers::COMMAND);
        assert!(d.board().blocks.is_empty());
    }
}

#[test]
fn a_rig_is_begun_from_a_ready_made_one() {
    let mut d = Desk::new("begin");
    d.push("New rig");
    d.push("Begin from Blues");
    assert_eq!(d.page().bench.name, "Blues");
    assert!(!d.board().blocks.is_empty());
}

#[test]
fn a_piece_is_dragged_moved_and_double_clicked_off() {
    let mut d = Desk::new("hands");
    d.ready("Clean");
    let o: Vec<u32> = d.board().blocks.iter().map(|b| b.uid).collect();
    let (a, b) = (d.piece(o[0]), d.piece(o[1]));
    d.drag(a.center(), pos2(b.max.x + 6.0, a.center().y));
    let now: Vec<u32> = d.board().blocks.iter().map(|b| b.uid).collect();
    assert_eq!(now, [&[o[1], o[0]], &o[2..]].concat(), "after the amp");
    let end = *now.last().unwrap();
    let (a, b) = (d.piece(end), d.piece(now[0]));
    d.drag(a.center(), pos2(b.min.x - 6.0, a.center().y));
    assert_eq!(d.board().blocks[0].uid, end, "to the front");
    // off, and it isn't opened by the first of the two clicks
    let at = d.piece(o[1]).center();
    d.double_click(at);
    let on = |d: &mut Desk| {
        let b = d.board();
        b.blocks[b.index_of(o[1]).unwrap()].on
    };
    assert!(!on(&mut d));
    assert_eq!(d.page().view, View::Rig);
    let at = d.piece(o[1]).center();
    d.double_click(at);
    assert!(on(&mut d));
    // and one click opens it
    let at = d.piece(o[1]).center();
    d.click(at);
    assert_eq!(d.page().view, View::Piece(o[1]));
}

#[test]
fn an_easy_knob_is_dragged_and_put_back() {
    let mut d = Desk::new("easy");
    d.ready("Crunch");
    let was = d.board();
    let at = d.at("Gain").center();
    d.drag(at, at - vec2(0.0, 40.0));
    assert!(!rigs::same_sound(&d.board(), &was));
    assert!(d.has("Save this rig") && d.has("Put back"));
    let at = d.at("Gain").center();
    d.double_click(at);
    assert!(
        rigs::same_sound(&d.board(), &was),
        "double-click: as the rig had it"
    );
    assert!(!d.has("Save this rig"), "nothing to save");
}

#[test]
fn make_it_dirtier_is_one_step_and_says_what_moved() {
    let mut d = Desk::new("make");
    d.ready("Clean");
    let was = d.board();
    d.push("Make it: Dirtier");
    assert!(!rigs::same_sound(&d.board(), &was));
    assert!(d.page().said().is_some());
    d.key_with(K::Z, egui::Modifiers::COMMAND);
    assert!(rigs::same_sound(&d.board(), &was));
}

#[test]
fn put_back_keeps_yours_under_earlier_and_can_be_undone() {
    let mut d = Desk::new("back");
    d.ready("Crunch");
    let was = d.board();
    d.act(Ask::Turn(0, 0.9));
    d.act(Ask::Turned);
    let mine = d.board();
    d.push("Put back");
    assert!(rigs::same_sound(&d.board(), &was));
    d.act(Ask::Tab(Tab::Mine));
    let there = |r: &list::Row| matches!(r.pick, list::Pick::Earlier(_)) && rigs::same_sound(&r.board, &mine);
    assert!(d.page().list.rows.iter().any(there), "{:?}", d.page().list.rows);
    d.key_with(K::Z, egui::Modifiers::COMMAND);
    assert!(rigs::same_sound(&d.board(), &mine));
}

/// What Mine lists, and under "Earlier".
fn mine_lists(d: &mut Desk) -> (Vec<String>, Vec<String>) {
    d.act(Ask::Tab(Tab::Mine));
    d.frames(2);
    let rows = &d.page().list.rows;
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for r in rows {
        match r.pick {
            list::Pick::Head => {}
            list::Pick::Earlier(_) => b.push(r.head.clone()),
            _ => a.push(r.head.clone()),
        }
    }
    (a, b)
}

/// It's gone from Mine and from the page, it's under "Earlier" as it sounded, and a click there has it back.
#[test]
fn a_deleted_rig_is_off_the_page_and_under_earlier() {
    let mut d = Desk::new("deleted");
    saved(&mut d, "First", "Crunch");
    saved(&mut d, "Second", "Clean");
    d.act(Ask::Turn(0, 0.2));
    d.act(Ask::Turned);
    let sounded = d.board();
    d.act(Ask::Delete("Second".into()));
    assert!(d.says("Deleted"));
    assert_eq!(d.page().bench.name, "First", "the next of yours is on");
    assert!(!d.has("Save this rig"));
    let (mine, earlier) = mine_lists(&mut d);
    assert_eq!(mine, ["First"]);
    assert_eq!(earlier.len(), 1, "{earlier:?}");
    assert!(earlier[0].starts_with("Second"));
    let row = d
        .page()
        .list
        .rows
        .iter()
        .find(|r| matches!(r.pick, list::Pick::Earlier(_)));
    let back = row.and_then(list::Row::picked).unwrap();
    d.act(Ask::PutOn(Box::new(back)));
    assert!(rigs::same_sound(&d.board(), &sounded), "as it was heard");
    // the last of yours: a ready-made one goes on
    d.act(Ask::Delete("First".into()));
    d.act(Ask::PutOn(Box::new(Picked::ready("Crunch").unwrap())));
    saved(&mut d, "Only", "Crunch");
    let all = mine_lists(&mut d).0;
    for n in all {
        d.act(Ask::Delete(n));
    }
    assert!(!d.board().blocks.is_empty());
}

/// One that was never saved goes too, as it is now and not as it was when the room was last left.
#[test]
fn an_unsaved_rig_is_deleted_as_it_is_now() {
    let mut d = Desk::new("deleted-draft");
    d.ready("Crunch");
    d.act(Ask::Turn(0, 0.9));
    d.act(Ask::Turned);
    d.leave();
    d.reopen();
    d.act(Ask::Turn(1, 0.9));
    d.act(Ask::Turned);
    let sounded = d.board();
    let name = d.page().bench.draft.clone().expect("it waits in Mine");
    d.act(Ask::Delete(name));
    let (mine, earlier) = mine_lists(&mut d);
    assert!(mine.is_empty(), "{mine:?}");
    assert_eq!(earlier.len(), 1);
    assert!(!earlier[0].contains("not saved"), "{earlier:?}");
    let e = earlier::kept(&d.st.userdata, now_secs());
    assert!(rigs::same_but_level(&e[0].rig.board, &sounded));
}

/// Put back says yours is under "Earlier": it is, at once, and nothing in Mine is "changed" still.
#[test]
fn put_back_leaves_no_changed_rig_in_mine() {
    let mut d = Desk::new("put-back-list");
    saved(&mut d, "Mine", "Crunch");
    d.act(Ask::Turn(0, 0.2));
    d.act(Ask::Turned);
    d.leave();
    d.reopen();
    // (one card is the one that's on, not the changed one and the saved one both)
    mine_lists(&mut d);
    let p = d.room.page.as_ref().unwrap();
    assert_eq!(p.list.rows.iter().filter(|r| r.on(p)).count(), 1);
    d.act(Ask::PutBack);
    let (mine, earlier) = mine_lists(&mut d);
    assert_eq!((mine.len(), earlier.len()), (1, 1), "{mine:?} {earlier:?}");
    assert!(!d.says("changed, not saved"));
}

#[test]
fn a_changed_rig_left_for_another_waits_in_mine_with_its_steps() {
    let mut d = Desk::new("draft");
    d.ready("Crunch");
    d.act(Ask::Turn(0, 0.9));
    d.act(Ask::Turned);
    let mine = d.board();
    d.ready("Clean");
    assert!(!d.room.rack.can_undo(), "Clean has steps of another's");
    d.act(Ask::Tab(Tab::Mine));
    let row = |r: &&list::Row| matches!(&r.pick, list::Pick::Mine(r) if r.draft.is_some());
    let back = d
        .page()
        .list
        .rows
        .iter()
        .find(row)
        .expect("it waits")
        .picked()
        .unwrap();
    d.act(Ask::PutOn(Box::new(back)));
    assert!(rigs::same_sound(&d.board(), &mine));
    assert!(d.room.rack.can_undo(), "its steps came back with it");
}

#[test]
fn a_saved_rig_is_in_mine_and_there_after_a_restart() {
    let mut d = Desk::new("save");
    saved(&mut d, "Sunday blues", "Blues");
    assert_eq!(d.page().bench.from, From::Mine("Sunday blues".into()));
    assert!(!d.has("Save this rig"));
    let was = d.board();
    d.leave();
    d.reopen();
    assert_eq!(d.page().bench.name, "Sunday blues");
    assert!(rigs::same_sound(&d.board(), &was));
    assert_eq!(d.page().list.tab, Tab::Mine);
}

/// Esc ends the newest thing, one press each, and then the room.
#[test]
fn esc_leaves_the_room_from_every_state() {
    let more: [(&str, Put); 4] = [
        ("finding", |d| d.act(Ask::Find)),
        ("finding, with a word", |d| {
            d.act(Ask::Find);
            d.frame(vec![Event::Text("blu".into())]);
        }),
        ("a pick for a place", |d| {
            d.act(Ask::View(View::Gear(Want::Add {
                before: None,
                kind: None,
            })))
        }),
        ("the keyboard on a key", |d| d.key(K::Tab)),
    ];
    for (i, (what, put)) in STATES.iter().chain(&more).enumerate() {
        let mut d = Desk::new(&format!("esc-{i}"));
        put(&mut d);
        d.frames(2);
        let mut n = 0;
        while !d.room.closed && n < 6 {
            d.key(K::Escape);
            n += 1;
        }
        assert!(d.room.closed, "{what}: still in the room after {n} Esc");
        // (one for each thing that's open: a search or a try in the gear, the gear, the piece, the room)
        let most = match *what {
            "changing a piece" => 3,
            "nothing found" | "the first of their own" => 3,
            _ => 2,
        };
        assert!(n <= most, "{what}: {n} Esc");
        d.leave();
    }
}

/// Every control has words for a screen reader, and two with the same words are the same thing.
#[test]
fn every_control_in_the_room_has_a_name() {
    for (i, (what, put)) in STATES.iter().enumerate() {
        let mut d = Desk::new(&format!("names-{i}"));
        put(&mut d);
        d.frames(2);
        for (r, n) in &d.page().controls {
            assert!(n.chars().any(char::is_alphanumeric), "{what}: {n:?} at {r:?}");
        }
        assert!(
            d.page().controls.len() >= 12,
            "{what}: {}",
            d.page().controls.len()
        );
    }
}

/// Somebody with no captures never meets the word: only our own gear is there, and it's enough.
#[test]
fn the_room_with_no_captures_never_says_capture() {
    crate::captures::OF_TEST.set(Some(Default::default()));
    for (i, (what, put)) in STATES.iter().enumerate() {
        let mut d = Desk::new(&format!("none-{i}"));
        put(&mut d);
        d.frames(2);
        let mut all = d.texts.clone();
        all.extend(d.page().controls.iter().map(|c| c.1.clone()));
        for t in &all {
            let l = t.to_lowercase();
            // (only the row about more gear says what their files are called, for whoever knows them)
            let files = t.starts_with("NAM files and cab IRs") && l.contains("tone3000");
            assert!(
                !l.contains("capture") && (files || !t.contains("NAM")),
                "{what}: {t:?}"
            );
        }
    }
}

/// Every hint over the stage is of something our own gear does, and goes once it's been done.
#[test]
fn every_hint_works_with_our_gear_alone() {
    let mut d = Desk::new("hints");
    d.ready("Clean");
    assert!(d.says("Click a piece for its knobs"), "{:?}", d.texts);
    let u = d.uid(Kind::Amp);
    let at = d.piece(u).center();
    d.double_click(at);
    assert!(!d.says("ouble-click to turn it off"));
    let at = d.piece(u).center();
    d.click(at);
    d.key(K::Escape);
    d.page().said = None;
    d.frames(2);
    assert!(
        !d.says("Click a piece") && d.says("rag to move it"),
        "{:?}",
        d.texts
    );
    d.reopen();
    assert!(
        !d.says("Click a piece") && d.says("rag to move it"),
        "it's remembered"
    );
}

/// A take from its row to its end: heard, gone to, a part looped through another rig, named, and deleted when asked twice.
#[test]
fn takes_are_heard_looped_named_and_deleted_on_their_page() {
    let mut d = Desk::engine("takes");
    d.st.audio.as_ref().unwrap().engine.set_monitor(true);
    some_takes(&mut d);
    d.push("Your takes");
    assert_eq!(d.page().view, View::Takes);
    d.push("Hear Crunch");
    d.until("it plays", |d| {
        d.page().takes.playing().is_some_and(|p| !p.loading)
    });
    // a click in its picture goes there, and Space stops it
    let r = d.at("0:0");
    d.click(pos2(r.min.x + 0.5 * r.width(), r.center().y));
    d.until("it plays on from there", |d| {
        d.page().takes.playing().is_some_and(|p| !p.loading && p.at > 0.8)
    });
    d.key(K::Space);
    assert!(d.page().takes.playing().is_none());
    // a drag marks a part; that part goes round, through whichever rig is put on
    let r = d.at("0:0");
    d.drag(
        pos2(r.min.x + 0.1 * r.width(), r.center().y),
        pos2(r.min.x + 0.9 * r.width(), r.center().y),
    );
    let part = d.page().shelf.part.clone().expect("a part");
    assert!(part.end - part.start > 1.0, "{part:?}");
    d.push("Loop this part: Crunch");
    d.until("it loops", |d| {
        matches!(d.page().looper.state(), riff::State::On | riff::State::Aside)
    });
    d.key(K::ArrowDown);
    assert_ne!(
        d.page().looper.state(),
        riff::State::Off,
        "another rig, the same loop"
    );
    d.act(Ask::View(View::Takes));
    d.act(Ask::Loop);
    assert_eq!(d.page().looper.state(), riff::State::Off);
    // one with no dry guitar can't be looped
    d.push("Loop this take: Lead");
    assert_eq!(d.page().looper.state(), riff::State::Off);
    // named
    d.push("Name, find or delete Crunch");
    d.push("Name it");
    d.frame(vec![Event::Text("First go".into())]);
    d.key(K::Enter);
    assert!(d.has("Hear First go"));
    assert!(d.page().shelf.part.is_some(), "still open, and marked");
    // deleted, once that's been said twice
    d.push("Name, find or delete First go");
    d.push("Delete it");
    assert!(d.says("can't be brought back"));
    d.key(K::Escape);
    assert_eq!(d.takes().len(), 2);
    d.key(K::Delete);
    d.push("Delete the take");
    d.until("it's gone", |d| d.takes().len() == 1);
    assert_eq!(
        std::fs::read_dir(d.dir.join("recordings")).unwrap().count(),
        1,
        "its dry guitar too"
    );
    assert_eq!(
        d.board().blocks.len(),
        Picked::ready(&d.page().bench.name.clone())
            .unwrap()
            .board
            .blocks
            .len()
    );
}

/// The last thing played goes round, back and forth between the rig as it was and as it is, till Esc.
#[test]
fn a_riff_is_looped_and_compared_back_and_forth() {
    let mut d = Desk::engine("riff");
    d.st.audio.as_ref().unwrap().engine.set_monitor(true);
    d.ready("Crunch");
    d.frames(120);
    std::thread::sleep(Duration::from_millis(2500)); // (the made-up guitar plays a note a second)
    d.key(K::L);
    d.until("it loops", |d| {
        matches!(d.page().looper.state(), riff::State::On | riff::State::Aside)
    });
    assert!(!d.says("Click a piece"), "what the loop does is said instead");
    d.act(Ask::Turn(0, 0.2));
    d.act(Ask::Turned);
    assert_ne!(
        d.page().looper.state(),
        riff::State::Off,
        "it goes on while the rig is changed"
    );
    d.push("More to do");
    d.push("Back and forth");
    d.until("the other side", |d| d.page().comparing());
    let base = d.page().bench.base.clone();
    assert_eq!(
        d.page().heard.blocks[1].v,
        base.blocks[1].v,
        "the stage draws the side that's heard"
    );
    // (it stays there: the made-up guitar never stops playing, so the loop stands aside. `room::compare` times it.)
    d.key(K::Escape);
    assert!(!d.page().cmp.on());
    d.key(K::Escape);
    assert_eq!(d.page().looper.state(), riff::State::Off);
    assert!(!d.room.closed);
    d.key(K::Escape);
    assert!(d.room.closed);
}

#[test]
fn a_silent_room_asks_for_no_fast_frames() {
    let mut d = Desk::new("silent");
    d.ready("Clean");
    d.frames(60 * 45); // (the lamps have gone down as they do in a quiet room, and are still)
    assert!(d.wait >= Duration::from_millis(200), "{:?}", d.wait);
}

#[test]
fn the_signal_line_off_never_asks_for_frames() {
    let mut d = Desk::new("still");
    d.ready("Clean");
    d.act(Ask::Setting("room_still_line", true));
    d.act(Ask::Setting(crate::motion::KEY, true));
    d.frames(60 * 12);
    assert!(d.page().signal.off && d.page().light.calm);
    assert_eq!(d.page().signal.pace(), crate::room::light::Pace::Still);
}

#[test]
fn a_rig_whose_capture_is_gone_still_plays() {
    crate::room::bench::tests::NO_CAPTURES.set(true);
    let mut d = Desk::new("gone");
    let mut b = Picked::ready("Crunch").unwrap().board;
    let i = b.first(Kind::Amp).unwrap();
    let mut x = Block::of("amp_nam").expect("a capture's amp");
    x.asset = 9_999;
    b.blocks[i] = x;
    let r = rigs::Rig {
        name: "Old friend".into(),
        board: b.clone(),
        ..Default::default()
    };
    d.act(Ask::PutOn(Box::new(Picked::mine(&r))));
    let on = d.board();
    let amp = on
        .blocks
        .iter()
        .find(|x| x.on && x.def().kind == Kind::Amp)
        .expect("an amp that's on");
    assert!(!amp.def().file, "an amp of ours plays for it: {}", amp.def().id);
    assert!(
        d.page()
            .said()
            .is_some_and(|s| s.contains("isn't on this PC: playing our "))
    );
    crate::room::bench::tests::NO_CAPTURES.set(false);
}

#[test]
fn a_capture_deleted_while_it_plays_gives_way_at_once() {
    let mut d = Desk::new("deleted");
    d.ready("Crunch");
    let was = d.board();
    let i = was.first(Kind::Amp).unwrap();
    let mut x = Block::of("amp_nam").expect("a capture's amp");
    x.asset = 9_999;
    x.on = true;
    let mut b = was.clone();
    b.blocks[i] = x;
    d.room.rack.board_edit(&mut d.st, |to| *to = b);
    d.room.rack.board_commit(&mut d.st);
    d.frames(2);
    let steps = d.room.rack.hist_len();
    d.act(Ask::View(View::Gear(Want::Change(x.uid))));
    crate::room::bench::tests::NO_CAPTURES.set(true);
    d.frames(3);
    let on = d.board();
    let amps: Vec<_> = (on.blocks.iter())
        .filter(|x| x.on && x.def().kind == Kind::Amp)
        .collect();
    assert_eq!(amps.len(), 1);
    assert!(!amps[0].def().file, "ours plays for it: {}", amps[0].def().id);
    assert_eq!(d.page().view, View::Gear(Want::Change(amps[0].uid)));
    let said = d.page().said().unwrap_or_default().to_string();
    assert!(said.contains("playing our "), "{said}");
    // (it's no step of theirs: Undo takes back what they did, and nothing is dry on the way)
    assert_eq!(d.room.rack.hist_len(), steps);
    d.act(Ask::Undo);
    d.frames(2);
    assert!(rigs::same_sound(&d.board(), &was));
    d.act(Ask::Redo);
    d.frames(2);
    assert!(!crate::room::bench::dry(&d.board()));
    crate::room::bench::tests::NO_CAPTURES.set(false);
}

#[test]
fn the_room_never_switches_a_microphone_on() {
    let mut d = Desk::engine("mic");
    let e = d.st.audio.as_ref().unwrap().engine.clone();
    let id = crate::calibrate::current_input(&d.st).unwrap().0;
    d.st.config
        .set("input_cal", serde_json::json!({id: {"kind": "mic"}}));
    assert!(d.st.mic_input());
    e.set_monitor(false);
    d.leave();
    assert!(!e.monitor(), "leaving switched the mic on");
    d.reopen();
    assert!(!e.monitor(), "opening switched the mic on");
    d.ready("Lead");
    d.act(Ask::Compare);
    assert!(!e.monitor());
}

#[test]
fn settings_over_the_room_keeps_the_rig_playing() {
    let mut d = Desk::engine("settings");
    d.ready("Lead");
    let was = d.board();
    let e = d.st.audio.as_ref().unwrap().engine.clone();
    e.flush_tone();
    e.set_tone(ToneSpec::AsIs);
    d.room.settings_closed(&mut d.st);
    d.frames(2);
    e.flush_tone();
    let ToneSpec::Board { board } = e.tone() else {
        panic!("{:?}", e.tone())
    };
    assert!(rigs::same_sound(&board, &was));
    d.leave();
    assert_eq!(
        crate::tones::name_of(&e.tone()),
        crate::tones::name_of(&crate::tones::current(&d.st.config))
    );
}

/// Nothing lies over anything, runs out of its box or off the window, in every state at the sizes the room works at.
#[cfg(feature = "shots")]
#[test]
fn the_room_fits_at_every_size() {
    layoutcheck::turn_on();
    crate::captures::OF_TEST.set(Some(Default::default()));
    let mut bad = Vec::new();
    for size in [
        vec2(980.0, 574.0),
        vec2(1280.0, 720.0),
        vec2(1366.0, 768.0),
        WIDE,
        vec2(2560.0, 1440.0),
    ] {
        for (i, (what, put)) in STATES.iter().enumerate() {
            let mut d = Desk::sized(&format!("fits-{}-{i}", size.x), size);
            put(&mut d);
            d.check = true;
            d.frames(2);
            // (which art is drawn on purpose out of shape, and the words in it, is told to every context in the process:
            // tests beside each other mix those up. The pictures of the real window check them.)
            // (and a piece's own lettering, a few points tall, is its maker's)
            let art = |f: &&String| {
                let p: serde_json::Value = serde_json::from_str(f).unwrap();
                let low = |k: &str| {
                    p[k][3]
                        .as_f64()
                        .zip(p[k][1].as_f64())
                        .is_some_and(|(b, a)| b - a <= 8.0 * d.scale().max(1.0))
                };
                matches!(p["kind"].as_str(), Some("stretched" | "small"))
                    || p["kind"] == "overlap" && low("rect") && low("other_rect")
                    || (p["kind"] == "tight" || p["kind"] == "short") && low("rect")
            };
            bad.extend(
                d.found
                    .iter()
                    .filter(|f| !art(f))
                    .map(|f| format!("{}x{} {what}: {f}", size.x, size.y)),
            );
            // no two controls on each other, but the small ones that are meant to be
            let s = d.scale() as f32;
            let win = Rect::from_min_size(Pos2::ZERO, d.size / s).expand(0.5);
            let f = d.page().frame.unwrap();
            for r in [f.top, f.list, f.main, f.foot] {
                assert!(win.contains_rect(r), "{what} at {size:?}: {r:?}");
            }
            if d.page().menu.is_some() || d.page().naming.is_some() {
                continue;
            }
            let all = d.page().controls.clone();
            for (j, (r, n)) in all.iter().enumerate() {
                if !win.contains_rect(*r) {
                    bad.push(format!("{}x{} {what}: {n:?} is off the window", size.x, size.y));
                }
                for (q, m) in &all[j + 1..] {
                    let o = r.intersect(*q);
                    let over = [
                        "star",
                        "Clear what",
                        "Put a piece in",
                        "Take the mark away",
                        "Hear ",
                    ];
                    let star = |s: &str| over.iter().any(|w| s.contains(w));
                    if o.width() > 1.5 && o.height() > 1.5 && !star(n) && !star(m) {
                        bad.push(format!(
                            "{}x{} {what}: {n:?} and {m:?} lie over each other",
                            size.x, size.y
                        ));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn a_slow_double_click_turns_a_piece_off_and_doesnt_open_it() {
    let mut d = Desk::new("slow-hands");
    d.ready("Clean");
    let u = d.uid(Kind::Cab);
    let at = d.piece(u).center();
    // (just under a third of a second between the two, as slow as a double click gets)
    d.press(at);
    d.frames(14);
    assert_eq!(d.page().view, View::Rig, "opened between the clicks");
    d.press(at);
    d.frames(30);
    let b = d.board();
    assert!(!b.blocks[b.index_of(u).unwrap()].on);
    assert_eq!(d.page().view, View::Rig);
}

#[test]
fn a_rig_is_renamed_and_everything_of_it_goes_along() {
    let mut d = Desk::new("rename");
    saved(&mut d, "Other", "Clean");
    saved(&mut d, "Porch", "Crunch");
    crate::soundlinks::link(&mut d.st.userdata, "song", "lead", "tone", "Porch");
    // (an unsaved change of it, put away and taken up again)
    d.act(Ask::Turn(0, 0.2));
    d.act(Ask::Turned);
    d.leave();
    d.reopen();
    let heard = d.board();
    let rename = |d: &mut Desk, to: &str| {
        d.push("More");
        d.push("Rename");
        d.frame(vec![Event::Text(to.into())]);
        d.key(K::Enter);
    };
    rename(&mut d, "other");
    assert!(d.page().naming.is_some(), "another rig has that name");
    d.key(K::Escape);
    rename(&mut d, "Kitchen");
    assert!(d.page().naming.is_none());
    let link = crate::soundlinks::linked(&d.st.userdata, "song", "lead", "tone");
    assert_eq!(link.as_deref(), Some("Kitchen"));
    assert_eq!(d.page().bench.from, From::Mine("Kitchen".into()));
    assert_eq!(d.board(), heard);
    let mut saved = rigs::saved(&d.st.userdata);
    saved.retain(|r| r.draft.is_none());
    let saved: Vec<String> = saved.into_iter().map(|r| r.name).collect();
    assert_eq!(saved, ["Other", "Kitchen"]);
    // (its change is still its change: saving goes over it, and it's still so when the room is opened again)
    d.leave();
    d.reopen();
    assert_eq!(d.page().bench.name, "Kitchen");
    d.act(Ask::Save);
    let all = rigs::saved(&d.st.userdata);
    assert_eq!(all.len(), 2);
    assert!(rigs::same_sound(&rigs::scene_of(&all[1], 0), &heard));
}

#[test]
fn a_question_mark_shows_the_keys_and_puts_them_away() {
    let mut d = Desk::new("question");
    d.key(K::Questionmark);
    assert!(d.says("Hear the rig without the piece"));
    d.key(K::Questionmark);
    assert!(!d.says("Hear the rig without the piece"));
    d.key_with(K::Slash, egui::Modifiers::SHIFT);
    assert!(d.says("Hear the rig without the piece"));
}

#[test]
fn a_rig_brought_back_from_earlier_can_be_saved() {
    let mut d = Desk::new("back-and-save");
    saved(&mut d, "Porch", "Crunch");
    let heard = d.board();
    d.act(Ask::Delete("Porch".into()));
    let (_, earlier) = mine_lists(&mut d);
    let row = earlier.first().expect("under Earlier").clone();
    d.push(&row);
    assert!(rigs::same_sound(&d.board(), &heard));
    assert!(d.has("Save this rig"));
}

#[test]
fn undo_names_the_piece_that_was_moved() {
    let mut d = Desk::new("moved");
    d.ready("Clean");
    let ids: Vec<u32> = d.board().blocks.iter().map(|b| b.uid).collect();
    let names: Vec<_> = d.board().blocks.iter().map(|b| b.def().name).collect();
    assert!(ids.len() > 3);
    // the last to the front: it isn't the first that's out of its place both ways
    let (a, b) = (d.piece(*ids.last().unwrap()), d.piece(ids[0]));
    d.drag(a.center(), pos2(b.min.x - 6.0, a.center().y));
    let last = names.last().unwrap();
    assert_eq!(d.room.rack.undo_label(), Some(format!("Moved {last}")));
    // and the first to the end
    d.key_with(K::Z, egui::Modifiers::COMMAND);
    let (a, b) = (d.piece(ids[0]), d.piece(*ids.last().unwrap()));
    d.drag(a.center(), pos2(b.max.x + 6.0, a.center().y));
    assert_eq!(d.room.rack.undo_label(), Some(format!("Moved {}", names[0])));
}

/// A crash in the middle of drawing the page: what's saved then is the page's rig, by its own name.
#[test]
fn after_a_crash_the_rig_has_its_own_name_and_its_changes() {
    let mut d = Desk::new("crash");
    saved(&mut d, "First", "Clean");
    saved(&mut d, "Second", "Crunch");
    d.act(Ask::Turn(0, 0.2));
    d.act(Ask::Turned);
    let heard = d.board();
    let crash = std::panic::AssertUnwindSafe(|| {
        d.room
            .on_page(|_, _| -> () { std::panic::resume_unwind(Box::new("crash")) });
    });
    assert!(std::panic::catch_unwind(crash).is_err());
    d.leave();
    d.reopen();
    assert_eq!(d.page().bench.name, "Second");
    assert!(rigs::same_sound(&d.board(), &heard));
    assert!(d.has("Save this rig"));
}

#[test]
fn a_rig_that_was_never_saved_can_be_saved_however_its_come_back() {
    let mut d = Desk::new("never");
    d.ready("Crunch");
    let b = d.board();
    let p = d.page();
    (p.bench.from, p.bench.base, p.bench.name) = (From::New, b, "My rig".into());
    d.frames(2);
    assert!(d.has("Save this rig"));
    d.key_with(K::S, egui::Modifiers::COMMAND);
    assert!(d.page().naming.is_some());
}

#[test]
fn a_rig_is_found_by_what_its_gear_is_modelled_on() {
    let mut d = Desk::new("found-by");
    saved(&mut d, "Porch", "Lead");
    d.act(Ask::Tab(Tab::Mine));
    let after = {
        let b = d.board();
        let a = b.blocks[b.first(Kind::Amp).unwrap()].def().after;
        a.split_whitespace().next().unwrap().to_lowercase()
    };
    d.page().list.query = after.clone();
    d.frames(2);
    assert!(d.has("Porch"), "{after}");
}
