//! Ports of the Python suite's test_sng.py, test_xml.py, test_psarc.py and test_loader_cli.py (package parts),
//! plus feedpak tests on the spec's example packs (MIT, tests/fixtures/feedpak).

use std::io::Write;
use std::path::{Path, PathBuf};

use qrs_formats::keys::Keys;
use qrs_formats::model::{Arrangement, Dna, Techs};
use qrs_formats::package::{Format, Package, load_arrangement};
use qrs_formats::psarc::{Platform, Psarc, to_mac_name, write_psarc};
use qrs_formats::sng::{self, ArrMeta, decrypt_sng, load_sng, parse_sng, sng_to_arrangement};
use qrs_formats::testutil::*;
use qrs_formats::xml::{self, parse_xml};

fn meta(name: &str) -> ArrMeta<'_> {
    ArrMeta {
        name,
        is_bass: false,
        title: "Demo",
        artist: "",
        album: "",
    }
}

fn demo_arrangement() -> Arrangement {
    sng_to_arrangement(&parse_sng(&demo_sng_plain()).unwrap(), &meta("Lead"), 1.0).unwrap()
}

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

// --- SNG -------------------------------------------------------------------------------------------------
#[test]
fn sng_decrypt_roundtrip() {
    let plain = demo_sng_plain();
    assert_eq!(decrypt_sng(&pack_test_sng(&plain), &TEST_SNG_KEY).unwrap(), plain);
}

#[test]
fn sng_inflating_past_its_declared_size_is_refused() {
    // 4 MB of zeros packed, then the (AES-CTR, so XOR-able) length field turned into 1000: the inflate must stop at
    // 1000 bytes rather than build the 4 MB (P54.1, the zip-bomb case)
    let mut data = sng::pack_sng(&vec![0u8; 4 << 20], &TEST_SNG_KEY, &TEST_IV);
    let flip = ((4u32 << 20) ^ 1000).to_le_bytes();
    for (b, f) in data[24..28].iter_mut().zip(flip) {
        *b ^= f;
    }
    let err = decrypt_sng(&data, &TEST_SNG_KEY).unwrap_err().to_string();
    assert!(err.contains("inflates past the 1000 bytes"), "{err}");
    // a header claiming more than MAX_SNG is refused outright
    let mut data = sng::pack_sng(b"tiny", &TEST_SNG_KEY, &TEST_IV);
    let flip = (4u32 ^ (sng::MAX_SNG as u32 + 1)).to_le_bytes();
    for (b, f) in data[24..28].iter_mut().zip(flip) {
        *b ^= f;
    }
    let err = decrypt_sng(&data, &TEST_SNG_KEY).unwrap_err().to_string();
    assert!(err.contains("more than"), "{err}");
}

#[test]
fn a_custom_songs_psarc_is_marked_custom() {
    // the Custom Song Toolkit's marker file makes a psarc's parts custom (P54.13, D440: their technique tags add the
    // chart's own); RS's own songs have none
    let dir = tempfile::tempdir().unwrap();
    let official = dir.path().join("rs_p.psarc");
    std::fs::write(&official, demo_psarc(Some(&TEST_PSARC_KEY))).unwrap();
    let pkg = Package::open(&official, &test_keys(), None).unwrap();
    assert!(!pkg.arrangements.is_empty() && pkg.arrangements.iter().all(|a| !a.custom));
    let mut files = demo_psarc_files();
    files.push(("toolkit.version".into(), b"Toolkit version: 2.9.2.1".to_vec()));
    let custom = dir.path().join("cdlc_p.psarc");
    std::fs::write(&custom, write_psarc(&files, Some(&TEST_PSARC_KEY), 65536, true)).unwrap();
    let pkg = Package::open(&custom, &test_keys(), None).unwrap();
    assert!(!pkg.arrangements.is_empty() && pkg.arrangements.iter().all(|a| a.custom));
}

#[test]
fn psarc_part_gets_the_manifests_cent_offset() {
    // the SNG has no cent offset; the manifest's CentOffset reaches the arrangement (P54.1: the drift warning saw 0)
    let files: Vec<(String, Vec<u8>)> = demo_psarc_files()
        .into_iter()
        .map(|(n, d)| {
            if n.ends_with("demo_lead.json") {
                let mut v: serde_json::Value = serde_json::from_slice(&d).unwrap();
                v["Entries"]["ABC123"]["Attributes"]["CentOffset"] = serde_json::json!(-13.5);
                (n, serde_json::to_vec(&v).unwrap())
            } else {
                (n, d)
            }
        })
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("cents_p.psarc");
    std::fs::write(&song, write_psarc(&files, Some(&TEST_PSARC_KEY), 65536, true)).unwrap();
    let mut pkg = Package::open(&song, &test_keys(), None).unwrap();
    assert_eq!(pkg.load(Some("lead"), 1.0).unwrap().cent_offset, -13.5);
    // a manifest without it: 0
    assert_eq!(pkg.load(Some("bass"), 1.0).unwrap().cent_offset, 0.0);
}

#[test]
fn sng_wrong_key_is_reported() {
    let err = decrypt_sng(&pack_test_sng(&demo_sng_plain()), &[0u8; 32]).unwrap_err();
    assert!(
        err.to_string().contains("wrong SNG key") || err.to_string().contains("size mismatch"),
        "{err}"
    );
}

#[test]
fn sng_missing_key() {
    let err = load_sng(&pack_test_sng(&demo_sng_plain()), &Keys::default(), Platform::Pc).unwrap_err();
    assert!(err.is_key_missing(), "{err}");
}

#[test]
fn plain_sng_needs_no_key() {
    let s = load_sng(&demo_sng_plain(), &Keys::default(), Platform::Pc).unwrap();
    assert!((s.metadata.song_length - 6.5).abs() < 1e-6);
}

#[test]
fn sng_structure() {
    let s = parse_sng(&demo_sng_plain()).unwrap();
    assert_eq!((s.beats.len(), s.phrases.len(), s.levels.len()), (14, 3, 2));
    assert_eq!(
        s.chord_templates
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["E5", "G"]
    );
    assert_eq!(s.metadata.tuning, vec![-2, 0, 0, 0, 0, 0]);
    assert_eq!(s.metadata.capo, 0); // -1 in the file means no capo
    assert_eq!(
        s.sections.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        ["riff", "noguitar"]
    );
}

#[test]
fn sng_vocal_symbol_sections_are_skipped() {
    let mut spec = demo_spec();
    spec.vocals = 3;
    let s = parse_sng(&build_sng_plain(&spec)).unwrap();
    assert_eq!(s.vocals.len(), 3);
    assert_eq!(s.phrase_iterations.len(), 3); // parsing stayed aligned after the symbol sections
}

#[test]
fn sng_truncated_data_raises() {
    let p = demo_sng_plain();
    assert!(parse_sng(&p[..p.len() - 20]).is_err());
}

#[test]
fn sng_full_difficulty_selection() {
    let arr = demo_arrangement();
    let times: Vec<f64> = arr.events().iter().map(|e| e.time()).collect();
    let want = [1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 5.5];
    assert_eq!(times.len(), want.len());
    assert!(times.iter().zip(want).all(|(a, b)| approx(*a, b)), "{times:?}");
    assert!(arr.notes.iter().all(|n| n.fret != 99));
    let last = arr.notes.last().unwrap();
    assert!(last.fret == 12 && last.has(Techs::HARMONIC));
}

