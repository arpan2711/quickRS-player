//! The Display page (port of settingsview.py `draw_display`, `tile_row`; rebuilt in P35.3, D92, trimmed in P54.5, D208:
//! the theme and string colours, notation's fine-tuning, the highway, the tiles' order, the quickRS Widget card, more
//! looks folded), and the classic look's Practice
//! page (`draw_practice`, the Python app's, for the parity shots: the new look's Timing replaces it). Library: library.rs.

use eframe::egui;
use egui::{Align2, CursorIcon, Rect, Sense, Ui, pos2, vec2};
use qrs_ui::anim;
use qrs_ui::icons::{self, Icon};
use qrs_ui::keys::{CapOn, keycap};
use qrs_ui::knobs;
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::{self, ThemeName, t};
use qrs_ui::units::px;
use qrs_ui::widgets::{self, Segmented, interact};

use super::{SettingsView, TileDrag, centre_x, centre_y, line_h, snap};
use crate::player::tiles;
use crate::player::tuner_face::{self, Face, Reading};
use crate::player::{Backdrop, GEM_SIZES, HW_SHADE, LOOK_STEPS, NoteColours, STAGE_KEYS, gem_from};
use crate::state::AppState;

/// The names of `text::TEXT_SIZES`.
const TEXT_SIZE_LABELS: [&str; 3] = ["Standard", "Large", "Larger"];
const NOTATIONS: [(&str, &str); 5] = [
    ("show", "Notation under the tab"),
    ("snap", "Snap to beats"),
    ("rests", "Rests"),
    ("beams", "Beams & ties"),
    ("triplets", "Triplets"),
];

/// A row's name over its choices (its key beside it); returns the y under it.
fn sub_head(p: &egui::Painter, label: &str, key: &str, x: f32, y: f32, h: f32) -> f32 {
    let r = text::draw(
        p,
        label,
        pos2(x, y),
        Align2::LEFT_TOP,
        Style::new(14.0, 700, t().text_2),
        None,
    );
    if !key.is_empty() {
        keycap(
            p,
            key,
            pos2(r.max.x + px(10.0), centre_y(r)),
            Align2::LEFT_CENTER,
            11.0,
            CapOn::Material,
        );
    }
    y + h
}

