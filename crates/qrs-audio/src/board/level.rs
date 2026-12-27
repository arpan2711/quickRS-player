//! Song tones at one loudness (P41.1, D161; the guitar tech's review: "Teen Spirit's two cleans are 12 dB apart"). New
//! code. A song tone's board is measured on a short reference DI (open chords strummed, or a bass line; the synth's
//! plucked strings peaking at -10 dBFS, as `quickrs-cli board loudness` measures `AMP_LUFS`), its gate left out, and
//! its level set so it plays at `TARGET_LUFS`: the same loudness scale as `loudness::AMP_LUFS` (D139), so a song tone,
//! a starting board and an amp swap in the room all agree. Measured, not looked up: a drive into a clean amp, a
//! post-amp booster or an EQ pedal move the loudness as much as the amp's gain does. (P61: a song's tone is measured on
//! what the song plays on it, `played`; the reference is for everything else. RS's own tone volume isn't added back any
//! more, D921.)
//!
//! Off the audio thread: renders about 1.8 s of audio (a few ms in a release build). Since P56.1 the board that plays
//! is the one measured, captures included, and without the limiter at its end (`finish`, D704).

use std::sync::OnceLock;

use qrs_formats::model::Techs;

use super::Board;
use crate::synth::{self, SynthNote};

pub(super) const RATE: u32 = 48000;

/// Where a song tone's loudness lands (LUFS, on the reference DI): where the starting boards play on it (Clean,
/// Crunch, Lead, Jangle, Dotted 8th: -18.6 .. -18.1 LUFS, their levels matched by loudness in D26 and P37.2).
pub const TARGET_LUFS: f32 = -18.5;

/// The player's hand (round 3): how hard they pick against the strings tones are levelled on (dB; a guitar only). A clean
/// amp follows the hand and a driven one hardly does, so no one level is even at every picking strength: on recorded
/// strings picked 6 dB softer, over a third of tone changes stepped more than 2 LU. Tones are levelled on the strings
/// picked as hard as the player picks. The app learns it from their playing (`inputguard`) and sets it between songs,
/// never while one is open; a measurement kept for one hand isn't used for another (`played::Di::key`).
///
/// The default, for a player nothing is known of: 0, the strings as they are, which is a player whose loud playing peaks
/// where Calibrate and drive match put it (a part's notes on them come to about -12.5 dBFS there).
pub const HAND_DEFAULT_DB: f32 = 0.0;
pub const HAND_DB: (f32, f32) = (-10.0, 2.0);

#[cfg(not(test))]
static HAND: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x7fc0_0000);
// (each test its own, as the noise floor)
#[cfg(test)]
thread_local! {
    static TEST_HAND: std::cell::Cell<u32> = const { std::cell::Cell::new(0x7fc0_0000) };
}

/// Set the hand (whole dB within `HAND_DB`; None: the default).
pub fn set_hand_db(db: Option<f32>) {
    let v = db
        .filter(|d| d.is_finite())
        .map(|d| d.clamp(HAND_DB.0, HAND_DB.1).round())
        .unwrap_or(f32::NAN);
    #[cfg(not(test))]
    HAND.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    TEST_HAND.set(v.to_bits());
}

/// The hand tones are levelled for now (dB).
pub fn hand_db() -> f32 {
    #[cfg(not(test))]
    let v = f32::from_bits(HAND.load(std::sync::atomic::Ordering::Relaxed));
    #[cfg(test)]
    let v = f32::from_bits(TEST_HAND.get());
    if v.is_finite() { v } else { HAND_DEFAULT_DB }
}

pub(super) fn note(t: f64, string: i32, fret: i32, sus: f64, in_chord: bool) -> SynthNote {
    SynthNote {
        t,
        string,
        fret,
        sus,
        tech: Techs::NONE,
        slide_to: -1,
        bend: 0.0,
        in_chord,
    }
}

/// The open strings (MIDI) of a guitar or a bass in standard tuning.
fn opens(bass: bool) -> Vec<i32> {
    if bass {
        vec![28, 33, 38, 43]
    } else {
        vec![40, 45, 50, 55, 59, 64]
    }
}

pub(super) fn dry(notes: &[SynthNote], bass: bool, end: f64) -> Vec<f32> {
    let g = scale(bass);
    let mut x = synth::dry_real(notes, &opens(bass), end, bass, RATE);
    x.iter_mut().for_each(|v| *v *= g);
    x
}

