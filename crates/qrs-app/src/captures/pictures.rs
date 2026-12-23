//! The pictures of captures: TONE3000's photo of the gear, kept small in `captures/pictures` when a tone is
//! downloaded (or its words are fetched for captures you have already: `tone3000::fill`), or a picture lying beside
//! the files in the player's NAM folder. Read, cut to shape and rounded on a thread, drawn one texel to a pixel.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};

use eframe::egui;
use egui::{ColorImage, TextureHandle, TextureId, TextureOptions};
use qrs_ui::raster::Mask;

use super::{Item, Library};

/// A kept picture's longest side (px), and the largest one taken.
const KEEP_PX: u32 = 900;
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TEXTURES: usize = 240;

/// A picture at a size: its file, width, height and corner radius (physical pixels).
type Key = (PathBuf, u32, u32, u32);

#[derive(Default)]
struct Inner {
    ready: HashMap<Key, (TextureHandle, u64)>,
    bad: HashSet<PathBuf>,
    queued: HashSet<Key>,
    queue: VecDeque<Key>,
    tick: u64,
    running: bool,
}

fn inner() -> &'static (Mutex<Inner>, Condvar) {
    static I: OnceLock<(Mutex<Inner>, Condvar)> = OnceLock::new();
    I.get_or_init(Default::default)
}

impl Library {
    /// Where an item's picture is.
    pub fn picture(&self, it: &Item) -> Option<PathBuf> {
        let i = it.image.as_deref()?;
        match i.strip_prefix('@') {
            Some(own) => Some(self.dir.join("pictures").join(own)),
            None => Some(self.folder.as_ref()?.join(i)),
        }
    }

    /// Keep a downloaded picture (made small) for a tone: what goes in `Item::image`.
    pub fn keep_picture(dir: &Path, tone_id: u64, bytes: &[u8]) -> Option<String> {
        let img = image::load_from_memory(bytes).ok()?;
        let img = if img.width().max(img.height()) > KEEP_PX {
            img.resize(KEEP_PX, KEEP_PX, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        let name = format!("t{tone_id}.jpg");
        let dir = dir.join("pictures");
        std::fs::create_dir_all(&dir).ok()?;
        let mut out = std::io::Cursor::new(Vec::new());
        // (a see-through picture stands on white, as on the site)
        let mut on = image::RgbImage::from_pixel(img.width(), img.height(), image::Rgb([255; 3]));
        for (to, from) in on.pixels_mut().zip(img.to_rgba8().pixels()) {
            let a = from[3] as u32;
            for c in 0..3 {
                to[c] = ((from[c] as u32 * a + 255 * (255 - a)) / 255) as u8;
            }
        }
        on.write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
        std::fs::write(dir.join(&name), out.into_inner()).ok()?;
        forget(&dir.join(&name));
        Some(format!("@{name}"))
    }

    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }
}

fn forget(p: &Path) {
    let mut g = inner().0.lock().unwrap_or_else(|e| e.into_inner());
    g.bad.remove(p);
    g.ready.retain(|k, _| k.0 != p);
}

/// Picture `p` filling a `w` x `h` box (physical pixels) with corners of radius `r`; None while it's read, or when it
/// can't be.
pub fn art(ctx: &egui::Context, p: &Path, w: u32, h: u32, r: u32) -> Option<TextureId> {
    if w == 0 || h == 0 {
        return None;
    }
    let k: Key = (p.to_path_buf(), w, h, r);
    let (m, cv) = inner();
    let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
    g.tick += 1;
    let tick = g.tick;
    if let Some((t, used)) = g.ready.get_mut(&k) {
        *used = tick;
        return Some(t.id());
    }
    if g.bad.contains(p) || !g.queued.insert(k.clone()) {
        return None;
    }
    g.queue.push_back(k);
    if !std::mem::replace(&mut g.running, true) {
        let ctx = ctx.clone();
        std::thread::spawn(move || work(ctx));
    }
    cv.notify_one();
    None
}

/// Whether pictures are still being read (screenshots wait for them).
#[cfg(feature = "shots")]
pub fn busy() -> bool {
    !inner()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .queued
        .is_empty()
}

fn work(ctx: egui::Context) {
    let (m, cv) = inner();
    // (the last file read, kept: the same picture is asked for at a few sizes at once)
    let mut last: Option<(PathBuf, image::RgbaImage)> = None;
    loop {
        let k = {
            let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                // (newest first: what's on screen before what was scrolled past)
                if let Some(k) = g.queue.pop_back() {
                    break k;
                }
                g = cv.wait(g).unwrap_or_else(|e| e.into_inner());
            }
        };
        if last.as_ref().is_none_or(|(p, _)| *p != k.0) {
            last = read(&k.0).map(|i| (k.0.clone(), i));
        }
        let tex = last.as_ref().map(|(_, img)| {
            ctx.load_texture("capture-picture", cut(img, k.1, k.2, k.3), TextureOptions::LINEAR)
        });
        let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
        g.queued.remove(&k);
        let tick = g.tick;
        match tex {
            Some(t) => {
                g.ready.insert(k, (t, tick));
                if g.ready.len() > MAX_TEXTURES
                    && let Some(old) = g
                        .ready
                        .iter()
                        .min_by_key(|(_, (_, u))| *u)
                        .map(|(k, _)| k.clone())
                {
                    g.ready.remove(&old);
                }
            }
            None => {
                g.bad.insert(k.0);
            }
        }
        drop(g);
        ctx.request_repaint();
    }
}

