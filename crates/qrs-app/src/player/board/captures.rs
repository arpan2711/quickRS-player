//! NAM captures and IR cabs on the board (P31.4, D80): one amp plays, the others are off, the cabs follow; the key that
//! asks for a block's capture; and the captures in the amp room's gear (`page`: your files, add some from disk, pick one
//! on TONE3000). Shared by the player's Rig card and the amp room (both are a `Rack`).

use qrs_audio::board::{Block, Board, Kind};

use super::Rack;
use super::change::To;
use crate::captures::{self, Kind as CKind};
use crate::state::AppState;

pub(crate) mod page;
pub use page::Dialog;
pub(crate) use page::{MORE, Room, facts_of};

/// The block is the file unit `id`.
fn is_file(b: &Block, id: &str) -> bool {
    b.def().id == id
}

/// The kind of capture a file block plays.
pub(crate) fn kind_of(b: &Block) -> CKind {
    match b.def().id {
        "cab_ir" => CKind::Ir,
        "pedal_nam" => CKind::Pedal,
        _ => CKind::Nam,
    }
}

/// The model of ours a capture stands in for (its library skin).
pub(crate) fn skin_of(asset: u32) -> Option<String> {
    captures::with(|l| l.get(asset).and_then(|i| i.skin.clone()))
}

/// Whether a capture has its cab in it: the library's word (TONE3000's gear tag) first, then the file's.
pub(crate) fn has_cab(asset: u32) -> Option<bool> {
    captures::with(|l| l.get(asset).and_then(|i| i.cab))
        .or_else(|| qrs_audio::board::nam::capture_info(asset).and_then(|i| i.includes_cab))
}

/// The board's IR cabs, in order.
fn irs(b: &Board) -> Vec<usize> {
    (0..b.blocks.len())
        .filter(|&j| is_file(&b.blocks[j], "cab_ir"))
        .collect()
}

/// The IR cab `uid` plays together with, when both are on with a file each (`qrs_audio::board::pair_cmds`).
pub(crate) fn pair_of(b: &Board, uid: u32) -> Option<Block> {
    let on: Vec<Block> = irs(b)
        .into_iter()
        .map(|j| b.blocks[j])
        .filter(|x| x.on && x.asset != 0)
        .collect();
    on.iter().find(|x| x.uid == uid)?;
    on.into_iter().find(|x| x.uid != uid)
}

/// What an edit did to the cabs, for the toast's tail: `uid` plays together with another, or put one off.
pub(crate) fn cab_words(before: &Board, now: &Board, uid: u32) -> Option<String> {
    let name = |x: &Block| Rack::file_name(x).unwrap_or_else(|| x.def().shown_name());
    now.index_of(uid)
        .filter(|&i| now.blocks[i].def().kind == Kind::Cab)?;
    let off = before.blocks.iter().find(|x| {
        x.on && x.uid != uid
            && x.def().kind == Kind::Cab
            && now.index_of(x.uid).is_some_and(|i| !now.blocks[i].on)
    });
    let mate = pair_of(now, uid).filter(|m| pair_of(before, uid).map(|x| x.uid) != Some(m.uid));
    match (mate, off) {
        (Some(m), None) => Some(format!("together with {}", name(&m))),
        (Some(m), Some(o)) => Some(format!("together with {}; {} is off", name(&m), name(o))),
        (None, Some(o)) => Some(format!("{} is off", name(o))),
        (None, None) => None,
    }
}

/// `engage`, remembering in `pair` the two IR cabs an amp of ours put off: the NAM capture put back plays through both
/// again. (Switching a cab yourself forgets them.)
pub(crate) fn engage_keeping(b: &mut Board, uid: u32, pair: &mut Vec<u32>) {
    let on = |b: &Board| -> Vec<u32> {
        irs(b)
            .into_iter()
            .map(|j| b.blocks[j])
            .filter(|x| x.on)
            .map(|x| x.uid)
            .collect()
    };
    let was = on(b);
    engage(b, uid, has_cab);
    let Some(blk) = b.index_of(uid).map(|i| b.blocks[i]) else {
        return;
    };
    if blk.def().kind == Kind::Cab {
        pair.clear();
    } else if was.len() == 2 {
        *pair = was;
    } else if blk.on
        && is_file(&blk, "amp_nam")
        && on(b).iter().any(|u| pair.contains(u))
        && pair.iter().all(|u| b.index_of(*u).is_some())
    {
        for x in b.blocks.iter_mut().filter(|x| pair.contains(&x.uid)) {
            x.on = true;
        }
    }
}

