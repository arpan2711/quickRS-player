//! The pedalboard (PLAN.md Phase 14, D26): a tone made of blocks (pedals, an amp, a cab, racks) in an order you
//! choose, each switched on or off and turned with its own knobs. It runs as one `ToneProcessor` on the input
//! side; knob turns, switches, new blocks, removed blocks and moves are made in place on the audio thread
//! (`BoardCmd`), so delay and reverb tails keep ringing while you change things. A new board altogether (a
//! preset, a song's tone change) is a whole-tone swap, crossfaded by the input side.
//!
//! Bypass fades each block in and out over 10 ms. Delays and reverbs are "wet only" blocks: the dry signal passes
//! by them and they add their echoes, so switching one off stops what goes in and lets its tail ring out.

pub mod catalog;
pub mod dsp;
pub mod finish;
pub mod level;
pub mod loudness;
pub mod picture;
pub mod played;
mod presets;
pub mod rs_gear;

pub mod amp;
mod cab;
mod delay;
mod drive;
mod dynamics;
mod eq;
mod filter;
mod modfx;
pub mod nam;
mod reverb;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_bass;
#[cfg(test)]
mod tests_finish;
#[cfg(test)]
mod tests_levels;
#[cfg(test)]
mod tests_pair;
#[cfg(test)]
pub(crate) mod tests_zipper;

use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use catalog::{Face, Kind, KnobDef, MODELS, ModelDef, Unit};
pub use presets::{preset, preset_is_bass, presets};

/// Blocks on a board at most.
pub const MAX_BLOCKS: usize = 12;
/// Knobs on a model at most.
/// (16 since P37.2: the SVT with its Ultra switches has 13.)
pub const MAX_KNOBS: usize = 16;

/// One model running on the audio thread. Everything it needs is allocated by its constructor.
pub trait Pedal: Send {
    /// Process mono samples in place.
    fn process(&mut self, x: &mut [f32]);
    /// Process with the board's input (the DI) beside it, for a pedal that listens to it (the keyed gate, P41.1);
    /// the rest ignore it.
    fn process_keyed(&mut self, x: &mut [f32], key: &[f32]) {
        let _ = key;
        self.process(x);
    }
    /// The knob values, in the model's knob order and units (the catalogue's `KnobDef`s). Called whenever any
    /// of them changes; the pedal glides to them.
    fn set(&mut self, v: &[f32; MAX_KNOBS]);
    fn reset(&mut self) {}
    /// Delays and reverbs: `process` leaves only the wet signal (the board adds the dry), so switching it off can
    /// let the tail ring out.
    fn wet_only(&self) -> bool {
        false
    }
    /// Nothing is loaded in it: it passes the sound as it is (an IR cab with no file).
    fn empty(&self) -> bool {
        false
    }
    /// An IR cab playing beside another (`BoardCmd::Pair`): its output held back `hold` samples, times `gain`.
    fn pair(&mut self, _hold: usize, _gain: f32) {}
}

static NEXT_UID: AtomicU32 = AtomicU32::new(1);

/// The song's tempo (beats a minute, as f32 bits; 0: none), for the delays' Sync (P37.2). Set by the app when a
/// song opens or its tempo is known; read on the audio thread (an atomic load, no lock).
static TEMPO: AtomicU32 = AtomicU32::new(0);

pub fn set_tempo(bpm: f32) {
    let b = if bpm.is_finite() && bpm > 20.0 {
        bpm.min(400.0)
    } else {
        0.0
    };
    TEMPO.store(b.to_bits(), Ordering::Relaxed);
}

pub fn tempo() -> f32 {
    f32::from_bits(TEMPO.load(Ordering::Relaxed))
}

/// The song's tempo for one test at a time (it's one for the whole program): `bpm` while it's held, none after.
#[cfg(test)]
pub(crate) struct TempoOf(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

#[cfg(test)]
impl TempoOf {
    pub(crate) fn hold(bpm: f32) -> TempoOf {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
        set_tempo(bpm);
        TempoOf(g)
    }
}

#[cfg(test)]
impl Drop for TempoOf {
    fn drop(&mut self) {
        set_tempo(0.0);
    }
}

/// A song's tempo from its beat times (the median beat, beats a minute; 0 with too few beats).
pub fn tempo_of_beats(beats: &[f64]) -> f32 {
    let mut d: Vec<f64> = beats
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|x| *x > 0.15 && *x < 2.0)
        .collect();
    if d.len() < 2 {
        return 0.0;
    }
    d.sort_by(f64::total_cmp);
    (60.0 / d[d.len() / 2]) as f32
}

/// A fresh id for a block (it follows the block through edits, so the running board can find it).
pub fn new_uid() -> u32 {
    NEXT_UID.fetch_add(1, Ordering::Relaxed)
}

/// One block: a model, on or off, and its knob values (in the model's knob order and units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub model: usize,
    pub on: bool,
    pub v: [f32; MAX_KNOBS],
    pub uid: u32,
    /// The file a model runs (a NAM capture's or an IR's id in the captures library, `nam`); 0 for the rest.
    pub asset: u32,
}

impl Block {
    /// A model at its default settings.
    pub fn new(model: usize) -> Block {
        Block {
            model,
            on: true,
            v: MODELS[model].defaults(),
            uid: new_uid(),
            asset: 0,
        }
    }

    pub fn of(id: &str) -> Option<Block> {
        catalog::find(id).map(Block::new)
    }

    pub fn def(&self) -> &'static ModelDef {
        &MODELS[self.model]
    }

    pub fn get(&self, key: &str) -> Option<f32> {
        self.def().knob_index(key).map(|i| self.v[i])
    }

    /// Set a knob by key (clamped to its range); unknown keys are ignored.
    pub fn set(&mut self, key: &str, v: f32) -> &mut Block {
        if let Some(i) = self.def().knob_index(key) {
            self.v[i] = self.def().knobs[i].clamp(v);
        }
        self
    }

    pub fn with(mut self, key: &str, v: f32) -> Block {
        self.set(key, v);
        self
    }

    /// The same model with another one's knobs carried over where the keys match (changing model in a kind).
    pub fn changed_to(&self, model: usize) -> Block {
        let mut b = Block {
            model,
            on: self.on,
            v: MODELS[model].defaults(),
            uid: self.uid,
            asset: if MODELS[model].file { self.asset } else { 0 },
        };
        for (i, k) in self.def().knobs.iter().enumerate() {
            if let Some(j) = MODELS[model].knob_index(k.key)
                && MODELS[model].knobs[j].unit == k.unit
            {
                b.v[j] = MODELS[model].knobs[j].clamp(self.v[i]);
            }
        }
        b
    }

    pub fn to_json(&self) -> Value {
        let mut knobs = Map::new();
        for (i, k) in self.def().knobs.iter().enumerate() {
            knobs.insert(
                k.key.into(),
                Value::from((self.v[i] as f64 * 1000.0).round() / 1000.0),
            );
        }
        let mut m = Map::new();
        m.insert("model".into(), Value::from(self.def().id));
        m.insert("on".into(), Value::from(self.on));
        m.insert("knobs".into(), Value::Object(knobs));
        if self.asset != 0 {
            m.insert("asset".into(), Value::from(self.asset));
        }
        Value::Object(m)
    }

    /// A block from JSON (None for a model this version doesn't know).
    pub fn from_json(v: &Value) -> Option<Block> {
        let mut b = Block::of(v.get("model")?.as_str()?)?;
        b.on = v.get("on").and_then(Value::as_bool).unwrap_or(true);
        if b.def().file {
            b.asset = v.get("asset").and_then(Value::as_u64).unwrap_or(0) as u32;
        }
        if let Some(knobs) = v.get("knobs").and_then(Value::as_object) {
            for (k, x) in knobs {
                if let Some(f) = x.as_f64() {
                    b.set(k, f as f32);
                }
            }
            // (P41.1, D162: a gate saved before it had Range and Key turned all the way down and listened to what
            // reached it; it keeps doing so, wherever it sits)
            if b.def().id == "gate" && !knobs.contains_key("range") {
                b.set("range", -90.0);
                b.set("key", 1.0);
            }
        }
        Some(b)
    }
}

