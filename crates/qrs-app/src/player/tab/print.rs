//! The tab as a PDF (P54.22, D360-D363): the whole song, written as it's in view (Tab, Both or Notation, with
//! whatever the player's `TabCtx` carries), on printable A4 pages, black on white, with a title block and page numbers.
//!
//! The page is the tab's own drawing (`TabView::ui` with `TabCtx::print`), not a second renderer: on the UI thread
//! (`lay_out`, between frames: it borrows the window scale and the theme for a moment) a headless egui context draws
//! each page at 300 dpi and tessellates it, which is quick; the pixels and the file (`Job::render`, `crate::pdf`) are
//! the slow part and go on a thread.

use eframe::egui;
use egui::{Align2, Color32, Rect, pos2, vec2};
use qrs_ui::text::{self, Style};

use super::{PRect, TabCtx, TabView, ipx, sc};
use crate::pdf;

/// A4 in PDF points (D360: A4 everywhere, Letter not offered; it prints on Letter scaled by a few percent).
pub const A4: (f32, f32) = (595.276, 841.89);
/// Print resolution.
pub const DPI: f32 = 300.0;
/// The page's margin (points): 12.7 mm.
const MARGIN: f32 = 36.0;
/// How wide the tab is laid out, in the app's scale-1 pixels: about a 1400-pixel window's tab, so its type comes
/// out at print sizes (fret numbers about 8.7 pt).
const LAYOUT_W: f64 = 900.0;

/// What the title block says.
#[derive(Clone, Debug, Default)]
pub struct Meta {
    pub title: String,
    pub artist: String,
    pub part: String,
    pub tuning: String,
    pub capo: i32,
    /// Beats a minute in the first bar (0: none).
    pub tempo: u32,
    /// Which notes it prints under dynamic difficulty (P54.39b, D580): "Every note", "Levelled to 60%, as played
    /// now"; empty for a chart with one level.
    pub level: String,
}

impl Meta {
    pub fn of(chart: &super::Chart) -> Meta {
        let arr = &chart.arr;
        // the first bar's, as the staff marks it (its "♩ = 65"), so the two agree
        let tempo = TabView::measures_of(chart)
            .first()
            .filter(|m| m.beats > 0 && m.end > m.start)
            .map(|m| (60.0 * m.beats as f64 / (m.end - m.start)).round())
            .filter(|b| (20.0..=400.0).contains(b))
            .map_or(0, |b| b as u32);
        Meta {
            title: arr.title.clone(),
            artist: arr.artist.clone(),
            part: arr.name.clone(),
            tuning: arr.tuning_name(),
            capo: arr.capo.max(0),
            tempo,
            level: String::new(),
        }
    }

    /// "Lead · E Standard · Capo 2 · 120 bpm · Tab"
    fn details(&self, score: super::Score) -> String {
        let mut parts: Vec<String> = Vec::new();
        for s in [&self.part, &self.tuning] {
            if !s.trim().is_empty() {
                parts.push(s.trim().to_string());
            }
        }
        if self.capo > 0 {
            parts.push(format!("Capo {}", self.capo));
        }
        if self.tempo > 0 {
            parts.push(format!("{} bpm", self.tempo));
        }
        parts.push(score.label().to_string());
        if !self.level.is_empty() {
            parts.push(self.level.clone());
        }
        parts.join("  \u{b7}  ")
    }

