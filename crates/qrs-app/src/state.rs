//! What every screen shares: the data folder, config.json and userdata.json, the keys, the library (scanned in the
//! background, grouped into one row per song), the covers, the audio engine and the previewer.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use eframe::egui;
use qrs_audio::devices::rank::InputKind;
use qrs_audio::{Audio, AudioPrefs};
use qrs_formats::Keys;
use qrs_library::{Config, DataDir, Group, Library, Prefer, SongEntry, UserData, config, group};
use qrs_ui::theme::{self, ThemeName};

use crate::calibrate::Kind;
use crate::covers::Covers;
use crate::preview::Previewer;

/// How the app uses sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioMode {
    /// The sound devices (the normal app).
    Devices,
    /// The engine running on no devices: the silent timer, no input. Nothing is heard.
    Silent,
    /// Screenshot mode: the engine on the stand-in guitar (the Python screenshot tool's: a steady Eb3 on "NUX Audio
    /// (ASIO)"), heard by no one. Otherwise as with real devices, so the shots show what a connected guitar shows.
    Shots,
    /// No engine at all.
    Off,
}

/// Whose "hear your guitar" setting an input uses. Monitoring is on by default only for an input known to be a
/// guitar's: a guess must never switch it on (a laptop's own mic would feed back, D940).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Monitor {
    /// A guitar input: config.json `monitor`, on at first.
    Guitar,
    /// A microphone: `monitor_mic`, off at first.
    Mic,
    /// Not known (by its device id): `monitor_by_input`, off at first.
    Unsure(String),
}

impl Monitor {
    /// For a device of this kind; `said`: what you told quickRS it is (Auto: nothing).
    fn of(kind: InputKind, said: Kind, id: String) -> Monitor {
        match (said, kind) {
            (Kind::Mic, _) | (Kind::Auto, InputKind::Microphone) => Monitor::Mic,
            (Kind::Auto, InputKind::Other | InputKind::SystemDefault | InputKind::Virtual) => {
                Monitor::Unsure(id)
            }
            _ => Monitor::Guitar,
        }
    }

    fn on(&self, cfg: &Config) -> bool {
        match self {
            Monitor::Guitar => cfg.bool("monitor", true),
            Monitor::Mic => cfg.bool("monitor_mic", false),
            Monitor::Unsure(id) => cfg
                .get(MONITOR_BY_INPUT)
                .and_then(|m| m.get(id))
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        }
    }

    fn set(&self, cfg: &mut Config, on: bool) {
        match self {
            Monitor::Guitar => cfg.set("monitor", on),
            Monitor::Mic => cfg.set("monitor_mic", on),
            Monitor::Unsure(id) => {
                let mut m = cfg
                    .get(MONITOR_BY_INPUT)
                    .and_then(|v| v.as_object())
                    .cloned()
                    .unwrap_or_default();
                m.insert(id.clone(), on.into());
                cfg.set(MONITOR_BY_INPUT, serde_json::Value::Object(m));
            }
        }
    }
}

pub const MONITOR_BY_INPUT: &str = "monitor_by_input";

pub struct AppState {
    pub ctx: egui::Context,
    pub data: DataDir,
    pub config: Config,
    pub userdata: UserData,
    pub keys: Keys,
    /// What the key lookup found, and the files it looks at (watched: songs are read again when keys arrive).
    pub key_state: crate::keyfile::KeyState,
    pub key_files: Vec<PathBuf>,
    key_watch: Arc<std::sync::atomic::AtomicBool>,
    /// "Find my keys" (P54.2): a search of the RS tools installed here, run by itself once while there are no keys.
    pub key_find: crate::keyfile::KeyFind,
    /// The converter (P54.31): psarc songs made into feedpaks on a thread; its folder joins the library when done.
    pub convert: crate::convert::Converter,
    /// A scan asked for while one was running (folders or keys changed): started when it's done.
    scan_pending: bool,
    /// There was no config.json at the start (the first run: the first-time setup opens, P23.14).
    pub first_run: bool,
    /// Home shows "run the setup again?" this start: an update to this version (P37.15, `whatsnew`).
    pub whats_new: bool,
    pub library: Arc<Library>,
    /// The folders scanned (the configured ones, plus a feedpak folder next to a dlc folder).
    pub dirs: Vec<PathBuf>,
    pub songs: Arc<Vec<SongEntry>>,
    pub groups: Vec<Group>,
    /// How many times `groups` has been rebuilt, and the last few rebuilds' maps from the rows before to the rows
    /// after (by song file): a view holding a row number across one finds the row again with `follow`.
    pub regroups: u64,
    moves: std::collections::VecDeque<Vec<Option<usize>>>,
    /// Songs from files dropped on the window that aren't in the library folders (listed for this session).
    loose: Vec<SongEntry>,
    /// The input the input profile last applied, and whose monitoring it was (see `input_profile`).
    monitor_applied: Option<(Option<String>, Monitor)>,
    /// Screenshots: the stand-in input is one quickRS can't tell (`stage_unsure`).
    #[cfg(feature = "shots")]
    shot_unsure: bool,
    /// Screenshots: the preferences from before `stage_no_input` took the input away.
    #[cfg(feature = "shots")]
    shot_no_input: Option<AudioPrefs>,
    lib_version: u64,
    /// The library was scanning last frame (to see a scan end).
    was_scanning: bool,
    /// Bumped whenever `groups` or the user data change (views cache what they count against it).
    pub version: u64,
    pub covers: Covers,
    pub audio: Option<Audio>,
    pub audio_mode: AudioMode,
    pub previewer: Previewer,
    pub toast: Option<(String, Instant)>,
    /// Recording what you hear (P23.9): one recorder for the song player and the amp room.
    pub rec: crate::recording::Recording,
    /// The loop takes being written, and where the last one kept went.
    pub takes: crate::takesave::Takes,
    /// Checks for a newer release, and installs it (P20.1, D36).
    pub updater: crate::update::Updater,
    /// The open song's part: its tuning (offsets per string), capo and whether it's a bass part (P54.39d: the
    /// guitar setup's open strings follow it). None with no song open.
    pub song_tuning: Option<(Vec<i32>, i32, bool)>,
}