/// The gain that puts the strings tones are levelled on (`synth::dry_real`) on the reference's scale: as loud as the
/// reference on the synth's own strings with its loudest strum at -10 dBFS, which is how loud recorded strings strummed to
/// that peak are (within 0.5 dB on 18 tones). By loudness, not by peak: a real string's sharp peaks would put all it plays
/// 4 to 5 dB lower.
pub(super) fn scale(bass: bool) -> f32 {
    static G: [OnceLock<f32>; 2] = [OnceLock::new(), OnceLock::new()];
    *G[bass as usize].get_or_init(|| {
        let (notes, opens, end) = reference_notes(bass);
        let mut x = synth::dry_mono(&notes, &opens, end, bass, RATE);
        let g = 0.316 / x.iter().fold(1e-6f32, |m, v| m.max(v.abs()));
        if bass {
            return g;
        }
        x.iter_mut().for_each(|v| *v *= g);
        let real = synth::dry_real(&notes, &opens, end, bass, RATE);
        10f32.powf((lufs(&x) - lufs(&real)) / 20.0)
    })
}

/// The reference DI's notes, its open strings and its length (s).
pub(super) fn reference_notes(bass: bool) -> (Vec<SynthNote>, Vec<i32>, f64) {
    let mut n = Vec::new();
    if bass {
        let line = [(0, 0), (0, 0), (1, 0), (0, 3), (0, 0), (1, 2), (0, 5), (1, 0)];
        for (i, &(s, f)) in line.iter().enumerate() {
            n.push(note(i as f64 * 0.22, s, f, 0.18, false));
        }
    } else {
        let shapes: [&[(i32, i32)]; 2] = [
            &[(0, 0), (1, 2), (2, 2), (3, 1), (4, 0), (5, 0)],
            &[(1, 0), (2, 2), (3, 2), (4, 2), (5, 0)],
        ];
        for (i, shape) in shapes.iter().enumerate() {
            let t = i as f64 * 0.55;
            for (k, &(s, f)) in shape.iter().enumerate() {
                n.push(note(t + k as f64 * 0.012, s, f, 0.5, true));
            }
        }
        for (i, &(s, f)) in [(3, 2), (3, 4), (4, 2), (4, 3), (3, 4)].iter().enumerate() {
            n.push(note(1.1 + i as f64 * 0.14, s, f, 0.12, false));
        }
    }
    (n, opens(bass), 1.8)
}

/// The reference DI: an E and an A chord strummed, then a short single-note line (guitar); a root-fifth bass line
/// (bass). Peaks at -10 dBFS.
pub fn reference(bass: bool) -> &'static [f32] {
    static MADE: [OnceLock<Vec<f32>>; 2] = [OnceLock::new(), OnceLock::new()];
    MADE[bass as usize].get_or_init(|| {
        let (n, _, end) = reference_notes(bass);
        dry(&n, bass, end)
    })
}

/// The reference DI as it was until round 3: the same notes on the synth's own strings, the loudest strum at -10 dBFS,
/// whatever the hand. Only for telling a level quickRS chose then from one set by hand (`played::Di::Old`).
pub fn reference_old(bass: bool) -> &'static [f32] {
    static MADE: [OnceLock<Vec<f32>>; 2] = [OnceLock::new(), OnceLock::new()];
    MADE[bass as usize].get_or_init(|| {
        let (n, opens, end) = reference_notes(bass);
        let mut x = synth::dry_mono(&n, &opens, end, bass, RATE);
        let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
        x.iter_mut().for_each(|v| *v *= 0.316 / peak);
        x
    })
}

/// The signal through BS.1770-4's K-weighting at 48 kHz, squared.
pub(super) fn k_weighted(x: &[f32]) -> Vec<f64> {
    let mut k = Vec::with_capacity(x.len());
    // the two K-weighting stages at 48 kHz, as the standard gives them
    let stages: [([f64; 3], [f64; 2]); 2] = [
        (
            [1.53512485958697, -2.69169618940638, 1.19839281085285],
            [-1.69065929318241, 0.73248077421585],
        ),
        ([1.0, -2.0, 1.0], [-1.99004745483398, 0.99007225036621]),
    ];
    let mut z = [[0.0f64; 4]; 2];
    for &v in x {
        let mut y = v as f64;
        for (st, (b, a)) in z.iter_mut().zip(stages.iter()) {
            let out = b[0] * y + b[1] * st[0] + b[2] * st[1] - a[0] * st[2] - a[1] * st[3];
            st[1] = st[0];
            st[0] = y;
            st[3] = st[2];
            st[2] = out;
            y = out;
        }
        k.push(y * y);
    }
    k
}

