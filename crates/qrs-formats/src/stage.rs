//! RS's stage data (P54.29, new in quickRS: the Python app reads neither): the song's light show
//! (`songs/arr/<key>_showlights.xml`, in every RS file) and a part's crowd events (the SNG / XML `events`: B0/B1,
//! e0..e2, E3, E13, D3). Pure data and its reading over time; the highway draws it (`qrs-app` highway/stage.rs).
//!
//! Showlight notes (Rocksmith2014.NET `ShowLight`): fog 24..35, beams 48..59 with 42 = beams off, lasers 66 off /
//! 67 on. No public table names the twelve fog or beam colours, so quickRS gives cue k (0..11) the hue k/12 round the
//! colour wheel (D482): songs keep their changes and contrasts, not RS's exact shades.

use roxmltree::Document;

use crate::error::{Error, Result};

/// One light cue: from `time` on, `note` (one of the values above).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShowLight {
    pub time: f64,
    pub note: i32,
}

pub const FOG: std::ops::RangeInclusive<i32> = 24..=35;
pub const BEAMS: std::ops::RangeInclusive<i32> = 48..=59;
pub const BEAMS_OFF: i32 = 42;
pub const LASERS_OFF: i32 = 66;
pub const LASERS_ON: i32 = 67;

/// A note RS knows.
pub fn valid_note(n: i32) -> bool {
    FOG.contains(&n) || BEAMS.contains(&n) || n == BEAMS_OFF || n == LASERS_OFF || n == LASERS_ON
}

/// Cues sorted by time, unknown notes and non-finite times dropped (the order of cues at one time is kept).
pub fn clean(mut v: Vec<ShowLight>) -> Vec<ShowLight> {
    v.retain(|s| crate::sane::time_ok(s.time) && valid_note(s.note));
    v.sort_by(|a, b| a.time.total_cmp(&b.time));
    v
}

/// A showlights XML: `<showlights count="n"><showlight time="1.5" note="30"/>...</showlights>`.
pub fn parse_showlights_xml(data: &[u8]) -> Result<Vec<ShowLight>> {
    let text = String::from_utf8_lossy(data);
    let text = text.trim_start_matches('\u{feff}');
    crate::limits::check_xml(text)?;
    let doc = Document::parse(text).map_err(|e| Error::Arrangement(format!("showlights: {e}")))?;
    let out = doc
        .descendants()
        .filter(|n| n.has_tag_name("showlight"))
        .filter_map(|n| {
            Some(ShowLight {
                time: n.attribute("time")?.trim().parse().ok()?,
                note: n.attribute("note")?.trim().parse::<f64>().ok()? as i32,
            })
        })
        .collect();
    Ok(clean(out))
}

/// The lights at one moment: the fog's and beams' colour (0..11; None = none yet / off) and the lasers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lights {
    pub fog: Option<u8>,
    pub beams: Option<u8>,
    pub lasers: bool,
}

/// A colour index's hue (0..1).
pub fn hue(k: u8) -> f32 {
    f32::from(k % 12) / 12.0
}

/// The light show as states over time, for quick lookups each frame.
#[derive(Clone, Debug, Default)]
pub struct LightShow {
    /// (time, the lights from then on), one per cue time.
    marks: Vec<(f64, Lights)>,
}

impl LightShow {
    pub fn new(cues: &[ShowLight]) -> LightShow {
        let mut marks: Vec<(f64, Lights)> = Vec::new();
        let mut cur = Lights::default();
        for c in cues {
            match c.note {
                n if FOG.contains(&n) => cur.fog = Some((n - FOG.start()) as u8),
                n if BEAMS.contains(&n) => cur.beams = Some((n - BEAMS.start()) as u8),
                BEAMS_OFF => cur.beams = None,
                LASERS_OFF => cur.lasers = false,
                LASERS_ON => cur.lasers = true,
                _ => continue,
            }
            match marks.last_mut() {
                Some(m) if (m.0 - c.time).abs() < 1e-4 => m.1 = cur,
                _ => marks.push((c.time, cur)),
            }
        }
        LightShow { marks }
    }

    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    /// The lights at `t`, and when they last changed (None before the first cue).
    pub fn at(&self, t: f64) -> (Lights, Option<f64>) {
        let k = self.marks.partition_point(|m| m.0 <= t);
        if k == 0 {
            (Lights::default(), None)
        } else {
            (self.marks[k - 1].1, Some(self.marks[k - 1].0))
        }
    }