#[test]
fn sng_mastery_zero_uses_level_zero() {
    let s = parse_sng(&demo_sng_plain()).unwrap();
    let arr = sng_to_arrangement(&s, &meta("Lead"), 0.0).unwrap();
    // level 0 of the riff phrase holds only the first note; END keeps its harmonic
    let frets: Vec<i32> = arr.notes.iter().map(|n| n.fret).collect();
    assert_eq!(frets, vec![3, 12]);
    assert!(arr.has_levels);
}

#[test]
fn sng_techniques_and_chords() {
    let arr = demo_arrangement();
    let at = |t: f64| arr.notes.iter().find(|n| approx(n.time, t)).unwrap();
    assert!(at(1.25).has(Techs::HAMMER_ON));
    assert!(at(3.5).has(Techs::PULL_OFF));
    let bend = at(2.0);
    assert!(bend.has(Techs::BEND) && approx(bend.bend, 1.0) && (bend.sustain - 0.4).abs() < 1e-6);
    assert_eq!(bend.bend_curve.len(), 2);
    assert!(at(2.5).slide_to == 7 && at(2.5).has(Techs::SLIDE));
    assert!(at(3.0).has(Techs::FRET_HAND_MUTE)); // single-note mute uses bit 0x20000
    let (e5, g) = (&arr.chords[0], &arr.chords[1]);
    assert_eq!(e5.name, "E5");
    assert_eq!(
        e5.notes.iter().map(|n| (n.string, n.fret)).collect::<Vec<_>>(),
        vec![(0, 0), (1, 2), (2, 2)]
    );
    assert!(e5.techniques.has(Techs::PALM_MUTE) && e5.notes.iter().all(|n| n.has(Techs::PALM_MUTE)));
    assert!(e5.notes[2].has(Techs::VIBRATO) && !e5.notes[0].has(Techs::VIBRATO));
    assert!(g.name == "G" && g.notes.len() == 6);
    assert!(g.notes.iter().all(|n| n.has(Techs::FRET_HAND_MUTE))); // chord mute uses bit 0x8
    assert_eq!(g.frets, vec![3, 2, 0, 0, 0, 3]);
}

#[test]
fn sng_metadata_and_beats() {
    let arr = demo_arrangement();
    assert_eq!(arr.tuning_name(), "Drop D");
    assert!(approx(arr.song_length, 6.5));
    assert_eq!(
        arr.beats[..5].iter().map(|b| b.measure).collect::<Vec<_>>(),
        vec![1, -1, -1, -1, 2]
    );
}

// --- XML -------------------------------------------------------------------------------------------------
type Sig = (
    Vec<(String, i32, i32, Vec<&'static str>, i32, String, String)>,
    Vec<(
        String,
        String,
        Vec<&'static str>,
        Vec<(i32, i32, Vec<&'static str>)>,
    )>,
);

fn signature(arr: &Arrangement) -> Sig {
    let notes = arr
        .notes
        .iter()
        .map(|n| {
            (
                format!("{:.3}", n.time),
                n.string,
                n.fret,
                n.techniques.names(),
                n.slide_to,
                format!("{:.2}", n.bend),
                format!("{:.3}", n.sustain),
            )
        })
        .collect();
    let chords = arr
        .chords
        .iter()
        .map(|c| {
            (
                format!("{:.3}", c.time),
                c.name.clone(),
                c.techniques.names(),
                c.notes
                    .iter()
                    .map(|n| (n.string, n.fret, n.techniques.names()))
                    .collect(),
            )
        })
        .collect();
    (notes, chords)
}

#[test]
fn xml_matches_sng_for_the_same_chart() {
    let x = parse_xml(demo_xml().as_bytes(), 1.0).unwrap();
    let s = demo_arrangement();
    assert_eq!(signature(&x), signature(&s));
    assert_eq!(x.beats.len(), s.beats.len());
    for (a, b) in x.beats.iter().zip(&s.beats) {
        assert!(approx(a.time, b.time) && a.measure == b.measure);
    }
}

#[test]
fn xml_metadata() {
    let arr = parse_xml(demo_xml().as_bytes(), 1.0).unwrap();
    assert_eq!(
        (
            arr.title.as_str(),
            arr.artist.as_str(),
            arr.album.as_str(),
            arr.name.as_str()
        ),
        ("Demo Song", "Test Band", "Fixtures", "Lead")
    );
    assert_eq!(arr.tuning, vec![-2, 0, 0, 0, 0, 0]);
    assert_eq!(arr.tuning_name(), "Drop D");
    assert_eq!(
        arr.sections.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        ["riff", "noguitar"]
    );
    assert!(approx(arr.sections[0].end, 5.0));
}

#[test]
fn xml_chord_without_chord_notes_uses_template() {
    let g = parse_xml(demo_xml().as_bytes(), 1.0).unwrap().chords[1].clone();
    assert_eq!(
        g.notes.iter().map(|n| n.fret).collect::<Vec<_>>(),
        vec![3, 2, 0, 0, 0, 3]
    );
    assert!(g.notes.iter().all(|n| n.has(Techs::FRET_HAND_MUTE)));
}

#[test]
fn xml_rejects_vocals_and_garbage() {
    assert!(
        parse_xml(b"<vocals count='0'/>", 1.0)
            .unwrap_err()
            .to_string()
            .contains("vocals")
    );
    assert!(
        parse_xml(b"<song>", 1.0)
            .unwrap_err()
            .to_string()
            .contains("invalid XML")
    );
    assert!(
        parse_xml(b"<html/>", 1.0)
            .unwrap_err()
            .to_string()
            .contains("not an RS")
    );
}

// --- PSARC -----------------------------------------------------------------------------------------------
fn files() -> Vec<(String, Vec<u8>)> {
    let noise: Vec<u8> = (0..3000u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 7) as u8)
        .collect();
    vec![
        ("songs/bin/generic/a_lead.sng".into(), b"sng data ".repeat(100)),
        (
            "manifests/songs_dlc_a/a_lead.json".into(),
            b"{\"Entries\": {}}".to_vec(),
        ),
        ("audio/windows/1.wem".into(), noise),
    ]
}

#[test]
fn psarc_raw_full_blocks_use_zero_size_marker() {
    let raw: Vec<u8> = (0..(65536 * 2 + 10) as u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 11) as u8)
        .collect();
    let mut a = Psarc::from_bytes(
        write_psarc(&[("r.wem".into(), raw.clone())], None, 65536, true),
        None,
    )
    .unwrap();
    assert_eq!(a.read("r.wem").unwrap(), raw);
}

#[test]
fn psarc_raw_block_that_looks_like_zlib_falls_back_to_raw() {
    let mut data = vec![0x78, 0xda];
    data.extend((0..500u32).map(|i| (i.wrapping_mul(2654435761) >> 9) as u8));
    let mut a = Psarc::from_bytes(
        write_psarc(&[("odd.wem".into(), data.clone())], None, 65536, false),
        None,
    )
    .unwrap();
    assert_eq!(a.read("odd.wem").unwrap(), data);
}

#[test]
fn psarc_find_is_case_insensitive_glob() {
    let a = Psarc::from_bytes(write_psarc(&files(), None, 65536, true), None).unwrap();
    assert_eq!(
        a.find("SONGS/bin/*.sng")
            .iter()
            .map(|e| e.name.as_str())
            .collect::<Vec<_>>(),
        ["songs/bin/generic/a_lead.sng"]
    );
    assert_eq!(a.get("AUDIO/WINDOWS/1.WEM").unwrap().name, "audio/windows/1.wem");
    assert!(a.get("nope").is_err());
}

