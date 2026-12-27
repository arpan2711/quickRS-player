//! How pygame-ce 2.5 lays out one line of text, so a line here is the Python app's to the pixel: SDL_ttf 2.24's
//! `TTF_Size_Internal` and `Render_Line`, shaped by HarfBuzz over FreeType (`hb_ft`, `FT_LOAD_DEFAULT`).
//!
//! - The size: `FT_Set_Char_Size(px * 64)` at 72 dpi, so the scale is `FT_DivFix(px * 64, upem)`; ascent, descent and
//!   height are `FT_CEIL(FT_MulFix(...))` of the font's hhea numbers (the height is of ascender - descender, not the
//!   sum of the rounded two).
//! - Each glyph advances by its scaled advance plus HarfBuzz's GPOS kerning (26.6), the two rounded together to
//!   whole pixels, so each gap between letters is within half a pixel of the font's own (R2 M3; pygame rounds the
//!   advance alone and floors the pen, which cut a kerning of a tenth of a pixel to a whole one: "Every thing"). A
//!   second change from pygame (D930): the word space rounds up where rounding would cut it under 90% of the font's (Manrope's 2.4 px
//!   at 12 px came out 2: "Savedlicks").
//! - A glyph is drawn with its origin on the whole pixel `FT_FLOOR(pen)`; the line's box spans every glyph's ink box
//!   (the control box, floored and ceiled as FreeType presets a bitmap) and the pen's end, from x 0 and y 0 to at
//!   least the font's height.
//!
//! Synthetic bold (pygame's `SysFont(bold=True)` for a family without a bold file, Segoe UI Symbol) widens each
//! glyph by `ppem / 10` pixels as SDL_ttf does.

use harfrust::font::{BuiltinFontFuncs, FontFuncs};
use harfrust::{FontRef, GlyphId, ShapeOptions, ShaperData, UnicodeBuffer};
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};

/// One font file.
pub struct Face {
    font: FontRef<'static>,
    shaper: ShaperData,
    upem: i64,
    asc: i64,
    desc: i64,
    /// U+0020's glyph.
    space: GlyphId,
}

/// A line of text laid out: its box in whole pixels, its baseline from the box's top, and each glyph's origin from
/// the box's left (in the shaper's glyph order, with the char index each glyph's cluster starts at).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub w: i32,
    pub h: i32,
    pub base: i32,
    pub glyphs: Vec<(usize, i32)>,
}

/// `FT_MulFix`: `a * b / 65536`, rounded, the sign apart.
fn mul_fix(a: i64, b: i64) -> i64 {
    let p = (a * b).abs();
    let r = (p + 0x8000) >> 16;
    if (a < 0) != (b < 0) { -r } else { r }
}

/// `FT_CEIL` of a 26.6 value, in pixels.
fn ceil6(v: i64) -> i64 {
    (v + 63) >> 6
}

/// `FT_FLOOR` of a 26.6 value, in pixels.
fn floor6(v: i64) -> i64 {
    v >> 6
}

/// HarfBuzz's advances from FreeType: the hinted advance, already in 26.6.
struct Hinted<'a> {
    face: &'a Face,
    scale: i64,
    bold: i64,
}

impl FontFuncs for Hinted<'_> {
    fn advance_width(&mut self, _: &BuiltinFontFuncs, glyph: GlyphId) -> i32 {
        (self.face.advance(glyph, self.scale) + self.bold) as i32
    }
}

impl Face {
    pub fn new(bytes: &'static [u8]) -> Option<Face> {
        let font = FontRef::new(bytes).ok()?;
        let m = font.metrics(Size::unscaled(), LocationRef::default());
        let shaper = ShaperData::new(&font);
        let space = font.charmap().map(' ').unwrap_or_default();
        Some(Face {
            upem: m.units_per_em as i64,
            asc: m.ascent as i64,
            desc: m.descent as i64,
            shaper,
            space,
            font,
        })
    }

