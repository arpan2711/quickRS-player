//! Colour tokens: one material, light from the top left, one accent (port of rsplay/ui.py, REDESIGN.md "Round 2").
//! Four themes: Midnight (the default dark, a navy), Graphite (the first dark), Black (a near-black, P59) and Daylight
//! (light, orange accent). Each is one `Theme` in `THEMES`, in `ThemeName::ALL`'s order: a new theme is a name, a
//! palette and its picture (`assets/setup/theme-<key>.webp`); the pickers, the sidebar's pick and the shots follow.
//! `t()` is the current theme; `set_theme` switches it (and the caches drawn in the old colours are dropped).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use egui::Color32;

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// A dark theme's raised face: its material 5 % toward its light.
const fn lift(a: Color32, b: Color32) -> Color32 {
    const fn l(x: u8, y: u8) -> u8 {
        (x as f32 + (y as f32 - x as f32) * 0.05 + 0.5) as u8
    }
    c(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeName {
    Midnight,
    Graphite,
    Black,
    Daylight,
}

impl Theme {
    /// A rest on the tab and the staff: it reads (3:1 or better on the page and its current bar, played or not) and
    /// stays quieter than the notes. It was the stems' and bar lines' ink, 1.7:1 in Daylight and 2.2:1 in Midnight.
    pub fn rest_ink(&self, played: bool) -> Color32 {
        let k = match (self.dark, played) {
            (true, true) => 0.57,
            (true, false) => 0.68,
            (false, true) => 0.68,
            (false, false) => 0.82,
        };
        crate::raster::mix(self.screen, self.text_2, k)
    }
}

impl ThemeName {
    /// The order the pickers show them in and the sidebar's pick steps through them: the darks from blue to none, then
    /// the light one.
    pub const ALL: [ThemeName; 4] = [
        ThemeName::Midnight,
        ThemeName::Graphite,
        ThemeName::Black,
        ThemeName::Daylight,
    ];

    /// The config.json spelling.
    pub fn key(self) -> &'static str {
        match self {
            ThemeName::Midnight => "midnight",
            ThemeName::Graphite => "graphite",
            ThemeName::Black => "black",
            ThemeName::Daylight => "daylight",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeName::Midnight => "Midnight",
            ThemeName::Graphite => "Graphite",
            ThemeName::Black => "Black",
            ThemeName::Daylight => "Daylight",
        }
    }

    /// Unknown names fall back to Midnight (an older quickRS reading a newer config's "black" too).
    pub fn parse(s: &str) -> ThemeName {
        ThemeName::ALL
            .into_iter()
            .find(|n| n.key() == s)
            .unwrap_or(ThemeName::Midnight)
    }

    /// Its colours.
    pub fn palette(self) -> &'static Theme {
        &THEMES[self.index()]
    }

    /// Its place in `ALL` (and in `THEMES`).
    pub fn index(self) -> usize {
        ThemeName::ALL.iter().position(|n| *n == self).unwrap_or(0)
    }

    /// The theme after it in `ALL`, round again (the sidebar's pick).
    pub fn next(self) -> ThemeName {
        ThemeName::ALL[(self.index() + 1) % ThemeName::ALL.len()]
    }

    pub fn is_dark(self) -> bool {
        self.palette().dark
    }
}

