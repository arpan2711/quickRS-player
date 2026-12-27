//! The full-screen dock (P54.33, D515-D519, owner: "full screen means the ENTIRE screen is the tab ... I still want to
//! see the score, somewhere sensible that doesn't affect reading the tab"). Small panels (the score, the Shapes panel
//! and the Teacher: `dock_panels`) float over the full-screen tab and the RS Highway's full screen as
//! compact cards on a floating plate, each foldable to a pill. Where they go is [`layout`]: stacked in a corner without
//! overlapping each other or the rects the page must keep clear (the tab's cursor row, the highway's lyric band and
//! lanes); when no corner is clear they fade out of the way (and let clicks through to the page).
//!
//! On the full-screen tab (P54.44, D681-D685, revising D562's band) the cards float over the lower rows as see-through
//! glass, clear of the cursor's row and the next; when those rows come down to them the cards fade out and come back
//! in the other corner (a slide across would pass over the rows being read).
//!
//! A panel is a [`Panel`]: an id, a title for its pill, an open size, a draw function and a pill summary. Open or folded
//! is config.json `<page>_full_<id>` (`tab_full_score` / `hw_full_score` are P54.21's and P47.1's keys), open by default.

use eframe::egui;
use egui::{Align2, CursorIcon, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use qrs_library::Config;
use qrs_ui::icons::{self, Icon};
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::tip::Tip;
use qrs_ui::units::px;
use qrs_ui::widgets::interact;

use super::PlayerView;
use super::tiles::caps_in;
use crate::library::txt;
use crate::state::AppState;

/// Draws an open panel's content in `rect` (its width is the panel's; draw from its top) and returns the height used.
pub type Draw = fn(&mut PlayerView, &Ui, &mut AppState, Rect) -> f32;
/// The few words a folded panel's pill shows after its title ("12,345 · 87%"); empty for none.
pub type Pill = fn(&PlayerView) -> String;

/// One panel of the dock.
#[derive(Clone, Copy)]
pub struct Panel {
    /// Its id: config.json keeps it open or folded as `<page>_full_<id>`.
    pub id: &'static str,
    /// Its name on the folded pill (small caps).
    pub title: &'static str,
    /// Its open size (points). The width is kept (narrowed to the screen); the height is a first guess, then what the
    /// draw function returned last frame.
    pub size: Vec2,
    pub draw: Draw,
    pub pill: Pill,
    /// The longest things its pill can say in this song: the pill is as wide as the widest of them all along, so it
    /// and its neighbours stay put while the words change (D1096).
    pub longest: fn(&PlayerView) -> Vec<String>,
}

/// Which full screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Tab,
    Highway,
}

impl Page {
    fn prefix(self) -> &'static str {
        match self {
            Page::Tab => "tab",
            Page::Highway => "hw",
        }
    }
}

/// The config key keeping a panel open (true) or folded (false) on a page.
pub fn open_key(page: Page, id: &str) -> String {
    format!("{}_full_{id}", page.prefix())
}

/// Open by default on the highway, but for the Shapes (a pill there, so the stage shows: D1116); on the tab, pills until opened (D562, kept by D683: pills are what floats over the
/// lower rows least).
pub fn is_open(cfg: &Config, page: Page, id: &str) -> bool {
    let first = page == Page::Highway && id != super::shapes_tile::KEY;
    cfg.bool(&open_key(page, id), first)
}

pub fn set_open(cfg: &mut Config, page: Page, id: &str, open: bool) {
    cfg.set(&open_key(page, id), open);
}

/// The corner a stack starts from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Corner {
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

impl Corner {
    fn right(self) -> bool {
        matches!(self, Corner::BottomRight | Corner::TopRight)
    }

    fn bottom(self) -> bool {
        matches!(self, Corner::BottomRight | Corner::BottomLeft)
    }
}

/// How a stack grows from its corner: `Column` away from the corner's edge, then a new column inward; `Row` inward
/// along the edge, then a new row away from it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum Flow {
    Column,
    Row,
}

/// The gap between two cards, and kept around an avoided rect.
pub const GAP: f32 = 10.0;

/// Where the cards went: one rect per size, the corner used, and whether every card is clear of the avoided rects.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub rects: Vec<Rect>,
    pub corner: Corner,
    pub clear: bool,
}

/// Stacks `sizes` from `corner` inside `screen`; None when they don't all fit. Widths are narrowed to the screen first
/// (heights never are: a card too tall doesn't fit).
fn stack(screen: Rect, sizes: &[Vec2], corner: Corner, flow: Flow) -> Option<Vec<Rect>> {
    let (w_all, h_all) = (screen.width(), screen.height());
    let mut out = Vec::with_capacity(sizes.len());
    // `along` runs from the corner along the flow; `across` is how far the finished lines reach from the corner
    let (mut along, mut across, mut line) = (0.0_f32, 0.0_f32, 0.0_f32);
    for s in sizes {
        let s = vec2(s.x.min(w_all), s.y);
        let (len, thick, room) = match flow {
            Flow::Column => (s.y, s.x, h_all),
            Flow::Row => (s.x, s.y, w_all),
        };
        if along > 0.0 && along + len > room {
            across += line + GAP;
            along = 0.0;
            line = 0.0;
        }
        let (dx, dy) = match flow {
            Flow::Column => (across, along),
            Flow::Row => (along, across),
        };
        if dx + s.x > w_all + 0.01 || dy + s.y > h_all + 0.01 {
            return None;
        }
        let x = if corner.right() {
            screen.max.x - dx - s.x
        } else {
            screen.min.x + dx
        };
        let y = if corner.bottom() {
            screen.max.y - dy - s.y
        } else {
            screen.min.y + dy
        };
        out.push(Rect::from_min_size(pos2(x, y), s));
        along += len + GAP;
        line = line.max(thick);
    }
    Some(out)
}

