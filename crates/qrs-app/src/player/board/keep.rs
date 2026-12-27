//! "Keep this sound" on Song complete (P63.7, journey.md): the rig the run was played on copied to your rigs, from where it
//! was heard. The song isn't linked to the copy and goes on as it was. New code (no Python source).

use eframe::egui;
use egui::{Align2, CursorIcon, Rect, Sense, Ui, pos2, vec2};
use qrs_audio::board::Board;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::interact;

use super::savechip::Plays;
use super::{Rack, SongCtx};
use crate::room::bench::{self, Bench, Named, Now};
use crate::room::rigs;
use crate::soundlinks::now_secs;
use crate::state::AppState;

/// What was found of the rig that sounds, and for which.
pub(super) struct Seen {
    board: Board,
    ver: u64,
    /// Your rigs don't have it.
    offer: bool,
    /// What it was kept as.
    kept: Option<String>,
}

/// The line, as it stands.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Line {
    Offer(String),
    Kept,
}

impl SongCtx {
    /// "Reptilia, lead"
    pub(crate) fn part_words(&self) -> String {
        match self.part_name.as_str() {
            "" => self.title.clone(),
            p => format!("{}, {}", self.title, p.to_lowercase()),
        }
    }
}

impl Rack {
    /// The rig that sounds can be kept, or was just now. None: your rigs or the ready-made ones have it, or it's no rig
    /// (As is, or a preset of the amp's).
    pub(crate) fn keep_line(&mut self, st: &AppState) -> Option<Line> {
        if !self.board_mode() {
            return None;
        }
        let board = self.board_now(st);
        let ver = st.userdata.version;
        let old = self.board.keep.take().filter(|k| k.board == board);
        let seen = match old {
            Some(k) if k.ver == ver => k,
            old => Seen {
                offer: !board.blocks.is_empty() && self.is_new(st, &board),
                kept: old.and_then(|k| k.kept),
                board,
                ver,
            },
        };
        let line = match (&seen.kept, seen.offer) {
            (Some(_), _) => Some(Line::Kept),
            (None, true) => Some(Line::Offer(self.rig_name(st))),
            (None, false) => None,
        };
        self.board.keep = Some(seen);
        line
    }

    fn is_new(&mut self, st: &AppState, board: &Board) -> bool {
        match self.plays(st) {
            Plays::Starter(_) | Plays::Sound { edited: false, .. } => false,
            _ => !(bench::list(&st.userdata).iter())
                .any(|r| r.draft.is_none() && rigs::same_sound(&rigs::scene_of(r, 0), board)),
        }
    }

    /// Copy the rig that sounds to your rigs, named after the song and part. Returns its name.
    pub(crate) fn keep_sound(&mut self, st: &mut AppState) -> Option<String> {
        if !matches!(self.keep_line(st), Some(Line::Offer(_))) {
            return None;
        }
        let t = now_secs();
        let board = self.board_now(st);
        let now = Now {
            board: &board,
            level_app: self.level_app(st),
        };
        let from = (self.song_bench(st)).unwrap_or_else(|| bench::open(&mut st.userdata, &mut st.config, t));
        // (a copy: what's changed of the rig itself stays where it is)
        let b = Bench {
            draft: None,
            base: board.clone(),
            level_app: now.level_app,
            ..from
        };
        let list = bench::list(&st.userdata);
        let named = Named {
            name: bench::free_name(&list, &self.song.part_words(), ""),
            tags: vec![crate::soundlinks::character(&board).into()],
            color: 2,
            star: false,
            replace: false,
        };
        let saved = bench::save(&list, &b, now, Some(&named), t).ok()?;
        bench::write(&mut st.userdata, &saved.writes, t);
        self.board.keep = Some(Seen {
            ver: st.userdata.version,
            offer: false,
            kept: Some(saved.name.clone()),
            board,
        });
        Some(saved.name)
    }

    /// The line on the results card, ending at `right` around `cy`: what was heard, and the words that keep it. Returns
    /// what a click asks for (`PlayerView::act`). Quiet, never amber: Play again is what that card is for.
    pub(crate) fn draw_keep(&mut self, ui: &Ui, st: &AppState, r: Rect, left: bool) -> Option<&'static str> {
        let line = self.keep_line(st)?;
        let th = t();
        let ctx = ui.ctx();
        let (says, act) = (Style::new(12.0, 600, th.caption), Style::new(12.0, 800, th.text));
        let (words, key, ask, tip) = match &line {
            Line::Offer(name) => (
                format!("Sound: {name}  \u{b7}  "),
                "Keep this sound",
                "keep_sound",
                "Copies this rig to your rigs. The song stays as it is",
            ),
            Line::Kept => (
                "Kept in your rigs  \u{b7}  ".to_string(),
                "Open",
                "room",
                "Opens the amp room",
            ),
        };
        let kw = text::width(ctx, key, act);
        let words = text::fit(ctx, &words, says, r.width() - kw);
        let ww = text::width(ctx, &words, says);
        let x = if left { r.min.x } else { r.max.x - ww - kw };
        let cy = r.center().y;
        let p = ui.painter();
        text::draw(p, &words, pos2(x, cy), Align2::LEFT_CENTER, says, None);
        let hit =
            Rect::from_min_size(pos2(x + ww, cy - px(14.0)), vec2(kw, px(28.0))).expand2(vec2(px(6.0), 0.0));
        let resp = interact(ui, hit, "sum-keep", Sense::click());
        text::draw(p, key, pos2(x + ww, cy), Align2::LEFT_CENTER, act, None);
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            let y = cy + px(9.0);
            p.hline((x + ww)..=(x + ww + kw), y, egui::Stroke::new(1.0, th.text));
        }
        let resp = qrs_ui::tip::TipExt::tip(resp, tip);
        self.spot(p, "keep", hit);
        resp.clicked().then_some(ask)
    }
}
