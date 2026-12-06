//! RS's stage data on the highway (P54.29, owner: "find a way to use all the PSARC data highway-wise ... off by default,
//! but available"; D484-D487). Each is a switch in Settings › Display › HIGHWAY LOOK › From the song's file, all off:
//!
//! - Light show: the song's authored light cues (`qrs_formats::stage::LightShow`: fog, beams, lasers) tint the stage
//!   behind the highway, gently, crossfading on each cue.
//! - Crowd: RS's crowd events (tempo e0..e2, intensity B0/B1, cheers E3 / E13 / D3) as a warm glow up the stage's
//!   sides: a steady level, swelling with a cheer.
//! - Tone changes: a violet line across the floor where the part's tone changes, its name beside it.
//! - Sections: each section's start as a line across the floor with its name, coloured by what it is (RS's DNA:
//!   riff, chords, solo). The seek bar has the song's whole map (P54.13c); the floor says what's coming next.
//! - Beat pulse: the strike line pulses on each beat, more on a bar's first.
//!
//! All of it is lookups into data made once per song (`StageData`, in the highway's cache) and a few shapes a frame.

use eframe::egui::epaint::Vertex;
use eframe::egui::{self, Align2, Color32, Mesh, Painter, Rect, Shape, Stroke, ecolor::Hsva, pos2, vec2};
use qrs_formats::Arrangement;
use qrs_formats::model::Dna;
use qrs_formats::stage::{Crowd, LightShow, Lights, crowd_events, hue};

use super::gfx::{Pen, alpha, mix, rgb};
use super::view::{FLOOR, v3, wire};

/// The switches: config key, name, what it does (Settings shows them in this order).
pub const STAGE_KEYS: [(&str, &str, &str); 5] = [
    (
        "hw_rs_lights",
        "Light show",
        "the song's stage lights tint the stage",
    ),
    (
        "hw_rs_crowd",
        "Crowd",
        "the crowd's mood and cheers, at the sides",
    ),
    (
        "hw_rs_tones",
        "Tone changes",
        "a named line where the tone changes",
    ),
    ("hw_rs_sections", "Sections", "each section's name as it comes"),
    ("hw_rs_beats", "Beat pulse", "the strike line pulses on the beat"),
];

/// Which of RS's stage data the highway shows (all off by default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StageOpts {
    pub lights: bool,
    pub crowd: bool,
    pub tones: bool,
    pub sections: bool,
    pub beats: bool,
}

impl StageOpts {
    pub fn from(cfg: &qrs_library::Config) -> StageOpts {
        let on = |i: usize| cfg.bool(STAGE_KEYS[i].0, false);
        StageOpts {
            lights: on(0),
            crowd: on(1),
            tones: on(2),
            sections: on(3),
            beats: on(4),
        }
    }

    /// Everything on (the screenshots' "all" look).
    #[cfg(any(test, feature = "shots"))]
    pub fn all() -> StageOpts {
        StageOpts {
            lights: true,
            crowd: true,
            tones: true,
            sections: true,
            beats: true,
        }
    }

    #[cfg(test)]
    pub fn any(&self) -> bool {
        self.lights || self.crowd || self.tones || self.sections || self.beats
    }
}

/// One floor mark: a time, its words, its colour.
struct Mark {
    t: f64,
    text: String,
    col: Color32,
}

/// A part's stage data, read once per song.
pub struct StageData {
    show: LightShow,
    crowd: Crowd,
    tones: Vec<Mark>,
    sections: Vec<Mark>,
}

/// A section's colour by what it is (RS's DNA): riff amber, chords teal, solo magenta, else grey-blue.
pub fn kind_col(kind: Option<Dna>) -> Color32 {
    match kind {
        Some(Dna::Riff) => rgb(236, 168, 52),
        Some(Dna::Chords) => rgb(52, 196, 186),
        Some(Dna::Solo) => rgb(232, 84, 200),
        _ => rgb(150, 170, 196),
    }
}

/// The tone changes' violet.
pub const TONE_COL: Color32 = rgb(170, 128, 255);

/// A tone's name as the floor shows it: RS's internal names have underscores ("Wonderwall_Acoustic").
fn tone_text(name: &str) -> String {
    let n = name.trim().replace('_', " ");
    if n.is_empty() {
        "Tone".into()
    } else {
        format!("Tone \u{b7} {n}")
    }
}

