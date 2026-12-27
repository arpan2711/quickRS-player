//! The units' bodies, and the knobs on them, made on other threads, several at once, before the page that shows them is seen (P61.R3, D1068):
//! the amp room's first frame made two big ones and its chain's small ones by itself, a tenth of a second and more in
//! which the window stood still. `gather` runs the page's drawing with every body it lacks sent here instead of made;
//! the page is shown once they're done. A body drawn before that is waited for, never made twice.

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::sync::{Condvar, Mutex, MutexGuard};

use eframe::egui::{Context, TextureId};
use qrs_ui::paint::{self, Store};
use qrs_ui::raster::Image;

pub type Job = Box<dyn FnOnce() -> Image + Send>;
/// The picture's own key, the pixels a point it's for and the theme's generation (an old one's is never taken).
type Key = (u64, u32, usize);

#[derive(Default)]
struct Desk {
    queue: VecDeque<(Key, Box<dyn FnOnce() -> Option<Image> + Send>)>,
    /// None: queued, or being made.
    made: HashMap<Key, Option<Image>>,
    workers: usize,
}

static DESK: Mutex<Option<Desk>> = Mutex::new(None);
static DONE: Condvar = Condvar::new();
/// Pictures made and never drawn (the window resized meanwhile) go when there are this many.
const KEEP: usize = 48;

thread_local! {
    static GATHERING: Cell<bool> = const { Cell::new(false) };
}

fn with<R>(f: impl FnOnce(&mut Desk) -> R) -> R {
    f(lock().get_or_insert_default())
}

fn lock() -> MutexGuard<'static, Option<Desk>> {
    DESK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Run `draw` for the bodies it would make: they're made here, and nothing of them is drawn.
pub fn gather(ctx: &Context, draw: impl FnOnce()) {
    with(|d| {
        if d.made.values().filter(|m| m.is_some()).count() > KEEP {
            d.made.retain(|_, m| m.is_none());
        }
    });
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            GATHERING.set(false);
        }
    }
    let _off = Off;
    GATHERING.set(true);
    // (the knobs on them the same way)
    for w in qrs_ui::knob_art::gather(draw) {
        let key = (paint::key_of(("knob", &w)), 0, 0);
        put(ctx, key, move || {
            w.make();
            None
        });
    }
}

/// Whether any body sent off isn't done yet.
pub fn waiting() -> bool {
    with(|d| d.made.values().any(|m| m.is_none()))
}

/// The body `key`, as `paint::texture` (Store::Face): from the threads if it was sent to them, else made now by
/// `job`'s job.
#[track_caller]
pub fn texture(ctx: &Context, key: u64, job: impl FnOnce() -> Job) -> TextureId {
    let k: Key = (key, ctx.pixels_per_point().to_bits(), qrs_ui::theme::generation());
    if GATHERING.get() {
        if !paint::has(ctx, Store::Face, key) {
            send(ctx, k, job);
        }
        return TextureId::default();
    }
    paint::texture(ctx, Store::Face, key, || take(&k).unwrap_or_else(|| job()())).0
}

fn send(ctx: &Context, k: Key, job: impl FnOnce() -> Job) {
    if with(|d| d.made.contains_key(&k)) {
        return;
    }
    let (job, art) = (job(), qrs_ui::theme::dark_in_art());
    // (as the page draws it: in the art's colours, its print at its own size)
    put(ctx, k, move || {
        Some(qrs_ui::text::fixed(|| {
            if art { qrs_ui::theme::in_art(job) } else { job() }
        }))
    });
}

/// A job on the queue, and a thread more for it if there may be one.
fn put(ctx: &Context, k: Key, job: impl FnOnce() -> Option<Image> + Send + 'static) {
    with(|d| {
        d.made.insert(k, None);
        d.queue.push_back((k, Box::new(job)));
        let most = std::thread::available_parallelism()
            .map_or(2, |n| n.get() / 2)
            .clamp(1, 4);
        if d.workers < most {
            let ctx = ctx.clone();
            let up = std::thread::Builder::new()
                .name("qrs-faces".into())
                .spawn(move || work(ctx));
            d.workers += up.is_ok() as usize;
        }
    });
}

fn work(ctx: Context) {
    loop {
        let Some((k, job)) = with(|d| {
            let next = d.queue.pop_front();
            d.workers -= next.is_none() as usize;
            next
        }) else {
            return;
        };
        let img = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
            .ok()
            .flatten();
        let last = with(|d| {
            match img {
                Some(i) => d.made.insert(k, Some(i)),
                None => d.made.remove(&k), // (a knob's, kept with the knobs; or the page makes it, and says what's wrong)
            };
            d.made.values().all(|m| m.is_some())
        });
        DONE.notify_all();
        if last {
            ctx.request_repaint();
        }
    }
}

/// A body sent to the threads, waited for if one has it in hand; None if none was, or no thread has got to it.
fn take(k: &Key) -> Option<Image> {
    let mut g = lock();
    loop {
        let d = g.as_mut()?;
        match d.made.get(k) {
            None => return None,
            Some(Some(_)) => return d.made.remove(k).flatten(),
            Some(None) if d.queue.iter().any(|q| q.0 == *k) => {
                d.queue.retain(|q| q.0 != *k);
                d.made.remove(k);
                return None;
            }
            Some(None) => g = DONE.wait(g).unwrap_or_else(|e| e.into_inner()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    /// Bodies asked for while gathering are made on other threads, once each, and drawn from there; one nobody sent
    /// is made where it's drawn.
    #[test]
    fn what_a_page_lacks_is_made_on_other_threads() {
        let (made, here) = (Arc::new(AtomicUsize::new(0)), std::thread::current().id());
        let job = |apart: bool| {
            let made = made.clone();
            move || {
                Box::new(move || {
                    assert_eq!(std::thread::current().id() != here, apart);
                    made.fetch_add(1, SeqCst);
                    Image::new(3, 2)
                }) as Job
            }
        };
        let ctx = Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let ctx = ui.ctx();
            gather(ctx, || {
                for k in [901, 902, 903, 901] {
                    texture(ctx, k, job(true));
                }
            });
            while waiting() {
                std::thread::yield_now();
            }
            for k in [901, 902, 903] {
                assert_ne!(texture(ctx, k, job(true)), TextureId::default());
            }
            assert_eq!(made.load(SeqCst), 3);
            texture(ctx, 904, job(false));
            // (there already: nothing to send)
            gather(ctx, || _ = texture(ctx, 904, job(true)));
            assert_eq!(made.load(SeqCst), 4);
        });
        out.textures_delta.clear();
    }
}
