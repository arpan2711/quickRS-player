//! The run in numbers for the results card and the score tile (new in quickRS, P37.6d after the RS veteran's
//! review): best runs with repeats folded together, accuracy per section, the techniques that lost the most notes,
//! and the change since the last run. Pure functions over the scorer's judgements and the chart.

use eframe::egui;
use egui::{Align2, Color32, Painter, Pos2, Rect, pos2};
use qrs_analysis::Judgement;
use qrs_formats::Techs;
use qrs_formats::ascii_tab::section_label;
use qrs_library::userdata::Run;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::{px, px_line};
use qrs_ui::{knobs, paint};

use super::history::pct;
use super::{PlayerView, ipos, snap};
use crate::library::{caps, txt};

/// A best run and how many times exactly that run (score and accuracy) was played.
#[derive(Clone, Debug, PartialEq)]
pub struct BestRun {
    pub run: Run,
    pub times: usize,
    /// Its first index in the list it came from (for "this run").
    pub first: usize,
    /// Every index it stands for.
    pub of: Vec<usize>,
}

/// The best runs with identical neighbours (same score and accuracy to the percent) folded into one row: three
/// "38,900 · 84%" rows said nothing the first didn't. The newest of the repeats gives the date.
pub fn collapse_runs(top: &[Run]) -> Vec<BestRun> {
    let pct = |r: &Run| r.acc.map(|a| (a * 100.0).round() as i64);
    let mut out: Vec<BestRun> = Vec::new();
    for (i, r) in top.iter().enumerate() {
        if let Some(last) = out.last_mut()
            && last.run.score == r.score
            && pct(&last.run) == pct(r)
        {
            last.times += 1;
            last.of.push(i);
            if r.at.unwrap_or(0.0) > last.run.at.unwrap_or(0.0) {
                last.run.at = r.at;
            }
            continue;
        }
        out.push(BestRun {
            run: r.clone(),
            times: 1,
            first: i,
            of: vec![i],
        });
    }
    out
}

/// "1st", "2nd", "3rd", "4th"...
pub fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// How a stretch of the song went: notes judged and the points they made (a hit 1, late or early ½).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub judged: u32,
    pub missed: u32,
    pub points: f64,
}

impl Tally {
    fn add(&mut self, j: Judgement) {
        self.judged += 1;
        self.points += match j {
            Judgement::Hit => 1.0,
            Judgement::Miss => 0.0,
            _ => 0.5,
        };
        if j == Judgement::Miss {
            self.missed += 1;
        }
    }

    pub fn acc(&self) -> f64 {
        if self.judged == 0 {
            0.0
        } else {
            self.points / self.judged as f64
        }
    }
}

/// One section's accuracy: its name, start, end and tally (sections with no judged notes are left out).
#[derive(Clone, Debug, PartialEq)]
pub struct SectionAcc {
    pub name: String,
    pub start: f64,
    pub end: f64,
    pub tally: Tally,
}

/// Accuracy per section: `sections` (its label as the tab shows it, start, end) in order, `judged` (note time,
/// judgement). Sections with no judged notes are left out.
pub fn by_section(sections: &[(String, f64, f64)], judged: &[(f64, Judgement)]) -> Vec<SectionAcc> {
    sections
        .iter()
        .filter_map(|(name, a, b)| {
            let mut t = Tally::default();
            for &(nt, j) in judged {
                if nt >= *a - 1e-3 && nt < *b - 1e-3 {
                    t.add(j);
                }
            }
            (t.judged > 0).then(|| SectionAcc {
                name: name.clone(),
                start: *a,
                end: *b,
                tally: t,
            })
        })
        .collect()
}