impl StageData {
    pub fn new(arr: &Arrangement) -> StageData {
        let tones = arr
            .tones
            .iter()
            .filter(|t| t.time > 0.05)
            .map(|t| Mark {
                t: t.time,
                text: tone_text(&t.name),
                col: TONE_COL,
            })
            .collect();
        let sections = arr
            .sections
            .iter()
            .filter(|s| !s.name.trim().is_empty())
            .map(|s| {
                let kind = arr.section_kind(s);
                let mut text = qrs_formats::ascii_tab::section_label(s).to_uppercase();
                if let Some(tag) = crate::player::hints::section_tag(arr, s) {
                    text = format!("{text} \u{b7} {}", tag.to_uppercase());
                }
                Mark {
                    t: s.start,
                    text,
                    col: kind_col(kind),
                }
            })
            .collect();
        StageData {
            show: LightShow::new(&arr.showlights),
            crowd: Crowd::new(&crowd_events(&arr.events)),
            tones,
            sections,
        }
    }

    /// What the song's file has.
    #[cfg(test)]
    pub fn has(&self) -> StageOpts {
        StageOpts {
            lights: !self.show.is_empty(),
            crowd: !self.crowd.is_empty(),
            tones: !self.tones.is_empty(),
            sections: !self.sections.is_empty(),
            beats: true,
        }
    }
}

/// A colour of the wheel at hue `h` (0..1).
fn wheel(h: f32, s: f32, v: f32) -> Color32 {
    Color32::from(Hsva::new(h, s, v, 1.0))
}

/// Light `c` at strength k on the stage: added on a dark stage, laid on (thinner) on a light one.
fn glow(light: bool, c: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    if light {
        alpha(c, 0.6 * k)
    } else {
        let f = |v: u8| (v as f32 * k).round() as u8;
        Color32::from_rgba_premultiplied(f(c.r()), f(c.g()), f(c.b()), 0)
    }
}

