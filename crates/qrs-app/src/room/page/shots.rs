//! The page's pictures (P63.5): each state the screenshot route can ask for, `page_ready` to `page_hover` (`shots.rs` has
//! them as `96_page_...`; `tools/roomshots.py` takes them all at two sizes).

use eframe::egui::Pos2;
use qrs_audio::board::{Block, Board, Kind};

use super::*;
use crate::room::line::Foot;
use crate::soundlinks::now_secs;

/// Every state there is, for a picture each.
pub const ALL: [&str; 36] = [
    "page_ready",
    "page_empty",
    "page_changed",
    "page_eight",
    "page_noguitar",
    "page_silent",
    "page_mine",
    "page_bass",
    "page_piece",
    "page_pedal",
    "page_cab",
    "page_unused",
    "page_back",
    "page_about",
    "page_gear",
    "page_pedals",
    "page_change",
    "page_add",
    "page_nothing",
    "page_starred",
    "page_getmore",
    "page_captures",
    "page_swap",
    "page_songs",
    "page_compare",
    "page_more",
    "page_make",
    "page_keys",
    "page_save",
    "page_hover",
    "page_takes",
    "page_loop",
    "page_delete",
    "page_none",
    "page_recording",
    "page_paused",
];

fn rig(ids: &[&str]) -> Board {
    Board::new(ids.iter().filter_map(|i| Block::of(i)).collect())
}

/// Two rigs saved and one that sounded a while ago, for a player who has none.
fn some_of_mine(st: &mut AppState) {
    let t = now_secs();
    if bench::list(&st.userdata).is_empty() {
        for (n, of, days) in [("Sunday blues", "Blues", 3.0), ("Practice lead", "Lead", 9.0)] {
            if let Some(p) = Picked::ready(n).or_else(|| Picked::ready(of)) {
                let r = rigs::Rig {
                    name: n.into(),
                    board: p.board,
                    based_on: of.into(),
                    saved: t - 86_400.0 * days,
                    ..Default::default()
                };
                rigs::store(&mut st.userdata, &r);
            }
        }
    }
    for (n, mins, gain) in [("Metal", 14.0, 4.0), ("Ambient", 41.0, 6.0)] {
        let Some(p) = Picked::ready(n) else { continue };
        let was = Bench {
            from: From::Ready(n.into()),
            name: n.into(),
            base: p.board.clone(),
            ..Bench::default()
        };
        let mut b = p.board;
        if let Some(i) = b.first(Kind::Amp) {
            b.blocks[i].set("gain", gain);
            b.blocks[i].set("volume", gain);
        }
        let now = Now {
            board: &b,
            level_app: Some(b.level_db),
        };
        let at = t - 60.0 * mins;
        if let Some(e) = earlier::Earlier::of(&was, now, at) {
            earlier::remember(&mut st.userdata, &e, at);
        }
    }
}

