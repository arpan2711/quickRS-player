//! Fonts and text: Manrope (bundled, SIL OFL) at weights 500 / 600 / 700 / 800 (and the amp room's two, P63.3), sized in points (= the Python
//! app's scale-1 pixels; egui's font size is the em, as pygame's), letter-spaced small caps, ellipsis and word
//! wrapping. Port of the text half of rsplay/ui.py. A character Manrope lacks (★ ✓ ♪ ♭ ♯ ▶ ...) is drawn in Segoe UI
//! Symbol, that character only (D931; the Python app switched the whole line). A line with no words of Manrope's (an
//! icon on its own) is all the symbol font's. (The system's font, not bundled; without it, egui's own fill the gaps.)

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use crate::pyfont;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Galley, Painter, Pos2, Rect,
};

pub const CAPS_TRACK: f32 = 0.08;

const MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Manrope-Medium.ttf");
const SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Manrope-SemiBold.ttf");
const BOLD: &[u8] = include_bytes!("../../../assets/fonts/Manrope-Bold.ttf");
const EXTRABOLD: &[u8] = include_bytes!("../../../assets/fonts/Manrope-ExtraBold.ttf");
/// Bravura (Steinberg, SIL OFL 1.1, assets/fonts/Bravura-OFL.txt): the SMuFL music symbols for the staff (D181), cut
/// to the 38 glyphs staff.rs draws and renamed "quickRS Music", as "Bravura" is a Reserved Font Name (P54.4, D211).
const BRAVURA: &[u8] = include_bytes!("../../../assets/fonts/quickRS-Music.otf");
/// The amp room's two (P63.3; SIL OFL 1.1, assets/fonts/room-fonts-OFL.txt): Barlow Semi Condensed SemiBold for its
/// engraved captions, IBM Plex Mono Medium for its numbers. Asked for as a weight (`CAPTION`, `MONO`).
const BARLOW: &[u8] = include_bytes!("../../../assets/fonts/BarlowSemiCondensed-SemiBold.ttf");
const PLEX: &[u8] = include_bytes!("../../../assets/fonts/IBMPlexMono-Medium.ttf");

/// The amp room's caption face, as a `Style`'s weight: `Style::new(11.5, CAPTION, c).tracked(0.13)`, in capitals.
pub const CAPTION: u16 = 1600;
/// The amp room's face for numbers, as a `Style`'s weight.
pub const MONO: u16 = 1500;

/// The music font (SMuFL code points; its em is four staff spaces), at `size` points.
pub fn music(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("music".into()))
}

/// Install Manrope as egui's fonts (call once at start). The proportional family is Manrope Medium.
pub fn install(ctx: &egui::Context) {
    MOVED.with_borrow_mut(|c| c.clear()); // (new fonts: every galley made again)
    ATLAS.set(None);
    let mut defs = FontDefinitions::default();
    let fallbacks: Vec<String> = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (w, bytes) in [
        (500u16, MEDIUM),
        (600, SEMIBOLD),
        (700, BOLD),
        (800, EXTRABOLD),
        (MONO, PLEX),
        (CAPTION, BARLOW),
    ] {
        let name = format!("manrope-{w}");
        defs.font_data.insert(
            name.clone(),
            Arc::new(FontData::from_static(bytes).tweak(as_pygame(false))),
        );
        let mut list = vec![name];
        list.extend(fallbacks.iter().cloned());
        defs.families.insert(family(w), list);
    }
    if let Some(p) = defs.families.get_mut(&FontFamily::Proportional) {
        p.insert(0, "manrope-500".into());
    }
    defs.font_data
        .insert("bravura".into(), Arc::new(FontData::from_static(BRAVURA)));
    defs.families
        .insert(FontFamily::Name("music".into()), vec!["bravura".into()]);
    // the system's symbol font: Segoe UI Symbol on Windows, Apple Symbols on a Mac (it had none, so ⌘ and the like
    // had no glyph, P51.1), DejaVu Sans on Linux
    let windows_fonts =
        std::path::PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()))
            .join("Fonts");
    let symbol_fonts = [
        windows_fonts.join("seguisym.ttf"),
        "/System/Library/Fonts/Apple Symbols.ttf".into(),
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into(),
        "/usr/share/fonts/TTF/DejaVuSans.ttf".into(),
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf".into(),
    ];
    if let Some(bytes) = symbol_fonts.iter().find_map(|f| std::fs::read(f).ok()) {
        let leaked: &'static [u8] = Box::leak(bytes.clone().into_boxed_slice());
        if let Some(f) = pyfont::Face::new(leaked) {
            let _ = SYMBOL_FACE.set(f);
        }
        if let Some((asc, desc, upem)) = hhea(&bytes) {
            SYMBOL.store(
                ((upem as u64) << 32) | ((asc as u64) << 16) | desc as u64,
                Ordering::Relaxed,
            );
        }
        defs.font_data.insert(
            "segoe-symbol".into(),
            Arc::new(FontData::from_owned(bytes).tweak(as_pygame(true))),
        );
        let mut list = vec!["segoe-symbol".to_string()];
        list.extend(fallbacks.iter().cloned());
        defs.families.insert(FontFamily::Name("symbol".into()), list);
    }
    #[allow(clippy::disallowed_methods)]
    ctx.set_fonts(defs);
}

/// Glyphs drawn as FreeType draws them for pygame: each on a whole pixel (no subpixel positions; `pyfont` moves
/// them onto pygame's pixels), Manrope unhinted (it has no glyph instructions, so FreeType draws its outlines as
/// they are), a hinted font (Segoe UI Symbol) hinted.
fn as_pygame(hinted: bool) -> egui::FontTweak {
    egui::FontTweak {
        hinting: Some(hinted),
        subpixel_binning: Some(false),
        ..Default::default()
    }
}

/// Segoe UI Symbol's (units per em, ascender, -descender), packed; 0 when it isn't installed.
static SYMBOL: AtomicU64 = AtomicU64::new(0);

/// A font file's hhea ascender, -descender and its units per em.
fn hhea(b: &[u8]) -> Option<(u16, u16, u16)> {
    let u16_at = |o: usize| b.get(o..o + 2).map(|x| u16::from_be_bytes([x[0], x[1]]));
    let n = u16_at(4)? as usize;
    let (mut head, mut hh) = (None, None);
    for i in 0..n {
        let r = 12 + 16 * i;
        let tag = b.get(r..r + 4)?;
        let off = u32::from_be_bytes(b.get(r + 8..r + 12)?.try_into().ok()?) as usize;
        match tag {
            b"head" => head = Some(off),
            b"hhea" => hh = Some(off),
            _ => {}
        }
    }
    let (head, hh) = (head?, hh?);
    let asc = u16_at(hh + 4)? as i16;
    let desc = u16_at(hh + 6)? as i16;
    Some((asc.max(0) as u16, (-desc).max(0) as u16, u16_at(head + 18)?))
}

/// A line cut where its font changes (D931): (byte range, drawn in Segoe UI Symbol). Only the characters Manrope
/// lacks (by its character map: every weight has the same) take the symbol font; a line with nothing else to show
/// but spaces is all symbols, so an icon and the gap beside it stay as they were.
fn runs(text: &str) -> Vec<(std::ops::Range<usize>, bool)> {
    let whole = |symbol| vec![(0..text.len(), symbol)];
    if text.is_ascii() || SYMBOL.load(Ordering::Relaxed) == 0 {
        return whole(false);
    }
    let m = face(500);
    let (mut ours, mut theirs) = (false, false);
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        if m.has(c) {
            ours = true;
        } else {
            theirs = true;
        }
    }
    if !theirs || !ours {
        return whole(theirs);
    }
    let mut out: Vec<(std::ops::Range<usize>, bool)> = Vec::new();
    for (i, c) in text.char_indices() {
        let symbol = !c.is_whitespace() && !m.has(c);
        let end = i + c.len_utf8();
        match out.last_mut() {
            Some((r, s)) if *s == symbol => r.end = end,
            _ => out.push((i..end, symbol)),
        }
    }
    out
}

