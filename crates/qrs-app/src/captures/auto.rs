//! A song's tone from NAM captures (new in quickRS, P33.2, D82): RS's rig for the tone becomes our board as
//! before (`rs_gear::board_keyed`, which keeps each block's gear key), then every amp, cab, drive and fuzz is
//! swapped for a capture of it from the library:
//! - one set up for the song; for an amp, the amp on the song's record; the capture of that very unit (`Item::rs` has
//!   the gear key; a cab by its body, "GB412CMKII"); for an amp, the real gear behind RS's by the capture's own gear
//!   words (P41.1, D164); else the capture standing in for the same model of ours (`Item::skin`), bass gear for a bass
//!   tone (`pick_for`);
//! - of those, the one whose gain is nearest the block's (a capture is one setting of the real knobs), ties to the
//!   lowest id, so a tone always gets the same captures; one further away than `GAIN_WINDOW` isn't taken at all, and
//!   with none near enough anywhere our own model plays (P56.2, D711);
//! - an amp capture with its cab in it turns the cab off; nothing found leaves our block; an amp capture's post-EQ
//!   gets the song's Bass, Mid and Treble (`song_eq`, P41.1);
//! - only a capture that loads and builds is picked, and the unit of ours it replaces stays, off, after it (P38.2, D153).
//!
//! Delay, reverb, modulation, EQ, gate and compression stay ours: NAM can't capture time-based effects. At most
//! `MAX_CAPTURES` captures a board (each is ~15-20% of a core).

use qrs_audio::board::{Block, Board, Kind, MAX_BLOCKS, loudness, nam, rs_gear};
use qrs_formats::rig::RigTone;

use super::quiet::Skip;
use super::{Item, Kind as CKind, Library};

/// Captures on one board at most (amps and pedals; IRs are cheap): two keeps a board under ~45% of a core (the
/// library check: three reached 75%), further drives stay ours.
pub const MAX_CAPTURES: usize = 2;

/// The knob that says how hard a block drives (its gain, else its drive or volume).
pub fn gain_of(b: &Block) -> Option<f32> {
    ["gain", "drive", "dist", "fuzz", "sustain", "volume"]
        .iter()
        .find_map(|k| b.get(k))
}

/// How far a capture's gain may be from the song's (points of 10) for it to play the song's part (P56.2, D711): a
/// capture is one setting, and one further off is another sound (a clean Twin for a lead channel). One set up for the
/// song gets a little more.
pub const GAIN_WINDOW: f32 = 2.5;
pub const GAIN_WINDOW_SONG: f32 = 3.5;
/// A clean block never gets a capture over this, by the library's gain or as measured (a “clean” one that's
/// squashed flat is there in real libraries), a driven one (`DRIVEN`) never one under `DRIVEN_MIN`.
const CLEAN_MAX: f32 = 5.0;
const DRIVEN: f32 = 6.0;
const DRIVEN_MIN: f32 = 3.0;

/// The gain a block asks for, 0-10 (a boost's dB on the same scale; 5 when it has no such knob).
pub fn gain_asked(b: &Block) -> f32 {
    match (b.def().id, gain_of(b)) {
        ("boost", Some(db)) => db / 2.0,
        (_, g) => g.unwrap_or(5.0),
    }
}

/// Whether capture `it` drives about as hard as block `b` asks: within the window. A capture whose gain isn't known
/// (nothing in the library, not measured yet) doesn't; an IR always does.
pub fn gain_fits(b: &Block, it: &Item, for_song: bool) -> bool {
    if it.kind == CKind::Ir {
        return true;
    }
    let Some(has) = it.drives() else { return false };
    let asks = gain_asked(b);
    let window = if for_song { GAIN_WINDOW_SONG } else { GAIN_WINDOW };
    // (asked of the block as it plays: kept off beside its capture, it would count as no amp at all)
    let clean = b.def().kind == Kind::Amp && rs_gear::clean_tone(&Board::new(vec![Block { on: true, ..*b }]));
    (has - asks).abs() <= window + 1e-3
        && !(clean && has.max(it.drive.unwrap_or(0.0)) > CLEAN_MAX)
        && !(asks >= DRIVEN && has < DRIVEN_MIN)
}

/// The library kind that stands in for a block of ours, if any.
fn kind_for(b: &Block) -> Option<CKind> {
    let def = b.def();
    if def.file || def.id == "acoustic" {
        return None;
    }
    match def.kind {
        Kind::Amp => Some(CKind::Nam),
        Kind::Drive | Kind::Fuzz => Some(CKind::Pedal),
        Kind::Cab => Some(CKind::Ir),
        _ => None,
    }
}

/// The song a tone is from (P41.1): its title and artist, lower case. A capture set up for the song (`Item::songs`)
/// comes first, then the amp on the record (`RECORDS`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SongHint {
    pub title: String,
    pub artist: String,
}

impl SongHint {
    pub fn new(artist: &str, title: &str) -> SongHint {
        SongHint {
            title: title.trim().to_lowercase(),
            artist: artist.trim().to_lowercase(),
        }
    }
}

