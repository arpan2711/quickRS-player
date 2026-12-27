//! The Rig card's chain in as many rows as it needs, every unit in view (P62.19, D1115): one row when it fits, two
//! for most songs' rigs, three or more for long ones. The signal's cable runs off a row's end and back to the start
//! of the next.

use super::*;

/// A unit's height: alone on its row's strip as it always was, and in two rows or more (points).
const ONE_H: f32 = 60.0;
const ROW_H: f32 = 46.0;
/// Another row is taken when the units would come out lower than this in `rows` of them.
fn least(rows: usize) -> f32 {
    match rows {
        1 => 38.0,
        2 => 32.0,
        3 => 31.0,
        4 => 30.0,
        _ => 27.0,
    }
}
const MOST_ROWS: usize = 6;
const GAP: f32 = 7.0;
const ADD_W: f32 = 22.0;
/// From the well's edge to the first unit's gap: the jack and the cable's turn.
const SIDE: f32 = 18.0;
/// Between a row and the cable that runs back under it.
const LANE: f32 = 5.0;
const PAD: f32 = 7.0;

/// A unit's width for a height of 1 (a capture unit with no file is a narrow dashed tile, P54.24).
pub(super) fn aspect(b: &Block) -> f32 {
    if faces::silver::missing(b) {
        return 0.62;
    }
    let s = faces::board_size(b);
    s.x / s.y.max(1.0)
}

/// The rows (the units of each, from..to; the + is one more at the end) and the units' height.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Plan {
    pub rows: Vec<(usize, usize)>,
    pub h: f32,
}

/// The rows' ends that keep the order and make the widest row as narrow as it can be.
fn breaks(w: &[f32], gap: f32, rows: usize) -> Vec<(usize, usize)> {
    let n = w.len();
    let span = |a: usize, b: usize| w[a..b].iter().sum::<f32>() + gap * (b - a + 1) as f32;
    // best[r][e]: the first e in r rows, as (the widest row, where the last one starts)
    let mut best = vec![vec![(f32::INFINITY, 0usize); n + 1]; rows + 1];
    best[0][0] = (0.0, 0);
    for r in 1..=rows {
        for e in r..=n {
            for s in (r - 1)..e {
                let v = best[r - 1][s].0.max(span(s, e));
                if v < best[r][e].0 {
                    best[r][e] = (v, s);
                }
            }
        }
    }
    let mut out = Vec::with_capacity(rows);
    let mut e = n;
    for r in (1..=rows).rev() {
        let s = best[r][e].1;
        out.push((s, e));
        e = s;
    }
    out.reverse();
    out
}

/// The fewest rows, `from` at least, that keep the units a good size in a well `w` wide.
pub(super) fn plan(aspects: &[f32], w: f32, from: usize) -> Plan {
    let avail = w - 2.0 * px(SIDE);
    let n = aspects.len() + 1;
    let mut best: Option<Plan> = None;
    for rows in from.clamp(1, n)..=MOST_ROWS.min(n).max(from.clamp(1, n)) {
        let cap = px(if rows == 1 { ONE_H } else { ROW_H });
        let mut ws: Vec<f32> = aspects.iter().map(|a| a * cap).collect();
        ws.push(px(ADD_W));
        let lines = breaks(&ws, px(GAP), rows);
        let h = lines.iter().fold(cap, |h, &(s, e)| {
            let units: f32 = aspects[s..e.min(aspects.len())].iter().sum();
            let fixed = px(GAP) * (e - s + 1) as f32 + if e == n { px(ADD_W) } else { 0.0 };
            if units > 0.0 {
                h.min((avail - fixed) / units)
            } else {
                h
            }
        });
        let h = h.max(1.0);
        let fine = h >= px(least(rows)) - 0.01;
        if best.as_ref().is_none_or(|b| h > b.h || fine) {
            best = Some(Plan { rows: lines, h });
        }
        if fine {
            break;
        }
    }
    best.unwrap_or(Plan {
        rows: vec![(0, n)],
        h: px(ROW_H),
    })
}

impl Plan {
    /// The strip's height: the rows, the cable between them and no more (the owner: "why are we wasting a whole row").
    fn strip_h(&self) -> f32 {
        let n = self.rows.len() as f32;
        n * self.h + (n - 1.0) * 2.0 * px(LANE) + 2.0 * px(PAD)
    }
}

