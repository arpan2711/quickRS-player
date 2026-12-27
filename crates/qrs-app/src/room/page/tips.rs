//! What's said of the thing under the pointer, on a plate in the room's own look (P63.5): the app's `Tip`, whose plate is
//! in the theme's colours everywhere else.

use eframe::egui::{Align, Align2, Color32, Painter, Pos2, Rect, epaint::Shadow, pos2, vec2};
use qrs_ui::text::{self, Style};
use qrs_ui::tip::Tip;

use super::look::{self, Type, px};
use super::parts;

/// Lines no longer than this are easy to read.
const MOST: f32 = 330.0;

/// `tip` with the plate's `anchor` at `at`, moved to be whole in `area`.
pub(super) fn draw(p: &Painter, tip: &Tip, at: Pos2, anchor: Align2, area: Rect) {
    let ctx = p.ctx();
    let k = look::text_room().max(1.0);
    let (a, b) = (
        Type::Key.style(look::TEXT),
        Type::Small.style(look::CAPTION_FLOOR),
    );
    let keys = Type::Number.style(look::TEXT_2);
    let keys_w = match tip.keys.is_empty() {
        true => 0.0,
        false => text::width(ctx, &tip.keys, keys) + px(18.0),
    };
    let mut lines: Vec<(String, Style, f32)> = Vec::new();
    for (words, st, step, w) in [
        (&tip.what, a, 19.0, px(MOST) - keys_w),
        (&tip.note, b, 17.0, px(MOST)),
        (&tip.how, b, 17.0, px(MOST)),
    ] {
        lines.extend(
            text::wrap(ctx, words, st, w)
                .into_iter()
                .map(|l| (l, st, px(step) * k)),
        );
    }
    let wide = lines.iter().enumerate().map(|(i, (l, st, _))| {
        let beside = if i == 0 { keys_w } else { 0.0 };
        text::width(ctx, l, *st) + beside
    });
    let (m, top) = (px(13.0), px(8.0));
    let w = wide.fold(0.0, f32::max) + 2.0 * m;
    let h = lines.iter().map(|l| l.2).sum::<f32>() + 2.0 * top;
    let along = |to: Align, at: f32, size: f32| match to {
        Align::Min => at,
        Align::Center => at - 0.5 * size,
        Align::Max => at - size,
    };
    let room = area.shrink(px(8.0));
    let x = along(anchor.x(), at.x, w).min(room.max.x - w).max(room.min.x);
    let y = along(anchor.y(), at.y, h).min(room.max.y - h).max(room.min.y);
    let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
    let shadow = Shadow {
        offset: [0, px(5.0) as i8],
        blur: px(18.0) as u8,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    p.add(shadow.as_shape(r, px(look::RADIUS).round() as u8));
    crate::layoutcheck::popover(ctx, r, "tip");
    crate::layoutcheck::floating(ctx, p.layer_id(), r, "tip", false);
    parts::panel(p, r);
    let mut y = r.min.y + top;
    for (i, (l, st, step)) in lines.iter().enumerate() {
        let mid = y + 0.5 * step;
        text::draw(p, l, pos2(r.min.x + m, mid), Align2::LEFT_CENTER, *st, None);
        if i == 0 && keys_w > 0.0 {
            text::draw(
                p,
                &tip.keys,
                pos2(r.max.x - m, mid),
                Align2::RIGHT_CENTER,
                keys,
                None,
            );
        }
        y += step;
    }
}
