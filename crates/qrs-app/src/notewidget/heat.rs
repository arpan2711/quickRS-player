//! The quickRS Widget's heat strip (P25, new in quickRS; D65, D68), the All view's last: two necks (the widget's one
//! `Neck`: 12 frets following the newest note, or all 24, P54.25), where the notes just played are. Each note lights up where it's played and fades over `FADE` seconds,
//! from a hot red through ultraviolet to a deep blue, so a fast lick lights a trail across the neck that fades in the
//! order it was played. TAB: the open song's chart, every note and chord note as it passes the now-line (paused, the
//! trail holds still). YOU: always on, song or not, a best guess from the sound: a single note goes where the hand
//! most likely is (the string whose fret is inside or nearest a four-fret hand, which moves to follow), a chord as the
//! chord strip's shape. The right-click menu's "Forget" clears both.

use std::collections::VecDeque;

use eframe::egui;
use egui::{Align2, Color32, Pos2, Rect, Stroke};
use qrs_formats::model::Arrangement;
use qrs_ui::raster::mix;
use qrs_ui::text::Style;

use super::layout::StripBox;
use super::neck::Neck;
use super::{pal, pil_text};

/// How long a note glows after it's played (seconds of playing), from full to nothing.
pub const FADE: f64 = 2.5;
/// A rise in the input's level this many times over is a pluck (a note played again on the same fret).
const PLUCK: f32 = 1.8;

/// Where notes landed in the last `FADE` seconds: (when, string, fret), oldest first.
#[derive(Default)]
pub struct Heat {
    hits: VecDeque<(f64, usize, i32)>,
}

impl Heat {
    pub fn add(&mut self, t: f64, string: usize, fret: i32) {
        if (0..=24).contains(&fret) {
            self.hits.push_back((t, string, fret));
        }
    }

    /// Forget what has faded out by `t`.
    pub fn keep(&mut self, t: f64) {
        while self.hits.front().is_some_and(|h| h.0 <= t - FADE) {
            self.hits.pop_front();
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.hits.len()
    }

    /// How brightly each spot glows at `now` (1 just played, fading to 0 over `FADE`; a spot played again glows
    /// from its latest), per string (`n` of them, low first) and fret (0 the open string to 24).
    pub fn grid(&self, n: usize, now: f64) -> Vec<[f32; 25]> {
        let mut g = vec![[0.0f32; 25]; n];
        for &(t, s, f) in &self.hits {
            let glow = (1.0 - (now - t).max(0.0) / FADE) as f32;
            if s < n && glow > 0.0 {
                let c = &mut g[s][f as usize];
                *c = c.max(glow);
            }
        }
        g
    }

    /// The fret of the note played last (an open string's 0 left out), still glowing at `now`.
    pub fn newest(&self, now: f64) -> Option<(f64, i32)> {
        self.hits
            .iter()
            .rev()
            .find(|h| h.2 > 0 && now - h.0 < FADE)
            .map(|h| (h.0, h.2))
    }

    /// The notes still glowing at `now`.
    pub fn lit(&self, now: f64) -> usize {
        self.hits.iter().filter(|h| now - h.0 < FADE).count()
    }

    pub fn clear(&mut self) {
        self.hits.clear();
    }
}

/// Where a note `midi` is most likely played, on `strings` (open MIDI, low first), with the hand's index finger at
/// fret `hand` (it covers `hand` to `hand + 3`): the fret inside the hand, else the nearest one outside it (an open
/// string free near the nut, dearer up the neck), the lower fret on a tie. The hand moves to cover a fretted note.
pub fn place(midi: i32, strings: &[i32], hand: &mut i32) -> Option<(usize, i32)> {
    let cost = |f: i32| -> f32 {
        if f == 0 {
            if *hand <= 4 { 0.0 } else { 2.5 }
        } else {
            (*hand - f).max(0) as f32 + (f - (*hand + 3)).max(0) as f32
        }
    };
    let (s, f) = strings
        .iter()
        .enumerate()
        .map(|(s, &open)| (s, midi - open))
        .filter(|&(_, f)| (0..=24).contains(&f))
        .min_by(|a, b| (cost(a.1) + 0.01 * a.1 as f32).total_cmp(&(cost(b.1) + 0.01 * b.1 as f32)))?;
    if f > 0 {
        if f < *hand {
            *hand = f;
        } else if f > *hand + 3 {
            *hand = f - 3;
        }
    }
    Some((s, f))
}

/// The heat strip's state: the two maps and what they're fed from.
pub struct HeatStrip {
    pub tab: Heat,
    pub you: Heat,
    /// Seconds of the song played (the tab's clock: it stops when the song does), and the chart time last seen.
    played: f64,
    /// The time of the last listen (your notes' clock).
    heard: f64,
    last_pos: Option<f64>,
    /// The song: none open, paused or playing.
    song: Option<bool>,
    /// The hand's index finger (fret) for single notes.
    hand: i32,
    /// The note held at the last listen, the input's level then, and the chord shape last counted.
    last_note: Option<i32>,
    last_level: f32,
    last_shape: Option<Vec<i32>>,
    /// Strings the neck has under the chart's (a 5-string bass's low B under a 4-string part, P53.1): the chart's
    /// string `s` is the neck's `s + off`.
    pub off: usize,
}

impl Default for HeatStrip {
    fn default() -> Self {
        HeatStrip {
            tab: Heat::default(),
            you: Heat::default(),
            played: 0.0,
            heard: 0.0,
            last_pos: None,
            song: None,
            hand: 1,
            last_note: None,
            last_level: 0.0,
            last_shape: None,
            off: 0,
        }
    }
}

impl HeatStrip {
    /// Every listen: the chart's notes that passed the now-line since the last one (`song` is the open part, the
    /// chart time at the now-line and whether it's playing; `dt` the seconds since the last listen). A jump (a seek,
    /// a loop back) adds nothing.
    pub fn song(&mut self, song: Option<(&Arrangement, f64, bool)>, dt: f64, n: usize) {
        let Some((arr, now, playing)) = song else {
            self.song = None;
            self.last_pos = None;
            return;
        };
        self.song = Some(playing);
        if playing {
            self.played += dt;
            if let Some(from) = self.last_pos
                && now > from
                && now - from < 1.0
            {
                let t = self.played;
                let passed = |time: f64| time > from && time <= now;
                for note in arr.notes.iter().filter(|x| passed(x.time)) {
                    self.add_tab(t, note.string, note.fret, n);
                }
                for c in arr.chords.iter().filter(|x| passed(x.time)) {
                    if c.notes.is_empty() {
                        for (s, &f) in c.frets.iter().enumerate() {
                            self.add_tab(t, s as i32, f, n);
                        }
                    } else {
                        for note in &c.notes {
                            self.add_tab(t, note.string, note.fret, n);
                        }
                    }
                }
            }
        }
        self.last_pos = Some(now);
        self.tab.keep(self.played);
    }

