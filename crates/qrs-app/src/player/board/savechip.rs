//! What the Rig tile says about the sound it plays, and the keys that save it (P56.4, D720). New code (no Python
//! source).
//!
//! The header names the sound (a drop-down, `sounds.rs`); the line under the tones says where it comes from and
//! whether it's changed. A change is kept at once, as always (D26); Save gives it a name and puts it in your sounds.
//! The key lights up when a change is kept and goes quiet after `LIT`; nothing opens and no key press is taken until
//! it's clicked. Save as turns the line into a name field: while it's open the keys are the field's, all of them.

use crate::textfield::{Edit, Field};
use qrs_ui::tip::Tip;
use std::collections::BTreeMap;

use super::*;
use crate::room::rigs::{self, Rig, RoomState};
use crate::soundlinks::{self, ANY_TONE, NAME_MAX, Taken};
use serde_json::Value;

/// How long the Save key stays lit after an edit.
pub(super) const LIT: Duration = Duration::from_secs(20);
/// The tone stays put this long after an edit while the pointer is over the tile.
const SETTLE: Duration = Duration::from_secs(4);
/// How long the key glows when it first lights, seconds.
const GLOW: f32 = 1.4;

/// Where what plays comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Plays {
    /// The song's tone as RS has it.
    Own,
    /// The song's tone, changed.
    Changed,
    /// A saved sound. `missing`: how many of its captures this computer doesn't have.
    Sound {
        name: String,
        edited: bool,
        missing: usize,
    },
    /// Your board is a starting rig, untouched.
    Starter(String),
    /// Your board, not saved as a sound.
    Yours,
}

impl Plays {
    /// There's something to save.
    pub fn unsaved(&self) -> bool {
        matches!(
            self,
            Plays::Changed | Plays::Yours | Plays::Sound { edited: true, .. }
        )
    }
}

/// A key at the end of the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Over the sound it came from.
    Save,
    /// As a new sound: asks for a name.
    SaveAs,
    /// The last edit back, else the sound picked last.
    Undo,
    /// The sound just saved from your board, on this song from now on.
    UseHere,
    /// Back to the song's tones.
    SongTones,
}

/// What else the line's keys depend on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Around {
    /// There's an edit to take back.
    pub can_undo: bool,
    /// A sound was picked a moment ago.
    pub picked: bool,
    /// Your board was saved as a sound a moment ago.
    pub saved: bool,
    /// Your board plays over a song that has tones.
    pub over_song: bool,
}

/// The keys at the line's end, left to right; the main one is last.
pub fn acts_for(plays: &Plays, a: Around) -> Vec<Act> {
    let mut out = Vec::new();
    if plays.unsaved() {
        if a.can_undo || a.picked {
            out.push(Act::Undo);
        }
        out.push(Act::SaveAs);
        // (a sound playing our models in place of captures that aren't here is never written over by them)
        if matches!(plays, Plays::Sound { missing: 0, .. }) {
            out.push(Act::Save);
        }
    } else if a.picked {
        out.push(Act::Undo);
    } else if a.saved {
        out.push(Act::UseHere);
    } else if a.over_song {
        out.push(Act::SongTones);
    }
    out
}

/// What keeps the tile on the tone it shows while the song moves on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Busy {
    /// A knob, a unit or the wheel is being moved.
    pub control: bool,
    /// The list, the name field or the gear browser is open.
    pub open: bool,
    pub pointer_over: bool,
    pub since_edit: Option<Duration>,
}

/// The tile is in use: the tone it shows stays.
pub fn holds(b: Busy) -> bool {
    b.control || b.open || (b.pointer_over && b.since_edit.is_some_and(|d| d < SETTLE))
}

/// The Save key is lit: an edit on the board shown, not long ago.
pub fn lit(unsaved: bool, since_edit: Option<Duration>) -> bool {
    unsaved && since_edit.is_some_and(|d| d < LIT)
}

/// An edit kept, to offer saving for.
#[derive(Clone, Debug)]
pub(super) struct Offer {
    /// The board it was on (`source_key`).
    pub key: String,
    pub first: Instant,
    pub last: Instant,
}

