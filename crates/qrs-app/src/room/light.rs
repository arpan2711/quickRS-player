//! What the room's lamps do (P63.3, `art/F` and `art/G`): pure state, no drawing. The light is the sound: how driven
//! and how wide the rig is (`Sound::of`, from the pieces that are on) says which lamps are up and in what colour. The
//! room wakes when you play and settles when you don't; recording lights a red line in the gap at the wall's foot. The
//! lamps never follow single notes (that is the signal line's, `line`), so nothing blinks.

use std::time::Duration;

use qrs_audio::board::{Block, Board, Kind};

use super::look;

/// A rig as the light sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    /// 0 clean to 1 heavy.
    pub driven: f32,
    /// 0 dry to 1 washed in echo and reverb.
    pub space: f32,
}

/// How driven an amp is with its gain at 0 and how much the whole turn adds: what kind of amp it is. One that isn't
/// here (a new one) is in the middle.
const AMPS: [(&str, f32, f32); 14] = [
    ("amp_clean", 0.02, 0.32),
    ("amp_bass_ss", 0.02, 0.25),
    ("amp_b15", 0.04, 0.32),
    ("amp_bass", 0.04, 0.36),
    ("amp_chime", 0.05, 0.42),
    ("amp_tweed", 0.06, 0.46),
    ("amp_bass_tube", 0.08, 0.42),
    ("amp_surrey", 0.14, 0.52),
    ("amp_crunch", 0.14, 0.54),
    ("amp_tangerine", 0.22, 0.54),
    ("amp_cali", 0.26, 0.54),
    ("amp_lead", 0.26, 0.54),
    ("amp_snake", 0.38, 0.54),
    ("amp_modern", 0.42, 0.56),
];
const AMP_ELSE: (f32, f32) = (0.16, 0.50);
/// An amp capture whose gain nobody knows.
const CAPTURE_ELSE: f32 = 0.45;

/// One thing on top of another, each 0 to 1.
fn and(a: f32, b: f32) -> f32 {
    1.0 - (1.0 - a) * (1.0 - b)
}

/// What a gain knob is called, by what it's on.
const GAINS: [&str; 9] = [
    "gain",
    "drive",
    "dist",
    "distortion",
    "fuzz",
    "sustain",
    "boost",
    "attack",
    "volume",
];

/// How far a block's drive knob is turned, 0 to 1 (0.5 with none).
fn turned(b: &Block) -> f32 {
    // (a small old amp's only gain is its volume; a pedal's volume is what comes out of it)
    let amp = b.def().kind == Kind::Amp;
    GAINS[..GAINS.len() - usize::from(!amp)]
        .iter()
        .find_map(|k| b.def().knob_index(k))
        .map_or(0.5, |i| b.def().knobs[i].to_u(b.v[i]))
}

impl Sound {
    pub const CLEAN: Sound = Sound {
        driven: 0.0,
        space: 0.0,
    };

    /// The sound of the pieces that are on, by what they are and how they're set, never by a rig's name. A capture is
    /// as driven as its library says (its own gain knob, its gain, or as measured), else in the middle.
    pub fn of(b: &Board) -> Sound {
        Sound::with(b, |id| {
            crate::captures::with(|l| l.get(id).and_then(|i| i.drives()))
        })
    }

