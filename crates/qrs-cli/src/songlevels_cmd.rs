//! `quickrs-cli song-levels DIR...` (P57.15, D731): every song's integrated loudness (BS.1770, as the player's
//! "Even out song levels" measures it, `qrs_audio::songlevel`), and the spread, to pick loud and quiet songs for a
//! listening test. Read-only: nothing is written but `--json`'s file. Songs are decoded as the player decodes them
//! (48 kHz, stems summed as the pack sets them).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use qrs_audio::decode::{SongBuffer, decode_song};
use qrs_audio::songlevel::{self, SongLevel};
use qrs_audio::stems::StemSet;
use qrs_formats::{Keys, Package};

const RATE: u32 = 48000;

#[derive(clap::Args)]
pub struct Args {
    /// Song files or folders (searched for .psarc and .feedpak)
    #[arg(required = true)]
    pub paths: Vec<PathBuf>,
    /// Measure at most this many songs, spread evenly over the list (0: all)
    #[arg(long, default_value_t = 0)]
    pub sample: usize,
    /// Songs measured at once (default: the cores)
    #[arg(long)]
    pub threads: Option<usize>,
    /// The target the cut is shown for (LUFS)
    #[arg(long, default_value_t = songlevel::DEFAULT_TARGET, allow_hyphen_values = true)]
    pub target: f32,
    /// Also write every song's numbers here as JSON
    #[arg(long)]
    pub json: Option<PathBuf>,
}

/// One song measured.
pub struct Row {
    pub path: PathBuf,
    pub title: String,
    pub level: SongLevel,
    pub secs: f64,
}

fn is_song(p: &Path) -> bool {
    let n = p
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    // (a Mac psarc is the same song as the PC one beside it)
    n.ends_with(".feedpak") || (n.ends_with(".psarc") && !n.ends_with("_m.psarc"))
}

fn walk(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_dir() {
        let Ok(rd) = std::fs::read_dir(p) else { return };
        let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        v.sort();
        for c in v {
            walk(&c, out);
        }
    } else if is_song(p) {
        out.push(p.to_path_buf());
    }
}

/// A song decoded as the player decodes it.
pub fn song_buffer(path: &Path, keys: &Keys) -> anyhow::Result<(String, SongBuffer)> {
    let mut pkg = Package::open(path, keys, None)?;
    let title = pkg
        .arrangements
        .first()
        .map(|a| format!("{} - {}", a.artist, a.title))
        .unwrap_or_else(|| path.file_name().unwrap_or_default().to_string_lossy().into());
    if let Ok(Some((stems, full))) = qrs_formats::song_audio::song_stems(&mut pkg)
        && let Ok(set) = StemSet::decode(RATE, stems, full)
    {
        return Ok((title, set.mix(&set.default_mix())));
    }
    let enc =
        qrs_formats::song_audio::song_audio(&mut pkg, false)?.ok_or_else(|| anyhow::anyhow!("no audio"))?;
    Ok((title, decode_song(&enc, RATE)?))
}

/// The songs under `paths`, every `n`th when `sample` asks for fewer.
pub fn songs(paths: &[PathBuf], sample: usize) -> Vec<PathBuf> {
    let mut all = Vec::new();
    for p in paths {
        walk(p, &mut all);
    }
    if sample > 0 && all.len() > sample {
        let step = all.len() as f64 / sample as f64;
        all = (0..sample)
            .map(|i| all[(i as f64 * step) as usize].clone())
            .collect();
    }
    all
}

/// The value at fraction `q` (0..1) of sorted `v`.
fn quantile(v: &[f32], q: f64) -> f32 {
    if v.is_empty() {
        return f32::NAN;
    }
    v[((v.len() - 1) as f64 * q).round() as usize]
}

pub fn run(keys: &Keys, args: Args) -> anyhow::Result<()> {
    let files = songs(&args.paths, args.sample);
    let threads = args
        .threads
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()))
        .max(1);
    eprintln!("{} songs, {threads} at a time", files.len());
    let t0 = Instant::now();
    let next = AtomicUsize::new(0);
    let rows: Mutex<Vec<Row>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = files.get(i) else { break };
                    match song_buffer(path, keys) {
                        Ok((title, buf)) => {
                            let level = songlevel::measure(&buf);
                            eprintln!("[{}/{}] {:6.1} LUFS  {title}", i + 1, files.len(), level.lufs);
                            rows.lock().unwrap().push(Row {
                                path: path.clone(),
                                title,
                                level,
                                secs: buf.duration(),
                            });
                        }
                        Err(e) => eprintln!("[{}/{}] skipped {}: {e}", i + 1, files.len(), path.display()),
                    }
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort_by(|a, b| b.level.lufs.total_cmp(&a.level.lufs));
    println!("LUFS\tpeak dBFS\tcut at {:.0}\tsong\tfile", args.target);
    for r in &rows {
        println!(
            "{:.1}\t{:.1}\t{:.1}\t{}\t{}",
            r.level.lufs,
            r.level.peak_db,
            songlevel::cut_db(r.level.lufs, args.target),
            r.title,
            r.path.display()
        );
    }
    let mut l: Vec<f32> = rows.iter().map(|r| r.level.lufs).filter(|v| *v > -69.0).collect();
    l.sort_by(f32::total_cmp);
    let cut = l.iter().filter(|v| **v > args.target).count();
    println!(
        "\n{} songs in {:.0} s: median {:.1} LUFS, 10-90 % {:.1} .. {:.1}, range {:.1} .. {:.1}; {} ({:.0} %) would be cut at {:.0} LUFS",
        l.len(),
        t0.elapsed().as_secs_f64(),
        quantile(&l, 0.5),
        quantile(&l, 0.1),
        quantile(&l, 0.9),
        quantile(&l, 0.0),
        quantile(&l, 1.0),
        cut,
        100.0 * cut as f64 / l.len().max(1) as f64,
        args.target
    );
    if let Some(out) = &args.json {
        let v: Vec<serde_json::Value> = rows
            .iter()
            .map(|r| {
                serde_json::json!({
                    "path": r.path.display().to_string(),
                    "title": r.title,
                    "lufs": r.level.lufs,
                    "peak_db": r.level.peak_db,
                    "secs": r.secs,
                })
            })
            .collect();
        std::fs::write(out, serde_json::to_string_pretty(&v)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_are_found_and_sampled() {
        let d = std::env::temp_dir().join(format!("qrs-songlevels-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        for n in [
            "a_p.psarc",
            "a_m.psarc",
            "b.feedpak",
            "sub/c_p.psarc",
            "notes.txt",
        ] {
            std::fs::write(d.join(n), b"").unwrap();
        }
        let all = songs(std::slice::from_ref(&d), 0);
        assert_eq!(all.len(), 3);
        assert_eq!(songs(std::slice::from_ref(&d), 2).len(), 2);
        assert_eq!(quantile(&[1.0, 2.0, 3.0], 0.5), 2.0);
        let _ = std::fs::remove_dir_all(&d);
    }
}