/// A sound's name being typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Naming {
    pub text: String,
    /// The name offered starts selected: typing replaces it.
    pub field: Field,
    /// A sound has this name already: Enter again writes over it.
    pub taken: Option<String>,
}

/// What a key press did to the name field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    /// Not for a field (a pointer event).
    No,
    Yes,
    Cancel,
    Enter,
}

impl Naming {
    pub fn offer(name: String) -> Naming {
        let mut field = Field::default();
        field.select_all(&name);
        Naming {
            text: name,
            field,
            taken: None,
        }
    }

    /// Every key press and letter is the field's while it's open.
    pub fn key(&mut self, ctx: &egui::Context, ev: &Event) -> Typed {
        if let Some(done) = self.field.event(ctx, &mut self.text, ev, NAME_MAX) {
            if done == Edit::Changed {
                self.taken = None;
            }
            return Typed::Yes;
        }
        match ev {
            Event::Key {
                key, pressed: true, ..
            } => match key {
                Key::Escape => Typed::Cancel,
                Key::Enter => Typed::Enter,
                _ => Typed::Yes,
            },
            Event::Key { .. } | Event::Copy | Event::Cut => Typed::Yes,
            _ => Typed::No,
        }
    }
}

/// What `plays` was worked out from (it's worked out again when one of these changes).
pub(super) struct Known {
    source: Source,
    board: Board,
    ver: u64,
    room: Option<Value>,
    ready: bool,
    plays: Plays,
}

/// Where things are on the tile, for `tools/rigtile-check.py` (drive mode only): logged when they move or go.
#[derive(Default)]
pub(super) struct Spots {
    now: BTreeMap<String, (i32, i32)>,
    pub last: BTreeMap<String, (i32, i32)>,
}

impl Rack {
    /// A thing on the tile, for the driver's log ("at save 1200 340").
    pub(crate) fn spot(&mut self, p: &Painter, name: impl Into<String>, r: Rect) {
        if cfg!(test) || driving() {
            let k = p.pixels_per_point();
            let c = r.center();
            self.board
                .spots
                .now
                .insert(name.into(), ((c.x * k) as i32, (c.y * k) as i32));
        }
    }

    /// The tile is drawn: what moved or went since it was last is logged.
    pub(crate) fn spots_end(&mut self) {
        let s = &mut self.board.spots;
        #[cfg(feature = "shots")]
        if driving() {
            for (n, at) in s.now.iter().filter(|(n, at)| s.last.get(*n) != Some(at)) {
                crate::drive::log(&format!("at {n} {} {}", at.0, at.1));
            }
            for n in s.last.keys().filter(|n| !s.now.contains_key(*n)) {
                crate::drive::log(&format!("gone {n}"));
            }
        }
        s.last = std::mem::take(&mut s.now);
    }

    /// The song's part has no tones of its own and is on a sound as a whole.
    pub(super) fn any_tone(&self) -> bool {
        self.board
            .rig
            .as_ref()
            .is_some_and(|r| r.tones.first().is_some_and(|t| t.key == ANY_TONE))
    }

    /// "lead": the tone's name in words ("" for a whole song).
    pub(super) fn tone_words(&self, i: usize) -> String {
        self.board
            .rig
            .as_ref()
            .and_then(|r| r.tones.get(i))
            .filter(|t| t.key != ANY_TONE)
            .map(|t| t.label.clone())
            .unwrap_or_default()
    }

    /// Where what the tile shows comes from. (While a control is held it's as it was: a change counts once it's
    /// kept.)
    pub(super) fn plays(&mut self, st: &AppState) -> Plays {
        let source = self.source(st);
        let ver = st.userdata.version;
        let ready = crate::captures::is_ready();
        let board = self.board_now(st);
        if let Some(k) = &self.board.known
            && k.source == source
            && k.ver == ver
            && k.ready == ready
            && (self.board.dirty || (k.board == board && k.room.as_ref() == st.config.get("room")))
        {
            return k.plays.clone();
        }
        let plays = match source {
            Source::Song(i) => match self.board.rig.as_ref().map(|r| r.state(i)) {
                Some(pb::SlotState::Sound { edited }) => {
                    let name = self
                        .board
                        .rig
                        .as_ref()
                        .and_then(|r| r.tones.get(i)?.sound.clone())
                        .unwrap_or_default();
                    let missing = soundlinks::sound(&st.userdata, &name).map_or(0, |r| soundlinks::needs(&r));
                    Plays::Sound {
                        name,
                        edited,
                        missing,
                    }
                }
                Some(pb::SlotState::Changed) => Plays::Changed,
                _ => Plays::Own,
            },
            Source::Mine => mine_plays(st, &board),
            Source::Trying(_) => self.trial_plays(st),
        };
        self.board.known = Some(Known {
            source,
            board,
            ver,
            room: st.config.get("room").cloned(),
            ready,
            plays: plays.clone(),
        });
        plays
    }