impl AppState {
    /// `audio`: the sound devices, or the engine on no devices (silent: screenshots, tests at night).
    pub fn new(ctx: &egui::Context, audio_mode: AudioMode) -> AppState {
        let audio = audio_mode;
        let data = DataDir::locate();
        crate::applog::init(data.cache());
        // the first start: the Python app's settings, scores, keys and covers (P8.2)
        let migrated = if qrs_library::migrate::is_fresh(&data) {
            let exe = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()));
            qrs_library::migrate::find_python_app(exe.as_deref())
                .and_then(|from| qrs_library::migrate::migrate(&from, &data).ok())
                .filter(|r| !r.copied.is_empty() || r.covers > 0)
        } else {
            None
        };
        let first_run = !data.config().is_file();
        // reviews.json read on a thread from now (Home's Carry on card asks for it soon: P54.39c, D591)
        crate::player::history::preload(&data.root.join("reviews.json"));
        let mut config = Config::load(data.config());
        // a new version's first start: the user's files as the old version left them (P54.39c, D594; Update now
        // made one already, before swapping: not twice)
        backup_on_new_version(&data, &config);
        // config.json's schema version (P54.39c, D604): later default changes are steps in `CONFIG_STEPS`
        if first_run {
            config.stamp(CONFIG_STEPS); // (kept with the config whenever it's first saved)
        } else if config.unreadable.is_none() && config.migrate(CONFIG_STEPS) {
            let _ = config.save();
        }
        // the note widget (P54.6, D222) and its HEAT strip (P54.25, D408) became off by default: a config.json from
        // before keeps what it had
        if crate::notewidget::keep_note_widget(&mut config, first_run) {
            let _ = config.save();
        }
        // (round 3: a new install starts with the song a little under the guitar; knobs anybody has stay)
        crate::volume::new_install(&mut config, first_run);
        // the Python app's sound devices, as quickRS's choice (once)
        if config.get("audio").is_none()
            && let Some(prefs) = python_audio_prefs(&config)
        {
            config.set("audio", serde_json::to_value(&prefs).unwrap_or_default());
            let _ = config.save();
        }
        let userdata = UserData::load(data.userdata());
        // the first start of the day: a copy of the user's files, on a thread (P54.39c, D594)
        daily_backup(&data);
        // a settings file that's there but couldn't be read (locked by OneDrive, an antivirus or a backup tool): it
        // isn't saved over this session; say so, or changes would vanish without a word (P54.1)
        let unreadable: Vec<String> = [
            ("config.json", &config.unreadable),
            ("userdata.json", &userdata.unreadable),
        ]
        .into_iter()
        .filter_map(|(name, why)| why.as_ref().map(|w| format!("{name} ({w})")))
        .collect();
        for u in &unreadable {
            crate::applog::write(&format!("couldn't read {u}: not saved over this session"));
        }
        let key_files = crate::keyfile::candidates(&data.root, &exe_dirs());
        let (keys, key_state) = crate::keyfile::load(&key_files);
        log_keys(&key_state);
        let key_watch = {
            let ctx = ctx.clone();
            crate::keyfile::watch(key_files.clone(), move || ctx.request_repaint())
        };
        theme::set_theme(ThemeName::parse(&config.str("theme", "midnight")));
        theme::set_string_colors(config.bool("string_colors", false));
        crate::player::set_from_capo(config.bool("frets_from_capo", true));
        crate::player::hints::set_fingers(config.bool(crate::player::hints::FINGERS_KEY, true));
        apply_text_size(&config);
        let dirs = config.scan_dirs();
        let library = Library::new();
        library.start_scan(keys.clone(), dirs.clone(), data.index());
        // screenshots and drive mode without its own audio: no real device is even listed (D900)
        if audio == AudioMode::Shots {
            qrs_audio::backend::only_null();
        }
        let audio = (audio != AudioMode::Off).then(|| {
            let prefs: AudioPrefs = if audio == AudioMode::Silent {
                AudioPrefs {
                    input: qrs_audio::Choice::Off,
                    output: qrs_audio::Choice::Off,
                    use_rs_setup: false,
                    ..Default::default()
                }
            } else if audio == AudioMode::Shots {
                use qrs_audio::backend::{Backend, null};
                null::enable_stand_in();
                let stand_in = qrs_audio::DevicePref {
                    backend: Backend::Null,
                    id: null::STAND_IN.into(),
                    name: null::stand_in_name(),
                };
                AudioPrefs {
                    input: qrs_audio::Choice::Device(stand_in.clone()),
                    channel: Some(0),
                    output: qrs_audio::Choice::Device(stand_in),
                    use_rs_setup: false,
                    ..Default::default()
                }
            } else {
                config
                    .get("audio")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default()
            };
            // (RS's own setup is found next to its dlc folder, searched for songs or not)
            let mut setup_dirs = dirs.clone();
            setup_dirs.extend(config::rs_dlc_dirs());
            let a = Audio::start(prefs, setup_dirs);
            a.engine.set_song_gain(config.f64("volume", 0.8) as f32);
            a.engine.set_guitar_gain(config.f64("guitar_volume", 0.8) as f32);
            a.engine
                .set_master_gain(config.f64(crate::volume::MASTER_KEY, 1.0) as f32);
            // a pitch shift keeps the song's formants unless config.json says `"pitch_formants": false` (P58.4,
            // D803: there to compare by ear)
            qrs_audio::stretch::set_keep_formants(config.bool(PITCH_FORMANTS_KEY, true));
            // (off until the input is known, `input_profile`: it may be a microphone)
            a.engine.set_monitor(false);
            a.engine.set_tone(crate::tones::current(&config));
            a
        });
        let mut previewer = Previewer::new(audio.as_ref().map(|a| a.engine.clone()), keys.clone());
        if audio_mode == AudioMode::Shots {
            previewer.held = Some((9.0, 30.0));
        }
        let covers = Covers::new(ctx.clone(), data.art(), keys.clone());
        // a newer release? (in the background, at most once a day; not in the test and screenshot modes)
        let mut updater = crate::update::Updater::new(Some(ctx.clone()));
        if audio_mode == AudioMode::Devices {
            updater.auto_check(&mut config);
        }
        let takes = crate::takesave::Takes::new(ctx, &data);
        AppState {
            ctx: ctx.clone(),
            data,
            config,
            userdata,
            keys,
            key_state,
            key_files,
            key_watch,
            key_find: Default::default(),
            convert: Default::default(),
            scan_pending: false,
            first_run,
            whats_new: false,
            library,
            dirs,
            songs: Arc::new(Vec::new()),
            groups: Vec::new(),
            regroups: 0,
            moves: Default::default(),
            loose: Vec::new(),
            monitor_applied: None,
            #[cfg(feature = "shots")]
            shot_unsure: false,
            #[cfg(feature = "shots")]
            shot_no_input: None,
            lib_version: u64::MAX,
            was_scanning: false,
            version: 0,
            covers,
            audio,
            audio_mode,
            previewer,
            rec: Default::default(),
            takes,
            toast: if unreadable.is_empty() {
                migrated.map(|r| {
                    (
                        format!("Brought over {} from the Python app", r.summary()),
                        Instant::now(),
                    )
                })
            } else {
                Some((
                    format!(
                        "Couldn't read {} (in use by another program?). Changes won't be saved until quickRS restarts",
                        unreadable
                            .iter()
                            .map(|u| u.split(' ').next().unwrap_or_default())
                            .collect::<Vec<_>>()
                            .join(" and ")
                    ),
                    Instant::now(),
                ))
            },
            updater,
            song_tuning: None,
        }
    }

    /// Tests: a state on a scratch data folder with one song in its library (no scan, no devices, no engine: the
    /// caller gives the player an engine on the null devices). Never the owner's data.
    #[cfg(test)]
    pub fn for_test(ctx: &egui::Context, root: PathBuf, entry: SongEntry) -> AppState {
        let data = DataDir::at(root);
        let config = Config::load(data.config());
        let userdata = UserData::load(data.userdata());
        let keys = Keys::default();
        let canonical = format!("{}|{}", entry.artist, entry.title).to_lowercase();
        let takes = crate::takesave::Takes::new(ctx, &data);
        AppState {
            ctx: ctx.clone(),
            config,
            userdata,
            keys: keys.clone(),
            key_state: crate::keyfile::KeyState::Missing,
            key_files: Vec::new(),
            key_watch: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            key_find: Default::default(),
            convert: Default::default(),
            scan_pending: false,
            first_run: false,
            whats_new: false,
            library: Library::new(),
            dirs: Vec::new(),
            songs: Arc::new(vec![entry]),
            groups: vec![Group {
                members: vec![0],
                preferred: 0,
                canonical,
            }],
            regroups: 0,
            moves: Default::default(),
            loose: Vec::new(),
            monitor_applied: None,
            #[cfg(feature = "shots")]
            shot_unsure: false,
            #[cfg(feature = "shots")]
            shot_no_input: None,
            lib_version: u64::MAX,
            was_scanning: false,
            version: 0,
            covers: Covers::new(ctx.clone(), data.art(), keys.clone()),
            audio: None,
            audio_mode: AudioMode::Off,
            previewer: Previewer::new(None, keys),
            toast: None,
            rec: Default::default(),
            takes,
            updater: crate::update::Updater::new(None),
            song_tuning: None,
            data,
        }
    }

    pub fn prefer(&self) -> Prefer {
        Prefer::parse(&self.config.str("prefer", "")).unwrap_or(if self.keys.psarc.is_some() {
            Prefer::Psarc
        } else {
            Prefer::Feedpak
        })
    }

    /// Pick up a new song list from the scan (call once a frame).
    pub fn refresh(&mut self) {
        self.input_profile();
        // (several at once, as a damaged userdata.json and reviews.json: one toast, so none hides another)
        let notes = file_notes(&self.data);
        if !notes.is_empty() {
            self.say(notes.join("  ·  "));
        }
        if self.key_watch.swap(false, Ordering::AcqRel) {
            self.reload_keys();
        }
        self.key_find_step();
        self.convert_step();
        if self.scan_pending && !self.scanning() {
            self.scan_pending = false;
            self.library
                .start_scan(self.keys.clone(), self.dirs.clone(), self.data.index());
        }
        if self.scanning() {
            // the scan runs on its own threads: keep looking until it's done (pages may be idle meanwhile)
            self.ctx
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        // (the scan bumps the version before `scanning` comes down, so the songs below are the finished scan's)
        let scanning = self.scanning();
        let scan_ended = self.was_scanning && !scanning;
        self.was_scanning = scanning;
        let v = self.library.version.load(Ordering::Acquire);
        if v != self.lib_version {
            self.ctx.request_repaint();
            self.lib_version = v;
            let old = self.songs.clone();
            self.songs = self.library.snapshot();
            if !self.loose.is_empty() {
                let mut all = (*self.songs).clone();
                for e in &self.loose {
                    if !all.iter().any(|x| x.path == e.path && x.song_key == e.song_key) {
                        all.push(e.clone());
                    }
                }
                self.songs = Arc::new(all);
            }
            self.set_groups(old);
        }
        for f in self.library.take_skipped() {
            let name = std::path::Path::new(&f)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or(f.clone());
            self.say_error(format!(
                "Skipped {name}: quickRS stopped twice while reading it (F5 tries it again)"
            ));
        }
        if scan_ended {
            self.prune_covers();
            self.recover_ids();
        }
    }

    /// After a scan, the cached covers of songs no longer in the library go (P54.4), off this thread. While a
    /// library folder is missing (a drive unplugged: its songs are only away) only covers unused for
    /// `PRUNE_MISSING_AGE` go (P54.39c, D603: one dead folder in the list stopped pruning for good). Not when the
    /// list is empty.
    fn prune_covers(&self) {
        // (nor after a scan that panicked part-way: its list may be partial, P54.13)
        if self.songs.is_empty() || !self.library.complete.load(Ordering::Acquire) {
            return;
        }
        let min_age = (!self.dirs.iter().all(|d| d.is_dir())).then_some(PRUNE_MISSING_AGE);
        let (songs, cache) = (
            self.songs.clone(),
            qrs_library::art::ArtCache::new(self.data.art()),
        );
        let _ = std::thread::Builder::new()
            .name("covers-prune".into())
            .spawn(move || {
                let ids: Vec<String> = songs.iter().map(|e| e.id()).collect();
                let n = cache.prune_older(ids.iter().map(String::as_str), min_age);
                if n > 0 {
                    crate::applog::write(&format!(
                        "covers: {n} cached covers of songs no longer in the library deleted"
                    ));
                }
            });
    }

    /// After a complete scan: history kept under file names that changed found again (P54.39c, D600:
    /// `UserData::recover_ids`), said in the log.
    fn recover_ids(&mut self) {
        if self.songs.is_empty() || !self.library.complete.load(Ordering::Acquire) {
            return;
        }
        let mut songs: Vec<(String, String, String)> = Vec::new();
        for g in &self.groups {
            for &m in &g.members {
                let e = &self.songs[m];
                songs.push((e.id(), g.canonical.clone(), e.song_key.clone()));
            }
        }
        let n = self.userdata.recover_ids(&songs);
        if n > 0 {
            crate::applog::write(&format!(
                "library: {n} song ids with history linked to their songs (renamed files)"
            ));
            self.version += 1;
        }
    }

    /// The guitar input is a microphone (an acoustic guitar played to a webcam or laptop mic, RS's
    /// "microphone" mode, PLAN.md section 4.1): as you set the input's kind (Settings > Audio, D33), else by the
    /// device's kind.
    /// What the input now listening plays (P32.1): a guitar unless Settings > Audio says bass.
    pub fn instrument(&self) -> qrs_analysis::instrument::Instrument {
        crate::calibrate::instrument(self)
    }

    pub fn mic_input(&self) -> bool {
        use crate::calibrate::{self, Kind};
        let device = || {
            self.audio
                .as_ref()
                .and_then(|a| a.plan().input)
                .is_some_and(|i| i.kind == qrs_audio::devices::rank::InputKind::Microphone)
        };
        match calibrate::current_input(self).map(|(id, _)| calibrate::load(&self.config, &id).kind) {
            Some(Kind::Mic) => true,
            Some(Kind::Dry | Kind::Modeller) => false,
            _ => device(),
        }
    }

    /// quickRS can't tell what the input is, and you haven't said (D940).
    pub fn input_unsure(&self) -> bool {
        matches!(self.monitor_slot(), Monitor::Unsure(_))
    }

    /// Screenshots: take the stand-in for an input quickRS can't tell (no device is opened: it stays the stand-in),
    /// or stop. With `toast`, the next look says why you can't hear it, as when such an input is plugged in.
    #[cfg(feature = "shots")]
    pub fn stage_unsure(&mut self, on: bool, toast: bool) {
        if self.shot_unsure == on && !toast {
            return;
        }
        self.shot_unsure = on;
        self.monitor_applied = None;
        if !toast {
            // (looked at now, so no toast lies over the page)
            self.input_profile();
            self.toast = None;
        }
    }

    /// Screenshots: the stand-in input unplugged (the output stays), or back.
    #[cfg(feature = "shots")]
    pub fn stage_no_input(&mut self, on: bool) {
        let Some(a) = &self.audio else { return };
        match (on, self.shot_no_input.take()) {
            (true, None) => {
                let was = a.prefs();
                a.set_prefs(AudioPrefs {
                    input: qrs_audio::Choice::Off,
                    ..was.clone()
                });
                self.shot_no_input = Some(was);
            }
            (true, was) => self.shot_no_input = was,
            (false, Some(was)) => a.set_prefs(was),
            (false, None) => {}
        }
    }

    fn monitor_slot(&self) -> Monitor {
        #[cfg(feature = "shots")]
        if self.shot_unsure {
            return Monitor::Unsure("shot".into());
        }
        // (all from the plan's device: the engine's status lags it by a moment when the input changes)
        match self.audio.as_ref().and_then(|a| a.plan().input) {
            Some(i) => {
                let id = format!("{:?}:{}", i.device.id.backend, i.device.id.id);
                let said = crate::calibrate::load(&self.config, &id).kind;
                Monitor::of(i.kind, said, id)
            }
            None => Monitor::Guitar,
        }
    }

    /// Whether you hear the input, as saved (or its default).
    pub fn monitor_on(&self) -> bool {
        self.monitor_slot().on(&self.config)
    }

    /// Save that you want to hear this input, or not.
    pub fn set_monitor_choice(&mut self, on: bool) {
        self.monitor_slot().set(&mut self.config, on);
    }

    /// M, Settings' key and the room's message: Hear guitar on or off, by your own choice (D957: nothing else turns
    /// it on). Returns what to say.
    pub fn toggle_monitor(&mut self, engine: &qrs_audio::Engine) -> String {
        let on = !engine.monitor();
        engine.set_monitor(on);
        self.set_monitor_choice(on);
        let inst = self.instrument();
        if on {
            format!("Hearing your {}", inst.noun())
        } else {
            format!("{} sound off", inst.noun_cap())
        }
    }

    /// When the input changes: its monitoring, and how loud a pluck must be (a mic hears the room too).
    fn input_profile(&mut self) {
        // (not before the devices are listed, on the device manager's thread since P54.8: the first look must see
        // the real input, or a microphone is "new" at every start and its toast shows, P54.13)
        if self.audio.as_ref().is_some_and(|a| !a.ready()) {
            return;
        }
        // (another device applies again even in the same slot: the engine mutes one it wasn't told about, P61.9b)
        let device = self.audio.as_ref().and_then(|a| a.plan().input);
        let device = device.map(|i| format!("{:?}:{}", i.device.id.backend, i.device.id.id));
        let slot = self.monitor_slot();
        let now = (device, slot.clone());
        if self.monitor_applied.as_ref() == Some(&now) {
            return;
        }
        let was = self.monitor_applied.replace(now).map(|w| w.1);
        if let Some(a) = &self.audio {
            a.engine.set_monitor(slot.on(&self.config));
        }
        crate::calibrate::apply(self); // (the pluck threshold: this input's, else a mic's or a guitar's)
        match slot {
            Monitor::Mic if was.as_ref().is_some_and(|w| *w != Monitor::Mic) => {
                self.say("A microphone is the input: hearing it through the speakers is off (M turns it on)");
            }
            // (no sound without a reason on screen)
            Monitor::Unsure(_) if !slot.on(&self.config) => {
                self.say("What's plugged in? Say in Settings \u{203a} Sound, and you'll hear it");
            }
            _ => {}
        }
    }

    /// Tests: a new song list, taken in as `refresh` takes a finished scan's.
    #[cfg(test)]
    pub fn set_songs_for_test(&mut self, songs: Vec<SongEntry>) {
        let old = std::mem::replace(&mut self.songs, Arc::new(songs));
        self.set_groups(old);
    }

    /// Group the songs again (after the psarc / feedpak preference changed).
    pub fn regroup(&mut self) {
        self.set_groups(self.songs.clone());
    }

    /// Rebuild the rows from `songs` (it was `old`), keeping the map from the old rows to the new.
    fn set_groups(&mut self, old: Arc<Vec<SongEntry>>) {
        let groups = group(&self.songs, self.prefer());
        let mut row: HashMap<(&str, &str), usize> = HashMap::new();
        for (g, grp) in groups.iter().enumerate() {
            for &i in &grp.members {
                let e = &self.songs[i];
                row.insert((e.path.as_str(), e.song_key.as_str()), g);
            }
        }
        let moved = self
            .groups
            .iter()
            .map(|grp| {
                let e = old.get(grp.preferred)?;
                row.get(&(e.path.as_str(), e.song_key.as_str())).copied()
            })
            .collect();
        self.groups = groups;
        if self.moves.len() == 16 {
            self.moves.pop_front();
        }
        self.moves.push_back(moved);
        self.regroups += 1;
        self.version += 1;
    }

    /// Row `g` of the rows as they were after rebuild `since` (a `regroups` value), in today's rows; None when its
    /// song has gone (or the map is too old to say).
    pub fn follow(&self, g: usize, since: u64) -> Option<usize> {
        let back = self.regroups.checked_sub(since)? as usize;
        if back > self.moves.len() {
            return None;
        }
        let mut g = g;
        for m in self.moves.range(self.moves.len() - back..) {
            g = (*m.get(g)?)?;
        }
        Some(g)
    }

    /// Read the song folders again from scratch (F5).
    pub fn rescan(&self) {
        self.library
            .rescan(self.keys.clone(), self.dirs.clone(), self.data.index());
    }

    /// A song file dropped on the window: its row (added for this session when it isn't in the library).
    pub fn add_dropped(&mut self, path: &std::path::Path) -> Result<usize, String> {
        let key = path.to_string_lossy().into_owned();
        let row_of = |st: &AppState, i: usize| st.groups.iter().position(|g| g.members.contains(&i));
        if let Some(i) = self.songs.iter().position(|e| e.path == key)
            && let Some(g) = row_of(self, i)
        {
            return Ok(g);
        }
        let entries = qrs_library::scan::read_entries(path, &self.keys);
        let Some(first) = entries.first() else {
            return Err("not a song file".into());
        };
        if !first.error.is_empty() && !first.needs_keys {
            return Err(first.error.clone());
        }
        self.loose.extend(entries.iter().cloned());
        let start = self.songs.len();
        let mut all = (*self.songs).clone();
        all.extend(entries);
        self.songs = Arc::new(all);
        self.regroup();
        row_of(self, start).ok_or_else(|| "couldn't list it".into())
    }

    /// A folder of songs added to the library for good (Settings > Library's Add folder, the first-time setup, or dropped on
    /// the window): saved in config.json's library_dirs, and read now.
    pub fn add_folder(&mut self, dir: &std::path::Path) -> Result<String, String> {
        if self.dirs.iter().any(|d| config::same_dir(d, dir)) {
            return Ok(format!("{} is already in the library", dir.display()));
        }
        // (folders are searched all the way down; a dlc folder is still added, for the songs.psarc beside it)
        let dlc = dir
            .file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("dlc"));
        if let Some(outer) = self.dirs.iter().find(|d| !dlc && config::dir_inside(dir, d)) {
            return Ok(format!(
                "{} is inside {}, which is already in the library: its songs are listed from there",
                dir.display(),
                outer.display()
            ));
        }
        let inner: Vec<String> = self
            .dirs
            .iter()
            .filter(|d| config::dir_inside(d, dir))
            .map(|d| d.display().to_string())
            .collect();
        self.config.add_dir(dir);
        self.config
            .save_now()
            .map_err(|e| format!("couldn't save config.json: {e}"))?;
        self.apply_dirs();
        let holds = if inner.is_empty() {
            String::new()
        } else {
            format!(
                " (it contains {}, already there: each song is listed once)",
                inner.join(", ")
            )
        };
        Ok(format!(
            "Added {} to the library{holds}: reading its songs",
            dir.display()
        ))
    }

    /// A folder taken out of the library (Settings > Library's Remove); its songs go from the list.
    pub fn remove_folder(&mut self, dir: &std::path::Path) -> Result<String, String> {
        self.config.remove_dir(dir);
        self.config
            .save_now()
            .map_err(|e| format!("couldn't save config.json: {e}"))?;
        self.apply_dirs();
        Ok(format!("Removed {} from the library", dir.display()))
    }

    /// Search RS's own dlc folder for songs, or not (feedpaks only).
    pub fn set_search_dlc(&mut self, on: bool) {
        self.config.set(config::SEARCH_RS_DLC, on);
        self.save_config();
        self.apply_dirs();
    }

    /// The folders to scan worked out again from config.json, and read.
    fn apply_dirs(&mut self) {
        self.dirs = self.config.scan_dirs();
        self.scan_soon();
    }

    /// Read the song folders (what changed, and songs waiting for keys) as soon as no scan is running.
    pub fn scan_soon(&mut self) {
        if self.scanning() {
            self.scan_pending = true;
        } else {
            self.library
                .start_scan(self.keys.clone(), self.dirs.clone(), self.data.index());
        }
        self.ctx.request_repaint();
    }

    /// Look for the keys again (a keys file appeared or changed, or keys were saved in Settings). New keys go to
    /// the covers and previews, and songs that needed them are read again.
    pub fn reload_keys(&mut self) {
        let (keys, state) = crate::keyfile::load(&self.key_files);
        let changed = !keys.same_keys(&self.keys);
        if state != self.key_state {
            log_keys(&state);
        }
        self.key_state = state;
        if !changed {
            return;
        }
        let reread = crate::keyfile::needs_reread(&self.keys, &keys, &self.songs);
        self.keys = keys;
        self.covers.set_keys(self.keys.clone());
        self.previewer.set_keys(self.keys.clone());
        if reread {
            // songs dropped on the window this session that needed keys
            let waiting: Vec<String> = self
                .loose
                .iter()
                .filter(|e| e.needs_keys)
                .map(|e| e.path.clone())
                .collect();
            for path in waiting {
                let fresh = qrs_library::scan::read_entries(std::path::Path::new(&path), &self.keys);
                self.loose.retain(|e| e.path != path);
                self.loose.extend(fresh);
            }
            self.scan_soon();
            self.say("RS keys found: reading the psarc songs again");
        }
    }

    /// Look for RS's keys in the RS tools installed here (`files`: in those only, a file picked), off the UI thread;
    /// what's found is saved as keys.json (`key_find_step`).
    pub fn find_keys(&mut self, files: Option<Vec<PathBuf>>, silent: bool) {
        let ctx = self.ctx.clone();
        let mut dirs = self.dirs.clone();
        for d in self.config.added_dirs() {
            if !dirs.contains(&d) {
                dirs.push(d);
            }
        }
        self.key_find
            .start(dirs, files, silent, move || ctx.request_repaint());
    }

    /// The key search: started by itself once while there are no keys and it's the first start or songs wait for
    /// keys (only in the real app: not in the test and screenshot modes); its result saved and said.
    fn key_find_step(&mut self) {
        if !self.key_find.tried
            && self.audio_mode == AudioMode::Devices
            && self.key_state == crate::keyfile::KeyState::Missing
            && (self.first_run || self.songs.iter().any(|s| s.needs_keys))
        {
            self.key_find.tried = true;
            self.find_keys(None, true);
        }
        let Some(found) = self.key_find.poll() else {
            return;
        };
        let silent = self.key_find.silent;
        crate::applog::write(&format!(
            "keys: search took {:.2} s: {}",
            self.key_find.started.map_or(0.0, |t| t.elapsed().as_secs_f64()),
            found.summary()
        ));
        // (an RS install outside Steam: its dlc folder, when the library doesn't read it yet, P54.13)
        let near = qrs_library::keyfind::rs_dlc_near(&found.sources());
        if let Some(d) = &near {
            // (and from now on it's RS's everywhere: Settings › Library, the RS2014 setup; 0.6.0 QA, D699)
            config::note_rs_dlc(d);
            if let Some(a) = &self.audio {
                let mut setup_dirs = self.dirs.clone();
                setup_dirs.extend(config::rs_dlc_dirs());
                a.set_setup_dirs(setup_dirs);
            }
        }
        self.key_find.rs_dlc = near.filter(|d| !self.dirs.iter().any(|x| config::same_dir(x, d)));
        let mut note = crate::keyfile::found_note(&found, &self.keys);
        if note.1 {
            let path = self.data.keys();
            match qrs_library::keyfind::save(&path, &found) {
                Ok(_) => {
                    crate::applog::write(&format!(
                        "keys: {} (saved as {})",
                        found.summary(),
                        path.display()
                    ));
                    self.reload_keys();
                    if !matches!(self.key_state, crate::keyfile::KeyState::Found { .. }) {
                        note = (
                            "Found and saved, but another keys file is read first".into(),
                            false,
                        );
                    }
                }
                Err(e) => note = (format!("Found, but couldn't save {}: {e}", path.display()), false),
            }
        }
        if note.1 || !silent {
            self.say(note.0.clone());
        }
        self.key_find.note = Some(note);
    }

    /// Convert the psarc songs to feedpaks (P54.31): `from` (None: the library's folders with psarcs) into `to`
    /// (None: the one chosen or saved, else next to the first folder), with the keys in use, on a thread.
    pub fn convert_songs(&mut self) -> Result<PathBuf, String> {
        let from = self.convert.sources(&self.dirs, &self.songs);
        let to = self
            .convert
            .target(self.convert_saved_to(), &from)
            .ok_or_else(|| "No folder with .psarc songs: choose one".to_string())?;
        let ctx = self.ctx.clone();
        self.convert
            .start(&self.keys, from, to.clone(), move || ctx.request_repaint())?;
        crate::applog::write(&format!("convert: started, into {}", to.display()));
        Ok(to)
    }

    /// Where the feedpaks went last time (config.json `convert_to`, saved when it's chosen by hand).
    pub fn convert_saved_to(&self) -> Option<PathBuf> {
        let s = self.config.str(crate::convert::CONFIG_TO, "");
        (!s.is_empty()).then(|| PathBuf::from(s))
    }

    /// A conversion that ended: said, and its folder read into the library.
    fn convert_step(&mut self) {
        let Some(r) = self.convert.poll() else {
            return;
        };
        crate::applog::write(&format!(
            "convert: {:?}, {} made, {} updated, {} there, {} failed",
            r.error, r.progress.made, r.progress.updated, r.progress.skipped, r.progress.failed
        ));
        if r.error.is_none() && r.progress.made + r.progress.updated + r.progress.skipped > 0 {
            self.converted_into(&r.to);
        }
        if let Some((msg, _)) = crate::convert::status(&crate::convert::Shown::Done(&r)) {
            let tail = if r.error.is_none() && r.progress.made + r.progress.updated > 0 {
                ": the feedpaks are in your library"
            } else {
                ""
            };
            self.say(format!("{msg}{tail}"));
        }
    }

    /// The feedpaks in `to` read into the library: added as a song folder unless a library folder holds it already
    /// (a feedpak folder next to RS's dlc folder is found by itself), then read.
    pub fn converted_into(&mut self, to: &std::path::Path) {
        self.dirs = self.config.scan_dirs();
        if self
            .dirs
            .iter()
            .any(|d| to.starts_with(d) || config::same_dir(d, to))
        {
            self.scan_soon();
            return;
        }
        if let Err(e) = self.add_folder(to) {
            self.say(e);
        }
    }

    pub fn scanning(&self) -> bool {
        self.library.scanning.load(Ordering::Acquire)
    }

    /// The source that plays for a row.
    pub fn song(&self, g: usize) -> &SongEntry {
        &self.songs[self.groups[g].preferred]
    }

    /// The row a song file is on now (rows are rebuilt each time the library is read, so a row number kept while a
    /// song loads or plays can name another song by then).
    pub fn row_of(&self, e: &SongEntry) -> Option<usize> {
        self.row_of_ref(&SongRef::of(e))
    }

    /// `row_of` for a song kept as a `SongRef`.
    pub fn row_of_ref(&self, r: &SongRef) -> Option<usize> {
        let i = self
            .songs
            .iter()
            .position(|x| x.path == r.path && x.song_key == r.song_key)?;
        self.groups.iter().position(|g| g.members.contains(&i))
    }

    /// Every id a row's history is under.
    pub fn ids(&self, g: usize) -> Vec<String> {
        let grp = &self.groups[g];
        self.userdata.ids_for(&grp.canonical, &grp.ids(&self.songs))
    }

    /// Rows that can be listed (songs that read, or psarcs that only need keys).
    pub fn listed(&self, g: usize) -> bool {
        let s = self.song(g);
        s.error.is_empty() || s.needs_keys
    }

    pub fn say(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    /// A message that's also an error worth keeping (quickrs.log).
    pub fn say_error(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        crate::applog::write(&m);
        self.say(m);
    }

    pub fn save_config(&self) {
        let _ = self.config.save();
    }

    /// The pick in the sidebar: the themes in turn, Midnight, Graphite, Black, Daylight (remembered in config.json).
    pub fn toggle_theme(&mut self) {
        self.apply_theme(next_theme());
    }

    pub fn apply_theme(&mut self, name: ThemeName) {
        theme::set_theme(name);
        crate::setup::set_theme(&mut self.config, name);
        self.save_config();
    }
}