/// True when `a` comes within `GAP` of `b`.
fn near(a: Rect, b: Rect) -> bool {
    a.expand(GAP - 0.01).intersects(b) && a.is_positive() && b.is_positive()
}

/// Lays the cards out (P54.33): the first corner of `corners` (with `prefer`, last frame's corner, tried first so the
/// dock doesn't hop) whose stack fits in `screen` and keeps `GAP` from every rect of `avoid`. When none does, the
/// preferred (else first) corner's stack, `clear` false: the caller fades it. Cards never overlap each other.
pub fn layout(
    screen: Rect,
    avoid: &[Rect],
    sizes: &[Vec2],
    corners: &[Corner],
    flow: Flow,
    prefer: Option<Corner>,
) -> Placement {
    let order: Vec<Corner> = prefer
        .filter(|c| corners.contains(c))
        .into_iter()
        .chain(corners.iter().copied().filter(|c| Some(*c) != prefer))
        .collect();
    let mut first = None;
    for &c in &order {
        // the corner's stack in the whole screen, else in the part of it beyond an avoided rect (below or above a
        // tab's row, beside the highway's lanes), the largest first
        let mut rooms = vec![screen];
        for a in avoid {
            let (x0, x1, y0, y1) = (screen.min.x, screen.max.x, screen.min.y, screen.max.y);
            rooms.push(if c.bottom() {
                Rect::from_min_max(pos2(x0, a.max.y + GAP), pos2(x1, y1))
            } else {
                Rect::from_min_max(pos2(x0, y0), pos2(x1, a.min.y - GAP))
            });
            rooms.push(if c.right() {
                Rect::from_min_max(pos2(a.max.x + GAP, y0), pos2(x1, y1))
            } else {
                Rect::from_min_max(pos2(x0, y0), pos2(a.min.x - GAP, y1))
            });
        }
        if !screen.is_positive() {
            break;
        }
        rooms.retain(|r| r.is_positive());
        rooms[1..].sort_by(|a, b| b.area().total_cmp(&a.area()));
        for room in rooms {
            let Some(rects) = stack(room, sizes, c, flow) else {
                continue;
            };
            if rects.iter().all(|r| avoid.iter().all(|a| !near(*r, *a))) {
                return Placement {
                    rects,
                    corner: c,
                    clear: true,
                };
            }
            if room == screen {
                first.get_or_insert((c, rects));
            }
        }
    }
    let (corner, rects) = first.unwrap_or_else(|| {
        // nothing fits: one card per line from the first corner, each narrowed to the screen and cut off at its edge
        let c = order.first().copied().unwrap_or(Corner::BottomRight);
        let mut y = 0.0;
        let rects = sizes
            .iter()
            .map(|s| {
                let s = vec2(s.x.min(screen.width()), s.y.min((screen.height() - y).max(0.0)));
                let x = if c.right() {
                    screen.max.x - s.x
                } else {
                    screen.min.x
                };
                let top = if c.bottom() {
                    screen.max.y - y - s.y
                } else {
                    screen.min.y + y
                };
                y += s.y + GAP;
                Rect::from_min_size(pos2(x, top), s)
            })
            .collect();
        (c, rects)
    });
    Placement {
        rects,
        corner,
        clear: false,
    }
}

/// [`layout`] over several spots (a screen and its corners), the one holding `prefer` first: the first clear
/// placement, else the first spot's (not clear).
pub fn place_in(
    spots: &[(Rect, &[Corner])],
    avoid: &[Rect],
    sizes: &[Vec2],
    flow: Flow,
    prefer: Option<Corner>,
) -> Placement {
    let held = spots
        .iter()
        .position(|s| prefer.is_some_and(|c| s.1.contains(&c)));
    let order = held
        .into_iter()
        .chain((0..spots.len()).filter(|i| Some(*i) != held));
    let mut first: Option<(usize, Placement)> = None;
    for i in order {
        let (screen, corners) = spots[i];
        let pl = layout(screen, avoid, sizes, corners, flow, prefer);
        if pl.clear {
            return pl;
        }
        if first.as_ref().is_none_or(|f| i < f.0) {
            first = Some((i, pl));
        }
    }
    first.map_or_else(
        || layout(Rect::NOTHING, &[], sizes, &[Corner::BottomRight], flow, None),
        |f| f.1,
    )
}

