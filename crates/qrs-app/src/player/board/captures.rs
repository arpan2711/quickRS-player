//! NAM captures and IR cabs on the board (P31.4, D80): the amp switch (MODELLED / NAM: one amp plays, the other is
//! off, the cabs follow), the key that chooses a block's capture, and the capture browser (`browse`).
//! Shared by the player's board view and the amp room (both are a `Rack`).

use eframe::egui;
use egui::{Align2, CursorIcon, Rect, Sense, Ui, pos2, vec2};
use qrs_audio::board::{Block, Board, Kind, MODELS, catalog};
use qrs_ui::paint;
use qrs_ui::text;
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::interact;

use super::Rack;
use crate::captures::{self, Kind as CKind};
use crate::state::AppState;

pub(crate) mod browse;
pub use browse::Dialog;

/// MODELLED / NAM drawn (P54.16, D310): MODELLED as the board's other pills (a key while it's the one), NAM with
/// its glyph, violet-tinted while it's the one (the NAM mark's colour, not the bright key). Returns the two halves.
fn nam_switch(p: &egui::Painter, track: Rect, sel: Option<usize>) -> [Rect; 2] {
    let th = t();
    let ctx = p.ctx();
    paint::inset(p, track, Some(10.0), 2.0, paint::Fill::Base);
    let inner = track.shrink(px(3.0));
    let size = 10.0;
    let cs = text::Style::caps(size, th.caption);
    let gw = px(size * 1.7);
    let w0 = text::width(ctx, "MODELLED", cs) + px(14.0);
    let w1 = text::width(ctx, "NAM", cs) + gw + px(20.0);
    let k = inner.width() / (w0 + w1);
    let r0 = Rect::from_min_size(inner.min, vec2(w0 * k, inner.height()));
    let r1 = Rect::from_min_max(pos2(r0.max.x, inner.min.y), inner.max);
    if sel == Some(0) {
        qrs_ui::keys::key_face(p, r0, Some(7.0), false, false);
    }
    text::caps(
        p,
        "MODELLED",
        r0.center(),
        size,
        if sel == Some(0) {
            qrs_ui::keys::key_ink(false)
        } else {
            th.caption
        },
        Align2::CENTER_CENTER,
        Some(r0.width() - px(4.0)),
    );
    let on = sel == Some(1);
    if on {
        p.rect_filled(r1, px(7.0), qrs_ui::capmark::tint());
        p.rect_stroke(
            r1,
            px(7.0),
            egui::Stroke::new(1.0, qrs_ui::capmark::edge()),
            egui::StrokeKind::Inside,
        );
    }
    let ink = if on { qrs_ui::capmark::ink() } else { th.caption };
    let tw = text::width(ctx, "NAM", cs);
    let x0 = r1.center().x - (gw + px(5.0) + tw) / 2.0;
    qrs_ui::capmark::glyph(p, pos2(x0 + gw / 2.0, r1.center().y), px(size * 1.05), ink);
    text::caps(
        p,
        "NAM",
        pos2(x0 + gw + px(5.0), r1.center().y),
        size,
        ink,
        Align2::LEFT_CENTER,
        None,
    );
    [r0, r1]
}

fn is_file(b: &Block, id: &str) -> bool {
    b.def().id == id
}