    /// What plays, as the Rig card names it: what T says when it picks your rig (one name per thing, D982, P61 M5).
    pub(crate) fn said_plays(&mut self, st: &AppState) -> String {
        match self.plays(st) {
            Plays::Yours => "your sound".into(),
            p => self.plays_name(st, &p),
        }
    }

    /// The sound's name for the header.
    pub(super) fn plays_name(&self, st: &AppState, plays: &Plays) -> String {
        if let Some(x) = self.trying() {
            return x.bench.name.clone();
        }
        match plays {
            Plays::Own | Plays::Changed => {
                let w = match self.source(st) {
                    Source::Song(i) => self.tone_words(i),
                    Source::Mine | Source::Trying(_) => String::new(),
                };
                if w.is_empty() {
                    "This song's sound".into()
                } else {
                    format!("Song's own: {w}")
                }
            }
            Plays::Sound { name, .. } | Plays::Starter(name) => name.clone(),
            Plays::Yours => "Your sound".into(),
        }
    }

    /// The line's words, longest first.
    fn plays_line(&self, st: &AppState, plays: &Plays) -> Vec<String> {
        let source = self.source(st);
        let tone = match source {
            Source::Song(i) => self.tone_words(i),
            Source::Mine | Source::Trying(_) => String::new(),
        };
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        match (plays, source) {
            (_, Source::Trying(_)) => s(&["On trial in this song", "On trial"]),
            (Plays::Own, _) => s(&["The song's tone, from RS", "From RS"]),
            (Plays::Changed, _) => s(&["Changed by you", "Changed"]),
            (Plays::Yours, _) => s(&["Not saved as a sound yet", "Not saved yet", "Not saved"]),
            (Plays::Sound { edited: true, .. }, _) => s(&["Changed since you saved it", "Changed"]),
            (Plays::Sound { .. }, Source::Song(_)) if tone.is_empty() => s(&["This song's sound"]),
            (Plays::Sound { .. }, Source::Song(_)) => {
                vec![format!("This song's {tone} tone"), "This song's tone".into()]
            }
            (Plays::Starter(_), _) => s(&["A starting rig"]),
            (Plays::Sound { .. }, Source::Mine) if pb::always_mine(&st.config) => {
                s(&["Your sound on every song", "Your sound"])
            }
            (Plays::Sound { .. }, Source::Mine) => s(&["Your sound"]),
        }
    }

    /// The tile is in use, so the tone it shows stays (D722).
    pub(super) fn tile_busy(&self, ctx: &egui::Context) -> bool {
        let b = &self.board;
        // (a tile folded or scrolled away isn't in use, whatever was left open on it)
        let seen = b.tile_pass + 1 >= ctx.cumulative_pass_nr();
        holds(Busy {
            control: b.drag.is_some() || b.moving.is_some() || b.wheeled.is_some(),
            open: seen && (b.sounds.is_some() || b.naming.is_some() || b.picker.is_some()),
            pointer_over: seen
                && ctx
                    .input(|i| i.pointer.hover_pos())
                    .is_some_and(|m| b.tile_rect.contains(m)),
            since_edit: b.edited_at.map(|t| t.elapsed()),
        })
    }

    /// An edit was kept: the Save key lights (and glows, unless it's lit already).
    pub(super) fn offer_save(&mut self, st: &AppState) {
        let key = self.source_key(st);
        let now = Instant::now();
        let first = match &self.board.offer {
            Some(o) if o.key == key && o.last.elapsed() < LIT => o.first,
            _ => now,
        };
        self.board.offer = Some(Offer {
            key,
            first,
            last: now,
        });
        self.board.saved_mine = None;
    }