/// A page's dock between frames.
#[derive(Default)]
pub struct Dock {
    corner: Option<Corner>,
    /// Each panel's height as last drawn.
    heights: Vec<(&'static str, f32)>,
    /// This frame's cards (id, rect, open), from [`PlayerView::place_dock`]: where they're going.
    pub cards: Vec<(&'static str, Rect, bool)>,
    clear: bool,
    /// The rects the cards were placed clear of this frame.
    avoid: Vec<Rect>,
    /// Open cards shown as pills this frame (open, no corner of the tab would be clear of the rows being read: D684).
    forced_pills: bool,
    /// Where the cards are drawn (P54.44, D682): they slide to `cards` within a corner, and when the corner changes
    /// they fade out where they are and fade in at the new one.
    shown: Vec<(&'static str, Rect)>,
    shown_corner: Option<Corner>,
    /// How far faded in (0-1) for a change of corner.
    vis: f32,
    /// How clear (1) or faded out of the way (0) they look, and how far brought up by the pointer (0-1), eased.
    lit: f32,
    hot: f32,
}

/// How long a card takes to fade out or in when the dock changes corner (seconds each way).
const SWAP_FADE: f32 = 0.16;
/// A resting card's plate on a dark theme (see-through glass, the tab's rows passing behind it; the tab's toolbar
/// rests at the same, D564) and a light theme's (dark ink on a light page needs more of the plate to read).
const REST_PLATE_DARK: f32 = 0.6;
const REST_PLATE_LIGHT: f32 = 0.82;
/// A resting card's words and marks.
const REST_INK: f32 = 0.94;
/// How far (points) a card is from its place for it to fade in there rather than be pushed there at once.
const PUSH: f32 = 60.0;
/// A card with no clear place: faded out of the way, letting clicks through (D684).
const FADED: f32 = 0.12;

impl Dock {
    /// Where the cards are drawn this frame.
    pub fn rects(&self) -> impl Iterator<Item = Rect> + '_ {
        self.shown.iter().map(|c| c.1)
    }

    /// Where the cards are going (`rects` slides there): what the selection's bar keeps off, so it doesn't follow a
    /// card on its way.
    pub fn places(&self) -> impl Iterator<Item = Rect> + '_ {
        self.cards.iter().map(|c| c.1)
    }

    /// No dock this frame (the full screen left, a sheet over it): next time the cards fade in where they're placed.
    pub fn hide(&mut self) {
        self.cards.clear();
        self.shown.clear();
        self.vis = 0.0;
    }

    /// Eases the look a frame of `dt` toward clear / faded and hovered / resting (as fast as the corner fade); true
    /// while easing. When the cards have just come in, they take their look at once.
    fn ease(&mut self, dt: f32, over: bool, fresh: bool) -> bool {
        let lit = if self.clear { 1.0 } else { 0.0 };
        let hot = if over { 1.0 } else { 0.0 };
        if fresh {
            (self.lit, self.hot) = (lit, hot);
            return false;
        }
        let k = dt / 0.2;
        let to = |v: f32, t: f32| if v < t { (v + k).min(t) } else { (v - k).max(t) };
        (self.lit, self.hot) = (to(self.lit, lit), to(self.hot, hot));
        self.lit != lit || self.hot != hot
    }

    /// Moves the drawn cards a frame of `dt` seconds toward this frame's placement (D682); true while moving.
    fn step(&mut self, dt: f32) -> bool {
        let same_cards = self.shown.len() == self.cards.len()
            && self.shown.iter().zip(&self.cards).all(|(a, b)| a.0 == b.0);
        let swap = self.corner != self.shown_corner || !same_cards;
        if self.shown.is_empty() || swap && self.vis < 0.3 {
            // the first frame, or a move while still hardly seen (just come in, a move straight after a move):
            // straight there, fading in from where it is
            self.shown = self.cards.iter().map(|c| (c.0, c.1)).collect();
            self.shown_corner = self.corner;
        }
        let swap = self.corner != self.shown_corner || !same_cards;
        let fade = dt / SWAP_FADE;
        if swap {
            // fade out where they are; once gone, over to the new corner
            self.vis = (self.vis - fade).max(0.0);
            if self.vis <= 0.0 {
                self.shown = self.cards.iter().map(|c| (c.0, c.1)).collect();
                self.shown_corner = self.corner;
            }
            return true;
        }
        let mut moving = self.vis < 1.0;
        self.vis = (self.vis + fade).min(1.0);
        // within a corner, slide (a card opened or folded moves the others): the size at once, the place eased
        let k = 1.0 - (-dt * 14.0).exp();
        for (s, c) in self.shown.iter_mut().zip(&self.cards) {
            let d = c.1.min - s.1.min;
            if d.length() < 0.5 {
                s.1 = c.1;
            } else {
                s.1 = Rect::from_min_size(s.1.min + d * k, c.1.size());
                moving = true;
            }
        }
        // A card never stands on the rows being read (D681): the slide lags rows that move under it (the page
        // following again, a long frame), and can cross them on the way to another room of the same corner. Then
        // it's where it belongs at once: a little way, pushed there; a long way, faded in there.
        let over = |r: Rect| self.avoid.iter().any(|a| r.intersects(*a));
        if self.clear && self.shown.iter().any(|s| over(s.1)) {
            let far = self
                .shown
                .iter()
                .zip(&self.cards)
                .any(|(s, c)| (c.1.min - s.1.min).length() > px(PUSH));
            for (s, c) in self.shown.iter_mut().zip(&self.cards) {
                s.1 = c.1;
            }
            if far {
                self.vis = 0.0;
            }
            moving = true;
        }
        moving
    }

    /// The cards stand where they were placed, faded in (true once `step` has nothing left to do).
    #[cfg(test)]
    pub fn settled(&self) -> bool {
        self.vis >= 1.0 && self.shown.iter().zip(&self.cards).all(|(a, b)| a.1 == b.1)
    }

    /// The cards standing over the page as drawn this frame (there to be read, taking the pointer): none while faded
    /// or fading out to another corner. These must keep off the rows being read (D681).
    #[cfg(test)]
    pub fn standing(&self) -> Vec<Rect> {
        let live = self.clear && self.vis > 0.5 && self.shown_corner == self.corner;
        if live { self.rects().collect() } else { Vec::new() }
    }

    #[cfg(test)]
    pub fn faded(&self) -> bool {
        !self.clear
    }

    #[cfg(test)]
    pub fn card(&self, id: &str) -> Option<(Rect, bool)> {
        self.cards.iter().find(|c| c.0 == id).map(|c| (c.1, c.2))
    }
}

/// A folded panel's pill height.
pub const PILL_H: f32 = 34.0;
/// The floating plate's margin around a card.
const PLATE: f32 = 5.0;

/// A pill's size for its title and summary, with room kept for the `longest` summaries it can get (D1096).
fn pill_size(ctx: &egui::Context, title: &str, summary: &str, longest: &[String]) -> Vec2 {
    let _steady = text::steady();
    let th = t();
    let tw = text::width(ctx, &title.to_uppercase(), Style::caps(11.0, th.caption));
    let widest = longest
        .iter()
        .map(String::as_str)
        .chain([summary])
        .map(|s| text::width(ctx, s, Style::new(13.0, 700, th.text)))
        .fold(0.0, f32::max);
    let sw = if widest > 0.0 { px(10.0) + widest } else { 0.0 };
    vec2(
        (px(16.0) + tw + sw + px(12.0 + 12.0 + 14.0)).clamp(px(110.0), px(280.0)),
        px(PILL_H),
    )
}

impl PlayerView {
    /// Lays out a page's dock for this frame (sizes from the fold state and last frame's heights) and keeps it in the
    /// page's [`Dock`]; [`PlayerView::paint_dock`] draws it. `spots` are the screens and their corners, tried in turn
    /// (the one holding last frame's corner first, so the dock doesn't hop): the first clear placement wins, else the
    /// first spot's, faded.
    pub(super) fn place_dock(
        &mut self,
        ctx: &egui::Context,
        st: &AppState,
        page: Page,
        spots: &[(Rect, &[Corner])],
        avoid: &[Rect],
        panels: &[Panel],
        flow: Flow,
    ) {
        let pills = self.dock_mut(page).forced_pills;
        let sizes = self.dock_sizes(ctx, st, page, panels, pills);
        let mut dock = std::mem::take(self.dock_mut(page));
        let pl = place_in(spots, avoid, &sizes, flow, dock.corner);
        dock.corner = Some(pl.corner);
        dock.clear = pl.clear;
        dock.avoid.clear();
        dock.avoid.extend_from_slice(avoid);
        dock.cards = panels
            .iter()
            .zip(pl.rects)
            .map(|(p, r)| (p.id, r, !pills && is_open(&st.config, page, p.id)))
            .collect();
        *self.dock_mut(page) = dock;
    }