    /// FreeType's scale for a `px`-pixel size (16.16, font units to 26.6).
    fn scale(&self, px: i64) -> i64 {
        (px * 64 * 65536 + self.upem / 2) / self.upem
    }

    /// (ascent, descent, height) in pixels at `px`, as SDL_ttf's `TTF_initFontMetrics` (descent is negative).
    pub fn metrics(&self, px: i32) -> (i32, i32, i32) {
        let s = self.scale(px as i64);
        (
            ceil6(mul_fix(self.asc, s)) as i32,
            ceil6(mul_fix(self.desc, s)) as i32,
            ceil6(mul_fix(self.asc - self.desc, s)) as i32,
        )
    }

    /// A glyph's advance in 26.6 before any rounding.
    fn raw_advance(&self, glyph: GlyphId, scale: i64) -> i64 {
        let adv = self
            .font
            .glyph_metrics(Size::unscaled(), LocationRef::default())
            .advance_width(glyph)
            .unwrap_or(0.0) as i64;
        mul_fix(adv, scale)
    }

    /// A glyph's hinted advance in 26.6: the scaled advance rounded to whole pixels (the space's up, D930, where the
    /// rounded one would be under 90% of it, and never under 3 px below 13 px: D978, "CARRYON").
    fn advance(&self, glyph: GlyphId, scale: i64) -> i64 {
        let adv = self
            .font
            .glyph_metrics(Size::unscaled(), LocationRef::default())
            .advance_width(glyph)
            .unwrap_or(0.0) as i64;
        let adv = mul_fix(adv, scale);
        let rounded = (adv + 32) & !63;
        if glyph != self.space {
            return rounded;
        }
        let space = if rounded * 10 < adv * 9 {
            (adv + 63) & !63
        } else {
            rounded
        };
        // (the size in pixels, back from the scale)
        let px = (scale * self.upem + (1 << 21)) >> 22;
        if px < 13 { space.max(3 * 64) } else { space }
    }

    /// A glyph's ink box in pixels from its origin, (left, width, top, rows), as FreeType presets its bitmap.
    fn ink(&self, glyph: GlyphId, scale: i64) -> (i64, i64, i64, i64) {
        let gm = self.font.glyph_metrics(Size::unscaled(), LocationRef::default());
        let Some(b) = gm.bounds(glyph) else {
            return (0, 0, 0, 0);
        };
        if b.x_max <= b.x_min && b.y_max <= b.y_min {
            return (0, 0, 0, 0);
        }
        let f = |v: f32| mul_fix(v as i64, scale);
        let (x0, x1, y0, y1) = (f(b.x_min), f(b.x_max), f(b.y_min), f(b.y_max));
        let (left, top) = (floor6(x0), ceil6(y1));
        (left, ceil6(x1) - left, top, top - floor6(y0))
    }

    /// `c`'s advance in whole pixels at `px`, as pygame's `Font.metrics` gives it (synthetic bold adds its overhang).
    pub fn advance_px(&self, c: char, px: i32, bold: bool) -> i32 {
        let g = self.font.charmap().map(c).unwrap_or_default();
        let over = if bold { px / 10 } else { 0 };
        ((self.advance(g, self.scale(px as i64)) >> 6) as i32) + over
    }

    /// Whether the font maps `c` to a glyph.
    pub fn has(&self, c: char) -> bool {
        self.font.charmap().map(c).is_some_and(|g| g.to_u32() != 0)
    }

    /// `text` at `px` pixels, laid out as pygame lays it out (`bold`: SDL_ttf's synthetic bold).
    pub fn layout(&self, text: &str, px: i32, bold: bool) -> Line {
        self.layout_digits(text, px, bold, false)
    }

