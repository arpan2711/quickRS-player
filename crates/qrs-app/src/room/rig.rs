//! The amp room's one screen (P37.1, D102; laid out again in P54.24 after the round-2 review, D380): the chain band
//! (the chain on its stage, the scenes at its right end), then the knob panel (`inspector`: the whole sound's six
//! quick controls, each naming the real knob it turns, or the selected unit's face and pages) beside the one
//! browser (`browser`: Sounds and Gear). A one-line notice about an amp modeller in front sits under the header. The
//! song pedalboard is this screen too: the player's tile opens the room in the song's context. Song tone explained
//! (mock 2) is an overlay from a song tone's "RS gear" link.

use eframe::egui;
use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use qrs_audio::board::{self, Block, Board, Kind, MODELS, Unit, catalog};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, interact};

use super::RoomView;
use super::stage::{self, Entry};
use crate::pedalfaces as faces;
use crate::player::board::Pick;
use crate::state::AppState;

/// What the Gear tab shows of a family: our models, your captures, or both (replacing the hidden `nam_songs` filter
/// that took our models off the shelf).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShelfMode {
    Models,
    Captures,
    Both,
}

/// The one screen's own state.
#[derive(Default)]
pub struct RigUi {
    /// A quick control being dragged: (its slot, where it started, its turn there).
    qdrag: Option<(usize, f32, f32)>,
    /// Where the wheel turns a quick control this frame.
    qspots: Vec<(Rect, usize)>,
    /// Song tone explained: which tone.
    pub explain: Option<usize>,
    /// The open unit's controls as a list beside its face (P37.6c: closed by default, the face shows them all).
    pub list_open: bool,
    /// What the goal row last moved, said under it (P41.3).
    pub goal_said: Option<String>,
}

// -- quick controls ---------------------------------------------------------------------------------------------------

/// What a quick control turns.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// These knobs (block, knob), all set to the same turn; the first is what it shows.
    Knobs(Vec<(u32, usize)>),
    /// The sound's level (the board's).
    Level,
    /// Nothing in this rig has it.
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quick {
    pub label: &'static str,
    pub target: Target,
    /// The real knob it turns, in words ("Perspex 100 gain").
    pub says: String,
    /// The unit it turns ("Perspex 100"; empty for Level and nothing), and its knob alone ("gain"): the card names
    /// the main unit once and each caption only its knob (P37.6c).
    pub unit: String,
    pub knob: String,
}

/// The six quick controls for a board (pure, tested): Gain, Bass, Mid, Treble on the amp that plays (a capture's
/// Input and its post EQ when it has one; else the first drive's or EQ's), Effects the mix of every delay and
/// reverb that's on, Level the rig's level.
pub fn quick_map(b: &Board) -> Vec<Quick> {
    let on = |k: Kind| b.blocks.iter().filter(move |x| x.on && x.def().kind == k);
    // (one Gain on a capture, P41.3: its Gain knob when it steps through a gain ladder (the captures of the real
    // unit at several gains), else its Input, the drive into it, named "Drive")
    let ladder = |x: &Block| x.def().file && qrs_audio::board::nam::ladder(x.asset).len() > 1;
    let knob_of = |x: &Block, keys: &[&str]| {
        if x.def().file && keys.first() == Some(&"gain") {
            return if ladder(x) {
                x.def().knob_index("gain")
            } else {
                x.def().knob_index("input")
            };
        }
        keys.iter().find_map(|k| x.def().knob_index(k))
    };
    let amp = on(Kind::Amp).next().copied();
    let pick = |keys: &[&str], also: &[Kind]| -> Option<(Block, usize)> {
        if let Some(a) = amp
            && let Some(k) = knob_of(&a, keys)
        {
            return Some((a, k));
        }
        also.iter()
            .flat_map(|&kind| on(kind))
            .find_map(|x| knob_of(x, keys).map(|k| (*x, k)))
    };
    // (an empty capture unit is named by what it is: "No file chosen yet input" read as nonsense)
    let name = |x: &Block| match crate::player::board::Rack::file_name(x) {
        Some(n) if x.def().file && x.asset != 0 => short_capture_name(&n),
        _ => x.def().name.to_string(),
    };
    let one = |label: &'static str, keys: &[&str], also: &[Kind]| match pick(keys, also) {
        Some((x, k)) => {
            let key = x.def().knobs[k].key;
            // (a capture's Input as its Gain reads "Drive": the drive into the capture, not a gain knob of its own)
            let (label, knob) = match (x.def().file, key) {
                (true, "input") if label == "Drive" => ("Drive", "input drive".to_string()),
                (true, "gain") => (label, "gain (its captures)".to_string()),
                _ => (label, x.def().knobs[k].label.to_lowercase()),
            };
            Quick {
                label,
                target: Target::Knobs(vec![(x.uid, k)]),
                says: format!("{} {knob}", name(&x)),
                unit: name(&x),
                knob,
            }
        }
        None => Quick {
            label,
            target: Target::None,
            says: format!("no {} in this rig", label.to_lowercase()),
            unit: String::new(),
            knob: format!("no {}", label.to_lowercase()),
        },
    };
    let fx = effect_knobs(b);
    let effects = if fx.is_empty() {
        Quick {
            label: "Effects mix",
            target: Target::None,
            says: "no delay or reverb on".into(),
            unit: String::new(),
            knob: "no delay or reverb on".into(),
        }
    } else {
        let blk = |uid: u32| b.index_of(uid).map(|i| b.blocks[i]);
        let what = |&(uid, k): &(u32, usize)| {
            blk(uid).map_or(String::new(), |x| {
                format!("{} {}", x.def().name, x.def().knobs[k].label.to_lowercase())
            })
        };
        let (unit, knob) = match fx.as_slice() {
            [one] => {
                let x = blk(one.0).expect("on the board");
                let kd = x.def().knobs[one.1];
                (x.def().name.to_string(), kd.label.to_lowercase())
            }
            _ => (String::new(), format!("mix of {} effects", fx.len())),
        };
        Quick {
            label: "Effects mix",
            says: fx.iter().map(what).collect::<Vec<_>>().join(" + "),
            target: Target::Knobs(fx),
            unit,
            knob,
        }
    };
    vec![
        one(
            "Drive",
            &["gain", "volume", "input", "drive"],
            &[Kind::Drive, Kind::Fuzz],
        ),
        one("Bass", &["bass"], &[Kind::Eq]),
        one("Middle", &["mid", "middle"], &[Kind::Eq]),
        one("Treble", &["treble"], &[Kind::Eq]),
        effects,
        Quick {
            label: "Level",
            target: Target::Level,
            says: "rig level".into(),
            unit: String::new(),
            knob: "the rig's level".into(),
        },
    ]
}

/// A quick control's caption under its knob (P54.24, the round-2 review's H7): the real knob it turns, "on Perspex
/// 100: Gain" (a knob called Drive turning an amp's Volume says so); Level and nothing-to-turn say what they are.
pub fn quick_caption(q: &Quick) -> String {
    if q.unit.is_empty() {
        return q.knob.clone();
    }
    let mut k = q.knob.chars();
    let knob: String = match k.next() {
        Some(f) => f.to_uppercase().chain(k).collect(),
        None => String::new(),
    };
    format!("on {}: {knob}", q.unit)
}

/// A capture's name, short (P41.3, D172): the gear without its year, and the setting in plain words when it has one
/// ("1976 Fender Deluxe Reverb · edge SFDR Sweet Spot V4 T5 B5" → "Fender Deluxe Reverb · edge of breakup"). The
/// rest (knob settings, size, licence) is in its info card.
pub fn short_capture_name(n: &str) -> String {
    let at = [" \u{b7} ", " - ", " | "]
        .iter()
        .filter_map(|s| n.find(s).map(|i| (i, s.len())))
        .min();
    let (gear, set) = match at {
        Some((i, l)) => (&n[..i], &n[i + l..]),
        None => (n, ""),
    };
    // (no bracketed tail, no leading year)
    let gear = gear[..[" (", " [", ", "]
        .iter()
        .filter_map(|s| gear.find(s))
        .min()
        .unwrap_or(gear.len())]
        .trim();
    let gear = match gear.split_once(' ') {
        Some((y, rest)) if y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty() => rest,
        _ => gear,
    };
    let set = setting_words(set);
    let s = if set.is_empty() {
        gear.to_string()
    } else {
        format!("{gear} \u{b7} {set}")
    };
    let s = if s.chars().count() > 44 {
        gear.to_string()
    } else {
        s
    };
    if s.chars().count() > 40 {
        format!("{}\u{2026}", s.chars().take(39).collect::<String>())
    } else {
        s
    }
}

/// A capture's setting in a player's words: the first character word it has ("edge" → "edge of breakup", "crunch",
/// "clean"...), else nothing (a setting like "V4 T5 B5" or a pack's name says nothing to a newcomer).
pub(crate) fn setting_words(s: &str) -> &'static str {
    let l = s.to_lowercase();
    [
        ("edge", "edge of breakup"),
        ("breakup", "edge of breakup"),
        ("crunch", "crunch"),
        ("clean", "clean"),
        ("high gain", "high gain"),
        ("hi gain", "high gain"),
        ("hi-gain", "high gain"),
        ("lead", "lead"),
        ("dirty", "dirty"),
        ("drive", "driven"),
        ("boost", "boosted"),
        ("fuzz", "fuzz"),
    ]
    .iter()
    .filter_map(|(w, say)| l.find(w).map(|i| (i, *say)))
    .min_by_key(|x| x.0)
    .map_or("", |x| x.1)
}

/// What the Effects quick knob turns (P41.3): the mix of every delay and reverb that's on, an amp's own reverb, and
/// its tremolo's intensity while the trem is on (the Twin's spring and trem are effects to a player).
pub fn effect_knobs(b: &Board) -> Vec<(u32, usize)> {
    let mut v = Vec::new();
    for x in b.blocks.iter().filter(|x| x.on) {
        let d = x.def();
        match d.kind {
            Kind::Delay | Kind::Reverb => {
                if let Some(k) = d.knob_index("mix") {
                    v.push((x.uid, k));
                }
            }
            Kind::Amp => {
                if let Some(k) = d.knob_index("reverb") {
                    v.push((x.uid, k));
                }
                if let Some(k) = d.knob_index("intensity")
                    && x.v[k] > d.knobs[k].lo + 0.05
                {
                    v.push((x.uid, k));
                }
            }
            _ => {}
        }
    }
    v
}

// -- the goal row (P41.3, D173) -----------------------------------------------------------------------------------------

/// What a player wants of a sound, in their words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    MoreCrunch,
    LessHarsh,
    Bigger,
    Cleaner,
    MoreSpace,
}

impl Goal {
    pub const ALL: [Goal; 5] = [
        Goal::MoreCrunch,
        Goal::LessHarsh,
        Goal::Bigger,
        Goal::Cleaner,
        Goal::MoreSpace,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Goal::MoreCrunch => "More crunch",
            Goal::LessHarsh => "Less harsh",
            Goal::Bigger => "Bigger",
            Goal::Cleaner => "Cleaner",
            Goal::MoreSpace => "More space",
        }
    }
}

/// One knob a goal turns: the unit, its knob, its value before and after.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nudge {
    pub uid: u32,
    pub knob: usize,
    pub from: f32,
    pub to: f32,
}

/// A step of the dial (a tenth of its turn; a capture's gain ladder by one capture).
const STEP: f32 = 0.1;