    fn add_tab(&mut self, t: f64, s: i32, f: i32, n: usize) {
        let Ok(s) = usize::try_from(s).map(|s| s + self.off) else {
            return;
        };
        if s < n && f >= 0 {
            self.tab.add(t, s, f);
        }
    }

    /// Every listen, at `t` seconds: what you played, from the sound. `note` is the note sounding now (None while
    /// it's unclear or quiet), `held` the note still shown, `chord` the chord strip's shape while a chord of three
    /// or more notes rings, `level` the input's level.
    pub fn listen(
        &mut self,
        t: f64,
        note: Option<i32>,
        held: Option<i32>,
        chord: Option<&[i32]>,
        level: f32,
        strings: &[i32],
    ) {
        self.heard = t;
        let pluck = level > 0.01 && level > self.last_level * PLUCK;
        self.last_level = level;
        if let Some(shape) = chord {
            if pluck || self.last_shape.as_deref() != Some(shape) {
                for (s, &f) in shape.iter().enumerate().take(strings.len()) {
                    self.you.add(t, s, f);
                }
                if let Some(&lo) = shape.iter().filter(|&&f| f > 0).min() {
                    self.hand = lo;
                }
                self.last_shape = Some(shape.to_vec());
            }
        } else if let Some(m) = note
            && (pluck || self.last_note != Some(m))
            && let Some((s, f)) = place(m, strings, &mut self.hand)
        {
            self.you.add(t, s, f);
        }
        if chord.is_none() {
            self.last_shape = None;
        }
        self.last_note = held;
        self.you.keep(t);
    }

    /// What the strip draws, into the widget's fingerprint (P57.4): the glow fades with each neck's clock, so the
    /// clock counts only while something on that neck is lit.
    pub fn picture(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.song.hash(h);
        for (heat, now) in [(&self.tab, self.played), (&self.you, self.heard)] {
            let lit = heat.lit(now);
            lit.hash(h);
            if lit > 0 {
                now.to_bits().hash(h);
                heat.hits.len().hash(h);
            }
        }
    }

