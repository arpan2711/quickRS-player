//! PDF pages from egui's triangles (P54.22, D360): a page drawn by the app's own egui code is rasterized here, on the
//! CPU, into a grey picture at print resolution, and the pictures go into a PDF with their words as an invisible text
//! layer (so the file can be searched and its text copied). No GPU and no window: it runs on any thread.
//!
//! The PDF is written by hand (one font, Helvetica, never embedded: it is only used invisibly; images in Flate), so
//! there is no PDF crate to carry.

use std::collections::HashMap;
use std::io::Write;
use std::sync::Arc;

use eframe::egui::epaint::{
    ClippedPrimitive, ColorImage, ImageData, Primitive, TextureId, textures::TexturesDelta,
};

/// The textures egui's meshes sample (its font atlas), kept up to date from each pass's delta. Cloning is cheap (the
/// images are shared until a later delta changes one), so each page keeps the atlas it was drawn with.
#[derive(Clone, Default)]
pub struct Textures(HashMap<TextureId, Arc<ColorImage>>);

impl Textures {
    /// Take in a pass's texture changes (and clear them: egui insists every delta is handled).
    pub fn apply(&mut self, delta: &mut TexturesDelta) {
        for (id, d) in delta
            .set
            .iter()
            .flat_map(|(id, ds)| ds.iter().map(move |d| (id, d)))
        {
            let ImageData::Color(img) = &d.image;
            match d.pos {
                None => {
                    self.0.insert(*id, img.clone());
                }
                Some([x, y]) => {
                    if let Some(t) = self.0.get_mut(id) {
                        let t = Arc::make_mut(t);
                        let [tw, th] = t.size;
                        let [w, h] = img.size;
                        for row in 0..h.min(th.saturating_sub(y)) {
                            for col in 0..w.min(tw.saturating_sub(x)) {
                                t.pixels[(y + row) * tw + x + col] = img.pixels[row * w + col];
                            }
                        }
                    }
                }
            }
        }
        for id in &delta.free {
            self.0.remove(id);
        }
        delta.clear();
    }