/// A board: its blocks in signal order and an output level.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(from = "Value", into = "Value")]
pub struct Board {
    pub blocks: Vec<Block>,
    pub level_db: f32,
}

impl From<Value> for Board {
    fn from(v: Value) -> Board {
        Board::from_json(&v)
    }
}

impl From<Board> for Value {
    fn from(b: Board) -> Value {
        b.to_json()
    }
}

impl Board {
    pub fn new(blocks: Vec<Block>) -> Board {
        Board {
            blocks,
            level_db: 0.0,
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert(
            "blocks".into(),
            Value::Array(self.blocks.iter().map(Block::to_json).collect()),
        );
        m.insert(
            "level".into(),
            Value::from((self.level_db as f64 * 100.0).round() / 100.0),
        );
        Value::Object(m)
    }

    pub fn from_json(v: &Value) -> Board {
        let blocks = v
            .get("blocks")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Block::from_json).take(MAX_BLOCKS).collect())
            .unwrap_or_default();
        Board {
            blocks,
            level_db: v
                .get("level")
                .and_then(Value::as_f64)
                .map(|l| (l as f32).clamp(-24.0, 12.0))
                .unwrap_or(0.0),
        }
    }

    /// The same board with fresh block ids (a copy that edits apart from its original).
    pub fn renewed(&self) -> Board {
        let mut b = self.clone();
        for blk in &mut b.blocks {
            blk.uid = new_uid();
        }
        b
    }

    pub fn index_of(&self, uid: u32) -> Option<usize> {
        self.blocks.iter().position(|b| b.uid == uid)
    }

    /// The first block of a kind.
    pub fn first(&self, kind: Kind) -> Option<usize> {
        self.blocks.iter().position(|b| b.def().kind == kind)
    }
}

// -- the running board ----------------------------------------------------------------------------------------------

/// The range `BoardCmd::InputTrim` is held to (dB).
pub const TRIM_RANGE_DB: (f32, f32) = (-24.0, 12.0);

/// Changes to a running board, made on the audio thread without allocating. Blocks are found by uid.
pub enum BoardCmd {
    Knob {
        uid: u32,
        knob: usize,
        value: f32,
    },
    Bypass {
        uid: u32,
        on: bool,
    },
    /// A new block (its pedal built off the audio thread), added at the end; an `Order` puts it in place.
    Insert {
        block: Block,
        pedal: Box<dyn Pedal>,
    },
    /// The block's model changed: the new pedal takes its place.
    Replace {
        block: Block,
        pedal: Box<dyn Pedal>,
    },
    /// Fade the block out (a delay or reverb lets its tail ring first), then drop it.
    Remove {
        uid: u32,
    },
    /// The blocks in this order (the first `n` uids).
    Order {
        uids: [u32; MAX_BLOCKS],
        n: usize,
    },
    /// An IR cab's part in a pair (`pair_cmds`): held back `hold` samples to meet the other one, times `gain`.
    Pair {
        uid: u32,
        hold: usize,
        gain: f32,
    },
    Level(f32),
    /// Gain (dB) in front of the whole board, following how hard the guitar is played (P56.5's drive match). Its gates
    /// still listen to the input as it came, so their thresholds stay right. `Engine::set_board_trim_db` sends it.
    InputTrim(f32),
}

impl BoardCmd {
    /// The pedal a command carries (to be freed when the tone isn't a board).
    pub fn into_pedal(self) -> Option<Box<dyn Pedal>> {
        match self {
            BoardCmd::Insert { pedal, .. } | BoardCmd::Replace { pedal, .. } => Some(pedal),
            _ => None,
        }
    }
}

/// The file a block plays: its asset, or for a capture with its Gain turned, the unit's capture at that gain (the gain
/// ladder, P37.2).
pub fn effective_asset(b: &Block) -> u32 {
    match b.def().id {
        "amp_nam" | "pedal_nam" => nam::ladder_pick(b.asset, b.get("gain").unwrap_or(-1.0)),
        _ => b.asset,
    }
}

impl Block {
    /// Put a capture or IR on this block (from the library): its Gain knob goes to the capture's own gain when the
    /// library knows it (so the ladder starts where the capture is), else "as loaded".
    pub fn set_asset(&mut self, asset: u32) -> &mut Block {
        self.asset = asset;
        if self.def().knob_index("gain").is_some() && self.def().file {
            self.set("gain", nam::ladder_gain(asset).unwrap_or(-1.0));
        }
        self
    }

    /// The same block as a bass player sets it (P37.2): a drive's or fuzz's Blend at half and its Clean low at
    /// 120 Hz (the Darkglass and Parallax default), a chorus's Low cut at 200 Hz. Other blocks unchanged.
    pub fn for_bass(mut self) -> Block {
        let kind = self.def().kind;
        if matches!(kind, Kind::Drive | Kind::Fuzz) {
            if self.def().knob_index("blend").is_some() && self.get("blend") == Some(100.0) {
                self.set("blend", 50.0);
            }
            self.set("clean_low", 2.0);
        }
        if self.def().id == "chorus" {
            self.set("low_cut", 3.0);
        }
        self
    }
}

/// The pedal for a block, set to its knobs (allocates: off the audio thread).
pub fn make_pedal(b: &Block, rate: u32) -> Box<dyn Pedal> {
    let mut p = match b.def().id {
        "amp_nam" => nam::make_amp(effective_asset(b), rate as f32),
        "pedal_nam" => nam::make_pedal_capture(effective_asset(b), rate as f32),
        "cab_ir" => nam::make_cab(b.asset, rate as f32),
        _ => (b.def().make)(rate as f32),
    };
    p.set(&b.v);
    p.reset();
    p
}

