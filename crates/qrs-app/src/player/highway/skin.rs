//! The highway's skin (owner's picks, 2026-11-03; research/spec/11): stage plates (MOSS-Image), note materials and
//! speaker stacks at both sides (Blender renders of our own models), and a look that rotates by itself, with no setting: the song picks
//! its note material and home stage, the stage may swap once (at the solo, or mid-song), a solo goes dark and wide,
//! "noguitar" sections dim, and the streak heats the stage (amber, red, on fire). Deterministic: hashes of the song.

use eframe::egui::epaint::Vertex;
use eframe::egui::{
    self, Color32, ColorImage, Context, Mesh, Painter, Rect, Shape, Stroke, TextureHandle, TextureId,
    TextureOptions, pos2, vec2,
};
use qrs_formats::Arrangement;

use super::gfx::{BAKELITE, GAME, Pal, TUBE};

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
/// The speaker stack, a render in three layers (P62.17): the dark cabinets, the stage's light along their edges (white,
/// tinted per stage) and the lit valves with their bloom; the last two are light to add.
const SPEAKER_BYTES: [&[u8]; 3] = [
    include_bytes!("../../../../../assets/highway/speaker_body.webp"),
    include_bytes!("../../../../../assets/highway/speaker_rim.webp"),
    include_bytes!("../../../../../assets/highway/speaker_valve.webp"),
];

/// Plates, in `PLATE_BYTES` order.
const BLUE: usize = 0;
const WHITE: usize = 1;
const HEAT: [usize; 3] = [2, 3, 4];
const SOLO: usize = 5;
/// The speakers' height, how far under the top their foot is (behind the neck, which hides it) and how far their middle
/// is from the highway's edge (the outer part is cut off), in the camera's frame (`speaker_rect`).
const SPEAKER_H: f32 = 0.5;
const SPEAKER_FOOT: f32 = 0.885;
const SPEAKER_X: f32 = 0.053;
/// The light on the speakers' edges in each stage picture: the colour of the lamps behind them, and how much of it.
const SPEAKER_RIM: [(u32, f32); 6] = [
    (0x6e6eeb, 0.8),
    (0xaac3e1, 0.75),
    (0xffa050, 0.6),
    (0xe11e50, 0.75),
    (0xff781e, 0.6),
    (0x1e3750, 0.8),
];
/// The plates' brightness behind the highway, and in "noguitar" sections.
const PLATE_V: f32 = 0.55;
const QUIET_V: f32 = 0.45;
/// Streak (judged notes in a row) for each heat step: amber, red, on fire.
const STREAK: [usize; 3] = [25, 50, 90];

pub struct Tex {
    plates: Vec<TextureHandle>,
    gems: Vec<TextureHandle>,
    speaker: Vec<TextureHandle>,
}

/// The pictures, plates first, then the gems and the speaker's layers.
fn pictures() -> impl Iterator<Item = (String, &'static [u8])> {
    let plates = PLATE_BYTES.iter().enumerate();
    let gems = GEM_BYTES.iter().enumerate();
    let speaker = SPEAKER_BYTES.iter().enumerate();
    plates
        .map(|(i, b)| (format!("hw-plate{i}"), *b))
        .chain(gems.map(|(i, b)| (format!("hw-gems{i}"), *b)))
        .chain(speaker.map(|(i, b)| (format!("hw-speaker{i}"), *b)))
}