    /// `of`, with a capture's gain (0 to 10) from `gain`.
    fn with(b: &Board, gain: impl Fn(u32) -> Option<f32>) -> Sound {
        let mut s = Sound::CLEAN;
        for x in b.blocks.iter().filter(|x| x.on) {
            let d = x.def();
            let share = |key: &str| d.knob_index(key).map(|i| d.knobs[i].to_u(x.v[i]));
            match d.kind {
                Kind::Amp if d.file => {
                    let g = x.get("gain").filter(|g| *g >= 0.0).or_else(|| gain(x.asset));
                    s.driven = and(
                        s.driven,
                        g.map_or(CAPTURE_ELSE, |g| 0.04 + 0.088 * g.clamp(0.0, 10.0)),
                    );
                }
                Kind::Amp => {
                    let (at, by) = AMPS.iter().find(|a| a.0 == d.id).map_or(AMP_ELSE, |a| (a.1, a.2));
                    s.driven = and(s.driven, at + by * turned(x));
                    // (an amp's own spring)
                    s.space = and(s.space, share("reverb").unwrap_or(0.0) * 0.5);
                }
                Kind::Drive => {
                    let u = if d.file {
                        gain(x.asset).map_or(0.4, |g| g / 10.0)
                    } else {
                        turned(x)
                    };
                    s.driven = and(s.driven, 0.10 + 0.40 * u);
                }
                Kind::Fuzz => s.driven = and(s.driven, 0.45 + 0.35 * turned(x)),
                // (how much of it, by how long it rings)
                Kind::Reverb => {
                    let long = share("time").unwrap_or(if d.id == "room" { 0.05 } else { 0.35 });
                    s.space = and(
                        s.space,
                        (share("mix").unwrap_or(0.0) * (0.8 + 1.6 * long)).min(0.9),
                    );
                }
                Kind::Delay => {
                    let rings = share("repeats").unwrap_or(0.4);
                    s.space = and(
                        s.space,
                        (share("mix").unwrap_or(0.0) * (0.9 + 1.0 * rings)).min(0.9),
                    );
                }
                _ => {}
            }
        }
        s
    }

    fn mix(self, to: Sound, k: f32) -> Sound {
        Sound {
            driven: self.driven + (to.driven - self.driven) * k,
            space: self.space + (to.space - self.space) * k,
        }
    }
}

/// How bright each lamp is (1 = its picture's full light) and its colour, and what the gear takes of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamps {
    /// Down the wall from above.
    pub cove: f32,
    /// Up the wall from its foot.
    pub low: f32,
    /// The wall on both sides, and the floor.
    pub room: f32,
    /// The red line in the gap.
    pub rec: f32,
    pub tint: [f32; 3],
    pub tint_room: [f32; 3],
    /// What a piece's own colours are multiplied by at its top and at its foot (never over 1).
    pub gear: [[f32; 3]; 2],
}