/// The techniques the results card reports on, in the order it lists ties: (flags, plural name).
pub const TECHS: [(Techs, &str); 9] = [
    (Techs(Techs::BEND.0), "bends"),
    (Techs(Techs::SLIDE.0 | Techs::UNPITCHED_SLIDE.0), "slides"),
    (
        Techs(Techs::HAMMER_ON.0 | Techs::PULL_OFF.0),
        "hammer-ons and pull-offs",
    ),
    (Techs(Techs::PALM_MUTE.0), "palm mutes"),
    (Techs(Techs::HARMONIC.0 | Techs::PINCH_HARMONIC.0), "harmonics"),
    (Techs(Techs::TREMOLO.0), "tremolo"),
    (Techs(Techs::TAP.0), "taps"),
    (Techs(Techs::SLAP.0 | Techs::POP.0), "slaps and pops"),
    (Techs(Techs::VIBRATO.0), "vibrato"),
];

/// A technique's tally over the run.
#[derive(Clone, Debug, PartialEq)]
pub struct TechMiss {
    pub name: &'static str,
    pub tally: Tally,
}

/// The techniques that lost notes, most missed first: `notes` (scorer group, techniques of one of its notes; a
/// chord's notes each), `state` of each group. Chords count as their own "technique". A group counts once per
/// technique however many of its notes have it.
pub fn tech_misses(notes: &[(usize, Techs, bool)], state: &[Option<Judgement>]) -> Vec<TechMiss> {
    let mut rows: Vec<(&'static str, Techs, Vec<usize>)> =
        TECHS.iter().map(|&(f, n)| (n, f, Vec::new())).collect();
    let mut chords: Vec<usize> = Vec::new();
    for &(g, tech, in_chord) in notes {
        if state.get(g).copied().flatten().is_none() {
            continue;
        }
        for row in rows.iter_mut() {
            if tech.has(row.1) && row.2.last() != Some(&g) {
                row.2.push(g);
            }
        }
        if in_chord && chords.last() != Some(&g) {
            chords.push(g);
        }
    }
    // (a group's notes are usually side by side; any that weren't are counted once here)
    for row in rows.iter_mut() {
        row.2.sort_unstable();
        row.2.dedup();
    }
    chords.sort_unstable();
    chords.dedup();
    let tally = |gs: &[usize]| {
        let mut t = Tally::default();
        for &g in gs {
            if let Some(j) = state.get(g).copied().flatten() {
                t.add(j);
            }
        }
        t
    };
    let mut out: Vec<TechMiss> = rows
        .iter()
        .map(|(n, _, gs)| TechMiss {
            name: n,
            tally: tally(gs),
        })
        .collect();
    out.push(TechMiss {
        name: "chords",
        tally: tally(&chords),
    });
    out.retain(|t| t.tally.missed > 0);
    // most missed first; equal: the larger share missed
    out.sort_by(|a, b| {
        b.tally.missed.cmp(&a.tally.missed).then(
            (b.tally.missed as f64 / b.tally.judged as f64)
                .total_cmp(&(a.tally.missed as f64 / a.tally.judged as f64)),
        )
    });
    out
}

/// The run by section and technique, and the run before it, for the results card.
pub struct RunStats {
    pub acc: f64,
    pub sections: Vec<SectionAcc>,
    pub techs: Vec<TechMiss>,
    /// The accuracy of the run saved before this one (reviews.json), if there's one.
    pub last_acc: Option<f64>,
    /// Why the card's button names its part: what it cost and how often it plays.
    pub cost: Option<String>,
    /// Next to no note matched: the part played, to check.
    pub none_hit: Option<String>,
}

impl PlayerView {
    /// This run in numbers (every frame the card is up: a pass over the notes, cheap next to drawing them).
    pub(super) fn run_stats(&self) -> RunStats {
        let judged: Vec<(f64, Judgement)> = self
            .scorer
            .groups
            .iter()
            .filter_map(|g| g.state.map(|j| (g.t, j)))
            .collect();
        let secs: Vec<(String, f64, f64)> = self
            .chart
            .sections
            .iter()
            .map(|s| (section_label(s), s.start, s.end))
            .collect();
        let states: Vec<Option<Judgement>> = self.scorer.groups.iter().map(|g| g.state).collect();
        let notes: Vec<(usize, Techs, bool)> = self
            .chart
            .glyphs
            .iter()
            .filter_map(|g| g.group.map(|k| (k, g.tech, g.in_chord)))
            .collect();
        // the runs saved for this part, newest first: this one is the first when it was saved (20 notes or more)
        let last_acc = (self.runs_for == self.history_key())
            .then(|| {
                let this_saved = self.runs.first().is_some_and(|r| r.notes.len() == judged.len());
                // (a part run compares with nothing, either way)
                let before = self
                    .runs
                    .iter()
                    .skip(usize::from(this_saved))
                    .find(|r| r.unheard == 0);
                before.map(|r| r.acc)
            })
            .flatten()
            .filter(|_| !judged.is_empty() && self.scorer.unheard() == 0);
        RunStats {
            acc: self.scorer.accuracy(),
            sections: by_section(&secs, &judged),
            techs: tech_misses(&notes, &states),
            last_acc,
            cost: (self.run_advice().1 == "sum_worst")
                .then(|| {
                    let (name, n, _) = self.advice_part()?;
                    let plays = if n > 1 {
                        format!(": it plays {n} times")
                    } else {
                        String::new()
                    };
                    Some(format!("{name} cost you the most{plays}"))
                })
                .flatten(),
            none_hit: (self.run_advice().1 == "sum_tuner").then(|| self.part_name.clone()),
        }
    }
}

/// The rows of the run's box (points): padding, caption, the figures' row, the section strip, gap, the lowest line,
/// gap, the techniques line, padding.
const STATS_H: [f32; 9] = [13.0, 13.0, 26.0, 11.0, 8.0, 17.0, 5.0, 19.0, 12.0];

/// Those rows at the text size in use (D1088: at 125% the figures stood against the caption over them).
pub fn stats_h() -> [f32; 9] {
    let mut h = STATS_H;
    let more = (text::text_size() as f32 / 100.0 - 1.0).max(0.0);
    h[2] += 28.0 * more;
    h[5] += 8.0 * more;
    h[6] += 8.0 * more;
    h
}

/// An accuracy's colour, the same on the results card, the review and its map, and the loop history (D979): three
/// flat steps by the percent shown, the miss red under 60, the warning orange to 84, the hit green from 85. No blend:
/// between red and green lie olive and brown.
pub fn acc_color(acc: f64) -> Color32 {
    let th = t();
    match (acc * 100.0).round() as i64 {
        ..60 => th.miss,
        60..85 => th.warn,
        _ => th.hit,
    }
}

/// A line of runs of text in their own colours and weights (13-14 pt), stopping before it would pass `max_w`.
pub fn summary_line(p: &Painter, parts: &[(String, Color32, u16)], at: Pos2, max_w: f32) -> f32 {
    let mut x = at.x;
    for (s, col, weight) in parts {
        let room = at.x + max_w - x;
        if room <= px(8.0) {
            break;
        }
        let r = txt(
            p,
            s,
            ipos(x, at.y),
            14.0,
            *col,
            *weight,
            Align2::LEFT_TOP,
            Some(room),
        );
        x = r.max.x;
    }
    x
}

/// The results ring (P61 R2, D1029): it carries how the run felt. Under 60% a flat amber with no light, to 84% the
/// gauge as everywhere, from 85% lit resin; a run that beat an old best (`old`: its accuracy, marked by a tick) is lit
/// at any score. The light comes up once for a run (`run`), in about a second, and then asks for no more frames.
pub fn draw_ring(p: &Painter, c: Pos2, acc: f64, old: Option<f64>, whole: bool, run: impl std::hash::Hash) {
    let th = t();
    let (r, w, u) = (64.0, 12.0, acc as f32);
    let (glow, lit) = ring_mood(acc, old.is_some(), whole);
    let color = (!glow).then(|| {
        let back = th.unlit;
        qrs_ui::raster::mix(back, th.accent, 0.55)
    });
    knobs::ring_gauge_glow(p, c, r, w, u, color, if glow { th.glow_a } else { 0.0 });
    let band = knobs::ring_band(p.pixels_per_point(), c, r, w, u);
    if lit {
        let k = qrs_ui::anim::smooth(p.ctx(), ("results-ring", run), 1.0, 0.5, Some(0.0));
        knobs::ring_lit(p, &band, k);
    }
    if let Some(b) = old {
        knobs::ring_tick(p, &band, b as f32, 2.0);
    }
}

/// (whether the ring's arc glows, whether it's lit resin) for an accuracy, by the percent shown; `beat`: an old best;
/// `whole`: not a part run (D1014), which is never lit.
fn ring_mood(acc: f64, beat: bool, whole: bool) -> (bool, bool) {
    let pc = (acc * 100.0).round() as i64;
    let beat = beat && whole;
    (pc >= 60 || beat, (pc >= 85 && whole) || beat)
}

/// The sections the strip gives their percentage (R2's M12): the lowest two and the best, in the order they come; the
/// earlier of equals. All alike, none is either: no figures.
fn labelled(secs: &[SectionAcc]) -> Vec<usize> {
    let acc = |k: usize| secs[k].tally.acc();
    let mut order: Vec<usize> = (0..secs.len()).collect();
    order.sort_by(|&a, &b| acc(a).total_cmp(&acc(b)));
    let (Some(&low), Some(&high)) = (order.first(), order.last()) else {
        return Vec::new();
    };
    if secs.len() > 1 && acc(high) - acc(low) < 1e-9 {
        return Vec::new();
    }
    let best = order
        .iter()
        .copied()
        .find(|&k| acc(k) == acc(high))
        .unwrap_or(high);
    // (the second lowest only while it's under the best)
    let mut out: Vec<usize> = order
        .into_iter()
        .take(2)
        .filter(|&k| acc(k) < acc(best))
        .collect();
    out.push(best);
    out.sort_unstable();
    out
}

/// Where the figures over the strip start: each centred on its section (`mid`), kept inside `lo..hi` and `gap` apart.
/// The sections keep their true widths; it's the figures that give way.
fn figure_places(mid: &[f32], w: &[f32], lo: f32, hi: f32, gap: f32) -> Vec<f32> {
    let mut at: Vec<f32> = mid.iter().zip(w).map(|(m, w)| m - w / 2.0).collect();
    let mut from = lo;
    for (x, w) in at.iter_mut().zip(w) {
        *x = x.max(from);
        from = *x + w + gap;
    }
    let mut to = hi;
    for (x, w) in at.iter_mut().zip(w).rev() {
        *x = x.min(to - w);
        to = *x - gap;
    }
    at
}

/// The run's box on the results card (P37.6d): "BY SECTION", a strip of the sections as long as they last coloured by
/// their accuracy (the lowest two and the best with their percentage over them), the lowest two named, then
/// the techniques that lost the most notes.
pub fn draw_run_stats(p: &Painter, ctx: &egui::Context, bx: Rect, stats: &RunStats) {
    let th = t();
    let rows = stats_h();
    paint::display(p, bx, Some(16.0), 4.0);
    let x0 = snap(bx.min.x + px(18.0));
    let x1 = snap(bx.max.x - px(18.0));
    let mut y = snap(bx.min.y + px(rows[0]));
    caps(
        p,
        "THIS RUN BY SECTION",
        ipos(x0, y),
        11.0,
        Align2::LEFT_TOP,
        None,
    );
    y = snap(y + px(rows[1] + rows[2]));
    // the strip: each section where it is in the song and as wide as it lasts, 2 px apart; the figures over theirs
    let secs = &stats.sections;
    let gap = px_line(2.0);
    let total: f64 = secs.iter().map(|s| (s.end - s.start).max(0.1)).sum();
    let strip_h = px(rows[3]);
    let mut done = 0.0;
    let mut mids = Vec::with_capacity(secs.len());
    for (k, sec) in secs.iter().enumerate() {
        let at = |t: f64| x0 + (x1 - x0) * (t / total) as f32;
        let from = snap(at(done));
        done += (sec.end - sec.start).max(0.1);
        let to = if k + 1 == secs.len() {
            x1
        } else {
            snap(at(done)) - gap
        };
        let r = Rect::from_min_max(pos2(from, y), pos2(to.max(from + px_line(1.0)), y + strip_h));
        mids.push(r.center().x);
        let col = acc_color(sec.tally.acc());
        // (nothing right in it: faint over a solid foot, as the review's map)
        let faint = sec.tally.acc() == 0.0;
        let fill = col.gamma_multiply(if faint { 0.35 } else { 0.9 });
        p.rect_filled(r, px(3.0).min(r.width() / 2.0), fill);
        if faint {
            let foot = Rect::from_min_max(pos2(r.min.x, r.max.y - px(2.0)), r.max);
            p.rect_filled(foot, 0.0, col);
        }
    }
    let shown = labelled(secs);
    let words: Vec<String> = shown.iter().map(|&k| pct(secs[k].tally.acc())).collect();
    let fst = |k: usize| Style::new(11.0, 800, acc_color(secs[k].tally.acc()));
    let widths: Vec<f32> = shown
        .iter()
        .zip(&words)
        .map(|(&k, s)| text::width(ctx, s, fst(k)))
        .collect();
    let mids: Vec<f32> = shown.iter().map(|&k| mids[k]).collect();
    for ((&k, s), x) in shown
        .iter()
        .zip(&words)
        .zip(figure_places(&mids, &widths, x0, x1, px(6.0)))
    {
        text::draw(
            p,
            s,
            pos2(snap(x), y - px(1.0)),
            Align2::LEFT_BOTTOM,
            fst(k),
            None,
        );
    }
    y = snap(y + strip_h + px(rows[4]));
    let second = snap(y + px(rows[5] + rows[6]));
    if let Some(part) = &stats.none_hit {
        let line = |words: String, y: f32| summary_line(p, &[(words, th.text_2, 700)], pos2(x0, y), x1 - x0);
        let none = secs.iter().all(|s| s.tally.acc() == 0.0);
        let words = if none {
            "Not one note matched."
        } else {
            "Next to nothing matched."
        };
        line(words.into(), y);
        line(
            format!("Check your tuning and that you're on the right part ({part})."),
            second,
        );
        return;
    }
    // the lowest two (below 95%)
    let mut weak: Vec<&SectionAcc> = secs.iter().filter(|s| s.tally.acc() < 0.95).collect();
    weak.sort_by(|a, b| a.tally.acc().total_cmp(&b.tally.acc()));
    let all = weak.len();
    let mut low: Vec<(String, Color32, u16)> = Vec::new();
    // (all alike: none is the lowest)
    let same = secs.len() > 1
        && secs
            .iter()
            .all(|s| (s.tally.acc() - secs[0].tally.acc()).abs() < 1e-9);
    if same && all > 0 {
        let a = secs[0].tally.acc();
        low.push(("Every section the same: ".into(), th.caption, 600));
        low.push((pct(a), acc_color(a), 800));
    } else if weak.is_empty() {
        low.push(("Every section at 95% or better".into(), th.hit, 700));
    } else {
        low.push(("Lowest sections: ".into(), th.caption, 600));
        for (k, s) in weak.iter().take(2).enumerate() {
            if k > 0 {
                low.push(("  ·  ".into(), th.caption, 500));
            }
            low.push((format!("{} ", s.name), th.text_2, 700));
            low.push((pct(s.tally.acc()), acc_color(s.tally.acc()), 800));
        }
    }
    // the techniques that lost the most notes
    let mut missed: Vec<(String, Color32, u16)> = Vec::new();
    if stats.techs.is_empty() {
        missed.push(("No note missed on a technique or a chord".into(), th.text_2, 600));
    } else {
        missed.push(("Most missed: ".into(), th.caption, 600));
        for (k, tm) in stats.techs.iter().take(3).enumerate() {
            if k > 0 {
                missed.push(("  ·  ".into(), th.caption, 500));
            }
            missed.push((format!("{} ", tm.name), th.text_2, 700));
            let of = if k == 0 {
                format!("{} of {} missed", tm.tally.missed, tm.tally.judged)
            } else {
                format!("{} of {}", tm.tally.missed, tm.tally.judged)
            };
            missed.push((of, th.text, 800));
        }
    }
    // the button loops a part: why that one first, then the lowest sections (under 90%) or what was missed
    let (first, next) = match &stats.cost {
        Some(cost) => (
            vec![(cost.clone(), th.text, 700)],
            if stats.acc < 0.9 { low } else { missed },
        ),
        None => (low, missed),
    };
    summary_line(p, &first, pos2(x0, y), x1 - x0);
    summary_line(p, &next, pos2(x0, second), x1 - x0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D1029: flat under 60%, as everywhere to 84, lit from 85; beating an old best lights it at any score.
    #[test]
    fn the_ring_follows_the_run() {
        assert_eq!(ring_mood(0.15, false, true), (false, false));
        assert_eq!(ring_mood(0.594, false, true), (false, false));
        assert_eq!(ring_mood(0.60, false, true), (true, false));
        assert_eq!(ring_mood(0.844, false, true), (true, false));
        assert_eq!(ring_mood(0.846, false, true), (true, true));
        assert_eq!(ring_mood(0.15, true, true), (true, true));
        // a part run is never lit, whatever its score
        assert_eq!(ring_mood(0.95, true, false), (true, false));
        assert_eq!(ring_mood(0.4, true, false), (false, false));
    }

    /// M12: the figures are the lowest two and the best, whatever their widths.
    #[test]
    fn the_strip_labels_the_lowest_two_and_the_best() {
        let secs = |accs: &[f64]| -> Vec<SectionAcc> {
            accs.iter()
                .map(|&a| SectionAcc {
                    name: "x".into(),
                    start: 0.0,
                    end: 1.0,
                    tally: Tally {
                        judged: 100,
                        missed: 0,
                        points: a * 100.0,
                    },
                })
                .collect()
        };
        assert_eq!(labelled(&secs(&[0.9, 0.5, 0.7, 1.0, 0.6, 1.0])), [1, 3, 4]);
        assert_eq!(labelled(&secs(&[0.5, 0.9])), [0, 1]);
        assert_eq!(labelled(&secs(&[0.9, 0.5, 0.9])), [0, 1]);
        assert_eq!(labelled(&secs(&[0.7])), [0]);
        assert!(labelled(&secs(&[0.8, 0.8, 0.8])).is_empty());
        assert!(labelled(&[]).is_empty());
    }

    /// The figures stay in the strip's width and off each other, and sit on their section where they can.
    #[test]
    fn the_strips_figures_give_way_not_its_sections() {
        let w = [20.0, 20.0, 20.0];
        assert_eq!(
            figure_places(&[50.0, 100.0, 150.0], &w, 0.0, 200.0, 6.0),
            [40.0, 90.0, 140.0]
        );
        for mid in [[2.0, 4.0, 6.0], [195.0, 197.0, 199.0], [100.0, 101.0, 199.0]] {
            let at = figure_places(&mid, &w, 0.0, 200.0, 6.0);
            assert!(at[0] >= 0.0 && at[2] + 20.0 <= 200.0, "{at:?}");
            assert!(at.windows(2).all(|p| p[1] - p[0] >= 26.0 - 1e-3), "{at:?}");
        }
    }

    fn run(score: i64, acc: f64, at: f64) -> Run {
        Run {
            score,
            acc: Some(acc),
            speed: 1.0,
            at: Some(at),
        }
    }

    /// D979: three flat colours by the percent shown, never a blend.
    #[test]
    fn accuracy_has_three_flat_colours() {
        let th = t();
        for (a, c) in [
            (0.0, th.miss),
            (0.594, th.miss),
            (0.595, th.warn),
            (0.844, th.warn),
            (0.845, th.hit),
            (1.0, th.hit),
        ] {
            assert_eq!(acc_color(a), c, "{a}");
        }
    }

    #[test]
    fn repeated_best_runs_fold_into_one_row() {
        let top = [
            run(38900, 0.84, 10.0),
            run(38900, 0.8401, 30.0),
            run(35100, 0.79, 20.0),
        ];
        let c = collapse_runs(&top);
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].times, c[0].first, c[0].of.clone()), (2, 0, vec![0, 1]));
        assert_eq!(c[0].run.at, Some(30.0), "the newest repeat's date");
        assert_eq!((c[1].run.score, c[1].times, c[1].first), (35100, 1, 2));
        // the same score at another accuracy is another run
        assert_eq!(collapse_runs(&[run(100, 0.5, 0.0), run(100, 0.6, 0.0)]).len(), 2);
        assert!(collapse_runs(&[]).is_empty());
    }

    #[test]
    fn ordinals() {
        let got: Vec<String> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 102].map(ordinal).to_vec();
        assert_eq!(
            got,
            [
                "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "102nd"
            ]
        );
    }

    #[test]
    fn sections_tally_their_notes() {
        let (h, l, m) = (Judgement::Hit, Judgement::Late, Judgement::Miss);
        let secs = vec![
            ("Intro".to_string(), 0.0, 10.0),
            ("Chorus".to_string(), 10.0, 20.0),
            ("No guitar".to_string(), 20.0, 30.0),
            ("Chorus 2".to_string(), 30.0, 40.0),
        ];
        let judged = [(1.0, h), (2.0, l), (11.0, m), (12.0, h), (31.0, h), (39.999, h)];
        let s = by_section(&secs, &judged);
        let names: Vec<&str> = s.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(
            names,
            ["Intro", "Chorus", "Chorus 2"],
            "an empty section is left out"
        );
        assert!((s[0].tally.acc() - 0.75).abs() < 1e-9);
        assert_eq!((s[1].tally.judged, s[1].tally.missed), (2, 1));
        assert_eq!(s[2].tally.acc(), 1.0);
    }

    #[test]
    fn techniques_rank_by_notes_missed() {
        let (h, m) = (Some(Judgement::Hit), Some(Judgement::Miss));
        // groups: 0 bend hit, 1 bend missed, 2 slide missed, 3 slide missed, 4 a chord (two notes, palm muted)
        // missed, 5 not judged yet
        let notes = [
            (0, Techs::BEND, false),
            (1, Techs::BEND, false),
            (2, Techs::SLIDE, false),
            (3, Techs::UNPITCHED_SLIDE, false),
            (4, Techs::PALM_MUTE, true),
            (4, Techs::PALM_MUTE, true),
            (5, Techs::BEND, false),
        ];
        let state = [h, m, m, m, m, None];
        let t = tech_misses(&notes, &state);
        let got: Vec<(&str, u32, u32)> = t
            .iter()
            .map(|x| (x.name, x.tally.missed, x.tally.judged))
            .collect();
        assert_eq!(
            got,
            [
                ("slides", 2, 2),
                ("palm mutes", 1, 1),
                ("chords", 1, 1),
                ("bends", 1, 2)
            ]
        );
    }
}