fn read(p: &Path) -> Option<image::RgbaImage> {
    if std::fs::metadata(p).ok()?.len() > MAX_BYTES {
        return None;
    }
    let img = image::load_from_memory(&std::fs::read(p).ok()?).ok()?;
    let img = if img.width().max(img.height()) > KEEP_PX * 2 {
        img.thumbnail(KEEP_PX * 2, KEEP_PX * 2)
    } else {
        img
    };
    Some(img.to_rgba8())
}

/// The middle of a picture at a box's shape and size, its corners rounded.
fn cut(img: &image::RgbaImage, w: u32, h: u32, r: u32) -> ColorImage {
    let (iw, ih) = (img.width().max(1) as f32, img.height().max(1) as f32);
    let s = (w as f32 / iw).max(h as f32 / ih);
    let (cw, ch) = ((w as f32 / s).clamp(1.0, iw), (h as f32 / s).clamp(1.0, ih));
    let part = image::imageops::crop_imm(
        img,
        ((iw - cw) / 2.0) as u32,
        ((ih - ch) / 2.0) as u32,
        cw as u32,
        ch as u32,
    );
    let out = image::imageops::resize(&part.to_image(), w, h, image::imageops::FilterType::Triangle);
    let mask = Mask::rrect_full(w as usize, h as usize, r as f32);
    let mut rgba = out.into_raw();
    for (i, px) in rgba.chunks_exact_mut(4).enumerate() {
        let a = (mask.at(i % w as usize, i / w as usize) * 255.0 + 0.5) as u8;
        px[3] = px[3].min(a);
    }
    ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_kept_small_and_cut_to_shape() {
        let dir = std::env::temp_dir().join(format!("qrs-pictures-{}", std::process::id()));
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(2000, 1000, image::Rgba([200, 10, 10, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        assert_eq!(
            Library::keep_picture(&dir, 7, png.get_ref()).as_deref(),
            Some("@t7.jpg")
        );
        let img = read(&dir.join("pictures/t7.jpg")).unwrap();
        assert_eq!((img.width(), img.height()), (900, 450));
        let c = cut(&img, 60, 60, 12);
        assert_eq!(c.size, [60, 60]);
        assert_eq!(c.pixels[0].a(), 0, "rounded");
        assert!(c.pixels[30 * 60 + 30].r() > 180);
        assert_eq!(Library::keep_picture(&dir, 8, b"not a picture"), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