/// Integrated loudness (ITU-R BS.1770-4 at 48 kHz: K-weighting, 400 ms blocks every 100 ms, the -70 LUFS and relative
/// -10 LU gates), as `quickrs-cli`'s listening set measures it.
pub fn lufs(x: &[f32]) -> f32 {
    let k = k_weighted(x);
    let (blk, hop) = ((0.4 * RATE as f64) as usize, (0.1 * RATE as f64) as usize);
    let mut ms = Vec::new();
    let mut i = 0;
    while i + blk <= k.len() {
        ms.push(k[i..i + blk].iter().sum::<f64>() / blk as f64);
        i += hop;
    }
    let l = |m: f64| -0.691 + 10.0 * m.max(1e-20).log10();
    let abs: Vec<f64> = ms.into_iter().filter(|m| l(*m) > -70.0).collect();
    if abs.is_empty() {
        return -70.0;
    }
    let gate = l(abs.iter().sum::<f64>() / abs.len() as f64) - 10.0;
    let rel: Vec<f64> = abs.into_iter().filter(|m| l(*m) > gate).collect();
    if rel.is_empty() {
        return -70.0;
    }
    l(rel.iter().sum::<f64>() / rel.len() as f64) as f32
}

/// A board's loudness on the reference DI (LUFS) at its level 0, its gates left out (they are open while you play).
/// Kept for the boards measured lately (a song opened again measures nothing).
pub fn board_lufs(board: &Board, bass: bool) -> f32 {
    super::finish::measure_kept(board, &super::played::Di::Reference(bass)).lufs
}