/// Block `uid` is on: the other amps go off (one amp plays), and the cabs follow it. A NAM capture with its cab in
/// it plays with no cab; one without plays into the IR cabs that are on, else the board's first, else into our cab. One
/// of our amps plays into our cab (the IRs are off). A cab of ours switched on is the only cab on; an IR cab switched
/// on plays together with one other (P62.22: two at most, the nearest stays).
pub fn engage(b: &mut Board, uid: u32, cab_of: impl Fn(u32) -> Option<bool>) {
    engage_with(b, uid, cab_of, skin_of)
}

/// The half of `engage` that is about amps and cabs: the pedals stay as they are (changing one piece changes no other).
pub(crate) fn cabs_follow(b: &mut Board, uid: u32, cab_of: impl Fn(u32) -> Option<bool>) {
    let Some(i) = b.index_of(uid) else { return };
    let blk = b.blocks[i];
    if !blk.on {
        return;
    }
    match blk.def().kind {
        Kind::Amp => {
            for (j, o) in b.blocks.iter_mut().enumerate() {
                if j != i && o.def().kind == Kind::Amp {
                    o.on = false;
                }
            }
            let nam = is_file(&blk, "amp_nam");
            let irs = irs(b);
            let ours: Vec<usize> = (0..b.blocks.len())
                .filter(|&j| b.blocks[j].def().kind == Kind::Cab && !is_file(&b.blocks[j], "cab_ir"))
                .collect();
            let set = |b: &mut Board, ir_on: bool, ours_on: bool| {
                // (two that are on stay on together; the first one, with none on)
                let mut on: Vec<usize> = irs.iter().copied().filter(|&k| b.blocks[k].on).take(2).collect();
                if on.is_empty() {
                    on.extend(irs.first());
                }
                for &k in &irs {
                    b.blocks[k].on = ir_on && on.contains(&k);
                }
                // (our cabs: the first one on, if any should be and none is)
                if ours_on {
                    if !ours.iter().any(|&k| b.blocks[k].on)
                        && let Some(&k) = ours.first()
                    {
                        b.blocks[k].on = true;
                    }
                } else {
                    for &k in &ours {
                        b.blocks[k].on = false;
                    }
                }
            };
            match (nam, cab_of(blk.asset)) {
                (true, Some(true)) => set(b, false, false),
                (true, _) if !irs.is_empty() => set(b, true, false),
                (true, _) => set(b, false, true),
                // (no cab of ours on the board: an IR is a cab, and an amp needs one)
                (false, _) if ours.is_empty() => set(b, true, false),
                (false, _) => set(b, false, true),
            }
        }
        Kind::Cab => {
            let mate = irs(b)
                .into_iter()
                .filter(|&j| is_file(&blk, "cab_ir") && j != i && b.blocks[j].on)
                .min_by_key(|&j| j.abs_diff(i));
            for (j, o) in b.blocks.iter_mut().enumerate() {
                if j != i && Some(j) != mate && o.def().kind == Kind::Cab {
                    o.on = false;
                }
            }
        }
        _ => {}
    }
}

