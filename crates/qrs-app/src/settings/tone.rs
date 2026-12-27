//! The Tone page (port of settingsview.py `draw_tone`; "Raw guitar tone" until P35.3, D92): the tone outside songs, then
//! what songs play: their own tone or that one (D1112). (The custom tone's knobs and the saved tones left it in P54.5, D209: the amp room is the one editor), then what As is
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

/// The tones Settings › Tone leads with (D138), as (key, label): your own rig, and the three simple ones (on a bass:
/// Bass and Clean).
pub fn main_tones(bass: bool) -> Vec<(&'static str, &'static str)> {
    let mut v = vec![("board", "Your sound")];
    if bass {
        v.extend([("bass", "Bass"), ("clean", "Clean")]);
    } else {
        v.extend([("clean", "Clean"), ("crunch", "Crunch"), ("lead", "Lead")]);
    }
    v
}

impl SettingsView {
    /// The tone page's actions (keys, clicks, knobs).
    pub(super) fn tone_act(&mut self, st: &mut AppState, verb: &str, arg: &str) {
        let engine = st.audio.as_ref().map(|a| a.engine.clone());
        let apply = |st: &mut AppState, spec: ToneSpec| {
            tones::store(&mut st.config, &spec);
            if let Some(e) = &engine {
                e.set_tone(spec);
            }
        };
        match verb {
            "tone" => {
                // (picked by hand: it plays in songs too, until their own is asked for, D1112)
                let spec = tones::spec_for(&st.config, arg);
                apply(st, spec);
                tones::set_songs_own(&mut st.config, false);
            }
            // (an open song's engine is `Rack::tone_picked`'s)
            "tonesongs" => tones::set_songs_own(&mut st.config, arg == "own"),
            "tonecycle" => {
                let next = tones::next(tones::outside(&st.config));
                let spec = tones::spec_for(&st.config, next);
                apply(st, spec);
                self.say(format!("Tone: {}", tones::label(next)));
            }
            _ => {}
        }
    }

    pub(super) fn draw_tone(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) -> f32 {
        // (not the engine's: an open song or the amp room may have it on the rig)
        let cur = tones::outside(&st.config);
        // (P54.5, D209: the Custom tone's knobs and saved tones left this page; the amp room is the one editor, D142)
        let y = self.draw_tone_choice(ui, st, body, cur);
        self.draw_tone_more(ui, st, body, y)
    }

