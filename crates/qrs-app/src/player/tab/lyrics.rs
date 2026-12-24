//! The lyric line under the notes (P54.21, D350-D352; ported from natea's public PR #20, new in quickRS): each word
//! of a song's lyrics written under the note it is sung on, the way a songbook prints them. Under the staff when
//! there is one (between it and the tab when both show), else under the tab.
//!
//! Kept apart from the tab's drawing so other renderers (a printed page) can use it: `lyric_marks` and
//! `place_words` are the layout (no painter), `draw_lyric_line` paints one row's line with egui.
//!
//! The karaoke line (the Lyrics tile and the highway's lyric band, P54.21, D356): `sung_at` says which line is being
//! sung and which comes next, `wrap_syllables` and `rows_in_view` lay a line out in rows; the painting is the
//! player's (`tiles.rs`).

use std::ops::Range;

use eframe::egui::{Align2, Painter};
use qrs_formats::lyrics::Line;
use qrs_ui::text::Style;
use qrs_ui::theme::t;

/// One word (or part of one) of the lyric line: when it's sung, and what's written.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricMark {
    pub time: f64,
    pub end: f64,
    /// As written under the notes: a syllable that runs on into the next ends with a hyphen.
    pub text: String,
}

/// The syllables sung in [t0, t1), in order, as the lyric line writes them.
pub fn lyric_marks(lines: &[Line], t0: f64, t1: f64) -> Vec<LyricMark> {
    let mut out = Vec::new();
    // (lines are in time order: from the first that hasn't ended before t0 to the first that starts at t1 or later)
    let from = lines.partition_point(|l| l.end() < t0);
    for l in &lines[from..] {
        if l.start() >= t1 {
            break;
        }
        for s in l.syllables.iter().filter(|s| s.time >= t0 && s.time < t1) {
            let word = s.text.trim_end();
            if word.is_empty() {
                continue;
            }
            // (a word's end keeps its space in `text`; a syllable without one runs on into the next: lyrics.rs)
            let joins = !s.text.ends_with(' ');
            out.push(LyricMark {
                time: s.time,
                end: s.end,
                text: if joins {
                    format!("{word}-")
                } else {
                    word.to_string()
                },
            });
        }
    }
    out
}

/// Where each word of a row's line starts (its left edge), from where its note is (`x`: the word centred under it)
/// and how wide it is: a word that would run into the one before is moved right, `gap` clear of it; then words that
/// would pass `right` (the row's end) are pulled back left, `gap` apart, so the line stays on its row.
pub fn place_words(words: &[(f64, f64)], gap: f64, right: f64) -> Vec<f64> {
    let mut edge = f64::NEG_INFINITY;
    let mut lefts: Vec<f64> = words
        .iter()
        .map(|&(x, w)| {
            let left = (x - w / 2.0).max(edge + gap);
            edge = left + w;
            left
        })
        .collect();
    let mut limit = right;
    for (left, &(_, w)) in lefts.iter_mut().zip(words).rev() {
        if *left + w <= limit {
            break;
        }
        *left = limit - w;
        limit = *left - gap;
    }
    lefts
}

/// The line's text size (points; the text size setting scales it).
pub fn lyric_size(compact: bool) -> f32 {
    if compact { 12.0 } else { 13.0 }
}

/// One row's lyric line, its middle at `y` (pixels): the words sung in [t0, t1), each under `x_of(time)` (pixels),
/// kept before `right`. The one being sung at `now` is in the accent, those sung already bright, those to come dim,
/// as the Lyrics tile has them (`now` = None, e.g. a printed page: all bright).
#[allow(clippy::too_many_arguments)]
pub fn draw_lyric_line(
    p: &Painter,
    lines: &[Line],
    (t0, t1): (f64, f64),
    x_of: impl Fn(f64) -> f64,
    y: f64,
    right: f64,
    now: Option<f64>,
    compact: bool,
) {
    let marks = lyric_marks(lines, t0, t1);
    if marks.is_empty() {
        return;
    }
    let th = t();
    let ctx = p.ctx();
    // (no word starts left of what the page shows, nor runs past it: a row's first word, centred under a note by the
    // bar line, was cut at the well's edge; a row with more words than room sets them a little smaller, down to 85%,
    // P54.39a)
    let ppp = p.pixels_per_point() as f64;
    let lo = p.clip_rect().min.x as f64 * ppp + super::ipx(2.0);
    let right = right.min(p.clip_rect().max.x as f64 * ppp - super::ipx(2.0));
    let base = lyric_size(compact);
    // (measured bold: the word being sung is drawn at 800, and its plain width let it meet the next word)
    let widths = |size: f32| -> Vec<f64> {
        let st = Style::new(size, 800, th.text_2);
        marks.iter().map(|m| super::tw(ctx, &m.text, st)).collect()
    };
    // (closer first, then smaller: the first that fits; none fits, the last, and words past the row's end aren't
    // drawn rather than cut)
    let tries = [(1.0f32, 7.0), (1.0, 5.0), (0.92, 5.0), (0.85, 5.0)];
    let (size, gap, ws) = tries
        .iter()
        .map(|&(k, g)| (base * k, super::ipx(g), widths(base * k)))
        .find(|(_, g, ws)| ws.iter().sum::<f64>() + g * (ws.len() as f64 - 1.0) <= right - lo)
        .unwrap_or_else(|| (base * 0.85, super::ipx(5.0), widths(base * 0.85)));
    let plain = Style::new(size, 600, th.text_2);
    let words: Vec<(f64, f64)> = marks.iter().zip(&ws).map(|(m, &w)| (x_of(m.time), w)).collect();
    let mut lefts = place_words(&words, gap, right);
    let mut edge = lo;
    for (l, &(_, w)) in lefts.iter_mut().zip(&words) {
        if *l < edge {
            *l = edge;
        }
        edge = *l + w + gap;
    }
    for ((m, left), &(_, w)) in marks.iter().zip(lefts).zip(&words) {
        if left + w > right + 0.5 {
            continue;
        }
        let st = match now {
            Some(now) if m.time <= now && now < m.end => Style::new(size, 800, th.accent_ink),
            Some(now) if m.time > now => plain,
            _ => Style::new(size, 600, th.text),
        };
        super::put(p, &m.text, left, y, Align2::LEFT_CENTER, st, None);
    }
}

