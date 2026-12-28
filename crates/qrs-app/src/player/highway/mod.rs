//! The 3D highway (owner request, D32; rebuilt as RS2014's in P30, D78): a true 3D world in string-gap
//! units seen through one pinhole camera (`view`), notes travelling on their own strings straight to their frets,
//! chords as upright glass boxes over the hand's window, the anchor zones scrolling in on the floor, strings in three
//! states with additive halos, hits flashing the fret wires. Measured from RS footage and the game's own object
//! data (research folder `research/spec/00..05`); our own drawing code, colours as numbers (D35). "Invert strings"
//! puts the low E at the bottom (RS's own option). Notes take the scorer's judgements (the tab's glyph
//! groups). The camera follows the hand (`qrs_analysis::hwcamera::RsCamera`), or the planned "Steady" one (D32).

use qrs_ui::tip::Tip;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Instant;

/// The effects' clock (seconds): a frame-sequence render's own time while one runs (so effects play frame by frame),
/// else the wall clock.
fn clock() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    crate::shotclock::shot_now().unwrap_or_else(|| START.get_or_init(Instant::now).elapsed().as_secs_f64())
}

use eframe::egui;
use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Ui, Vec2, vec2};
use qrs_analysis::Judgement;
use qrs_analysis::chordname;
use qrs_analysis::hwcamera::{self, CamOpts, CamPlan, RsCamera};
use qrs_analysis::keyguess::Key;
use qrs_formats::Techs;
use qrs_ui::icons::{self, Icon};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};

mod gfx;
pub mod lyric_ink;
mod notes;
mod scene;
mod skin;
pub use skin::warm;
mod stage;
mod view;
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::interact;
pub use skin::{
    Backdrop, GEM_DEFAULT, GEM_SIZES, HW_SHADE, LOOK_STEPS, LookStep, NoteColours, Tune, preview,
};
pub use stage::{STAGE_KEYS, StageOpts};

use super::{Chart, ipos, mid, mid_y, snap};
use crate::library::txt;

/// Note speeds (relative; `SPEED_DEFAULT` shows as 100%): they spread notes in depth, never change when they show.
pub const SPEEDS: [f32; 7] = [0.4, 0.5, 0.65, 0.8, 1.0, 1.25, 1.6];
pub const SPEED_DEFAULT: usize = 3;
/// The camera's temper: how long it holds a view before moving.
/// The camera: RS's own (a slow spring after the hand's windows, fitted to the owner's video), or the planned
/// one (holds still, moves only in gaps; D32).
pub const CAMERAS: [&str; 2] = ["RS", "Steady"];
pub const CAMERA_DEFAULT: usize = 0;
/// The most strings the highway draws as their own lanes (an 8-string chart; P53.4, P62.18).
pub const MAX_STRINGS: usize = 8;
/// Note sizes: how much closer the camera comes than RS's (P37.6d, D143); `SIZE_DEFAULT` (1) is RS's.
/// Config "hw_size" holds the percentage (100).
pub const SIZES: [f32; 5] = [0.85, 1.0, 1.25, 1.5, 1.8];
pub const SIZE_DEFAULT: usize = 1;

/// The note size step in config ("hw_size": its percentage, a number or a string; any other: the nearest step).
/// The note boxes' size from the config (`hw_gem`, a percentage, number or text; P43.3): an index in `GEM_SIZES`.
pub fn gem_from(cfg: &qrs_library::Config) -> usize {
    let pct = match cfg.get("hw_gem") {
        Some(serde_json::Value::Number(n)) => n.as_f64(),
        Some(serde_json::Value::String(s)) => s.trim().trim_end_matches('%').parse().ok(),
        _ => None,
    };
    let Some(pct) = pct else {
        return skin::GEM_DEFAULT;
    };
    (0..GEM_SIZES.len())
        .min_by(|&a, &b| {
            (GEM_SIZES[a] as f64 * 100.0 - pct)
                .abs()
                .total_cmp(&(GEM_SIZES[b] as f64 * 100.0 - pct).abs())
        })
        .unwrap_or(skin::GEM_DEFAULT)
}

pub fn size_from(cfg: &qrs_library::Config) -> usize {
    let pct = match cfg.get("hw_size") {
        Some(serde_json::Value::Number(n)) => n.as_f64(),
        Some(serde_json::Value::String(s)) => s.trim().trim_end_matches('%').parse().ok(),
        _ => None,
    };
    let Some(pct) = pct else {
        return SIZE_DEFAULT;
    };
    let off = |i: usize| (SIZES[i] as f64 * 100.0 - pct).abs();
    (0..SIZES.len())
        .min_by(|&a, &b| off(a).total_cmp(&off(b)))
        .unwrap_or(SIZE_DEFAULT)
}

/// A note size as the toolbar and Settings show it.
pub fn size_label(i: usize) -> String {
    format!("{}%", (SIZES[i.min(SIZES.len() - 1)] * 100.0).round() as i64)
}

/// A note size's percentage (for config).
pub fn size_pct(i: usize) -> i64 {
    (SIZES[i.min(SIZES.len() - 1)] * 100.0).round() as i64
}

/// The streak readout at the highway's top left (P37.6d, D144): the multiplier and the streak, in the score tile's
/// heat, fading out with it when the streak breaks. Set by the player each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hud {
    pub streak: u32,
    /// x1..x4; 0 when there's no score (a practice run): the streak shows alone.
    pub mult: u32,
    /// The score tile's streak level (0 below 10 notes, 1..=7 by tier; fractional while it climbs or cools).
    pub heat: f32,
}

/// What the player should do after a frame of the highway: actions, and a tooltip to show.
#[derive(Default)]
pub struct HwOut {
    pub acts: Vec<&'static str>,
    pub tip: Option<(Tip, Pos2, Align2)>,
}

impl HwOut {
    /// The window over the whole monitor (F11), on the tab's and the highway's toolbar (`bar`); lit while it is.
    pub(super) fn full_screen_key(&mut self, ui: &Ui, r: Rect, bar: &str, tip_at: Pos2) {
        let full = ui.ctx().input(|i| i.viewport().fullscreen == Some(true));
        let resp = interact(ui, r, (bar, "window_full"), Sense::click());
        let depth = if resp.is_pointer_button_down_on() {
            4.0
        } else {
            3.0
        };
        let p = ui.painter();
        paint::inset(p, r, None, depth, Fill::Base);
        let ink = match (full, resp.hovered()) {
            (true, _) => t().accent_ink,
            (_, true) => t().text,
            _ => t().caption,
        };
        icons::icon(p, Icon::Screen, mid(r), 13.0, ink);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            let label = if full { "Leave full screen" } else { "Full screen" };
            self.tip = Some((Tip::new(label).keys("F11"), tip_at, Align2::RIGHT_TOP));
        }
        if resp.clicked() {
            self.acts.push("window_full");
        }
    }
}

/// A note as the highway draws it (from the tab's glyphs, so it shares the scorer's groups).
struct HwNote {
    t: f64,
    string: i32,
    fret: i32,
    sus: f64,
    group: Option<usize>,
    tech: Techs,
    slide_to: i32,
    bend: f64,
    /// It rings on into the next note on its string.
    links: bool,
    /// The note before on its string rings on into it (a slide's landing, a bend's release): not picked again, so it's
    /// drawn as more of that note's tail, with no gem (`link_notes`; public issue #15).
    linked: bool,
    /// The bend it starts from, when linked.
    from_bend: f64,
    /// Its chord in `Cache::chords`.
    chord: Option<usize>,
    /// Its fret number shows on the floor: every fretted single note that isn't a repeat of the previous note.
    num: bool,
    /// The fretting finger the chart gives (-1 none): a small digit beside the gem (`hints`).
    finger: i32,
}