/// A song held across frames: its file and its song in it. Never a row number (rows are rebuilt each time the
/// library is read).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SongRef {
    path: String,
    song_key: String,
}

impl SongRef {
    pub fn of(e: &SongEntry) -> SongRef {
        SongRef {
            path: e.path.clone(),
            song_key: e.song_key.clone(),
        }
    }
}

/// config.json: whether a pitch shift keeps the song's formants (default true; P58.4, D803).
pub const PITCH_FORMANTS_KEY: &str = "pitch_formants";

/// While a library folder is missing, a cover cached this long ago goes anyway (it's made again if the drive
/// comes back).
const PRUNE_MISSING_AGE: std::time::Duration = std::time::Duration::from_secs(90 * 86_400);

/// config.json's migration steps, in order (P54.39c, D604: `Config::migrate`). 1 stamps the version only; the
/// earlier one-off rules (`notewidget::keep_note_widget`, `whatsnew::BEFORE_KEY`, the tiles' `OPEN_WHEN_NEW`) stay
/// where they are; 2 keeps a latency set before Auto calibrate (D897); 3 keeps the player as it opened before D1116.
/// The next default change goes here as step 4.
pub const CONFIG_STEPS: &[(i64, fn(&mut Config))] = &[
    (1, |_| {}),
    (2, crate::timing_cal::keep_set_latency),
    (3, crate::setup::keep_player_look),
];