#[test]
fn psarc_extract_and_path_traversal_is_contained() {
    let dir = tempfile::tempdir().unwrap();
    let mut fs = files();
    fs.push(("../../evil.txt".into(), b"x".to_vec()));
    fs.push(("/abs/thing.txt".into(), b"y".to_vec()));
    let mut a = Psarc::from_bytes(write_psarc(&fs, None, 65536, true), None).unwrap();
    let written = a.extract(dir.path(), None).unwrap();
    assert_eq!(written.len(), fs.len());
    for p in &written {
        assert!(p.starts_with(dir.path()));
    }
    assert_eq!(std::fs::read(dir.path().join("evil.txt")).unwrap(), b"x");
    let w = a.extract(&dir.path().join("m"), Some("manifests/*")).unwrap();
    assert_eq!(w.len(), 1);
}

// --- packages --------------------------------------------------------------------------------------------
fn write_tmp(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, data).unwrap();
    p
}

#[test]
fn package_discovers_instrument_arrangements() {
    let dir = tempfile::tempdir().unwrap();
    let song = write_tmp(dir.path(), "demo_p.psarc", &demo_psarc(Some(&TEST_PSARC_KEY)));
    let mut pkg = Package::open(&song, &test_keys(), None).unwrap();
    assert_eq!(pkg.format(), Format::Psarc);
    let got: Vec<(&str, &str, bool)> = pkg
        .arrangements
        .iter()
        .map(|a| (a.key.as_str(), a.name.as_str(), a.is_bass))
        .collect();
    assert_eq!(got, vec![("lead", "Lead", false), ("bass", "Bass", true)]);
    assert_eq!(
        pkg.arrangements[0].chart.describe(),
        "songs/bin/generic/demo_lead.sng"
    );
    assert_eq!(pkg.audio_files()[0].0, "audio/windows/111.wem");
    assert_eq!(pkg.find(Some("2")).unwrap().key, "bass");
    assert_eq!(pkg.find(Some("BA")).unwrap().key, "bass");
    assert_eq!(pkg.find(None).unwrap().key, "lead");
    assert!(
        pkg.find(Some("drums"))
            .unwrap_err()
            .to_string()
            .contains("available: lead, bass")
    );
}

#[test]
fn load_from_package() {
    let dir = tempfile::tempdir().unwrap();
    let song = write_tmp(dir.path(), "demo_p.psarc", &demo_psarc(Some(&TEST_PSARC_KEY)));
    let arr = load_arrangement(&song, Some("bass"), &test_keys()).unwrap();
    assert_eq!(
        (
            arr.title.as_str(),
            arr.artist.as_str(),
            arr.name.as_str(),
            arr.is_bass
        ),
        ("Demo Song", "Test Band", "Bass", true)
    );
    // The fixture's "bass" reuses the guitar chart, whose G chord uses all six strings.
    assert_eq!(arr.string_names(), vec!["D", "A", "D", "G", "B", "E"]);
    assert_eq!(arr.events().len(), 9);
}

#[test]
fn load_loose_files() {
    let dir = tempfile::tempdir().unwrap();
    let sngp = write_tmp(dir.path(), "demo_lead.sng", &pack_test_sng(&demo_sng_plain()));
    let xmlp = write_tmp(dir.path(), "demo_lead.xml", demo_xml().as_bytes());
    assert_eq!(load_arrangement(&sngp, None, &test_keys()).unwrap().name, "Lead");
    assert_eq!(
        load_arrangement(&xmlp, None, &Keys::default()).unwrap().title,
        "Demo Song"
    );
    assert!(
        load_arrangement(&sngp, None, &Keys::default())
            .unwrap_err()
            .is_key_missing()
    );
    assert!(
        load_arrangement(&dir.path().join("x.mp3"), None, &Keys::default())
            .unwrap_err()
            .to_string()
            .contains("unsupported file type")
    );
}

#[test]
fn json_export_shape() {
    let dir = tempfile::tempdir().unwrap();
    let song = write_tmp(dir.path(), "demo_p.psarc", &demo_psarc(Some(&TEST_PSARC_KEY)));
    let arr = load_arrangement(&song, None, &test_keys()).unwrap();
    let v = arr.to_json();
    assert_eq!(v["arrangement"], "Lead");
    assert_eq!(v["notes"].as_array().unwrap().len(), 7);
    assert_eq!(v["chords"].as_array().unwrap().len(), 2);
    assert_eq!(v["tuning"]["name"], "Drop D");
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        [
            "title",
            "artist",
            "album",
            "arrangement",
            "source",
            "is_bass",
            "tuning",
            "capo",
            "song_length",
            "beats",
            "sections",
            "notes",
            "chords"
        ]
    );
}

#[test]
fn mac_package_reads_like_pc() {
    let mac_key: [u8; 32] = core::array::from_fn(|i| 200u8.wrapping_add(i as u8));
    let files: Vec<(String, Vec<u8>)> = demo_psarc_files()
        .into_iter()
        .map(|(n, d)| {
            let d = if n.ends_with(".sng") {
                sng::pack_sng(&demo_sng_plain(), &mac_key, &TEST_IV)
            } else {
                d
            };
            (to_mac_name(&n), d)
        })
        .collect();
    let keys = Keys {
        sng_mac: Some(mac_key),
        ..test_keys()
    };
    let mut pkg = Package::from_psarc_bytes(
        write_psarc(&files, Some(&TEST_PSARC_KEY), 65536, true),
        "demo_m.psarc",
        &keys,
        None,
    )
    .unwrap();
    assert_eq!(pkg.platform(), Platform::Mac);
    assert_eq!(pkg.load(Some("lead"), 1.0).unwrap().events().len(), 9);
    // without the Mac key: a clear message
    let mut pkg2 = Package::from_psarc_bytes(
        write_psarc(&files, Some(&TEST_PSARC_KEY), 65536, true),
        "demo_m.psarc",
        &test_keys(),
        None,
    )
    .unwrap();
    let err = pkg2.load(None, 1.0).unwrap_err().to_string();
    assert!(err.contains("Mac") || err.contains("decryption"), "{err}");
}

#[test]
fn multi_song_pack_filters_by_song_key() {
    let sng = pack_test_sng(&demo_sng_plain());
    let manifest = |song_key: &str, name: &str| -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({"Entries": {"x": {"Attributes": {
            "ArrangementName": name, "SongName": song_key, "SongKey": song_key, "SongYear": 1999,
            "SongAsset": format!("urn:application:musicgame-song:{}_{}", song_key.to_lowercase(), name.to_lowercase())
        }}}})).unwrap()
    };
    let files = vec![
        ("songs/bin/generic/aaa_lead.sng".to_string(), sng.clone()),
        ("songs/bin/generic/bbb_lead.sng".to_string(), sng),
        (
            "manifests/songs/aaa_lead.json".to_string(),
            manifest("AAA", "Lead"),
        ),
        (
            "manifests/songs/bbb_lead.json".to_string(),
            manifest("BBB", "Lead"),
        ),
    ];
    let bytes = write_psarc(&files, Some(&TEST_PSARC_KEY), 65536, true);
    let pkg = Package::from_psarc_bytes(bytes.clone(), "songs.psarc", &test_keys(), None).unwrap();
    assert_eq!(pkg.song_keys(), vec!["AAA", "BBB"]);
    let sub = Package::from_psarc_bytes(bytes.clone(), "songs.psarc", &test_keys(), Some("bbb")).unwrap();
    assert_eq!(sub.arrangements.len(), 1);
    assert_eq!(sub.title(), "BBB");
    assert_eq!(sub.year(), 1999);
    // P54.39f (D635): a song picked from the pack opened once is the song opened by its key
    let mut once = Package::from_psarc_bytes(bytes.clone(), "songs.psarc", &test_keys(), None).unwrap();
    for k in ["AAA", "BBB"] {
        let by_key = Package::from_psarc_bytes(bytes.clone(), "songs.psarc", &test_keys(), Some(k)).unwrap();
        once.select_song(k);
        assert_eq!(once.song_key, by_key.song_key);
        assert_eq!(
            format!("{:?}", once.arrangements),
            format!("{:?}", by_key.arrangements)
        );
        assert_eq!((once.title(), once.year()), (by_key.title(), by_key.year()));
        let chart = once.load(None, 1.0).unwrap();
        assert!(!chart.notes.is_empty());
    }
}