/// Which lyric lines show at `now` (the Lyrics tile and the highway's band): `line` is being sung (it shows 0.4 s
/// before its first syllable, and goes 2 s after its end when the next is more than 2 s away), `next` is the one
/// after it, `main` the one to show big: the line being sung, else the next when it starts within 8 s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sung {
    pub line: Option<usize>,
    pub next: Option<usize>,
    pub main: Option<usize>,
}

/// `starts` = each line's start (`Line::start`), in order.
pub fn sung_at(lines: &[Line], starts: &[f64], now: f64) -> Sung {
    let i = starts.partition_point(|&s| s <= now + 0.4);
    let mut line = i.checked_sub(1);
    let next = (i < lines.len()).then_some(i);
    if let Some(l) = line
        && now > lines[l].end() + 2.0
        && next.is_none_or(|n| lines[n].start() - now > 2.0)
    {
        line = None; // a long instrumental gap, or the last line long gone
    }
    let main = line.or(next.filter(|&n| lines[n].start() - now < 8.0));
    Sung { line, next, main }
}

/// A line's syllables in rows no wider than `width` (`widths[i]`: syllable i's width): words kept whole, a word wider
/// than a row broken between its syllables. Each row as a range of syllables.
pub fn wrap_syllables(line: &Line, widths: &[f64], width: f64) -> Vec<Range<usize>> {
    let mut rows: Vec<Range<usize>> = Vec::new();
    let (mut row_start, mut row_w) = (0usize, 0.0);
    let mut word_start = 0usize;
    let n = line.syllables.len().min(widths.len());
    for i in 0..n {
        let ends_word = line.syllables[i].text.ends_with(' ') || i + 1 == n;
        if !ends_word {
            continue;
        }
        let word = word_start..i + 1;
        let total: f64 = widths[word.clone()].iter().sum();
        // (a word too wide for a row goes syllable by syllable)
        let pieces: Vec<Range<usize>> = if total <= width {
            vec![word]
        } else {
            word.map(|k| k..k + 1).collect()
        };
        for piece in pieces {
            let pw: f64 = widths[piece.clone()].iter().sum();
            if piece.start > row_start && row_w + pw > width {
                rows.push(row_start..piece.start);
                (row_start, row_w) = (piece.start, 0.0);
            }
            row_w += pw;
        }
        word_start = i + 1;
    }
    if n > row_start {
        rows.push(row_start..n);
    }
    rows
}

