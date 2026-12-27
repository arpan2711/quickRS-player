//! Song tones finished on the board that will play (P56.1, D704). New code. A tone's loudness and its gate used to be
//! worked out on our modelled board before its amps, cabs and drives were swapped for NAM captures, so a tone on
//! captures came out wherever the captures put it. Here the board itself is rendered, captures included, and its gate
//! and level set from that: `rs_gear::board_keyed` finishes our boards, the app's `captures::song_board_in` the ones
//! on captures.
//!
//! - Level: to `level::TARGET_LUFS` on what the song plays on the tone (`played`, P61: D920), whatever RS's own volume
//!   says (D921). When that asks for more of the level knob than `REACH_DB`, the
//!   make-up goes into the chain (a capture's Output, an IR's Level, a quiet amp of ours turned up) and the board is
//!   measured again.
//! - Gate (D706): from the idle noise the board itself puts out, at the input's measured noise floor. Over `IDLE_OPEN_DB` it
//!   gets a gate after the amp, keyed on the input (D162), turning down as far as `IDLE_GATED_DB`; a driven tone never less
//!   than D162 gave it.
//!
//! Off the audio thread: `measure` renders (a few ms for a board of ours, some 0.3 s a capture); `apply` is cheap.

use serde::{Deserialize, Serialize};

use super::catalog::Kind;
use super::level::{RATE, TARGET_LUFS, lufs};
use super::played::Di;
use super::{Block, Board, GATE_HISS_DB, MAX_BLOCKS, loudness, nam};

/// Part of a kept measurement's key: raised when `measure` would give other numbers for the same board.
pub const VERSION: u32 = 9;

/// A board on a dry guitar (`played::Di`) at its level 0, its gates left out and nothing limited.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    /// Loudness (LUFS; -70 or less: silent).
    pub lufs: f32,
    /// Sample peak (dBFS; may be over 0).
    pub peak_db: f32,
    /// How much louder it makes an idle guitar's noise (dB): the most of hiss and mains buzz (`idle_gain_db`).
    pub hiss_db: f32,
}

/// What finishing did to a board, and what it plays like now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// Nothing usable comes out (silent or not finite): the board is unchanged, use another one.
    pub silent: bool,
    /// The loudness asked for (LUFS on the DI it was measured on, as all here).
    pub want_lufs: f32,
    /// The loudness it plays at now (LUFS).
    pub lufs: f32,
    /// The level set (dB).
    pub level_db: f32,
    /// Make-up moved into the chain because the level alone didn't reach (dB; 0: none).
    pub makeup_db: f32,
    /// The peak before the limiter on the reference DI (dBFS).
    pub peak_db: f32,
    /// The idle noise at the output with nothing played, its gate open (dBFS).
    pub idle_open_db: f32,
    /// The same with the gate as set (dBFS).
    pub idle_db: f32,
    /// The gate's Range (dB, negative), when the board has one switched on.
    pub gate_db: Option<f32>,
}

/// Idle noise at a board's output (dBFS RMS) above which it gets a gate, and where the gate brings it.
pub const IDLE_OPEN_DB: f32 = -62.0;
pub const IDLE_GATED_DB: f32 = -72.0;
/// The input's noise floor when none was measured (dBFS): an ordinary single coil's. (A reading that can't be one:
/// `FLOOR_DOUBTED_DB`.)
pub const FLOOR_DB: f32 = -70.0;
/// Hiss gain (dB) over which a driven tone's gate is a firm one (D162).
const FIRM_HISS_DB: f32 = 28.0;
/// The shallowest and the deepest Range a gate is given (dB).
const RANGE_DB: (f32, f32) = (10.0, 60.0);
/// The level knob used for levelling (its own range is -24..+12); past it the make-up moves into the chain, to leave the
/// knob at `REACH_TO_DB`.
const REACH_DB: (f32, f32) = (-18.0, 9.0);
const REACH_TO_DB: (f32, f32) = (-12.0, 6.0);
/// Where the level knob ends (dB).
const LEVEL_MOST: f32 = 12.0;
/// A tone the part plays fewer notes and chords on than this is levelled within `FEW_APART_DB` of the reference.
pub const FEW_NOTES: usize = 32;
const FEW_APART_DB: f32 = 4.0;
/// A board quieter than this on the reference DI (LUFS) is taken as silent.
const SILENT_LUFS: f32 = -60.0;

