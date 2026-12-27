//! The streak's tiers and heat (P37.7, new in quickRS: the Python app has none): the highway's streak readout heats
//! from its own colour through orange to red-hot, and cools in a moment when the streak breaks instead of popping off.
//! The Score card itself is `molten` (P62.8). Tiers and their reasoning: docs/DECISIONS.md D113.

use egui::Color32;

/// Streak counts where each tier starts (D113): the multiplier's first two steps (x2 at 10, x3 at 20), then the
/// rhythm games' milestones (50, 100, 200, ...), topping out at a flawless dense song (1000).
pub const TIERS: [u32; 7] = [10, 20, 50, 100, 200, 500, 1000];
/// The top tier.
pub const MAX_TIER: usize = TIERS.len();
/// How long it takes to cool when the streak breaks (s), whatever tier it was at.
pub const COOL_S: f64 = 0.7;
/// How fast the look climbs to a new tier (tiers per second): 0 to the first in 0.4 s.
pub const RISE: f32 = 2.5;

/// The tier of a streak: 0 below the first threshold, 1..=7 from there.
pub fn tier(streak: u32) -> usize {
    TIERS.iter().filter(|&&t| streak >= t).count()
}

/// The effect's state from frame to frame: the level shown (a tier, fractional while it climbs or cools), the
/// cool-down under way.
#[derive(Clone, Debug, Default)]
pub struct StreakFx {
    level: f32,
    /// (when it started, the level it started from, the level it cools to)
    cool: Option<(f64, f32, f32)>,
    last: Option<f64>,
    /// The streak seen last frame (a drop to a lower tier is a break).
    streak: u32,
}

impl StreakFx {
    /// The level shown now.
    pub fn level(&self) -> f32 {
        self.level
    }

    /// Whether anything is drawn (and so whether to keep repainting).
    pub fn active(&self) -> bool {
        self.level > 1e-3
    }

    /// Straight to the streak's tier, no climb (screenshots).
    pub fn snap(&mut self, streak: u32) {
        self.level = tier(streak) as f32;
        self.cool = None;
        self.streak = streak;
    }

    /// Advance to time `now` (seconds, any monotonic clock) with the current streak; returns the level.
    pub fn update(&mut self, now: f64, streak: u32) -> f32 {
        let dt = self.last.map_or(0.0, |l| (now - l).clamp(0.0, 0.1));
        self.last = Some(now);
        let target = tier(streak) as f32;
        let broke = streak < self.streak;
        self.streak = streak;
        if target < self.level - 1e-4 || (self.cool.is_some() && target <= self.level) {
            if broke || self.cool.is_none_or(|c| c.2 != target) {
                self.cool = Some((now, self.level, target));
            }
            let (t0, from, to) = self.cool.unwrap_or((now, self.level, target));
            self.level = cooled(from, to, now - t0);
            if now - t0 >= COOL_S {
                self.cool = None;
            }
        } else {
            self.cool = None;
            self.level = (self.level + RISE * dt as f32).min(target);
        }
        self.level
    }
}

/// The level `secs` into a cool-down from `from` to `to`: fast first, easing out, `to` at COOL_S.
pub fn cooled(from: f32, to: f32, secs: f64) -> f32 {
    let x = (secs / COOL_S).clamp(0.0, 1.0) as f32;
    to + (from - to) * (1.0 - x) * (1.0 - x)
}

// -- the STREAK count's heat -------------------------------------------------------------------------------------

/// The heat ramp from tier 1 to the top: dark themes go amber, orange, red-hot (bright); Daylight's stay dark
/// enough to read on its light card (brown-orange to deep red).
const HEAT_DARK: [[u8; 3]; MAX_TIER] = [
    [255, 214, 130],
    [255, 190, 84],
    [255, 160, 52],
    [255, 130, 38],
    [255, 100, 32],
    [255, 72, 34],
    [255, 48, 30],
];
const HEAT_LIGHT: [[u8; 3]; MAX_TIER] = [
    [140, 72, 16],
    [178, 86, 12],
    [206, 96, 10],
    [214, 80, 10],
    [206, 58, 10],
    [196, 38, 12],
    [186, 22, 16],
];