/// What versions before P61 added to a tone for RS's own volume (dB): 0.15 dB a dB from RS's usual -20, within 3 dB.
/// It evens RS's amps out, not a part's loudness, so song tones don't have it now (D921). For telling a level quickRS chose
/// then in a kept change (`finish` before it: this alone, or this over `TARGET_LUFS` on the reference).
pub fn old_trim(volume_db: f32) -> f32 {
    if volume_db == 0.0 {
        return 0.0;
    }
    (0.15 * (volume_db + 20.0)).clamp(-3.0, 3.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Block, presets};

    #[test]
    fn the_reference_is_a_guitar_at_an_interfaces_level() {
        for bass in [false, true] {
            let x = reference(bass);
            let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            // (a bass's loudest note at -10 dBFS; a guitar as loud as a strum to that peak, its own peaks sharper)
            match bass {
                true => assert!((peak - 0.316).abs() < 0.01, "{peak}"),
                false => assert!((0.316..0.9).contains(&peak), "{peak}"),
            }
            let l = lufs(x);
            assert!((-34.0..-20.0).contains(&l), "{bass}: {l}");
        }
    }

    #[test]
    fn a_board_comes_out_at_the_target() {
        let a = Board::new(vec![
            Block::of("amp_clean").unwrap().with("gain", 3.0),
            Block::of("cab_2x12").unwrap(),
        ]);
        let b = Board::new(vec![
            Block::of("amp_modern").unwrap().with("gain", 8.0),
            Block::of("cab_4x12").unwrap(),
        ]);
        let mut levels = Vec::new();
        for mut x in [a, b] {
            crate::board::finish::song_tone(&mut x, &crate::board::played::Di::Reference(false));
            levels.push(board_lufs(&x, false) + x.level_db);
        }
        for l in &levels {
            assert!((l - TARGET_LUFS).abs() < 0.2, "{levels:?}");
        }
        assert_eq!(old_trim(-20.0), 0.0);
        assert_eq!(old_trim(-60.0), -3.0);
        assert_eq!(old_trim(0.0), 0.0);
    }

    /// Round 3: tones are levelled on strings as a pickup hears them (sharper peaks, a longer ring), no louder or
    /// quieter than the strings they were levelled on before; a bass keeps its own.
    #[test]
    fn the_strings_levelled_on_are_real_ones_as_loud_as_before() {
        let (was, now) = (reference_old(false), reference(false));
        assert!((lufs(was) - lufs(now)).abs() < 0.2, "{} {}", lufs(was), lufs(now));
        let crest = |x: &[f32]| 20.0 * x.iter().fold(0.0f32, |m, v| m.max(v.abs())).log10() - lufs(x);
        assert!(crest(now) > crest(was) + 2.0, "{} {}", crest(was), crest(now));
        // (a low A after a second, against its first half second)
        let rms = |x: &[f64]| 10.0 * (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).log10();
        let ring = |x: &[f64]| rms(&x[48000..72000]) - rms(&x[..24000]);
        let (t60, bright) = synth::ring(110.0, false);
        let a = synth::string_tone(110.0, 1.5, RATE, None, t60, bright, &mut synth::Rng::new(1));
        let v = synth::real_voice(45.0);
        let b = synth::string_tone_voiced(110.0, 1.5, RATE, None, v, &mut synth::Rng::new(1));
        assert!(ring(&b) > ring(&a) + 4.0, "{} {}", ring(&a), ring(&b));
        assert_eq!(reference_old(true), reference(true));
    }

    /// Round 3: a clean amp follows how hard the player picks and a driven one hardly does, so levelled for one hand
    /// the two are apart for another (on recorded strings picked 6 dB softer, 55% of tone changes stepped over 2 LU).
    /// Levelled for the player's own hand they meet again.
    #[test]
    fn tones_are_levelled_for_the_players_hand() {
        use crate::board::finish;
        use crate::board::played::Di;
        let clean = Board::new(vec![
            Block::of("amp_clean").unwrap().with("gain", 3.0),
            Block::of("cab_2x12").unwrap(),
        ]);
        let driven = Board::new(vec![
            Block::of("amp_modern").unwrap().with("gain", 8.0),
            Block::of("cab_4x12").unwrap(),
        ]);
        // how far apart the two are for a player picking at `soft` dB, levelled for `hand`
        let apart = |hand: Option<f32>, soft: f32| {
            let di = Di::Reference(false);
            let mut heard = [0.0; 2];
            for (b, h) in [&clean, &driven].into_iter().zip(&mut heard) {
                set_hand_db(hand);
                let mut b = b.clone();
                finish::song_tone(&mut b, &di);
                set_hand_db(Some(soft));
                *h = finish::measure(&b, &di).lufs + b.level_db;
            }
            set_hand_db(None);
            heard[1] - heard[0]
        };
        assert_eq!(hand_db(), HAND_DEFAULT_DB);
        assert!(
            apart(None, HAND_DEFAULT_DB).abs() < 0.3,
            "{}",
            apart(None, HAND_DEFAULT_DB)
        );
        let off = apart(None, -6.0);
        assert!(off > 2.5, "{off}");
        let met = apart(Some(-6.0), -6.0);
        assert!(met.abs() < 0.3, "{met}");
        // (whole dB within its range, and a measurement kept for one hand isn't another's)
        set_hand_db(Some(-40.0));
        assert_eq!(hand_db(), HAND_DB.0);
        let far = Di::Reference(false).key();
        set_hand_db(Some(-2.6));
        assert_eq!(hand_db(), -3.0);
        assert_ne!(Di::Reference(false).key(), far);
        assert_eq!(Di::Reference(true).hand_db(), 0.0);
        set_hand_db(None);
    }

    /// Every starting board plays at the loudness of the song tones (P61, D923: stepping through them, one never jumps).
    #[test]
    fn every_starting_board_plays_at_the_target() {
        // (a delay in time with the song repeats differently at another tempo)
        let _tempo = crate::board::TempoOf::hold(0.0);
        let mut off = Vec::new();
        for (n, b) in presets() {
            let bass = crate::board::preset_is_bass(n);
            let l = board_lufs(&b, bass);
            if (l + b.level_db - TARGET_LUFS).abs() > 0.1 {
                off.push(format!("{n}: {:.1} now {:.1}", TARGET_LUFS - l, b.level_db));
            }
        }
        assert!(off.is_empty(), "their levels should be: {off:#?}");
    }
}
