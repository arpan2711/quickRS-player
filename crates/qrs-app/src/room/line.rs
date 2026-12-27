//! The signal line (P63.3): one fine line of light on the floor from GUITAR to OUT that swells with the playing. The
//! newest moment enters at GUITAR and walks to OUT; each strum is a rounded swell (never a point) that dies away behind
//! it. It goes on, dimmer, under a piece that is on, and steps round the front of one that is off. In silence it is a
//! still hairline and asks for no frames. State and geometry only; the page adds the mesh.

use eframe::egui::{Color32, Mesh, Pos2, pos2};

use super::light::Pace;
use super::look;

/// Moments kept a second, and how many.
const RATE: f32 = 100.0;
const KEEP: usize = 256;
/// Quiet playing stays low: a swell is the loudness to this power.
const TOUCH: f32 = 1.9;
/// A swell this small is a hairline.
const FLOOR: f32 = 0.012;

/// A guitar's peak (0 to 1) as the line shows it: nothing under -40 dB, full at -2 dB.
pub fn loudness(peak: f32) -> f32 {
    if peak <= 0.0 {
        return 0.0;
    }
    ((20.0 * peak.log10() + 40.0) / 38.0).clamp(0.0, 1.0)
}

/// A piece on the line: which, where it stands (its left and right), and whether the sound goes through it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foot {
    pub uid: u32,
    pub x: (f32, f32),
    pub on: bool,
}

/// What the line remembers of a piece: how far it goes through (1) or round (0), and the light its foot caught.
#[derive(Clone, Copy, Debug)]
struct Seen {
    uid: u32,
    through: f32,
    catch: f32,
}

#[derive(Clone, Debug)]
pub struct Signal {
    /// A still line that only brightens ("Less motion").
    pub calm: bool,
    /// Off in the page's menu: always the hairline.
    pub off: bool,
    level: f32,
    ring: [f32; KEEP],
    at: usize,
    due: f32,
    feet: Vec<Seen>,
    /// Pieces have been seen before (the first ones catch no light: they were always there).
    begun: bool,
    moving: bool,
}

impl Default for Signal {
    fn default() -> Signal {
        Signal {
            calm: false,
            off: false,
            level: 0.0,
            ring: [0.0; KEEP],
            at: 0,
            due: 0.0,
            feet: Vec::new(),
            begun: false,
            moving: false,
        }
    }
}

impl Signal {
    /// `dt` seconds on, the guitar's `peak` now, `feet` the pieces on the line.
    pub fn tick(&mut self, dt: f32, peak: f32, feet: &[Foot]) {
        let dt = dt.clamp(0.0, 0.1);
        let x = if self.off { 0.0 } else { loudness(peak) };
        // (moment by moment, so a late frame doesn't lose the shape of a note)
        self.due += dt * RATE;
        let step = 1.0 / RATE;
        while self.due >= 1.0 {
            self.due -= 1.0;
            let t = if x > self.level {
                look::SIGNAL_UP
            } else {
                look::SIGNAL_DOWN
            };
            self.level += (x - self.level) * (1.0 - (-step / t).exp());
            self.at = (self.at + 1) % KEEP;
            self.ring[self.at] = self.level.powf(TOUCH);
        }
        let round = 1.0
            - (-dt
                / if self.calm {
                    look::CALM / 3.0
                } else {
                    look::STEP_ROUND
                })
            .exp();
        let mut moving = false;
        let old = std::mem::take(&mut self.feet);
        for f in feet {
            let to = if f.on { 1.0 } else { 0.0 };
            let mut s = old.iter().find(|s| s.uid == f.uid).copied().unwrap_or(Seen {
                uid: f.uid,
                through: to,
                catch: if self.begun && f.on && !self.calm {
                    1.0
                } else {
                    0.0
                },
            });
            s.through += (to - s.through) * round;
            if (to - s.through).abs() < 0.01 {
                s.through = to;
            }
            s.catch *= (-dt / look::CATCH).exp();
            if s.catch < 0.01 {
                s.catch = 0.0;
            }
            moving |= s.through != to || s.catch > 0.0;
            self.feet.push(s);
        }
        self.begun = true;
        let lit = if self.calm {
            self.level > FLOOR
        } else {
            self.loudest() > FLOOR
        };
        self.moving = moving || (lit && !self.off);
    }

