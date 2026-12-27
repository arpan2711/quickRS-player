//! The even-level listening test (P57.15, D731): a small window of its own, `quickrs --levelbed LIST.json`, that the
//! lead starts and the owner only follows. New code. It plays a short stretch of each song in the list through the
//! owner's output with their guitar heard through their saved sound (the data folder `QUICKRS_DATA` names: point it
//! at a scratch COPY of the owner's data, as nothing here should change their own), one step at a time:
//!
//! - an A/B step per song: levelling off and on (at the list's target) as A and B in a hidden random order, switched
//!   with A / B (a 50 ms level glide, no click), answered "A better / same / B better" and "guitar too quiet / right /
//!   too loud";
//! - a last round: one song at -14 / -16 / -18 / -20 LUFS as A-D (hidden order), "where do guitar and song sit best".
//!
//! Every answer and switch goes to a results JSON (its path printed at the start, written after every answer) and to
//! stdout. `quickrs --levelbed-check LIST.json` runs the same steps with no window and no devices (decoding,
//! measuring, answering, writing), for checking a list.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use eframe::egui;
use qrs_audio::decode::{SongBuffer, decode_song};
use qrs_audio::songlevel::{self, SongLevel, TARGETS};
use qrs_audio::stems::StemSet;
use qrs_formats::{Keys, Package};
use serde_json::{Value, json};

use crate::state::{AppState, AudioMode};

/// One song of the list.
#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub title: String,
    /// Where the stretch starts (seconds) and how long it is.
    pub start: f64,
    pub length: f64,
}

/// The list: `{"target": -16, "target_round_song": 0, "songs": [{"path", "start", "length", "title"}]}`.
#[derive(Clone, Debug)]
pub struct List {
    pub songs: Vec<Entry>,
    pub target: f32,
    /// The target round's song (None: the loudest measured).
    pub target_song: Option<usize>,
}

impl List {
    pub fn read(path: &Path) -> anyhow::Result<List> {
        let v: Value = serde_json::from_slice(&std::fs::read(path)?)?;
        let base = path.parent().unwrap_or(Path::new("."));
        let songs = v
            .get("songs")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow::anyhow!("{}: no \"songs\" list", path.display()))?
            .iter()
            .filter_map(|s| {
                let p = PathBuf::from(s.get("path")?.as_str()?);
                let p = if p.is_relative() { base.join(p) } else { p };
                Some(Entry {
                    title: s.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
                    start: s.get("start").and_then(Value::as_f64).unwrap_or(30.0),
                    length: s.get("length").and_then(Value::as_f64).unwrap_or(40.0).max(5.0),
                    path: p,
                })
            })
            .collect::<Vec<_>>();
        anyhow::ensure!(!songs.is_empty(), "{}: the songs list is empty", path.display());
        Ok(List {
            songs,
            target: songlevel::snap_target(
                v.get("target")
                    .and_then(Value::as_f64)
                    .unwrap_or(songlevel::DEFAULT_TARGET as f64) as f32,
            ),
            target_song: v
                .get("target_round_song")
                .and_then(Value::as_u64)
                .map(|i| i as usize),
        })
    }
}

/// A song decoded as the player decodes it (stems summed as the pack sets them), its title, and its level.
pub struct Song {
    pub entry: Entry,
    pub buf: SongBuffer,
    pub level: SongLevel,
}

fn decode(e: &Entry, keys: &Keys, rate: u32) -> anyhow::Result<Song> {
    let mut pkg = Package::open(&e.path, keys, None)?;
    let title = if e.title.is_empty() {
        pkg.arrangements
            .first()
            .map(|a| format!("{} - {}", a.artist, a.title))
            .unwrap_or_else(|| e.path.display().to_string())
    } else {
        e.title.clone()
    };
    let buf = match qrs_formats::song_audio::song_stems(&mut pkg) {
        Ok(Some((stems, full))) => {
            let set = StemSet::decode(rate, stems, full)?;
            set.mix(&set.default_mix())
        }
        _ => {
            let enc = qrs_formats::song_audio::song_audio(&mut pkg, false)?
                .ok_or_else(|| anyhow::anyhow!("{}: no audio", e.path.display()))?;
            decode_song(&enc, rate)?
        }
    };
    let level = crate::songlevel::level_of(&e.path, &buf);
    Ok(Song {
        entry: Entry { title, ..e.clone() },
        buf,
        level,
    })
}