    /// Each panel's size on a page: open (last frame's height, on its plate) or its pill; all pills with `pills`.
    fn dock_sizes(
        &mut self,
        ctx: &egui::Context,
        st: &AppState,
        page: Page,
        panels: &[Panel],
        pills: bool,
    ) -> Vec<Vec2> {
        let dock = std::mem::take(self.dock_mut(page));
        let sizes = panels
            .iter()
            .map(|p| {
                if !pills && is_open(&st.config, page, p.id) {
                    let h = dock
                        .heights
                        .iter()
                        .find(|(id, _)| *id == p.id)
                        .map_or(p.size.y, |e| e.1);
                    vec2(p.size.x, h) + Vec2::splat(2.0 * px(PLATE))
                } else {
                    pill_size(ctx, p.title, &(p.pill)(self), &(p.longest)(self))
                }
            })
            .collect();
        *self.dock_mut(page) = dock;
        sizes
    }

    /// Draws a page's dock: open cards on a floating glass plate (the panel draws inside), folded ones as pills; a
    /// fold handle on an open card under the pointer, a click on a pill opens it. Resting, the plate is see-through
    /// (the page passes behind it) and the words nearly whole; under the pointer whole; with no clear place faded out
    /// of the way, the clicks going to the page (D681, D684). The cards slide or fade to where `place_dock` put them
    /// (D682).
    pub(super) fn paint_dock(&mut self, ui: &Ui, st: &mut AppState, page: Page, panels: &[Panel]) {
        let ctx = ui.ctx().clone();
        let th = t();
        let mut dock = std::mem::take(self.dock_mut(page));
        let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.1);
        let fresh = dock.shown.is_empty();
        let mut moving = dock.step(dt);
        // (they take the pointer only standing where they belong: not faded, not fading out to another corner)
        let live = dock.clear && dock.vis > 0.5 && dock.shown_corner == dock.corner;
        let mouse = ctx.input(|i| i.pointer.hover_pos());
        let over = live && mouse.is_some_and(|m| dock.rects().any(|r| r.contains(m)));
        moving |= dock.ease(dt, over, fresh);
        if moving {
            crate::repaint::request_moving(&ctx);
        }
        let (solid, shown) = (dock.hot, dock.lit);
        let rest = if th.dark {
            REST_PLATE_DARK
        } else {
            REST_PLATE_LIGHT
        };
        let lerp = |a: f32, b: f32, k: f32| a + (b - a) * k;
        let plate_a = dock.vis * lerp(FADED, lerp(rest, 1.0, solid), shown);
        let ink_a = dock.vis * lerp(FADED, lerp(REST_INK, 1.0, solid), shown);
        self.hw_score_rect = Rect::NOTHING;
        let drawn: Vec<Rect> = dock.rects().collect();
        let pop = if self.size_pop {
            self.size_pop_rect
        } else {
            Rect::NOTHING
        };
        for ((p, &(id, _, open)), r) in panels.iter().zip(&dock.cards.clone()).zip(drawn) {
            // (a card the size card lands on steps aside while it's open: its words stuck out round the size card's
            // edges, QA P57.28)
            if pop.is_positive() && pop.expand(px(6.0)).intersects(r) {
                continue;
            }
            // the card takes the pointer, so a click on it doesn't reach the page under it (not when faded: D684)
            let resp = live.then(|| interact(ui, r, ("dock-card", page.prefix(), id), Sense::click()));
            let hovered = resp.as_ref().is_some_and(|r| r.hovered());
            // (a card standing over the page; one fading or faded out is out of the way: the checker's `covered`)
            crate::layoutcheck::floating(&ctx, ui.layer_id(), r, id, live && ink_a >= 0.5);
            let layer = |what: &str, a: f32| {
                let mut c = Ui::new(
                    ctx.clone(),
                    ui.id().with(("dock", page.prefix(), id, what)),
                    UiBuilder::new().layer_id(ui.layer_id()).max_rect(r),
                );
                c.set_clip_rect(ui.clip_rect());
                c.multiply_opacity(a);
                c
            };
            // the glass plate at its own strength, the words and marks over it at theirs (as the tab's toolbar)
            // (a folded pill rests on a whole plate: its few words over the tab's barlines, bar numbers and section
            // names read as one muddle through glass, QA P57.28; an open card stays glass, D681)
            let plate_a = if open {
                plate_a
            } else {
                dock.vis * lerp(FADED, 1.0, shown)
            };
            if open {
                paint::floating(layer("plate", plate_a).painter(), r, Some(22.0));
            } else {
                paint::floating_opaque(layer("plate", plate_a).painter(), r, Some(22.0));
            }
            let child = layer("ink", ink_a);
            let painter = child.painter().clone();
            // on a streak the score's whole plate is the molten card (P62.8)
            self.melt_dock = (id == "score").then_some((r, page == Page::Highway));
            if open {
                let inner = r.shrink(px(PLATE));
                let h = (p.draw)(self, &child, st, inner);
                match dock.heights.iter_mut().find(|e| e.0 == id) {
                    Some(e) => e.1 = h,
                    None => dock.heights.push((id, h)),
                }
                if id == "score" {
                    self.hw_score_rect = Rect::from_min_size(inner.min, vec2(inner.width(), h));
                }
                if !live || !mouse.is_some_and(|m| r.contains(m)) {
                    continue;
                }
                let fold =
                    Rect::from_center_size(pos2(r.center().x, r.min.y + px(9.0)), vec2(px(26.0), px(13.0)));
                let fresp = interact(ui, fold, ("dock-fold", page.prefix(), id), Sense::click());
                paint::pill(&painter, fold, if fresp.hovered() { th.caption } else { th.tick });
                icons::icon(&painter, Icon::Up, fold.center(), 9.0, th.base);
                if fresp.hovered() {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                    self.tip = Some((
                        Tip::new(format!("Fold the {} away", p.title.to_lowercase())),
                        pos2(fold.center().x, fold.max.y + px(6.0)),
                        Align2::CENTER_TOP,
                    ));
                }
                if fresp.clicked() {
                    set_open(&mut st.config, page, id, false);
                }
            } else {
                let _steady = text::steady();
                let cy = r.center().y;
                let summary = (p.pill)(self);
                let tw = text::width(&ctx, &p.title.to_uppercase(), Style::caps(11.0, th.caption));
                let x = r.min.x + px(16.0) + tw + px(10.0);
                let mut ink = [th.caption, th.text, if hovered { th.text } else { th.caption }];
                if id == "score" {
                    let sw = text::width(&ctx, &summary, Style::new(13.0, 700, th.text));
                    let glass = layer("melt", dock.vis * lerp(FADED, 1.0, shown));
                    let words = x + sw - r.min.x;
                    ink = self.melt_strip(glass.painter(), r, 22.0, words, qrs_ui::molten::Kind::Dock, ink);
                }
                caps_in(
                    &painter,
                    &p.title.to_uppercase(),
                    pos2(r.min.x + px(16.0), cy),
                    11.0,
                    ink[0],
                    Align2::LEFT_CENTER,
                    None,
                );
                if !summary.is_empty() {
                    txt(
                        &painter,
                        &summary,
                        pos2(x, cy),
                        13.0,
                        ink[1],
                        700,
                        Align2::LEFT_CENTER,
                        Some((r.max.x - px(34.0) - x).max(0.0)),
                    );
                }
                icons::icon(&painter, Icon::Down, pos2(r.max.x - px(20.0), cy), 12.0, ink[2]);
                if hovered {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                    self.tip = Some((
                        Tip::new(if dock.forced_pills {
                            format!(
                                "No room to open the {} here without covering the row being played",
                                p.title.to_lowercase()
                            )
                        } else {
                            format!("Open the {}", p.title.to_lowercase())
                        }),
                        pos2(
                            r.center().x,
                            if dock.corner.is_some_and(Corner::bottom) {
                                r.min.y - px(30.0)
                            } else {
                                r.max.y + px(6.0)
                            },
                        ),
                        Align2::CENTER_TOP,
                    ));
                }
                if resp.is_some_and(|r| r.clicked()) {
                    set_open(&mut st.config, page, id, true);
                }
            }
        }
        self.melt_dock = None;
        *self.dock_mut(page) = dock;
    }

