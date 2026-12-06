//! The highway's skin (owner's picks, 2026-11-03; research/spec/11): stage plates (MOSS-Image), note materials and an
//! amp stack (Blender renders of our own models), and a look that rotates by itself, with no setting: the song picks
//! its note material and home stage, the stage may swap once (at the solo, or mid-song), a solo goes dark and wide,
//! "noguitar" sections dim, and the streak heats the stage (amber, red, on fire). Deterministic: hashes of the song.

use eframe::egui::epaint::Vertex;
use eframe::egui::{
    self, Color32, ColorImage, Context, Mesh, Painter, Rect, Shape, Stroke, TextureHandle, TextureId,
    TextureOptions, pos2, vec2,
};
use qrs_formats::Arrangement;

use super::gfx::{BAKELITE, GAME, Pal, TUBE};
use super::view::View;

const PLATE_BYTES: [&[u8]; 6] = [
    include_bytes!("../../../../../assets/highway/plate_blue.jpg"),
    include_bytes!("../../../../../assets/highway/plate_white.jpg"),
    include_bytes!("../../../../../assets/highway/plate_amber.jpg"),
    include_bytes!("../../../../../assets/highway/plate_red.jpg"),
    include_bytes!("../../../../../assets/highway/plate_fire.jpg"),
    include_bytes!("../../../../../assets/highway/plate_solo.jpg"),
];
const GEM_BYTES: [&[u8]; 3] = [
    include_bytes!("../../../../../assets/highway/gems_bakelite.webp"),
    include_bytes!("../../../../../assets/highway/gems_copper.webp"),
    include_bytes!("../../../../../assets/highway/gems_worn.webp"),
];
const AMP_BYTES: &[u8] = include_bytes!("../../../../../assets/highway/amp.webp");
const AMP_GLOW_BYTES: &[u8] = include_bytes!("../../../../../assets/highway/amp_glow.webp");

/// Plates, in `PLATE_BYTES` order.
const BLUE: usize = 0;
const WHITE: usize = 1;
const HEAT: [usize; 3] = [2, 3, 4];
const SOLO: usize = 5;
/// The amp's height and where its foot stands, as shares of the highway's height.
const AMP_H: f32 = 0.36;
const AMP_FOOT: f32 = 0.76;
/// The plates' brightness behind the highway, and in "noguitar" sections.
const PLATE_V: f32 = 0.55;
const QUIET_V: f32 = 0.45;
/// Streak (judged notes in a row) for each heat step: amber, red, on fire.
const STREAK: [usize; 3] = [25, 50, 90];

pub struct Tex {
    plates: Vec<TextureHandle>,
    gems: Vec<TextureHandle>,
    amp: TextureHandle,
    amp_glow: TextureHandle,
}

fn load(ctx: &Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let im = image::load_from_memory(bytes)
        .expect("highway skin asset")
        .to_rgba8();
    let size = [im.width() as usize, im.height() as usize];
    let opts = TextureOptions {
        mipmap_mode: Some(egui::TextureFilter::Linear),
        ..TextureOptions::LINEAR
    };
    ctx.load_texture(name, ColorImage::from_rgba_unmultiplied(size, im.as_raw()), opts)
}

impl Tex {
    pub fn load(ctx: &Context) -> Tex {
        Tex {
            plates: PLATE_BYTES
                .iter()
                .enumerate()
                .map(|(i, b)| load(ctx, &format!("hw-plate{i}"), b))
                .collect(),
            gems: GEM_BYTES
                .iter()
                .enumerate()
                .map(|(i, b)| load(ctx, &format!("hw-gems{i}"), b))
                .collect(),
            amp: load(ctx, "hw-amp", AMP_BYTES),
            amp_glow: load(ctx, "hw-amp-glow", AMP_GLOW_BYTES),
        }
    }
}

/// `QUICKRS_HW_PLAIN`: the highway without its skin, in RS's measured colours (the research folder's
/// side-by-sides with the game).
pub fn plain() -> bool {
    static PLAIN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PLAIN.get_or_init(|| std::env::var_os("QUICKRS_HW_PLAIN").is_some())
}

/// The highway's background (owner request, P30.10, D93; config "hw_backdrop"): the living stage, one of the stage
/// pictures held still (P54.29, D481: the six the Live stage moves through, each its own choice), the plain dark
/// backdrop the highway had before its skin, or a light one (P54.29, D480: a real light highway, its lanes, strings,
/// numbers and lights re-toned). The notes keep their material in all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Backdrop {
    /// Plates crossfading with the song, sections and streak heat; the amp pulsing; embers and haze on fire.
    #[default]
    Live,
    /// The blue stage plate, fixed: no crossfades, heat, embers or haze; the amp stands still, unlit by hits.
    Still,
    /// The other stage pictures, each held still as Still holds the blue one.
    White,
    Amber,
    Red,
    Fire,
    Night,
    /// A dark backdrop, no plates and no amp.
    Plain,
    /// A light backdrop (a pale stage floor), no plates and no amp; the highway drawn in ink.
    Light,
}