/// A chord's frame (or an arpeggio's shape).
struct HwChord {
    t: f64,
    lo: i32,
    hi: i32,
    name: String,
    /// The same chord again in the same hand shape: RS draws it as an empty frame.
    repeat: bool,
    /// All notes in this chord are fret-hand muted (a dead-string scratch strum).
    fret_mute: bool,
    /// Fingers and frets per string (-1 none).
    fingers: Vec<i32>,
    frets: Vec<i32>,
    /// The hand shape's end: a chord's frame waits at the strings until then.
    hold_end: f64,
}

struct Cache {
    id: u64,
    camera: usize,
    /// The key the chord names were numbered in (None: as charted).
    numerals: Option<Key>,
    /// The floor's fret numbers on every new single note (`Highway::every_number`), not RS's own.
    every_number: bool,
    plan: CamPlan,
    /// RS's camera over the part.
    rs: RsCamera,
    /// Sorted by time; chord notes flattened.
    notes: Vec<HwNote>,
    chords: Vec<HwChord>,
    arps: Vec<HwChord>,
    /// (start, end, fret, width).
    anchors: Vec<(f64, f64, i32, i32)>,
    /// (time, is a bar line).
    beats: Vec<(f64, bool)>,
    /// Each scorer group's note time, and the groups with a time in time order (for the streak).
    group_t: Vec<f64>,
    group_order: Vec<usize>,
    /// Each chord's notes (indices in `notes`).
    chord_notes: Vec<Vec<usize>>,
    /// Each phrase's start and the strings it uses (a bit per string).
    phrase_masks: Vec<(f64, u8)>,
    /// When the neck's window switches to each anchor: midway between the old anchor's last note and the new one's
    /// first (05 §1.4).
    switch: Vec<f64>,
    /// The song's note speed at this difficulty (RS's DynamicVisualDensity; 1.3 at full difficulty by default,
    /// lower = faster).
    density: f32,
    /// The song's look (skin.rs): its note material, stages and heat.
    look: skin::Look,
    /// The part's capo fret (0: none), drawn across the strings (P54.14).
    capo: i32,
    /// RS's stage data (P54.29): the light show, the crowd, tone changes, sections.
    stage: stage::StageData,
}

pub struct Highway {
    /// Low E at the bottom (RS's "invert strings"); off = low E on top as in RS.
    pub invert: bool,
    /// Index in `SPEEDS`.
    pub speed: usize,
    /// Index in `CAMERAS`.
    pub camera: usize,
    /// Index in `SIZES` (the note size: the camera's distance).
    pub size: usize,
    /// The player's full screen (the toolbar's key shows it; the player owns it).
    pub full: bool,
    /// Chord names as numbers in this key (the player's chord-names key); None: as charted.
    pub numerals: Option<Key>,
    /// The floor's fret numbers (P57.2, D738; config `hw_fret_numbers`, Controls › View): on every single note that
    /// isn't a repeat (PR #27's rule), or, by default, where RS prints them (D250).
    pub every_number: bool,
    /// The background: Live, a still stage picture, Plain or Light (config "hw_backdrop", Settings › Display, D).
    pub backdrop: Backdrop,
    /// The note colours (P43.2, config "hw_colours") and the note boxes' size (P43.3, an index in `GEM_SIZES`,
    /// config "hw_gem").
    pub colours: NoteColours,
    pub gem: usize,
    /// The quiet looks (P54.21, D353; config `hw_notes`, `hw_shade`, `hw_glow`): notes, background, glow.
    pub tune: Tune,
    /// RS's stage data shown (P54.29, D484; config `hw_rs_*`, all off by default).
    pub stage: StageOpts,
    /// The streak readout (the player sets it each frame).
    pub hud: Hud,
    /// The size key's card is open (the player's, P54.6), and where the toolbar drew the key this frame.
    pub pop_open: bool,
    pub size_key: Rect,
    /// The toolbar's Lyrics key (P54.21, D357): None for a song without lyrics (no key), else the band shown or not.
    pub lyrics_key: Option<bool>,
    /// The highest the highway reaches on screen this frame (its far end with a chord's box and name over the top
    /// string; a y in points): the lyric band stays above it.
    pub sky: f32,
    /// Its toolbar's plate as last drawn (messages keep left of it, P61 H5).
    pub tools_plate: Rect,
    /// The highway's lanes on screen last frame, as a staircase of rects (`View::lanes`, P54.33).
    pub lanes: Vec<Rect>,
    cache: Option<Cache>,
    /// When each scorer group was judged (for the burst / cross), cleared when its judgement goes (a seek back).
    judged: Vec<Option<(Judgement, f64)>>,
    /// The toolbar's last hover or change (it's see-through at rest, solid while in use).
    tools_used: Option<Instant>,
    /// The skin's images (loaded on the first frame) and the last frame's clock (for the look's crossfades).
    tex: Option<std::rc::Rc<skin::Tex>>,
    last_frame: Option<f64>,
}

/// The planned camera's options (the "Steady" camera).
fn cam_opts() -> CamOpts {
    CamOpts {
        max_frets: 12.0,
        comfort_frets: 8.0,
        min_hold: 10.0,
        move_cost: 1.6,
        ..CamOpts::default()
    }
}

impl Highway {
    pub fn new(invert: bool, speed: usize, camera: usize, backdrop: Backdrop) -> Highway {
        Highway {
            invert,
            speed: speed.min(SPEEDS.len() - 1),
            camera: camera.min(CAMERAS.len() - 1),
            size: SIZE_DEFAULT,
            full: false,
            numerals: None,
            every_number: false,
            backdrop,
            colours: NoteColours::default(),
            gem: skin::GEM_DEFAULT,
            tune: Tune::default(),
            stage: StageOpts::default(),
            hud: Hud::default(),
            pop_open: false,
            size_key: Rect::NOTHING,
            lyrics_key: None,
            sky: 0.0,
            lanes: Vec::new(),
            tools_plate: Rect::NOTHING,
            cache: None,
            judged: Vec::new(),
            tools_used: None,
            tex: None,
            last_frame: None,
        }
    }

    /// The note size (an index in `SIZES`).
    pub fn with_every_number(mut self, every: bool) -> Highway {
        self.every_number = every;
        self
    }

    pub fn with_size(mut self, size: usize) -> Highway {
        self.size = size.min(SIZES.len() - 1);
        self
    }

    /// One step faster (+1) or slower (-1); false at the end of the range.
    pub fn step_speed(&mut self, d: i32) -> bool {
        let n = (self.speed as i32 + d).clamp(0, SPEEDS.len() as i32 - 1) as usize;
        self.tools_used = Some(Instant::now());
        std::mem::replace(&mut self.speed, n) != n
    }

    /// One step livelier (+1) or steadier (-1); false at the end of the range. `CAMERAS` runs livelier to steadier
    /// (RS's spring, then Steady), so livelier is a lower index.
    pub fn step_camera(&mut self, d: i32) -> bool {
        let n = (self.camera as i32 - d).clamp(0, CAMERAS.len() as i32 - 1) as usize;
        self.tools_used = Some(Instant::now());
        std::mem::replace(&mut self.camera, n) != n
    }

    /// One step bigger (+1, the camera closer) or smaller (-1); false at the end of the range.
    pub fn step_size(&mut self, d: i32) -> bool {
        let n = (self.size as i32 + d).clamp(0, SIZES.len() as i32 - 1) as usize;
        self.tools_used = Some(Instant::now());
        std::mem::replace(&mut self.size, n) != n
    }