    /// The full-screen tab's dock (P54.33; P54.44, D681-D685, revising D562's band): the cards float over the tab,
    /// in a row from the bottom right (then the bottom left, the top right under the toolbar, the top left), clear of
    /// the cursor's row and the next (`TabView::cur_rows`, drawn this frame) and the toolbar. Following, the cursor's
    /// row stays near the top, so they sit over rows two or more ahead; when the rows being read come down to them
    /// (scrolled away, the song's last rows) they go to a corner that's clear. Open cards that fit nowhere show as
    /// pills; pills that fit nowhere fade out of the way.
    pub(super) fn place_tab_dock(
        &mut self,
        ctx: &egui::Context,
        st: &AppState,
        well: Rect,
        panels: &[Panel],
    ) {
        let screen = well.shrink2(vec2(px(14.0), px(14.0)));
        let (cur, next) = self.tab.cur_rows;
        let avoid: Vec<Rect> = [cur, next].into_iter().filter(|r| r.is_positive()).collect();
        // (the top corners start under the toolbar's plate)
        let under = self.tab.plate.map_or(screen, |p| {
            Rect::from_min_max(pos2(screen.min.x, p.max.y + px(GAP)), screen.max)
        });
        let spots: [(Rect, &[Corner]); 2] = [
            (screen, &[Corner::BottomRight, Corner::BottomLeft]),
            (under, &[Corner::TopRight, Corner::TopLeft]),
        ];
        let prefer = self.dock_tab.corner;
        let open = self.dock_sizes(ctx, st, Page::Tab, panels, false);
        let pills = !place_in(&spots, &avoid, &open, Flow::Row, prefer).clear
            && panels.iter().any(|p| is_open(&st.config, Page::Tab, p.id));
        self.dock_tab.forced_pills = pills;
        self.place_dock(ctx, st, Page::Tab, &spots, &avoid, panels, Flow::Row);
    }

