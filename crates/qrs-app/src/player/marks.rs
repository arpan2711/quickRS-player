//! What the tab's technique marks mean and how to play them (new in quickRS, P54.9, D265; the teacher's review: a
//! student meeting "PM" or a bend's "1" had nothing to tell them). A note on the tab with a mark says so when the
//! pointer is over it (the Shortcuts sheet listed them too until P54.13, D442). One short line each: what it is, how to
//! do it.

use eframe::egui;
use qrs_formats::Techs;

/// A mark: as the tab writes it, its name, and how it's played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub sign: &'static str,
    pub name: &'static str,
    pub how: &'static str,
}

const fn m(sign: &'static str, name: &'static str, how: &'static str) -> Mark {
    Mark { sign, name, how }
}

pub const HAMMER: Mark = m("h", "hammer-on", "sound it with a fretting finger, no pick");
pub const PULL: Mark = m(
    "p",
    "pull-off",
    "flick the finger off the string to sound the note under it",
);
pub const SLIDE_UP: Mark = m("/", "slide up", "keep pressing as you slide up to the next note");
pub const SLIDE_DOWN: Mark = m(
    "\\",
    "slide down",
    "keep pressing as you slide down to the next note",
);
pub const BEND: Mark = m(
    "b",
    "bend",
    "push the string sideways until it sounds higher: 1 = like 2 frets up, ½ = like 1 fret up",
);
pub const VIBRATO: Mark = m("~", "vibrato", "rock the string up and down a little as it rings");
pub const MUTED: Mark = m(
    "x",
    "muted note",
    "touch the string without pressing it: a click, no pitch",
);
pub const HARMONIC: Mark = m(
    "<7>",
    "harmonic",
    "touch the string right over the fret wire, don't press",
);
pub const PINCH: Mark = m(
    "7*",
    "pinch harmonic",
    "let the picking thumb graze the string just after the pick",
);
pub const TAP: Mark = m("t", "tap", "hammer the note with a picking-hand finger");
pub const ACCENT: Mark = m(">", "accent", "pick this note harder than the ones around it");
pub const TREMOLO: Mark = m(
    "tr",
    "tremolo picking",
    "pick the note fast and evenly, down-up, for its length",
);
pub const SLAP: Mark = m(
    "s",
    "slap",
    "bounce the thumb's side off the string so it hits the frets",
);
pub const POP: Mark = m("p", "pop", "hook a finger under the string and let it snap back");
pub const SLIDE_OFF: Mark = m(
    "/",
    "slide off",
    "slide away as the note ends, easing off the pressure: no note at the end",
);
pub const PALM_MUTE: Mark = m(
    "PM",
    "palm mute",
    "rest the picking hand's palm on the strings by the bridge",
);

/// The marks a note on the tab carries (its token, as `ascii_tab::note_token` writes it, and its techniques).
pub fn of_note(token: &str, tech: Techs) -> Vec<Mark> {
    let mut v = Vec::new();
    if tech.has(Techs::HAMMER_ON) {
        v.push(HAMMER);
    }
    if tech.has(Techs::PULL_OFF) {
        v.push(PULL);
    }
    if tech.has(Techs::TAP) {
        v.push(TAP);
    }
    if tech.has(Techs::FRET_HAND_MUTE) {
        v.push(MUTED);
    }
    if tech.has(Techs::HARMONIC) {
        v.push(HARMONIC);
    }
    if tech.has(Techs::PINCH_HARMONIC) {
        v.push(PINCH);
    }
    if tech.has(Techs::BEND) {
        v.push(BEND);
    }
    // (a slide's direction is only in the token)
    if token.ends_with('/') || token.contains("/~") {
        v.push(SLIDE_UP);
    } else if token.ends_with('\\') || token.contains("\\~") {
        v.push(SLIDE_DOWN);
    }
    if tech.has(Techs::VIBRATO) {
        v.push(VIBRATO);
    }
    if tech.has(Techs::PALM_MUTE) {
        v.push(PALM_MUTE);
    }
    if tech.has(Techs::UNPITCHED_SLIDE) && !v.contains(&SLIDE_UP) && !v.contains(&SLIDE_DOWN) {
        v.push(SLIDE_OFF);
    }
    if tech.has(Techs::ACCENT) {
        v.push(ACCENT);
    }
    if tech.has(Techs::TREMOLO) {
        v.push(TREMOLO);
    }
    if tech.has(Techs::SLAP) {
        v.push(SLAP);
    }
    if tech.has(Techs::POP) {
        v.push(POP);
    }
    v
}

/// Every mark a part uses, each once, in the order they first come (the highway's "Marks in this part" card,
/// P54.13: the tips were only on the tab, under the pointer).
pub fn in_part<'a>(notes: impl Iterator<Item = (&'a str, Techs)>) -> Vec<Mark> {
    let mut v: Vec<Mark> = Vec::new();
    for (tok, t) in notes {
        for m in of_note(tok, t) {
            if !v.contains(&m) {
                v.push(m);
            }
        }
    }
    v
}

