//! The whole rig in six knobs and six keys (P63): Gain, Bass, Middle, Treble, Space and Level, each naming the real
//! knob it turns, and "Make it" Dirtier / Cleaner, Brighter / Warmer, More space / Drier. Everything here is a board in,
//! a board out: the page makes one edit of it, so one press is one Undo.

use qrs_audio::board::{Block, Board, Kind, nam};

use super::plain::short_capture_name;
use crate::pedalfaces::silver::knob_text;

/// What an easy knob turns.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// These knobs (block, knob), together; the furthest up is what it shows.
    Knobs(Vec<(u32, usize)>),
    /// The rig's level.
    Level,
    /// Space on a rig with none: turned up, it puts a Room at the end.
    AddRoom,
    /// Nothing in this rig has it: the knob is dim and `says` why.
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Easy {
    pub label: &'static str,
    pub target: Target,
    /// The real knob turns the other way (an amp's Cut: up is darker).
    pub reversed: bool,
    /// Under the knob: "Gemini Twin: Volume", or why it turns nothing.
    pub says: String,
}

pub(super) fn name(x: &Block) -> String {
    match crate::player::board::Rack::file_name(x) {
        Some(n) if x.def().file && x.asset != 0 => short_capture_name(&n),
        _ => x.def().name.to_string(),
    }
}

/// A capture that steps through the captures of one amp at several gains.
fn has_ladder(x: &Block) -> bool {
    x.def().file && nam::ladder(x.asset).len() > 1
}

/// The Gain of an amp or a drive: its first gain-like knob (a capture's ladder, else the drive into it).
fn gain_knob(x: &Block) -> Option<usize> {
    let d = x.def();
    if d.file {
        return d.knob_index(if has_ladder(x) { "gain" } else { "input" });
    }
    ["gain", "volume", "drive", "dist", "fuzz", "sustain"]
        .iter()
        .find_map(|k| d.knob_index(k))
}

fn on(b: &Board, kinds: &[Kind]) -> Vec<Block> {
    b.blocks
        .iter()
        .filter(|x| x.on && kinds.contains(&x.def().kind))
        .copied()
        .collect()
}

fn block(b: &Board, uid: u32) -> Option<Block> {
    b.index_of(uid).map(|i| b.blocks[i])
}

/// A knob's place on its dial, 0 to 1.
fn u_of(b: &Board, uid: u32, k: usize) -> f32 {
    block(b, uid).map_or(0.0, |x| x.def().knobs[k].to_u(x.v[k]))
}

/// The knobs that make space: the mix of every echo and reverb that's on, and an amp's own reverb. `true`: only those
/// that can be heard (above nothing). Tremolo is not space.
fn space_knobs(b: &Board, sounding: bool) -> Vec<(u32, usize)> {
    on(b, &[Kind::Delay, Kind::Reverb, Kind::Amp])
        .iter()
        .filter_map(|x| {
            let key = if x.def().kind == Kind::Amp {
                "reverb"
            } else {
                "mix"
            };
            x.def().knob_index(key).map(|k| (x.uid, k))
        })
        .filter(|&(uid, k)| !sounding || u_of(b, uid, k) > 0.005)
        .collect()
}