    /// The RS Highway full screen's dock (P54.33, D517): along the top under the toolbar, the score at the right where
    /// P47.1 put it and the others to its left, then under it; clear of the highway's lanes (`Highway::lanes`), else
    /// faded until the pointer comes over. The lyric band then takes what's left of the top (`hw_lyric_room`).
    pub(super) fn place_hw_dock(&mut self, ctx: &egui::Context, st: &AppState, well: Rect, panels: &[Panel]) {
        let screen = Rect::from_min_max(
            pos2(well.min.x + px(16.0), well.min.y + px(12.0 + 36.0 + 10.0)),
            pos2(well.max.x - px(16.0), well.max.y - px(16.0)),
        );
        let lanes = self.highway.lanes.clone();
        self.place_dock(
            ctx,
            st,
            Page::Highway,
            &[(screen, &[Corner::TopRight])],
            &lanes,
            panels,
            Flow::Row,
        );
    }

    fn dock_mut(&mut self, page: Page) -> &mut Dock {
        match page {
            Page::Tab => &mut self.dock_tab,
            Page::Highway => &mut self.dock_hw,
        }
    }

    pub(super) fn dock(&self, page: Page) -> &Dock {
        match page {
            Page::Tab => &self.dock_tab,
            Page::Highway => &self.dock_hw,
        }
    }