/// `engage`, with where the skins come from (tests). A NAM pedal swaps only with its pair: the drive of ours it
/// stands in for (its skin). The user's other drives keep the on/off they were given (B10).
pub fn engage_with(
    b: &mut Board,
    uid: u32,
    cab_of: impl Fn(u32) -> Option<bool>,
    skin: impl Fn(u32) -> Option<String>,
) {
    cabs_follow(b, uid, cab_of);
    let amp = b.index_of(uid).map(|i| b.blocks[i]);
    let Some(blk) = amp.filter(|x| x.on && x.def().kind == Kind::Amp) else {
        return;
    };
    let nam = is_file(&blk, "amp_nam");
    // a board with a NAM pedal: it plays with the NAM amp, our drives with ours (so the two rigs compare)
    let pairs: Vec<String> = b
        .blocks
        .iter()
        .filter(|x| is_file(x, "pedal_nam"))
        .filter_map(|x| skin(x.asset))
        .collect();
    // (P38.2: and the drive of ours right after a NAM pedal, the unit a song's NAM board kept beside it)
    let beside: Vec<u32> = b
        .blocks
        .windows(2)
        .filter(|w| is_file(&w[0], "pedal_nam") && matches!(w[1].def().kind, Kind::Drive | Kind::Fuzz))
        .map(|w| w[1].uid)
        .collect();
    if b.blocks.iter().any(|x| is_file(x, "pedal_nam")) {
        for o in b.blocks.iter_mut() {
            if is_file(o, "pedal_nam") {
                o.on = nam;
            } else if matches!(o.def().kind, Kind::Drive | Kind::Fuzz)
                && (pairs.iter().any(|p| p == o.def().id) || beside.contains(&o.uid))
            {
                o.on = !nam;
            }
        }
    }
}

/// The capture `uid` came with the IR `ir`: put in after it when the rig has no IR cab. One of yours is never written over
/// (P63: `own_ir` says so, and the page offers it); an IR unit with nothing in it is filled.
pub(crate) fn with_ir(b: &mut Board, uid: u32, ir: u32) {
    if let Some(k) = b.blocks.iter().position(|c| is_file(c, "cab_ir")) {
        if b.blocks[k].asset == 0 {
            b.blocks[k].set_asset(ir);
        }
        return;
    }
    let Some(i) = b.index_of(uid) else { return };
    if b.blocks.len() >= qrs_audio::board::MAX_BLOCKS {
        return;
    }
    if let Some(mut cab) = Block::of("cab_ir") {
        cab.set_asset(ir);
        cab.on = false;
        b.blocks.insert(i + 1, cab);
    }
}

/// The IR the capture `uid` came with, while it's nowhere on the board: the page offers it (`Rack::use_own_ir`).
pub(crate) fn own_ir(b: &Board, uid: u32) -> Option<u32> {
    let x = &b.blocks[b.index_of(uid)?];
    let ir = captures::with(|l| l.get(x.asset).and_then(|i| i.ir)).filter(|_| x.def().file)?;
    (!b.blocks.iter().any(|c| is_file(c, "cab_ir") && c.asset == ir)).then_some(ir)
}

/// The capture a block plays: its Gain steps through its unit's captures, so it may be another than the one it was given
/// (its name and the list said that one while the other was heard).
pub(crate) fn heard_asset(b: &Block) -> u32 {
    match b.get("gain").filter(|_| b.def().file) {
        Some(g) => qrs_audio::board::nam::ladder_pick(b.asset, g),
        None => b.asset,
    }
}

impl Rack {
    /// Put a capture (or IR) on a block, switched on: `change_piece`, said.
    pub(crate) fn set_asset(&mut self, st: &mut AppState, uid: u32, asset: u32) {
        let before = self.board_now(st);
        self.swap_piece(st, uid, To::Capture(asset), true);
        if let Some(n) = captures::name_of(asset) {
            let tail = cab_words(&before, &self.board_now(st), uid)
                .map_or(String::new(), |w| format!("  \u{b7}  {w}"));
            self.say(format!("Playing {n}"), tail);
        }
    }

    /// The name a file block shows: its capture's (or "No capture yet").
    pub(crate) fn file_name(blk: &Block) -> Option<String> {
        if !blk.def().file {
            return None;
        }
        Some(match captures::name_of(heard_asset(blk)) {
            Some(n) => n,
            None if blk.asset == 0 => "No file chosen yet".into(),
            None if blk.def().kind == Kind::Cab => "Missing cab IR".into(),
            None => "Missing capture".into(),
        })
    }