    /// The newest note on either neck (what a following neck follows, D401).
    pub fn newest(&self) -> Option<i32> {
        match (self.tab.newest(self.played), self.you.newest(self.heard)) {
            (Some(a), Some(b)) => Some(if a.0 - self.played > b.0 - self.heard {
                a.1
            } else {
                b.1
            }),
            (a, b) => a.or(b).map(|x| x.1),
        }
    }

    /// The notes lit, for a folded strip: "TAB 12  ·  YOU 10 notes lit".
    pub fn summary(&self) -> String {
        format!(
            "TAB {}  \u{b7}  YOU {} notes lit",
            self.tab.lit(self.played),
            self.you.lit(self.heard)
        )
    }

    pub fn reset(&mut self) {
        self.tab.clear();
        self.you.clear();
        self.hand = 1;
        self.last_shape = None;
    }

    #[cfg(any(test, feature = "shots"))]
    /// Screenshot mode: a run up an A minor pentatonic box at the fifth fret, the last notes just played (the first
    /// ones fading), and you a little behind it.
    pub fn stage(&mut self, strings: &[i32]) {
        self.reset();
        self.song = Some(true);
        (self.played, self.heard) = (FADE, FADE);
        let boxed = [
            (0, 5),
            (0, 8),
            (1, 5),
            (1, 7),
            (2, 5),
            (2, 7),
            (3, 5),
            (3, 7),
            (4, 5),
            (4, 8),
            (5, 5),
            (5, 8),
        ];
        for (i, &(s, f)) in boxed.iter().enumerate() {
            let t = FADE * (i as f64 + 1.0) / boxed.len() as f64;
            self.tab.add(t, s, f);
            if i + 2 < boxed.len() {
                self.you.add(t + 0.2, s.min(strings.len() - 1), f);
            }
        }
    }