    /// The colour behind the lyric line over the stage this frame (P60.2, D865): the background's sky as drawn.
    pub fn sky_ground(&self) -> Color32 {
        match &self.cache {
            Some(c) => c.look.sky(self.backdrop, &self.tune),
            None => skin::still_sky(self.backdrop, &self.tune),
        }
    }

    /// The next background (`Backdrop::ALL`'s order, round to Live).
    pub fn cycle_backdrop(&mut self) -> Backdrop {
        self.tools_used = Some(Instant::now());
        self.backdrop = self.backdrop.next();
        self.backdrop
    }

    /// Back to the default speed or camera.
    pub fn reset(&mut self, camera: bool) {
        self.tools_used = Some(Instant::now());
        if camera {
            self.camera = CAMERA_DEFAULT;
        } else {
            self.speed = SPEED_DEFAULT;
        }
    }

    /// Back to the default note size (RS's camera distance).
    pub fn reset_size(&mut self) {
        self.tools_used = Some(Instant::now());
        self.size = SIZE_DEFAULT;
    }

    /// The note speed as a percentage of the default.
    pub fn speed_pct(&self) -> i64 {
        (SPEEDS[self.speed] / SPEEDS[SPEED_DEFAULT] * 100.0).round() as i64
    }

    fn cache(&mut self, chart: &Chart) -> &Cache {
        if self.cache.as_ref().is_none_or(|c| {
            c.id != chart.id
                || c.camera != self.camera
                || c.numerals != self.numerals
                || c.every_number != self.every_number
        }) {
            let numerals = self.numerals;
            let name_of = |name: &str| match numerals {
                Some(key) if !name.trim().is_empty() => chordname::name_in_key(name.trim(), key),
                _ => name.to_string(),
            };
            let shape_at = |t: f64| {
                let i = chart.shape_starts.partition_point(|&s| s <= t + 1e-3);
                (i > 0).then(|| &chart.shapes[i - 1]).filter(|s| t < s.end - 1e-3)
            };
            let any_hd = chart.chords.iter().any(|c| c.high_density);
            let opens = chart.arr.open_string_midi();
            let mut chords: Vec<HwChord> = Vec::with_capacity(chart.chords.len());
            for (i, ch) in chart.chords.iter().enumerate() {
                let fretted = ch.notes.iter().map(|n| n.fret).filter(|&f| f > 0);
                // the chart's own flag (RS's high density), but only for the same notes again (P43.1: a CDLC flagged
                // a whole verse, C5 to G5 to F5, and the changes were drawn as empty frames); charts without any
                // flags: the same chord again in the same hand shape
                let repeat = if any_hd {
                    ch.high_density && i > 0 && same_notes(&chart.chords[i - 1], ch)
                } else {
                    i > 0 && {
                        let pv = &chart.chords[i - 1];
                        pv.chord_id == ch.chord_id
                            && shape_at(ch.time).is_some_and(|s| pv.time >= s.start - 1e-3)
                    }
                };
                let fret_mute = ch.techniques.has(Techs::FRET_HAND_MUTE)
                    || (!ch.notes.is_empty() && ch.notes.iter().all(|n| n.has(Techs::FRET_HAND_MUTE)));
                chords.push(HwChord {
                    t: ch.time,
                    lo: fretted.clone().min().unwrap_or(0),
                    hi: fretted.max().unwrap_or(0),
                    name: name_of(&name_from_notes(ch, &opens, chart.arr.capo)),
                    repeat,
                    fret_mute,
                    fingers: ch.fingers.clone(),
                    frets: ch.frets.clone(),
                    hold_end: shape_at(ch.time).map_or(ch.time, |s| s.end),
                });
            }
            chords.sort_by(|a, b| a.t.total_cmp(&b.t));
            let arps = chart
                .shapes
                .iter()
                .filter(|s| s.arpeggio)
                .map(|s| {
                    let fretted = s.frets.iter().copied().filter(|&f| f > 0);
                    HwChord {
                        t: s.start,
                        lo: fretted.clone().min().unwrap_or(0),
                        hi: fretted.max().unwrap_or(0),
                        name: name_of(&super::chord_label(
                            &s.name,
                            &shape_frets(&s.frets),
                            &opens,
                            chart.arr.capo,
                        )),
                        repeat: false,
                        fret_mute: false,
                        fingers: s.fingers.clone(),
                        frets: s.frets.clone(),
                        hold_end: s.end,
                    }
                })
                .collect();
            let mut notes: Vec<HwNote> = chart
                .glyphs
                .iter()
                .map(|g| HwNote {
                    t: g.t,
                    string: g.string,
                    fret: g.fret,
                    sus: g.sus,
                    group: g.group,
                    tech: g.tech,
                    slide_to: g.slide_to,
                    bend: g.bend,
                    links: g.links,
                    linked: false,
                    from_bend: 0.0,
                    chord: g
                        .in_chord
                        .then(|| chords.partition_point(|c| c.t < g.t - 3e-3))
                        .filter(|&k| chords.get(k).is_some_and(|c| (c.t - g.t).abs() < 3e-3)),
                    num: g.numbered && !g.in_chord,
                    finger: g.finger,
                })
                .collect();
            notes.sort_by(|a, b| a.t.total_cmp(&b.t));
            link_notes(&mut notes);
            let mut an: Vec<_> = chart
                .arr
                .anchors
                .iter()
                .map(|a| (a.start, a.end, a.fret, a.width))
                .collect();
            an.sort_by(|a, b| a.0.total_cmp(&b.0));
            // each window ends where the next starts (charts stitched from difficulty levels can run ends past their
            // successors)
            for i in 0..an.len() {
                let next = an.get(i + 1).map_or(f64::INFINITY, |a| a.0);
                an[i].1 = next.max(an[i].0);
            }
            let ev = hwcamera::events(
                &notes
                    .iter()
                    .map(|n| (n.t, n.fret, n.t + n.sus))
                    .collect::<Vec<_>>(),
                &an.iter().map(|a| (a.0, a.2, a.3)).collect::<Vec<_>>(),
            );
            let plan = CamPlan::new(&ev, chart.length, &cam_opts());
            // (charts without phrases: section starts)
            let phrases: Vec<f64> = if chart.arr.phrases.is_empty() {
                chart.sections.iter().map(|s| s.start).collect()
            } else {
                chart.arr.phrases.clone()
            };
            let rs = RsCamera::new(&an, &phrases, chart.length);
            if self.every_number {
                assign_floor_numbers(&mut notes);
            } else {
                rs_floor_numbers(&mut notes, &an);
            }
            let mut chord_notes = vec![Vec::new(); chords.len()];
            for (i, n) in notes.iter().enumerate() {
                if let Some(k) = n.chord {
                    chord_notes[k].push(i);
                }
            }
            let mut phrase_masks: Vec<(f64, u8)> = Vec::with_capacity(phrases.len());
            for (k, &p0) in phrases.iter().enumerate() {
                let p1 = phrases.get(k + 1).copied().unwrap_or(f64::INFINITY);
                let i = notes.partition_point(|n| n.t < p0 - 1e-3);
                let mask = notes[i..]
                    .iter()
                    .take_while(|n| n.t < p1 - 1e-3)
                    .fold(0u8, |m, n| m | (1 << n.string.clamp(0, MAX_STRINGS as i32 - 1)));
                phrase_masks.push((p0, mask));
            }
            let switch: Vec<f64> = an
                .iter()
                .enumerate()
                .map(|(k, a)| {
                    if k == 0 {
                        return f64::MIN;
                    }
                    let i = notes.partition_point(|n| n.t < a.0 - 1e-3);
                    let first = notes.get(i).map_or(a.0, |n| n.t.min(a.1));
                    let last = if i > 0 {
                        notes[i - 1].t.max(an[k - 1].0)
                    } else {
                        an[k - 1].0
                    };
                    ((first + last) / 2.0).min(a.0)
                })
                .collect();
            let group_t: Vec<f64> = chart.glyphs.iter().fold(Vec::new(), |mut v, g| {
                if let Some(k) = g.group {
                    if v.len() <= k {
                        v.resize(k + 1, f64::NAN);
                    }
                    if v[k].is_nan() {
                        v[k] = g.t;
                    }
                }
                v
            });
            let mut group_order: Vec<usize> = (0..group_t.len()).filter(|&i| !group_t[i].is_nan()).collect();
            group_order.sort_by(|a, b| group_t[*a].total_cmp(&group_t[*b]));
            self.cache = Some(Cache {
                id: chart.id,
                camera: self.camera,
                numerals,
                every_number: self.every_number,
                plan,
                rs,
                notes,
                chords,
                arps,
                anchors: an,
                beats: chart.beats.iter().map(|b| (b.time, b.measure >= 0)).collect(),
                chord_notes,
                phrase_masks,
                switch,
                density: chart.arr.visual_density_at(chart.arr.mastery),
                look: skin::Look::new(&chart.arr),
                capo: chart.arr.capo.max(0),
                stage: stage::StageData::new(&chart.arr),
                group_t,
                group_order,
            });
        }
        self.cache.as_ref().expect("cached")
    }

