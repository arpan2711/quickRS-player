//! The page over a song (P63.7): it opens on the rig the song is playing, and what's changed there is the song's own from
//! then on. Any other rig is on trial: the song keeps its own till it's told to use this one, and nothing of the rig you
//! play through outside songs is touched. The song waits at its bar meanwhile.

use eframe::egui::{Align2, Rect, pos2, vec2};
use qrs_ui::text;
use qrs_ui::tip::Tip;

use super::look::{self, Type, px};
use super::parts::{self, Key, Mark};
use super::{Ask, Bench, Cx, Now, Page, Picked, Sounded, Tab, View, bench, earlier, now_secs};
use crate::room::RoomView;
use crate::state::AppState;

/// "Reptilia, lead": the song and the part of it whose rigs these are.
pub(super) fn song_part(room: &RoomView) -> String {
    room.rack.song.part_words()
}

impl Page {
    /// The room is walked into from a song, on the rig it's playing.
    pub fn open_song(room: &mut RoomView, st: &mut AppState) -> Page {
        let bench = (room.rack.song_bench(st)).unwrap_or_else(|| {
            // (the song plays your own rig: it's that one, as the room has it outside songs)
            bench::open(&mut st.userdata, &mut st.config, now_secs())
        });
        Page::with(room, st, bench, Tab::Songs)
    }

    /// The bench follows the rig over the song: another tone of its, a trial, one that was measured since.
    pub(super) fn in_step(&mut self, room: &RoomView, st: &AppState) {
        if !room.song {
            return;
        }
        if let Some(b) = room.rack.song_bench(st)
            && b != self.bench
        {
            self.bench = b;
        }
    }

    /// Another rig is what plays: the page starts afresh on it.
    fn moved(&mut self, room: &RoomView, st: &AppState, news: String) {
        self.in_step(room, st);
        self.sounded = Sounded::default();
        self.turning = None;
        self.sel = None;
        self.view = View::Rig;
        self.fresh = true;
        self.said = None;
        self.list.stale();
        self.say(news);
    }

    /// A rig was picked in the list: a tone of the song's own part is what it is, any other goes on trial.
    pub(super) fn try_on(&mut self, room: &mut RoomView, st: &mut AppState, picked: Picked) {
        self.hear_mine(room, st);
        room.rack.board_commit(st);
        let own = match &picked.bench.from {
            bench::From::Song { sid, part, key, .. } => {
                let s = &room.rack.song;
                let here = *sid == s.sid && part.eq_ignore_ascii_case(&s.part_name);
                let rig = room.rack.board.rig.as_ref().filter(|_| here);
                rig.and_then(|r| r.tones.iter().position(|t| t.key == *key))
            }
            _ => None,
        };
        let news = bench::stand_in_line(&picked.stand_ins);
        match own {
            Some(i) => room.rack.tone_on(st, i),
            None if room.rack.try_rig(st, picked) => {}
            None => {
                self.say("The song's rigs aren't read yet. Try again in a moment");
                return;
            }
        }
        self.moved(room, st, news);
    }

    pub(super) fn use_in_song(&mut self, room: &mut RoomView, st: &mut AppState, all: bool) {
        self.hear_mine(room, st);
        if room.rack.board_now(st).blocks.is_empty() {
            self.say("There's nothing in it to use yet");
            return;
        }
        let name = self.bench.name.clone();
        let one = one_tone(room).filter(|_| !all);
        if room.rack.try_keep(st, all).is_some() {
            let view = self.view;
            let when = one.map_or(String::new(), |t| format!(" for its \u{201c}{t}\u{201d}"));
            self.moved(
                room,
                st,
                format!("{} plays {name}{when} from now on", song_part(room)),
            );
            // (the same rig goes on playing)
            (self.view, self.fresh) = (view, false);
        }
    }