// --- feedpak ---------------------------------------------------------------------------------------------
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/feedpak")
}

#[test]
fn feedpak_minimal_folder() {
    let mut pkg = Package::open(fixtures().join("minimal.feedpak"), &Keys::default(), None).unwrap();
    assert_eq!(pkg.format(), Format::Feedpak);
    assert_eq!(
        (pkg.title(), pkg.artist()),
        ("Untitled Demo".to_string(), "Example Artist".to_string())
    );
    let arr = pkg.load(None, 1.0).unwrap();
    assert_eq!(arr.notes.len(), 4);
    assert!(arr.notes[2].has(Techs::HAMMER_ON));
    assert!(arr.notes[3].has(Techs::BEND) && approx(arr.notes[3].bend, 1.0));
    assert!(!arr.has_levels);
    assert_eq!(arr.source, "feedpak");
    let fp = pkg.feedpak().unwrap();
    assert_eq!(fp.song_stem().as_deref(), Some("stems/full.ogg"));
}

#[test]
fn feedpak_extended_folder() {
    let mut pkg = Package::open(fixtures().join("extended.feedpak"), &Keys::default(), None).unwrap();
    // keys (notation only) and the drum parts are not fretted charts
    let keys: Vec<&str> = pkg.arrangements.iter().map(|a| a.key.as_str()).collect();
    assert_eq!(keys, vec!["lead", "bass"]);
    assert!(pkg.arrangements[1].is_bass);
    let lead = pkg.load(Some("lead"), 1.0).unwrap();
    assert!(
        !lead.beats.is_empty() && !lead.sections.is_empty(),
        "song_timeline.json gives beats and sections"
    );
    let lyrics = pkg.load_lyrics().unwrap();
    assert_eq!(lyrics.len(), 2);
    assert_eq!(pkg.year(), 2026);
    let fp = pkg.feedpak().unwrap();
    assert!(fp.cover_bytes().is_some());
}

fn zip_dir(src: &Path, dst: &Path, top: Option<&str>) {
    let f = std::fs::File::create(dst).unwrap();
    let mut z = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default();
    let mut stack = vec![src.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(src).unwrap().to_string_lossy().replace('\\', "/");
                let name = match top {
                    Some(t) => format!("{t}/{rel}"),
                    None => rel,
                };
                z.start_file(name, opts).unwrap();
                z.write_all(&std::fs::read(&p).unwrap()).unwrap();
            }
        }
    }
    z.finish().unwrap();
}

#[test]
fn feedpak_member_inflating_past_its_declared_size_is_refused() {
    // a pack whose big.bin holds 4 MB of zeros but whose headers say 1000 bytes: the read stops at 1000 + 1 (P54.1)
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    copy_dir(&fixtures().join("minimal.feedpak"), &src);
    std::fs::write(src.join("big.bin"), vec![0u8; 4 << 20]).unwrap();
    let z = dir.path().join("bomb.feedpak");
    zip_dir(&src, &z, None);
    let mut bytes = std::fs::read(&z).unwrap();
    let mut patched = 0;
    for i in 0..bytes.len().saturating_sub(64) {
        let (sig, name_at, size_at) = match &bytes[i..i + 4] {
            b"PK\x03\x04" => (true, 30, 22),
            b"PK\x01\x02" => (true, 46, 24),
            _ => (false, 0, 0),
        };
        if sig && bytes[i + name_at..].starts_with(b"big.bin") {
            bytes[i + size_at..i + size_at + 4].copy_from_slice(&1000u32.to_le_bytes());
            patched += 1;
        }
    }
    assert_eq!(patched, 2);
    std::fs::write(&z, bytes).unwrap();
    let mut fp = qrs_formats::feedpak::FeedpakPackage::open(&z).unwrap();
    assert!(fp.read("big.bin").is_err());
    // the honest members still read
    assert!(!fp.read("manifest.yaml").unwrap().is_empty());
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for e in std::fs::read_dir(src).unwrap() {
        let p = e.unwrap().path();
        let to = dst.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &to);
        } else {
            std::fs::copy(&p, &to).unwrap();
        }
    }
}

#[test]
fn feedpak_zip_and_zip_with_top_folder() {
    let dir = tempfile::tempdir().unwrap();
    for top in [None, Some("song.feedpak")] {
        let z = dir.path().join(format!("x{}.feedpak", top.is_some() as u8));
        zip_dir(&fixtures().join("extended.feedpak"), &z, top);
        let mut pkg = Package::open(&z, &Keys::default(), None).unwrap();
        assert_eq!(pkg.load(Some("bass"), 1.0).unwrap().name, "Bass");
        assert!(pkg.feedpak().unwrap().cover_bytes().is_some());
    }
}

#[test]
fn feedpak_jsonc_ladder_and_unsafe_paths() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("t.feedpak");
    std::fs::create_dir_all(root.join("arrangements")).unwrap();
    std::fs::write(
        root.join("manifest.yaml"),
        "title: T\nartist: A\nduration: 10\narrangements:\n  - id: lead\n    name: Lead\n    file: arrangements/lead.jsonc\n  - id: evil\n    name: Evil\n    file: ../evil.json\nstems:\n  - id: full\n    file: stems/full.ogg\n",
    )
    .unwrap();
    std::fs::write(
        root.join("arrangements/lead.jsonc"),
        r#"{ // a comment
          "notes": [{"t": 1.0, "s": 0, "f": 5}, {"t": 2.0, "s": 0, "f": 7}],
          /* the ladder */
          "phrases": [{"start_time": 0, "end_time": 10, "max_difficulty": 2, "levels": [
             {"difficulty": 0, "notes": [{"t": 1.0, "s": 0, "f": 5}]},
             {"difficulty": 2, "notes": [{"t": 1.0, "s": 0, "f": 5}, {"t": 2.0, "s": 0, "f": 7}]}]}]
        }"#,
    )
    .unwrap();
    let mut pkg = Package::open(&root, &Keys::default(), None).unwrap();
    assert_eq!(pkg.arrangements.len(), 1, "the unsafe part is skipped");
    assert_eq!(pkg.feedpak_ref().unwrap().problems.len(), 1);
    let full = pkg.load(None, 1.0).unwrap();
    assert_eq!(full.notes.len(), 2);
    assert!(full.has_levels);
    let easy = pkg.load(None, 0.2).unwrap(); // round(0.2 * 2) = 0 -> level 0
    assert_eq!(easy.notes.len(), 1);
    let mid = pkg.load(None, 0.75).unwrap(); // round(1.5) = 2 (half to even) -> level 2
    assert_eq!(mid.notes.len(), 2);
    // no stem file on disk: no song stem
    assert!(pkg.feedpak().unwrap().song_stem().is_none());
}