/// The STREAK word's or number's colour at a level: `base` (its normal colour) at 0, then through the ramp.
pub fn heat_color(level: f32, base: Color32, dark: bool) -> Color32 {
    let ramp = if dark { &HEAT_DARK } else { &HEAT_LIGHT };
    let l = level.clamp(0.0, MAX_TIER as f32);
    if l <= 0.0 {
        return base;
    }
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    let (a, b, k) = if l < 1.0 {
        (base, rgb(ramp[0]), l)
    } else {
        let i = (l.floor() as usize).min(MAX_TIER - 1);
        (rgb(ramp[i - 1]), rgb(ramp[i]), l - i as f32)
    };
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers_start_at_their_thresholds() {
        assert_eq!(tier(0), 0);
        assert_eq!(tier(9), 0);
        assert_eq!(tier(10), 1);
        assert_eq!(tier(19), 1);
        assert_eq!(tier(20), 2);
        assert_eq!(tier(49), 2);
        assert_eq!(tier(50), 3);
        assert_eq!(tier(99), 3);
        assert_eq!(tier(100), 4);
        assert_eq!(tier(199), 4);
        assert_eq!(tier(200), 5);
        assert_eq!(tier(499), 5);
        assert_eq!(tier(500), 6);
        assert_eq!(tier(999), 6);
        assert_eq!(tier(1000), 7);
        assert_eq!(tier(50_000), 7);
    }

    #[test]
    fn the_streak_count_heats_through_orange_to_red() {
        let white = Color32::from_rgb(240, 240, 240);
        assert_eq!(heat_color(0.0, white, true), white);
        // tier 1 is the ramp's first colour, the top its last; halfway to tier 1 is halfway from the base
        assert_eq!(heat_color(1.0, white, true), Color32::from_rgb(255, 214, 130));
        assert_eq!(heat_color(7.0, white, true), Color32::from_rgb(255, 48, 30));
        assert_eq!(heat_color(12.0, white, true), Color32::from_rgb(255, 48, 30));
        let h = heat_color(0.5, white, true);
        assert_eq!((h.r(), h.g(), h.b()), (248, 227, 185));
        // warm all along, and redder at every tier
        for dark in [true, false] {
            let base = if dark {
                white
            } else {
                Color32::from_rgb(27, 29, 32)
            };
            let mut red = -1;
            for l in 1..=MAX_TIER {
                let c = heat_color(l as f32, base, dark);
                assert!(c.r() > c.g() && c.g() >= c.b(), "{dark} {l} {c:?}");
                let r = c.r() as i32 - c.g() as i32;
                assert!(r > red, "{dark} {l}");
                red = r;
            }
        }
        // Daylight's stays dark enough to read on its light card
        let top = heat_color(7.0, Color32::BLACK, false);
        assert!(top.r() < 200 && top.g() < 40);
    }

    #[test]
    fn it_climbs_to_a_tier_and_cools_when_the_streak_breaks() {
        let mut fx = StreakFx::default();
        assert_eq!(fx.update(0.0, 5), 0.0);
        assert!(!fx.active());
        // to tier 1 in 1 / RISE s (frames of 1/60 s)
        let mut t = 0.0;
        fx.update(t, 10);
        while fx.level() < 1.0 {
            t += 1.0 / 60.0;
            fx.update(t, 10);
            assert!(t < 0.5);
        }
        assert!((t - 1.0 / RISE as f64).abs() < 0.03, "{t}");
        // straight to tier 7 (a shot), then the streak breaks at t0
        fx.snap(1200);
        assert_eq!(fx.level(), 7.0);
        let t0 = 10.0;
        fx.update(t0 - 0.01, 1200);
        assert_eq!(fx.update(t0, 0), 7.0);
        let mut last = 7.0;
        let mut t = t0;
        while t < t0 + COOL_S + 0.02 {
            t += 1.0 / 60.0;
            let l = fx.update(t, 0);
            assert!(l <= last, "it only cools");
            last = l;
        }
        assert_eq!(fx.level(), 0.0);
        assert!(!fx.active());
        // quick: more than half gone in a quarter of the time (ease-out), not a pop: still there after one frame
        assert!(cooled(7.0, 0.0, COOL_S * 0.25) < 4.0);
        assert!(cooled(7.0, 0.0, 1.0 / 60.0) > 6.5);
        assert_eq!(cooled(7.0, 0.0, COOL_S), 0.0);
        assert_eq!(cooled(7.0, 2.0, COOL_S * 3.0), 2.0);
    }

    #[test]
    fn a_new_streak_during_the_cool_down_stops_it_at_its_tier() {
        let mut fx = StreakFx::default();
        fx.snap(60);
        fx.update(0.0, 60);
        fx.update(0.1, 0);
        let cooling = fx.update(0.2, 0);
        assert!(cooling < 3.0 && cooling > 0.0);
        // a streak back above 10 halfway: no longer cooling to 0, climbs back to tier 1
        let l = fx.update(0.3, 12);
        assert!(l >= cooling.min(1.0) - 1e-3);
        for k in 0..60 {
            fx.update(0.3 + k as f64 / 60.0, 12);
        }
        assert!((fx.level() - 1.0).abs() < 1e-3);
    }
}