/// The first start of each day: the user's files copied into `<data>/backups/<day>` (the last 7 kept), on a thread.
fn daily_backup(data: &DataDir) {
    if crate::drive::on() {
        return; // (screenshot and drive runs: scratch data, no backups)
    }
    let (bk, root) = (data.backups(), data.root.clone());
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let _ =
        std::thread::Builder::new().name("backup".into()).spawn(move || {
            match qrs_library::backup::daily(&bk, &root, &today, env!("CARGO_PKG_VERSION")) {
                Ok(Some(dir)) => crate::applog::write(&format!("backup: today's copy in {}", dir.display())),
                Ok(None) => {}
                Err(e) => crate::applog::write(&format!("backup: today's copy failed: {e}")),
            }
        });
}

/// A start on a version other than the last one run (`last_run_version`): a backup first, unless Update now made
/// one for this version in the last day.
fn backup_on_new_version(data: &DataDir, config: &Config) {
    use qrs_library::backup::{self, Why};
    let now = env!("CARGO_PKG_VERSION");
    let last = config.str(crate::whatsnew::KEY_LAST, "");
    if last.is_empty() || last == now || config.unreadable.is_some() || crate::drive::on() {
        return;
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    let made = backup::list(&data.backups())
        .iter()
        .any(|b| b.why == Why::Update(now.to_string()) && secs - b.at < 86_400.0);
    if !made {
        match backup::snapshot(&data.backups(), &data.root, Why::Update(now.to_string()), &last) {
            Ok(Some(dir)) => {
                crate::applog::write(&format!("backup: before {now}'s first start: {}", dir.display()))
            }
            Ok(None) => {}
            Err(e) => crate::applog::write(&format!("backup: before {now}'s first start failed: {e}")),
        }
    }
}

/// Settings › About's Restore: the backup's files put back (what's there now backed up first), this session kept
/// from saving over them, and quickRS started again on them. Returns how many files came back.
pub fn restore_backup(st: &mut AppState, b: &qrs_library::backup::Backup) -> Result<usize, String> {
    crate::player::history::flush_all();
    // (nothing queued may land on top of what's put back)
    qrs_library::saver::flush(std::time::Duration::from_secs(5));
    let done = qrs_library::backup::restore(&st.data.backups(), &st.data.root, b, env!("CARGO_PKG_VERSION"))
        .map_err(|e| e.to_string())?;
    crate::applog::write(&format!(
        "backup: restored {} from {}",
        done.join(", "),
        b.dir.display()
    ));
    // (what this session holds mustn't be written over what came back, at exit or before)
    let why = "restored from a backup: quickRS is starting again".to_string();
    st.config.unreadable = Some(why.clone());
    st.userdata.unreadable = Some(why);
    crate::player::history::forget(&st.data.root.join("reviews.json"));
    st.updater.restart_now();
    Ok(done.len())
}

/// What went wrong with the user's files since last frame, said (P54.39c, D593, D596): a damaged file (kept as
/// `.bad`; the newest backup that holds it named, for Settings › About's restore) and a save that failed (once,
/// until it saves again).
pub(crate) fn file_notes(data: &DataDir) -> Vec<String> {
    use qrs_library::paths::FileNote;
    let name = |p: &std::path::Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let mut out = Vec::new();
    for n in qrs_library::paths::take_file_notes() {
        match n {
            FileNote::Damaged { path, kept } => {
                let (f, k) = (name(&path), name(&kept));
                let rel = if f == "captures.json" {
                    "captures/captures.json".to_string()
                } else {
                    f.clone()
                };
                let bk = qrs_library::backup::newest_with(&data.backups(), &rel);
                crate::applog::write(&format!(
                    "{f} was damaged: kept as {k}; started without it{}",
                    bk.as_ref()
                        .map(|b| format!(" (newest backup: {})", b.dir.display()))
                        .unwrap_or_default()
                ));
                out.push(match bk {
                    Some(b) => format!(
                        "{f} was damaged, so quickRS started without it (kept as {k}). Your backup from {} can bring it back: Settings › About › Restore from a backup",
                        b.label().split(" · ").next().unwrap_or_default()
                    ),
                    None => format!("{f} was damaged, so quickRS started without it (kept as {k}, in quickRS's data folder)"),
                });
            }
            FileNote::SaveFailed { path, why } => {
                let f = name(&path);
                crate::applog::write(&format!(
                    "couldn't save {f}: {why} (tried again on the next change and at exit)"
                ));
                out.push(format!(
                    "Couldn't save {f}: {why}. quickRS tries again on the next change and when it closes"
                ));
            }
            FileNote::Lost { what, why } => {
                crate::applog::write(&format!("{what}: not saved: {why}"));
                out.push(format!("Couldn't save {what}: {why}"));
            }
            FileNote::Saved { path } => {
                crate::applog::write(&format!("{} saved again", name(&path)));
            }
        }
    }
    out
}

/// The Python app's device settings (`input_device`, `output_device`, `input_channel`, `exclusive_output`) as
/// quickRS's (None when there are none). Its ASIO devices were named "<driver> (ASIO)", the others by their
/// WASAPI name, which the device list matches by name.
pub fn python_audio_prefs(cfg: &Config) -> Option<AudioPrefs> {
    use qrs_audio::backend::Backend;
    use qrs_audio::{Choice, DevicePref};
    let known = [
        "input_device",
        "output_device",
        "input_channel",
        "exclusive_output",
    ];
    if !known.iter().any(|k| cfg.get(k).is_some()) {
        return None;
    }
    let dev = |name: &str| match name.strip_suffix(" (ASIO)") {
        Some(drv) => Choice::Device(DevicePref {
            backend: Backend::Asio,
            id: drv.into(),
            name: drv.into(),
        }),
        None => Choice::Device(DevicePref {
            backend: Backend::Wasapi,
            id: String::new(),
            name: name.into(),
        }),
    };
    let mut p = AudioPrefs {
        // (the Python app's user keeps the default output for Automatic, as before: D232)
        output_follows_input: false,
        ..AudioPrefs::default()
    };
    if let Some(n) = cfg
        .get("input_device")
        .and_then(|v| v.as_str())
        .filter(|n| !n.is_empty())
    {
        p.input = dev(n);
    }
    if let Some(n) = cfg
        .get("output_device")
        .and_then(|v| v.as_str())
        .filter(|n| !n.is_empty())
    {
        p.output = dev(n);
    }
    p.channel = cfg
        .get("input_channel")
        .and_then(|v| v.as_i64())
        .map(|c| c.clamp(-1, 63) as i32);
    p.exclusive = cfg.bool("exclusive_output", false);
    Some(p)
}

/// What the key lookup found, in quickrs.log (never the keys).
fn log_keys(state: &crate::keyfile::KeyState) {
    use crate::keyfile::KeyState;
    let msg = match state {
        KeyState::Found {
            path: Some(p),
            misnamed: true,
        } => format!(
            "keys: read from {} (saved as {}; keys.json is the right name, but it works)",
            p.display(),
            p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
        ),
        KeyState::Found { path: Some(p), .. } => format!("keys: read from {}", p.display()),
        KeyState::Found { path: None, .. } => "keys: from the RSPLAY_*_KEY environment variables".into(),
        KeyState::Partial { path } => format!("keys: {} doesn't have both keys", path.display()),
        KeyState::Missing => "keys: none found (psarc songs need them; feedpaks don't)".into(),
        KeyState::Invalid { why, .. } => format!("keys: not read: {why}"),
    };
    crate::applog::write(&msg);
}

pub fn exe_dirs() -> Vec<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .into_iter()
        .collect()
}