/// The rows and the strip's height that suit every one of `boards` in a well `w` wide. A song's tones all get the
/// same: the card (and what's under it) stays put as the song changes its tone, and none leaves a row of it empty.
pub(super) fn shared<'a>(boards: impl Iterator<Item = &'a Board>, w: f32) -> (usize, f32) {
    let all: Vec<Vec<f32>> = boards.map(|b| b.blocks.iter().map(aspect).collect()).collect();
    let rows = all.iter().map(|a| plan(a, w, 1).rows.len()).max().unwrap_or(1);
    let h = all
        .iter()
        .map(|a| plan(a, w, rows).strip_h())
        .fold(px(ROW_H + 2.0 * PAD), f32::max);
    (rows, h.ceil())
}

/// Where everything is in the well.
pub(super) struct Lay {
    pub units: Vec<Rect>,
    pub add: Rect,
    /// Each row's middle.
    pub ys: Vec<f32>,
    /// Under each row but the last, where its cable runs back.
    pub backs: Vec<f32>,
}

/// `from`: the least rows (`shared`'s).
pub(super) fn lay(aspects: &[f32], well: Rect, from: usize) -> Lay {
    let Plan { rows, mut h } = plan(aspects, well.width(), from);
    let n = rows.len() as f32;
    // (a well lower than its rows want: smaller units, never over its edge)
    let room = well.height() - 2.0 * px(PAD) - (n - 1.0) * 2.0 * px(LANE);
    h = h.min(room / n).max(1.0);
    let lane = px(LANE) + (room - n * h).max(0.0) / (2.0 * n);
    let used = n * h + (n - 1.0) * 2.0 * lane;
    let mut y = well.center().y - used / 2.0;
    let avail = well.width() - 2.0 * px(SIDE);
    let mut out = Lay {
        units: Vec::with_capacity(aspects.len()),
        add: Rect::NOTHING,
        ys: Vec::new(),
        backs: Vec::new(),
    };
    for (ri, &(s, e)) in rows.iter().enumerate() {
        let cy = y + h / 2.0;
        out.ys.push(cy);
        if ri + 1 < rows.len() {
            out.backs.push(y + h + lane);
        }
        let w_of = |i: usize| aspects.get(i).map_or(px(ADD_W), |a| a * h);
        let sum: f32 = (s..e).map(w_of).sum();
        let gap = (avail - sum) / ((e - s) as f32 + 1.0);
        let mut x = well.min.x + px(SIDE) + gap;
        for i in s..e {
            let w = w_of(i);
            if i < aspects.len() {
                out.units.push(Rect::from_min_size(pos2(x, y), vec2(w, h)));
            } else {
                out.add = Rect::from_center_size(pos2(x + w / 2.0, cy), Vec2::splat(w));
            }
            x += w + gap;
        }
        y += h + 2.0 * lane;
    }
    out
}

/// The cable from the first jack to the last, under the units.
pub(super) fn cables(p: &Painter, well: Rect, l: &Lay) {
    let wire = Stroke::new(2.0, Color32::from_rgb(71, 89, 107));
    let (lx, rx) = (well.min.x + px(12.0), well.max.x - px(12.0));
    for &y in &l.ys {
        p.line_segment([pos2(lx, y), pos2(rx, y)], wire);
    }
    let r = px(6.0);
    // (a quarter turn round `c`, from one angle to the other)
    let arc = |c: Pos2, a0: f32, a1: f32| {
        (0..=6).map(move |i| {
            let a = (a0 + (a1 - a0) * i as f32 / 6.0).to_radians();
            c + vec2(a.cos(), a.sin()) * r
        })
    };
    for (i, &back) in l.backs.iter().enumerate() {
        let (from, to) = (l.ys[i], l.ys[i + 1]);
        let (x0, x1) = (lx - px(5.0), rx + px(5.0));
        let mut pts = vec![pos2(rx - r, from)];
        pts.extend(arc(pos2(x1 - r, from + r), -90.0, 0.0));
        pts.extend(arc(pos2(x1 - r, back - r), 0.0, 90.0));
        pts.extend(arc(pos2(x0 + r, back + r), 270.0, 180.0));
        pts.extend(arc(pos2(x0 + r, to - r), 180.0, 90.0));
        pts.push(pos2(lx + r, to));
        p.add(egui::Shape::line(pts, wire));
    }
}