/// Every colour of a theme, and its alphas.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub name: ThemeName,
    pub dark: bool,
    /// Its material has no hue (Graphite, Black): art made in Midnight's navy is shown grey (the transport's channel).
    pub neutral: bool,
    /// The glass rims' strength against the recipe's (D292): on a black page a shadow can't show, so the rim carries
    /// the edge.
    pub rim_k: f32,
    /// The one material; its face runs BASE_HI (top left) to BASE_LO.
    pub base: Color32,
    pub base_hi: Color32,
    pub base_lo: Color32,
    /// What stands up from the page: a raised pad's face (a card, a panel, a chosen pill).
    pub card: Color32,
    /// Readouts sit in a darker screen; SCREEN_HI is the current bar on it.
    pub screen: Color32,
    pub screen_hi: Color32,
    /// Light / dark shadows and the 1 px edge light.
    pub hilite: Color32,
    pub shade: Color32,
    pub rim: Color32,
    /// Main text, secondary, unselected options, captions.
    pub text: Color32,
    pub text_2: Color32,
    pub text_3: Color32,
    pub caption: Color32,
    /// Tab staff lines, bar lines, stems; centre ticks and grips.
    pub line: Color32,
    pub bar_line: Color32,
    pub rhythm: Color32,
    pub tick: Color32,
    /// List rows, seek sections, an empty star, grooves.
    pub divider: Color32,
    pub section: Color32,
    pub star_off: Color32,
    pub track: Color32,
    /// The unlit ticks around a knob; unlit gauge tracks and LEDs on a screen.
    pub knob_tick: Color32,
    pub unlit: Color32,
    /// The ONE accent: fills, cursor, lit notes.
    pub accent: Color32,
    pub accent_hi: Color32,
    pub accent_lo: Color32,
    /// The accent as text (darker in Daylight), and text on an accent fill.
    pub accent_ink: Color32,
    pub on_accent: Color32,
    /// Judged hit / late or early / miss: colour-blind-safe (P54.7, D240): late is a blue, so it can't be taken for a
    /// miss, and hit and miss differ in lightness as well as hue; the tab, staff and review add a shape too
    /// (`paint::judge_mark`).
    pub hit: Color32,
    pub late: Color32,
    pub miss: Color32,
    /// A warning that isn't a judgement (not saved, off tune, a middling accuracy): the orange late used to be.
    pub warn: Color32,
    pub key_white: Color32,
    pub key_black: Color32,
    /// The guitar neck.
    pub neck: Color32,
    pub nut: Color32,
    pub fret: Color32,
    pub wound: Color32,
    pub plain: Color32,
    pub inlay: Color32,
    /// The dimming behind a dialog, a dialog's drop shadow, a knob's shadow.
    pub scrim: Color32,
    pub drop: Color32,
    pub cast: Color32,
    /// A key's shadow colour.
    pub key_sh: Color32,
    pub hi_a: f32,
    pub sh_a: f32,
    pub scrim_a: f32,
    pub keysh_a: f32,
    pub glow_a: f32,
}

/// The selection bar's plum (D1100): the violet of its abalone key. No other plate, cursor, wash or judgement is near it.
pub const PLUM: Color32 = c(124, 72, 150);

/// The colours of the bar over a selection (D1100, owner: "a different color, so people can see it"; the x red).
#[derive(Clone, Copy, Debug)]
pub struct SelBar {
    pub plate: Color32,
    pub edge: Color32,
    pub glow: Color32,
    /// Its keys' floor.
    pub well: Color32,
    /// The x's floor and ink: a garnet, the transport's jewel, deeper than a missed note's red.
    pub exit: Color32,
    pub exit_ink: Color32,
}

pub fn sel_bar(th: &Theme) -> SelBar {
    let mix = crate::raster::mix;
    let glow = |a: f32| PLUM.gamma_multiply(a);
    if th.dark {
        let plate = mix(th.card, PLUM, 0.6);
        SelBar {
            plate,
            edge: mix(plate, c(200, 160, 225), 0.45),
            glow: glow(0.3),
            well: mix(plate, th.screen, 0.7),
            exit: mix(th.screen, th.miss, 0.6),
            exit_ink: th.text,
        }
    } else {
        let plate = mix(th.card, PLUM, 0.5);
        SelBar {
            plate,
            edge: mix(plate, PLUM, 0.5),
            glow: glow(0.14),
            well: mix(plate, Color32::WHITE, 0.6),
            exit: th.miss,
            exit_ink: Color32::WHITE,
        }
    }
}

/// WCAG contrast of two colours (the tests' check on inks and edges).
#[cfg(test)]
pub(crate) fn contrast(a: Color32, b: Color32) -> f64 {
    let lin = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let y = |c: Color32| 0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b());
    let (ya, yb) = (y(a), y(b));
    (ya.max(yb) + 0.05) / (ya.min(yb) + 0.05)
}