    // -- saving -----------------------------------------------------------------------------------------------------

    /// How many other songs a sound is on.
    fn others_on(&self, st: &AppState, name: &str) -> usize {
        let here = self
            .board
            .rig
            .as_ref()
            .and_then(|r| r.origin(0, &self.song.title));
        soundlinks::songs_on(&st.userdata, name, here.as_ref())
    }

    /// Save over the sound it came from.
    pub(super) fn save_over(&mut self, st: &mut AppState) {
        self.board_commit(st);
        match self.plays(st) {
            Plays::Sound { name, missing: 0, .. } => {
                let _ = self.save_named(st, &name, true);
            }
            _ => self.name_it(st),
        }
    }

    /// Open the name field, with a name to take or type over.
    pub(super) fn name_it(&mut self, st: &mut AppState) {
        self.board_commit(st);
        let name = match self.source(st) {
            Source::Song(i) => soundlinks::default_name(&st.userdata, &self.song.title, &self.tone_words(i)),
            Source::Mine => {
                let s = RoomState::load(&st.config);
                soundlinks::default_name(&st.userdata, &s.rig.unwrap_or(s.based_on), "")
            }
            Source::Trying(_) => soundlinks::default_name(&st.userdata, &self.board_title(st), ""),
        };
        self.board.naming = Some(Naming::offer(name));
        self.board.sounds = None;
        self.board.picker = None;
    }

    /// Enter in the name field, or its Save key.
    pub(super) fn name_done(&mut self, st: &mut AppState) {
        let Some(mut n) = self.board.naming.take() else {
            return;
        };
        let name = n.text.trim().to_string();
        if name.is_empty() {
            self.board.naming = Some(n);
            return;
        }
        let replace = n.taken.as_ref().is_some_and(|t| soundlinks::same_name(t, &name));
        if let Err(Taken(kept)) = self.save_named(st, &name, replace) {
            n.taken = Some(kept);
            n.field.end();
            self.board.naming = Some(n);
        }
    }

    /// What plays, saved as the sound `name`: the song's tone is on it from now on, or your board is it.
    pub(crate) fn save_named(&mut self, st: &mut AppState, name: &str, replace: bool) -> Result<(), Taken> {
        // (your board is this sound and untouched: it goes along when the sound changes)
        let along = matches!(
            mine_plays(st, &pb::my_board(&st.config)),
            Plays::Sound { name: n, edited: false, .. } if soundlinks::same_name(&n, name)
        );
        let (r, mut tail) = match self.source(st) {
            Source::Song(i) => {
                let title = self.song.title.clone();
                let Some(rig) = self.board.rig.as_mut() else {
                    return Ok(());
                };
                let r = rig.save_as(i, name, &title, replace, &mut st.userdata)?;
                if along {
                    pb::set_my_board(&mut st.config, &rigs::sound_board(&r).renewed());
                    rigs::state_for(&r).save(&mut st.config);
                    self.board.mine = None;
                }
                // (it's this song's from now on: the next time the song opens, its tones are what plays)
                pb::set_follow(&mut st.config, true);
                let w = self.tone_words(i);
                let tail = if w.is_empty() {
                    "this song's sound from now on".to_string()
                } else {
                    format!("this song's {w} tone from now on")
                };
                (r, tail)
            }
            Source::Mine => {
                let b = self.mine(st).clone();
                let r = save_mine(st, name, &b, replace)?;
                soundlinks::note_level(&mut st.userdata, &r.name, pb::my_level_app(&st.config));
                if let Some(rig) = self.board.rig.as_mut() {
                    rig.resolve(&st.userdata);
                }
                self.title = Some(r.name.clone());
                self.board.saved_mine = Some((self.source_key(st), Instant::now()));
                (r, "in your sounds".to_string())
            }
            Source::Trying(_) => (self.trial_saved(st, name, replace)?, "in your sounds".to_string()),
        };
        st.save_config();
        self.board.offer = None;
        self.board.naming = None;
        self.board.tile_preset = None;
        let n = if replace { self.others_on(st, &r.name) } else { 0 };
        if n > 0 {
            tail = format!("{n} other song{} changed with it", if n == 1 { "" } else { "s" });
        }
        self.say(
            format!("Saved \u{201c}{}\u{201d}", r.name),
            format!("  \u{b7}  {tail}"),
        );
        self.board.linger = true;
        Ok(())
    }