/// The two IR cabs that play together on a board (uid, asset), if two are on.
fn ir_pair(b: &Board) -> Option<[(u32, u32); 2]> {
    let mut on = b
        .blocks
        .iter()
        .filter(|x| x.on && x.def().id == "cab_ir" && nam::is_registered(x.asset))
        .map(|x| (x.uid, x.asset));
    Some([on.next()?, on.next()?])
}

/// Two IR cabs together (P62.22): each one's `BoardCmd::Pair`, so their peaks meet and the pair is as loud as one;
/// every other IR cab as it is alone. Off the audio thread (`nam::pair_up`).
pub fn pair_cmds(b: &Board, rate: u32) -> Vec<BoardCmd> {
    let pair = ir_pair(b);
    let set = pair.and_then(|[x, y]| nam::pair_up(x.1, y.1, rate));
    b.blocks
        .iter()
        .filter(|x| x.def().id == "cab_ir")
        .map(|x| {
            let at = pair.and_then(|p| p.iter().position(|q| q.0 == x.uid));
            let (hold, gain) = match (&set, at) {
                (Some(s), Some(k)) => s[k],
                _ => (0, 1.0),
            };
            BoardCmd::Pair {
                uid: x.uid,
                hold,
                gain,
            }
        })
        .collect()
}

/// The commands that turn the running `old` board into `new`, or None when so much changed that a fresh board is
/// better (fewer than half of `new`'s blocks were on `old`). Builds new blocks' pedals (allocates).
pub fn diff(old: &Board, new: &Board, rate: u32) -> Option<Vec<BoardCmd>> {
    let kept = new
        .blocks
        .iter()
        .filter(|b| old.index_of(b.uid).is_some())
        .count();
    if !new.blocks.is_empty() && kept * 2 < new.blocks.len() {
        return None;
    }
    let mut cmds = Vec::new();
    for b in &old.blocks {
        if new.index_of(b.uid).is_none() {
            cmds.push(BoardCmd::Remove { uid: b.uid });
        }
    }
    for b in &new.blocks {
        match old.index_of(b.uid).map(|i| old.blocks[i]) {
            None => cmds.push(BoardCmd::Insert {
                block: *b,
                pedal: make_pedal(b, rate),
            }),
            Some(o)
                if o.model != b.model
                    || o.asset != b.asset
                    || (b.def().file && effective_asset(&o) != effective_asset(b)) =>
            {
                cmds.push(BoardCmd::Replace {
                    block: *b,
                    pedal: make_pedal(b, rate),
                })
            }
            // a switch (a Choice knob: mic type, wave, Bright, channel) on a built-in block crossfades to a pedal
            // made with it, like a model swap (P58.8, D882): flipped in place it stepped the whole filter or shape.
            // (Delays and reverbs keep theirs: a new one would lose the tail.)
            Some(o) if switched(&o, b) && !matches!(b.def().kind, Kind::Delay | Kind::Reverb) => {
                cmds.push(BoardCmd::Replace {
                    block: *b,
                    pedal: make_pedal(b, rate),
                })
            }
            Some(o) => {
                for k in 0..b.def().knobs.len() {
                    if o.v[k] != b.v[k] {
                        cmds.push(BoardCmd::Knob {
                            uid: b.uid,
                            knob: k,
                            value: b.v[k],
                        });
                    }
                }
                if o.on != b.on {
                    cmds.push(BoardCmd::Bypass { uid: b.uid, on: b.on });
                }
            }
        }
    }
    let order_same = old
        .blocks
        .iter()
        .map(|b| b.uid)
        .filter(|u| new.index_of(*u).is_some())
        .eq(new
            .blocks
            .iter()
            .map(|b| b.uid)
            .filter(|u| old.index_of(*u).is_some()));
    let added = new.blocks.iter().any(|b| old.index_of(b.uid).is_none());
    if !order_same || added {
        let mut uids = [0u32; MAX_BLOCKS];
        for (o, b) in uids.iter_mut().zip(&new.blocks) {
            *o = b.uid;
        }
        cmds.push(BoardCmd::Order {
            uids,
            n: new.blocks.len().min(MAX_BLOCKS),
        });
    }
    // (last, so it finds the IR cabs just made)
    let pair = ir_pair(new);
    let remade = |c: &BoardCmd| matches!(c, BoardCmd::Insert { block, .. } | BoardCmd::Replace { block, .. } if block.def().id == "cab_ir");
    if pair != ir_pair(old) || (pair.is_some() && cmds.iter().any(remade)) {
        cmds.extend(pair_cmds(new, rate));
    }
    if old.level_db != new.level_db {
        cmds.push(BoardCmd::Level(new.level_db));
    }
    Some(cmds)
}

struct Slot {
    uid: u32,
    pedal: Box<dyn Pedal>,
    v: [f32; MAX_KNOBS],
    on: bool,
    /// Being removed: fading out, then dropped.
    dying: bool,
    /// The fade between dry (0) and the block (1).
    g: f32,
    wet_only: bool,
    /// A speaker cab: a second one plays beside the first (`beside`).
    cab: bool,
    /// Samples the switched-off tail has been silent.
    quiet: usize,
    /// The pedal a `Replace` took over from, still playing while `xf` crossfades from it (0) to the new one (1):
    /// a model swap or a capture's gain ladder step glides instead of dipping to the dry guitar (P37.2).
    old: Option<Box<dyn Pedal>>,
    xf: f32,
    /// Where the knobs (`v`, what the pedal has) are gliding to (P58.8).
    want: [f32; MAX_KNOBS],
    /// The switches (Choice knobs, bit k): they go there at once.
    snap: u32,
    /// The loudest sample after it since the meters last asked (P63); an echo switched off counts what still rings.
    peak: f32,
}

impl Slot {
    /// Nobody hears it: its knobs are where they're going at once.
    fn settle(&mut self) {
        if self.v != self.want {
            self.v = self.want;
            self.pedal.set(&self.v);
        }
    }
}

/// Two cabs together (P62.22, after Sam Charchian's PR #33; reworked, D1118): a cab after another that is heard hears
/// what that one heard, and what's heard is their even mix; a pedal between them is the first one's alone. `tap` is
/// what the first heard and `heard` how much of the cabs before is in; both follow the cabs' fades, so nothing jumps
/// when one comes or goes. This is the cab's own input, from `x`.
fn beside(x: &[f32], tap: &[f32], heard: &[f32], into: &mut [f32]) {
    for (((o, &v), &t), &h) in into.iter_mut().zip(x).zip(tap).zip(heard) {
        *o = v + (t - v) * h.min(1.0);
    }
}

/// The same built-in model with a switch (a Choice knob) moved.
fn switched(o: &Block, b: &Block) -> bool {
    o.model == b.model
        && !b.def().file
        && b.def()
            .knobs
            .iter()
            .enumerate()
            .any(|(k, d)| matches!(d.unit, catalog::Unit::Choice(_)) && o.v[k] != b.v[k])
}