/// The knobs a goal turns on `b`, a step each way it says (pure, tested): More crunch the Gain (a capture's gain
/// ladder up a capture, or its drive) and, with no amp, a drive pedal's drive; Cleaner the same down, with every drive
/// pedal's drive; Less harsh the Treble and Presence down (a cab's high cut with neither); Bigger the Bass up and the
/// cab's mic closer; More space the mix of every delay and reverb (the amp's own reverb too). Empty: nothing on this
/// rig does it (More space then adds a reverb, `apply_goal`).
pub fn goal_nudges(b: &Board, g: Goal) -> Vec<Nudge> {
    let qs = quick_map(b);
    let mut out: Vec<Nudge> = Vec::new();
    let turn = |out: &mut Vec<Nudge>, uid: u32, k: usize, du: f32| {
        let Some(x) = b.index_of(uid).map(|i| b.blocks[i]) else {
            return;
        };
        if out.iter().any(|n| n.uid == uid && n.knob == k) {
            return;
        }
        let kd = x.def().knobs[k];
        let from = x.v[k];
        let to = if x.def().file && kd.key == "gain" {
            // (a capture's gain ladder: the next capture up or down)
            let steps = qrs_audio::board::nam::ladder(x.asset);
            let next = if du > 0.0 {
                steps
                    .iter()
                    .map(|s| s.1)
                    .filter(|&v| v > from + 1e-3)
                    .reduce(f32::min)
            } else {
                steps
                    .iter()
                    .map(|s| s.1)
                    .filter(|&v| v < from - 1e-3)
                    .reduce(f32::max)
            };
            match next {
                Some(v) => v,
                None => return,
            }
        } else {
            kd.from_u((kd.to_u(from) + du).clamp(0.0, 1.0))
        };
        if (to - from).abs() > 1e-4 {
            out.push(Nudge {
                uid,
                knob: k,
                from,
                to,
            });
        }
    };
    let knob = |q: &Quick| match &q.target {
        Target::Knobs(v) => v.first().copied(),
        _ => None,
    };
    let find = |kind: Kind, keys: &[&str]| -> Vec<(u32, usize)> {
        b.blocks
            .iter()
            .filter(|x| x.on && x.def().kind == kind)
            .filter_map(|x| {
                keys.iter()
                    .find_map(|k| x.def().knob_index(k))
                    .map(|k| (x.uid, k))
            })
            .collect()
    };
    let has_amp = b.blocks.iter().any(|x| x.on && x.def().kind == Kind::Amp);
    match g {
        Goal::MoreCrunch | Goal::Cleaner => {
            let du = if g == Goal::MoreCrunch { STEP } else { -STEP };
            if let Some((uid, k)) = knob(&qs[0]) {
                turn(&mut out, uid, k, du);
            }
            // (no amp: the drive pedal is the crunch; cleaner: every drive pedal down a step too)
            if !has_amp || g == Goal::Cleaner {
                for kind in [Kind::Drive, Kind::Fuzz] {
                    for (uid, k) in find(kind, &["drive", "gain", "fuzz", "sustain"]) {
                        turn(&mut out, uid, k, du);
                    }
                }
            }
        }
        Goal::LessHarsh => {
            if let Some((uid, k)) = knob(&qs[3]) {
                turn(&mut out, uid, k, -STEP);
            }
            for (uid, k) in find(Kind::Amp, &["presence"]) {
                turn(&mut out, uid, k, -STEP);
            }
            if out.is_empty() {
                for (uid, k) in find(Kind::Cab, &["high_cut"]) {
                    turn(&mut out, uid, k, -STEP);
                }
            }
        }
        Goal::Bigger => {
            if let Some((uid, k)) = knob(&qs[1]) {
                turn(&mut out, uid, k, STEP);
            }
            for (uid, k) in find(Kind::Cab, &["distance"]) {
                turn(&mut out, uid, k, -STEP);
            }
        }
        Goal::MoreSpace => {
            for (uid, k) in effect_knobs(b) {
                turn(&mut out, uid, k, STEP * 0.8);
            }
        }
    }
    out
}

/// What a goal moved, in words: "Perspex 100 gain 6.0 → 7.0".
pub fn nudge_words(b: &Board, n: &Nudge) -> String {
    let Some(x) = b.index_of(n.uid).map(|i| b.blocks[i]) else {
        return String::new();
    };
    let (mut a, mut c) = (x, x);
    a.v[n.knob] = n.from;
    c.v[n.knob] = n.to;
    let name = match crate::player::board::Rack::file_name(&x) {
        Some(f) if x.def().file && x.asset != 0 => short_capture_name(&f),
        _ => x.def().name.to_string(),
    };
    format!(
        "{name} {} {} \u{2192} {}",
        x.def().knobs[n.knob].label.to_lowercase(),
        faces::silver::knob_text(&a, n.knob),
        faces::silver::knob_text(&c, n.knob)
    )
}

/// A goal on the room's rig: its knobs turned (one undo step), and what moved said. More space with no delay or
/// reverb adds a Room reverb at the end.
fn apply_goal(room: &mut RoomView, st: &mut AppState, g: Goal) {
    room.tut_event(super::tutorial::Event::DriveChanged);
    let b = room.rack.board_now(st);
    let nudges = goal_nudges(&b, g);
    if nudges.is_empty() {
        if g == Goal::MoreSpace
            && let Some(m) = catalog::find("room")
        {
            room.rack.add_block(st, b.blocks.len(), m);
            room.rig_ui.goal_said = Some("More space: added a Room reverb at the end".into());
            room.say(
                "More space: added a Room reverb",
                "  \u{b7}  Ctrl Z takes it back",
            );
        } else {
            let why = match g {
                Goal::LessHarsh => "no treble, presence or cab to soften here",
                Goal::Bigger => "no bass knob or cab mic here",
                _ => "nothing on this rig turns that way any further",
            };
            room.rig_ui.goal_said = Some(format!("{}: {why}", g.label()));
            room.say(format!("{}: {why}", g.label()), "");
        }
        return;
    }
    let words: Vec<String> = nudges.iter().map(|n| nudge_words(&b, n)).collect();
    for n in &nudges {
        room.rack.set_knob(st, n.uid, n.knob, n.to);
    }
    room.rack.board_commit(st);
    let line = words.join(", ");
    room.say(format!("{}: {line}", g.label()), "  \u{b7}  Ctrl Z takes it back");
    room.rig_ui.goal_said = Some(format!("{}: {line}", g.label()));
}

const LEVEL: (f32, f32) = (-24.0, 12.0);

/// The quick knobs' radius for rows `rh` high and columns `cw` wide, captions `lines` long: the name over a knob
/// and its caption under it fit in the row (P53.6: at 1600x900 the top row's captions ran into the bottom row's
/// names).
pub fn quick_radius(rh: f32, cw: f32, lines: usize) -> f32 {
    // (without captions a knob may go down to 10 to keep the rows apart)
    let least = if lines == 0 { px(10.0) } else { px(12.0) };
    (rh * 0.17)
        .min(cw * 0.2)
        .min(quick_room(rh, lines))
        .clamp(least, px(26.0))
}

/// The radius a row `rh` tall leaves a knob with `lines` of captions under it (0: none, the value last).
fn quick_room(rh: f32, lines: usize) -> f32 {
    // (over the centre: the name at r + 22, 6 tall; under it the value to r + 30, then the captions from r + 38, 12
    // a line, 6 tall; 4 apart)
    let under = if lines == 0 {
        px(30.0)
    } else {
        px(38.0) + px(12.0) * (lines - 1) as f32 + px(6.0)
    };
    (rh - px(28.0) - under - px(4.0)) / 2.0
}

/// How many caption lines go under the quick knobs: theirs, or none when a row is too short for them at the
/// smallest knob (P54.15, D282: they ran into the next row's names at the minimum window; the knob's name stays
/// over it and its tip says what it turns).
pub fn quick_lines(rh: f32, lines: usize) -> usize {
    if quick_room(rh, lines) >= px(12.0) {
        lines
    } else {
        0
    }
}

/// Where each of the knobs `us` (0-1) goes for the quick knob at `u`: all moved by the same amount from where they
/// are, their mean going to `u` (P53.6: a drag set every effect to the same place).
pub fn quick_spread(us: &[f32], u: f32) -> Vec<f32> {
    if us.is_empty() {
        return Vec::new();
    }
    let mean = us.iter().sum::<f32>() / us.len() as f32;
    us.iter().map(|x| (x + u - mean).clamp(0.0, 1.0)).collect()
}

/// The quick knob's knobs as 0-1, those on the board.
fn quick_us(b: &Board, v: &[(u32, usize)]) -> Vec<f32> {
    v.iter()
        .filter_map(|&(uid, k)| {
            let x = b.blocks[b.index_of(uid)?];
            Some(x.def().knobs[k].to_u(x.v[k]))
        })
        .collect()
}

fn quick_u(b: &Board, q: &Quick) -> Option<f32> {
    match &q.target {
        Target::Knobs(v) => {
            let us = quick_us(b, v);
            if us.is_empty() {
                return None;
            }
            Some(us.iter().sum::<f32>() / us.len() as f32)
        }
        Target::Level => Some((b.level_db - LEVEL.0) / (LEVEL.1 - LEVEL.0)),
        Target::None => None,
    }
}

fn quick_text(b: &Board, q: &Quick) -> String {
    match &q.target {
        // (several knobs, the Effects one: where they are on the whole, as a share, P53.6: it showed the first
        // one's value, an amp's 0-10 reverb as "0.0")
        Target::Knobs(v) if v.len() > 1 => quick_u(b, q)
            .map(|u| format!("{:.0}%", u * 100.0))
            .unwrap_or_default(),
        Target::Knobs(v) => v
            .first()
            .and_then(|&(uid, k)| {
                b.index_of(uid).map(|i| {
                    // (a capture's gain ladder: "4 of 4", the step it's on; its gain is on the face)
                    let t = faces::silver::knob_text(&b.blocks[i], k);
                    match t.split_once(" \u{b7} ") {
                        Some((_, step)) if b.blocks[i].def().file => step.to_string(),
                        _ => t,
                    }
                })
            })
            .unwrap_or_default(),
        Target::Level => {
            if b.level_db.abs() < 0.05 {
                "0 dB".into()
            } else {
                format!("{:+.1} dB", b.level_db)
            }
        }
        Target::None => "\u{2013}".into(),
    }
}

fn set_quick(room: &mut RoomView, st: &mut AppState, q: &Quick, u: f32) {
    if q.label == "Drive" {
        room.tut_event(super::tutorial::Event::DriveChanged);
    }
    match &q.target {
        Target::Knobs(v) => {
            let b = room.rack.board_now(st);
            let on: Vec<(u32, usize)> = v
                .iter()
                .copied()
                .filter(|&(uid, _)| b.index_of(uid).is_some())
                .collect();
            let to = quick_spread(&quick_us(&b, &on), u);
            for (&(uid, k), nu) in on.iter().zip(to) {
                if let Some(i) = b.index_of(uid) {
                    let kd = b.blocks[i].def().knobs[k];
                    room.rack.set_knob(st, uid, k, kd.from_u(nu));
                }
            }
        }
        Target::Level => {
            let db = ((LEVEL.0 + u.clamp(0.0, 1.0) * (LEVEL.1 - LEVEL.0)) * 2.0).round() / 2.0;
            room.rack.board_edit(st, |x| x.level_db = db);
        }
        Target::None => {}
    }
}

// -- small parts ------------------------------------------------------------------------------------------------------

/// A text link (secondary actions: quiet, no button), accent ink, underlined under the mouse.
pub(super) fn link(ui: &Ui, pos: Pos2, id: impl egui::AsId, s: &str, anchor: Align2, size: f32) -> Response {
    let th = t();
    let st = Style::new(size, 700, th.text_2);
    let w = text::width(ui.ctx(), s, st);
    let r = anchor.anchor_size(pos, vec2(w, px(size + 6.0)));
    let resp = interact(ui, r, id, Sense::click());
    let p = ui.painter();
    // (the second text colour, amber on hover: amber is the room's primary action and its selection only, P54.39a,
    // D567; round 3 M7 counted ten amber marks)
    let st = if resp.hovered() {
        Style::new(size, 700, th.accent_ink)
    } else {
        st
    };
    text::draw(p, s, r.left_center(), Align2::LEFT_CENTER, st, None);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        p.line_segment(
            [pos2(r.min.x, r.max.y - px(2.0)), pos2(r.max.x, r.max.y - px(2.0))],
            Stroke::new(1.0, th.accent_ink),
        );
    }
    resp
}

