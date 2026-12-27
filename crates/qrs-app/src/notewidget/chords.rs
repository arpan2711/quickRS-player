//! The quickRS Widget's chord strip (P24.3, new in quickRS; D64): the chord you're playing named from the sound alone
//! (`qrs_analysis::chordname`: no chart), a shape that plays it on a neck, each note a dot in its chord tone's colour
//! (the root gold, the third green, the fifth orange, the seventh pink...) with its name on it. P54.25 (D401): in the
//! All view the name, its number in the key, its tones, the notes heard and the last few chords are the hero box
//! beside NOTE and KEY (`draw_hero`); the strip below has the neck (the widget's one `Neck`, following the shape on
//! 12 frets or the whole neck) and its pills: `12 | 24`, YOU / SONG, OTHER SHAPES (every other place on the neck
//! the chord is played, fainter; config "note_widget_shapes", D65) and the key it's numbered in (the widget's guess or
//! one picked from its menu, config "note_widget_chord_key"). Experimental: a best guess.

use eframe::egui;
use egui::{Align2, Color32, Pos2, Rect, vec2};
use qrs_analysis::chordname::{self, Listener, Shape};
use qrs_analysis::keyguess::{Key, Mode};
use qrs_ui::text::Style;

use super::layout::StripBox;
use super::neck::Neck;
use super::{degree_color, ink, note_color, pal, pil_text};

/// A chord not heard for this long is shown dimmed.
const STALE: f64 = 4.0;

/// A key's name: "A major", "F# minor".
pub fn key_name((tonic, mode): Key) -> String {
    let m = if mode == Mode::Major { "major" } else { "minor" };
    format!("{} {m}", chordname::NOTE_NAMES[tonic as usize % 12])
}

/// A chord tone's colour: the key's degree colours by what the tone is in the chord.
pub fn tone_color(iv: &str) -> Color32 {
    degree_color(match iv {
        "R" => "1",
        "b9" | "9" => "2",
        "b3" | "3" => "3",
        "4" => "4",
        "b5" | "5" | "#5" => "5",
        "6" => "6",
        "b7" | "7" => "7",
        _ => "",
    })
}

pub struct ChordStrip {
    listener: Listener,
    /// The shape shown, and the chord (and how many notes heard) it was found for.
    pub shape: Option<Shape>,
    shape_of: Option<(String, usize)>,
    /// Seconds since the widget started, when it last listened.
    now: f64,
    /// Every other place the chord is played is shown too (OTHER SHAPES), and those places.
    pub all: bool,
    alts: Vec<Shape>,
    /// The key the chord is numbered in (the widget sets it every frame).
    pub key: Option<Key>,
    /// With a song open, whether the key is the song's (SONG) rather than the guess or the pick (YOU); None
    /// without a song (no switch).
    pub song: Option<bool>,
}

impl Default for ChordStrip {
    fn default() -> Self {
        ChordStrip {
            listener: Listener::default(),
            shape: None,
            shape_of: None,
            now: 0.0,
            all: false,
            alts: Vec::new(),
            key: None,
            song: None,
        }
    }
}

impl ChordStrip {
    /// One frame of the input as heard (`chordname::hear`, done off the widget's lock; None: not enough samples),
    /// at `t` seconds; `strings` is the neck's open strings.
    pub fn heard(&mut self, frame: Option<chordname::Frame>, strings: &[i32], t: f64) {
        self.now = t;
        let Some(frame) = frame else {
            return;
        };
        self.listener.take(frame, t);
        let Some(c) = &self.listener.current else { return };
        let key = (c.guess.name(), c.heard.len());
        if self.shape_of.as_ref() == Some(&key) {
            return;
        }
        let near = self
            .shape
            .as_ref()
            .and_then(|s| s.iter().copied().filter(|&f| f > 0).min());
        self.shape = chordname::shape(&c.guess, &c.heard, strings, near);
        self.alts = if self.all {
            chordname::shapes(&c.guess, strings)
        } else {
            Vec::new()
        };
        self.shape_of = Some(key);
    }