    /// The loudest moment on the line now.
    pub fn loudest(&self) -> f32 {
        if self.calm {
            return self.level;
        }
        let n = (look::TRANSIT * RATE) as usize;
        (0..=n)
            .map(|i| self.ring[(self.at + KEEP - i) % KEEP])
            .fold(0.0, f32::max)
    }

    /// The swell at `u` of the way (0 GUITAR, 1 OUT), 0 to 1: a moment smoothed over its neighbours, under a soft
    /// ceiling, so it's round in front and never flat on top.
    pub fn swell(&self, u: f32) -> f32 {
        if self.off {
            return 0.0;
        }
        let v = if self.calm {
            0.35 * self.level.powf(TOUCH)
        } else {
            const W: [f32; 6] = [0.147, 0.137, 0.112, 0.080, 0.050, 0.047];
            let at = u.clamp(0.0, 1.0) * look::TRANSIT * RATE - self.due;
            let (i, k) = (at.floor(), at - at.floor());
            let get = |i: i32| {
                if i < 0 {
                    self.level.powf(TOUCH)
                } else {
                    self.ring[(self.at + KEEP - (i as usize).min(KEEP - 1)) % KEEP]
                }
            };
            (-10..=11i32)
                .map(|d| {
                    // (each tap two moments apart, slid by the part of a moment: no crawl)
                    let w = |d: i32| W[(d.unsigned_abs() as usize / 2).min(5)] * 0.5;
                    let w = if d <= -10 {
                        w(d + 1) * (1.0 - k)
                    } else if d >= 11 {
                        w(d - 1) * k
                    } else {
                        w(d) * (1.0 - k) + w(d - 1) * k
                    };
                    w * get(i as i32 + d)
                })
                .sum::<f32>()
        };
        (1.0 - (-1.6 * v).exp()) / (1.0 - (-1.6f32).exp())
    }

    /// The light at a piece's foot (0 to 0.4): the line's by it, and what a new piece catches once.
    pub fn at_foot(&self, uid: u32, u: (f32, f32)) -> f32 {
        let Some(s) = self.feet.iter().find(|s| s.uid == uid) else {
            return 0.0;
        };
        let e = [0.1, 0.5, 0.9]
            .iter()
            .map(|k| self.swell(u.0 + (u.1 - u.0) * k))
            .sum::<f32>()
            / 3.0;
        ((e * 0.34).min(0.25) * s.through + 0.28 * s.catch).min(0.4)
    }

    /// How far the line goes through a piece (1) or round it (0).
    fn through(&self, f: &Foot) -> f32 {
        let to = if f.on { 1.0 } else { 0.0 };
        self.feet
            .iter()
            .find(|s| s.uid == f.uid)
            .map_or(to, |s| s.through)
    }

    /// When the line needs its next frame: at once while anything of it moves, else not at all.
    pub fn pace(&self) -> Pace {
        if self.moving { Pace::Now } else { Pace::Still }
    }
}

/// Where the line runs (points).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
    /// How far it drops to go round a piece, and how far before and after the piece it does.
    pub drop: f32,
    pub clear: f32,
    /// Its height at the fullest swell.
    pub tall: f32,
}