    pub(super) fn songs_rig(&mut self, room: &mut RoomView, st: &mut AppState) {
        self.hear_mine(room, st);
        let news = match room.rack.try_back(st) {
            Some(_) => "The song's rig again. The one you changed waits in Mine, not saved",
            None => "The song's rig again",
        };
        self.moved(room, st, news.into());
    }

    /// The song's own rig, your changes to it kept under "Earlier".
    pub(super) fn own_rig(&mut self, room: &mut RoomView, st: &mut AppState) {
        self.hear_mine(room, st);
        room.rack.board_commit(st);
        let board = room.rack.board_now(st);
        let now = Now {
            board: &board,
            level_app: room.rack.level_app(st),
        };
        let t = now_secs();
        let kept = self
            .changed(room, st)
            .then(|| earlier::Earlier::of(&self.bench, now, t))
            .flatten();
        if let Some(e) = &kept {
            earlier::remember(&mut st.userdata, e, t);
        }
        room.rack.own_row(st);
        room.rack.said.clear();
        let news = match kept {
            Some(_) => "The song's own rig again. Yours is under \u{201c}Earlier\u{201d} in Mine",
            None => "The song's own rig again",
        };
        self.moved(room, st, news.into());
    }

    /// Save over a song: its own rig, changed, becomes one of yours that the song plays; a trial becomes one of yours and
    /// stays on trial.
    pub(super) fn keep_over_song(
        &mut self,
        room: &mut RoomView,
        st: &mut AppState,
        named: Option<bench::Named>,
    ) {
        let (name, over) = match named {
            Some(n) => (Some(n.name), n.replace),
            None => (room.rack.saves_over(st), true),
        };
        let saved = name.is_some_and(|n| room.rack.save_named(st, &n, over).is_ok());
        if !saved {
            self.ask_name(room, st);
            return;
        }
        self.in_step(room, st);
        self.list.stale();
    }

    /// The room is left for its song, which goes on with its own rig.
    pub(super) fn leave_song(&mut self, room: &mut RoomView, st: &mut AppState) {
        room.rack.try_back(st);
        if room.rack.song_bench(st).is_none() {
            // (it was your own rig, from outside songs)
            bench::leave(&mut st.userdata, &mut st.config, &mut self.bench, now_secs());
        }
        st.save_config();
    }

    /// The song that was asked for is told which rig to try: this one, as it is.
    pub(super) fn rig_to_try(&mut self, room: &mut RoomView, st: &AppState) {
        let Some(mut w) = room.want_song.take() else {
            return;
        };
        w.picked = Picked {
            board: room.rack.board_now(st),
            level_app: room.rack.level_app(st),
            bench: Bench::clone(&self.bench),
            stand_ins: Vec::new(),
        };
        room.want_song = Some(w);
    }
}

/// The page's second line over a song: whose the rig is and what it does there, and where the song waits.
pub(super) fn about(cx: &Cx, changed: bool) -> (String, String) {
    let held = match cx.room.bar {
        Some(n) => format!("held at bar {n}"),
        None => "the song waits".into(),
    };
    let song = song_part(cx.room);
    let what = if cx.room.rack.trying().is_some() {
        format!("On trial in {song}")
    } else if cx.room.rack.song_bench(cx.st).is_none() {
        format!("Your own, in place of {}'s", cx.room.rack.song.title)
    } else if !cx.room.rack.rig_in_song(cx.st) {
        // (As is, or a tone of the amp's: the player's card has the key that plays the song's own)
        let now = crate::tones::outside_label(&cx.st.config);
        format!("{}'s own rig, but it plays {now} now", cx.room.rack.song.title)
    } else if changed {
        format!("{} keeps it like this", cx.room.rack.song.title)
    } else {
        format!("Plays in {song}")
    };
    (what, held)
}