// --- high-density chords and the highway's density (for the 3D highway) ---------------------------------------
#[test]
fn high_density_chords_from_sng_and_xml() {
    // the demo's G chord marked as a repeat
    let mut spec = demo_spec();
    let g = spec.levels[1].1.iter_mut().find(|n| n.chord_id == 1).unwrap();
    g.mask |= sng::MASK_HIGH_DENSITY;
    let arr = sng_to_arrangement(&parse_sng(&build_sng_plain(&spec)).unwrap(), &meta("Lead"), 1.0).unwrap();
    assert_eq!(
        arr.chords.iter().map(|c| c.high_density).collect::<Vec<_>>(),
        vec![false, true]
    );
    assert_eq!(arr.chords[1].to_json()["high_density"], true);
    assert!(arr.chords[0].to_json().get("high_density").is_none());
    let xml = demo_xml().replace(
        r#"<chord time="4.000" chordId="1" fretHandMute="1" />"#,
        r#"<chord time="4.000" chordId="1" fretHandMute="1" highDensity="1" />"#,
    );
    let arr = parse_xml(xml.as_bytes(), 1.0).unwrap();
    assert!(!arr.chords[0].high_density && arr.chords[1].high_density);
}

#[test]
fn visual_density_from_the_manifest_and_rs_ladder() {
    let dir = tempfile::tempdir().unwrap();
    let song = write_tmp(dir.path(), "demo_p.psarc", &demo_psarc(Some(&TEST_PSARC_KEY)));
    let arr = load_arrangement(&song, Some("lead"), &test_keys()).unwrap();
    assert_eq!(arr.visual_density, vec![5.0, 2.0]);
    assert_eq!(
        (arr.visual_density_at(0.0), arr.visual_density_at(1.0)),
        (5.0, 2.0)
    );
    // none given: RS's ladder, 5.0 at the easiest down to 1.3 at full difficulty
    let plain = Arrangement::new("Lead");
    assert_eq!(
        (plain.visual_density_at(0.0), plain.visual_density_at(1.0)),
        (5.0, 1.3)
    );
    let mid = plain.visual_density_at(0.5);
    assert!(mid > 2.4 && mid < 2.7, "{mid}"); // 5 * (1.3 / 5) ^ 0.5 = 2.55
}

#[test]
fn phrase_starts_from_sng_and_xml() {
    // the demo chart's three phrase iterations: COUNT at 0, riff at 1, END at 5
    assert_eq!(demo_arrangement().phrases, vec![0.0, 1.0, 5.0]);
    assert_eq!(
        parse_xml(demo_xml().as_bytes(), 1.0).unwrap().phrases,
        vec![0.0, 1.0, 5.0]
    );
}

// --- the difficulty ladder, phrase by phrase (P54.28) -----------------------------------------------------------
/// The SNG's ladder: each phrase iteration at each of its levels, RS's hero levels, the linked phrases; a chart
/// stitched from a level per phrase is the chart the loader builds for that mastery.
#[test]
fn sng_ladder_hero_levels_and_linked_phrases() {
    let chart = parse_sng(&demo_sng_plain()).unwrap();
    assert_eq!(chart.phrase_iterations[1].hero, [0, 1, 1]);
    assert_eq!(
        chart.linked,
        vec![sng::SngLinked {
            level_break: -1,
            phrases: vec![0, 1]
        }]
    );
    let ladder = sng::sng_ladder(&chart).unwrap().expect("the demo has two levels");
    assert_eq!(ladder.phrases.len(), 3);
    let riff = &ladder.phrases[1];
    assert_eq!((riff.name.as_str(), riff.phrase, riff.top), ("riff", 1, 1));
    assert_eq!((riff.start, riff.end), (1.0, 5.0));
    assert_eq!(riff.hero, [0, 1, 1]);
    assert_eq!(riff.levels.len(), 2);
    assert_eq!(riff.levels[0].count(), 1, "the easy riff is its first note");
    assert!(riff.levels[1].count() > 3);
    // COUNT and the riff are linked in the demo; END is its own group
    assert_eq!(
        ladder.phrases.iter().map(|p| p.group).collect::<Vec<_>>(),
        [0, 0, 1]
    );
    // END has one level: the stray note of level 1 inside it never shows
    assert_eq!((ladder.phrases[2].top, ladder.phrases[2].levels.len()), (0, 1));
    assert_eq!(ladder.phrases[2].levels[0].notes[0].fret, 12);
    for m in [0.0, 1.0] {
        let want = sng_to_arrangement(&chart, &meta("Lead"), m).unwrap();
        let got = ladder.arrangement(&want, &ladder.levels_at(m));
        assert_eq!(got.notes, want.notes, "mastery {m}");
        assert_eq!(got.chords, want.chords, "mastery {m}");
        assert_eq!(got.anchors, want.anchors, "mastery {m}");
        assert_eq!(got.handshapes, want.handshapes, "mastery {m}");
    }
    // one level, or no phrase iterations: no ladder
    let mut one = demo_spec();
    one.levels.truncate(1);
    assert!(
        sng::sng_ladder(&parse_sng(&build_sng_plain(&one)).unwrap())
            .unwrap()
            .is_none()
    );
}

/// Round-3 E1: a hostile `max_difficulty` (i32::MAX) in an SNG, an XML or a feedpak neither hangs nor asks for a
/// huge allocation: the ladder stops at `MAX_LEVEL` and the loaders pick the hardest level there is.
#[test]
fn a_hostile_max_difficulty_is_capped_in_every_reader() {
    use qrs_formats::ladder::MAX_LEVEL;
    let t0 = std::time::Instant::now();
    // SNG
    let mut spec = demo_spec();
    spec.phrases[1].0 = i32::MAX;
    let chart = parse_sng(&build_sng_plain(&spec)).unwrap();
    let full = sng_to_arrangement(&chart, &meta("Lead"), 1.0).unwrap();
    let demo = sng_to_arrangement(&parse_sng(&demo_sng_plain()).unwrap(), &meta("Lead"), 1.0).unwrap();
    assert_eq!(full.notes, demo.notes, "the hardest level there is");
    let ladder = sng::sng_ladder(&chart).unwrap().unwrap();
    assert_eq!(ladder.phrases[1].top, MAX_LEVEL);
    assert_eq!(ladder.phrases[1].levels.len(), MAX_LEVEL as usize + 1);
    assert_eq!(
        ladder.phrases[1].levels[MAX_LEVEL as usize],
        ladder.phrases[1].levels[1]
    );
    // XML
    let xml = demo_xml().replace(r#"maxDifficulty="1""#, r#"maxDifficulty="2147483647""#);
    let (full, ladder) = xml::parse_xml_ladder(xml.as_bytes(), 1.0).unwrap();
    assert_eq!(full.notes, parse_xml(demo_xml().as_bytes(), 1.0).unwrap().notes);
    let ladder = ladder.unwrap();
    assert_eq!(ladder.phrases[1].top, MAX_LEVEL);
    assert_eq!(ladder.phrases[1].levels.len(), MAX_LEVEL as usize + 1);
    // feedpak (a value past i64 too: it reads as the default and is still capped)
    let dir = tempfile::tempdir().unwrap();
    for max in ["2147483647", "9223372036854775807", "1e300"] {
        let root = dir.path().join(format!("p{}.feedpak", max.len()));
        std::fs::create_dir_all(root.join("arrangements")).unwrap();
        std::fs::write(
            root.join("manifest.yaml"),
            "title: T\nartist: A\nduration: 12\narrangements:\n  - id: lead\n    name: Lead\n    file: arrangements/lead.json\n",
        )
        .unwrap();
        std::fs::write(
            root.join("arrangements/lead.json"),
            format!(
                r#"{{"notes": [{{"t": 0.0, "s": 0, "f": 5}}, {{"t": 1.0, "s": 0, "f": 7}}],
                  "phrases": [{{"start_time": 0.0, "end_time": 4.0, "max_difficulty": {max}, "levels": [
                   {{"difficulty": 0, "notes": [{{"t": 0.0, "s": 0, "f": 5}}]}},
                   {{"difficulty": 1, "notes": [{{"t": 0.0, "s": 0, "f": 5}}, {{"t": 1.0, "s": 0, "f": 7}}]}}]}}]}}"#
            ),
        )
        .unwrap();
        let mut pkg = Package::open(&root, &Keys::default(), None).unwrap();
        let (_, ladder) = pkg.load_ladder(None, 1.0).unwrap();
        if let Some(l) = ladder {
            assert!(l.phrases[0].top <= MAX_LEVEL, "{max}");
            assert!(l.phrases[0].levels.len() <= MAX_LEVEL as usize + 1, "{max}");
        }
        assert!(pkg.load(None, 1.0).is_ok());
    }
    assert!(t0.elapsed().as_secs() < 20, "no counting to i32::MAX");
}

