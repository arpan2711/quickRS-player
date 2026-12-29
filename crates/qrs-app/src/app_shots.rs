//! The app's screenshot mode (`quickrs --screenshots DIR`): each shot's page staged, the real input kept out, the
//! note widget and the room drawn on their shots, and the next shot taken once the page is ready. Compiled only with
//! the `shots` feature (P54.13, D445); moved here from app.rs as it was.

use eframe::egui;
use egui::Event;

use super::{QuickRs, Screen};
use qrs_ui::theme;

use crate::devstatus::DevStatus;
use crate::library::View;
use crate::loading::Loading;
use crate::shots;

/// The shots of the room over a song, by what's shown.
fn room_over_song(page: shots::Page) -> Option<&'static str> {
    match page {
        shots::Page::PlayerAt(w @ ("room_song" | "room_trial")) => Some(w),
        _ => None,
    }
}

impl QuickRs {
    /// The song the Python app's screenshots open: Here Without You (else the first playable one).
    /// QUICKRS_SHOT_SONG picks another: the first song whose title contains it (any case).
    fn shot_song(&self) -> Option<usize> {
        let n = self.state.groups.len();
        let want = std::env::var("QUICKRS_SHOT_SONG").ok().map(|s| s.to_lowercase());
        (0..n)
            .find(|&g| {
                let title = self.state.song(g).display_title();
                match &want {
                    Some(w) => title.to_lowercase().contains(w.as_str()),
                    None => title.eq_ignore_ascii_case("Here Without You"),
                }
            })
            .or_else(|| (0..n).find(|&g| self.state.song(g).playable()))
    }

    /// Screenshot mode: a shot that needs songs, the library read and empty. It would wait for one for ever (and
    /// hold a build slot until the caller's timeout), so it ends here, once that has lasted a few seconds (the songs
    /// reach the app a frame or two after the scan ends).
    fn shot_no_songs(&mut self) {
        let since = *self.shot_empty_since.get_or_insert_with(std::time::Instant::now);
        if since.elapsed().as_secs() >= 5 {
            let dirs = self.state.dirs.iter().map(|d| d.display().to_string());
            eprintln!(
                "screenshots: the library has no songs (searched: {}); this shot needs one. Point QUICKRS_DATA at data \
                 whose config.json lists a folder with songs.",
                dirs.collect::<Vec<_>>().join(", ")
            );
            std::process::exit(2);
        }
    }

