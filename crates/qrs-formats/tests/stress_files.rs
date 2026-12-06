//! P54.41 stress: damaged song files never panic. Every synthetic archive and chart is cut short at many points and
//! has bytes scrambled at random (a fixed seed, so a failure repeats), then read the way the app reads a song: open,
//! every part, the lyrics, the light show, the audio's place. Each read must come back Ok or Err, never panic, and
//! never ask for an absurd amount of memory (a damaged count field).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use qrs_formats::package::Package;
use qrs_formats::sng::parse_sng;
use qrs_formats::testutil::*;
use qrs_formats::xml::parse_xml;
use qrs_formats::{song_audio, wem};

/// xorshift64*: a fixed sequence, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Damaged copies of `good`: cut at `cuts` points, and `flips` copies with 1-16 bytes (or a run) scrambled.
fn damaged(good: &[u8], cuts: usize, flips: usize, seed: u64) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![("empty".to_string(), Vec::new())];
    for i in 0..cuts {
        let n = good.len() * i / cuts;
        out.push((format!("cut at {n}"), good[..n].to_vec()));
    }
    let mut r = Rng(seed);
    for i in 0..flips {
        let mut d = good.to_vec();
        if i % 4 == 3 {
            // a run of garbage
            let at = r.below(d.len());
            let len = r.below(256).min(d.len() - at);
            for b in &mut d[at..at + len] {
                *b = r.next() as u8;
            }
        } else {
            for _ in 0..1 + r.below(16) {
                let at = r.below(d.len());
                d[at] = if i % 2 == 0 { r.next() as u8 } else { 0xFF };
            }
        }
        out.push((format!("scrambled #{i}"), d));
    }
    out
}

/// Reads a psarc the way the app does; the error count (fine) or a panic (not).
fn read_psarc(data: Vec<u8>) -> usize {
    let keys = test_keys();
    let mut errors = 0;
    let Ok(mut pkg) = Package::from_psarc_bytes(data, "x.psarc", &keys, None) else {
        return 1;
    };
    let _ = pkg.title();
    let _ = pkg.duration();
    for k in pkg.song_keys() {
        let _ = pkg.load_showlights(&k);
    }
    for info in pkg.arrangements.clone() {
        if pkg.load_info(&info, 1.0).is_err() {
            errors += 1;
        }
        let _ = pkg.load_info(&info, 0.3);
        let _ = pkg.load_ladder(Some(&info.name), 1.0);
    }
    errors += pkg.load_lyrics().is_err() as usize;
    let _ = pkg.audio_files();
    errors += song_audio::wem_location(&mut pkg, false).is_err() as usize;
    errors
}

fn no_panics<F: Fn(Vec<u8>) -> usize>(what: &str, cases: Vec<(String, Vec<u8>)>, read: F) {
    let mut panics = Vec::new();
    let n = cases.len();
    for (name, data) in cases {
        if catch_unwind(AssertUnwindSafe(|| read(data))).is_err() {
            panics.push(name);
        }
    }
    assert!(
        panics.is_empty(),
        "{what}: {} of {n} damaged copies panicked: {panics:?}",
        panics.len()
    );
}

#[test]
fn a_damaged_psarc_never_panics() {
    let plain = demo_psarc(None);
    let enc = demo_psarc(Some(&TEST_PSARC_KEY));
    no_panics("plain psarc", damaged(&plain, 300, 400, 1), read_psarc);
    no_panics("encrypted psarc", damaged(&enc, 300, 400, 2), read_psarc);
}

#[test]
fn a_damaged_chart_never_panics() {
    let sng = demo_sng_plain();
    no_panics("sng", damaged(&sng, 400, 1500, 3), |d| {
        parse_sng(&d).map(|s| s.levels.len()).unwrap_or(1)
    });
    let xml = demo_xml().into_bytes();
    no_panics("xml", damaged(&xml, 300, 600, 4), |d| {
        parse_xml(&d, 1.0).is_err() as usize
    });
}