/// The nearest bundled weight (or one of the room's two faces, which are asked for as weights).
pub fn snap_weight(w: u16) -> u16 {
    match w {
        0..=549 => 500,
        550..=649 => 600,
        650..=749 => 700,
        750..=1499 => 800,
        1500..=1599 => MONO,
        _ => CAPTION,
    }
}

pub fn family(weight: u16) -> FontFamily {
    FontFamily::Name(format!("w{}", snap_weight(weight)).into())
}

pub fn font(size: f32, weight: u16) -> FontId {
    FontId::new(size.max(1.0), family(weight))
}

/// The text size setting (Settings › Display, config.json `text_size`, a percent: 100 = the look as it was; P54.7,
/// D241). It scales text only, not the layout around it.
static TEXT_PCT: AtomicU32 = AtomicU32::new(100);
thread_local! {
    /// Inside `fixed`: lettering that is part of a picture (pedal and amp faces, the tuner's dial, the note widget)
    /// keeps the size it was drawn for. Per thread, as drawing is: process-wide, a face drawn on one thread changed
    /// another's text between laying it out and checking it (a flaky test, P61).
    static FIXED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Inside `steady`: readouts get digits of equal width.
    static STEADY: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// While it lives, readouts (a line of figures and units) drawn or measured here have digits of equal width (D935,
/// D978): for numbers that change while watched (the score, a clock, a tuner, a meter, a speed being turned) or
/// stand in a column. Everything else keeps the font's own spacing.
#[must_use]
pub fn steady() -> Steady {
    STEADY.set(STEADY.get() + 1);
    Steady(std::marker::PhantomData)
}

/// The guard `steady` returns.
pub struct Steady(std::marker::PhantomData<*const ()>);

impl Drop for Steady {
    fn drop(&mut self) {
        STEADY.set(STEADY.get() - 1);
    }
}

/// The text sizes Settings › Display offers, in percent.
pub const TEXT_SIZES: [u32; 3] = [100, 112, 125];
/// The smallest text in whole pixels (D241): 10, where the Python app's was 8 (at 1366 x 768 its 9 pt captions
/// came out at 8 px). `fixed` lettering keeps 8.
pub const FLOOR_PX: f64 = 10.0;
/// How much of the text size setting the floor follows.
const FLOOR_GROWS: f64 = 0.8;

/// Set the text size (a percent; snapped to one of `TEXT_SIZES`).
pub fn set_text_size(pct: u32) {
    let pct = nearest_size(pct);
    if TEXT_PCT.swap(pct, Ordering::Relaxed) != pct {
        crate::theme::invalidate();
    }
}

/// The offered size nearest `pct`.
fn nearest_size(pct: u32) -> u32 {
    TEXT_SIZES
        .iter()
        .copied()
        .min_by_key(|&p| p.abs_diff(pct))
        .unwrap_or(100)
}

/// A font's whole pixels: `size` points at window scale `s`, times the text size `k`, at least `floor`. The text size
/// is for reading: it applies in full up to 16 pt and fades out by 28 pt, so headlines and big numbers (already
/// large, and set in boxes made for them) keep their size.
fn font_pixels(size: f32, s: f64, k: f64, floor: f64) -> f64 {
    let fade = ((28.0 - size as f64) / 12.0).clamp(0.0, 1.0);
    // (the floor grows with the text size: in a small window every caption sits on it, and "larger text" left them
    // exactly as they were: 10 px at 100%, 11 at 112, 12 at 125, D1053)
    let floor = (floor * (1.0 + (k - 1.0) * FLOOR_GROWS)).round();
    let k = 1.0 + (k - 1.0) * fade;
    (size as f64 * s * k).floor().max(floor)
}

pub fn text_size() -> u32 {
    TEXT_PCT.load(Ordering::Relaxed)
}

/// Draw `f` with text at the sizes it asks for: no text size setting, the old 8 px floor (art's own lettering).
pub fn fixed<R>(f: impl FnOnce() -> R) -> R {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            FIXED.set(FIXED.get() - 1);
        }
    }
    FIXED.set(FIXED.get() + 1);
    let _g = Guard;
    f()
}

/// (text size, floor in pixels) for text drawn now.
fn sizing() -> (f64, f64) {
    if FIXED.get() > 0 {
        (1.0, 8.0)
    } else {
        (TEXT_PCT.load(Ordering::Relaxed) as f64 / 100.0, FLOOR_PX)
    }
}

/// A font size as the Python app makes it: whole pixels, rounded down, at least 8 (`ui.Fonts.px`:
/// `max(8, int(size * scale))`), as points at `ppp` (so egui draws exactly that many pixels). Text drawn at
/// another scale than the window's (the note widget's window) rounds the same way at its own. The text size setting
/// multiplies it, and the floor is `FLOOR_PX` (D241), except in `fixed` lettering.
pub fn quantize(size: f32, ppp: f32) -> f32 {
    let s = crate::units::scale();
    let s = if s > 0.0 && (s as f32 - ppp).abs() < 1e-4 {
        s
    } else {
        ppp as f64
    };
    let (k, floor) = sizing();
    (font_pixels(size, s, k, floor) / ppp as f64) as f32
}

/// How a piece of text looks.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub size: f32,
    pub weight: u16,
    pub color: Color32,
    /// Letter spacing in ems.
    pub track: f32,
}

impl Style {
    pub fn new(size: f32, weight: u16, color: Color32) -> Style {
        Style {
            size,
            weight,
            color,
            track: 0.0,
        }
    }

    /// A chip's words (the player's mode chips and HUD pills, Settings' readouts): 12 px, extra bold. One style for
    /// every chip (P54.13: there were three copies).
    pub fn chip(color: Color32) -> Style {
        Style::new(12.0, 800, color)
    }

    /// A small-caps heading: extra bold, letter-spaced.
    pub fn caps(size: f32, color: Color32) -> Style {
        Style {
            size,
            weight: 800,
            color,
            track: CAPS_TRACK,
        }
    }

    pub fn tracked(mut self, track: f32) -> Style {
        self.track = track;
        self
    }
}

fn format(st: Style, ppp: f32, symbol: bool) -> TextFormat {
    let size = quantize(st.size, ppp).max(1.0);
    TextFormat {
        font_id: if symbol {
            FontId::new(size, FontFamily::Name("symbol".into()))
        } else {
            font(size, st.weight)
        },
        color: st.color,
        ..Default::default()
    }
}

/// One line in one style (tracked text is placed glyph by glyph by `draw`, so the job has no letter spacing).
pub fn job(text: &str, st: Style, ppp: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (r, symbol) in runs(text) {
        job.append(&text[r], 0.0, format(st, ppp, symbol));
    }
    job.wrap.max_width = f32::INFINITY;
    job
}

pub fn galley(ctx: &egui::Context, text: &str, st: Style) -> Arc<Galley> {
    let ppp = ctx.pixels_per_point();
    ctx.fonts_mut(|f| f.layout_job(job(text, st, ppp)))
}

// -- the Python app's text boxes (pygame / SDL_ttf) ---------------------------------------------------------
// pygame draws a line of text as a surface, laid out by SDL_ttf (`pyfont`): as tall as the font (or its ink), as wide
// as the shaped line in whole pixels, each glyph on a whole pixel, and places it by an anchor with whole-pixel
// arithmetic (`Rect` truncates, a centre is `x - w // 2`). Text here goes in the same box with each glyph where
// pygame puts it (egui's glyphs, moved onto pygame's pixels).

/// The font's size in whole pixels at this scale.
fn font_px(st: Style, ppp: f32) -> f64 {
    (quantize(st.size, ppp) as f64 * ppp as f64).round()
}