    /// The file's name as the save dialog offers it: "Artist - Title (Part).pdf", without characters Windows refuses.
    pub fn file_name(&self) -> String {
        let mut name = match (self.artist.trim(), self.title.trim()) {
            ("", "") => "Tab".to_string(),
            ("", t) => t.to_string(),
            (a, "") => a.to_string(),
            (a, t) => format!("{a} - {t}"),
        };
        if !self.part.trim().is_empty() {
            name.push_str(&format!(" ({})", self.part.trim()));
        }
        let clean: String = name
            .chars()
            .map(|c| {
                if "<>:\"/\\|?*".contains(c) || c.is_control() {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        format!("{}.pdf", clean.trim_end_matches(['.', ' ']))
    }
}

/// What a PDF of `c` holds, in the order the page draws it (P54.27, D455): the tab and / or the notation as written,
/// the rhythm row (the tab alone with rhythm notation on: under a staff the staff has the rhythm), the chord names
/// (or numbers, in the key), the lyric line. The same tests the tab's drawing makes (`TabView::layout`, the row
/// loop), on the `TabCtx` the export prints, so the row's label names what's printed.
pub fn contents(c: &TabCtx) -> Vec<&'static str> {
    let chart = c.chart;
    let mut v = Vec::new();
    if c.score.tab() {
        v.push("tab");
    }
    if c.score.staff() {
        v.push("notation");
    }
    if c.notation && c.ear.is_none() && chart.rhythm.is_some() && c.score.tab() && !c.score.staff() {
        v.push("rhythm");
    }
    let named = c.ear.is_none()
        && chart.chords.iter().enumerate().any(|(i, ch)| {
            !chart
                .chord_names
                .get(i)
                .map_or(ch.name.as_str(), |s| s.as_str())
                .trim()
                .is_empty()
        });
    if named {
        v.push(if c.numerals.is_some() {
            "chord numbers"
        } else {
            "chord names"
        });
    }
    if !c.lyrics.is_empty() {
        v.push("lyrics");
    }
    v
}

/// The export row's label (P54.27, D456): "Export tab + rhythm + lyrics as PDF…" when it all `fits`; else the first
/// few and a count ("Export tab + 2 more as PDF…"); else "Export as PDF…". Never cut mid-word.
pub fn export_label(items: &[&str], fits: impl Fn(&str) -> bool) -> String {
    const PLAIN: &str = "Export as PDF…";
    if items.is_empty() {
        return PLAIN.into();
    }
    let full = format!("Export {} as PDF…", items.join(" + "));
    if fits(&full) {
        return full;
    }
    for keep in (1..items.len()).rev() {
        let short = format!(
            "Export {} + {} more as PDF…",
            items[..keep].join(" + "),
            items.len() - keep
        );
        if fits(&short) {
            return short;
        }
    }
    PLAIN.into()
}

/// The pages drawn and tessellated, waiting to be rasterized and written.
pub struct Job {
    pages: Vec<(Vec<egui::ClippedPrimitive>, pdf::Textures, Vec<pdf::Words>)>,
    px: (usize, usize),
    ppp: f32,
    title: String,
    author: String,
}

impl Job {
    pub fn pages(&self) -> usize {
        self.pages.len()
    }

    /// Each page's grey picture (for a look at it, and the tests).
    pub fn rasters(&self) -> impl Iterator<Item = Vec<u8>> + '_ {
        self.pages
            .iter()
            .map(|(prims, tex, _)| pdf::raster(prims, tex, self.px.0, self.px.1, self.ppp))
    }

    pub fn size_px(&self) -> (usize, usize) {
        self.px
    }

    /// The PDF's bytes (slow: a few hundred ms a page in a release build; run it on a thread).
    pub fn render(self) -> Vec<u8> {
        let pages: Vec<pdf::Page> = self
            .pages
            .iter()
            .map(|(prims, tex, words)| pdf::Page {
                w_pt: A4.0,
                h_pt: A4.1,
                px: self.px,
                grey: pdf::raster(prims, tex, self.px.0, self.px.1, self.ppp),
                words: words.clone(),
            })
            .collect();
        pdf::write(&pages, &self.title, &self.author)
    }
}

/// Lay the song out on pages as `live` shows it (its chart, written as, rhythm, snap, chord names: every field the
/// player gives the tab carries over, so what a later task adds to `TabCtx`, lyrics, prints too), with the tab's bar
/// width, string spacing, compact rows and bars the same width (`look`; the zoom is left out: the type has a print size). UI thread only.
pub fn lay_out(live: &TabCtx, look: (f32, f32, bool, bool), meta: &Meta) -> Job {
    let ppp = (A4.0 - 2.0 * MARGIN) / A4.0 * (A4.0 * DPI / 72.0) / LAYOUT_W as f32;
    let px = (
        (A4.0 * DPI / 72.0).round() as usize,
        (A4.1 * DPI / 72.0).round() as usize,
    );
    // (the paper's scale and colours on this thread only: the window and other threads keep theirs, D448)
    qrs_ui::units::with_scale(ppp as f64, || {
        qrs_ui::theme::printing(|| draw_pages(live, look, meta, ppp, px))
    })
}

fn draw_pages(live: &TabCtx, look: (f32, f32, bool, bool), meta: &Meta, ppp: f32, px: (usize, usize)) -> Job {
    let ctx = egui::Context::default();
    text::install(&ctx);
    // (pixels from here on: the tab's own arithmetic is in whole pixels, `sc()` = this scale)
    let to_px = |pt: f32| pt * DPI / 72.0;
    let (page_w, page_h) = (px.0 as f64, px.1 as f64);
    let margin = to_px(MARGIN) as f64;
    let content_w = page_w - 2.0 * margin;
    let header_h = ipx(86.0);
    let footer_y = page_h - margin * 0.55;
    let mut tv = TabView::shaped(look.0, look.1, look.2).with_even(look.3);
    let input = || {
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2((page_w / ppp as f64) as f32, (page_h / ppp as f64) as f32),
            )),
            max_texture_side: Some(8192),
            ..Default::default()
        };
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(ppp);
        raw
    };
    // the well around the content (the tab pads it by 28 x 22 scale-1 pixels each side) as points
    let well = |top: f64, h: f64| {
        let (pad_x, pad_y) = (ipx(28.0), ipx(22.0));
        let r = PRect::new(
            margin - pad_x,
            top - pad_y,
            content_w + 2.0 * pad_x,
            h + 2.0 * pad_y,
        );
        Rect::from_min_size(
            pos2((r.x / sc()) as f32, (r.y / sc()) as f32),
            vec2((r.w / sc()) as f32, (r.h / sc()) as f32),
        )
    };
    let mut textures = pdf::Textures::default();
    let c0 = TabCtx {
        states: &[],
        now: -1e9,
        loop_ab: None,
        synth_t: None,
        playing: false,
        ear: None,
        held: None,
        print: Some((0, 0)),
        ..live.clone()
    };
    // a first pass lays the rows out: how many, how tall
    let mut out = ctx.run_ui(input(), |ui| {
        tv.ui(ui, &c0, well(margin + header_h, page_h), Rect::NOTHING);
    });
    textures.apply(&mut out.textures_delta);
    let n_rows = tv.rows.len().max(1);
    let row_h = tv.row_h.max(1.0);
    // (a row's foot is its own margin under the strings: rows go down to just above the page's foot)
    let bottom = footer_y - ipx(12.0);
    let first_fit = ((bottom - (margin + header_h)) / row_h).floor().max(1.0) as usize;
    let fit = ((bottom - margin) / row_h).floor().max(1.0) as usize;
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut r = 0;
    while r < n_rows {
        let n = if ranges.is_empty() { first_fit } else { fit };
        ranges.push((r, (r + n).min(n_rows) - 1));
        r += n;
    }
    let n_pages = ranges.len();
    let author = meta.artist.clone();
    let title = if meta.title.is_empty() {
        "Tab".to_string()
    } else {
        meta.title.clone()
    };
    let ink = Color32::BLACK;
    let grey = Color32::from_gray(80);
    let pt_of = |v: f64| (v / ppp as f64) as f32; // pixels to egui points
    let pdf_pt = |v: f64| (v * 72.0 / DPI as f64) as f32; // pixels to PDF points
    let mut pages = Vec::new();
    for (i, &(first, last)) in ranges.iter().enumerate() {
        let top = if i == 0 { margin + header_h } else { margin };
        let c = TabCtx {
            print: Some((first, last)),
            ..c0.clone()
        };
        let mut words: Vec<pdf::Words> = Vec::new();
        let foot_l = if meta.artist.is_empty() {
            title.clone()
        } else {
            format!("{title} \u{2014} {}", meta.artist)
        };
        let foot_r = format!("Page {} of {n_pages}", i + 1);
        let mut out = ctx.run_ui(input(), |ui| {
            let p = ui.painter();
            if i == 0 {
                // the title block
                let x = pt_of(margin);
                let mut y = pt_of(margin);
                let lines: [(String, Style); 3] = [
                    (title.clone(), Style::new(24.0, 800, ink)),
                    (meta.artist.clone(), Style::new(15.0, 700, ink)),
                    (meta.details(c.score), Style::new(11.0, 600, grey)),
                ];
                words.clear();
                for (s, st) in lines {
                    if s.is_empty() {
                        continue;
                    }
                    let r = text::draw(p, &s, pos2(x, y), Align2::LEFT_TOP, st, Some(pt_of(content_w)));
                    words.push(pdf::Words {
                        x: pdf_pt(margin),
                        y: pdf_pt(y as f64 * ppp as f64),
                        size: pdf_pt(r.height() as f64 * ppp as f64) * 0.8,
                        text: s,
                    });
                    y = r.max.y + pt_of(ipx(4.0));
                }
            }
            // the page's foot: the song on the left, its number on the right
            let foot = Style::new(9.0, 600, grey);
            let fy = pt_of(footer_y);
            let l = text::draw(
                p,
                &foot_l,
                pos2(pt_of(margin), fy),
                Align2::LEFT_CENTER,
                foot,
                None,
            );
            let r = text::draw(
                p,
                &foot_r,
                pos2(pt_of(page_w - margin), fy),
                Align2::RIGHT_CENTER,
                foot,
                None,
            );
            for (s, rect) in [(&foot_l, l), (&foot_r, r)] {
                words.push(pdf::Words {
                    x: pdf_pt(rect.min.x as f64 * ppp as f64),
                    y: pdf_pt(rect.min.y as f64 * ppp as f64),
                    size: pdf_pt(rect.height() as f64 * ppp as f64) * 0.8,
                    text: s.clone(),
                });
            }
            tv.ui(
                ui,
                &c,
                well(top, (last + 1 - first) as f64 * row_h),
                Rect::NOTHING,
            );
        });
        textures.apply(&mut out.textures_delta);
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        pages.push((prims, textures.clone(), words));
    }
    Job {
        pages,
        px,
        ppp,
        title,
        author,
    }
}