/// The Choice knobs of a model, as bits.
fn switches(b: &Block) -> u32 {
    b.def()
        .knobs
        .iter()
        .enumerate()
        .filter(|(_, d)| matches!(d.unit, catalog::Unit::Choice(_)))
        .fold(0, |m, (k, _)| m | (1 << k))
}

/// Run a pedal over `x`; while its knobs glide, in pieces of `GLIDE_STEP`, re-tuned before each (P58.8, D882). Only
/// the pedal whose knob moves is split: splitting the whole board cost a NAM capture 3.5 to 6 times its CPU (P61).
fn play(
    pedal: &mut dyn Pedal,
    v: &mut [f32; MAX_KNOBS],
    want: &[f32; MAX_KNOBS],
    x: &mut [f32],
    key: Option<&[f32]>,
    rate: f32,
) {
    let mut at = 0;
    while at < x.len() {
        let n = if v == want {
            x.len() - at
        } else {
            let n = GLIDE_STEP.min(x.len() - at);
            glide(v, want, n, rate);
            pedal.set(v);
            n
        };
        match key {
            Some(k) => pedal.process_keyed(&mut x[at..at + n], &k[at..at + n]),
            None => pedal.process(&mut x[at..at + n]),
        }
        at += n;
    }
}

/// Move gliding knobs on by `n` samples.
fn glide(v: &mut [f32; MAX_KNOBS], want: &[f32; MAX_KNOBS], n: usize, rate: f32) {
    let a = 1.0 - (-(n as f32) / (GLIDE_MS * 1e-3 * rate)).exp();
    for (v, &w) in v.iter_mut().zip(want) {
        if *v != w {
            let next = *v + (w - *v) * a;
            *v = if (w - next).abs() <= 1e-3 * w.abs().max(v.abs()) + 1e-6 {
                w
            } else {
                next
            };
        }
    }
}

/// Samples processed at a time (longer blocks are split).
const CHUNK: usize = 512;
const FADE_MS: f32 = 10.0;
/// The input trim's glide, for a gain change of 1 (0 to 6 dB).
const TRIM_MS: f32 = 100.0;
/// A replaced pedal's crossfade into the new one.
const XFADE_MS: f32 = 25.0;
/// Knobs glide to a new value (P58.8, D882): this time constant, the pedal re-tuned every `GLIDE_STEP` samples.
const GLIDE_MS: f32 = 30.0;
const GLIDE_STEP: usize = 8;
/// A board changed away from fades the guitar out of its delays and reverbs over this, then rings out (P58.9).
pub const SPILL_MS: f32 = 30.0;
/// Blocks reordered: the board dips out and back over this each way, the order changed at the bottom (P58.8).
const ORDER_DIP_MS: f32 = 10.0;

/// A board running on the audio thread.
pub struct BoardProcessor {
    rate: f32,
    slots: Vec<Slot>,
    dry: Vec<f32>,
    wet: Vec<f32>,
    /// The board's input this chunk (the DI): a keyed gate listens to it wherever it sits (P41.1).
    key: Vec<f32>,
    /// The outgoing pedal's output during a crossfade.
    xbuf: Vec<f32>,
    /// What the first cab heard this chunk, and how much of the cabs so far is in (`beside`).
    tap: Vec<f32>,
    heard: Vec<f32>,
    /// Pedals dropped while processing, for the trash.
    dropped: Vec<Box<dyn Pedal>>,
    level: f32,
    level_target: f32,
    /// A switched-off tail stops being processed after this many silent samples.
    tail_hold: usize,
    /// The gain in front of the blocks (`BoardCmd::InputTrim`) and where it glides to.
    trim: f32,
    trim_target: f32,
    /// Nothing has been processed yet: a trim set now is there from the first sample.
    fresh: bool,
    limiter: dsp::Limiter,
    /// What the limiter did: the lowest gain since it was last read (the meter), and counts for `render_limited`.
    limit_min: f32,
    limited: Limited,
    /// Nothing after the level (measuring: a board is levelled on what it makes, not on what is left of it).
    raw: bool,
    /// Ringing out after a tone change (P58.9): the first delay or reverb heard, and the guitar's gain into it.
    spill: Option<(usize, f32)>,
    /// A new order waiting for the board to dip out (P58.8), and the dip's gain.
    order: Option<([u32; MAX_BLOCKS], usize)>,
    dip: f32,
}

impl BoardProcessor {
    pub fn new(board: &Board, rate: u32) -> BoardProcessor {
        let mut slots = Vec::with_capacity(MAX_BLOCKS * 2);
        for b in board.blocks.iter().take(MAX_BLOCKS) {
            let pedal = make_pedal(b, rate);
            slots.push(Slot {
                uid: b.uid,
                wet_only: pedal.wet_only(),
                cab: b.def().kind == Kind::Cab,
                pedal,
                v: b.v,
                on: b.on,
                dying: false,
                g: if b.on { 1.0 } else { 0.0 },
                quiet: usize::MAX / 2,
                old: None,
                xf: 1.0,
                want: b.v,
                snap: switches(b),
                peak: 0.0,
            });
        }
        // (two IR cabs are lined up from the first sample)
        if ir_pair(board).is_some() {
            for c in pair_cmds(board, rate) {
                if let BoardCmd::Pair { uid, hold, gain } = c
                    && let Some(s) = slots.iter_mut().find(|s: &&mut Slot| s.uid == uid)
                {
                    s.pedal.pair(hold, gain);
                }
            }
        }
        let level = db_gain(board.level_db);
        BoardProcessor {
            rate: rate as f32,
            slots,
            dry: vec![0.0; CHUNK],
            wet: vec![0.0; CHUNK],
            key: vec![0.0; CHUNK],
            xbuf: vec![0.0; CHUNK],
            tap: vec![0.0; CHUNK],
            heard: vec![0.0; CHUNK],
            dropped: Vec::with_capacity(MAX_BLOCKS * 4),
            level,
            level_target: level,
            tail_hold: (rate as usize) / 2,
            trim: 1.0,
            trim_target: 1.0,
            fresh: true,
            limiter: dsp::Limiter::new(rate as f32),
            limit_min: 1.0,
            limited: Limited::default(),
            raw: false,
            spill: None,
            order: None,
            dip: 1.0,
        }
    }

    /// Put the live slots in `uids`' order, dying ones after them.
    fn reorder(&mut self, uids: &[u32; MAX_BLOCKS], n: usize) {
        let mut at = 0;
        for &u in uids.iter().take(n.min(MAX_BLOCKS)) {
            if let Some(j) = (at..self.slots.len()).find(|&j| self.slots[j].uid == u && !self.slots[j].dying)
            {
                self.slots[at..=j].rotate_right(1);
                at += 1;
            }
        }
    }