    /// A key of the line, clicked.
    pub(super) fn tile_act(&mut self, st: &mut AppState, act: Act) {
        match act {
            Act::Save => self.save_over(st),
            Act::SaveAs => self.name_it(st),
            Act::Undo => {
                self.board_commit(st);
                if self.can_undo() {
                    self.undo_edit(st);
                } else {
                    self.pick_undo(st);
                }
            }
            Act::UseHere => self.use_for_song(st),
            Act::SongTones => self.set_follow(st, true),
        }
    }

    // -- drawing ----------------------------------------------------------------------------------------------------

    /// The sound's name in the header, in `r`: a quiet drop-down that lists your sounds in place of the unit below. A
    /// dot marks a change that isn't saved.
    pub(super) fn sound_chip(&mut self, ui: &Ui, r: Rect, name: &str, on: bool, unsaved: bool) {
        let p = ui.painter().clone();
        let th = t();
        let open = self.sounds_open();
        let resp = interact(ui, r, "board-sounds", Sense::click());
        paint::inset(&p, r, Some(px(9.0)), 2.0, Fill::Base);
        if resp.hovered() || open {
            p.rect_stroke(
                r,
                px(9.0),
                Stroke::new(1.2, th.accent.gamma_multiply(if open { 0.8 } else { 0.5 })),
                egui::StrokeKind::Inside,
            );
        }
        let cy = r.center().y;
        let mut x = r.min.x + px(10.0);
        if unsaved {
            p.circle_filled(pos2(x + px(2.0), cy), px(3.0), th.accent);
            x += px(11.0);
        }
        qrs_ui::icons::icon(
            &p,
            if open { Icon::Up } else { Icon::Down },
            pos2(r.max.x - px(13.0), cy),
            12.0,
            th.text_2,
        );
        let ns = Style::new(13.0, 800, if on { th.accent_ink } else { th.caption });
        let shown = text::fit_tipped(ui.ctx(), name, ns, r.max.x - px(24.0) - x);
        text::draw(&p, &shown, pos2(x, cy), Align2::LEFT_CENTER, ns, None);
        self.spot(&p, "sounds", r);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        // (open, the list says what it is: the tip would only cover the pills)
        if resp.hovered() && !open {
            self.tip = Some((
                Tip::new(if shown == name && !on {
                    "The song's tone, or yours".to_string()
                } else if shown == name {
                    "Your sounds: pick one".to_string()
                } else {
                    name.to_string()
                })
                .keys("Shift T"),
                pos2(r.center().x, r.max.y + px(4.0)),
                Align2::CENTER_TOP,
            ));
        }
        if resp.clicked() {
            self.sounds_toggle();
        }
    }

