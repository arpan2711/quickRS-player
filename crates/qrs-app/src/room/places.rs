//! A rig's places on the stage (PLAN.md P63.1): what the page draws of a board, a place for each piece. New code (no
//! Python source).
//!
//! Some boards carry two of a thing on purpose (D153): a song's board on captures has the capture on and the song's own
//! model beside it, off, and so has every sound saved from one. Nothing rewrites them: the one that's off is **kept**, not
//! drawn, and the piece's page lists it as "Also in this rig" with "Switch to it" (`switch_to`) and "Take out". Whatever
//! plays is always drawn.

use qrs_audio::board::{Block, Board, Kind};

use crate::player::board::captures::engage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Pedal,
    Amp,
    Cab,
    /// An echo, a reverb, a chorus or the like, and an EQ after the amp.
    Effect,
}

/// The words under a cab the capture has no need of.
pub const OWN_CAB: &str = "not used: the amp brings its own";

/// One place on the stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub kind: PlaceKind,
    /// The piece drawn there (its uid).
    pub shown: u32,
    /// The ones it can be switched to.
    pub kept: Vec<u32>,
    /// Captures in this place that aren't on this PC (or none was chosen): they ride along with the rig, and there's
    /// nothing to switch to.
    pub gone: Vec<u32>,
    /// Why it isn't heard, when that isn't because you turned it off.
    pub unused: Option<&'static str>,
}

/// The board's places in signal order. `has_cab`: whether a capture has its cab in it; `here`: a capture is on this PC
/// (`captures::has_cab`, `nam::is_registered`). Each block is in one place.
pub fn places(b: &Board, has_cab: impl Fn(u32) -> Option<bool>, here: impl Fn(u32) -> bool) -> Vec<Place> {
    let gone = |x: &Block| x.def().file && (x.asset == 0 || !here(x.asset));
    let is = |x: &Block, k: Kind| x.def().kind == k;
    // whose place each block is in: its own, or another's
    let mut of: Vec<usize> = (0..b.blocks.len()).collect();
    // the one shown of `all`: it plays, else the first that could
    let first = |all: &[usize]| {
        let on = all.iter().find(|&&i| b.blocks[i].on);
        let could = || all.iter().find(|&&i| !gone(&b.blocks[i]));
        on.or_else(could).or(all.first()).copied()
    };
    let amps: Vec<usize> = (0..b.blocks.len())
        .filter(|&i| is(&b.blocks[i], Kind::Amp))
        .collect();
    let amp = first(&amps);
    if let Some(a) = amp {
        for &i in amps.iter().filter(|&&i| i != a && !b.blocks[i].on) {
            of[i] = a;
        }
    }
    // a captured pedal and the drive of ours right after it (the unit it stands in for): one of them plays
    for i in 1..b.blocks.len() {
        let (x, y) = (&b.blocks[i - 1], &b.blocks[i]);
        let twins = x.def().id == "pedal_nam"
            && !y.def().file
            && matches!(y.def().kind, Kind::Drive | Kind::Fuzz)
            && !(x.on && y.on);
        if twins {
            match first(&[i - 1, i]) {
                Some(s) if s == i => of[i - 1] = i,
                _ => of[i] = i - 1,
            }
        }
    }
    // the IRs and our cabs never play together (`engage`): the side that's off goes with the other
    let cabs: Vec<usize> = (0..b.blocks.len())
        .filter(|&i| is(&b.blocks[i], Kind::Cab))
        .collect();
    if let Some(c) = first(&cabs) {
        let side = b.blocks[c].def().file;
        for &i in cabs
            .iter()
            .filter(|&&i| !b.blocks[i].on && b.blocks[i].def().file != side)
        {
            of[i] = c;
        }
    }
    let brings = amp.is_some_and(|a| {
        let x = &b.blocks[a];
        x.on && x.def().id == "amp_nam" && !gone(x) && has_cab(x.asset) == Some(true)
    });
    let mut out: Vec<Place> = Vec::new();
    for (i, x) in b.blocks.iter().enumerate().filter(|(i, _)| of[*i] == *i) {
        let (gone, kept): (Vec<usize>, Vec<usize>) = (0..of.len())
            .filter(|&j| j != i && of[j] == i)
            .partition(|&j| gone(&b.blocks[j]));
        let uids = |v: Vec<usize>| v.into_iter().map(|j| b.blocks[j].uid).collect();
        let kind = match x.def().kind {
            Kind::Amp => PlaceKind::Amp,
            Kind::Cab => PlaceKind::Cab,
            Kind::Delay | Kind::Reverb => PlaceKind::Effect,
            Kind::Modulation if x.def().id != "octaver" => PlaceKind::Effect,
            Kind::Eq if amp.is_some_and(|a| i > a) => PlaceKind::Effect,
            _ => PlaceKind::Pedal,
        };
        out.push(Place {
            kind,
            shown: x.uid,
            kept: uids(kept),
            gone: uids(gone),
            unused: (kind == PlaceKind::Cab && !x.on && brings).then_some(OWN_CAB),
        });
    }
    out
}