fn faces() -> &'static [pyfont::Face; 6] {
    static F: OnceLock<[pyfont::Face; 6]> = OnceLock::new();
    F.get_or_init(|| {
        [MEDIUM, SEMIBOLD, BOLD, EXTRABOLD, PLEX, BARLOW].map(|b| pyfont::Face::new(b).expect("bundled font"))
    })
}

fn face(weight: u16) -> &'static pyfont::Face {
    &faces()[match snap_weight(weight) {
        500 => 0,
        600 => 1,
        700 => 2,
        800 => 3,
        MONO => 4,
        _ => 5,
    }]
}

/// Segoe UI Symbol, when installed.
static SYMBOL_FACE: OnceLock<pyfont::Face> = OnceLock::new();

/// A readout: a line of figures and, at most, their units (a score, a time, a tempo, a percent, a level in dB), drawn
/// inside `steady`. Its digits are all one width (D935). Lettering in pictures keeps its own.
fn readout(text: &str) -> bool {
    const UNITS: [&str; 7] = ["dB", "BPM", "bpm", "ms", "s", "x", "Hz"];
    STEADY.get() > 0
        && FIXED.get() == 0
        && text.bytes().any(|b| b.is_ascii_digit())
        && text
            .split(|c: char| !c.is_alphabetic())
            .all(|w| w.is_empty() || UNITS.contains(&w))
}

/// A line as pygame lays it out (cached; letter-spaced text glyph by glyph, as `ui.Fonts.render` with `track`).
fn py_line(ctx: &egui::Context, text: &str, st: Style) -> Arc<pyfont::Line> {
    let px = font_px(st, ctx.pixels_per_point()) as i32;
    let steady = readout(text);
    let key = (
        text_hash(text),
        snap_weight(st.weight),
        px,
        st.track.to_bits(),
        steady,
    );
    if let Some(l) = PY_LINES.with_borrow_mut(|c| c.get(&key, text)) {
        return l;
    }
    let runs = runs(text);
    let pick = |symbol: bool| match SYMBOL_FACE.get() {
        Some(sym) if symbol => (sym, st.weight >= 700),
        _ => (face(st.weight), false),
    };
    let line = if tracked(text, st) {
        // each glyph rendered alone and blitted at int(x); advances are the glyphs' own, unkerned
        let gap = st.track as f64 * px as f64;
        let (mut x, mut adv, mut glyphs, mut n) = (0.0f64, 0.0f64, Vec::new(), 0usize);
        let mut buf = [0u8; 4];
        for (i, (at, c)) in text.char_indices().enumerate() {
            let (f, bold) = pick(runs.iter().any(|(r, s)| *s && r.contains(&at)));
            let one = f.layout(c.encode_utf8(&mut buf), px, bold);
            if let Some(&(_, o)) = one.glyphs.first() {
                glyphs.push((i, x.trunc() as i32 + o));
            }
            let mut a = f.advance_px(c, px, bold) as f64;
            if c == ' ' {
                // (a word gap takes the tracking too, in whole pixels: D930, D978)
                a = (a + gap).ceil() - gap;
            }
            x += a + gap;
            adv += a;
            n += 1;
        }
        // (the box is the first run's font's: an all-symbol line its symbol font's, any other Manrope's)
        let (f, _) = pick(runs.iter().all(|r| r.1));
        let (asc, _, h) = f.metrics(px);
        pyfont::Line {
            w: ((adv + gap * (n as f64 - 1.0) + 0.5).trunc() as i32 + 1).max(1),
            h,
            base: asc,
            glyphs,
        }
    } else if let [(_, symbol)] = runs[..] {
        let (f, bold) = pick(symbol);
        f.layout_digits(text, px, bold, steady && !symbol)
    } else {
        // several fonts: each run laid out in its own, one after another; the box's height and baseline are
        // Manrope's, so the line sits as its neighbours do
        let mut line = pyfont::Line::default();
        let mut chars = 0;
        for (r, symbol) in &runs {
            let (f, bold) = pick(*symbol);
            let one = f.layout_digits(&text[r.clone()], px, bold, steady && !symbol);
            line.glyphs
                .extend(one.glyphs.iter().map(|&(c, x)| (chars + c, line.w + x)));
            line.w += one.w;
            chars += text[r.clone()].chars().count();
            if !symbol {
                line.h = line.h.max(one.h);
                line.base = line.base.max(one.base);
            }
        }
        line
    };
    let line = Arc::new(line);
    PY_LINES.with_borrow_mut(|c| c.put(key, text, line.clone()));
    line
}

// -- the text caches (P54.39f, D631) ----------------------------------------------------------------------------
// Both caches are the app's own and authoritative: a hit costs a hash and no allocation or lock (per thread: drawing
// is single-threaded, P54.13c). egui's galley cache can't be trusted to keep anything: every egui pass flushes the
// galleys the previous pass didn't use, and the note widget's window is a second pass each frame.

/// How many lines each cache keeps; past it the least recently used half goes (not all at once: a long song's
/// lyric syllables could pass it, and then every line would be laid out again in one frame).
const TEXT_CACHE: usize = 6000;

fn text_hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// A cache keyed by the text's hash and its style; each entry keeps its text (a hash collision is a miss) and when
/// it was last used.
struct TextCache<K, V> {
    map: HashMap<K, (Box<str>, V, u64)>,
    tick: u64,
    cap: usize,
}

impl<K: std::hash::Hash + Eq + Copy, V: Clone> TextCache<K, V> {
    fn new(cap: usize) -> Self {
        TextCache {
            map: HashMap::new(),
            tick: 0,
            cap,
        }
    }

    fn get(&mut self, key: &K, text: &str) -> Option<V> {
        self.tick += 1;
        let tick = self.tick;
        let (t, v, used) = self.map.get_mut(key)?;
        if &**t != text {
            return None;
        }
        *used = tick;
        Some(v.clone())
    }

    fn put(&mut self, key: K, text: &str, v: V) {
        if self.map.len() >= self.cap {
            // the least recently used half goes (the newest `cap / 2` uses stay)
            let mut ticks: Vec<u64> = self.map.values().map(|e| e.2).collect();
            let keep = self.cap / 2;
            let cut = ticks.len() - keep;
            let (_, &mut nth, _) = ticks.select_nth_unstable(cut);
            self.map.retain(|_, e| e.2 >= nth);
        }
        self.tick += 1;
        self.map.insert(key, (text.into(), v, self.tick));
    }

    fn clear(&mut self) {
        self.map.clear();
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.map.len()
    }
}

type LineKey = (u64, u16, i32, u32, bool);
type MovedKey = (u64, u16, u32, u32, u32, bool);

thread_local! {
    static PY_LINES: std::cell::RefCell<TextCache<LineKey, Arc<pyfont::Line>>> =
        std::cell::RefCell::new(TextCache::new(TEXT_CACHE));
    static MOVED: std::cell::RefCell<TextCache<MovedKey, Arc<Galley>>> =
        std::cell::RefCell::new(TextCache::new(TEXT_CACHE));
    /// egui's font atlas as the moved galleys were made against it.
    static ATLAS: std::cell::Cell<Option<Atlas>> = const { std::cell::Cell::new(None) };
}

/// What `check_atlas` last saw of egui's font atlas.
#[derive(Clone, Copy)]
struct Atlas {
    options: egui::epaint::text::TextOptions,
    height: usize,
    fill: f32,
    /// The font changes (`FontChanges::count`) already acted on.
    changes: u64,
}

/// Font changes asked of a context (`add_font`): how many, and the pass (viewport, pass number) of the last, kept in
/// the context's memory. egui makes its fonts, and a new atlas, at the next pass's start (a nested viewport's counts).
#[derive(Clone, Copy, Default)]
struct FontChanges {
    count: u64,
    viewport: egui::ViewportId,
    pass: u64,
}

fn font_changes_id() -> egui::Id {
    egui::Id::new("qrs_ui::text::font_changes")
}