// -- dragging a unit --------------------------------------------------------------------------------------------------

/// The chain's rows, from its units' places in order: a unit left of the one before it starts a new row.
fn lines(rects: &[(u32, Rect)]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for i in 0..rects.len() {
        match out.last_mut() {
            Some(l) if rects[i].1.center().x > rects[i - 1].1.center().x => l.1 = i + 1,
            _ => out.push((i, i + 1)),
        }
    }
    out
}

/// Where unit `uid`, let go with its centre at `at`, goes in the order (as `board::move` takes it): on the row
/// nearest to it, after the units left of it.
pub(super) fn drop_index(rects: &[(u32, Rect)], uid: u32, at: Pos2) -> usize {
    let off = |l: &(usize, usize)| (rects[l.0].1.center().y - at.y).abs();
    let Some((s, e)) = lines(rects).into_iter().min_by(|a, b| off(a).total_cmp(&off(b))) else {
        return 0;
    };
    let before = rects[..s].iter().filter(|(u, _)| *u != uid).count();
    let left = rects[s..e]
        .iter()
        .filter(|(u, r)| *u != uid && r.center().x < at.x)
        .count();
    before + left
}

/// The gap a lifted unit would drop into: its middle, and the units' top and bottom there (None: it's there already).
pub(super) fn drop_gap(rects: &[(u32, Rect)], uid: u32, at: Pos2, gap: f32) -> Option<(f32, (f32, f32))> {
    let to = drop_index(rects, uid, at);
    if rects.iter().position(|(u, _)| *u == uid) == Some(to) {
        return None;
    }
    let others: Vec<Rect> = rects.iter().filter(|(u, _)| *u != uid).map(|(_, r)| *r).collect();
    let a = to.checked_sub(1).and_then(|i| others.get(i)).copied();
    let b = others.get(to).copied();
    let far = |r: Rect| (r.center().y - at.y).abs();
    let (x, r) = match (a, b) {
        (Some(a), Some(b)) if a.center().x < b.center().x => ((a.max.x + b.min.x) / 2.0, a),
        // (the end of one row, or the start of the next: the one it's held over)
        (Some(a), Some(b)) if far(a) > far(b) => (b.min.x - gap / 2.0, b),
        (Some(a), _) => (a.max.x + gap / 2.0, a),
        (None, Some(b)) => (b.min.x - gap / 2.0, b),
        (None, None) => return None,
    };
    Some((x, (r.min.y - px(3.0), r.max.y + px(3.0))))
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f32 = 362.0;

    fn board(ids: &[&str]) -> Vec<f32> {
        ids.iter().map(|id| aspect(&Block::of(id).unwrap())).collect()
    }

    const SONG: [&str; 6] = ["squeeze", "amp_crunch", "gate", "cab_4x12", "studio_eq", "hall"];
    const LONG: [&str; 12] = [
        "wah",
        "squeeze",
        "green",
        "boost",
        "amp_crunch",
        "gate",
        "cab_4x12",
        "studio_eq",
        "chorus",
        "phaser",
        "tape_echo",
        "hall",
    ];

    /// Every unit and the + inside the well, none over another, in order along each row.
    fn whole(a: &[f32], well: Rect) -> Lay {
        let l = lay(a, well, 1);
        assert_eq!(l.units.len(), a.len());
        let mut all = l.units.clone();
        all.push(l.add);
        for (i, r) in all.iter().enumerate() {
            assert!(well.shrink(4.0).contains_rect(*r), "{r:?} inside {well:?}");
            for o in &all[..i] {
                assert!(!r.expand(1.0).intersects(*o), "{r:?} over {o:?}");
            }
        }
        l
    }

    #[test]
    fn a_chain_takes_the_rows_it_needs_and_shows_every_unit() {
        for (ids, rows) in [(&SONG[..2], 1), (&SONG[..], 2), (&LONG[..], 3)] {
            let a = board(ids);
            assert_eq!(plan(&a, W, 1).rows.len(), rows, "{ids:?}");
            let well = Rect::from_min_size(pos2(20.0, 20.0), vec2(W, plan(&a, W, 1).strip_h()));
            let l = whole(&a, well);
            assert_eq!(l.ys.len(), rows);
            assert!(l.units[0].height() >= 31.0, "{ids:?}: {:?}", l.units[0]);
        }
    }

    /// Any chain, in any width the panel can have, and in a well made for a longer one.
    #[test]
    fn no_chain_runs_out_of_its_well() {
        let long: Vec<&str> = LONG.iter().chain(&LONG[..10]).copied().collect();
        for w in [240.0, 300.0, W, 520.0, 900.0] {
            for n in 0..=long.len() {
                let a = board(&long[..n]);
                let own = plan(&a, w, 1).strip_h();
                for h in [own, own + 60.0] {
                    whole(&a, Rect::from_min_size(pos2(10.0, 10.0), vec2(w, h)));
                }
            }
        }
    }

    #[test]
    fn a_drop_lands_on_the_row_its_held_over() {
        let r = |x: f32, y: f32| Rect::from_center_size(pos2(x, y), vec2(40.0, 40.0));
        let c = [
            (1, r(50.0, 30.0)),
            (2, r(150.0, 30.0)),
            (3, r(50.0, 100.0)),
            (4, r(150.0, 100.0)),
        ];
        assert_eq!(lines(&c), [(0, 2), (2, 4)]);
        // (the first unit to the second row, between its two; and to its end)
        assert_eq!(drop_index(&c, 1, pos2(100.0, 90.0)), 2);
        assert_eq!(drop_index(&c, 1, pos2(250.0, 110.0)), 3);
        // (the last to the first row's start and its end)
        assert_eq!(drop_index(&c, 4, pos2(10.0, 30.0)), 0);
        assert_eq!(drop_index(&c, 4, pos2(200.0, 40.0)), 2);
        // the mark is on the row it's held over
        let (x, y) = drop_gap(&c, 4, pos2(200.0, 40.0), 10.0).unwrap();
        assert!(x > 170.0 && y.1 < 60.0, "{x} {y:?}");
        let (x, y) = drop_gap(&c, 1, pos2(20.0, 100.0), 10.0).unwrap();
        assert!(x < 30.0 && y.0 > 60.0, "{x} {y:?}");
        assert!(drop_gap(&c, 3, pos2(60.0, 100.0), 10.0).is_none(), "where it was");
    }

    /// A song whose tones differ: as many rows as its longest needs, whichever plays, and the short ones fill them.
    #[test]
    fn a_songs_tones_share_their_rows() {
        let of = |ids: &[&str]| Board::new(ids.iter().map(|id| Block::of(id).unwrap()).collect());
        let (short, song) = (of(&["amp_crunch", "gate", "cab_4x12"]), of(&SONG));
        assert_eq!(shared([&short].into_iter(), W).0, 1);
        let (rows, h) = shared([&short, &song].into_iter(), W);
        assert_eq!(rows, 2);
        let a: Vec<f32> = short.blocks.iter().map(aspect).collect();
        let l = lay(&a, Rect::from_min_size(pos2(0.0, 0.0), vec2(W, h)), rows);
        assert_eq!(l.ys.len(), 2);
        let between = l.units[2].min.y - l.units[0].max.y;
        assert!(between <= px(2.0 * LANE) + 3.0, "{between} between the rows");
    }

    /// Dragged by the mouse from one row to the other, both ways, and let go where it's held.
    #[test]
    fn a_unit_can_be_dragged_to_another_row() {
        let ids = &SONG[..];
        let h = plan(&board(ids), W, 1).strip_h();
        let well = Rect::from_min_size(pos2(20.0, 20.0), vec2(W, h));
        let l = lay(&board(ids), well, 1);
        assert_eq!(l.ys.len(), 2);
        let after = |from: usize, past: usize| {
            let (b, a) =
                drag_tests::drag_chain(ids, well, from, |r| pos2(r[past].max.x + 4.0, r[past].center().y));
            a.iter()
                .map(|u| b.iter().position(|x| x == u).unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(after(0, 4), [1, 2, 3, 4, 0, 5], "the comp down, after the EQ");
        assert_eq!(after(5, 0), [0, 5, 1, 2, 3, 4], "the reverb up, after the comp");
    }
}