    /// The panels a full screen shows, in order (the first nearest its corner): the score, the Shapes panel
    /// (P54.30), the Teacher (P54.28: the song's level and the practice keys, `teacher.rs`).
    pub(super) fn dock_panels(&self, _page: Page) -> Vec<Panel> {
        let mut panels = vec![
            Panel {
                id: "score",
                title: "Score",
                size: vec2(px(340.0), px(170.0)), // (the height a first guess: the card drawn is about 164, D684)
                draw: |v, ui, st, r| v.draw_score_tile(ui, st, r.min.x, r.min.y, r.width(), false) - r.min.y,
                pill: |v| v.score_summary(),
                longest: |_| vec!["888,888  ·  100%".to_string()],
            },
            Panel {
                id: super::shapes_tile::KEY,
                title: "Shapes",
                size: super::shapes_tile::shapes_panel_size(),
                draw: |v, ui, st, r| v.draw_shapes_panel(ui, st, r),
                pill: |v| v.shapes_pill.clone(),
                longest: |v| v.shapes.longest.clone(),
            },
            Panel {
                id: super::teacher::DOCK_ID,
                title: super::teacher::DOCK_TITLE,
                size: super::teacher::dock_size(self),
                draw: super::teacher::dock_draw,
                pill: super::teacher::dock_pill,
                longest: |_| vec!["100%".to_string()],
            },
        ];
        // (off until asked for: Settings › Experimental, D1097)
        panels.retain(|p| self.teacher_on || p.id != super::teacher::DOCK_ID);
        panels
    }