    #[cfg(any(test, feature = "shots"))]
    /// Screenshot mode: the strip as it is after hearing `midis` (named, its shape found), the chords before it in
    /// `history`.
    pub fn stage(&mut self, midis: &[i32], history: &[&str], strings: &[i32]) {
        let heard: Vec<chordname::HeardNote> = midis
            .iter()
            .map(|&midi| chordname::HeardNote { midi, strength: 1.0 })
            .collect();
        let Some(guess) = chordname::name(&heard) else {
            return;
        };
        self.shape = chordname::shape(&guess, &heard, strings, None);
        self.alts = if self.all {
            chordname::shapes(&guess, strings)
        } else {
            Vec::new()
        };
        self.listener.history = history.iter().map(|s| s.to_string()).collect();
        self.listener.current = Some(chordname::Current {
            guess,
            heard,
            at: 0.0,
            last: 0.0,
        });
        self.now = 0.0;
    }

    pub fn reset(&mut self) {
        self.listener.reset();
        self.shape = None;
        self.shape_of = None;
        self.alts.clear();
    }

    /// ALL SHAPES on or off (the places are found at the next listen).
    pub fn set_all(&mut self, on: bool) {
        self.all = on;
        self.shape_of = None;
        if !on {
            self.alts.clear();
        }
    }

    /// The chord ringing now (heard in the last quarter second, three notes or more): its shape.
    pub fn ringing_shape(&self) -> Option<&[i32]> {
        let c = self.listener.current.as_ref()?;
        (self.now - c.last < 0.25 && c.heard.len() >= 3)
            .then_some(self.shape.as_deref())
            .flatten()
    }

    /// The pitch classes of the chord ringing now (empty when none is).
    pub fn ringing_tones(&self) -> Vec<u8> {
        let Some(c) = &self.listener.current else {
            return Vec::new();
        };
        if self.now - c.last >= 0.25 || c.heard.len() < 2 {
            return Vec::new();
        }
        let mut pcs: Vec<u8> = c.heard.iter().map(|h| h.midi.rem_euclid(12) as u8).collect();
        pcs.sort();
        pcs.dedup();
        pcs
    }

    /// The chord heard, for a folded strip: "Am7  ii7".
    pub fn summary(&self) -> String {
        match &self.listener.current {
            None => "strum a chord".into(),
            Some(c) => {
                let name = c.guess.name();
                match self.key {
                    Some(key) => format!("{name}  {}", c.guess.numeral(key).text),
                    None => name,
                }
            }
        }
    }

    /// What the strip draws, into the widget's fingerprint (P57.4): the window is drawn again only when it changes.
    pub fn picture(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        (&self.shape, self.all, &self.alts, self.song, self.stale()).hash(h);
        self.key.map(|(t, m)| (t, m == Mode::Major)).hash(h);
        if let Some(c) = &self.listener.current {
            (c.guess.root, c.guess.suffix, c.guess.bass, &c.guess.tones).hash(h);
            for n in &c.heard {
                n.midi.hash(h);
            }
        }
        self.listener.history.hash(h);
    }

    fn stale(&self) -> bool {
        self.listener
            .current
            .as_ref()
            .is_none_or(|c| self.now - c.last > STALE)
    }