impl Backdrop {
    pub const ALL: [Backdrop; 9] = [
        Backdrop::Live,
        Backdrop::Still,
        Backdrop::White,
        Backdrop::Amber,
        Backdrop::Red,
        Backdrop::Fire,
        Backdrop::Night,
        Backdrop::Plain,
        Backdrop::Light,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Backdrop::Live => "live",
            Backdrop::Still => "still",
            Backdrop::White => "white",
            Backdrop::Amber => "amber",
            Backdrop::Red => "red",
            Backdrop::Fire => "fire",
            Backdrop::Night => "night",
            Backdrop::Plain => "plain",
            Backdrop::Light => "light",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Backdrop::Live => "Live",
            Backdrop::Still => "Blue",
            Backdrop::White => "White",
            Backdrop::Amber => "Amber",
            Backdrop::Red => "Red",
            Backdrop::Fire => "Fire",
            Backdrop::Night => "Night",
            Backdrop::Plain => "Plain",
            Backdrop::Light => "Light",
        }
    }

    /// What it is, for a tooltip and the D key's toast.
    pub fn about(self) -> &'static str {
        match self {
            Backdrop::Live => "the stage changes with the song and your streak",
            Backdrop::Still => "the blue stage, held still",
            Backdrop::White => "white spotlights, held still",
            Backdrop::Amber => "the warm stage, held still",
            Backdrop::Red => "the red stage, held still",
            Backdrop::Fire => "the stage on fire, held still",
            Backdrop::Night => "a dark stage, a few blue lights",
            Backdrop::Plain => "plain dark, no picture",
            Backdrop::Light => "a light highway, for light rooms and Daylight",
        }
    }

    /// From the config's value (anything else: Live).
    pub fn parse(s: &str) -> Backdrop {
        Backdrop::ALL
            .into_iter()
            .find(|b| b.key() == s)
            .unwrap_or_default()
    }

    /// The next in `ALL`, round to Live (the D key).
    pub fn next(self) -> Backdrop {
        let i = Backdrop::ALL.iter().position(|&b| b == self).unwrap_or(0);
        Backdrop::ALL[(i + 1) % Backdrop::ALL.len()]
    }

    /// The stage picture it holds still (None: Live moves, Plain and Light draw none).
    pub fn plate(self) -> Option<usize> {
        match self {
            Backdrop::Still => Some(BLUE),
            Backdrop::White => Some(WHITE),
            Backdrop::Amber => Some(HEAT[0]),
            Backdrop::Red => Some(HEAT[1]),
            Backdrop::Fire => Some(HEAT[2]),
            Backdrop::Night => Some(SOLO),
            Backdrop::Live | Backdrop::Plain | Backdrop::Light => None,
        }
    }

    /// No picture and no amp.
    pub fn bare(self) -> bool {
        matches!(self, Backdrop::Plain | Backdrop::Light)
    }

    /// A light highway (drawn in ink).
    pub fn is_light(self) -> bool {
        self == Backdrop::Light
    }
}

/// Light's backdrop, top to bottom: a pale sky over a warm, lighter floor.
pub const LIGHT_BG: [Color32; 3] = [
    Color32::from_rgb(214, 222, 232),
    Color32::from_rgb(232, 236, 240),
    Color32::from_rgb(242, 240, 234),
];

/// Plain's backdrop (and `QUICKRS_HW_PLAIN`'s): the night blue the highway drew before its skin.
pub const PLAIN_BG: Color32 = Color32::from_rgb(4, 9, 18);

/// FNV-1a: stable across builds and machines (std's hasher isn't promised to be).
fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

/// SplitMix64's finaliser: a well-spread hash of an integer (the embers' per-particle randoms, without building a
/// string per draw).
fn mix64(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// The highway's note colours (P43.2, Settings > Display; config `hw_colours`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NoteColours {
    /// The game's own, fully saturated (the default).
    #[default]
    Vivid,
    Bakelite,
    Tube,
    /// Bakelite or Tube by the song's stage (before P43.2).
    Stage,
}

impl NoteColours {
    pub const ALL: [NoteColours; 4] = [
        NoteColours::Vivid,
        NoteColours::Bakelite,
        NoteColours::Tube,
        NoteColours::Stage,
    ];

    pub fn key(self) -> &'static str {
        match self {
            NoteColours::Vivid => "vivid",
            NoteColours::Bakelite => "bakelite",
            NoteColours::Tube => "tube",
            NoteColours::Stage => "stage",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            NoteColours::Vivid => "Vivid",
            NoteColours::Bakelite => "Bakelite",
            NoteColours::Tube => "Tube",
            NoteColours::Stage => "By stage",
        }
    }

    pub fn parse(s: &str) -> NoteColours {
        Self::ALL.into_iter().find(|c| c.key() == s).unwrap_or_default()
    }
}

/// The note boxes' sizes (P43.3; 1.2 is the most before a chord's boxes touch across strings).
pub const GEM_SIZES: [f32; 3] = [1.0, 1.1, 1.2];
/// The default: 110% (P43.3, a tester: "if the notebox itself is a bit bigger").
pub const GEM_DEFAULT: usize = 1;

/// One of the highway's quiet looks (P54.21, D353): a setting of three steps in config.json (a word), shown as a
/// segmented control in Settings › Display. An unknown or missing word is the default step: the look as it was.
pub struct LookStep {
    /// Its config.json key.
    pub key: &'static str,
    /// Its name in Settings.
    pub name: &'static str,
    /// The words config.json holds, and the labels Settings shows, step by step (three, or five for the
    /// background's shade, P54.29).
    pub words: &'static [&'static str],
    pub labels: &'static [&'static str],
    pub default: usize,
}

impl LookStep {
    /// The step a config word picks.
    pub fn parse(&self, s: &str) -> usize {
        self.words.iter().position(|w| *w == s).unwrap_or(self.default)
    }

    /// The step the config holds.
    pub fn from(&self, cfg: &qrs_library::Config) -> usize {
        self.parse(&cfg.str(self.key, self.words[self.default]))
    }
}

