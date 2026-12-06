//! How to hold a part (P52, new in quickRS): the chart's own hand shapes and the holds quickRS works out, side by side,
//! as the note widget's HOLD strip shows them. Usage: hold <song> [part] [from seconds] [to seconds]
//! (keys from $RSPLAY_KEYS_FILE, ./keys.json, ...; as quickrs-cli).
use qrs_analysis::hold::{self, Hold};
use qrs_formats::{Package, load_keys};

fn shape(h: &Hold) -> String {
    h.frets
        .iter()
        .zip(&h.fingers)
        .map(|(&f, &g)| match (f, g) {
            (f, _) if f < 0 => "x".to_string(),
            (f, g) if g > 0 => format!("{f}({g})"),
            (f, _) => f.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn show(what: &str, holds: &[Hold], from: f64, to: f64) {
    let shown: Vec<&Hold> = holds.iter().filter(|h| h.end > from && h.start < to).collect();
    println!(
        "== {what}: {} holds in the part, {} here",
        holds.len(),
        shown.len()
    );
    for h in shown {
        let around: Vec<String> = {
            let mut a: Vec<(usize, i32, i32)> = h.around().map(|p| (p.string, p.fret, p.finger)).collect();
            a.sort();
            a.dedup();
            a.iter().map(|(s, f, g)| format!("s{s}f{f}({g})")).collect()
        };
        println!(
            "  {:7.2}-{:7.2}  {:8} fret {:2}  {}{}  {} notes; around: {}",
            h.start,
            h.end,
            if h.name.is_empty() { "-" } else { &h.name },
            h.pos,
            shape(h),
            if h.arpeggio { "  arpeggio" } else { "" },
            h.notes.len(),
            if around.is_empty() {
                "-".into()
            } else {
                around.join(" ")
            },
        );
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(file) = args.first() else {
        eprintln!("usage: hold <song> [part] [from seconds] [to seconds]");
        std::process::exit(2);
    };
    let part = args.get(1).map(String::as_str);
    let from: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let to: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(f64::MAX);
    let keys = load_keys(None, &[std::path::PathBuf::from(".")])?;
    let a = Package::open(std::path::Path::new(file), &keys, None)?.load(part, 1.0)?;
    println!(
        "{} - {} [{}] capo {}, {} hand shapes in the chart",
        a.title,
        a.name,
        a.tuning_name(),
        a.capo,
        a.handshapes.len()
    );
    let t0 = std::time::Instant::now();
    let chart = hold::from_chart(&a);
    let ours = hold::deduce(&a);
    println!("(worked out in {:.1} ms)", t0.elapsed().as_secs_f64() * 1000.0);
    show("RS (the chart's hand shapes)", &chart, from, to);
    show("quickRS (worked out)", &ours, from, to);
    Ok(())
}
