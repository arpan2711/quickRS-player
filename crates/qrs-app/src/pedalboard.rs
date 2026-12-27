//! The pedalboard in the app (PLAN.md Phase 14, D26): which board plays, where boards are kept, and a song's tones
//! as boards. The Rig tile (`player/board.rs`) and the amp room draw and edit them.
//!
//! - config.json: `tone_board` (your own board), `tone_boards` (boards you saved, by name), `board_follow` (follow
//!   the song's tones; on until turned off), `tone_by_input` (the tone each guitar input last had: a dry
//!   interface like the Scarlett comes up on the board, an amp modeller like the MG-300 or a microphone keeps the
//!   tone it had, "as is" rather than the board).
//! - userdata.json: `rigs` = {song id: {part: {tone key: board}}}, a song's tone as you changed it; `rig_sounds`, the
//!   saved sound a song's tone is on (`soundlinks`, P56.3).

use qrs_audio::board::finish::{self, Measured};
use qrs_audio::board::played::Di;
use qrs_audio::board::{self, Board, Kind as BlockKind, level};
use qrs_audio::devices::rank::InputKind;
use qrs_formats::Arrangement;
use qrs_library::{Config, UserData};
use serde_json::Value;

use crate::calibrate::Kind;
use crate::captures::levels;
use crate::room::rigs::{Rig, at_level, level_json, same_sound, sound_board};
use crate::soundlinks::{self, ANY_TONE, Origin, Taken};
use crate::state::{AppState, AudioMode};

/// Your own board (the first starting board until you've made one).
pub fn my_board(cfg: &Config) -> Board {
    cfg.get("tone_board")
        .map(Board::from_json)
        .filter(|b| !b.blocks.is_empty())
        .unwrap_or_else(|| board::preset("Clean").expect("ready-made"))
}

pub fn set_my_board(cfg: &mut Config, b: &Board) {
    cfg.set("tone_board", b.to_json());
}

const MY_LEVEL: &str = "tone_board_level_app";

/// The level quickRS gave your own board (P61, D922; None: it's yours). A board still at it was never levelled by hand, and
/// a sound saved from it says so (`Rig::level_app`).
pub fn my_level_app(cfg: &Config) -> Option<f32> {
    match cfg.get(MY_LEVEL) {
        Some(v) => v.as_f64().map(|l| l as f32),
        None => Some(0.0),
    }
    .filter(|l| at_level(&my_board(cfg), *l))
}

pub fn set_my_level_app(cfg: &mut Config, l: Option<f32>) {
    cfg.set(MY_LEVEL, l.map_or(Value::Null, |l| level_json(l).into()));
}

/// The boards you saved, by name (sorted).
pub fn saved(cfg: &Config) -> Vec<(String, Board)> {
    let mut out: Vec<(String, Board)> = cfg
        .get("tone_boards")
        .and_then(Value::as_object)
        .map(|m| m.iter().map(|(k, v)| (k.clone(), Board::from_json(v))).collect())
        .unwrap_or_default();
    out.sort_by_key(|a| a.0.to_lowercase());
    out
}

/// (Only the tests still write there: `soundlinks::import_old` brings them into your sounds.)
#[cfg(test)]
pub fn save_as(cfg: &mut Config, name: &str, b: &Board) {
    let mut m = cfg
        .get("tone_boards")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    m.insert(name.to_string(), b.to_json());
    cfg.set("tone_boards", Value::Object(m));
}

/// Your own default for a model, from when a block's editor had "Save as my default" (P21.4; the old amp room's
/// went at P63.12): what you saved still goes on a new block. config.json `board_model_defaults` =
/// {model id: {knob key: value}}, the knob keys as a block's `knobs` (knobs it doesn't name keep the model's).
pub fn model_default(cfg: &Config, id: &str) -> Option<[f32; board::MAX_KNOBS]> {
    let m = cfg.get("board_model_defaults")?.get(id)?.as_object()?;
    let def = &board::MODELS[board::catalog::find(id)?];
    let mut v = def.defaults();
    for (k, x) in m {
        if let (Some(i), Some(x)) = (def.knob_index(k), x.as_f64()) {
            v[i] = def.knobs[i].clamp(x as f32);
        }
    }
    Some(v)
}

pub fn follow(cfg: &Config) -> bool {
    cfg.bool("board_follow", true)
}

pub fn set_follow(cfg: &mut Config, on: bool) {
    cfg.set("board_follow", on);
}

/// "Always my sound" (P41.1, the gigging guitarist's #6): your own sound plays on every song and part, not only until
/// the next one (config.json `board_always_mine`, off unless set). Following the song or holding one of its tones
/// turns it off.
pub fn always_mine(cfg: &Config) -> bool {
    cfg.bool("board_always_mine", false)
}

pub fn set_always_mine(cfg: &mut Config, on: bool) {
    cfg.set("board_always_mine", on);
}

/// Words that mark an input as an amp modeller (its own amps and effects: hear it "as is").
const MODELLERS: [&str; 14] = [
    "nux",
    "mg-300",
    "mg300",
    "helix",
    "pod",
    "headrush",
    "quad cortex",
    "katana",
    "spark",
    "gt-1",
    "gt-100",
    "boss gt",
    "kemper",
    "fractal",
];

pub fn is_modeller(name: &str) -> bool {
    let n = name.to_lowercase();
    MODELLERS.iter().any(|w| n.contains(w))
}

/// The tone an input starts on: what you last chose with it; for an input not seen before, the board for a dry
/// guitar input (`guitar`: an interface or a Real Tone Cable), and for an amp modeller, which shapes the tone
/// itself, or a microphone, the tone you had (`current`), unless that's the board ("as is" then).
pub fn tone_for_input(cfg: &Config, device_id: &str, name: &str, guitar: bool, current: &str) -> String {
    if let Some(t) = cfg
        .get("tone_by_input")
        .and_then(|m| m.get(device_id))
        .and_then(Value::as_str)
    {
        return t.to_string();
    }
    match (
        guitar && !crate::calibrate::is_modeller_input(cfg, device_id, name),
        current,
    ) {
        (true, _) => "board",
        (false, "board") => "as is",
        (false, t) => t,
    }
    .to_string()
}

/// Whether you picked this input's tone yourself (not the one quickRS put on).
fn tone_by_hand(cfg: &Config, device_id: &str) -> bool {
    let of = |k: &str| cfg.get(k).and_then(|m| m.get(device_id));
    // (a config from before `tone_by_hand`: any tone quickRS never puts on by itself was picked)
    of("tone_by_hand").and_then(Value::as_bool) == Some(true)
        || of("tone_by_input")
            .and_then(Value::as_str)
            .is_some_and(|t| t != "board" && t != "as is")
}

/// The tone your answer to "what's plugged in?" puts on (D940): the board for a guitar straight in, off the board
/// for anything heard as it is. None: leave it (also when you picked a tone yourself).
pub fn tone_for_answer(cfg: &Config, device_id: &str, kind: Kind, current: &str) -> Option<&'static str> {
    match kind {
        _ if tone_by_hand(cfg, device_id) => None,
        Kind::Dry if current != "board" => Some("board"),
        Kind::Modeller | Kind::Mic if current == "board" => Some("as is"),
        _ => None,
    }
}

/// You said what's plugged in (saved in `input_cal` by now): the amp and the monitoring it means.
pub fn answer_kind(st: &mut AppState, device_id: &str, kind: Kind) {
    let engine = st.audio.as_ref().map(|a| a.engine.clone());
    let current = crate::tones::outside(&st.config);
    if let Some(want) = tone_for_answer(&st.config, device_id, kind, current) {
        let spec = crate::tones::spec_for(&st.config, want);
        crate::tones::store(&mut st.config, &spec);
        if let Some(e) = &engine {
            e.set_tone(spec);
        }
        remember_input_tone(&mut st.config, device_id, want); // (so `follow_input` doesn't take it for yours)
    }
    if kind == Kind::Dry {
        st.set_monitor_choice(true);
        if let Some(e) = &engine {
            e.set_monitor(true);
        }
    }
    st.save_config();
}