pub const MIDNIGHT: Theme = Theme {
    name: ThemeName::Midnight,
    dark: true,
    neutral: false,
    rim_k: 1.0,
    base: c(17, 31, 43),
    base_hi: c(21, 37, 52),
    base_lo: c(13, 25, 35),
    card: lift(c(17, 31, 43), c(140, 180, 230)),
    screen: c(10, 21, 30),
    screen_hi: c(18, 32, 44),
    hilite: c(140, 180, 230),
    shade: c(0, 4, 10),
    rim: c(160, 200, 240),
    text: c(231, 238, 246),
    text_2: c(178, 192, 207),
    text_3: c(160, 175, 191),
    caption: c(131, 148, 166),
    line: c(34, 49, 63),
    bar_line: c(61, 79, 97),
    rhythm: c(90, 107, 125),
    tick: c(77, 96, 115),
    divider: c(22, 35, 47),
    section: c(21, 36, 50),
    star_off: c(96, 114, 133),
    track: c(8, 18, 26),
    knob_tick: c(51, 71, 90),
    unlit: c(27, 42, 56),
    accent: c(242, 181, 60),
    accent_hi: c(248, 200, 98),
    accent_lo: c(226, 164, 43),
    accent_ink: c(242, 181, 60),
    on_accent: c(27, 29, 32),
    hit: c(80, 205, 140),
    late: c(100, 175, 255),
    miss: c(245, 95, 80),
    warn: c(240, 138, 75),
    key_white: c(223, 230, 238),
    key_black: c(15, 26, 36),
    neck: c(14, 24, 33),
    nut: c(216, 210, 196),
    fret: c(96, 112, 128),
    wound: c(185, 169, 138),
    plain: c(201, 204, 211),
    inlay: c(36, 52, 68),
    scrim: c(3, 8, 14),
    drop: c(0, 0, 0),
    cast: c(0, 4, 10),
    key_sh: c(0, 4, 10),
    hi_a: 0.07,
    sh_a: 0.7,
    scrim_a: 0.5,
    keysh_a: 0.55,
    glow_a: 0.3,
};

/// Graphite: a warm dark grey, an amp's covering by lamplight (R3 C2, D1049: it was a neutral blue-grey, Black at another
/// strength). The same steps between its layers as before; its quiet inks are lighter, so captions read on a card.
pub const GRAPHITE: Theme = Theme {
    name: ThemeName::Graphite,
    dark: true,
    neutral: true,
    rim_k: 1.0,
    base: c(46, 44, 42),
    base_hi: c(52, 50, 47),
    base_lo: c(41, 39, 37),
    card: lift(c(46, 44, 42), c(255, 244, 228)),
    screen: c(36, 34, 32),
    screen_hi: c(46, 44, 42),
    hilite: c(255, 255, 255),
    shade: c(0, 0, 0),
    rim: c(255, 255, 255),
    text: c(241, 238, 233),
    text_2: c(203, 197, 189),
    text_3: c(191, 185, 177),
    caption: c(172, 166, 157),
    line: c(68, 65, 61),
    bar_line: c(98, 93, 87),
    rhythm: c(121, 116, 109),
    tick: c(116, 111, 104),
    divider: c(49, 47, 44),
    section: c(54, 51, 48),
    star_off: c(122, 117, 110),
    track: c(30, 28, 26),
    knob_tick: c(96, 91, 85),
    unlit: c(58, 55, 51),
    accent: c(242, 181, 60),
    accent_hi: c(248, 200, 98),
    accent_lo: c(226, 164, 43),
    accent_ink: c(242, 181, 60),
    on_accent: c(27, 29, 32),
    hit: c(80, 205, 140),
    late: c(100, 175, 255),
    miss: c(245, 95, 80),
    warn: c(240, 138, 75),
    key_white: c(231, 227, 220),
    key_black: c(35, 33, 31),
    neck: c(41, 39, 37),
    nut: c(216, 210, 196),
    fret: c(118, 113, 106),
    wound: c(185, 169, 138),
    plain: c(201, 204, 211),
    inlay: c(67, 64, 60),
    scrim: c(17, 15, 13),
    drop: c(0, 0, 0),
    cast: c(0, 0, 0),
    key_sh: c(0, 0, 0),
    hi_a: 0.075,
    sh_a: 0.6,
    scrim_a: 0.5,
    keysh_a: 0.5,
    glow_a: 0.3,
};

