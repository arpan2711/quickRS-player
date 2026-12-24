//! The Tone page (port of settingsview.py `draw_tone`; "Raw guitar tone" until P35.3, D92): the tone you hear (the
//! custom tone's knobs and the saved tones left it in P54.5, D209: the amp room is the one editor), then what As is
//! means, folded. quickRS has tones more than the Python app (Bass, Acoustic, Pedalboard).

use eframe::egui;
use egui::{Align2, Rect, Ui, pos2, vec2};
use qrs_audio::tone::ToneSpec;
use qrs_ui::icons::Icon;
use qrs_ui::keys::{CapOn, keycap};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle, Segmented, segment_widths};

use super::{SettingsView, caption_lines, centre_y};
use crate::state::AppState;
use crate::tones;

/// The tones Settings › Tone leads with (D138), as (key, label): the rig as the song's tone or your own sounds,
/// and the three simple ones (on a bass: Bass and Clean).
pub fn main_tones(bass: bool) -> Vec<(&'static str, &'static str)> {
    let mut v = vec![("song", "Song's tone")];
    if bass {
        v.extend([("bass", "Bass"), ("clean", "Clean")]);
    } else {
        v.extend([("clean", "Clean"), ("crunch", "Crunch"), ("lead", "Lead")]);
    }
    v.push(("mine", "My sounds"));
    v
}

/// The key of the main row's (or the other tones') option the tone playing is: the rig reads as Song's tone while
/// it follows the song, My sounds when it doesn't.
pub fn tone_choice_key(cur: &str, follow: bool) -> &str {
    match cur {
        "board" if follow => "song",
        "board" => "mine",
        c => c,
    }
}

impl SettingsView {
    /// The tone page's actions (keys, clicks, knobs).
    pub(super) fn tone_act(&mut self, st: &mut AppState, verb: &str, arg: &str) {
        let engine = st.audio.as_ref().map(|a| a.engine.clone());
        let current = match &engine {
            Some(e) => tones::name_of(&e.tone()),
            None => tones::name_of(&tones::current(&st.config)),
        };
        let apply = |st: &mut AppState, spec: ToneSpec| {
            tones::store(&mut st.config, &spec);
            if let Some(e) = &engine {
                e.set_tone(spec);
            }
        };
        match verb {
            "tone" => {
                // the main row's Song's tone and My sounds (D138): the rig, following the song's tones or not
                let arg = match arg {
                    "song" | "mine" => {
                        crate::pedalboard::set_follow(&mut st.config, arg == "song");
                        "board"
                    }
                    a => a,
                };
                let spec = tones::spec_for(&st.config, arg);
                apply(st, spec);
            }
            "tonecycle" => {
                let next = tones::next(current);
                let spec = tones::spec_for(&st.config, next);
                apply(st, spec);
                self.say(format!("Tone: {}", tones::label(next)));
            }
            _ => {}
        }
    }

    pub(super) fn draw_tone(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) -> f32 {
        let cur = match &st.audio {
            Some(a) => tones::name_of(&a.engine.tone()),
            None => tones::name_of(&tones::current(&st.config)),
        };
        // (P54.5, D209: the Custom tone's knobs and saved tones left this page; the amp room is the one editor, D142)
        let y = self.draw_tone_choice(ui, st, body, cur);
        self.draw_tone_more(ui, st, body, y)
    }