/// The board as it is measured: level 0, its gates left out (a capture's own too).
fn ungated(board: &Board) -> Board {
    let mut b = board.clone();
    b.blocks.retain(|x| x.def().id != "gate");
    for x in b.blocks.iter_mut().filter(|x| x.def().id == "amp_nam") {
        x.set("gate", -90.0);
    }
    b.level_db = 0.0;
    b
}

/// This thread, and the ones it measures on, after everything else there is to do: a song being read, the picture.
pub fn stand_back() {
    #[cfg(windows)]
    // SAFETY: only this thread's own priority.
    unsafe {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

/// The time of a beat of a tremolo on the board (s).
fn beat(b: &Board) -> Option<f64> {
    let trem = b.blocks.iter().find(|x| x.on && x.def().id == "tremolo")?;
    let hz = super::dsp::sweep(1.0, 12.0, trem.get("speed")? / 10.0);
    Some(1.0 / hz as f64)
}

/// Render the board on `di`, and on an idle input with the reference (`hiss_db` is 0 on another DI). The same board and DI
/// always give the same numbers.
pub fn measure(board: &Board, di: &Di) -> Measured {
    measure_unless(board, di, &|| false).unwrap_or(BROKEN)
}

/// What a board that gives no numbers counts as: silent.
const BROKEN: Measured = Measured {
    lufs: -70.0,
    peak_db: -120.0,
    hiss_db: 0.0,
};

/// `measure`, given up (None) once `stop` says so: nobody is waiting for it any more.
pub fn measure_unless(board: &Board, di: &Di, stop: &(dyn Fn() -> bool + Sync)) -> Option<Measured> {
    let b = ungated(board);
    let x = di.samples();
    let (y, hiss_db) = match di {
        // (its idle noise at the same time: together some 3 s of guitar)
        Di::Reference(_) | Di::Old(_) => std::thread::scope(|s| {
            let idle = s.spawn(|| super::idle_gain_db(&b));
            let y = super::render_unless(&b, RATE, &x, stop);
            (y, idle.join().unwrap_or(f32::NAN))
        }),
        // (on several threads: as long to wait for as the reference)
        Di::Played(_) => std::thread::scope(|s| {
            let b = &b;
            // (a tremolo starts with the board: the same notes always fell in its dips. Each passage is heard twice, half a
            // beat apart, each at another place of the beat; a part of a passage or two more often)
            let beat = beat(b);
            let secs = match beat {
                Some(_) => super::played::WINDOW,
                None => super::played::PIECE,
            };
            let passages = x.chunks((secs * RATE as f64) as usize);
            let n = match beat {
                Some(_) => 2 * passages.len().max(4),
                None => passages.len(),
            };
            let twice = if beat.is_some() { 2 } else { 1 };
            let pieces: Vec<_> = passages
                .cycle()
                .flat_map(|c| std::iter::repeat_n(c, twice))
                .take(n)
                .enumerate()
                .map(|(i, c)| {
                    let at = (i / 2) as f64 * 0.618 + (i % 2) as f64 * 0.5;
                    let lead = (beat.map_or(0.0, |s| s * at.fract()) * RATE as f64) as usize;
                    s.spawn(move || {
                        stand_back();
                        let mut x = vec![0.0; lead];
                        x.extend_from_slice(c);
                        super::render_unless(b, RATE, &x, stop).map(|mut y| y.split_off(lead))
                    })
                })
                .collect();
            let y: Option<Vec<Vec<f32>>> = pieces
                .into_iter()
                .map(|p| p.join().unwrap_or(Some(vec![f32::NAN])))
                .collect();
            (y.map(|y| y.concat()), 0.0)
        }),
    };
    let y = y?;
    if y.iter().any(|v| !v.is_finite()) || !hiss_db.is_finite() {
        return Some(BROKEN);
    }
    let peak = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    Some(Measured {
        lufs: lufs(&y),
        peak_db: 20.0 * peak.max(1e-6).log10(),
        hiss_db,
    })
}

/// `measure`, kept in memory for the boards measured lately (a song opened again measures nothing).
pub fn measure_kept(board: &Board, di: &Di) -> Measured {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashMap<String, Measured>>> = Mutex::new(None);
    let mut key = signature(board, di);
    let f = files(board);
    if !f.is_empty() {
        key.push_str(&format!(" {}", nam::input_dbu()));
        for id in f {
            key.push_str(&format!(" {id}@{}", nam::stamp(id)));
        }
    }
    let hit = |g: &Option<HashMap<String, Measured>>| g.as_ref().and_then(|m| m.get(&key)).copied();
    if let Some(m) = hit(&SEEN.lock().unwrap_or_else(|e| e.into_inner())) {
        return m;
    }
    let m = measure(board, di);
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let kept = g.get_or_insert_with(HashMap::new);
    if kept.len() > 4096 {
        kept.clear();
    }
    kept.insert(key, m);
    m
}

/// The level that brings a board measured `m` to the loudness of every song tone (dB; None: it's silent).
pub fn level_for(m: &Measured) -> Option<f32> {
    let there = m.lufs.is_finite() && m.lufs > SILENT_LUFS;
    there.then(|| (((TARGET_LUFS - m.lufs) * 10.0).round() / 10.0).clamp(-24.0, LEVEL_MOST))
}

/// Set the board's level and gate from its measurement.
pub fn apply(board: &mut Board, m: &Measured) -> Report {
    let want = TARGET_LUFS;
    let Some(level) = level_for(m) else {
        return Report {
            silent: true,
            want_lufs: want,
            lufs: m.lufs,
            ..Default::default()
        };
    };
    board.level_db = level;
    let floor = match super::noise_floor() {
        Some(f) if super::floor_plausible(f) => f,
        Some(_) => super::FLOOR_DOUBTED_DB,
        None => FLOOR_DB,
    };
    // (a saturated amp's noise can't be louder than its playing)
    let idle_open = (floor + m.hiss_db).min(m.lufs) + level;
    let gate_db = set_gate(board, m.hiss_db, idle_open);
    Report {
        silent: false,
        want_lufs: want,
        lufs: m.lufs + level,
        level_db: level,
        makeup_db: 0.0,
        peak_db: m.peak_db + level,
        idle_open_db: idle_open,
        idle_db: idle_open + gate_db.unwrap_or(0.0),
        gate_db,
    }
}

/// The gate the board's idle noise asks for: added after the amp, or the one it has (RS's own) turned down further and
/// opening no lower than the noise allows. Returns
/// the Range of the gate switched on, if there is one.
fn set_gate(board: &mut Board, hiss_db: f32, idle_open: f32) -> Option<f32> {
    let driven = !clean(board, hiss_db);
    let mut need = if idle_open > IDLE_OPEN_DB {
        (idle_open - IDLE_GATED_DB).ceil().clamp(RANGE_DB.0, RANGE_DB.1)
    } else {
        0.0
    };
    let firm = driven && hiss_db > FIRM_HISS_DB;
    let at = board.blocks.iter().position(|b| b.def().id == "gate");
    if let Some(i) = at {
        let g = &mut board.blocks[i];
        if need > 0.0 {
            g.on = true;
            let r = g.get("range").unwrap_or(-60.0);
            g.set("range", r.min(-need));
            // (one under the noise would stand open; a higher one is the song's own choice)
            let t = super::gate_threshold(firm);
            g.set("threshold", g.get("threshold").unwrap_or(t).max(t));
        }
        return if g.on { g.get("range") } else { None };
    }
    // (D162: a crunch's gate at least 30 dB, high gain's 60)
    if driven && hiss_db > GATE_HISS_DB {
        need = need.max(if firm { 60.0 } else { 30.0 });
    }
    if need <= 0.0 || board.blocks.len() >= MAX_BLOCKS {
        return None;
    }
    let mut g = super::new_gate(firm).with("range", -need);
    if !driven {
        // a decay's last part fades slowly
        g.set("release", if need > 30.0 { 200.0 } else { 400.0 });
    }
    let slot = super::gate_slot(board);
    board.blocks.insert(slot, g);
    Some(-need)
}

/// A clean tone: for a board of ours as RS's mapping has it (`rs_gear::clean_tone`); on a capture, one at a low gain with
/// nothing driving it, or when the library doesn't know its gain, one that adds little hiss.
fn clean(board: &Board, hiss_db: f32) -> bool {
    let amp = board
        .blocks
        .iter()
        .position(|b| b.on && b.def().kind == Kind::Amp);
    let Some(i) = amp.filter(|&i| board.blocks[i].def().file) else {
        return super::rs_gear::clean_tone(board);
    };
    if board.blocks[..i]
        .iter()
        .any(|b| b.on && matches!(b.def().kind, Kind::Drive | Kind::Fuzz))
    {
        return false;
    }
    let b = &board.blocks[i];
    match b
        .get("gain")
        .filter(|g| *g >= 0.0)
        .or_else(|| nam::ladder_gain(b.asset))
    {
        Some(g) => g < 4.0,
        None => hiss_db <= GATE_HISS_DB,
    }
}

/// Finish a song tone's board: measure it (as it plays, captures included), bring its level within reach, set its
/// gate and level.
pub fn song_tone(board: &mut Board, di: &Di) -> Report {
    song_tone_with(board, di, &mut measure_kept)
}

/// `song_tone` with the caller's own `measure` (one that keeps its results). It may be asked for more than one board:
/// when the level alone doesn't reach, the make-up moves into the chain and the changed board is measured.
pub fn song_tone_with(
    board: &mut Board,
    di: &Di,
    measure: &mut dyn FnMut(&Board, &Di) -> Measured,
) -> Report {
    let before = board.clone();
    // (all but the last word on the reference, which is short: what it needs in the chain, its noise)
    let short = Di::Reference(di.bass());
    let mut m = measure(board, &short);
    let mut makeup = 0.0;
    for _ in 0..3 {
        if !m.lufs.is_finite() || m.lufs <= SILENT_LUFS {
            break;
        }
        let need = TARGET_LUFS - m.lufs;
        if (REACH_DB.0..=REACH_DB.1).contains(&need) {
            break;
        }
        let Some(db) = make_up(board, need - need.clamp(REACH_TO_DB.0, REACH_TO_DB.1)) else {
            break;
        };
        makeup += db;
        m = measure(board, &short);
    }
    if matches!(di, Di::Played(_)) && m.lufs.is_finite() && m.lufs > SILENT_LUFS {
        let mut on = measure(board, di);
        // (a part so quiet that the knob ends before it's loud enough: the rest goes into the chain too)
        let over = TARGET_LUFS - on.lufs - LEVEL_MOST;
        if on.lufs.is_finite()
            && on.lufs > SILENT_LUFS
            && over > 0.05
            && let Some(db) = make_up(board, over)
        {
            makeup += db;
            m.hiss_db = measure(board, &short).hiss_db;
            on = measure(board, di);
        }
        if on.lufs.is_finite() && on.lufs > SILENT_LUFS {
            // (a tone the part hardly plays on isn't moved far from where the reference puts it: round 3, Bohemian
            // Rhapsody's clean was lifted 11 dB for 24 quiet notes, and stepped 6 LU into the next tone)
            let few = matches!(di, Di::Played(p) if p.onsets < FEW_NOTES);
            let lufs = match few {
                true => on.lufs.clamp(m.lufs - FEW_APART_DB, m.lufs + FEW_APART_DB),
                false => on.lufs,
            };
            m = Measured {
                hiss_db: m.hiss_db,
                peak_db: on.peak_db,
                lufs,
            };
        }
    }
    let mut r = apply(board, &m);
    if r.silent {
        *board = before;
    } else {
        r.makeup_db = makeup;
    }
    r
}

/// Move `db` of the level into the chain: the last capture of an amp (its Output), else an IR cab's Level, else, upward
/// only, an amp of ours turned up as far as it gets louder, or with no amp (an acoustic simulator) the studio compressor's
/// Makeup. Returns what was moved, None when there is nowhere to.
fn make_up(board: &mut Board, db: f32) -> Option<f32> {
    for (id, k) in [("amp_nam", "output"), ("cab_ir", "level")] {
        let Some(b) = board
            .blocks
            .iter_mut()
            .rev()
            .find(|b| b.on && b.def().id == id && b.asset != 0)
        else {
            continue;
        };
        let was = b.get(k).unwrap_or(0.0);
        b.set(k, was + db);
        let moved = b.get(k).unwrap_or(was) - was;
        if moved.abs() > 0.05 {
            return Some(moved);
        }
    }
    if db <= 0.0 {
        return None;
    }
    if !board.blocks.iter().any(|b| b.on && b.def().kind == Kind::Amp) {
        return make_up_no_amp(board, db);
    }
    let b = board
        .blocks
        .iter_mut()
        .find(|b| b.on && b.def().kind == Kind::Amp)?;
    let key = loudness::gain_key(b.def());
    let (id, was) = (b.def().id, b.get(key)?);
    let now = loudness::lufs_at(id, was)?;
    // the least gain that is loud enough, or the loudest there is
    let mut best = (was, now);
    let mut g = was;
    while g < 10.0 && best.1 < now + db {
        g = (g + 0.1).min(10.0);
        let l = loudness::lufs_at(id, g)?;
        if l > best.1 {
            best = (g, l);
        }
    }
    if best.1 - now < 0.2 {
        return None;
    }
    b.set(key, best.0);
    Some(best.1 - now)
}

/// The Makeup of the last studio compressor on, or of one added at the end that only adds gain (ratio 1).
fn make_up_no_amp(board: &mut Board, db: f32) -> Option<f32> {
    let comp = |b: &Block| b.on && b.def().id == "studio_comp";
    if !board.blocks.iter().any(comp) {
        if board.blocks.len() >= MAX_BLOCKS {
            return None;
        }
        board.blocks.push(
            Block::of("studio_comp")?
                .with("threshold", 0.0)
                .with("ratio", 1.0)
                .with("makeup", 0.0),
        );
    }
    let b = board.blocks.iter_mut().rev().find(|b| comp(b))?;
    let was = b.get("makeup")?;
    b.set("makeup", was + db);
    let moved = b.get("makeup")? - was;
    (moved > 0.05).then_some(moved)
}

/// What a measurement depends on, as a string: the DI, the board without its level and gates, and the song's tempo when a delay
/// follows it. The files behind its captures and IRs are named by id only (`files`): a key kept on disk needs their facts
/// beside it.
pub fn signature(board: &Board, di: &Di) -> String {
    let b = ungated(board);
    let tempo = if b.blocks.iter().any(|x| x.get("sync").is_some_and(|s| s > 0.0)) {
        super::tempo()
    } else {
        0.0
    };
    format!("{} {tempo:.1} {:?} {}", di.key(), files(&b), b.to_json())
}

/// The captures and IRs a board plays (library ids; a capture's Gain picks the file), for a kept measurement's key.
pub fn files(board: &Board) -> Vec<u32> {
    board
        .blocks
        .iter()
        .filter(|b| b.on && b.def().file && b.asset != 0)
        .map(super::effective_asset)
        .collect()
}