    /// Before a full screen's dock is laid out: what its panels need worked out with the state at hand.
    pub(super) fn prepare_dock(&mut self, st: &mut AppState) {
        self.prepare_shapes_panel(st);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlap(a: Rect, b: Rect) -> bool {
        a.intersect(b).is_positive()
    }

    /// A small deterministic generator (no rand dependency).
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f32) / (1u64 << 31) as f32
        }
    }

    const ALL: [Corner; 4] = [
        Corner::BottomRight,
        Corner::BottomLeft,
        Corner::TopRight,
        Corner::TopLeft,
    ];

    #[test]
    fn cards_never_overlap_each_other_or_what_they_avoid() {
        let mut g = Lcg(7);
        for (w, h) in [
            (980.0, 574.0),
            (1366.0, 768.0),
            (1600.0, 900.0),
            (1920.0, 1080.0),
            (700.0, 420.0),
            (2560.0, 1440.0),
        ] {
            let screen = Rect::from_min_size(pos2(20.0, 60.0), vec2(w - 64.0, h - 80.0));
            for _ in 0..300 {
                let n = 1 + (g.next() * 3.0) as usize;
                let sizes: Vec<Vec2> = (0..n)
                    .map(|_| {
                        if g.next() < 0.3 {
                            vec2(120.0 + g.next() * 160.0, PILL_H)
                        } else {
                            vec2(220.0 + g.next() * 160.0, 80.0 + g.next() * 220.0)
                        }
                    })
                    .collect();
                // a tab's cursor row somewhere, and sometimes the row after it
                let row_h = 90.0 + g.next() * 120.0;
                let y = screen.min.y + g.next() * (screen.height() - row_h);
                let mut avoid = vec![Rect::from_min_size(
                    pos2(screen.min.x, y),
                    vec2(screen.width(), row_h),
                )];
                if g.next() < 0.5 {
                    avoid.push(avoid[0].translate(vec2(0.0, row_h)).intersect(screen));
                }
                for flow in [Flow::Column, Flow::Row] {
                    let pl = layout(screen, &avoid, &sizes, &ALL, flow, None);
                    assert_eq!(pl.rects.len(), n);
                    for (i, a) in pl.rects.iter().enumerate() {
                        for b in &pl.rects[i + 1..] {
                            assert!(!overlap(*a, *b), "{w}x{h} {flow:?}: {a:?} over {b:?}");
                        }
                        if pl.clear {
                            assert!(screen.expand(0.01).contains_rect(*a), "{a:?} out of {screen:?}");
                            for r in &avoid {
                                assert!(!near(*a, *r), "{w}x{h}: {a:?} over the avoided {r:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_dock_takes_a_free_corner_and_stays_there() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1500.0, 800.0));
        let sizes = [vec2(350.0, 250.0), vec2(300.0, 120.0)];
        // the cursor's row near the top (the tab while following): bottom right, stacked upward
        let top_row = [Rect::from_min_size(pos2(0.0, 80.0), vec2(1500.0, 160.0))];
        let pl = layout(screen, &top_row, &sizes, &ALL, Flow::Column, None);
        assert!(pl.clear);
        assert_eq!(pl.corner, Corner::BottomRight);
        assert_eq!(pl.rects[0].max, screen.max);
        assert!(pl.rects[1].max.y <= pl.rects[0].min.y - GAP + 0.01);
        // the row down at the bottom (scrolled away): the top right
        let low_row = [Rect::from_min_size(pos2(0.0, 560.0), vec2(1500.0, 200.0))];
        let pl = layout(
            screen,
            &low_row,
            &sizes,
            &ALL,
            Flow::Column,
            Some(Corner::BottomRight),
        );
        assert!(pl.clear);
        assert_eq!(pl.corner, Corner::TopRight);
        // a corner that's still clear is kept
        let pl = layout(
            screen,
            &top_row,
            &sizes,
            &ALL,
            Flow::Column,
            Some(Corner::BottomLeft),
        );
        assert_eq!(pl.corner, Corner::BottomLeft);
        // nowhere clear: the preferred corner, not clear (faded)
        let all = [screen];
        let pl = layout(screen, &all, &sizes, &ALL, Flow::Column, Some(Corner::TopRight));
        assert!(!pl.clear);
        assert_eq!(pl.corner, Corner::TopRight);
    }

    #[test]
    fn a_row_grows_inward_from_its_corner() {
        // the highway: the score at the top right, the next panel to its left
        let screen = Rect::from_min_size(pos2(16.0, 58.0), vec2(1400.0, 700.0));
        let pl = layout(
            screen,
            &[],
            &[vec2(360.0, 240.0), vec2(260.0, 120.0)],
            &[Corner::TopRight],
            Flow::Row,
            None,
        );
        assert_eq!(pl.rects[0].right_top(), screen.right_top());
        assert_eq!(pl.rects[1].min.y, screen.min.y);
        assert!((pl.rects[1].max.x - (pl.rects[0].min.x - GAP)).abs() < 0.01);
        // no room across: the second goes under the first
        let narrow = Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 700.0));
        let pl = layout(
            narrow,
            &[],
            &[vec2(360.0, 240.0), vec2(260.0, 120.0)],
            &[Corner::TopRight],
            Flow::Row,
            None,
        );
        assert!(pl.rects[1].min.y >= pl.rects[0].max.y + GAP - 0.01);
    }

    /// P61.16: rows that move under a card (the page following again, a long frame) never leave it standing on them
    /// while it slides out of the way.
    #[test]
    fn a_card_never_stands_on_a_row_that_moved_under_it() {
        let at = |y: f32| Rect::from_min_size(pos2(800.0, y), vec2(360.0, 100.0));
        let row = |y: f32| Rect::from_min_size(pos2(0.0, y), vec2(1200.0, 200.0));
        // the row's foot comes down 30 points onto the card (pushed: it stays in sight), or it lands far off
        for (from, to, row_at, seen) in [(400.0, 430.0, 220.0, true), (400.0, 40.0, 300.0, false)] {
            let mut d = Dock {
                corner: Some(Corner::BottomRight),
                shown_corner: Some(Corner::BottomRight),
                clear: true,
                vis: 1.0,
                shown: vec![("score", at(from))],
                cards: vec![("score", at(to), true)],
                avoid: vec![row(row_at)],
                ..Default::default()
            };
            d.step(1.0 / 60.0);
            for card in d.standing() {
                assert!(!card.intersects(row(row_at)), "{card:?} on the row");
            }
            assert_eq!(!d.standing().is_empty(), seen, "to {to}");
            for _ in 0..30 {
                d.step(1.0 / 60.0);
            }
            assert_eq!(d.standing(), vec![at(to)]);
        }
    }

    /// D1096: a pill keeps its width while what it says changes (the owner: the others moved as the score grew).
    #[test]
    fn a_pill_keeps_its_width_as_its_words_change() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let w = |title: &str, says: &str, longest: &[&str]| {
                let longest: Vec<String> = longest.iter().map(|s| s.to_string()).collect();
                pill_size(ui.ctx(), title, says, &longest).x
            };
            let score = ["888,888  ·  100%"];
            let first = w("Score", "–", &score);
            for says in [
                "no input",
                "100  ·  7%",
                "16,100  ·  55%",
                "111,111  ·  11%",
                "999,900  ·  100%",
            ] {
                assert_eq!(w("Score", says, &score), first, "{says}");
            }
            let shapes = ["next F#m7", "next Position 12"];
            let first = w("Shapes", "", &shapes);
            for says in ["C", "F#m7", "next F#m7", "Position 12"] {
                assert_eq!(w("Shapes", says, &shapes), first, "{says}");
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn fold_state_round_trips_through_config() {
        let mut c = Config::default();
        // P54.21's and P47.1's keys are the score's
        assert_eq!(open_key(Page::Tab, "score"), "tab_full_score");
        assert_eq!(open_key(Page::Highway, "score"), "hw_full_score");
        assert!(
            !is_open(&c, Page::Tab, "score") && is_open(&c, Page::Highway, "score"),
            "a pill on the tab, open on the highway by default (D562)"
        );
        c.set("tab_full_score", true);
        assert!(
            is_open(&c, Page::Tab, "score"),
            "an old config's open score stays open"
        );
        c.set("tab_full_score", false);
        assert!(
            !is_open(&c, Page::Tab, "score"),
            "an old config's folded score stays folded"
        );
        assert!(is_open(&c, Page::Highway, "score"), "the pages are apart");
        set_open(&mut c, Page::Highway, "shapes", false);
        // through config.json on disk
        let dir = std::env::temp_dir().join(format!("qrs-dock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        c.path = dir.join("config.json");
        c.save().unwrap();
        let back = Config::load(&c.path);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!is_open(&back, Page::Highway, "shapes"));
        assert!(!is_open(&back, Page::Tab, "shapes"));
        assert!(!is_open(&back, Page::Tab, "score"));
    }
}