/// The XML's ladder: the same chart as the SNG's, hero levels and linked phrases from their elements.
#[test]
fn xml_ladder_matches_the_loader_and_reads_hero_levels() {
    let xml = demo_xml()
        .replace(
            r#"<phraseIteration time="1.000" phraseId="1" />"#,
            r#"<phraseIteration time="1.000" phraseId="1"><heroLevels count="3">
               <heroLevel difficulty="0" hero="1" /><heroLevel difficulty="1" hero="2" />
               <heroLevel difficulty="1" hero="3" /></heroLevels></phraseIteration>"#,
        )
        .replace(
            "<chordTemplates",
            r#"<newLinkedDiffs count="1"><newLinkedDiff levelBreak="-1" ratio="1.000" phraseCount="2">
               <nld_phrase id="1" /><nld_phrase id="2" /></newLinkedDiff></newLinkedDiffs>
  <chordTemplates"#,
        );
    let (full, ladder) = xml::parse_xml_ladder(xml.as_bytes(), 1.0).unwrap();
    let ladder = ladder.expect("two levels");
    assert_eq!(ladder.phrases.len(), 3);
    assert_eq!(ladder.phrases[1].hero, [0, 1, 1]);
    assert_eq!(ladder.phrases[1].name, "riff");
    assert_eq!(
        ladder.phrases.iter().map(|p| p.group).collect::<Vec<_>>(),
        [0, 1, 1],
        "the riff and END linked"
    );
    assert_eq!(
        ladder.phrases[2].end, 6.5,
        "the last iteration runs to the song's end"
    );
    for m in [0.0, 1.0] {
        let want = parse_xml(xml.as_bytes(), m).unwrap();
        let got = ladder.arrangement(&full, &ladder.levels_at(m));
        assert_eq!(got.notes, want.notes, "mastery {m}");
        assert_eq!(got.chords, want.chords, "mastery {m}");
    }
    // (round-3 E5) a level break under the riff's top: no group, the phrases marked as linked up to it
    let broken = xml.replace(r#"levelBreak="-1""#, r#"levelBreak="0""#);
    let (_, l) = xml::parse_xml_ladder(broken.as_bytes(), 1.0).unwrap();
    let l = l.unwrap();
    assert_eq!(l.groups(), 3);
    assert_eq!(
        l.phrases.iter().map(|p| p.link).collect::<Vec<_>>(),
        [None, Some((0, 0)), Some((0, 0))]
    );
    // without the elements: hero levels fall back to thirds, every phrase its own group
    let (_, plain) = xml::parse_xml_ladder(demo_xml().as_bytes(), 1.0).unwrap();
    let plain = plain.unwrap();
    assert_eq!(plain.phrases[1].hero, [0, 1, 1]);
    assert_eq!(plain.groups(), 3);
    assert!(parse_xml(demo_xml().as_bytes(), 1.0).is_ok());
}

/// A feedpak's ladder: from `phrases[].levels`; the converter's `rocksmith.dd` says which phrase each iteration is,
/// its hero levels and the links. A pack from before it still gives a ladder: iterations with the same notes are
/// one phrase.
#[test]
fn feedpak_ladder_with_and_without_the_dd_extension() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, own: &str| -> PathBuf {
        let root = dir.path().join(name);
        std::fs::create_dir_all(root.join("arrangements")).unwrap();
        std::fs::write(
            root.join("manifest.yaml"),
            "title: T\nartist: A\nduration: 12\narrangements:\n  - id: lead\n    name: Lead\n    file: arrangements/lead.json\n",
        )
        .unwrap();
        let riff = |t: f64| {
            format!(
                r#"{{"start_time": {t}, "end_time": {e}, "max_difficulty": 2, "levels": [
                 {{"difficulty": 0, "notes": [{{"t": {t}, "s": 0, "f": 5}}], "anchors": [{{"time": {t}, "fret": 5, "width": 4}}]}},
                 {{"difficulty": 2, "notes": [{{"t": {t}, "s": 0, "f": 5}}, {{"t": {u}, "s": 0, "f": 7}}],
                  "anchors": [{{"time": {t}, "fret": 5, "width": 4}}]}}]}}"#,
                e = t + 4.0,
                u = t + 1.0
            )
        };
        std::fs::write(
            root.join("arrangements/lead.json"),
            format!(
                r#"{{"notes": [{{"t": 0.0, "s": 0, "f": 5}}, {{"t": 1.0, "s": 0, "f": 7}}, {{"t": 4.0, "s": 1, "f": 3}},
                    {{"t": 8.0, "s": 0, "f": 5}}, {{"t": 9.0, "s": 0, "f": 7}}],
                  "anchors": [{{"time": 0.0, "fret": 5, "width": 4}}, {{"time": 8.0, "fret": 5, "width": 4}}],
                  "phrases": [{a}, {{"start_time": 4.0, "end_time": 8.0, "max_difficulty": 0, "levels": [
                     {{"difficulty": 0, "notes": [{{"t": 4.0, "s": 1, "f": 3}}]}}]}}, {b}]{own}}}"#,
                a = riff(0.0),
                b = riff(8.0),
            ),
        )
        .unwrap();
        root
    };
    // an older pack: no extension
    let old = write("old.feedpak", "");
    let mut pkg = Package::open(&old, &Keys::default(), None).unwrap();
    let (full, ladder) = pkg.load_ladder(None, 1.0).unwrap();
    let ladder = ladder.expect("a ladder from phrases[].levels");
    assert_eq!(ladder.phrases.len(), 3);
    assert_eq!(
        ladder.phrases.iter().map(|p| p.group).collect::<Vec<_>>(),
        [0, 1, 0],
        "the riff's two iterations have the same notes"
    );
    assert_eq!(ladder.phrases[0].hero, [1, 1, 2], "thirds of the ladder");
    assert_eq!(
        ladder.phrases[0].levels.len(),
        3,
        "level 1 is the nearest easier one"
    );
    assert_eq!(ladder.phrases[0].levels[1], ladder.phrases[0].levels[0]);
    for m in [0.0, 0.2, 1.0] {
        let want = pkg.load(None, m).unwrap();
        let got = ladder.arrangement(&full, &ladder.levels_at(m));
        assert_eq!(got.notes, want.notes, "mastery {m}");
        assert_eq!(got.anchors, want.anchors, "mastery {m}");
    }
    // one phrase easy, the other full
    let mixed = ladder.arrangement(&full, &[0, 0, 2]);
    assert_eq!(
        mixed.notes.iter().map(|n| n.time).collect::<Vec<_>>(),
        [0.0, 4.0, 8.0, 9.0]
    );
    // the converter's extension: ids, names, hero levels, links
    let new = write(
        "new.feedpak",
        r#", "rocksmith": {"dd": {"phrases": [{"id": 4, "name": "riff", "hero": [0, 1, 2]},
            {"id": 7, "name": "fill", "hero": [0, 0, 0]}, {"id": 5, "name": "riff2", "hero": [0, 2, 2]}],
            "nld": [{"level_break": 1, "phrases": [4, 5]}]}}"#,
    );
    let (_, ladder) = Package::open(&new, &Keys::default(), None)
        .unwrap()
        .load_ladder(None, 1.0)
        .unwrap();
    let ladder = ladder.unwrap();
    assert_eq!(
        ladder
            .phrases
            .iter()
            .map(|p| (p.phrase, p.name.as_str(), p.hero, p.group))
            .collect::<Vec<_>>(),
        [
            (4, "riff", [0, 1, 2], 0),
            (7, "fill", [0, 0, 0], 1),
            (5, "riff2", [0, 2, 2], 0)
        ]
    );
    // (round-3 E5) the link's level break (1, under the top 2) is read: the riffs are one group as the same riff,
    // and marked as linked up to level 1
    assert_eq!(ladder.phrases[0].link, Some((0, 1)));
    assert_eq!(ladder.phrases[1].link, None);
    // a plain load is unchanged, and a chart without phrases has no ladder
    assert!(pkg.load(None, 1.0).unwrap().has_levels);
    let (_, none) = Package::open(fixtures().join("minimal.feedpak"), &Keys::default(), None)
        .unwrap()
        .load_ladder(None, 1.0)
        .unwrap();
    assert!(none.is_none());
}

