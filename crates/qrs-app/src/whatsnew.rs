//! After an update: "run the setup again?" on Home (P37.15, D148; new in quickRS, owner request). quickRS keeps the
//! version it last ran (config.json `last_run_version`). A start on a newer version than that, with a config that was
//! there before (an update through About's Update now, or a new zip over an old folder), shows a calm card on Home
//! on that version's first two starts: what's new, and Run setup / Not now / Don't ask again. A fresh install gets
//! the first-time setup itself instead; 0.4.0 and older never wrote the key, so a config without it is taken as
//! 0.4.0's.
//!
//! Keys (new; the Python app ignores them): `last_run_version` ("0.5.0"), `setup_prompt_for` (the version the card
//! is for), `setup_prompt_from` (the version updated from: the card lists every version's notes since it),
//! `setup_prompt_shown` (the starts it showed on), `setup_prompt_off` (Don't ask again: no Run setup any more).
//!
//! P54.39c (round-3 long-term review #6, D597): "Don't ask again" hid What's new for good, since the card was its
//! only place; and someone going 0.5.3 -> 0.5.6 saw only 0.5.6's lines. Now the card shows after every update (two
//! starts, or until Got it), "Don't ask again" only drops its Run setup key, the notes are kept per version
//! (`NOTES`) and every version since the last one run is listed; Settings › About shows them too.
//!
//! 0.6.0 (D691): a version may also have a headline (`HEADLINES`), one sentence the card shows under its title.

use qrs_library::Config;
use serde_json::Value;

use crate::update::Version;

pub const KEY_LAST: &str = "last_run_version";
pub const KEY_FOR: &str = "setup_prompt_for";
pub const KEY_SHOWN: &str = "setup_prompt_shown";
pub const KEY_FROM: &str = "setup_prompt_from";
pub const KEY_OFF: &str = "setup_prompt_off";
/// The version a config without `last_run_version` is taken to come from (the last one that didn't write it).
pub const BEFORE_KEY: &str = "0.4.0";
/// How many starts the card shows on.
pub const STARTS: u64 = 2;

/// What's new, per version, newest first: a line each (the card lists every version since the one updated from).
/// Add the new version's lines at the top when releasing. The card's column holds about 70 letters a line and nine
/// lines (eight one-line items, or fewer longer ones; fewer still at the larger text sizes); what doesn't fit is
/// left out from the end, so the lines a player cares about most go first.
pub const NOTES: &[(&str, &[&str])] = &[
    (
        "0.6.1",
        &[
            "Live | Controls: the tuner, rig and output cards on Live (U)",
            "A master volume beside the guitar and song volumes (Shift 9 / Shift 0)",
            "Transpose is always shown, and a transposed song sounds natural",
            "A Black theme, for a dark room (Settings \u{203a} Display, or the pick)",
            "Guitar delay learnt from songs you play (thanks Sam, PR #29)",
            "An easier-to-read highway (thanks Knaifhogg, PR #27)",
            "Songs no longer clip when they're decoded",
            "The amp room's Compare plays both sounds at one loudness",
            "New studio rack faces, and one quiet style for related buttons and hints",
            "Linux: a cable plugged in later is found; Automatic picks a Real Tone Cable",
            "Linux: a laptop mic isn't played through the speakers (M turns it on)",
            "Linux: a hidden note widget no longer slows quickRS to a crawl",
            "Settings \u{203a} Sound names the input in use, and says if yours isn't connected",
        ],
    ),
    (
        "0.6.0",
        &[
            "Difficulty levels that adapt as you play (Settings \u{203a} Experimental)",
            "Note detection: more right notes count, fewer wrong ones slip by",
            "A Shapes tile shows the chord shape to hold now and next, with fingers",
            "Drag across the tab to loop it; bests at every speed; a click (Shift M)",
            "The amp room, rebuilt: every sound and every piece of gear in one place",
            "Lyrics under the tab and over the highway; nine highway backgrounds",
            "Export the tab as a PDF; capo songs score right, with or without one",
            "Bigger text if you like, more room for the tab, and daily backups",
        ],
    ),
    (
        "0.5.6",
        &[
            "Sight reading reads like a tab book: one key per song, Tune down notes, beat 3 shown, shuffles, slurs, bends and slides",
            "An ASIO driver that crashes (a Line 6 HX Stomp's did) can't close quickRS any more: it's left out, and Settings says so",
            "The screen stays on while a song plays or a recording runs",
            "Mac: key hints show the Command key, and Settings › Library has a box for the Mac SNG key (RS's Mac songs)",
            "A jump in the sound device's timing no longer freezes the picture (a Mac stutter)",
            "The amp room's \"edited\" note no longer covers a button",
        ],
    ),
    (
        "0.5.5",
        &[
            "Sight reading: standard notation above the tab or instead of it (the staff key, or S)",
            "Five tuner faces: rack lamps, needle meter, strobe, pedal and digital (Settings \u{203a} Display)",
            "The tuner opens on the song's tuning, sets any string to any note and knows a bass from a guitar",
            "The highway shows accents, hammer-ons and pull-offs on open strings, and bends in chords",
            "RS Highway full screen fills the window, with your score at the top right",
            "Highway fixes: rounded corners, and no stray line through incoming notes",
        ],
    ),
    (
        "0.5.0",
        &[
            "A new first-time setup, with a timing tool that measures your delay",
            "Bass mode: bass parts, bass amps and a bass tuner",
            "The amp room: every amp, pedal and cab on one screen",
            "Neural Amp Modeler captures through your own TONE3000 account (Settings › Tone)",
            "A difficulty for every part, and easy songs to start with on Home",
            "Practice that works together: loops, count-in, review and takes",
        ],
    ),
];