    /// The camera's planned moves in this part (for the toast); None for RS's camera, a spring with no plan.
    pub fn moves(&mut self, chart: &Chart) -> Option<usize> {
        let steady = self.camera != 0;
        let n = self.cache(chart).plan.moves();
        steady.then_some(n)
    }

    /// Note when each group got its judgement, so the burst or cross plays once from that moment.
    fn track(&mut self, states: &[Option<Judgement>], now: f64) {
        let group_t: &[f64] = self.cache.as_ref().map_or(&[], |c| &c.group_t);
        self.judged.resize(states.len(), None);
        // many at once is a load or a seek, not playing: those are dated by their notes' times (their effects are over,
        // or as far along as they'd be)
        let fresh = self
            .judged
            .iter()
            .zip(states)
            .filter(|(j, s)| s.is_some() && j.is_none_or(|(k, _)| Some(k) != **s))
            .count();
        let at = |i: usize| {
            if fresh <= 8 {
                return clock();
            }
            let ago = group_t.get(i).map_or(10.0, |t| {
                if t.is_nan() {
                    10.0
                } else {
                    (now - t).clamp(0.0, 10.0)
                }
            });
            clock() - ago
        };
        for (i, (j, s)) in self.judged.iter_mut().zip(states).enumerate() {
            match (*s, *j) {
                (None, _) => *j = None,
                (Some(k), None) => *j = Some((k, at(i))),
                (Some(k), Some((was, _))) if k != was => *j = Some((k, at(i))),
                _ => {}
            }
        }
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        chart: &Chart,
        states: &[Option<Judgement>],
        now: f64,
        well: Rect,
    ) -> HwOut {
        self.cache(chart);
        self.track(states, now);
        let marks: Vec<Option<(Judgement, f32)>> = self
            .judged
            .iter()
            .map(|j| j.map(|(k, at)| (k, (clock() - at).max(0.0) as f32)))
            .collect();
        // the look: the streak so far (notes judged in a row, up to now) heats the stage (only a Live one)
        let live = self.backdrop == Backdrop::Live;
        let streak = if !live {
            0
        } else {
            let c = self.cache.as_ref().expect("cached");
            streak_at(&c.group_order, &c.group_t, states, now)
        };
        let t_clock = clock();
        let dt = self.last_frame.map_or(10.0, |l| (t_clock - l).clamp(0.0, 10.0)) as f32;
        self.last_frame = Some(t_clock);
        if self.tex.is_none() {
            let t0 = std::time::Instant::now();
            self.tex = Some(skin::Tex::shared(ui.ctx()));
            crate::app::perf_note("highway textures", t0);
        }
        if let Some(c) = self.cache.as_mut() {
            c.look.step(now, streak, dt, self.backdrop);
        }
        // the speakers' valves answer the playing: a lift on each hit (Live only: a still stage stays as it is)
        let hit = if !live {
            0.0
        } else {
            marks
                .iter()
                .flatten()
                .filter(|(j, _)| *j != Judgement::Miss)
                .map(|(_, age)| skin::hit_lift(*age))
                .fold(0.0f32, f32::max)
        };
        let backdrop = self.backdrop;
        let invert = self.invert;
        let speed = SPEEDS[self.speed] / SPEEDS[SPEED_DEFAULT];
        let n_str = chart.n_strings.clamp(4, MAX_STRINGS);
        let camera = self.camera;
        let zoom = SIZES[self.size.min(SIZES.len() - 1)];
        let tex = self.tex.clone().expect("loaded");
        let (colours, gem, tune, stage_opts) = (
            self.colours,
            skin::GEM_SIZES[self.gem.min(skin::GEM_SIZES.len() - 1)],
            self.tune,
            self.stage,
        );
        let c = self.cache(chart);
        let p = ui.painter().with_clip_rect(well);
        // the camera as (fret wire at the screen's middle, frets across)
        let cam = if camera == 0 {
            c.rs.at(now)
        } else {
            let v = c.plan.at(now);
            let (fl, fr) = (hwcamera::fret_at(v.l), hwcamera::fret_at(v.r));
            let across = (fr - fl).clamp(10.55, 14.0);
            (((fl + fr) / 2.0 + (0.5 - 0.459) * across) as f32, across as f32)
        };
        // c: seconds from the strike plane to the camera plane, from the song's DynamicVisualDensity (spec 01);
        // the speed setting divides it (a faster speed spreads notes further apart), the far end stays 4.87 D
        let c_secs = view::C_PER_DVD * c.density.max(0.3) as f64 / speed.max(0.1) as f64;
        let mut v = view::View::new(well, cam, zoom, now, c_secs, n_str, invert);
        v.keep_numbers(cam, zoom);
        let sky = v.sky(cam, zoom);
        let lanes = v.lanes(cam, zoom, 10);
        scene::draw(
            &p,
            &v,
            c,
            &marks,
            &scene::Skin {
                tex: &tex,
                hit,
                clock: t_clock,
                backdrop,
                colours,
                gem,
                tune,
                stage: stage_opts,
            },
        );
        self.sky = sky;
        self.lanes = lanes;
        // (over a dark stage the smoked glass in every theme, D1032)
        let out = if backdrop.is_light() {
            self.draw_hud(ui, well);
            self.tools(ui, well)
        } else {
            qrs_ui::theme::in_art(|| {
                self.draw_hud(ui, well);
                self.tools(ui, well)
            })
        };
        // the stage's lights and sky move paused too: 30 frames a second then (playing, the player asks for every
        // frame, D632)
        crate::repaint::request_after(ui.ctx(), crate::repaint::LIVE);
        out
    }