/// The six easy knobs of a rig.
pub fn easy(b: &Board) -> Vec<Easy> {
    let amp = on(b, &[Kind::Amp]).first().copied();
    let knob = |label: &'static str, x: &Block, k: usize, reversed: bool| Easy {
        label,
        target: Target::Knobs(vec![(x.uid, k)]),
        reversed,
        says: format!(
            "{}: {}",
            name(x),
            match (x.def().file, x.def().knobs[k].key) {
                (true, "input") if label == "Gain" => "Drive into it",
                (true, "gain") => "Its captures",
                _ => x.def().knobs[k].label,
            }
        ),
    };
    let none = |label: &'static str, says: String| Easy {
        label,
        target: Target::None,
        reversed: false,
        says,
    };
    let gain = amp
        .into_iter()
        .chain(on(b, &[Kind::Drive, Kind::Fuzz]))
        .find_map(|x| gain_knob(&x).map(|k| knob("Gain", &x, k, false)))
        .unwrap_or_else(|| none("Gain", "no amp or drive on".into()));
    // (the amp's own tone knob first, then an EQ pedal's)
    let tone = |label: &'static str, keys: &[&str], stand_in: &[(&str, bool)]| -> Easy {
        let own = |x: &Block| keys.iter().find_map(|k| x.def().knob_index(k));
        if let Some(a) = amp {
            if let Some(k) = own(&a) {
                return knob(label, &a, k, false);
            }
            if let Some((k, rev)) = stand_in
                .iter()
                .find_map(|&(k, rev)| a.def().knob_index(k).map(|k| (k, rev)))
            {
                return knob(label, &a, k, rev);
            }
        }
        if let Some(e) = on(b, &[Kind::Eq])
            .iter()
            .find_map(|x| own(x).map(|k| knob(label, x, k, false)))
        {
            return e;
        }
        none(
            label,
            match amp {
                Some(a) if a.def().knob_index("tone").is_some() => "this amp has one Tone knob".into(),
                Some(_) => format!("no {label} on this amp"),
                None => "no amp on".into(),
            },
        )
    };
    let space = {
        let heard = space_knobs(b, true);
        let v = if heard.is_empty() {
            space_knobs(b, false)
        } else {
            heard
        };
        let says = match v.as_slice() {
            [] => "turn it up for a Room".into(),
            [(uid, k)] => block(b, *uid).map_or(String::new(), |x| {
                format!("{}: {}", name(&x), x.def().knobs[*k].label)
            }),
            _ => v
                .iter()
                .filter_map(|(uid, _)| block(b, *uid))
                .map(|x| name(&x))
                .collect::<Vec<_>>()
                .join(" + "),
        };
        Easy {
            label: "Space",
            target: if v.is_empty() {
                Target::AddRoom
            } else {
                Target::Knobs(v)
            },
            reversed: false,
            says,
        }
    };
    vec![
        gain,
        tone("Bass", &["bass"], &[]),
        tone("Middle", &["mid", "middle"], &[]),
        tone("Treble", &["treble"], &[("tone", false), ("cut", true)]),
        space,
        Easy {
            label: "Level",
            target: Target::Level,
            reversed: false,
            says: "whole rig".into(),
        },
    ]
}

const LEVEL: (f32, f32) = (-24.0, 12.0);

/// An easy knob's turn, 0 to 1 (nothing to turn: None).
pub fn turn(b: &Board, q: &Easy) -> Option<f32> {
    let u = match &q.target {
        Target::Knobs(v) => v.iter().map(|&(uid, k)| u_of(b, uid, k)).reduce(f32::max)?,
        Target::Level => (b.level_db - LEVEL.0) / (LEVEL.1 - LEVEL.0),
        Target::AddRoom => 0.0,
        Target::None => return None,
    };
    Some(if q.reversed { 1.0 - u } else { u })
}

/// What an easy knob reads: the real knob's own number (of several, the furthest up).
pub fn reading(b: &Board, q: &Easy) -> String {
    match &q.target {
        Target::Knobs(v) => v
            .iter()
            .max_by(|a, c| u_of(b, a.0, a.1).total_cmp(&u_of(b, c.0, c.1)))
            .and_then(|&(uid, k)| block(b, uid).map(|x| (x, k)))
            .map_or(String::new(), |(x, k)| {
                // (a capture's ladder: "2 of 4")
                let t = knob_text(&x, k);
                match t.split_once(" \u{b7} ") {
                    Some((_, step)) if x.def().file => step.to_string(),
                    _ => t,
                }
            }),
        Target::Level if b.level_db.abs() < 0.05 => "0 dB".into(),
        Target::Level => format!("{:+.1} dB", b.level_db),
        Target::AddRoom => "0%".into(),
        Target::None => "\u{2013}".into(),
    }
}

/// The rig with an easy knob at `u`. `start` is the rig as the drag began: several knobs keep the shares they had
/// there, so turning Space right down and up again gives back the same mix.
pub fn turned(start: &Board, q: &Easy, u: f32) -> Board {
    let mut b = start.clone();
    let u = if q.reversed { 1.0 - u } else { u }.clamp(0.0, 1.0);
    match &q.target {
        Target::Knobs(v) => {
            let top = v
                .iter()
                .map(|&(uid, k)| u_of(start, uid, k))
                .fold(0.0f32, f32::max);
            for &(uid, k) in v {
                let share = if top > 0.005 {
                    u_of(start, uid, k) / top
                } else {
                    1.0
                };
                if let Some(i) = b.index_of(uid) {
                    b.blocks[i].v[k] = b.blocks[i].def().knobs[k].from_u(u * share);
                }
            }
        }
        Target::Level => b.level_db = ((LEVEL.0 + u * (LEVEL.1 - LEVEL.0)) * 2.0).round() / 2.0,
        Target::AddRoom if u > 0.0 => add_room(&mut b, u * 100.0),
        Target::AddRoom | Target::None => {}
    }
    b
}