/// The real amp behind each of RS's (P41.1, D164: "a Dual Rec song gets a Recto capture"), as words a capture's gear
/// or name carries (lower case): the captures whose gear says so come before any of the same model of ours.
pub const REAL_GEAR: &[(&str, &[&str])] = &[
    ("Amp_AT20", &["deluxe reverb"]),
    ("Amp_AT120", &["hot rod"]),
    (
        "Amp_TW26",
        &[
            "twin reverb",
            "super reverb",
            "princeton",
            "vibrolux",
            "pro reverb",
        ],
    ),
    ("Amp_TW22", &["5e3", "tweed deluxe"]),
    ("Amp_TW40", &["bassman"]),
    ("Amp_CS90", &["jazz chorus", "jc-120", "jc120"]),
    ("Amp_CS100", &["jazz chorus", "jc-120", "jc120"]),
    ("Amp_CS120", &["jazz chorus", "jc-120", "jc120"]),
    ("Amp_EN30", &["ac30", "ac 30"]),
    ("Amp_EN50", &["ac50", "ac 50", "ac15", "ac 15"]),
    ("Amp_BT15", &["matchless", "badcat", "bad cat"]),
    ("Amp_BT30", &["matchless", "badcat", "bad cat"]),
    ("Amp_BT45", &["friedman", "bogner"]),
    ("Amp_CA38", &["mark i ", "mark iv", "mark v"]),
    ("Amp_CA85", &["mark ii", "mark iii"]),
    ("Amp_CA100", &["rectifier", "recto"]),
    ("Amp_GB38", &["jtm45", "jtm 45", "bluesbreaker"]),
    ("Amp_GB50", &["jmp", "super lead"]),
    ("Amp_GB100", &["laney"]),
    ("Amp_HG100", &["soldano", "slo"]),
    ("Amp_HG180", &["diezel", "engl"]),
    ("Amp_HG500", &["5150", "6505"]),
    ("Amp_MarshallPlexi", &["plexi", "super lead", "1959", "1987"]),
    ("Amp_MarshallJTM45", &["jtm45", "jtm 45"]),
    (
        "Amp_Marshall1962Bluesbreaker",
        &["bluesbreaker", "jtm45", "jtm 45"],
    ),
    ("Amp_MarshallJCM800", &["jcm800", "jcm 800"]),
    ("Amp_MarshallDSL15H", &["dsl"]),
    ("Amp_MarshallDSL100H", &["dsl"]),
    ("Amp_MarshallJVM410H", &["jvm"]),
    ("Amp_OrangeAD50", &["orange ad"]),
    ("Amp_OrangeOR50H", &["or50", "or 50", "or100"]),
    ("Amp_OrangeOR100", &["or100", "or 100", "or50"]),
    ("Amp_OrangeTinyTerror", &["tiny terror", "dual terror"]),
    ("Amp_OrangeRockerverb", &["rockerverb"]),
    ("Amp_OrangeJimmyBean", &["jim root"]),
    ("Bass_Amp_HT300B", &["svt-cl", "svt cl", "svt"]),
    ("Bass_Amp_HT100B", &["svt"]),
    ("Bass_Amp_LT25B", &["b-15", "b15", "b-18", "b18", "portaflex"]),
    ("Bass_Amp_LT85B", &["b-15", "b15", "b-18", "b18", "portaflex"]),
    ("Bass_Amp_CH300B", &["gallien", "rb800", "800rb"]),
    ("Bass_Amp_CH350B", &["gallien", "rb800", "800rb"]),
    ("Bass_Amp_CH600B", &["svt-4", "svt4"]),
    ("Bass_Amp_CS75B", &["hartke", "markbass", "mark bass"]),
    ("Bass_Amp_CS240B", &["hartke", "markbass", "mark bass"]),
    ("Bass_Amp_CS300B", &["hartke", "markbass", "mark bass"]),
    ("Bass_Amp_BT975B", &["aguilar"]),
    ("Bass_Amp_OrangeAD200B", &["ad200"]),
    ("Bass_Amp_EdenE300", &["eden"]),
    ("Bass_Amp_EdenWT550", &["eden"]),
    ("Bass_Amp_EdenWT800", &["eden"]),
];

/// The amp on the records, by artist (lower case), where it's well known and RS's tone stands in for it with something
/// else (Last Nite: RS has a Laney; the Strokes played Hot Rod DeVilles). Only a capture you have is picked.
pub const RECORDS: &[(&str, &[&str])] = &[
    ("the strokes", &["hot rod deville"]),
    ("rage against the machine", &["jcm800", "jcm 800"]),
    ("metallica", &["mark iic", "mark ii"]),
    ("stevie ray vaughan", &["super reverb", "vibroverb", "dumble"]),
    (
        "stevie ray vaughan & double trouble",
        &["super reverb", "vibroverb", "dumble"],
    ),
    ("jimi hendrix", &["plexi", "super lead"]),
    ("ac/dc", &["plexi", "super lead", "jtm45"]),
    ("van halen", &["plexi", "super lead"]),
    ("black sabbath", &["laney"]),
    ("u2", &["ac30", "ac 30"]),
    ("queen", &["ac30", "ac 30"]),
];

fn words_of(table: &'static [(&str, &'static [&'static str])], key: &str) -> &'static [&'static str] {
    table
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, w)| *w)
        .unwrap_or(&[])
}

/// A capture's gear or name says one of `words` (lower case).
fn says(i: &Item, words: &[&str]) -> bool {
    let hay = format!("{} {} ", i.gear.as_deref().unwrap_or(""), i.name).to_lowercase();
    words.iter().any(|w| hay.contains(w))
}