    /// The streak readout: a small plate at the well's top left, level with the toolbar, over the stage's sky (the
    /// highway runs to the right of the middle, so no note passes there). "×3" in the heat's colour, then the count
    /// and "streak"; it appears with the first tier (10 notes, x2) and fades as the arc cools when the streak breaks.
    fn draw_hud(&self, ui: &mut Ui, well: Rect) {
        let _steady = qrs_ui::text::steady();
        let Hud { streak, mult, heat } = self.hud;
        let show = heat.clamp(0.0, 1.0);
        if show <= 0.01 {
            return;
        }
        let ctx = ui.ctx().clone();
        let th = t();
        let dark = qrs_ui::theme::is_dark();
        let hot = |base| qrs_ui::streak::heat_color(heat, base, dark);
        let pad = px(10.0);
        let h = snap(px(26.0) + 2.0 * px(5.0));
        let mult_s = (mult > 1).then(|| format!("×{mult}"));
        let mult_st = Style::new(17.0, 800, th.text);
        let num_st = Style::new(15.0, 800, th.text);
        let cap_st = Style::new(11.0, 600, th.caption);
        let num = streak.to_string();
        let mw = mult_s.as_ref().map_or(0.0, |m| {
            text::width(&ctx, m, mult_st).ceil() + px(9.0) + px(1.0) + px(9.0)
        });
        let w = snap(
            2.0 * pad
                + mw
                + text::width(&ctx, &num, num_st).ceil()
                + px(5.0)
                + text::width(&ctx, "streak", cap_st).ceil(),
        );
        let plate = Rect::from_min_size(ipos(well.min.x + px(16.0), well.min.y + px(12.0)), vec2(w, h));
        let mut hu = ui.new_child(egui::UiBuilder::new().max_rect(plate));
        hu.multiply_opacity(show);
        let p = hu.painter().clone();
        paint::floating(&p, plate, Some(12.0));
        let cy = mid_y(plate);
        let mut x = plate.min.x + pad;
        if let Some(m) = &mult_s {
            let r = txt(
                &p,
                m,
                ipos(x, cy),
                17.0,
                hot(th.accent_ink),
                800,
                Align2::LEFT_CENTER,
                None,
            );
            x = snap(r.max.x + px(9.0));
            p.rect_filled(
                Rect::from_min_size(ipos(x, plate.min.y + px(8.0)), vec2(px(1.0), snap(h - px(16.0)))),
                0.0,
                th.line,
            );
            x = snap(x + px(1.0) + px(9.0));
        }
        let r = txt(
            &p,
            &num,
            ipos(x, cy),
            15.0,
            hot(th.text),
            800,
            Align2::LEFT_CENTER,
            None,
        );
        txt(
            &p,
            "streak",
            ipos(r.max.x + px(5.0), cy),
            11.0,
            hot(th.caption),
            600,
            Align2::LEFT_CENTER,
            None,
        );
    }

    /// The highway's toolbar, floating at its top right like the tab's (calmer since P54.6, D221): the RS Highway key
    /// (back to the tab), one quiet "Highway" key whose card (`sizepop`, the player draws it) holds note speed, note
    /// size and the camera, full view and full screen. Low E at the bottom, chord names and the background are in Controls ›
    /// View and Settings › Display (and on I, K, D). See-through at rest, solid while the pointer is on it or just
    /// after a change.
    fn tools(&mut self, ui: &mut Ui, well: Rect) -> HwOut {
        let ctx = ui.ctx().clone();
        let th = t();
        let mut out = HwOut {
            acts: Vec::new(),
            tip: None,
        };
        let (key, gap, pad) = (px(26.0), px(6.0), px(5.0));
        let rs_w = super::PlayerView::rs_highway_w(&ctx);
        // the Lyrics key, only in a song with lyrics (P54.21, D357)
        let lyr_st = Style::new(12.0, 700, th.text);
        let lyr_w = self.lyrics_key.map_or(0.0, |_| {
            snap(text::width(&ctx, LYRICS_KEY, lyr_st).ceil() + 2.0 * px(9.0))
        });
        let lyr_gap = if self.lyrics_key.is_some() {
            lyr_w + gap
        } else {
            0.0
        };
        let width_with = |label: Option<&str>| {
            let kw = super::sizepop::key_w(&ctx, label);
            (
                snap(2.0 * pad + rs_w + gap + kw + gap + lyr_gap + key + gap + key),
                kw,
            )
        };
        let (label, (w, kw)) = [Some(super::sizepop::HW_KEY), None]
            .into_iter()
            .map(|l| (l, width_with(l)))
            .find(|(_, (w, _))| *w <= well.width() - px(32.0))
            .unwrap_or_else(|| (None, width_with(None)));
        let h = snap(key + 2.0 * pad);
        let plate = Rect::from_min_size(ipos(well.max.x - px(16.0) - w, well.min.y + px(12.0)), vec2(w, h));
        self.tools_plate = plate;
        let over = ctx
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|h| plate.contains(h));
        if over || self.pop_open {
            self.tools_used = Some(Instant::now());
        }
        let busy = self.tools_used.is_some_and(|t| t.elapsed().as_secs_f32() < 1.4);
        let solid = ctx.animate_bool_with_time(egui::Id::new("hw-tools"), over || busy, 0.2);
        let mut tu = ui.new_child(egui::UiBuilder::new().max_rect(plate));
        // (at rest: see-through over the dark stage; a light theme's plate and dark inks need more of themselves to read)
        // (and over the light highway, P54.29)
        let rest = if qrs_ui::theme::is_dark() && !self.backdrop.is_light() {
            0.4
        } else {
            0.85
        };
        tu.multiply_opacity(rest + (1.0 - rest) * solid);
        let p = tu.painter().clone();
        paint::floating(&p, plate, Some(12.0));
        let cy = mid_y(plate);
        let tip_at = |r: Rect| ipos(r.max.x, plate.max.y + px(8.0));
        let mut x = plate.min.x + pad;
        // the RS Highway key first, lit (back to the tab)
        {
            let r = Rect::from_min_size(ipos(x, cy - snap(key / 2.0)), vec2(rs_w, key));
            let resp = interact(&tu, r, ("hw-tool", "rs-highway"), Sense::click());
            super::PlayerView::draw_rs_highway(&p, r, true, resp.hovered());
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                out.tip = Some((
                    Tip::new("Tab or the RS-style highway").keys("V"),
                    tip_at(r),
                    Align2::RIGHT_TOP,
                ));
            }
            if resp.clicked() {
                out.acts.push("view");
            }
            x = r.max.x + gap;
        }
        // the size key: note speed, note size and the camera in its card
        {
            let r = Rect::from_min_size(ipos(x, cy - snap(key / 2.0)), vec2(kw, key));
            let resp = super::sizepop::size_key(&tu, &p, r, "hw", label, self.pop_open);
            self.size_key = r;
            if resp.hovered() && !self.pop_open {
                out.tip = Some((
                    Tip::new("Highway: note speed, note size, camera"),
                    tip_at(r),
                    Align2::RIGHT_TOP,
                ));
            }
            if resp.clicked() {
                out.acts.push("size_pop");
            }
            x = r.max.x + gap;
        }
        // the lyric band over the stage on or off (Y)
        if let Some(on) = self.lyrics_key {
            let r = Rect::from_min_size(ipos(x, cy - snap(key / 2.0)), vec2(lyr_w, key));
            let resp = interact(&tu, r, ("hw-tool", "lyrics"), Sense::click());
            let depth = if resp.is_pointer_button_down_on() {
                4.0
            } else {
                3.0
            };
            paint::inset(&p, r, None, depth, Fill::Base);
            // (quiet: a recessed key, its word in the accent while the band shows)
            let ink = match (on, resp.hovered()) {
                (true, _) => th.accent_ink,
                (false, true) => th.text,
                (false, false) => th.caption,
            };
            txt(
                &p,
                LYRICS_KEY,
                mid(r),
                12.0,
                ink,
                700,
                Align2::CENTER_CENTER,
                None,
            );
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                let label = if on { "Hide the lyrics" } else { "Show the lyrics" };
                out.tip = Some((Tip::new(label).keys("Y"), tip_at(r), Align2::RIGHT_TOP));
            }
            if resp.clicked() {
                out.acts.push("hw_lyrics");
            }
            x = r.max.x + gap;
        }
        // full view
        {
            let r = Rect::from_min_size(ipos(x, cy - snap(key / 2.0)), Vec2::splat(key));
            let resp = interact(&tu, r, ("hw-tool", "tab_full"), Sense::click());
            let depth = if resp.is_pointer_button_down_on() {
                4.0
            } else {
                3.0
            };
            paint::inset(&p, r, None, depth, Fill::Base);
            let ink = if resp.hovered() { th.text } else { th.caption };
            icons::icon(
                &p,
                if self.full { Icon::Shrink } else { Icon::Expand },
                mid(r),
                13.0,
                ink,
            );
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                let (label, k) = if self.full {
                    ("Leave full view", "F / Esc")
                } else {
                    ("Full view: fills the window", "F")
                };
                out.tip = Some((Tip::new(label).keys(k), tip_at(r), Align2::RIGHT_TOP));
            }
            if resp.clicked() {
                out.acts.push("tab_full");
            }
            x = r.max.x + gap;
        }
        let r = Rect::from_min_size(ipos(x, cy - snap(key / 2.0)), Vec2::splat(key));
        out.full_screen_key(&tu, r, "hw-tool", tip_at(r));
        out
    }
}