/// The notes' and strings' colours, brighter or softer (on top of the note colours).
pub const HW_NOTES: LookStep = LookStep {
    key: "hw_notes",
    name: "Notes and strings",
    words: &["bright", "standard", "soft"],
    labels: &["Bright", "Standard", "Soft"],
    default: 1,
};
/// The stage behind the highway, darker or lighter (any background, Plain and Light too); five steps since P54.29
/// (D483: the P54.21 words keep their meaning).
pub const HW_SHADE: LookStep = LookStep {
    key: "hw_shade",
    name: "Shade",
    words: &["darkest", "darker", "standard", "lighter", "lightest"],
    labels: &["Darkest", "Darker", "Standard", "Lighter", "Lightest"],
    default: 2,
};
/// The soft light around things: the strings' and notes' halos, the amp's glow, the embers and haze. A hit's flash
/// stays whatever this is: it's how the highway says a note was played.
pub const HW_GLOW: LookStep = LookStep {
    key: "hw_glow",
    name: "Glow",
    words: &["off", "low", "full"],
    labels: &["Off", "Low", "Full"],
    default: 2,
};
/// The three, in the order Settings shows them.
pub const LOOK_STEPS: [&LookStep; 3] = [&HW_NOTES, &HW_SHADE, &HW_GLOW];

/// The looks as numbers for drawing (P54.21): `Tune::default()` draws the highway exactly as before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tune {
    /// The notes' saturation and brightness (1, 1: as they are).
    pub sat: f32,
    pub val: f32,
    /// The background: a black veil over it (darker) or a slate one (lighter), and its opacity (0: none).
    pub veil: Color32,
    pub veil_a: f32,
    /// The ambient glows' strength (1: as they were).
    pub glow: f32,
}

impl Default for Tune {
    fn default() -> Tune {
        Tune::of([HW_NOTES.default, HW_SHADE.default, HW_GLOW.default])
    }
}

impl Tune {
    /// From the three steps (notes 0..3, background's shade 0..5, glow 0..3).
    pub fn of(steps: [usize; 3]) -> Tune {
        let (sat, val) = match steps[0] {
            0 => (1.25, 1.1),
            2 => (0.75, 0.86),
            _ => (1.0, 1.0),
        };
        let (veil, veil_a) = match steps[1] {
            0 => (Color32::BLACK, 0.62),
            1 => (Color32::BLACK, 0.45),
            3 => (Color32::from_rgb(92, 104, 122), 0.22),
            4 => (Color32::from_rgb(116, 128, 146), 0.4),
            _ => (Color32::BLACK, 0.0),
        };
        let glow = match steps[2] {
            0 => 0.0,
            1 => 0.5,
            _ => 1.0,
        };
        Tune {
            sat,
            val,
            veil,
            veil_a,
            glow,
        }
    }

    /// From the config.
    pub fn from(cfg: &qrs_library::Config) -> Tune {
        Tune::of(LOOK_STEPS.map(|l| l.from(cfg)))
    }

    /// A note colour as the notes setting has it: saturation round its own grey, then brightness.
    pub fn note(&self, c: Color32) -> Color32 {
        if self.sat == 1.0 && self.val == 1.0 {
            return c;
        }
        let (r, g, b) = (c.r() as f32, c.g() as f32, c.b() as f32);
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        let f = |v: f32| ((y + (v - y) * self.sat) * self.val).round().clamp(0.0, 255.0) as u8;
        Color32::from_rgba_unmultiplied(f(r), f(g), f(b), c.a())
    }

    /// The note material's colours through `note`.
    pub fn pal(&self, p: &Pal) -> Pal {
        let m = |a: &[Color32; 6]| a.map(|c| self.note(c));
        Pal {
            str_game: m(&p.str_game),
            rim: m(&p.rim),
            face_top: m(&p.face_top),
            face_mid: m(&p.face_mid),
            face_bot: m(&p.face_bot),
            top_face: m(&p.top_face),
            str_lit: m(&p.str_lit),
        }
    }

    /// The veil over the background (drawn after it, before the floor and the notes). On a light backdrop darker is a
    /// grey-blue veil and lighter a white one, each lighter-handed, so the ink still reads (P54.29).
    pub fn veil(&self, p: &Painter, well: Rect, light: bool) {
        if self.veil_a > 0.0 {
            let (c, a) = match (light, self.veil == Color32::BLACK) {
                (false, _) => (self.veil, self.veil_a),
                (true, true) => (Color32::from_rgb(132, 144, 160), self.veil_a * 0.4),
                (true, false) => (Color32::WHITE, self.veil_a * 1.4),
            };
            p.rect_filled(
                well,
                14.0,
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.min(1.0) * 255.0) as u8),
            );
        }
    }

    /// How much the background's own light (the amp) is kept: darker dims it with the veil.
    pub fn amp_dim(&self) -> f32 {
        if self.veil == Color32::BLACK {
            1.0 - self.veil_a * 0.8
        } else {
            1.0
        }
    }
}

/// The look over one song: chosen once from the song, then smoothed frame to frame.
pub struct Look {
    /// 0 Bakelite, 1 patina copper, 2 worn paint.
    pub material: usize,
    home: usize,
    other: usize,
    swap_at: Option<f64>,
    solos: Vec<(f64, f64)>,
    quiet: Vec<(f64, f64)>,
    /// Each plate's share of the background (crossfades), the brightness, and the heat (0 cold .. 3 on fire).
    w: [f32; 6],
    v: f32,
    pub heat: f32,
}