fn full(b: &Board) -> bool {
    b.blocks.len() >= qrs_audio::board::MAX_BLOCKS
}

fn add_room(b: &mut Board, mix: f32) {
    if let Some(x) = Block::of("room").filter(|_| !full(b)) {
        b.blocks.push(x.with("mix", mix));
    }
}

// -- Make it ... ---------------------------------------------------------------------------------------------------------

/// What a player wants of a rig, in their words: three things to hear, each both ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Make {
    Dirtier,
    Cleaner,
    Brighter,
    Warmer,
    MoreSpace,
    Drier,
}

impl Make {
    pub const ALL: [Make; 6] = [
        Make::Dirtier,
        Make::Cleaner,
        Make::Brighter,
        Make::Warmer,
        Make::MoreSpace,
        Make::Drier,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Make::Dirtier => "Dirtier",
            Make::Cleaner => "Cleaner",
            Make::Brighter => "Brighter",
            Make::Warmer => "Warmer",
            Make::MoreSpace => "More space",
            Make::Drier => "Drier",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Make::Dirtier => "More gain; on an amp that stays clean, an overdrive in front",
            Make::Cleaner => "Drive pedals down first, then the amp's gain",
            Make::Brighter => "More treble",
            Make::Warmer => "Less treble",
            Make::MoreSpace => "More echo and reverb",
            Make::Drier => "Less echo and reverb",
        }
    }
}

/// A press: a step you can clearly hear and no more. (An ear has the last word on these two.)
const STEP: f32 = 0.2;
const SPACE_STEP: f32 = 0.1;

/// Amps that stay clean however far they're turned up at a player's level: dirt comes from a pedal in front.
const STAYS_CLEAN: [&str; 2] = ["amp_clean", "amp_bass_ss"];

/// The rig a press makes, and what moved, in words ("Perspex 100 Gain 6.0 → 8.0"). `board` None: it's as far that way
/// as it goes, and `said` says so.
pub struct Made {
    pub board: Option<Board>,
    pub said: String,
}

pub fn make(b: &Board, m: Make) -> Made {
    let mut to = b.clone();
    let said = match m {
        Make::Dirtier => dirtier(&mut to),
        Make::Cleaner => cleaner(&mut to),
        Make::Brighter => tone_step(&mut to, STEP),
        Make::Warmer => tone_step(&mut to, -STEP),
        Make::MoreSpace => more_space(&mut to),
        Make::Drier => drier(&mut to),
    };
    if said.is_empty() {
        let why = match m {
            Make::Dirtier => "as dirty as this rig goes",
            Make::Cleaner => "as clean as this rig goes",
            Make::Brighter => "as bright as this rig goes",
            Make::Warmer => "as warm as this rig goes",
            Make::MoreSpace => "as much space as this rig has",
            Make::Drier => "no echo or reverb on",
        };
        return Made {
            board: None,
            said: format!("{}: {why}", m.label()),
        };
    }
    Made {
        board: Some(to),
        said: format!("{}: {}", m.label(), said.join(", ")),
    }
}

/// One knob a step along its dial (a capture's ladder: the next capture). What moved, in words; None at its end.
fn step(b: &mut Board, uid: u32, k: usize, du: f32) -> Option<String> {
    let i = b.index_of(uid)?;
    let x = b.blocks[i];
    let kd = x.def().knobs[k];
    let from = x.v[k];
    let to = if kd.key == "gain" && has_ladder(&x) {
        let steps = nam::ladder(x.asset);
        let at = steps.iter().map(|s| s.1);
        if du > 0.0 {
            at.filter(|&v| v > from + 1e-3).reduce(f32::min)?
        } else {
            at.filter(|&v| v < from - 1e-3).reduce(f32::max)?
        }
    } else {
        kd.from_u(kd.to_u(from) + du)
    };
    if (kd.to_u(to) - kd.to_u(from)).abs() < 0.005 {
        return None;
    }
    b.blocks[i].v[k] = to;
    Some(format!(
        "{} {} {} \u{2192} {}",
        name(&x),
        kd.label,
        knob_text(&x, k),
        knob_text(&b.blocks[i], k)
    ))
}