fn note_font_change(ctx: &egui::Context) {
    let (viewport, pass) = (ctx.viewport_id(), ctx.cumulative_pass_nr());
    ctx.data_mut(|d| {
        let c = d.get_temp_mut_or_default::<FontChanges>(font_changes_id());
        *c = FontChanges {
            count: c.count + 1,
            viewport,
            pass,
        };
    });
}

/// Add a font to egui (`Context::add_font`) and tell the text caches: egui makes every font, and its atlas, again
/// at the next pass, so the moved galleys have to be made again too. Every font added goes through here (D696).
#[allow(clippy::disallowed_methods)]
pub fn add_font(ctx: &egui::Context, font: egui::epaint::text::FontInsert) {
    note_font_change(ctx);
    ctx.add_font(font);
}

/// Make egui renew its fonts and font atlas at the next pass, as a font loaded late does (the self-test's stress: the
/// text drawn after it must still ink, D697).
pub fn renew_fonts(ctx: &egui::Context) {
    add_font(
        ctx,
        egui::epaint::text::FontInsert::new(
            "qrs-renew",
            FontData::from_static(MEDIUM),
            vec![egui::epaint::text::InsertFontFamily {
                family: FontFamily::Name("qrs-renew".into()),
                priority: egui::epaint::text::FontPriority::Lowest,
            }],
        ),
    );
}

/// The moved galleys point into egui's font atlas, which egui makes again when its fonts change (`add_font`,
/// `install`), its text options change, or the old one is 80% full (`Fonts::begin_pass`). Then every moved galley is
/// made again: a kept one would point at texels the new atlas doesn't have, and its text would draw blank (0.6.0's
/// Linux QA, D696). The atlas is as wide as the GPU allows (16384 texels on most), so its height says little: a new
/// one is often as tall as the old one (32 rows) by the time it's looked at. So a rebuild is known from the font
/// changes asked for (every font goes through `add_font` or `install`; clippy refuses egui's own), other options, and
/// a lower height or fill (a full atlas made again).
fn check_atlas(ctx: &egui::Context) {
    let fc = ctx.data(|d| d.get_temp::<FontChanges>(font_changes_id()).unwrap_or_default());
    let was = ATLAS.get();
    // (a change asked for in this pass takes effect at the next one)
    let same_pass = (fc.viewport, fc.pass) == (ctx.viewport_id(), ctx.cumulative_pass_nr());
    let changed = !same_pass && was.is_some_and(|a| a.changes != fc.count);
    let (options, height, fill) =
        ctx.fonts(|f| (*f.options(), f.font_image_size()[1], f.font_atlas_fill_ratio()));
    let rebuilt = match was {
        None => true,
        Some(a) => changed || a.options != options || height < a.height || fill < a.fill,
    };
    let changes = match was {
        Some(a) if same_pass => a.changes,
        _ => fc.count,
    };
    if rebuilt {
        MOVED.with_borrow_mut(|c| c.clear());
    }
    ATLAS.set(Some(Atlas {
        options,
        height,
        fill,
        changes,
    }));
}

fn tracked(text: &str, st: Style) -> bool {
    // (tracking is for spaced capitals: a lower-case label keeps the font's own spacing and kerning, R2 M3)
    let lower = text.chars().filter(|c| c.is_lowercase()).count();
    let upper = text.chars().filter(|c| c.is_uppercase()).count();
    st.track > 0.0 && text.chars().nth(1).is_some() && lower <= upper
}

/// The width of a line of text in pixels, as pygame makes it.
fn width_px(ctx: &egui::Context, text: &str, st: Style) -> f64 {
    py_line(ctx, text, st).w as f64
}

/// The width text takes (points).
pub fn width(ctx: &egui::Context, text: &str, st: Style) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let text = &*os_keys(text);
    (width_px(ctx, text, st) / ctx.pixels_per_point() as f64) as f32
}

/// The height of a line in this style (the font's height, as pygame's `get_height`).
pub fn line_height(ctx: &egui::Context, st: Style) -> f32 {
    height_at(ctx.pixels_per_point(), st)
}

fn height_at(ppp: f32, st: Style) -> f32 {
    (face(st.weight).metrics(font_px(st, ppp) as i32).2 as f64 / ppp as f64) as f32
}

/// The step from one wrapped line to the next: `nominal`, or 1.25 of the font where the readable floor made the text
/// larger than the step was drawn for (R3 M6: 10 px captions on 10 px lines touched at 980).
pub fn line_step(ctx: &egui::Context, st: Style, nominal: f32) -> f32 {
    let ppp = ctx.pixels_per_point();
    nominal.max((font_px(st, ppp) * 1.25).round() as f32 / ppp)
}

/// How far apart two lines' centres go: `nominal`, or their two half heights where larger text or the readable floor
/// made them taller (R3: a card's two lines touched at 125%).
pub fn apart(ctx: &egui::Context, a: Style, b: Style, nominal: f32) -> f32 {
    nominal.max((line_height(ctx, a) + line_height(ctx, b)) / 2.0)
}

/// `apart` at the window's own scale: for a row's height, worked out before there's anything to draw on (D1088).
pub fn apart_here(a: Style, b: Style, nominal: f32) -> f32 {
    let ppp = crate::units::scale() as f32;
    nominal.max((height_at(ppp, a) + height_at(ppp, b)) / 2.0)
}

