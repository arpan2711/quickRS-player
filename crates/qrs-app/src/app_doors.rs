//! The doors between the amp room and the rest of the app (PLAN.md P63.7): the room opened from where you are, and
//! left to there. Nothing under the room is touched while it's open: a list keeps its place and its song.

use std::time::Duration;

use eframe::egui;
use egui::{Event, Key};

use super::QuickRs;
use crate::library::View;
use crate::player::PlayerView;
use crate::player::board::Pick;
use crate::room::RoomView;
use crate::room::bench::Picked;
use crate::room::door::{Dim, Door};
use crate::state::AppState;

/// The room over the song `p`, held at its bar: on the rig it's playing. `door`: Back goes there and not to the song.
pub(crate) fn song_room(st: &mut AppState, p: &mut PlayerView, door: Option<Door>) -> RoomView {
    let bar = p.hold_at_bar();
    p.rack.board_commit(st);
    let song = p.rack.song.clone();
    let (pick, tone) = (p.rack.board.pick, p.rack.board.song_tone);
    let title = song.title.clone();
    let mut r = RoomView::open_song(st, song, pick, tone, p.rack.trial_out());
    r.bar = bar;
    r.door = door.unwrap_or(Door::Song { title, bar });
    r
}

/// Out of the room `r`, back in its song: on the song's own pick, whatever was tried; at its bar, counted in once
/// `after` is over.
pub(crate) fn song_again(st: &mut AppState, p: &mut PlayerView, r: &RoomView, after: Duration) {
    let was = p.rack.board_now(st);
    p.rack.reload_song(st, r.song_pick());
    p.rack.tone_in_step(st);
    let now = p.rack.board_now(st);
    let rig = (!crate::room::rigs::same_sound(&was, &now)).then(|| p.rack.rig_name(st));
    let bar = p.back_at_bar(after).map(|n| format!("Bar {n}"));
    let (a, b) = match (rig, bar) {
        (Some(rig), Some(bar)) => (format!("Now playing {rig}"), format!("  \u{b7}  {bar}")),
        (Some(rig), None) => (format!("Now playing {rig}"), String::new()),
        (None, Some(bar)) => (bar, String::new()),
        (None, None) => return,
    };
    p.say_for(a, &b, 2.4);
}

/// A rig to try over a song that's being opened ("In your songs").
pub(crate) struct Tryout {
    pub picked: Picked,
    /// The song's name, to say what's going on.
    pub title: String,
}

impl QuickRs {
    /// Where the room would be opened from now.
    fn here(&self) -> Door {
        match (&self.settings, &self.lib.view) {
            (Some(s), _) => Door::Settings(s.section),
            (None, View::Home) => Door::Home,
            (None, v) => Door::Library(v.title()),
        }
    }

    /// The amp room, from wherever you are: over the song when one is open. Settings, if it's open, closes for it.
    pub(super) fn open_room(&mut self) {
        if self.room.is_some() || self.loading.is_some() {
            return;
        }
        let door = self.here();
        if self.settings.is_some() {
            self.close_settings();
        }
        let room = match &mut self.player {
            Some(p) => {
                let door = Some(door).filter(|d| matches!(d, Door::Settings(_)));
                song_room(&mut self.state, p, door)
            }
            None => {
                self.state.previewer.stop();
                (self.resume_song, self.resume_at) = (None, None);
                let mut r = RoomView::open(&mut self.state);
                r.door = door;
                r
            }
        };
        self.room = Some(room);
        self.dim = Some(Dim::arriving(crate::motion::less(&self.state.config)));
    }

    /// What the downloads card asked for: the amp room on the new capture.
    pub(super) fn download_act(&mut self, act: crate::downloads::Act) {
        let crate::downloads::Act::OpenRoom(it) = act;
        if self.room.is_some() {
            // (Settings over the room: the room under it)
            if self.settings.is_some() {
                self.close_settings();
            }
        } else {
            self.open_room();
        }
        if let Some(r) = &mut self.room {
            r.show_capture(&mut self.state, &it.name);
        }
    }

    /// The room is over, at once: what's under it is there as it was left.
    pub(super) fn close_room(&mut self) {
        self.close_room_in(Duration::ZERO);
    }

    fn close_room_in(&mut self, after: Duration) {
        crate::recording::leaving(&mut self.state, crate::recording::Page::Room);
        self.dim = None;
        let Some(mut r) = self.room.take() else { return };
        r.leave(&mut self.state);
        if r.song
            && let Some(p) = &mut self.player
        {
            song_again(&mut self.state, p, &r, after);
        }
    }