impl Look {
    pub fn new(arr: &Arrangement) -> Look {
        let seed = fnv(&format!("{}|{}|{}", arr.artist, arr.title, arr.name));
        let material = [0, 0, 1, 2][(seed % 4) as usize];
        let home = if (seed >> 8).is_multiple_of(2) {
            BLUE
        } else {
            WHITE
        };
        let kind = |n: &str| {
            n.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ')
                .to_lowercase()
        };
        let span = |k: &str| {
            arr.sections
                .iter()
                .filter(|s| kind(&s.name) == k)
                .map(|s| (s.start, s.end))
                .collect::<Vec<_>>()
        };
        let solos = span("solo");
        let mid = arr
            .sections
            .first()
            .zip(arr.sections.last())
            .map_or(arr.song_length / 2.0, |(a, b)| (a.start + b.end) / 2.0);
        // two songs in three swap the stage once: at the first solo, or mid-song
        let swap_at = (!(seed >> 16).is_multiple_of(3)).then(|| solos.first().map_or(mid, |s| s.0));
        let mut w = [0.0; 6];
        w[home] = 1.0;
        Look {
            material,
            home,
            other: if home == BLUE { WHITE } else { BLUE },
            swap_at,
            solos,
            quiet: span("noguitar"),
            w,
            v: PLATE_V,
            heat: 0.0,
        }
    }

    /// The notes' colours: Vivid the game's own (P43.2: Bakelite and Tube read washed out, "like colour blind
    /// mode"), Bakelite or Tube always, or by the stage as before.
    pub fn pal(&self, colours: NoteColours) -> &'static Pal {
        match colours {
            NoteColours::Vivid => &GAME,
            NoteColours::Bakelite => &BAKELITE,
            NoteColours::Tube => &TUBE,
            NoteColours::Stage if self.material == 0 => &BAKELITE,
            NoteColours::Stage => &TUBE,
        }
    }

    /// The material whose pictures face the gems; none for Vivid (drawn in its colours).
    pub fn gems(&self, colours: NoteColours) -> Option<usize> {
        match colours {
            NoteColours::Vivid => None,
            NoteColours::Bakelite => Some(0),
            NoteColours::Tube => Some(self.material.max(1)),
            NoteColours::Stage => Some(self.material),
        }
    }

    /// Move toward the look for song time `now` and a streak, over `dt` seconds of the clock. The still backgrounds
    /// hold their stage (Plain and Light the blue one, drawing none), cold and at full brightness.
    pub fn step(&mut self, now: f64, streak: usize, dt: f32, backdrop: Backdrop) {
        if backdrop != Backdrop::Live {
            self.w = [0.0; 6];
            self.w[backdrop.plate().unwrap_or(BLUE)] = 1.0;
            self.v = PLATE_V;
            self.heat = 0.0;
            return;
        }
        // screenshots (the research folder's side-by-sides) can force a heat step: QUICKRS_HW_HEAT=0..3
        static FORCED: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
        let forced =
            *FORCED.get_or_init(|| std::env::var("QUICKRS_HW_HEAT").ok().and_then(|v| v.parse().ok()));
        let tier = forced
            .unwrap_or_else(|| STREAK.iter().filter(|&&s| streak >= s).count())
            .min(3);
        let inside = |v: &[(f64, f64)]| v.iter().any(|&(a, b)| now >= a && now < b);
        let plate = if tier > 0 {
            HEAT[tier - 1]
        } else if inside(&self.solos) {
            SOLO
        } else if self.swap_at.is_some_and(|t| now >= t) {
            self.other
        } else {
            self.home
        };
        let quiet = tier == 0 && inside(&self.quiet);
        // 2 s crossfades (a heat step comes in faster)
        let k = 1.0 - (-dt / if tier > 0 { 0.5 } else { 0.7 }).exp();
        for (i, w) in self.w.iter_mut().enumerate() {
            *w += ((i == plate) as u8 as f32 - *w) * k;
        }
        self.v += (if quiet { QUIET_V * PLATE_V } else { PLATE_V } - self.v) * k;
        self.heat += (tier as f32 - self.heat) * k;
    }

    /// How much the scene dims (1 = normal), for the amp and the highway's own lights.
    pub fn dim(&self) -> f32 {
        self.v / PLATE_V
    }
}

/// The stage pictures shrunk for Settings' previews (P54.29), made once per context.
fn thumbs(ctx: &Context) -> Vec<TextureHandle> {
    let id = egui::Id::new("hw-backdrop-thumbs");
    if let Some(t) = ctx.data(|d| d.get_temp::<Vec<TextureHandle>>(id)) {
        return t;
    }
    let t: Vec<TextureHandle> = PLATE_BYTES
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let im = image::load_from_memory(b)
                .expect("highway skin asset")
                .thumbnail(224, 128)
                .to_rgba8();
            let size = [im.width() as usize, im.height() as usize];
            ctx.load_texture(
                format!("hw-thumb{i}"),
                ColorImage::from_rgba_unmultiplied(size, im.as_raw()),
                TextureOptions::LINEAR,
            )
        })
        .collect();
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// A background's preview for Settings (P54.29, D481): its picture (Live: three of its stages side by side; Plain and
/// Light their colours) cover-fitted into `r`, under a small sketch of the highway's strings and two notes in the
/// colours that background draws them in (ink on Light).
pub fn preview(p: &Painter, r: Rect, b: Backdrop) {
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    let cover = |t: &TextureHandle, dst: Rect| {
        let s = t.size_vec2();
        let (ta, wa) = (s.x / s.y, dst.width() / dst.height().max(1.0));
        let uv = if wa > ta {
            let h = ta / wa;
            Rect::from_min_max(pos2(0.0, (1.0 - h) * 0.6), pos2(1.0, (1.0 - h) * 0.6 + h))
        } else {
            let w = wa / ta;
            Rect::from_min_max(pos2((1.0 - w) / 2.0, 0.0), pos2((1.0 + w) / 2.0, 1.0))
        };
        image(&p, t.id(), dst, uv, grey(PLATE_V * 1.25, 1.0));
    };
    match b {
        Backdrop::Plain => {
            p.rect_filled(r, 0.0, PLAIN_BG);
        }
        Backdrop::Light => light_bg(&p, r),
        Backdrop::Live => {
            let t = thumbs(p.ctx());
            for (k, i) in [BLUE, WHITE, HEAT[0]].into_iter().enumerate() {
                let w = r.width() / 3.0;
                cover(
                    &t[i],
                    Rect::from_min_size(pos2(r.min.x + k as f32 * w, r.min.y), vec2(w, r.height())),
                );
            }
        }
        _ => {
            let t = thumbs(p.ctx());
            cover(&t[b.plate().unwrap_or(BLUE)], r);
        }
    }
    // the sketch: six strings converging toward the far end, two gems
    let light = b.is_light();
    let (w, h) = (r.width(), r.height());
    for s in 0..6 {
        let y = r.min.y + h * (0.5 + 0.075 * s as f32);
        let c = GAME.str_lit[s];
        let c = if light {
            super::gfx::ink(c, 0.9)
        } else {
            super::gfx::add(c, 0.85)
        };
        p.line_segment(
            [pos2(r.min.x + 0.08 * w, y), pos2(r.max.x - 0.04 * w, y)],
            Stroke::new(1.0, c),
        );
    }
    for (s, fx) in [(1usize, 0.38f32), (4, 0.64)] {
        let y = r.min.y + h * (0.5 + 0.075 * s as f32);
        let g = Rect::from_center_size(pos2(r.min.x + fx * w, y), vec2(0.09 * w, 0.075 * h));
        p.rect_filled(g, 2.0, GAME.face_top[s]);
        p.rect_stroke(g, 2.0, Stroke::new(1.0, GAME.rim[s]), egui::StrokeKind::Inside);
    }
}