pub fn remember_input_tone(cfg: &mut Config, device_id: &str, tone: &str) {
    if device_id.is_empty() {
        return;
    }
    let mut m = cfg
        .get("tone_by_input")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if m.get(device_id).and_then(Value::as_str) == Some(tone) {
        return;
    }
    m.insert(device_id.to_string(), Value::from(tone));
    cfg.set("tone_by_input", Value::Object(m));
}

/// Every frame: when the guitar input changes, put on the tone it last had (the board for a dry input, "as is"
/// for an amp modeller, when it's new); when you change the tone, remember it for this input. Returns the tone
/// put on, when it changed one.
pub fn follow_input(st: &mut AppState, seen: &mut Option<(String, String)>) -> Option<String> {
    if !matches!(st.audio_mode, AudioMode::Devices) {
        return None;
    }
    let e = st.audio.as_ref()?.engine.clone();
    let input = e.status().input?;
    let id = format!("{:?}:{}", input.device.backend, input.device.id);
    // (not the engine's: a song's own tone, or the amp room's, isn't one picked for the input, D1112)
    let tone = crate::tones::outside(&st.config).to_string();
    match seen {
        Some((sid, stone)) if *sid == id => {
            if *stone != tone {
                // (not the one `answer_kind` just put on: yours)
                let put = st.config.get("tone_by_input").and_then(|m| m.get(&id));
                if put.and_then(Value::as_str) != Some(tone.as_str()) {
                    let mut m = st
                        .config
                        .get("tone_by_hand")
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default();
                    m.insert(id.clone(), Value::from(true));
                    st.config.set("tone_by_hand", Value::Object(m));
                }
                remember_input_tone(&mut st.config, &id, &tone);
                st.save_config();
                *stone = tone;
            }
            None
        }
        _ => {
            let guitar = st
                .audio
                .as_ref()
                .and_then(|a| a.plan().input)
                .is_some_and(|i| matches!(i.kind, InputKind::RealToneCable | InputKind::Interface))
                || crate::calibrate::load(&st.config, &id).kind == Kind::Dry;
            let old = crate::calibrate::old_ids(&st.config, &id, &input.device_name);
            crate::calibrate::carry_over(&mut st.config, &id, &old);
            let want = tone_for_input(&st.config, &id, &input.device_name, guitar, &tone);
            let changed = want != tone;
            if changed {
                let spec = crate::tones::spec_for(&st.config, &want);
                crate::tones::store(&mut st.config, &spec);
                e.set_tone(spec);
            }
            remember_input_tone(&mut st.config, &id, &want);
            st.save_config();
            crate::calibrate::apply(st); // (its trim and pluck threshold)
            *seen = Some((id, want.clone()));
            changed.then_some(want)
        }
    }
}

/// One of a song part's tones as a board.
#[derive(Clone, Debug, Default)]
pub struct ToneSlot {
    pub key: String,
    /// A short name ("clean lead", "wah solo").
    pub label: String,
    /// What plays: your change, else the saved sound it's on, else RS's own.
    pub board: Board,
    /// You changed it (kept in userdata.json `rigs`): RS's own tone, or the saved sound it's on.
    pub edited: bool,
    /// The saved sound it's on (userdata.json `rig_sounds`), by its name.
    pub sound: Option<String>,
    /// That sound as saved, as it plays here (None: on none).
    pub saved: Option<Board>,
    /// RS's own tone, as it plays here (empty for `ANY_TONE`, which has none).
    pub own: Board,
    /// What the song plays on it: what it's levelled on (P61, D920).
    pub di: Di,
    /// The level quickRS gave `board` (P61, D922; None: yours). While `board` is at it, it's quickRS's to keep even.
    pub level_app: Option<f32>,
    /// RS's volume for the tone (dB).
    pub volume_db: f32,
    /// RS's tone, `own` is made from (None: `ANY_TONE`).
    pub from: Option<std::sync::Arc<qrs_formats::rig::RigTone>>,
    /// It's levelled on the reference until what the song plays on it is measured.
    pub near: bool,
}

impl ToneSlot {
    /// What your change started from: the saved sound it's on, else RS's own tone.
    pub fn came_from(&self) -> &Board {
        self.saved.as_ref().unwrap_or(&self.own)
    }
}

/// How a tone's loudness is found: measured, or only looked up (None: not known now).
type Measure<'a> = &'a dyn Fn(&Board, &Di) -> Option<Measured>;

type Look = dyn Fn(&Board, &Di, &std::cell::Cell<bool>) -> Option<Measured> + Send + Sync;

/// What finds how loud a tone is while its song is open: `levels::known_or_near` in the background, and how many it has
/// found (`levels::heard_later`). The tests' own is slow.
#[derive(Clone)]
pub(crate) struct Ears {
    look: std::sync::Arc<Look>,
    found: std::sync::Arc<dyn Fn() -> usize + Send + Sync>,
}

impl Default for Ears {
    fn default() -> Ears {
        Ears {
            look: std::sync::Arc::new(levels::known_or_near),
            found: std::sync::Arc::new(levels::heard_later),
        }
    }
}

impl std::fmt::Debug for Ears {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Ears")
    }
}

/// A knob that only sets how loud a board is, on a block on it: moved from both `from`'s and its own default, someone set
/// the loudness by hand. (Asked when a change is kept, which then says whose its level is; and of changes kept before that.)
fn louder_by_hand(b: &Board, from: &Board, old: bool) -> bool {
    let amp = b
        .blocks
        .iter()
        .position(|x| x.on && x.def().kind == BlockKind::Amp);
    b.blocks.iter().enumerate().filter(|(_, x)| x.on).any(|(i, x)| {
        let d = x.def();
        let after = amp.is_none_or(|a| i > a);
        let k = match (d.id, d.kind) {
            ("amp_nam", _) => "output",
            ("pedal_nam", _) if after => "output",
            ("studio_comp", _) => "makeup",
            ("cab_ir", _) => "level",
            (_, BlockKind::Eq) if after => "level",
            _ => return false,
        };
        let (Some(v), Some(n)) = (x.get(k), d.knob_index(k)) else {
            return false;
        };
        let was = |v0: f32| (v - v0).abs() < 0.05;
        // (kept before P61, `old`: quickRS's own make-up of then sits in these knobs, and today's is another. Only a value
        // on a half dB is taken for a hand's; round 3: Johnny B. Goode's capture at -3.6)
        if old && ((v * 2.0) - (v * 2.0).round()).abs() > 0.015 {
            return false;
        }
        !was(d.knobs[n].def)
            && !from
                .blocks
                .iter()
                .any(|o| o.model == x.model && o.get(k).is_some_and(was))
    })
}

/// You put a sound on this tone of a song, or changed it.
pub fn is_changed(ud: &UserData, sid: &str, part: &str, key: &str) -> bool {
    soundlinks::linked(ud, sid, part, key).is_some()
        || soundlinks::entry(ud, "rigs", sid, part, key).is_some()
}

/// What of a song's tones is waited for until it's measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    No,
    /// What's heard (`SongRig::warm`).
    Heard,
    /// (the surveys and the tests)
    #[cfg_attr(not(any(test, feature = "shots")), allow(dead_code))]
    All,
}

/// What a song's tone plays (P56, the Rig tile's line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotState {
    /// RS's own tone, untouched.
    Own,
    /// RS's own tone as you changed it.
    Changed,
    /// A saved sound (`ToneSlot::sound`), as saved or changed since in this song.
    Sound { edited: bool },
}

/// What a tone was on before `use_sound`, `own_again` or `save_as`, for Undo (`put_back`).
#[derive(Clone, Debug, PartialEq)]
pub struct Was {
    /// What played.
    pub board: Board,
    link: Option<Value>,
    edit: Option<Value>,
}

