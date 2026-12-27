//! P61: hostile song files are refused (or kept small) instead of killing the process. Every case sits just past a
//! limit, so it is harmless to run.

use qrs_formats::feedpak::FeedpakPackage;
use qrs_formats::lyrics::{RawSyllable, build_lines};
use qrs_formats::model::Arrangement;
use qrs_formats::psarc::{Psarc, write_psarc};
use qrs_formats::sane::{MAX_FRET, MAX_NAME, MAX_STRINGS, MAX_SUSTAIN, MAX_TIME};
use qrs_formats::sng;
use qrs_formats::stage::parse_showlights_xml;
use qrs_formats::testutil::*;
use qrs_formats::xml::parse_xml;

#[test]
fn a_block_size_over_the_limit_is_refused() {
    let data = write_psarc(&[("a.txt".into(), b"hi".to_vec())], None, 32 << 20, true);
    assert!(Psarc::from_bytes(data, None).is_err());
}

#[test]
fn deeply_nested_xml_is_refused() {
    let nest = |root: &str| format!("<{root}>{}{}</{root}>", "<a>".repeat(200), "</a>".repeat(200));
    assert!(parse_showlights_xml(nest("showlights").as_bytes()).is_err());
    assert!(parse_xml(nest("song").as_bytes(), 1.0).is_err());
    // (comments, CDATA and `/>` don't count as depth)
    let flat = format!(
        "<showlights><!-- {} --><![CDATA[{}]]>{}</showlights>",
        "<a>".repeat(200),
        "<b>".repeat(200),
        r#"<showlight time="1" note="30" x="a>b/"/>"#.repeat(200)
    );
    assert_eq!(parse_showlights_xml(flat.as_bytes()).unwrap().len(), 200);
}

#[test]
fn xml_with_millions_of_elements_is_refused() {
    let many = format!("<showlights>{}</showlights>", "<a/>".repeat(2_100_000));
    assert!(parse_showlights_xml(many.as_bytes()).is_err());
}

fn feedpak(manifest: &str, chart: Option<&str>) -> (tempfile::TempDir, qrs_formats::Result<FeedpakPackage>) {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("x.feedpak");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("manifest.yaml"), manifest).unwrap();
    if let Some(c) = chart {
        std::fs::write(root.join("lead.json"), c).unwrap();
    }
    let p = FeedpakPackage::open(&root);
    (d, p)
}

#[test]
fn oversized_yaml_is_refused() {
    let base = "title: t\nartist: a\nduration: 1\narrangements: []\n";
    assert!(feedpak(base, None).1.is_ok());
    let flows = format!("{base}x: [{}]\n", "[],".repeat(6000));
    assert!(feedpak(&flows, None).1.is_err(), "too many flow collections");
    let big = format!("{base}x: \"{}\"\n", "a".repeat(2 << 20));
    assert!(feedpak(&big, None).1.is_err(), "too big");
    let deep = format!("{base}x:\n  {}y\n", "- ".repeat(300));
    assert!(feedpak(&deep, None).1.is_err(), "nested too deep on one line");
}

#[test]
fn a_chart_of_millions_of_values_is_refused() {
    let chart = format!("{{\"x\":[{}0]}}", "0,".repeat(4_100_000));
    let (_d, p) = feedpak(
        "title: t\nartist: a\nduration: 1\narrangements: []\n",
        Some(&chart),
    );
    assert!(p.unwrap().read_json("lead.json").is_err());
}

fn parse(spec: &SngSpec) -> qrs_formats::Result<sng::Sng> {
    sng::parse_sng(&build_sng_plain(spec))
}

#[test]
fn unsorted_phrase_times_dont_copy_a_level_over_and_over() {
    let mut spec = demo_spec();
    spec.phrases = vec![(1, "p".into())];
    spec.phrase_iterations = (0..200)
        .map(|i| (0, if i % 2 == 0 { 0.0 } else { 1e6 }, 1e6))
        .collect();
    spec.hero = Vec::new();
    spec.linked = Vec::new();
    let s = parse(&spec).unwrap();
    let total: usize = s.levels.iter().map(|l| l.notes.len()).sum();
    assert!(s.notes_at_mastery(1.0).len() <= total);
}

#[test]
fn a_ladder_too_large_to_build_is_left_out() {
    let mut spec = demo_spec();
    spec.phrases = vec![(63, "p".into())];
    spec.phrase_iterations = vec![(0, 0.0, 1e6)];
    spec.hero = Vec::new();
    spec.linked = Vec::new();
    let notes: Vec<TNote> = (0..40_000).map(|i| note(i as f32 * 0.01, 0, 3, 0)).collect();
    spec.levels = vec![(0, notes.clone()), (1, notes)];
    let s = parse(&spec).unwrap();
    assert!(sng::sng_ladder(&s).unwrap().is_none());
}

#[test]
fn absurd_phrase_counts_are_refused() {
    let mut spec = demo_spec();
    spec.phrase_iterations = vec![(1, 1.0, 2.0); 20_000];
    spec.hero = Vec::new();
    assert!(parse(&spec).is_err());
    let mut spec = demo_spec();
    spec.levels = (0..300).map(|d| (d, Vec::new())).collect();
    assert!(parse(&spec).is_err());
}

#[test]
fn a_pack_of_many_big_charts_is_refused_and_so_are_endless_parts() {
    // each chart is inside its own limit; together they aren't
    let chart = format!("{{\"x\":[{}0]}}", "0,".repeat(1_500_000));
    let parts: String = (0..100)
        .map(|i| format!("  - {{id: a{i}, file: c{i}.json}}\n"))
        .collect();
    let (d, p) = feedpak(
        &format!("title: t\nartist: a\nduration: 1\narrangements:\n{parts}"),
        None,
    );
    let mut p = p.unwrap();
    assert_eq!(p.arrangements.len(), 64);
    let root = d.path().join("x.feedpak");
    for i in 0..6 {
        std::fs::write(root.join(format!("c{i}.json")), &chart).unwrap();
    }
    for i in 0..5 {
        p.read_json(&format!("c{i}.json")).unwrap();
    }
    assert!(p.read_json("c5.json").is_err());
    // (what was read stays readable)
    p.read_json("c0.json").unwrap();
}