/// A version's headline: one sentence in the card's left column, under "quickRS X is here" (only the running
/// version's shows, and only where the card has the room; a version without one shows none).
pub const HEADLINES: &[(&str, &str)] = &[(
    "0.6.0",
    "The biggest update so far: songs that teach you phrase by phrase, a rebuilt amp room, and a Linux version beside Windows and Mac.",
)];

/// `now`'s headline, if it has one.
pub fn headline(now: &Version) -> Option<&'static str> {
    HEADLINES
        .iter()
        .find(|(v, _)| Version::parse(v).as_ref() == Some(now))
        .map(|h| h.1)
}

/// The notes of every version after `from` up to `now`, newest first: (version, its lines). `from` None: this
/// version's only. The NAM line is left out of a build without NAM (D80).
pub fn notes_since(from: Option<&Version>, now: &Version) -> Vec<(&'static str, Vec<&'static str>)> {
    notes_in(NOTES, from, now)
}

/// `notes_since` over a given table (tests: a release's notes before they're written into `NOTES`).
pub fn notes_in(
    table: &'static [(&'static str, &'static [&'static str])],
    from: Option<&Version>,
    now: &Version,
) -> Vec<(&'static str, Vec<&'static str>)> {
    table
        .iter()
        .filter(|(v, _)| Version::parse(v).is_some_and(|v| v <= *now && from.map_or(v == *now, |f| v > *f)))
        .map(|(v, lines)| {
            let lines = lines
                .iter()
                .copied()
                .filter(|i| cfg!(feature = "nam") || !i.contains("Neural Amp Modeler"))
                .collect();
            (*v, lines)
        })
        .collect()
}

/// The version the card's notes start after (`setup_prompt_from`; None: this version's notes only).
pub fn notes_from(cfg: &Config) -> Option<Version> {
    cfg.get(KEY_FROM).and_then(Value::as_str).and_then(Version::parse)
}

/// The card's Run setup key is shown (not after "Don't ask again").
pub fn offers_setup(cfg: &Config) -> bool {
    !cfg.bool(KEY_OFF, false)
}

/// Run once at start (before the first-time setup is checked): records this version as the last run and says
/// whether the card shows this start (counted as shown). `first_run`: there was no config.json; `setup_due`: the
/// first-time setup opens by itself this start (it's the setup already: no card).
pub fn on_start(cfg: &mut Config, first_run: bool, setup_due: bool, now: &Version) -> bool {
    let last = match cfg.get(KEY_LAST).and_then(Value::as_str) {
        Some(v) => Version::parse(v),
        None if first_run => None,
        None => Version::parse(BEFORE_KEY),
    };
    cfg.set(KEY_LAST, now.to_string());
    if let Some(l) = last.as_ref().filter(|l| *l < now) {
        // an update: the card is for this version (from its first start), its notes from the version before
        cfg.set(KEY_FOR, now.to_string());
        cfg.set(KEY_FROM, l.to_string());
        cfg.set(KEY_SHOWN, if setup_due { STARTS } else { 0 });
    }
    // (Don't ask again drops the card's Run setup key, not the card: What's new shows after every update, D597)
    if setup_due {
        return false;
    }
    let for_now = cfg
        .get(KEY_FOR)
        .and_then(Value::as_str)
        .and_then(Version::parse)
        .is_some_and(|v| v == *now);
    let shown = cfg.get(KEY_SHOWN).and_then(Value::as_u64).unwrap_or(0);
    if !for_now || shown >= STARTS {
        return false;
    }
    cfg.set(KEY_SHOWN, shown + 1);
    true
}