/// Black (P59, owner 2026-12-17: "a completely black version"; softened the same day: "pitch black is too strong, a more
/// traditional black"): the page and material are #121214, the near-black of common dark modes, the readouts' screen a
/// step darker. Depth still reads mostly the way OLED dark modes do it: what stands up is lighter (a raised card is the material 5% toward `hilite`, #0D0D0D; glass is tinted
/// `base_hi`, a smoke), and the edges carry the rest (a stronger lip light `hi_a`, the glass rims by `rim_k`). Greys a
/// hair cool so they don't read brown beside the amber; text off-white (pure white blooms on black). The accent and the
/// judgements are the dark themes'.
pub const BLACK: Theme = Theme {
    name: ThemeName::Black,
    dark: true,
    neutral: true,
    rim_k: 1.15,
    base: c(18, 18, 20),
    base_hi: c(32, 32, 35),
    base_lo: c(13, 13, 15),
    card: lift(c(18, 18, 20), c(255, 255, 255)),
    screen: c(11, 11, 12),
    screen_hi: c(36, 37, 40),
    hilite: c(255, 255, 255),
    shade: c(0, 0, 0),
    rim: c(255, 255, 255),
    text: c(237, 238, 240),
    text_2: c(190, 193, 198),
    text_3: c(176, 179, 185),
    caption: c(160, 163, 170),
    line: c(54, 55, 59),
    bar_line: c(84, 86, 92),
    rhythm: c(112, 115, 121),
    tick: c(100, 103, 109),
    divider: c(38, 39, 42),
    section: c(32, 33, 36),
    star_off: c(104, 107, 113),
    track: c(28, 28, 31),
    knob_tick: c(74, 76, 81),
    unlit: c(42, 43, 46),
    accent: c(242, 181, 60),
    accent_hi: c(248, 200, 98),
    accent_lo: c(226, 164, 43),
    accent_ink: c(242, 181, 60),
    on_accent: c(18, 18, 20),
    hit: c(80, 205, 140),
    late: c(100, 175, 255),
    miss: c(245, 95, 80),
    warn: c(240, 138, 75),
    key_white: c(223, 226, 232),
    key_black: c(20, 20, 22),
    neck: c(20, 20, 22),
    nut: c(216, 210, 196),
    fret: c(92, 96, 104),
    wound: c(185, 169, 138),
    plain: c(201, 204, 211),
    inlay: c(56, 57, 62),
    scrim: c(6, 6, 7),
    drop: c(0, 0, 0),
    cast: c(0, 0, 0),
    key_sh: c(0, 0, 0),
    hi_a: 0.1,
    sh_a: 0.6,
    scrim_a: 0.62,
    keysh_a: 0.55,
    glow_a: 0.34,
};

/// Daylight (light surfaces, layered since P61 R2: D1030): a warm paper page, cards a clear step lighter than it
/// (1.19:1, Midnight's own step is 1.09), wells and screens a step darker (1.09 under the page, 1.30 under a card).
/// Every ink holds 4.5:1 on all three.
pub const DAYLIGHT: Theme = Theme {
    name: ThemeName::Daylight,
    dark: false,
    neutral: false,
    rim_k: 1.0,
    base: c(226, 220, 212),
    base_hi: c(233, 228, 220),
    base_lo: c(218, 212, 203),
    card: c(243, 239, 233),
    screen: c(218, 211, 202),
    screen_hi: c(233, 228, 219),
    hilite: c(255, 255, 255),
    shade: c(150, 130, 110),
    rim: c(255, 255, 255),
    text: c(44, 38, 33),
    text_2: c(70, 63, 56),
    text_3: c(90, 82, 74),
    caption: c(94, 86, 78),
    line: c(196, 187, 177),
    bar_line: c(166, 155, 144),
    rhythm: c(110, 101, 92),
    tick: c(132, 121, 110),
    divider: c(224, 217, 208),
    section: c(210, 203, 193),
    star_off: c(184, 174, 163),
    track: c(203, 195, 185),
    knob_tick: c(172, 161, 150),
    unlit: c(200, 191, 180),
    accent: c(242, 122, 26),
    accent_hi: c(248, 154, 69),
    accent_lo: c(224, 101, 12),
    accent_ink: c(142, 62, 0),
    on_accent: c(27, 29, 32),
    hit: c(0, 100, 66),
    late: c(18, 84, 170),
    miss: c(168, 38, 24),
    warn: c(134, 66, 0),
    key_white: c(251, 250, 249),
    key_black: c(58, 54, 51),
    neck: c(43, 38, 34),
    nut: c(216, 210, 196),
    fret: c(150, 140, 130),
    wound: c(185, 169, 138),
    plain: c(201, 204, 211),
    inlay: c(80, 72, 66),
    scrim: c(110, 95, 85),
    drop: c(110, 95, 85),
    cast: c(70, 50, 30),
    key_sh: c(60, 40, 20),
    hi_a: 0.95,
    sh_a: 0.55,
    scrim_a: 0.22,
    keysh_a: 0.3,
    glow_a: 0.3,
};

