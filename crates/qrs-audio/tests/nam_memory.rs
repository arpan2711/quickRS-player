//! P54.39c (D602): the memory a library of NAM captures holds, every model parsed at start (before) against
//! metadata only, models read when used (after). A measurement, not a check: `QRS_NAM_DIR=<a folder of .nam files>
//! cargo test --release -p qrs-audio --test nam_memory -- --ignored --nocapture`. The files are only read.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};

struct Counting;
static LIVE: AtomicIsize = AtomicIsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        LIVE.fetch_add(l.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static A: Counting = Counting;

#[test]
#[ignore]
fn nam_library_memory() {
    use qrs_audio::board::nam;
    let Some(dir) = std::env::var_os("QRS_NAM_DIR") else {
        return;
    };
    let files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("nam")))
        .collect();
    let mb = |b: isize| b as f64 / 1e6;
    // before: every file parsed and kept
    let base = LIVE.load(Ordering::Relaxed);
    let t = std::time::Instant::now();
    let mut infos = Vec::new();
    for (i, f) in files.iter().enumerate() {
        let json = std::fs::read_to_string(f).unwrap();
        if let Ok(info) = nam::register_nam(50_000 + i as u32, &json) {
            infos.push((50_000 + i as u32, f.clone(), info));
        }
    }
    let eager_t = t.elapsed();
    let eager = LIVE.load(Ordering::Relaxed) - base;
    for (id, _, _) in &infos {
        nam::unregister(*id);
    }
    // after: metadata only (as cached in nam-info.json), and a board's worth of models read
    let base = LIVE.load(Ordering::Relaxed);
    let t = std::time::Instant::now();
    for (id, f, info) in &infos {
        nam::register_nam_file(*id, f, Some(info.clone())).unwrap();
    }
    let lazy_t = t.elapsed();
    let lazy = LIVE.load(Ordering::Relaxed) - base;
    let t = std::time::Instant::now();
    for (id, _, _) in infos.iter().take(3) {
        drop(nam::make_amp(*id, 48000.0));
    }
    let first_use = t.elapsed() / 3;
    let used = LIVE.load(Ordering::Relaxed) - base;
    // and the worst case: every capture used once (the cache keeps `MODELS_KEPT`)
    for (id, _, _) in &infos {
        drop(nam::make_amp(*id, 48000.0));
    }
    let all_used = LIVE.load(Ordering::Relaxed) - base;
    println!(
        "nam memory: {} captures; before {:.1} MB held, registered in {eager_t:?}; after {:.2} MB held, registered \
         in {lazy_t:?}; {:.1} MB with 3 used ({first_use:?} each to read on first use); {:.1} MB after every one \
         used once (at most {} models kept)",
        infos.len(),
        mb(eager),
        mb(lazy),
        mb(used),
        mb(all_used),
        nam::MODELS_KEPT
    );
}