    /// Back, by whoever is in the room: through the door it was opened by. A song asked for there opens instead.
    fn leave_room(&mut self) {
        let Some(r) = &mut self.room else { return };
        let (door, song) = (r.door.clone(), r.want_song.take());
        let up = Dim::returning(crate::motion::less(&self.state.config));
        self.close_room_in(up.left());
        self.dim = Some(up);
        if let Some(w) = song {
            let row = self.state.songs.iter().position(|e| e.id() == w.sid);
            let row = row.and_then(|i| self.state.groups.iter().position(|g| g.members.contains(&i)));
            let Some(g) = row else {
                self.state.say("That song isn't in the library any more");
                return;
            };
            // (the index has the part by its name)
            let named = |a: &&qrs_library::PartEntry| a.name.eq_ignore_ascii_case(&w.part);
            let e = self.state.song(g);
            let part = e
                .arrangements
                .iter()
                .find(named)
                .or_else(|| crate::library::last_part(&self.state, e));
            let Some(part) = part.map(|a| a.key.clone()) else {
                return;
            };
            self.open_song(g, &part);
            self.tryout = Some(Tryout {
                title: self.state.song(g).title.clone(),
                picked: w.picked,
            });
        } else if let Door::Settings(page) = door {
            self.open_settings(page);
        }
    }

    /// The song that's open now was opened to try a rig over it: it's on, and the song says so.
    pub(super) fn try_out(&mut self) {
        let Some(t) = self.tryout.take() else { return };
        let Some(p) = &mut self.player else { return };
        p.board_update(&mut self.state); // (the song's tones, for the trial to be over)
        if p.rack.try_rig(&mut self.state, t.picked) {
            let name = p.rack.rig_name(&self.state);
            p.say_for(
                format!("Trying {name}"),
                format!("  \u{b7}  {} keeps its own rig", t.title),
                4.0,
            );
        }
    }

    /// A frame of the room: its keys, then it; Esc or Back leaves it.
    pub(super) fn room_frame(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let shooting = self.shooting();
        let ctx = ui.ctx().clone();
        // (its song goes on fading out under it)
        if self.player.as_mut().is_some_and(PlayerView::held_tick) {
            ctx.request_repaint();
        }
        let events = ctx.input(|i| i.events.clone());
        let Some(r) = &mut self.room else { return };
        // just opened: the page it was opened from goes dim, until the room's pictures are made
        if !shooting {
            let making = r.coming(ui, &mut self.state, rect);
            if let Some(d) = self.dim.filter(|d| d.arriving && (making || !d.over())) {
                let esc = |e: &Event| {
                    matches!(
                        e,
                        Event::Key {
                            key: Key::Escape,
                            pressed: true,
                            ..
                        }
                    )
                };
                if events.iter().any(esc) {
                    self.leave_room();
                    ctx.request_repaint();
                    return;
                }
                match &mut self.player {
                    Some(p) => p.ui_behind(ui, &mut self.state, rect),
                    None => self.pages(ui, rect, false),
                }
                d.draw(ui.painter(), rect);
                return;
            }
            if self.dim.is_some_and(|d| d.arriving) {
                r.arrive();
                self.dim = Some(Dim::shown(crate::motion::less(&self.state.config)));
            }
        }
        // on its way out: it goes dark, and nothing in it is pressed any more
        if self.dim.is_some_and(|d| d.leaving) {
            r.ui(ui, &mut self.state, rect);
            r.want_settings = None;
            match self.dim {
                Some(d) if !d.over() => d.draw(ui.painter(), rect),
                _ => {
                    egui::Painter::rect_filled(ui.painter(), rect, 0.0, crate::room::look::PAGE);
                    self.leave_room();
                    ctx.request_repaint();
                }
            }
            return;
        }
        for ev in &events {
            r.handle(&mut self.state, ev);
        }
        r.ui(ui, &mut self.state, rect);
        if let Some(sec) = r.want_settings.take() {
            self.open_settings(sec);
            return;
        }
        if r.closed {
            if shooting {
                self.close_room();
            } else {
                r.light_down();
                self.dim = Some(Dim::leaving(crate::motion::less(&self.state.config)));
            }
            ctx.request_repaint();
        }
        self.dim_frame(ui, rect);
    }

    /// The dark of a door that has just been gone through, over the page behind it, going.
    pub(super) fn dim_frame(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(d) = self.dim.filter(|d| !d.arriving && !d.leaving) else {
            return;
        };
        if d.over() {
            self.dim = None;
        } else {
            d.draw(ui.painter(), rect);
        }
    }
}

/// The pick the player goes on with when the room is left: the song's own, never what's only yours. `came`: the one it
/// was opened with, `now`: the one the room is on.
pub(crate) fn pick_back(came: Option<Pick>, now: Option<Pick>) -> Option<Pick> {
    match (came, now) {
        // (it was playing your rig when the room was opened, and still is)
        (Some(Pick::Mine), Some(Pick::Mine)) => came,
        // (another of its tones was only looked at: the song goes on changing them itself)
        (None, _) => None,
        (_, Some(Pick::Mine)) => came,
        _ => now,
    }
}