pub(super) fn seg_opts<'a>(labels: &'a [&'a str], sel: usize) -> Segmented<'a> {
    let mut so = Segmented::new(labels, Some(sel));
    so.size = 14.0;
    so.r = 16.0;
    so.inner_r = 12.0;
    so.gap = 6.0;
    so
}

impl SettingsView {
    /// Display (P54.5, D208): what you set once about the look, under four headings (P61.18, D947): APP (theme, text
    /// size) and NOTES (string colours, fretting fingers, notation) side by side; SONG SCREEN (the highway's background
    /// and looks, the cards' order) across, "More looks" folded under it (D83); TUNER, its faces as pictures (P62.7,
    /// D1103). Gone from here, each with one home: notation on or off (N, Controls › View), the note
    /// tile's piano / neck (its tile), the highway's note size (P54.13, D441: the Highway key's card in a song), the
    /// widget and the experimental switches (their pages).
    pub(super) fn draw_display(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (gap, pad) = (px(24.0), px(22.0));
        let colw = snap((body.width() - gap) / 2.0);
        let seg_h = px(44.0) + 2.0 * px(6.0);
        let hh = Self::h_heading(&ctx);
        let sh = line_h(&ctx, 14.0) + px(8.0); // a row's name over its choices
        let (x, wd) = (body.min.x + pad, colw - 2.0 * pad);
        let x2 = body.min.x + colw + gap + pad;

        // APP and NOTES side by side, as tall as each other
        let sw_h = Self::h_switch("md", true);
        let app_h = hh + 2.0 * (sh + seg_h) + px(16.0) + px(12.0) + sw_h;
        let fine_open = self.folds.is_open("notation");
        let fine_n = NOTATIONS.len() - 1;
        let notes_h = hh
            + 2.0 * (sw_h + px(10.0))
            + px(widgets::FOLD_ROW_H)
            + if fine_open {
                px(12.0) + fine_n as f32 * (Self::h_switch("sm", false) + px(8.0)) - px(8.0)
            } else {
                0.0
            }
            + px(14.0)
            + line_h(&ctx, 12.0);
        let top_h = 2.0 * pad + app_h.max(notes_h);
        let app = Rect::from_min_size(body.min, vec2(colw, top_h));
        let notes = Rect::from_min_size(pos2(body.min.x + colw + gap, body.min.y), vec2(colw, top_h));
        paint::card(&p, app, 24.0, false);
        paint::card(&p, notes, 24.0, false);

        let y = self.heading(
            &p,
            "APP",
            x,
            app.min.y + pad,
            Some(x + wd),
            "theme: also in the sidebar",
            "",
        );
        self.named = Some(("APP", "Theme"));
        let y = sub_head(&p, "Theme", "", x, y, sh);
        let seg = Rect::from_min_size(pos2(x, y), vec2(wd, seg_h));
        // (every theme, in the sidebar pick's order)
        let labels: Vec<&str> = ThemeName::ALL.iter().map(|n| n.label()).collect();
        let sel = theme::theme().index();
        let acts: Vec<String> = ThemeName::ALL
            .iter()
            .map(|n| format!("theme:{}", n.key()))
            .collect();
        self.choice("theme", seg, Some(sel), acts.clone());
        let (_, clicked) = widgets::segmented(ui, seg, ("set-look", "theme"), &seg_opts(&labels, sel));
        if let Some(k) = clicked {
            self.acts.push(acts[k].clone());
        }
        // the text size (P54.7, D241): the words bigger, the layout as it is
        self.named = Some(("APP", "Text size"));
        let y = sub_head(&p, "Text size", "", x, seg.max.y + px(16.0), sh);
        let seg = Rect::from_min_size(pos2(x, y), vec2(wd, seg_h));
        let sizes = text::TEXT_SIZES;
        let sel = sizes.iter().position(|&p| p == text::text_size()).unwrap_or(0);
        let acts: Vec<String> = sizes.iter().map(|s| format!("textsize:{s}")).collect();
        self.choice("textsize", seg, Some(sel), acts.clone());
        let (_, clicked) = widgets::segmented(ui, seg, "set-textsize", &seg_opts(&TEXT_SIZE_LABELS, sel));
        if let Some(k) = clicked {
            self.acts.push(acts[k].clone());
        }
        // (P63.7: what the system asks for, until it's set here)
        self.named = Some(("APP", "Less motion"));
        let less = crate::motion::less(&st.config);
        self.switch_row(
            ui,
            x,
            seg.max.y + px(12.0),
            wd,
            "Less motion",
            "Things fade in place, nothing slides",
            less,
            &format!("toggle:less_motion:{}", if less { "on" } else { "off" }),
            "md",
            "",
            700,
        );

        let mut y = self.heading(&p, "NOTES", x2, notes.min.y + pad, None, "", "");
        self.named = Some(("NOTES", "String colours"));
        y += self.switch_row(
            ui,
            x2,
            y,
            wd,
            "String colours",
            "RS's colours on tab, tuner and neck",
            st.config.bool("string_colors", false),
            "toggle:string_colors:off",
            "md",
            "",
            700,
        ) + px(10.0);
        // the fretting finger RS charted on single notes (P54.10, D251): few songs have it
        self.named = Some(("NOTES", "Fretting fingers"));
        y += self.switch_row(
            ui,
            x2,
            y,
            wd,
            "Fretting fingers",
            "RS's finger by single notes, if charted",
            st.config.bool(crate::player::hints::FINGERS_KEY, true),
            &format!("toggle:{}:on", crate::player::hints::FINGERS_KEY),
            "md",
            "",
            700,
        ) + px(10.0);
        // notation: its fine-tuning, folded (on or off is N, or a song's Controls › View)
        let nota = st.config.get("notation").and_then(|v| v.as_object()).cloned();
        let nota_on = |k: &str| {
            nota.as_ref()
                .and_then(|m| m.get(k))
                .and_then(|v| v.as_bool())
                .unwrap_or(true)
        };
        self.named = Some(("NOTES", "Fine-tune notation"));
        let (h, open) = self.fold(
            ui,
            x2 - px(10.0),
            y,
            wd + px(20.0),
            "notation",
            "Fine-tune notation",
            "snap to beats \u{b7} rests \u{b7} beams & ties \u{b7} triplets",
        );
        y += h;
        if open {
            y += px(12.0);
            for (k, label) in &NOTATIONS[1..] {
                y += self.switch_row(
                    ui,
                    x2 + px(32.0),
                    y,
                    wd - px(32.0),
                    label,
                    "",
                    nota_on(k),
                    &format!("nota:{k}"),
                    "sm",
                    "",
                    600,
                ) + px(8.0);
            }
            y -= px(8.0);
        }
        text::draw(
            &p,
            "Notation on or off: N, or a song's Controls \u{203a} View.",
            pos2(x2, y + px(14.0)),
            Align2::LEFT_TOP,
            Style::new(12.0, 500, th.caption),
            Some(wd),
        );

        // SONG SCREEN: the highway's background (P30.10; also D; P54.29), its looks (P54.21) and RS's stage data
        // (P54.29) at the left; the cards' order at the right
        let look_row = px(40.0);
        let cur_bg = Backdrop::parse(&st.config.str("hw_backdrop", "live"));
        let n_bg = Backdrop::ALL.len();
        let tgap = px(8.0);
        let cols_fit = (((wd + tgap) / (px(72.0) + tgap)).floor() as usize).clamp(3, n_bg);
        let bg_rows = n_bg.div_ceil(cols_fit);
        let bg_cols = n_bg.div_ceil(bg_rows);
        let tile_w = snap((wd - (bg_cols - 1) as f32 * tgap) / bg_cols as f32);
        let img_h = snap(tile_w * 0.5625);
        let lab_h = line_h(&ctx, 12.0) + px(6.0);
        let grid_h = bg_rows as f32 * (img_h + lab_h) + (bg_rows - 1) as f32 * tgap;
        // (the shade's five steps take the row's right side when they fit, else a line of their own)
        let name_w = text::width(&ctx, HW_SHADE.name, Style::new(13.0, 600, th.text_2));
        let shade_w = wd - name_w - px(18.0);
        let shade_need: f32 = widgets::segment_widths(&ctx, HW_SHADE.labels, 12.0, 4.0)
            .iter()
            .sum::<f32>()
            + 2.0 * px(4.0)
            + 4.0 * px(4.0);
        let shade_two = shade_need > shade_w;
        let file_open = self.folds.is_open("hwfile");
        let file_h = px(widgets::FOLD_ROW_H)
            + if file_open {
                px(8.0) + STAGE_KEYS.len() as f32 * (Self::h_switch("sm", true) + px(4.0))
            } else {
                0.0
            };
        let order = tiles::tile_order(st);
        let (row_h, rgap) = (px(40.0), px(4.0));
        let n = order.len() as f32;
        let list_h = 2.0 * px(6.0) + n * row_h + (n - 1.0) * rgap;
        let left_h = sh
            + grid_h
            + px(16.0)
            + sh
            + LOOK_STEPS.len() as f32 * look_row
            + if shade_two { look_row - px(6.0) } else { 0.0 }
            + px(4.0)
            + file_h
            + px(12.0)
            + line_h(&ctx, 12.0);
        let right_h = sh + list_h;
        let screen = Rect::from_min_size(
            pos2(body.min.x, app.max.y + gap),
            vec2(body.width(), 2.0 * pad + hh + left_h.max(right_h)),
        );
        paint::card(&p, screen, 24.0, false);
        let top = self.heading(&p, "SONG SCREEN", x, screen.min.y + pad, None, "", "");

        self.named = Some(("SONG SCREEN", "Highway background"));
        let y = sub_head(&p, "Highway background", "D", x, top, sh);
        let grid = Rect::from_min_size(pos2(x, y), vec2(wd, grid_h)).expand(px(3.0));
        let sel = Backdrop::ALL.iter().position(|b| *b == cur_bg);
        let acts = Backdrop::ALL
            .iter()
            .map(|b| format!("set:hw_backdrop:{}", b.key()))
            .collect();
        self.choice("hwbg", grid, sel, acts);
        self.backdrop_grid(ui, x, y, (tile_w, img_h, lab_h, tgap), bg_cols, cur_bg);
        // the highway's looks (P54.21, D353): notes and strings, the background's shade, glow; the middle as it was
        let mut y = sub_head(&p, "Highway look", "", x, y + grid_h + px(16.0), sh);
        for l in LOOK_STEPS {
            self.named = Some(("SONG SCREEN", l.name));
            let cy = y + look_row / 2.0 - px(4.0);
            text::draw(
                &p,
                l.name,
                pos2(x, cy),
                Align2::LEFT_CENTER,
                Style::new(13.0, 600, th.text_2),
                None,
            );
            let five = l.words.len() > 3;
            let sel = l.from(&st.config);
            let base = Segmented {
                size: 12.0,
                r: 13.0,
                inner_r: 10.0,
                pad: 4.0,
                ..Segmented::new(l.labels, Some(sel))
            };
            let (rect, so) = if !five {
                let cw = (wd * 0.62).min(px(300.0));
                (
                    Rect::from_min_size(pos2(x + wd - cw, cy - px(15.0)), vec2(cw, px(30.0))),
                    base,
                )
            } else if !shade_two {
                (
                    Rect::from_min_size(pos2(x + wd - shade_w, cy - px(15.0)), vec2(shade_w, px(30.0))),
                    widgets::fit_segmented(&ctx, shade_w, base, None),
                )
            } else {
                y += look_row - px(6.0);
                let cy = y + look_row / 2.0 - px(4.0);
                (
                    Rect::from_min_size(pos2(x, cy - px(15.0)), vec2(wd, px(30.0))),
                    widgets::fit_segmented(&ctx, wd, base, None),
                )
            };
            let acts: Vec<String> = l.words.iter().map(|w| format!("set:{}:{w}", l.key)).collect();
            self.choice(&format!("hwlook:{}", l.key), rect, Some(sel), acts.clone());
            let (_, clicked) = widgets::segmented(ui, rect, ("set-hwlook", l.key), &so);
            if let Some(i) = clicked.filter(|&i| i != sel) {
                self.acts.push(acts[i].clone());
            }
            y += look_row;
        }
        // RS's stage data (P54.29, D484): a fold of switches, all off until turned on
        self.named = Some(("SONG SCREEN", "From the song's file"));
        let (h, open) = self.fold(
            ui,
            x - px(10.0),
            y + px(4.0),
            wd + px(20.0),
            "hwfile",
            "From the song's file",
            "RS's light show, crowd, tone changes, sections, beats",
        );
        let mut y3 = y + px(4.0) + h;
        if open {
            y3 += px(8.0);
            for (key, name, hint) in STAGE_KEYS {
                y3 += self.switch_row(
                    ui,
                    x + px(12.0),
                    y3,
                    wd - px(12.0),
                    name,
                    hint,
                    st.config.bool(key, false),
                    &format!("toggle:{key}:off"),
                    "sm",
                    "",
                    600,
                ) + px(4.0);
            }
        }
        text::draw(
            &p,
            "Highway note size is set in a song: Highway size.",
            pos2(x, y3 + px(12.0)),
            Align2::LEFT_TOP,
            Style::new(12.0, 500, th.caption),
            Some(wd),
        );
        // the cards in their order (drag a row by its grip to move the card); each folds on its own header (D91), so
        // no switches here
        self.named = Some(("SONG SCREEN", "Card order"));
        let y2 = sub_head(&p, "Card order", "", x2, top, sh);
        text::draw(
            &p,
            "drag to move",
            pos2(x2 + wd, top + line_h(&ctx, 14.0) / 2.0),
            Align2::RIGHT_CENTER,
            Style::new(12.0, 500, th.caption),
            None,
        );
        let lst = Rect::from_min_size(pos2(x2, y2), vec2(wd, list_h));
        paint::well(&p, lst, 16.0);
        self.tile_list_y = lst.min.y;
        let drag_key = self.tile_drag.as_ref().map(|d| d.key);
        for (i, (k, _)) in order.iter().enumerate() {
            if drag_key == Some(*k) {
                continue; // drawn last, on top
            }
            let slot = px(6.0) + i as f32 * (row_h + rgap);
            let ry = anim::smooth(&ctx, ("srow", *k), slot, 0.05, None);
            self.tile_row(
                ui,
                st,
                Rect::from_min_size(
                    pos2(lst.min.x + px(6.0), lst.min.y + snap(ry)),
                    vec2(lst.width() - px(12.0), row_h),
                ),
                k,
                false,
            );
        }
        if let Some(d) = &self.tile_drag
            && let Some((k, _)) = order.iter().find(|o| o.0 == d.key).copied()
        {
            let r = Rect::from_min_size(
                pos2(lst.min.x + px(6.0), snap(d.y)),
                vec2(lst.width() - px(12.0), row_h),
            );
            self.tile_row(ui, st, r, k, true);
        }
        // "More looks", then the tuner's face
        let y = screen.max.y + px(12.0);
        self.anchor("morelooks", y, body);
        let y = self.draw_more_looks(ui, st, body, y) + gap;
        self.anchor("tuner", y, body);
        self.draw_tuner_faces(ui, st, body, y)
    }

    /// TUNER (P62.7, D1103): the five faces as they look in tune, a picture each, the chosen one ringed. They stood as
    /// dots on the tuner's own card until then.
    fn draw_tuner_faces(&mut self, ui: &Ui, st: &AppState, body: Rect, y: f32) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let (pad, gap) = (px(22.0), px(12.0));
        let hh = Self::h_heading(&ctx);
        let w = body.width() - 2.0 * pad;
        let n = Face::ALL.len();
        // (in the screen's own pixels: the dials' lettering stops shrinking at its smallest size, and ran into itself
        // on five narrow pictures in a small window)
        let five = (w - 4.0 * gap) / 5.0 * ctx.pixels_per_point();
        let cols = if five >= 165.0 { n } else { 3 };
        let tile_w = snap((w - (cols - 1) as f32 * gap) / cols as f32);
        let inner = px(8.0);
        let face_w = tile_w - 2.0 * inner;
        let img_h = Face::ALL.iter().map(|f| f.height(face_w)).fold(0.0, f32::max) + 2.0 * inner;
        let lab_h = line_h(&ctx, 13.0) + px(6.0);
        let rows = n.div_ceil(cols) as f32;
        let grid_h = rows * (img_h + lab_h) + (rows - 1.0) * gap;
        let card = Rect::from_min_size(pos2(body.min.x, y), vec2(body.width(), 2.0 * pad + hh + grid_h));
        paint::card(&p, card, 24.0, false);
        let x = card.min.x + pad;
        let top = self.heading(
            &p,
            "TUNER",
            x,
            card.min.y + pad,
            Some(card.max.x - pad),
            "the tuner on the song screen",
            "",
        );
        self.named = Some(("TUNER", "Tuner face"));
        let cur = Face::parse(&st.config.str("tuner_face", ""));
        self.choice(
            "tunerface",
            Rect::from_min_size(pos2(x, top), vec2(w, grid_h)).expand(px(4.0)),
            Face::ALL.iter().position(|f| *f == cur),
            Face::ALL
                .iter()
                .map(|f| format!("set:tuner_face:{}", f.key()))
                .collect(),
        );
        for (i, f) in Face::ALL.into_iter().enumerate() {
            let at = pos2(
                x + (i % cols) as f32 * (tile_w + gap),
                top + (i / cols) as f32 * (img_h + lab_h + gap),
            );
            let img = Rect::from_min_size(at, vec2(tile_w, img_h));
            let tile = Rect::from_min_size(at, vec2(tile_w, img_h + lab_h));
            let resp = interact(ui, tile, ("set-tunerface", f.key()), Sense::click());
            paint::well(&p, img, 12.0);
            let fh = f.height(face_w);
            let r = Rect::from_min_size(
                pos2(img.min.x + inner, snap(centre_y(img) - fh / 2.0)),
                vec2(face_w, fh),
            );
            if f == Face::Digital {
                knobs::arc_gauge(&p, r, Some(0.0), th.hit);
            } else {
                // (fresh parts each time: they settle at once, so a still picture that never asks for a frame)
                let rd = Reading {
                    cents: Some(0.0),
                    in_tune: true,
                    heard: Some("E2"),
                    semis: 0,
                };
                tuner_face::draw(&p, r, f, &mut Default::default(), &rd);
            }
            let on = f == cur;
            if on || resp.hovered() {
                p.rect_stroke(
                    img,
                    px(12.0),
                    egui::Stroke::new(
                        px(if on { 2.5 } else { 1.5 }),
                        if on { th.accent } else { th.text_2 },
                    ),
                    egui::StrokeKind::Outside,
                );
            }
            text::draw(
                &p,
                f.label(),
                pos2(centre_x(img), img.max.y + px(6.0)),
                Align2::CENTER_TOP,
                Style::new(
                    13.0,
                    if on { 700 } else { 500 },
                    if on { th.text } else { th.caption },
                ),
                Some(tile_w),
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() && !on {
                self.acts.push(format!("set:tuner_face:{}", f.key()));
            }
        }
        card.max.y
    }

    /// Experimental (D1097; a page since P62.11, D1107): what's off until asked for, and out of sight until then. A
    /// card for each kind of thing.
    pub(super) fn draw_experimental(&mut self, ui: &Ui, st: &AppState, body: Rect) -> f32 {
        use crate::experimental as exp;
        let p = ui.painter().clone();
        let pad = px(22.0);
        let row = Self::h_switch("md", true);
        let h = 2.0 * pad + Self::h_heading(ui.ctx()) + 2.0 * row + px(10.0);
        let card = Rect::from_min_size(body.min, vec2(body.width(), h));
        paint::card(&p, card, 24.0, false);
        let (x, w) = (card.min.x + pad, card.width() - 2.0 * pad);
        let mut y = self.heading(&p, "PRACTICE", x, card.min.y + pad, None, "", "");
        for (name, what, on, key) in [
            (
                "Difficulty levels",
                "start a song with fewer notes and add them as you improve; off, every note shows",
                exp::levels(&st.config),
                exp::LEVELS,
            ),
            (
                "Teacher card",
                "each phrase's level and what's next, beside the tab and in full screen",
                exp::teacher(&st.config),
                exp::TEACHER,
            ),
        ] {
            self.named = Some(("PRACTICE", name));
            self.switch_row(
                ui,
                x,
                y,
                w,
                name,
                what,
                on,
                &format!("toggle:{key}:off"),
                "md",
                "",
                600,
            );
            y += row + px(10.0);
        }
        card.max.y
    }

    /// The backgrounds as previews (P54.29, D481): a tile each (its picture with a sketch of the strings, its name
    /// under it), `cols` to a row; the chosen one ringed in the accent. A click sets it.
    fn backdrop_grid(
        &mut self,
        ui: &Ui,
        x: f32,
        y: f32,
        (tile_w, img_h, lab_h, tgap): (f32, f32, f32, f32),
        cols: usize,
        cur: Backdrop,
    ) {
        let th = t();
        let p = ui.painter().clone();
        for (i, b) in Backdrop::ALL.into_iter().enumerate() {
            let (cx, cy) = (i % cols, i / cols);
            let tile = Rect::from_min_size(
                pos2(
                    x + cx as f32 * (tile_w + tgap),
                    y + cy as f32 * (img_h + lab_h + tgap),
                ),
                vec2(tile_w, img_h + lab_h),
            );
            let img = Rect::from_min_size(tile.min, vec2(tile_w, img_h));
            let resp = interact(ui, tile, ("set-hwbg", b.key()), Sense::click());
            // (cut to the frame's round corners a pixel row at a time: a bright picture's square ones stuck out)
            let (rad, one) = (px(6.0), 1.0 / p.pixels_per_point());
            let n = (rad / one).ceil() as usize;
            for k in 0..n {
                let up = rad - (k as f32 + 1.0) * one;
                let side = rad - (rad * rad - up.max(0.0).powi(2)).sqrt();
                for y in [img.min.y + k as f32 * one, img.max.y - (k as f32 + 1.0) * one] {
                    let row = Rect::from_min_size(pos2(img.min.x + side, y), vec2(tile_w - 2.0 * side, one));
                    crate::player::preview(&p.with_clip_rect(row.intersect(p.clip_rect())), img, b);
                }
            }
            let rest = img.shrink2(vec2(0.0, n as f32 * one));
            crate::player::preview(&p.with_clip_rect(rest.intersect(p.clip_rect())), img, b);
            let on = b == cur;
            let (w, col) = if on {
                (px(2.5), th.accent)
            } else if resp.hovered() {
                (px(1.5), th.text_2)
            } else {
                (px(1.0), th.line)
            };
            p.rect_stroke(
                img.expand(if on { px(1.5) } else { 0.0 }),
                px(6.0),
                egui::Stroke::new(w, col),
                egui::StrokeKind::Outside,
            );
            text::draw(
                &p,
                b.label(),
                pos2(centre_x(img), img.max.y + px(4.0)),
                Align2::CENTER_TOP,
                Style::new(
                    12.0,
                    if on { 700 } else { 500 },
                    if on { th.text } else { th.caption },
                ),
                Some(tile_w),
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() && !on {
                self.acts.push(format!("set:hw_backdrop:{}", b.key()));
            }
        }
    }

    /// "More looks", folded (P54.5; D83 wanted one look): the highway's note colours and box size.
    /// Returns where the page ends.
    fn draw_more_looks(&mut self, ui: &mut Ui, st: &mut AppState, body: Rect, y: f32) -> f32 {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let seg_h = px(44.0) + 2.0 * px(6.0);
        self.named = Some(("SONG SCREEN", "More looks"));
        let (h, open) = self.fold(
            ui,
            body.min.x,
            y,
            body.width(),
            "morelooks",
            "More looks",
            "the highway's note colours and box size",
        );
        let mut y = y + h;
        if !open {
            return y;
        }
        let x = body.min.x + px(42.0);
        let wd = (body.width() - px(42.0)).min(px(640.0));
        let colours: Vec<String> = NoteColours::ALL.iter().map(|c| c.label().to_string()).collect();
        let gems: Vec<String> = GEM_SIZES.iter().map(|g| format!("{:.0}%", g * 100.0)).collect();
        let rows: [(&str, &Vec<String>, usize, &str); 2] = [
            (
                "Highway note colours",
                &colours,
                {
                    let cur = NoteColours::parse(&st.config.str("hw_colours", "vivid"));
                    NoteColours::ALL.iter().position(|&c| c == cur).unwrap_or(0)
                },
                "set-hwcolours",
            ),
            ("Highway note boxes", &gems, gem_from(&st.config), "set-hwgem"),
        ];
        y += px(14.0);
        for (k, (label, opts, sel, id)) in rows.into_iter().enumerate() {
            text::draw(
                &p,
                label,
                pos2(x, y),
                Align2::LEFT_TOP,
                Style::new(14.0, 700, th.text_2),
                None,
            );
            y += line_h(&ctx, 14.0) + px(8.0);
            let seg = Rect::from_min_size(pos2(x, y), vec2(wd, seg_h));
            let opts: Vec<&str> = opts.iter().map(String::as_str).collect();
            let acts: Vec<String> = (0..opts.len())
                .map(|i| match k {
                    0 => format!("set:hw_colours:{}", NoteColours::ALL[i].key()),
                    _ => format!("set:hw_gem:{:.0}", GEM_SIZES[i] * 100.0),
                })
                .collect();
            self.choice(id.trim_start_matches("set-"), seg, Some(sel), acts.clone());
            let (_, clicked) = widgets::segmented(ui, seg, id, &seg_opts(&opts, sel));
            if let Some(i) = clicked {
                self.acts.push(acts[i].clone());
            }
            y = seg.max.y + px(16.0);
        }
        y - px(16.0) // (no gap after the last)
    }

    /// One tile in the SONG SCREEN list: a grip to drag it by and its name (with its key; P54.5: no switch, a tile
    /// folds on its own header). The whole row drags.
    fn tile_row(&mut self, ui: &Ui, st: &mut AppState, row: Rect, key: &'static str, lifted: bool) {
        let th = t();
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let mouse = ctx.input(|i| i.pointer.hover_pos());
        if lifted || mouse.is_some_and(|m| row.contains(m) && ui.clip_rect().contains(m)) {
            paint::raised(
                &p,
                row,
                Some(10.0),
                if lifted { 8.0 } else { 3.0 },
                Fill::Base,
                0.0,
            );
        }
        let grip = Rect::from_min_size(row.min, vec2(px(34.0), row.height()));
        let cy = centre_y(row);
        icons::icon(&p, Icon::Grip, pos2(centre_x(grip), cy), 16.0, th.tick);
        let gresp = interact(ui, row, ("set-grip", key), Sense::drag());
        if gresp.hovered() || lifted {
            ctx.set_cursor_icon(CursorIcon::Move);
        }
        if gresp.drag_started()
            && let Some(pos) = gresp.interact_pointer_pos()
        {
            self.tile_drag = Some(TileDrag {
                key,
                grab: pos.y - row.min.y,
                y: row.min.y,
            });
        }
        if lifted && let Some(d) = &mut self.tile_drag {
            if gresp.dragged()
                && let Some(pos) = gresp.interact_pointer_pos()
            {
                d.y = pos.y - d.grab;
                // reorder while dragging: the row goes where its middle is among the others
                let centre = d.y + row.height() / 2.0;
                let order = tiles::tile_order(st);
                let rows = self.tile_rows.clone();
                let others: Vec<(&'static str, bool)> =
                    order.iter().filter(|o| o.0 != key).copied().collect();
                let idx = others
                    .iter()
                    .filter(|o| rows.iter().any(|(r, k)| *k == o.0 && centre_y(*r) < centre))
                    .count();
                let mine = order.iter().find(|o| o.0 == key).copied().unwrap_or((key, true));
                let mut new = others.clone();
                new.insert(idx.min(new.len()), mine);
                if new != order {
                    tiles::set_tiles(st, &new);
                }
            }
            if gresp.drag_stopped() || !gresp.dragged() && !gresp.is_pointer_button_down_on() {
                // settle from where it was dropped
                let dy = d.y - self.tile_list_y;
                anim::forget(("srow", key));
                let _ = anim::smooth(&ctx, ("srow", key), dy, 0.05, Some(dy));
                self.tile_drag = None;
                self.acts.push("saveconfig".into());
            }
        }
        let name = tiles::tile_label(key);
        text::draw(
            &p,
            name,
            pos2(row.min.x + px(38.0), cy),
            Align2::LEFT_CENTER,
            Style::new(14.0, 600, th.text),
            None,
        );
        if !lifted {
            self.tile_rows.push((row, key));
            let ctl = super::cursor::Ctl::Step {
                minus: format!("tilemove:{key}:-1"),
                plus: format!("tilemove:{key}:1"),
            };
            self.row(format!("tile:{key}"), row, px(10.0), ctl);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page drawn headless: its rows.
    fn rows(st: &mut AppState, page: &str) -> Vec<(&'static str, &'static str)> {
        let ctx = egui::Context::default();
        text::install(&ctx);
        let mut v = SettingsView::new(page);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200.0, 3000.0))),
            ..Default::default()
        };
        v.collecting = true;
        let mut out = ctx.run_ui(input, |ui| {
            let body = Rect::from_min_size(pos2(20.0, 20.0), vec2(1160.0, 2900.0));
            match page {
                "widget" => v.draw_widget_card(ui, st, body, body.min.y),
                "experimental" => v.draw_experimental(ui, st, body),
                _ => v.draw_display(ui, st, body),
            };
        });
        out.textures_delta.clear();
        v.rows
            .iter()
            .filter(|r| !r.name.is_empty())
            .map(|r| (r.group, r.name))
            .collect()
    }

    #[test]
    fn display_has_its_headings_and_a_widget_off_hides_its_options() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut st = AppState::for_test(&ctx, dir.path().to_path_buf(), Default::default());
        let display = rows(&mut st, "display");
        let off = rows(&mut st, "widget");
        st.config.set("note_widget", true);
        let on = rows(&mut st, "widget");
        let mut headings: Vec<&str> = display.iter().map(|r| r.0).collect();
        headings.dedup();
        assert_eq!(headings, ["APP", "NOTES", "SONG SCREEN", "TUNER"]);
        assert_eq!(
            rows(&mut st, "experimental"),
            [("PRACTICE", "Difficulty levels"), ("PRACTICE", "Teacher card")]
        );
        for h in headings {
            let n = display.iter().filter(|r| r.0 == h).count();
            assert!(n <= 7, "{h}: {n} rows");
        }
        assert_eq!(off, [("WIDGET", "quickRS Widget")]);
        assert_eq!(on.len(), 7, "{on:?}");
        assert!(on.iter().all(|r| r.0 == "WIDGET"));
    }
}