/// The toolbar's Lyrics key's word.
const LYRICS_KEY: &str = "Lyrics";

/// A chord name for the highway: ♯ for # (drawn by hand). Flats stay flats: the name already follows the tuning's
/// spelling (D264; P54.39b, round 3: the highway turned Eb tuning's Gb6 back into F♯6).
fn sharp_name(name: &str) -> String {
    name.replace('#', "♯")
}

/// Notes judged in a row up to `now`: the groups in time order (`order`, by `group_t`), from the latest judged one
/// back to the last miss (groups not judged yet at the end are skipped: still coming).
fn streak_at(order: &[usize], group_t: &[f64], states: &[Option<Judgement>], now: f64) -> usize {
    let k = order.partition_point(|&i| group_t[i] <= now);
    order[..k]
        .iter()
        .rev()
        .filter(|&&i| i < states.len())
        .skip_while(|&&i| states[i].is_none())
        .take_while(|&&i| states[i].is_some_and(|j| j != Judgement::Miss))
        .count()
}

/// The hand's window at time t (first fret, width).
fn window_at(c: &Cache, t: f64) -> Option<(i32, i32)> {
    c.anchors[..c.anchors.partition_point(|a| a.0 <= t + 1e-3)]
        .last()
        .map(|a| (a.2, a.3))
}

/// A chord's frame spans its frets and the hand's window at that time.
fn chord_span(c: &Cache, ch: &HwChord) -> (i32, i32) {
    let (mut lo, mut hi) = window_at(c, ch.t).map_or((ch.lo, ch.hi), |(f, w)| (f, f + w - 1));
    if ch.hi > 0 {
        lo = lo.min(ch.lo);
        hi = hi.max(ch.hi);
    }
    (lo.max(1), hi.max(lo.max(1)))
}

impl Cache {
    /// The hand's window shown on the neck at t: it switches midway between anchors (05 §1.4).
    fn window_now(&self, t: f64) -> Option<(i32, i32)> {
        let k = self.switch.partition_point(|&s| s <= t + 1e-3);
        (k > 0).then(|| (self.anchors[k - 1].2, self.anchors[k - 1].3))
    }
}

/// Where the floor's fret numbers go (`hw_fret_numbers`).
pub const FRET_NUMBERS_KEY: &str = "hw_fret_numbers";

/// The floor's fret numbers from the config: "every" for every new single note, else RS's own (the default, D738).
pub fn every_number_from(cfg: &qrs_library::Config) -> bool {
    cfg.str(FRET_NUMBERS_KEY, "rs") == "every"
}

/// RS's own floor numbers (D250): where the chart says (its "numbered" notes, already on `num`); for a chart without
/// the flag, the first single note on each fret per anchor (`an`: start, end, fret, width; sorted).
fn rs_floor_numbers(notes: &mut [HwNote], an: &[(f64, f64, i32, i32)]) {
    if notes.iter().any(|n| n.num) {
        return;
    }
    let mut ai = 0;
    let mut seen: Vec<i32> = Vec::new();
    for n in notes.iter_mut() {
        while ai + 1 < an.len() && an[ai + 1].0 <= n.t + 1e-3 {
            ai += 1;
            seen.clear();
        }
        if n.chord.is_none() && n.fret > 0 && !seen.contains(&n.fret) {
            seen.push(n.fret);
            n.num = true;
        }
    }
}

/// Marks each note that the one before it on its string rings on into (public issue #15): that one is flagged so and
/// ends where this starts. In 150 charts all but one of 6,654 such pairs meet within 2 ms; a note after a gap is a new
/// one whatever the flag says.
fn link_notes(notes: &mut [HwNote]) {
    let mut last: HashMap<i32, usize> = HashMap::new();
    for i in 0..notes.len() {
        if let Some(&k) = last.get(&notes[i].string) {
            let p = &notes[k];
            if p.links && p.t < notes[i].t && (p.t + p.sus - notes[i].t).abs() < 0.01 {
                let bend = p.bend;
                notes[i].linked = true;
                notes[i].from_bend = bend;
            }
        }
        last.insert(notes[i].string, i);
    }
}

/// Assign floor fret numbers to single fretted notes: every note shows its fret number unless it repeats the
/// previous note (same string and fret within 2 s, with no other note or chord in between). Simultaneous single
/// notes on the same fret only print one number so they don't overdraw each other.
fn assign_floor_numbers(notes: &mut [HwNote]) {
    let mut prev: Option<(i32, i32, f64)> = None;
    let mut last_shown: Option<(i32, f64)> = None;
    for n in notes.iter_mut() {
        n.num = false;
        if n.chord.is_some() {
            prev = None;
            continue;
        }
        if n.fret <= 0 {
            prev = Some((n.string, 0, n.t));
            continue;
        }
        let same_as_prev =
            prev.is_some_and(|(ps, pf, pt)| ps == n.string && pf == n.fret && (n.t - pt) <= 2.0);
        let dup_at_same_t = last_shown.is_some_and(|(lf, lt)| lf == n.fret && (n.t - lt).abs() < 3e-3);
        if !same_as_prev && !dup_at_same_t {
            n.num = true;
            last_shown = Some((n.fret, n.t));
        }
        prev = Some((n.string, n.fret, n.t));
    }
}

/// The same strings and frets as the chord before (P43.1): only then is a chart's "repeat" flag drawn as one.
fn same_notes(a: &qrs_formats::model::Chord, b: &qrs_formats::model::Chord) -> bool {
    let key = |c: &qrs_formats::model::Chord| {
        let mut v: Vec<(i32, i32)> = c.notes.iter().map(|n| (n.string, n.fret)).collect();
        v.sort_unstable();
        v
    };
    key(a) == key(b)
}