/// A song part's tones as boards, and where its chart changes tone.
#[derive(Clone, Debug, Default)]
pub struct SongRig {
    pub sid: String,
    pub part: String,
    pub tones: Vec<ToneSlot>,
    /// (chart time, tone index), in time order.
    pub changes: Vec<(f64, usize)>,
    pub base: usize,
    /// A tone's loudness is being measured: `levels::heard_later` when it was asked for (None: all are known).
    pub waiting: Option<usize>,
    /// The tone being heard, whose right level is known by now: it gets it when it's heard next (P61), never in the
    /// middle of it.
    pub held: Option<usize>,
    pub(crate) song: crate::captures::auto::SongHint,
    pub(crate) ears: Ears,
}

impl SongRig {
    /// The part's tones, each on the saved sound it's linked to and with your changes. None when its song has no tone
    /// definitions, like most custom songs, unless you put the part on a sound (its one tone is `ANY_TONE` then).
    /// Your changed tones are brought to the song's loudness from what was measured as the song opened (`measured`).
    pub fn new(arr: &Arrangement, sid: &str, part: &str, ud: &UserData) -> Option<SongRig> {
        SongRig::with(arr, sid, part, ud, Wait::No, Ears::default())
    }

    /// The tones a song starts on: the one before any change, and the one its first note is played on.
    pub fn first(arr: &Arrangement) -> Vec<usize> {
        let find = |n: &str| arr.rig.iter().position(|t| t.key == n || t.label() == n);
        let base = find(&arr.base_tone).unwrap_or(0);
        let note = arr
            .notes
            .iter()
            .map(|n| n.time)
            .chain(arr.chords.iter().map(|c| c.time));
        let t = note.fold(f64::INFINITY, f64::min);
        let on = arr.tones.iter().filter(|c| c.time <= t + 1e-6);
        let on = on
            .max_by(|a, b| a.time.total_cmp(&b.time))
            .and_then(|c| find(&c.name));
        let mut v = vec![base];
        v.extend(on.filter(|i| *i != base));
        v
    }

    /// `new`, measuring what isn't measured yet: up to some tenths of a second a tone, so on the loading thread. (Tone by tone
    /// on a few threads first, so a song with six of them doesn't open slower; what they measured is kept.)
    #[cfg(any(test, feature = "shots"))]
    pub fn measured(arr: &Arrangement, sid: &str, part: &str, ud: &UserData) -> Option<SongRig> {
        SongRig::measure(arr, sid, part, ud, Wait::All)
    }

    /// For the loading thread: how loud what's heard is measured and kept, for the song's own `new`. Not RS's own tone under
    /// one you changed, or under your sound: that's done in the background.
    pub fn warm(arr: &Arrangement, sid: &str, part: &str, ud: &UserData) {
        SongRig::measure(arr, sid, part, ud, Wait::Heard);
    }

