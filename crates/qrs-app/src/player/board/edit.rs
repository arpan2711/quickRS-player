//! Undo and redo of the rig's edits (PLAN.md P21.4). New code (no
//! Python source).

use super::*;

impl Rack {
    /// Undo the newest step.
    pub(crate) fn undo_edit(&mut self, st: &mut AppState) {
        let Some((b, label)) = self.board.hist.pop() else {
            return;
        };
        let cur = self.board_now(st);
        self.board.redo.push((cur, label.clone()));
        self.board.kept = Some(b.clone());
        self.board_edit(st, |x| *x = b);
        self.board_commit(st);
        self.say(format!("Undid {label}"), "");
    }

    /// The rig as it has to be here (a capture of it is gone, `bench::mended`): kept, and no step of its own to undo.
    pub(crate) fn mend(&mut self, st: &mut AppState, b: Board, level_app: Option<f32>) {
        self.board_commit(st);
        self.board.kept = Some(b.clone());
        self.board_edit(st, |x| *x = b);
        self.set_level_app(st, level_app);
        self.board_commit(st);
    }

    /// Redo the step undone last.
    pub(crate) fn redo_edit(&mut self, st: &mut AppState) {
        let Some((b, label)) = self.board.redo.pop() else {
            return;
        };
        let cur = self.board_now(st);
        self.board.hist.push((cur, label.clone()));
        self.board.kept = Some(b.clone());
        self.board_edit(st, |x| *x = b);
        self.board_commit(st);
        self.say(format!("Redid {label}"), "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_are_named_for_undo() {
        let a = Board::new(vec![Block::of("amp_crunch").unwrap()]);
        let mut b = a.clone();
        b.blocks[0].set("treble", 6.5);
        assert_eq!(change_label(&a, &b), "Treble 6.0 \u{2192} 6.5");
        let mut c = a.clone();
        c.blocks.push(Block::of("green").unwrap());
        assert_eq!(change_label(&a, &c), "Added Mean Green");
        assert_eq!(change_label(&c, &a), "Took off Mean Green");
    }
}