/// Which of a line's `rows` to show when only `max` fit: from the row holding the syllable being sung (the first not
/// over at `now`), as far as `max` rows go, never past the last.
pub fn rows_in_view(line: &Line, rows: &[Range<usize>], max: usize, now: f64) -> Range<usize> {
    if rows.len() <= max {
        return 0..rows.len();
    }
    let cur = rows
        .iter()
        .position(|r| line.syllables[r.clone()].iter().any(|s| s.end > now))
        .unwrap_or(rows.len() - 1);
    let start = cur.min(rows.len() - max);
    start..start + max
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::lyrics::{RawSyllable, build_lines};

    fn raw(time: f64, text: &str) -> RawSyllable {
        RawSyllable {
            time,
            length: 0.3,
            text: text.into(),
            pitch: None,
        }
    }

    fn words(lines: &[Line], t0: f64, t1: f64) -> Vec<String> {
        lyric_marks(lines, t0, t1).into_iter().map(|m| m.text).collect()
    }

    #[test]
    fn a_row_has_its_words_with_hyphens_inside_a_word() {
        // "Hel-lo world" then "good-bye", as RS stores them (a trailing "-" joins, "+" ends the line)
        let lines = build_lines(&[
            raw(1.0, "Hel-"),
            raw(1.5, "lo"),
            raw(2.0, "world+"),
            raw(6.0, "good-"),
            raw(6.5, "bye"),
        ]);
        assert_eq!(words(&lines, 0.0, 4.0), ["Hel-", "lo", "world"]);
        // a row that starts inside a line takes only what's sung in it
        assert_eq!(words(&lines, 1.5, 6.25), ["lo", "world", "good-"]);
        assert_eq!(words(&lines, 6.25, 10.0), ["bye"]);
        assert!(words(&lines, 2.5, 5.9).is_empty() && words(&lines, 20.0, 30.0).is_empty());
        let m = &lyric_marks(&lines, 0.0, 1.2)[0];
        assert_eq!((m.time, m.end), (1.0, 1.3));
        assert!(lyric_marks(&[], 0.0, 100.0).is_empty());
    }

    #[test]
    fn words_sit_under_their_notes_and_never_run_into_each_other() {
        // (where the note is, how wide the word is)
        let lefts = place_words(&[(100.0, 40.0), (200.0, 40.0)], 5.0, 1000.0);
        assert_eq!(lefts, [80.0, 180.0], "room enough: each centred under its note");
        // fast notes: the second word moves right, clear of the first, and the third clear of that
        let lefts = place_words(&[(100.0, 60.0), (110.0, 40.0), (120.0, 40.0)], 5.0, 1000.0);
        assert_eq!(lefts, [70.0, 135.0, 180.0]);
        assert!(place_words(&[], 5.0, 100.0).is_empty());
    }

    #[test]
    fn words_stay_on_their_row() {
        // the last would pass the row's end at 200: it and those before it are pulled back, still apart
        let lefts = place_words(&[(100.0, 40.0), (170.0, 40.0), (190.0, 40.0)], 5.0, 200.0);
        assert_eq!(lefts, [70.0, 115.0, 160.0]);
        for (l, w) in lefts.iter().zip([40.0, 40.0, 40.0]) {
            assert!(l + w <= 200.0);
        }
        assert!(lefts.windows(2).all(|p| p[1] - p[0] >= 45.0));
    }

    #[test]
    fn the_line_being_sung_and_the_next() {
        // two lines (1-2.3 s and 3-4.3 s), then a long gap and a third at 30 s
        let lines = build_lines(&[
            raw(1.0, "one"),
            raw(2.0, "two+"),
            raw(3.0, "three"),
            raw(4.0, "four+"),
            raw(30.0, "late+"),
        ]);
        let starts: Vec<f64> = lines.iter().map(|l| l.start()).collect();
        let at = |now| sung_at(&lines, &starts, now);
        // before the first: it shows big within 8 s, not being sung yet
        assert_eq!(
            at(0.0),
            Sung {
                line: None,
                next: Some(0),
                main: Some(0)
            }
        );
        // 0.4 s early it counts as sung, the next waits
        assert_eq!(
            at(0.7),
            Sung {
                line: Some(0),
                next: Some(1),
                main: Some(0)
            }
        );
        assert_eq!(at(3.5).main, Some(1));
        // the long gap: the second line goes 2 s after its end, the third shows 8 s before it starts
        assert_eq!(
            at(10.0),
            Sung {
                line: None,
                next: Some(2),
                main: None
            }
        );
        assert_eq!(at(23.0).main, Some(2));
        assert_eq!(
            at(40.0),
            Sung {
                line: None,
                next: None,
                main: None
            }
        );
        assert_eq!(sung_at(&[], &[], 5.0).main, None);
    }

    #[test]
    fn a_line_wraps_between_words() {
        // "Hel-lo big world": syllables "Hel", "lo ", "big ", "world " (widths 20, 20, 30, 50)
        let lines = build_lines(&[
            raw(1.0, "Hel-"),
            raw(1.5, "lo"),
            raw(2.0, "big"),
            raw(2.5, "world+"),
        ]);
        let l = &lines[0];
        let w = [20.0, 20.0, 30.0, 50.0];
        assert_eq!(
            wrap_syllables(l, &w, 200.0),
            std::iter::once(0..4).collect::<Vec<_>>()
        );
        assert_eq!(wrap_syllables(l, &w, 80.0), [0..3, 3..4], "Hello big | world");
        assert_eq!(wrap_syllables(l, &w, 50.0), [0..2, 2..3, 3..4]);
        // a word wider than a row breaks between its syllables
        assert_eq!(wrap_syllables(l, &w, 25.0), [0..1, 1..2, 2..3, 3..4]);
        // the rows in view follow the singing
        let rows = wrap_syllables(l, &w, 50.0);
        assert_eq!(rows_in_view(l, &rows, 2, 0.0), 0..2);
        assert_eq!(rows_in_view(l, &rows, 2, 2.1), 1..3);
        assert_eq!(rows_in_view(l, &rows, 2, 9.0), 1..3);
        assert_eq!(rows_in_view(l, &rows, 5, 9.0), 0..3);
    }
}