impl super::PlayerView {
    /// The highway's marks card, laid out: where it goes and its lines (name, how), or None when the part has no
    /// marks or the well is too short for it. The lyric band keeps clear of it (`draw_hw_lyrics`, 0.6.0 QA: paused,
    /// the card covered the start of the line being sung).
    pub(super) fn hw_marks_layout(
        &mut self,
        ctx: &egui::Context,
        well: egui::Rect,
    ) -> Option<(egui::Rect, Vec<(String, String)>)> {
        use egui::{Rect, vec2};
        use qrs_ui::text::{self, Style};
        use qrs_ui::theme::t;
        use qrs_ui::units::px;
        let key = self.chart.id;
        if self.part_marks.as_ref().is_none_or(|(k, _)| *k != key) {
            let v = in_part(self.chart.glyphs.iter().map(|g| (g.token.as_str(), g.tech)));
            self.part_marks = Some((key, v));
        }
        let (_, marks) = self.part_marks.as_ref()?;
        if marks.is_empty() {
            return None;
        }
        let th = t();
        let pad = px(14.0);
        let w = px(360.0).min(well.width() * 0.45);
        let wst = Style::new(12.0, 500, th.text_2);
        let lh = text::line_step(ctx, wst, px(17.0));
        let mut lines: Vec<(String, String)> = Vec::new();
        for m in marks.iter().take(6) {
            let name = format!("{}  {}", m.sign, m.name);
            let how = text::wrap_max(ctx, m.how, wst, w - 2.0 * pad - px(12.0), 2).join(" ");
            lines.push((name, how));
        }
        let rows: usize = lines
            .iter()
            .map(|(_, how)| 1 + text::wrap(ctx, how, wst, w - 2.0 * pad - px(12.0)).len())
            .sum();
        let h = pad * 2.0 + px(20.0) + rows as f32 * lh + px(4.0) * lines.len() as f32;
        // (the top row is the toolbar's and the message's: the card starts under it, as the full screen's dock does)
        let r = Rect::from_min_size(well.min + vec2(px(16.0), px(12.0 + 36.0 + 10.0)), vec2(w, h));
        if r.max.y > well.max.y - px(60.0) {
            return None;
        }
        Some((r, lines))
    }

    /// On the highway, paused: the marks this part uses, each with how it's played (P54.13, the teacher's review:
    /// RS players live on the highway, and the tips were only on the tab).
    pub(super) fn draw_hw_marks(&mut self, ui: &egui::Ui, well: egui::Rect) {
        use egui::{Align2, pos2};
        use qrs_ui::text::{self, Style};
        use qrs_ui::theme::t;
        use qrs_ui::units::px;
        let ctx = ui.ctx().clone();
        let Some((r, lines)) = self.hw_marks_layout(&ctx, well) else {
            return;
        };
        let th = t();
        let p = ui.painter().clone();
        let pad = px(14.0);
        let w = r.width();
        let hst = Style::new(12.0, 700, th.text);
        let wst = Style::new(12.0, 500, th.text_2);
        let lh = text::line_step(&ctx, wst, px(17.0));
        qrs_ui::paint::floating(&p, r, Some(14.0));
        crate::library::caps(
            &p,
            "MARKS IN THIS PART",
            pos2(r.min.x + pad, r.min.y + pad),
            10.0,
            Align2::LEFT_TOP,
            None,
        );
        let mut y = r.min.y + pad + px(20.0);
        for (name, how) in &lines {
            text::draw(
                &p,
                name,
                pos2(r.min.x + pad, y),
                Align2::LEFT_TOP,
                hst,
                Some(w - 2.0 * pad),
            );
            y += lh;
            for l in text::wrap(&ctx, how, wst, w - 2.0 * pad - px(12.0)) {
                text::draw(
                    &p,
                    &l,
                    pos2(r.min.x + pad + px(12.0), y),
                    Align2::LEFT_TOP,
                    wst,
                    None,
                );
                y += lh;
            }
            y += px(4.0);
        }
    }
}

/// The hover line for a note's marks: "Hammer-on: sound it with a fretting finger, no pick"; two or more by name
/// with the first's how ("Bend + vibrato: push the string ..."); None without marks.
pub fn tip(marks: &[Mark]) -> Option<String> {
    let first = marks.first()?;
    let names: Vec<&str> = marks.iter().map(|m| m.name).collect();
    let mut head = names.join(" + ");
    if let Some(c) = head.get(..1) {
        head = c.to_uppercase() + &head[1..];
    }
    Some(format!("{head}: {}", first.how))
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::Note;

    fn token(t: Techs, slide_to: i32) -> (String, Techs) {
        let mut n = Note::new(0.0, 2, 7);
        n.techniques = t;
        n.slide_to = slide_to;
        (qrs_formats::ascii_tab::note_token(&n), t)
    }

    #[test]
    fn a_notes_marks_are_named_with_how_to_play_them() {
        let (tk, t) = token(Techs::HAMMER_ON, -1);
        assert_eq!(of_note(&tk, t), vec![HAMMER]);
        assert_eq!(
            tip(&of_note(&tk, t)).as_deref(),
            Some("Hammer-on: sound it with a fretting finger, no pick")
        );
        let (tk, t) = token(Techs::NONE, 9);
        assert_eq!(of_note(&tk, t), vec![SLIDE_UP]);
        let (tk, t) = token(Techs::VIBRATO, 5);
        assert_eq!(of_note(&tk, t), vec![SLIDE_DOWN, VIBRATO]);
        let (tk, t) = token(Techs::BEND | Techs::VIBRATO, -1);
        assert!(tip(&of_note(&tk, t)).unwrap().starts_with("Bend + vibrato: push"));
        assert!(of_note("7", Techs::NONE).is_empty());
        assert_eq!(tip(&[]), None);
        // the bend says what its number means (P54.13)
        assert!(BEND.how.contains("1 = like 2 frets up") && BEND.how.contains("½ = like 1 fret up"));
        let part = in_part([("7b", Techs::BEND), ("5", Techs::ACCENT), ("7b", Techs::BEND)].into_iter());
        assert_eq!(part, vec![BEND, ACCENT]);
    }
}
