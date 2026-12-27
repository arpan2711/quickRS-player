//! The lyric line over the highway's stage, without a plate (P60.2, D865-D866; owner: "just the text"): its colours
//! picked by the luminance of the sky behind it (the background's known colour there, `Highway::sky_ground`), light
//! words on a dark stage and dark words on a light one, each with a soft halo of the other tone, as subtitles do, so
//! it reads over the notes, strings and lights passing under it too.

use eframe::egui::Color32;

use super::gfx::luminance;

/// The luminance where light and dark words read alike (both ~4.6:1): over it, dark words.
pub const LIGHT_GROUND: f32 = 0.18;

/// What the karaoke line is drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LyricInk {
    /// The syllables sung already.
    pub sung: Color32,
    /// Those to come, and the next line.
    pub to_come: Color32,
    /// The one being sung.
    pub now: Color32,
    /// The halo round every word (the other tone) and its strength at the words' edges.
    pub halo: Color32,
    pub halo_a: f32,
}

/// The amber the dark themes light the sung syllable in, and a deep rust like Daylight's accent ink: the syllable
/// being sung when the theme's own accent wouldn't read on that sky.
const AMBER: Color32 = Color32::from_rgb(242, 181, 60);
const RUST: Color32 = Color32::from_rgb(140, 58, 0);

/// WCAG contrast ratio (1..21).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `a` with `b` laid over it at opacity `k` (sRGB, as the painter blends).
pub fn over(a: Color32, b: Color32, k: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

impl LyricInk {
    /// The ink for a line over `ground`; `accent` and `accent_ink` are the theme's (its accent on a dark sky, its ink
    /// on a light one, each only where it reads, else amber or rust).
    pub fn on(ground: Color32, accent: Color32, accent_ink: Color32) -> LyricInk {
        let l = luminance(ground);
        let light = l > LIGHT_GROUND;
        // (the halo is firmest where the sky is nearest the middle, where neither tone stands out by itself)
        let near = if light {
            1.0 - ((l - LIGHT_GROUND) / (1.0 - LIGHT_GROUND)).clamp(0.0, 1.0)
        } else {
            (l / LIGHT_GROUND).clamp(0.0, 1.0)
        };
        let halo_a = 0.55 + 0.35 * near;
        let (sung, to_come, halo, theirs, ours) = if light {
            (
                Color32::from_rgb(14, 18, 26),
                Color32::from_rgb(78, 86, 100),
                Color32::WHITE,
                accent_ink,
                RUST,
            )
        } else {
            (
                Color32::from_rgb(250, 250, 250),
                Color32::from_rgb(164, 172, 186),
                Color32::BLACK,
                accent,
                AMBER,
            )
        };
        let edge = over(ground, halo, halo_a);
        let now = if contrast(theirs, edge) >= 4.5 && contrast(theirs, sung) >= 1.6 {
            theirs
        } else {
            ours
        };
        LyricInk {
            sung,
            to_come,
            now,
            halo,
            halo_a,
        }
    }

    /// What the words' edges sit on: the sky under the halo.
    #[cfg(test)]
    pub fn edge(&self, ground: Color32) -> Color32 {
        over(ground, self.halo, self.halo_a)
    }
}

#[cfg(test)]
mod tests {
    use super::super::skin::every_sky;
    use super::*;
    use qrs_ui::theme::ThemeName;

    /// P60.2 (D865): on every sky the line can sit on (each background, Live through each of its stages and quiet,
    /// under each shade) and in every theme, the words read: against the sky under their halo, sung words at least
    /// 7:1, words to come and the syllable being sung at least 4.5:1; and even against the bare sky (the middle of a
    /// stroke) the sung words keep 4.5:1. The syllable being sung stays told apart from the sung ones.
    #[test]
    fn the_lyric_line_reads_on_every_background() {
        for th in ThemeName::ALL {
            let pal = th.palette();
            for (name, ground) in every_sky() {
                let ink = LyricInk::on(ground, pal.accent, pal.accent_ink);
                let edge = ink.edge(ground);
                let at = format!("{} on {name} ({ground:?})", th.key());
                let c = contrast(ink.sung, edge);
                assert!(c >= 7.0, "sung {c:.2}:1, {at}");
                let c = contrast(ink.to_come, edge);
                assert!(c >= 4.5, "to come {c:.2}:1, {at}");
                let c = contrast(ink.now, edge);
                assert!(c >= 4.5, "being sung {c:.2}:1, {at}");
                let c = contrast(ink.sung, ground);
                assert!(c >= 4.5, "sung on the bare sky {c:.2}:1, {at}");
                assert!(contrast(ink.now, ink.sung) >= 1.6, "being sung vs sung, {at}");
                assert!(contrast(ink.to_come, ink.sung) >= 1.8, "to come vs sung, {at}");
                assert!(
                    contrast(ink.halo, ink.sung) >= 7.0,
                    "the halo is the other tone, {at}"
                );
            }
        }
    }

    /// Light words on the dark stages, dark ones on the light highway.
    #[test]
    fn the_tone_follows_the_sky() {
        let pal = ThemeName::Midnight.palette();
        let dark = LyricInk::on(Color32::from_rgb(10, 12, 20), pal.accent, pal.accent_ink);
        assert!(luminance(dark.sung) > 0.8 && dark.halo == Color32::BLACK);
        let light = LyricInk::on(Color32::from_rgb(222, 228, 236), pal.accent, pal.accent_ink);
        assert!(luminance(light.sung) < 0.02 && light.halo == Color32::WHITE);
    }
}