#[cfg(feature = "shots")]
/// The capture for block `b` (from gear `key`, if known) on a bass tone or not.
pub fn pick<'a>(lib: &'a Library, b: &Block, key: Option<&str>, bass: bool) -> Option<&'a Item> {
    pick_for(lib, b, key, bass, &SongHint::default(), &|_| true)
}

/// `pick` for a song, among the captures `usable` lets through (P38.2: one that loads; asked of the nearest first, as
/// it may read a file; P41.1, D164):
/// a capture set up for the song; for an amp, the amp on the record (`RECORDS`, by the artist); the unit RS's gear
/// stands for (`Item::rs`; a cab by its body); for an amp, the real gear behind RS's (`REAL_GEAR`, by the capture's
/// own gear words); else one standing in for the same model of ours. Each time the nearest in gain within `gain_fits`,
/// ties to the lowest id; none there, the next of these.
pub fn pick_for<'a>(
    lib: &'a Library,
    b: &Block,
    key: Option<&str>,
    bass: bool,
    song: &SongHint,
    usable: &dyn Fn(&Item) -> bool,
) -> Option<&'a Item> {
    let kind = kind_for(b)?;
    let id = b.def().id;
    let body = key.filter(|_| kind == CKind::Ir).map(rs_gear::cab_body);
    let of_unit = |i: &&Item| {
        key.is_some_and(|k| i.rs.iter().any(|r| r == k))
            || body.is_some_and(|bd| i.rs.iter().any(|r| r.eq_ignore_ascii_case(bd)))
    };
    let of_model = |i: &&Item| i.skin.as_deref() == Some(id);
    let fits = |i: &&Item| i.kind == kind && (kind == CKind::Pedal || i.bass == bass || id == "amp_bass");
    let nearest = |mut c: Vec<&'a Item>, for_song: bool| {
        let g = gain_asked(b);
        let off = |i: &Item| (i.drives().unwrap_or(5.0) - g).abs();
        c.retain(|i| gain_fits(b, i, for_song));
        c.sort_by(|x, y| off(x).total_cmp(&off(y)).then(x.id.cmp(&y.id)));
        c.into_iter().find(|i| usable(i))
    };
    let all = || lib.items.iter().filter(fits);
    if !song.title.is_empty()
        && let Some(i) = nearest(all().filter(|i| i.songs.contains(&song.title)).collect(), true)
    {
        return Some(i);
    }
    if kind == CKind::Nam && !bass {
        let words = words_of(RECORDS, &song.artist);
        if let Some(i) = nearest(all().filter(|i| says(i, words)).collect(), false) {
            return Some(i);
        }
    }
    if let Some(i) = nearest(all().filter(of_unit).collect(), false) {
        return Some(i);
    }
    if kind == CKind::Nam
        && let Some(k) = key
    {
        let words = words_of(REAL_GEAR, k);
        if let Some(i) = nearest(all().filter(|i| says(i, words)).collect(), false) {
            return Some(i);
        }
    }
    nearest(all().filter(of_model).collect(), false)
}

/// The song tone's EQ carried onto a capture's post-EQ (P41.1, D164; the tech's #6): our amp's Bass, Mid and Treble as
/// dB from noon (1.2 dB a step: a capture is one setting of the real knobs, usually at noon), a tweed's Tone as its
/// treble, an AC30's Cut taking treble off; a bass head's dB stack at half. Within the capture's +-12 dB.
pub fn song_eq(ours: &Block) -> [f32; 3] {
    let d = |k: &str| ours.get(k).map(|v| (v - 5.0) * 1.2);
    let [bass, mid, mut treble] = match ours.def().id {
        "amp_tweed" => [None, None, d("tone")],
        "amp_bass_ss" => {
            let h = |k: &str| ours.get(k).map(|v| v * 0.5);
            [h("bass"), h("mid"), h("treble")]
        }
        _ => [d("bass"), d("mid"), d("treble")],
    };
    if ours.def().id == "amp_chime"
        && let Some(c) = ours.get("cut")
    {
        // (the Cut's default, 3, is the voicing; turned up it takes the top off)
        treble = Some(treble.unwrap_or(0.0) - (c - 3.0) * 0.8);
    }
    let r = |v: Option<f32>| ((v.unwrap_or(0.0) * 2.0).round() / 2.0).clamp(-12.0, 12.0);
    [r(bass), r(mid), r(treble)]
}

/// Whether a capture plays: its file is there and its model builds (P56.2: one that doesn't would pass the guitar dry).
fn loaded(i: &Item) -> bool {
    nam::runnable(i.id)
}

#[cfg(any(test, feature = "shots"))]
/// A song tone as a NAM board (our board where the library has nothing for a block).
pub fn nam_board(tone: &RigTone, lib: &Library) -> Board {
    nam_board_with(tone, lib, &loaded)
}

/// `nam_board` for a song: its own captures and the amp on its record first (P41.1), without what `skip` leaves out. The
/// library is held for the picking only.
pub fn nam_board_for(tone: &RigTone, song: &SongHint, skip: &Skip) -> Swapped {
    let (board, keys) = ungated(tone);
    let bass = rs_gear::is_bass_tone(tone);
    super::with(|l| swap(board, &keys, bass, l, song, &loaded, skip))
}