/// Round 2 H1: a chart's numbers end up as sizes and loop bounds, so what's nowhere a song has anything is left out
/// and the rest pulled into range as it's parsed (`sane`).
#[test]
fn a_feedpaks_absurd_numbers_dont_leave_the_parser() {
    let note = r#"{"t":1,"s":1,"f":3}"#;
    let chart = format!(
        r#"{{"notes":[{note},{{"t":1e12,"s":1,"f":3}},{{"t":2,"s":2000000000,"f":3}},{{"t":3,"s":1,"f":900000000}},
        {{"t":4,"s":1,"f":3,"sus":1e13,"tr":true,"bn":1e30,"sl":2000000000,"bnv":[{{"t":1e300,"v":1}}]}}],
        "chords":[{{"t":5,"id":0}},{{"t":-1e9,"id":0}}],"templates":[{{"name":"{}","frets":[{}0]}}],
        "anchors":[{{"time":0,"fret":2000000000,"width":2000000000}},{{"time":1e15,"fret":1,"width":4}}],
        "beats":[{{"time":0,"measure":2000000000}},{{"time":1e18,"measure":1}}],
        "sections":[{{"name":"a","number":1,"time":0}},{{"name":"b","number":2,"time":1e18}}],
        "tuning":[2000000000,0,0,0,0,0,0,0,0,0,0],"capo":2000000000,"centOffset":1e300,
        "tones":{{"changes":[{{"t":1e12,"name":"x"}}]}}}}"#,
        "x".repeat(10_000),
        "0,".repeat(100_000),
    );
    let (_d, p) = feedpak(
        "title: t\nartist: a\nduration: 1.0e+300\narrangements:\n  - {id: lead, file: lead.json}\n",
        Some(&chart),
    );
    let mut p = p.unwrap();
    assert_eq!(p.duration(), MAX_TIME);
    let info = p.arrangements[0].clone();
    let a = p.load(&info, 1.0).unwrap();
    let times: Vec<f64> = a.notes.iter().map(|n| n.time).collect();
    assert_eq!(times, [1.0, 4.0]);
    let n = &a.notes[1];
    assert_eq!((n.sustain, n.bend, n.slide_to), (MAX_SUSTAIN, 48.0, -1));
    assert!(n.bend_curve.is_empty());
    assert_eq!(a.chords.len(), 1);
    assert_eq!(a.chords[0].frets.len(), MAX_STRINGS as usize);
    assert_eq!(a.chords[0].name.len(), MAX_NAME);
    assert_eq!(a.anchors.len(), 1);
    assert!(a.anchors[0].fret <= MAX_FRET && a.anchors[0].width <= MAX_FRET);
    assert_eq!((a.beats.len(), a.sections.len(), a.tones.len()), (1, 1, 0));
    assert!(a.beats[0].measure <= 100_000);
    assert!(a.string_count() <= MAX_STRINGS as usize);
    assert_eq!(
        (a.capo, a.cent_offset, a.song_length),
        (MAX_FRET, 4800.0, MAX_TIME)
    );
}

#[test]
fn an_sngs_and_an_xmls_absurd_numbers_dont_leave_the_parser() {
    let mut spec = demo_spec();
    // (numbers on rows the phrases do reach: the first note's sustain, a beat, a section, the song's length)
    for (_, notes) in &mut spec.levels {
        notes[0].sustain = 1e12;
        notes.push(note(1.0, 100, 3, 0));
    }
    spec.beats.push((1e12, 2_000, 0, 1));
    spec.sections.push(("far".into(), 9, 1e12, 2e12));
    spec.song_length = 1e12;
    let s = parse(&spec).unwrap();
    let meta = sng::ArrMeta {
        name: "Lead",
        is_bass: false,
        title: "",
        artist: "",
        album: "",
    };
    let near = |t: f64| (0.0..=MAX_TIME).contains(&t);
    let note_ok = |n: &qrs_formats::model::Note| {
        near(n.time) && n.sustain <= MAX_SUSTAIN && (0..MAX_STRINGS).contains(&n.string)
    };
    let ok = |a: &Arrangement| {
        a.notes.iter().all(note_ok)
            && a.beats.iter().all(|b| near(b.time))
            && a.sections.iter().all(|s| near(s.start) && near(s.end))
            && near(a.song_length)
    };
    assert!(ok(&sng::sng_to_arrangement(&s, &meta, 1.0).unwrap()));
    for p in sng::sng_ladder(&s).unwrap().unwrap().phrases {
        for l in p.levels {
            assert!(l.notes.iter().all(note_ok));
        }
    }
    let xml = demo_xml().replacen("time=\"", "time=\"1e12\" was=\"", 1);
    assert_ne!(xml, demo_xml());
    assert!(ok(&parse_xml(xml.as_bytes(), 1.0).unwrap()));
}

#[test]
fn absurd_lyric_times_are_left_out() {
    let s = |time: f64, length: f64| RawSyllable {
        time,
        length,
        text: "a".into(),
        pitch: None,
    };
    let lines = build_lines(&[s(1.0, 1e300), s(1e18, 1.0), s(f64::NAN, 1.0)]);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].syllables.len(), 1);
    assert_eq!(lines[0].end(), 1.0 + MAX_SUSTAIN);
}