impl Page {
    /// The page in the state `what`, as if somebody had just played softly for five seconds.
    pub fn stage(room: &mut RoomView, st: &mut AppState, what: &str) -> Page {
        room.shot = true;
        room.listen.stage(-16.0, 45.04, false);
        st.config.remove("room_hints");
        // (the takes of the data it's run on, never those in the owner's Music folder)
        let dir = st.data.root.join("recordings");
        st.config.set("recordings_dir", serde_json::json!(dir));
        let mut page = Page::open(room, st);
        page.staged = Some(match what {
            "page_noguitar" => Guitar::None,
            "page_silent" => Guitar::Silent,
            _ => Guitar::Fine,
        });
        let ready = match what {
            "page_bass" => "Bass",
            "page_piece" | "page_cab" | "page_back" | "page_about" | "page_change" | "page_swap"
            | "page_changed" | "page_compare" | "page_save" => "Crunch",
            _ => "Clean",
        };
        let on = |page: &mut Page, room: &mut RoomView, st: &mut AppState, p: Option<Picked>| {
            if let Some(p) = p {
                page.act(room, st, Ask::PutOn(Box::new(p)));
            }
        };
        page.list.go(Tab::Ready);
        on(&mut page, room, st, Picked::ready(ready));
        let first = |room: &mut RoomView, st: &AppState, k: Kind| {
            let b = room.rack.board_now(st);
            b.first(k).map(|i| b.blocks[i].uid)
        };
        match what {
            "page_empty" => on(&mut page, room, st, Some(Picked::empty())),
            "page_changed" | "page_compare" | "page_save" => {
                page.act(room, st, Ask::Turn(0, 0.75));
                page.act(room, st, Ask::Turned);
                if what == "page_compare" {
                    page.act(room, st, Ask::Compare);
                }
                if what == "page_save" {
                    page.act(room, st, Ask::SaveAs);
                }
            }
            "page_eight" => {
                on(&mut page, room, st, Some(Picked::empty()));
                let b = rig(&[
                    "wah",
                    "opto_comp",
                    "green",
                    "amp_crunch",
                    "cab_4x12",
                    "chorus",
                    "analog_delay",
                    "hall",
                ]);
                room.rack.rig_step(st, b, "Eight pieces");
            }
            "page_mine" => {
                some_of_mine(st);
                let first = bench::list(&st.userdata).first().map(Picked::mine);
                on(&mut page, room, st, first);
                page.act(room, st, Ask::Tab(Tab::Mine));
            }
            "page_piece" => {
                if let Some(u) = first(room, st, Kind::Amp) {
                    page.act(room, st, Ask::View(View::Piece(u)));
                }
            }
            "page_back" | "page_about" => {
                if let Some(u) = first(room, st, Kind::Amp) {
                    page.act(room, st, Ask::View(View::Piece(u)));
                    let of = if what == "page_back" {
                        piece::Side::Back
                    } else {
                        piece::Side::About
                    };
                    page.piece.side = Some(of);
                }
            }
            "page_pedal" | "page_unused" => {
                on(&mut page, room, st, Some(Picked::empty()));
                room.rack
                    .rig_step(st, rig(&["big_pi", "amp_chime", "cab_2x12", "room"]), "A fuzz");
                let of = if what == "page_pedal" {
                    Kind::Fuzz
                } else {
                    Kind::Cab
                };
                if let Some(u) = first(room, st, of) {
                    if what == "page_unused" {
                        page.act(room, st, Ask::Switch(u));
                    }
                    page.act(room, st, Ask::View(View::Piece(u)));
                }
            }
            "page_cab" => {
                if let Some(u) = first(room, st, Kind::Cab) {
                    page.act(room, st, Ask::View(View::Piece(u)));
                }
            }
            "page_gear" | "page_pedals" | "page_nothing" | "page_starred" | "page_getmore"
            | "page_captures" => {
                page.act(room, st, Ask::View(View::Gear(Want::Look)));
                let g = &mut page.gear;
                match what {
                    "page_pedals" => g.shelf = gear::Shelf::Of(1),
                    "page_nothing" => g.query = "xylophone".into(),
                    "page_starred" => g.shelf = gear::Shelf::Starred,
                    "page_getmore" => g.show_foot(),
                    "page_captures" => g.theirs = true,
                    _ => {}
                }
            }
            "page_change" | "page_swap" => {
                if let Some(u) = first(room, st, Kind::Amp) {
                    page.act(room, st, Ask::View(View::Gear(Want::Change(u))));
                    if what == "page_swap" {
                        page.gear.theirs = true;
                    } else if let Some(m) = qrs_audio::board::catalog::find("amp_lead") {
                        page.gear.sel = Some(m);
                        page.act(room, st, Ask::Hear(u, To::Model(m)));
                    }
                }
            }
            "page_add" => {
                let kind = Some(PlaceKind::Pedal);
                page.act(room, st, Ask::View(View::Gear(Want::Add { before: None, kind })));
            }
            "page_loop" => {
                page.staged_loop = Some(riff::View {
                    state: riff::State::On,
                    round: 0.62,
                    seconds: 8.0,
                    words: "Your last 8 seconds, round and round".into(),
                });
            }
            "page_takes" | "page_delete" => {
                page.act(room, st, Ask::View(View::Takes));
                page.first_take(st, what == "page_delete");
            }
            // (Mine as this data has it: a new player's is empty)
            "page_none" => page.act(room, st, Ask::Tab(Tab::Mine)),
            "page_songs" => {
                crate::room::stage_tones(st);
                page.act(room, st, Ask::Tab(Tab::Songs));
            }
            "page_recording" | "page_paused" => {
                let on = crate::recording::Page::Room;
                st.rec.stage_for(on, &dir, &what[5..], &page.bench.name);
            }
            _ => {}
        }
        // (the menus hang by their key, which is there once the page has been drawn)
        page.opens = match what {
            "page_more" => Some("top-more"),
            "page_make" => Some("stage-make"),
            "page_keys" => Some("top-keys"),
            _ => None,
        };
        page.said = None;
        page
    }

    /// The newest take open, a part of it marked (or: the question before it's deleted).
    fn first_take(&mut self, st: &AppState, delete: bool) {
        // (the folder is read on a thread, and so is a take's picture)
        for _ in 0..200 {
            self.takes.poll(st.rec.arrived);
            if self.takes.list().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let Some(t) = self.takes.list().and_then(|l| l.ok()?.first().cloned()) else {
            return;
        };
        self.shown(st, &t.path);
        std::thread::sleep(Duration::from_millis(400));
        self.shelf.part = t.seconds.map(|s| 0.33 * s..0.58 * s);
        if delete {
            self.takes.ask_delete(&t.path);
        }
    }

    /// The light and the line after the made-up player's last five seconds.
    pub(super) fn play_soft(&mut self, sound: Sound, feet: &[Foot]) {
        let (calm, off) = (self.light.calm, self.signal.off);
        (self.light, self.signal) = (Light::new(sound), Signal::default());
        (self.light.calm, self.signal.calm, self.signal.off) = (calm, calm, off);
        self.light.rig(sound);
        let quiet = matches!(self.staged, Some(Guitar::None | Guitar::Silent));
        for i in 0..60 * 5 + 17 {
            let v = if quiet {
                0.0
            } else {
                crate::gallery::room::soft(i as f32 / 60.0)
            };
            self.light.tick(1.0 / 60.0, v);
            self.signal.tick(1.0 / 60.0, v, feet);
        }
    }

    /// Where the pointer is in a picture of something under it: on the amp.
    pub fn shot_pointer(&self) -> Option<Pos2> {
        let i = self.drawn.first(Kind::Amp)?;
        let u = self.drawn.blocks[i].uid;
        self.stage.boxes.iter().find(|b| b.0 == u).map(|b| b.1.center())
    }
}