    /// The strip's two rows over its sunken box (the background has it): each neck's name, how many notes, and its
    /// map (`neck` lays a neck on a board: the widget's span and fret window).
    pub fn draw(
        &self,
        p: &egui::Painter,
        u: f32,
        at: &impl Fn(f32, f32) -> Pos2,
        sb: &StripBox,
        strings: &[i32],
        neck: &dyn Fn(Rect) -> Neck,
    ) {
        let st = |size: f32, weight: u16, color: Color32| Style::new(size * u, weight, color);
        let tab_says = match self.song {
            None => "no song open",
            Some(false) => "paused",
            Some(true) => "from the tab",
        };
        let rows = [
            ("TAB", &self.tab, self.played, tab_says),
            ("YOU", &self.you, self.heard, "best guess, by ear"),
        ];
        for (row, (name, heat, now, says)) in rows.into_iter().enumerate() {
            let board = sb.board(row);
            let x = sb.x();
            pil_text(
                p,
                name,
                at(x, board.min.y),
                Align2::LEFT_TOP,
                st(15.0, 800, pal().fg),
            );
            let n = heat.lit(now);
            pil_text(
                p,
                &format!("{n} note{} lit", if n == 1 { "" } else { "s" }),
                at(x, board.min.y + 22.0),
                Align2::LEFT_TOP,
                st(11.0, 600, pal().sub),
            );
            pil_text(
                p,
                says,
                at(x, board.min.y + 39.0),
                Align2::LEFT_TOP,
                st(9.0, 500, pal().dim),
            );
            draw_map(p, u, at, &neck(board), strings, &heat.grid(strings.len(), now));
        }
    }
}

/// A note's glow from faded to just played (`t` 0 to 1): a deep blue, ultraviolet, a hot red.
pub fn heat_color(t: f32) -> Color32 {
    const STOPS: [(f32, Color32); 4] = [
        (0.0, Color32::from_rgb(0x1e, 0x3a, 0x9a)),
        (0.4, Color32::from_rgb(0x5a, 0x3c, 0xe6)),
        (0.7, Color32::from_rgb(0xa8, 0x48, 0xf0)),
        (1.0, Color32::from_rgb(0xff, 0x4a, 0x6a)),
    ];
    let t = t.clamp(0.0, 1.0);
    let i = STOPS
        .iter()
        .rposition(|s| s.0 <= t)
        .unwrap_or(0)
        .min(STOPS.len() - 2);
    let (a, b) = (STOPS[i], STOPS[i + 1]);
    mix(a.1, b.1, (t - a.0) / (b.0 - a.0))
}

/// A neck, each spot played a cell in its glow's colour, fading out (and shrinking a little) as the glow does; the
/// open strings in the column left of the nut.
fn draw_map(
    p: &egui::Painter,
    u: f32,
    at: &impl Fn(f32, f32) -> Pos2,
    neck: &Neck,
    strings: &[i32],
    grid: &[[f32; 25]],
) {
    neck.draw(p, u, at, true, &|_, _| false);
    let n = strings.len().min(neck.n);
    let (cw, ch) = (neck.fw() * 0.84, (neck.gap() * 0.8).min(11.0));
    for (s, row) in grid.iter().enumerate().take(n) {
        for (f, &t) in row.iter().enumerate() {
            if t <= 0.0 || !neck.shows(f as i32) {
                continue;
            }
            let c = at(neck.fx(f as i32), neck.sy(s));
            let w = if f == 0 { cw.min(14.0) } else { cw };
            let r = Rect::from_center_size(c, egui::vec2(w, ch) * u);
            let r = r.shrink((1.0 - t) * 1.5 * u);
            let painter = neck.painter(p, at, f as i32);
            painter.rect_filled(r, 3.0 * u, heat_color(t).gamma_multiply(0.2 + 0.8 * t));
            // just played: a bright edge
            if t > 0.85 {
                let edge = Color32::from_rgb(0xff, 0xd0, 0xd8).gamma_multiply((t - 0.85) / 0.15);
                painter.rect_stroke(r, 3.0 * u, Stroke::new(u, edge), egui::StrokeKind::Inside);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::model::{Chord, GUITAR_OPEN_MIDI, Note};

    const E: [i32; 6] = GUITAR_OPEN_MIDI;

    #[test]
    fn a_note_goes_where_the_hand_is() {
        let mut hand = 1;
        // open position: E4 is the open top string, A3 the G string's second fret
        assert_eq!(place(64, &E, &mut hand), Some((5, 0)));
        assert_eq!(place(57, &E, &mut hand), Some((3, 2)));
        // the hand at the fifth fret: A3 on the D string's seventh, and E4 fretted, not open
        hand = 5;
        assert_eq!(place(57, &E, &mut hand), Some((2, 7)));
        assert_eq!(place(64, &E, &mut hand), Some((4, 5)));
        // a note out of reach moves the hand to it
        hand = 1;
        assert_eq!(place(69, &E, &mut hand), Some((5, 5)));
        assert_eq!(hand, 2);
        assert_eq!(place(20, &E, &mut hand), None, "below the neck");
    }

    #[test]
    fn a_note_glows_then_fades() {
        let mut h = Heat::default();
        h.add(0.0, 0, 3);
        h.add(1.0, 5, 24);
        h.add(1.0, 5, 25); // off the neck
        let g = h.grid(6, 1.0);
        assert_eq!(g[5][24], 1.0, "just played: full");
        assert!(
            (g[0][3] - (1.0 - 1.0 / FADE as f32)).abs() < 1e-5,
            "a second on: fading"
        );
        assert_eq!(h.lit(1.0), 2);
        // played again: glows from the new one
        h.add(2.0, 0, 3);
        assert_eq!(h.grid(6, 2.0)[0][3], 1.0);
        // faded out
        let later = 1.0 + FADE;
        assert_eq!(h.grid(6, later)[5][24], 0.0);
        h.keep(later);
        assert_eq!(h.len(), 1);
        assert_eq!(h.lit(2.0 + FADE), 0);
    }

    #[test]
    fn the_tab_counts_what_passes_while_playing() {
        let mut arr = Arrangement {
            notes: vec![Note::new(1.0, 0, 3), Note::new(2.0, 1, 5), Note::new(9.0, 2, 7)],
            ..Default::default()
        };
        let mut ch = Chord {
            time: 1.5,
            chord_id: 0,
            name: "C".into(),
            notes: Vec::new(),
            techniques: Default::default(),
            sustain: 0.0,
            frets: vec![-1, 3, 2, 0, 1, 0],
            fingers: Vec::new(),
            high_density: false,
        };
        arr.chords = vec![ch.clone()];
        let mut hs = HeatStrip::default();
        hs.song(Some((&arr, 0.5, true)), 0.05, 6);
        hs.song(Some((&arr, 1.2, true)), 0.05, 6);
        hs.song(Some((&arr, 2.0, true)), 0.05, 6);
        assert_eq!(hs.tab.len(), 2 + 5, "two notes and the chord's five strings");
        // paused: nothing; a seek ahead: nothing; then on from there
        hs.song(Some((&arr, 2.0, false)), 0.05, 6);
        hs.song(Some((&arr, 8.9, true)), 0.05, 6);
        hs.song(Some((&arr, 9.1, true)), 0.05, 6);
        assert_eq!(hs.tab.len(), 8);
        assert!(hs.tab.grid(6, hs.played)[2][7] > 0.9, "just passed: lit");
        // a chord with its notes listed counts those
        ch.time = 9.2;
        ch.notes = vec![Note::new(9.2, 4, 1)];
        arr.chords = vec![ch];
        hs.song(Some((&arr, 9.3, true)), 0.05, 6);
        assert_eq!(hs.tab.len(), 9);
        // paused, the trail holds; a few seconds of playing on, it's all gone
        let before = hs.tab.len();
        for _ in 0..100 {
            hs.song(Some((&arr, 9.3, false)), 0.05, 6);
        }
        assert_eq!(hs.tab.len(), before);
        for _ in 0..60 {
            hs.song(Some((&arr, 9.3, true)), 0.05, 6);
        }
        assert_eq!(hs.tab.len(), 0);
    }

    /// P53.1: a 4-string bass part on a 5-string's neck: the chart's strings over the added low B.
    #[test]
    fn a_part_on_more_strings_keeps_its_own() {
        let arr = Arrangement {
            notes: vec![Note::new(1.0, 0, 3)],
            ..Default::default()
        };
        let mut hs = HeatStrip {
            off: 1,
            ..Default::default()
        };
        hs.song(Some((&arr, 0.5, true)), 0.05, 5);
        hs.song(Some((&arr, 1.2, true)), 0.05, 5);
        let g = hs.tab.grid(5, hs.played);
        assert!(g[1][3] > 0.9 && g[0][3] == 0.0, "the E string, not the low B");
        // (a string past the neck's is left out)
        hs.add_tab(hs.played, 4, 1, 5);
        hs.add_tab(hs.played, -1, 1, 5);
        assert_eq!(hs.tab.len(), 1);
    }

    #[test]
    fn you_count_each_note_and_chord_once() {
        let mut hs = HeatStrip::default();
        // A3 held for three listens: once
        for _ in 0..3 {
            hs.listen(0.0, Some(57), Some(57), None, 0.05, &E);
        }
        assert_eq!(hs.you.len(), 1);
        // played again (the level jumps): twice
        hs.listen(0.1, None, Some(57), None, 0.005, &E);
        hs.listen(0.2, Some(57), Some(57), None, 0.05, &E);
        assert_eq!(hs.you.len(), 2);
        // a C chord ringing: its five strings once, again when strummed again
        let c = [-1, 3, 2, 0, 1, 0];
        hs.listen(0.3, None, None, Some(&c), 0.05, &E);
        hs.listen(0.4, None, None, Some(&c), 0.05, &E);
        assert_eq!(hs.you.len(), 7);
        hs.listen(0.5, None, None, Some(&c), 0.01, &E);
        hs.listen(0.6, None, None, Some(&c), 0.08, &E);
        assert_eq!(hs.you.len(), 12);
    }

    #[test]
    fn the_glow_runs_blue_to_red() {
        assert_eq!(heat_color(0.0), Color32::from_rgb(0x1e, 0x3a, 0x9a));
        assert_eq!(heat_color(1.0), Color32::from_rgb(0xff, 0x4a, 0x6a));
        // redder as it's fresher, bluest when faded
        let red = |c: Color32| c.r() as i32 - c.b() as i32;
        assert!(red(heat_color(0.1)) < red(heat_color(0.6)) && red(heat_color(0.6)) < red(heat_color(1.0)));
    }

    /// D401: a following HEAT neck goes to the newest note (not an open string's).
    #[test]
    fn the_newest_note_is_followed() {
        let mut hs = HeatStrip::default();
        assert_eq!(hs.newest(), None);
        hs.listen(0.0, Some(57), Some(57), None, 0.05, &E); // A3: the G string's 2nd
        assert_eq!(hs.newest(), Some(2));
        hs.listen(0.1, Some(64), Some(64), None, 0.05, &E); // E4: open, left out
        assert_eq!(hs.newest(), Some(2));
        assert!(hs.summary().contains("YOU 2"));
    }
}