    fn measure(arr: &Arrangement, sid: &str, part: &str, ud: &UserData, wait: Wait) -> Option<SongRig> {
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..if arr.rig.len() > 1 {
                arr.rig.len().min(4)
            } else {
                0
            } {
                s.spawn(|| {
                    while let Some(t) = arr
                        .rig
                        .get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                    {
                        let one = Arrangement {
                            rig: vec![t.clone()],
                            artist: arr.artist.clone(),
                            title: arr.title.clone(),
                            is_bass: arr.is_bass,
                            ..Arrangement::new(part)
                        };
                        SongRig::with(&one, sid, part, ud, wait, Ears::default());
                    }
                });
            }
        });
        SongRig::with(arr, sid, part, ud, wait, Ears::default())
    }

    fn with(
        arr: &Arrangement,
        sid: &str,
        part: &str,
        ud: &UserData,
        wait: Wait,
        ears: Ears,
    ) -> Option<SongRig> {
        let mut rig = SongRig {
            sid: sid.to_string(),
            part: part.to_string(),
            tones: Vec::new(),
            changes: Vec::new(),
            base: 0,
            waiting: None,
            held: None,
            song: crate::captures::auto::SongHint::new(&arr.artist, &arr.title),
            ears,
        };
        if arr.rig.is_empty() {
            rig.tones.push(ToneSlot {
                key: ANY_TONE.into(),
                label: "whole song".into(),
                ..Default::default()
            });
            rig.level(ud, None, true, wait);
            // (a link whose sound is gone and no change: nothing to play)
            return (rig.state(0) != SlotState::Own).then_some(rig);
        }
        rig.tones = arr
            .rig
            .iter()
            .map(|t| ToneSlot {
                key: t.key.clone(),
                label: t.label(),
                di: Di::of(t),
                volume_db: t.volume_db,
                from: Some(std::sync::Arc::new(t.clone())),
                near: true,
                ..Default::default()
            })
            .collect();
        let find = |name: &str| arr.rig.iter().position(|t| t.key == name || t.label() == name);
        rig.base = find(&arr.base_tone).unwrap_or(0);
        rig.changes = arr
            .tones
            .iter()
            .filter_map(|c| find(&c.name).map(|i| (c.time, i)))
            .collect();
        rig.changes.sort_by(|a, b| a.0.total_cmp(&b.0));
        rig.level(ud, None, true, wait);
        let tones = &mut rig.tones;
        // two tones with the same short label get their full keys' endings told apart
        for i in 0..tones.len() {
            if tones.iter().filter(|o| o.label == tones[i].label).count() > 1 {
                tones[i].label = format!("{} {}", tones[i].label, i + 1);
            }
        }
        Some(rig)
    }

    /// How strong the part's own notes are on the strings its tones are levelled on (dBFS: the level of their louder
    /// 100 ms, as `inputguard::Match::strength` hears the player), for learning the player's hand against. None: a bass,
    /// or no tone with notes enough.
    pub fn picked_db(&self) -> Option<f32> {
        let mut levels: Vec<f32> = Vec::new();
        for t in &self.tones {
            let Di::Played(p) = &t.di else { continue };
            if p.bass {
                return None;
            }
            let x = t.di.samples();
            let all = x.chunks_exact(4800).map(crate::inputguard::Window::of);
            let all: Vec<crate::inputguard::Window> = all.collect();
            let most = all.iter().fold(-120.0f32, |m, w| m.max(w.peak));
            levels.extend(
                all.iter()
                    .filter(|w| w.peak > (most - 40.0).max(-100.0))
                    .map(|w| w.rms),
            );
        }
        levels.sort_by(f32::total_cmp);
        // (as `inputguard`'s percentile; a second of playing at least)
        levels
            .get((levels.len() * 9 / 10).min(levels.len().checked_sub(10)?))
            .copied()
    }

    /// The tone in force at chart time `t`.
    pub fn at(&self, t: f64) -> usize {
        self.changes
            .iter()
            .take_while(|(time, _)| *time <= t + 1e-6)
            .last()
            .map(|c| c.1)
            .unwrap_or(self.base)
    }

    /// What tone `i` plays, by where it comes from.
    pub fn state(&self, i: usize) -> SlotState {
        match self.tones.get(i) {
            Some(t) if t.sound.is_some() => SlotState::Sound { edited: t.edited },
            Some(t) if t.edited => SlotState::Changed,
            _ => SlotState::Own,
        }
    }

    /// Every tone read again from userdata.json (a sound saved over, renamed or deleted elsewhere).
    pub fn resolve(&mut self, ud: &UserData) {
        self.level(ud, None, true, Wait::No);
    }

    /// Every frame: the tones levelled whose loudness was being measured (as the song opened, or a sound just put on one).
    /// `hearing`: the tone being played on now, left as it is until it isn't; `pos`: where the song is (after a seek the
    /// tone there is the next one measured). True when one changed.
    pub fn settle(&mut self, ud: &UserData, pos: f64, hearing: Option<usize>) -> bool {
        let landed = self.waiting.is_some_and(|w| w != (self.ears.found)());
        let free = self.held.is_some() && self.held != hearing;
        if landed || free {
            self.level(ud, Some((pos, hearing)), false, Wait::No);
        }
        landed || free
    }

    /// The tones made and levelled, in the order the song comes to them from `now` (where it is, and the tone being heard):
    /// it's the order they're measured in. `all`, or only those not measured yet. `wait`: what's measured now, for the
    /// loading thread; else in the background,
    /// and on the reference until then.
    fn level(&mut self, ud: &UserData, now: Option<(f64, Option<usize>)>, all: bool, wait: Wait) {
        let (pos, hearing) = now.unwrap_or((0.0, None));
        let ears = self.ears.clone();
        let found = (ears.found)();
        let mut order = vec![self.at(pos)];
        let next = self.changes.iter().filter(|c| c.0 > pos).chain(&self.changes);
        for i in next.map(|c| c.1).chain(0..self.tones.len()) {
            if !order.contains(&i) {
                order.push(i);
            }
        }
        self.held = None;
        for i in order {
            let Some(t) = self.tones.get(i).filter(|t| all || t.near).cloned() else {
                continue;
            };
            let missed = std::cell::Cell::new(false);
            if let Some(from) = t.from.as_ref().filter(|_| t.near) {
                let near = |b: &Board| levels::measure(b, &Di::Reference(t.di.bass()));
                let changed = is_changed(ud, &self.sid, &self.part, &t.key);
                let mut own = match wait {
                    // (as it was made when the song was opened: on the reference, kept)
                    Wait::No => crate::captures::song_board_near(from, &self.song, &|b, d| match d {
                        Di::Reference(_) => near(b),
                        Di::Old(_) => levels::measure(b, d),
                        Di::Played(_) => (ears.look)(b, d, &missed).unwrap_or_else(|| near(b)),
                    }),
                    Wait::Heard if changed => {
                        crate::captures::song_board_near(from, &self.song, &|b, _| near(b))
                    }
                    Wait::Heard | Wait::All => crate::captures::song_board_in(from, &self.song),
                };
                // (P38.2: a capture whose file is gone plays the model of ours beside it, never dry)
                crate::captures::heal(&mut own);
                self.tones[i].own = own;
            }
            if wait != Wait::No {
                self.resolve_with(i, ud, &|b, d| Some(levels::measure(b, d)));
            } else {
                self.resolve_with(i, ud, &|b, d| (ears.look)(b, d, &missed));
            }
            let s = &mut self.tones[i];
            s.near = missed.get();
            if hearing == Some(i) && !all && !s.near && s.board.to_json() != t.board.to_json() {
                self.held = Some(i);
                self.tones[i] = t;
            }
        }
        let waits = self
            .tones
            .iter()
            .enumerate()
            .any(|(i, t)| t.near && self.held != Some(i));
        self.waiting = waits.then_some(found);
    }

    fn resolve_one(&mut self, i: usize, ud: &UserData) {
        let ears = self.ears.clone();
        let now = (ears.found)();
        let missed = std::cell::Cell::new(false);
        self.resolve_with(i, ud, &|b, d| (ears.look)(b, d, &missed));
        if missed.get() {
            self.tones[i].near = true;
            self.waiting = Some(self.waiting.map_or(now, |w| w.min(now)));
        }
    }

    fn resolve_with(&mut self, i: usize, ud: &UserData, measure: Measure) {
        let Some(t) = self.tones.get_mut(i) else { return };
        let on =
            soundlinks::linked(ud, &self.sid, &self.part, &t.key).and_then(|n| soundlinks::sound(ud, &n));
        // (P61, D922: a board whose level quickRS chose plays as loud as the part's other tones; a level set by hand stays)
        let even = |b: &mut Board| {
            if let Some(l) = measure(b, &t.di).and_then(|m| finish::level_for(&m)) {
                b.level_db = l;
            }
            Some(b.level_db)
        };
        t.level_app = Some(t.own.level_db);
        let sound = on
            .as_ref()
            .filter(|r| r.levelled_here())
            .map(|r| r.board.level_db);
        t.saved = on.as_ref().map(|r| {
            let mut b = sound_board(r);
            crate::captures::heal(&mut b);
            t.level_app = r.levelled_here().then(|| even(&mut b)).flatten();
            b
        });
        t.sound = on.map(|r| r.name);
        let edit = soundlinks::entry(ud, "rigs", &self.sid, &self.part, &t.key);
        t.edited = edit.is_some();
        let board = match edit {
            Some(v) => {
                let mut b = soundlinks::kept_board(v);
                crate::captures::heal(&mut b);
                let here = levelled_here(v, &b, t, sound, measure);
                t.level_app = here.then(|| even(&mut b)).flatten();
                b
            }
            None => t.came_from().clone(),
        };
        // (the same sound keeps its blocks' ids: the engine has nothing to change but the level, and a unit being looked
        // at stays the one looked at)
        t.board.level_db = board.level_db;
        if !same_sound(&board, &t.board) {
            t.board = board.renewed();
        }
    }

    /// Keep your change to tone `i` (saves userdata.json). Back at what it came from, there's no change to keep.
    pub fn keep(&mut self, i: usize, board: &Board, ud: &mut UserData) {
        let Some(slot) = self.tones.get_mut(i) else {
            return;
        };
        slot.board = board.clone();
        slot.edited = !same_sound(board, slot.came_from());
        if slot.edited {
            let mut v = board.to_json();
            // (whose the level is, said: round 3. `level_app` beside it is for a build before that; null: it's yours)
            let here = slot.level_app.is_some_and(|l| at_level(board, l))
                && !louder_by_hand(board, slot.came_from(), false);
            v["level_by"] = crate::room::rigs::level_by(here).into();
            v["level_app"] = slot.level_app.filter(|_| here).map(level_json).into();
            soundlinks::put(ud, "rigs", &self.sid, &self.part, &slot.key, v);
            ud.save();
        } else if soundlinks::take(ud, "rigs", &self.sid, &self.part, &slot.key).is_some() {
            ud.save();
        }
    }

    fn was(&self, i: usize, ud: &UserData) -> Option<Was> {
        let t = self.tones.get(i)?;
        let of = |root: &str| soundlinks::entry(ud, root, &self.sid, &self.part, &t.key).cloned();
        Some(Was {
            board: t.board.clone(),
            link: of("rig_sounds"),
            edit: of("rigs"),
        })
    }

    /// Put tone `i` on a saved sound, for this song from now on (saves). Your change to it goes; what was there, for
    /// Undo.
    pub fn use_sound(&mut self, i: usize, r: &Rig, ud: &mut UserData) -> Option<Was> {
        let was = self.was(i, ud)?;
        soundlinks::link(ud, &self.sid, &self.part, &self.tones[i].key, &r.name);
        self.resolve_one(i, ud);
        Some(was)
    }

    /// RS's own tone back on tone `i` (saves): the link and your change go; what was there, for Undo.
    pub fn own_again(&mut self, i: usize, ud: &mut UserData) -> Option<Was> {
        let was = self.was(i, ud)?;
        soundlinks::unlink(ud, &self.sid, &self.part, &self.tones[i].key);
        self.resolve_one(i, ud);
        Some(was)
    }

    /// Tone `i` as it was (saves): its link and your change, as they were kept.
    pub fn put_back(&mut self, i: usize, was: &Was, ud: &mut UserData) {
        let Some(t) = self.tones.get(i) else { return };
        for (root, v) in [("rig_sounds", &was.link), ("rigs", &was.edit)] {
            match v {
                Some(v) => soundlinks::put(ud, root, &self.sid, &self.part, &t.key, v.clone()),
                None => {
                    soundlinks::take(ud, root, &self.sid, &self.part, &t.key);
                }
            }
        }
        ud.save();
        self.resolve_one(i, ud);
    }

    /// Where a sound saved from tone `i` comes from ("Reptilia · lead"; `title` is the song's).
    pub fn origin(&self, i: usize, title: &str) -> Option<Origin> {
        let t = self.tones.get(i)?;
        Some(Origin {
            sid: self.sid.clone(),
            part: self.part.to_lowercase(),
            tone: t.key.clone(),
            title: format!("{title} \u{b7} {}", t.label),
        })
    }

    /// Save what tone `i` plays as the sound `name`, which is this tone's from now on (P56, the tile's Save and Save
    /// as). A name that's taken needs `replace`; every song on that sound changes with it.
    pub fn save_as(
        &mut self,
        i: usize,
        name: &str,
        title: &str,
        replace: bool,
        ud: &mut UserData,
    ) -> Result<Rig, Taken> {
        let (Some(from), Some(t)) = (self.origin(i, title), self.tones.get(i)) else {
            return Err(Taken(name.to_string()));
        };
        let by_app = t.level_app;
        let r = soundlinks::save_sound(ud, name, &t.board, Some(from), replace)?;
        soundlinks::note_level(ud, &r.name, by_app);
        self.resolve(ud);
        Ok(r)
    }
}