/// Paper (P54.22, D361): the tab exported as a PDF, black on white whatever the theme. Not one of the themes you can
/// pick (it isn't in `ThemeName::ALL`); only `printing` puts it on, for the export's own drawing.
pub const PRINT: Theme = Theme {
    name: ThemeName::Daylight,
    base: c(255, 255, 255),
    base_hi: c(255, 255, 255),
    base_lo: c(255, 255, 255),
    card: c(255, 255, 255),
    screen: c(255, 255, 255),
    screen_hi: c(255, 255, 255),
    hilite: c(255, 255, 255),
    rim: c(255, 255, 255),
    text: c(0, 0, 0),
    text_2: c(20, 20, 20),
    text_3: c(60, 60, 60),
    caption: c(80, 80, 80),
    line: c(150, 150, 150),
    bar_line: c(60, 60, 60),
    rhythm: c(30, 30, 30),
    tick: c(90, 90, 90),
    divider: c(170, 170, 170),
    section: c(235, 235, 235),
    accent: c(0, 0, 0),
    accent_hi: c(0, 0, 0),
    accent_lo: c(0, 0, 0),
    accent_ink: c(0, 0, 0),
    on_accent: c(255, 255, 255),
    hit: c(0, 0, 0),
    late: c(0, 0, 0),
    miss: c(0, 0, 0),
    warn: c(0, 0, 0),
    ..DAYLIGHT
};

/// `ThemeName::ALL`'s palettes in its order, then paper (a test checks the order).
static THEMES: [Theme; 5] = [MIDNIGHT, GRAPHITE, BLACK, DAYLIGHT, PRINT];
static CURRENT: AtomicUsize = AtomicUsize::new(0);
static GENERATION: AtomicUsize = AtomicUsize::new(0);
static STRING_COLORS: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// This thread is drawing on paper (`printing`). Per thread, so the screen and other threads (tests run in
    /// parallel) never see the paper colours (P54.13, D448: they were swapped in for the whole process).
    static PRINTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// This thread is drawing UI inside a unit's art (`in_art`): the dark theme's colours, in every theme.
    static IN_ART: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn printing_here() -> bool {
    PRINTING.with(|p| p.get())
}

/// The current theme (`PRINT` on a thread that's drawing on paper; the dark theme inside a unit's art).
#[inline]
pub fn t() -> &'static Theme {
    if printing_here() {
        return &THEMES[THEMES.len() - 1];
    }
    let cur = CURRENT.load(Ordering::Relaxed);
    // (a dark theme keeps its own colours in the art, Black too; a light one takes Midnight's, the default dark: P59)
    if !THEMES[cur].dark && IN_ART.with(|a| a.get()) {
        return &MIDNIGHT;
    }
    &THEMES[cur]
}

/// Draw `f` inside a unit's art (P57.31, D840): the art is one dark set in every theme (D-one-art-set), so the
/// controls drawn on it (a cab's mic sliders and chips, a face's side plate) take the dark theme's colours in Daylight
/// too, not the page's light ones. On this thread only, as it was after (also if `f` panics).
pub fn in_art<R>(f: impl FnOnce() -> R) -> R {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            IN_ART.with(|a| a.set(self.0));
        }
    }
    let _back = Back(IN_ART.with(|a| a.replace(true)));
    f()
}

pub fn set_theme(name: ThemeName) {
    let i = name.index();
    if CURRENT.swap(i, Ordering::Relaxed) != i {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

/// Draw `f` on paper (P54.22): the `PRINT` colours and no string colours, on this thread only, as they were after
/// (also if `f` panics). For the PDF export's drawing on the UI thread, between frames: the screen never sees it, and
/// since P54.13 (D448) neither does any other thread.
pub fn printing<R>(f: impl FnOnce() -> R) -> R {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            PRINTING.with(|p| p.set(self.0));
        }
    }
    let _back = Back(PRINTING.with(|p| p.replace(true)));
    f()
}

pub fn theme() -> ThemeName {
    t().name
}

pub fn is_dark() -> bool {
    t().dark
}