/// A separated pack (spec §5.3): the mixer gets every stem but `full`, with their names and defaults; `full` is
/// kept apart (played as is while the mix is the pack's own).
#[test]
fn feedpak_stems_for_the_mixer() {
    let mut pkg = Package::open(fixtures().join("extended.feedpak"), &Keys::default(), None).unwrap();
    let fp = pkg.feedpak().unwrap();
    let stems = fp.mix_stems();
    let got: Vec<(&str, &str, bool)> = stems
        .iter()
        .map(|s| (s.id.as_str(), s.name.as_str(), s.default))
        .collect();
    assert_eq!(
        got,
        vec![
            ("guitar", "Guitar", true),
            ("drums", "drums", true),
            ("vocals", "vocals", true),
            ("click", "Click", false)
        ]
    );
    assert_eq!(fp.full_stem().as_deref(), Some("stems/full.ogg"));
    let (audio, full) = qrs_formats::song_audio::song_stems(&mut pkg).unwrap().unwrap();
    assert_eq!(audio.len(), 4);
    assert_eq!(audio[0].audio.origin, "stems/guitar.ogg");
    assert!(full.is_some());
    // a one-stem pack has nothing to mix
    let mut one = Package::open(fixtures().join("minimal.feedpak"), &Keys::default(), None).unwrap();
    assert!(one.feedpak().unwrap().mix_stems().is_empty());
    assert!(qrs_formats::song_audio::song_stems(&mut one).unwrap().is_none());
}

/// P54.14: a feedpak part's capo reads back (the manifest entry's `capo` first, else the part JSON's; a pack without
/// either has none), its frets as written: the open string under the capo stays 0 and sounds the capo's fret.
#[test]
fn feedpak_capo_reads_back() {
    let dir = tempfile::tempdir().unwrap();
    let src = fixtures().join("minimal.feedpak");
    let make = |name: &str, entry: Option<i32>, part: Option<i32>| -> PathBuf {
        let out = dir.path().join(name);
        std::fs::create_dir_all(out.join("arrangements")).unwrap();
        std::fs::create_dir_all(out.join("stems")).unwrap();
        std::fs::copy(src.join("stems/full.ogg"), out.join("stems/full.ogg")).unwrap();
        let yaml = std::fs::read_to_string(src.join("manifest.yaml")).unwrap();
        let yaml = match entry {
            Some(c) => yaml.replace("    capo: 0", &format!("    capo: {c}")),
            None => yaml.replace("    capo: 0\n", ""),
        };
        std::fs::write(out.join("manifest.yaml"), yaml).unwrap();
        let json = std::fs::read_to_string(src.join("arrangements/lead.json")).unwrap();
        let json = match part {
            Some(c) => json.replace("\"capo\": 0", &format!("\"capo\": {c}")),
            None => json.replace("  \"capo\": 0,\n", ""),
        };
        std::fs::write(out.join("arrangements/lead.json"), json).unwrap();
        out
    };
    for (name, entry, part, want) in [
        ("both.feedpak", Some(3), Some(3), 3),
        ("part.feedpak", None, Some(2), 2),
        ("none.feedpak", None, None, 0),
    ] {
        let mut pkg = Package::open(make(name, entry, part), &Keys::default(), None).unwrap();
        assert_eq!(
            pkg.arrangements[0].capo,
            entry.unwrap_or(0),
            "{name}: the manifest's"
        );
        let arr = pkg.load(None, 1.0).unwrap();
        assert_eq!(arr.capo, want, "{name}");
        assert_eq!(arr.notes[0].fret, 0, "{name}: as written");
        assert_eq!(arr.to_json()["capo"], want, "{name}: the chart JSON");
        assert_eq!(
            arr.open_string_midi()[0] + arr.sounding_fret(arr.notes[0].fret),
            40 + want,
            "{name}"
        );
    }
}

// --- P54.10: RS's hints (numbered notes, fingers, DNA, arrangement properties) ----------------------------
#[test]
fn sng_numbered_notes_fingers_and_dna() {
    let arr = demo_arrangement();
    let n = |t: f64| arr.notes.iter().find(|n| approx(n.time, t)).unwrap();
    assert!(n(1.0).numbered && !n(1.25).numbered);
    assert_eq!((n(1.0).finger, n(1.25).finger), (-1, 3));
    // chord notes: the template's fingering, never a single-note finger or number
    assert!(
        arr.chords
            .iter()
            .all(|c| c.notes.iter().all(|x| x.finger == -1 && !x.numbered))
    );
    assert_eq!(arr.dna, vec![(1.0, Dna::Riff), (5.0, Dna::None)]);
    assert_eq!(arr.section_kind(&arr.sections[0]), Some(Dna::Riff));
    assert_eq!(arr.section_kind(&arr.sections[1]), None);
}

#[test]
fn psarc_parts_carry_rs_arrangement_properties() {
    let pkg = Package::from_psarc_bytes(
        demo_psarc(Some(&TEST_PSARC_KEY)),
        "demo_p.psarc",
        &test_keys(),
        None,
    )
    .unwrap();
    let lead = pkg.find(Some("lead")).unwrap();
    assert!(lead.has_prop("bends") && lead.has_prop("pathLead") && lead.has_prop("represent"));
    assert!(!lead.has_prop("tapping") && !lead.has_prop("alternate"));
    assert!(pkg.find(Some("bass")).unwrap().has_prop("bassPick"));
    let props = |v: serde_json::Value| qrs_formats::package::arrangement_props(v.as_object().unwrap());
    // neither the main part of its path nor a bonus: an alternate part
    assert_eq!(
        props(serde_json::json!({"bends": 1, "slides": 0, "represent": 0, "bonusArr": 0})),
        vec!["alternate", "bends"]
    );
    assert_eq!(
        props(serde_json::json!({"represent": 0, "bonusArr": 1})),
        vec!["bonusArr"]
    );
    assert!(props(serde_json::json!({})).is_empty());
}