/// The card's answers: "setup" (Run setup: done with it), "later" (Not now: this start only; it was counted),
/// "never" (Don't ask again: no Run setup on later cards; done with this one), "seen" (Got it: done with it).
pub fn answer(cfg: &mut Config, what: &str) {
    match what {
        "setup" | "seen" => cfg.set(KEY_SHOWN, STARTS),
        "never" => {
            cfg.set(KEY_OFF, true);
            cfg.set(KEY_SHOWN, STARTS);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(name: &str, json: &str) -> Config {
        let dir = std::env::temp_dir().join(format!("qrs-whatsnew-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("config.json");
        std::fs::write(&p, json).unwrap();
        Config::load(&p)
    }

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn a_fresh_install_gets_no_card() {
        let mut c = cfg("fresh", "{}");
        assert!(!on_start(&mut c, true, true, &v("0.5.0")));
        assert_eq!(c.get(KEY_LAST).and_then(Value::as_str), Some("0.5.0"));
        // and the starts after it: the same version, no card
        assert!(!on_start(&mut c, false, false, &v("0.5.0")));
        assert!(!on_start(&mut c, false, false, &v("0.5.0")));
    }

    #[test]
    fn the_same_version_again_gets_no_card() {
        let mut c = cfg("same", r#"{"last_run_version": "0.5.0", "library_dirs": ["x"]}"#);
        assert!(!on_start(&mut c, false, false, &v("0.5.0")));
    }

    #[test]
    fn from_0_4_0_the_card_shows_twice() {
        // 0.4.0's config: no last_run_version
        let mut c = cfg("from040", r#"{"library_dirs": ["x"], "first_setup": "done"}"#);
        assert!(on_start(&mut c, false, false, &v("0.5.0")));
        assert_eq!(c.get(KEY_LAST).and_then(Value::as_str), Some("0.5.0"));
        answer(&mut c, "later");
        assert!(on_start(&mut c, false, false, &v("0.5.0")));
        assert!(
            !on_start(&mut c, false, false, &v("0.5.0")),
            "two starts, then it stops"
        );
        // a 0.4.0 build reading its own config: nothing new
        let mut c = cfg("on040", r#"{"library_dirs": ["x"]}"#);
        assert!(!on_start(&mut c, false, false, &v("0.4.0")));
    }

    #[test]
    fn a_newer_version_asks_again_unless_told_not_to() {
        let mut c = cfg("newer", r#"{"last_run_version": "0.5.0"}"#);
        assert!(on_start(&mut c, false, false, &v("0.5.1")));
        answer(&mut c, "setup");
        assert!(
            !on_start(&mut c, false, false, &v("0.5.1")),
            "Run setup: done with it"
        );
        assert!(
            on_start(&mut c, false, false, &v("0.6.0")),
            "the next update asks again"
        );
        answer(&mut c, "never");
        assert!(
            !on_start(&mut c, false, false, &v("0.6.0")),
            "done with this card"
        );
        assert!(!offers_setup(&c));
        // Don't ask again: the next update's card still shows What's new, without Run setup (D597)
        assert!(on_start(&mut c, false, false, &v("0.7.0")));
        assert!(!offers_setup(&c));
        answer(&mut c, "seen");
        assert!(!on_start(&mut c, false, false, &v("0.7.0")), "Got it: done");
        // an older version run after a newer one (a rollback): no card
        let mut c = cfg("older", r#"{"last_run_version": "0.6.0"}"#);
        assert!(!on_start(&mut c, false, false, &v("0.5.0")));
    }

    #[test]
    fn skipped_versions_notes_show_together() {
        // the owner's case: setup_prompt_off set long ago, 0.5.3 -> 0.5.6
        let mut c = cfg(
            "skipped",
            r#"{"last_run_version": "0.5.3", "setup_prompt_off": true}"#,
        );
        assert!(on_start(&mut c, false, false, &v("0.5.6")));
        let notes = notes_since(notes_from(&c).as_ref(), &v("0.5.6"));
        assert_eq!(
            notes.iter().map(|n| n.0).collect::<Vec<_>>(),
            vec!["0.5.6", "0.5.5"]
        );
        assert_eq!(notes[0].1.len(), 6);
        // no version before: this version's own
        assert_eq!(notes_since(None, &v("0.5.6")).len(), 1);
        // a version with no notes of its own (0.5.7 before its lines are written): the older ones still listed
        let n = notes_since(Some(&v("0.5.4")), &v("0.5.7"));
        assert_eq!(n.iter().map(|n| n.0).collect::<Vec<_>>(), vec!["0.5.6", "0.5.5"]);
        // every version's notes parse, newest first
        let vs: Vec<Version> = NOTES.iter().map(|n| Version::parse(n.0).unwrap()).collect();
        assert!(vs.windows(2).all(|w| w[0] > w[1]));
    }

    /// 0.6.0's card (P54.45, D690): the notes of the running version, and every version skipped since the one updated
    /// from, newest first; a pre-release of 0.6.0 doesn't show 0.6.0's lines.
    #[test]
    fn the_0_6_0_card_lists_its_notes_and_the_skipped_versions() {
        static TABLE: &[(&str, &[&str])] = &[
            ("0.6.0", &["six"]),
            ("0.5.6", &["five six"]),
            ("0.5.5", &["five five"]),
            ("0.5.0", &["five"]),
        ];
        fn vs(n: Vec<(&'static str, Vec<&'static str>)>) -> Vec<&'static str> {
            n.into_iter().map(|n| n.0).collect()
        }
        // from the last release: its own notes
        assert_eq!(vs(notes_in(TABLE, Some(&v("0.5.6")), &v("0.6.0"))), vec!["0.6.0"]);
        // skipped 0.5.5 and 0.5.6
        assert_eq!(
            vs(notes_in(TABLE, Some(&v("0.5.4")), &v("0.6.0"))),
            vec!["0.6.0", "0.5.6", "0.5.5"]
        );
        // from 0.4.0 (no last_run_version): everything since
        assert_eq!(vs(notes_in(TABLE, Some(&v("0.4.0")), &v("0.6.0"))).len(), 4);
        assert_eq!(vs(notes_in(TABLE, None, &v("0.6.0"))), vec!["0.6.0"]);
        assert!(notes_in(TABLE, None, &v("0.6.0-beta.1")).is_empty());
        // the start that makes the card: 0.5.4 -> 0.6.0 records where the notes start
        let mut c = cfg("to060", r#"{"last_run_version": "0.5.4"}"#);
        assert!(on_start(&mut c, false, false, &v("0.6.0")));
        assert_eq!(notes_from(&c), Some(v("0.5.4")));
    }

    /// A headline belongs to a version that has notes, and only that version's card shows it.
    #[test]
    fn a_headline_goes_with_its_versions_notes() {
        for (hv, words) in HEADLINES {
            assert!(
                NOTES.iter().any(|n| n.0 == *hv),
                "{hv} has a headline and no notes"
            );
            assert!(
                !words.is_empty() && words.chars().count() <= 130,
                "{hv}: one sentence"
            );
        }
        assert!(headline(&v("0.6.0")).is_some());
        assert!(headline(&v("0.5.6")).is_none());
        assert!(headline(&v("0.6.0-beta.1")).is_none());
        // 0.6.0's lines are there, newest first, for someone coming from 0.5.6
        let n = notes_since(Some(&v("0.5.6")), &v("0.6.0"));
        assert_eq!(n.iter().map(|n| n.0).collect::<Vec<_>>(), vec!["0.6.0"]);
        assert!(!n[0].1.is_empty());
    }

    /// The running version has its own lines in `NOTES` (a release without them would show an empty card): add
    /// them at the top when the version goes up.
    #[test]
    fn the_running_versions_notes_are_written() {
        let now = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        let mine = notes_since(None, &now);
        assert_eq!(mine.len(), 1, "no What's new lines for {now} in whatsnew::NOTES");
        assert!(!mine[0].1.is_empty());
    }

    #[test]
    fn the_first_time_setup_opening_takes_the_cards_place() {
        let mut c = cfg("due", r#"{"last_run_version": "0.4.0"}"#);
        assert!(!on_start(&mut c, false, true, &v("0.5.0")));
        assert!(
            !on_start(&mut c, false, false, &v("0.5.0")),
            "and it isn't owed later"
        );
    }
}