    /// The two lines under the tones, in `r`: what plays with its keys, and the rig in plain words; or the name
    /// field.
    pub(super) fn source_lines(&mut self, ui: &Ui, st: &mut AppState, r: Rect) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        if self.board.naming.is_some() {
            return self.name_field(ui, st, r);
        }
        let plays = self.plays(st);
        let key = self.source_key(st);
        let mine = matches!(self.source(st), Source::Mine);
        let offered = self.board.offer.as_ref().filter(|o| o.key == key);
        let lit_now = lit(plays.unsaved(), offered.map(|o| o.last.elapsed()));
        let glow = offered.map_or(0.0, |o| 1.0 - o.first.elapsed().as_secs_f32() / GLOW);
        let saved = mine
            && self
                .board
                .saved_mine
                .as_ref()
                .is_some_and(|(k, t)| *k == key && t.elapsed() < LIT);
        let acts = acts_for(
            &plays,
            Around {
                can_undo: self.can_undo(),
                picked: self.pick_here(st).is_some_and(|d| d < LIT),
                saved,
                over_song: self.trying().is_some() || mine && self.board.rig.is_some(),
            },
        );
        if !acts.is_empty() {
            // (the key goes quiet by itself, with the song paused too)
            let soon = if lit_now && glow > 0.0 { 16 } else { 1000 };
            ctx.request_repaint_after(Duration::from_millis(soon));
        }
        let row = px(22.0);
        let cy = r.min.y + row / 2.0;
        let size = 12.0;
        let from_sound = matches!(plays, Plays::Sound { .. });
        let wide = |a: Act, short: bool| -> (&'static str, f32) {
            let main = acts.last() == Some(&a) && lit_now;
            let l = match a {
                Act::Save => "Save",
                Act::SaveAs if from_sound => "Save as\u{2026}",
                Act::SaveAs if main || short => "Save\u{2026}",
                Act::SaveAs => "Save as a sound\u{2026}",
                Act::Undo => "Undo",
                Act::UseHere if short => "Use here",
                Act::UseHere => "Use it for this song",
                Act::SongTones if short => "Song's tones",
                Act::SongTones => "Back to the song's tones",
            };
            let pad = if main { px(24.0) } else { px(14.0) };
            (l, text::width(&ctx, l, Style::new(size, 800, th.text)) + pad)
        };
        let gap = px(4.0);
        let total = |short: bool| acts.iter().map(|a| wide(*a, short).1 + gap).sum::<f32>();
        // the words give way before a key does, then the keys take their short names
        let ws = Style::new(12.0, 700, if plays.unsaved() { th.text } else { th.text_2 });
        let words = self.plays_line(st, &plays);
        let x0 = r.min.x + px(4.0);
        let fits = |short: bool| {
            let room = r.max.x - x0 - total(short) - px(6.0);
            words.iter().find(|w| text::width(&ctx, w, ws) <= room).cloned()
        };
        let (short, said) = match fits(false) {
            Some(w) => (false, Some(w)),
            None => (true, fits(true)),
        };
        if let Some(w) = said {
            text::draw(&p, &w, pos2(x0, cy), Align2::LEFT_CENTER, ws, None);
        }
        let mut x = r.max.x;
        let mut did = None;
        for (i, a) in acts.iter().enumerate().rev() {
            let (label, w) = wide(*a, short);
            let on = i + 1 == acts.len() && lit_now;
            let kr = Rect::from_min_size(pos2(x - w, r.min.y), vec2(w, row));
            x = kr.min.x - gap;
            let resp = interact(ui, kr, ("board-act", *a as u8), Sense::click());
            let hot = resp.hovered() && !self.board.inert;
            let ink = if on {
                if glow > 0.0 {
                    paint::glow(&p, kr, th.accent, 8.0, Some(0.7 * glow), Some(px(8.0)));
                }
                keys::key_face(&p, kr, Some(px(8.0)), true, resp.is_pointer_button_down_on());
                keys::key_ink(true)
            } else if hot {
                p.rect_filled(kr, px(8.0), th.base_hi.gamma_multiply(0.6));
                th.accent_ink
            } else {
                th.text_2
            };
            text::draw(
                &p,
                label,
                kr.center(),
                Align2::CENTER_CENTER,
                Style::new(size, if on { 800 } else { 700 }, ink),
                None,
            );
            self.spot(
                &p,
                match a {
                    Act::Save => "save",
                    Act::SaveAs => "saveas",
                    Act::Undo => "undo",
                    Act::UseHere => "usehere",
                    Act::SongTones => "songtones",
                },
                kr,
            );
            if on {
                self.spot(&p, "lit", kr);
            }
            if hot {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                self.tip = Some((
                    Tip::new(self.act_tip(st, *a, &plays)),
                    pos2(kr.center().x, kr.max.y + px(4.0)),
                    Align2::CENTER_TOP,
                ));
            }
            if resp.clicked() && !self.board.inert {
                did = Some(*a);
            }
        }
        // the rig in plain words, its NAM mark at the end (P41.3, P54.16)
        let b_now = self.board_now(st);
        let cy = r.max.y - px(8.0);
        let mw = if on_nam(&b_now) {
            qrs_ui::capmark::badge(&p, pos2(r.max.x - px(4.0), cy), Align2::RIGHT_CENTER, 14.0).width()
                + px(10.0)
        } else {
            0.0
        };
        let chain = match &plays {
            Plays::Sound { missing: 1.., .. } => "Playing our amp: its capture isn't on this computer".into(),
            _ => crate::room::plain::chain_words(&b_now),
        };
        // (whole units, then how many more: "Noise gate → Overdrive pedal  +3"; cut mid-name it read "Fender-styl…"
        // at 980 wide, QA P57.28)
        let style = Style::new(10.5, 600, th.caption);
        let room = r.max.x - x0 - px(4.0) - mw;
        let chain = whole_units(&ctx, &chain, style, room);
        text::draw(&p, &chain, pos2(x0, cy), Align2::LEFT_CENTER, style, Some(room));
        if let Some(a) = did {
            self.tile_act(st, a);
        }
    }

    fn act_tip(&self, st: &AppState, a: Act, plays: &Plays) -> String {
        match (a, plays) {
            (Act::Save, Plays::Sound { name, .. }) => match self.others_on(st, name) {
                0 => format!("Save over \u{201c}{name}\u{201d}"),
                n => format!(
                    "Save over \u{201c}{name}\u{201d}: {n} other song{} it too",
                    if n == 1 { " uses" } else { "s use" }
                ),
            },
            (Act::Save | Act::SaveAs, _) => "Give it a name and keep it in your sounds".into(),
            (Act::Undo, _) => match (self.undo_label(), self.board.steps.last()) {
                (Some(l), _) => format!("Take back: {l}"),
                (None, Some(s)) => format!("Back to {}", s.label),
                (None, None) => "Take it back".into(),
            },
            (Act::UseHere, _) => "This song plays this sound from now on".into(),
            (Act::SongTones, _) => "The song's tones again, changing as the song does".into(),
        }
    }

    /// The name field, in the lines' place.
    fn name_field(&mut self, ui: &Ui, st: &mut AppState, r: Rect) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let Some(n) = self.board.naming.clone() else {
            return;
        };
        let row = px(24.0);
        let label = if n.taken.is_some() { "Replace" } else { "Save" };
        let sw = text::width(&ctx, label, Style::new(12.0, 800, th.text)) + px(24.0);
        let xr = Rect::from_min_size(pos2(r.max.x - px(22.0), r.min.y + px(1.0)), Vec2::splat(px(22.0)));
        let sr = Rect::from_min_size(pos2(xr.min.x - px(6.0) - sw, r.min.y), vec2(sw, row));
        let fr = Rect::from_min_max(r.min, pos2(sr.min.x - px(6.0), r.min.y + row));
        paint::inset(&p, fr, Some(px(8.0)), 2.0, Fill::Base);
        p.rect_stroke(
            fr,
            px(8.0),
            Stroke::new(1.5, th.accent.gamma_multiply(0.8)),
            egui::StrokeKind::Inside,
        );
        // (a name longer than the field shows its end, where the typing is)
        let ts = Style::new(13.0, 800, th.text);
        let w = text::width(&ctx, &n.text, ts);
        let (a, b) = (fr.min.x + px(9.0), fr.max.x - px(9.0));
        let tx = if w > b - a { b - w } else { a };
        let fp = p.with_clip_rect(Rect::from_min_max(
            pos2(a - px(2.0), fr.min.y),
            pos2(b + px(3.0), fr.max.y),
        ));
        n.field
            .paint(&fp, &n.text, ts, tx, fr.center().y, 15.0, f32::INFINITY);
        text::draw(
            &fp,
            &n.text,
            pos2(tx, fr.center().y),
            Align2::LEFT_CENTER,
            ts,
            None,
        );
        let save = interact(ui, sr, "board-name-save", Sense::click());
        keys::key_face(&p, sr, Some(px(8.0)), true, save.is_pointer_button_down_on());
        text::draw(
            &p,
            label,
            sr.center(),
            Align2::CENTER_CENTER,
            Style::new(12.0, 800, keys::key_ink(true)),
            None,
        );
        self.spot(&p, "name", fr);
        self.spot(&p, "name-save", sr);
        if save.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        let close = widgets::round_button(ui, xr, "board-name-x", Icon::X, 9.0, RoundKind::Ivory, false);
        let hint: Vec<String> = match &n.taken {
            Some(t) => {
                let on = match self.others_on(st, t) {
                    0 => String::new(),
                    1 => ", and 1 other song changes".into(),
                    k => format!(", and {k} other songs change"),
                };
                vec![
                    format!("Enter again replaces \u{201c}{t}\u{201d}{on}"),
                    format!("Enter again replaces \u{201c}{t}\u{201d}"),
                    "That name is taken: Enter again replaces it".into(),
                    "Enter again replaces it".into(),
                ]
            }
            None => vec!["Enter saves \u{b7} Esc cancels".into()],
        };
        let hs = if n.taken.is_some() {
            Style::new(10.5, 700, th.accent_ink)
        } else {
            Style::new(10.5, 600, th.caption)
        };
        let room = r.width() - px(8.0);
        let refs: Vec<&str> = hint.iter().map(String::as_str).collect();
        text::draw(
            &p,
            &text::first_fit(&ctx, &refs, hs, room),
            pos2(r.min.x + px(4.0), r.max.y - px(8.0)),
            Align2::LEFT_CENTER,
            hs,
            Some(room),
        );
        // (a click anywhere off the tile is back to playing: the field lets the keys go)
        let tile = self.board.tile_rect;
        let away = ctx.input(|i| {
            i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|m| !tile.contains(m))
        });
        if save.clicked() {
            self.name_done(st);
        } else if close.clicked() || away {
            self.board.naming = None;
        }
    }
}

