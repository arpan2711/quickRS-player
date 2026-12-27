//! `quickrs --open-time "ARTIST|TITLE" ...` (P61): how long these songs take from the click to the player, the first time and
//! again, decoded at 48 kHz as with a Focusrite. No window, no sound. Point `QUICKRS_DATA` at a copy of a data folder with
//! no `.quickrs-cache/tone-levels.json` for a true first time. New code; dev builds only.

use std::time::{Duration, Instant};

use crate::loading::Loading;

pub fn run(songs: &[String]) -> anyhow::Result<()> {
    let data = qrs_library::paths::DataDir::locate();
    let config = qrs_library::Config::load(data.config());
    let ud = qrs_library::UserData::load(data.userdata());
    let (keys, _) = crate::keyfile::load(&crate::keyfile::candidates(&data.root, &[]));
    crate::captures::init_quiet(&data.root, &config);
    crate::captures::ready();
    let all: Vec<_> = qrs_library::scan::load_index(&data.index())
        .into_values()
        .flatten()
        .filter(|e| e.error.is_empty() && !e.needs_keys && e.format != "feedpak")
        .collect();
    let mut took = [Vec::new(), Vec::new()];
    for s in songs {
        let (artist, title) = s.split_once('|').unwrap_or(("", s));
        let is = |e: &&qrs_library::scan::SongEntry| {
            e.title.eq_ignore_ascii_case(title) && e.artist.eq_ignore_ascii_case(artist)
        };
        let Some(e) = all.iter().find(is) else {
            println!("not in the library: {s}");
            continue;
        };
        let named = |k: &str| e.arrangements.iter().find(|a| a.name.eq_ignore_ascii_case(k));
        let Some(a) = named("Lead")
            .or_else(|| named("Combo"))
            .or(e.arrangements.first())
        else {
            continue;
        };
        let mut both = [0.0f32; 2];
        for (i, both) in both.iter_mut().enumerate() {
            let t = Instant::now();
            let l = Loading::start(0, e, &a.key, &keys, Some(48000), &ud, false);
            let loaded = loop {
                match l.poll() {
                    Some(r) => break r,
                    None => std::thread::sleep(Duration::from_millis(2)),
                }
            };
            *both = t.elapsed().as_secs_f32();
            match loaded {
                Ok(_) => took[i].push(*both),
                Err(e) => println!("{s}: {e}"),
            }
        }
        println!("{:.2} s, again {:.2} s: {s} ({})", both[0], both[1], a.name);
    }
    for (v, name) in took.iter_mut().zip(["first", "again"]) {
        v.sort_by(f32::total_cmp);
        let at = |p: usize| v.get((v.len().max(1) - 1) * p / 100).copied().unwrap_or(0.0);
        println!(
            "{name}: median {:.2} s, slowest {:.2} s, {} songs",
            at(50),
            at(100),
            v.len()
        );
    }
    Ok(())
}