    /// The texture's premultiplied colour at `uv` (0..1), bilinear; white where there's no such texture.
    fn sample(img: Option<&ColorImage>, u: f32, v: f32) -> [f32; 4] {
        let Some(img) = img else {
            return [1.0; 4];
        };
        let [w, h] = img.size;
        if w == 0 || h == 0 {
            return [1.0; 4];
        }
        let x = (u * w as f32 - 0.5).clamp(0.0, (w - 1) as f32);
        let y = (v * h as f32 - 0.5).clamp(0.0, (h - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let px = |x: usize, y: usize| img.pixels[y * w + x].to_array();
        let (a, b, c, d) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
        let mut out = [0.0; 4];
        for (i, o) in out.iter_mut().enumerate() {
            let top = a[i] as f32 * (1.0 - fx) + b[i] as f32 * fx;
            let bot = c[i] as f32 * (1.0 - fx) + d[i] as f32 * fx;
            *o = (top * (1.0 - fy) + bot * fy) / 255.0;
        }
        out
    }
}

/// egui's triangles drawn on white, `w` x `h` pixels at `ppp` pixels per point: a grey picture, a byte a pixel
/// (0 black). Blended as egui's own renderer does (premultiplied colour, in gamma space), each colour taken to its
/// lightness (Rec. 709).
pub fn raster(prims: &[ClippedPrimitive], tex: &Textures, w: usize, h: usize, ppp: f32) -> Vec<u8> {
    let mut img = vec![1.0f32; w * h];
    for cp in prims {
        let Primitive::Mesh(mesh) = &cp.primitive else {
            continue;
        };
        let clip = cp.clip_rect;
        let (cx0, cy0) = ((clip.min.x * ppp).max(0.0), (clip.min.y * ppp).max(0.0));
        let (cx1, cy1) = ((clip.max.x * ppp).min(w as f32), (clip.max.y * ppp).min(h as f32));
        if cx0 >= cx1 || cy0 >= cy1 {
            continue;
        }
        let texture = tex.0.get(&mesh.texture_id).map(|a| a.as_ref());
        for tri in mesh.indices.chunks_exact(3) {
            let v = [
                &mesh.vertices[tri[0] as usize],
                &mesh.vertices[tri[1] as usize],
                &mesh.vertices[tri[2] as usize],
            ];
            let p: [(f32, f32); 3] = [0, 1, 2].map(|i| (v[i].pos.x * ppp, v[i].pos.y * ppp));
            let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[1].1 - p[0].1) * (p[2].0 - p[0].0);
            if area.abs() < 1e-6 {
                continue;
            }
            let minx = p.iter().map(|q| q.0).fold(f32::MAX, f32::min).max(cx0).floor() as i64;
            let maxx = p.iter().map(|q| q.0).fold(f32::MIN, f32::max).min(cx1).ceil() as i64;
            let miny = p.iter().map(|q| q.1).fold(f32::MAX, f32::min).max(cy0).floor() as i64;
            let maxy = p.iter().map(|q| q.1).fold(f32::MIN, f32::max).min(cy1).ceil() as i64;
            let cols: [[f32; 4]; 3] = [0, 1, 2].map(|i| v[i].color.to_array().map(|c| c as f32 / 255.0));
            let edge = |a: (f32, f32), b: (f32, f32), x: f32, y: f32| {
                (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0)
            };
            for y in miny.max(0)..maxy.min(h as i64) {
                let fy = y as f32 + 0.5;
                if fy < cy0 || fy >= cy1 {
                    continue;
                }
                for x in minx.max(0)..maxx.min(w as i64) {
                    let fx = x as f32 + 0.5;
                    if fx < cx0 || fx >= cx1 {
                        continue;
                    }
                    let w0 = edge(p[1], p[2], fx, fy) / area;
                    let w1 = edge(p[2], p[0], fx, fy) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let u = w0 * v[0].uv.x + w1 * v[1].uv.x + w2 * v[2].uv.x;
                    let vv = w0 * v[0].uv.y + w1 * v[1].uv.y + w2 * v[2].uv.y;
                    let t = Textures::sample(texture, u, vv);
                    let mut src = [0.0f32; 4];
                    for (i, s) in src.iter_mut().enumerate() {
                        *s = (w0 * cols[0][i] + w1 * cols[1][i] + w2 * cols[2][i]) * t[i];
                    }
                    let grey = 0.2126 * src[0] + 0.7152 * src[1] + 0.0722 * src[2];
                    let d = &mut img[y as usize * w + x as usize];
                    *d = (grey + *d * (1.0 - src[3])).clamp(0.0, 1.0);
                }
            }
        }
    }
    img.into_iter().map(|g| (g * 255.0 + 0.5) as u8).collect()
}

/// Words on a page, invisible over the picture: from the left and top, in PDF points, `size` points high.
#[derive(Clone, Debug, PartialEq)]
pub struct Words {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub text: String,
}

/// One page: its size in points and its picture (grey, a byte a pixel, `px` wide and high).
pub struct Page {
    pub w_pt: f32,
    pub h_pt: f32,
    pub px: (usize, usize),
    pub grey: Vec<u8>,
    pub words: Vec<Words>,
}

/// `s` in Windows-1252 (Helvetica's WinAnsiEncoding), as a PDF string's bytes: ( ) \ escaped, a character it hasn't
/// as "?".
fn ansi(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for ch in s.chars() {
        let b = match ch {
            '\u{20}'..='\u{7e}' | '\u{a0}'..='\u{ff}' => ch as u32 as u8,
            '€' => 0x80,
            '‚' => 0x82,
            '„' => 0x84,
            '…' => 0x85,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            '™' => 0x99,
            _ => b'?',
        };
        if matches!(b, b'(' | b')' | b'\\') {
            out.push(b'\\');
        }
        out.push(b);
    }
    out
}

/// A text string for the document's information (any characters): UTF-16 with its byte order mark, in hex.
fn utf16_hex(s: &str) -> String {
    let mut out = String::from("<FEFF");
    for u in s.encode_utf16() {
        out.push_str(&format!("{u:04X}"));
    }
    out.push('>');
    out
}

fn deflate(bytes: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(bytes);
    e.finish().unwrap_or_default()
}

/// The PDF file of `pages`, with its title and author.
pub fn write(pages: &[Page], title: &str, author: &str) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::new();
    // objects: 1 catalog, 2 pages, 3 font, 4 info, then per page: page, content, image
    let n_obj = 4 + 3 * pages.len();
    let mut obj = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 5 + 3 * i)).collect();
    obj(
        &mut out,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        )
        .as_bytes(),
    );
    obj(
        &mut out,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    );
    obj(
        &mut out,
        format!(
            "<< /Title {} /Author {} /Creator (quickRS) /Producer (quickRS) >>",
            utf16_hex(title),
            utf16_hex(author)
        )
        .as_bytes(),
    );
    for (i, pg) in pages.iter().enumerate() {
        let (page_id, content_id, image_id) = (5 + 3 * i, 6 + 3 * i, 7 + 3 * i);
        obj(
            &mut out,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Contents {content_id} 0 R \
                 /Resources << /Font << /F1 3 0 R >> /XObject << /Im{page_id} {image_id} 0 R >> >> >>",
                pg.w_pt, pg.h_pt
            )
            .as_bytes(),
        );
        let mut c: Vec<u8> =
            format!("q {:.2} 0 0 {:.2} 0 0 cm /Im{page_id} Do Q\n", pg.w_pt, pg.h_pt).into_bytes();
        for wd in &pg.words {
            // (render mode 3: invisible, there to be found and copied)
            c.extend_from_slice(
                format!(
                    "BT 3 Tr /F1 {:.2} Tf 1 0 0 1 {:.2} {:.2} Tm (",
                    wd.size,
                    wd.x,
                    pg.h_pt - wd.y - wd.size * 0.8
                )
                .as_bytes(),
            );
            c.extend_from_slice(&ansi(&wd.text));
            c.extend_from_slice(b") Tj ET\n");
        }
        let mut body = format!("<< /Length {} >>\nstream\n", c.len()).into_bytes();
        body.extend_from_slice(&c);
        body.extend_from_slice(b"\nendstream");
        obj(&mut out, &body);
        let z = deflate(&pg.grey);
        let mut body = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 \
             /Interpolate true /Filter /FlateDecode /Length {} >>\nstream\n",
            pg.px.0,
            pg.px.1,
            z.len()
        )
        .into_bytes();
        body.extend_from_slice(&z);
        body.extend_from_slice(b"\nendstream");
        obj(&mut out, &body);
    }
    debug_assert_eq!(offsets.len(), n_obj);
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", n_obj + 1).as_bytes());
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 4 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            n_obj + 1
        )
        .as_bytes(),
    );
    out
}