    /// `layout`, or (`steady`, D935) with every digit in a cell of one width, centred in it, so a changing number
    /// keeps still. The cell is the "0"'s advance, the widest digit's in every weight (Manrope's own tabular cell is
    /// narrower, for narrower figures that egui can't draw: in it, bold zeros almost touched).
    pub fn layout_digits(&self, text: &str, px: i32, bold: bool, steady: bool) -> Line {
        let scale = self.scale(px as i64);
        let (ascent, _, height) = self.metrics(px);
        let overhang = if bold { (px / 10) as i64 } else { 0 };
        let mut funcs = Hinted {
            face: self,
            scale,
            bold: overhang * 64,
        };
        let hb_scale = ((scale * self.upem + 32768) >> 16) as i32;
        let shaper = self.shaper.shaper(&self.font).build();
        let mut buf = UnicodeBuffer::new();
        buf.push_str(text);
        buf.guess_segment_properties();
        let out = shaper.shape(
            buf,
            ShapeOptions::new()
                .scale(Some(hb_scale))
                .font_funcs(Some(&mut funcs)),
        );
        let digits: [GlyphId; 10] = std::array::from_fn(|d| {
            let c = char::from(b'0' + d as u8);
            self.font.charmap().map(c).unwrap_or_default()
        });
        let cell = self.advance(digits[0], scale) + overhang * 64;
        // char index of each byte offset (clusters are byte offsets)
        let starts: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
        let (mut minx, mut maxx, mut miny, mut maxy) = (0i64, 0i64, 0i64, height as i64);
        let mut x = 0i64;
        let mut pens = Vec::new();
        for (info, pos) in out.glyph_infos().iter().zip(out.glyph_positions()) {
            let gid = GlyphId::new(info.glyph_id);
            let pen = if steady && digits.contains(&gid) {
                // (its cell instead of its advance and kerning)
                let own = self.advance(gid, scale) + overhang * 64;
                let pen = x + (cell - own) / 2;
                x += cell;
                pen
            } else {
                // (the shaper's advance is the hinted one plus kerning: the two parts rounded as one, so the pen
                // stays on whole pixels and no gap is off by more than half of one)
                let mut adv = pos.x_advance as i64;
                if gid != self.space {
                    adv += self.raw_advance(gid, scale) - self.advance(gid, scale);
                }
                let pen = x + ((pos.x_offset as i64 + 32) & !63);
                x += (adv + 32) & !63;
                pen
            };
            let (left, mut width, top, rows) = self.ink(gid, scale);
            if width > 0 || rows > 0 {
                width += overhang;
            }
            let gx = floor6(pen) + left;
            let gy = ascent as i64 - top;
            minx = minx.min(gx);
            maxx = maxx.max(gx + width);
            miny = miny.min(gy);
            maxy = maxy.max(gy + rows);
            let ci = starts.partition_point(|&b| b < info.cluster as usize);
            pens.push((ci, floor6(pen)));
        }
        maxx = maxx.max(floor6(x));
        let xstart = -minx.min(0);
        let ystart = -miny.min(0);
        Line {
            w: (maxx - minx) as i32,
            h: (maxy - miny) as i32,
            base: (ystart + ascent as i64) as i32,
            glyphs: pens.into_iter().map(|(c, p)| (c, (xstart + p) as i32)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Manrope-Medium.ttf");
    const BOLD: &[u8] = include_bytes!("../../../assets/fonts/Manrope-Bold.ttf");

    /// pygame-ce 2.5.8 (`Font.get_height/get_ascent`, `Font.size`) on these strings.
    #[test]
    fn like_pygame() {
        let m = Face::new(MEDIUM).unwrap();
        assert_eq!(m.metrics(11), (12, -3, 16));
        assert_eq!(m.metrics(12), (13, -3, 17));
        assert_eq!(m.metrics(16), (18, -4, 22));
        let _ = BOLD;
    }

    /// R2 M3: every step from a letter to the next is within half a pixel of the font's own (advance plus kerning,
    /// unrounded): no gap a whole pixel wider or narrower than its neighbours'.
    #[test]
    fn letter_gaps_are_even() {
        let words = [
            "Everything",
            "rhythm",
            "Condenser",
            "Master",
            "Clean low",
            "Script Phase",
        ];
        for bytes in [MEDIUM, BOLD] {
            let f = Face::new(bytes).unwrap();
            for px in 9..=24 {
                let scale = f.scale(px as i64);
                let shaper = f.shaper.shaper(&f.font).build();
                let hb_scale = ((scale * f.upem + 32768) >> 16) as i32;
                for word in words {
                    let mut buf = UnicodeBuffer::new();
                    buf.push_str(word);
                    buf.guess_segment_properties();
                    let mut funcs = Hinted {
                        face: &f,
                        scale,
                        bold: 0,
                    };
                    let out = shaper.shape(
                        buf,
                        ShapeOptions::new()
                            .scale(Some(hb_scale))
                            .font_funcs(Some(&mut funcs)),
                    );
                    let got = f.layout(word, px, false).glyphs;
                    for (i, (info, pos)) in out.glyph_infos().iter().zip(out.glyph_positions()).enumerate() {
                        let gid = GlyphId::new(info.glyph_id);
                        if i + 1 == got.len() || gid == f.space {
                            continue;
                        }
                        let kern = pos.x_advance as i64 - f.advance(gid, scale);
                        let own = (f.raw_advance(gid, scale) + kern) as f64 / 64.0;
                        let step = (got[i + 1].1 - got[i].1) as f64;
                        assert!(
                            (step - own).abs() <= 0.5 + 1e-6,
                            "{word} at {px} px, letter {i}: {step} px for {own:.2}"
                        );
                    }
                }
            }
        }
    }

    /// D930: no word gap is drawn under 90% of the font's space (0.2 em in Manrope), at 9-24 px, in any weight; a
    /// space that rounds close enough keeps pygame's width, and the letters inside a word stand as the word's own do.
    #[test]
    fn word_gaps_are_never_cut_short() {
        let text = "Saved licks, all songs: 4 of 6 missed in the last run";
        let weights: [&'static [u8]; 4] = [
            MEDIUM,
            include_bytes!("../../../assets/fonts/Manrope-SemiBold.ttf"),
            BOLD,
            include_bytes!("../../../assets/fonts/Manrope-ExtraBold.ttf"),
        ];
        for bytes in weights {
            let f = Face::new(bytes).unwrap();
            let mut old = Face::new(bytes).unwrap();
            old.space = GlyphId::new(u32::MAX); // (no glyph: no space is rounded up)
            for px in 9..=24 {
                let font_space = 0.2 * px as f64;
                let gap = f.advance_px(' ', px, false);
                assert!(
                    gap as f64 >= 0.9 * font_space,
                    "{px} px: a {gap} px space for {font_space}"
                );
                // (only ever up, and only where rounding to the nearest is too little)
                let nearest = font_space.round() as i32;
                if px < 13 {
                    assert_eq!(gap, 3, "{px} px");
                } else if nearest as f64 >= 0.9 * font_space {
                    assert_eq!(gap, nearest, "{px} px");
                }
                // against the same face without the rule (pygame's layout): each word moves as one, by the pixels
                // its spaces gained
                let x = f.layout(text, px, false).glyphs;
                let was = old.layout(text, px, false).glyphs;
                assert_eq!(x.len(), text.len());
                let step = gap - old.advance_px(' ', px, false);
                let mut spaces = 0;
                for (i, c) in text.chars().enumerate() {
                    assert_eq!(x[i].1 - was[i].1, spaces * step, "{px} px: {c:?} at {i}");
                    if c == ' ' {
                        spaces += 1;
                        let drawn = x[i + 1].1 - x[i].1;
                        assert!(
                            drawn as f64 >= 0.9 * font_space,
                            "{px} px: a {drawn} px gap at {i}"
                        );
                    }
                }
            }
        }
    }
}