    /// The lights a little before `t` (for crossfades: the state the last change left).
    pub fn before(&self, k_time: f64) -> Lights {
        let k = self.marks.partition_point(|m| m.0 < k_time);
        if k == 0 {
            Lights::default()
        } else {
            self.marks[k - 1].1
        }
    }
}

/// A crowd event, as RS's events name them (codes from the library: B0/B1 in about 2,190 parts, e0..e2 in 4,200,
/// E3 / E13 / D3 in nearly all).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrowdEvent {
    /// B0 / B1: the crowd and band low or high.
    Intensity(u8),
    /// e0 / e1 / e2: the crowd's tempo (calm, moving, wild).
    Tempo(u8),
    /// E3: the crowd starts cheering.
    CheersOn,
    /// E13: a big cheer (usually near the end).
    Cheer,
    /// D3: applause (the song's end).
    Applause,
}

impl CrowdEvent {
    pub fn from_code(code: &str) -> Option<CrowdEvent> {
        Some(match code.trim() {
            "B0" => CrowdEvent::Intensity(0),
            "B1" => CrowdEvent::Intensity(1),
            "e0" => CrowdEvent::Tempo(0),
            "e1" => CrowdEvent::Tempo(1),
            "e2" => CrowdEvent::Tempo(2),
            "E3" => CrowdEvent::CheersOn,
            "E13" => CrowdEvent::Cheer,
            "D3" => CrowdEvent::Applause,
            _ => return None,
        })
    }
}

/// The crowd events among a part's events, in time order.
pub fn crowd_events(events: &[(f64, String)]) -> Vec<(f64, CrowdEvent)> {
    let mut v: Vec<(f64, CrowdEvent)> = events
        .iter()
        .filter(|e| e.0.is_finite())
        .filter_map(|(t, c)| Some((*t, CrowdEvent::from_code(c)?)))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

/// How long a cheer swells and fades (s): E3, E13, D3.
const CHEER_S: [f64; 3] = [4.0, 6.0, 8.0];

/// The crowd over a part: a steady level from its tempo and intensity, and cheers that swell and fade.
#[derive(Clone, Debug, Default)]
pub struct Crowd {
    /// (time, level 0..1 from then on).
    levels: Vec<(f64, f32)>,
    /// (time, how long it lasts, strength).
    cheers: Vec<(f64, f64, f32)>,
}

impl Crowd {
    pub fn new(ev: &[(f64, CrowdEvent)]) -> Crowd {
        let (mut tempo, mut high) = (None::<u8>, false);
        let mut c = Crowd::default();
        for &(t, e) in ev {
            match e {
                CrowdEvent::Tempo(k) => tempo = Some(k),
                CrowdEvent::Intensity(k) => high = k > 0,
                CrowdEvent::CheersOn => {
                    c.cheers.push((t, CHEER_S[0], 0.6));
                    continue;
                }
                CrowdEvent::Cheer => {
                    c.cheers.push((t, CHEER_S[1], 1.0));
                    continue;
                }
                CrowdEvent::Applause => {
                    c.cheers.push((t, CHEER_S[2], 1.0));
                    continue;
                }
            }
            let base: f32 = match tempo {
                None => 0.2,
                Some(0) => 0.25,
                Some(1) => 0.5,
                Some(_) => 0.8,
            };
            let lvl = (base + if high { 0.2 } else { 0.0 }).min(1.0);
            match c.levels.last_mut() {
                Some(m) if (m.0 - t).abs() < 1e-4 => m.1 = lvl,
                _ => c.levels.push((t, lvl)),
            }
        }
        c
    }

    pub fn is_empty(&self) -> bool {
        self.levels.is_empty() && self.cheers.is_empty()
    }

    /// The crowd's steady level at `t` (0 before anything is said).
    pub fn level(&self, t: f64) -> f32 {
        let k = self.levels.partition_point(|m| m.0 <= t);
        if k == 0 { 0.0 } else { self.levels[k - 1].1 }
    }

    /// The cheering at `t` (0..1): a quick swell (0.4 s) then a fade over the cheer's length; the strongest wins.
    pub fn cheer(&self, t: f64) -> f32 {
        let k = self.cheers.partition_point(|c| c.0 <= t);
        self.cheers[..k]
            .iter()
            .rev()
            .take(4)
            .map(|&(t0, len, s)| {
                let u = t - t0;
                if u > len {
                    0.0
                } else if u < 0.4 {
                    s * (u / 0.4) as f32
                } else {
                    s * (1.0 - ((u - 0.4) / (len - 0.4)) as f32)
                }
            })
            .fold(0.0, f32::max)
    }

    /// The cheers' start times (for counts and tests).
    pub fn cheer_times(&self) -> impl Iterator<Item = f64> + '_ {
        self.cheers.iter().map(|c| c.0)
    }
}