/// Premultiplied grey `g` at opacity `a`.
fn grey(g: f32, a: f32) -> Color32 {
    let c = (g.clamp(0.0, 1.0) * a * 255.0) as u8;
    Color32::from_rgba_premultiplied(c, c, c, (a * 255.0) as u8)
}

fn image(p: &Painter, tex: TextureId, r: Rect, uv: Rect, tint: Color32) {
    let mut m = Mesh::with_texture(tex);
    m.add_rect_with_uv(r, uv, tint);
    p.add(Shape::mesh(m));
}

/// The plates drawn this frame (weight over 0.004), heaviest first.
fn shown(look: &Look) -> Vec<usize> {
    let mut order: Vec<usize> = (0..6).filter(|&i| look.w[i] > 0.004).collect();
    order.sort_by(|a, b| look.w[*b].total_cmp(&look.w[*a]));
    order
}

/// The stage behind the highway: the plates in their shares, cover-fitted to the well; Plain: the dark backdrop.
pub fn background(p: &Painter, well: Rect, tex: &Tex, look: &Look, backdrop: Backdrop) {
    if backdrop == Backdrop::Plain {
        p.rect_filled(well, 14.0, PLAIN_BG);
        return;
    }
    if backdrop == Backdrop::Light {
        light_bg(p, well);
        return;
    }
    p.rect_filled(well, 14.0, Color32::BLACK);
    let order = shown(look);
    let mut sum = 0.0;
    for (n, &i) in order.iter().enumerate() {
        let t = &tex.plates[i];
        let s = t.size_vec2();
        let (ta, wa) = (s.x / s.y, well.width() / well.height().max(1.0));
        // cover: crop the plate's sides or top/bottom (keeping the lower part, where the stage is)
        let uv = if wa > ta {
            let h = ta / wa;
            Rect::from_min_max(pos2(0.0, (1.0 - h) * 0.6), pos2(1.0, (1.0 - h) * 0.6 + h))
        } else {
            let w = wa / ta;
            Rect::from_min_max(pos2((1.0 - w) / 2.0, 0.0), pos2((1.0 + w) / 2.0, 1.0))
        };
        sum += look.w[i];
        let a = if n == 0 { 1.0 } else { look.w[i] / sum };
        image(p, t.id(), well, uv, grey(look.v, a));
    }
}

/// Light's backdrop: three bands of `LIGHT_BG` blended top to bottom (the horizon at 45%).
fn light_bg(p: &Painter, well: Rect) {
    let mut m = Mesh::default();
    let ys = [well.min.y, well.min.y + 0.45 * well.height(), well.max.y];
    for (y, c) in ys.into_iter().zip(LIGHT_BG) {
        m.colored_vertex(pos2(well.min.x, y), c);
        m.colored_vertex(pos2(well.max.x, y), c);
    }
    for k in 0..2u32 {
        let i = 2 * k;
        m.add_triangle(i, i + 1, i + 3);
        m.add_triangle(i, i + 3, i + 2);
    }
    p.add(Shape::mesh(m));
}

/// The amp stack at the stage's left edge, like the game's (screen-anchored, so it never stands behind the notes),
/// drifting a little as the camera pans (unless `drift` is off: Still); `glow` lights its cones and tubes (added light).
pub fn amp(p: &Painter, v: &View, tex: &Tex, glow: f32, dim: f32, drift: bool) {
    let well = v.well;
    let s = tex.amp.size_vec2();
    let drift = if drift {
        (v.eye().x - 10.0) * well.width() * 0.004
    } else {
        0.0
    };
    let r = amp_rect(well, s.x / s.y, drift);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    image(p, tex.amp.id(), r, uv, grey(0.85 * dim, 1.0));
    let g = (glow.clamp(0.0, 2.0) * 255.0 * 0.5) as u8;
    image(
        p,
        tex.amp_glow.id(),
        r,
        uv,
        Color32::from_rgba_premultiplied(g, g, g, 0),
    );
}

