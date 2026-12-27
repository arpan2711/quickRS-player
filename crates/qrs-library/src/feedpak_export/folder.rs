//! A whole folder of .psarc songs converted to feedpaks (quickrs-cli `convert-folder`, quickRS's own converter in
//! Settings › Library and the first run, P54.31): every
//! .psarc under it (subfolders too, every song of a multi-song pack) to one .feedpak each in another folder. Songs
//! already there are skipped, so it can run again after adding songs; one that fails is reported and the rest carry
//! on. A pack there that an older converter made from RS's files (its manifest's `rocksmith.converter` set, its
//! `export_version` older than this one's: rsfeedpak, quickRS before P54.39e) is made again, so it gets what's new
//! (round-3 E2, D616); a pack without a converter, or one that can't be read, is never touched.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use qrs_formats::{Keys, Package};

/// What happened to one song (sent as it happens, from the worker threads).
#[derive(Clone, Debug)]
pub enum Event {
    /// The .psarc files found, before any is converted.
    Found(usize),
    /// (files done so far, the feedpak's file name)
    Made(usize, String),
    Skipped(usize, String),
    /// (files done so far, the feedpak's file name): made again over an older converter's pack.
    Updated(usize, String),
    /// (files done so far, the .psarc's file name, why)
    Failed(usize, String, String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub files: usize,
    pub made: usize,
    pub skipped: usize,
    pub updated: usize,
    pub failed: usize,
}

/// Whether the pack at `target` was made from RS's files by an older converter (round-3 E2): it names a converter
/// in `rocksmith.converter` and its `rocksmith.export_version` is missing or older than `EXPORT_VERSION`. A pack
/// that can't be read, or names no converter (hand-made, another tool), is not ours to replace: false.
pub fn made_by_older_converter(target: &Path) -> bool {
    let Ok(pack) = qrs_formats::feedpak::FeedpakPackage::open(target) else {
        return false;
    };
    let rs = pack.rs_block();
    let named = rs
        .get("converter")
        .and_then(|v| v.as_str())
        .is_some_and(|c| !c.trim().is_empty());
    let version = rs.get("export_version").and_then(|v| v.as_i64()).unwrap_or(0);
    named && version < super::EXPORT_VERSION
}

/// The psarc a pack says it was made from (`rocksmith.rsplay_id`, "file_p.psarc|SongKey"); None when it says
/// nothing or can't be read.
fn made_from(target: &Path) -> Option<String> {
    let id = qrs_formats::feedpak::FeedpakPackage::open(target)
        .ok()?
        .source_id();
    (!id.is_empty()).then_some(id)
}

/// Where `psarc`'s song (`id`, its rsplay_id) goes in `to`, and whether its pack is there already: "Artist - Title",
/// then " (2)"... passing over names another song of this run has (`taken`, in any case: Windows) and packs made from
/// something else (P61: a pack of the same name was taken for this song's, which was then never converted).
fn place(to: &Path, stem: &str, id: &str, dir: bool, taken: &mut HashSet<String>) -> (PathBuf, bool) {
    let (mut free, mut n) = (None, 1);
    loop {
        let file = if n == 1 {
            format!("{stem}.feedpak")
        } else {
            format!("{stem} ({n}).feedpak")
        };
        let path = to.join(&file);
        if !taken.contains(&file.to_lowercase()) {
            // (a folder pack is whole once it has its manifest: one cut short before P53.8 is made again)
            let there = if dir {
                path.join("manifest.yaml").is_file()
            } else {
                path.exists()
            };
            if there && made_from(&path).is_some_and(|m| m.to_lowercase() == id.to_lowercase()) {
                taken.insert(file.to_lowercase());
                return (path, true);
            }
            if !there && free.is_none() {
                free = Some((n, path));
            }
        }
        // (a few past the first free name: this song's pack may sit after one since deleted)
        if let Some((first, path)) = &free
            && n >= first + 3
        {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            taken.insert(name);
            return (path.clone(), false);
        }
        n += 1;
    }
}

/// How one song went.
enum Done {
    Made,
    Updated,
    Skipped,
}

/// Convert every .psarc under `from` into `to` (made if needed). `dir`: write the folder form; `force`: convert
/// again songs already there; `stop`: set it to stop after the songs being converted.
pub fn convert_folder(
    keys: &Keys,
    from: &Path,
    to: &Path,
    dir: bool,
    force: bool,
    stop: &AtomicBool,
    on: &(dyn Fn(Event) + Sync),
) -> Result<Summary, String> {
    convert_folder_with(keys, from, to, dir, force, None, stop, on)
}

/// `convert_folder` on at most `workers` threads (None: one a core, up to 8). The app passes fewer, so a song being
/// played meanwhile keeps its share of the computer (P54.31).
#[allow(clippy::too_many_arguments)]
pub fn convert_folder_with(
    keys: &Keys,
    from: &Path,
    to: &Path,
    dir: bool,
    force: bool,
    workers: Option<usize>,
    stop: &AtomicBool,
    on: &(dyn Fn(Event) + Sync),
) -> Result<Summary, String> {
    if !from.is_dir() {
        return Err(format!("{} isn't a folder", from.display()));
    }
    let files: Vec<PathBuf> = crate::scan::find_song_files(&[from.to_path_buf()])
        .into_iter()
        .filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("psarc")))
        .collect();
    if files.is_empty() {
        return Err(format!("no .psarc files under {}", from.display()));
    }
    std::fs::create_dir_all(to).map_err(|e| format!("couldn't make {}: {e}", to.display()))?;
    on(Event::Found(files.len()));
    let converter = format!("quickRS {}", env!("CARGO_PKG_VERSION"));
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let sum = Mutex::new(Summary {
        files: files.len(),
        ..Default::default()
    });
    let taken = Mutex::new(HashSet::<String>::new());
    let workers = workers
        .unwrap_or_else(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4))
        .clamp(1, 8);
    let lock = |m: &Mutex<Summary>| m.lock().unwrap_or_else(|e| e.into_inner()).to_owned();
    std::thread::scope(|sc| {
        for _ in 0..workers {
            sc.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::AcqRel);
                    let Some(f) = files.get(i) else { break };
                    let name = f
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let songs: Vec<Option<String>> = match Package::open(f, keys, None) {
                        Ok(p) if p.song_keys().len() > 1 => p.song_keys().into_iter().map(Some).collect(),
                        Ok(_) => vec![None],
                        Err(e) => {
                            let n = done.fetch_add(1, Ordering::AcqRel) + 1;
                            sum.lock().unwrap_or_else(|e| e.into_inner()).failed += 1;
                            on(Event::Failed(n, name, e.to_string()));
                            continue;
                        }
                    };
                    let mut results = Vec::new();
                    for sk in songs {
                        let base = super::default_out(f, keys, sk.as_deref());
                        let stem = base
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        // the psarc's rsplay_id, as `export` writes it
                        let id = format!("{name}|{}", sk.as_deref().unwrap_or(""));
                        let (target, there) = {
                            let mut t = taken.lock().unwrap_or_else(|e| e.into_inner());
                            place(to, &stem, &id, dir, &mut t)
                        };
                        let shown = target
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let older = there && !force && made_by_older_converter(&target);
                        if there && !force && !older {
                            results.push(Ok((shown, Done::Skipped)));
                            continue;
                        }
                        // (export writes aside and renames into place: a stop or a failure leaves the old pack)
                        match super::export(f, keys, &target, sk.as_deref(), dir, &converter) {
                            Ok(_) if older => results.push(Ok((shown, Done::Updated))),
                            Ok(_) => results.push(Ok((shown, Done::Made))),
                            Err(e) => results.push(Err(e.to_string())),
                        }
                    }
                    let n = done.fetch_add(1, Ordering::AcqRel) + 1;
                    for r in results {
                        let mut s = sum.lock().unwrap_or_else(|e| e.into_inner());
                        match r {
                            Ok((shown, Done::Made)) => {
                                s.made += 1;
                                drop(s);
                                on(Event::Made(n, shown));
                            }
                            Ok((shown, Done::Updated)) => {
                                s.updated += 1;
                                drop(s);
                                on(Event::Updated(n, shown));
                            }
                            Ok((shown, Done::Skipped)) => {
                                s.skipped += 1;
                                drop(s);
                                on(Event::Skipped(n, shown));
                            }
                            Err(e) => {
                                s.failed += 1;
                                drop(s);
                                on(Event::Failed(n, name.clone(), e));
                            }
                        }
                    }
                }
            });
        }
    });
    Ok(lock(&sum))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(dir: &Path, name: &str, rocksmith: &str) -> PathBuf {
        let root = dir.join(name);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("manifest.yaml"),
            format!("title: T\nartist: A\nduration: 1\narrangements: []\n{rocksmith}"),
        )
        .unwrap();
        root
    }

    /// Round-3 E2: only a pack an older converter made from RS's files is made again; the current converter's, a
    /// hand-made one and one that can't be read are left alone.
    #[test]
    fn only_an_older_converters_pack_is_made_again() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let rsfeedpak = pack(d, "a.feedpak", "rocksmith:\n  converter: rsfeedpak 0.1.2\n");
        let early = pack(d, "b.feedpak", "rocksmith:\n  converter: quickRS 0.5.0\n");
        let current = pack(
            d,
            "c.feedpak",
            &format!(
                "rocksmith:\n  converter: quickRS 0.5.6\n  export_version: {}\n",
                super::super::EXPORT_VERSION
            ),
        );
        let own = pack(d, "d.feedpak", "");
        let other = pack(d, "e.feedpak", "rocksmith:\n  song_key: x\n");
        let broken = d.join("f.feedpak");
        std::fs::write(&broken, b"x").unwrap();
        assert!(made_by_older_converter(&rsfeedpak));
        assert!(made_by_older_converter(&early));
        for p in [&current, &own, &other, &broken] {
            assert!(!made_by_older_converter(p), "{}", p.display());
        }
    }

    fn demo_in(dir: &Path, name: &str) {
        use qrs_formats::testutil::{TEST_PSARC_KEY, demo_psarc};
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(name), demo_psarc(Some(&TEST_PSARC_KEY))).unwrap();
    }

    /// P61: a song is "already there" only when the pack was made from that psarc: a pack of the same artist and
    /// title made from another file was taken for it, and the song silently left out. (The synthetic psarc has no
    /// real audio, so "not skipped" shows as a conversion that fails on it.)
    #[test]
    fn only_the_same_psarcs_pack_counts_as_already_there() {
        let d = tempfile::tempdir().unwrap();
        let (from, to) = (d.path().join("a"), d.path().join("out"));
        demo_in(&from, "m_p.psarc");
        let keys = qrs_formats::testutil::test_keys();
        let name = super::super::default_out(&from.join("m_p.psarc"), &keys, None);
        let stem = name.file_stem().unwrap().to_string_lossy().into_owned();
        let made = |file: &str, id: &str| {
            std::fs::create_dir_all(&to).unwrap();
            pack(&to, file, &format!("rocksmith:\n  rsplay_id: \"{id}\"\n"));
        };
        made(&format!("{stem}.feedpak"), "z_p.psarc|");
        let go = || convert_folder(&keys, &from, &to, true, false, &AtomicBool::new(false), &|_| {}).unwrap();
        assert_eq!(go().skipped, 0, "another file's pack");
        made(&format!("{stem} (2).feedpak"), "M_P.PSARC|");
        assert_eq!(go().skipped, 1, "its own pack, whatever the case");
    }

    /// P61: two songs of one run never share a name, in any case (Windows).
    #[test]
    fn names_differing_in_case_dont_collide() {
        let d = tempfile::tempdir().unwrap();
        let mut taken = HashSet::new();
        let (a, _) = place(d.path(), "Band - Go", "a.psarc|", false, &mut taken);
        let (b, _) = place(d.path(), "BAND - GO", "b.psarc|", false, &mut taken);
        assert_eq!(a, d.path().join("Band - Go.feedpak"));
        assert_eq!(b, d.path().join("BAND - GO (2).feedpak"));
    }
}