/// Whether quickRS chose the level of `t` as it was changed and kept (`v`, its board `b`).
/// - Since round 3 the change says whose it is (`level_by`), and that is all that counts.
/// - A change kept in P61 before that noted quickRS's level (`level_app`): the board still at it, with no loudness knob
///   moved, is quickRS's.
/// - Before P61 nothing was noted, and quickRS's own old level looked like one set by hand one time in five (the round 3
///   review: Taken for a Fool's fuzz 2.4 LU under its neighbours, Johnny B. Goode 5.8 LU under every song). A level on a
///   half dB, where the level knob stops, is quickRS's when it's within `OLD_APART_DB` of the level the tone's own board
///   had then, worked out again, or exactly one quickRS gave without measuring: the sound's the change was made on, or
///   (before P41.1) the trim for RS's volume. Any other is yours, and stays to the tenth of a dB (D1091: that margin
///   round the trim, 0 dB for most tones, brought tones turned down by hand back 5 to 7 dB louder). In doubt it's
///   yours: a tone a little uneven is better than a setting lost.
///
/// `sound`: the level of the sound it was made on, as saved, when quickRS chose that.
fn levelled_here(v: &Value, b: &Board, t: &ToneSlot, sound: Option<f32>, measure: Measure) -> bool {
    if let Some(here) = crate::room::rigs::level_by_of(v) {
        return here;
    }
    let noted = v.get("level_app").is_some();
    if louder_by_hand(b, t.came_from(), !noted) {
        return false;
    }
    if let Some(here) = level_chosen_here(v, b) {
        return here;
    }
    if sound.is_some_and(|l| at_level(b, l)) {
        return true;
    }
    // (`t.level_app` is still that of the board it was made on. None there: that sound's level is yours too)
    let from = t.level_app.is_some() && at_level(b, t.came_from().level_db);
    let old = level::old_trim(t.volume_db);
    if from || at_level(b, old) && !kept_since_levelled(v) {
        return true;
    }
    // (the tone's own board on the DI of then: the level it had, but for what has moved into its chain since. Not known
    // yet: yours until it is, so nothing kept meanwhile loses it)
    let was = (!t.own.blocks.is_empty())
        .then(|| measure(&t.own, &Di::Old(t.di.bass())))
        .flatten();
    was.is_some_and(|m| (level::TARGET_LUFS + old - m.lufs - b.level_db).abs() <= OLD_APART_DB)
}

/// A change kept before P61 (`v`) shows it was kept by a build that measured its song tones (P41.1 on), so a bare trim
/// or 0 dB on it isn't quickRS's: its gate has the Range that came with that. (One kept earlier and again since has the
/// Range `Block::from_json` gives an old gate. No gate: it can't be told.)
fn kept_since_levelled(v: &Value) -> bool {
    let blocks = v.get("blocks").and_then(Value::as_array);
    blocks.into_iter().flatten().any(|b| {
        let knob = |k: &str| b.get("knobs").and_then(|n| n.get(k)).and_then(Value::as_f64);
        b.get("model").and_then(Value::as_str) == Some("gate")
            && knob("range").is_some_and(|r| r > -89.9 || knob("key") != Some(1.0))
    })
}

/// A level kept before P61 this near one quickRS gave the tone then is quickRS's (dB). What it gave then can only be worked
/// out again roughly (the target on the reference of then, RS's volume added: exact for two of the owner's seven
/// changes that are surely quickRS's, 1.2 to 4.5 dB off for the others, whose captures have changed since), and a
/// level turned by hand was turned further than this.
const OLD_APART_DB: f32 = 1.5;