/// A quiet text link (the open unit's actions): the second text colour, amber and underlined on hover.
pub(super) fn quiet_link(ui: &Ui, pos: Pos2, id: impl egui::AsId, s: &str, size: f32) -> Response {
    let th = t();
    let w = text::width(ui.ctx(), s, Style::new(size, 700, th.text_2));
    let r = Align2::LEFT_CENTER.anchor_size(pos, vec2(w, px(size + 6.0)));
    let resp = interact(ui, r, id, Sense::click());
    let p = ui.painter();
    let ink = if resp.hovered() { th.accent_ink } else { th.text_2 };
    text::draw(
        p,
        s,
        r.left_center(),
        Align2::LEFT_CENTER,
        Style::new(size, 700, ink),
        None,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        p.line_segment(
            [pos2(r.min.x, r.max.y - px(2.0)), pos2(r.max.x, r.max.y - px(2.0))],
            Stroke::new(1.0, th.accent_ink),
        );
    }
    resp
}

fn card(p: &egui::Painter, r: Rect) {
    super::draw::card(p, r, px(18.0));
}

fn header(p: &egui::Painter, r: Rect, s: &str) -> Rect {
    super::draw::caps(
        p,
        s,
        pos2(r.min.x + px(20.0), r.min.y + px(20.0)),
        10.5,
        t().caption,
        Align2::LEFT_CENTER,
    )
}

// -- the page ---------------------------------------------------------------------------------------------------------

/// The one screen's panels in `body` (P54.24): the notice line (when it's there), the chain band (the scenes at its
/// right end), then the knob panel and the browser side by side. The browser is about a third of the width
/// (folded: a 52-point rail); the knobs get the rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageRects {
    pub notice: Option<Rect>,
    pub chain: Rect,
    pub scenes: Rect,
    pub insp: Rect,
    pub browser: Rect,
}

pub fn page_rects(body: Rect, notice: bool, folded: bool, scenes_used: bool) -> PageRects {
    let gap = px(12.0);
    let mut top = body.min.y;
    let notice = notice.then(|| {
        let r = Rect::from_min_size(body.min, vec2(body.width(), px(32.0)));
        top = r.max.y + px(8.0);
        r
    });
    let short = body.height() < px(560.0);
    let chain_h = (body.height() * 0.22).clamp(px(if short { 112.0 } else { 136.0 }), px(176.0));
    let band = Rect::from_min_size(pos2(body.min.x, top), vec2(body.width(), chain_h));
    // (the scenes: two by two at the band's right end, as wide as their names want up to a quarter of the band)
    // (none made yet: four small numbers, and the room goes to the chain)
    let sw = if scenes_used {
        (band.width() * 0.24).clamp(px(196.0), px(360.0))
    } else {
        px(132.0)
    };
    let scenes = Rect::from_min_max(pos2(band.max.x - sw, band.min.y), band.max);
    let chain = Rect::from_min_max(band.min, pos2(scenes.min.x - gap, band.max.y));
    let mid = Rect::from_min_max(pos2(body.min.x, band.max.y + gap), body.max);
    let bw = if folded {
        px(52.0)
    } else {
        (mid.width() * 0.36).clamp(px(330.0), px(600.0))
    };
    let split = (mid.max.x - bw).round();
    PageRects {
        notice,
        chain,
        scenes,
        insp: Rect::from_min_max(mid.min, pos2(split - gap, mid.max.y)),
        browser: Rect::from_min_max(pos2(split, mid.min.y), mid.max),
    }
}

pub fn page(room: &mut RoomView, ui: &Ui, st: &mut AppState, body: Rect) {
    room.spots.clear();
    room.rig_ui.qspots.clear();
    let notice = modeller_wanted(room, st);
    let scenes_used = room.state.scenes[1..].iter().any(Option::is_some)
        || room.state.scene != 0
        || room.state.names.iter().any(|n| !n.trim().is_empty())
        || matches!(room.typing, Some(super::Typing::Scene(_)));
    let pr = page_rects(body, notice, room.browser.folded, scenes_used);
    if let Some(n) = pr.notice {
        modeller_warning(room, ui, st, n);
    }
    room.anchor("room-chain-band", pr.chain.union(pr.scenes));
    chain_row(room, ui, st, pr.chain);
    scenes(room, ui, st, pr.scenes);
    // a + in the chain: the browser's Gear tab, adding there (its add mode)
    if let Some(
        crate::player::board::Picker::Kinds { at } | crate::player::board::Picker::Models { at, .. },
    ) = room.rack.board.picker.take()
    {
        room.start_slot(st, super::browser::Slot::Add { at });
    }
    super::inspector::panel(room, ui, st, pr.insp);
    super::browser::panel(room, ui, st, pr.browser);
    if let Some(i) = room.rig_ui.explain {
        explain(room, ui, st, body, i);
    }
}

/// The chain: every unit small and in order (click opens it, double-click turns it off, drag reorders, + adds:
/// said on hover, not in a caption, P54.24), what's live, and a comparison said where you're looking.
fn chain_row(room: &mut RoomView, ui: &Ui, st: &mut AppState, r: Rect) {
    let p = ui.painter().clone();
    let th = t();
    card(&p, r);
    let hr = header(&p, r, "CHAIN");
    let has_input = room.rack.engine().is_some_and(|e| e.status().input.is_some());
    let comparing = room.ab || (room.rack.board.audition.is_some() && !room.sounds.previewing());
    let (dot, word) = if comparing {
        (
            th.accent,
            "HEARING A COMPARISON  \u{b7}  THE KEY LEFT OF 1 FLIPS BACK",
        )
    } else if room.sounds.previewing() {
        (
            th.accent,
            "HEARING A RIG FROM THE LIST  \u{b7}  ESC BACK TO YOURS",
        )
    } else if has_input || room.shot {
        (
            // (Daylight: the hit ink, 4.9:1 on the header; the bright green was 1.8:1, round 3 M1, D564)
            if th.dark {
                Color32::from_rgb(0x3e, 0xc4, 0x6d)
            } else {
                th.hit
            },
            if st.instrument().is_bass() {
                "LIVE  \u{b7}  YOUR BASS PLAYS THROUGH THIS"
            } else {
                "LIVE  \u{b7}  YOUR GUITAR PLAYS THROUGH THIS"
            },
        )
    } else {
        (
            th.caption,
            "NO INPUT  \u{b7}  SET UP YOUR INSTRUMENT IN SETTINGS > SOUND",
        )
    };
    let b = room.rack.board_now(st);
    // (recording: its badge at the header's right, the words left of it)
    let right = match st.rec.status() {
        Some(s) => {
            let w = crate::recording::badge_width(ui, s);
            room.badge_at = Some(pos2(r.max.x - px(16.0), hr.center().y));
            r.max.x - px(16.0) - w - px(14.0)
        }
        None => r.max.x - px(20.0),
    };
    let room_w = right - hr.max.x - px(40.0);
    let full = format!(
        "{word}  \u{b7}  {} UNITS, {} ON",
        b.blocks.len(),
        b.blocks.iter().filter(|x| x.on).count()
    );
    let ctx = ui.ctx().clone();
    let fits = |s: &str| text::width(&ctx, s, Style::caps(10.0, dot)) <= room_w;
    let short = word.split("  \u{b7}  ").next().unwrap_or(word).to_string();
    let line = [full, word.to_string(), short].into_iter().find(|s| fits(s));
    if let Some(line) = line {
        let wr = text::caps(
            &p,
            &line,
            pos2(right, hr.center().y),
            10.0,
            dot,
            Align2::RIGHT_CENTER,
            None,
        );
        if comparing || room.sounds.previewing() {
            // (a comparison is a mode: its words on an amber plate, where you're looking, P54.24)
            let plate = wr.expand2(vec2(px(10.0), px(5.0)));
            p.rect_filled(plate, px(8.0), th.accent.gamma_multiply(0.16));
            text::caps(
                &p,
                &line,
                pos2(right, hr.center().y),
                10.0,
                th.accent_ink,
                Align2::RIGHT_CENTER,
                None,
            );
        }
        p.circle_filled(pos2(wr.min.x - px(10.0), wr.center().y), px(3.5), dot);
    }
    let well = Rect::from_min_max(
        pos2(r.min.x + px(14.0), r.min.y + px(34.0)),
        pos2(r.max.x - px(14.0), r.max.y - px(10.0)),
    );
    paint::inset(&p, well, Some(px(12.0)), 2.0, paint::Fill::Base);
    // (a click on the well's empty space: back to the whole sound, P54.24)
    let empty = interact(ui, well, "room-chain-empty", Sense::click());
    // (the add mode lights the + amber, so the mode shows where it began)
    room.rack.board.slot_lit = room.browser.slot.is_some();
    room.rack.chain_ui(ui, st, well, "room-chain", true);
    room.anchor("room-chain-plus", room.rack.board.add_rect.expand(px(4.0)));
    if empty.clicked()
        && !room
            .rack
            .board
            .chips
            .iter()
            .any(|(_, cr)| ui.rect_contains_pointer(*cr))
    {
        room.rack.board.sel = None;
        room.browser.slot = None;
    }
    // the hovered unit's "i" dot at its bottom right
    let b = room.rack.board_now(st);
    if !room.rack.board.inert
        && let Some(&(uid, cr)) = room
            .rack
            .board
            .chips
            .iter()
            .find(|(_, cr)| ui.rect_contains_pointer(cr.expand(px(10.0))))
        && let Some(i) = b.index_of(uid)
    {
        let blk = b.blocks[i];
        let e = if blk.def().file && blk.asset != 0 {
            Entry::Capture(blk.asset)
        } else {
            Entry::Model(blk.model)
        };
        // (at its bottom right: the remove key has the top right, owner P37.6c)
        let c = crate::player::board::chip_keys(cr).1.center();
        if super::catalogue::info_dot(ui, c, ("room-chain-i", uid)).clicked() {
            room.info = Some(e);
        }
    }
}

/// The scenes at the chain band's right end (P54.24: they're versions of this chain; they were in the strip): two
/// by two, each its name (yours, or "Scene") and its number as the key that picks it; an empty one quieter. Their
/// caption is SCENES alone, the rest on hover. Narrow, the names shorten to numbers (D282).
fn scenes(room: &mut RoomView, ui: &Ui, st: &mut AppState, r: Rect) {
    use super::draw::KeyLook;
    use super::rigs::{SCENE_COLOURS, SCENES};
    let p = ui.painter().clone();
    let th = t();
    card(&p, r);
    let hr = header(&p, r, "SCENES");
    let sh = hr.expand(px(6.0));
    if ui.rect_contains_pointer(sh) {
        room.rack.tip = Some((
            "Four versions of this rig (verse, solo\u{2026}), saved with it. An empty one starts as scene 1."
                .into(),
            "1-4 \u{b7} double-click to name".into(),
            pos2(sh.center().x, sh.min.y - px(4.0)),
            Align2::CENTER_BOTTOM,
        ));
    }
    let inner = Rect::from_min_max(
        pos2(r.min.x + px(12.0), r.min.y + px(36.0)),
        pos2(r.max.x - px(12.0), r.max.y - px(10.0)),
    );
    let kg = px(8.0);
    let kw = (inner.width() - kg) / 2.0;
    let kh = ((inner.height() - kg) / 2.0).min(px(40.0));
    let names = kw >= px(96.0);
    for i in 0..SCENES {
        let sr = Rect::from_min_size(
            pos2(
                inner.min.x + (i % 2) as f32 * (kw + kg),
                inner.min.y + (i / 2) as f32 * (kh + kg),
            ),
            vec2(kw, kh),
        );
        let on = room.state.scene == i;
        let has = room.state.scenes[i].is_some() || on;
        let naming = room.typing == Some(super::Typing::Scene(i));
        let named = !room.state.names[i].trim().is_empty();
        let label = if naming {
            format!("{}\u{2581}", room.state.names[i])
        } else if !names {
            String::new()
        } else if named {
            room.state.names[i].trim().to_string()
        } else if has {
            "Scene".to_string()
        } else {
            "Empty".to_string()
        };
        let num = format!("{}", i + 1);
        // (a name cut short: the scene's tooltip says it whole, P54.35)
        let label = if named && !naming {
            let room_w = sr.width() - px(20.0) - qrs_ui::keys::keycap_width(ui.ctx(), &num, 10.0) - px(7.0);
            text::fit_tipped(ui.ctx(), &label, Style::new(13.0, 800, th.text), room_w)
        } else {
            label
        };
        let resp = super::draw::key(ui, sr, ("strip-scene", i), KeyLook::Dark, &label, &num, None);
        if on {
            // (the scene on: ringed in the text colour, its colour tab lit; not amber, D567)
            p.rect_stroke(
                sr.shrink(px(1.0)),
                px(10.0),
                Stroke::new(1.5, th.text_2),
                egui::StrokeKind::Inside,
            );
        }
        if !has {
            paint::wash(&p, sr.shrink(px(2.0)), th.base, 0.45);
        }
        p.rect_filled(
            Rect::from_min_size(
                pos2(sr.min.x + px(10.0), sr.min.y + px(4.0)),
                vec2(px(16.0), px(3.0)),
            ),
            px(1.5),
            crate::ampbutton::rgb(SCENE_COLOURS[i]).gamma_multiply(if on { 1.0 } else { 0.5 }),
        );
        if resp.hovered() && !naming {
            let what = if has {
                format!(
                    "{}: click to play it",
                    super::rigs::scene_label(&room.state.names, i)
                )
            } else {
                format!(
                    "Scene {} is empty: it plays as scene 1 until you change something on it",
                    i + 1
                )
            };
            room.rack.tip = Some((
                what,
                format!("{} \u{b7} double-click to name", i + 1),
                pos2(sr.center().x, sr.min.y - px(4.0)),
                Align2::CENTER_BOTTOM,
            ));
        }
        if resp.double_clicked() {
            room.typing = Some(super::Typing::Scene(i));
        } else if resp.clicked() {
            room.scene(st, i);
        }
    }
}