fn load((name, bytes): (String, &[u8]), ctx: &Context) -> TextureHandle {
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

/// The pictures being made ahead (`warm`), and the shared ones once they are.
type Making = std::thread::JoinHandle<Tex>;
thread_local! {
    static MAKING: std::cell::RefCell<Option<(u64, Making)>> = const { std::cell::RefCell::new(None) };
    static SHARED: std::cell::RefCell<Option<(u64, std::rc::Rc<Tex>)>> = const { std::cell::RefCell::new(None) };
}

/// The highway is up and waits for the rest: no more pauses between them.
static HURRY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Which app window's pictures these are (tests make many contexts).
fn whose(ctx: &Context) -> u64 {
    let id = egui::Id::new("hw-art-of");
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    ctx.data_mut(|d| {
        *d.get_temp_mut_or_insert_with(id, || NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    })
}

/// A song is being opened: the highway's pictures are decoded on another thread meanwhile, and handed to the GPU one
/// a frame, so its first frame doesn't stop to (60-100 ms, once for every song: D1068). They're kept from song to
/// song.
pub fn warm(ctx: &Context) {
    let me = whose(ctx);
    if SHARED.with_borrow(|s| s.as_ref().is_some_and(|s| s.0 == me)) || MAKING.with_borrow(|m| m.is_some()) {
        return;
    }
    let to = ctx.clone();
    let making = std::thread::Builder::new()
        .name("qrs-highway-art".into())
        .spawn(move || {
            Tex::of(pictures().map(|p| {
                let t = load(p, &to);
                to.request_repaint();
                if !HURRY.load(std::sync::atomic::Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(8));
                }
                t
            }))
        });
    MAKING.set(making.ok().map(|m| (me, m)));
}

impl Tex {
    /// The app's pictures: made ahead, or made here and now.
    pub fn shared(ctx: &Context) -> std::rc::Rc<Tex> {
        let me = whose(ctx);
        if let Some(t) = SHARED.with_borrow(|s| s.as_ref().filter(|s| s.0 == me).map(|s| s.1.clone())) {
            return t;
        }
        HURRY.store(true, std::sync::atomic::Ordering::Relaxed);
        let made = MAKING.take().filter(|m| m.0 == me).and_then(|m| m.1.join().ok());
        let t = std::rc::Rc::new(made.unwrap_or_else(|| Tex::load(ctx)));
        SHARED.set(Some((me, t.clone())));
        t
    }

    pub fn load(ctx: &Context) -> Tex {
        Tex::of(pictures().map(|p| load(p, ctx)))
    }

    fn of(mut all: impl Iterator<Item = TextureHandle>) -> Tex {
        Tex {
            plates: all.by_ref().take(PLATE_BYTES.len()).collect(),
            gems: all.by_ref().take(GEM_BYTES.len()).collect(),
            speaker: all.take(SPEAKER_BYTES.len()).collect(),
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
    /// Plates crossfading with the song, sections and streak heat; the speakers' valves answering the playing; embers and haze on fire.
    #[default]
    Live,
    /// The blue stage plate, fixed: no crossfades, heat, embers or haze; the speakers' valves don't answer hits.
    Still,
    /// The other stage pictures, each held still as Still holds the blue one.
    White,
    Amber,
    Red,
    Fire,
    Night,
    /// A dark backdrop, no plates and no speakers.
    Plain,
    /// A light backdrop (a pale stage floor), no plates and no speakers; the highway drawn in ink.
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

    /// No picture and no speakers.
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

/// Each plate's sky (P60.2, D865): the mean sRGB colour of the band the highway's lyric line sits on (5-35% down,
/// the middle 70% across), in `PLATE_BYTES` order. A test measures the pictures again and checks these.
const PLATE_SKY: [Color32; 6] = [
    Color32::from_rgb(43, 40, 85),
    Color32::from_rgb(110, 132, 154),
    Color32::from_rgb(105, 68, 39),
    Color32::from_rgb(45, 2, 12),
    Color32::from_rgb(54, 26, 10),
    Color32::from_rgb(11, 16, 23),
];

/// `sky_ground` for a background at rest (no song's look yet: Live as its blue home stage).
pub fn still_sky(backdrop: Backdrop, tune: &Tune) -> Color32 {
    let mut w = [0.0; 6];
    w[backdrop.plate().unwrap_or(BLUE)] = 1.0;
    sky_ground(backdrop, &w, PLATE_V, tune)
}

/// Every sky the lyric line can sit on (the tests'): each background (Live through each of its stages, at full
/// brightness and in a quiet section) under each shade.
#[cfg(test)]
pub fn every_sky() -> Vec<(String, Color32)> {
    let mut out = Vec::new();
    for shade in 0..HW_SHADE.words.len() {
        let tune = Tune::of([HW_NOTES.default, shade, HW_GLOW.default]);
        for b in Backdrop::ALL {
            if b == Backdrop::Live {
                for i in 0..6 {
                    for v in [PLATE_V, QUIET_V * PLATE_V] {
                        let mut w = [0.0; 6];
                        w[i] = 1.0;
                        out.push((
                            format!("live plate {i} v {v} shade {shade}"),
                            sky_ground(b, &w, v, &tune),
                        ));
                    }
                }
            } else {
                out.push((format!("{} shade {shade}", b.key()), still_sky(b, &tune)));
            }
        }
    }
    out
}

/// The colour behind the highway's lyric line (P60.2, D865): the stage's sky under the toolbar as the background
/// draws it this frame. The plates in their shares (`w`, Live's crossfades) at their brightness `v`, Plain's and
/// Light's own colours, then the shade's veil over it, as `Tune::veil` lays it.
pub fn sky_ground(backdrop: Backdrop, w: &[f32; 6], v: f32, tune: &Tune) -> Color32 {
    let mix = |a: Color32, b: Color32, k: f32| {
        let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k.clamp(0.0, 1.0)).round() as u8;
        Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
    };
    let base = match backdrop {
        Backdrop::Plain => PLAIN_BG,
        // (the band sits round a fifth of the way down: the sky's colour most of the way to the floor's)
        Backdrop::Light => mix(LIGHT_BG[0], LIGHT_BG[1], 0.45),
        _ => {
            let sum: f32 = w.iter().sum::<f32>().max(1e-3);
            let ch = |f: fn(Color32) -> u8| {
                let c: f32 = w.iter().zip(PLATE_SKY).map(|(k, c)| k * f(c) as f32).sum::<f32>() / sum;
                (c * v.clamp(0.0, 1.0)).round().clamp(0.0, 255.0) as u8
            };
            Color32::from_rgb(ch(|c| c.r()), ch(|c| c.g()), ch(|c| c.b()))
        }
    };
    if tune.veil_a <= 0.0 {
        return base;
    }
    let (c, a) = match (backdrop.is_light(), tune.veil == Color32::BLACK) {
        (false, _) => (tune.veil, tune.veil_a),
        (true, true) => (Color32::from_rgb(132, 144, 160), tune.veil_a * 0.4),
        (true, false) => (Color32::WHITE, tune.veil_a * 1.4),
    };
    mix(base, c, a.min(1.0))
}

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
/// The soft light around things: the strings' and notes' halos, the speakers' valves, the embers and haze. A hit's flash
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
        let m = |a: &[Color32; 8]| a.map(|c| self.note(c));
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

    /// How much the background's own light (the speakers) is kept: darker dims it with the veil.
    pub fn speaker_dim(&self) -> f32 {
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

    /// The colour behind the lyric line this frame (`sky_ground`, P60.2).
    pub fn sky(&self, backdrop: Backdrop, tune: &Tune) -> Color32 {
        sky_ground(backdrop, &self.w, self.v, tune)
    }

    /// How much the scene dims (1 = normal), for the speakers and the highway's own lights.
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

/// How much a hit `age` seconds ago lifts the valves (0..1): up in 40 ms, then a soft fall over half a second, so fast
/// playing keeps them up instead of flickering.
pub fn hit_lift(age: f32) -> f32 {
    (age / 0.04).clamp(0.0, 1.0) * (1.0 - age / 0.5).clamp(0.0, 1.0).powi(2)
}

/// The valves' brightness: at rest, up with the streak's heat (0..3) and a little with each hit (`hit_lift`); the Glow
/// setting halves it at Off. Never over 1, so a hit still shows at the top of a streak.
fn valves(heat: f32, hit: f32, glow: f32) -> f32 {
    (0.72 + 0.12 * (heat / 3.0).clamp(0.0, 1.0) + 0.16 * hit.clamp(0.0, 1.0))
        * (0.5 + 0.5 * glow.clamp(0.0, 1.0))
}

/// The light on the speakers' edges this frame: each stage's in its share of the background.
fn speaker_light(look: &Look) -> [f32; 3] {
    let sum = look.w.iter().sum::<f32>().max(1e-3);
    let mut c = [0.0; 3];
    for (w, (hex, k)) in look.w.iter().zip(SPEAKER_RIM) {
        for (n, c) in c.iter_mut().enumerate() {
            *c += w / sum * k * ((hex >> (16 - 8 * n)) & 255) as f32;
        }
    }
    c
}

/// A speaker stack at each side of the stage (P62.17, D1114, the owner's pick; an amp slid about at the left before):
/// dark, lit from behind in the stage's colour as the stage is, its valves warm. They stand still, and are drawn under
/// the floor and the neck, which hides their feet. `hit` as `hit_lift`, `glow` the setting.
pub fn speakers(p: &Painter, well: Rect, tex: &Tex, look: &Look, hit: f32, glow: f32, dim: f32) {
    let s = tex.speaker[0].size_vec2();
    let light = |c: [f32; 3], k: f32| {
        let f = |c: f32| (c * k * dim).clamp(0.0, 255.0) as u8;
        Color32::from_rgba_premultiplied(f(c[0]), f(c[1]), f(c[2]), 0)
    };
    let tints = [
        grey(0.8 * dim, 1.0),
        light(speaker_light(look), 1.0),
        light([255.0; 3], valves(look.heat, hit, glow)),
    ];
    for right in [false, true] {
        let r = speaker_rect(well, s.x / s.y, right);
        // (the right one is the left one mirrored)
        let (a, b) = if right { (1.0, 0.0) } else { (0.0, 1.0) };
        let uv = Rect::from_min_max(pos2(a, 0.0), pos2(b, 1.0));
        for (t, tint) in tex.speaker.iter().zip(tints) {
            image(p, t.id(), r, uv, tint);
        }
    }
}

/// Where a stack stands. Sizes come from the camera's frame (`View::new`: as tall as the highway, but no more than a 16:9
/// one of its width), so in a tall or narrow window they shrink with the notes, and on an ultrawide they keep to the
/// edges. They don't follow the camera, not even the small lift
/// that keeps the numbers on screen in a short window (`View::keep_numbers`): it moves with the hand.
fn speaker_rect(well: Rect, aspect: f32, right: bool) -> Rect {
    let unit = well.height().min(well.width() * 9.0 / 16.0);
    let neck = super::view::ANCHOR_Y;
    let foot = well.min.y + neck * well.height() - (neck - SPEAKER_FOOT) * unit;
    let h = SPEAKER_H * unit;
    let x = if right {
        well.max.x - SPEAKER_X * unit
    } else {
        well.min.x + SPEAKER_X * unit
    };
    Rect::from_min_max(
        pos2(x - h * aspect / 2.0, foot - h),
        pos2(x + h * aspect / 2.0, foot),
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

/// A gem's cell in its material's atlas (low E first, then the low B's and the low F#'s; `Pen::si`).
pub fn gem_uv(s: usize) -> Rect {
    Rect::from_min_max(pos2(s as f32 / 8.0, 0.0), pos2((s + 1) as f32 / 8.0, 1.0))
}

impl Tex {
    pub fn gems(&self, material: usize) -> TextureId {
        self.gems[material.min(2)].id()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P62.17: a stack at each side, the same distance in, its foot behind the neck; in a tall window they shrink with
    /// the notes (each under an eighth of the width at every shape), on an ultrawide they keep to the edges.
    #[test]
    fn the_speakers_keep_to_the_sides() {
        for (w, h) in [
            (1920.0, 1000.0),
            (1920.0, 1080.0),
            (980.0, 1150.0),
            (680.0, 610.0),
            (3440.0, 1440.0),
        ] {
            let well = Rect::from_min_size(pos2(30.0, 20.0), vec2(w, h));
            let (l, r) = (speaker_rect(well, 0.437, false), speaker_rect(well, 0.437, true));
            assert!(
                (l.min.x - well.min.x + r.max.x - well.max.x).abs() < 1e-2,
                "{w}x{h}: {l:?} {r:?}"
            );
            let shows = l.max.x - well.min.x;
            assert!(shows > 0.0 && shows <= 0.1 * w, "{w}x{h}: {shows}");
            assert!(l.min.x < well.min.x, "cut off by the edge");
            assert!((l.height() / l.width() - 1.0 / 0.437).abs() < 1e-3);
            assert!(
                l.max.y > well.min.y + 0.88 * h && l.max.y < well.min.y + super::super::view::ANCHOR_Y * h
            );
        }
    }

    /// P62.17: the valves rise with the streak and a hit still shows at its top; the edges take the stage's light.
    #[test]
    fn the_speakers_answer_the_playing_and_the_stage() {
        assert!(valves(3.0, 0.0, 1.0) > valves(0.0, 0.0, 1.0));
        for heat in [0.0, 3.0] {
            assert!(valves(heat, 1.0, 1.0) > 1.15 * valves(heat, 0.0, 1.0) && valves(heat, 1.0, 1.0) <= 1.0);
        }
        assert!(valves(0.0, 0.0, 0.0) < 0.6 * valves(0.0, 0.0, 1.0));
        assert!(hit_lift(0.0) == 0.0 && hit_lift(0.04) > 0.8 && hit_lift(0.25) < 0.3 && hit_lift(0.6) == 0.0);
        let mut look = Look::new(&song());
        look.step(0.0, 0, 1.0, Backdrop::Red);
        let red = speaker_light(&look);
        assert!(red[0] > 2.0 * red[2], "{red:?}");
        look.step(0.0, 0, 1.0, Backdrop::Still);
        let blue = speaker_light(&look);
        assert!(blue[2] > 2.0 * blue[0], "{blue:?}");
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

    /// P60.2 (D865): the plates' sky colours are the pictures' own, measured again here.
    #[test]
    fn the_plate_skies_are_measured() {
        for (i, bytes) in PLATE_BYTES.iter().enumerate() {
            let im = image::load_from_memory(bytes).expect("plate").to_rgb8();
            let (w, h) = (im.width(), im.height());
            let (x0, x1, y0, y1) = (w * 15 / 100, w * 85 / 100, h * 5 / 100, h * 35 / 100);
            let mut sum = [0u64; 3];
            let mut n = 0u64;
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = im.get_pixel(x, y);
                    for k in 0..3 {
                        sum[k] += p[k] as u64;
                    }
                    n += 1;
                }
            }
            let c = PLATE_SKY[i];
            for (k, want) in [c.r(), c.g(), c.b()].into_iter().enumerate() {
                let got = (sum[k] as f64 / n as f64).round() as i32;
                assert!(
                    (got - want as i32).abs() <= 2,
                    "plate {i} channel {k}: measured {got}, table {want}"
                );
            }
        }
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
        assert!(t.speaker_dim() < 1.0);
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
                        for a in 0..8 {
                            for b in a + 1..8 {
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
                        for a in 0..8 {
                            for b in a + 1..8 {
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

    /// F4: a song's first highway frame makes no pictures of its own: they were made while it was being opened, and
    /// the next song has the same ones.
    #[test]
    fn the_pictures_are_made_ahead_and_shared() {
        let ctx = Context::default();
        let made = |ctx: &Context| ctx.tex_manager().read().allocated().count();
        let none = made(&ctx);
        warm(&ctx);
        let here = made(&ctx);
        assert!(here <= none + 1, "made on this thread");
        let a = Tex::shared(&ctx);
        let all = made(&ctx);
        assert_eq!(
            all - none,
            PLATE_BYTES.len() + GEM_BYTES.len() + SPEAKER_BYTES.len()
        );
        warm(&ctx);
        let b = Tex::shared(&ctx);
        assert_eq!(made(&ctx), all, "made again");
        assert_eq!(
            (a.plates[0].id(), a.speaker[0].id()),
            (b.plates[0].id(), b.speaker[0].id())
        );
    }
}