/// A chart chord's name: its own, or with none (P43.1: a CDLC's unnamed power chords left the highway without a label
/// at each change) or a root it doesn't play, named from its notes as the chord tile names it (P54.9,
/// `chordname::shown_name`, in flats for a flat tuning; an open string under a capo sounds its fret, P54.14); empty
/// when they make no chord (one note, or its octaves).
fn name_from_notes(c: &qrs_formats::model::Chord, opens: &[i32], capo: i32) -> String {
    super::chord_label(&c.name, &super::chord_frets(c), opens, capo)
}

/// A hand shape's held strings and frets for `chord_label` (an arpeggio's name goes through the one naming rule
/// too, P54.39b: it was the chart's, raw).
fn shape_frets(frets: &[i32]) -> Vec<(usize, i32)> {
    frets
        .iter()
        .enumerate()
        .filter(|(_, f)| **f >= 0)
        .map(|(s, &f)| (s, f))
        .collect()
}

/// Round the highway's corners (P47.2, owner: the tab's well is rounded, the highway was a hard rectangle): each
/// corner outside a quarter circle of radius `r` painted in the page's colour (the theme's base, what's behind the
/// player), its edge feathered over a pixel, then a faint rim along the edge like the tab's well.
pub fn round_corners(p: &egui::Painter, well: Rect, r: f32) {
    use egui::epaint::Mesh;
    let th = t();
    let base = th.base;
    let feather = 1.0 / p.ctx().pixels_per_point();
    let n = 16;
    for (corner, centre, a0) in [
        (
            well.left_top(),
            well.left_top() + vec2(r, r),
            std::f32::consts::PI,
        ),
        (
            well.right_top(),
            well.right_top() + vec2(-r, r),
            1.5 * std::f32::consts::PI,
        ),
        (well.right_bottom(), well.right_bottom() + vec2(-r, -r), 0.0),
        (
            well.left_bottom(),
            well.left_bottom() + vec2(r, -r),
            0.5 * std::f32::consts::PI,
        ),
    ] {
        let mut m = Mesh::default();
        m.colored_vertex(corner, base);
        for k in 0..=n {
            let a = a0 + std::f32::consts::FRAC_PI_2 * k as f32 / n as f32;
            let d = vec2(a.cos(), a.sin());
            m.colored_vertex(centre + d * r, base);
            m.colored_vertex(centre + d * (r - feather), egui::Color32::TRANSPARENT);
        }
        for k in 0..n as u32 {
            let (o0, o1) = (1 + 2 * k, 3 + 2 * k);
            m.add_triangle(0, o0, o1);
            m.add_triangle(o0, o1, o1 + 1);
            m.add_triangle(o0, o1 + 1, o0 + 1);
        }
        p.add(egui::Shape::mesh(m));
    }
    p.rect_stroke(
        well,
        egui::CornerRadius::same(r.round().clamp(0.0, 255.0) as u8),
        egui::Stroke::new(1.0, gfx::alpha(egui::Color32::BLACK, 0.35)),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::model::{Chord, Note};

    fn chord(notes: &[(i32, i32)], hd: bool) -> Chord {
        Chord {
            time: 0.0,
            chord_id: 0,
            name: String::new(),
            notes: notes.iter().map(|&(s, f)| Note::new(0.0, s, f)).collect(),
            techniques: Techs::default(),
            sustain: 0.0,
            frets: vec![-1; 6],
            fingers: vec![-1; 6],
            high_density: hd,
        }
    }

    /// P53.4: the toolbar's + is livelier (RS's spring), − steadier (Steady), and the ends hold.
    #[test]
    fn the_camera_steps_the_way_its_keys_say() {
        let mut h = Highway::new(false, SPEED_DEFAULT, CAMERA_DEFAULT, Backdrop::Live);
        assert_eq!(CAMERAS[h.camera], "RS");
        assert!(!h.step_camera(1), "RS is already the liveliest");
        assert!(h.step_camera(-1));
        assert_eq!(CAMERAS[h.camera], "Steady");
        assert!(!h.step_camera(-1));
        assert!(h.step_camera(1));
        assert_eq!(CAMERAS[h.camera], "RS");
    }

    /// The streak counts back in time order from the latest judged group to the last miss, ignoring groups still
    /// to come and groups not in `states`.
    #[test]
    fn the_streak_counts_back_to_the_last_miss() {
        use Judgement::{Hit, Miss};
        // groups 0..6 at times 4, 1, 2, 3, 5, 6 (time order 1 2 3 0 4 5)
        let t: [f64; 6] = [4.0, 1.0, 2.0, 3.0, 5.0, 6.0];
        let mut order: Vec<usize> = (0..t.len()).collect();
        order.sort_by(|a, b| t[*a].total_cmp(&t[*b]));
        let st = [Some(Hit), Some(Hit), Some(Miss), Some(Hit), None, None];
        assert_eq!(streak_at(&order, &t, &st, 4.5), 2);
        // group 4 is due (t 5) but not judged yet: skipped, the streak holds
        assert_eq!(streak_at(&order, &t, &st, 5.5), 2);
        assert_eq!(streak_at(&order, &t, &st, 0.5), 0);
        // group 3 not in the states: left out (group 0 then the miss at 2)
        assert_eq!(streak_at(&order, &t, &st[..3], 4.5), 1);
    }

    /// P54.39b (round 3, D578): one chord, one name. Pride and Joy's open stab in Eb tuning, charted "Ebm/F#": the
    /// tab's name (`Chart::chord_names` and the chord tile go through `chord_label`), the highway's chord and arpeggio
    /// labels and the Shapes tile's hand shape all read Gb6, in flats, and the highway keeps the flat.
    #[test]
    fn one_chord_has_one_name_on_every_screen() {
        let opens = [39, 44, 49, 54, 58, 63];
        let mut stab = chord(&[(3, 0), (4, 0), (5, 0)], false);
        stab.name = "Ebm/F#".into();
        let held = [-1, -1, -1, 0, 0, 0];
        let tab = super::super::chord_label(&stab.name, &super::super::chord_frets(&stab), &opens, 0);
        let highway = name_from_notes(&stab, &opens, 0);
        let shape = super::super::chord_label("Ebm/F#", &shape_frets(&held), &opens, 0);
        assert_eq!(
            (tab.as_str(), highway.as_str(), shape.as_str()),
            ("Gb6", "Gb6", "Gb6")
        );
        assert_eq!(sharp_name(&highway), "Gb6", "the highway keeps the flat");
        assert_eq!(sharp_name("F#m7"), "F♯m7");
        // a chart's sharp name in a flat tuning is spelled in flats everywhere too
        let mut fifth = chord(&[(0, 5), (1, 5)], false);
        fifth.name = "G#5".into();
        assert_eq!(name_from_notes(&fifth, &opens, 0), "Ab5");
    }

    /// P43.1 (a tester's All the Small Things): a run flagged as repeats that changes shape, C5 to G5 to F5.
    #[test]
    fn a_changed_shape_is_never_a_repeat_and_gets_a_name() {
        let opens = [40, 45, 50, 55, 59, 64];
        let c5 = chord(&[(1, 3), (2, 5)], true);
        let g5 = chord(&[(0, 3), (1, 5)], true);
        let f5 = chord(&[(0, 1), (1, 3)], true);
        assert!(same_notes(&c5, &c5.clone()));
        assert!(!same_notes(&c5, &g5));
        assert!(!same_notes(&g5, &f5));
        assert_eq!(name_from_notes(&c5, &opens, 0), "C5");
        assert_eq!(name_from_notes(&g5, &opens, 0), "G5");
        assert_eq!(name_from_notes(&f5, &opens, 0), "F5");
        assert_eq!(name_from_notes(&chord(&[(0, 3)], false), &opens, 0), "");
    }

    /// P43.2/P43.3: Vivid unless set otherwise, and the box size read as Settings writes it (text) or as a number.
    #[test]
    fn note_colours_and_box_size_from_the_config() {
        let mut cfg = qrs_library::Config::default();
        assert_eq!(
            NoteColours::parse(&cfg.str("hw_colours", "vivid")),
            NoteColours::Vivid
        );
        assert_eq!(NoteColours::parse("tube"), NoteColours::Tube);
        assert_eq!(NoteColours::parse("nonsense"), NoteColours::Vivid);
        assert_eq!(gem_from(&cfg), skin::GEM_DEFAULT);
        cfg.set("hw_gem", "120");
        assert_eq!(gem_from(&cfg), 2);
        cfg.set("hw_gem", 100);
        assert_eq!(gem_from(&cfg), 0);
    }

    /// P57.2 (D738): PR #27's numbering is a switch; RS's own numbers (D250) stay the default, and a chart that
    /// flags its numbers keeps exactly those.
    #[test]
    fn rs_numbers_stay_the_default() {
        let mut cfg = qrs_library::Config::default();
        assert!(!every_number_from(&cfg));
        assert!(!Highway::new(false, 0, 0, Backdrop::Live).every_number);
        cfg.set(FRET_NUMBERS_KEY, "every");
        assert!(every_number_from(&cfg));
        cfg.set(FRET_NUMBERS_KEY, "rs");
        assert!(!every_number_from(&cfg));
        let mk = |t: f64, fret: i32, num: bool| HwNote {
            t,
            string: 0,
            fret,
            sus: 0.0,
            group: None,
            tech: Techs::NONE,
            slide_to: 0,
            bend: 0.0,
            links: false,
            linked: false,
            from_bend: 0.0,
            chord: None,
            num,
            finger: -1,
        };
        // the chart's flags kept as they are
        let mut flagged = vec![mk(1.0, 5, true), mk(1.5, 7, false), mk(2.0, 9, false)];
        rs_floor_numbers(&mut flagged, &[(0.0, 9.0, 5, 4)]);
        let shown: Vec<bool> = flagged.iter().map(|n| n.num).collect();
        assert_eq!(shown, [true, false, false]);
        // no flags: the first note on each fret per anchor
        let mut plain = vec![
            mk(1.0, 5, false),
            mk(1.5, 5, false),
            mk(2.0, 7, false),
            mk(5.0, 5, false),
        ];
        rs_floor_numbers(&mut plain, &[(0.0, 4.0, 5, 4), (4.0, 9.0, 5, 4)]);
        let shown: Vec<bool> = plain.iter().map(|n| n.num).collect();
        assert_eq!(shown, [true, false, true, true]);
    }

    #[test]
    fn floor_numbers_show_on_every_non_repeated_single_note() {
        let mk = |t: f64, string: i32, fret: i32, chord: Option<usize>| HwNote {
            t,
            string,
            fret,
            sus: 0.0,
            group: None,
            tech: Techs::NONE,
            slide_to: 0,
            bend: 0.0,
            links: false,
            linked: false,
            from_bend: 0.0,
            chord,
            num: false,
            finger: -1,
        };
        let mut notes = vec![
            mk(1.0, 0, 5, None),     // first note: shown
            mk(1.25, 0, 5, None),    // repeat same string & fret: hidden
            mk(1.5, 0, 5, None),     // repeat again: hidden
            mk(1.75, 0, 7, None),    // different fret: shown
            mk(2.0, 1, 7, None),     // same fret, different string: shown
            mk(2.25, 1, 0, None),    // open string: no floor number, resets previous note
            mk(2.5, 1, 7, None),     // back to 7 after open: shown
            mk(2.75, 0, 3, Some(0)), // chord note: no single-note number, resets previous note
            mk(3.0, 1, 7, None),     // after chord: shown
            mk(6.0, 1, 7, None),     // same note after > 2 s rest: shown
            mk(7.0, 0, 9, None),     // simultaneous double-stop same fret: first shown
            mk(7.0, 1, 9, None),     // simultaneous same fret: skip duplicate overdraw
            mk(8.0, 0, 5, None),     // simultaneous different frets: both shown
            mk(8.0, 1, 7, None),
        ];
        assign_floor_numbers(&mut notes);
        let shown: Vec<bool> = notes.iter().map(|n| n.num).collect();
        assert_eq!(
            shown,
            vec![
                true, false, false, true, true, false, true, false, true, true, true, false, true, true,
            ]
        );
    }

    /// Public issue #15 (a slide's landing drawn as a note to pick): a note that the one before rings on into is
    /// linked, from a chord's own string only; a note after a gap, or on another string, is picked.
    #[test]
    fn a_slides_landing_and_a_bends_release_are_linked() {
        let mk = |t: f64, string: i32, sus: f64, bend: f64, links: bool| HwNote {
            t,
            string,
            fret: 7,
            sus,
            group: None,
            tech: Techs::NONE,
            slide_to: 0,
            bend,
            links,
            linked: false,
            from_bend: 0.0,
            chord: None,
            num: false,
            finger: -1,
        };
        let mut notes = vec![
            mk(40.188, 4, 0.089, 0.0, true),  // a slide ...
            mk(40.277, 4, 0.088, 0.0, false), // ... its landing
            mk(40.365, 4, 0.0, 0.0, false),   // picked: nothing links into it
            mk(50.0, 3, 0.5, 2.0, true),      // a bend ...
            mk(50.0, 2, 0.5, 0.0, false),     // (struck with it, not linked)
            mk(50.5, 2, 0.5, 0.0, false),     // picked, on the string that isn't
            mk(50.5, 3, 0.5, 0.0, true),      // ... its release
            mk(51.4, 3, 0.5, 0.0, false),     // after a gap: picked
            mk(60.0, 1, 0.5, 0.0, true),      // links into nothing
        ];
        link_notes(&mut notes);
        let linked: Vec<bool> = notes.iter().map(|n| n.linked).collect();
        assert_eq!(
            linked,
            [false, true, false, false, false, false, true, false, false]
        );
        assert_eq!(notes[6].from_bend, 2.0);
    }

    /// The link is each string's own: a chord with one string ringing on doesn't take the pick from the next note on
    /// another.
    #[test]
    fn a_chords_link_is_per_string() {
        use qrs_formats::model::{Arrangement, Chord, Note};
        let note = |t: f64, string: i32, sustain: f64, techniques: Techs| Note {
            sustain,
            techniques,
            ..Note::new(t, string, 5)
        };
        let nota = super::super::Nota {
            show: true,
            snap: false,
            rests: true,
            beams: true,
            triplets: true,
        };
        let chart = |own: Techs| {
            let arr = Arrangement {
                notes: vec![note(2.0, 1, 0.5, Techs::NONE), note(2.0, 2, 0.5, Techs::NONE)],
                chords: vec![Chord {
                    time: 1.0,
                    notes: vec![note(1.0, 1, 1.0, own), note(1.0, 2, 1.0, Techs::NONE)],
                    techniques: Techs::LINK_NEXT,
                    sustain: 1.0,
                    ..Default::default()
                }],
                ..Default::default()
            };
            let c = Chart::new(arr, 10.0, &nota);
            c.glyphs.iter().map(|g| (g.string, g.links)).collect::<Vec<_>>()
        };
        assert_eq!(chart(Techs::LINK_NEXT)[..2], [(1, true), (2, false)]);
        assert_eq!(chart(Techs::NONE)[..2], [(1, true), (2, true)]);
    }
}