fn smooth(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix3(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

impl Lamps {
    /// The lamps for a sound, `level` up (1: all the way), `rec` of the recording line on.
    pub fn of(s: Sound, level: f32, rec: f32) -> Lamps {
        let (d, w) = (s.driven.clamp(0.0, 1.0), s.space.clamp(0.0, 1.0));
        let tint = if d < 0.5 {
            mix3(look::TINT[0], look::TINT[1], d * 2.0)
        } else {
            mix3(look::TINT[1], look::TINT[2], d * 2.0 - 1.0)
        };
        let head = smooth(d, 0.35, 0.95); // (the head goes down as the sound gets heavy)
        let level = level.clamp(0.0, 1.0) * (1.0 - 0.12 * rec);
        let (full, heavy, wide) = look::COVE;
        let cove = (full - heavy * head) * (1.0 - wide * smooth(w, 0.30, 1.0)) * level;
        let low = look::LOW * smooth(d, 0.15, 0.85) * (1.0 - 0.35 * w) * level;
        let room = (look::ROOM.0 + (look::ROOM.1 - look::ROOM.0) * w.powf(1.3)) * level;
        // the gear: never dark (it has to be read), a shade of the room's colour, lit from where the light is
        let c = mix3([1.0; 3], mix3(tint, look::TINT_SPACE, 0.8 * room), 0.32);
        let dim = 0.52 + 0.48 * level;
        let top = (0.80 + 0.17 * cove + 0.10 * room) * dim;
        let foot = (0.74 + 0.08 * cove + 0.22 * low + 0.10 * room) * dim;
        Lamps {
            cove,
            low,
            room,
            rec,
            tint,
            tint_room: mix3(tint, look::TINT_SPACE, 0.9 * (1.0 - 0.6 * head)),
            gear: [c.map(|v| (v * top).min(1.0)), c.map(|v| (v * foot).min(1.0))],
        }
    }

    /// The wall as it stands in the catalogue's cards and anywhere the light isn't live.
    pub fn still() -> Lamps {
        Lamps::of(
            Sound {
                driven: 0.22,
                space: 0.0,
            },
            1.0,
            0.0,
        )
    }
}

/// When the room needs its next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    /// Something moves: every refresh.
    Now,
    /// Not before then.
    In(Duration),
    /// Nothing will move until something happens.
    Still,
}

impl Pace {
    /// The sooner of two.
    pub fn and(self, o: Pace) -> Pace {
        match (self, o) {
            (Pace::Now, _) | (_, Pace::Now) => Pace::Now,
            (Pace::In(a), Pace::In(b)) => Pace::In(a.min(b)),
            (Pace::In(a), Pace::Still) | (Pace::Still, Pace::In(a)) => Pace::In(a),
            _ => Pace::Still,
        }
    }

    /// Ask egui for that frame.
    pub fn ask(self, ctx: &eframe::egui::Context) {
        match self {
            Pace::Now => ctx.request_repaint(),
            Pace::In(d) => ctx.request_repaint_after(d),
            Pace::Still => {}
        }
    }
}

/// The room's light over time. `tick` it once a frame, then `lamps`, then `pace`.
#[derive(Clone, Debug)]
pub struct Light {
    /// Fades only, nothing glides or dozes ("Less motion").
    pub calm: bool,
    sound: Sound,
    want: Sound,
    /// Going over to a new rig: from where, and how far (seconds).
    glide: Option<(Sound, f32)>,
    wake: f32,
    /// Seconds since the guitar was last heard.
    quiet: f32,
    heard: bool,
    recording: bool,
    rec: f32,
    arrive: f32,
    leave: Option<f32>,
}

impl Light {
    /// The room as it's walked into: dark, its lamps about to come up.
    pub fn new(sound: Sound) -> Light {
        Light {
            calm: false,
            sound,
            want: sound,
            glide: None,
            wake: 1.0,
            quiet: 0.0,
            heard: false,
            recording: false,
            rec: 0.0,
            arrive: 0.0,
            leave: None,
        }
    }

    /// Everything in its place at once.
    #[cfg(test)]
    pub fn settled(sound: Sound, recording: bool) -> Light {
        Light {
            recording,
            rec: if recording { 1.0 } else { 0.0 },
            arrive: f32::MAX,
            ..Light::new(sound)
        }
    }

    /// Another rig (or another amp in this one): the light takes its time to follow.
    pub fn rig(&mut self, sound: Sound) {
        if sound != self.want {
            self.glide = Some((self.sound, 0.0));
            self.want = sound;
        }
    }

    /// The same rig, a knob turned or a piece switched: the light follows closely.
    pub fn turn(&mut self, sound: Sound) {
        self.want = sound;
    }

    pub fn record(&mut self, on: bool) {
        self.recording = on;
        if on {
            self.quiet = 0.0;
        }
    }

    pub fn arrive(&mut self) {
        (self.arrive, self.leave, self.quiet, self.wake) = (0.0, None, 0.0, 1.0);
    }

    /// The lamps go down while the page changes; nobody waits for them.
    pub fn leave(&mut self) {
        self.leave.get_or_insert(0.0);
    }

    /// `dt` seconds on, the guitar's peak now `heard` (0 to 1).
    pub fn tick(&mut self, dt: f32, heard: f32) {
        let dt = dt.clamp(0.0, 0.1); // (a frame after a rest isn't a jump)
        let near = |v: &mut f32, to: f32, t: f32| {
            *v += (to - *v) * (1.0 - (-dt / t).exp());
            if (to - *v).abs() < 0.004 {
                *v = to;
            }
        };
        if let Some((from, t)) = &mut self.glide {
            *t += dt;
            let k = (*t / if self.calm { look::CALM } else { look::GLIDE }).min(1.0);
            let e = if self.calm {
                k
            } else if k < 0.5 {
                4.0 * k * k * k
            } else {
                1.0 - (2.0 - 2.0 * k).powi(3) / 2.0
            };
            self.sound = from.mix(self.want, e);
            if k >= 1.0 {
                self.glide = None;
            }
        } else {
            let t = if self.calm { look::CALM } else { look::FOLLOW };
            near(&mut self.sound.driven, self.want.driven, t);
            near(&mut self.sound.space, self.want.space, t);
        }
        self.heard = heard > look::HEARD;
        if self.heard || self.recording || self.calm {
            self.quiet = 0.0;
            near(
                &mut self.wake,
                1.0,
                if self.calm { look::CALM } else { look::WAKE },
            );
        } else {
            self.quiet += dt;
            if self.quiet > look::QUIET {
                near(&mut self.wake, 0.0, look::DOZE);
            }
        }
        let (on, off) = if self.calm {
            (look::CALM, look::CALM)
        } else {
            (look::REC_ON, look::REC_OFF)
        };
        let step = if self.recording { dt / on } else { -dt / off };
        self.rec = (self.rec + step).clamp(0.0, 1.0);
        self.arrive += dt;
        if let Some(t) = &mut self.leave {
            *t += dt;
        }
    }

    /// How far the lamps have come up (or gone down).
    fn up(&self) -> f32 {
        if let Some(t) = self.leave {
            return (1.0 - t / look::LEAVE).max(0.0);
        }
        if self.calm {
            return (self.arrive / look::CALM).min(1.0);
        }
        let k = ((self.arrive - look::ARRIVE_WAIT) / look::ARRIVE).clamp(0.0, 1.0);
        1.0 - (1.0 - k).powi(3)
    }

    pub fn lamps(&self) -> Lamps {
        let awake = look::DOZE_LEVEL + (1.0 - look::DOZE_LEVEL) * self.wake;
        let rec = self.rec * self.rec * (3.0 - 2.0 * self.rec) * self.up();
        Lamps::of(self.sound, awake * self.up(), rec)
    }

    pub fn pace(&self) -> Pace {
        let arriving = self.arrive
            < if self.calm {
                look::CALM
            } else {
                look::ARRIVE_WAIT + look::ARRIVE
            };
        let ramping = self.rec > 0.0 && self.rec < 1.0 || self.recording != (self.rec > 0.0);
        let leaving = self.leave.is_some_and(|t| t < look::LEAVE);
        let waking = self.wake < 1.0 && (self.heard || self.recording || self.calm);
        if self.glide.is_some() || self.sound != self.want || arriving || ramping || leaving || waking {
            return Pace::Now;
        }
        if self.heard || self.recording || self.calm || self.wake == 0.0 {
            return Pace::Still;
        }
        let left = look::QUIET - self.quiet;
        Pace::In(Duration::from_secs_f32(left.max(look::DOZE_FRAME)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_audio::board::{MODELS, preset_is_bass, presets};

    fn sound_of(name: &str) -> Sound {
        let p = presets();
        Sound::with(&p.iter().find(|p| p.0 == name).expect(name).1, |_| None)
    }

    #[test]
    fn a_heavier_rig_is_more_driven_and_a_wetter_one_has_more_space() {
        let d = |n| sound_of(n).driven;
        let s = |n| sound_of(n).space;
        assert!(d("Clean") < 0.2, "{}", d("Clean"));
        assert!(d("Clean") < d("Blues") && d("Blues") < d("Lead") && d("Lead") < d("Metal"));
        assert!(d("Clean") + 0.2 < d("Crunch") && d("Crunch") + 0.2 < d("Metal"));
        assert!((0.35..0.65).contains(&d("Crunch")), "{}", d("Crunch"));
        assert!(
            d("Metal") > 0.85 && d("Fuzz") > 0.7,
            "{} {}",
            d("Metal"),
            d("Fuzz")
        );
        assert!(
            d("Ambient") < 0.2 && s("Ambient") > 0.7,
            "{:?}",
            sound_of("Ambient")
        );
        assert!(
            s("Metal") == 0.0 && s("Crunch") < 0.25 && s("Clean") < 0.45,
            "{}",
            s("Clean")
        );
        assert!(s("Lead") > s("Crunch") && s("Dotted 8th") > s("Clean") && s("Ambient") > s("Dotted 8th"));
        for (n, b) in presets() {
            let x = Sound::with(&b, |_| None);
            assert!(
                (0.0..=1.0).contains(&x.driven) && (0.0..=1.0).contains(&x.space),
                "{n}: {x:?}"
            );
            if preset_is_bass(n)
                && !b
                    .blocks
                    .iter()
                    .any(|x| matches!(x.def().kind, Kind::Drive | Kind::Fuzz))
            {
                assert!(x.driven < 0.35, "{n}: {x:?}");
            }
        }
    }

    /// A knob or a switch moves the light the way it moves the sound, on every amp, drive and reverb there is.
    #[test]
    fn turning_up_the_gain_or_the_mix_never_goes_the_other_way() {
        for (i, m) in MODELS.iter().enumerate() {
            let at = |u: f32| {
                let mut x = Block::new(i);
                for (k, d) in m.knobs.iter().enumerate() {
                    if GAINS.contains(&d.key) || d.key == "mix" {
                        x.v[k] = d.from_u(u);
                    }
                }
                Sound::with(&Board::new(vec![x]), |_| None)
            };
            let (lo, hi) = (at(0.0), at(1.0));
            match m.kind {
                Kind::Amp | Kind::Drive | Kind::Fuzz => assert!(hi.driven > lo.driven || m.file, "{}", m.id),
                Kind::Delay | Kind::Reverb => assert!(lo.space == 0.0 && hi.space > 0.5, "{}: {hi:?}", m.id),
                _ => assert_eq!(hi, Sound::CLEAN, "{}", m.id),
            }
        }
        let mut b = presets().into_iter().find(|p| p.0 == "Metal").unwrap().1;
        for x in &mut b.blocks {
            x.on = false;
        }
        assert_eq!(
            Sound::with(&b, |_| None),
            Sound::CLEAN,
            "nothing on, nothing driven"
        );
    }

    #[test]
    fn a_capture_is_as_driven_as_its_library_says_or_in_the_middle() {
        let mut x = Block::of("amp_nam").unwrap();
        x.set_asset(7);
        let b = Board::new(vec![x]);
        let d = |g: Option<f32>| Sound::with(&b, |id| g.filter(|_| id == 7)).driven;
        assert_eq!(d(None), CAPTURE_ELSE);
        assert!(d(Some(1.0)) < 0.2 && d(Some(9.0)) > 0.75);
        assert!(d(Some(1.0)) < d(None) && d(None) < d(Some(9.0)));
    }

    #[test]
    fn each_sound_lights_its_own_part_of_the_wall() {
        let l = |d, s| Lamps::of(Sound { driven: d, space: s }, 1.0, 0.0);
        let (clean, crunch, heavy, ambient) = (l(0.1, 0.2), l(0.45, 0.1), l(0.95, 0.0), l(0.05, 0.9));
        assert!(clean.cove > 0.95 && clean.low < 0.05);
        assert!(crunch.cove > 0.8 && crunch.low > 0.2);
        assert!(
            heavy.low > 0.7 && heavy.cove < 0.3 && heavy.cove > 0.15,
            "the head is low, not out"
        );
        assert!(ambient.room > 0.5 && ambient.cove < 0.6 && clean.room < 0.15);
        // (warmer as it's heavier; the wide lamp is the cool one)
        let warm = |t: [f32; 3]| t[0] - t[2];
        assert!(warm(clean.tint) < warm(crunch.tint) && warm(crunch.tint) < warm(heavy.tint));
        assert!(warm(ambient.tint_room) < 0.0);
        // the gear is always there to be read
        for x in [
            clean,
            crunch,
            heavy,
            ambient,
            Lamps::of(Sound::CLEAN, look::DOZE_LEVEL, 0.0),
        ] {
            assert!(x.gear.iter().flatten().all(|v| (0.55..=1.0).contains(v)), "{x:?}");
        }
        assert!(heavy.gear[1][0] > heavy.gear[0][0] && clean.gear[0][0] > clean.gear[1][0]);
    }

    fn run(l: &mut Light, secs: f32, heard: f32) {
        for _ in 0..(secs * 60.0) as usize {
            l.tick(1.0 / 60.0, heard);
        }
    }

    #[test]
    fn it_wakes_with_a_note_and_settles_after_a_silence_with_no_fast_frames() {
        let s = sound_of("Clean");
        let mut l = Light::new(s);
        assert_eq!(l.lamps().cove, 0.0, "dark on the way in");
        assert_eq!(l.pace(), Pace::Now);
        run(&mut l, 0.5, 0.0);
        let full = l.lamps().cove;
        assert_eq!(full, Lamps::of(s, 1.0, 0.0).cove);
        assert!(
            matches!(l.pace(), Pace::In(d) if d.as_secs_f32() > 7.0),
            "{:?}",
            l.pace()
        );
        run(&mut l, 12.0, 0.0);
        assert!(l.lamps().cove < full && matches!(l.pace(), Pace::In(d) if d.as_millis() >= 60));
        run(&mut l, 40.0, 0.0);
        assert!((l.lamps().cove / full - look::DOZE_LEVEL).abs() < 0.01);
        assert_eq!(l.pace(), Pace::Still, "a silent, settled room asks for nothing");
        l.tick(0.016, 0.3);
        assert_eq!(l.pace(), Pace::Now);
        run(&mut l, 1.5, 0.3);
        assert!(l.lamps().cove > 0.95 * full, "awake within a chord");
        run(&mut l, 3.0, 0.3);
        assert_eq!(l.pace(), Pace::Still, "playing on moves no lamp");
    }

    #[test]
    fn a_new_rig_is_glided_to_and_a_knob_is_followed() {
        let (a, b) = (sound_of("Clean"), sound_of("Metal"));
        let mut l = Light::settled(a, false);
        l.rig(b);
        run(&mut l, 1.2, 0.3);
        let mid = l.lamps().low;
        assert!(mid > 0.05 && mid < Lamps::of(b, 1.0, 0.0).low);
        run(&mut l, 1.4, 0.3);
        assert_eq!(l.lamps().low, Lamps::of(b, 1.0, 0.0).low);
        l.turn(a);
        run(&mut l, 0.6, 0.3);
        assert!(l.lamps().low < 0.12);
        // (the same rig asked for again starts nothing)
        run(&mut l, 2.0, 0.3);
        l.rig(a);
        assert_eq!(l.pace(), Pace::Still);
    }

    #[test]
    fn recording_lights_the_gap_and_keeps_the_room_awake() {
        let mut l = Light::settled(sound_of("Clean"), false);
        run(&mut l, 30.0, 0.0);
        l.record(true);
        run(&mut l, 20.0, 0.0);
        let x = l.lamps();
        assert_eq!(x.rec, 1.0);
        assert!(x.cove > 0.8, "awake, a little down: {}", x.cove);
        assert_eq!(l.pace(), Pace::Still, "steady, no blinking");
        l.record(false);
        assert_eq!(l.pace(), Pace::Now);
        run(&mut l, 1.0, 0.0);
        assert_eq!(l.lamps().rec, 0.0);
        l.leave();
        run(&mut l, 0.25, 0.0);
        assert_eq!(l.lamps().cove, 0.0);
    }

    #[test]
    fn less_motion_fades_and_never_dozes() {
        let mut l = Light::new(sound_of("Clean"));
        l.calm = true;
        run(&mut l, 0.12, 0.0);
        let full = l.lamps().cove;
        assert!(full > 0.9);
        assert_eq!(l.pace(), Pace::Still);
        run(&mut l, 60.0, 0.0);
        assert_eq!(l.lamps().cove, full);
        l.rig(sound_of("Metal"));
        run(&mut l, 0.15, 0.0);
        assert_eq!(l.lamps().low, Lamps::of(sound_of("Metal"), 1.0, 0.0).low);
    }
}