fn dirtier(b: &mut Board) -> Vec<String> {
    let amp = on(b, &[Kind::Amp]).first().copied();
    let drives = on(b, &[Kind::Drive, Kind::Fuzz]);
    let clean_amp = amp.is_some_and(|a| STAYS_CLEAN.contains(&a.def().id));
    let amp_up = |b: &mut Board| amp.and_then(|a| step(b, a.uid, gain_knob(&a)?, STEP));
    let drive_up = |b: &mut Board| {
        drives
            .iter()
            .rev()
            .find_map(|x| step(b, x.uid, gain_knob(x)?, STEP))
    };
    // (a pedal is what dirties an amp that stays clean, so there it goes first)
    let up = if clean_amp && !drives.is_empty() {
        drive_up(b).or_else(|| amp_up(b))
    } else if clean_amp {
        None
    } else {
        amp_up(b).or_else(|| drive_up(b))
    };
    if let Some(s) = up {
        return vec![s];
    }
    if !drives.is_empty() {
        return Vec::new();
    }
    // no drive on: switch on the one that's there, else put a Mean Green in front of the amp
    let is_drive = |x: &Block| matches!(x.def().kind, Kind::Drive | Kind::Fuzz) && !x.def().file;
    if let Some(x) = b.blocks.iter_mut().find(|x| is_drive(x)) {
        x.on = true;
        return vec![format!("{} on", name(x))];
    }
    let Some(green) = Block::of("green").filter(|_| !full(b)) else {
        return Vec::new();
    };
    let at = amp.and_then(|a| b.index_of(a.uid)).unwrap_or(0);
    b.blocks.insert(at, green.with("drive", 3.0).with("level", 6.0));
    vec![format!("{} added in front", green.def().name)]
}

fn cleaner(b: &mut Board) -> Vec<String> {
    let drives = on(b, &[Kind::Drive, Kind::Fuzz]);
    if !drives.is_empty() {
        let mut said = Vec::new();
        for x in &drives {
            // (nearly down already, or a capture of a pedal, which has no drive to turn down: off)
            let k = gain_knob(x).filter(|_| !x.def().file);
            let low = k.is_none_or(|k| u_of(b, x.uid, k) < 0.15);
            if low {
                if let Some(i) = b.index_of(x.uid) {
                    b.blocks[i].on = false;
                    said.push(format!("{} off", name(x)));
                }
            } else if let Some(s) = k.and_then(|k| step(b, x.uid, k, -STEP)) {
                said.push(s);
            }
        }
        return said;
    }
    on(b, &[Kind::Amp])
        .first()
        .and_then(|a| step(b, a.uid, gain_knob(a)?, -STEP))
        .into_iter()
        .collect()
}

fn tone_step(b: &mut Board, du: f32) -> Vec<String> {
    let treble = easy(b).swap_remove(3);
    let mut said = Vec::new();
    if let Target::Knobs(v) = &treble.target {
        let d = if treble.reversed { -du } else { du };
        said.extend(v.iter().filter_map(|&(uid, k)| step(b, uid, k, d)));
    }
    for a in on(b, &[Kind::Amp]) {
        if let Some(k) = a.def().knob_index("presence") {
            said.extend(step(b, a.uid, k, du));
        }
    }
    if said.is_empty() && treble.target == Target::None {
        for c in on(b, &[Kind::Cab]) {
            if let Some(k) = c.def().knob_index("high_cut") {
                said.extend(step(b, c.uid, k, du));
            }
        }
    }
    said
}

fn more_space(b: &mut Board) -> Vec<String> {
    let heard = space_knobs(b, true);
    if !heard.is_empty() {
        return heard
            .into_iter()
            .filter_map(|(uid, k)| step(b, uid, k, SPACE_STEP))
            .collect();
    }
    // nothing heard: the echo or reverb that's switched off, one turned down, else a Room at the end
    let fx = |x: &Block| matches!(x.def().kind, Kind::Delay | Kind::Reverb);
    if let Some(x) = b.blocks.iter_mut().find(|x| !x.on && fx(x)) {
        x.on = true;
        return vec![format!("{} on", name(x))];
    }
    let still: Vec<String> = space_knobs(b, false)
        .into_iter()
        .filter_map(|(uid, k)| step(b, uid, k, SPACE_STEP))
        .collect();
    if !still.is_empty() {
        return still;
    }
    let n = b.blocks.len();
    add_room(b, 20.0);
    if b.blocks.len() == n {
        return Vec::new();
    }
    vec!["Room added at the end".into()]
}