/// The modeller banner's answers, per input (P41.3, D170): config.json `modeller_banner` {input id: "yes" | "no" |
/// "hidden"}, additive.
pub const KEY_BANNER: &str = "modeller_banner";

/// What the modeller banner was told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// "Yes, use quickRS's amps": the input is taken as dry (the interface set to a clean preset).
    Yes,
    /// "No, keep my interface's sound": the input is an amp modeller for good (songs play it as it is).
    No,
    /// The ×: asked enough, nothing changed.
    Hide,
}

/// Whether the banner asks about this input: an amp modeller (by its kind, or Auto by its name), not a microphone,
/// and not answered yet.
pub fn banner_wanted(cfg: &qrs_library::Config, id: &str, name: &str) -> bool {
    let answered = cfg.get(KEY_BANNER).and_then(|m| m.get(id)).is_some();
    !answered
        && crate::calibrate::load(cfg, id).kind != crate::calibrate::Kind::Mic
        && crate::calibrate::is_modeller_input(cfg, id, name)
}

/// The banner answered for this input: Yes takes it as dry, No as a modeller; each (and the ×) is kept, so it never
/// asks again.
pub fn answer_banner(cfg: &mut qrs_library::Config, id: &str, a: Answer) {
    let mut cal = crate::calibrate::load(cfg, id);
    match a {
        Answer::Yes => cal.kind = crate::calibrate::Kind::Dry,
        Answer::No => cal.kind = crate::calibrate::Kind::Modeller,
        Answer::Hide => {}
    }
    if a != Answer::Hide {
        crate::calibrate::save(cfg, id, &cal);
    }
    let mut m = cfg
        .get(KEY_BANNER)
        .and_then(serde_json::Value::as_object)
        .cloned()
        .unwrap_or_default();
    let word = match a {
        Answer::Yes => "yes",
        Answer::No => "no",
        Answer::Hide => "hidden",
    };
    m.insert(id.to_string(), serde_json::json!(word));
    cfg.set(KEY_BANNER, serde_json::Value::Object(m));
}

/// B17: an amp modeller in front of the room's amps (the owner's NUX MG-300 is one): asked once, two answers and a ×
/// (P41.3, D170: it was a question with one answer that never went away).
/// Whether the modeller notice shows (an amp modeller in front, not answered yet, something on the rig).
fn modeller_wanted(room: &mut RoomView, st: &AppState) -> bool {
    crate::calibrate::current_input(st).is_some_and(|(id, name)| banner_wanted(&st.config, &id, &name))
        && !room.rack.board_now(st).blocks.is_empty()
}

/// The notice in its own line under the header (P54.24: it was inside the chain band).
fn modeller_warning(room: &mut RoomView, ui: &Ui, st: &mut AppState, r: Rect) -> bool {
    let Some((id, name)) = crate::calibrate::current_input(st) else {
        return false;
    };
    let th = t();
    let p = ui.painter().clone();
    let short: String = name
        .split('(')
        .next()
        .unwrap_or(&name)
        .trim()
        .chars()
        .take(24)
        .collect();
    // (dark themes: a dark amber plate, light words; Daylight: a pale amber plate, dark words)
    let (plate, ink) = if th.dark {
        (
            Color32::from_rgba_unmultiplied(0x3a, 0x2a, 0x10, 230),
            Color32::from_rgb(0xf6, 0xe2, 0xb8),
        )
    } else {
        (
            Color32::from_rgb(0xfb, 0xec, 0xc8),
            Color32::from_rgb(0x5a, 0x3b, 0x08),
        )
    };
    p.rect_filled(r, px(8.0), plate);
    p.rect_stroke(
        r,
        px(8.0),
        Stroke::new(1.0, Color32::from_rgb(0xf2, 0xb5, 0x3c)),
        egui::StrokeKind::Inside,
    );
    // (the answers at the right, the question and what Yes means in what's left: the longest words that fit)
    let ls = Style::new(11.5, 700, th.accent_ink);
    let yes = "Yes, use quickRS's amps";
    let no = "No, keep my interface's sound";
    let answers_w =
        text::width(ui.ctx(), yes, ls) + text::width(ui.ctx(), no, ls) + px(14.0 + 18.0 + 18.0 + 24.0);
    let room_w = r.width() - px(24.0) - answers_w;
    let qs = Style::new(11.5, 700, ink);
    let words = [
        format!(
            "Your interface ({short}) already adds an amp sound. Use quickRS's amps instead? Then set it to a clean \
             preset."
        ),
        format!("{short} already adds an amp sound: use quickRS's amps (then set it to a clean preset)?"),
        format!("{short} already adds an amp sound: use quickRS's amps?"),
    ];
    let q = words
        .iter()
        .find(|w| text::width(ui.ctx(), w, qs) <= room_w)
        .unwrap_or(&words[2]);
    let tr = text::draw(
        &p,
        q,
        pos2(r.min.x + px(12.0), r.center().y),
        Align2::LEFT_CENTER,
        qs,
        Some(room_w.max(px(80.0))),
    );
    if ui.rect_contains_pointer(tr) {
        room.rack.tip = Some((
            format!(
                "Yes: quickRS's amps and cabs make the sound; set your {short} to a clean preset (its amp and cab off) \
                 so there aren't two amps. No: songs play your interface's own sound."
            ),
            "asked once".into(),
            pos2(tr.center().x, tr.min.y - px(4.0)),
            Align2::CENTER_BOTTOM,
        ));
    }
    let yr = link(
        ui,
        pos2(tr.max.x + px(14.0), r.center().y),
        "room-dry-input",
        yes,
        Align2::LEFT_CENTER,
        11.5,
    );
    let nr = link(
        ui,
        pos2(yr.rect.max.x + px(18.0), r.center().y),
        "room-keep-input",
        no,
        Align2::LEFT_CENTER,
        11.5,
    );
    let xr = quiet_link(
        ui,
        pos2(r.max.x - px(22.0), r.center().y),
        "room-banner-hide",
        "\u{d7}",
        14.0,
    );
    if xr.hovered() {
        room.rack.tip = Some((
            "Hide this for good (Settings > Sound says what your input is)".into(),
            String::new(),
            pos2(xr.rect.center().x, xr.rect.min.y - px(4.0)),
            Align2::RIGHT_BOTTOM,
        ));
    }
    let answer = if yr.clicked() {
        Some(Answer::Yes)
    } else if nr.clicked() {
        Some(Answer::No)
    } else if xr.clicked() {
        Some(Answer::Hide)
    } else {
        None
    };
    if let Some(a) = answer {
        answer_banner(&mut st.config, &id, a);
        st.save_config();
        match a {
            Answer::Yes => room.say(
                "quickRS's amps make the sound now",
                format!("  \u{b7}  set your {short} to a clean preset (its amp and cab off)"),
            ),
            Answer::No => room.say(
                "Your interface's sound stays",
                "  \u{b7}  songs play it as it is; here, Blank hears it alone",
            ),
            Answer::Hide => room.say(
                "Hidden for good",
                "  \u{b7}  Settings > Sound says what your input is",
            ),
        }
    }
    true
}

