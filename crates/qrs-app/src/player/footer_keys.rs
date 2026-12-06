//! Two small keys in the player's footer (new in quickRS, P37.8, owner request; D115, D116): a restart key at the
//! top right of the » stone (what Home does), and a Review key at the end of the lamps' row, beside "rec" (what E
//! does; its hover lists the part's last three runs to jump into). Neither is another white stone or garnet: the
//! restart key is a dark socket with the arrow engraved in it, lit amber on hover; the review key an amber glass lens
//! (smoky and unlit until there's a review), a tick engraved in it.
//!
//! P54.6 (D220): the row over the transport holds only rec and review all the time; a practice mode (note by note,
//! loop, ear, take, synth guitar) shows there as a chip while it's on, its × turning it off. Count-in left the row
//! (Controls › Practise, Shift C).
//!
//! P54.26 (D450-D452): note by note is a key on the row too (people turn it on and off while playing), and the row's
//! three keys are one family: the review key's amber glass lens in its socket, each with its own glyph cut in it (a
//! note, a dot, the tick). Off: warm glass, ready; hover: brighter; pressed: lit from within, a hair lower; on: lit
//! right through with a ring of its light round the socket. The review lens alone can be smoky (nothing to review).

use eframe::egui;
use egui::{Align2, Color32, CursorIcon, Painter, Pos2, Rect, Response, Sense, Ui, pos2, vec2};
use qrs_ui::icons::{self, Icon};
use qrs_ui::keys::{CapOn, keycap};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::interact;

use super::hud::Lit;

/// The footer's height (points).
pub(super) const FOOT_H: f32 = 76.0;
/// How far the footer sits into the page's 28 pt bottom margin (P54.34, D520): the keys' row over the transport
/// needs a clear gap under the tab, and taking it from the margin leaves the tab its height. The console column
/// grows with it, so their bottoms still line up.
pub(super) const FOOT_DROP: f32 = 8.0;
/// The halos of the row's lights (P54.34, D521): a lit lens (on), a lens lit by the pointer or ready, a chip. Small
/// enough that the light fades out in the gap under the tab.
pub(super) const LENS_HALO_ON: f32 = 6.0;
pub(super) const LENS_HALO: f32 = 5.0;
pub(super) const CHIP_HALO: f32 = 5.0;

/// The page's bottom margin under the footer and the console (points).
pub(super) const BOTTOM_MARGIN: f32 = 28.0 - FOOT_DROP;

/// The gap from the tab's or the highway's well down to the footer (points). Since P54.37 (D549) the keys' row
/// lives in the footer's label line, so nothing sits in the gap: 12 under either.
pub(super) const WELL_GAP: f32 = 12.0;

/// The keys' row in the footer's label line (P54.37, D549): between the section / bar label's end (`left`) and the
/// time's start (`right`), centred in that gap, `ROW_GAP` clear of each. Its range (lo, hi, centre).
pub(super) fn label_line_span(left: f32, right: f32) -> (f32, f32, f32) {
    let (lo, hi) = (left + px(LINE_CLEAR), right - px(LINE_CLEAR));
    (lo, hi.max(lo), (lo + hi.max(lo)) / 2.0)
}

/// The room kept between the keys' row and the label line's words either side (points).
pub(super) const LINE_CLEAR: f32 = 16.0;

/// What a mode's chip says (P54.39a, D561): its whole words ("loop · bars 28-38 · pass 2 · 91%"), short ones
/// ("loop 28-38") or its tag alone ("loop"). Never the × alone: a chip with no words left the player guessing
/// which mode was on (round 3, H2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Form {
    Full,
    Short,
    Tag,
}

/// A chip's widths in each form (pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ChipW {
    pub full: f32,
    pub short: f32,
    pub tag: f32,
}

impl ChipW {
    pub fn of(self, f: Form) -> f32 {
        match f {
            Form::Full => self.full,
            Form::Short => self.short,
            Form::Tag => self.tag,
        }
    }

    /// The form a slot `w` wide holds.
    pub fn form_for(self, w: f32) -> Form {
        if w >= self.full - 0.5 {
            Form::Full
        } else if w >= self.short - 0.5 {
            Form::Short
        } else {
            Form::Tag
        }
    }
}

/// How much of the row shows (P54.39a, D561), tried in order until the row fits its span: the order things go
/// when it's narrow is the chips' whole words (to their short form), the badge's keys, the gaps, then the keys'
/// names (their tips name them), then the chips' short words (to their tag). "bar 13 of 62" goes before the
/// keys' names do (draw_footer, with `KEEP_BAR`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fit {
    pub chips: Form,
    pub named: bool,
    pub badge_whole: bool,
    pub gap: f32,
}

pub(super) const FITS: [Fit; 6] = [
    Fit {
        chips: Form::Full,
        named: true,
        badge_whole: true,
        gap: ROW_GAP,
    },
    Fit {
        chips: Form::Short,
        named: true,
        badge_whole: true,
        gap: ROW_GAP,
    },
    Fit {
        chips: Form::Short,
        named: true,
        badge_whole: false,
        gap: ROW_GAP,
    },
    Fit {
        chips: Form::Short,
        named: true,
        badge_whole: false,
        gap: ROW_GAP - 6.0,
    },
    Fit {
        chips: Form::Short,
        named: false,
        badge_whole: false,
        gap: ROW_GAP - 4.0,
    },
    Fit {
        chips: Form::Tag,
        named: false,
        badge_whole: false,
        gap: ROW_GAP - 6.0,
    },
];

/// The fit "bar 13 of 62" is kept for: while the row still fits beside it with the keys' names, it stays.
pub(super) const KEEP_BAR: usize = 3;

/// The row's width at fit `f` (pixels).
pub(super) fn row_w(ctx: &egui::Context, items: &[Item], f: Fit) -> f32 {
    items.iter().map(|i| i.width_at(ctx, f)).sum::<f32>() + px(f.gap) * items.len().saturating_sub(1) as f32
}

/// The restart key's socket across (points).
pub(super) const RESTART_D: f32 = 22.0;
/// The review lens across, and its socket's rim.
const LENS_D: f32 = 16.0;
const LENS_RIM: f32 = 2.0;
/// Runs the review key's menu lists.
pub(super) const RECENT: usize = 3;
/// The lamps' row (P37.11): the gap between its items, a name's gap to its lamp or key, half an item's hit height.
pub(super) const ROW_GAP: f32 = 18.0;
const NAME_GAP: f32 = 7.0;
pub(super) const ROW_HALF: f32 = 9.0;
/// A mode's chip (P54.6, D220), drawn as the header's chips (`hud::chip`) with a × at its end: its height, the
/// padding before its name, the gap to the ×, the ×'s size and the padding after it.
pub(super) const CHIP_H: f32 = 2.0 * ROW_HALF;
pub(super) const CHIP_PAD: f32 = 9.0;
pub(super) const CHIP_GAP: f32 = 7.0;
pub(super) const CHIP_X: f32 = 9.0;
pub(super) const CHIP_END: f32 = 8.0;
/// The note-by-note key's name at rest, and its words while the song waits (as its chip said, P54.6).
pub(super) const NBN_NAME: &str = "note by note";
pub(super) const NBN_WAITS: &str = "your note  \u{b7}  Enter skips";
pub(super) const NBN_WRONG: &str = "not that one";
/// A key's name on the row, as wide as it gets (lit, bold); measured with this.
pub(super) fn key_name_style(color: Color32) -> Style {
    Style::new(12.0, 800, color)
}