/// Events quickRS reads elsewhere and a feedpak needn't carry twice: DNA (exported as `dna`) and tone changes
/// (`tone_a`..`tone_d`, the same as the tone records).
pub fn carried_elsewhere(code: &str) -> bool {
    let c = code.trim().to_ascii_lowercase();
    c.starts_with("dna_") || c.starts_with("tone_")
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<showlights count="7">
  <showlight time="10.000" note="30" />
  <showlight time="0.500" note="24" />
  <showlight time="0.500" note="50" />
  <showlight time="4.250" note="67" />
  <showlight time="6.000" note="42" />
  <showlight time="8.000" note="66" />
  <showlight time="9.000" note="99" />
</showlights>"#;

    #[test]
    fn showlights_are_read_sorted_and_checked() {
        let v = parse_showlights_xml(XML.as_bytes()).unwrap();
        assert_eq!(v.len(), 6, "the unknown note 99 is dropped");
        assert_eq!(v[0], ShowLight { time: 0.5, note: 24 });
        assert_eq!(v[1].note, 50, "same-time cues keep their order");
        assert!(v.windows(2).all(|w| w[0].time <= w[1].time));
        assert!(parse_showlights_xml(b"<nope").is_err());
        let bom = format!("\u{feff}{XML}");
        assert_eq!(parse_showlights_xml(bom.as_bytes()).unwrap().len(), 6);
    }

    #[test]
    fn the_light_show_holds_state_between_cues() {
        let show = LightShow::new(&parse_showlights_xml(XML.as_bytes()).unwrap());
        assert_eq!(show.at(0.1), (Lights::default(), None));
        let (l, at) = show.at(1.0);
        assert_eq!(at, Some(0.5));
        assert_eq!(
            l,
            Lights {
                fog: Some(0),
                beams: Some(2),
                lasers: false
            }
        );
        assert!(show.at(5.0).0.lasers);
        assert_eq!(show.at(7.0).0.beams, None, "42 turns the beams off");
        assert!(!show.at(8.5).0.lasers);
        assert_eq!(show.at(11.0).0.fog, Some(6));
        assert!(!show.before(4.25).lasers);
        assert!((hue(6) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn crowd_codes_and_levels() {
        let ev: Vec<(f64, String)> = [
            (1.0, "e0"),
            (2.0, "dna_riff"),
            (20.0, "e2"),
            (20.0, "B1"),
            (30.0, "E3"),
            (90.0, "E13"),
            (95.0, "D3"),
            (5.0, "TS:4/4"),
        ]
        .into_iter()
        .map(|(t, c)| (t, c.to_string()))
        .collect();
        let c = crowd_events(&ev);
        assert_eq!(c.len(), 6);
        assert_eq!(c[0], (1.0, CrowdEvent::Tempo(0)));
        let crowd = Crowd::new(&c);
        assert_eq!(crowd.level(0.5), 0.0);
        assert!((crowd.level(10.0) - 0.25).abs() < 1e-6);
        assert!((crowd.level(25.0) - 1.0).abs() < 1e-6, "wild and high");
        assert_eq!(crowd.cheer(29.0), 0.0);
        assert!(crowd.cheer(30.4) > 0.55);
        assert!(crowd.cheer(33.0) > 0.0 && crowd.cheer(33.0) < 0.6);
        assert_eq!(crowd.cheer(40.0), 0.0);
        assert!(crowd.cheer(96.0) > 0.8);
        assert_eq!(crowd.cheer_times().count(), 3);
        assert!(carried_elsewhere("dna_solo") && carried_elsewhere("tone_b") && !carried_elsewhere("E3"));
    }
}