/// Something every cached drawing depends on changed (the text size: P54.7): caches drawn before are dropped.
pub fn invalidate() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// `generation`'s mark for what's drawn in a unit's art on a light theme (`in_art`).
pub const ART_BIT: usize = 1 << (usize::BITS - 2);

/// Whether this thread draws in a unit's art on a light theme now (`in_art`: the dark colours stand in).
pub fn dark_in_art() -> bool {
    !printing_here() && IN_ART.with(|a| a.get()) && !THEMES[CURRENT.load(Ordering::Relaxed)].dark
}

/// Bumped on every theme switch (caches drawn in the old colours compare it). On paper (`printing`) its top bit is
/// set, so what's cached in the paper colours is never taken for the screen's, nor the other way round.
pub fn generation() -> usize {
    let g = GENERATION.load(Ordering::Relaxed);
    if printing_here() {
        g | (1 << (usize::BITS - 1))
    } else if dark_in_art() {
        // (in a unit's art on a light theme: drawn in the dark colours, cached apart from the page's)
        g | ART_BIT
    } else {
        g
    }
}

/// RS string colours, low string first: E red, A yellow, D blue, G orange, B green, e purple; then a 7-string's low B,
/// teal, and an 8-string's low F#, silver (P62.18; `string_slot` says which a string takes).
pub const STRING_PALETTE: [Color32; 8] = [
    c(235, 60, 60),
    c(240, 205, 30),
    c(40, 140, 255),
    c(255, 140, 30),
    c(50, 200, 80),
    c(190, 90, 255),
    c(20, 200, 185),
    c(165, 176, 192),
];

/// Which of the string colours (`STRING_PALETTE`, the highway's) string `s` of `n` takes, low string first (P62.18). Up
/// to six strings: its own number. A 7- or 8-string guitar's top six are the usual E A D G B e in their usual colours,
/// and the strings under them take the 7th and 8th.
pub fn string_slot(s: usize, n: usize) -> usize {
    let extra = n.clamp(6, 8) - 6;
    if s < extra {
        5 + extra - s
    } else {
        (s - extra).min(5)
    }
}

/// String colours are optional (Settings > Display), off by default.
pub fn set_string_colors(on: bool) {
    STRING_COLORS.store(on, Ordering::Relaxed);
}

pub fn string_colors_on() -> bool {
    !printing_here() && STRING_COLORS.load(Ordering::Relaxed)
}

/// The colour of string `string` of `n`: its RS colour when they're on, else the neutral caption grey.
pub fn string_color(string: usize, n: usize) -> Color32 {
    if string_colors_on() {
        STRING_PALETTE[string_slot(string, n)]
    } else {
        t().caption
    }
}

/// The colour that marks a note to play on this string: its string colour, or the accent when colours are off
/// (the neutral grey wouldn't stand out).
pub fn string_highlight(string: usize, n: usize) -> Color32 {
    if string_colors_on() {
        STRING_PALETTE[string_slot(string, n)]
    } else {
        t().accent
    }
}

/// hit / late / early / miss
pub fn judge_color(kind: &str) -> Color32 {
    let th = t();
    match kind {
        "hit" => th.hit,
        "late" | "early" => th.late,
        _ => th.miss,
    }
}

