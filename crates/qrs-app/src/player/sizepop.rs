//! The tab's and the highway's size controls in one popover (new in quickRS, P54.6, D221). The toolbars used to
//! carry three steppers each (the tab's zoom, bar width and string spacing; the highway's note speed, note size and
//! camera) and a row of switches; now each toolbar has the RS Highway key, one quiet "Tab size" / "Highway" key and
//! full screen. The key opens this card under it with the three steppers (− amount +, a click on the amount puts
//! it back); a click outside it or Esc closes it. The tab's switches (compact rows, written as, chord names) and
//! the highway's (low E at the bottom, chord names, background) live in Controls › View and on their keys.

use eframe::egui;
use egui::{Align2, CursorIcon, Painter, Rect, Response, Sense, Ui, pos2, vec2};
use qrs_ui::icons::{self, Icon};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::{px, snap};
use qrs_ui::widgets::{self, PillSize, StepPart, interact};

use super::PlayerView;
use super::highway::{CAMERAS, size_label};

/// One stepper of the card: its name, what it does (the tip), its amount, the − and + keys' (tip, key, act) and
/// what a click on the amount sends, with its tip.
pub(super) struct Row {
    pub label: &'static str,
    pub value: String,
    pub less: (&'static str, &'static str, &'static str),
    pub more: (&'static str, &'static str, &'static str),
    pub reset: &'static str,
    pub reset_tip: &'static str,
}

/// The card's layout (points): its width, padding, the heading's band, a row's height, the stepper's width (its
/// height a Compact pill's), the foot's band.
const CARD_W: f32 = 300.0;
const PAD: f32 = 14.0;
const HEAD: f32 = 36.0;
const ROW: f32 = 38.0;
const PILL_W: f32 = 132.0;
const FOOT: f32 = 24.0;

/// The key's label on the tab's toolbar and on the highway's.
pub(super) const TAB_KEY: &str = "Tab size";
pub(super) const HW_KEY: &str = "Highway size";

/// The key's width for `label` (None: its icon and chevron alone).
pub(super) fn key_w(ctx: &egui::Context, label: Option<&str>) -> f32 {
    let words = label.map_or(0.0, |l| {
        text::width(ctx, l, Style::new(12.0, 700, t().caption)) + px(7.0)
    });
    snap(px(10.0) + px(14.0) + words + px(6.0) + px(10.0) + px(9.0))
}

/// The key in `r` (on the toolbar's ui `tu` and painter `p`): a sunken pill with the sliders icon, its label and a
/// chevron, in secondary ink (lit while the card is open). Returns its response.
pub(super) fn size_key(tu: &Ui, p: &Painter, r: Rect, id: &str, label: Option<&str>, open: bool) -> Response {
    let th = t();
    let resp = interact(tu, r, ("size-key", id), Sense::click());
    let hot = resp.hovered();
    let down = resp.is_pointer_button_down_on();
    paint::inset(p, r, None, if down || open { 4.0 } else { 3.0 }, Fill::Base);
    if open {
        paint::ring(p, r, None, 1.5, th.accent, true);
    }
    let ink = if open {
        th.accent_ink
    } else if hot {
        th.text
    } else {
        th.caption
    };
    let cy = r.center().y;
    let mut x = r.min.x + px(10.0);
    icons::icon(p, Icon::Sliders, pos2(x + px(7.0), cy), 13.0, ink);
    x += px(14.0) + px(7.0);
    if let Some(l) = label {
        text::draw(
            p,
            l,
            pos2(x, cy),
            Align2::LEFT_CENTER,
            Style::new(12.0, 700, ink),
            None,
        );
    }
    icons::icon(
        p,
        if open { Icon::Up } else { Icon::Down },
        pos2(r.max.x - px(9.0) - px(5.0), cy),
        10.0,
        ink,
    );
    if hot {
        tu.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// The card for `n` rows under `key`, its right edge at the key's, kept inside `bounds`.
pub(super) fn card_rect(key: Rect, n: usize, bounds: Rect) -> Rect {
    let size = vec2(px(CARD_W), px(HEAD) + n as f32 * px(ROW) + px(FOOT));
    let x = (key.max.x - size.x).clamp(bounds.min.x, (bounds.max.x - size.x).max(bounds.min.x));
    let y = (key.max.y + px(8.0)).min((bounds.max.y - size.y).max(bounds.min.y));
    Rect::from_min_size(pos2(snap(x), snap(y)), size)
}

/// Whether a row's amount is its default: the amount its reset puts back ("click: 100% (RS's)" puts back 100%).
fn at_default(row: &Row) -> bool {
    row.reset_tip
        .trim_start_matches("click: ")
        .split(' ')
        .next()
        .is_some_and(|d| d == row.value)
}

impl PlayerView {
    /// The card's heading and rows: the highway's while it shows, else the tab's.
    pub(super) fn size_rows(&self) -> (&'static str, Vec<Row>) {
        let pct = |v: f32| format!("{}%", (v * 100.0).round() as i64);
        if self.hw_on {
            let h = &self.highway;
            return (
                "HIGHWAY SIZE",
                vec![
                    Row {
                        label: "Note speed",
                        value: format!("{}%", h.speed_pct()),
                        less: ("Slower notes", "", "hw_slower"),
                        more: ("Faster notes", "", "hw_faster"),
                        reset: "hw_speed_reset",
                        reset_tip: "click: 100%",
                    },
                    Row {
                        label: "Note size",
                        value: size_label(h.size),
                        less: ("Smaller notes (camera further)", "↓", "hw_smaller"),
                        more: ("Bigger notes (camera closer)", "↑", "hw_bigger"),
                        reset: "hw_size_reset",
                        reset_tip: "click: 100% (RS's)",
                    },
                    Row {
                        label: "Camera",
                        value: CAMERAS[h.camera.min(CAMERAS.len() - 1)].to_string(),
                        less: ("Steadier camera", "", "hw_steadier"),
                        more: ("Livelier camera", "", "hw_livelier"),
                        reset: "hw_camera_reset",
                        reset_tip: "click: RS",
                    },
                ],
            );
        }
        (
            "TAB SIZE",
            vec![
                Row {
                    label: "Zoom",
                    value: pct(self.tab.zoom),
                    less: ("Zoom out", "↓", "zoom_out"),
                    more: ("Zoom in", "↑", "zoom_in"),
                    reset: "zoom_reset",
                    reset_tip: "click: 100%",
                },
                Row {
                    label: "Bar width",
                    value: pct(self.tab.width_k),
                    less: ("Narrower bars", "Alt ←", "tab_narrower"),
                    more: ("Wider bars", "Alt →", "tab_wider"),
                    reset: "tab_width_reset",
                    reset_tip: "click: 100%",
                },
                Row {
                    label: "String spacing",
                    value: pct(self.tab.height_k),
                    less: ("Strings closer", "Alt ↓", "tab_shorter"),
                    more: ("Strings apart", "Alt ↑", "tab_taller"),
                    reset: "tab_height_reset",
                    reset_tip: "click: 100%",
                },
            ],
        )
    }

    /// The card, while it's open and its key was drawn this frame, over everything (drawn late, as the review key's
    /// menu). A press outside it and its key closes it.
    pub(super) fn draw_size_pop(&mut self, ui: &Ui, bounds: Rect) {
        let _steady = qrs_ui::text::steady();
        let key = self.size_key;
        if key == Rect::NOTHING {
            self.size_pop = false;
        }
        self.size_pop_rect = Rect::NOTHING;
        if !self.size_pop {
            return;
        }
        let ctx = ui.ctx().clone();
        let th = t();
        let (title, rows) = self.size_rows();
        let card = card_rect(key, rows.len(), bounds);
        // (the full screens' floating cards under it step aside while it's open: `paint_dock`, P57.28)
        self.size_pop_rect = card;
        let pressed_out = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .press_origin()
                    .is_some_and(|at| !card.contains(at) && !key.contains(at))
        });
        if pressed_out {
            self.size_pop = false;
            return;
        }
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("size-pop"));
        let p = ctx.layer_painter(layer);
        // (a catch over the card, so what's under it doesn't take the hover or the clicks)
        let _ = interact(ui, card, "size-pop-card", Sense::click());
        paint::floating_opaque(&p, card, Some(14.0));
        let lx = card.min.x + px(PAD);
        let rx = card.max.x - px(PAD);
        text::caps(
            &p,
            title,
            pos2(lx, card.min.y + px(HEAD) / 2.0 + px(2.0)),
            11.0,
            th.caption,
            Align2::LEFT_CENTER,
            None,
        );
        let mut tip: Option<String> = None;
        for (i, row) in rows.iter().enumerate() {
            let cy = snap(card.min.y + px(HEAD) + (i as f32 + 0.5) * px(ROW));
            text::draw(
                &p,
                row.label,
                pos2(lx, cy),
                Align2::LEFT_CENTER,
                Style::new(13.0, 700, th.text_2),
                Some(rx - lx - px(PILL_W) - px(8.0)),
            );
            // (P57.13b: qrs_ui's stepper, the Controls' and the header's twin; lit off its default)
            let h = px(PillSize::Compact.h());
            let value_w = px(PILL_W) - widgets::stepper_width(PillSize::Compact, 0.0);
            let pill = Rect::from_min_size(
                pos2(snap(rx - px(PILL_W)), snap(cy - h / 2.0)),
                vec2(px(PILL_W), h),
            );
            let o = widgets::Stepper {
                value: &row.value,
                value_w,
                down: "\u{2212}",
                up: "+",
                lit: !at_default(row),
                can_down: true,
                can_up: true,
                size: PillSize::Compact,
            };
            let resp = widgets::stepper_on(ui, &p, pill, ("size-pop", row.label), &o);
            match resp.hovered {
                Some(StepPart::Down | StepPart::Up) => {
                    let (what, keys, _) = if resp.hovered == Some(StepPart::Down) {
                        row.less
                    } else {
                        row.more
                    };
                    tip = Some(if keys.is_empty() {
                        what.to_string()
                    } else {
                        format!("{what}  ({keys})")
                    });
                }
                Some(StepPart::Value) => tip = Some(format!("{}: {}", row.label, row.reset_tip)),
                None => {}
            }
            if resp.down {
                self.acts.push(row.less.2.into());
            }
            if resp.up {
                self.acts.push(row.more.2.into());
            }
            if resp.reset {
                self.acts.push(row.reset.into());
            }
        }
        // the foot: what's under the pointer, or how to put an amount back
        let foot = tip.unwrap_or_else(|| "Click a value to reset it".into());
        text::draw(
            &p,
            &foot,
            pos2(lx, card.max.y - px(FOOT) / 2.0 - px(4.0)),
            Align2::LEFT_CENTER,
            Style::new(11.0, 600, th.caption),
            Some(rx - lx),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_hangs_under_its_key_inside_the_window() {
        let bounds = Rect::from_min_size(pos2(0.0, 0.0), vec2(1366.0, 768.0));
        let key = Rect::from_min_size(pos2(700.0, 120.0), vec2(110.0, 26.0));
        let c = card_rect(key, 3, bounds);
        assert!(c.min.y > key.max.y, "{c:?}");
        assert!((c.max.x - key.max.x).abs() < 1.0, "right edges meet: {c:?}");
        assert!(bounds.contains_rect(c));
        // a key near the left edge: the card stays in the window
        let left = Rect::from_min_size(pos2(20.0, 120.0), vec2(110.0, 26.0));
        assert!(bounds.contains_rect(card_rect(left, 3, bounds)));
        // near the bottom: lifted to fit
        let low = Rect::from_min_size(pos2(700.0, 700.0), vec2(110.0, 26.0));
        assert!(card_rect(low, 3, bounds).max.y <= bounds.max.y + 0.5);
    }

    #[test]
    fn a_rows_stepper_is_lit_only_off_its_default() {
        let row = |value: &str, reset_tip: &'static str| Row {
            label: "x",
            value: value.into(),
            less: ("", "", ""),
            more: ("", "", ""),
            reset: "",
            reset_tip,
        };
        assert!(at_default(&row("100%", "click: 100%")));
        assert!(at_default(&row("100%", "click: 100% (RS's)")));
        assert!(at_default(&row("RS", "click: RS")));
        assert!(!at_default(&row("10%", "click: 100%")));
        assert!(!at_default(&row("Steady", "click: RS")));
        assert!(!at_default(&row("125%", "click: 100% (RS's)")));
    }

    #[test]
    fn the_key_is_narrower_without_its_words() {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let mut ws = (0.0, 0.0);
        let mut o = ctx.run_ui(egui::RawInput::default(), |_| {
            ws = (key_w(&ctx, Some(TAB_KEY)), key_w(&ctx, None));
        });
        o.textures_delta.clear();
        assert!(ws.0 > ws.1 + 30.0, "{ws:?}");
    }
}
