//! `practice.jsonl` (P54.39c, round-3 long-term review #7, D598; new in quickRS): a line per stretch of practice,
//! kept now so months of history exist when habit features (time this week, a streak, a part's accuracy over time)
//! arrive. Nothing reads it yet. Other files keep only the best runs and the last few, so a trend couldn't be drawn
//! from them later.
//!
//! A line: `{"day":"2026-12-06","at":1765000000,"sid":"x_p.psarc|Key","part":"Lead","secs":212,"speed":80,
//! "level":100,"acc":0.84,"whole":true}`: `secs` the time the song played, `speed` and `level` in percent, `acc` the
//! run's accuracy (a whole run only, else absent), `whole` a run start to end. About 50-100 KB a year of daily
//! play; past `ROTATE_BYTES` the file becomes `practice.1.jsonl` (the older ones moving up), `KEEP_OLD` kept.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// The file grows to this, then it's rotated.
pub const ROTATE_BYTES: u64 = 2 * 1024 * 1024;
/// Rotated files kept (`practice.1.jsonl` .. `practice.N.jsonl`).
pub const KEEP_OLD: usize = 4;

/// A stretch of practice.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Local day, "2026-12-06".
    pub day: String,
    /// Seconds since 1970.
    pub at: f64,
    pub sid: String,
    pub part: String,
    /// Seconds the song played.
    pub secs: f64,
    /// Percent.
    pub speed: u32,
    /// Percent of the full chart.
    pub level: u32,
    /// A whole run's accuracy (0..1).
    pub acc: Option<f64>,
    pub whole: bool,
}

impl Entry {
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("day".into(), json!(self.day));
        m.insert("at".into(), json!(self.at.round() as i64));
        m.insert("sid".into(), json!(self.sid));
        m.insert("part".into(), json!(self.part));
        m.insert("secs".into(), json!(self.secs.round() as i64));
        m.insert("speed".into(), json!(self.speed));
        m.insert("level".into(), json!(self.level));
        if let Some(a) = self.acc {
            m.insert("acc".into(), json!((a * 1000.0).round() / 1000.0));
        }
        if self.whole {
            m.insert("whole".into(), json!(true));
        }
        Value::Object(m)
    }

    pub fn from_json(v: &Value) -> Option<Entry> {
        Some(Entry {
            day: v.get("day")?.as_str()?.to_string(),
            at: v.get("at")?.as_f64()?,
            sid: v.get("sid")?.as_str()?.to_string(),
            part: v.get("part").and_then(Value::as_str).unwrap_or("").to_string(),
            secs: v.get("secs").and_then(Value::as_f64).unwrap_or(0.0),
            speed: v.get("speed").and_then(Value::as_u64).unwrap_or(100) as u32,
            level: v.get("level").and_then(Value::as_u64).unwrap_or(100) as u32,
            acc: v.get("acc").and_then(Value::as_f64),
            whole: v.get("whole").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// `practice.jsonl` in the data folder.
pub fn path(root: &Path) -> PathBuf {
    root.join("practice.jsonl")
}

fn rotated(p: &Path, n: usize) -> PathBuf {
    p.with_file_name(format!("practice.{n}.jsonl"))
}

/// Move the file to `practice.1.jsonl` (the older ones up one, the oldest past `KEEP_OLD` gone).
fn rotate(p: &Path) {
    let _ = std::fs::remove_file(rotated(p, KEEP_OLD));
    for n in (1..KEEP_OLD).rev() {
        let _ = std::fs::rename(rotated(p, n), rotated(p, n + 1));
    }
    let _ = std::fs::rename(p, rotated(p, 1));
}

/// Add a line (rotating a full file first). A stretch under 5 seconds isn't practice: nothing is written.
pub fn append(file: &Path, e: &Entry) -> std::io::Result<()> {
    if e.secs < 5.0 && !e.whole {
        return Ok(());
    }
    if std::fs::metadata(file).is_ok_and(|m| m.len() >= ROTATE_BYTES) {
        rotate(file);
    }
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    // (a file whose last line was cut short, by a power cut or a full disk, gets its line ended first: else this
    // line would be glued onto the broken one and lost with it, P54.41, D652)
    let cut = ends_mid_line(file);
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
    // (one write of the whole line: a crash leaves a whole line or none)
    f.write_all(format!("{}{}\n", if cut { "\n" } else { "" }, e.to_json()).as_bytes())
}

/// Whether `file` has something in it and doesn't end with a newline.
fn ends_mid_line(file: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(file) else {
        return false;
    };
    let mut last = [0u8; 1];
    f.seek(SeekFrom::End(-1)).is_ok() && f.read_exact(&mut last).is_ok() && last[0] != b'\n'
}

/// Every line in the file (broken lines skipped), oldest first.
pub fn read(file: &Path) -> Vec<Entry> {
    std::fs::read_to_string(file)
        .map(|s| {
            s.lines()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .filter_map(|v| Entry::from_json(&v))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(secs: f64, acc: Option<f64>) -> Entry {
        Entry {
            day: "2026-12-06".into(),
            at: 1_765_000_000.0,
            sid: "a_p.psarc|Key".into(),
            part: "Lead".into(),
            secs,
            speed: 80,
            level: 100,
            acc,
            whole: acc.is_some(),
        }
    }

    #[test]
    fn lines_append_and_read_back() {
        let d = tempfile::tempdir().unwrap();
        let p = path(d.path());
        append(&p, &entry(212.0, Some(0.8412))).unwrap();
        append(&p, &entry(2.0, None)).unwrap(); // (too short: not written)
        append(&p, &entry(60.0, None)).unwrap();
        std::fs::OpenOptions::new()
            .append(true)
            .open(&p)
            .unwrap()
            .write_all(b"{cut short\n")
            .unwrap();
        let got = read(&p);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].acc, Some(0.841));
        assert!(got[0].whole && !got[1].whole);
        // a last line cut short (no newline, a power cut): the next line still reads back (P54.41)
        std::fs::OpenOptions::new()
            .append(true)
            .open(&p)
            .unwrap()
            .write_all(b"{\"day\":\"2026-12-0")
            .unwrap();
        append(&p, &entry(30.0, None)).unwrap();
        assert_eq!(read(&p).len(), 3, "the line after a cut one is kept");
        let first = std::fs::read_to_string(&p).unwrap();
        assert!(first.starts_with(
            r#"{"day":"2026-12-06","at":1765000000,"sid":"a_p.psarc|Key","part":"Lead","secs":212"#
        ));
    }

    #[test]
    fn a_full_file_rotates_and_old_ones_are_capped() {
        let d = tempfile::tempdir().unwrap();
        let p = path(d.path());
        for round in 0..KEEP_OLD + 2 {
            std::fs::write(&p, vec![b'x'; ROTATE_BYTES as usize]).unwrap();
            append(&p, &entry(30.0 + round as f64, None)).unwrap();
        }
        assert_eq!(read(&p).len(), 1, "the new file holds the newest line");
        for n in 1..=KEEP_OLD {
            assert!(rotated(&p, n).is_file());
        }
        assert!(!rotated(&p, KEEP_OLD + 1).exists());
    }
}