/// "Switch to it": the kept piece `uid` plays instead of the one drawn in its place. An amp takes its cab and pedal with
/// it, as it always did (`engage`). False: it's in no place's `kept`.
pub fn switch_to(
    b: &mut Board,
    uid: u32,
    has_cab: impl Fn(u32) -> Option<bool>,
    here: impl Fn(u32) -> bool,
) -> bool {
    let Some(p) = places(b, &has_cab, here)
        .into_iter()
        .find(|p| p.kept.contains(&uid))
    else {
        return false;
    };
    for x in &mut b.blocks {
        if x.uid == uid {
            x.on = true;
        } else if x.uid == p.shown {
            x.on = false;
        }
    }
    engage(b, uid, has_cab);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(id: &str, on: bool, asset: u32) -> Block {
        let mut b = Block::of(id).unwrap();
        b.on = on;
        b.asset = asset;
        b
    }

    /// A song's board on captures: each capture on, the song's own piece after it, off (`captures::auto`).
    fn song_board() -> Board {
        Board::new(vec![
            block("pedal_nam", true, 7),
            block("green", false, 0),
            block("amp_nam", true, 8),
            block("amp_crunch", false, 0).with("gain", 6.5),
            block("gate", true, 0),
            block("cab_ir", true, 9),
            block("cab_4x12", false, 0),
            block("hall", true, 0),
        ])
    }

    fn uid(b: &Board, i: usize) -> u32 {
        b.blocks[i].uid
    }

    fn each_block_once(b: &Board, p: &[Place]) {
        let mut all: Vec<u32> = p
            .iter()
            .flat_map(|p| [vec![p.shown], p.kept.clone(), p.gone.clone()].concat())
            .collect();
        all.sort();
        let mut want: Vec<u32> = b.blocks.iter().map(|x| x.uid).collect();
        want.sort();
        assert_eq!(all, want);
        for x in b.blocks.iter().filter(|x| x.on) {
            assert!(p.iter().any(|p| p.shown == x.uid), "what plays is drawn");
        }
    }

    const NO_CAB: fn(u32) -> Option<bool> = |_| Some(false);
    const HERE: fn(u32) -> bool = |_| true;

    #[test]
    fn a_song_board_with_two_amps_shows_one_amp_place() {
        let b = song_board();
        let p = places(&b, NO_CAB, HERE);
        each_block_once(&b, &p);
        let got: Vec<(PlaceKind, u32, Vec<u32>)> =
            p.iter().map(|p| (p.kind, p.shown, p.kept.clone())).collect();
        assert_eq!(
            got,
            [
                (PlaceKind::Pedal, uid(&b, 0), vec![uid(&b, 1)]),
                (PlaceKind::Amp, uid(&b, 2), vec![uid(&b, 3)]),
                (PlaceKind::Pedal, uid(&b, 4), vec![]),
                (PlaceKind::Cab, uid(&b, 5), vec![uid(&b, 6)]),
                (PlaceKind::Effect, uid(&b, 7), vec![]),
            ]
        );
        assert!(p.iter().all(|p| p.unused.is_none() && p.gone.is_empty()));
    }

    #[test]
    fn whatever_is_on_each_block_has_one_place_and_what_plays_is_drawn() {
        for mask in 0..256u32 {
            let mut b = song_board();
            for (i, x) in b.blocks.iter_mut().enumerate() {
                x.on = mask & (1 << i) != 0;
            }
            for cab in [None, Some(true), Some(false)] {
                for here in [true, false] {
                    each_block_once(&b, &places(&b, |_| cab, |_| here));
                }
            }
        }
        assert!(places(&Board::default(), NO_CAB, HERE).is_empty());
        // (two amps on, by hand: both are heard, so both are there)
        let b = Board::new(vec![block("amp_clean", true, 0), block("amp_lead", true, 0)]);
        assert_eq!(places(&b, NO_CAB, HERE).len(), 2);
    }

    #[test]
    fn switch_to_the_songs_own_amp_and_back_changes_nothing_else() {
        let b = song_board();
        let (nam, ours) = (uid(&b, 2), uid(&b, 3));
        let mut now = b.clone();
        assert!(switch_to(&mut now, ours, NO_CAB, HERE));
        let p = places(&now, NO_CAB, HERE);
        each_block_once(&now, &p);
        let on: Vec<&str> = now.blocks.iter().filter(|x| x.on).map(|x| x.def().id).collect();
        assert_eq!(on, ["green", "amp_crunch", "gate", "cab_4x12", "hall"]);
        assert_eq!((p.len(), p[1].shown, &p[1].kept), (5, ours, &vec![nam]));
        assert!(switch_to(&mut now, nam, NO_CAB, HERE));
        assert_eq!(now, b);
        // (the pedal alone)
        assert!(switch_to(&mut now, uid(&b, 1), NO_CAB, HERE));
        assert_eq!(
            (now.blocks[0].on, now.blocks[1].on, now.blocks[2].on),
            (false, true, true)
        );
        assert!(switch_to(&mut now, uid(&b, 0), NO_CAB, HERE));
        assert_eq!(now, b);
        // what's drawn is no switch
        assert!(!switch_to(&mut now, nam, NO_CAB, HERE));
        assert_eq!(now, b);
    }

    #[test]
    fn changing_the_amp_on_a_two_amp_board_leaves_the_kept_one() {
        let b = song_board();
        let mut now = b.clone();
        let shown = places(&b, NO_CAB, HERE)[1].shown;
        let i = now.index_of(shown).unwrap();
        now.blocks[i] = now.blocks[i].changed_to(qrs_audio::board::catalog::find("amp_chime").unwrap());
        let p = places(&now, NO_CAB, HERE);
        assert_eq!((p[1].shown, &p[1].kept), (shown, &vec![uid(&b, 3)]));
        assert_eq!(now.blocks[3], b.blocks[3], "the song's own amp, its knobs too");
    }

    #[test]
    fn a_cab_the_capture_does_not_need_is_marked_not_removed() {
        let mut b = song_board();
        b.blocks[5].on = false;
        let p = places(&b, |_| Some(true), HERE);
        each_block_once(&b, &p);
        assert_eq!((p[3].kind, p[3].unused), (PlaceKind::Cab, Some(OWN_CAB)));
        // turned off by hand with an amp that needs one: no such words
        assert_eq!(places(&b, NO_CAB, HERE)[3].unused, None);
        let mut b = Board::new(vec![block("amp_clean", true, 0), block("cab_4x12", false, 0)]);
        assert_eq!(places(&b, |_| Some(true), HERE)[1].unused, None);
        // two cabs of ours, one off: both are drawn, as you put them
        b.blocks.push(block("cab_1x12", true, 0));
        assert_eq!(places(&b, NO_CAB, HERE).len(), 3);
    }

    /// A pair that's off is one pedal that's off, not two.
    #[test]
    fn a_pedal_and_its_twin_both_off_are_one_place() {
        let mut b = song_board();
        b.blocks[0].on = false;
        let p = places(&b, NO_CAB, HERE);
        assert_eq!(
            (p.len(), p[0].shown, &p[0].kept),
            (5, uid(&b, 0), &vec![uid(&b, 1)])
        );
    }

    /// No captures on this PC: the rig is our pieces, and there's nothing to switch to.
    #[test]
    fn a_capture_that_is_gone_is_not_offered() {
        let mut b = song_board();
        for (x, on) in b
            .blocks
            .iter_mut()
            .zip([false, true, false, true, true, false, true, true])
        {
            x.on = on;
        }
        let p = places(&b, |_| None, |_| false);
        each_block_once(&b, &p);
        assert_eq!(p.len(), 5);
        assert!(p.iter().all(|p| p.kept.is_empty()));
        for (at, gone) in [(0, 0), (1, 2), (3, 5)] {
            assert_eq!(p[at].gone, [uid(&b, gone)]);
        }
        let file = |u: u32| b.blocks[b.index_of(u).unwrap()].def().file;
        assert!(p.iter().all(|p| !file(p.shown)));
    }
}