#[test]
fn garbage_audio_never_panics() {
    let mut riff = b"RIFF\x00\x10\x00\x00WAVEfmt \x10\x00\x00\x00".to_vec();
    riff.extend((0..4000u32).map(|i| (i * 7919 % 251) as u8));
    no_panics("wem", damaged(&riff, 100, 400, 5), |d| {
        wem::parse_wem(&d).is_err() as usize + wem::wem_to_ogg(&d).is_err() as usize
    });
}

#[test]
fn a_damaged_feedpak_never_panics() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/feedpak/extended.feedpak");
    let files = [
        "manifest.yaml",
        "arrangements/lead.json",
        "arrangements/bass.json",
        "lyrics.json",
        "rigs.json",
    ];
    let keys = test_keys();
    let mut panics = Vec::new();
    for f in files {
        let good = std::fs::read(src.join(f)).unwrap();
        for (name, bad) in damaged(&good, 40, 60, 6) {
            let tmp = tempfile::tempdir().unwrap();
            let dst = tmp.path().join("x.feedpak");
            copy_dir(&src, &dst);
            std::fs::write(dst.join(f), &bad).unwrap();
            let r = catch_unwind(AssertUnwindSafe(|| {
                let Ok(mut pkg) = Package::open(&dst, &keys, None) else {
                    return;
                };
                for info in pkg.arrangements.clone() {
                    let _ = pkg.load_info(&info, 1.0);
                    let _ = pkg.load_ladder(Some(&info.name), 1.0);
                }
                let _ = pkg.load_lyrics();
                let _ = song_audio::song_audio(&mut pkg, false);
            }));
            if r.is_err() {
                panics.push(format!("{f} {name}"));
            }
        }
    }
    assert!(panics.is_empty(), "feedpak: {panics:?}");
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

/// Not a test: writes synthetic songs for the stress harnesses (tools/stress/), so no real song is copied.
/// `QRS_STRESS_OUT=DIR cargo test -p qrs-formats --test stress_files write_synthetic_songs -- --ignored`
/// DIR gets keys.json (the test keys), `songs/` with `QRS_STRESS_N` (default 20) one-song psarcs and one 3-song
/// pack, and `damaged/` with cut-short and scrambled copies.
#[test]
#[ignore]
fn write_synthetic_songs() {
    let Some(out) = std::env::var_os("QRS_STRESS_OUT").map(std::path::PathBuf::from) else {
        return;
    };
    let n: usize = std::env::var("QRS_STRESS_N")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    std::fs::create_dir_all(out.join("songs")).unwrap();
    std::fs::create_dir_all(out.join("damaged")).unwrap();
    std::fs::write(out.join("keys.json"), qrs_formats::keys_to_json(&test_keys())).unwrap();
    let song = |i: usize| -> Vec<(String, Vec<u8>)> {
        demo_psarc_files()
            .into_iter()
            .map(|(name, data)| {
                let name = name.replace("demo", &format!("s{i}"));
                let data = if name.starts_with("manifests/") {
                    String::from_utf8(data)
                        .unwrap()
                        .replace("demo", &format!("s{i}"))
                        .replace("Demo Song", &format!("Stress Song {i}"))
                        .replace("\"SongName\":", &format!("\"SongKey\":\"s{i}\",\"SongName\":"))
                        .into_bytes()
                } else {
                    data
                };
                (name, data)
            })
            .collect()
    };
    for i in 0..n {
        let d = qrs_formats::psarc::write_psarc(&song(i), Some(&TEST_PSARC_KEY), 65536, true);
        std::fs::write(out.join("songs").join(format!("stress{i:03}_p.psarc")), d).unwrap();
    }
    let pack: Vec<_> = (1000..1003).flat_map(song).collect();
    let d = qrs_formats::psarc::write_psarc(&pack, Some(&TEST_PSARC_KEY), 65536, true);
    std::fs::write(out.join("songs").join("stresspack_p.psarc"), d).unwrap();
    let good = qrs_formats::psarc::write_psarc(&song(2000), Some(&TEST_PSARC_KEY), 65536, true);
    for (i, (_, bad)) in damaged(&good, 12, 12, 7).into_iter().enumerate() {
        std::fs::write(out.join("damaged").join(format!("damaged{i:02}_p.psarc")), bad).unwrap();
    }
}
