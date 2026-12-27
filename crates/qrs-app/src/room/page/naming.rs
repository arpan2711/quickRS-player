//! The one question Save asks (P63.5): what a rig that has no name of its own is called. Where it goes and what it would
//! take the place of are said under the name as it's typed. A take is named in the same panel.

use std::path::PathBuf;

use eframe::egui::{Align2, Color32, CursorIcon, Rect, Sense, WidgetType, pos2, vec2};
use qrs_ui::text;

use super::look::{self, Type, px};
use super::parts::{self, Key, Mark, St};
use super::{Ask, Cx, Page, keys};
use crate::soundlinks::same_name;
use crate::textfield::Field;

/// The longest name a rig can have.
pub(super) const MAX: usize = 40;

/// The question, while it's asked.
#[derive(Clone, Debug)]
pub struct Naming {
    pub text: String,
    pub field: Field,
    /// What the player's rigs are called.
    names: Vec<String>,
    /// It's this rig of yours that gets another name.
    pub was: Option<String>,
    /// It's this take that's named, not the rig.
    pub take: Option<PathBuf>,
}

impl Naming {
    pub fn new(text: String, names: Vec<String>) -> Naming {
        let mut field = Field::default();
        field.select_all(&text);
        Naming {
            text,
            field,
            names,
            was: None,
            take: None,
        }
    }

    /// A rig of the player's has this name.
    pub fn taken(&self) -> bool {
        self.names.iter().any(|n| same_name(n, self.text.trim()))
    }
}

pub(super) fn draw(page: &mut Page, cx: &mut Cx, area: Rect) -> Option<Ask> {
    let n = page.naming.clone()?;
    let ctx = cx.ctx().clone();
    let k = look::text_room().max(1.0);
    page.control(
        cx.ui,
        area,
        "name-under",
        "Giving a name",
        Sense::click(),
        (WidgetType::Label, None),
    );
    if cx.ui.rect_contains_pointer(area) {
        ctx.set_cursor_icon(CursorIcon::Default);
    }
    cx.p.rect_filled(area, 0.0, Color32::from_black_alpha(150));
    let (m, gap) = (px(22.0), px(12.0));
    let h = parts::key_h();
    let size = vec2(
        px(430.0),
        2.0 * m + (px(26.0) + px(40.0) + px(24.0)) * k + 2.0 * gap + h,
    );
    let r = Rect::from_center_size(pos2(area.center().x, area.min.y + 0.4 * area.height()), size);
    keys::lifted(cx, r);
    let i = r.shrink(m);
    let (take, again) = (n.take.is_some(), n.was.is_some());
    text::draw(
        &cx.p,
        match (take, again) {
            (true, _) => "Name the take",
            (_, true) => "Rename the rig",
            _ => "Name your rig",
        },
        i.min,
        Align2::LEFT_TOP,
        Type::Head.style(look::TEXT),
        None,
    );
    // the name
    let f = Rect::from_min_size(
        pos2(i.min.x, i.min.y + px(26.0) * k + gap),
        vec2(i.width(), px(40.0) * k),
    );
    let resp = page.control(
        cx.ui,
        f,
        "name-text",
        if take { "The take's name" } else { "The rig's name" },
        Sense::click(),
        (WidgetType::TextEdit, None),
    );
    if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::Text);
    }
    let st = St {
        focus: true,
        ..St::default()
    };
    let at = parts::field(&cx.p, f, None, None, st);
    let style = Type::Name.style(look::TEXT);
    let y = at.center().y;
    n.field
        .paint(&cx.p, &n.text, style, at.min.x, y, 18.0 * k, at.width());
    text::draw(
        &cx.p,
        &n.text,
        pos2(at.min.x, y),
        Align2::LEFT_CENTER,
        style,
        Some(at.width()),
    );
    // what saving does
    let taken = n.taken();
    let says = if take {
        "Its file is called that too. With no name it goes by its rig"
    } else if n.text.trim().is_empty() {
        "It needs a name"
    } else if taken && again {
        "You have another rig called that"
    } else if again {
        "The songs that play it go on playing it"
    } else if taken {
        "You have a rig called that. This one would take its place"
    } else {
        "It goes in Mine, to play any time"
    };
    let ink = if taken { look::TEXT } else { look::CAPTION };
    let y = f.max.y + px(8.0);
    text::draw(
        &cx.p,
        says,
        pos2(i.min.x, y),
        Align2::LEFT_TOP,
        Type::Small.style(ink),
        Some(i.width()),
    );
    // the keys
    let words = match (taken, again) {
        (_, true) => "Rename",
        (true, _) => "Replace it",
        _ => "Save",
    };
    let w = parts::key_w(&ctx, "Replace it", Mark::None);
    let kr = Rect::from_min_size(pos2(i.max.x - w, i.max.y - h), vec2(w, h));
    let mut ask = None;
    if page
        .key(
            cx,
            kr,
            "name-save",
            words,
            Mark::None,
            Key::Amber,
            None,
            if take {
                "Name the take so"
            } else {
                "Save the rig by this name"
            },
        )
        .clicked()
    {
        ask = Some(Ask::Name);
    }
    let w = parts::key_w(&ctx, "Cancel", Mark::None);
    let kr = Rect::from_min_size(pos2(kr.min.x - px(8.0) - w, kr.min.y), vec2(w, h));
    if page
        .key(
            cx,
            kr,
            "name-not",
            "Cancel",
            Mark::None,
            Key::Main,
            None,
            "Leave it as it was",
        )
        .clicked()
    {
        ask = Some(Ask::NoName);
    }
    ask
}
