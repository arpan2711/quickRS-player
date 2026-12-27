//! What the amp room says about each model (PLAN.md P21.4): an About card (the real unit it's after,
//! its era, what it is, famous records), a plain-English tip for every knob with its sweet spot, and a few named
//! starting points. New code (no Python source). Data only; keyed by the catalogue's model ids and knob keys,
//! which never change (D26). `info` holds what the gear is found by (P37.14).

#[cfg(test)]
use qrs_audio::board::{MODELS, Unit};
use qrs_audio::board::{ModelDef, catalog};

mod data;
mod info;

pub use info::info;

/// A knob's tip: what it does, where it usually sits.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // (the sweet spots were the old editor's, gone at P63.12: every knob has one, kept and tested)
pub struct KnobTip {
    pub key: &'static str,
    /// What turning it does, in a sentence or two.
    pub text: &'static str,
    /// The sweet spot, in the knob's own units (0-10, dB, ms, Hz, %, or a switch's option index).
    pub sweet: (f32, f32),
    /// When the sweet spot holds, or when to leave it ("for crunch; 6-8 if the amp is dark").
    pub note: &'static str,
}

/// A record the real unit is heard on.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // (`year`: as `KnobTip`'s sweet spots)
pub struct Heard {
    pub song: &'static str,
    pub artist: &'static str,
    pub year: u16,
}

/// A named setting of a model's knobs (keys left out stay at the model's defaults).
#[derive(Clone, Copy, Debug)]
pub struct Start {
    pub name: &'static str,
    pub knobs: &'static [(&'static str, f32)],
}

/// Everything the room says about a model.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // (`year`: as `KnobTip`'s sweet spots)
pub struct About {
    pub id: &'static str,
    /// The real unit, in full ("Marshall 1959 Super Lead"); shown only when `catalog::SHOW_BRANDS`.
    pub real: &'static str,
    /// The same without a brand ("a late-60s British 100-watt head"), for the public build.
    pub plain: &'static str,
    /// The year the real unit came out.
    pub year: u16,
    /// A short line of facts ("1967-69 · British · 100 W head"), no brand names.
    pub facts: &'static str,
    /// What it is and what it sounds like, two or three sentences, no brand names.
    pub what: &'static str,
    pub heard: &'static [Heard],
    /// Styles it suits ("Classic rock").
    pub try_for: &'static [&'static str],
    /// A tip for every knob of the model.
    pub tips: &'static [KnobTip],
    /// Three to five starting points.
    pub starts: &'static [Start],
}

/// The About card for a model id.
pub fn about(id: &str) -> Option<&'static About> {
    data::ABOUT.iter().find(|a| a.id == id)
}

/// A knob's tip (the controls behind the panel have theirs apart, in `data::BACK`).
pub fn tip(id: &str, key: &str) -> Option<&'static KnobTip> {
    about(id)?
        .tips
        .iter()
        .find(|t| t.key == key)
        .or_else(|| {
            data::BACK
                .iter()
                .find(|(m, _)| *m == id)
                .and_then(|(_, tips)| tips.iter().find(|t| t.key == key))
        })
        .or_else(|| {
            // (P37.2's controls: the model's own, then the ones every model with that knob shares)
            [id, "*"].into_iter().find_map(|m| {
                data::NEW_TIPS
                    .iter()
                    .find(|(x, _)| *x == m)
                    .and_then(|(_, tips)| tips.iter().find(|t| t.key == key))
            })
        })
}

/// The real unit as the build may show it: its name with brands on, else the plain description.
pub fn real_unit(a: &About) -> &'static str {
    if catalog::SHOW_BRANDS { a.real } else { a.plain }
}

/// A starting point's knob values for a model (the defaults where it doesn't say).
pub fn start_values(def: &ModelDef, s: &Start) -> [f32; qrs_audio::board::MAX_KNOBS] {
    let mut v = def.defaults();
    for &(k, x) in s.knobs {
        if let Some(i) = def.knob_index(k) {
            v[i] = def.knobs[i].clamp(x);
        }
    }
    v
}