/// A script drives the app (D180; never in the shared builds).
fn driving() -> bool {
    #[cfg(feature = "shots")]
    return crate::drive::on();
    #[cfg(not(feature = "shots"))]
    false
}

/// The board plays on a NAM capture.
pub(super) fn on_nam(b: &Board) -> bool {
    b.blocks
        .iter()
        .any(|x| x.on && x.asset != 0 && matches!(x.def().id, "amp_nam" | "pedal_nam"))
}

/// Where your own board (`now`) comes from: the amp room's saved sound, a starting rig, or neither.
pub(super) fn mine_plays(st: &AppState, now: &Board) -> Plays {
    let s = RoomState::load(&st.config);
    if let Some(r) = s.rig.as_ref().and_then(|n| soundlinks::sound(&st.userdata, n)) {
        return Plays::Sound {
            edited: !rigs::unedited(&r, s.scene, now),
            missing: soundlinks::needs(&r),
            name: r.name,
        };
    }
    let starter = if st.config.get("tone_board").is_none() {
        rigs::starters().first()
    } else {
        rigs::starters()
            .iter()
            .find(|(n, b)| n.eq_ignore_ascii_case(&s.based_on) && rigs::same_sound(b, now))
    };
    match starter {
        Some((n, _)) => Plays::Starter(n.to_string()),
        None => Plays::Yours,
    }
}