#[cfg(any(test, feature = "shots"))]
/// `nam_board` with the captures `usable` lets through (tests: files never registered).
pub fn nam_board_with(tone: &RigTone, lib: &Library, usable: &dyn Fn(&Item) -> bool) -> Board {
    nam_board_song(tone, &SongHint::default(), lib, usable)
}

#[cfg(any(test, feature = "shots"))]
/// `nam_board_for` with the captures `usable` lets through. Its level and gate are still to be set from the board as it
/// plays (`captures::song_board_in`): the gate our modelled board got for its own hiss isn't on it.
pub fn nam_board_song(
    tone: &RigTone,
    song: &SongHint,
    lib: &Library,
    usable: &dyn Fn(&Item) -> bool,
) -> Board {
    let (board, keys) = ungated(tone);
    let bass = rs_gear::is_bass_tone(tone);
    swap(board, &keys, bass, lib, song, usable, &Skip::default()).board
}

/// Our modelled board without the gate it got for its own hiss, and its blocks' gear.
fn ungated(tone: &RigTone) -> (Board, Vec<Option<String>>) {
    let (mut board, mut keys) = rs_gear::board_keyed(tone);
    while let Some(i) = (0..keys.len()).find(|&i| keys[i].is_none() && board.blocks[i].def().id == "gate") {
        board.blocks.remove(i);
        keys.remove(i);
    }
    (board, keys)
}

/// One of our boards (a tone kept as our models, the gear index's) as a NAM board, by model alone. Nothing is read or
/// rendered: the level moves by what its amp's capture was measured louder or quieter than our amp (P56.2).
pub fn nam_of(board: Board, bass: bool, lib: &Library) -> Board {
    let keys = vec![None; board.blocks.len()];
    let there = |i: &Item| nam::is_registered(i.id);
    let ours = board
        .blocks
        .iter()
        .find(|b| b.on && b.def().kind == Kind::Amp)
        .copied();
    let (none, all) = (SongHint::default(), Skip::default());
    let mut b = swap(board, &keys, bass, lib, &none, &there, &all).board;
    let amp = b.blocks.iter().find(|b| b.on && b.def().id == "amp_nam");
    if let (Some(ours), Some(amp)) = (ours, amp)
        && let Some(was) = loudness::block_lufs(&ours)
        && let Some(now) = lib.get(amp.asset).and_then(|i| i.lufs)
    {
        b.level_db = (b.level_db + (was - now).clamp(-12.0, 12.0)).clamp(-24.0, 12.0);
    }
    b
}

/// A board with captures swapped in.
pub struct Swapped {
    pub board: Board,
    /// The amp and pedal captures that play: the block's place on the board as it was, the capture (`quiet`).
    pub picks: Vec<(usize, u32)>,
}