    /// The hero box beside NOTE and KEY (the All view): the chord's name, its number in the key in its root's
    /// degree colour, its tones in their colours, the notes heard and the last few chords.
    pub fn draw_hero(&self, p: &egui::Painter, u: f32, at: &impl Fn(f32, f32) -> Pos2, bx: Rect) {
        let st = |size: f32, weight: u16, color: Color32| Style::new(size * u, weight, color);
        let stale = self.stale();
        let x = bx.min.x + 14.0;
        match &self.listener.current {
            None => {
                pil_text(
                    p,
                    "\u{2014}",
                    at(x, bx.min.y + 30.0),
                    Align2::LEFT_TOP,
                    st(34.0, 800, pal().dim),
                );
                pil_text(
                    p,
                    "strum a chord",
                    at(x, bx.min.y + 84.0),
                    Align2::LEFT_TOP,
                    st(11.0, 500, pal().dim),
                );
            }
            Some(c) => {
                let name = c.guess.name();
                let size = if name.chars().count() <= 6 { 34.0 } else { 26.0 };
                let col = if stale { pal().dim } else { pal().fg };
                pil_text(
                    p,
                    &name,
                    at(x, bx.min.y + 28.0),
                    Align2::LEFT_TOP,
                    st(size, 800, col),
                );
                if let Some(key) = self.key {
                    let n = c.guess.numeral(key);
                    let nx = x + qrs_ui::text::width(p.ctx(), &name, st(size, 800, col)) / u + 12.0;
                    let fill = match (stale, n.diatonic, n.degree) {
                        (false, true, Some(d)) => degree_color(&d.to_string()),
                        _ => pal().out_of_key,
                    };
                    let tw = qrs_ui::text::width(p.ctx(), &n.text, st(15.0, 800, pal().fg)) / u;
                    let r = Rect::from_min_size(at(nx, bx.min.y + 36.0), vec2(tw + 18.0, 26.0) * u);
                    p.rect_filled(r, 13.0 * u, fill);
                    pil_text(
                        p,
                        &n.text,
                        r.center(),
                        Align2::CENTER_CENTER,
                        st(15.0, 800, ink(fill)),
                    );
                }
                for (i, &(pc, iv)) in c.guess.tones.iter().enumerate() {
                    let cx = x + 11.0 + i as f32 * 28.0;
                    let fill = if stale { pal().out_of_key } else { tone_color(iv) };
                    p.circle_filled(at(cx, bx.min.y + 86.0), 11.0 * u, fill);
                    pil_text(
                        p,
                        chordname::NOTE_NAMES[pc as usize],
                        at(cx, bx.min.y + 86.0),
                        Align2::CENTER_CENTER,
                        st(9.0, 800, ink(fill)),
                    );
                    pil_text(
                        p,
                        iv,
                        at(cx, bx.min.y + 99.0),
                        Align2::CENTER_TOP,
                        st(9.0, 700, pal().dim),
                    );
                }
                let mut heard: Vec<i32> = c.heard.iter().map(|h| h.midi).collect();
                heard.sort();
                let heard: Vec<String> = heard
                    .iter()
                    .take(7)
                    .map(|&m| qrs_analysis::pitch::note_label(m as f64))
                    .collect();
                pil_text(
                    p,
                    &format!("heard  {}", heard.join(" ")),
                    at(x, bx.min.y + 117.0),
                    Align2::LEFT_TOP,
                    st(9.0, 500, pal().dim),
                );
            }
        }
        // the last few chords, at the right
        let hist: Vec<&str> = self.listener.history.iter().map(String::as_str).collect();
        let shown = &hist[hist.len().saturating_sub(5)..];
        pil_text(
            p,
            &shown.join("  \u{b7}  "),
            at(bx.max.x - 14.0, bx.min.y + 115.0),
            Align2::RIGHT_TOP,
            st(11.0, 600, pal().sub),
        );
    }

    /// The strip under the hero box: its words (the chord, the shape as frets, how many other places) and the neck.
    pub fn draw_strip(
        &self,
        p: &egui::Painter,
        u: f32,
        at: &impl Fn(f32, f32) -> Pos2,
        sb: &StripBox,
        neck: &Neck,
        strings: &[i32],
    ) {
        let st = |size: f32, weight: u16, color: Color32| Style::new(size * u, weight, color);
        let b = neck.board;
        let current = self.listener.current.as_ref();
        let stale = self.stale();
        let (name, col) = match current {
            Some(c) => (c.guess.name(), if stale { pal().dim } else { pal().fg }),
            None => ("\u{2014}".into(), pal().dim),
        };
        pil_text(
            p,
            &name,
            at(sb.x(), b.min.y),
            Align2::LEFT_TOP,
            st(15.0, 800, col),
        );
        if let Some(s) = &self.shape {
            let frets: Vec<String> = s
                .iter()
                .map(|&f| if f < 0 { "x".into() } else { f.to_string() })
                .collect();
            pil_text(
                p,
                &frets.join(" "),
                at(sb.x(), b.min.y + 22.0),
                Align2::LEFT_TOP,
                st(11.0, 600, pal().sub),
            );
        }
        if self.all && !self.alts.is_empty() {
            let n = self.alts.len().saturating_sub(1);
            pil_text(
                p,
                &format!("{n} other place{}", if n == 1 { "" } else { "s" }),
                at(sb.x(), b.min.y + 40.0),
                Align2::LEFT_TOP,
                st(9.0, 500, pal().dim),
            );
        }
        self.draw_neck(p, u, at, neck, strings, current.map(|c| &c.guess), stale);
    }

