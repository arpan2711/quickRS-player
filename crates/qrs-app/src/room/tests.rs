//! The room driven through real egui frames (P38.1): drags on the chain, the catalogue's hover keys.

use super::*;
use crate::player::board::chip_keys;
use egui::{Event, PointerButton, Pos2, RawInput, pos2, vec2};
use qrs_audio::board::{Block, Board};

/// A room in its own data folder, the rig `ids`, and a context to draw it in.
pub(super) struct Rig {
    pub ctx: egui::Context,
    pub st: AppState,
    pub room: RoomView,
    dir: std::path::PathBuf,
    time: f64,
}

impl Rig {
    pub fn new(name: &str, ids: &[&str]) -> Rig {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let dir = std::env::temp_dir().join(format!("qrs-room-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = AppState::for_test(&ctx, dir.clone(), Default::default());
        st.config.set("room_seen", serde_json::json!(true));
        let mut room = RoomView::open(&mut st);
        room.rack.board_edit(&mut st, |b| {
            *b = Board::new(ids.iter().map(|id| Block::of(id).unwrap()).collect());
        });
        let mut r = Rig {
            ctx,
            st,
            room,
            dir,
            time: 0.0,
        };
        r.frame(Vec::new());
        r.frame(Vec::new());
        r
    }

    pub fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        self.ctx.begin_pass(input);
        let (room, st) = (&mut self.room, &mut self.st);
        egui::Area::new(egui::Id::new("room-test"))
            .fixed_pos(Pos2::ZERO)
            .show(&self.ctx, |ui| {
                let area = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0));
                ui.set_min_size(area.size());
                room.ui(ui, st, area);
            });
        self.ctx.end_pass().textures_delta.clear();
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    /// Move there, press, let go.
    pub fn click(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Self::button(at, true)]);
        self.frame(vec![Self::button(at, false)]);
        self.frame(Vec::new());
    }

    /// Press at `a`, move to `b` in steps, let go there.
    pub fn drag(&mut self, a: Pos2, b: Pos2) {
        self.frame(vec![Event::PointerMoved(a)]);
        self.frame(vec![Event::PointerMoved(a)]);
        self.frame(vec![Self::button(a, true)]);
        for k in 1..=15 {
            let q = a + (b - a) * (k as f32 / 15.0);
            self.frame(vec![Event::PointerMoved(q)]);
        }
        self.frame(vec![Self::button(b, false)]);
        self.frame(Vec::new());
    }

    pub fn order(&mut self) -> Vec<u32> {
        self.room
            .rack
            .board_now(&self.st)
            .blocks
            .iter()
            .map(|b| b.uid)
            .collect()
    }

    pub fn chip(&self, uid: u32) -> Rect {
        self.room
            .rack
            .board
            .chips
            .iter()
            .find(|c| c.0 == uid)
            .expect("drawn")
            .1
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn dragging_a_unit_in_the_rooms_chain_reorders_it() {
    let mut r = Rig::new("drag", &["green", "amp_crunch", "cab_4x12"]);
    let o = r.order();
    let (a, b) = (r.chip(o[0]), r.chip(o[1]));
    r.drag(a.center(), pos2(b.max.x + 8.0, a.center().y));
    assert_eq!(r.order(), vec![o[1], o[0], o[2]], "the pedal went after the amp");
    // and back to the front, from the end
    let o = r.order();
    let (a, c) = (r.chip(o[2]), r.chip(o[0]));
    r.drag(a.center(), pos2(c.min.x - 8.0, a.center().y));
    assert_eq!(r.order(), vec![o[2], o[0], o[1]], "the cab went to the front");
}

#[test]
fn a_drag_started_near_the_units_keys_still_moves_it() {
    // (the press lands on the unit's lower half, where the "i" dot shows on hover)
    let mut r = Rig::new("drag-low", &["green", "amp_crunch", "cab_4x12"]);
    let o = r.order();
    let (a, b) = (r.chip(o[0]), r.chip(o[1]));
    let from = pos2(a.center().x, a.max.y - a.height() * 0.3);
    r.drag(from, pos2(b.max.x + 8.0, from.y));
    assert_eq!(r.order(), vec![o[1], o[0], o[2]]);
}

#[test]
fn a_click_on_the_rooms_remove_key_takes_the_unit_off() {
    let mut r = Rig::new("x", &["green", "amp_crunch", "cab_4x12"]);
    let o = r.order();
    let x = chip_keys(r.chip(o[1])).0.center();
    r.click(x);
    assert_eq!(r.order(), vec![o[0], o[2]]);
}

/// The catalogue open on the rig, and its second card (not the selected one): its entry and rect.
fn catalogue(name: &str) -> (Rig, stage::Entry, Rect) {
    let mut r = Rig::new(name, &["green", "amp_crunch", "cab_4x12"]);
    r.room.open_gear();
    r.frame(Vec::new());
    r.frame(Vec::new());
    let c = &r.room.browser.cat;
    assert_eq!(c.sel, 0);
    let (e, rect) = c.cards[1];
    (r, e, rect)
}

#[test]
fn add_on_a_card_not_selected_adds_it_on_the_first_click() {
    let (mut r, e, card) = catalogue("cat-add");
    let n = r.order().len();
    // (the Add key: the first of the card's keys, at its bottom left)
    r.click(pos2(card.min.x + px(12.0) + px(10.0), card.max.y - px(26.0)));
    let b = r.room.rack.board_now(&r.st);
    assert_eq!(b.blocks.len(), n + 1, "added");
    let blk = e.block();
    assert!(b.blocks.iter().any(|x| x.model == blk.model));
}

#[test]
fn the_i_on_a_card_not_selected_opens_its_info_on_the_first_click() {
    let (mut r, e, card) = catalogue("cat-i");
    r.click(pos2(card.max.x - px(22.0), card.min.y + px(22.0)));
    assert_eq!(r.room.info.map(|x| x.key()), Some(e.key()), "its info card");
}

#[test]
fn no_text_prints_the_backtick() {
    // (P41.3, D172: the compare key's glyph read as a stray mark, "THE ` KEY FLIPS BACK"; it came back once, so no
    // string in the room's or the tile's code may hold it; the key is named in words, `AB_KEY`)
    for (name, src) in [
        ("mod.rs", include_str!("mod.rs")),
        ("rig.rs", include_str!("rig.rs")),
        ("strip.rs", include_str!("strip.rs")),
        ("sounds.rs", include_str!("sounds.rs")),
        ("catalogue.rs", include_str!("catalogue.rs")),
        ("save.rs", include_str!("save.rs")),
        ("plain.rs", include_str!("plain.rs")),
        ("board.rs", include_str!("../player/board.rs")),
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

#[test]
fn the_catalogue_finds_players_and_songs_and_puts_the_family_first() {
    let find = |q: &str| {
        let mut c = catalogue::Cat::new(false);
        c.query = q.into();
        c.mode = rig::ShelfMode::Models;
        catalogue::entries(&c)
    };
    let big_muff = board::catalog::find("big_pi").map(stage::Entry::Model);
    for q in ["jack white", "Gilmour", "seven nation army"] {
        let all: Vec<stage::Entry> = find(q).into_iter().flat_map(|g| g.1).collect();
        assert!(all.contains(&big_muff.unwrap()), "{q}: {all:?}");
    }
    // "fuzz": the Fuzz group first, before a drive whose words say fuzz
    let g = find("fuzz");
    assert_eq!(
        g.first().map(|x| catalogue::GROUPS[x.0]),
        Some("Fuzz"),
        "{:?}",
        g.iter().map(|x| x.0).collect::<Vec<_>>()
    );
    assert_eq!(catalogue::wanted_group("delay pedal"), Some(10));
    assert_eq!(catalogue::wanted_group("jack white"), None);
}

#[test]
fn the_first_visit_puts_the_starters_first() {
    let mut r = Rig::new("starters", &["green", "amp_crunch", "cab_4x12"]);
    r.room.sounds.starters_first = true;
    r.room.open_sounds(&mut r.st);
    r.frame(Vec::new());
    r.frame(Vec::new());
    let saved = r.room.saved.clone();
    r.room.sounds.moved();
    r.room.sounds.build(&saved, &r.st);
    assert!(
        matches!(r.room.sounds.first_item(), Some(sounds::Item::Start(_))),
        "the starting rigs come first"
    );
}

/// A sound saved in the room's data: `ids` as its chain, the second block's first knob at `v`.
fn saved_sound(r: &mut Rig, name: &str, ids: &[&str], v: f32) -> rigs::Rig {
    let mut b = Board::new(ids.iter().map(|id| Block::of(id).unwrap()).collect());
    b.blocks[1].v[0] = v;
    // (as the file keeps it: a switch's value clamped)
    let b = Board::from_json(&b.to_json());
    let s = rigs::Rig {
        name: name.into(),
        tags: Vec::new(),
        color: 0,
        slot: 0,
        based_on: String::new(),
        board: b,
        scenes: Default::default(),
        names: Default::default(),
        saved: 0.0,
    };
    rigs::store(&mut r.st.userdata, &s);
    r.room.refresh_saved(&r.st);
    s
}

#[test]
fn undo_after_loading_a_sound_puts_the_room_back_and_save_keeps_the_sound() {
    // (P53.6: Ctrl Z put the old chain back under B's name, and Ctrl S then wrote A's chain into B)
    let mut r = Rig::new("undo-load", &["green", "amp_crunch", "cab_4x12"]);
    let a = saved_sound(&mut r, "A", &["green", "amp_crunch", "cab_4x12"], 2.0);
    let b = saved_sound(&mut r, "B", &["squeeze", "amp_clean", "cab_2x12"], 7.0);
    let b_kept = |r: &Rig| {
        rigs::saved(&r.st.userdata)
            .into_iter()
            .find(|x| x.name == "B")
            .unwrap()
            .board
    };
    let b_before = b_kept(&r);
    r.room.load_saved(&mut r.st, &a);
    r.frame(Vec::new());
    r.room.load_saved(&mut r.st, &b);
    r.frame(Vec::new());
    assert_eq!(r.room.state.rig.as_deref(), Some("B"));
    r.room.undo(&mut r.st);
    r.frame(Vec::new());
    assert_eq!(r.room.state.rig.as_deref(), Some("A"), "the room is A again");
    assert!(rigs::same_sound(&r.room.rack.board_now(&r.st), &a.board));
    r.room.save_now(&mut r.st);
    assert!(rigs::same_sound(&b_kept(&r), &b_before), "B is as it was saved");
    // and redo puts B on, named B
    r.room.redo(&mut r.st);
    r.frame(Vec::new());
    assert_eq!(r.room.state.rig.as_deref(), Some("B"));
    assert!(rigs::same_sound(&r.room.rack.board_now(&r.st), &b.board));
}

#[test]
fn an_undone_scene_switch_goes_back_to_the_scene_and_keeps_both() {
    // (P53.6: press 2, Ctrl Z, press 1 wrote scene 1's settings into scene 2)
    let mut r = Rig::new("undo-scene", &["green", "amp_crunch", "cab_4x12"]);
    let now = r.room.rack.board_now(&r.st);
    let mut s1 = now.clone();
    s1.blocks[1].v[0] = 1.0;
    let mut s2 = now.clone();
    s2.blocks[1].v[0] = 9.0;
    r.room.state.scenes = [Some(s1.clone()), Some(s2.clone()), None, None];
    r.room.state.scene = 0;
    r.room.rack.board_edit(&mut r.st, |x| *x = s1.clone());
    r.room.rack.board_commit(&mut r.st);
    r.frame(Vec::new());
    r.room.scene(&mut r.st, 1);
    assert_eq!(r.room.rack.board_now(&r.st).blocks[1].v[0], 9.0);
    r.room.undo(&mut r.st);
    assert_eq!(r.room.state.scene, 0, "back on scene 1");
    assert_eq!(r.room.rack.board_now(&r.st).blocks[1].v[0], 1.0);
    r.room.scene(&mut r.st, 0);
    r.room.scene(&mut r.st, 1);
    assert_eq!(
        r.room.rack.board_now(&r.st).blocks[1].v[0],
        9.0,
        "scene 2 kept its own settings"
    );
    assert_eq!(r.room.state.scenes[0].as_ref().unwrap().blocks[1].v[0], 1.0);
    // (P53.9) a scene named after a switch keeps its name when the switch is undone
    r.room.scene(&mut r.st, 0);
    r.room.state.names[0] = "Verse".into();
    r.room.undo(&mut r.st);
    assert_eq!(r.room.state.scene, 1, "the switch undone");
    assert_eq!(r.room.state.names[0], "Verse", "the name typed since kept");
}

#[test]
fn my_sound_after_blank_gives_the_sound_back() {
    let mut r = Rig::new("blank-mine", &["green", "amp_crunch", "cab_4x12"]);
    let before = r.room.rack.board_now(&r.st);
    r.room.set_source(&mut r.st, Source::Blank);
    r.frame(Vec::new());
    assert_eq!(r.room.source_now(&r.st), Source::Blank);
    r.room.set_source(&mut r.st, Source::Mine);
    r.frame(Vec::new());
    assert_eq!(r.room.source_now(&r.st), Source::Mine);
    assert!(rigs::same_sound(&r.room.rack.board_now(&r.st), &before));
}

#[test]
fn blank_over_a_song_tone_can_be_undone_to_your_own_board() {
    // (P53.6: the load made no undo step there, and the next frame cleared the history)
    let mut r = Rig::new("blank-song", &["green", "amp_crunch", "cab_4x12"]);
    let mine = r.room.rack.board_now(&r.st);
    r.room.rack.board.rig = Some(crate::pedalboard::SongRig {
        sid: "s".into(),
        part: "lead".into(),
        tones: vec![crate::pedalboard::ToneSlot {
            key: "t".into(),
            label: "clean".into(),
            board: Board::new(vec![
                Block::of("amp_clean").unwrap(),
                Block::of("cab_2x12").unwrap(),
            ]),
            edited: false,
        }],
        changes: Vec::new(),
        base: 0,
    });
    r.room.rack.board.pick = Some(crate::player::board::Pick::Tone(0));
    r.frame(Vec::new());
    r.frame(Vec::new());
    assert_eq!(r.room.source_now(&r.st), Source::Song);
    r.room.set_source(&mut r.st, Source::Blank);
    r.frame(Vec::new());
    r.frame(Vec::new());
    assert!(r.room.rack.board_now(&r.st).blocks.is_empty());
    assert!(r.room.rack.can_undo(), "the load is a step");
    r.room.undo(&mut r.st);
    r.frame(Vec::new());
    assert!(
        rigs::same_sound(&r.room.rack.board_now(&r.st), &mine),
        "your board back"
    );
}

#[test]
fn an_edit_while_comparing_stops_the_rooms_compare_too() {
    // (P53.6: the room kept showing Last saved after an edit dropped the audition)
    let mut r = Rig::new("ab-edit", &["green", "amp_crunch", "cab_4x12"]);
    let a = saved_sound(&mut r, "A", &["green", "amp_crunch", "cab_4x12"], 2.0);
    r.room.load_saved(&mut r.st, &a);
    r.frame(Vec::new());
    r.room.toggle_ab(&mut r.st);
    assert!(r.room.ab && r.room.rack.board.audition.is_some());
    let uid = r.room.rack.board_now(&r.st).blocks[1].uid;
    r.room.rack.set_knob(&mut r.st, uid, 0, 6.0);
    r.frame(Vec::new());
    assert!(!r.room.ab, "hearing Now again");
    // one press compares again
    r.room.toggle_ab(&mut r.st);
    assert!(r.room.ab && r.room.rack.board.audition.is_some());
}

#[test]
fn scene_names_come_with_a_loaded_sound() {
    let mut r = Rig::new("names", &["green", "amp_crunch", "cab_4x12"]);
    r.room.state.names = ["Verse".into(), "Chorus".into(), String::new(), String::new()];
    let mut a = saved_sound(&mut r, "A", &["green", "amp_crunch", "cab_4x12"], 2.0);
    r.room.load_saved(&mut r.st, &a);
    assert_eq!(r.room.state.names, <[String; SCENES]>::default(), "A has none");
    a.names[1] = "Solo".into();
    rigs::store(&mut r.st.userdata, &a);
    r.room.refresh_saved(&r.st);
    r.room.load_saved(&mut r.st, &a);
    assert_eq!(r.room.state.names[1], "Solo");
}

#[test]
fn the_info_cards_sweet_spot_gives_its_range() {
    let d = board::catalog::find("amp_crunch")
        .map(|m| &board::MODELS[m])
        .unwrap();
    let kd = &d.knobs[d.knob_index("gain").unwrap()];
    assert_eq!(
        catalogue::sweet_words(kd, (5.0, 7.0), "for rhythm crunch"),
        " (sweet spot: 5\u{2013}7 for rhythm crunch)"
    );
    assert_eq!(
        catalogue::sweet_words(kd, (5.0, 7.0), ""),
        " (sweet spot: 5\u{2013}7)"
    );
    assert_eq!(
        catalogue::sweet_words(kd, (5.0, 7.0), "lower it as the gain goes up"),
        " (sweet spot: 5\u{2013}7; lower it as the gain goes up)"
    );
}

#[test]
fn capture_units_say_what_they_play() {
    for id in ["amp_nam", "pedal_nam", "cab_ir", "studio_nam", "space_ir"] {
        let m = board::catalog::find(id).unwrap();
        let (_, line, _) = catalogue::words(stage::Entry::Model(m));
        assert!(line.starts_with("plays "), "{id}: {line}");
    }
}

#[test]
fn every_starter_has_its_line() {
    for (n, _) in rigs::starters() {
        assert!(sounds::starter_line(n).is_some(), "{n}");
    }
    assert_eq!(rigs::starters().len(), board::presets().len());
}

/// A widget's rect as egui laid it out last frame (`widgets::interact` ids are `Id::new(id)`).
fn widget(r: &Rig, id: impl egui::AsId) -> Option<Rect> {
    r.ctx.read_response(egui::Id::new(id)).map(|resp| resp.rect)
}

/// Click points across the tutorial's light, a grid at a time, finer each round, until `done` (pointer clicks only:
/// the tutorial blocks everything outside its light and card, and the card's own keys are left alone).
fn probe_light(r: &mut Rig, done: &dyn Fn(&Rig) -> bool, what: &str) {
    for n in [4usize, 8, 14] {
        for j in 0..n.div_ceil(2) {
            for i in 0..n {
                if done(r) {
                    return;
                }
                let Some(light) = r.room.tutorial.anchor().map(|id| {
                    if id == "room-save" && r.room.save.is_some() {
                        "room-save-sheet"
                    } else {
                        id
                    }
                }) else {
                    return;
                };
                // (as the tutorial lights it: the Crunch card not on screen lights the list it's in)
                let lr = r.room.anchor_rect(light).or_else(|| match light {
                    "room-starter-crunch" => r.room.anchor_rect("room-browser"),
                    _ => None,
                });
                let Some(lr) = lr else {
                    panic!("{what}: the light {light} isn't on screen");
                };
                let at = pos2(
                    lr.min.x + lr.width() * (i as f32 + 0.5) / n as f32,
                    lr.min.y + lr.height() * (j as f32 + 0.5) / n.div_ceil(2) as f32,
                );
                if widget(r, "room-tut-card").is_some_and(|c| c.contains(at)) {
                    continue;
                }
                r.click(at);
            }
        }
    }
    assert!(done(r), "{what}: no click in the light did it");
}

/// 0.6.0's Windows QA (4bf1e96) and the release check (D697): Build your first sound runs 8 of 8 with the mouse alone.
/// Started from the Tutorial key's menu; the steps that are done by doing them (load Crunch, more drive, undo and
/// redo, open the +, save with the sheet's own Save) by clicks in the light; the ones a test can't do (play the
/// guitar, turn a mix knob, pick a delay) by the card's pass link, a click too; never a key.
#[test]
fn the_build_tutorial_finishes_with_the_mouse_alone() {
    let mut r = Rig::new("tut-mouse", &["amp_clean"]);
    // the Tutorial key, then its menu's first row
    let key = r.room.anchor_rect("room-tutorial").expect("the Tutorial key");
    r.click(key.center());
    let pick = widget(&r, ("room-tut-pick", 0usize)).expect("the menu's Build your first sound");
    r.click(pick.center());
    assert_eq!(r.room.tutorial.kind, Some(tutorial::Kind::Build));
    let pass = |r: &mut Rig, step: usize| {
        // (a frame first: the card moves with its light, and egui's rects are the last frame's)
        r.frame(Vec::new());
        let next =
            widget(r, "room-tut-next").unwrap_or_else(|| panic!("step {}: the card's pass link", step + 1));
        r.click(next.center());
        assert!(
            r.room.tutorial.step > step || !r.room.tutorial.running(),
            "step {} passed",
            step + 1
        );
    };
    // 1: play (no guitar here): "It moves"
    pass(&mut r, 0);
    // 2-4 done by doing them: Crunch loaded, the drive turned up (Drive or More crunch, both in the light since the
    // QA fix), undo then redo
    for step in 1..=3 {
        probe_light(
            &mut r,
            &|r| r.room.tutorial.step > step,
            &format!("step {}", step + 1),
        );
    }
    // 5: the + opens the add mode (the light moves to the browser), then "Do it for me" picks the delay
    probe_light(
        &mut r,
        &|r| r.room.tutorial.slot_open || r.room.tutorial.step > 4,
        "step 5's +",
    );
    if r.room.tutorial.step == 4 {
        pass(&mut r, 4);
    }
    // 6: the mix: "Got it"
    pass(&mut r, 5);
    // 7: Save, then the sheet's own Save (it took no clicks before the QA fix: only Enter saved)
    probe_light(&mut r, &|r| r.room.tutorial.step > 6, "step 7");
    assert!(r.room.save.is_none(), "the save sheet closed by its Save");
    // 8: Done
    assert_eq!(r.room.tutorial.step, 7);
    pass(&mut r, 7);
    assert!(!r.room.tutorial.running(), "finished");
    assert_eq!(
        tutorial::reached(&r.st.config, tutorial::Kind::Build),
        8,
        "8 of 8"
    );
}