/// Where the amp stands: its size from the well's height, but no taller than a 16:9 well of this width allows (the
/// camera frames the highway by `min(width, height·16/9)`, so in a tall or narrow window the notes shrink with the
/// width and a full-height amp would stand in front of them; P53.4).
fn amp_rect(well: Rect, aspect: f32, drift: f32) -> Rect {
    let h = AMP_H * well.height().min(well.width() * 9.0 / 16.0);
    Rect::from_min_size(
        pos2(
            well.min.x - 0.05 * well.width() - drift,
            well.min.y + AMP_FOOT * well.height() - h,
        ),
        vec2(h * aspect, h),
    )
}

/// Embers rising over the stage and a warm haze from below, at heat `k` (0..1, the on-fire step).
pub fn embers(p: &Painter, well: Rect, now: f64, k: f32) {
    if k <= 0.01 {
        return;
    }
    let (w, h) = (well.width(), well.height());
    let haze = Color32::from_rgba_premultiplied((70.0 * k) as u8, (26.0 * k) as u8, (6.0 * k) as u8, 0);
    let mut m = Mesh::default();
    for (pt, c) in [
        (pos2(well.min.x, well.min.y + h * 0.45), Color32::TRANSPARENT),
        (pos2(well.max.x, well.min.y + h * 0.45), Color32::TRANSPARENT),
        (pos2(well.max.x, well.max.y), haze),
        (pos2(well.min.x, well.max.y), haze),
    ] {
        m.vertices.push(Vertex {
            pos: pt,
            uv: egui::epaint::WHITE_UV,
            color: c,
        });
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
    let n = (220.0 * k) as u32;
    for i in 0..n {
        let r = |j: u32| (mix64(u64::from(i) * 8 + u64::from(j)) % 10_000) as f32 / 10_000.0;
        let speed = 0.08 + 0.12 * r(1);
        let u = ((now as f32 * speed + r(2)) % 1.0 + 1.0) % 1.0;
        let x = well.min.x + r(0) * w + (u * 9.0 + r(3) * 6.0).sin() * 14.0;
        let y = well.max.y - u * h * 1.05;
        let len = (2.0 + 6.0 * r(4)) * (h / 1000.0);
        let a = k * (1.0 - u).powf(0.7) * (0.5 + 0.5 * r(5));
        let c = Color32::from_rgba_premultiplied(
            (255.0 * a) as u8,
            ((120.0 + 100.0 * r(6)) * a) as u8,
            (50.0 * a) as u8,
            0,
        );
        // a short hot spark in a soft glow
        let sz = (1.5 + 2.0 * r(7)) * (h / 1000.0);
        let soft = Color32::from_rgba_premultiplied(c.r() / 5, c.g() / 6, c.b() / 6, 0);
        p.circle_filled(pos2(x, y), sz * 3.0, soft);
        p.line_segment([pos2(x, y), pos2(x - len * 0.25, y + len)], Stroke::new(sz, c));
    }
}

/// A gem's cell in its material's atlas (low E first).
pub fn gem_uv(s: usize) -> Rect {
    Rect::from_min_max(pos2(s as f32 / 6.0, 0.0), pos2((s + 1) as f32 / 6.0, 1.0))
}

impl Tex {
    pub fn gems(&self, material: usize) -> TextureId {
        self.gems[material.min(2)].id()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tall_window_keeps_the_amp_small_and_left() {
        // 16:9 and wider: as before (a share of the height)
        let wide = Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1000.0));
        assert!((amp_rect(wide, 1.2, 0.0).height() - AMP_H * 1000.0).abs() < 1e-3);
        // a tall window (980x1150): sized from the width, so it stays in the left third, clear of the lanes
        let tall = Rect::from_min_size(pos2(0.0, 0.0), vec2(980.0, 1150.0));
        let r = amp_rect(tall, 1.2, 0.0);
        assert!((r.height() - AMP_H * 980.0 * 9.0 / 16.0).abs() < 1e-3);
        assert!(r.max.x < tall.width() / 3.0, "{r:?}");
        // its foot stays where it was
        assert!((r.max.y - AMP_FOOT * 1150.0).abs() < 1e-3);
    }

    #[test]
    fn the_embers_hash_spreads() {
        let a: Vec<u64> = (0..64).map(|i| mix64(i) % 10_000).collect();
        let mut b = a.clone();
        b.sort();
        b.dedup();
        assert!(b.len() > 60);
    }

    #[test]
    fn the_hash_is_stable() {
        // FNV-1a's published test vector: the look must not change between builds or machines
        assert_eq!(fnv("a"), 0xaf63_dc4c_8601_ec8c);
    }

    /// A song with a solo, a "noguitar" break and a stage swap.
    fn song() -> Arrangement {
        let mut arr = Arrangement {
            artist: "Test".into(),
            title: "Heat".into(),
            name: "Lead".into(),
            song_length: 200.0,
            ..Default::default()
        };
        for (number, (name, start, end)) in [
            ("verse", 0.0, 60.0),
            ("solo", 60.0, 90.0),
            ("noguitar", 90.0, 110.0),
            ("chorus", 110.0, 200.0),
        ]
        .into_iter()
        .enumerate()
        {
            arr.sections.push(qrs_formats::model::Section {
                name: name.into(),
                number: number as i32,
                start,
                end,
            });
        }
        arr
    }

    /// Steps over the song at 60 fps, the streak climbing past every heat step from the solo on; `see` each frame.
    fn play(look: &mut Look, backdrop: Backdrop, mut see: impl FnMut(&Look)) {
        let dt = 1.0 / 60.0;
        for f in 0..(200 * 60) {
            let now = f as f64 * dt as f64;
            let streak = if now >= 60.0 {
                ((now - 60.0) * 2.0) as usize
            } else {
                0
            };
            look.step(now, streak, dt, backdrop);
            see(look);
        }
    }

    #[test]
    fn live_changes_plate_and_heat() {
        let mut look = Look::new(&song());
        let (mut plates, mut hot) = (Vec::new(), 0.0f32);
        play(&mut look, Backdrop::Live, |l| {
            let top = shown(l)[0];
            if !plates.contains(&top) {
                plates.push(top);
            }
            hot = hot.max(l.heat);
        });
        assert!(plates.len() >= 3, "live moves through stages: {plates:?}");
        assert!(hot > 2.5, "live heats up: {hot}");
    }

    #[test]
    fn still_never_changes_plate_or_heat() {
        let mut look = Look::new(&song());
        // even from a hot, mid-crossfade Live look
        look.step(100.0, 120, 0.3, Backdrop::Live);
        let material = look.material;
        play(&mut look, Backdrop::Still, |l| {
            assert_eq!(shown(l), vec![BLUE], "one plate, the blue");
            assert_eq!(l.w[BLUE], 1.0);
            assert_eq!(l.heat, 0.0, "no heat");
            assert_eq!(l.dim(), 1.0, "no dimming");
            assert_eq!(l.material, material, "the notes keep their material");
        });
    }

    /// The plate images one `background` call draws, the look caught mid-crossfade into the solo.
    fn plates_drawn(backdrop: Backdrop) -> usize {
        let ctx = Context::default();
        ctx.begin_pass(Default::default());
        let tex = Tex::load(&ctx);
        let ids: Vec<TextureId> = tex.plates.iter().map(|t| t.id()).collect();
        let mut look = Look::new(&song());
        look.step(60.5, 0, 0.5, backdrop);
        let p = ctx.layer_painter(egui::LayerId::background());
        let well = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 450.0));
        background(&p, well, &tex, &look, backdrop);
        let mut out = ctx.end_pass();
        out.textures_delta.clear();
        out.shapes
            .iter()
            .filter(|s| matches!(&s.shape, Shape::Mesh(m) if ids.contains(&m.texture_id)))
            .count()
    }

    #[test]
    fn plain_draws_no_plate_and_still_one() {
        assert_eq!(plates_drawn(Backdrop::Live), 2, "live crossfades two plates");
        assert_eq!(plates_drawn(Backdrop::Still), 1);
        assert_eq!(plates_drawn(Backdrop::Plain), 0);
    }

    #[test]
    fn backdrop_keys_round_trip_and_cycle() {
        for b in Backdrop::ALL {
            assert_eq!(Backdrop::parse(b.key()), b);
        }
        assert_eq!(Backdrop::parse("nonsense"), Backdrop::Live);
        assert_eq!(Backdrop::Live.next(), Backdrop::Still);
        assert_eq!(Backdrop::Still.next(), Backdrop::White);
        assert_eq!(Backdrop::Plain.next(), Backdrop::Light);
        assert_eq!(Backdrop::Light.next(), Backdrop::Live);
    }

    /// P54.21: the looks read from config.json (words; anything else is the default), and the defaults draw the
    /// highway as it was.
    #[test]
    fn looks_from_the_config() {
        let mut cfg = qrs_library::Config::default();
        assert_eq!(Tune::from(&cfg), Tune::default());
        let t = Tune::default();
        assert_eq!((t.sat, t.val, t.veil_a, t.glow), (1.0, 1.0, 0.0, 1.0));
        assert_eq!(
            t.note(Color32::from_rgb(200, 30, 40)),
            Color32::from_rgb(200, 30, 40)
        );
        for l in LOOK_STEPS {
            for (i, w) in l.words.iter().enumerate() {
                assert_eq!(l.parse(w), i, "{}", l.key);
            }
            assert_eq!(l.parse("nonsense"), l.default);
            assert_eq!(l.from(&cfg), l.default);
        }
        cfg.set("hw_notes", "soft");
        cfg.set("hw_shade", "darker");
        cfg.set("hw_glow", "off");
        let t = Tune::from(&cfg);
        assert!(t.sat < 1.0 && t.val < 1.0 && t.veil_a > 0.0 && t.glow == 0.0);
        // (P54.29: five shades; P54.21's words keep their meaning, darkest is darker than darker)
        let darker = t.veil_a;
        cfg.set("hw_shade", "darkest");
        assert!(Tune::from(&cfg).veil_a > darker);
        cfg.set("hw_shade", "lightest");
        let l = Tune::from(&cfg);
        assert!(l.veil != Color32::BLACK && l.veil_a > Tune::of([1, 3, 2]).veil_a);
        assert!(t.amp_dim() < 1.0);
        cfg.set("hw_glow", 3); // (not a word: the default)
        assert_eq!(Tune::from(&cfg).glow, 1.0);
    }

    /// P54.21 with P54.7: under every combination the six strings stay told apart, and the theme's judgement colours
    /// (hit / late / miss, colour-blind safe) aren't the highway's to change: the looks only touch its own palette.
    #[test]
    fn every_look_keeps_the_strings_and_judgements_apart() {
        let dist = |a: Color32, b: Color32| {
            let d = |x: u8, y: u8| (x as f32 - y as f32).powi(2);
            (d(a.r(), b.r()) + d(a.g(), b.g()) + d(a.b(), b.b())).sqrt()
        };
        for n in 0..3 {
            for sh in 0..HW_SHADE.words.len() {
                for g in 0..3 {
                    let tune = Tune::of([n, sh, g]);
                    for pal in [&GAME, &BAKELITE, &TUBE] {
                        let p = tune.pal(pal);
                        for a in 0..6 {
                            for b in a + 1..6 {
                                // (RS's own yellow and orange are only about 41 apart: kept at least 60% of
                                // what the palette has, and never closer than 25)
                                let (d, d0) = (
                                    dist(p.str_lit[a], p.str_lit[b]),
                                    dist(pal.str_lit[a], pal.str_lit[b]),
                                );
                                assert!(
                                    d >= 25.0 && d >= 0.6 * d0,
                                    "{n}{sh}{g}: strings {a} {b} only {d:.0} apart (was {d0:.0})"
                                );
                            }
                        }
                    }
                }
            }
        }
        // (the theme's own test checks hit / late / miss in every theme, P54.7; here: no look reaches them)
        let th = qrs_ui::theme::t();
        let before = (th.hit, th.late, th.miss);
        for n in 0..3 {
            let _ = Tune::of([n, n, n]).pal(&GAME);
        }
        let th = qrs_ui::theme::t();
        assert_eq!(before, (th.hit, th.late, th.miss));
    }

    /// `top` (straight alpha) over the opaque `under`.
    fn over(top: Color32, under: Color32) -> Color32 {
        let a = top.a() as f32 / 255.0;
        let top = top.to_srgba_unmultiplied();
        let f = |t: u8, u: u8| (t as f32 * a + u as f32 * (1.0 - a)).round() as u8;
        Color32::from_rgb(f(top[0], under.r()), f(top[1], under.g()), f(top[2], under.b()))
    }

    /// The light backdrop's bands under a shade's veil (as `Tune::veil` lays it on a light stage).
    fn light_grounds(shade: usize) -> Vec<Color32> {
        let t = Tune::of([1, shade, 2]);
        LIGHT_BG
            .iter()
            .map(|&bg| {
                if t.veil_a <= 0.0 {
                    return bg;
                }
                let (c, a) = if t.veil == Color32::BLACK {
                    (Color32::from_rgb(132, 144, 160), t.veil_a * 0.4)
                } else {
                    (Color32::WHITE, (t.veil_a * 1.4).min(1.0))
                };
                over(
                    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0) as u8),
                    bg,
                )
            })
            .collect()
    }

    /// P54.29 (D480): on the light highway, under every shade, every note colour set and every notes step, a lit
    /// string, a MISS / LATE word and the floor's and neck's numbers read against every band of the backdrop (3:1, the
    /// WCAG floor for large text and graphics), and the six strings stay apart (15 in RGB at the least: Tube's soft
    /// yellow and orange, 41 apart to begin with; RS's own colours 20).
    #[test]
    fn the_light_highway_reads_under_every_look() {
        use super::super::gfx::{LIGHT_FLOOR, contrast, deepen, ink};
        let dist = |a: Color32, b: Color32| {
            let d = |x: u8, y: u8| (x as f32 - y as f32).powi(2);
            (d(a.r(), b.r()) + d(a.g(), b.g()) + d(a.b(), b.b())).sqrt()
        };
        for shade in 0..HW_SHADE.words.len() {
            let floor = 3.0;
            for bg in light_grounds(shade) {
                for n in 0..3 {
                    for pal in [&GAME, &BAKELITE, &TUBE] {
                        let p = Tune::of([n, shade, 2]).pal(pal);
                        let lit: Vec<Color32> = p.str_lit.iter().map(|&c| over(ink(c, 1.0), bg)).collect();
                        for (s, &c) in lit.iter().enumerate() {
                            let r = contrast(c, bg);
                            assert!(
                                r >= floor,
                                "shade {shade} notes {n}: string {s} {r:.2}:1 on {bg:?}"
                            );
                            let w = contrast(deepen(p.str_game[s]), bg);
                            assert!(w >= floor, "shade {shade}: word on string {s} {w:.2}:1");
                        }
                        for a in 0..6 {
                            for b in a + 1..6 {
                                assert!(dist(lit[a], lit[b]) >= 15.0, "strings {a} {b} on light");
                            }
                        }
                    }
                }
                for c in [
                    LIGHT_FLOOR.floor_num[0],
                    LIGHT_FLOOR.floor_num[1],
                    LIGHT_FLOOR.neck_num_in,
                ] {
                    assert!(contrast(c, bg) >= floor, "number {c:?} on {bg:?}");
                }
            }
        }
    }

    /// P54.29 (D481): every background has a key that reads back, a label and a line; D runs through all nine and
    /// back to Live; the still ones hold their own picture, and only Plain and Light draw none.
    #[test]
    fn every_background_round_trips_and_holds_its_picture() {
        assert_eq!(Backdrop::ALL.len(), 9);
        let mut b = Backdrop::Live;
        for _ in 0..Backdrop::ALL.len() {
            assert_eq!(Backdrop::parse(b.key()), b);
            assert!(!b.label().is_empty() && !b.about().is_empty());
            b = b.next();
        }
        assert_eq!(b, Backdrop::Live);
        assert_eq!(Backdrop::parse("still"), Backdrop::Still, "P30.10's key kept");
        let plates: Vec<usize> = Backdrop::ALL.iter().filter_map(|b| b.plate()).collect();
        assert_eq!(plates.len(), 6, "each stage picture once");
        let mut sorted = plates.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 6);
        for b in Backdrop::ALL {
            assert_eq!(b.bare(), matches!(b, Backdrop::Plain | Backdrop::Light));
            if let Some(i) = b.plate() {
                let mut look = Look::new(&song());
                look.step(70.0, 120, 0.5, b);
                assert_eq!(shown(&look), vec![i], "{b:?}");
                assert_eq!(look.heat, 0.0);
            }
        }
        assert_eq!(plates_drawn(Backdrop::Light), 0);
        assert_eq!(plates_drawn(Backdrop::Fire), 1);
    }
}