pub fn fmt_time(t: f64) -> String {
    let t = t.max(0.0) as i64;
    format!("{}:{:02}", t / 60, t % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lin(c: u8) -> f64 {
        let c = c as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn unlin(c: f64) -> f64 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.0031308 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    }

    /// CIE Lab of an sRGB colour, after Machado et al.'s simulation `m` (None: as seen).
    fn lab(c: Color32, m: Option<[[f64; 3]; 3]>) -> [f64; 3] {
        let mut l = [lin(c.r()), lin(c.g()), lin(c.b())];
        if let Some(m) = m {
            let s: Vec<f64> = (0..3)
                .map(|i| unlin((0..3).map(|j| m[i][j] * l[j]).sum::<f64>()))
                .collect();
            l = [
                lin((s[0] * 255.0) as u8),
                lin((s[1] * 255.0) as u8),
                lin((s[2] * 255.0) as u8),
            ];
        }
        let [r, g, b] = l;
        let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
        let f = |t: f64| {
            if t > 0.008856 {
                t.cbrt()
            } else {
                7.787 * t + 16.0 / 116.0
            }
        };
        [116.0 * f(y) - 16.0, 500.0 * (f(x) - f(y)), 200.0 * (f(y) - f(z))]
    }

    fn de(a: Color32, b: Color32, m: Option<[[f64; 3]; 3]>) -> f64 {
        let (a, b) = (lab(a, m), lab(b, m));
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    }

    /// P54.7 (D240): hit, late and miss stay apart for the two common colour blindnesses (Machado, full strength),
    /// late most of all (it was one tan with miss); the shapes carry the rest.
    /// D1100: the selection bar's keys read on its plum in every theme, the x is red, and the plate stands out from the
    /// tab's screen and every card.
    #[test]
    fn the_selection_bar_reads_and_its_x_is_red() {
        for th in [&MIDNIGHT, &GRAPHITE, &BLACK, &DAYLIGHT] {
            let b = sel_bar(th);
            for (what, ink, on) in [
                ("label", th.text_2, b.well),
                ("key cap", th.caption, b.well),
                ("x", b.exit_ink, b.exit),
            ] {
                let k = contrast(ink, on);
                assert!(k >= 4.5, "{:?} {what}: {k:.2}", th.name);
            }
            let x = b.exit;
            assert!(x.r() as i32 > 2 * x.g().max(x.b()) as i32, "{:?}: {x:?}", th.name);
            for other in [th.card, th.screen, th.base] {
                let d = |a: u8, b: u8| (a as i32 - b as i32).abs();
                let far = d(b.plate.r(), other.r()) + d(b.plate.g(), other.g()) + d(b.plate.b(), other.b());
                assert!(far >= 90, "{:?}: plate {:?} near {other:?}", th.name, b.plate);
            }
        }
    }

    #[test]
    fn judgements_stay_apart_for_colour_blind_eyes() {
        const DEUTAN: [[f64; 3]; 3] = [
            [0.367322, 0.860646, -0.227968],
            [0.280085, 0.672501, 0.047413],
            [-0.011820, 0.042940, 0.968881],
        ];
        const PROTAN: [[f64; 3]; 3] = [
            [0.152286, 1.052583, -0.204868],
            [0.114503, 0.786281, 0.099216],
            [-0.003882, -0.048116, 1.051998],
        ];
        for th in ThemeName::ALL.map(|n| *n.palette()) {
            for m in [None, Some(DEUTAN), Some(PROTAN)] {
                assert!(de(th.late, th.miss, m) > 50.0, "{:?} late/miss", th.name);
                assert!(de(th.hit, th.late, m) > 50.0, "{:?} hit/late", th.name);
                assert!(de(th.hit, th.miss, m) > 15.0, "{:?} hit/miss", th.name);
            }
        }
    }

    /// Each theme's palette sits at its name's place, every name parses back, and the pick goes round all of them.
    #[test]
    fn every_theme_has_its_palette_and_key() {
        for (i, n) in ThemeName::ALL.into_iter().enumerate() {
            assert_eq!(THEMES[i].name, n);
            assert_eq!(n.palette().name, n);
            assert_eq!(ThemeName::parse(n.key()), n);
            assert_eq!(n.index(), i);
        }
        let mut n = ThemeName::Midnight;
        let mut seen = vec![];
        for _ in 0..ThemeName::ALL.len() {
            seen.push(n);
            n = n.next();
        }
        assert_eq!(n, ThemeName::Midnight);
        assert_eq!(seen, ThemeName::ALL.to_vec());
        assert_eq!(ThemeName::parse("no such"), ThemeName::Midnight);
        assert_eq!(ThemeName::parse("black"), ThemeName::Black);
    }

    /// The text inks are readable on the page and on a raised card in every theme: main text AAA (7:1), the rest AA
    /// (4.5:1), the accent as text too.
    #[test]
    fn text_contrast_in_every_theme() {
        for n in ThemeName::ALL {
            let th = n.palette();
            // (AA whole on a raised card, a screen and the light end of the page's face too)
            let near = 4.5;
            for (bg, aa) in [
                (th.base, 4.5),
                (th.card, near),
                (th.screen, near),
                (th.base_hi, near),
            ] {
                assert!(
                    contrast(th.text, bg) >= 7.0,
                    "{n:?} text {:.1}",
                    contrast(th.text, bg)
                );
                for (what, ink) in [
                    ("text_2", th.text_2),
                    ("text_3", th.text_3),
                    ("caption", th.caption),
                    ("accent_ink", th.accent_ink),
                ] {
                    assert!(contrast(ink, bg) >= aa, "{n:?} {what} {:.2}", contrast(ink, bg));
                }
            }
        }
    }

    /// Daylight's layers can be told apart (P61 R2, A3: page on card was 1.01:1), and its judgement and warning inks
    /// read as words on all of them.
    #[test]
    fn daylight_has_layers_and_its_inks_read_on_them() {
        let th = ThemeName::Daylight.palette();
        assert!(
            contrast(th.card, th.base) >= 1.15,
            "{:.2}",
            contrast(th.card, th.base)
        );
        assert!(contrast(th.card, th.screen) >= 1.25);
        assert!(contrast(th.base, th.screen) >= 1.07);
        assert!(contrast(th.card, th.base_hi) >= 1.07, "a card on a dialog");
        for (what, ink) in [
            ("hit", th.hit),
            ("late", th.late),
            ("miss", th.miss),
            ("warn", th.warn),
        ] {
            for bg in [th.base, th.card, th.screen, th.base_hi] {
                assert!(contrast(ink, bg) >= 4.5, "{what} {:.2}", contrast(ink, bg));
            }
        }
    }

    /// A rest reads in every theme and doesn't compete with the notes.
    #[test]
    fn rests_read_and_stay_quieter_than_notes() {
        for th in ThemeName::ALL.map(|n| *n.palette()) {
            for bg in [th.screen, th.screen_hi] {
                let (played, ahead) = (contrast(th.rest_ink(true), bg), contrast(th.rest_ink(false), bg));
                assert!(played >= 3.0, "{:?} {played:.2}", th.name);
                assert!(ahead >= 4.0 && ahead > played, "{:?} {ahead:.2}", th.name);
                assert!(ahead < 0.6 * contrast(th.text, bg), "{:?} {ahead:.2}", th.name);
            }
        }
    }

    /// Daylight's second ink and captions on everything words sit on (R2's added item).
    #[test]
    fn daylights_quiet_inks_read_on_every_surface() {
        let th = ThemeName::Daylight.palette();
        let all = [
            ("page", th.base),
            ("page light", th.base_hi),
            ("page dark", th.base_lo),
            ("card", th.card),
            ("well", th.screen),
            ("current bar", th.screen_hi),
            ("section", th.section),
            ("groove", th.track),
            ("divider", th.divider),
        ];
        for (what, bg) in all {
            assert!(
                contrast(th.text_2, bg) >= 4.5,
                "{what} {:.2}",
                contrast(th.text_2, bg)
            );
        }
        for (what, bg) in &all[..6] {
            assert!(
                contrast(th.caption, *bg) >= 4.5,
                "{what} {:.2}",
                contrast(th.caption, *bg)
            );
        }
    }

    /// Black is a traditional near-black (not #000, owner): darker than Graphite, the readouts darker still, what
    /// stands up is lighter, and its greys step up evenly; its inks clear AAA (7:1) where the other dark themes clear AA.
    #[test]
    fn black_is_near_black() {
        let th = ThemeName::Black.palette();
        assert_ne!(th.base, Color32::BLACK);
        assert!(th.base.r() <= 24 && th.base.r() < ThemeName::Graphite.palette().base.r());
        assert!(th.screen.r() < th.base.r());
        assert!(th.dark && th.neutral);
        let l = |c: Color32| 0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b());
        assert!(l(th.base_hi) > l(th.base));
        assert!(l(th.track) > l(th.base));
        // the tab's lines: staff under bar lines under the rhythm
        assert!(l(th.line) < l(th.bar_line) && l(th.bar_line) < l(th.rhythm));
        assert!(l(th.divider) < l(th.line));
        for ink in [th.text, th.text_2, th.text_3, th.caption, th.accent_ink] {
            assert!(contrast(ink, th.base) >= 7.0, "{ink:?}");
        }
    }

    /// Inside a unit's art (D840) a light theme takes Midnight's colours; a dark one, Black too, keeps its own.
    #[test]
    fn art_is_dark_in_every_theme() {
        let _lock = crate::raster::THEME_LOCK.lock();
        for n in ThemeName::ALL {
            set_theme(n);
            let inside = in_art(|| t().name);
            assert_eq!(inside, if n.is_dark() { n } else { ThemeName::Midnight });
            assert!(in_art(|| t().dark));
        }
        set_theme(ThemeName::Midnight);
    }
}