/// The six quick controls, each naming the knob it turns.
pub(super) fn quick(room: &mut RoomView, ui: &Ui, st: &mut AppState, r: Rect) {
    let p = ui.painter().clone();
    let th = t();
    let ctx = ui.ctx().clone();
    let b = room.rack.board_now(st);
    let qs = quick_map(&b);
    let cols = 3;
    // the goal row along the foot: what you want, in words; each turns the right knobs and says which
    let gs = 10.5;
    let gap_g = px(6.0);
    let gw: Vec<f32> = Goal::ALL
        .iter()
        .map(|g| super::draw::chip_w(&ctx, g.label(), false, gs))
        .collect();
    let avail = r.width() - px(24.0);
    let mut goal_rows: Vec<Vec<usize>> = vec![Vec::new()];
    let mut run = 0.0;
    for (i, w) in gw.iter().enumerate() {
        if run > 0.0 && run + w > avail {
            goal_rows.push(Vec::new());
            run = 0.0;
        }
        run += w + gap_g;
        goal_rows.last_mut().expect("a row").push(i);
    }
    let said_h = px(16.0);
    let goal_h = goal_rows.len() as f32 * px(28.0) + said_h + px(6.0);
    let gy0 = r.max.y - px(8.0) - goal_h;
    for (row, ids) in goal_rows.iter().enumerate() {
        let mut gx = r.min.x + px(12.0);
        for &i in ids {
            let g = Goal::ALL[i];
            let cr = Rect::from_min_size(pos2(gx, gy0 + row as f32 * px(28.0)), vec2(gw[i], px(24.0)));
            gx = cr.max.x + gap_g;
            let resp = super::draw::chip(ui, cr, ("room-goal", i), g.label(), None, false, gs);
            if resp.hovered() {
                let n = goal_nudges(&b, g);
                room.rack.tip = Some((
                    if n.is_empty() {
                        match g {
                            Goal::MoreSpace => {
                                "Adds a Room reverb (nothing here has an echo or a room yet)".into()
                            }
                            _ => "Nothing on this rig turns that way any further".into(),
                        }
                    } else {
                        n.iter()
                            .map(|x| nudge_words(&b, x))
                            .collect::<Vec<_>>()
                            .join(", ")
                    },
                    "a click turns it \u{b7} Ctrl Z takes it back".into(),
                    pos2(cr.center().x, cr.min.y - px(4.0)),
                    Align2::CENTER_BOTTOM,
                ));
            }
            if resp.clicked() {
                apply_goal(room, st, g);
            }
        }
    }
    if let Some(s) = &room.rig_ui.goal_said {
        text::draw(
            &p,
            s,
            pos2(r.min.x + px(16.0), r.max.y - px(8.0) - said_h / 2.0),
            Align2::LEFT_CENTER,
            Style::new(10.0, 600, th.caption),
            Some(r.width() - px(32.0)),
        );
    }
    let b = room.rack.board_now(st);
    let inner = Rect::from_min_max(
        pos2(r.min.x + px(12.0), r.min.y + px(8.0)),
        pos2(r.max.x - px(12.0), gy0 - px(4.0)),
    );
    let cw = inner.width() / cols as f32;
    let rh = inner.height() / 2.0;
    // (never cut, P41.3: two lines, smaller words when it needs them)
    let caps: Vec<(Vec<String>, Style)> = qs
        .iter()
        .map(|q| {
            let cap = quick_caption(q);
            let cs = Style::new(10.0, 600, th.caption);
            let lines = text::wrap(&ctx, &cap, cs, cw - px(8.0));
            if lines.len() > 2 {
                let cs = Style::new(9.0, 600, th.caption);
                (text::wrap(&ctx, &cap, cs, cw - px(4.0)), cs)
            } else {
                (lines, cs)
            }
        })
        .collect();
    let lines = quick_lines(rh, caps.iter().map(|c| c.0.len().min(3)).max().unwrap_or(1));
    let kr = quick_radius(rh, cw, lines);
    let shift = ctx.input(|i| i.modifiers.shift);
    let any_down = ctx.input(|i| i.pointer.any_down());
    for (n, q) in qs.iter().enumerate() {
        let c = pos2(
            inner.min.x + cw * ((n % cols) as f32 + 0.5),
            inner.min.y + rh * ((n / cols) as f32 + 0.5) - px(4.0),
        );
        let hit = Rect::from_center_size(c, Vec2::splat(kr * 2.0 + px(22.0)));
        let u = quick_u(&b, q);
        let live = u.is_some();
        let resp = interact(ui, hit, ("room-quick", n), Sense::click_and_drag());
        if live {
            room.rig_ui.qspots.push((hit, n));
            if resp.hovered() || resp.dragged() {
                ctx.set_cursor_icon(CursorIcon::ResizeVertical);
                room.rack.tip = Some((
                    format!("{}: {}", q.label, q.says),
                    "drag \u{b7} wheel \u{b7} double-click: its default".into(),
                    pos2(hit.center().x, hit.min.y - px(4.0)),
                    Align2::CENTER_BOTTOM,
                ));
            }
            if resp.double_clicked()
                && let Target::Knobs(v) = &q.target
                && v.len() > 1
            {
                // (several knobs: each to its own default)
                let b = room.rack.board_now(st);
                for &(uid, k) in v {
                    if let Some(i) = b.index_of(uid) {
                        room.rack.set_knob(st, uid, k, b.blocks[i].def().knobs[k].def);
                    }
                }
                room.rack.board_commit(st);
            } else if resp.double_clicked() {
                let d = match &q.target {
                    Target::Knobs(v) => v.first().and_then(|&(uid, k)| {
                        b.index_of(uid).map(|i| {
                            let kd = b.blocks[i].def().knobs[k];
                            kd.to_u(kd.def)
                        })
                    }),
                    Target::Level => Some((0.0 - LEVEL.0) / (LEVEL.1 - LEVEL.0)),
                    Target::None => None,
                };
                if let Some(d) = d {
                    set_quick(room, st, q, d);
                    room.rack.board_commit(st);
                }
            } else if resp.is_pointer_button_down_on()
                && room.rig_ui.qdrag.is_none()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                room.rig_ui.qdrag = Some((n, pos.y, u.unwrap_or(0.0)));
            }
            if let Some((qn, y0, u0)) = room.rig_ui.qdrag
                && qn == n
            {
                if any_down {
                    if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                        let span = if shift { px(900.0) } else { px(180.0) };
                        let nu = (u0 + (y0 - pos.y) / span).clamp(0.0, 1.0);
                        if (nu - u.unwrap_or(0.0)).abs() > 1e-5 {
                            set_quick(room, st, q, nu);
                        }
                    }
                } else {
                    room.rig_ui.qdrag = None;
                    room.rack.board_commit(st);
                }
            }
        }
        let b2 = room.rack.board_now(st);
        let shown_u = quick_u(&b2, q).unwrap_or(0.0);
        stage::big_knob(
            &p,
            c,
            kr,
            shown_u,
            &q.label.to_uppercase(),
            &quick_text(&b2, q),
            cw - px(8.0),
            live && (resp.hovered() || resp.dragged()),
            room.rig_ui.qdrag.is_some_and(|d| d.0 == n),
        );
        if !live {
            // (a knob with nothing to turn: dimmed in a disc, not a box)
            p.circle_filled(c, kr + px(9.0), th.base.gamma_multiply(0.6));
        }
        let (lines_n, cs) = &caps[n];
        let shown = if lines == 0 { 0 } else { 3 };
        for (j, l) in lines_n.iter().take(shown).enumerate() {
            text::draw(
                &p,
                l,
                pos2(c.x, c.y + kr + px(38.0) + px(12.0) * j as f32),
                Align2::CENTER_CENTER,
                *cs,
                None,
            );
        }
    }
}

/// The open unit's face and its list in the unit's card `r` (P37.13): the face at its own proportions
/// (`faces::unit_size`, which counts every control and label), as big as the card allows up to 2.4 times its size;
/// the list beside it only when it's asked for (`list`, P37.6c: every control is on the face, so the list is a
/// second way to turn them, closed by default), the face has its room and the list at least 230 points.
pub fn unit_rects(r: Rect, blk: &Block, list: bool) -> (Rect, Option<Rect>) {
    // (a capture with no file: its line over the foot row takes 20 more, P53.6: the face ran under it)
    let foot = if faces::silver::missing(blk) {
        px(60.0)
    } else {
        px(40.0)
    };
    let inner = Rect::from_min_max(
        pos2(r.min.x + px(20.0), r.min.y + px(42.0)),
        pos2(r.max.x - px(20.0), r.max.y - foot),
    );
    let fs = faces::unit_size(blk);
    let list_w = (inner.width() * 0.38).clamp(px(230.0), px(420.0));
    let gap = px(28.0);
    let k_all = (inner.width() / fs.x).min(inner.height() / fs.y).min(2.4);
    let k_side = ((inner.width() - list_w - gap) / fs.x)
        .min(inner.height() / fs.y)
        .min(2.4);
    // (the list goes when it would squeeze the face under 90% of what it could be alone, or under its size)
    let side = list && (k_side >= 1.0 && k_side >= k_all * 0.9 || k_side >= 1.4);
    if side {
        let face_box = Rect::from_min_max(inner.min, pos2(inner.max.x - list_w - gap, inner.max.y));
        let fr = Rect::from_center_size(face_box.center(), fs * k_side);
        let list = Rect::from_min_max(pos2(face_box.max.x + gap, inner.min.y), inner.max);
        (fr, Some(list))
    } else {
        (Rect::from_center_size(inner.center(), fs * k_all), None)
    }
}

/// The open unit's face for a window `w` x `h` (points), as the room lays it out (the layout tests).
#[cfg(test)]
pub fn unit_face_rect(b: &Block, w: f32, h: f32) -> Rect {
    let (_, body, _) = super::room_rects(Rect::from_min_size(Pos2::ZERO, vec2(w, h)));
    let insp = page_rects(body, false, false, true).insp;
    let base = Rect::from_min_max(
        pos2(insp.min.x, insp.min.y + px(super::inspector::UNIT_TOP - 42.0)),
        insp.max,
    );
    unit_rects(base, b, false).0
}

/// Whether a choice's options all fit a row of segments `w` wide (else the list shows it as a stepper).
fn choice_fits(ctx: &egui::Context, opts: &[&str], w: f32) -> bool {
    let seg = w / opts.len().max(1) as f32 - px(5.0);
    opts.iter()
        .all(|o| text::width(ctx, o, Style::new(9.5, 800, Color32::WHITE)) <= seg)
}