/// A practice mode that shows as a chip on the row while it's on (P54.6, D220: the eight lamps that were always
/// there became chips that appear only while their mode is on; count-in left the row, Controls › Practise has it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Loop,
    Ear,
    Take,
    Synth,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Loop, Mode::Ear, Mode::Take, Mode::Synth];

    /// Its plain name (the chip's at rest; the loop's adds its bars).
    pub fn name(self) -> &'static str {
        match self {
            Mode::Loop => "loop",
            Mode::Ear => "ear mode",
            Mode::Take => "take",
            Mode::Synth => "synth guitar",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Mode::Loop => "loop",
            Mode::Ear => "ear",
            Mode::Take => "take",
            Mode::Synth => "synth",
        }
    }
}

/// A chip's width for a name `name_w` across (pixels): its words, then its ×.
pub(super) fn chip_width(name_w: f32) -> f32 {
    px(CHIP_PAD) + name_w + px(CHIP_GAP) + px(CHIP_X) + px(CHIP_END)
}

/// An item of the lamps' row, left to right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Item {
    /// A mode that's on, and its chip's widths in each form.
    Chip(Mode, ChipW),
    /// The note-by-note key (P54.26), and its name's width (its widest words while it's on, so it doesn't jump while
    /// it waits).
    Nbn(f32),
    Rec,
    Review,
    /// The recording's badge while R records (its width whole, and short: lamp, word and time, without the keys).
    Badge(f32, f32),
}

impl Item {
    /// Its name (drawn left of its key).
    pub fn name(self) -> &'static str {
        match self {
            Item::Chip(m, _) => m.name(),
            Item::Nbn(_) => NBN_NAME,
            Item::Rec => "rec",
            Item::Review => "review",
            Item::Badge(..) => "",
        }
    }

    /// What a click on it sends (a chip's act depends on its mode's state: `hud::chip_of`).
    pub fn act(self) -> Option<&'static str> {
        match self {
            Item::Nbn(_) => Some("nbn"),
            Item::Rec => Some(super::hud::REC_ACT),
            Item::Review => Some("review"),
            Item::Chip(..) | Item::Badge(..) => None,
        }
    }

    /// Its key's width (points): the three keys are the same lens in its socket (P54.26).
    fn key_w(self) -> f32 {
        LENS_D + 2.0 * LENS_RIM
    }

    /// Its width on the row at fit `f` (pixels).
    pub fn width_at(self, ctx: &egui::Context, f: Fit) -> f32 {
        match self {
            Item::Badge(w, short) => {
                if f.badge_whole {
                    w
                } else {
                    short
                }
            }
            Item::Chip(_, w) => w.of(f.chips),
            _ => self.width(ctx, !f.named),
        }
    }

    /// A key's width on the row (pixels): its name (as wide as it gets, lit) and its key; compact, the key alone.
    /// (A chip: its whole words, or its tag when compact; the badge whole or short.)
    pub fn width(self, ctx: &egui::Context, compact: bool) -> f32 {
        match self {
            Item::Badge(w, short) => return if compact { short } else { w },
            Item::Chip(_, w) => return if compact { w.tag } else { w.full },
            _ => {}
        }
        let key = px(self.key_w());
        if compact {
            return key;
        }
        let name = match self {
            Item::Nbn(w) => w,
            _ => text::width(ctx, self.name(), key_name_style(t().caption)),
        };
        name + px(NAME_GAP) + key
    }
}