/// The kind of capture a file block plays.
pub(crate) fn kind_of(b: &Block) -> CKind {
    CKind::of_model(b.def().id).unwrap_or(CKind::Nam)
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

/// Block `uid` is on: the other amps go off (one amp plays), and the cabs follow it. A NAM capture with its cab in
/// it plays with no cab; one without plays into the board's IR cabs that are on, else its first, else into our cab.
/// One of our amps plays into our cab (the IRs are off). Any number of cabs can be on: they play side by side
/// (`qrs_audio::board::cabs_together`).
pub fn engage(b: &mut Board, uid: u32, cab_of: impl Fn(u32) -> Option<bool>) {
    engage_with(b, uid, cab_of, skin_of)
}

/// `engage`, with where the skins come from (tests). A NAM pedal swaps only with its pair: the drive of ours it
/// stands in for (its skin). The user's other drives keep the on/off they were given (B10).
pub fn engage_with(
    b: &mut Board,
    uid: u32,
    cab_of: impl Fn(u32) -> Option<bool>,
    skin: impl Fn(u32) -> Option<String>,
) {
    let Some(i) = b.index_of(uid) else { return };
    let blk = b.blocks[i];
    if !blk.on || blk.def().kind != Kind::Amp {
        return;
    }
    for (j, o) in b.blocks.iter_mut().enumerate() {
        if j != i && o.def().kind == Kind::Amp {
            o.on = false;
        }
    }
    let nam = is_file(&blk, "amp_nam");
    let irs: Vec<usize> = (0..b.blocks.len())
        .filter(|&j| is_file(&b.blocks[j], "cab_ir"))
        .collect();
    let ours: Vec<usize> = (0..b.blocks.len())
        .filter(|&j| b.blocks[j].def().kind == Kind::Cab && !is_file(&b.blocks[j], "cab_ir"))
        .collect();
    let set = |b: &mut Board, ir_on: bool, ours_on: bool| {
        // (the IRs that were on stay on together; the first one, when none was)
        let any = irs.iter().any(|&k| b.blocks[k].on);
        for (n, &k) in irs.iter().enumerate() {
            b.blocks[k].on = ir_on && if any { b.blocks[k].on } else { n == 0 };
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
        (false, _) => set(b, false, true),
    }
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

/// A cab IR just added: it takes over from our own cabs. IRs that are on stay on (they play side by side).
/// Returns the name of the cab it took over from.
pub(crate) fn ir_takes_over(b: &mut Board) -> Option<String> {
    let mut was = None;
    for o in b.blocks.iter_mut() {
        if o.on && o.def().kind == Kind::Cab && !is_file(o, "cab_ir") {
            o.on = false;
            was = Some(o.def().shown_name());
        }
    }
    was
}

/// The capture `uid` plays into IR `ir`: the board's IR cab gets it, or one is put in after the capture.
pub(crate) fn with_ir(b: &mut Board, uid: u32, ir: u32) {
    if let Some(k) = b.blocks.iter().position(|c| is_file(c, "cab_ir")) {
        b.blocks[k].set_asset(ir);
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

impl Rack {
    /// The amp that plays: ours (`nam` false) or the NAM capture. A missing one is added (our first amp model, or a
    /// NAM capture after the selected amp, its capture the newest in your library; none yet opens the dialog).
    pub(crate) fn use_amp(&mut self, st: &mut AppState, nam: bool) {
        let b = self.board_now(st);
        let want = |x: &Block| x.def().kind == Kind::Amp && is_file(x, "amp_nam") == nam;
        if let Some(i) = b.blocks.iter().position(want) {
            let uid = b.blocks[i].uid;
            self.board_edit(st, |b| {
                b.blocks[i].on = true;
                engage(b, uid, has_cab);
            });
            self.board_commit(st);
            self.board.sel = Some(uid);
            if nam && b.blocks[i].asset == 0 {
                self.board.captures = Some(Dialog::new(CKind::Nam, Some(uid)));
            }
            return;
        }
        if b.blocks.len() >= qrs_audio::board::MAX_BLOCKS {
            self.say("The board is full", "  \u{b7}  12 blocks at most");
            return;
        }
        let at = b
            .blocks
            .iter()
            .position(|x| x.def().kind == Kind::Amp)
            .map(|i| i + 1)
            .unwrap_or(b.blocks.len());
        let model = if nam {
            catalog::find("amp_nam")
        } else {
            catalog::of_kind(Kind::Amp).next().map(|(i, _)| i)
        };
        let Some(model) = model else { return };
        let mut blk = Block::new(model);
        // (on a song's board: the capture, its IR and a pedal set up for the song first)
        let mut ir = None;
        let mut pedal = None;
        if nam {
            captures::sync();
            let title = self.song.title.clone();
            if let Some(it) = captures::with(|l| l.for_song(CKind::Nam, &title, true).cloned()) {
                blk.set_asset(it.id);
                ir = it.ir;
            }
            pedal = captures::with(|l| l.for_song(CKind::Pedal, &title, false).map(|i| i.id));
        }
        let uid = blk.uid;
        self.board_edit(st, |b| {
            b.blocks.insert(at.min(b.blocks.len()), blk);
            if let Some(i) = ir {
                with_ir(b, uid, i);
            }
            if let Some(p) = pedal
                && !b.blocks.iter().any(|x| is_file(x, "pedal_nam"))
                && b.blocks.len() < qrs_audio::board::MAX_BLOCKS
                && let Some(mut pb) = Block::of("pedal_nam")
            {
                // (in front of the amps)
                pb.set_asset(p);
                let first_amp = b
                    .blocks
                    .iter()
                    .position(|x| x.def().kind == Kind::Amp)
                    .unwrap_or(0);
                b.blocks.insert(first_amp, pb);
            }
            engage(b, uid, has_cab);
        });
        self.board_commit(st);
        self.board.sel = Some(uid);
        if nam && blk.asset == 0 {
            self.board.captures = Some(Dialog::new(CKind::Nam, Some(uid)));
            // (nothing plays in it yet: not "Added NAM capture", P54.13)
            self.say("Added an empty NAM unit", "  \u{b7}  choose a capture for it");
        } else {
            self.say(format!("Added {}", MODELS[model].shown_name()), "");
        }
    }

    /// Put a capture (or IR) on a block, and let it take over.
    pub(crate) fn set_asset(&mut self, st: &mut AppState, uid: u32, asset: u32) {
        let ir = captures::with(|l| l.get(asset).and_then(|i| i.ir));
        self.board_edit(st, |b| {
            if let Some(i) = b.index_of(uid) {
                b.blocks[i].set_asset(asset);
                b.blocks[i].on = true;
                if let Some(ir) = ir {
                    with_ir(b, uid, ir);
                }
                engage(b, uid, has_cab);
            }
        });
        self.board_commit(st);
        if let Some(n) = captures::name_of(asset) {
            self.say(format!("Playing {n}"), "");
        }
    }

    /// MODELLED / NAM: which amp plays (shown for an amp when captures are on). Returns whether it was drawn.
    pub(crate) fn amp_switch(&mut self, ui: &Ui, st: &mut AppState, r: Rect, blk: Block) -> bool {
        if !captures::ON || blk.def().kind != Kind::Amp {
            return false;
        }
        let b = self.board_now(st);
        let nam_on = b.blocks.iter().any(|x| x.on && is_file(x, "amp_nam"));
        let ours_on = b
            .blocks
            .iter()
            .any(|x| x.on && x.def().kind == Kind::Amp && !is_file(x, "amp_nam"));
        let sel = match (ours_on, nam_on) {
            (_, true) => Some(1),
            (true, false) => Some(0),
            _ => None,
        };
        let p = ui.painter().clone();
        let rs = nam_switch(&p, r, sel);
        for (k, pr) in rs.iter().enumerate() {
            let resp = interact(ui, *pr, ("amp-switch", k), Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                self.tip = Some((
                    if k == 0 {
                        "Play our modelled amp (the NAM capture goes off)".into()
                    } else {
                        "Play a NAM capture (our amp goes off)".into()
                    },
                    String::new(),
                    pos2(pr.center().x, pr.min.y - px(6.0)),
                    Align2::CENTER_BOTTOM,
                ));
            }
            if resp.clicked() && sel != Some(k) {
                self.use_amp(st, k == 1);
            }
        }
        true
    }

    /// The name a file block shows: its capture's (or "No capture yet").
    pub(crate) fn file_name(blk: &Block) -> Option<String> {
        if !blk.def().file {
            return None;
        }
        Some(match captures::name_of(blk.asset) {
            Some(n) => n,
            None if blk.asset == 0 => "No file chosen yet".into(),
            None => "Its file isn't in your library".into(),
        })
    }

    /// Open the dialog for a file block.
    pub(crate) fn choose_file(&mut self, blk: Block) {
        self.board.captures = Some(Dialog::new(kind_of(&blk), Some(blk.uid)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(ids: &[(&str, bool)]) -> Board {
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
        // two IRs on stay on together, and a cab switched on leaves the others alone
        let mut b = board(&[
            ("amp_nam", true),
            ("cab_ir", true),
            ("cab_ir", true),
            ("cab_ir", false),
        ]);
        let nam = b.blocks[0].uid;
        engage(&mut b, nam, |_| Some(false));
        assert_eq!(ons(&b), [true, true, true, false]);
        b.blocks[3].on = true;
        let uid = b.blocks[3].uid;
        engage(&mut b, uid, |_| None);
        assert_eq!(ons(&b), [true, true, true, true]);
        // an IR added beside our cab takes over from it, and leaves the other IRs on
        let mut b = board(&[
            ("amp_nam", true),
            ("cab_4x12", true),
            ("cab_ir", true),
            ("cab_ir", true),
        ]);
        assert!(ir_takes_over(&mut b).is_some());
        assert_eq!(ons(&b), [true, false, true, true]);
        assert_eq!(ir_takes_over(&mut b), None);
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