/// `quickrs --pdf SONG OUT.pdf [--part NAME] [--score tab|both|staff] [--compact] [--even] [--png DIR]`: a song file's part
/// as a PDF, without a window (tests, and a look at the pages: `--png` also saves each page's picture). Notation
/// settings as config.json has them; the data folder's keys (QUICKRS_DATA honoured).
pub fn cli(argv: &[String]) -> anyhow::Result<()> {
    let at = argv.iter().position(|a| a == "--pdf").unwrap_or(0);
    let (Some(song), Some(out)) = (argv.get(at + 1), argv.get(at + 2)) else {
        anyhow::bail!(
            "usage: quickrs --pdf SONG OUT.pdf [--part NAME] [--score tab|both|staff] [--compact] [--even] [--png DIR]"
        );
    };
    let opt = |k: &str| {
        argv.iter()
            .position(|a| a == k)
            .and_then(|i| argv.get(i + 1))
            .cloned()
    };
    let data = qrs_library::paths::DataDir::locate();
    let (keys, _) = crate::keyfile::load(&crate::keyfile::candidates(&data.root, &crate::state::exe_dirs()));
    let arr = qrs_formats::load_arrangement(std::path::Path::new(song), opt("--part").as_deref(), &keys)?;
    let config = qrs_library::Config::load(data.config());
    let n = config.get("notation").and_then(|v| v.as_object());
    let get = |k: &str| n.and_then(|m| m.get(k)).and_then(|v| v.as_bool()).unwrap_or(true);
    let nota = crate::player::Nota {
        show: get("show"),
        snap: get("snap"),
        rests: get("rests"),
        beams: get("beams"),
        triplets: get("triplets"),
    };
    let len = arr.song_length;
    let mut chart = super::Chart::new(arr, len, &nota);
    chart.key = qrs_analysis::keyguess::parts_key(std::iter::once(&chart.arr));
    let live = TabCtx {
        chart: &chart,
        states: &[],
        now: 0.0,
        loop_ab: None,
        synth_t: None,
        synth_state: qrs_audio::synth::SynthState::Idle,
        playing: false,
        notation: nota.show,
        snap: nota.snap,
        beams: nota.beams,
        sel_loop: false,
        sel_slow: 1.0,
        sel_track: false,
        track_ok: false,
        ear: None,
        held: None,
        numerals: None,
        score: super::Score::parse(&opt("--score").unwrap_or_else(|| "tab".into())),
        print: None,
        lyrics: &[],
        ghost: None,
        levels: &[],
    };
    let meta = Meta::of(&chart);
    let t = std::time::Instant::now();
    let flag = |k: &str| argv.iter().any(|a| a == k);
    let job = lay_out(&live, (1.0, 1.0, flag("--compact"), flag("--even")), &meta);
    let laid = t.elapsed();
    if let Some(dir) = opt("--png") {
        std::fs::create_dir_all(&dir)?;
        let (w, h) = job.size_px();
        for (i, grey) in job.rasters().enumerate() {
            image::GrayImage::from_raw(w as u32, h as u32, grey)
                .ok_or_else(|| anyhow::anyhow!("page {i}: wrong size"))?
                .save(std::path::Path::new(&dir).join(format!("page{}.png", i + 1)))?;
        }
    }
    let pages = job.pages();
    let bytes = job.render();
    qrs_library::paths::write_atomic(std::path::Path::new(out), &bytes)?;
    println!(
        "{out}: {pages} pages, {} KB (laid out in {} ms, {} ms in all)",
        bytes.len() / 1024,
        laid.as_millis(),
        t.elapsed().as_millis()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::tab::Score;

    fn chart(bars: usize) -> super::super::Chart {
        use qrs_formats::model::Beat;
        use qrs_formats::{Arrangement, Note};
        let mut arr = Arrangement::new("Lead");
        arr.title = "Test Song".into();
        arr.artist = "The Synthetics".into();
        arr.capo = 2;
        let len = bars as f64 * 2.0 + 2.0;
        arr.song_length = len;
        // 120 bpm, 4/4
        arr.beats = (0..bars * 4)
            .map(|i| Beat {
                time: 1.0 + i as f64 * 0.5,
                measure: if i % 4 == 0 { (i / 4 + 1) as i32 } else { -1 },
            })
            .collect();
        arr.notes = (0..bars * 4)
            .map(|i| Note::new(1.0 + i as f64 * 0.5, (i % 6) as i32, (i % 5) as i32 + 3))
            .collect();
        let nota = crate::player::Nota {
            show: true,
            snap: true,
            rests: true,
            beams: true,
            triplets: true,
        };
        super::super::Chart::new(arr, len, &nota)
    }

    fn live(chart: &super::super::Chart, score: Score) -> TabCtx<'_> {
        TabCtx {
            chart,
            states: &[],
            now: 3.0,
            loop_ab: Some((2.0, 4.0)),
            synth_t: None,
            synth_state: qrs_audio::synth::SynthState::Idle,
            playing: true,
            notation: true,
            snap: true,
            beams: true,
            sel_loop: false,
            sel_slow: 1.0,
            sel_track: false,
            track_ok: false,
            ear: None,
            held: None,
            numerals: None,
            score,
            print: None,
            lyrics: &[],
            ghost: None,
            levels: &[],
        }
    }

    /// P54.27: the export row names what the PDF holds, from the `TabCtx` it prints.
    #[test]
    fn the_export_row_says_what_it_prints() {
        use qrs_formats::lyrics::{RawSyllable, build_lines};
        let mut ch = chart(8);
        let words: Vec<RawSyllable> = (0..4)
            .map(|i| RawSyllable {
                time: 2.0 + i as f64,
                length: 0.4,
                text: "la".into(),
                pitch: None,
            })
            .collect();
        let lines = build_lines(&words);
        let all = |_: &str| true;
        let label = |c: &TabCtx| export_label(&contents(c), all);
        // (no chords in this chart yet)
        let mut c = live(&ch, Score::Tab);
        c.notation = false;
        assert_eq!(label(&c), "Export tab as PDF…");
        c.notation = true;
        assert_eq!(label(&c), "Export tab + rhythm as PDF…");
        // under a staff the rhythm is the staff's: no rhythm row
        c.score = Score::Both;
        assert_eq!(label(&c), "Export tab + notation as PDF…");
        c.score = Score::Staff;
        assert_eq!(label(&c), "Export notation as PDF…");
        c.lyrics = &lines;
        assert_eq!(label(&c), "Export notation + lyrics as PDF…");
        c.score = Score::Both;
        assert_eq!(label(&c), "Export tab + notation + lyrics as PDF…");
        // named chords: chord names, or numbers in the key; a chord named nothing prints no name
        ch.chords = vec![qrs_formats::model::Chord {
            time: 1.0,
            chord_id: 0,
            name: "Am".into(),
            notes: Vec::new(),
            techniques: Default::default(),
            sustain: 0.0,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: Vec::new(),
            high_density: false,
        }];
        ch.chord_names = vec![" ".into()];
        assert_eq!(label(&live(&ch, Score::Tab)), "Export tab + rhythm as PDF…");
        ch.chord_names = vec!["Am".into()];
        let mut c = live(&ch, Score::Tab);
        c.lyrics = &lines;
        assert_eq!(label(&c), "Export tab + rhythm + chord names + lyrics as PDF…");
        c.numerals = qrs_analysis::keyguess::parts_key(std::iter::once(&ch.arr));
        if c.numerals.is_some() {
            assert_eq!(label(&c), "Export tab + rhythm + chord numbers + lyrics as PDF…");
        }
        c.score = Score::Staff;
        assert_eq!(contents(&c).first(), Some(&"notation"));
        // narrow: the first few and a count, then plain; never a cut word
        let items = ["tab", "rhythm", "chord names", "lyrics"];
        let under = |n: usize| move |s: &str| s.chars().count() <= n;
        assert_eq!(
            export_label(&items, under(40)),
            "Export tab + rhythm + 2 more as PDF…"
        );
        assert_eq!(export_label(&items, under(30)), "Export tab + 3 more as PDF…");
        assert_eq!(export_label(&items, under(20)), "Export as PDF…");
        assert_eq!(export_label(&[], all), "Export as PDF…");
    }

    #[test]
    fn names_and_details() {
        let ch = chart(4);
        let m = Meta::of(&ch);
        assert_eq!(m.tempo, 120);
        assert_eq!(m.file_name(), "The Synthetics - Test Song (Lead).pdf");
        assert_eq!(
            m.details(Score::Both),
            "Lead  \u{b7}  E Standard  \u{b7}  Capo 2  \u{b7}  120 bpm  \u{b7}  Notation and tab"
        );
        // under dynamic difficulty the header says which notes it prints (P54.39b, D580)
        let lv = Meta {
            level: "Every note".into(),
            ..Meta::of(&ch)
        };
        assert!(
            lv.details(Score::Tab).ends_with("Tab  \u{b7}  Every note"),
            "{}",
            lv.details(Score::Tab)
        );
        let odd = Meta {
            title: "What? / Why: \"Now\"".into(),
            ..Meta::default()
        };
        assert_eq!(odd.file_name(), "What_ _ Why_ _Now_.pdf");
    }

    /// P54.39b (D579-D580): a PDF of the chart as levelled says so in its header and marks the levelled bars; one of
    /// every note doesn't. QRS_PDF_SAMPLE=<folder> also writes both PDFs and their first pages as PNG there.
    #[test]
    fn a_levelled_pdf_says_so_and_marks_its_bars() {
        let ch = chart(24);
        let full = Meta {
            level: "Every note".into(),
            ..Meta::of(&ch)
        };
        let levelled = Meta {
            level: "Levelled to 60%, as played now".into(),
            ..Meta::of(&ch)
        };
        let ticks = [(1.0, 0.5f32), (9.0, 0.38)];
        let plain = live(&ch, Score::Tab);
        let marked = TabCtx {
            levels: &ticks,
            ..live(&ch, Score::Tab)
        };
        let a = lay_out(&plain, (1.0, 1.0, false, false), &full);
        let b = lay_out(&marked, (1.0, 1.0, false, false), &levelled);
        let (pa, pb) = (a.rasters().next().unwrap(), b.rasters().next().unwrap());
        let ink = |p: &[u8]| p.iter().filter(|&&g| g < 160).count();
        assert!(ink(&pb) > ink(&pa), "the ticks and the longer header add ink");
        if let Some(dir) = std::env::var_os("QRS_PDF_SAMPLE") {
            let dir = std::path::PathBuf::from(dir);
            let _ = std::fs::create_dir_all(&dir);
            let (w, h) = a.size_px();
            for (name, page) in [("every_note", &pa), ("levelled", &pb)] {
                image::GrayImage::from_raw(w as u32, h as u32, page.clone())
                    .unwrap()
                    .save(dir.join(format!("{name}.png")))
                    .unwrap();
            }
            std::fs::write(dir.join("every_note.pdf"), a.render()).unwrap();
            std::fs::write(dir.join("levelled.pdf"), b.render()).unwrap();
        }
    }

    /// The whole song on A4 pages in each mode, read back: pages, title, page numbers; and the picture is black on
    /// white with ink where the tab is (no theme colour, no cursor or loop from the live view).
    #[test]
    fn a_song_on_paper_in_each_mode() {
        let ch = chart(60);
        let meta = Meta::of(&ch);
        let scale_was = qrs_ui::units::scale();
        let mut counts = Vec::new();
        for score in [Score::Tab, Score::Both, Score::Staff] {
            let job = lay_out(&live(&ch, score), (1.0, 1.0, false, false), &meta);
            assert_eq!(qrs_ui::units::scale(), scale_was, "the window's scale put back");
            let n = job.pages();
            assert_eq!(job.size_px(), (2480, 3508));
            let page1 = job.rasters().next().unwrap();
            // greys only, mostly white, some black ink
            let ink = page1.iter().filter(|&&g| g < 64).count();
            let white = page1.iter().filter(|&&g| g == 255).count();
            assert!(ink > 20_000, "{score:?}: ink {ink}");
            assert!(white > page1.len() * 8 / 10, "{score:?}: white {white}");
            let pdf = job.render();
            let (count, words) = pdf::read_back(&pdf);
            assert_eq!(count, n);
            assert!(words.iter().any(|w| w == "Test Song"), "{words:?}");
            assert!(
                words
                    .iter()
                    .any(|w| w.contains("Capo 2") && w.contains("120 bpm"))
            );
            assert!(words.iter().any(|w| *w == format!("Page {n} of {n}")));
            counts.push(n);
        }
        // the staff over the tab takes more paper than either alone
        assert!(counts[1] > counts[0] && counts[1] >= counts[2], "{counts:?}");
    }
}