    /// Whether putting the slots in `uids`' order changes the order of any that are heard (a block just added, at
    /// nothing yet, can move silently).
    fn order_heard(&self, uids: &[u32; MAX_BLOCKS], n: usize) -> bool {
        let heard = |s: &Slot| s.g > 0.0 || s.old.is_some() || (s.wet_only && s.quiet < self.tail_hold);
        let now = self
            .slots
            .iter()
            .filter(|s| heard(s))
            .map(|s| if s.dying { 0 } else { s.uid });
        let then = uids
            .iter()
            .take(n.min(MAX_BLOCKS))
            .filter(|&&u| self.slots.iter().any(|s| s.uid == u && !s.dying && heard(s)))
            .copied()
            .chain(self.slots.iter().filter(|s| s.dying && heard(s)).map(|_| 0));
        !now.eq(then)
    }

    fn slot(&mut self, uid: u32) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.uid == uid && !s.dying)
    }

    fn process_chunk(&mut self, x: &mut [f32]) {
        let n = x.len();
        let step = 1.0 / (FADE_MS * 1e-3 * self.rate);
        let xstep = 1.0 / (XFADE_MS * 1e-3 * self.rate);
        // (the gates' key is the input before the trim: their thresholds stand on the noise floor measured there)
        self.key[..n].copy_from_slice(x);
        self.fresh = false;
        if self.trim != 1.0 || self.trim_target != 1.0 {
            let k = 1.0 / (TRIM_MS * 1e-3 * self.rate);
            let mut t = self.trim;
            for v in x.iter_mut() {
                t = approach(t, self.trim_target, k);
                *v *= t;
            }
            self.trim = t;
        }
        let (dry, wet, xb, key) = (
            &mut self.dry[..n],
            &mut self.wet[..n],
            &mut self.xbuf[..n],
            &self.key[..n],
        );
        let (tap, heard) = (&mut self.tap[..n], &mut self.heard[..n]);
        // (a cab has been heard this chunk: `tap` and `heard` are set)
        let mut tapped = false;
        let spill_step = 1.0 / (SPILL_MS * 1e-3 * self.rate);
        let rate = self.rate;
        for (i, s) in self.slots.iter_mut().enumerate() {
            // ringing out (P58.9): the guitar fades out where the first delay or reverb takes it, and once it has,
            // the blocks before that aren't run at all
            if let Some((k, g)) = self.spill.as_mut() {
                if i < *k && *g == 0.0 {
                    s.settle();
                    continue;
                }
                if i == *k {
                    for (v, h) in x.iter_mut().zip(heard.iter_mut()) {
                        *g = (*g - spill_step).max(0.0);
                        *v *= *g;
                        // (a cab after it goes over to what rings: the guitar's own way in closes too)
                        *h *= *g;
                    }
                }
            }
            let target = if s.on && !s.dying { 1.0 } else { 0.0 };
            if s.cab {
                if s.g == 0.0 && target == 0.0 {
                    s.settle();
                    continue;
                }
                // (an empty one isn't a cab: mixed in, it would be the dry guitar beside the other)
                if s.old.is_none() && s.pedal.empty() {
                    s.g = 0.0;
                    continue;
                }
                let second = tapped;
                if !tapped {
                    tap.copy_from_slice(x);
                    heard.fill(0.0);
                    tapped = true;
                }
                if second {
                    beside(x, tap, heard, wet);
                } else {
                    wet.copy_from_slice(x);
                }
                let gone = if let Some(old) = s.old.as_mut() {
                    xb.copy_from_slice(wet);
                    old.process_keyed(xb, key);
                    play(s.pedal.as_mut(), &mut s.v, &s.want, wet, Some(key), rate);
                    for (v, &o) in wet.iter_mut().zip(xb.iter()) {
                        s.xf = approach(s.xf, 1.0, xstep);
                        *v = o + (*v - o) * s.xf;
                    }
                    s.xf >= 1.0
                } else {
                    play(s.pedal.as_mut(), &mut s.v, &s.want, wet, Some(key), rate);
                    false
                };
                if gone && let Some(p) = s.old.take() {
                    if self.dropped.len() < self.dropped.capacity() {
                        self.dropped.push(p);
                    } else {
                        std::mem::forget(p);
                    }
                }
                for ((v, &w), h) in x.iter_mut().zip(wet.iter()).zip(heard.iter_mut()) {
                    s.g = approach(s.g, target, step);
                    // (an even mix of the cabs so far; one alone fades between the dry and itself, as any block, and
                    // all the way in is itself to the bit)
                    let k = s.g / (1.0 + *h);
                    *v = if k == 1.0 { w } else { *v + (w - *v) * k };
                    *h += s.g;
                }
                s.peak = peak_of(x, s.peak);
                continue;
            }
            if let Some(old) = s.old.as_mut() {
                // a crossfade from the replaced pedal (both in series blocks: `Replace` starts one only then)
                xb.copy_from_slice(x);
                old.process_keyed(xb, key);
                dry.copy_from_slice(x);
                play(s.pedal.as_mut(), &mut s.v, &s.want, x, Some(key), rate);
                let (mut xf, mut g) = (s.xf, s.g);
                for ((v, &d), &o) in x.iter_mut().zip(dry.iter()).zip(xb.iter()) {
                    xf = approach(xf, 1.0, xstep);
                    g = approach(g, target, step);
                    let y = o + (*v - o) * xf;
                    *v = d + (y - d) * g;
                }
                s.xf = xf;
                s.g = g;
                if xf >= 1.0
                    && let Some(p) = s.old.take()
                {
                    if self.dropped.len() < self.dropped.capacity() {
                        self.dropped.push(p);
                    } else {
                        std::mem::forget(p);
                    }
                }
                s.peak = peak_of(x, s.peak);
                continue;
            }
            if s.wet_only {
                if s.g == 0.0 && target == 0.0 && s.quiet >= self.tail_hold {
                    s.settle();
                    continue;
                }
                let mut g = s.g;
                for (w, &v) in wet.iter_mut().zip(x.iter()) {
                    g = approach(g, target, step);
                    *w = v * g;
                }
                s.g = g;
                play(s.pedal.as_mut(), &mut s.v, &s.want, wet, None, rate);
                let mut peak = 0.0f32;
                for (v, &w) in x.iter_mut().zip(wet.iter()) {
                    *v += w;
                    peak = peak.max(w.abs());
                }
                if target == 0.0 && s.g == 0.0 && peak < 1e-5 {
                    s.quiet = s.quiet.saturating_add(n);
                } else {
                    s.quiet = 0;
                }
                s.peak = if target == 0.0 {
                    s.peak.max(peak)
                } else {
                    peak_of(x, s.peak)
                };
            } else {
                if s.g == 0.0 && target == 0.0 {
                    s.settle();
                    continue;
                }
                if s.g == 1.0 && target == 1.0 {
                    play(s.pedal.as_mut(), &mut s.v, &s.want, x, Some(key), rate);
                    s.peak = peak_of(x, s.peak);
                    continue;
                }
                dry.copy_from_slice(x);
                play(s.pedal.as_mut(), &mut s.v, &s.want, x, Some(key), rate);
                let mut g = s.g;
                for (v, &d) in x.iter_mut().zip(dry.iter()) {
                    g = approach(g, target, step);
                    *v = d + (*v - d) * g;
                }
                s.g = g;
                s.peak = peak_of(x, s.peak);
            }
        }
        // drop the blocks that have faded out (and whose tails have died)
        let mut i = 0;
        while i < self.slots.len() {
            let s = &self.slots[i];
            if s.dying && s.g == 0.0 && (!s.wet_only || s.quiet >= self.tail_hold) {
                let s = self.slots.remove(i);
                // (the ring-out counts slots: one gone before its first delay moves that up, P61)
                if let Some((k, _)) = self.spill.as_mut()
                    && i < *k
                {
                    *k -= 1;
                }
                for p in std::iter::once(s.pedal).chain(s.old) {
                    if self.dropped.len() < self.dropped.capacity() {
                        self.dropped.push(p);
                    } else {
                        std::mem::forget(p);
                    }
                }
            } else {
                i += 1;
            }
        }
        let (l0, l1) = (self.level, self.level_target);
        let dl = (l1 - l0) / n.max(1) as f32;
        for (i, v) in x.iter_mut().enumerate() {
            *v *= l0 + dl * i as f32;
        }
        self.level = l1;
        if self.raw {
            return;
        }
        const OVER: f32 = 0.891_250_9; // -1 dB
        let (mut low, mut over) = (1.0f32, 0u64);
        for v in x.iter_mut() {
            // (a block gone wrong: silence, not a blast, and the limiter isn't stuck on it)
            let s = if v.is_finite() { *v } else { 0.0 };
            let g = self.limiter.gain(s);
            low = low.min(g);
            over += (g < OVER) as u64;
            *v = dsp::soft_limit(s * g);
        }
        self.limit_min = self.limit_min.min(low);
        self.limited.max_db = self.limited.max_db.max(0.0 - 20.0 * low.log10());
        self.limited.over_1db += over;
        self.limited.samples += n as u64;
    }
}