/// `levelled_here`, as far as the kept change alone tells (None: it doesn't).
pub fn level_chosen_here(v: &Value, b: &Board) -> Option<bool> {
    if let Some(here) = crate::room::rigs::level_by_of(v) {
        return Some(here);
    }
    if let Some(l) = v.get("level_app") {
        return Some(l.as_f64().is_some_and(|l| at_level(b, l as f32)));
    }
    let halves = b.level_db * 2.0;
    (at_level(b, 0.0) && !kept_since_levelled(v) || (halves - halves.round()).abs() > 0.015).then_some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use qrs_formats::model::ToneChange;
    use qrs_formats::rig::RigTone;

    fn tone(key: &str, desc: &str, amp: &str) -> RigTone {
        let v: Value = serde_json::from_str(&format!(
            r#"{{"Key":"{key}","ToneDescriptors":["$[1]{desc}"],"GearList":{{"Amp":{{"Key":"{amp}","KnobValues":{{}}}},"Cabinet":{{"Key":"Cab_Marshall1960a_57_Edge"}}}}}}"#
        ))
        .unwrap();
        RigTone::from_json(&v).unwrap()
    }

    #[test]
    fn a_song_rig_follows_the_chart_and_keeps_edits() {
        let mut arr = Arrangement::new("Lead");
        arr.rig = vec![
            tone("Song_clean", "CLEAN", "Amp_TW22"),
            tone("Song_dist", "DISTORTION", "Amp_MarshallJCM800"),
        ];
        arr.base_tone = "Song_clean".into();
        arr.tones = vec![
            ToneChange {
                time: 30.0,
                name: "Song_dist".into(),
            },
            ToneChange {
                time: 60.0,
                name: "Song_clean".into(),
            },
        ];
        let dir = std::env::temp_dir().join(format!("qrs-rig-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut ud = UserData::load(dir.join("userdata.json"));
        let mut rig = SongRig::new(&arr, "song|key", "Lead", &ud).unwrap();
        assert_eq!(rig.tones[0].label, "clean");
        assert_eq!(rig.at(0.0), 0);
        assert_eq!(rig.at(45.0), 1);
        assert_eq!(rig.at(61.0), 0);
        // (the amp after the gentle gate a driven tone gets, P38.2)
        let amp = rig.tones[1]
            .board
            .blocks
            .iter()
            .position(|x| x.def().id == "amp_lead")
            .expect("amp_lead");
        // change the dist tone, load again: the change is kept
        let mut b = rig.tones[1].board.clone();
        b.blocks[amp].set("gain", 9.0);
        rig.keep(1, &b, &mut ud);
        let ud2 = UserData::load(dir.join("userdata.json"));
        let rig2 = SongRig::new(&arr, "song|key", "Lead", &ud2).unwrap();
        assert!(rig2.tones[1].edited);
        assert_eq!(rig2.tones[1].board.blocks[amp].get("gain"), Some(9.0));
        rig.own_again(1, &mut ud);
        let ud3 = UserData::load(dir.join("userdata.json"));
        assert!(!SongRig::new(&arr, "song|key", "Lead", &ud3).unwrap().tones[1].edited);
    }

    /// A part that picks single notes on a clean tone, then strums on a driven one, twice.
    fn verse_and_chorus() -> Arrangement {
        use qrs_formats::model::{Chord, Note};
        let mut arr = Arrangement::new("Lead");
        arr.rig = vec![
            tone("Song_clean", "CLEAN", "Amp_TW22"),
            tone("Song_dist", "DISTORTION", "Amp_MarshallJCM800"),
        ];
        arr.base_tone = "Song_clean".into();
        for bar in 0..4 {
            let from = bar as f64 * 20.0;
            if bar > 0 {
                arr.tones.push(ToneChange {
                    time: from,
                    name: ["Song_clean", "Song_dist"][bar % 2].into(),
                });
            }
            for i in 0..40 {
                let t = from + i as f64 * 0.5;
                if bar % 2 == 0 {
                    arr.notes.push(Note::new(t, 2 + i % 3, 5));
                } else {
                    arr.chords.push(Chord {
                        time: t,
                        notes: (0..6).map(|s| Note::new(t, s, 2)).collect(),
                        ..Default::default()
                    });
                }
            }
        }
        board::played::mark(&mut arr);
        arr
    }

    /// How loud tone `i` of the part is on more of what's played on it than it was levelled on.
    fn plays_at(arr: &Arrangement, i: usize, b: &Board) -> f32 {
        let di = Di::Played(Arc::new(board::played::at_length(arr, i, 5, 3.0).unwrap()));
        finish::measure(b, &di).lufs + b.level_db
    }

    #[test]
    fn a_tone_change_never_drops() {
        // (P61, D920: levelled on one reference DI, the clean tone's single notes came out dB under the driven chords)
        let arr = verse_and_chorus();
        let dir = tempfile::tempdir().unwrap();
        let ud = UserData::load(dir.path().join("userdata.json"));
        let rig = SongRig::measured(&arr, "s", "Lead", &ud).unwrap();
        let l: Vec<f32> = (0..2).map(|i| plays_at(&arr, i, &rig.tones[i].board)).collect();
        assert!((l[0] - l[1]).abs() < 1.0, "{l:?}");
        assert!((l[0] - level::TARGET_LUFS).abs() < 1.0, "{l:?}");
    }

    #[test]
    fn a_kept_change_plays_as_loud_as_the_songs_other_tones() {
        // (P61, D922: You Only Live Once. The owner's kept clean and dist boards had quickRS's own old level on them, 8 dB
        // over the third tone, which they had never changed)
        let arr = verse_and_chorus();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("userdata.json");
        let mut ud = UserData::load(path.clone());
        let mut b = SongRig::measured(&arr, "s", "Lead", &ud).unwrap().tones[1]
            .board
            .clone();
        let amp = b
            .blocks
            .iter()
            .position(|x| x.def().kind == BlockKind::Amp)
            .unwrap();
        b.blocks[amp].set("gain", 9.5);
        let yours = ((old_level(&arr, 1) + 4.0) * 2.0).round() / 2.0;
        let mut kept = |level: f32, by_app: Option<f32>| {
            b.level_db = level;
            let mut v = b.to_json();
            if let Some(l) = by_app {
                v["level_app"] = level_json(l).into();
            }
            soundlinks::put(&mut ud, "rigs", "s", "Lead", "Song_dist", v);
            ud.save();
            let ud = UserData::load(path.clone());
            let r = SongRig::measured(&arr, "s", "Lead", &ud).unwrap();
            assert!(r.tones[1].edited);
            assert_eq!(r.tones[1].board.blocks[amp].get("gain"), Some(9.5));
            r.tones[1].board.clone()
        };
        // quickRS's own level (an old one, or one it wrote down): evened
        for (level, by_app) in [(0.38, None), (-3.0, Some(-3.0))] {
            let l = plays_at(&arr, 1, &kept(level, by_app));
            assert!((l - level::TARGET_LUFS).abs() < 1.0, "{level}: {l}");
        }
        // the owner's: theirs (kept before P61: on a half dB and far from any level quickRS gave the tone then)
        for (level, by_app) in [(yours, None), (4.0, Some(-3.0)), (0.5, Some(0.0))] {
            assert_eq!(kept(level, by_app).level_db, level);
        }
    }

    /// The level quickRS gave tone `i` before P61: the target on the reference of then, RS's volume added.
    fn old_level(arr: &Arrangement, i: usize) -> f32 {
        let own = SongRig::measured(arr, "s", "Lead", &UserData::default())
            .unwrap()
            .tones[i]
            .own
            .clone();
        let m = levels::measure(&own, &Di::Old(false));
        level::TARGET_LUFS + level::old_trim(arr.rig[i].volume_db) - m.lufs
    }

    /// Round 3, High 2: a change kept before P61 whose level happens to sit on a half dB was taken for one set by hand
    /// (Taken for a Fool's fuzz, 2.4 LU under its neighbours), and so was quickRS's own make-up in a capture's Output
    /// (Johnny B. Goode, 5.8 LU under every song). Two signs together make an old level yours.
    #[test]
    fn an_old_level_is_yours_only_on_a_half_db_far_from_quickrs_own() {
        let arr = verse_and_chorus();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("userdata.json");
        let mut ud = UserData::load(path.clone());
        let mut b = SongRig::measured(&arr, "s", "Lead", &ud).unwrap().tones[1]
            .board
            .clone();
        let amp = b
            .blocks
            .iter()
            .position(|x| x.def().kind == BlockKind::Amp)
            .unwrap();
        b.blocks[amp].set("gain", 9.5);
        let auto = old_level(&arr, 1);
        let half = |l: f32| (l * 2.0).round() / 2.0;
        let mut kept = |level: f32| {
            b.level_db = level;
            soundlinks::put(&mut ud, "rigs", "s", "Lead", "Song_dist", b.to_json());
            ud.save();
            let r = SongRig::measured(&arr, "s", "Lead", &UserData::load(path.clone())).unwrap();
            (r.tones[1].board.clone(), r.tones[1].level_app)
        };
        // quickRS's old level, which fell on a half dB: evened with the others
        let (now, app) = kept(half(auto));
        assert!(app.is_some(), "{auto}: taken for one set by hand");
        assert!((plays_at(&arr, 1, &now) - level::TARGET_LUFS).abs() < 1.0);
        // turned by hand, 3 dB and more away: stays to the tenth
        for l in [half(auto) + 3.0, half(auto) - 4.5] {
            let (now, app) = kept(l);
            assert_eq!((now.level_db, app), (l, None));
        }
    }

    /// Round 4, M1: a tone turned down by hand in 0.6.x came back 5 to 7 dB louder, its level within 1.5 dB of the 0 dB
    /// most tones had for a trim. The half dBs the knob stops at, all along it, and levels off them.
    #[test]
    fn an_old_level_set_by_hand_survives_the_update() {
        let arr = verse_and_chorus();
        for (i, gain) in [(0, 1.0), (0, 8.0), (1, 9.5), (1, 2.0)] {
            let own = SongRig::measured(&arr, "s", "Lead", &UserData::default())
                .unwrap()
                .tones[i]
                .board
                .clone();
            let auto = old_level(&arr, i);
            let mut b = own.clone();
            let kind = |k| move |x: &board::Block| x.def().kind == k;
            let amp = b.blocks.iter().position(kind(BlockKind::Amp)).unwrap();
            b.blocks[amp].set("gain", gain);
            let gate = b.blocks.iter().position(|x| x.def().id == "gate");
            assert!(gate.is_some(), "each song tone has one");
            let kept = |v: Value| {
                let mut ud = UserData::default();
                soundlinks::put(&mut ud, "rigs", "s", "Lead", &arr.rig[i].key, v);
                let r = SongRig::measured(&arr, "s", "Lead", &ud).unwrap();
                (r.tones[i].board.level_db, r.tones[i].level_app.is_some())
            };
            for l in (-24..=24).map(|h| h as f32 / 2.0) {
                b.level_db = l;
                let (now, here) = kept(b.to_json());
                if (l - auto).abs() <= OLD_APART_DB {
                    assert!(here, "tone {i}: {l} beside {auto}");
                } else {
                    assert_eq!(
                        (now, here),
                        (l, false),
                        "tone {i}, gain {gain}, quickRS's own {auto}"
                    );
                }
            }
            // off the half dB: nobody set it
            for l in [auto, -1.37, 0.38, auto - 6.13] {
                b.level_db = l;
                assert!(kept(b.to_json()).1, "{l}");
            }
            // an old gate, as those builds wrote it and as it is once read and kept again: 0.0 is quickRS's
            if let Some(g) = gate {
                b.level_db = 0.0;
                let mut v = b.to_json();
                for k in ["range", "key"] {
                    v["blocks"][g]["knobs"].as_object_mut().unwrap().remove(k);
                }
                assert!(kept(v.clone()).1);
                assert!(kept(Board::from_json(&v).to_json()).1);
            }
        }
    }

    /// A change made on a sound: at that sound's level it's quickRS's when the sound's is, and yours when that is.
    #[test]
    fn an_old_change_on_a_sound_follows_whose_the_sounds_level_is() {
        let arr = verse_and_chorus();
        let own = SongRig::measured(&arr, "s", "Lead", &UserData::default()).unwrap();
        let mut b = own.tones[1].board.clone();
        for by in ["you", "quickrs"] {
            let mut ud = UserData::default();
            b.level_db = old_level(&arr, 1).round() - 7.0;
            soundlinks::save_sound(&mut ud, "Mine", &b, None, false).unwrap();
            ud.other["room_rigs"][0]["level_by"] = by.into();
            soundlinks::link(&mut ud, "s", "Lead", "Song_dist", "Mine");
            let mut v = b.to_json();
            v["blocks"][0]["on"] = false.into();
            soundlinks::put(&mut ud, "rigs", "s", "Lead", "Song_dist", v);
            let r = SongRig::measured(&arr, "s", "Lead", &ud).unwrap();
            assert_eq!(r.tones[1].level_app.is_some(), by == "quickrs");
            assert_eq!(r.tones[1].board.level_db == b.level_db, by == "you");
        }
    }

    /// ... and a kept change says whose its level is from now on (`level_by`): no number is read for it, so a level set by
    /// hand to exactly what quickRS had given, or to 0, stays (round 3 L1).
    #[test]
    fn a_kept_change_says_whose_its_level_is() {
        let arr = verse_and_chorus();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("userdata.json");
        let mut ud = UserData::load(path.clone());
        let mut rig = SongRig::measured(&arr, "s", "Lead", &ud).unwrap();
        let mut b = rig.tones[1].board.clone();
        let amp = b
            .blocks
            .iter()
            .position(|x| x.def().kind == BlockKind::Amp)
            .unwrap();
        b.blocks[amp].set("gain", 2.0);
        rig.keep(1, &b, &mut ud);
        let v = soundlinks::entry(&ud, "rigs", "s", "Lead", "Song_dist")
            .unwrap()
            .clone();
        assert_eq!(v["level_by"], "quickrs");
        // (theirs, at a level a number alone would give to quickRS: 0, off any half dB, the level quickRS noted)
        for level in [0.0, 0.3, b.level_db] {
            let mut v = v.clone();
            v["level"] = level_json(level).into();
            v["level_by"] = "you".into();
            soundlinks::put(&mut ud, "rigs", "s", "Lead", "Song_dist", v);
            let r = SongRig::measured(&arr, "s", "Lead", &ud).unwrap();
            assert!((r.tones[1].board.level_db - level).abs() < 0.006, "{level}");
            assert_eq!(r.tones[1].level_app, None, "{level}");
        }
        // a loudness knob in the chain moved by hand: said when it's kept, not found out later
        let mut rig = SongRig::measured(&arr, "s", "Lead", &UserData::default()).unwrap();
        let mut c = rig.tones[1].board.clone();
        c.blocks.push(
            qrs_audio::board::Block::of("studio_comp")
                .unwrap()
                .with("makeup", 6.0),
        );
        rig.keep(1, &c, &mut ud);
        let v = soundlinks::entry(&ud, "rigs", "s", "Lead", "Song_dist").unwrap();
        assert_eq!(v["level_by"], "you");
    }

    /// Ears that take their time: two boards at a time, and only when `land` says so.
    #[derive(Default)]
    struct Slow {
        under_way: Vec<String>,
        known: Vec<String>,
        /// What was asked for, in the order it was taken on.
        taken: Vec<String>,
    }

    fn slow() -> (Ears, Arc<std::sync::Mutex<Slow>>) {
        let s = Arc::new(std::sync::Mutex::new(Slow::default()));
        let (a, b) = (s.clone(), s.clone());
        let ears = Ears {
            look: Arc::new(move |_, d, missed| {
                let (mut s, k) = (a.lock().unwrap(), d.key());
                let known = s.known.contains(&k);
                if !known {
                    missed.set(true);
                    if s.under_way.len() < 2 && !s.under_way.contains(&k) {
                        s.under_way.push(k.clone());
                        s.taken.push(k.clone());
                    }
                }
                // (what a tone plays is some dB off the reference, each its own)
                let off = 2.0 + (k.bytes().map(|c| c as u32).sum::<u32>() % 50) as f32 * 0.1;
                Some(Measured {
                    lufs: -18.0 - if known { off } else { 0.0 },
                    peak_db: -10.0,
                    hiss_db: 0.0,
                })
            }),
            found: Arc::new(move || b.lock().unwrap().known.len()),
        };
        (ears, s)
    }

    /// Six tones, one after another every 10 s, twice.
    fn six_tones() -> Arrangement {
        let mut arr = verse_and_chorus();
        let amps = ["Amp_TW22", "Amp_MarshallJCM800"];
        arr.rig = (0..6)
            .map(|i| tone(&format!("S_{i}"), ["CLEAN", "DISTORTION"][i % 2], amps[i % 2]))
            .collect();
        arr.base_tone = "S_0".into();
        arr.tones = (1..12)
            .map(|i| ToneChange {
                time: i as f64 * 10.0,
                name: format!("S_{}", i % 6),
            })
            .collect();
        arr.notes = (0..240)
            .map(|i| qrs_formats::model::Note::new(i as f64 * 0.5, i / 20 % 6, 3 + i / 20 % 6))
            .collect();
        arr.chords.clear();
        board::played::mark(&mut arr);
        arr
    }

    #[test]
    fn no_level_ever_changes_on_a_tone_that_is_sounding() {
        // (P61: tones are measured while their song plays; a slow measurer, seeks, loops and pauses at random)
        let arr = six_tones();
        let dir = tempfile::tempdir().unwrap();
        let mut ud = UserData::load(dir.path().join("userdata.json"));
        // (one of them changed and kept, at the level quickRS gave it)
        let mut v = SongRig::new(&arr, "s", "Lead", &ud).unwrap().tones[3]
            .board
            .to_json();
        v["blocks"][0]["on"] = false.into();
        v["level_db"] = 0.0.into();
        soundlinks::put(&mut ud, "rigs", "s", "Lead", "S_3", v);
        for seed in 1..40u64 {
            let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let mut roll = move |n: u64| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x % n
            };
            let (ears, s) = slow();
            let mut rig = SongRig::with(&arr, "s", "Lead", &ud, Wait::No, ears).unwrap();
            assert!(rig.tones[3].edited);
            let (mut pos, mut playing) = (0.0, true);
            let mut last: Option<(usize, String)> = None;
            let mut moved = 0;
            for _ in 0..600 {
                match roll(60) {
                    0 => pos = roll(120) as f64,
                    1 => playing = !playing,
                    2..=4 => {
                        let mut s = s.lock().unwrap();
                        if !s.under_way.is_empty() {
                            let k = s.under_way.remove(0);
                            s.known.push(k);
                        }
                    }
                    _ => pos = (pos + 0.25) % 120.0,
                }
                let on = rig.at(pos);
                moved += rig.settle(&ud, pos, playing.then_some(on)) as usize;
                let now = rig.tones[on].board.to_json().to_string();
                if let (true, Some((i, was))) = (playing, &last)
                    && *i == on
                {
                    assert_eq!(*was, now, "seed {seed}: tone {on} jumped while it was sounding");
                }
                last = playing.then_some((on, now));
            }
            assert!(moved > 0);
            // everything known, and paused: every tone at its own level
            loop {
                let mut s = s.lock().unwrap();
                let Some(k) = s.under_way.pop() else { break };
                s.known.push(k);
                drop(s);
                rig.settle(&ud, pos, None);
            }
            rig.settle(&ud, pos, None);
            assert_eq!((rig.waiting, rig.held), (None, None), "seed {seed}");
            assert!(rig.tones.iter().all(|t| !t.near));
        }
    }

    #[test]
    fn after_a_seek_the_tone_there_is_measured_next() {
        let arr = six_tones();
        let dir = tempfile::tempdir().unwrap();
        let ud = UserData::load(dir.path().join("userdata.json"));
        let (ears, s) = slow();
        let mut rig = SongRig::with(&arr, "s", "Lead", &ud, Wait::No, ears).unwrap();
        let key = |i: usize| Di::of(&arr.rig[i]).key();
        let taken = || s.lock().unwrap().taken.clone();
        assert_eq!(taken(), [key(0), key(1)], "in the song's order");
        let land = |rig: &mut SongRig, pos: f64| {
            let mut now = s.lock().unwrap();
            let k = now.under_way.remove(0);
            now.known.push(k);
            drop(now);
            let on = rig.at(pos);
            rig.settle(&ud, pos, Some(on));
        };
        land(&mut rig, 1.0);
        assert_eq!(taken().last(), Some(&key(2)));
        // a seek to the fifth tone, then on from there
        land(&mut rig, 42.0);
        assert_eq!(taken().last(), Some(&key(4)));
        land(&mut rig, 43.0);
        assert_eq!(taken().last(), Some(&key(5)));
    }

    #[test]
    fn a_song_opens_near_and_its_tones_come_right_in_the_background() {
        // (P61: only the tone a song starts on is measured before it opens)
        let arr = verse_and_chorus();
        assert_eq!(SongRig::first(&arr), [0]);
        let dir = tempfile::tempdir().unwrap();
        let ud = UserData::load(dir.path().join("userdata.json"));
        let mut rig = SongRig::new(&arr, "s", "Lead", &ud).unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while rig.waiting.is_some() && std::time::Instant::now() < until {
            rig.settle(&ud, 0.0, Some(0));
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        rig.settle(&ud, 20.0, Some(1));
        let right = SongRig::measured(&arr, "s", "Lead", &ud).unwrap();
        for i in 0..2 {
            assert_eq!(rig.tones[i].board.level_db, right.tones[i].board.level_db);
        }
    }

    #[test]
    fn the_level_quickrs_chose_is_written_down_and_a_moved_one_stays() {
        let arr = verse_and_chorus();
        let dir = tempfile::tempdir().unwrap();
        let mut ud = UserData::load(dir.path().join("userdata.json"));
        let mut rig = SongRig::measured(&arr, "s", "Lead", &ud).unwrap();
        let mut b = rig.tones[1].board.clone();
        let amp = b
            .blocks
            .iter()
            .position(|x| x.def().kind == BlockKind::Amp)
            .unwrap();
        b.blocks[amp].set("gain", 2.0);
        rig.keep(1, &b, &mut ud);
        let again = SongRig::measured(&arr, "s", "Lead", &ud).unwrap();
        assert!((plays_at(&arr, 1, &again.tones[1].board) - level::TARGET_LUFS).abs() < 1.0);
        // their own Level from here
        let mut b = again.tones[1].board.clone();
        b.level_db = (b.level_db + 3.0).round();
        rig = again;
        rig.keep(1, &b, &mut ud);
        let again = SongRig::measured(&arr, "s", "Lead", &ud).unwrap();
        assert_eq!(again.tones[1].board.level_db, b.level_db);
        assert_eq!(again.tones[1].level_app, None);
    }

    /// A default saved before P63.12 still goes on a new block.
    #[test]
    fn a_models_saved_default_is_read_by_knob_key() {
        let dir = std::env::temp_dir().join(format!("qrs-model-default-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut cfg = Config::load(dir.join("config.json"));
        assert!(model_default(&cfg, "green").is_none());
        cfg.set(
            "board_model_defaults",
            serde_json::json!({"green": {"drive": 2.5, "gone": 1.0}}),
        );
        let v = model_default(&cfg, "green").unwrap();
        assert_eq!(v[0], 2.5);
        assert_eq!(v[1..], board::Block::of("green").unwrap().v[1..]);
    }

    /// D940: your answer to "what's plugged in?" changes the tone and the monitoring.
    #[test]
    fn the_answer_sets_the_tone_and_monitoring() {
        let dir = std::env::temp_dir().join(format!("qrs-answer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let ctx = eframe::egui::Context::default();
        let mut st = AppState::for_test(&ctx, dir.clone(), Default::default());
        let id = "Wasapi:codec";
        remember_input_tone(&mut st.config, id, "as is");
        st.config.set("monitor", false);
        answer_kind(&mut st, id, Kind::Dry);
        assert_eq!(crate::tones::name_of(&crate::tones::current(&st.config)), "board");
        assert!(st.config.bool("monitor", false));
        answer_kind(&mut st, id, Kind::Modeller);
        assert_eq!(crate::tones::name_of(&crate::tones::current(&st.config)), "as is");
        // a tone you picked stays
        remember_input_tone(&mut st.config, id, "clean");
        assert_eq!(tone_for_answer(&st.config, id, Kind::Dry, "clean"), None);
        remember_input_tone(&mut st.config, "b", "board");
        st.config.set("tone_by_hand", serde_json::json!({"b": true}));
        assert_eq!(tone_for_answer(&st.config, "b", Kind::Mic, "board"), None);
        assert_eq!(
            tone_for_answer(&st.config, "c", Kind::Mic, "board"),
            Some("as is")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inputs_get_the_right_tone() {
        assert!(is_modeller("NUX Audio"));
        assert!(is_modeller("Line (NUX MG-300)"));
        assert!(!is_modeller("Focusrite USB ASIO"));
        assert!(!is_modeller("Analogue 1 + 2 (Focusrite USB Audio)"));
        let dir = std::env::temp_dir().join(format!("qrs-tone-in-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut cfg = Config::load(dir.join("config.json"));
        assert_eq!(
            tone_for_input(&cfg, "asio:Focusrite", "Focusrite USB ASIO", true, "as is"),
            "board"
        );
        // a modeller, or a microphone, keeps the tone you had (but not the board)
        assert_eq!(
            tone_for_input(&cfg, "asio:NUX", "NUX Audio", true, "board"),
            "as is"
        );
        assert_eq!(
            tone_for_input(&cfg, "asio:NUX", "NUX Audio", true, "clean"),
            "clean"
        );
        assert_eq!(
            tone_for_input(&cfg, "wasapi:mic", "Microphone (C200)", false, "acoustic"),
            "acoustic"
        );
        assert_eq!(
            tone_for_input(&cfg, "wasapi:mic", "Microphone (C200)", false, "board"),
            "as is"
        );
        remember_input_tone(&mut cfg, "asio:NUX", "crunch");
        assert_eq!(
            tone_for_input(&cfg, "asio:NUX", "NUX Audio", true, "board"),
            "crunch"
        );
    }
}