    /// One tone story (P37.6b, D138): the sounds a beginner picks from first (the song's own tone, Clean, Crunch,
    /// Lead, My sounds: your rig from the amp room), the amp room as the place for everything else, then the other
    /// tones (As is, Acoustic, Custom; Bass on a guitar) as a quieter row. Returns where the page goes on.
    fn draw_tone_choice(&mut self, ui: &mut Ui, st: &AppState, body: Rect, cur: &str) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        text::draw(
            &p,
            "Tone",
            pos2(body.min.x, body.min.y + px(2.0)),
            Align2::LEFT_TOP,
            Style::new(22.0, 800, th.text),
            None,
        );
        let follow = crate::pedalboard::follow(&st.config);
        let now = tone_choice_key(cur, follow);
        let main = main_tones(st.instrument().is_bass());
        let ty = caption_lines(
            &p,
            "The sound you play through. Song's tone follows the song's own amps and pedals as it changes; My sounds \
             is your own rig, set up in the amp room.",
            body.min.x,
            body.min.y + px(34.0),
            body.width(),
            13.0,
            2,
        );
        // the other tones (As is, Bass, Acoustic; Custom while it's the tone)
        let others: Vec<(&str, &str)> = tones::TONES
            .iter()
            // (Custom only while it's the tone: its knobs aren't on this page any more, P54.5)
            .filter(|n| {
                !main.iter().any(|m| m.0 == **n) && **n != "board" && (**n != "custom" || now == "custom")
            })
            .map(|n| (*n, tones::label(n)))
            .collect();
        let other_now = others.iter().find(|o| o.0 == now);
        // one choice, one control (P54.13, D427): the main row ends in the other tone chosen ("As is ▾") or
        // "Other ▾", so it always shows what's on; the others' row opens under it while one of them is the tone
        // (P54.39a, D568: the ▾ opens the others' row under it, the one place they're listed; the row no longer shows
        // by itself while one of them is the tone, which showed "As is" chosen twice, round 3 M2)
        let other_label = format!(
            "{} {}",
            other_now.map_or("Other", |o| o.1),
            if self.tone_others { "▴" } else { "▾" }
        );
        let mut labels: Vec<&str> = main.iter().map(|m| m.1).collect();
        labels.push(&other_label);
        let widths = segment_widths(&ctx, &labels, 15.0, 16.0);
        let seg_w = widths.iter().sum::<f32>() + px(4.0) * (widths.len() - 1) as f32 + 2.0 * px(5.0);
        let seg = Rect::from_min_size(pos2(body.min.x, ty + px(14.0)), vec2(seg_w, px(52.0)));
        let sel = main
            .iter()
            .position(|m| m.0 == now)
            .or(other_now.map(|_| main.len()));
        let mut so = Segmented::new(&labels, sel);
        so.size = 15.0;
        so.widths = Some(widths);
        so.pad = 5.0;
        let (_, clicked) = widgets::segmented(ui, seg, "set-tone-main", &so);
        if let Some(i) = clicked {
            if i < main.len() {
                self.acts.push(format!("tone:{}", main[i].0));
                self.tone_others = false;
            } else {
                self.tone_others = !self.tone_others;
            }
        }
        keycap(
            &p,
            "T",
            pos2(seg.max.x + px(10.0), centre_y(seg)),
            Align2::LEFT_CENTER,
            11.0,
            CapOn::Material,
        );
        // everything else is the amp room's
        let bw = widgets::button_width(&ctx, "Edit in the amp room", "A", 14.0, false);
        let b = Rect::from_min_size(pos2(body.min.x, seg.max.y + px(18.0)), vec2(bw, px(44.0)));
        self.button(
            ui,
            b,
            "Edit in the amp room",
            "",
            "amproom",
            ButtonStyle {
                icon: Some(Icon::Sliders),
                size: 14.0,
                r: Some(14.0),
                ..Default::default()
            },
        );
        caption_lines(
            &p,
            "Amps, pedals, cabs, NAM captures, scenes and the song's tones: the amp room has them all (A on Home, or \
             the Rig tile's expand key in a song).",
            b.max.x + px(18.0),
            b.min.y + px(4.0),
            body.max.x - b.max.x - px(18.0),
            13.0,
            2,
        );
        // the other tones, quieter, only while the ▾ has them open
        if !self.tone_others {
            return b.max.y + px(24.0);
        }
        let oy = b.max.y + px(22.0);
        let cr = text::caps(
            &p,
            "OTHER TONES",
            pos2(body.min.x, oy + px(20.0)),
            11.0,
            th.caption,
            Align2::LEFT_CENTER,
            None,
        );
        let olabels: Vec<&str> = others.iter().map(|o| o.1).collect();
        let owidths = segment_widths(&ctx, &olabels, 13.0, 12.0);
        let ow = owidths.iter().sum::<f32>() + px(4.0) * (owidths.len() - 1) as f32 + 2.0 * px(4.0);
        let oseg = Rect::from_min_size(pos2(cr.max.x + px(16.0), oy), vec2(ow, px(40.0)));
        let mut oso = Segmented::new(&olabels, others.iter().position(|o| o.0 == now));
        oso.size = 13.0;
        oso.widths = Some(owidths);
        oso.pad = 4.0;
        let (_, oclicked) = widgets::segmented(ui, oseg, "set-tone-other", &oso);
        if let Some(i) = oclicked {
            self.acts.push(format!("tone:{}", others[i].0));
            self.tone_others = false;
        }
        caption_lines(
            &p,
            "As is: your amp or modeller's own sound, nothing added.",
            oseg.max.x + px(16.0),
            oy + px(12.0),
            body.max.x - oseg.max.x - px(16.0),
            12.0,
            2,
        );
        oseg.max.y + px(24.0)
    }

    /// Under the tone choice: what As is means (folded), and the amp captures (NAM builds; folded until opened, its
    /// old page's ids open it, P54.5).
    fn draw_tone_more(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect, y: f32) -> f32 {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        // what As is means, folded: it's the kind of input that decides (Sound > This input is)
        let (h, open) = self.fold(
            ui,
            body.min.x,
            y,
            body.width(),
            "asis",
            "What \u{201c}As is\u{201d} means",
            "your input heard as it comes in: for an amp, a modeller or a mic",
        );
        let mut y = y + h;
        if open {
            let x = body.min.x + px(42.0);
            let bw = widgets::button_width(&ctx, "Open Sound", "", 13.0, false);
            let ty = caption_lines(
                &p,
                "As is plays your input as it comes in: no amp, pedals or cab from quickRS. It's the tone for an amp, \
                 an amp modeller or a microphone. Sound > This input is tells quickRS what kind of input it is; a dry \
                 guitar there gets the rig, an amp or modeller As is.",
                x,
                y + px(12.0),
                body.max.x - x - bw - px(24.0),
                13.0,
                4,
            );
            self.button(
                ui,
                Rect::from_min_size(pos2(body.max.x - bw, y + px(12.0)), vec2(bw, px(40.0))),
                "Open Sound",
                "",
                "section:sound",
                ButtonStyle {
                    size: 13.0,
                    r: Some(12.0),
                    ..Default::default()
                },
            );
            y = ty.max(y + px(52.0));
        }
        // NAM captures (P36.7): everything NAM (P37.15, D146) in one fold here; it was a page of its own until P54.5
        // (D208); its mark after the name (P54.16, D310)
        if crate::captures::ON {
            y += px(24.0);
            self.anchor("nam", y, body);
            let n = crate::captures::with(|l| l.items.len());
            let hint = match crate::setup::nam_choice(&st.config) {
                Some(true) => format!(
                    "on: songs play on your captures where you have them  \u{b7}  {n} capture{}",
                    if n == 1 { "" } else { "s" }
                ),
                Some(false) => format!(
                    "off: songs play on quickRS's own amps  \u{b7}  {n} capture{} in the amp room",
                    if n == 1 { "" } else { "s" }
                ),
                None => "real amps and pedals, recorded: a short setup shows how".into(),
            };
            let title = "NAM captures";
            let (h, open) = self.fold(ui, body.min.x, y, body.width(), "nam", title, &hint);
            let tw = text::width(&ctx, title, Style::new(15.0, 700, t().text));
            qrs_ui::capmark::badge(
                &p,
                pos2(body.min.x + px(42.0) + tw + px(10.0), y + h / 2.0 - px(9.0)),
                Align2::LEFT_CENTER,
                16.0,
            );
            y += h;
            if open {
                y += px(14.0);
                let sub = Rect::from_min_max(pos2(body.min.x, y), body.max);
                y = self.draw_nam(ui, st, sub);
            }
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_tones_lead_and_the_rig_reads_as_song_or_mine() {
        let keys: Vec<&str> = main_tones(false).iter().map(|m| m.0).collect();
        assert_eq!(keys, ["song", "clean", "crunch", "lead", "mine"]);
        assert_eq!(main_tones(true)[1].0, "bass");
        assert_eq!(tone_choice_key("board", true), "song");
        assert_eq!(tone_choice_key("board", false), "mine");
        assert_eq!(tone_choice_key("clean", true), "clean");
        assert_eq!(tone_choice_key("as is", false), "as is");
    }
}