/// A PDF this module wrote, read back (tests): its page count and the words on each page.
#[cfg(test)]
pub fn read_back(pdf: &[u8]) -> (usize, Vec<String>) {
    let s = String::from_utf8_lossy(pdf);
    let count = s
        .split("/Type /Pages")
        .nth(1)
        .and_then(|r| r.split("/Count ").nth(1))
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let words = s
        .split(") Tj")
        .filter_map(|w| {
            w.rsplit_once(" Tm (")
                .map(|(_, t)| t.replace("\\(", "(").replace("\\)", ")"))
        })
        .collect();
    (count, words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::epaint::{Color32, Mesh, Rect, pos2};

    #[test]
    fn a_black_square_on_white() {
        let mut mesh = Mesh::default();
        mesh.add_colored_rect(Rect::from_min_max(pos2(2.0, 2.0), pos2(6.0, 6.0)), Color32::BLACK);
        let prims = vec![ClippedPrimitive {
            clip_rect: Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 10.0)),
            primitive: Primitive::Mesh(mesh),
        }];
        // two pixels a point: the square is pixels 4..12
        let g = raster(&prims, &Textures::default(), 20, 20, 2.0);
        assert_eq!(g[5 * 20 + 5], 0);
        assert_eq!(g[11 * 20 + 11], 0);
        assert_eq!(g[12 * 20 + 12], 255);
        assert_eq!(g[3 * 20 + 3], 255);
        assert_eq!(
            g.iter().filter(|&&p| p == 0).count(),
            64,
            "every pixel once, the edges not twice"
        );
        // half see-through grey over white
        let mut mesh = Mesh::default();
        mesh.add_colored_rect(
            Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 10.0)),
            Color32::from_black_alpha(128),
        );
        let prims = vec![ClippedPrimitive {
            clip_rect: Rect::from_min_max(pos2(0.0, 0.0), pos2(5.0, 10.0)),
            primitive: Primitive::Mesh(mesh),
        }];
        let g = raster(&prims, &Textures::default(), 20, 20, 2.0);
        assert!((g[0] as i32 - 127).abs() <= 1, "{}", g[0]);
        assert_eq!(g[15], 255, "clipped");
    }

    #[test]
    fn pages_and_words_read_back() {
        let page = |t: &str| Page {
            w_pt: 595.28,
            h_pt: 841.89,
            px: (4, 4),
            grey: vec![255; 16],
            words: vec![Words {
                x: 36.0,
                y: 36.0,
                size: 12.0,
                text: t.into(),
            }],
        };
        let pdf = write(
            &[page("Song (live) — Bänd"), page("Page 2 of 2")],
            "Song ☆",
            "Bänd",
        );
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let (n, words) = read_back(&pdf);
        assert_eq!(n, 2);
        assert_eq!(words.len(), 2);
        assert!(words[0].starts_with("Song (live) "));
        assert_eq!(words[1], "Page 2 of 2");
        // the cross-reference table points at each object
        let s = String::from_utf8_lossy(&pdf);
        let xref: usize = s
            .rsplit("startxref\n")
            .next()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(pdf[xref..].starts_with(b"xref"));
        assert!(
            s.contains("/Title <FEFF0053006F006E006700202606>"),
            "the title in UTF-16"
        );
    }
}