/// The open unit's controls as rows you drag (the same knobs as its face, plus a capture's facts).
pub(super) fn knob_list(
    room: &mut RoomView,
    ui: &Ui,
    st: &mut AppState,
    r: Rect,
    blk: Block,
    hot: Option<usize>,
) {
    let p = ui.painter().clone();
    let th = t();
    let def = blk.def();
    let n = def.front_len().max(1);
    let rh = (r.height() / n as f32).min(px(30.0));
    let label_w = r.width() * 0.3;
    let value_w = r.width() * 0.24;
    let (x0, x1) = (r.min.x + label_w + value_w, r.max.x - px(6.0));
    for k in 0..def.front_len() {
        let kd = def.knobs[k];
        let y = r.min.y + rh * (k as f32 + 0.5);
        let rr = Rect::from_min_max(pos2(r.min.x, y - rh / 2.0), pos2(r.max.x, y + rh / 2.0));
        room.spots.push(stage::Spot {
            rect: rr,
            uid: blk.uid,
            knob: k,
        });
        let resp = interact(ui, rr, ("room-row", blk.uid, k), Sense::click_and_drag());
        let lit = hot == Some(k) || resp.hovered() || resp.dragged();
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if resp.double_clicked() {
            room.rack.set_knob(st, blk.uid, k, kd.def);
            room.rack.board_commit(st);
        } else {
            match kd.unit {
                Unit::Choice(opts) => {
                    if resp.clicked() {
                        // (as a stepper, its left half steps back)
                        let back = !choice_fits(ui.ctx(), opts, x1 - x0)
                            && resp.interact_pointer_pos().is_some_and(|p| p.x < (x0 + x1) / 2.0);
                        let step = if back { -1.0 } else { 1.0 };
                        let v = (blk.v[k].round() + step).rem_euclid(opts.len().max(1) as f32);
                        room.rack.set_knob(st, blk.uid, k, v);
                        room.rack.board_commit(st);
                    }
                }
                _ => {
                    if (resp.dragged() || resp.is_pointer_button_down_on())
                        && let Some(pos) = resp.interact_pointer_pos()
                    {
                        let u = ((pos.x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
                        let v = kd.from_u(u);
                        if (v - blk.v[k]).abs() > 1e-6 {
                            room.rack.set_knob(st, blk.uid, k, v);
                        }
                    }
                    if resp.drag_stopped() || resp.clicked() {
                        room.rack.board_commit(st);
                    }
                }
            }
        }
        let now = room.rack.board_now(st);
        let b = now.index_of(blk.uid).map(|i| now.blocks[i]).unwrap_or(blk);
        // (a control the real unit doesn't have says so, P37.6c)
        let shown = if catalog::is_added(def.id, kd.key) {
            format!("{} \u{b7} added", kd.label)
        } else {
            kd.label.to_string()
        };
        text::draw(
            &p,
            &shown,
            pos2(r.min.x, y),
            Align2::LEFT_CENTER,
            Style::new(12.0, 700, if lit { th.text } else { th.text_2 }),
            Some(label_w - px(4.0)),
        );
        // (a choice shows its value in its own segments or stepper)
        let value = if matches!(kd.unit, Unit::Choice(_)) {
            String::new()
        } else {
            faces::silver::knob_text(&b, k)
        };
        text::draw(
            &p,
            &value,
            pos2(x0 - px(10.0), y),
            Align2::RIGHT_CENTER,
            Style::new(12.0, 800, th.text),
            Some(value_w - px(6.0)),
        );
        if let Unit::Choice(opts) = kd.unit
            && !choice_fits(ui.ctx(), opts, x1 - x0)
        {
            // too many words for a row of segments: a stepper, the value between two arrows
            let tr = Rect::from_min_max(pos2(x0, y - px(9.0)), pos2(x1, y + px(9.0)));
            p.rect_filled(tr, px(9.0), th.screen_hi);
            let ink = if lit { th.accent_ink } else { th.text_2 };
            let cur = opts.get(b.v[k].round() as usize).copied().unwrap_or("");
            let arrow = Style::new(13.0, 800, ink);
            text::draw(
                &p,
                "\u{2039}",
                pos2(tr.min.x + px(9.0), y),
                Align2::CENTER_CENTER,
                arrow,
                None,
            );
            text::draw(
                &p,
                "\u{203a}",
                pos2(tr.max.x - px(9.0), y),
                Align2::CENTER_CENTER,
                arrow,
                None,
            );
            text::draw(
                &p,
                cur,
                tr.center(),
                Align2::CENTER_CENTER,
                Style::new(10.0, 800, th.text),
                Some(tr.width() - px(36.0)),
            );
        } else if let Unit::Choice(opts) = kd.unit {
            let w = (x1 - x0) / opts.len().max(1) as f32;
            for (j, o) in opts.iter().enumerate() {
                let or =
                    Rect::from_min_size(pos2(x0 + w * j as f32, y - px(9.0)), vec2(w - px(3.0), px(18.0)));
                let on = b.v[k].round() as usize == j;
                p.rect_filled(
                    or,
                    px(5.0),
                    if on {
                        th.accent.gamma_multiply(0.25)
                    } else {
                        th.screen_hi
                    },
                );
                text::draw(
                    &p,
                    o,
                    or.center(),
                    Align2::CENTER_CENTER,
                    Style::new(9.5, 800, if on { th.accent_ink } else { th.text_2 }),
                    Some(or.width() - px(2.0)),
                );
            }
        } else {
            let g = Rect::from_min_max(pos2(x0, y - px(3.0)), pos2(x1, y + px(3.0)));
            p.rect_filled(g, px(3.0), th.track);
            let u = kd.to_u(b.v[k]);
            p.rect_filled(
                Rect::from_min_max(g.min, pos2(g.min.x + g.width() * u, g.max.y)),
                px(3.0),
                th.accent.gamma_multiply(if lit { 1.0 } else { 0.8 }),
            );
            let c = pos2(g.min.x + g.width() * u, g.center().y);
            p.circle_filled(c, px(6.0), Color32::from_rgb(240, 240, 236));
            p.circle_stroke(c, px(6.0), Stroke::new(1.0, Color32::from_black_alpha(120)));
        }
    }
}

/// What a song tone plays on, for its row (P38.2, NAM builds): " · NAM" (a capture on), " · MODELLED", and a
/// capture whose file is missing (it plays the model of ours instead).
pub(crate) fn tone_source(b: &Board) -> String {
    if !crate::captures::ON {
        return String::new();
    }
    let nam = b.blocks.iter().filter(|x| x.on && x.def().file).count();
    match (nam, crate::captures::missing_on(b)) {
        (_, 1) => " \u{b7} a capture missing \u{b7} modelled".into(),
        (_, m) if m > 1 => format!(" \u{b7} {m} captures missing \u{b7} modelled"),
        (0, _) => " \u{b7} MODELLED".into(),
        _ => " \u{b7} NAM".into(),
    }
}

/// A bass unit of ours (its id says so, or it's the bass cabs and the octaver).
pub fn is_bass_model(id: &str) -> bool {
    id.contains("bass")
        || matches!(
            id,
            "amp_b15"
                | "cab_8x10"
                | "cab_1x15"
                | "cab_4x10"
                | "cab_2x10"
                | "cab_4x15"
                | "octaver"
                | "env_filter"
        )
}

/// Put a shelf cell in: in place of the unit "Change model" opened it for, else where the + said, else after the
/// open unit. One edit, one undo step (B14).
/// The catalogue's way in to `place`.
pub(super) fn place_entry(room: &mut RoomView, st: &mut AppState, m: Entry, b: &Board) {
    place(room, st, m, b);
}

fn place(room: &mut RoomView, st: &mut AppState, m: Entry, b: &Board) {
    let slot = room.browser.slot.take();
    if let Some(super::browser::Slot::Swap { uid }) = slot {
        match m {
            Entry::Model(model) => {
                let moved = room.rack.change_model(st, uid, model);
                if moved.abs() >= 0.25 {
                    room.say(
                        format!("Level matched: {:+.1} dB", moved),
                        format!(
                            "  \u{b7}  {} plays {} at these settings",
                            MODELS[model].name,
                            if moved < 0.0 { "louder" } else { "quieter" }
                        ),
                    );
                }
            }
            Entry::Capture(id) => {
                let kind = crate::captures::with(|l| l.get(id).map(|i| i.kind));
                let same = b.index_of(uid).is_some_and(|i| {
                    b.blocks[i].def().file
                        && Some(crate::player::board::captures::kind_of(&b.blocks[i])) == kind
                });
                if same {
                    room.rack.set_asset(st, uid, id);
                } else if let Some(i) = b.index_of(uid) {
                    room.rack.remove_block(st, uid);
                    room.rack.add_capture(st, i, id);
                }
            }
        }
        room.typing = None;
        return;
    }
    room.browser.slot = slot;
    let at = room.browser.add_at(b, room.rack.board.sel);
    room.browser.slot = None;
    match m {
        Entry::Capture(id) => room.rack.add_capture(st, at, id),
        Entry::Model(model) => room.rack.add_block(st, at, model),
    }
    room.typing = None;
}

/// Suggested captures: the gear your songs use most, each a link to TONE3000 (your account, your download).
pub(super) fn suggestions(
    room: &mut RoomView,
    ui: &Ui,
    r: Rect,
    inst: qrs_analysis::instrument::Instrument,
    key: Option<String>,
) {
    let p = ui.painter().clone();
    let th = t();
    let (list, covered, _) = crate::captures::suggested_captures(12, inst);
    if list.is_empty() {
        text::draw(
            &p,
            if crate::captures::suggest::SHOWN {
                "Your songs' gear is still being read (or none is known yet): try again in a moment."
            } else {
                "Pick any capture on TONE3000: an amp's Captures, Pick on TONE3000\u{2026}"
            },
            r.left_center(),
            Align2::LEFT_CENTER,
            Style::new(12.0, 600, th.caption),
            None,
        );
        return;
    }
    text::draw(
        &p,
        &format!(
            "The gear your songs use most (these cover {covered} of your songs). A click copies its search words and \
             opens TONE3000's picker (your free account): pick a capture there and quickRS downloads it here.{}",
            if key.is_some() {
                ""
            } else {
                " First a key: a click opens Settings › Tone › NAM captures, which says how."
            }
        ),
        pos2(r.min.x, r.min.y + px(8.0)),
        Align2::LEFT_CENTER,
        Style::new(10.5, 600, th.caption),
        Some(r.width()),
    );
    let cols = ((r.width() / px(300.0)).floor() as usize).clamp(1, 3);
    let cw = r.width() / cols as f32;
    let rh = px(22.0);
    let fits = ((r.height() - px(22.0)) / rh).floor().max(1.0) as usize;
    for (n, s) in list.iter().take(fits * cols).enumerate() {
        let (c, row) = (n / fits, n % fits);
        let y = r.min.y + px(30.0) + row as f32 * rh;
        let x = r.min.x + c as f32 * cw;
        let like = catalog::find(s.unit.skin)
            .map(|m| format!(" (sounds like {})", MODELS[m].name))
            .unwrap_or_default();
        let label = format!(
            "{}{like}  \u{b7}  {} song{}{}",
            s.unit.name,
            s.songs,
            if s.songs == 1 { "" } else { "s" },
            if s.have { "  \u{b7}  in your library" } else { "" }
        );
        // (the same pick as Settings' (P54.16, D315): TONE3000's own picker, the file back by itself; no key yet:
        // Settings › Tone › NAM captures, where the steps are)
        if link(ui, pos2(x, y), ("suggest", n), &label, Align2::LEFT_CENTER, 11.0).clicked() {
            match &key {
                Some(k) => {
                    ui.ctx().copy_text(s.unit.query.to_string());
                    crate::downloads::start(k.clone(), s.unit.kind, Some(s.unit));
                    room.say(
                        format!("TONE3000 is open: search \"{}\" (copied)", s.unit.query),
                        "  \u{b7}  pick one and it downloads here",
                    );
                }
                None => room.want_settings = Some("nam"),
            }
        }
    }
}

// -- song tone explained (mock 2) ----------------------------------------------------------------------------------------

/// One of RS's knobs as the explained card lists it: "Gain 50"; an EQ's band, named by its frequency, in Hz or kHz
/// and dB, "2.2 kHz +8 dB" (P53.6: "2200 8").
pub fn rs_knob_words(k: &str, v: f32) -> String {
    match k.trim().parse::<f32>() {
        Ok(f) if f > 0.0 => {
            let band = if f >= 1000.0 {
                let k = f / 1000.0;
                if (k - k.round()).abs() < 0.05 {
                    format!("{:.0} kHz", k)
                } else {
                    format!("{k:.1} kHz")
                }
            } else {
                format!("{f:.0} Hz")
            };
            if v.round() == 0.0 {
                format!("{band} 0 dB")
            } else {
                format!("{band} {v:+.0} dB")
            }
        }
        _ => format!("{k} {v:.0}"),
    }
}

fn explain(room: &mut RoomView, ui: &Ui, st: &mut AppState, area: Rect, i: usize) {
    let p = ui.painter().clone();
    let th = t();
    let Some(rig) = room.rack.board.rig.clone() else {
        room.rig_ui.explain = None;
        return;
    };
    let Some(slot) = rig.tones.get(i).cloned() else {
        room.rig_ui.explain = None;
        return;
    };
    paint::dim(&p, area, Some(230));
    let panel = area.shrink(px(10.0));
    paint::floating(&p, panel, Some(22.0));
    let close = interact(ui, area, "explain-back", Sense::click());
    let inner = panel.shrink(px(24.0));
    // the head: which tone, where it plays, the other tones, Hear it, Load into my rig
    super::draw::caps(
        &p,
        &format!(
            "SONG TONE  \u{b7}  {}  \u{b7}  {}",
            room.rack.song.title.to_uppercase(),
            room.rack.song.part_name.to_uppercase()
        ),
        pos2(inner.min.x, inner.min.y + px(6.0)),
        10.5,
        th.caption,
        Align2::LEFT_CENTER,
    );
    let end = room.rack.song.btimes.last().copied().unwrap_or(0.0);
    let spans = tone_spans(&rig, end);
    let mmss = |t: f64| format!("{}:{:02}", (t / 60.0) as u32, (t % 60.0) as u32);
    let used: Vec<String> = spans
        .iter()
        .filter(|s| s.2 == i)
        .map(|s| format!("{}-{}", mmss(s.0), mmss(s.1)))
        .collect();
    text::draw(
        &p,
        &format!(
            "{}  \u{b7}  {}",
            slot.label.to_uppercase(),
            if used.is_empty() {
                "the song's base tone".to_string()
            } else {
                format!("used {}", used.join(", "))
            }
        ),
        pos2(inner.min.x, inner.min.y + px(32.0)),
        Align2::LEFT_CENTER,
        Style::new(20.0, 800, th.text),
        Some(inner.width() * 0.55),
    );
    let mut kx = inner.max.x;
    let closer = Rect::from_min_size(pos2(kx - px(30.0), inner.min.y + px(4.0)), Vec2::splat(px(30.0)));
    if widgets::round_button(
        ui,
        closer,
        "explain-close",
        qrs_ui::icons::Icon::XBold,
        11.0,
        widgets::RoundKind::Ivory,
        false,
    )
    .clicked()
    {
        room.rig_ui.explain = None;
        return;
    }
    kx = closer.min.x - px(16.0);
    let lr = link(
        ui,
        pos2(kx, inner.min.y + px(19.0)),
        "explain-load",
        "Load into my rig",
        Align2::RIGHT_CENTER,
        12.0,
    );
    if lr.clicked() {
        let b = slot.board.clone();
        room.rack.board.pick = Some(Pick::Mine);
        room.load(
            st,
            b,
            Default::default(),
            None,
            format!("{} \u{b7} {}", room.rack.song.title, slot.label),
        );
        room.rig_ui.explain = None;
        return;
    }
    let hr = link(
        ui,
        pos2(lr.rect.min.x - px(18.0), inner.min.y + px(19.0)),
        "explain-hear",
        "Hear it",
        Align2::RIGHT_CENTER,
        12.0,
    );
    if hr.clicked() {
        room.rack.board.audition = Some(slot.board.renewed());
        room.rack.board_send(st);
    }
    // RS's chain, slot by slot: what it becomes, what you hear
    let tone = room.rack.song.arr.rig.iter().find(|t| t.key == slot.key).cloned();
    let top = inner.min.y + px(60.0);
    let cols = [
        inner.min.x,
        inner.min.x + inner.width() * 0.36,
        inner.min.x + inner.width() * 0.62,
    ];
    for (c, h) in cols
        .iter()
        .zip(["THE RS CHAIN", "BECOMES", "WHAT YOU HEAR \u{b7} CLICK TO OPEN"])
    {
        super::draw::caps(&p, h, pos2(*c, top), 10.0, th.caption, Align2::LEFT_CENTER);
    }
    let rh = px(46.0);
    let mut y = top + px(14.0);
    let board_now = slot.board.clone();
    if let Some(tone) = &tone {
        for g in &tone.gear {
            if y + rh > inner.max.y - px(120.0) {
                break;
            }
            let rr = Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), rh - px(6.0)));
            paint::inset(&p, rr, Some(px(9.0)), 1.0, paint::Fill::Base);
            let slot_name = slot_words(&g.slot);
            let knobs = g
                .knobs
                .iter()
                .take(4)
                .map(|(k, v)| rs_knob_words(k, *v))
                .collect::<Vec<_>>()
                .join(" \u{b7} ");
            // (a friendly name, never RS's raw id: the real unit with brands on (D42/D58), else the model of
            // ours it becomes, else what kind of slot it is)
            let ours = qrs_audio::board::rs_gear::blocks_for(g, tone)
                .and_then(|v| v.first().map(|b| b.def().name.to_string()));
            let gear_name = if catalog::SHOW_BRANDS {
                qrs_audio::board::rs_gear::real_gear(&g.key)
                    .map(str::to_string)
                    .or_else(|| ours.clone())
                    .unwrap_or_else(|| slot_name.to_string())
            } else {
                ours.unwrap_or_else(|| slot_name.to_string())
            };
            super::draw::caps(
                &p,
                &slot_name.to_uppercase(),
                pos2(cols[0] + px(12.0), rr.min.y + px(11.0)),
                8.5,
                th.caption,
                Align2::LEFT_CENTER,
            );
            text::draw(
                &p,
                &format!(
                    "{gear_name}{}{knobs}",
                    if knobs.is_empty() { "" } else { " \u{b7} " }
                ),
                pos2(cols[0] + px(12.0), rr.min.y + px(27.0)),
                Align2::LEFT_CENTER,
                Style::new(11.0, 600, th.text),
                Some(cols[1] - cols[0] - px(20.0)),
            );
            let ours = board::rs_gear::blocks_for(g, tone).unwrap_or_default();
            let becomes = if ours.is_empty() {
                // (only an acoustic or bass part's DI and PA land here: an electric one gets an amp and cab, D141)
                "flat on purpose (a DI or PA, as the song has it)".to_string()
            } else {
                ours.iter()
                    .map(|b| b.def().kind.label())
                    .collect::<Vec<_>>()
                    .join(" + ")
            };
            text::draw(
                &p,
                &format!("{becomes} \u{2192}"),
                pos2(cols[1], rr.center().y),
                Align2::LEFT_CENTER,
                Style::new(11.5, 700, th.text_2),
                Some(cols[2] - cols[1] - px(12.0)),
            );
            // what plays: the song board's block for it (a capture when the song uses NAM)
            // (P38.2: a NAM board keeps our unit, off, beside its capture: the one that's on is what you hear)
            let heard = ours.first().and_then(|o| {
                let same = |x: &&Block| x.model == o.model;
                let file = |x: &&Block| x.def().file && x.def().kind == o.def().kind;
                let bs = &board_now.blocks;
                bs.iter()
                    .filter(|x| x.on)
                    .find(same)
                    .or_else(|| bs.iter().filter(|x| x.on).find(file))
                    .or_else(|| bs.iter().find(same))
                    .or_else(|| bs.iter().find(file))
                    .copied()
            });
            if let Some(h) = heard {
                let (nm, how) = if h.def().file {
                    (
                        crate::player::board::Rack::file_name(&h)
                            .map(|n| short_capture_name(&n))
                            .unwrap_or_default(),
                        // (P41.1, D164: why this capture)
                        crate::captures::auto::why_of(&slot.key, h.asset)
                            .map(|w| format!("NAM capture: {w}"))
                            .unwrap_or_else(|| "NAM capture, picked for this gear".to_string()),
                    )
                } else {
                    (
                        h.def().name.to_string(),
                        if g.slot == "Amp" {
                            "model, knobs from the song".into()
                        } else {
                            "model, settings from the song".into()
                        },
                    )
                };
                let hr = Rect::from_min_max(pos2(cols[2], rr.min.y), rr.max);
                let resp = interact(ui, hr, ("explain-open", h.uid), Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    p.rect_stroke(rr, px(9.0), Stroke::new(1.2, th.accent), egui::StrokeKind::Inside);
                }
                text::draw(
                    &p,
                    &nm,
                    pos2(cols[2], rr.min.y + px(13.0)),
                    Align2::LEFT_CENTER,
                    Style::new(12.5, 800, th.text),
                    Some(inner.max.x - cols[2] - px(30.0)),
                );
                text::draw(
                    &p,
                    &how,
                    pos2(cols[2], rr.min.y + px(29.0)),
                    Align2::LEFT_CENTER,
                    Style::new(10.0, 600, th.caption),
                    None,
                );
                text::draw(
                    &p,
                    "\u{203a}",
                    pos2(rr.max.x - px(14.0), rr.center().y),
                    Align2::RIGHT_CENTER,
                    Style::new(14.0, 800, th.accent_ink),
                    None,
                );
                if resp.clicked() {
                    room.rack.board.pick = Some(Pick::Tone(i));
                    room.rack.board.sel = Some(h.uid);
                    room.rig_ui.explain = None;
                    return;
                }
            }
            y += rh;
        }
        text::draw(
            &p,
            &format!(
                "Volume: RS tone level {:+.0} dB \u{2192} sound level {:+.1} dB (matched by loudness). Swap any unit for a model or a capture; Reset to song puts RS's mapping back.",
                tone.volume_db, board_now.level_db
            ),
            pos2(inner.min.x, y + px(10.0)),
            Align2::LEFT_CENTER,
            Style::new(10.5, 600, th.caption),
            Some(inner.width()),
        );
    }
    // where the tones play, and follow / hold / always my sound
    let ty = inner.max.y - px(84.0);
    super::draw::caps(
        &p,
        "WHERE THIS SONG'S TONES PLAY",
        pos2(inner.min.x, ty),
        10.0,
        th.caption,
        Align2::LEFT_CENTER,
    );
    let bar = Rect::from_min_size(pos2(inner.min.x, ty + px(12.0)), vec2(inner.width(), px(26.0)));
    let total = spans.last().map(|s| s.1).unwrap_or(1.0).max(1.0);
    for s in &spans {
        let x0 = bar.min.x + bar.width() * (s.0 / total) as f32;
        let x1 = bar.min.x + bar.width() * (s.1 / total) as f32;
        let sr = Rect::from_min_max(pos2(x0, bar.min.y), pos2(x1.max(x0 + 2.0), bar.max.y));
        let col = Color32::from_rgb(
            super::rigs::SCENE_COLOURS[s.2 % 4][0],
            super::rigs::SCENE_COLOURS[s.2 % 4][1],
            super::rigs::SCENE_COLOURS[s.2 % 4][2],
        );
        p.rect_filled(
            sr.shrink(1.0),
            px(4.0),
            if s.2 == i { col } else { col.gamma_multiply(0.45) },
        );
        if sr.width() > px(50.0) {
            text::caps(
                &p,
                &rig.tones
                    .get(s.2)
                    .map(|t| t.label.to_uppercase())
                    .unwrap_or_default(),
                sr.center(),
                9.0,
                Color32::BLACK,
                Align2::CENTER_CENTER,
                Some(sr.width() - px(4.0)),
            );
        }
    }
    let ky = bar.max.y + px(22.0);
    let follow = crate::pedalboard::follow(&st.config) && room.rack.board.pick.is_none();
    let opts = [
        ("Follow the song".to_string(), follow),
        (
            format!("Hold {}", slot.label.to_uppercase()),
            room.rack.board.pick == Some(Pick::Tone(i)),
        ),
        (
            "Always my rig".to_string(),
            room.rack.board.pick == Some(Pick::Mine),
        ),
    ];
    let mut x = inner.min.x;
    for (n, (l, on)) in opts.iter().enumerate() {
        let w = super::draw::chip_w(ui.ctx(), l, true, 11.5) + px(8.0);
        let cr = Rect::from_min_size(pos2(x, ky - px(13.0)), vec2(w, px(26.0)));
        x = cr.max.x + px(8.0);
        if super::draw::chip(ui, cr, ("explain-follow", n), l, None, *on, 11.5).clicked() {
            match n {
                0 => {
                    crate::pedalboard::set_follow(&mut st.config, true);
                    crate::pedalboard::set_always_mine(&mut st.config, false);
                    st.save_config();
                    room.rack.board.pick = None;
                }
                1 => {
                    crate::pedalboard::set_always_mine(&mut st.config, false);
                    st.save_config();
                    room.rack.board.pick = Some(Pick::Tone(i));
                }
                // (P41.1: on every song, until you follow a song again)
                _ => {
                    crate::pedalboard::set_always_mine(&mut st.config, true);
                    st.save_config();
                    room.rack.board.pick = Some(Pick::Mine);
                }
            }
        }
    }
    text::draw(
        &p,
        "Edits to a song tone are kept for this song only (\"yours\"); Reset to song puts RS's back.",
        pos2(x + px(12.0), ky),
        Align2::LEFT_CENTER,
        Style::new(10.5, 600, th.caption),
        Some(inner.max.x - x - px(12.0)),
    );
    if close.clicked()
        && let Some(pos) = close.interact_pointer_pos()
        && !panel.contains(pos)
    {
        room.rig_ui.explain = None;
    }
}