/// The song's tone a trial is over, by its name, where the song has more than one.
fn one_tone(room: &RoomView) -> Option<String> {
    let tones = &room.rack.board.rig.as_ref()?.tones;
    let i = room.rack.trying()?.tone?;
    let t = tones.get(i).filter(|t| tones.len() > 1 && !t.label.is_empty())?;
    Some(t.label.to_lowercase())
}

/// Over what's in the middle of the page while a rig is on trial: whose turn it is, and the two ways on. What's left of
/// `r` under it.
pub(super) fn band(page: &mut Page, cx: &mut Cx, r: Rect) -> (Option<Ask>, Rect) {
    let Some(x) = cx.room.rack.trying().filter(|_| cx.room.song) else {
        return (None, r);
    };
    let name = x.bench.name.clone();
    let ctx = cx.ctx().clone();
    let (h, pad) = (parts::key_h(), cx.n(5.0, 8.0));
    let b = Rect::from_min_size(r.min, vec2(r.width(), h + 2.0 * pad));
    parts::panel(&cx.p, b);
    let title = cx.room.rack.song.title.clone();
    let y = b.center().y;
    let left = b.min.x + cx.n(12.0, 18.0);
    let mut ask = None;
    // what's said and the key's words: the song's name gives way in the key first, then what's said gets shorter
    let use_ = format!("Use in {}", song_part(cx.room));
    let back = "Back to the song's rig";
    let st = Type::Key.style(look::TEXT);
    let w = |s: &str| parts::key_w(&ctx, s, Mark::None);
    let only = one_tone(cx.room).map(|t| format!("Only for its \u{201c}{t}\u{201d}"));
    let only_w = only.as_ref().map_or(0.0, |k| w(k) + px(8.0));
    let room = |key: &str| b.max.x - pad - w(key) - only_w - px(8.0) - w(back) - px(12.0) - left;
    let says = [
        format!("You're trying {name}. {title} still plays its own rig."),
        format!("You're trying {name}. The song keeps its own."),
        format!("You're trying {name}."),
    ];
    let keys = [use_.as_str(), "Use in this song"];
    let (said, words) = (says.iter())
        .flat_map(|s| keys.map(|k| (s, k)))
        .find(|(s, k)| text::width(&ctx, s, st) <= room(k))
        .unwrap_or((&says[2], keys[1]));
    let kr = Rect::from_min_size(pos2(b.max.x - pad - w(words), y - 0.5 * h), vec2(w(words), h));
    // (one key of the page is amber: this, unless a name is asked for)
    let amber = if page.naming.is_some() {
        Key::Main
    } else {
        Key::Amber
    };
    let resp = page.key(cx, kr, "trial-use", words, Mark::None, amber, None, &use_);
    cx.tip(&resp, false, || {
        Tip::new(format!("{title} plays this rig from now on"))
    });
    if resp.clicked() {
        ask = Some(Ask::UseInSong(true));
    }
    let mut kr = kr;
    if let Some(k) = &only {
        kr = Rect::from_min_size(pos2(kr.min.x - px(8.0) - w(k), kr.min.y), vec2(w(k), h));
        let resp = page.key(cx, kr, "trial-one", k, Mark::None, Key::Main, None, "");
        cx.tip(&resp, false, || {
            Tip::new("The song changes sound as it goes: this changes that one, the rest stay its own")
        });
        if resp.clicked() {
            ask = Some(Ask::UseInSong(false));
        }
    }
    let kr = Rect::from_min_size(pos2(kr.min.x - px(8.0) - w(back), kr.min.y), vec2(w(back), h));
    let resp = page.key(cx, kr, "trial-back", back, Mark::None, Key::Main, None, "");
    if resp.clicked() {
        ask = Some(Ask::SongsRig);
    }
    let said = text::fit_tipped(&ctx, said, st, kr.min.x - px(12.0) - left);
    text::draw(&cx.p, &said, pos2(left, y), Align2::LEFT_CENTER, st, None);
    (ask, Rect::from_min_max(pos2(r.min.x, b.max.y + px(8.0)), r.max))
}