/// Your board saved as a sound, as the amp room saves it: its scenes go with it, the one playing as it is now, and
/// the room is on the sound.
fn save_mine(st: &mut AppState, name: &str, b: &Board, replace: bool) -> Result<Rig, Taken> {
    let mut s = RoomState::load(&st.config);
    let mut r = soundlinks::save_sound(&mut st.userdata, name, b, None, replace)?;
    if s.scenes.iter().any(Option::is_some) {
        s.scenes[s.scene] = Some(b.clone());
    }
    r.scenes = s.scenes.clone();
    r.names = s.names.clone();
    if !s.rig.as_ref().is_some_and(|n| soundlinks::same_name(n, &r.name)) {
        r.based_on = s.rig.take().unwrap_or(std::mem::take(&mut s.based_on));
    }
    rigs::store(&mut st.userdata, &r);
    soundlinks::measure_later(&st.userdata, &r.name);
    s.rig = Some(r.name.clone());
    s.based_on = r.based_on.clone();
    s.save(&mut st.config);
    Ok(r)
}

/// A rig's line ("A → B → C") as the units that fit `room` whole and how many more ("A → B  +1"); as it is when it
/// fits, or when not even the first unit does.
fn whole_units(ctx: &egui::Context, line: &str, st: Style, room: f32) -> String {
    if text::width(ctx, line, st) <= room {
        return line.to_string();
    }
    let parts: Vec<&str> = line.split(" \u{2192} ").collect();
    for k in (1..parts.len()).rev() {
        let s = format!("{}  +{}", parts[..k].join(" \u{2192} "), parts.len() - k);
        if text::width(ctx, &s, st) <= room {
            return s;
        }
    }
    line.to_string()
}