/// A level to a tenth, as JSON shows it.
fn r1(x: f32) -> f64 {
    (x as f64 * 10.0).round() / 10.0
}

/// `QUICKRS_LEVELBED_SMOKE=1`: the window off-screen on no sound devices, answering every step by itself and
/// closing (a check that the window runs).
fn smoke() -> bool {
    std::env::var_os("QUICKRS_LEVELBED_SMOKE").is_some()
}

/// A small random number generator (the hidden orders).
struct Rng(u64);

impl Rng {
    fn new() -> Rng {
        let mut b = [0u8; 8];
        let seed = if getrandom::fill(&mut b).is_ok() {
            u64::from_le_bytes(b)
        } else {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(7, |d| d.as_nanos() as u64)
        };
        Rng(seed | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

/// What a step plays as each of its letters.
#[derive(Clone, Debug)]
pub enum Kind {
    /// The song with levelling off or on (`levelled[i]` for letter i).
    Ab { levelled: [bool; 2] },
    /// The song cut toward each target (letter i: `targets[i]`).
    Targets { targets: [f32; 4] },
}

#[derive(Clone, Debug)]
pub struct Step {
    pub song: usize,
    pub kind: Kind,
    /// The letter playing.
    pub now: usize,
    pub answers: serde_json::Map<String, Value>,
    pub events: Vec<Value>,
    pub switches: u32,
    pub opened: Option<f64>,
    pub done: Option<f64>,
}

impl Step {
    fn letters(&self) -> usize {
        match self.kind {
            Kind::Ab { .. } => 2,
            Kind::Targets { .. } => 4,
        }
    }

    /// The cut (dB) letter `i` plays this song at.
    pub fn cut(&self, i: usize, level: SongLevel, target: f32) -> f32 {
        match &self.kind {
            Kind::Ab { levelled } => {
                if levelled[i] {
                    songlevel::cut_db(level.lufs, target)
                } else {
                    0.0
                }
            }
            Kind::Targets { targets } => songlevel::cut_db(level.lufs, targets[i]),
        }
    }

    /// What letter `i` is, said plainly (for the results).
    fn version(&self, i: usize) -> Value {
        match &self.kind {
            Kind::Ab { levelled } => json!(if levelled[i] { "levelled" } else { "as is" }),
            Kind::Targets { targets } => json!(targets[i]),
        }
    }

    /// Ready to go on: every question answered.
    pub fn complete(&self) -> bool {
        match self.kind {
            Kind::Ab { .. } => self.answers.contains_key("better") && self.answers.contains_key("guitar"),
            Kind::Targets { .. } => self.answers.contains_key("best"),
        }
    }
}

/// The steps for `songs` (measured): one A/B per song, then the target round on the loudest (or the list's pick).
pub fn steps(list: &List, levels: &[SongLevel], rng: &mut impl FnMut() -> u64) -> Vec<Step> {
    let mut out = Vec::new();
    let blank = |song, kind| Step {
        song,
        kind,
        now: 0,
        answers: Default::default(),
        events: Vec::new(),
        switches: 0,
        opened: None,
        done: None,
    };
    for i in 0..levels.len() {
        let a = rng().is_multiple_of(2);
        out.push(blank(i, Kind::Ab { levelled: [a, !a] }));
    }
    let loudest = (0..levels.len()).max_by(|a, b| levels[*a].lufs.total_cmp(&levels[*b].lufs));
    if let Some(s) = list.target_song.filter(|s| *s < levels.len()).or(loudest) {
        let mut t = TARGETS;
        let mut r = Rng(rng() | 1);
        r.shuffle(&mut t);
        out.push(blank(s, Kind::Targets { targets: t }));
    }
    out
}

/// The results file: the list, the songs measured, every step.
pub fn results(list_path: &Path, list: &List, songs: &[Song], steps: &[Step], extra: Value) -> Value {
    let songs_v: Vec<Value> = songs
        .iter()
        .map(|s| {
            json!({
                "title": s.entry.title,
                "path": s.entry.path.display().to_string(),
                "start": s.entry.start,
                "length": s.entry.length,
                "lufs": r1(s.level.lufs),
                "peak_db": r1(s.level.peak_db),
                "cut_at_target_db": r1(songlevel::cut_db(s.level.lufs, list.target)),
            })
        })
        .collect();
    let steps_v: Vec<Value> = steps
        .iter()
        .enumerate()
        .map(|(n, st)| {
            let level = songs[st.song].level;
            let letters: serde_json::Map<String, Value> = (0..st.letters())
                .map(|i| {
                    (
                        ((b'A' + i as u8) as char).to_string(),
                        json!({"version": st.version(i), "cut_db": r1(st.cut(i, level, list.target))}),
                    )
                })
                .collect();
            json!({
                "step": n + 1,
                "kind": match st.kind { Kind::Ab { .. } => "ab", Kind::Targets { .. } => "targets" },
                "song": songs[st.song].entry.title,
                "song_lufs": r1(level.lufs),
                "letters": letters,
                "answers": st.answers,
                "switches": st.switches,
                "opened_s": st.opened,
                "done_s": st.done,
                "events": st.events,
            })
        })
        .collect();
    json!({
        "list": list_path.display().to_string(),
        "target": list.target,
        "written": chrono::Local::now().to_rfc3339(),
        "setup": extra,
        "songs": songs_v,
        "steps": steps_v,
    })
}

/// What an answer means in the letters' terms (for the results: "better": "B" -> "levelled").
fn meaning(step: &Step, key: &str, val: &str) -> Option<Value> {
    let letter = |s: &str| {
        s.bytes()
            .next()
            .and_then(|b| b.checked_sub(b'A'))
            .map(usize::from)
            .filter(|i| *i < step.letters() && s.len() == 1)
    };
    match key {
        "better" | "best" => letter(val).map(|i| step.version(i)),
        _ => None,
    }
}

fn results_path(list: &Path) -> PathBuf {
    let stem = list
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let when = chrono::Local::now().format("%Y%m%d-%H%M%S");
    list.with_file_name(format!("{stem}-results-{when}.json"))
}

fn keys() -> Keys {
    let data = qrs_library::paths::DataDir::locate();
    let files = crate::keyfile::candidates(&data.root, &crate::state::exe_dirs());
    crate::keyfile::load(&files).0
}

/// `--levelbed-check LIST [OUT]`: decode and measure the list, answer every step, write the results; no window.
pub fn check(list_path: &Path, out: Option<&Path>) -> anyhow::Result<()> {
    let list = List::read(list_path)?;
    let keys = keys();
    let mut songs = Vec::new();
    for e in &list.songs {
        let t = Instant::now();
        let s = decode(e, &keys, 48000)?;
        println!(
            "{:>6.1} LUFS  {:>5.1} dB cut at {}  {}  ({:.1} s to open and measure)",
            s.level.lufs,
            -songlevel::cut_db(s.level.lufs, list.target),
            list.target,
            s.entry.title,
            t.elapsed().as_secs_f64()
        );
        songs.push(s);
    }
    let levels: Vec<SongLevel> = songs.iter().map(|s| s.level).collect();
    let mut rng = Rng::new();
    let mut st = steps(&list, &levels, &mut || rng.next());
    for (n, step) in st.iter_mut().enumerate() {
        step.opened = Some(n as f64);
        match step.kind {
            Kind::Ab { .. } => {
                step.answers.insert("better".into(), json!("A"));
                step.answers.insert("guitar".into(), json!("right"));
            }
            Kind::Targets { .. } => {
                step.answers.insert("best".into(), json!("C"));
            }
        }
        for k in ["better", "best"] {
            if let Some(m) = step
                .answers
                .get(k)
                .and_then(Value::as_str)
                .and_then(|v| meaning(step, k, v))
            {
                step.answers.insert(format!("{k}_is"), m);
            }
        }
        anyhow::ensure!(step.complete(), "step {} isn't complete", n + 1);
        step.done = Some(n as f64 + 0.5);
    }
    let path = out
        .map(Path::to_path_buf)
        .unwrap_or_else(|| results_path(list_path));
    let v = results(list_path, &list, &songs, &st, json!({"check": true}));
    qrs_library::paths::write_atomic(&path, &serde_json::to_string_pretty(&v)?)?;
    println!("{} steps; results written to {}", st.len(), path.display());
    Ok(())
}

/// `--levelbed LIST [--results OUT]`: the window.
pub fn run(list_path: &Path, out: Option<&Path>) -> anyhow::Result<()> {
    let list = List::read(list_path)?;
    let out = out
        .map(Path::to_path_buf)
        .unwrap_or_else(|| results_path(list_path));
    let data = qrs_library::paths::DataDir::locate();
    println!("even-level test: data folder {}", data.root.display());
    println!("even-level test: results go to {}", out.display());
    crate::songlevel::init(&data.cache());
    let viewport = egui::ViewportBuilder::default()
        .with_title("quickRS: song level test")
        .with_inner_size([1200.0, 700.0])
        .with_min_inner_size([900.0, 560.0]);
    let viewport = if smoke() {
        viewport
            .with_position([-30000.0, -30000.0])
            .with_active(false)
            .with_taskbar(false)
    } else {
        viewport
    };
    let mut opts = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    crate::gpu::choose(&mut opts);
    let lp = list_path.to_path_buf();
    eframe::run_native(
        "quickRS level test",
        opts,
        Box::new(move |cc| Ok(Box::new(Bed::new(cc, lp, list, out)))),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

struct Bed {
    st: AppState,
    list_path: PathBuf,
    list: List,
    out: PathBuf,
    t0: Instant,
    loading: Option<Receiver<Result<Vec<Song>, String>>>,
    error: Option<String>,
    songs: Vec<Song>,
    steps: Vec<Step>,
    /// -1: the welcome page; steps.len(): the end.
    at: isize,
    /// The song loaded into the engine (index into songs).
    loaded: Option<usize>,
    /// Pause sent at the stretch's end: play from its start once it has faded.
    restart: Option<Instant>,
    note: String,
}

impl Bed {
    fn new(cc: &eframe::CreationContext, list_path: PathBuf, list: List, out: PathBuf) -> Bed {
        let ctx = &cc.egui_ctx;
        ctx.all_styles_mut(|style| {
            for (ts, size) in [
                (egui::TextStyle::Heading, 30.0),
                (egui::TextStyle::Body, 20.0),
                (egui::TextStyle::Button, 22.0),
                (egui::TextStyle::Small, 15.0),
            ] {
                if let Some(f) = style.text_styles.get_mut(&ts) {
                    f.size = size;
                }
            }
            style.spacing.button_padding = egui::vec2(18.0, 10.0);
        });
        ctx.set_theme(egui::Theme::Dark);
        let st = AppState::new(
            ctx,
            if smoke() {
                AudioMode::Silent
            } else {
                AudioMode::Devices
            },
        );
        let rate = st.audio.as_ref().map_or(48000, |a| a.engine.rate());
        let (tx, rx) = channel();
        let (keys, entries) = (st.keys.clone(), list.songs.clone());
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let r = entries
                .iter()
                .map(|e| decode(e, &keys, rate).map_err(|err| format!("{}: {err}", e.path.display())))
                .collect::<Result<Vec<_>, _>>();
            let _ = tx.send(r);
            ctx2.request_repaint();
        });
        Bed {
            st,
            list_path,
            list,
            out,
            t0: Instant::now(),
            loading: Some(rx),
            error: None,
            songs: Vec::new(),
            steps: Vec::new(),
            at: -1,
            loaded: None,
            restart: None,
            note: String::new(),
        }
    }

    fn now(&self) -> f64 {
        (self.t0.elapsed().as_secs_f64() * 10.0).round() / 10.0
    }

    fn engine(&self) -> Option<Arc<qrs_audio::Engine>> {
        self.st.audio.as_ref().map(|a| a.engine.clone())
    }

    fn log(&mut self, what: String) {
        let t = self.now();
        println!("[{t:>7.1} s] {what}");
        if let Some(s) = usize::try_from(self.at).ok().and_then(|i| self.steps.get_mut(i)) {
            s.events.push(json!({"t": t, "what": what}));
        }
    }

    fn write(&self) {
        let e = self.engine();
        let setup = json!({
            "data": qrs_library::paths::DataDir::locate().root.display().to_string(),
            "song_volume": e.as_ref().map(|e| e.song_gain()),
            "guitar_volume": e.as_ref().map(|e| e.guitar_gain()),
            "master_volume": e.as_ref().map(|e| e.master_gain()),
            "monitor": e.as_ref().map(|e| e.monitor()),
            "notes": self.note,
        });
        let v = results(&self.list_path, &self.list, &self.songs, &self.steps, setup);
        if let Err(err) =
            qrs_library::paths::write_atomic(&self.out, &serde_json::to_string_pretty(&v).unwrap_or_default())
        {
            eprintln!("couldn't write {}: {err}", self.out.display());
        }
    }

    fn step(&self) -> Option<&Step> {
        usize::try_from(self.at).ok().and_then(|i| self.steps.get(i))
    }

    /// Play the step's song from its stretch's start at its letter's level.
    fn open_step(&mut self) {
        let Some(i) = usize::try_from(self.at).ok().filter(|i| *i < self.steps.len()) else {
            if let Some(e) = self.engine() {
                e.pause();
            }
            return;
        };
        let t = self.now();
        let (song, letter) = (self.steps[i].song, self.steps[i].now);
        self.steps[i].opened = Some(t);
        let Some(e) = self.engine() else { return };
        if self.loaded != Some(song) {
            e.load_song(self.songs[song].buf.clone());
            self.loaded = Some(song);
        }
        let cut = self.steps[i].cut(letter, self.songs[song].level, self.list.target);
        e.set_song_level(songlevel::gain(cut), false);
        e.play(Some(self.songs[song].entry.start));
        self.log(format!("step {} opened: {}", i + 1, self.songs[song].entry.title));
    }

    fn switch(&mut self, letter: usize) {
        let Some(i) = usize::try_from(self.at).ok().filter(|i| *i < self.steps.len()) else {
            return;
        };
        if letter >= self.steps[i].letters() || letter == self.steps[i].now {
            return;
        }
        self.steps[i].now = letter;
        self.steps[i].switches += 1;
        let song = self.steps[i].song;
        let cut = self.steps[i].cut(letter, self.songs[song].level, self.list.target);
        if let Some(e) = self.engine() {
            e.set_song_level(songlevel::gain(cut), e.playing());
        }
        self.log(format!("switched to {}", (b'A' + letter as u8) as char));
    }

    fn answer(&mut self, key: &str, val: &str) {
        let Some(i) = usize::try_from(self.at).ok().filter(|i| *i < self.steps.len()) else {
            return;
        };
        self.steps[i].answers.insert(key.into(), json!(val));
        if let Some(m) = meaning(&self.steps[i], key, val) {
            self.steps[i].answers.insert(format!("{key}_is"), m);
        }
        self.log(format!("answer {key}: {val}"));
        self.write();
    }

    fn next(&mut self) {
        if let Some(i) = usize::try_from(self.at).ok().filter(|i| *i < self.steps.len()) {
            let t = self.now();
            self.steps[i].done = Some(t);
            self.log(format!("step {} done", i + 1));
        }
        self.at += 1;
        self.write();
        self.open_step();
    }

    /// The stretch loops: at its end a pause (5 ms fade), then play from its start (a fade in): no click.
    fn keep_looping(&mut self) {
        let Some(step) = self.step() else { return };
        let s = &self.songs[step.song].entry;
        let (start, end) = (s.start, s.start + s.length);
        let Some(e) = self.engine() else { return };
        if let Some(t) = self.restart {
            if t.elapsed().as_secs_f32() > 0.03 {
                self.restart = None;
                e.play(Some(start));
            }
        } else if e.playing() && e.position() >= end {
            e.pause();
            self.restart = Some(Instant::now());
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let pressed = |k| ctx.input(|i| i.key_pressed(k));
        for (k, l) in [
            (egui::Key::A, 0),
            (egui::Key::B, 1),
            (egui::Key::C, 2),
            (egui::Key::D, 3),
        ] {
            if pressed(k) {
                self.switch(l);
            }
        }
        if pressed(egui::Key::Space)
            && let Some(e) = self.engine()
        {
            if e.playing() {
                e.pause();
            } else if let Some(step) = self.step() {
                let s = &self.songs[step.song].entry;
                let p = e.position();
                e.play(Some(if p < s.start || p >= s.start + s.length {
                    s.start
                } else {
                    p
                }));
            }
        }
        if pressed(egui::Key::Enter) && (self.at < 0 || self.step().is_some_and(Step::complete)) {
            self.next();
        }
    }
}

/// A row of answer buttons; returns the one clicked.
fn choices(ui: &mut egui::Ui, now: Option<&str>, opts: &[(&str, &str)]) -> Option<String> {
    let mut hit = None;
    ui.horizontal(|ui| {
        for (val, label) in opts {
            let on = now == Some(*val);
            let b = egui::Button::new(egui::RichText::new(*label).size(22.0)).selected(on);
            if ui.add_sized([210.0, 52.0], b).clicked() {
                hit = Some(val.to_string());
            }
        }
    });
    hit
}

impl eframe::App for Bed {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        // the input's monitoring and calibration as the app sets them, and its drive match's level
        self.st.refresh();
        if let Some((_, cal, kind)) = crate::inputguard::input(&self.st)
            && let Some(e) = self.engine()
        {
            let g = crate::inputguard::gain_for(&self.st.config, &cal, kind);
            if e.board_trim_db() != g {
                e.set_board_trim_db(g);
            }
        }
        if let Some(r) = self.loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.loading = None;
            match r {
                Ok(songs) => {
                    for s in &songs {
                        println!(
                            "song: {:.1} LUFS (cut {:.1} dB at {}): {}",
                            s.level.lufs,
                            -songlevel::cut_db(s.level.lufs, self.list.target),
                            self.list.target,
                            s.entry.title
                        );
                    }
                    let levels: Vec<SongLevel> = songs.iter().map(|s| s.level).collect();
                    let mut rng = Rng::new();
                    self.steps = steps(&self.list, &levels, &mut || rng.next());
                    self.songs = songs;
                    self.write();
                }
                Err(e) => {
                    eprintln!("{e}");
                    self.error = Some(e);
                }
            }
        }
        if !self.songs.is_empty() {
            self.keys(ctx);
            self.keep_looping();
            if smoke() {
                self.smoke_step(ctx);
            }
        }
        if smoke() && self.error.is_some() {
            std::process::exit(1);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(12.0);
            if let Some(e) = &self.error {
                ui.heading("A song wouldn't open");
                ui.label(e.as_str());
                return;
            }
            if self.loading.is_some() {
                ui.heading("Getting the songs ready…");
                ui.label("This takes a few seconds the first time.");
                return;
            }
            let total = self.steps.len();
            if self.at < 0 {
                self.welcome(ui, total);
                return;
            }
            let Some(i) = usize::try_from(self.at).ok().filter(|i| *i < total) else {
                ui.heading("That's all. Thank you!");
                ui.add_space(10.0);
                ui.label("Your answers are saved. You can close this window.");
                ui.label(egui::RichText::new(self.out.display().to_string()).small());
                return;
            };
            self.draw_step(ui, i, total);
        });
    }
}

impl Bed {
    /// The smoke check's answers: each letter heard once, the first of each choice, then on.
    fn smoke_step(&mut self, ctx: &egui::Context) {
        let Some(i) = usize::try_from(self.at).ok() else {
            self.next();
            return;
        };
        let Some(step) = self.steps.get(i) else {
            println!("smoke: every step answered; results in {}", self.out.display());
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        let (n, ab) = (step.letters(), matches!(step.kind, Kind::Ab { .. }));
        for l in (0..n).rev() {
            self.switch(l);
        }
        if ab {
            self.answer("better", "B");
            self.answer("guitar", "right");
        } else {
            self.answer("best", "C");
        }
        self.next();
    }

    fn welcome(&mut self, ui: &mut egui::Ui, total: usize) {
        ui.heading("Song level test");
        ui.add_space(10.0);
        ui.label(format!(
            "{total} short steps. Each plays part of a song, over and over, while you play along on your guitar."
        ));
        ui.label("In each step you switch between versions with the A and B keys (or C and D at the end), then answer.");
        ui.label("There are no right answers: go by what feels best to play along with.");
        ui.add_space(16.0);
        ui.label("First, play a few notes. If you can't hear your guitar, tell the person running this.");
        ui.label("Set these now; they stay the same for the whole test:");
        ui.add_space(6.0);
        if let Some(e) = self.engine() {
            let mut g = e.guitar_gain();
            let mut m = e.master_gain();
            ui.horizontal(|ui| {
                ui.label("Guitar");
                if ui
                    .add(egui::Slider::new(&mut g, 0.0..=2.0).show_value(true))
                    .changed()
                {
                    e.set_guitar_gain(g);
                }
                ui.add_space(30.0);
                ui.label("Overall volume");
                if ui
                    .add(egui::Slider::new(&mut m, 0.0..=1.0).show_value(true))
                    .changed()
                {
                    e.set_master_gain(m);
                }
            });
            let mut mon = e.monitor();
            if ui.checkbox(&mut mon, "Hear my guitar").changed() {
                e.set_monitor(mon);
            }
        } else {
            ui.colored_label(
                egui::Color32::LIGHT_RED,
                "No sound devices: the audio engine didn't start.",
            );
        }
        ui.add_space(24.0);
        if ui
            .add_sized(
                [260.0, 56.0],
                egui::Button::new(egui::RichText::new("Start  (Enter)").size(24.0)),
            )
            .clicked()
        {
            self.next();
        }
    }

    fn draw_step(&mut self, ui: &mut egui::Ui, i: usize, total: usize) {
        let step = self.steps[i].clone();
        let entry = self.songs[step.song].entry.clone();
        let song = &entry;
        let ab = matches!(step.kind, Kind::Ab { .. });
        ui.label(
            egui::RichText::new(format!("Step {} of {total}", i + 1))
                .size(18.0)
                .weak(),
        );
        ui.heading(song.title.as_str());
        ui.add_space(8.0);
        if ab {
            ui.label("Play along. Press A and B to switch between two versions, as often as you like.");
        } else {
            ui.label("Last one: the same song at four levels. Press A, B, C and D to switch.");
            ui.label("Pick the one where your guitar and the song sit together best.");
        }
        ui.add_space(14.0);
        // the letters: which one plays
        ui.horizontal(|ui| {
            for l in 0..step.letters() {
                let on = step.now == l;
                let name = ((b'A' + l as u8) as char).to_string();
                let b = egui::Button::new(egui::RichText::new(&name).size(40.0).strong()).selected(on);
                if ui.add_sized([120.0, 90.0], b).clicked() {
                    self.switch(l);
                }
                ui.add_space(8.0);
            }
            ui.add_space(20.0);
            if let Some(e) = self.engine() {
                let p = (e.position() - song.start).clamp(0.0, song.length);
                ui.label(format!(
                    "{}  {:.0} / {:.0} s   (Space: pause)",
                    if e.playing() { "Playing" } else { "Paused" },
                    p,
                    song.length
                ));
            }
        });
        ui.add_space(20.0);
        let now = |k: &str| step.answers.get(k).and_then(Value::as_str).map(str::to_string);
        if ab {
            ui.label("Which is better to play along with?");
            if let Some(v) = choices(
                ui,
                now("better").as_deref(),
                &[("A", "A is better"), ("same", "The same"), ("B", "B is better")],
            ) {
                self.answer("better", &v);
            }
            ui.add_space(14.0);
            ui.label("Your guitar against the song, in the one you liked:");
            if let Some(v) = choices(
                ui,
                now("guitar").as_deref(),
                &[
                    ("too quiet", "Guitar too quiet"),
                    ("right", "About right"),
                    ("too loud", "Guitar too loud"),
                ],
            ) {
                self.answer("guitar", &v);
            }
        } else {
            ui.label("Best:");
            if let Some(v) = choices(
                ui,
                now("best").as_deref(),
                &[("A", "A"), ("B", "B"), ("C", "C"), ("D", "D")],
            ) {
                self.answer("best", &v);
            }
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label("Anything else (optional):");
            let r = ui.add(egui::TextEdit::singleline(&mut self.note).desired_width(500.0));
            if r.lost_focus() && !self.note.is_empty() {
                let n = std::mem::take(&mut self.note);
                self.answer("note", &n);
            }
        });
        ui.add_space(20.0);
        let ready = self.steps[i].complete();
        let label = if i + 1 == total {
            "Finish  (Enter)"
        } else {
            "Next  (Enter)"
        };
        if ui
            .add_enabled(
                ready,
                egui::Button::new(egui::RichText::new(label).size(24.0)).min_size(egui::vec2(260.0, 56.0)),
            )
            .clicked()
        {
            self.next();
        }
        if !ready {
            ui.label(
                egui::RichText::new("Answer the questions to go on.")
                    .small()
                    .weak(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lvl(l: f32) -> SongLevel {
        SongLevel {
            lufs: l,
            peak_db: 0.0,
        }
    }

    #[test]
    fn the_steps_are_blind_and_complete() {
        let list = List {
            songs: Vec::new(),
            target: -16.0,
            target_song: None,
        };
        let levels = [lvl(-8.0), lvl(-20.0), lvl(-6.5)];
        let mut n = 0u64;
        let st = steps(&list, &levels, &mut || {
            n += 1;
            n * 7919
        });
        assert_eq!(st.len(), 4);
        // each A/B has one levelled letter, and its cut is the song's
        for s in &st[..3] {
            let Kind::Ab { levelled } = s.kind else { panic!() };
            assert_ne!(levelled[0], levelled[1]);
            let on = levelled.iter().position(|l| *l).unwrap();
            let want = songlevel::cut_db(levels[s.song].lufs, -16.0);
            assert_eq!(s.cut(on, levels[s.song], -16.0), want);
            assert_eq!(s.cut(1 - on, levels[s.song], -16.0), 0.0);
        }
        // the target round is on the loudest, every target once
        let Kind::Targets { targets } = st[3].kind else {
            panic!()
        };
        assert_eq!(st[3].song, 2);
        let mut t = targets.to_vec();
        t.sort_by(f32::total_cmp);
        assert_eq!(t, vec![-20.0, -18.0, -16.0, -14.0]);
        let mut s = st[0].clone();
        assert!(!s.complete());
        s.answers.insert("better".into(), json!("A"));
        assert_eq!(meaning(&s, "better", "A"), Some(s.version(0)));
        s.answers.insert("guitar".into(), json!("right"));
        assert!(s.complete());
    }

    #[test]
    fn a_list_reads() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("list.json");
        std::fs::write(
            &p,
            r#"{"target": -18, "songs": [{"path": "a.feedpak", "start": 50, "length": 30}, {"path": "C:/b_p.psarc"}]}"#,
        )
        .unwrap();
        let l = List::read(&p).unwrap();
        assert_eq!(l.target, -18.0);
        assert_eq!(l.songs.len(), 2);
        assert_eq!(l.songs[0].path, d.path().join("a.feedpak"));
        assert_eq!((l.songs[0].start, l.songs[0].length), (50.0, 30.0));
        assert_eq!((l.songs[1].start, l.songs[1].length), (30.0, 40.0));
        assert_eq!(l.target_song, None);
    }
}
