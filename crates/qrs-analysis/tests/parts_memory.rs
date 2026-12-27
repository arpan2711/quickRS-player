//! P61 round 2, M2: a song's other parts are weighed for its key one at a time. A pack of 64 parts naming one chart of
//! 400,000 notes held all 64 at once (about 2 GB). One test per file: the counting allocator is the process's.

#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

use qrs_analysis::keyguess;
use qrs_formats::{Keys, Package};

static HELD: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        PEAK.fetch_max(HELD.fetch_add(l.size(), SeqCst) + l.size(), SeqCst);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        HELD.fetch_sub(l.size(), SeqCst);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn many_parts_of_one_big_chart_are_weighed_in_the_room_of_a_few() {
    let root = std::env::temp_dir()
        .join(format!("qrs-parts-{}", std::process::id()))
        .join("x.feedpak");
    std::fs::create_dir_all(&root).unwrap();
    let parts: String = (0..40)
        .map(|i| format!("  - {{id: a{i}, name: Lead{i}, file: lead.json}}\n"))
        .collect();
    let manifest = format!("title: t\nartist: a\nduration: 100\narrangements:\n{parts}");
    std::fs::write(root.join("manifest.yaml"), manifest).unwrap();
    let notes = vec![r#"{"t":1,"s":1,"f":3}"#; 20_000].join(",");
    std::fs::write(root.join("lead.json"), format!(r#"{{"notes":[{notes}]}}"#)).unwrap();

    let mut pkg = Package::open(&root, &Keys::default(), None).unwrap();
    let infos = pkg.arrangements.clone();
    // one part, to measure by (its JSON stays cached from here on)
    let before = HELD.load(SeqCst);
    let one = pkg.load_info(&infos[0], 1.0).unwrap();
    let part = one.notes.len() * std::mem::size_of_val(&one.notes[0]);
    drop(one);
    PEAK.store(HELD.load(SeqCst), SeqCst);
    let start = HELD.load(SeqCst);
    let cached = start - before;
    let weights = keyguess::other_parts(&mut pkg, &infos, &AtomicBool::new(false));
    let peak = PEAK.load(SeqCst) - start;
    assert_eq!(weights.len(), 40);
    assert!(keyguess::key_of_parts(weights).is_some());
    // (a part being read: the chart's JSON cloned from the cache, its lists, its notes)
    assert!(
        peak < 8 * (part + cached),
        "{peak} bytes held, a part is {part}, its JSON {cached}"
    );
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}