    /// The neck (the open strings left of the nut: the shape's open strings as dots, its muted ones as x); the
    /// shape's notes as dots in their chord tone's colour, a barre as a bar across its strings, an arrow at the edge
    /// for a note out of view; OTHER SHAPES fainter and smaller under it.
    #[allow(clippy::too_many_arguments)]
    fn draw_neck(
        &self,
        p: &egui::Painter,
        u: f32,
        at: &impl Fn(f32, f32) -> Pos2,
        neck: &Neck,
        strings: &[i32],
        guess: Option<&chordname::Guess>,
        stale: bool,
    ) {
        let n = strings.len().min(neck.n);
        let shape = self.shape.as_ref().filter(|_| guess.is_some());
        let r = neck.dot_r();
        let covered = |f: i32, y: f32| {
            shape.is_some_and(|sh| {
                sh.iter()
                    .enumerate()
                    .any(|(s, &x)| x == f && (neck.sy(s) - y).abs() < r + 2.4)
            })
        };
        neck.draw(p, u, at, true, &covered);
        let (Some(shape), Some(g)) = (shape, guess) else {
            return;
        };
        let clip = neck.painter(p, at, 1);
        // OTHER SHAPES: the other places first, smaller and fainter, under the one heard
        for alt in self.alts.iter().filter(|a| *a != shape) {
            for (s, &f) in alt.iter().enumerate().take(n) {
                if f <= 0 || shape.get(s) == Some(&f) {
                    continue;
                }
                let pc = (strings[s] + f).rem_euclid(12) as u8;
                let fill = match (stale, g.interval(pc)) {
                    (false, Some(iv)) => tone_color(iv),
                    _ => pal().out_of_key,
                }
                .gamma_multiply(0.5);
                neck.dot(p, u, at, s, f, fill, None, 0.8);
            }
        }
        // a barre: the lowest fret held across strings by one finger
        let fretted: Vec<i32> = shape.iter().copied().filter(|&f| f > 0).collect();
        if let Some(&minf) = fretted.iter().min()
            && fretted.len() > 4
            && fretted.iter().filter(|&&f| f == minf).count() > 1
            && neck.shows(minf)
        {
            let on: Vec<usize> = (0..shape.len()).filter(|&s| shape[s] == minf).collect();
            let (a, b) = (on[0], on[on.len() - 1]);
            let x = neck.fx(minf);
            let bar = Rect::from_min_max(
                at(x - r * 0.7, neck.sy(b) - r * 0.7),
                at(x + r * 0.7, neck.sy(a) + r * 0.7),
            );
            clip.rect_filled(bar, r * 0.7 * u, pal().glint(40));
        }
        let (mut left, mut right) = (false, false);
        for (s, &f) in shape.iter().enumerate().take(n) {
            if f < 0 {
                pil_text(
                    p,
                    "\u{d7}",
                    at(neck.fx(0), neck.sy(s)),
                    Align2::CENTER_CENTER,
                    Style::new(11.0 * u, 800, pal().dim),
                );
                continue;
            }
            if !neck.shows(f) {
                if (f as f32) < neck.from + 0.5 {
                    left = true;
                } else {
                    right = true;
                }
                continue;
            }
            let pc = (strings[s] + f).rem_euclid(12) as u8;
            let fill = match (stale, g.interval(pc)) {
                (true, _) => pal().out_of_key,
                (false, Some(iv)) => tone_color(iv),
                (false, None) => note_color(pc as usize),
            };
            neck.dot(
                p,
                u,
                at,
                s,
                f,
                fill,
                Some((chordname::NOTE_NAMES[pc as usize], ink(fill))),
                1.0,
            );
        }
        // notes out of view: an arrow at that edge
        let gold = degree_color("1");
        let mid = neck.board.center().y;
        for (on, x, dir) in [(left, neck.x0() + 6.0, -1.0), (right, neck.x1() - 6.0, 1.0)] {
            if on {
                let pts = vec![
                    at(x + dir * 5.0, mid),
                    at(x - dir * 2.0, mid - 7.0),
                    at(x - dir * 2.0, mid + 7.0),
                ];
                p.add(egui::Shape::convex_polygon(pts, gold, egui::Stroke::NONE));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folded_strip_names_the_chord() {
        let mut c = ChordStrip::default();
        assert_eq!(c.summary(), "strum a chord");
        c.stage(
            &[45, 52, 55, 60, 64],
            &["G"],
            &qrs_formats::model::GUITAR_OPEN_MIDI,
        );
        c.key = Some((7, Mode::Major));
        assert_eq!(c.summary(), "Am7  ii7");
    }

    #[test]
    fn chord_tones_take_the_degree_colours() {
        assert_eq!(tone_color("R"), degree_color("1"));
        assert_eq!(tone_color("b3"), tone_color("3"));
        assert_eq!(tone_color("b7"), degree_color("7"));
    }
}