/// A mode's chip in `r` (P54.6, D220): a pill tinted in its colour `col` (as the header's chips), its name (in
/// whichever form fits, D561) and a ×. A click anywhere on it turns the mode off. Returns its response.
pub(super) fn mode_chip(ui: &Ui, r: Rect, id: &str, name: &str, name_col: Color32, col: Color32) -> Response {
    let resp = interact(ui, r, ("mode-chip", id), Sense::click());
    crate::layoutcheck::expect_label(ui.ctx(), r, id);
    let hot = resp.hovered();
    let p = ui.painter();
    let th = t();
    let h = r.height();
    // (Daylight: no glow, a paler tint and dark ink: amber on its own tint was 3.3:1, P54.13, D426)
    let dark = qrs_ui::theme::is_dark();
    if dark {
        paint::glow(
            p,
            r,
            col,
            CHIP_HALO,
            Some(if hot { 0.45 } else { 0.3 }),
            Some(h / 2.0),
        );
    }
    p.rect_filled(
        r,
        h / 2.0,
        col.gamma_multiply(match (dark, hot) {
            (true, true) => 0.24,
            (true, false) => 0.16,
            (false, true) => 0.16,
            (false, false) => 0.1,
        }),
    );
    paint::ring(p, r, Some(h / 2.0), 1.0, col.gamma_multiply(0.65), false);
    let name_col = if dark { name_col } else { th.text };
    // (a pixel of slack: the slot is the name's width to the bit, and rounding cut its last letters)
    let room = r.width() - px(CHIP_PAD) - px(CHIP_GAP) - px(CHIP_X) - px(CHIP_END) + px(1.5);
    text::draw(
        p,
        name,
        pos2(r.min.x + px(CHIP_PAD), r.center().y),
        Align2::LEFT_CENTER,
        Style::chip(name_col),
        Some(room.max(0.0)),
    );
    let xc = pos2(r.max.x - px(CHIP_END) - px(CHIP_X) / 2.0, r.center().y);
    icons::icon(p, Icon::X, xc, CHIP_X, if hot { th.text } else { col });
    if hot {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// Lay out items `widths` wide `gap` apart, centred on `centre`, kept within [lo, hi]: each one's left. None when
/// they don't fit.
pub(super) fn row_xs(widths: &[f32], gap: f32, centre: f32, lo: f32, hi: f32) -> Option<Vec<f32>> {
    let total: f32 = widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32;
    if total > hi - lo {
        return None;
    }
    let mut x = (centre - total / 2.0).clamp(lo, hi - total);
    Some(
        widths
            .iter()
            .map(|w| {
                let at = x;
                x += w + gap;
                at
            })
            .collect(),
    )
}

/// The lamps' row: each item's slot (left, width), centred on `centre` within [lo, hi], at the first of `FITS`
/// that fits, and that fit. Too narrow even so, the last fit from `lo`.
pub(super) fn row_layout(
    ctx: &egui::Context,
    items: &[Item],
    centre: f32,
    lo: f32,
    hi: f32,
) -> (Vec<(f32, f32)>, Fit) {
    for f in FITS {
        let widths: Vec<f32> = items.iter().map(|i| i.width_at(ctx, f)).collect();
        if let Some(xs) = row_xs(&widths, px(f.gap), centre, lo, hi) {
            return (xs.into_iter().zip(widths).collect(), f);
        }
    }
    let f = FITS[FITS.len() - 1];
    let mut x = lo;
    let slots = items
        .iter()
        .map(|i| {
            let (at, w) = (x, i.width_at(ctx, f));
            x += w + px(ROW_GAP - 8.0);
            (at, w)
        })
        .collect();
    (slots, f)
}

/// Where the restart key sits: just off the cradle's top right corner, on the » stone's shoulder, below the lamps'
/// row and left of the seek bar's line (the owner's mark).
pub(super) fn restart_rect(cradle: Rect) -> Rect {
    let d = px(RESTART_D);
    Rect::from_min_size(pos2(cradle.max.x - px(1.0), cradle.min.y + px(0.5)), vec2(d, d))
}

/// The review key's menu for the key's hit rect: the card above it, and its rows (up to `RECENT` of `n`).
pub(super) fn menu_rects(key: Rect, n: usize) -> (Rect, Vec<Rect>) {
    let rows = n.min(RECENT);
    let (head, row, pad, w) = (px(30.0), px(30.0), px(6.0), px(250.0));
    let h = head + rows as f32 * row + pad;
    let card = Rect::from_min_size(pos2(key.min.x - px(8.0), key.min.y - px(8.0) - h), vec2(w, h));
    let list = (0..rows)
        .map(|k| {
            Rect::from_min_size(
                pos2(card.min.x + pad, card.min.y + head + k as f32 * row),
                vec2(w - 2.0 * pad, row - px(2.0)),
            )
        })
        .collect();
    (card, list)
}

/// Whether the review key is lit: saved runs, a review already made, or notes judged now (E reviews those).
pub(super) fn review_key_live(runs: bool, review: bool, judged: bool) -> bool {
    runs || review || judged
}

/// The act a click on the review key's menu row `k` (or on the key, `None`) sends.
pub(super) fn review_act_for(row: Option<usize>) -> String {
    match row {
        Some(k) => format!("review:recent:{k}"),
        None => "review".into(),
    }
}

/// `review:recent:<k>` → k.
pub(super) fn parse_recent(name: &str) -> Option<usize> {
    name.strip_prefix("review:recent:")?.parse().ok()
}

/// The restart key at `rect`: a round socket sunk in the panel, the restart arrow engraved in it (a light lip under
/// dim ink); on hover the arrow lights amber and throws a little light; held, it sits a hair lower.
pub(super) fn restart_key(ui: &Ui, rect: Rect) -> Response {
    let resp = interact(ui, rect, "t-restart", Sense::click());
    let hot = resp.hovered();
    let down = hot && resp.is_pointer_button_down_on();
    let p = ui.painter();
    let th = t();
    let r = rect.width() / 2.0;
    paint::inset(p, rect, Some(r), if down { 2.5 } else { 1.5 }, Fill::Base);
    // obsidian: the socket's floor darker than the panel (every theme: one set of art, P54.17, D291)
    p.circle_filled(
        rect.center(),
        r - px(2.0),
        Color32::from_black_alpha(if th.dark { 70 } else { 150 }),
    );
    let c = rect.center() + vec2(0.0, if down { px(0.6) } else { 0.0 });
    if hot {
        paint::glow(
            p,
            Rect::from_center_size(c, vec2(px(10.0), px(10.0))),
            Lit::Amber.color(),
            8.0,
            Some(0.35),
            None,
        );
    }
    let (lip, ink) = if hot {
        (Color32::TRANSPARENT, Lit::Amber.color())
    } else {
        (Color32::from_black_alpha(160), Color32::from_rgb(152, 158, 168))
    };
    if lip.a() > 0 {
        // engraved: a shadow above the cut
        icons::icon(p, Icon::Restart, c + vec2(0.0, px(-0.8)), 13.0, lip);
    }
    icons::icon(p, Icon::Restart, c, 13.0, ink);
    if hot {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// What's cut into a row key's glass (P54.26): note by note's note, rec's dot (two bars while the recording is
/// paused), the review's tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Glyph {
    Note,
    Dot,
    Pause,
    Tick,
}

/// A row key's state, for its light.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct KeyState {
    /// Something to do (only the review key is ever not: nothing to review yet).
    pub ready: bool,
    /// Its mode is on (note by note, recording, or a paused recording).
    pub on: bool,
    pub hot: bool,
    pub down: bool,
}

/// How lit a row key's glass is (0 smoky .. 1 lit right through): off, warm and ready; hovered, brighter; pressed,
/// lit from within; on, full. The review key with nothing to review stays smoky, a little warmer under the pointer.
pub(super) fn key_light(k: KeyState) -> f32 {
    match k {
        KeyState {
            ready: false, hot, ..
        } => {
            if hot {
                0.12
            } else {
                0.0
            }
        }
        KeyState { on: true, .. } => 1.0,
        KeyState { down: true, .. } => 0.95,
        KeyState { hot: true, .. } => 0.8,
        _ => 0.45,
    }
}

/// The amber the row keys' glass throws.
const LENS_LIGHT: Color32 = Color32::from_rgb(255, 170, 60);

/// A row key's lens (`LENS_D` across, at `c`) in its socket (P37.8's review lens, every row key's since P54.26): amber
/// glass lit by `key_light`, `glyph` cut in it (`ink` for a glyph that is a light itself: the recording's red dot);
/// on, a ring of `ring` (its light) round the socket. Hovered it lifts a hair, pressed it sinks.
pub(super) fn lens_key(p: &Painter, c: Pos2, k: KeyState, glyph: Glyph, ink: Option<Color32>, ring: Color32) {
    let th = t();
    let d = px(LENS_D);
    let sock = Rect::from_center_size(c, vec2(d + 2.0 * px(LENS_RIM), d + 2.0 * px(LENS_RIM)));
    let lit = key_light(k);
    if lit > 0.3 {
        let col = if k.on { ring } else { LENS_LIGHT };
        let a = if k.on { 0.6 } else { 0.5 * lit };
        paint::glow(
            p,
            sock,
            col,
            if k.on { LENS_HALO_ON } else { LENS_HALO },
            Some(a),
            Some(sock.width() / 2.0),
        );
    }
    paint::inset(
        p,
        sock,
        Some(sock.width() / 2.0),
        if k.down { 2.5 } else { 1.5 },
        Fill::Base,
    );
    let c = c + vec2(
        0.0,
        if k.down {
            px(0.5)
        } else if k.hot {
            px(-0.4)
        } else {
            0.0
        },
    );
    let r = d / 2.0;
    // the glass: from its dark rim in to a core lit from behind, in a few rings
    let mix = |a: [f32; 3], b: [f32; 3], k: f32| {
        Color32::from_rgb(
            (a[0] + (b[0] - a[0]) * k) as u8,
            (a[1] + (b[1] - a[1]) * k) as u8,
            (a[2] + (b[2] - a[2]) * k) as u8,
        )
    };
    let (rim_off, core_off) = ([34.0, 27.0, 22.0], [70.0, 54.0, 38.0]);
    let (rim_on, core_on) = ([96.0, 52.0, 8.0], [255.0, 184.0, 70.0]);
    let steps = 6;
    for i in 0..steps {
        let kk = i as f32 / (steps - 1) as f32; // 0 rim → 1 core
        let rim = mix(rim_off, rim_on, lit);
        let core = mix(core_off, core_on, lit);
        let col = mix(
            [rim.r() as f32, rim.g() as f32, rim.b() as f32],
            [core.r() as f32, core.g() as f32, core.b() as f32],
            kk * kk,
        );
        p.circle_filled(c + vec2(0.0, r * 0.12 * kk), r * (1.0 - 0.72 * kk), col);
    }
    // the glyph, cut into the glass (or, the recording's dot, a light in it)
    let cut = if lit > 0.3 {
        Color32::from_rgba_unmultiplied(58, 30, 4, 230)
    } else {
        Color32::from_rgba_unmultiplied(150, 140, 128, 150)
    };
    let gc = c + vec2(0.0, px(0.3));
    match glyph {
        Glyph::Tick => {
            icons::icon(p, Icon::Check, gc, 10.0, ink.unwrap_or(cut));
        }
        Glyph::Note => {
            icons::icon(p, Icon::Note, gc, 10.0, ink.unwrap_or(cut));
        }
        Glyph::Pause => {
            icons::icon(p, Icon::Pause, gc, 9.0, ink.unwrap_or(cut));
        }
        Glyph::Dot => {
            let dr = r * 0.34;
            if let Some(col) = ink {
                // a light: a soft bloom, the dot, a bright point in it
                p.circle_filled(gc, dr + px(1.2), col.gamma_multiply(0.35));
                p.circle_filled(gc, dr, col);
                p.circle_filled(
                    gc + vec2(-dr * 0.3, -dr * 0.3),
                    dr * 0.35,
                    Color32::from_white_alpha(150),
                );
            } else {
                p.circle_filled(gc, dr, cut);
            }
        }
    }
    // a glint up on the left, and a thin dark edge so it reads as a dome
    p.circle_filled(
        c + vec2(-r * 0.36, -r * 0.4),
        (r * 0.2).max(0.8),
        Color32::from_white_alpha(if lit > 0.3 { 170 } else { 90 }),
    );
    p.circle_stroke(
        c,
        r,
        egui::Stroke::new(px(0.8).max(0.5), Color32::from_black_alpha(110)),
    );
    if k.on {
        // on: its light in a ring round the socket (the continuous key's sign of "running", D151)
        p.circle_stroke(
            sock.center(),
            sock.width() / 2.0 + px(1.0),
            egui::Stroke::new(px(1.3), ring),
        );
    } else if k.hot && !th.dark {
        p.circle_stroke(
            sock.center(),
            sock.width() / 2.0 + 1.5,
            egui::Stroke::new(1.0, th.accent.gamma_multiply(0.7)),
        );
    }
}

/// A key on the row (P54.26): its name, then its lens.
pub(super) struct RowKey<'a> {
    pub id: &'a str,
    pub name: &'a str,
    /// The name's colour at rest (its mode's colour while it's on).
    pub name_col: Color32,
    pub glyph: Glyph,
    pub ink: Option<Color32>,
    /// Its light while on.
    pub ring: Color32,
    pub ready: bool,
    pub on: bool,
}

/// A row key in its slot (`x`, `w` wide, at `y`): its name right-aligned before its lens (none when `compact`), the
/// whole slot its hit. Returns its response.
pub(super) fn row_key(ui: &Ui, x: f32, w: f32, y: f32, compact: bool, k: &RowKey) -> Response {
    let th = t();
    let p = ui.painter();
    let d = px(LENS_D + 2.0 * LENS_RIM);
    let key = Rect::from_center_size(pos2(x + w - d / 2.0, y), vec2(d, d));
    let hit = Rect::from_min_max(
        pos2(x - px(2.0), y - px(ROW_HALF)),
        pos2(x + w + px(2.0), y + px(ROW_HALF)),
    );
    let resp = interact(ui, hit, k.id, Sense::click());
    let hot = resp.hovered();
    let down = hot && resp.is_pointer_button_down_on();
    if !compact {
        let col = if k.on {
            k.name_col
        } else if hot && k.ready {
            th.text
        } else if k.ready {
            th.caption
        } else {
            th.caption.gamma_multiply(0.6)
        };
        let st = Style {
            weight: if k.on { 800 } else { 500 },
            ..key_name_style(col)
        };
        text::draw(
            p,
            k.name,
            pos2(key.min.x - px(NAME_GAP), y),
            Align2::RIGHT_CENTER,
            st,
            None,
        );
    }
    let state = KeyState {
        ready: k.ready,
        on: k.on,
        hot,
        down,
    };
    lens_key(p, key.center(), state, k.glyph, k.ink, k.ring);
    if hot {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

impl super::PlayerView {
    /// The runs saved for the part being played, read once per part (the review key's menu lists them).
    pub(super) fn ensure_runs(&mut self) {
        let key = self.history_key();
        if self.runs_for != key {
            self.runs = super::history::load(&self.reviews_path, &key);
            self.runs_for = key;
        }
    }

    /// The saved run `k` (newest first) as the review, its page up (the review key's menu).
    pub(super) fn open_recent(&mut self, k: usize) {
        if !self.review_may_open() {
            return;
        }
        if self.review.as_ref().is_some_and(|r| r.part_key != self.part_key) {
            self.review = None;
        }
        self.ensure_runs();
        if k >= self.runs.len() {
            self.show_review();
            return;
        }
        self.pick_run(k);
        if self.review_open() {
            self.review_opening();
            self.hold();
        }
    }

    /// The restart key over the cradle's top right; a click goes back to the start (as Home).
    pub(super) fn draw_restart_key(&mut self, ui: &Ui, cradle: Rect) {
        let rect = restart_rect(cradle);
        self.restart_rect = rect;
        let resp = restart_key(ui, rect);
        if resp.hovered() {
            let what = if self.range().is_some() {
                "Restart the loop  \u{b7}  again: the song"
            } else {
                "Restart the song"
            };
            self.tip = Some((
                what.into(),
                "Home".into(),
                pos2(rect.min.x, rect.min.y - px(4.0)),
                Align2::LEFT_BOTTOM,
            ));
        }
        if resp.clicked() {
            self.acts.push("start".into());
        }
    }

    /// The review key in its slot on the lamps' row (`x`, `w` wide, at `y`): "review" and its lens. Its menu is
    /// drawn later, over everything (`draw_review_menu`).
    pub(super) fn draw_review_key(&mut self, ui: &Ui, x: f32, w: f32, y: f32, compact: bool) {
        self.ensure_runs();
        // (no saved run: E reviews the notes judged so far, so those count too)
        let judged = self.scorer.groups.iter().any(|g| g.state.is_some());
        let has = review_key_live(!self.runs.is_empty(), self.review.is_some(), judged);
        let item = Item::Review;
        let key = RowKey {
            id: "review-key",
            name: item.name(),
            name_col: t().caption,
            glyph: Glyph::Tick,
            ink: None,
            ring: LENS_LIGHT,
            ready: has,
            on: false,
        };
        let resp = row_key(ui, x, w, y, compact, &key);
        let hit = resp.rect;
        self.review_rect = hit;
        if resp.hovered() {
            if !has {
                self.tip = Some((
                    "Play the song (or some of it) to get a review".into(),
                    "E".into(),
                    pos2(x, hit.min.y - px(4.0)),
                    Align2::LEFT_BOTTOM,
                ));
            } else if self.runs.is_empty() {
                self.tip = Some((
                    "Review this run: the spots to practise".into(),
                    "E".into(),
                    pos2(x, hit.min.y - px(4.0)),
                    Align2::LEFT_BOTTOM,
                ));
            }
        }
        if resp.clicked() {
            self.acts.push(review_act_for(None));
        }
    }

    /// The review key's menu, while the pointer is on the key or the menu: the part's last runs (newest first), a
    /// click opens that one's review.
    pub(super) fn draw_review_menu(&mut self, ui: &Ui) {
        let key = self.review_rect;
        if key == Rect::NOTHING || self.runs.is_empty() || self.review_open() {
            self.review_menu = false;
            return;
        }
        let (card, rows) = menu_rects(key, self.runs.len());
        let at = ui.ctx().input(|i| i.pointer.hover_pos());
        let bridge = Rect::from_min_max(
            pos2(key.min.x, card.max.y - px(2.0)),
            pos2(key.max.x, key.min.y + px(2.0)),
        );
        let on_key = at.is_some_and(|a| key.contains(a));
        let on_menu = at.is_some_and(|a| card.expand(px(6.0)).contains(a) || bridge.contains(a));
        self.review_menu = on_key || (self.review_menu && on_menu);
        if !self.review_menu {
            return;
        }
        let th = t();
        let p = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("review-key-menu"),
        ));
        // (a catch over the card, so what's under it doesn't take the hover)
        let _ = interact(ui, card, "review-menu-card", Sense::hover());
        paint::floating_opaque(&p, card, Some(14.0));
        let lx = card.min.x + px(14.0);
        let hy = card.min.y + px(16.0);
        text::caps(
            &p,
            "LAST RUNS",
            pos2(lx, hy),
            11.0,
            th.caption,
            Align2::LEFT_CENTER,
            None,
        );
        let cap = keycap(
            &p,
            "E",
            pos2(card.max.x - px(14.0), hy),
            Align2::RIGHT_CENTER,
            11.0,
            CapOn::Material,
        );
        text::draw(
            &p,
            "latest",
            pos2(cap.min.x - px(6.0), hy),
            Align2::RIGHT_CENTER,
            Style::new(11.0, 500, th.caption),
            None,
        );
        for (k, row) in rows.iter().enumerate() {
            let run = &self.runs[k];
            let resp = interact(ui, *row, ("review-recent", k), Sense::click());
            if resp.hovered() {
                paint::raised(&p, *row, Some(10.0), 2.0, Fill::Base, 0.0);
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            let when = format!(
                "{}{}",
                if k == 0 { "Latest  \u{b7}  " } else { "" },
                crate::home::fmt_when(Some(run.at), false)
            );
            let pc = format!("{}%", (run.acc * 100.0).round() as i64);
            let pr = text::draw(
                &p,
                &pc,
                pos2(row.max.x - px(10.0), row.center().y),
                Align2::RIGHT_CENTER,
                Style::new(13.0, 800, acc_color(run.acc)),
                None,
            );
            text::draw(
                &p,
                &when,
                pos2(row.min.x + px(10.0), row.center().y),
                Align2::LEFT_CENTER,
                Style::new(13.0, 700, th.text),
                Some(pr.min.x - px(10.0) - row.min.x - px(10.0)),
            );
            if resp.clicked() {
                self.review_menu = false;
                self.acts.push(review_act_for(Some(k)));
            }
        }
    }
}

/// A run's accuracy in the review's colours.
fn acc_color(a: f64) -> Color32 {
    let th = t();
    if a >= 0.9 {
        th.hit
    } else if a >= 0.6 {
        th.warn
    } else {
        th.miss
    }
}

/// The practice bar's continuous key (P38.1, owner request, D151): the one practice mode the bar offers, so it is
/// made of something the other keys aren't, the review lens's amber glass, as a small square plate in its socket.
/// Not on yet: warm glass that breathes, slowly, a little brighter and back (an invitation, not a blink); hovered:
/// brighter; on: lit right through, steady, with a light thrown round it. Daylight: paler glass, darker ink.
/// `t` is the clock (seconds) the breath follows. Returns the response.
pub(super) fn continuous_key(ui: &Ui, rect: Rect, id: impl egui::AsId, on: bool, t_now: f64) -> Response {
    let resp = interact(ui, rect, id, Sense::click());
    let hot = resp.hovered();
    let down = hot && resp.is_pointer_button_down_on();
    let p = ui.painter();
    let th = t();
    // (the breath: 0..1 over 2.8 s, eased; in steps, so the glow's cached textures stay few)
    let breath = (((t_now * std::f64::consts::TAU / 2.8).sin() * 0.5 + 0.5) as f32 * 8.0).round() / 8.0;
    let lit: f32 = match (on, hot) {
        (true, _) => 1.0,
        (false, true) => 0.85,
        (false, false) => 0.42 + 0.22 * breath,
    };
    let rad = px(11.0);
    let glow_a = if on { 0.6 } else { 0.18 + 0.22 * lit };
    paint::glow(
        p,
        rect.shrink(px(2.0)),
        Color32::from_rgb(255, 170, 60),
        if on { 12.0 } else { 9.0 },
        Some((glow_a * 10.0).round() / 10.0),
        Some(rad),
    );
    paint::inset(p, rect, Some(rad), if down { 2.5 } else { 1.5 }, Fill::Base);
    let glass = rect
        .shrink(px(3.0))
        .translate(vec2(0.0, if down { px(0.5) } else { 0.0 }));
    let mix = |a: [f32; 3], b: [f32; 3], k: f32| {
        Color32::from_rgb(
            (a[0] + (b[0] - a[0]) * k) as u8,
            (a[1] + (b[1] - a[1]) * k) as u8,
            (a[2] + (b[2] - a[2]) * k) as u8,
        )
    };
    // rim and core, unlit and lit (the dark themes' glass in every theme since P54.17, D291)
    let (rim_off, core_off, rim_on, core_on) = (
        [70.0, 40.0, 10.0],
        [150.0, 98.0, 36.0],
        [120.0, 62.0, 8.0],
        [255.0, 190.0, 80.0],
    );
    let rim = mix(rim_off, rim_on, lit);
    let core = mix(core_off, core_on, lit);
    let steps = 7;
    for i in 0..steps {
        let k = i as f32 / (steps - 1) as f32;
        let col = mix(
            [rim.r() as f32, rim.g() as f32, rim.b() as f32],
            [core.r() as f32, core.g() as f32, core.b() as f32],
            k * k,
        );
        let inset = glass.width().min(glass.height()) * 0.36 * k;
        let r = glass
            .shrink(inset)
            .translate(vec2(0.0, glass.height() * 0.06 * k));
        p.rect_filled(r, (rad - px(3.0) - inset * 0.5).max(px(2.0)), col);
    }
    // a glint along the top, a thin dark edge so it reads as glass in its socket
    let glint = Rect::from_min_size(
        glass.min + vec2(glass.width() * 0.2, px(2.0)),
        vec2(glass.width() * 0.6, px(2.5)),
    );
    p.rect_filled(
        glint,
        px(1.25),
        Color32::from_white_alpha(if lit > 0.6 { 120 } else { 70 }),
    );
    p.rect_stroke(
        glass,
        rad - px(3.0),
        egui::Stroke::new(px(0.8).max(0.5), Color32::from_black_alpha(120)),
        egui::StrokeKind::Inside,
    );
    // the arrow, cut into the glass
    let ink = Color32::from_rgba_unmultiplied(58, 30, 4, 235);
    icons::icon(p, Icon::Restart, glass.center() + vec2(0.0, px(0.3)), 13.0, ink);
    if on {
        // lit: a warm ring round the socket and a small bright bead at its foot say it is running
        p.rect_stroke(
            rect.expand(px(1.0)),
            rad + px(1.0),
            egui::Stroke::new(px(1.5), Color32::from_rgb(255, 184, 70)),
            egui::StrokeKind::Outside,
        );
        p.circle_filled(
            pos2(glass.center().x, glass.max.y - px(4.0)),
            px(1.6),
            Color32::from_rgb(255, 244, 214),
        );
    } else {
        // (the breath needs frames: a slow repaint while it shows)
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(90));
    }
    if hot {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if !th.dark {
            p.rect_stroke(
                rect.expand(1.5),
                rad + 1.5,
                egui::Stroke::new(1.0, th.accent.gamma_multiply(0.7)),
                egui::StrokeKind::Outside,
            );
        }
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Event;

    /// P54.37 (D549) and P54.39a (D561): in the footer's label line the row is centred between the words either
    /// side and keeps clear of them; a chip's whole words go to its short ones before the keys' names go, and a chip
    /// never ends as a bare × (round 3, H2).
    #[test]
    fn the_label_line_row_drops_words_in_order_and_chips_keep_theirs() {
        let (lo, hi, c) = label_line_span(300.0, 700.0);
        assert_eq!((lo, hi, c), (316.0, 684.0, 500.0));
        let (lo, hi, _) = label_line_span(300.0, 310.0);
        assert!(hi >= lo, "never inside out");
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let mut out = Vec::new();
        let mut o = ctx.run_ui(egui::RawInput::default(), |ui| {
            let items = every_item(ui.ctx());
            for (k, f) in FITS.iter().enumerate() {
                let w = row_w(ui.ctx(), &items, *f);
                let (slots, got) = row_layout(
                    ui.ctx(),
                    &items,
                    500.0,
                    500.0 - w / 2.0 - 1.0,
                    500.0 + w / 2.0 + 1.0,
                );
                out.push((k, w, slots, got, items.clone()));
            }
            // narrower than the narrowest: the chips still say their tag
            let (slots, got) = row_layout(ui.ctx(), &items, 500.0, 480.0, 520.0);
            out.push((FITS.len(), 40.0, slots, got, items.clone()));
        });
        o.textures_delta.clear();
        let mut last = f32::INFINITY;
        for (k, w, slots, got, items) in out {
            if k < FITS.len() {
                // each fit is narrower than the one before, and a span just as wide gets it (or a wider one)
                assert!(w <= last + 0.01, "fit {k}: {w} after {last}");
                last = w;
                assert!(
                    FITS.iter().position(|f| *f == got).unwrap() <= k,
                    "fit {k} got {got:?}"
                );
            }
            for (item, (_, sw)) in items.iter().zip(&slots) {
                if let Item::Chip(_, ws) = item {
                    // a slot never narrower than the chip's tag with its words
                    assert!(
                        *sw >= ws.tag - 0.5 && ws.tag > chip_width(0.0) + px(10.0),
                        "fit {k}"
                    );
                }
            }
        }
        // the order: chips' whole words first, then the keys' names, then the chips' short words
        let named_after_short = FITS.iter().position(|f| f.chips == Form::Short).unwrap()
            < FITS.iter().position(|f| !f.named).unwrap();
        let tag_last = FITS.iter().position(|f| f.chips == Form::Tag).unwrap()
            > FITS.iter().position(|f| !f.named).unwrap();
        assert!(named_after_short && tag_last && FITS[KEEP_BAR].named);
    }

    #[test]
    fn the_review_key_is_lit_by_notes_judged_without_a_saved_run() {
        assert!(!review_key_live(false, false, false));
        assert!(review_key_live(false, false, true));
        assert!(review_key_live(true, false, false));
        assert!(review_key_live(false, true, false));
    }

    /// Where the row's lights may reach (P54.34, D521): from a point under the well down to the footer's foot,
    /// across `clip`.
    fn row_band(well: Rect, foot: Rect, clip: Rect) -> Rect {
        Rect::from_min_max(pos2(clip.min.x, well.max.y + 1.0), pos2(clip.max.x, foot.max.y)).intersect(clip)
    }

    /// The footer for a window `w` x `h` (scale 1), as PlayerView::layout and draw_footer lay it out.
    fn foot_for(w: f32, h: f32) -> (Rect, Rect) {
        let aside_w = 330f32.max(380f32.min(w * 0.26)).trunc();
        let main = Rect::from_min_size(
            pos2(28.0, 28.0),
            vec2(w - 28.0 - aside_w - 26.0 - 28.0, h - 28.0 - BOTTOM_MARGIN),
        );
        let foot = Rect::from_min_size(pos2(main.min.x, main.max.y - FOOT_H), vec2(main.width(), FOOT_H));
        (main, foot)
    }

    /// The footer's cradle in `foot`.
    fn cradle_in(foot: Rect) -> Rect {
        let (pad, gap, small, big) = (6.0, 12.0, 48.0, 64.0);
        let cy = foot.center().y;
        Rect::from_min_size(
            pos2(foot.min.x, cy - big / 2.0 - pad),
            vec2(2.0 * pad + 2.0 * small + big + 2.0 * gap, big + 2.0 * pad),
        )
    }

    /// The footer's cradle at 1440 x 900 (scale 1) and what's round it, as draw_footer lays them out.
    fn cradle() -> Rect {
        let (pad, gap, small, big) = (6.0, 12.0, 48.0, 64.0);
        let cy = foot_for(1440.0, 900.0).1.center().y;
        Rect::from_min_size(
            pos2(28.0, cy - big / 2.0 - pad),
            vec2(2.0 * pad + 2.0 * small + big + 2.0 * gap, big + 2.0 * pad),
        )
    }

    fn circle_hits_rect(c: Pos2, r: f32, rect: Rect) -> bool {
        let q = pos2(
            c.x.clamp(rect.min.x, rect.max.x),
            c.y.clamp(rect.min.y, rect.max.y),
        );
        q.distance(c) < r
    }

    #[test]
    fn the_restart_key_clears_the_stone_the_lamps_and_the_seek_bar() {
        let cr = cradle();
        let k = restart_rect(cr);
        let cy = cr.center().y;
        // the » stone: 48 across, its centre 6 + 24 in from the cradle's right
        let fwd_c = pos2(cr.max.x - 6.0 - 24.0, cy);
        assert!(!circle_hits_rect(fwd_c, 24.0 + 3.0, k), "{k:?}");
        // nor the play gem (64 across)
        assert!(!circle_hits_rect(pos2(cr.center().x, cy), 32.0 + 3.0, k));
        // the seek bar's grab (the groove inflated 16 x 20) and its line of text (from the groove's left) for any
        // 13 pt line height a font gives
        for lab_h in [15.0f32, 16.0, 18.0, 20.0, 22.0] {
            let top = cy - (lab_h + 24.0) / 2.0;
            let bar = Rect::from_min_size(pos2(cr.max.x + 24.0, top + lab_h + 10.0), vec2(600.0, 14.0));
            assert!(!bar.expand2(vec2(16.0, 20.0)).intersects(k), "lab_h {lab_h}");
            let line = Rect::from_min_size(pos2(bar.min.x, top), vec2(300.0, lab_h));
            assert!(!line.intersects(k), "lab_h {lab_h}");
        }
    }

    /// The row with every mode on (its widest: each chip with its plain name, the loop's with bars), note by note on
    /// (its widest words), rec and review.
    fn every_item(ctx: &egui::Context) -> Vec<Item> {
        let mut items: Vec<Item> = Mode::ALL
            .iter()
            .map(|&m| {
                let name = if m == Mode::Loop {
                    "loop  \u{b7}  bars 125-127"
                } else {
                    m.name()
                };
                let w = |s: &str| chip_width(text::width(ctx, s, Style::chip(t().caption)));
                Item::Chip(
                    m,
                    ChipW {
                        full: w(name),
                        short: w(if m == Mode::Loop { "loop 125-127" } else { m.key() }),
                        tag: w(m.key()),
                    },
                )
            })
            .collect();
        let nbn = [NBN_NAME, NBN_WAITS, NBN_WRONG]
            .iter()
            .map(|s| text::width(ctx, s, key_name_style(t().caption)))
            .fold(0.0f32, f32::max);
        items.extend([Item::Nbn(nbn), Item::Rec, Item::Review]);
        items
    }

    /// The lamps' row for a window `w` x `h` (the well's gap is the same under the tab and the highway), in the
    /// footer's label line (P54.37, D549: between the section / bar words and the time, about as draw_footer lays
    /// them out): its items' hit rects, whether compact, and the well and the footer.
    fn lamps_row_at(w: f32, h: f32, recording: bool) -> (Vec<Rect>, bool, Rect, Rect) {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let mut out = None;
        for _ in 0..2 {
            let mut o = ctx.run_ui(egui::RawInput::default(), |ui| {
                // PlayerView::layout: 28 margins (20 under the footer), the console 26% (330-380) and 26 from the
                // main column
                let (main, foot) = foot_for(w, h);
                let well = Rect::from_min_max(
                    pos2(main.min.x, 120.0),
                    pos2(main.max.x - 24.0, foot.min.y - WELL_GAP),
                );
                let mut items = every_item(ui.ctx());
                if recording {
                    items.push(Item::Badge(240.0, 110.0));
                }
                // (the label line: from the cradle and a section name, to the time before the knobs)
                let x0 = cradle_in(foot).max.x + 24.0 + 150.0;
                let x1 = foot.max.x - 2.0 * 112.0 - 24.0 - 24.0 - 70.0;
                let (span, y) = (label_line_span(x0, x1), foot.center().y - 12.0);
                let (slots, fit) = row_layout(ui.ctx(), &items, span.2, span.0, span.1);
                let compact = !fit.named;
                let hits = slots
                    .iter()
                    .map(|&(x, w)| {
                        Rect::from_min_max(pos2(x - 2.0, y - ROW_HALF), pos2(x + w + 2.0, y + ROW_HALF))
                    })
                    .collect();
                out = Some((hits, compact, well, foot));
            });
            o.textures_delta.clear();
        }
        out.expect("laid out")
    }

    /// The keys' row and its lights clear the tab's and the highway's well at every window size (P54.34, owner: the
    /// keys' light bled into the tab's last line): what's drawn sits a few points under the well, a halo's bright
    /// part (its spread) stays out of it, and the band the row paints in starts under it.
    #[test]
    fn the_row_and_its_light_never_reach_the_tab_or_the_highway() {
        let lens = LENS_D + 2.0 * LENS_RIM;
        for highway in [false, true] {
            for w in [980.0f32, 1180.0, 1366.0, 1440.0, 1600.0, 1920.0, 2560.0] {
                for h in [574.0f32, 680.0, 768.0, 900.0, 1080.0, 1440.0] {
                    for recording in [false, true] {
                        let (hits, _, well, foot) = lamps_row_at(w, h, recording);
                        let y = foot.center().y - 12.0;
                        let clip = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
                        let band = row_band(well, foot, clip);
                        assert!(
                            band.min.y > well.max.y && !band.intersects(well),
                            "{w}x{h}: {band:?}"
                        );
                        // the hit rects stay in the band, and the cradle's top
                        for r in &hits {
                            assert!(band.contains_rect(*r), "{w}x{h} {highway}: {r:?} {band:?}");
                        }
                        let n = hits.len();
                        for (k, r) in hits.iter().enumerate() {
                            // what each item draws and its halo: chips, the three lenses, then the badge
                            let (tall, halo) = if recording && k == n - 1 {
                                // (the badge: its lamp's halo round the 12 pt lamp)
                                (crate::recording::BADGE_H, 0.0)
                            } else if k + 3 >= n - usize::from(recording) {
                                (lens, LENS_HALO_ON.max(LENS_HALO))
                            } else {
                                (CHIP_H, CHIP_HALO)
                            };
                            let drawn = Rect::from_center_size(pos2(r.center().x, y), vec2(r.width(), tall));
                            assert!(
                                drawn.min.y >= well.max.y + 3.0,
                                "{w}x{h} {highway}: item {k} {drawn:?} within 3 of the well {well:?}"
                            );
                            assert!(!drawn.expand(halo).intersects(well), "{w}x{h}: item {k}'s light");
                        }
                        if recording {
                            let lamp = Rect::from_center_size(pos2(0.0, y), vec2(12.0, 12.0));
                            let lamp_light = lamp.expand(crate::recording::LAMP_HALO);
                            assert!(lamp_light.min.y >= well.max.y, "{w}x{h}: the badge's lamp");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn note_by_note_is_a_key_on_the_row_not_a_chip_and_each_key_has_its_act() {
        // (P54.26: one home on the row; the chip went when the key came)
        assert!(Mode::ALL.iter().all(|m| m.name() != NBN_NAME && m.key() != "nbn"));
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let items = every_item(&ctx);
        let keys: Vec<Item> = items
            .iter()
            .copied()
            .filter(|i| !matches!(i, Item::Chip(..)))
            .collect();
        assert!(
            matches!(keys[..], [Item::Nbn(_), Item::Rec, Item::Review]),
            "{keys:?}"
        );
        assert_eq!(items.iter().filter(|i| matches!(i, Item::Nbn(_))).count(), 1);
        assert_eq!(Item::Nbn(0.0).act(), Some("nbn"));
        assert_eq!(Item::Rec.act(), Some(super::super::hud::REC_ACT));
        assert_eq!(Item::Review.act().map(String::from), Some(review_act_for(None)));
        assert_eq!(
            Item::Chip(
                Mode::Loop,
                ChipW {
                    full: 10.0,
                    short: 10.0,
                    tag: 10.0
                }
            )
            .act(),
            None
        );
        assert_eq!(Item::Badge(1.0, 1.0).act(), None);
        // the three keys are the same lens, so they're as wide (their names apart)
        assert_eq!(Item::Nbn(0.0).width(&ctx, true), Item::Rec.width(&ctx, true));
        assert_eq!(Item::Rec.width(&ctx, true), Item::Review.width(&ctx, true));
    }

    #[test]
    fn the_keys_light_off_hover_pressed_on() {
        let k = |ready, on, hot, down| key_light(KeyState { ready, on, hot, down });
        let (off, hover, pressed, on) = (
            k(true, false, false, false),
            k(true, false, true, false),
            k(true, false, true, true),
            k(true, true, false, false),
        );
        assert!(
            0.3 < off && off < hover && hover < pressed && pressed < on,
            "{off} {hover} {pressed} {on}"
        );
        assert_eq!(on, k(true, true, true, true));
        // nothing to review: smoky, and no light thrown (the glow starts above 0.3)
        assert!(k(false, false, false, false) < 0.05 && k(false, false, true, false) < 0.3);
    }

    #[test]
    fn a_row_key_takes_a_click_in_its_slot() {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let (x, w, y) = (400.0, 110.0, 700.0);
        let key = RowKey {
            id: "nbn-key",
            name: NBN_NAME,
            name_col: Color32::WHITE,
            glyph: Glyph::Note,
            ink: None,
            ring: LENS_LIGHT,
            ready: true,
            on: false,
        };
        let mut clicked = Vec::new();
        let mut frame = 0;
        // on its lens, on its name, and beside it
        for at in [pos2(x + w - 8.0, y), pos2(x + 10.0, y), pos2(x + w + 20.0, y)] {
            let mut got = false;
            for evs in [
                vec![Event::PointerMoved(at)],
                vec![Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                }],
                vec![Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                }],
            ] {
                frame += 1;
                let input = egui::RawInput {
                    events: evs,
                    time: Some(frame as f64 * 0.05),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    got |= row_key(ui, x, w, y, false, &key).clicked();
                });
                out.textures_delta.clear();
            }
            clicked.push(got);
        }
        assert_eq!(clicked, [true, true, false]);
    }

    #[test]
    fn row_xs_centres_and_clamps() {
        assert_eq!(
            row_xs(&[10.0, 10.0], 10.0, 50.0, 0.0, 100.0),
            Some(vec![35.0, 55.0])
        );
        assert_eq!(
            row_xs(&[10.0, 10.0], 10.0, 5.0, 0.0, 100.0),
            Some(vec![0.0, 20.0])
        );
        assert_eq!(
            row_xs(&[10.0, 10.0], 10.0, 99.0, 0.0, 100.0),
            Some(vec![70.0, 90.0])
        );
        assert_eq!(row_xs(&[60.0, 60.0], 10.0, 50.0, 0.0, 100.0), None);
    }

    #[test]
    fn the_menu_sits_over_the_key_with_three_rows_at_most() {
        let key = Rect::from_min_size(pos2(700.0, 776.0), vec2(70.0, 20.0));
        let (card, rows) = menu_rects(key, 4);
        assert_eq!(rows.len(), 3);
        assert!(card.max.y < key.min.y);
        for w in rows.windows(2) {
            assert!(!w[0].intersects(w[1]));
        }
        assert!(rows.iter().all(|r| card.contains_rect(*r)));
        assert_eq!(menu_rects(key, 1).1.len(), 1);
    }

    #[test]
    fn clicks_send_restart_and_review_acts() {
        assert_eq!(review_act_for(None), "review");
        assert_eq!(review_act_for(Some(2)), "review:recent:2");
        assert_eq!(parse_recent(&review_act_for(Some(1))), Some(1));
        assert_eq!(parse_recent("review:run:1"), None);
        // the restart key takes a click inside it, not one beside it
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let rect = restart_rect(cradle());
        let mut clicked = Vec::new();
        let mut frame = 0;
        for at in [rect.center(), rect.center() + vec2(rect.width(), 0.0)] {
            let mut got = false;
            for evs in [
                vec![Event::PointerMoved(at)],
                vec![Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                }],
                vec![Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                }],
            ] {
                frame += 1;
                let input = egui::RawInput {
                    events: evs,
                    time: Some(frame as f64 * 0.05),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    got |= restart_key(ui, rect).clicked();
                });
                out.textures_delta.clear();
            }
            clicked.push(got);
        }
        assert_eq!(clicked, [true, false]);
    }
}