/// A vertical gradient quad: `top` colour at y0 to `bot` at y1, x0..x1.
fn vgrad(p: &Painter, x0: f32, x1: f32, y0: f32, y1: f32, top: Color32, bot: Color32) {
    let mut m = Mesh::default();
    for (pt, c) in [
        (pos2(x0, y0), top),
        (pos2(x1, y0), top),
        (pos2(x1, y1), bot),
        (pos2(x0, y1), bot),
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
}

/// The fog and beam colours (None: none) of a light state, as colours (deeper on a light stage, where pale light
/// wouldn't show).
fn colours(l: Lights, light: bool) -> (Option<Color32>, Option<Color32>) {
    let (fs, bs, v) = if light { (0.75, 0.6, 0.8) } else { (0.7, 0.45, 1.0) };
    (
        l.fog.map(|k| wheel(hue(k), fs, v)),
        l.beams.map(|k| wheel(hue(k), bs, v)),
    )
}

fn lerp(a: Option<Color32>, b: Option<Color32>, u: f32) -> (Option<Color32>, f32) {
    match (a, b) {
        (Some(a), Some(b)) => (Some(mix(a, b, u)), 1.0),
        (None, Some(b)) => (Some(b), u),
        (Some(a), None) => (Some(a), 1.0 - u),
        (None, None) => (None, 0.0),
    }
}

/// The light show behind the highway (after the background, before the floor): the fog's colour washing down from
/// the top, three soft beams, the lasers' thin sweeping lines; each cue crossfades in over half a second and the
/// beams flash a little on it.
pub fn lights(p: &Painter, well: Rect, d: &StageData, now: f64, light: bool) {
    let (cur, at) = d.show.at(now);
    let Some(at) = at else { return };
    let since = (now - at).max(0.0) as f32;
    let u = (since / 0.5).min(1.0);
    let was = d.show.before(at);
    let (f0, b0) = colours(was, light);
    let (f1, b1) = colours(cur, light);
    let (fog, fog_k) = lerp(f0, f1, u);
    let (beam, beam_k) = lerp(b0, b1, u);
    let (w, h) = (well.width(), well.height());
    // (laid on a light stage rather than added: a little more of it, still a tint)
    let s = if light { 0.8 } else { 1.0 };
    if let Some(c) = fog {
        vgrad(
            p,
            well.min.x,
            well.max.x,
            well.min.y,
            well.min.y + 0.62 * h,
            glow(light, c, 0.22 * s * fog_k),
            Color32::TRANSPARENT,
        );
        // the fog pooling at the floor, fainter
        vgrad(
            p,
            well.min.x,
            well.max.x,
            well.max.y - 0.3 * h,
            well.max.y,
            Color32::TRANSPARENT,
            glow(light, c, 0.1 * s * fog_k),
        );
    }
    if let Some(c) = beam {
        let flash = 1.0 + 0.6 * (1.0 - (since / 0.35).min(1.0));
        let k = 0.13 * s * beam_k * flash;
        for (i, fx) in [0.22f32, 0.5, 0.78].into_iter().enumerate() {
            // a slow sway, each beam its own
            let sway = ((now as f32 * 0.35 + i as f32 * 2.1).sin()) * 0.05 * w;
            let top = pos2(well.min.x + fx * w, well.min.y);
            let foot = well.min.y + 0.72 * h;
            let half = 0.11 * w;
            let mut m = Mesh::default();
            for (pt, col) in [
                (top + vec2(-0.012 * w, 0.0), glow(light, c, k)),
                (top + vec2(0.012 * w, 0.0), glow(light, c, k)),
                (pos2(top.x + sway + half, foot), Color32::TRANSPARENT),
                (pos2(top.x + sway - half, foot), Color32::TRANSPARENT),
            ] {
                m.vertices.push(Vertex {
                    pos: pt,
                    uv: egui::epaint::WHITE_UV,
                    color: col,
                });
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(Shape::mesh(m));
        }
    }
    if cur.lasers {
        let c = beam.or(fog).unwrap_or(rgb(120, 255, 160));
        let k = 0.35 * s * if was.lasers { 1.0 } else { u };
        for i in 0..4 {
            let side = if i % 2 == 0 { 0.0 } else { 1.0 };
            let o = pos2(well.min.x + side * w, well.min.y + 0.05 * h);
            let a = (now as f32 * (0.5 + 0.13 * i as f32) + i as f32).sin() * 0.45 + 0.6;
            let dir = vec2(if side == 0.0 { a.cos() } else { -a.cos() }, a.sin().abs());
            p.line_segment([o, o + dir * 0.9 * w], Stroke::new(1.2, glow(light, c, k)));
        }
    }
}

/// The crowd: a warm glow up both sides of the stage, its steady level from RS's crowd tempo and intensity, swelling
/// with each cheer.
pub fn crowd(p: &Painter, well: Rect, d: &StageData, now: f64, light: bool) {
    let k = 0.04 + 0.16 * d.crowd.level(now) + 0.4 * d.crowd.cheer(now);
    if d.crowd.is_empty() || k <= 0.045 {
        return;
    }
    let (w, h) = (well.width(), well.height());
    let c = if light {
        rgb(214, 120, 40)
    } else {
        rgb(255, 176, 96)
    };
    let side = 0.07 * w;
    let top = well.min.y + 0.25 * h;
    for (x0, x1, inner_left) in [
        (well.min.x, well.min.x + side, false),
        (well.max.x - side, well.max.x, true),
    ] {
        // (strongest at the edge and the floor, fading inward and up)
        let edge = glow(light, c, k);
        let mut m = Mesh::default();
        let (outer_x, inner_x) = if inner_left { (x1, x0) } else { (x0, x1) };
        for (pt, col) in [
            (pos2(outer_x, top), Color32::TRANSPARENT),
            (pos2(inner_x, top), Color32::TRANSPARENT),
            (pos2(inner_x, well.max.y), Color32::TRANSPARENT),
            (pos2(outer_x, well.max.y), edge),
        ] {
            m.vertices.push(Vertex {
                pos: pt,
                uv: egui::epaint::WHITE_UV,
                color: col,
            });
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        p.add(Shape::mesh(m));
    }
}

/// Floor marks (tone changes, sections) scrolling in with the notes: a line across the hand's window and two frets
/// either side, its words on the floor beyond the line's left (sections) or right (tones) end.
fn floor_marks(pen: &Pen, c: &super::Cache, marks: &[Mark], right: bool) {
    let v = pen.v;
    let far = v.far();
    let i0 = marks.partition_point(|m| m.t < v.now - 0.2);
    for m in marks[i0..].iter().take_while(|m| m.t <= v.now + v.look()) {
        let z = v.z(m.t);
        if z < -2.0 || z > far {
            continue;
        }
        let (wf, ww) = super::window_at(c, m.t).unwrap_or((1, 4));
        let (l, r) = (wire((wf - 3).max(0) as f32), wire((wf - 1 + ww + 2) as f32));
        let k = v.fade(z.max(0.0)) * (1.0 - (-z / 2.0).clamp(0.0, 1.0));
        let col = if pen.ink { super::gfx::deepen(m.col) } else { m.col };
        let line = alpha(col, 0.85 * k);
        pen.line(
            v3(l, FLOOR + 0.01, z),
            v3(r, FLOOR + 0.01, z),
            0.09,
            0.05,
            line,
            line,
            1.5,
        );
        // (the words just outside the line's end, clear of the zone's floor numbers)
        let at = if right {
            v3(r + 0.2, FLOOR + 0.05, z)
        } else {
            v3(l - 0.2, FLOOR + 0.05, z)
        };
        let anchor = if right {
            Align2::LEFT_BOTTOM
        } else {
            Align2::RIGHT_BOTTOM
        };
        pen.text(&m.text, at, 1.1, anchor, 800, alpha(col, k));
    }
}

pub fn tones(pen: &Pen, c: &super::Cache, d: &StageData) {
    floor_marks(pen, c, &d.tones, true);
}

pub fn sections(pen: &Pen, c: &super::Cache, d: &StageData) {
    floor_marks(pen, c, &d.sections, false);
}

/// The beat pulse: the strike line across the hand's window lights on each beat and fades over 0.15 s, a bar's first
/// beat brighter.
pub fn beats(pen: &Pen, c: &super::Cache) {
    let v = pen.v;
    let k = c.beats.partition_point(|b| b.0 <= v.now);
    let Some(&(t, bar)) = k.checked_sub(1).and_then(|i| c.beats.get(i)) else {
        return;
    };
    let age = (v.now - t) as f32;
    let s = (1.0 - age / 0.15).max(0.0) * if bar { 0.9 } else { 0.45 };
    if s <= 0.01 {
        return;
    }
    let Some((wf, ww)) = super::window_at(c, t) else {
        return;
    };
    let (l, r) = (wire((wf - 1) as f32), wire((wf - 1 + ww) as f32));
    let col = pen.light(pen.floor.lane_lit, s);
    pen.line(
        v3(l, FLOOR + 0.01, 0.0),
        v3(r, FLOOR + 0.01, 0.0),
        0.16,
        0.12,
        col,
        col,
        2.0,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::stage::ShowLight;

    #[test]
    fn stage_switches_are_off_by_default() {
        let mut cfg = qrs_library::Config::default();
        assert_eq!(StageOpts::from(&cfg), StageOpts::default());
        assert!(!StageOpts::default().any());
        cfg.set("hw_rs_crowd", true);
        let o = StageOpts::from(&cfg);
        assert!(o.crowd && !o.lights && o.any());
        assert!(StageOpts::all().lights && StageOpts::all().beats);
        // the keys are distinct and named
        for (i, a) in STAGE_KEYS.iter().enumerate() {
            assert!(a.0.starts_with("hw_rs_") && !a.1.is_empty() && !a.2.is_empty());
            assert!(STAGE_KEYS[i + 1..].iter().all(|b| b.0 != a.0));
        }
    }

    #[test]
    fn stage_data_from_a_part() {
        let mut arr = Arrangement {
            song_length: 100.0,
            ..Default::default()
        };
        assert_eq!(
            StageData::new(&arr).has(),
            StageOpts {
                beats: true,
                ..Default::default()
            }
        );
        arr.showlights = vec![ShowLight { time: 1.0, note: 30 }];
        arr.events = vec![(2.0, "E3".into())];
        arr.tones = vec![
            qrs_formats::model::ToneChange {
                time: 0.0,
                name: "Base".into(),
            },
            qrs_formats::model::ToneChange {
                time: 20.0,
                name: "Big_Lead".into(),
            },
        ];
        arr.sections = vec![qrs_formats::model::Section {
            name: "solo".into(),
            number: 1,
            start: 10.0,
            end: 30.0,
        }];
        let d = StageData::new(&arr);
        assert_eq!(d.has(), StageOpts::all());
        assert_eq!(d.tones.len(), 1, "a tone at the start isn't a change");
        assert_eq!(d.tones[0].text, "Tone \u{b7} Big Lead");
        assert!(d.sections[0].text.starts_with("SOLO"));
        assert_eq!(d.sections[0].col, kind_col(Some(Dna::Solo)));
    }

    /// The section kinds and the tone marks are told apart, on the dark stage and deepened on the light one.
    #[test]
    fn floor_mark_colours_stay_apart() {
        let cols = [
            kind_col(Some(Dna::Riff)),
            kind_col(Some(Dna::Chords)),
            kind_col(Some(Dna::Solo)),
            kind_col(None),
            TONE_COL,
        ];
        let dist = |a: Color32, b: Color32| {
            let d = |x: u8, y: u8| (x as f32 - y as f32).powi(2);
            (d(a.r(), b.r()) + d(a.g(), b.g()) + d(a.b(), b.b())).sqrt()
        };
        for ink in [false, true] {
            let c: Vec<Color32> = cols
                .iter()
                .map(|&c| if ink { super::super::gfx::deepen(c) } else { c })
                .collect();
            for a in 0..c.len() {
                for b in a + 1..c.len() {
                    assert!(dist(c[a], c[b]) > 30.0, "{ink} {a} {b}");
                }
            }
        }
    }
}