impl Run {
    /// The middle of the line at `x`, and how bright it is there: dimmer inside a piece and in front of one that's off.
    pub fn at(&self, x: f32, feet: &[(Foot, f32)]) -> (f32, f32) {
        let (mut down, mut k) = (0.0f32, 1.0f32);
        for (f, through) in feet {
            let ramp = (self.clear * 0.5).max(0.01);
            let near = |l: f32, r: f32, soft: f32| {
                let t = ((x - l).min(r - x) / soft).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            };
            down = down.max((1.0 - through) * near(f.x.0 - self.clear, f.x.1 + self.clear, ramp));
            k = k.min(1.0 - 0.22 * near(f.x.0 - 0.3 * ramp, f.x.1 + 0.3 * ramp, ramp));
        }
        (self.y + self.drop * down, k)
    }
}

/// The line as one mesh of plain colours (premultiplied: the glow is added light). `px` is one physical pixel.
pub fn mesh(run: &Run, s: &Signal, feet: &[Foot], px: f32) -> Mesh {
    let feet: Vec<(Foot, f32)> = feet.iter().map(|f| (*f, s.through(f))).collect();
    let mut m = Mesh::default();
    let wide = run.x1 - run.x0;
    if wide <= 0.0 {
        return m;
    }
    let loud = s.loudest();
    let live = loud > FLOOR && !s.off;
    // columns: close enough for the swell's round front; a hairline needs only its corners
    let every = if live { 3.0 * px } else { wide };
    let mut xs: Vec<f32> = (0..=(wide / every).ceil() as usize)
        .map(|i| (run.x0 + i as f32 * every).min(run.x1))
        .collect();
    for (f, through) in &feet {
        let r = run.clear * 0.5;
        for (a, d) in [(f.x.0 - 0.3 * r, r), (f.x.1 + 0.3 * r, -r)] {
            xs.extend((0..=4).map(|i| a + d * i as f32 / 4.0));
        }
        if *through < 1.0 {
            for (a, d) in [(f.x.0 - run.clear, 1.0), (f.x.1 + run.clear, -1.0)] {
                xs.extend((0..=8).map(|i| a + d * run.clear * 0.5 * i as f32 / 8.0));
            }
        }
    }
    xs.retain(|x| (run.x0..=run.x1).contains(x));
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let lit = |c: Color32, a: f32| c.gamma_multiply(a.clamp(0.0, 1.0));
    let glow = |c: Color32, a: f32| {
        let c = c.gamma_multiply(a.clamp(0.0, 1.0));
        Color32::from_rgba_premultiplied(c.r(), c.g(), c.b(), 0)
    };
    const ROWS: u32 = 11;
    m.reserve_vertices(xs.len() * ROWS as usize);
    m.reserve_triangles(xs.len() * 18);
    let level = |y: f32| (y / px).round() * px;
    for (n, &x) in xs.iter().enumerate() {
        let (y, k) = run.at(x, &feet);
        let flat = (y - run.y).abs() < 0.01 || (y - run.y - run.drop).abs() < 0.01;
        let u = (x - run.x0) / wide;
        // (it comes out of one socket and goes into the other)
        let end = ((x - run.x0).min(run.x1 - x) / (3.0 * run.tall)).clamp(0.0, 1.0);
        let e = if live { s.swell(u) * end * (2.0 - end) } else { 0.0 };
        let h = 0.5 * run.tall * e;
        let body = (0.68 + 0.22 * e) * k * (e * 12.0).min(1.0);
        let halo = 0.16 * e * k;
        let y0 = level(y - 0.5 * px); // (the core: one whole pixel where it's level)
        let (soft, top) = if flat { (0.0, y0) } else { (0.5 * px, y - 0.5 * px) };
        let mid = y0 + 0.5 * px;
        let core = (0.50 + 0.45 * (loud * 4.0).min(1.0)) * k.max(0.8);
        let v = |dy: f32, c: Color32| (pos2(x, dy), c);
        let col: [(Pos2, Color32); ROWS as usize] = [
            v(mid - h - 5.0 * px.max(run.tall / 14.0), glow(look::SIGNAL, 0.0)),
            v(mid - h, glow(look::SIGNAL, halo)),
            v(mid + h, glow(look::SIGNAL, halo)),
            v(mid + h + 5.0 * px.max(run.tall / 14.0), glow(look::SIGNAL, 0.0)),
            v(mid - h - 0.5 * px, lit(look::SIGNAL, 0.0)),
            v(mid - 0.6 * h, lit(look::SIGNAL, 0.62 * body)),
            v(mid, lit(look::SIGNAL, body)),
            v(mid + 0.6 * h, lit(look::SIGNAL, 0.62 * body)),
            v(mid + h + 0.5 * px, lit(look::SIGNAL, 0.0)),
            v(top - soft, lit(look::SIGNAL_CORE, core)),
            v(top + px + soft, lit(look::SIGNAL_CORE, core)),
        ];
        for (p, c) in col {
            m.colored_vertex(p, c);
        }
        if n > 0 {
            let b = n as u32 * ROWS;
            let a = b - ROWS;
            for r in [0, 1, 2, 4, 5, 6, 7, 9] {
                if r < 9 && !live {
                    continue;
                }
                m.add_triangle(a + r, b + r, b + r + 1);
                m.add_triangle(a + r, b + r + 1, a + r + 1);
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: Run = Run {
        x0: 20.0,
        x1: 1020.0,
        y: 100.5,
        drop: 11.0,
        clear: 18.0,
        tall: 14.0,
    };

    fn foot(uid: u32, a: f32, b: f32, on: bool) -> Foot {
        Foot { uid, x: (a, b), on }
    }

    /// A made-up player: a pluck every `every` seconds.
    fn play(s: &mut Signal, secs: f32, every: f32, peak: f32, feet: &[Foot]) {
        let (mut t, dt) = (0.0, 1.0 / 60.0);
        while t < secs {
            let since = t % every;
            s.tick(dt, peak * (-since / 0.25f32).exp(), feet);
            t += dt;
        }
    }

    fn tall(m: &Mesh) -> f32 {
        let v = m.indices.iter().map(|i| m.vertices[*i as usize]);
        let y = v.filter(|v| v.color.r() > 2).map(|v| v.pos.y);
        y.clone().fold(f32::MIN, f32::max) - y.fold(f32::MAX, f32::min)
    }

    #[test]
    fn a_silent_line_is_a_still_hairline_and_asks_for_no_frames() {
        let feet = [foot(1, 200.0, 300.0, true)];
        let mut s = Signal::default();
        play(&mut s, 2.0, 0.5, 0.5, &feet);
        assert_eq!(s.pace(), Pace::Now);
        play(&mut s, 5.0, 1.0, 0.0, &feet);
        assert_eq!(s.pace(), Pace::Still);
        let m = mesh(&RUN, &s, &feet, 1.0);
        assert!(tall(&m) <= 1.01, "{}", tall(&m));
        assert!(m.vertices.len() < 200, "{}", m.vertices.len());
        // off in the menu: a hairline whatever is played, and never a frame
        s.off = true;
        play(&mut s, 2.0, 0.4, 0.9, &feet);
        assert_eq!(s.pace(), Pace::Still);
        assert!(tall(&mesh(&RUN, &s, &feet, 1.0)) <= 1.01);
    }

    #[test]
    fn it_swells_with_the_playing_and_never_past_its_height() {
        let mut tall_at = Vec::new();
        for peak in [0.05, 0.15, 0.6] {
            let mut s = Signal::default();
            play(&mut s, 3.0, 0.4, peak, &[]);
            tall_at.push(tall(&mesh(&RUN, &s, &[], 1.0)));
        }
        assert!(tall_at[0] < tall_at[1] && tall_at[1] < tall_at[2], "{tall_at:?}");
        assert!(tall_at[0] > 1.5 && tall_at[2] <= 15.0, "{tall_at:?}");
    }

    /// Round in front, never a point: over any few pixels the swell changes by a small part of itself.
    #[test]
    fn a_strum_has_a_round_front() {
        let mut s = Signal::default();
        play(&mut s, 3.0, 0.45, 0.6, &[]);
        let v: Vec<f32> = (0..=1000).map(|i| s.swell(i as f32 / 1000.0)).collect();
        let most = v.iter().copied().fold(0.0, f32::max);
        assert!((0.5..=1.0).contains(&most));
        for w in v.windows(2) {
            assert!((w[1] - w[0]).abs() < 0.05 * most, "a step of {}", w[1] - w[0]);
        }
        let bend = v
            .windows(3)
            .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
            .fold(0.0, f32::max);
        assert!(bend < 0.012 * most, "a point: {bend}");
    }

    /// Between two moments the shape slides, it doesn't jump.
    #[test]
    fn it_walks_evenly() {
        let mut s = Signal::default();
        play(&mut s, 2.0, 0.45, 0.6, &[]);
        let peak_at = |s: &Signal| {
            let v: Vec<f32> = (150..=850).map(|i| s.swell(i as f32 / 1000.0)).collect();
            (0..v.len()).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap() as f32
        };
        let mut last = peak_at(&s);
        let mut steps = Vec::new();
        for _ in 0..6 {
            s.tick(1.0 / 120.0, 0.0, &[]);
            let now = peak_at(&s);
            steps.push(now - last);
            last = now;
        }
        // (1/120 s of 1.8 is 4.6 thousandths)
        assert!(steps.iter().all(|d| (2.0..=8.0).contains(d)), "{steps:?}");
    }

    #[test]
    fn it_steps_round_a_piece_that_is_off_and_goes_dimmer_through_one_that_is_on() {
        let (on, off) = (foot(1, 200.0, 300.0, true), foot(2, 500.0, 620.0, false));
        let mut s = Signal::default();
        s.tick(0.016, 0.0, &[on, off]);
        let feet = [(on, s.through(&on)), (off, s.through(&off))];
        assert_eq!(RUN.at(250.0, &feet), (100.5, 0.78));
        assert_eq!(RUN.at(400.0, &feet), (100.5, 1.0));
        assert_eq!(RUN.at(500.0, &feet).0, 111.5, "clear of its near corner");
        assert_eq!(RUN.at(620.0, &feet).0, 111.5);
        assert_eq!(RUN.at(480.0, &feet).0, 100.5);
        // switched on: it goes back over a few frames, then rests
        let now_on = foot(2, 500.0, 620.0, true);
        s.tick(0.016, 0.0, &[on, now_on]);
        let t = s.through(&now_on);
        assert!(t > 0.05 && t < 0.5 && s.pace() == Pace::Now);
        for _ in 0..60 {
            s.tick(0.016, 0.0, &[on, now_on]);
        }
        assert_eq!((s.through(&now_on), s.pace()), (1.0, Pace::Still));
    }

    #[test]
    fn a_new_piece_catches_the_light_once() {
        let a = foot(1, 200.0, 300.0, true);
        let b = foot(2, 400.0, 500.0, true);
        let mut s = Signal::default();
        s.tick(0.016, 0.0, &[a]);
        assert_eq!(
            s.at_foot(1, (0.2, 0.3)),
            0.0,
            "what was there already catches none"
        );
        s.tick(0.016, 0.0, &[a, b]);
        assert!(s.at_foot(2, (0.4, 0.5)) > 0.2 && s.at_foot(1, (0.2, 0.3)) == 0.0);
        for _ in 0..120 {
            s.tick(0.016, 0.0, &[a, b]);
        }
        assert_eq!((s.at_foot(2, (0.4, 0.5)), s.pace()), (0.0, Pace::Still));
    }

    #[test]
    fn less_motion_brightens_and_nothing_travels() {
        let mut s = Signal {
            calm: true,
            ..Signal::default()
        };
        play(&mut s, 0.3, 5.0, 0.5, &[]);
        assert!(s.swell(0.1) > 0.05 && s.swell(0.1) == s.swell(0.9));
        play(&mut s, 6.0, 9.0, 0.0, &[]);
        assert_eq!(s.pace(), Pace::Still);
    }
}