fn drier(b: &mut Board) -> Vec<String> {
    space_knobs(b, true)
        .into_iter()
        .filter_map(|(uid, k)| {
            let x = block(b, uid)?;
            if x.def().kind != Kind::Amp && u_of(b, uid, k) <= SPACE_STEP + 0.005 {
                let i = b.index_of(uid)?;
                b.blocks[i].on = false;
                return Some(format!("{} off", name(&x)));
            }
            step(b, uid, k, -SPACE_STEP)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_audio::board::{preset, presets};

    fn rig(name: &str) -> Board {
        preset(name).unwrap()
    }

    fn get(b: &Board, id: &str, key: &str) -> f32 {
        b.blocks
            .iter()
            .find(|x| x.def().id == id)
            .unwrap()
            .get(key)
            .unwrap()
    }

    #[test]
    fn each_easy_knob_names_the_real_knob_it_turns() {
        let q = easy(&rig("Clean"));
        let says: Vec<_> = q.iter().map(|q| (q.label, q.says.as_str())).collect();
        assert_eq!(
            says,
            [
                ("Gain", "Gemini Twin: Volume"),
                ("Bass", "Gemini Twin: Bass"),
                ("Middle", "Gemini Twin: Middle"),
                ("Treble", "Gemini Twin: Treble"),
                ("Space", "'63 Spring: Mix"),
                ("Level", "whole rig"),
            ]
        );
    }

    #[test]
    fn space_shows_a_real_knobs_number_and_leaves_silent_ones_alone() {
        // (Clean read "11%, mix of 2 effects": the Twin's own reverb at nothing was counted in)
        let b = rig("Clean");
        let q = easy(&b).swap_remove(4);
        assert_eq!(reading(&b, &q), "22%");
        let up = turned(&b, &q, 0.5);
        assert_eq!(
            (get(&up, "spring", "mix"), get(&up, "amp_clean", "reverb")),
            (50.0, 0.0)
        );
        // tremolo is not space
        let surf = rig("Surf");
        assert_eq!(easy(&surf)[4].says, "'63 Spring: Mix");
    }

    #[test]
    fn space_turned_down_and_up_again_keeps_the_mix_of_its_effects() {
        let b = rig("Ambient");
        let q = easy(&b).swap_remove(4);
        assert_eq!(q.says, "Mod Delay + Hall");
        assert_eq!(turned(&b, &q, 0.0).blocks.len(), b.blocks.len());
        let back = turned(&b, &q, turn(&b, &q).unwrap());
        assert!((get(&back, "hall", "mix") - 35.0).abs() < 0.01);
        let lead = rig("Lead");
        let q = easy(&lead).swap_remove(4);
        let half = turned(&lead, &q, 0.11);
        assert!((get(&half, "plate", "mix") - 8.0).abs() < 0.01, "half of 16");
    }

    #[test]
    fn space_from_nothing_puts_a_room_at_the_end() {
        let b = rig("Metal");
        let q = easy(&b).swap_remove(4);
        assert_eq!((q.target.clone(), turn(&b, &q)), (Target::AddRoom, Some(0.0)));
        assert_eq!(turned(&b, &q, 0.0), b, "touching it adds nothing");
        let up = turned(&b, &q, 0.15);
        assert_eq!(up.blocks.last().unwrap().def().id, "room");
        assert!((get(&up, "room", "mix") - 15.0).abs() < 0.01);
    }

    #[test]
    fn a_dead_knob_says_why_and_treble_turns_what_the_amp_has() {
        let q = easy(&rig("Blues"));
        assert_eq!(
            (&q[1].target, q[1].says.as_str()),
            (&Target::None, "this amp has one Tone knob")
        );
        assert_eq!(q[3].says, "Tweedle Dee: Tone");
        assert_eq!(easy(&rig("Jangle"))[2].says, "no Middle on this amp");
        // every ready-made rig has a Gain, a Treble and a Level that turn something, but the Campfire, which has no amp
        for (n, b) in presets() {
            for q in easy(&b) {
                assert!(!q.says.is_empty(), "{n} {}", q.label);
                let dead = q.target == Target::None;
                assert!(
                    !dead || matches!(q.label, "Bass" | "Middle") || n == "Acoustic",
                    "{n}: {} is dead",
                    q.label
                );
                assert_eq!(turn(&b, &q).is_none(), dead);
            }
        }
    }

    #[test]
    fn a_turn_reads_back_where_it_was_put() {
        for (n, b) in presets() {
            for q in easy(&b).iter().filter(|q| matches!(q.target, Target::Knobs(_))) {
                let to = turned(&b, q, 0.6);
                let u = turn(&to, q).unwrap();
                assert!((u - 0.6).abs() < 0.01, "{n} {}: {u}", q.label);
            }
        }
    }

    #[test]
    fn dirtier_on_an_amp_that_stays_clean_puts_a_drive_in_front_and_says_so() {
        let b = rig("Clean");
        let m = make(&b, Make::Dirtier);
        assert_eq!(m.said, "Dirtier: Mean Green added in front");
        let b = m.board.unwrap();
        let at = |id: &str| b.blocks.iter().position(|x| x.def().id == id).unwrap();
        assert_eq!(at("green") + 1, at("amp_clean"));
        // and again: that pedal up
        assert_eq!(
            make(&b, Make::Dirtier).said,
            "Dirtier: Mean Green Drive 3.0 \u{2192} 5.0"
        );
        // one that was switched off comes back rather than a second
        let mut off = b.clone();
        off.blocks[at("green")].on = false;
        let m = make(&off, Make::Dirtier);
        assert_eq!(m.said, "Dirtier: Mean Green on");
        assert_eq!(m.board.unwrap().blocks.len(), b.blocks.len());
    }

    #[test]
    fn dirtier_turns_up_the_amp_and_cleaner_takes_the_pedal_first() {
        let b = rig("Crunch");
        let m = make(&b, Make::Dirtier);
        assert_eq!(m.said, "Dirtier: Perspex 100 Gain 6.0 \u{2192} 8.0");
        let lead = rig("Lead");
        let one = make(&lead, Make::Cleaner).board.unwrap();
        assert!((get(&one, "green", "drive") - 1.0).abs() < 0.01);
        let two = make(&one, Make::Cleaner);
        assert_eq!(two.said, "Cleaner: Mean Green off");
        let three = make(&two.board.unwrap(), Make::Cleaner).board.unwrap();
        assert!((get(&three, "amp_lead", "gain") - 5.0).abs() < 0.01);
    }

    #[test]
    fn brighter_and_warmer_undo_each_other_and_turn_a_cut_the_right_way() {
        for n in ["Clean", "Blues", "Crunch", "Jangle"] {
            let b = rig(n);
            let up = make(&b, Make::Warmer).board.unwrap();
            let back = make(&up, Make::Brighter).board.unwrap();
            for (x, y) in b.blocks.iter().zip(&back.blocks) {
                assert!(x.v.iter().zip(y.v).all(|(a, c)| (a - c).abs() < 0.01), "{n}");
            }
        }
    }

    #[test]
    fn more_space_adds_a_room_and_drier_takes_space_away_to_nothing() {
        let m = make(&rig("Metal"), Make::MoreSpace);
        assert_eq!(m.said, "More space: Room added at the end");
        let mut b = m.board.unwrap();
        assert!((get(&b, "room", "mix") - 20.0).abs() < 0.01);
        b = make(&b, Make::Drier).board.unwrap();
        let last = make(&b, Make::Drier);
        assert_eq!(last.said, "Drier: Room off");
        let end = make(&last.board.unwrap(), Make::Drier);
        assert!(end.board.is_none());
        assert_eq!(end.said, "Drier: no echo or reverb on");
    }

    #[test]
    fn every_press_on_every_rig_ends_and_never_breaks_it() {
        for (n, start) in presets() {
            for m in Make::ALL {
                let mut b = start.clone();
                let mut presses = 0;
                while let Some(next) = make(&b, m).board {
                    assert_ne!(next, b, "{n} {}: a press that moves nothing", m.label());
                    b = next;
                    presses += 1;
                    assert!(presses < 40, "{n} {}: no end to it", m.label());
                }
                assert!(b.blocks.len() <= start.blocks.len() + 1, "{n} {}", m.label());
            }
        }
    }
}