/// The theme the sidebar's pick switches to (`ThemeName::ALL` in order: Midnight, Graphite, Black, Daylight, round
/// again).
pub fn next_theme() -> ThemeName {
    theme::theme().next()
}

/// The text size from config.json's `text_size` (a percent, 100 when missing: the look as it was; P54.7, D241).
pub fn apply_text_size(config: &Config) {
    qrs_ui::text::set_text_size(config.f64("text_size", 100.0).round().clamp(50.0, 300.0) as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D940: a guess never switches monitoring on (a laptop's own mic would feed back).
    #[test]
    fn monitoring_is_never_switched_on_by_a_guess() {
        let dir = std::env::temp_dir().join(format!("qrs-monitor-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut cfg = Config::load(dir.join("config.json"));
        // (on for the guitar interface you had before: not for another input)
        cfg.set("monitor", true);
        for kind in [InputKind::Other, InputKind::SystemDefault, InputKind::Virtual] {
            let m = Monitor::of(kind, Kind::Auto, "Wasapi:codec".into());
            assert_eq!(m, Monitor::Unsure("Wasapi:codec".into()));
            assert!(!m.on(&cfg), "{kind:?}");
            // once you've said what it is, it's a guitar input's
            assert_eq!(Monitor::of(kind, Kind::Dry, String::new()), Monitor::Guitar);
            assert_eq!(Monitor::of(kind, Kind::Mic, String::new()), Monitor::Mic);
        }
        for kind in [InputKind::Interface, InputKind::RealToneCable] {
            assert_eq!(Monitor::of(kind, Kind::Auto, String::new()), Monitor::Guitar);
        }
        let mic = Monitor::of(InputKind::Microphone, Kind::Auto, String::new());
        assert!(mic == Monitor::Mic && !mic.on(&cfg));
        // M on one such input is for that input only
        Monitor::Unsure("a".into()).set(&mut cfg, true);
        assert!(Monitor::Unsure("a".into()).on(&cfg));
        assert!(!Monitor::Unsure("b".into()).on(&cfg));
    }

    /// P61.9b: one guitar input taking another's place is heard again once the app has looked, though both use the
    /// same setting (the engine mutes a device it wasn't told about).
    #[test]
    fn another_input_in_the_same_slot_is_allowed_again() {
        use qrs_audio::{Choice, DevicePref};
        qrs_audio::backend::only_null();
        let dir = std::env::temp_dir().join(format!("qrs-slot-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ctx = egui::Context::default();
        let mut st = AppState::for_test(&ctx, dir.clone(), Default::default());
        let prefs = |id: &str| {
            let pref = |id: &str| {
                Choice::Device(DevicePref {
                    backend: qrs_audio::backend::Backend::Null,
                    id: id.into(),
                    name: id.into(),
                })
            };
            AudioPrefs {
                input: pref(id),
                output: pref("null"),
                use_rs_setup: false,
                ..Default::default()
            }
        };
        let a = Audio::start(prefs("null"), Vec::new());
        assert!(a.wait_ready(std::time::Duration::from_secs(20)));
        let engine = a.engine.clone();
        st.audio = Some(a);
        st.input_profile();
        assert!(engine.settle(std::time::Duration::from_secs(10)));
        assert!(engine.monitor_heard());

        st.audio.as_ref().unwrap().set_prefs(prefs("null:sine"));
        let t = std::time::Instant::now();
        while engine
            .status()
            .route
            .input
            .is_none_or(|i| i.device.id != "null:sine")
        {
            assert!(t.elapsed().as_secs() < 20, "the input never changed");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!engine.monitor_heard(), "not told about this one yet");
        st.input_profile();
        assert!(engine.monitor_heard());

        // with no input the setting reads "on" (a guitar's): it's not for whatever is plugged in next
        let to = |id: Option<&str>| {
            let mut p = prefs(id.unwrap_or("null"));
            if id.is_none() {
                p.input = Choice::Off;
            }
            st.audio.as_ref().unwrap().set_prefs(p);
            let t = std::time::Instant::now();
            while engine.status().route.input.map(|i| i.device.id).as_deref() != id {
                assert!(t.elapsed().as_secs() < 20, "the input never changed");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        to(None);
        st.input_profile();
        assert!(st.monitor_on() && engine.monitor());
        st.audio.as_ref().unwrap().set_prefs(prefs("null"));
        let t = std::time::Instant::now();
        while engine.status().route.input.is_none_or(|i| i.device.id != "null") {
            assert!(t.elapsed().as_secs() < 20, "the input never came");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            !engine.monitor_heard(),
            "plugged in after none: quiet until looked at"
        );
        drop(st);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_python_device_settings_carry_over() {
        let dir = std::env::temp_dir().join(format!("qrs-state-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            r#"{"input_device": "NUX Audio (ASIO)", "input_channel": -1, "exclusive_output": true, "output_device": "Speakers (Realtek(R) Audio)"}"#,
        )
        .unwrap();
        let p = python_audio_prefs(&Config::load(&path)).unwrap();
        match &p.input {
            qrs_audio::Choice::Device(d) => {
                assert_eq!(d.backend, qrs_audio::backend::Backend::Asio);
                assert_eq!(d.name, "NUX Audio");
            }
            other => panic!("{other:?}"),
        }
        match &p.output {
            qrs_audio::Choice::Device(d) => assert_eq!(d.name, "Speakers (Realtek(R) Audio)"),
            other => panic!("{other:?}"),
        }
        assert_eq!(p.channel, Some(-1));
        assert!(p.exclusive);
        std::fs::write(&path, r#"{"theme": "midnight"}"#).unwrap();
        assert!(python_audio_prefs(&Config::load(&path)).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod folder_tests {
    use super::*;

    /// P61: a folder inside one already in the library isn't added, and is said so.
    #[test]
    fn a_folder_inside_one_in_the_library_is_explained() {
        let root = std::env::temp_dir().join(format!("qrs-inside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let ctx = egui::Context::default();
        let mut st = AppState::for_test(&ctx, root.clone(), Default::default());
        st.dirs = vec![root.join("Songs")];
        let msg = st.add_folder(&root.join("Songs").join("more")).unwrap();
        assert!(msg.contains("is inside"), "{msg}");
        assert_eq!(st.dirs, vec![root.join("Songs")]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