/// The models with no card.
#[cfg(test)]
fn missing() -> Vec<&'static str> {
    MODELS
        .iter()
        .filter(|m| about(m.id).is_none())
        .map(|m| m.id)
        .collect()
}

#[cfg(test)]
/// Whether a value is a sensible setting of a knob (in range; a switch at one of its positions).
pub fn fits(kd: &qrs_audio::board::KnobDef, v: f32) -> bool {
    match kd.unit {
        Unit::Choice(c) => v.fract() == 0.0 && v >= 0.0 && (v as usize) < c.len(),
        _ => v >= kd.lo - 1e-4 && v <= kd.hi + 1e-4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_has_its_card() {
        assert!(missing().is_empty(), "no About for {:?}", missing());
        let mut ids = std::collections::HashSet::new();
        for a in data::ABOUT {
            assert!(ids.insert(a.id), "{} twice", a.id);
            assert!(catalog::find(a.id).is_some(), "{} isn't a model", a.id);
            assert!(
                !a.real.is_empty() && !a.plain.is_empty() && !a.what.is_empty(),
                "{}",
                a.id
            );
            assert!((1920..=2030).contains(&a.year), "{}: year {}", a.id, a.year);
            assert!(!a.try_for.is_empty(), "{}: try it for", a.id);
        }
    }

    #[test]
    fn every_knob_has_a_tip_with_its_sweet_spot_in_range() {
        for m in MODELS {
            let a = about(m.id).unwrap();
            for kd in m.knobs {
                let t = tip(m.id, kd.key).unwrap_or_else(|| panic!("{}: no tip for {}", m.id, kd.key));
                assert!(!t.text.is_empty(), "{}: {}", m.id, kd.key);
                let (lo, hi) = t.sweet;
                assert!(
                    lo <= hi && fits(kd, lo) && fits(kd, hi),
                    "{}: {}'s sweet spot {lo}..{hi} is out of range",
                    m.id,
                    kd.key
                );
            }
            let back = data::BACK
                .iter()
                .filter(|(id, _)| *id == m.id)
                .flat_map(|(_, t)| t.iter());
            for t in a.tips.iter().chain(back) {
                assert!(
                    m.knob_index(t.key).is_some(),
                    "{}: a tip for no knob {}",
                    m.id,
                    t.key
                );
            }
        }
    }

    /// 10 is the middle of the speaker, bright, and 0 its edge: the starting points had it the other way round.
    #[test]
    fn a_cabs_bright_starts_have_the_mic_at_the_middle() {
        for m in MODELS.iter().filter(|m| m.knob_index("mic").is_some()) {
            for s in about(m.id).unwrap().starts {
                let Some(mic) = s.knobs.iter().find(|k| k.0 == "mic").map(|k| k.1) else {
                    continue;
                };
                let n = s.name.to_lowercase();
                let bright = ["bright", "growl", "cutting"].iter().any(|w| n.contains(w));
                let dark = ["deep", "thump", "dark", "smooth"].iter().any(|w| n.contains(w));
                assert!(!bright || mic >= 6.0, "{}: {} at {mic}", m.id, s.name);
                assert!(!dark || mic <= 4.0, "{}: {} at {mic}", m.id, s.name);
            }
        }
    }

    #[test]
    fn starting_points_are_in_range() {
        for m in MODELS {
            let a = about(m.id).unwrap();
            assert!(
                (3..=5).contains(&a.starts.len()),
                "{}: {} starting points",
                m.id,
                a.starts.len()
            );
            let mut names = std::collections::HashSet::new();
            for s in a.starts {
                assert!(names.insert(s.name), "{}: {} twice", m.id, s.name);
                assert!(!s.knobs.is_empty(), "{}: {} sets nothing", m.id, s.name);
                for &(k, v) in s.knobs {
                    let i = m
                        .knob_index(k)
                        .unwrap_or_else(|| panic!("{}: {} sets no knob {k}", m.id, s.name));
                    assert!(fits(&m.knobs[i], v), "{}: {} sets {k} to {v}", m.id, s.name);
                }
            }
        }
    }
}