#[test]
fn xml_left_hand_and_dna_events() {
    let xml = r#"<?xml version="1.0"?>
<song><arrangement>Lead</arrangement><songLength>10</songLength>
  <events><event time="1.000" code="dna_riff"/><event time="2.000" code="E3"/><event time="4.000" code="dna_chord"/></events>
  <sections><section name="riff" number="1" startTime="1.000"/><section name="chorus" number="1" startTime="4.000"/></sections>
  <levels><level difficulty="0">
    <notes><note time="1.000" string="0" fret="5" leftHand="2"/><note time="1.500" string="1" fret="7" leftHand="-1"/></notes>
    <chords><chord time="4.000" chordId="0"><chordNote time="4.000" string="0" fret="3" leftHand="1"/></chord></chords>
  </level></levels>
</song>"#;
    let arr = parse_xml(xml.as_bytes(), 1.0).unwrap();
    assert_eq!(
        arr.notes.iter().map(|n| n.finger).collect::<Vec<_>>(),
        vec![2, -1]
    );
    assert_eq!(arr.chords[0].notes[0].finger, -1);
    assert_eq!(arr.dna, vec![(1.0, Dna::Riff), (4.0, Dna::Chords)]);
    assert_eq!(arr.section_kind(&arr.sections[1]), Some(Dna::Chords));
}

#[test]
fn feedpak_reads_rs_hints_and_old_packs_still_load() {
    let dir = tempfile::tempdir().unwrap();
    let pack = dir.path().join("hints.feedpak");
    std::fs::create_dir_all(pack.join("arrangements")).unwrap();
    std::fs::write(
        pack.join("manifest.yaml"),
        r#"feedpak_version: "1.19.0"
title: "Hints"
artist: "Test"
duration: 10.0
arrangements:
  - id: lead
    name: Lead
    file: arrangements/lead.json
    tuning: [0, 0, 0, 0, 0, 0]
    rocksmith:
      bonus: false
      represent: true
      properties: ["bends", "pathLead", "represent"]
  - id: lead2
    name: Alt. Lead
    file: arrangements/lead.json
    tuning: [0, 0, 0, 0, 0, 0]
    rocksmith:
      bonus: false
      represent: false
"#,
    )
    .unwrap();
    std::fs::write(
        pack.join("arrangements/lead.json"),
        r#"{"notes": [{"t": 1.0, "s": 0, "f": 3, "rs_num": true}, {"t": 1.5, "s": 0, "f": 5, "fg": 2},
            {"t": 2.0, "s": 1, "f": 7, "fg": 9}],
           "sections": [{"name": "verse", "number": 1, "time": 1.0}],
           "rocksmith": {"dna": [{"time": 1.0, "dna": "chords"}, {"time": 6.0, "dna": "solo"}]}}"#,
    )
    .unwrap();
    let mut pkg = Package::open(&pack, &Keys::default(), None).unwrap();
    let (lead, alt) = (pkg.arrangements[0].clone(), pkg.arrangements[1].clone());
    assert!(lead.has_prop("bends") && !lead.has_prop("alternate"));
    assert_eq!(alt.props, vec!["alternate"]);
    let arr = pkg.load_info(&lead, 1.0).unwrap();
    assert_eq!(
        arr.notes
            .iter()
            .map(|n| (n.numbered, n.finger))
            .collect::<Vec<_>>(),
        vec![(true, -1), (false, 2), (false, -1)]
    );
    assert_eq!(arr.dna, vec![(1.0, Dna::Chords), (6.0, Dna::Solo)]);
    // a pack from before P54.10 (the spec's own example): nothing of it, and it loads as ever
    let mut old = Package::open(fixtures().join("minimal.feedpak"), &Keys::default(), None).unwrap();
    assert!(old.arrangements[0].props.is_empty());
    let arr = old.load(None, 1.0).unwrap();
    assert!(arr.dna.is_empty() && arr.notes.iter().all(|n| n.finger == -1 && !n.numbered));
}

// --- P54.29: RS's stage data (events, the light show) ------------------------------------------------------
#[test]
fn psarc_parts_carry_events_and_the_light_show() {
    use qrs_formats::stage::{CrowdEvent, LightShow, crowd_events};
    let mut pkg = Package::from_psarc_bytes(
        demo_psarc(Some(&TEST_PSARC_KEY)),
        "demo_p.psarc",
        &test_keys(),
        None,
    )
    .unwrap();
    let arr = pkg.load(Some("lead"), 1.0).unwrap();
    assert_eq!(
        arr.events,
        vec![(1.0, "e0".to_string()), (6.0, "E13".to_string())]
    );
    assert_eq!(
        crowd_events(&arr.events),
        vec![(1.0, CrowdEvent::Tempo(0)), (6.0, CrowdEvent::Cheer)]
    );
    assert_eq!(arr.showlights.len(), 4);
    let show = LightShow::new(&arr.showlights);
    assert_eq!(show.at(1.0).0.fog, Some(2));
    assert!(show.at(3.0).0.lasers && show.at(5.5).0.beams.is_none());
    assert_eq!(pkg.load_showlights("demo").len(), 4);
    // a song key with no light show of its own, in a file with one: the only one there
    assert_eq!(pkg.load_showlights("other").len(), 4);
}

#[test]
fn xml_events_are_kept_as_charted() {
    let arr = parse_xml(demo_xml().as_bytes(), 1.0).unwrap();
    assert_eq!(arr.events, vec![(1.0, "e1".to_string()), (6.0, "D3".to_string())]);
    assert!(arr.showlights.is_empty(), "an XML chart alone has no light show");
}

#[test]
fn feedpak_reads_events_and_showlights_and_old_packs_have_none() {
    let dir = tempfile::tempdir().unwrap();
    let pack = dir.path().join("stage.feedpak");
    std::fs::create_dir_all(pack.join("arrangements")).unwrap();
    std::fs::write(
        pack.join("manifest.yaml"),
        r#"feedpak_version: "1.19.0"
title: "Stage"
artist: "Test"
duration: 10.0
arrangements:
  - id: lead
    name: Lead
    file: arrangements/lead.json
    tuning: [0, 0, 0, 0, 0, 0]
rocksmith:
  showlights: showlights.json
"#,
    )
    .unwrap();
    std::fs::write(
        pack.join("arrangements/lead.json"),
        r#"{"notes": [{"t": 1.0, "s": 0, "f": 3}],
           "rocksmith": {"events": [{"time": 2.0, "code": "E3"}, {"time": 3.0, "code": ""}, {"time": 9.0, "code": "D3"}]}}"#,
    )
    .unwrap();
    std::fs::write(
        pack.join("showlights.json"),
        r#"[{"time": 4.0, "note": 67}, {"time": 0.0, "note": 30}, {"time": 1.0, "note": 7}]"#,
    )
    .unwrap();
    let mut pkg = Package::open(&pack, &Keys::default(), None).unwrap();
    let arr = pkg.load(None, 1.0).unwrap();
    assert_eq!(arr.events, vec![(2.0, "E3".to_string()), (9.0, "D3".to_string())]);
    assert_eq!(
        arr.showlights
            .iter()
            .map(|s| (s.time, s.note))
            .collect::<Vec<_>>(),
        vec![(0.0, 30), (4.0, 67)],
        "sorted, the unknown note dropped"
    );
    let mut old = Package::open(fixtures().join("minimal.feedpak"), &Keys::default(), None).unwrap();
    let arr = old.load(None, 1.0).unwrap();
    assert!(arr.events.is_empty() && arr.showlights.is_empty());
}