#[inline]
fn approach(g: f32, target: f32, step: f32) -> f32 {
    if g < target {
        (g + step).min(target)
    } else if g > target {
        (g - step).max(target)
    } else {
        g
    }
}

/// The largest sample of `x`, or `m` if that's larger. In lanes: the compiler makes it a few instructions a sample
/// lane, where a plain fold is one long chain (it runs once a piece a block). A NaN counts for nothing.
fn peak_of(x: &[f32], m: f32) -> f32 {
    let mut lanes = [m; 8];
    let mut c = x.chunks_exact(8);
    for c in &mut c {
        for (l, v) in lanes.iter_mut().zip(c) {
            let v = v.abs();
            *l = if v > *l { v } else { *l };
        }
    }
    let rest = c.remainder().iter().map(|v| v.abs());
    lanes.into_iter().chain(rest).fold(m, f32::max)
}

fn db_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

impl BoardProcessor {
    /// The reorder dip on the board's output: down to nothing, the new order, back up.
    fn dip_out(&mut self, x: &mut [f32]) {
        if self.order.is_none() && self.dip >= 1.0 {
            return;
        }
        let step = 1.0 / (ORDER_DIP_MS * 1e-3 * self.rate);
        let target = if self.order.is_some() { 0.0 } else { 1.0 };
        let mut d = self.dip;
        for v in x.iter_mut() {
            d = approach(d, target, step);
            // (a raised cosine: no corner at either end)
            *v *= 0.5 - 0.5 * (std::f32::consts::PI * d).cos();
        }
        self.dip = d;
        if d == 0.0
            && let Some((uids, n)) = self.order.take()
        {
            self.reorder(&uids, n);
        }
    }
}

impl crate::rt::ToneProcessor for BoardProcessor {
    fn process(&mut self, x: &mut [f32]) {
        for c in x.chunks_mut(CHUNK) {
            if self.order.is_some() || self.dip < 1.0 {
                // (a reorder waits for the dip's bottom: looked for often)
                for p in c.chunks_mut(GLIDE_STEP) {
                    self.process_chunk(p);
                    self.dip_out(p);
                }
            } else {
                self.process_chunk(c);
            }
        }
    }

    fn reset(&mut self) {
        for s in &mut self.slots {
            s.pedal.reset();
            if let Some(o) = s.old.as_mut() {
                o.reset();
            }
        }
        self.limiter.reset();
    }

    fn board(&mut self, cmd: BoardCmd) -> Option<Box<dyn Pedal>> {
        match cmd {
            BoardCmd::Knob { uid, knob, value } => {
                let fresh = self.fresh;
                if let Some(s) = self.slot(uid)
                    && knob < MAX_KNOBS
                {
                    s.want[knob] = value;
                    // a switch, or a block nobody hears, goes there at once; a knob glides (P58.8)
                    if s.snap & (1 << knob) != 0 || (s.g == 0.0 && !s.on) || fresh {
                        s.v[knob] = value;
                        let v = s.v;
                        s.pedal.set(&v);
                    }
                }
                None
            }
            BoardCmd::Bypass { uid, on } => {
                if let Some(s) = self.slot(uid) {
                    s.on = on;
                    if on {
                        s.quiet = 0;
                    }
                }
                None
            }
            BoardCmd::Insert { block, pedal } => {
                if self.slots.len() >= self.slots.capacity() {
                    return Some(pedal);
                }
                self.slots.push(Slot {
                    uid: block.uid,
                    wet_only: pedal.wet_only(),
                    cab: block.def().kind == Kind::Cab,
                    pedal,
                    v: block.v,
                    on: block.on,
                    dying: false,
                    g: 0.0,
                    quiet: 0,
                    old: None,
                    xf: 1.0,
                    want: block.v,
                    snap: switches(&block),
                    peak: 0.0,
                });
                None
            }
            BoardCmd::Replace { block, pedal } => match self.slot(block.uid) {
                Some(s) => {
                    // a series block that is playing crossfades from the old pedal; otherwise it fades in from dry
                    let glide = !s.wet_only && !pedal.wet_only() && s.on && block.on && s.g > 0.0;
                    s.v = block.v;
                    s.want = block.v;
                    s.snap = switches(&block);
                    s.on = block.on;
                    s.wet_only = pedal.wet_only();
                    s.cab = block.def().kind == Kind::Cab;
                    s.quiet = 0;
                    if glide {
                        let cur = std::mem::replace(&mut s.pedal, pedal);
                        s.xf = 0.0;
                        // (a second step while one is gliding: the oldest goes to the trash)
                        s.old.replace(cur)
                    } else {
                        s.g = 0.0;
                        Some(std::mem::replace(&mut s.pedal, pedal))
                    }
                }
                None => Some(pedal),
            },
            BoardCmd::Remove { uid } => {
                if let Some(s) = self.slot(uid) {
                    s.dying = true;
                    s.uid = 0;
                }
                None
            }
            BoardCmd::Order { uids, n } => {
                // live slots in the given order, dying ones after them; when that moves blocks being heard, the
                // board dips out first and comes back in the new order (P58.8: moved mid-wave, it clicked)
                if self.fresh || !self.order_heard(&uids, n) {
                    self.reorder(&uids, n);
                } else {
                    self.order = Some((uids, n));
                }
                None
            }
            BoardCmd::Pair { uid, hold, gain } => {
                if let Some(s) = self.slot(uid) {
                    s.pedal.pair(hold, gain);
                }
                None
            }
            BoardCmd::Level(db) => {
                self.level_target = db_gain(db.clamp(-24.0, 12.0));
                None
            }
            BoardCmd::InputTrim(db) => {
                if db.is_finite() {
                    self.trim_target = db_gain(db.clamp(TRIM_RANGE_DB.0, TRIM_RANGE_DB.1));
                    if self.fresh {
                        self.trim = self.trim_target;
                    }
                }
                None
            }
        }
    }