    /// One tone story (P37.6b, D138): the sounds a beginner picks from first (Your sound: your rig from the amp room;
    /// Clean, Crunch, Lead), what songs play (D1112), the amp room as the place for everything else, then the other
    /// tones (As is, Acoustic, Custom; Bass on a guitar) as a quieter row. Returns where the page goes on.
    fn draw_tone_choice(&mut self, ui: &mut Ui, st: &AppState, body: Rect, now: &str) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        text::draw(
            &p,
            "Tone outside songs",
            pos2(body.min.x, body.min.y + px(2.0)),
            Align2::LEFT_TOP,
            Style::new(22.0, 800, th.text),
            None,
        );
        let main = main_tones(st.instrument().is_bass());
        let ty = caption_lines(
            &p,
            "What you play through in the menus, on Home and when no song is open. Your sound is your own rig, set up \
             in the amp room.",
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
            .filter(|n| !main.iter().any(|m| m.0 == **n) && (**n != "custom" || now == "custom"))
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
        let (rects, clicked) = widgets::segmented(ui, seg, "set-tone-main", &so);
        let acts: Vec<String> = main.iter().map(|m| format!("tone:{}", m.0)).collect();
        if let (Some(first), Some(last), Some(more)) =
            (rects.first(), rects.get(main.len() - 1), rects.last())
        {
            let r = first.union(*last).expand(px(2.0));
            self.choice("tone-main", r, sel.filter(|&i| i < main.len()), acts.clone());
            // (the ▾ is a row of its own: ← → pick the tone, ↓ then Enter opens the others)
            let ctl = super::cursor::Ctl::Press("toneothers".into());
            self.row("toneothers", more.expand(px(2.0)), px(16.0), ctl);
        }
        if let Some(i) = clicked {
            if i < main.len() {
                self.acts.push(acts[i].clone());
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
        // the other tones, quieter, right under their ▾, only while it has them open
        let mut y = seg.max.y;
        if self.tone_others {
            y = self.draw_tone_others(ui, body, y + px(14.0), &others, now);
        }
        let y = self.draw_tone_songs(ui, st, body, y + px(26.0));
        // everything else is the amp room's
        let bw = widgets::button_width(&ctx, "Open the amp room", "", 14.0, true);
        let b = Rect::from_min_size(pos2(body.min.x, y + px(24.0)), vec2(bw, px(44.0)));
        self.button(
            ui,
            b,
            "Open the amp room",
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
            "Your rigs, gear and captures live there. F3 opens it from Home, your songs and in a song.",
            b.max.x + px(18.0),
            b.min.y + px(4.0),
            body.max.x - b.max.x - px(18.0),
            13.0,
            2,
        );
        b.max.y + px(24.0)
    }

    /// What songs play (D1112): their own tones, or the tone picked above.
    fn draw_tone_songs(&mut self, ui: &mut Ui, st: &AppState, body: Rect, y: f32) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        text::draw(
            &p,
            "In songs",
            pos2(body.min.x, y),
            Align2::LEFT_TOP,
            Style::new(17.0, 800, th.text),
            None,
        );
        let same = format!("{} too", tones::outside_label(&st.config));
        let labels = ["The song's own tone", same.as_str()];
        let widths = segment_widths(ui.ctx(), &labels, 14.0, 16.0);
        let w = widths.iter().sum::<f32>() + px(4.0) + 2.0 * px(4.0);
        let seg = Rect::from_min_size(pos2(body.min.x, y + px(32.0)), vec2(w, px(44.0)));
        let sel = Some(usize::from(!tones::songs_own(&st.config)));
        let mut so = Segmented::new(&labels, sel);
        so.size = 14.0;
        so.widths = Some(widths);
        so.pad = 4.0;
        let acts = vec!["tonesongs:own".to_string(), "tonesongs:same".to_string()];
        self.choice("tone-songs", seg, sel, acts.clone());
        let (_, clicked) = widgets::segmented(ui, seg, "set-tone-songs", &so);
        if let Some(i) = clicked {
            self.acts.push(acts[i].clone());
        }
        let cy = caption_lines(
            &p,
            "The song's own: its amps and pedals, changing as it does. Picking a tone above plays it in songs too; the \
             Rig card in a song goes back to the song's own.",
            body.min.x,
            seg.max.y + px(10.0),
            body.width(),
            13.0,
            3,
        );
        cy.max(seg.max.y)
    }

    /// The other tones' row (As is, Bass, Acoustic). Returns its foot.
    fn draw_tone_others(
        &mut self,
        ui: &mut Ui,
        body: Rect,
        oy: f32,
        others: &[(&str, &str)],
        now: &str,
    ) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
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
        let acts: Vec<String> = others.iter().map(|o| format!("tone:{}", o.0)).collect();
        self.choice(
            "tone-other",
            oseg,
            others.iter().position(|o| o.0 == now),
            acts.clone(),
        );
        let (_, oclicked) = widgets::segmented(ui, oseg, "set-tone-other", &oso);
        if let Some(i) = oclicked {
            self.acts.push(acts[i].clone());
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
        oseg.max.y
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
                    "off: songs play on quickRS's models  \u{b7}  {n} capture{} in the amp room",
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
    fn your_sound_and_the_simple_tones_lead() {
        let keys: Vec<&str> = main_tones(false).iter().map(|m| m.0).collect();
        assert_eq!(keys, ["board", "clean", "crunch", "lead"]);
        assert_eq!(main_tones(true)[1].0, "bass");
    }
}