/// Our blocks swapped for captures. (P38.2, D153) The unit of ours a capture replaces stays on the board, off,
/// right after it: the song's own model and knobs are there to go back to, and a
/// capture whose file goes missing falls back to it (`captures::heal`). A capture with its cab in it turns our cab
/// off (kept, to go back to). A full board (`MAX_BLOCKS`) keeps the capture alone.
fn swap(
    mut board: Board,
    keys: &[Option<String>],
    bass: bool,
    lib: &Library,
    song: &SongHint,
    usable: &dyn Fn(&Item) -> bool,
    skip: &Skip,
) -> Swapped {
    let mut picks = Vec::new();
    let mut captures = 0;
    let mut cab_inside = false;
    let mut out: Vec<(Block, bool)> = Vec::with_capacity(board.blocks.len() * 2);
    for (at, (b, key)) in board.blocks.iter().zip(keys.iter()).enumerate() {
        let k = kind_for(b);
        let costly = matches!(k, Some(CKind::Nam | CKind::Pedal));
        let item = (!costly || captures < MAX_CAPTURES)
            .then(|| {
                let usable = |i: &Item| !skip.has(at, i.id) && usable(i);
                pick_for(lib, b, key.as_deref(), bass, song, &usable)
            })
            .flatten();
        match item {
            Some(it) => {
                let mut nb = Block::of(it.kind.model()).expect("file model");
                nb.set_asset(it.id);
                // (two captures of one unit at the same gain: the Gain knob would play the other one)
                if nam::ladder_pick(it.id, nb.get("gain").unwrap_or(-1.0)) != it.id {
                    nb.set("gain", -1.0);
                }
                nb.on = b.on;
                // (P41.1: the song's EQ on the capture's post-EQ, not the capture's defaults)
                if it.kind == CKind::Nam && b.def().kind == Kind::Amp {
                    let [lo, mi, hi] = song_eq(b);
                    nb.set("bass", lo).set("mid", mi).set("treble", hi);
                }
                if costly {
                    captures += 1;
                    if b.on {
                        picks.push((at, it.id));
                    }
                }
                // (the library's word, else the file's own "has a cab" metadata, P38.2)
                let cab_in = it
                    .cab
                    .or_else(|| nam::capture_info(it.id).and_then(|i| i.includes_cab));
                if it.kind == CKind::Nam && cab_in == Some(true) && b.on {
                    cab_inside = true;
                }
                out.push((nb, false));
                let mut ours = *b;
                ours.on = false;
                out.push((ours, true));
            }
            None => out.push((*b, false)),
        }
    }
    // (over the board's size: the kept units of ours go, the drives' first, then the cabs', then the amps')
    // (P56.2: and a place kept for the gate the captures may need)
    let gated = out.iter().any(|(b, _)| b.def().id == "gate");
    let room = MAX_BLOCKS - usize::from(!gated);
    for kind in [Kind::Drive, Kind::Fuzz, Kind::Cab, Kind::Amp] {
        while out.len() > room {
            match out.iter().rposition(|(b, kept)| *kept && b.def().kind == kind) {
                Some(i) => {
                    out.remove(i);
                }
                None => break,
            }
        }
    }
    let mut blocks: Vec<Block> = out.into_iter().map(|(b, _)| b).collect();
    if cab_inside {
        // (the capture has its cab: no second one; ours stays, off, to go back to)
        for b in blocks.iter_mut() {
            if b.def().kind == Kind::Cab {
                b.on = false;
            }
        }
    }
    blocks.truncate(MAX_BLOCKS);
    board.blocks = blocks;
    Swapped { board, picks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::rig::Gear;

    fn item(id: u32, kind: CKind, skin: &str, rs: &[&str], gain: f32, cab: Option<bool>) -> Item {
        let mut i = super::super::blank(kind);
        i.id = id;
        i.skin = Some(skin.into());
        i.rs = rs.iter().map(|s| s.to_string()).collect();
        i.gain = Some(gain);
        i.cab = cab;
        i
    }

    fn lib(items: Vec<Item>) -> Library {
        Library {
            items,
            ..Default::default()
        }
    }

    fn tone(gear: Vec<(&str, &str, &[(&str, f32)])>) -> RigTone {
        RigTone {
            key: "t".into(),
            name: "t".into(),
            descriptors: vec![],
            volume_db: -20.0,
            gear: gear
                .into_iter()
                .map(|(slot, key, knobs)| Gear {
                    slot: slot.into(),
                    key: key.into(),
                    knobs: knobs.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
                })
                .collect(),
            played: None,
        }
    }

    #[test]
    fn the_unit_first_then_the_model_at_the_nearest_gain() {
        let l = lib(vec![
            item(1, CKind::Nam, "amp_lead", &[], 3.0, Some(false)),
            item(2, CKind::Nam, "amp_lead", &[], 8.0, Some(false)),
            item(
                3,
                CKind::Nam,
                "amp_lead",
                &["Amp_MarshallJCM800"],
                6.0,
                Some(false),
            ),
            item(4, CKind::Ir, "cab_4x12", &["GB412CMKII"], 5.0, None),
            item(5, CKind::Ir, "cab_4x12", &[], 5.0, None),
        ]);
        // a JCM800 at gain 8 into a GB 4x12: the JCM800 capture (though another is nearer in gain), the GB IR
        let t = tone(vec![
            ("Amp", "Amp_MarshallJCM800", &[("Gain", 80.0)]),
            ("Cabinet", "Cab_GB412CMKII_57_Cap", &[]),
        ]);
        let b = nam_board_with(&t, &l, &|_| true);
        let ids: Vec<(&str, u32)> = b.blocks.iter().map(|x| (x.def().id, x.asset)).collect();
        assert!(ids.contains(&("amp_nam", 3)), "{ids:?}");
        assert!(ids.contains(&("cab_ir", 4)), "{ids:?}");
        // an amp of the same model the library has no unit for: the nearest gain
        let t = tone(vec![("Amp", "Amp_AT120", &[("Gain", 75.0)])]);
        let b = nam_board_with(&t, &l, &|_| true);
        assert!(
            b.blocks.iter().any(|x| x.def().id == "amp_nam" && x.asset == 2),
            "{:?}",
            b.to_json()
        );
    }

    #[test]
    fn a_capture_with_its_cab_takes_the_cabs_place_and_nothing_found_stays_ours() {
        let l = lib(vec![item(
            1,
            CKind::Nam,
            "amp_lead",
            &["Amp_MarshallJCM800"],
            8.0,
            Some(true),
        )]);
        let t = tone(vec![
            ("Amp", "Amp_MarshallJCM800", &[("Gain", 80.0)]),
            ("Cabinet", "Cab_GB412CMKII_57_Cap", &[]),
        ]);
        let b = nam_board_with(&t, &l, &|_| true);
        assert!(b.blocks.iter().any(|x| x.def().id == "amp_nam"));
        assert!(
            !b.blocks.iter().any(|x| x.on && x.def().kind == Kind::Cab),
            "{:?}",
            b.to_json()
        );
        // an empty library: the board as before
        let b0 = nam_board(&t, &lib(vec![]));
        assert_eq!(
            b0.blocks.iter().map(|x| x.def().id).collect::<Vec<_>>(),
            rs_gear::board_for(&t)
                .blocks
                .iter()
                // (its gate is put on as it's finished)
                .filter(|x| x.def().id != "gate")
                .map(|x| x.def().id)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_unit_of_ours_stays_off_beside_its_capture_and_a_missing_file_is_never_picked() {
        let l = lib(vec![
            item(
                1,
                CKind::Nam,
                "amp_lead",
                &["Amp_MarshallJCM800"],
                8.0,
                Some(false),
            ),
            item(2, CKind::Ir, "cab_4x12", &["GB412CMKII"], 5.0, None),
        ]);
        let t = tone(vec![
            ("Amp", "Amp_MarshallJCM800", &[("Gain", 80.0)]),
            ("Cabinet", "Cab_GB412CMKII_57_Cap", &[]),
        ]);
        let ours = rs_gear::board_for(&t);
        let b = nam_board_with(&t, &l, &|_| true);
        let ids: Vec<(&str, bool)> = b.blocks.iter().map(|x| (x.def().id, x.on)).collect();
        // capture on, our amp off right after it; the IR on, our cab off after it
        let amp = ours.blocks.iter().find(|x| x.def().kind == Kind::Amp).unwrap();
        let i = b.blocks.iter().position(|x| x.def().id == "amp_nam").unwrap();
        assert!(b.blocks[i].on);
        assert_eq!(b.blocks[i + 1].model, amp.model, "{ids:?}");
        assert!(!b.blocks[i + 1].on);
        assert_eq!(b.blocks[i + 1].v, amp.v, "the song's knobs kept");
        let j = b.blocks.iter().position(|x| x.def().id == "cab_ir").unwrap();
        assert!(b.blocks[j].on && !b.blocks[j + 1].on && b.blocks[j + 1].def().kind == Kind::Cab);
        // a capture whose file didn't load: ours, as if the library didn't have it
        let b = nam_board_with(&t, &l, &|i| i.id != 1);
        assert!(
            !b.blocks.iter().any(|x| x.def().id == "amp_nam"),
            "{:?}",
            b.to_json()
        );
        assert!(b.blocks.iter().any(|x| x.on && x.model == amp.model));
    }

    #[test]
    fn a_full_board_keeps_the_captures_and_drops_kept_units_first() {
        let l = lib(vec![item(
            1,
            CKind::Nam,
            "amp_lead",
            &["Amp_MarshallJCM800"],
            8.0,
            Some(false),
        )]);
        let mut gear: Vec<(&str, &str, &[(&str, f32)])> =
            vec![("Amp", "Amp_MarshallJCM800", &[("Gain", 80.0)])];
        // (an amp, 10 EQs and the cab every electric tone gets: a full board)
        for _ in 0..10 {
            gear.push(("Pedal", "Pedal_EQ5", &[]));
        }
        let t = tone(gear);
        let b = nam_board_with(&t, &l, &|_| true);
        assert!(b.blocks.len() <= MAX_BLOCKS);
        assert!(b.blocks.iter().any(|x| x.on && x.def().id == "amp_nam"));
        assert_eq!(b.blocks.iter().filter(|x| x.def().id == "eq5").count(), 10);
    }

    fn named(id: u32, skin: &str, gear: &str, gain: f32) -> Item {
        let mut i = item(id, CKind::Nam, skin, &[], gain, Some(false));
        i.gear = Some(gear.into());
        i.name = format!("{gear} \u{b7} a setting");
        i
    }

    /// P41.1 (D164): a Dual Rec song gets the Recto capture, not the Diezel nearer in gain; the Strokes get the Hot Rod
    /// DeVille over RS's Laney.
    #[test]
    fn captures_are_matched_by_the_real_gear() {
        let l = lib(vec![
            named(1, "amp_modern", "Diezel VH4", 8.0),
            named(2, "amp_modern", "Mesa Boogie Single Rectifier 50", 6.0),
            named(3, "amp_lead", "Laney Ironheart IRT120", 3.0),
            named(4, "amp_clean", "Fender Hot Rod DeVille", 3.0),
        ]);
        let t = tone(vec![
            ("Amp", "Amp_CA100", &[("Gain", 85.0)]),
            ("Cabinet", "Cab_CA412C_57_Cone", &[]),
        ]);
        let b = nam_board_song(&t, &SongHint::default(), &l, &|_| true);
        assert!(
            b.blocks.iter().any(|x| x.def().id == "amp_nam" && x.asset == 2),
            "{:?}",
            b.to_json()
        );
        // Last Nite: RS's Laney, the record's Hot Rod DeVille
        let t = tone(vec![
            ("Amp", "Amp_GB100", &[("Gain", 30.0)]),
            ("Cabinet", "Cab_TW112C_57_Edge", &[]),
        ]);
        let b = nam_board_song(&t, &SongHint::new("The Strokes", "Last Nite"), &l, &|_| true);
        assert!(
            b.blocks.iter().any(|x| x.def().id == "amp_nam" && x.asset == 4),
            "{:?}",
            b.to_json()
        );
        // another band on the same Laney: the Laney capture, by its gear words
        let b = nam_board_song(&t, &SongHint::new("Someone", "Else"), &l, &|_| true);
        assert!(
            b.blocks.iter().any(|x| x.def().id == "amp_nam" && x.asset == 3),
            "{:?}",
            b.to_json()
        );
    }

    /// P41.1 (D164): the capture's post-EQ gets the song's tone stack (it was left at 0 dB).
    #[test]
    fn a_capture_carries_the_songs_eq() {
        let l = lib(vec![item(
            1,
            CKind::Nam,
            "amp_lead",
            &["Amp_MarshallJCM800"],
            8.0,
            Some(false),
        )]);
        let t = tone(vec![(
            "Amp",
            "Amp_MarshallJCM800",
            &[("Gain", 80.0), ("Bass", 20.0), ("Mid", 90.0), ("Treble", 50.0)],
        )]);
        let b = nam_board_with(&t, &l, &|_| true);
        let c = b.blocks.iter().find(|x| x.def().id == "amp_nam").unwrap();
        assert_eq!(c.get("bass"), Some(-3.5));
        assert_eq!(c.get("mid"), Some(5.0));
        assert_eq!(c.get("treble"), Some(0.0));
        let tw = Block::of("amp_tweed").unwrap().with("tone", 10.0);
        assert_eq!(song_eq(&tw), [0.0, 0.0, 6.0]);
    }

    // -- P56.2: song tones finished on captures, the gain window (synthetic captures: half-wave rectifiers) ------

    use super::super::levels;
    use qrs_audio::board::{effective_asset, level, render};

    /// A one-weight capture `up_db` louder than the guitar, its file saying how loud it is or not.
    fn synthetic(up_db: f32, loudness: Option<f32>) -> String {
        let md = loudness.map_or(String::new(), |l| format!(r#""metadata": {{"loudness": {l}}},"#));
        format!(
            r#"{{"version": "0.5.4", "architecture": "WaveNet", "sample_rate": 48000, {md}
            "config": {{"layers": [{{"input_size": 1, "condition_size": 1, "channels": 1, "head_size": 1,
                "kernel_size": 1, "dilations": [1], "activation": "ReLU", "gated": false, "head_bias": false}}],
                "head": null, "head_scale": 1.0}},
            "weights": [1.0, 2.0, 0.0, 0.0, 1.0, 0.0, 1.0, {}]}}"#,
            10f32.powf(up_db / 20.0)
        )
    }

    fn jcm(gain: f32) -> RigTone {
        tone(vec![
            ("Amp", "Amp_MarshallJCM800", &[("Gain", gain)]),
            ("Cabinet", "Cab_GB412CMKII_57_Cap", &[]),
        ])
    }

    /// Louder and quieter captures, saying how loud they are or not, with their cab or without: all at the loudness
    /// a song tone has.
    #[test]
    fn a_song_tone_on_any_capture_comes_out_at_one_loudness() {
        let mut id = 930_000;
        for up in [-20.0, 0.0, 20.0] {
            for says in [None, Some(-40.0), Some(-5.0)] {
                for cab in [Some(true), Some(false), None] {
                    id += 1;
                    nam::register_nam(id, &synthetic(up, says)).unwrap();
                    let mut it = item(id, CKind::Nam, "amp_lead", &["Amp_MarshallJCM800"], 8.0, cab);
                    it.skin = None;
                    // (as the app does before it plays: a file may state any loudness)
                    nam::set_trim(id, crate::namcheck::measure_trim(&it, 0.0).unwrap().0);
                    let t = jcm(80.0);
                    let mut b = nam_board_song(&t, &SongHint::default(), &lib(vec![it]), &loaded);
                    assert!(
                        b.blocks.iter().any(|x| x.on && x.asset == id),
                        "{:?}",
                        b.to_json()
                    );
                    let cabs = b
                        .blocks
                        .iter()
                        .filter(|x| x.on && x.def().kind == Kind::Cab)
                        .count();
                    assert_eq!(cabs, usize::from(cab != Some(true)));
                    let r = levels::finish(&mut b, &qrs_audio::board::played::Di::of(&t));
                    let l = level::lufs(&render(&b, 48000, level::reference(false)));
                    let want = level::TARGET_LUFS;
                    // (0.75: through the limiter, which takes more of a real string's sharper peaks, round 3)
                    assert!(
                        (l - want).abs() < 0.75,
                        "{up} dB, says {says:?}, cab {cab:?}: {l} ({r:?})"
                    );
                }
            }
        }
    }

    #[test]
    fn a_capture_too_far_from_the_songs_gain_leaves_our_model() {
        let unit = ["Amp_MarshallJCM800"];
        let at = |g: f32| lib(vec![item(1, CKind::Nam, "amp_lead", &unit, g, Some(false))]);
        let asks = gain_asked(
            rs_gear::board_for(&jcm(80.0))
                .blocks
                .iter()
                .find(|b| b.def().kind == Kind::Amp)
                .unwrap(),
        );
        let has = |l: &Library, t: &RigTone, s: &SongHint| {
            nam_board_song(t, s, l, &|_| true)
                .blocks
                .iter()
                .any(|b| b.def().id == "amp_nam")
        };
        let none = SongHint::default();
        assert!(has(&at(asks - 2.5), &jcm(80.0), &none));
        assert!(!has(&at(asks - 2.6), &jcm(80.0), &none));
        // one set up for the song may be a little further
        let song = SongHint::new("x", "Reptilia");
        let mut l = at(asks - 3.4);
        assert!(!has(&l, &jcm(80.0), &song));
        l.items[0].songs = vec!["reptilia".into()];
        assert!(has(&l, &jcm(80.0), &song));
        // nothing near in the unit: the next class's nearest
        let mut l = at(1.0);
        l.items
            .push(item(2, CKind::Nam, "amp_lead", &[], 8.0, Some(false)));
        let b = nam_board_song(&jcm(80.0), &none, &l, &|_| true);
        assert!(b.blocks.iter().any(|b| b.asset == 2), "{:?}", b.to_json());
        // a clean amp never gets a driven one, even set up for the song; a driven one never a clean one
        let clean = Block::of("amp_clean").unwrap().with("gain", 3.0);
        assert!(gain_fits(
            &clean,
            &item(1, CKind::Nam, "amp_clean", &[], 5.0, None),
            true
        ));
        assert!(!gain_fits(
            &clean,
            &item(1, CKind::Nam, "amp_clean", &[], 5.5, None),
            true
        ));
        let hot = Block::of("amp_lead").unwrap().with("gain", 6.0);
        assert!(!gain_fits(
            &hot,
            &item(1, CKind::Nam, "amp_lead", &[], 2.9, None),
            true
        ));
        // (a block that's off asks the same as on)
        let off = Block { on: false, ..hot };
        assert!(gain_fits(
            &off,
            &item(1, CKind::Nam, "amp_lead", &[], 8.0, None),
            false
        ));
        // the library says clean, the capture doesn't
        let mut it = item(1, CKind::Nam, "amp_clean", &[], 3.0, None);
        assert!(gain_fits(&clean, &it, false));
        it.drive = Some(6.0);
        assert!(!gain_fits(&clean, &it, false));
        // an IR has no gain to be far from
        let cab = Block::of("cab_4x12").unwrap();
        assert!(gain_fits(
            &cab,
            &item(1, CKind::Ir, "cab_4x12", &[], 0.0, None),
            false
        ));
    }

    #[test]
    fn a_capture_with_no_gain_waits_to_be_measured() {
        let mut it = item(
            1,
            CKind::Nam,
            "amp_lead",
            &["Amp_MarshallJCM800"],
            0.0,
            Some(false),
        );
        it.gain = None;
        let picked = |it: &Item| {
            nam_board_song(&jcm(80.0), &SongHint::default(), &lib(vec![it.clone()]), &|_| {
                true
            })
            .blocks
            .iter()
            .any(|b| b.def().id == "amp_nam")
        };
        assert!(!picked(&it));
        it.drive = Some(8.0);
        assert!(picked(&it));
        it.drive = Some(1.0);
        assert!(!picked(&it));
    }

    #[test]
    fn of_two_captures_at_one_gain_the_picked_one_plays() {
        for id in [911_001, 911_002] {
            nam::register_nam(id, &synthetic(0.0, None)).unwrap();
            nam::set_ladder(id, 911_000, 8.0);
        }
        // (the other one has the lower id, which the Gain knob's ladder would take)
        let l = lib(vec![item(
            911_002,
            CKind::Nam,
            "amp_lead",
            &["Amp_MarshallJCM800"],
            8.0,
            Some(false),
        )]);
        let b = nam_board_song(&jcm(80.0), &SongHint::default(), &l, &loaded);
        let c = b.blocks.iter().find(|b| b.def().id == "amp_nam").unwrap();
        assert_eq!(effective_asset(c), 911_002);
    }

    /// Listed, its metadata known from before, its file broken since: never on a board, where it would play the
    /// guitar dry.
    #[test]
    fn a_capture_that_will_not_build_is_never_picked() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.nam");
        std::fs::write(&p, synthetic(0.0, None)).unwrap();
        let info = nam::register_nam_file(912_001, &p, None).unwrap();
        std::fs::write(&p, "{\"broken\": ").unwrap();
        nam::register_nam_file(912_002, &p, Some(info)).unwrap();
        assert!(nam::is_registered(912_002));
        let unit = ["Amp_MarshallJCM800"];
        let bad = item(912_002, CKind::Nam, "amp_lead", &unit, 8.0, Some(false));
        let b = nam_board_song(&jcm(80.0), &SongHint::default(), &lib(vec![bad.clone()]), &loaded);
        assert!(
            !b.blocks.iter().any(|b| b.def().id == "amp_nam"),
            "{:?}",
            b.to_json()
        );
        // the next nearest that does build
        nam::register_nam(912_003, &synthetic(0.0, None)).unwrap();
        let good = item(912_003, CKind::Nam, "amp_lead", &unit, 7.0, Some(false));
        let b = nam_board_song(&jcm(80.0), &SongHint::default(), &lib(vec![bad, good]), &loaded);
        assert!(b.blocks.iter().any(|b| b.asset == 912_003), "{:?}", b.to_json());
    }

    /// The room's Songs list: the level moved by the captures' measured loudness, nothing rendered.
    #[test]
    fn a_listed_tone_takes_its_level_from_the_captures_loudness() {
        nam::register_nam(913_001, &synthetic(0.0, None)).unwrap();
        let mut it = item(913_001, CKind::Nam, "amp_lead", &[], 5.0, Some(false));
        it.lufs = Some(-28.1);
        let mut board = Board::new(vec![
            Block::of("amp_lead").unwrap().with("gain", 5.0),
            Block::of("cab_4x12").unwrap(),
        ]);
        board.level_db = 1.0;
        let b = nam_of(board, false, &lib(vec![it]));
        assert!(b.blocks.iter().any(|b| b.asset == 913_001));
        // (our 800 at 5 plays at -22.1: the capture is 6 dB quieter)
        assert!((b.level_db - 7.0).abs() < 0.01, "{}", b.level_db);
    }
}