    fn trash(&mut self) -> Option<Box<dyn Pedal>> {
        self.dropped.pop()
    }

    fn spill(&mut self) -> bool {
        let hold = self.tail_hold;
        let first = self
            .slots
            .iter()
            .position(|s| s.wet_only && (s.g > 0.0 || s.quiet < hold));
        match first {
            Some(k) if !self.fresh => {
                self.spill = Some((k, 1.0));
                // (nothing moves under it now)
                self.order = None;
                true
            }
            _ => false,
        }
    }

    fn pieces(&mut self, out: &mut [(u32, f32); MAX_BLOCKS]) -> usize {
        // (as they come out of the rig: the level is after them all)
        let live = self.slots.iter_mut().filter(|s| !s.dying);
        let mut n = 0;
        for (o, s) in out.iter_mut().zip(live) {
            *o = (s.uid, std::mem::take(&mut s.peak));
            n += 1;
        }
        n
    }

    fn limited_db(&mut self) -> f32 {
        let g = std::mem::replace(&mut self.limit_min, 1.0);
        if g < 1.0 { -20.0 * g.max(1e-6).log10() } else { 0.0 }
    }
}

/// The processor for a board (allocates: off the audio thread).
pub fn make_board(board: &Board, rate: u32) -> Box<dyn crate::rt::ToneProcessor> {
    Box::new(BoardProcessor::new(board, rate))
}

/// Render `x` (mono) through a board offline, in blocks of 128 like the audio thread.
pub fn render(board: &Board, rate: u32, x: &[f32]) -> Vec<f32> {
    use crate::rt::ToneProcessor;
    let mut p = BoardProcessor::new(board, rate);
    let mut y = x.to_vec();
    for c in y.chunks_mut(128) {
        p.process(c);
    }
    y
}

/// What the limiter at a board's end did over a render.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limited {
    /// The most it turned down (dB, 0 or more).
    pub max_db: f32,
    /// Samples it turned down by more than 1 dB, and all samples.
    pub over_1db: u64,
    pub samples: u64,
}

/// How far and how long the limiter at a board's end holds a sound down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Held {
    /// The most it turns down, and what it turns down by for 1 % of the time or more (dB, 0 or more).
    pub max_db: f32,
    pub p99_db: f32,
    /// How much of the time it turns down by over 1, 2 and 3 dB (%).
    pub over: [f32; 3],
    /// The longest it stays over 2 dB (s).
    pub longest: f32,
}

/// What `render_raw` made, as the limiter and the last clipping stage at a board's end leave it, and how it was held down.
pub fn limit(y: &mut [f32], rate: u32) -> Held {
    let mut lim = dsp::Limiter::new(rate as f32);
    let mut down: Vec<f32> = Vec::with_capacity(y.len());
    let (mut run, mut longest) = (0usize, 0usize);
    for v in y.iter_mut() {
        let s = if v.is_finite() { *v } else { 0.0 };
        let g = lim.gain(s);
        *v = dsp::soft_limit(s * g);
        let d = (-20.0 * g.max(1e-6).log10()).max(0.0);
        run = if d > 2.0 { run + 1 } else { 0 };
        longest = longest.max(run);
        down.push(d);
    }
    let n = down.len().max(1) as f32;
    let over = [1.0, 2.0, 3.0].map(|t| down.iter().filter(|d| **d > t).count() as f32 / n * 100.0);
    down.sort_by(f32::total_cmp);
    Held {
        max_db: down.last().copied().unwrap_or(0.0),
        p99_db: down.get(down.len() * 99 / 100).copied().unwrap_or(0.0),
        over,
        longest: longest as f32 / rate as f32,
    }
}

/// `render`, and what the board's limiter did.
pub fn render_limited(board: &Board, rate: u32, x: &[f32]) -> (Vec<f32>, Limited) {
    use crate::rt::ToneProcessor;
    let mut p = BoardProcessor::new(board, rate);
    let mut y = x.to_vec();
    for c in y.chunks_mut(128) {
        p.process(c);
    }
    (y, p.limited)
}

/// `render` without the limiter and the last clipping stage: what the board makes, over full scale or not finite as
/// it comes. For measuring.
pub fn render_raw(board: &Board, rate: u32, x: &[f32]) -> Vec<f32> {
    render_unless(board, rate, x, &|| false).unwrap_or_default()
}