/// Screenshot mode's layout checker wants to know what each "…" cut off (P54.13): `keep_cuts(true)` makes `fit`
/// keep (shown, whole) pairs until `take_cuts`; nothing is kept otherwise.
static KEEP_CUTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CUTS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());
/// The cuts whose whole text shows in a tooltip on hover (`fit_tipped`; P54.35): a list's names, which the checker
/// lets end in "…".
static TIPPED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Start (or stop) keeping the texts `fit` cuts.
pub fn keep_cuts(on: bool) {
    KEEP_CUTS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The (shown, whole) texts `fit` cut since the last call.
pub fn take_cuts() -> Vec<(String, String)> {
    std::mem::take(&mut *CUTS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The shown texts `fit_tipped` cut since the last call (their whole text is in a tooltip).
pub fn take_tipped() -> Vec<String> {
    std::mem::take(&mut *TIPPED.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The first of `labels` (longest first: a name, then its short forms) that fits `max_w` whole, else the last one cut
/// to fit (P54.35): a label loses whole words or takes its short form before it loses letters.
pub fn first_fit(ctx: &egui::Context, labels: &[&str], st: Style, max_w: f32) -> String {
    labels
        .iter()
        .find(|l| width(ctx, l, st) <= max_w + 1e-3)
        .map_or_else(
            || fit(ctx, labels.last().copied().unwrap_or(""), st, max_w),
            |l| l.to_string(),
        )
}

/// The largest size, from `st.size` down to `min_size` in half points, at which `text` fits `max_w` whole (P54.36,
/// D544: a name gets smaller, within the readable floor, before it loses letters); None when it doesn't fit even at
/// `min_size`.
pub fn fit_size(ctx: &egui::Context, text: &str, st: Style, max_w: f32, min_size: f32) -> Option<f32> {
    let mut size = st.size;
    loop {
        if width(ctx, text, Style { size, ..st }) <= max_w + 1e-3 {
            return Some(size);
        }
        if size <= min_size {
            return None;
        }
        size = (size - 0.5).max(min_size);
    }
}

/// `fit` for a name in a list whose whole name shows in a tooltip when the row is hovered (P54.35, D541): the one
/// kind of short text allowed to end in "…". The caller must show that tooltip.
pub fn fit_tipped(ctx: &egui::Context, text: &str, st: Style, max_w: f32) -> String {
    let out = fit(ctx, text, st, max_w);
    if out != text && KEEP_CUTS.load(std::sync::atomic::Ordering::Relaxed) {
        let mut c = TIPPED.lock().unwrap_or_else(|e| e.into_inner());
        if c.len() < 4096 && !c.contains(&out) {
            c.push(out.clone());
        }
    }
    out
}

/// Text cut to fit `max_w`, with an ellipsis (as `ui.blit_text`: letters come off until the text and "…" fit,
/// then the "…" goes after the text without its trailing spaces).
pub fn fit(ctx: &egui::Context, text: &str, st: Style, max_w: f32) -> String {
    let out = fit_inner(ctx, text, st, max_w);
    if out != text && KEEP_CUTS.load(std::sync::atomic::Ordering::Relaxed) {
        let mut c = CUTS.lock().unwrap_or_else(|e| e.into_inner());
        if c.len() < 4096 && !c.iter().any(|(a, b)| *a == out && b == text) {
            c.push((out.clone(), text.to_string()));
        }
    }
    out
}

fn fit_inner(ctx: &egui::Context, text: &str, st: Style, max_w: f32) -> String {
    // (a box made exactly as wide as its words, from snapped sums like `px(28) - px(8) - px(20)`, can come out a
    // rounding error narrower than them: that's not a cut; P54.35)
    let max_w = max_w + 1e-3;
    if width(ctx, text, st) <= max_w {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        let s: String = chars.iter().collect();
        if width(ctx, &format!("{s}…"), st) <= max_w {
            break;
        }
        chars.pop();
    }
    let s: String = chars.iter().collect();
    format!("{}…", s.trim_end())
}

/// egui's galley of `text` with each glyph moved onto pygame's pixel (`line`'s origins and baseline), for a box whose
/// left-top is the galley's position. Cached (made again after egui makes a new glyph atlas: `check_atlas`).
fn moved(ctx: &egui::Context, text: &str, st: Style, line: &pyfont::Line, ppp: f64) -> Arc<Galley> {
    check_atlas(ctx);
    let key = (
        text_hash(text),
        snap_weight(st.weight),
        quantize(st.size, ppp as f32).to_bits(),
        st.track.to_bits(),
        (ppp as f32).to_bits(),
        readout(text),
    );
    if let Some(done) = MOVED.with_borrow_mut(|c| c.get(&key, text)) {
        return done;
    }
    // (laid out in the placeholder colour: the painter's colour fills it in, so one galley serves every colour)
    let g = galley(
        ctx,
        text,
        Style {
            track: 0.0,
            color: Color32::PLACEHOLDER,
            ..st
        },
    );
    let mut out = (*g).clone();
    // each char's glyph origins in pygame's line (a cluster's glyphs on its first char)
    let mut at: HashMap<usize, std::collections::VecDeque<i32>> = HashMap::new();
    for &(c, x) in &line.glyphs {
        at.entry(c).or_default().push_back(x);
    }
    let mut ci = 0usize;
    for placed in &mut out.rows {
        let (px0, py0) = (placed.pos.x as f64, placed.pos.y as f64);
        let row = Arc::make_mut(&mut placed.row);
        let mut shifts = Vec::with_capacity(row.glyphs.len());
        for gl in &row.glyphs {
            let target = at.get_mut(&ci).and_then(|q| q.pop_front());
            ci += 1;
            if gl.uv_rect.is_nothing() {
                continue;
            }
            let Some(tx) = target else { continue };
            let ex = ((px0 + gl.pos.x as f64) * ppp).round();
            let ey = ((py0 + gl.pos.y as f64) * ppp).round();
            let (dx, dy) = (tx as f64 - ex, line.base as f64 - ey);
            shifts.push((gl.first_vertex as usize, (dx / ppp) as f32, (dy / ppp) as f32));
        }
        for (v0, dx, dy) in shifts {
            for v in row.visuals.mesh.vertices.iter_mut().skip(v0).take(4) {
                v.pos.x += dx;
                v.pos.y += dy;
            }
        }
        row.visuals.mesh_bounds = row.visuals.mesh.calc_bounds();
        ci += usize::from(placed.ends_with_newline);
    }
    out.mesh_bounds = out.rows.iter().fold(Rect::NOTHING, |r, p| {
        r.union(p.row.visuals.mesh_bounds.translate(p.pos.to_vec2()))
    });
    let done = Arc::new(out);
    MOVED.with_borrow_mut(|c| c.put(key, text, done.clone()));
    done
}

// -- the text audit (D697): what was drawn, and whether it inks -------------------------------------------------

thread_local! {
    /// While on (`audit`), every line `draw` paints this frame, with its galley.
    /// (with the layout job its galley was made from, to lay it out afresh)
    static AUDIT: std::cell::RefCell<Option<Vec<(String, LayoutJob, Arc<Galley>)>>> =
        const { std::cell::RefCell::new(None) };
}

/// Start (or stop) noting every line drawn, for `take_audit` (the self-test and the release tests; off otherwise).
pub fn audit(on: bool) {
    AUDIT.set(on.then(Vec::new));
}

/// What `take_audit` found: the lines drawn since the last call, and those of them that draw blank.
#[derive(Debug, Default)]
pub struct Audit {
    pub drawn: Vec<String>,
    /// Lines that don't draw as themselves: a glyph whose texels in egui's font atlas have no ink, or aren't where
    /// egui has that glyph now (a galley kept from an atlas egui has made again: blank, or other letters).
    pub blank: Vec<String>,
}

/// The lines drawn since the last call and which of them draw blank, checked against egui's font atlas as it is now
/// (call at the end of a frame, before the next one starts: egui makes a new atlas at a pass's start). Empty when
/// the audit is off.
pub fn take_audit(ctx: &egui::Context) -> Audit {
    let lines = AUDIT.with_borrow_mut(|a| a.as_mut().map(std::mem::take).unwrap_or_default());
    if lines.is_empty() {
        return Audit::default();
    }
    // (each line laid out afresh first: egui's own layout puts its glyphs where its atlas has them now)
    let fresh: Vec<Arc<Galley>> = lines
        .iter()
        .map(|(_, job, _)| ctx.fonts_mut(|f| f.layout_job(job.clone())))
        .collect();
    let img = ctx.fonts(|f| f.image());
    let uvs = |g: &Galley| -> Vec<([u16; 2], [u16; 2])> {
        g.rows
            .iter()
            .flat_map(|r| r.row.glyphs.iter())
            .map(|gl| (gl.uv_rect.min, gl.uv_rect.max))
            .collect()
    };
    let mut out = Audit::default();
    for ((s, _, g), f) in lines.into_iter().zip(fresh) {
        if !inked(&img, &g) || uvs(&g) != uvs(&f) {
            out.blank.push(s.clone());
        }
        out.drawn.push(s);
    }
    out
}

/// Every visible glyph of `g` samples ink in the font atlas image `img` (a galley kept from an atlas egui has since
/// made again points at empty texels: its text draws blank).
fn inked(img: &egui::ColorImage, g: &Galley) -> bool {
    let [w, h] = img.size;
    g.rows.iter().flat_map(|r| r.row.glyphs.iter()).all(|gl| {
        let (min, max) = (gl.uv_rect.min, gl.uv_rect.max);
        gl.uv_rect.is_nothing()
            || (max[0] as usize <= w
                && max[1] as usize <= h
                && (min[1]..max[1])
                    .any(|y| (min[0]..max[0]).any(|x| img.pixels[y as usize * w + x as usize].a() > 0)))
    })
}

/// Draw `s` in its pygame box, the box's left-top at (`left`, `top`) pixels.
fn line_at(p: &Painter, s: &str, st: Style, left: f64, top: f64, ppp: f64) {
    let ctx = p.ctx();
    let line = py_line(ctx, s, st);
    let g = moved(ctx, s, st, &line, ppp);
    AUDIT.with_borrow_mut(|a| {
        if let Some(a) = a
            && a.len() < 20_000
        {
            // (the job `moved` lays the line out from)
            let plain = Style {
                track: 0.0,
                color: Color32::PLACEHOLDER,
                ..st
            };
            let job = job(s, plain, ctx.pixels_per_point());
            a.push((s.to_string(), job, g.clone()));
        }
    });
    p.galley(Pos2::new((left / ppp) as f32, (top / ppp) as f32), g, st.color);
}

/// The box of a line `w` pixels wide at `pos` by `anchor`, as pygame places it: (left, top) in pixels. (With an
/// allowance: a whole-pixel position in f32 points can come out a hair under its pixel.)
fn place(pos: Pos2, anchor: Align2, w: f64, h: f64, ppp: f64) -> (f64, f64) {
    let whole = |v: f64| (v + 1e-3f64.copysign(v)).trunc();
    let (x, y) = (whole(pos.x as f64 * ppp), whole(pos.y as f64 * ppp));
    let left = match anchor.x() {
        Align::Min => x,
        Align::Center => x - (w / 2.0).floor(),
        Align::Max => x - w,
    };
    let top = match anchor.y() {
        Align::Min => y,
        Align::Center => y - (h / 2.0).floor(),
        Align::Max => y - h,
    };
    (left, top)
}

/// Draw text with one of its points (`anchor`) at `pos`, cut with an ellipsis to `max_w`, as the Python app's
/// `blit_text` does. Returns its box.
pub fn draw(p: &Painter, text: &str, pos: Pos2, anchor: Align2, st: Style, max_w: Option<f32>) -> Rect {
    if text.is_empty() {
        return Rect::from_min_size(pos, egui::Vec2::ZERO);
    }
    let text = &*os_keys(text);
    let ctx = p.ctx();
    let ppp = p.pixels_per_point() as f64;
    let s = match max_w {
        Some(m) => fit(ctx, text, st, m),
        None => text.to_string(),
    };
    let line = py_line(ctx, &s, st);
    let (w, h) = (line.w as f64, line.h as f64);
    let (left, top) = place(pos, anchor, w, h, ppp);
    line_at(p, &s, st, left, top, ppp);
    Rect::from_min_size(
        Pos2::new((left / ppp) as f32, (top / ppp) as f32),
        egui::vec2((w / ppp) as f32, (h / ppp) as f32),
    )
}

/// A small-caps section heading: 11-13 points, extra bold, letter-spaced, in the caption colour by default.
pub fn caps(
    p: &Painter,
    text: &str,
    pos: Pos2,
    size: f32,
    color: Color32,
    anchor: Align2,
    max_w: Option<f32>,
) -> Rect {
    draw(p, text, pos, anchor, Style::caps(size, color), max_w)
}

/// Key names as this computer's keyboard has them (P51.1): on a Mac "Ctrl" is ⌘, which the shortcuts already take
/// there (egui's `command`): "Ctrl S" and "Ctrl+S" are "⌘S", a keycap "Ctrl" is "⌘"; "Cmd" without a font with ⌘.
/// Everything drawn or measured here goes through it, so a hint written once reads right on both.
/// (QUICKRS_MAC_KEYS=1 shows the Mac's names elsewhere, for screenshots.)
pub fn os_keys(text: &str) -> std::borrow::Cow<'_, str> {
    if !mac_keys_shown() || !(text.contains("Ctrl") || text.contains("CTRL")) {
        return std::borrow::Cow::Borrowed(text);
    }
    let glyph = SYMBOL_FACE.get().is_some_and(|f| f.has('\u{2318}'));
    std::borrow::Cow::Owned(mac_keys(text, glyph))
}

/// Key names are a Mac's (on a Mac, or QUICKRS_MAC_KEYS=1).
pub fn mac_keys_shown() -> bool {
    static MAC: OnceLock<bool> = OnceLock::new();
    *MAC.get_or_init(|| {
        cfg!(target_os = "macos") || std::env::var("QUICKRS_MAC_KEYS").is_ok_and(|v| v == "1")
    })
}

/// A character the bundled Manrope or the system's symbol font has (so it draws as itself, not as a box).
pub fn can_draw(c: char) -> bool {
    face(500).has(c) || SYMBOL_FACE.get().is_some_and(|f| f.has(c))
}

/// A character the bundled Manrope has (a line without one is drawn in the symbol font).
pub fn manrope_has(c: char) -> bool {
    face(500).has(c)
}

/// How far a line's baseline is below its box's top (points), as `draw` places it: lines in different fonts (a
/// Manrope word and a symbol-font glyph) drawn with their boxes' tops at `baseline - ascent` share a baseline.
pub fn ascent(ctx: &egui::Context, text: &str, st: Style) -> f32 {
    let text = &*os_keys(text);
    (py_line(ctx, text, st).base as f64 / ctx.pixels_per_point() as f64) as f32
}

/// `os_keys` on a Mac: with the ⌘ glyph or without it. The glyph only in a keycap ("⌘", "⌘S", "⌘ D": at most four
/// marks): a line with a character Manrope lacks is drawn whole in the symbol font, so a sentence with ⌘ in it came
/// out in Apple Symbols' letters on the Mac (P54.42, D669); a sentence says "Cmd" instead.
fn mac_keys(text: &str, glyph: bool) -> String {
    let replace = |glyph: bool| {
        // (small caps lines write it CTRL)
        let mut t = text.to_string();
        for (ctrl, cmd) in [("Ctrl", "Cmd"), ("CTRL", "CMD")] {
            t = if glyph {
                t.replace(&format!("{ctrl}+"), "\u{2318}")
                    .replace(&format!("{ctrl} "), "\u{2318}")
                    .replace(ctrl, "\u{2318}")
            } else {
                t.replace(ctrl, cmd)
            };
        }
        t
    };
    if glyph {
        let t = replace(true);
        if t.chars().filter(|c| !c.is_whitespace()).count() <= 4 {
            return t;
        }
    }
    replace(false)
}

/// Words wrapped into lines no wider than `max_w`.
pub fn wrap(ctx: &egui::Context, text: &str, st: Style, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let trial = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if cur.is_empty() || width(ctx, &trial, st) <= max_w {
            cur = trial;
        } else {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Words wrapped into at most `max_lines` lines (at least one); when some are left over, the last line ends in an
/// ellipsis, so a cut sentence reads as cut (P53.5).
pub fn wrap_max(ctx: &egui::Context, text: &str, st: Style, max_w: f32, max_lines: usize) -> Vec<String> {
    let mut lines = wrap(ctx, text, st, max_w);
    let n = max_lines.max(1);
    if lines.len() > n {
        let rest = lines[n..].join(" ");
        lines.truncate(n);
        let last = format!("{} {rest}", lines[n - 1]);
        lines[n - 1] = fit(ctx, &last, st, max_w);
    }
    lines
}

/// Text in several styles on one line, each run placed after the last (as the Python app blits them one after
/// another), all on the first run's baseline, the line anchored at `pos`. Returns the line's box.
pub fn draw_runs(p: &Painter, runs: &[(&str, Style)], pos: Pos2, anchor: Align2) -> Rect {
    let ctx = p.ctx();
    let ppp = p.pixels_per_point() as f64;
    let runs: Vec<(std::borrow::Cow<str>, Style)> = runs.iter().map(|(t, st)| (os_keys(t), *st)).collect();
    let runs: Vec<(&str, Style)> = runs.iter().map(|(t, st)| (&**t, *st)).collect();
    let runs = &runs[..];
    let Some(&(t0, s0)) = runs.first() else {
        return Rect::from_min_size(pos, egui::Vec2::ZERO);
    };
    let first = py_line(ctx, t0, s0);
    let (base, h) = (first.base as f64, first.h as f64);
    let lines: Vec<Arc<pyfont::Line>> = runs.iter().map(|(t, st)| py_line(ctx, t, *st)).collect();
    let w: f64 = lines.iter().map(|l| l.w as f64).sum();
    let (left, top) = place(pos, anchor, w, h, ppp);
    let mut x = left;
    for ((t, st), l) in runs.iter().zip(&lines) {
        line_at(p, t, *st, x, top + base - l.base as f64, ppp);
        x += l.w as f64;
    }
    Rect::from_min_size(
        Pos2::new((left / ppp) as f32, (top / ppp) as f32),
        egui::vec2((w / ppp) as f32, (h / ppp) as f32),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Art's own lettering on one thread leaves another thread's text as it asks to be.
    #[test]
    fn fixed_lettering_is_per_thread() {
        fixed(|| {
            assert_eq!(sizing().1, 8.0);
            let other = std::thread::spawn(|| sizing().1).join().unwrap();
            assert_eq!(other, FLOOR_PX);
        });
        assert_eq!(sizing().1, FLOOR_PX);
    }

    /// P54.7 (D241): the text size multiplies, the floor is 10 px (8 in `fixed` lettering), 100% is the old sizes.
    #[test]
    fn text_sizes_scale_and_have_a_floor() {
        assert_eq!(nearest_size(115), 112);
        assert_eq!(nearest_size(0), 100);
        assert_eq!(nearest_size(500), 125);
        // 1366 x 768 maximised (scale ~0.86): a 9 pt caption was 7 -> 8 px, now 10
        assert_eq!(font_pixels(9.0, 0.86, 1.0, 8.0), 8.0);
        assert_eq!(font_pixels(9.0, 0.86, 1.0, FLOOR_PX), 10.0);
        // a caption on the floor grows with the setting too (D1053)
        assert_eq!(font_pixels(11.0, 0.7, 1.12, FLOOR_PX), 11.0);
        assert_eq!(font_pixels(11.0, 0.7, 1.25, FLOOR_PX), 12.0);
        // larger text: 13 pt at scale 1 is 13, 14 and 16 px
        assert_eq!(font_pixels(13.0, 1.0, 1.0, FLOOR_PX), 13.0);
        assert_eq!(font_pixels(13.0, 1.0, 1.12, FLOOR_PX), 14.0);
        assert_eq!(font_pixels(13.0, 1.0, 1.25, FLOOR_PX), 16.0);
        // a headline keeps its size; 22 pt grows by half as much
        assert_eq!(font_pixels(40.0, 1.0, 1.25, FLOOR_PX), 40.0);
        assert_eq!(font_pixels(22.0, 1.0, 1.25, FLOOR_PX), 24.0);
    }

    /// P54.39f (D631): the text cache finds by text and style without allocating, takes a hash collision for a miss,
    /// and past its size drops the least recently used half, not everything.
    #[test]
    fn the_text_cache_keeps_the_recently_used() {
        let mut c: TextCache<u64, u32> = TextCache::new(10);
        for i in 0..10u64 {
            c.put(i, &i.to_string(), i as u32);
        }
        // 0..5 used again: they are now the newest
        for i in 0..5u64 {
            assert_eq!(c.get(&i, &i.to_string()), Some(i as u32));
        }
        // a different text under the same key is a miss
        assert_eq!(c.get(&3, "not three"), None);
        c.put(10, "10", 10);
        assert!(c.len() <= 6, "{}", c.len());
        for i in 0..5u64 {
            assert_eq!(c.get(&i, &i.to_string()), Some(i as u32), "{i} was used recently");
        }
        assert_eq!(c.get(&10, "10"), Some(10));
        assert_eq!(c.get(&7, "7"), None);
    }

    /// The moved galleys are laid out once and kept across egui passes (egui's own cache drops them when a second
    /// viewport's pass runs), and one galley serves every colour.
    #[test]
    fn moved_galleys_survive_passes_and_colours() {
        let ctx = egui::Context::default();
        install(&ctx);
        let mut seen: Vec<Arc<Galley>> = Vec::new();
        for pass in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let p = ui.painter();
                let ppp = p.pixels_per_point() as f64;
                let col = if pass == 1 { Color32::RED } else { Color32::WHITE };
                let st = Style::new(14.0, 600, col);
                let line = py_line(ui.ctx(), "Sultans of Swing", st);
                seen.push(moved(ui.ctx(), "Sultans of Swing", st, &line, ppp));
            });
            out.textures_delta.clear();
        }
        assert!(Arc::ptr_eq(&seen[0], &seen[1]) && Arc::ptr_eq(&seen[1], &seen[2]));
    }

    /// 0.6.0's Linux QA (D696): a 1366 x 768 screen drew the player's text blank. The first frames ran at one scale,
    /// the window then fitted itself to the screen (D693: another scale), and the player's pedal faces added their
    /// lettering fonts (`ctx.add_font`), so egui made its font atlas again. The atlas is as wide as the GPU allows
    /// (16384 texels), so a new one was as tall as the old one by the time it was looked at, and the cached galleys
    /// kept pointing at texels the new atlas didn't have. Text drawn after a scale change and a font added must ink.
    #[test]
    fn text_still_draws_after_a_scale_change_and_a_font_added() {
        let ctx = egui::Context::default();
        install(&ctx);
        let words = [
            "Father and Son",
            "Cat Stevens",
            "LEAD",
            "12",
            "SHAPES",
            "bar 3 of 62",
        ];
        let draw_at = |ctx: &egui::Context, add: bool| -> Vec<Arc<Galley>> {
            let mut got = Vec::new();
            let input = egui::RawInput {
                max_texture_side: Some(16384),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let p = ui.painter();
                let ppp = p.pixels_per_point() as f64;
                for w in words {
                    let st = Style::new(13.0, 700, Color32::WHITE);
                    let line = py_line(ui.ctx(), w, st);
                    got.push(moved(ui.ctx(), w, st, &line, ppp));
                }
                if add {
                    add_font(
                        ui.ctx(),
                        egui::epaint::text::FontInsert::new(
                            "test-extra",
                            FontData::from_static(BOLD),
                            vec![egui::epaint::text::InsertFontFamily {
                                family: FontFamily::Name("test-extra".into()),
                                priority: egui::epaint::text::FontPriority::Highest,
                            }],
                        ),
                    );
                }
            });
            out.textures_delta.clear();
            got
        };
        // the first frames at the first window's scale, then the fitted window's, then a font added and more frames
        for (zoom, add) in [
            (0.937, false),
            (0.937, false),
            (0.749, false),
            (0.749, true),
            (0.749, false),
            (0.749, false),
        ] {
            ctx.set_zoom_factor(zoom);
            // (the scale for this thread only: tests run side by side)
            let gs = crate::units::with_scale(zoom as f64, || draw_at(&ctx, add));
            for (g, w) in gs.iter().zip(words) {
                assert!(
                    inked(&ctx.fonts(|f| f.image()), g),
                    "{w:?} at zoom {zoom} (font added this pass: {add}) draws blank"
                );
            }
        }
    }

    /// P63.3: the room's two faces are asked for as weights, measure as themselves and ink; Plex's figures are all one
    /// width, and what the room writes in each is in its font.
    #[test]
    fn the_rooms_two_faces_draw_as_weights() {
        assert_eq!(
            (snap_weight(900), snap_weight(MONO), snap_weight(CAPTION)),
            (800, MONO, CAPTION)
        );
        assert!(
            "GUITARPEDLOUTNSFYV 0123456789"
                .chars()
                .all(|c| face(CAPTION).has(c))
        );
        assert!("0123456789.+-\u{2212}% dB:".chars().all(|c| face(MONO).has(c)));
        let ctx = egui::Context::default();
        install(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let st = |w| Style::new(14.0, w, Color32::WHITE);
            let line = |s: &str, w| py_line(ui.ctx(), s, st(w)).w;
            assert_eq!(line("111", MONO), line("888", MONO));
            assert!(
                line("EFFECT", CAPTION) < line("EFFECT", 800),
                "the caption face is condensed"
            );
            for w in [MONO, CAPTION] {
                let l = py_line(ui.ctx(), "OUT 42", st(w));
                let g = moved(ui.ctx(), "OUT 42", st(w), &l, ui.ctx().pixels_per_point() as f64);
                assert!(inked(&ui.ctx().fonts(|f| f.image()), &g));
            }
        });
        out.textures_delta.clear();
    }

    /// D931: one character Manrope lacks doesn't move its line into the symbol font.
    #[test]
    fn only_the_missing_glyph_leaves_manrope() {
        let ctx = egui::Context::default();
        install(&ctx);
        if SYMBOL.load(Ordering::Relaxed) == 0 {
            return;
        }
        let st = Style::new(14.0, 600, Color32::WHITE);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let ctx = ui.ctx();
            let fonts: Vec<(String, FontFamily)> = job("Other \u{25be}", st, 1.0)
                .sections
                .iter()
                .map(|s| (s.byte_range.clone(), s.format.font_id.family.clone()))
                .map(|(r, f)| ("Other \u{25be}"[r.start.0..r.end.0].to_string(), f))
                .collect();
            let symbol = FontFamily::Name("symbol".into());
            assert_eq!(
                fonts,
                [
                    ("Other ".to_string(), family(600)),
                    ("\u{25be}".to_string(), symbol)
                ]
            );
            // the words are laid out as they are alone, the arrow after them, on the words' baseline
            let (plain, mixed) = (py_line(ctx, "Other ", st), py_line(ctx, "Other \u{25be}", st));
            assert_eq!(mixed.glyphs[..plain.glyphs.len()], plain.glyphs[..]);
            assert_eq!((mixed.h, mixed.base), (plain.h, plain.base));
            assert_eq!(mixed.glyphs.len(), 7);
            assert_eq!(mixed.glyphs[6].0, 6);
            assert!(mixed.glyphs[6].1 >= plain.w);
            // an icon on its own stays the symbol font's line, spaces and all
            assert_eq!(runs("\u{2605} "), [(0..4, true)]);
        });
        out.textures_delta.clear();
    }

    /// D935: in a readout every digit takes the same room, so "111" and "000" measure the same; words with numbers in
    /// them are set as before.
    #[test]
    fn a_readout_holds_still() {
        let held = steady();
        for yes in ["111", "3,100", "70%", "1:02 / 3:45", "-7.6 dB", "120 BPM", "x4"] {
            assert!(readout(yes), "{yes}");
        }
        drop(held);
        assert!(!readout("111"), "only inside `steady`");
        let _steady = steady();
        for no in ["Level 29 of 29", "Riff 2", "Sum 41", "dB", "Verse"] {
            assert!(!readout(no), "{no}");
        }
        fixed(|| assert!(!readout("111")));
        let ctx = egui::Context::default();
        install(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for (size, weight) in [(11.0, 500), (13.0, 600), (22.0, 700), (40.0, 800)] {
                let st = Style::new(size, weight, Color32::WHITE);
                let w = |s: &str| py_line(ui.ctx(), s, st).w;
                for (a, b) in [("111", "000"), ("1:11", "4:00"), ("17%", "80%")] {
                    assert!(
                        (w(a) - w(b)).abs() <= 1,
                        "{size} {weight}: {a} {} {b} {}",
                        w(a),
                        w(b)
                    );
                }
                // no wider cell than a zero's own: zeros keep their room
                let z = py_line(ui.ctx(), "000", st);
                let own = face(weight).advance_px('0', font_px(st, 1.0) as i32, false);
                assert_eq!(z.glyphs[2].1 - z.glyphs[1].1, own, "{size} {weight}");
                // and each digit stands where the one before it stood
                let x = |s: &str| py_line(ui.ctx(), s, st).glyphs[2].1;
                assert!((x("111") - x("001")).abs() <= 1);
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn a_cut_wrap_ends_in_an_ellipsis() {
        let ctx = egui::Context::default();
        install(&ctx);
        let st = Style::new(13.0, 500, egui::Color32::WHITE);
        let words =
            "Your notes count this much earlier. 5 ms a step (Shift: 1 ms); Calibrate timing sets it.";
        let all = wrap(&ctx, words, st, 180.0);
        assert!(all.len() > 2);
        let cut = wrap_max(&ctx, words, st, 180.0, 2);
        assert_eq!(cut.len(), 2);
        assert_eq!(cut[0], all[0]);
        assert!(cut[1].ends_with('…'), "{cut:?}");
        assert!(width(&ctx, &cut[1], st) <= 180.0);
        assert_eq!(wrap_max(&ctx, words, st, 2000.0, 1), vec![words.to_string()]);
        assert_eq!(wrap_max(&ctx, words, st, 180.0, 9), all);
    }

    /// P54.35: a box exactly as wide as its words (bar a rounding error) keeps them whole; a label takes its short
    /// form before it loses letters; a list's name cut with "…" is known to the checker.
    #[test]
    fn whole_words_short_forms_and_tipped_names() {
        let ctx = egui::Context::default();
        install(&ctx);
        let st = Style::new(13.0, 800, egui::Color32::WHITE);
        let w = width(&ctx, "Swap in", st);
        assert_eq!(fit(&ctx, "Swap in", st, w - 1e-5), "Swap in");
        assert!(fit(&ctx, "Swap in", st, w - 3.0).ends_with('…'));
        let room = width(&ctx, "Captures", st) + 1.0;
        assert_eq!(
            first_fit(&ctx, &["NAM captures", "Captures"], st, room),
            "Captures"
        );
        assert_eq!(
            first_fit(&ctx, &["NAM captures", "Captures"], st, 999.0),
            "NAM captures"
        );
        assert!(first_fit(&ctx, &["NAM captures", "Captures"], st, 20.0).ends_with('…'));
        keep_cuts(true);
        let _ = take_tipped();
        let shown = fit_tipped(&ctx, "Bletchley lead", st, 60.0);
        assert!(shown.ends_with('…'));
        assert_eq!(take_tipped(), vec![shown]);
        assert_eq!(fit_tipped(&ctx, "Glass", st, 999.0), "Glass");
        assert!(take_tipped().is_empty(), "a name that fits is no cut");
        keep_cuts(false);
    }

    #[test]
    fn a_name_shrinks_to_its_room_within_the_floor() {
        let ctx = egui::Context::default();
        install(&ctx);
        let st = Style::new(34.0, 800, egui::Color32::WHITE);
        assert_eq!(fit_size(&ctx, "A7sus4", st, 999.0, 20.0), Some(34.0));
        let room = width(&ctx, "A7sus4", Style { size: 26.0, ..st }) + 0.5;
        let s = fit_size(&ctx, "A7sus4", st, room, 20.0).expect("fits at 26");
        assert!((26.0..34.0).contains(&s), "{s}");
        assert!(width(&ctx, "A7sus4", Style { size: s, ..st }) <= room + 1e-3);
        assert!(
            width(&ctx, "A7sus4", Style { size: s + 0.5, ..st }) > room + 1e-3,
            "the largest that fits: {s}"
        );
        assert_eq!(
            fit_size(&ctx, "A7sus4", st, 10.0, 20.0),
            None,
            "never under the floor"
        );
    }

    #[test]
    fn a_macs_key_names() {
        // keycaps take the glyph
        assert_eq!(mac_keys("Ctrl", true), "\u{2318}");
        assert_eq!(mac_keys("Ctrl S", true), "\u{2318}S");
        assert_eq!(mac_keys("Ctrl+P", true), "\u{2318}P");
        assert_eq!(mac_keys("CTRL Z", true), "\u{2318}Z");
        // sentences say Cmd, so they stay in Manrope (P54.42)
        assert_eq!(mac_keys("Save  Ctrl S", true), "Save  Cmd S");
        assert_eq!(
            mac_keys("press Ctrl+P (or Add to playlist)", true),
            "press Cmd+P (or Add to playlist)"
        );
        assert_eq!(mac_keys("Ctrl-drag over the tab", true), "Cmd-drag over the tab");
        assert_eq!(
            mac_keys("where R's recordings and Ctrl R's takes are saved", true),
            "where R's recordings and Cmd R's takes are saved"
        );
        assert_eq!(mac_keys("Ctrl S", false), "Cmd S");
        assert_eq!(
            mac_keys("EDITED  \u{b7}  CTRL Z UNDOES", true),
            "EDITED  \u{b7}  CMD Z UNDOES"
        );
    }
}