    /// A file block asks for its capture: the amp room's gear has them (the Rig card opens the room).
    pub(crate) fn choose_file(&mut self, blk: Block) {
        self.board.choose = Some(blk.uid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_audio::board::catalog;

    pub(super) fn board(ids: &[(&str, bool)]) -> Board {
        Board::new(
            ids.iter()
                .map(|(id, on)| {
                    let mut b = Block::of(id).unwrap();
                    b.on = *on;
                    b
                })
                .collect(),
        )
    }

    pub(super) fn ons(b: &Board) -> Vec<bool> {
        b.blocks.iter().map(|x| x.on).collect()
    }

    #[test]
    fn one_amp_plays_and_the_cabs_follow() {
        let ours = catalog::of_kind(Kind::Amp).next().unwrap().1.id;
        let cab = catalog::of_kind(Kind::Cab).next().unwrap().1.id;
        // our amp and cab, a capture without its cab, an IR
        let mut b = board(&[(ours, true), (cab, true), ("amp_nam", true), ("cab_ir", false)]);
        let nam = b.blocks[2].uid;
        engage(&mut b, nam, |_| Some(false));
        assert_eq!(
            ons(&b),
            [false, false, true, true],
            "the capture plays into the IR"
        );
        // our amp back: our cab, not the IR
        b.blocks[0].on = true;
        let uid = b.blocks[0].uid;
        engage(&mut b, uid, |_| None);
        assert_eq!(ons(&b), [true, true, false, false]);
        // a capture with its cab: no cab at all
        let mut b = board(&[(ours, true), (cab, true), ("amp_nam", true)]);
        let nam = b.blocks[2].uid;
        engage(&mut b, nam, |_| Some(true));
        assert_eq!(ons(&b), [false, false, true]);
        // a capture without a cab and no IR: into our cab
        let mut b = board(&[(ours, true), (cab, false), ("amp_nam", true)]);
        let nam = b.blocks[2].uid;
        engage(&mut b, nam, |_| Some(false));
        assert_eq!(ons(&b), [false, true, true]);
    }
}

#[cfg(test)]
mod pedal_tests {
    use super::*;
    use qrs_audio::board::catalog;

    #[test]
    fn a_nam_pedal_goes_with_the_nam_amp() {
        let ours = catalog::of_kind(Kind::Amp).next().unwrap().1.id;
        let drive = catalog::of_kind(Kind::Drive).next().unwrap().1.id;
        let mut b = Board::new(
            [drive, "pedal_nam", ours, "amp_nam"]
                .iter()
                .map(|id| Block::of(id).unwrap())
                .collect(),
        );
        let nam = b.blocks[3].uid;
        let skin = |_| Some(drive.to_string());
        engage_with(&mut b, nam, |_| Some(true), skin);
        assert_eq!(
            b.blocks.iter().map(|x| x.on).collect::<Vec<_>>(),
            [false, true, false, true]
        );
        b.blocks[2].on = true;
        let uid = b.blocks[2].uid;
        engage_with(&mut b, uid, |_| None, skin);
        assert_eq!(
            b.blocks.iter().map(|x| x.on).collect::<Vec<_>>(),
            [true, false, true, false]
        );
    }

    #[test]
    fn engage_leaves_the_users_other_drives_alone() {
        // a Rodent the user turned off, a Mean Green the NAM pedal stands in for (B10)
        let ours = catalog::of_kind(Kind::Amp).next().unwrap().1.id;
        let mut b = Board::new(
            ["rodent", "green", "pedal_nam", ours, "amp_nam"]
                .iter()
                .map(|id| Block::of(id).unwrap())
                .collect(),
        );
        b.blocks[0].on = false;
        let skin = |_| Some("green".to_string());
        let nam = b.blocks[4].uid;
        engage_with(&mut b, nam, |_| Some(true), skin);
        assert_eq!(super::tests::ons(&b), [false, false, true, false, true]);
        let uid = b.blocks[3].uid;
        b.blocks[3].on = true;
        engage_with(&mut b, uid, |_| None, skin);
        // (the Rodent stays off: only the pair swapped)
        assert_eq!(super::tests::ons(&b), [false, true, false, true, false]);
        // a NAM pedal with no skin swaps with nothing of ours
        let mut c = Board::new(
            ["rodent", "pedal_nam", "amp_nam"]
                .iter()
                .map(|id| Block::of(id).unwrap())
                .collect(),
        );
        let nam = c.blocks[2].uid;
        engage_with(&mut c, nam, |_| Some(true), |_| None);
        assert_eq!(super::tests::ons(&c), [true, true, true]);
    }
}

#[cfg(test)]
mod pair_tests {
    use super::tests::{board, ons};
    use super::*;
    use qrs_audio::board::catalog;

    /// P62.22: two cab IRs play together, never three, and never with a cab of ours.
    #[test]
    fn two_cab_irs_play_together_and_a_third_puts_the_far_one_off() {
        let mut b = board(&[
            ("amp_nam", true),
            ("cab_ir", true),
            ("cab_ir", false),
            ("cab_ir", false),
            ("cab_4x12", false),
        ]);
        let uid = |b: &Board, i: usize| b.blocks[i].uid;
        let turn_on = |b: &mut Board, i: usize| {
            b.blocks[i].on = true;
            engage_with(b, uid(b, i), |_| Some(false), |_| None);
        };
        turn_on(&mut b, 2);
        assert_eq!(ons(&b), [true, true, true, false, false]);
        turn_on(&mut b, 3);
        assert_eq!(ons(&b), [true, false, true, true, false]);
        // the capture chosen again: both stay
        turn_on(&mut b, 0);
        assert_eq!(ons(&b), [true, false, true, true, false]);
        // a cab of ours is the only one on, and an IR takes over from it
        turn_on(&mut b, 4);
        assert_eq!(ons(&b), [true, false, false, false, true]);
        turn_on(&mut b, 1);
        assert_eq!(ons(&b), [true, true, false, false, false]);
    }

    #[test]
    fn our_amp_and_back_leaves_both_irs_on_unless_you_put_one_off() {
        let ours = catalog::of_kind(Kind::Amp).next().unwrap().1.id;
        let start = || {
            board(&[
                (ours, false),
                ("amp_nam", true),
                ("cab_ir", true),
                ("cab_ir", true),
                ("cab_4x12", false),
            ])
        };
        let turn = |b: &mut Board, i: usize, on: bool, pair: &mut Vec<u32>| {
            b.blocks[i].on = on;
            let uid = b.blocks[i].uid;
            engage_keeping(b, uid, pair);
        };
        let (mut b, mut pair) = (start(), Vec::new());
        turn(&mut b, 0, true, &mut pair);
        assert_eq!(ons(&b), [true, false, false, false, true]);
        turn(&mut b, 1, true, &mut pair);
        assert_eq!(ons(&b), [false, true, true, true, false]);
        // one put off by hand stays off
        turn(&mut b, 3, false, &mut pair);
        turn(&mut b, 0, true, &mut pair);
        turn(&mut b, 1, true, &mut pair);
        assert_eq!(ons(&b), [false, true, true, false, false]);
    }

    #[test]
    fn the_toast_says_what_the_cabs_do() {
        let file = |mut b: Board| {
            for x in b.blocks.iter_mut().filter(|x| is_file(x, "cab_ir")) {
                x.asset = 987_654;
            }
            b
        };
        let one = file(board(&[("amp_nam", true), ("cab_ir", true), ("cab_ir", false)]));
        let mut two = one.clone();
        two.blocks[2].on = true;
        let (a, b) = (two.blocks[1].uid, two.blocks[2].uid);
        assert!(cab_words(&one, &two, b).unwrap().starts_with("together with "));
        assert_eq!(pair_of(&two, a).map(|x| x.uid), Some(b));
        // the same pair as before isn't news; an empty unit isn't one of a pair
        assert_eq!(cab_words(&two, &two, b), None);
        two.blocks[1].asset = 0;
        assert_eq!(pair_of(&two, b), None);
        let was = file(board(&[("cab_4x12", true), ("cab_ir", false)]));
        let mut now = was.clone();
        (now.blocks[0].on, now.blocks[1].on) = (false, true);
        assert!(
            cab_words(&was, &now, now.blocks[1].uid)
                .unwrap()
                .ends_with(" is off")
        );
    }
}