/// `render_raw`, given up (None) as soon as `stop` says so: asked before it starts and every 0.1 s of sound.
pub fn render_unless(
    board: &Board,
    rate: u32,
    x: &[f32],
    stop: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<f32>> {
    use crate::rt::ToneProcessor;
    if stop() {
        return None;
    }
    let mut p = BoardProcessor::new(board, rate);
    p.raw = true;
    let mut y = x.to_vec();
    let every = (rate as usize / 1280).max(1);
    for (i, c) in y.chunks_mut(128).enumerate() {
        if i % every == 0 && stop() {
            return None;
        }
        p.process(c);
    }
    Some(y)
}

/// How much louder a board makes an idle input's hiss (dB, from -90 dBFS of white noise). Crunch is 19 to 24 (a JCM800
/// at gain 3.5, our Crunch and Blues), as a real amp hisses; over about 28 the hiss between notes is loud and the
/// board wants a gate (a JCM800 from gain 6, the Mesa-style amp 57, a Tube Screamer into the lead amp 50, fuzz 47).
/// Renders 0.4 s, off the audio thread.
pub fn hiss_gain_db(board: &Board) -> f32 {
    hiss_gain_at(board)
}

/// Over this much hiss gain (`hiss_gain_db`) a board's idle noise is plainly audible (a guitar's single-coil buzz
/// comes out near -50 dBFS, `quickrs-cli board idle`): song tones get a gentle gate and the room offers one (P38.2).
pub const GATE_HISS_DB: f32 = 20.0;

// -- the gate's threshold from the input's noise (P41.1, D163) -------------------------------------------------------

/// The input's noise floor after the input boost (dBFS, as f32 bits; NaN: not measured), from Calibrate or the room's
/// Learn noise. Set by the app (`calibrate::apply`); read when a gate is made.
#[cfg(not(test))]
static NOISE_FLOOR: AtomicU32 = AtomicU32::new(0x7fc0_0000);
// (each test its own: a song tone's gate depends on it, and tests run side by side)
#[cfg(test)]
thread_local! {
    static TEST_FLOOR: std::cell::Cell<u32> = const { std::cell::Cell::new(0x7fc0_0000) };
}

/// A gate opens this far over the input's noise floor (and closes 6 dB under that, its hysteresis: at the floor). Noise
/// alone stays under it and lets it close, 2 dB more of it too; 8 dB (D162) cut a quiet guitar's decays (P56.1).
pub const GATE_OVER_FLOOR_DB: f32 = 6.0;

/// The input's noise floor as measured (dBFS after the input boost); gates believe it only when it is plausible
/// (`floor_plausible`).
pub fn set_noise_floor(db: Option<f32>) {
    let v = db
        .filter(|d| d.is_finite())
        .map(|d| d.clamp(-120.0, 0.0))
        .unwrap_or(f32::NAN);
    #[cfg(not(test))]
    NOISE_FLOOR.store(v.to_bits(), Ordering::Relaxed);
    #[cfg(test)]
    TEST_FLOOR.set(v.to_bits());
}

/// A noise floor over this (dBFS after the input boost) isn't one: a reading with the strings ringing, or a broken
/// cable. Gates take `FLOOR_DOUBTED_DB` instead (P56.1).
pub const FLOOR_PLAUSIBLE_DB: f32 = -50.0;

/// The noise floor gates take when the reading can't be one: a noisy input's, so that they go deep enough. -50 here cut a
/// quiet guitar's playing.
pub const FLOOR_DOUBTED_DB: f32 = -62.0;

/// Whether a saved noise floor (dBFS after the input boost) can be one.
pub fn floor_plausible(db: f32) -> bool {
    db.is_finite() && db <= FLOOR_PLAUSIBLE_DB
}

/// The input's noise floor after the input boost (dBFS), when measured (as measured: it may not be plausible).
pub fn noise_floor() -> Option<f32> {
    #[cfg(not(test))]
    let v = f32::from_bits(NOISE_FLOOR.load(Ordering::Relaxed));
    #[cfg(test)]
    let v = f32::from_bits(TEST_FLOOR.get());
    v.is_finite().then_some(v)
}

/// A gate's threshold (dB): the measured noise floor (`FLOOR_DOUBTED_DB` when it can't be one) plus `GATE_OVER_FLOOR_DB`;
/// unmeasured, -62 for a gentle gate (a crunch) and -54 for a firm one (high gain), as before. Within -80..-44.
pub fn gate_threshold(firm: bool) -> f32 {
    match noise_floor() {
        Some(f) if floor_plausible(f) => (f + GATE_OVER_FLOOR_DB).max(-80.0),
        Some(_) => FLOOR_DOUBTED_DB + GATE_OVER_FLOOR_DB,
        None if firm => -54.0,
        None => -62.0,
    }
}

/// A gate as a song tone or the room adds one (P41.1, D162): keyed on the input, its threshold from the noise floor; a
/// gentle one (a crunch: turns the hiss down 30 dB, a slow 150 ms) or a firm one (high gain: 60 dB, 120 ms).
pub fn new_gate(firm: bool) -> Block {
    Block::of("gate")
        .expect("gate")
        .with("threshold", gate_threshold(firm))
        .with("release", if firm { 120.0 } else { 150.0 })
        .with("range", if firm { -60.0 } else { -30.0 })
        .with("key", 0.0)
}

/// Where a new gate goes on a board (P41.1, D162): right after the amp (the first one on, else the first), else after
/// the last drive or fuzz, else first. Keyed on the input, it turns the amp's hiss and sustain down together there,
/// and comes before the delays and reverbs, whose tails ring on.
pub fn gate_slot(b: &Board) -> usize {
    let amp = b
        .blocks
        .iter()
        .position(|x| x.on && x.def().kind == Kind::Amp)
        .or_else(|| b.first(Kind::Amp));
    if let Some(i) = amp {
        // (a capture's own model of ours, off, follows it: the gate goes after both)
        let mut j = i + 1;
        while j < b.blocks.len() && b.blocks[j].def().kind == Kind::Amp && !b.blocks[j].on {
            j += 1;
        }
        return j;
    }
    b.blocks
        .iter()
        .rposition(|x| matches!(x.def().kind, Kind::Drive | Kind::Fuzz))
        .map(|i| i + 1)
        .unwrap_or(0)
}

/// How much louder a board makes a guitar's idle noise (dB), gates and all: the most of hiss and of mains buzz at 50 and
/// at 60 Hz, each at -90 dBFS. A bass amp and its cab raise buzz far more than they raise hiss, whose power is mostly
/// above what they pass. Off the audio thread.
pub fn idle_gain_db(board: &Board) -> f32 {
    [50.0, 60.0]
        .iter()
        .map(|f| quiet_gain(board, &buzz(*f)))
        .fold(hiss_gain_at(board), f32::max)
}

/// -90 dBFS: the idle inputs' RMS, far under anything a board clips or compresses.
const IDLE_RMS: f32 = 3.162e-5;
const IDLE_RATE: u32 = 48000;
const IDLE_N: usize = IDLE_RATE as usize * 2 / 5;

/// A pickup's mains buzz: `mains` Hz and its harmonics to 600 Hz, each 3 dB under the one before.
fn buzz(mains: f32) -> Vec<f32> {
    let mut x = vec![0.0f32; IDLE_N];
    for k in 1..=(600.0 / mains) as usize {
        let a = db_gain(-3.0 * (k - 1) as f32);
        let w = std::f64::consts::TAU * (mains * k as f32) as f64 / IDLE_RATE as f64;
        for (i, v) in x.iter_mut().enumerate() {
            *v += a * (w * i as f64 + k as f64).sin() as f32;
        }
    }
    let g = IDLE_RMS / (x.iter().map(|v| v * v).sum::<f32>() / IDLE_N as f32).sqrt();
    x.iter_mut().for_each(|v| *v *= g);
    x
}

fn hiss_gain_at(board: &Board) -> f32 {
    let mut seed = 0x2545_f491u32;
    let x: Vec<f32> = (0..IDLE_N)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            // uniform on [-a, a] has an RMS of a / sqrt(3)
            (seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * IDLE_RMS * 3f32.sqrt()
        })
        .collect();
    quiet_gain(board, &x)
}

/// How much louder (dB) an idle input of `IDLE_RMS` comes out, its first tenth of a second not counted.
fn quiet_gain(board: &Board, x: &[f32]) -> f32 {
    let y = render_raw(board, IDLE_RATE, x);
    let tail = &y[x.len() / 4..];
    let rms = (tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt();
    20.0 * (rms.max(1e-9) / IDLE_RMS).log10()
}