    pub(super) fn apply_shot(&mut self) {
        let Some(sh) = &self.shots else { return };
        let Some(i) = sh.index() else {
            // the shots are done: settings they changed go back before the config is saved
            if self.room.is_some() {
                self.close_room();
            }
            for (k, v) in std::mem::take(&mut self.shot_saved) {
                match v {
                    Some(v) => self.state.config.set(k, v),
                    None => {
                        self.state.config.remove(k);
                    }
                }
            }
            return;
        };
        if self.shot_applied == Some(i) {
            return;
        }
        let Some((page, shot_theme)) = sh.current().map(|s| (s.page, s.theme)) else {
            return;
        };
        // (the songs a "no songs at all" shot put aside are back for the next)
        if let Some((songs, dirs)) = self.shot_songs.take() {
            self.state.songs = songs;
            self.state.dirs = dirs;
            self.state.regroup();
        }
        // the library first (the first-time setup's shots: read, songs or not)
        let setup_shot = matches!(page, shots::Page::Setup(_));
        // (and the sound devices: listed on the device manager's thread since D233)
        let audio_ready = self.state.audio.as_ref().is_none_or(|a| a.ready());
        if page != shots::Page::Gallery
            && (!audio_ready || self.state.scanning() || (self.state.groups.is_empty() && !setup_shot))
        {
            if audio_ready && !self.state.scanning() {
                self.shot_no_songs();
            }
            return;
        }
        self.shot_applied = Some(i);
        if page.no_songs() {
            self.shot_songs = Some((
                std::mem::take(&mut self.state.songs),
                std::mem::take(&mut self.state.dirs),
            ));
            self.state.regroup();
        }
        if let Some(name) = self
            .shots
            .as_ref()
            .and_then(|s| s.current())
            .map(|s| s.name.clone())
        {
            crate::downloads::stage_shot(&name);
        }
        theme::set_theme(shot_theme);
        // (shots named "_ask" show an input quickRS can't tell; "_ask_toast", the words as it's plugged in)
        let name = self
            .shots
            .as_ref()
            .and_then(|s| s.current())
            .map(|s| s.name.clone())
            .unwrap_or_default();
        self.state
            .stage_unsure(name.contains("_ask"), name.contains("_ask_toast"));
        // (and names with "_noinput": nothing plugged in)
        self.state.stage_no_input(name.contains("_noinput"));
        self.setup = match page {
            shots::Page::Setup(what) => Some(crate::settings::FirstSetup::staged(what)),
            _ => None,
        };
        // the converter (P54.31): running or done made up for its shots, the real state otherwise
        let conv = match page {
            shots::Page::Settings(s) => s
                .strip_prefix("library_convert")
                .map(|r| r.trim_start_matches('_')),
            shots::Page::Setup(w) => w.strip_prefix("folders_convert").map(|_| "running"),
            _ => None,
        };
        let to = self
            .state
            .dirs
            .first()
            .map(|d| crate::convert::default_to(d))
            .unwrap_or_default();
        self.state.convert.stage(conv, &to);
        self.screen = if page == shots::Page::Gallery {
            Screen::Gallery
        } else {
            Screen::Pages
        };
        if !matches!(page, shots::Page::Settings(_)) {
            self.settings = None;
            self.backdrop.clear();
        }
        if page != shots::Page::DeviceOffer {
            self.devstatus = DevStatus::default(); // (a staged offer stays on its own shot)
        }
        self.state.rec.clear_shot(); // (a staged recording is its shot's only)
        self.state.whats_new = page == shots::Page::HomeNew; // (the card after an update: its own shot only)
        crate::home::shot_warning(page == shots::Page::HomeWarning);
        crate::home::shot_loop(page == shots::Page::HomeLoop);
        // settings the last shot changed go back; this shot's go in
        for (k, v) in std::mem::take(&mut self.shot_saved) {
            match v {
                Some(v) => self.state.config.set(k, v),
                None => {
                    self.state.config.remove(k);
                }
            }
        }
        // the sidebar back at its top with the folds as saved (50e scrolls it and opens every group, P54.20)
        self.lib.side_scroll = 0.0;
        self.lib.reread_side_folds();
        let column_tiles = serde_json::json!([["note", true], ["score", true], ["tuner", true]]);
        let board_tiles =
            serde_json::json!([["board", true], ["note", true], ["score", true], ["tuner", false]]);
        let staged: Vec<(&'static str, serde_json::Value)> = match page {
            shots::Page::PlayerBoard | shots::Page::PlayerAt("board_add") => {
                vec![("tiles", board_tiles), ("tone_v2", "board".into())]
            }
            shots::Page::PlayerAt("board_other" | "board_other_list" | "board_songs_own") => vec![
                ("tiles", board_tiles),
                ("tone_v2", "clean".into()),
                (
                    crate::tones::SONGS_OWN,
                    (page == shots::Page::PlayerAt("board_songs_own")).into(),
                ),
            ],
            shots::Page::PlayerAt(w) if w.starts_with("board_") => {
                vec![("tiles", board_tiles), ("tone_v2", "board".into())]
            }
            shots::Page::PlayerAt("tiles_scrolled") | shots::Page::PlayerAt("tile_hover") => {
                vec![("tiles", column_tiles)]
            }
            // the Teacher under the pointer (P57.13b)
            shots::Page::PlayerAt("teacher_hover") => vec![(
                "tiles",
                serde_json::json!([["note", true], ["teacher", true], ["score", true]]),
            )],
            // every tile opened (P57.18): the column shows what fits, the rest as chips
            shots::Page::PlayerAt("tiles_budget") => vec![
                (
                    "tiles",
                    serde_json::json!([
                        ["note", true],
                        ["teacher", true],
                        ["shapes", true],
                        ["score", true]
                    ]),
                ),
                ("tiles_collapsed", serde_json::json!([])),
            ],
            shots::Page::PlayerControls => vec![
                ("controls_tab", "practise".into()),
                ("tiles", serde_json::json!([["board", false]])),
            ],
            shots::Page::PlayerAt("controls_sound" | "controls_a4") => vec![
                ("controls_tab", "sound".into()),
                ("tiles", serde_json::json!([["board", false]])),
            ],
            shots::Page::PlayerAt("controls_view" | "controls_view_hw") => vec![
                ("controls_tab", "view".into()),
                ("tiles", serde_json::json!([["board", false]])),
            ],
            shots::Page::PlayerAt("neck") => vec![("note_view", "guitar".into())],
            // the Shapes tile open under the note tile (P54.30), on RS's shapes or quickRS's
            shots::Page::PlayerAt(w) if w.starts_with("shapes_") => vec![
                (
                    "tiles",
                    serde_json::json!([
                        ["board", false],
                        ["shapes", true],
                        ["note", true],
                        ["score", true],
                        ["tuner", false]
                    ]),
                ),
                (
                    crate::player::SHAPES_SOURCE,
                    if w == "shapes_quickrs" { "quickrs" } else { "rs" }.into(),
                ),
            ],
            shots::Page::PlayerAt(w)
                if w == "tiles_tuner" || w == "tuner_edit" || w.starts_with("tuner_face_") =>
            {
                vec![(
                    "tiles",
                    serde_json::json!([["tuner", true], ["score", true], ["note", false]]),
                )]
            }

            // (the Python app's player shots: its tiles, the pedalboard's off)
            p if p.is_player() => vec![("tiles", serde_json::json!([["board", false]]))],
            _ => Vec::new(),
        };
        let mut staged = staged;
        // (off until asked for, D1097)
        if matches!(page, shots::Page::PlayerAt(w) if w.contains("teacher")) {
            staged.push((crate::experimental::LEVELS, true.into()));
            staged.push((crate::experimental::TEACHER, true.into()));
        }
        for (k, v) in staged {
            self.shot_saved.push((k, self.state.config.get(k).cloned()));
            self.state.config.set(k, v);
        }
        if page == shots::Page::HomeLoop {
            // (Home writes it for the song it shows; what was there goes back after)
            let k = crate::player::LEFT_LOOP;
            self.shot_saved.push((k, self.state.config.get(k).cloned()));
        }
        if matches!(page, shots::Page::PlayerAt(w) if w.starts_with("board_") && w != "board_add") {
            // your sounds on the tile: the room's (made up when there are none); your board and the room's state
            // go back when the shots move on
            for k in ["tone_board", "room", "instrument", "input_cal"] {
                if !self.shot_saved.iter().any(|(s, _)| *s == k) {
                    self.shot_saved.push((k, self.state.config.get(k).cloned()));
                }
            }
            crate::room::stage_data(&mut self.state);
        }
        self.lib.shot_empty = page == shots::Page::Lib("empty");
        if page != shots::Page::Lib("loading") && self.loading.as_ref().is_some_and(|l| l.is_stub()) {
            self.loading = None;
        }
        if page.is_player() {
            if let Some(p) = &mut self.player {
                p.prepare_shot(&mut self.state, Some(page));
                if let shots::Page::Settings(sec) = page {
                    match &mut self.settings {
                        Some(s) => s.show(sec),
                        None => self.open_settings(sec),
                    }
                }
            } else if self.loading.is_none()
                && let Some(g) = self.shot_song()
            {
                // the song the Python app's screenshots use, in its first part (as they open it);
                // QUICKRS_SHOT_PART picks another by its key ("rhythm", "lead2", "combo": the highway compare harness)
                let arrs = &self.state.song(g).arrangements;
                let want = std::env::var("QUICKRS_SHOT_PART")
                    .ok()
                    .map(|s| s.trim().to_lowercase());
                let part = want
                    .and_then(|w| arrs.iter().find(|a| a.key == w))
                    .or_else(|| arrs.first())
                    .map(|a| a.key.clone())
                    .unwrap_or_default();
                self.open_song(g, &part);
            }
            // the room in the song's context (P37.1)
            if let (Some(what), true) = (room_over_song(page), self.player.is_some()) {
                if self.room.as_ref().is_some_and(|r| !r.song) {
                    self.close_room();
                }
                self.stage_over_song(what);
            } else if self.room.as_ref().is_some_and(|r| r.song) {
                self.close_room();
            }
            return;
        }
        if self.player.is_some() {
            self.close_player();
        }
        self.lib.picker = None;
        self.lib.menu = None;
        self.lib.text_box = None;
        self.lib.query.clear();
        // the AMP ROOM button staged on its shots only; the room on its own
        self.lib.amp.listen = Default::default();
        self.lib.amp.shot_hover = false;
        let room = |r: &crate::room::RoomView| r.song || !matches!(page, shots::Page::Room(_));
        if self.room.as_ref().is_some_and(room) {
            self.close_room();
        }
        match page {
            shots::Page::Gallery => {}
            shots::Page::Home => self.lib.view = View::Home,
            shots::Page::HomeNew | shots::Page::HomeWarning | shots::Page::HomeLoop => {
                self.lib.view = View::Home
            }
            shots::Page::HomeAmp(what) => {
                self.lib.view = View::Home;
                // E2 three cents sharp at a good level (or clipping)
                self.lib.amp.listen.stage(-19.0, 40.03, what == "hot");
                self.lib.amp.shot_hover = what == "hover";
            }
            shots::Page::Room(what) => {
                self.lib.view = View::Home;
                self.stage_room(what);
            }
            shots::Page::Setup(_) => self.lib.view = View::Home,
            shots::Page::NoteWidget(_) => self.lib.view = View::Home,
            shots::Page::DeviceOffer => {
                self.lib.view = View::Home;
                self.devstatus.stage(
                    "Guitar Interface",
                    if cfg!(windows) {
                        "audio interface (ASIO driver)"
                    } else {
                        "audio interface"
                    },
                );
            }
            shots::Page::Library => {
                self.lib.view = View::All;
                self.lib.sel = 0;
                self.lib.top = 0;
            }
            shots::Page::LibrarySelected => {
                self.lib.view = View::All;
                self.lib.sel = 3;
                self.lib.top = 0;
            }
            shots::Page::Picker => {
                // as the Python tool: "here without" searched, the first song's part picker
                self.lib.view = View::All;
                self.lib.query = "here without".into();
                self.lib.sel = 0;
                self.lib.top = 0;
                self.lib.refresh(&self.state);
                if let Some(g) = self.lib.selected() {
                    self.lib.open_picker(&self.state, g);
                }
            }
            shots::Page::Search => {
                self.lib.view = View::All;
                self.lib.query = "the".into();
                self.lib.sel = 0;
                // (from the top: a player shot before this one leaves the list scrolled to its song's row, past
                // the end of the search's few rows, and the list drew empty)
                self.lib.top = 0;
                self.lib.refresh(&self.state);
            }
            shots::Page::Lib("licks") => {
                self.stage_licks();
                self.lib.view = View::Licks;
                self.lib.sel = 0;
                self.lib.top = 0;
                self.lib.refresh(&self.state);
            }
            shots::Page::Lib(what @ ("best" | "playlist" | "side_mid")) => {
                // (side_mid: the playlist's page, the sidebar's groups open and scrolled midway, P54.20)
                let what = if what == "side_mid" {
                    for k in [
                        "side_progress",
                        "side_difficulty",
                        "side_tuning",
                        "side_techniques",
                    ] {
                        self.shot_saved.push((k, self.state.config.get(k).cloned()));
                        self.state.config.set(k, true);
                    }
                    self.lib.reread_side_folds();
                    self.lib.side_scroll = 180.0;
                    "playlist"
                } else {
                    what
                };
                // the rank badges and the Random key (P37.10): all songs by best score, or the first playlist (one
                // made up of the first few songs when there's none: the shot showed All songs, P37.4)
                if what == "playlist" && self.state.userdata.playlists.is_empty() {
                    let st = &self.state;
                    let ids: Vec<String> = (0..st.groups.len())
                        .filter(|&g| st.listed(g) && st.song(g).playable())
                        .take(8)
                        .map(|g| st.song(g).id())
                        .collect();
                    self.state.userdata.playlists.push(("Warm-ups".into(), ids));
                }
                self.lib.view = match self.state.userdata.playlists.first() {
                    Some((name, _)) if what == "playlist" => View::Playlist(name.clone()),
                    _ => View::All,
                };
                self.lib.sort = if what == "best" { 4 } else { 0 };
                self.lib.sel = 0;
                self.lib.top = 0;
                self.lib.refresh(&self.state);
            }
            shots::Page::Lib(what @ ("difficulty" | "easy")) => {
                // P37.6b (D137): all songs by difficulty, easiest first; the sidebar's Easy songs
                self.lib.view = if what == "easy" { View::Level(0) } else { View::All };
                self.lib.query.clear();
                self.lib.sort = crate::library::sort_index("difficulty");
                self.lib.sel = 0;
                self.lib.top = 0;
                self.lib.refresh(&self.state);
            }
            shots::Page::Lib("home_empty") => self.lib.view = View::Home,
            shots::Page::Lib("empty") => {
                self.lib.view = View::All;
                self.lib.query.clear();
                self.lib.refresh(&self.state);
                self.lib.items.clear(); // (no rows under the card)
            }
            shots::Page::Lib(what) => {
                self.lib.sort = 0;
                self.lib.view = if what == "fav" { View::Fav } else { View::All };
                if what != "fav" {
                    self.lib.query = "here without".into(); // (the Python tool's search is still in)
                }
                self.lib.sel = 0;
                self.lib.top = 0;
                self.lib.refresh(&self.state);
                match what {
                    "menu" => {
                        // the playlist menu over the picker, for the picker's song
                        if let Some(g) = self.lib.selected() {
                            self.lib.open_picker(&self.state, g);
                            self.lib.menu = Some(g);
                        }
                    }
                    "newpl" => {
                        self.lib.text_box = Some(crate::library::TextBox {
                            title: "New playlist name".into(),
                            text: "Sunday practice".into(),
                            verb: "Create".into(),
                            skip: None,
                            then: crate::library::TextThen::NewPlaylist { add: None },
                            field: Default::default(),
                        })
                    }
                    "loading" => {
                        if let Some(g) = self.shot_song() {
                            let title = self.state.song(g).display_title();
                            self.loading = Some(Loading::stub(&title));
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// Screenshot mode: the amp room in a state, on the data that's there: a new player's has nothing (P63.5).
    fn stage_room(&mut self, what: &'static str) {
        // (your board and the room's state go back when the shots move on)
        for k in ["tone_board", "room"] {
            if !self.shot_saved.iter().any(|(s, _)| *s == k) {
                self.shot_saved.push((k, self.state.config.get(k).cloned()));
            }
        }
        if self.room.is_none() {
            self.room = Some(crate::room::RoomView::open(&mut self.state));
        }
        if let Some(r) = &mut self.room {
            r.stage_shot(&mut self.state, what);
        }
    }

    /// Screenshot mode: the room over the song, as if somebody plays; for `room_trial` with another rig on trial (P63.7).
    fn stage_over_song(&mut self, what: &'static str) {
        if self.room.is_none() {
            // (the takes of the data it's run on, never those in the owner's Music folder)
            let dir = self.state.data.root.join("recordings");
            self.state.config.set("recordings_dir", serde_json::json!(dir));
            self.open_room();
        }
        let Some(r) = &mut self.room else { return };
        r.shot = true;
        r.listen.stage(-16.0, 45.04, false);
        if what == "room_trial"
            && r.rack.trying().is_none()
            && let Some(rig) = crate::room::bench::Picked::ready("Lead")
        {
            r.rack.try_rig(&mut self.state, rig);
        }
    }

    /// Screenshot mode: three saved licks (from the first playable songs) when the user data has none.
    fn stage_licks(&mut self) {
        if !self.state.userdata.licks.is_empty() {
            return;
        }
        let st = &mut self.state;
        let rows: Vec<usize> = (0..st.groups.len())
            .filter(|&g| st.listed(g) && st.song(g).playable())
            .take(3)
            .collect();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        let staged = [
            ("Chorus", (29, 31), 61.2, 72.4),
            ("Solo", (45, 48), 118.0, 131.5),
            ("Intro", (1, 4), 0.8, 9.6),
        ];
        for (n, &g) in rows.iter().enumerate() {
            let (sec, bars, a, b) = staged[n];
            let e = st.song(g).clone();
            let Some(part) = e.arrangements.first() else {
                continue;
            };
            let sections = vec![sec.to_string()];
            st.userdata.add_lick(qrs_library::Lick {
                song: e.id(),
                canonical: st.groups[g].canonical.clone(),
                part: part.name.clone(),
                part_key: part.key.clone(),
                start: a,
                end: b,
                title: e.display_title(),
                artist: e.artist.clone(),
                tuning: part.tuning.clone(),
                name: qrs_library::Lick::auto_name(&sections, Some(bars), a),
                sections,
                bars: Some(bars),
                saved: now - 3600.0 * 26.0 * (2 - n) as f64,
                other: Default::default(),
            });
        }
    }

    /// Screenshot mode: the real mouse and keyboard don't reach the app (a shot shows only what it stages); the
    /// shots of something under the pointer get a pointer there.
    pub(super) fn shot_input(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let Some((page, pointer)) = self
            .shots
            .as_ref()
            .and_then(|s| s.current())
            .map(|s| (s.page, s.pointer))
        else {
            return;
        };
        raw_input.events.retain(|e| {
            !matches!(
                e,
                Event::PointerMoved(_)
                    | Event::PointerButton { .. }
                    | Event::PointerGone
                    | Event::MouseWheel { .. }
                    | Event::MouseMoved(_)
                    | Event::Key { .. }
                    | Event::Text(_)
            )
        });
        let s = qrs_ui::units::scale() as f32;
        let at = match pointer {
            Some((x, y, _)) if s > 0.0 => Some(egui::pos2(x / s, y / s)),
            _ => self
                .player
                .as_ref()
                .and_then(|p| p.shot_pointer(page))
                .or_else(|| self.room.as_ref().and_then(|r| r.shot_pointer(page))),
        };
        let down = pointer.is_some_and(|p| p.2);
        if self.shot_pressed && !down {
            // let go away from the control (no click)
            let away = egui::pos2(-100.0, -100.0);
            raw_input.events.push(Event::PointerMoved(away));
            raw_input.events.push(Event::PointerButton {
                pos: away,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
            self.shot_pressed = false;
        }
        raw_input.events.push(match at {
            Some(pos) => Event::PointerMoved(pos),
            None => Event::PointerGone,
        });
        if down
            && !self.shot_pressed
            && let Some(pos) = at
        {
            raw_input.events.push(Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            });
            self.shot_pressed = true;
        }
    }

    /// Screenshot mode: the note widget drawn on its shots (outside them it's a window of its own).
    pub(super) fn notewidget_shot(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let Some(shots::Page::NoteWidget(stage)) =
            self.shots.as_ref().and_then(|s| s.current()).map(|s| s.page)
        else {
            return;
        };
        let at = egui::pos2(rect.max.x - 272.0 - 40.0, rect.min.y + 110.0);
        // (on a layer of its own, as the window of its own it is outside the shots: the layout checker doesn't
        // take it for text over Home's, P54.15)
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("notewidget-shot"));
        let own = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(ui.max_rect()));
        crate::notewidget::lock(&self.notewidget).preview(
            &own,
            egui::Rect::from_min_size(at, egui::vec2(272.0, 196.0)),
            crate::notewidget::Stage::from_name(stage),
        );
    }

    /// Screenshot mode, after the frame: the room over the song for its shots, drive mode's step, and the shots'
    /// own (the next shot once the page is ready).
    pub(super) fn shots_after_frame(&mut self, ctx: &egui::Context) {
        // (the room in a song's context, once the song has loaded: P37.1)
        let cur = self.shots.as_ref().and_then(|s| s.current().map(|s| s.page));
        if let Some(what) = cur.and_then(room_over_song)
            && self.player.is_some()
            && self.loading.is_none()
            && self.room.as_ref().is_none_or(|r| !r.song)
        {
            if self.room.is_some() {
                self.close_room(); // (the room on its own, from the shots before)
            }
            self.stage_over_song(what);
        }
        if let Some(d) = &self.driver {
            d.after(ctx);
        }
        if let Some(sh) = &mut self.shots {
            // pages wait for the library (and the player for its song), and for the sound devices (D233)
            let audio_ready = self.state.audio.as_ref().is_none_or(|a| a.ready());
            let ready = audio_ready
                && match sh.current().map(|s| s.page) {
                    Some(shots::Page::Gallery) => true,
                    Some(shots::Page::Setup(_)) => !self.state.scanning() && self.player.is_none(),
                    Some(p) if p.no_songs() => self.player.is_none(),
                    Some(p) if p.is_player() => self.player.is_some() && self.loading.is_none(),
                    _ => !self.state.scanning() && !self.state.groups.is_empty() && self.player.is_none(),
                };
            sh.step(ctx, ready);
        }
    }
}