/// Where each tone plays: (from, to, tone), the song's base tone from the start until its first change.
pub fn tone_spans(rig: &crate::pedalboard::SongRig, end: f64) -> Vec<(f64, f64, usize)> {
    let mut changes = rig.changes.clone();
    if changes.first().is_none_or(|c| c.0 > 0.0) {
        changes.insert(0, (0.0, rig.base));
    }
    changes
        .iter()
        .enumerate()
        .map(|(n, c)| (c.0, changes.get(n + 1).map(|x| x.0).unwrap_or(end.max(c.0)), c.1))
        .collect()
}

fn slot_words(slot: &str) -> &'static str {
    match slot {
        "PrePedal1" => "Pre pedal 1",
        "PrePedal2" => "Pre pedal 2",
        "PrePedal3" => "Pre pedal 3",
        "Amp" => "Amp",
        "PostPedal1" => "Post pedal 1",
        "PostPedal2" => "Post pedal 2",
        "PostPedal3" => "Post pedal 3",
        "Cabinet" => "Cabinet",
        "Rack1" => "Rack 1",
        "Rack2" => "Rack 2",
        "Rack3" => "Rack 3",
        _ => "Gear",
    }
}

/// The wheel over a quick control.
pub fn wheel(room: &mut RoomView, st: &mut AppState, pos: Pos2, notches: f32, shift: bool) -> bool {
    let Some(&(_, n)) = room.rig_ui.qspots.iter().rev().find(|s| s.0.contains(pos)) else {
        return false;
    };
    let b = room.rack.board_now(st);
    let qs = quick_map(&b);
    let Some(q) = qs.get(n) else { return false };
    let Some(u) = quick_u(&b, q) else { return false };
    set_quick(room, st, q, u + notches * if shift { 0.005 } else { 0.025 });
    room.wheel_at = Some(std::time::Instant::now());
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(ids: &[&str]) -> Board {
        Board::new(ids.iter().map(|id| Block::of(id).unwrap()).collect())
    }

    #[test]
    fn each_quick_control_names_the_knob_it_turns() {
        let b = board(&["green", "amp_crunch", "cab_4x12", "analog_delay", "spring"]);
        let q = quick_map(&b);
        let labels: Vec<&str> = q.iter().map(|x| x.label).collect();
        assert_eq!(
            labels,
            ["Drive", "Bass", "Middle", "Treble", "Effects mix", "Level"]
        );
        let amp = b.blocks[1];
        assert_eq!(
            q[0].target,
            Target::Knobs(vec![(amp.uid, amp.def().knob_index("gain").unwrap())])
        );
        assert!(q[0].says.contains(amp.def().name), "{}", q[0].says);
        match &q[4].target {
            Target::Knobs(v) => assert_eq!(v.len(), 2, "both the delay's and the reverb's mix"),
            t => panic!("{t:?}"),
        }
        assert_eq!(q[5].target, Target::Level);
        // each caption names the real knob it turns (P54.24: "GAIN" over "volume" read as a mistake)
        assert_eq!(quick_caption(&q[0]), format!("on {}: Gain", amp.def().name));
        assert_eq!(quick_caption(&q[4]), "mix of 2 effects");
        assert_eq!(quick_caption(&q[5]), "the rig's level");
        // an amp with no gain knob: Drive turns its Volume, and says so
        let clean = board(&["amp_clean", "cab_2x12"]);
        let qc = quick_map(&clean);
        let cap = quick_caption(&qc[0]);
        assert!(cap.starts_with("on ") && cap.contains(':'), "{cap}");
        // a capture's gain is its Input; nothing for a tone knob it doesn't have
        let n = board(&["amp_nam", "cab_ir"]);
        let qn = quick_map(&n);
        let input = n.blocks[0].def().knob_index("input").unwrap();
        assert_eq!(qn[0].target, Target::Knobs(vec![(n.blocks[0].uid, input)]));
        if n.blocks[0].def().knob_index("bass").is_none() {
            assert_eq!(qn[1].target, Target::None);
        }
        assert_eq!(qn[4].target, Target::None);
    }

    #[test]
    fn every_model_is_in_the_gear_tab() {
        // (P54.24: the shelf is gone; every model of ours is a card of the browser's Gear tab, in its group)
        let all = super::super::catalogue::entries(&super::super::catalogue::Cat::new(false));
        let cards: Vec<Entry> = all.iter().flat_map(|g| g.1.iter().copied()).collect();
        for (m, d) in MODELS.iter().enumerate() {
            if !d.file {
                assert!(cards.contains(&Entry::Model(m)), "{}", d.id);
            }
        }
    }

    #[test]
    fn the_base_tone_plays_from_the_start() {
        let rig = crate::pedalboard::SongRig {
            sid: String::new(),
            part: String::new(),
            tones: Vec::new(),
            changes: vec![(151.0, 1), (181.0, 0), (234.0, 1)],
            base: 1,
        };
        let s = tone_spans(&rig, 245.0);
        assert_eq!(
            s,
            vec![
                (0.0, 151.0, 1),
                (151.0, 181.0, 1),
                (181.0, 234.0, 0),
                (234.0, 245.0, 1)
            ]
        );
    }

    #[test]
    fn the_modeller_banner_asks_once_and_each_answer_sticks() {
        let dir = std::env::temp_dir().join(format!("qrs-banner-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        let _ = std::fs::write(&path, "{}");
        let mut cfg = qrs_library::Config::load(&path);
        let (id, name) = ("Asio:NUX Audio", "NUX Audio");
        assert!(banner_wanted(&cfg, id, name), "a NUX asks");
        assert!(
            !banner_wanted(&cfg, "Wasapi:Focusrite", "Focusrite USB"),
            "a dry interface doesn't"
        );
        // Yes: taken as dry, never asked again
        let mut yes = cfg.clone();
        answer_banner(&mut yes, id, Answer::Yes);
        assert_eq!(crate::calibrate::load(&yes, id).kind, crate::calibrate::Kind::Dry);
        assert!(!banner_wanted(&yes, id, name));
        // No: a modeller for good (songs play it as it is), never asked again
        let mut no = cfg.clone();
        answer_banner(&mut no, id, Answer::No);
        assert_eq!(
            crate::calibrate::load(&no, id).kind,
            crate::calibrate::Kind::Modeller
        );
        assert!(crate::calibrate::is_modeller_input(&no, id, name));
        assert!(!banner_wanted(&no, id, name));
        // the ×: nothing changed but the asking
        answer_banner(&mut cfg, id, Answer::Hide);
        assert_eq!(
            crate::calibrate::load(&cfg, id).kind,
            crate::calibrate::Kind::Auto
        );
        assert!(!banner_wanted(&cfg, id, name));
        // (another input is asked on its own)
        assert!(banner_wanted(&cfg, "Wasapi:Line (NUX Audio)", "Line (NUX Audio)"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_goal_row_turns_the_right_knobs() {
        let b = board(&["green", "amp_crunch", "cab_4x12", "spring"]);
        let (drive, amp, cab, verb) = (b.blocks[0], b.blocks[1], b.blocks[2], b.blocks[3]);
        let k = |x: &Block, key: &str| x.def().knob_index(key).unwrap();
        let moved = |g: Goal| -> Vec<(u32, usize, f32)> {
            goal_nudges(&b, g)
                .iter()
                .map(|n| (n.uid, n.knob, n.to - n.from))
                .collect()
        };
        // more crunch: the amp's gain up (the pedal left alone while there's an amp)
        let m = moved(Goal::MoreCrunch);
        assert_eq!(m.len(), 1, "{m:?}");
        assert_eq!((m[0].0, m[0].1), (amp.uid, k(&amp, "gain")));
        assert!(m[0].2 > 0.0);
        // cleaner: the amp's gain and the pedal's drive down
        let m = moved(Goal::Cleaner);
        assert!(
            m.iter()
                .any(|x| (x.0, x.1) == (amp.uid, k(&amp, "gain")) && x.2 < 0.0),
            "{m:?}"
        );
        assert!(
            m.iter()
                .any(|x| (x.0, x.1) == (drive.uid, k(&drive, "drive")) && x.2 < 0.0),
            "{m:?}"
        );
        // less harsh: the treble (and a presence, if the amp has one) down
        let m = moved(Goal::LessHarsh);
        assert!(
            m.iter()
                .any(|x| (x.0, x.1) == (amp.uid, k(&amp, "treble")) && x.2 < 0.0),
            "{m:?}"
        );
        assert!(m.iter().all(|x| x.2 < 0.0));
        // bigger: the bass up, the cab's mic closer
        let m = moved(Goal::Bigger);
        assert!(
            m.iter()
                .any(|x| (x.0, x.1) == (amp.uid, k(&amp, "bass")) && x.2 > 0.0),
            "{m:?}"
        );
        if let Some(dk) = cab.def().knob_index("distance") {
            assert!(
                m.iter().any(|x| (x.0, x.1) == (cab.uid, dk) && x.2 < 0.0),
                "{m:?}"
            );
        }
        // more space: the reverb's mix up
        let m = moved(Goal::MoreSpace);
        assert_eq!(
            m.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>(),
            vec![(verb.uid, k(&verb, "mix"))]
        );
        // nothing to make space with: empty (the room adds a reverb then)
        assert!(goal_nudges(&board(&["green", "amp_crunch", "cab_4x12"]), Goal::MoreSpace).is_empty());
        // at the end of its turn, a knob isn't "moved"
        let maxed = Board::new(vec![Block::of("amp_crunch").unwrap().with("gain", 10.0)]);
        assert!(goal_nudges(&maxed, Goal::MoreCrunch).is_empty());
        // and what moved is said by the knob's name and values
        let n = goal_nudges(&b, Goal::MoreCrunch)[0];
        let w = nudge_words(&b, &n);
        assert!(
            w.starts_with(&format!("{} gain ", amp.def().name)) && w.contains('\u{2192}'),
            "{w}"
        );
    }

    #[test]
    fn effects_count_an_amps_own_reverb_and_trem() {
        // (the Twin's spring is an effect to a player: the Effects knob turns it)
        let b = board(&["amp_clean", "cab_2x12"]);
        let q = quick_map(&b);
        let amp = b.blocks[0];
        assert_eq!(
            q[4].target,
            Target::Knobs(vec![(amp.uid, amp.def().knob_index("reverb").unwrap())])
        );
        // the trem counts while it's on
        let mut b2 = b.clone();
        let ik = amp.def().knob_index("intensity").unwrap();
        b2.blocks[0].v[ik] = 5.0;
        match &quick_map(&b2)[4].target {
            Target::Knobs(v) => assert_eq!(v.len(), 2),
            t => panic!("{t:?}"),
        }
    }

    #[test]
    fn capture_names_are_short() {
        assert_eq!(
            short_capture_name("1976 Fender Deluxe Reverb \u{b7} edge SFDR Sweet Spot V4 T5 B5"),
            "Fender Deluxe Reverb \u{b7} edge of breakup"
        );
        assert_eq!(
            short_capture_name("AMPEG SVT-CL \u{b7} crunch SANS HAIRY DRIVE"),
            "AMPEG SVT-CL \u{b7} crunch"
        );
        assert_eq!(
            short_capture_name("Jekyll & Hyde - TONE3000 pack (v2)"),
            "Jekyll & Hyde"
        );
        assert_eq!(short_capture_name("SVT-CL"), "SVT-CL");
        assert!(
            short_capture_name("A very long capture name without any separators at all")
                .chars()
                .count()
                <= 40
        );
    }

    #[test]
    fn the_effects_knob_moves_each_effect_from_where_it_is() {
        // (P53.6: a drag set a 35% delay and a 20% reverb to the same place)
        let to = quick_spread(&[0.35, 0.20], 0.375);
        assert!(
            (to[0] - 0.45).abs() < 1e-5 && (to[1] - 0.30).abs() < 1e-5,
            "{to:?}"
        );
        assert_eq!(quick_spread(&[0.9, 0.5], 1.0), vec![1.0, 0.8]);
        assert!(quick_spread(&[], 0.5).is_empty());
    }

    #[test]
    fn quick_knobs_leave_room_for_their_names_and_captions() {
        // (the name over a knob, r + 28; its captions under it, r + 44 + 12 a line more; 4 apart)
        for rh in [100.0f32, 115.0, 140.0, 200.0] {
            for lines in 1..=2 {
                let r = quick_radius(rh, 200.0, lines);
                let need = 2.0 * r + px(28.0) + px(44.0) + px(12.0) * (lines - 1) as f32 + px(4.0);
                assert!(
                    need <= rh + 0.01 || r == px(12.0),
                    "rh {rh}, {lines} lines: r {r}"
                );
            }
        }
        assert_eq!(quick_radius(400.0, 400.0, 1), px(26.0));
        // a row too short for its captions at the smallest knob drops them, and then the value fits (P54.15)
        for rh in [82.0f32, 90.0, 100.0] {
            let lines = quick_lines(rh, 1);
            let r = quick_radius(rh, 200.0, lines);
            let under = if lines == 0 { 30.0 } else { 44.0 };
            assert!(
                2.0 * r + px(28.0) + px(under) + px(4.0) <= rh + 0.01,
                "rh {rh}: {lines} lines, r {r}"
            );
        }
    }

    #[test]
    fn rs_eq_bands_read_in_hz_and_db() {
        assert_eq!(rs_knob_words("2200", 0.0), "2.2 kHz 0 dB");
        assert_eq!(rs_knob_words("5700", 8.0), "5.7 kHz +8 dB");
        assert_eq!(rs_knob_words("63", 4.0), "63 Hz +4 dB");
        assert_eq!(rs_knob_words("1000", -3.0), "1 kHz -3 dB");
        assert_eq!(rs_knob_words("Gain", 50.0), "Gain 50");
    }

    #[test]
    fn a_capture_with_no_file_keeps_its_face_above_its_line() {
        // (P53.6: "No capture loaded..." sits at the card's foot - 44; the face ran under it)
        let blk = Block::of("amp_nam").unwrap();
        assert!(faces::silver::missing(&blk));
        let r = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 420.0));
        let (fr, _) = unit_rects(r, &blk, false);
        assert!(fr.max.y <= r.max.y - px(52.0), "{fr:?}");
    }
}
