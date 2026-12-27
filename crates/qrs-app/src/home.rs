//! Home: the page the app opens on, the first page in the sidebar (port of rsplay/homeview.py). A Carry on card
//! with the last song you played (Enter to play it again), your best runs of it and its last review (a click opens
//! it), a row of recently played songs, and at its foot a quiet Settings key with a warning line only when
//! something stands in the way of playing (P54.6; it was a strip summing up every Settings page). Laid out in the
//! Python app's whole pixels, as the library (`px`, `snap`).

use qrs_ui::tip::TipExt;
use std::collections::HashMap;

use chrono::{Datelike, Local, TimeZone};
use eframe::egui;
use egui::{Align2, Event, Key, Rect, Sense, Ui, Vec2, pos2, vec2};
use qrs_ui::icons::{self, Icon};
use qrs_ui::keys::{CapOn, keycap};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::{pixels, px};
use qrs_ui::widgets::{ButtonStyle, button, button_width, interact};

use crate::library::levels;
use crate::library::{
    LibView, RANK_W, Req, View, caps, centerx, centery, draw_rank, draw_search, inflate, ipx, last_part,
    page_rects, pick_random, random_seed, rank_tip, scale, snap, song_rank, trunc_px, txt,
};
use crate::player::history::{self, Gist};
use crate::state::AppState;
use crate::still;

fn local(t: f64) -> Option<chrono::DateTime<Local>> {
    Local.timestamp_opt(t as i64, 0).single()
}

/// "played today, 20:12", "played yesterday, 20:12", "played Monday, 20:12", or the date further back.
pub fn played_when(t: f64) -> String {
    let (Some(lt), now) = (local(t), Local::now()) else {
        return String::new();
    };
    let days = (now.date_naive() - lt.date_naive()).num_days();
    let clock = lt.format("%H:%M");
    match days {
        ..=0 => format!("played today, {clock}"),
        1 => format!("played yesterday, {clock}"),
        2..=6 => format!("played {}, {clock}", lt.format("%A")),
        _ => {
            let year = if lt.year() != now.year() {
                format!(" {}", lt.year())
            } else {
                String::new()
            };
            format!("played {} {}{year}", lt.day(), lt.format("%b"))
        }
    }
}

/// The day alone: "today", "yesterday", "Monday", "13 Oct".
pub fn day_word(t: f64) -> String {
    let when = played_when(t);
    let when = when.strip_prefix("played ").unwrap_or(&when);
    when.split(", ").next().unwrap_or("").to_string()
}

/// When a run was played: "13 Oct 17:42" (with the year when asked, or when it isn't this year).
pub fn fmt_when(at: Option<f64>, year: bool) -> String {
    let Some(lt) = at.and_then(local) else {
        return "date not recorded".into();
    };
    let show_year = year || lt.year() != Local::now().year();
    format!(
        "{} {}{} {}",
        lt.day(),
        lt.format("%b"),
        if show_year {
            format!(" {},", lt.year())
        } else {
            String::new()
        },
        lt.format("%H:%M")
    )
}

/// What Home shows from the library: the last 8 played and the shelf under Carry on, with its title.
#[derive(Clone)]
struct Shelves {
    recent: Vec<usize>,
    shelf: Vec<usize>,
    title: String,
    /// Easy songs to start with (P37.6b, D137): level up to `levels::STARTER_MAX`, the unplayed and the
    /// not-yet-good first, then the easiest.
    starters: Vec<usize>,
}

/// Where songs come from, in plain words (P37.6b: review 1 found psarc / feedpak unexplained), with the folders
/// they go in.
pub fn songs_note(st: &AppState) -> String {
    let dirs: Vec<String> = st.dirs.iter().map(|d| d.display().to_string()).collect();
    let put = if dirs.is_empty() {
        "add a folder of them in Settings › Library".to_string()
    } else {
        format!("put them in {}", dirs.join(" or "))
    };
    format!(
        "Songs are RS2014 song files (.psarc: the game's own songs and the ones you bought for it, or \
         custom charts) or .feedpak files (an open format for charts and their audio). quickRS doesn't come with \
         songs: {put}, or drop a song file on the window."
    )
}

/// A part's newest saved run, for the Carry on card.
#[derive(Clone)]
struct LastReview {
    at: f64,
    acc: f64,
    gist: Option<Gist>,
}

#[derive(Default)]
pub struct HomeView {
    pub reqs: Vec<Req>,
    /// `Shelves` as of (the library's and the user data's versions, the day): working them out goes through every
    /// row (2-5 ms with ~3000), too much for every frame.
    shelves: Option<((u64, i32), Shelves)>,
    /// The carry-on part's last review as of (its key, the reviews store's generation: `history::generation`).
    review: Option<(String, u64, Option<LastReview>)>,
    /// The shelf's tab picked by hand: true for Good to start with (None: that one while little has been played).
    starters_tab: Option<bool>,
    /// The welcome's "What are these?" (song files), opened.
    what_open: bool,
}

impl HomeView {
    fn shelves(&mut self, st: &AppState) -> Shelves {
        // (the instrument too: Good to start with is a bass's songs on a bass, P53.2)
        let key = (
            st.version.wrapping_mul(1_000_003)
                ^ st.userdata.version
                ^ ((st.instrument().is_bass() as u64) << 63),
            Local::now().num_days_from_ce(),
        );
        if let Some((k, s)) = &self.shelves
            && *k == key
        {
            return s.clone();
        }
        let recent = Self::recent(st, 8);
        let (shelf, title) = Self::shelf(st, &recent);
        let starters = Self::starters(st, 12);
        let s = Shelves {
            recent,
            shelf,
            title,
            starters,
        };
        self.shelves = Some((key, s.clone()));
        s
    }

    /// Rows by when they were last played, newest first.
    fn recent(st: &AppState, n: usize) -> Vec<usize> {
        let mut v: Vec<(f64, usize)> = (0..st.groups.len())
            .filter(|&g| st.listed(g))
            .filter_map(|g| st.userdata.last_played(&st.ids(g)).map(|t| (t, g)))
            .collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        v.into_iter().take(n).map(|x| x.1).collect()
    }

    /// The song setup and the welcome name: the first easy one (`starters`), else the easiest that plays (false).
    pub(crate) fn first_song(st: &AppState) -> Option<(usize, bool)> {
        if let Some(&g) = Self::starters(st, 1).first() {
            return Some((g, true));
        }
        let bass = st.instrument().is_bass();
        (0..st.groups.len())
            .filter(|&g| st.listed(g) && st.song(g).playable())
            .min_by_key(|&g| (levels::song_level(st.song(g), bass).unwrap_or(u8::MAX), g))
            .map(|g| (g, false))
    }

    /// Songs good to start with (D137): the easy ones (level 1-3 for your instrument), those not played yet or
    /// not yet played to 80% first, then by level, the same order all day.
    fn starters(st: &AppState, n: usize) -> Vec<usize> {
        let bass = st.instrument().is_bass();
        let day = Local::now().num_days_from_ce() as u64;
        let mut v: Vec<(bool, u8, u64, usize)> = (0..st.groups.len())
            .filter(|&g| st.listed(g) && st.song(g).playable())
            // (a part for your instrument: the bass exercises aren't a guitarist's first songs)
            .filter(|&g| {
                levels::part_letters(st.song(g))
                    .iter()
                    .any(|c| (*c == 'B') == bass)
            })
            .filter_map(|g| {
                let lv = levels::song_level(st.song(g), bass)?;
                (lv <= levels::STARTER_MAX).then(|| {
                    let done = st
                        .userdata
                        .best_full_speed_acc(&st.ids(g))
                        .is_some_and(|a| a >= 0.8);
                    let mix = (g as u64 ^ day).wrapping_mul(0x9E3779B97F4A7C15);
                    (done, lv, mix, g)
                })
            })
            .collect();
        v.sort();
        v.into_iter().take(n).map(|x| x.3).collect()
    }

    /// The cards under Carry on: recently played, then favourites, then a few picks from the library (the same ones
    /// all day).
    fn shelf(st: &AppState, recent: &[usize]) -> (Vec<usize>, String) {
        let mut out: Vec<usize> = recent.iter().skip(1).copied().collect();
        let mut title = "Recently played".to_string();
        // the favourites in the order of their ids, as the Python app's sorted(favorites)
        let mut row_of: HashMap<String, usize> = HashMap::new();
        for g in (0..st.groups.len()).filter(|&g| st.listed(g)) {
            for id in st.ids(g) {
                row_of.entry(id).or_insert(g);
            }
        }
        for sid in &st.userdata.favorites {
            let Some(&g) = row_of.get(sid) else { continue };
            if !out.contains(&g) && recent.first() != Some(&g) {
                out.push(g);
                title = if recent.len() > 1 {
                    "Recent & favourites".into()
                } else {
                    "Your favourites".into()
                };
            }
        }
        let listed: Vec<usize> = (0..st.groups.len())
            .filter(|&g| st.listed(g) && st.song(g).playable())
            .collect();
        if out.len() < 6 && !listed.is_empty() {
            // a few picks, the same all day
            let day = Local::now().num_days_from_ce() as u64;
            let mut x = day.wrapping_mul(0x9E3779B97F4A7C15) | 1;
            let mut extra = Vec::new();
            for _ in 0..12 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let g = listed[(x % listed.len() as u64) as usize];
                if !out.contains(&g) && !extra.contains(&g) && recent.first() != Some(&g) {
                    extra.push(g);
                }
            }
            extra.truncate(6 - out.len());
            if !extra.is_empty() {
                title = if out.is_empty() {
                    "Something to try".into()
                } else {
                    format!("{title} · something to try")
                };
                out.extend(extra);
            }
        }
        (out, title)
    }

    pub fn handle(&mut self, lv: &mut LibView, st: &mut AppState, ev: &Event) -> bool {
        match ev {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let recent = self.shelves(st).recent;
                match key {
                    Key::Enter | Key::Space if !recent.is_empty() => self.play(lv, st, recent[0]),
                    Key::L | Key::Tab => {
                        lv.go(st, View::All);
                        if *key == Key::L {
                            lv.skip_text = Some('l'); // the same key press also types "l": don't search for it
                        }
                    }
                    // (no songs yet: Enter is the bright key's)
                    Key::Enter if st.songs.is_empty() && !st.scanning() => self.reqs.push(Req::AddFolder),
                    Key::Enter => lv.go(st, View::All),
                    Key::F if modifiers.command => lv.go(st, View::All),
                    Key::A if !modifiers.command => self.reqs.push(Req::Room),
                    Key::P if !recent.is_empty() => lv.open_picker(st, recent[0]),
                    Key::R if modifiers.command => self.random(lv, st),
                    _ => return false,
                }
                true
            }
            Event::MouseWheel { .. } => {
                let area = st.ctx.content_rect();
                lv.handle(st, area, ev)
            }
            _ => false,
        }
    }

    /// Home's Random (P37.10): a random song of the whole library (any that plays), not the one played last,
    /// opened as a card is (the part picker over Home).
    fn random(&mut self, lv: &mut LibView, st: &mut AppState) {
        let cands: Vec<usize> = (0..st.groups.len())
            .filter(|&g| st.listed(g) && st.song(g).playable())
            .collect();
        let last = self.shelves(st).recent.first().copied();
        if let Some(g) = pick_random(&cands, &last.into_iter().collect::<Vec<_>>(), random_seed()) {
            lv.open_picker(st, g);
        }
    }

    fn play(&mut self, lv: &mut LibView, st: &mut AppState, g: usize) {
        if let Some(a) = last_part(st, st.song(g)).cloned() {
            st.config.set("last_arrangement", a.name.to_lowercase());
            lv.view = View::All;
            self.reqs.push(Req::Play { g, part: a.key });
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, lv: &mut LibView, st: &mut AppState, area: Rect) {
        let p = ui.painter().clone();
        let th = t();
        let (side, main) = page_rects(area);
        lv.draw_sidebar(ui, st, side);
        if lv.view != View::Home {
            return; // the sidebar went somewhere else
        }
        let s = scale();
        let hy = main.min.y + px(26.0);
        txt(
            &p,
            "Home",
            pos2(main.min.x, hy),
            28.0,
            th.text,
            800,
            Align2::LEFT_CENTER,
            None,
        );
        let bw = trunc_px((440.0 * s).min(ipx(main.width()) * 0.42));
        let boxr = Rect::from_min_size(pos2(main.max.x - bw, hy - px(26.0)), vec2(bw, px(52.0)));
        let total = lv.counts(st).all;
        draw_search(
            &p,
            boxr,
            "",
            &Default::default(),
            &format!("Search {}", songs(total)),
            &["Ctrl", "F"],
            (false, false),
        );
        if interact(ui, boxr, "home-search", Sense::click()).clicked() {
            lv.go(st, View::All);
        }
        // songs waiting for RS's keys (P54.2): a quiet line by the heading, with Find my keys
        let title_w = text::width(&st.ctx, "Home", Style::new(28.0, 800, th.text));
        self.draw_keys_line(
            ui,
            st,
            pos2(main.min.x + title_w + px(28.0), hy),
            boxr.min.x - px(20.0),
        );
        let Shelves {
            recent,
            shelf,
            title,
            starters,
        } = self.shelves(st);
        let strip = Rect::from_min_size(
            pos2(main.min.x, main.max.y - px(40.0)),
            vec2(main.width(), px(40.0)),
        );
        self.draw_settings_foot(ui, st, strip);
        let top = hy + px(26.0) + px(24.0);
        let room = strip.min.y - px(24.0) - top; // for the hero and the row of covers under it
        let hero_h = trunc_px((220.0 * s).max((300.0 * s).min(ipx(room) - 300.0 * s)));
        // (no songs at all, so no shelf either: the welcome has the page, a taller card in the middle of it, R3 B4)
        let alone = recent.is_empty() && shelf.is_empty() && starters.is_empty() && !st.whats_new;
        let hero = if alone {
            let h = snap((room * 0.72).clamp(px(220.0).min(room), px(460.0)));
            Rect::from_min_size(
                pos2(main.min.x, snap(top + (room - h) * 0.42)),
                vec2(main.width(), h),
            )
        } else {
            Rect::from_min_size(pos2(main.min.x, top), vec2(main.width(), hero_h))
        };
        match recent.first() {
            Some(&g) => self.draw_carry_on(ui, lv, st, hero, g),
            None => self.draw_welcome(ui, lv, st, hero),
        }
        let low_y = hero.max.y + px(24.0);
        let low = Rect::from_min_size(
            pos2(main.min.x, low_y),
            vec2(main.width(), strip.min.y - px(24.0) - low_y),
        );
        // the shelf: what you played (and favourites), or easy songs to start with (P37.6b, D137): the easy ones
        // first while little has been played
        let start = !starters.is_empty() && self.starters_tab.unwrap_or(recent.len() < 3);
        let tabs = if starters.is_empty() {
            vec![(title.as_str(), false)]
        } else {
            vec![(title.as_str(), false), ("Good to start with", true)]
        };
        // after an update (P37.15, D148): the card asking whether to run the setup again, in the shelf's place
        if st.whats_new {
            self.draw_whats_new(ui, st, low);
            return;
        }
        // nothing to put on it (an empty library, or only songs waiting for keys): no shelf, its heading and
        // Random key over nothing looked broken under the welcome card (P53.2)
        if shelf.is_empty() && starters.is_empty() {
            return;
        }
        let songs = if start { &starters } else { &shelf };
        if let Some(pick) = self.draw_recent(ui, lv, st, low, songs, &tabs, start) {
            self.starters_tab = Some(pick);
        }
    }

    /// "N songs need RS's keys" and a quiet Find my keys, from `at` (its left, centred on y) up to `right`; nothing
    /// when no song waits for keys or there's no room.
    fn draw_keys_line(&mut self, ui: &Ui, st: &mut AppState, at: egui::Pos2, right: f32) {
        let waiting = st.songs.iter().filter(|s| s.needs_keys).count();
        if waiting == 0 || st.keys.can_read_psarc() {
            return;
        }
        let th = t();
        let p = ui.painter().clone();
        let looking = st.key_find.running();
        let label = if looking { "Looking…" } else { "Find my keys" };
        let bw = button_width(&st.ctx, "Find my keys", "", 13.0, false);
        let bh = px(34.0);
        let msg = match &st.key_find.note {
            Some((m, false)) if !looking => m.clone(),
            _ if waiting == 1 => "1 song needs RS's keys".to_string(),
            _ => format!("{} need RS's keys", songs(waiting)),
        };
        let ms = Style::new(13.0, 600, th.caption);
        let room = right - at.x - bw - px(12.0) - px(14.0);
        if room < px(120.0) {
            return;
        }
        p.circle_filled(pos2(at.x + px(4.0), at.y), px(4.0), th.miss);
        let tr = text::draw(
            &p,
            &text::fit(&st.ctx, &msg, ms, room),
            pos2(at.x + px(14.0), at.y),
            Align2::LEFT_CENTER,
            ms,
            None,
        );
        let br = Rect::from_min_size(pos2(tr.max.x + px(12.0), at.y - bh / 2.0), vec2(bw, bh));
        if button(
            ui,
            br,
            "home-findkeys",
            label,
            "",
            ButtonStyle {
                size: 13.0,
                r: Some(12.0),
                plain: true,
                enabled: !looking,
                ..Default::default()
            },
        )
        .clicked()
        {
            st.find_keys(None, false);
        }
    }

    /// After an update (`whatsnew`): this version is here, what's new, and Run setup / Not now / Don't ask again.
    fn draw_whats_new(&mut self, ui: &Ui, st: &mut AppState, r: Rect) {
        use crate::whatsnew;
        let p = ui.painter().clone();
        let th = t();
        let ctx = st.ctx.clone();
        paint::card(&p, r, 24.0, false);
        let pad = px(28.0);
        let (x, y) = (r.min.x + pad, r.min.y + px(24.0));
        let gap = px(36.0);
        let lw = ((r.width() - 2.0 * pad - gap) * 0.48).max(px(300.0));
        caps(&p, "NEW VERSION", pos2(x, y), 12.0, Align2::LEFT_TOP, None);
        let head = format!("quickRS {} is here", crate::update::Version::current());
        let hr = text::draw(
            &p,
            &head,
            pos2(x, y + px(22.0)),
            Align2::LEFT_TOP,
            Style::new(26.0, 800, th.text),
            Some(lw),
        );
        // (after Don't ask again: the notes, without Run setup; P54.39c, D597)
        let setup = whatsnew::offers_setup(&st.config);
        let from = whatsnew::notes_from(&st.config);
        let since = from.as_ref().map(|f| format!(" since {f}")).unwrap_or_default();
        let words = if setup {
            format!(
                "Here's what changed{since}. Go through the first-time setup again? Your songs, scores and settings stay as they are."
            )
        } else {
            format!("Here's what changed{since}. Your songs, scores and settings stay as they are.")
        };
        let wst = Style::new(14.0, 600, th.text_2);
        let mut ly = hr.max.y + px(10.0);
        let word_lines: Vec<String> = text::wrap(&ctx, &words, wst, lw).into_iter().take(4).collect();
        let bh = px(44.0);
        // this version's headline (`whatsnew::HEADLINES`): a sentence under the title, only where the card is tall
        // enough for it, the words and the keys (a short window keeps the card as it was)
        if let Some(h) = whatsnew::headline(&crate::update::Version::current()) {
            let hst = Style::new(16.0, 700, th.text);
            let lines = text::wrap(&ctx, h, hst, lw);
            let need = lines.len() as f32 * (text::line_height(&ctx, hst) + px(2.0))
                + px(8.0)
                + word_lines.len() as f32 * (text::line_height(&ctx, wst) + px(2.0))
                + px(12.0);
            if lines.len() <= 3 && ly + need <= r.max.y - px(22.0) - bh {
                for l in &lines {
                    ly = text::draw(&p, l, pos2(x, ly), Align2::LEFT_TOP, hst, None).max.y + px(2.0);
                }
                ly += px(8.0);
            }
        }
        for l in &word_lines {
            ly = text::draw(&p, l, pos2(x, ly), Align2::LEFT_TOP, wst, None).max.y + px(2.0);
        }
        // the keys: Run setup (the main one), Not now, Don't ask again
        let by = (r.max.y - px(22.0) - bh).max(ly + px(12.0));
        let mut bx = x;
        let keys: &[(&str, &str, bool)] = if setup {
            &[
                ("First-time setup", "setup", true),
                ("Not now", "later", false),
                ("Don't ask again", "never", false),
            ]
        } else {
            &[("Got it", "seen", true)]
        };
        for &(label, what, main) in keys {
            let bw = button_width(&ctx, label, "", 14.0, false);
            let br = Rect::from_min_size(pos2(bx, by), vec2(bw, bh));
            if button(
                ui,
                br,
                ("home-whatsnew", what),
                label,
                "",
                ButtonStyle {
                    size: 14.0,
                    r: Some(14.0),
                    primary: main,
                    plain: what == "never",
                    ..Default::default()
                },
            )
            .clicked()
            {
                whatsnew::answer(&mut st.config, what);
                st.whats_new = false;
                st.save_config();
                if what == "setup" {
                    self.reqs.push(Req::Setup);
                }
            }
            bx = br.max.x + px(12.0);
        }
        // what's new, at the right
        let x2 = x + lw + gap;
        let w2 = r.max.x - pad - x2;
        if w2 < px(200.0) {
            return;
        }
        caps(&p, "WHAT'S NEW", pos2(x2, y), 12.0, Align2::LEFT_TOP, None);
        let ist = Style::new(14.0, 600, th.text);
        let mut iy = y + px(26.0);
        // every version's lines since the one updated from, newest first, each under its number when there are
        // several (P54.39c, D597; the NAM line only where NAM is built in, D80)
        let notes = whatsnew::notes_since(from.as_ref(), &crate::update::Version::current());
        let several = notes.len() > 1;
        'all: for (v, items) in notes {
            if several {
                if iy + px(20.0) > r.max.y - px(14.0) {
                    break;
                }
                caps(
                    &p,
                    &format!("VERSION {v}"),
                    pos2(x2, iy),
                    10.0,
                    Align2::LEFT_TOP,
                    None,
                );
                iy += px(18.0);
            }
            for item in items {
                let lines = text::wrap(&ctx, item, ist, w2 - px(18.0));
                if iy + lines.len() as f32 * px(20.0) > r.max.y - px(14.0) {
                    break 'all;
                }
                p.circle_filled(pos2(x2 + px(4.0), iy + px(10.0)), px(3.0), th.accent);
                for l in &lines {
                    iy = text::draw(&p, l, pos2(x2 + px(18.0), iy), Align2::LEFT_TOP, ist, None)
                        .max
                        .y;
                }
                iy += px(8.0);
            }
        }
    }

    /// The last song you played: a big cover, title, part and tuning, your best and when you played it, Play and
    /// Pick a part; your best runs of that part in a screen at the right.
    fn draw_carry_on(&mut self, ui: &Ui, lv: &mut LibView, st: &mut AppState, r: Rect, g: usize) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = st.ctx.clone();
        paint::raised(&p, r, Some(30.0), 8.0, Fill::Base, 0.0);
        let pad = px(24.0);
        let size = r.height() - 2.0 * pad;
        let art_r = Rect::from_min_size(r.min + vec2(pad, pad), Vec2::splat(size));
        let e = st.song(g).clone();
        if !crate::covers::draw(&p, &st.covers, &e, ipx(size - px(16.0)), art_r, 22.0, true) {
            icons::icon(
                &p,
                Icon::Note,
                pos2(centerx(art_r), centery(art_r)),
                44.0,
                th.caption,
            );
        }
        let Some(arr) = last_part(st, &e).cloned() else {
            return;
        };
        let ids = st.ids(g);
        #[cfg(feature = "shots")]
        if SHOT_LOOP.load(std::sync::atomic::Ordering::Relaxed)
            && let Some(sid) = ids.first()
        {
            // (the shape `keep_left_loop` writes)
            st.config.set(
                crate::player::LEFT_LOOP,
                serde_json::json!({"sid": sid, "part": arr.key, "a": 16.0, "b": 32.0, "bars": [2, 5]}),
            );
        }
        let runs_w = trunc_px((300.0 * scale()).min(ipx(r.width()) * 0.28));
        let runs = Rect::from_min_size(pos2(r.max.x - pad - runs_w, r.min.y + pad), vec2(runs_w, size));
        if self.draw_best_runs(ui, st, runs, &ids, &arr.name) {
            // the last review, as E on that song
            st.config.set("last_arrangement", arr.name.to_lowercase());
            lv.view = View::All;
            self.reqs.push(Req::Review {
                g,
                part: arr.key.clone(),
            });
        }
        let x = art_r.max.x + px(32.0);
        let tw = runs.min.x - px(32.0) - x;
        // the middle column, centred top to bottom
        let block =
            px(16.0) + px(10.0) + px(44.0) + px(10.0) + px(22.0) + px(14.0) + px(34.0) + px(22.0) + px(52.0);
        let mut y = r.min.y + pad.max(pixels(((ipx(r.height()) - ipx(block)) / 2.0).floor() as f32));
        caps(&p, "CARRY ON", pos2(x, y), 12.0, Align2::LEFT_TOP, None);
        y += px(16.0) + px(8.0);
        let tr = txt(
            &p,
            &e.display_title(),
            pos2(x, y),
            40.0,
            th.text,
            800,
            Align2::LEFT_TOP,
            Some(tw),
        );
        y = tr.max.y + px(4.0);
        txt(
            &p,
            &format!("{}  ·  {}  ·  {}", e.artist, arr.name, arr.tuning),
            pos2(x, y),
            16.0,
            th.text_2,
            600,
            Align2::LEFT_TOP,
            Some(tw),
        );
        y += px(22.0) + px(14.0);
        let mut chips: Vec<(&str, String, u16)> = Vec::new();
        if let Some((score, acc, _)) = st.userdata.best(&ids, Some(&arr.name)) {
            chips.push((
                "BEST",
                format!(
                    "{}  ·  {}%",
                    group_digits(score as usize),
                    (acc * 100.0).round() as i64
                ),
                800,
            ));
        } else if let Some(slow) =
            crate::player::progress::slow_best(&st.data.root.join("progress.json"), &ids)
        {
            // (no full-speed best: the best slow run, with its speed or its level, P54.13, D429; P54.28)
            chips.push(("BEST", slow.text(), 800));
        }
        if let Some(t0) = st.userdata.last_played(&ids) {
            chips.push((
                "PLAYED",
                played_when(t0).trim_start_matches("played ").to_string(),
                700,
            ));
        }
        let mut cx = x;
        // what stands in the way of playing takes the chips' place, by Play, in the warning's ink with a key that
        // fixes it (P54.13, D428: it was the quietest line on Home, at its foot)
        let warn = warning(st);
        if let Some((msg, page)) = &warn {
            let fw = button_width(&ctx, "Fix it", "", 13.0, false);
            let ms = Style::new(14.0, 700, th.warn);
            let room = (tw - fw - px(12.0) - px(18.0)).max(px(40.0));
            let shown = text::fit(&ctx, msg, ms, room);
            p.circle_filled(pos2(x + px(5.0), y + px(17.0)), px(4.5), th.warn);
            text::draw(
                &p,
                &shown,
                pos2(x + px(18.0), y + px(17.0)),
                Align2::LEFT_CENTER,
                ms,
                None,
            );
            let sw = text::width(&ctx, &shown, ms);
            let fr = Rect::from_min_size(pos2(x + px(18.0) + sw + px(12.0), y), vec2(fw, px(34.0)));
            if button(
                ui,
                fr,
                "home-fix",
                "Fix it",
                "",
                ButtonStyle {
                    size: 13.0,
                    r: Some(11.0),
                    ..Default::default()
                },
            )
            .clicked()
            {
                self.reqs.push(Req::Settings(page));
            }
        }
        // the loop you left, offered first in the row (quiet: Play still starts from the top; a chip that no longer
        // fits beside it goes)
        if warn.is_none()
            && let Some((a, b, words)) = left_loop(st, &ids, &arr.key)
        {
            let lw = button_width(&ctx, &words, "", 13.0, false) + px(8.0);
            let again = Rect::from_min_size(pos2(cx, y), vec2(lw.min(tw), px(34.0)));
            if button(
                ui,
                again,
                "home-loop",
                &words,
                "",
                ButtonStyle {
                    size: 13.0,
                    r: Some(10.0),
                    ..Default::default()
                },
            )
            .clicked()
            {
                st.config.set("last_arrangement", arr.name.to_lowercase());
                let speed = st
                    .config
                    .get(crate::player::LEFT_LOOP)
                    .and_then(|l| l["speed"].as_f64());
                self.reqs.push(Req::Lick {
                    g,
                    part: arr.key.clone(),
                    start: a,
                    end: b,
                    name: String::new(),
                    speed,
                });
            }
            cx = again.max.x + px(10.0);
        }
        for (label, value, weight) in chips.into_iter().filter(|_| warn.is_none()) {
            let lw = text::width(&ctx, label, Style::caps(10.0, th.caption).tracked(0.1));
            let chip = Rect::from_min_size(
                pos2(cx, y),
                vec2(
                    lw + px(8.0) + text::width(&ctx, &value, Style::new(13.0, weight, th.text)) + px(24.0),
                    px(34.0),
                ),
            );
            if ipx(chip.max.x) > ipx(x + tw) {
                break;
            }
            paint::inset(&p, chip, Some(10.0), 2.0, Fill::Base);
            let lr = caps(
                &p,
                label,
                pos2(chip.min.x + px(12.0), centery(chip)),
                10.0,
                Align2::LEFT_CENTER,
                None,
            );
            txt(
                &p,
                &value,
                pos2(lr.max.x + px(8.0), centery(chip)),
                13.0,
                th.text,
                weight,
                Align2::LEFT_CENTER,
                None,
            );
            cx = chip.max.x + px(10.0);
        }
        y += px(34.0) + px(22.0);
        let label = format!("Play {}", arr.name);
        // (and "Play" alone when even the part's name doesn't fit)
        let label = if button_width(&ctx, &label, "", 16.0, true) + px(16.0) <= tw {
            label
        } else {
            "Play".to_string()
        };
        // (narrow, the key cap goes before the words are cut: "Play Le…" at 980 wide with larger text, P54.13)
        let play_key = if button_width(&ctx, &label, "Enter", 16.0, true) + px(16.0) <= tw {
            "Enter"
        } else {
            ""
        };
        let pw = (button_width(&ctx, &label, play_key, 16.0, true) + px(16.0)).min(tw);
        let play = Rect::from_min_size(pos2(x, y), vec2(pw, px(52.0)));
        let kw = button_width(&ctx, "Pick a part", "P", 15.0, false) + px(12.0);
        let pick = Rect::from_min_size(pos2(play.max.x + px(14.0), y), vec2(kw, px(52.0)));
        if button(
            ui,
            play,
            "home-play",
            &label,
            play_key,
            ButtonStyle {
                primary: true,
                icon: Some(Icon::Play),
                size: 16.0,
                r: Some(16.0),
                ..Default::default()
            },
        )
        .clicked()
        {
            self.play(lv, st, g);
        }
        if ipx(pick.max.x) <= ipx(x + tw)
            && button(
                ui,
                pick,
                "home-pick",
                "Pick a part",
                "P",
                ButtonStyle {
                    size: 15.0,
                    r: Some(16.0),
                    ..Default::default()
                },
            )
            .clicked()
        {
            lv.open_picker(st, g); // (over Home, as P and a click on a cover: P53.2)
        }
    }

    /// The newest saved run of a song's part (reviews.json, P29.3): when, its accuracy, its review's gist. From the
    /// reviews store in memory, read on a thread at start (P54.39c, D591: it was parsed here, on the UI thread, which
    /// held Home up by a second with a big file); asked again only when the song, the part or the store changes.
    /// Nothing while the store is still being read (a repaint is asked for).
    fn last_review(&mut self, st: &AppState, ids: &[String], part: &str) -> Option<LastReview> {
        let path = st.data.root.join("reviews.json");
        let key = format!("{}|{part}", ids.join(","));
        let Some(stamp) = history::generation(&path) else {
            st.ctx
                .request_repaint_after(std::time::Duration::from_millis(100));
            return self.review.as_ref().and_then(|r| r.2.clone());
        };
        // (the practice since counts too: D1074)
        let stamp = stamp.wrapping_mul(1_000_003) ^ crate::player::progress::spots_stamp();
        if let Some((k, g, r)) = &self.review
            && *k == key
            && *g == stamp
        {
            return r.clone();
        }
        let mut newest: Option<LastReview> = None;
        for id in ids {
            match history::peek_newest(&path, &format!("{id}|{part}")) {
                None => {
                    // (being written this moment: next frame)
                    st.ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    return self.review.as_ref().and_then(|r| r.2.clone());
                }
                Some(Some(run)) if newest.as_ref().is_none_or(|n| run.at > n.at) => {
                    newest = Some(LastReview {
                        at: run.at,
                        acc: run.acc,
                        gist: run.gist,
                    })
                }
                Some(_) => {}
            }
        }
        let mut r = newest;
        if let Some(run) = &mut r
            && let Some(gist) = run.gist.take()
        {
            let progress = st.data.root.join("progress.json");
            let mut spots = std::collections::HashMap::new();
            for id in ids {
                spots.extend(crate::player::progress::load_spots(
                    &progress,
                    &format!("{id}|{part}"),
                ));
            }
            run.gist = Some(history::since_practice(gist, run.acc, run.at, &spots));
        }
        self.review = Some((key, stamp, r.clone()));
        r
    }

    /// The part's screen at the right: your best three runs at the top (score, when, a bar of its accuracy), and
    /// from about the middle down the last review in a few lines (P34.6), a click opening it. True when clicked.
    fn draw_best_runs(&mut self, ui: &Ui, st: &AppState, r: Rect, ids: &[String], part: &str) -> bool {
        let p = ui.painter().clone();
        let th = t();
        let (x, w) = (r.min.x + px(18.0), r.width() - px(36.0));
        let wrap_w = w + pixels(0.01); // (whole pixels: a hair of room for f32, as blit_text's)
        // the last review's lines (text, size, weight, colour), wrapped
        let last = self.last_review(st, ids, part);
        // (each wrapped line, and which sentence it is of)
        let mut rows: Vec<(String, f32, u16, egui::Color32, usize)> = Vec::new();
        match &last {
            Some(lr) => {
                for (i, l) in history::gist_lines(lr.acc, lr.gist.as_ref()).iter().enumerate() {
                    let (size, weight, col) = match i {
                        0 => (14.0, 800, th.text),
                        1 => (13.0, 600, th.text_2),
                        _ => (13.0, 500, th.caption),
                    };
                    for w in text::wrap(&st.ctx, l, Style::new(size, weight, col), wrap_w) {
                        rows.push((w, size, weight, col, i));
                    }
                }
            }
            None => {
                for w in text::wrap(
                    &st.ctx,
                    "Finish a run and press Review (E) to see where to practise.",
                    Style::new(13.0, 500, th.caption),
                    wrap_w,
                ) {
                    rows.push((w, 13.0, 500, th.caption, 0));
                }
            }
        }
        // (a taller step with larger text: its lines touched at 125%, R3)
        let step = text::line_step(&st.ctx, Style::new(12.0, 500, th.text), px(18.0));
        let row_h = |size: f32| if size >= 14.0 { step + px(2.0) } else { step };
        let head_h = px(16.0) + px(8.0);
        let need = head_h + rows.iter().map(|x| row_h(x.1)).sum::<f32>();
        // the best runs, compact, above it
        let top = st.userdata.top(ids, part);
        // the card is as tall as what it says, in the middle of its place (R3 C9: with a run or two it was half empty)
        let run_row = text::line_height(&st.ctx, Style::new(13.0, 800, th.text)) + px(9.0) + px(2.0);
        let first_h = if top.is_empty() {
            2.0 * px(18.0)
        } else {
            crate::player::runstats::collapse_runs(&top).len().min(3) as f32 * run_row
        };
        let h = snap((px(42.0) + first_h + px(14.0)).max(px(96.0)) + need + px(14.0));
        let r = if h < r.height() {
            Rect::from_min_size(
                pos2(r.min.x, snap(r.min.y + (r.height() - h) / 2.0)),
                vec2(r.width(), h),
            )
        } else {
            r
        };
        paint::display(&p, r, Some(20.0), 5.0);
        caps(
            &p,
            &format!("YOUR BEST RUNS  ·  {}", part.to_uppercase()),
            pos2(x, r.min.y + px(16.0)),
            11.0,
            Align2::LEFT_TOP,
            Some(w),
        );
        let bottom = r.max.y - px(14.0);
        let rev_y = snap(bottom - need).max(r.min.y + px(96.0));
        let mut y = r.min.y + px(16.0) + px(16.0) + px(10.0);
        // (with a run or two the review follows them: the blank goes to the card's foot, not its middle, R2)
        let rev_y = if top.is_empty() {
            rev_y
        } else {
            let rows_n = crate::player::runstats::collapse_runs(&top).len().min(3) as f32;
            rev_y
                .min(snap(y + rows_n * run_row + px(14.0)))
                .max(r.min.y + px(96.0))
        };
        let runs_end = rev_y - px(10.0);
        if top.is_empty() {
            for line in text::wrap(
                &st.ctx,
                // (a reviewed run below it: say so, rather than "none" over it)
                if last.is_some() {
                    "No full-speed best yet. Your last run is reviewed below."
                } else {
                    "None yet: play the whole part at full speed and difficulty to set one."
                },
                Style::new(13.0, 500, th.caption),
                wrap_w,
            ) {
                if ipx(y + px(18.0)) > ipx(runs_end) {
                    break;
                }
                txt(
                    &p,
                    &line,
                    pos2(x, y),
                    13.0,
                    th.caption,
                    500,
                    Align2::LEFT_TOP,
                    None,
                );
                y += px(18.0);
            }
        }
        // (equal runs folded into one row, as on the results card; D979)
        let best = crate::player::runstats::collapse_runs(&top);
        let lh = text::line_height(&st.ctx, Style::new(13.0, 800, th.text));
        for (i, row) in best.iter().take(3).enumerate() {
            let run = &row.run;
            if ipx(y + lh + px(6.0)) > ipx(runs_end) {
                break;
            }
            let col = if i == 0 { th.accent_ink } else { th.text_2 };
            // (the rank apart, "1." in the second ink: "1 77,000" read as 177,000. None for the only run, R2 M9)
            let mut sx = x;
            if best.len() > 1 {
                let rank = txt(
                    &p,
                    &format!("{}.", i + 1),
                    pos2(x, y),
                    13.0,
                    th.text_2,
                    700,
                    Align2::LEFT_TOP,
                    None,
                );
                sx = rank.max.x + px(8.0);
            }
            let shown = txt(
                &p,
                &group_digits(run.score as usize),
                pos2(sx, y),
                13.0,
                col,
                800,
                Align2::LEFT_TOP,
                None,
            );
            if row.times > 1 {
                txt(
                    &p,
                    &format!("\u{d7}{} runs", row.times),
                    pos2(shown.max.x + px(10.0), y + px(1.0)),
                    12.0,
                    th.caption,
                    700,
                    Align2::LEFT_TOP,
                    None,
                );
            }
            txt(
                &p,
                &fmt_when(run.at, false),
                pos2(x + w, y + px(1.0)),
                12.0,
                th.caption,
                500,
                Align2::RIGHT_TOP,
                None,
            );
            // (4 px under the digits, not an underline of them; 8 px to the next row: D979)
            let thick = px(2.0).max(pixels(2.0));
            let bar = Rect::from_min_size(pos2(x, snap(y + lh + px(1.0))), vec2(w, thick));
            p.rect_filled(bar, thick / 2.0, th.unlit);
            if let Some(acc) = run.acc
                && acc > 0.0
            {
                let fill =
                    Rect::from_min_size(bar.min, vec2(trunc_px(ipx(bar.width()) * acc).max(thick), thick));
                if i == 0 {
                    paint::glow(&p, fill, th.accent, 4.0, None, None);
                }
                paint::pill(&p, fill, if i == 0 { th.accent } else { th.bar_line });
            }
            y = snap(bar.max.y + px(8.0));
        }
        // the last review
        let area = Rect::from_min_max(
            pos2(r.min.x + px(8.0), rev_y - px(8.0)),
            pos2(r.max.x - px(8.0), r.max.y - px(6.0)),
        );
        let resp = last.as_ref().map(|_| {
            interact(ui, area, "home-review", Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand)
        });
        let hovered = resp.as_ref().is_some_and(|r| r.hovered());
        let clicked = resp.as_ref().is_some_and(|r| r.clicked());
        let cr = caps(&p, "LAST REVIEW", pos2(x, rev_y), 11.0, Align2::LEFT_TOP, Some(w));
        if let Some(lr) = &last {
            let when = played_when(lr.at);
            txt(
                &p,
                when.trim_start_matches("played "),
                pos2(x + w, rev_y),
                12.0,
                if hovered { th.accent_ink } else { th.caption },
                500,
                Align2::RIGHT_TOP,
                Some((x + w - cr.max.x - px(12.0)).max(0.0)),
            );
        }
        let mut y = rev_y + head_h;
        for (i, (line, size, weight, col, para)) in rows.iter().enumerate() {
            // (a sentence goes in whole or not at all: it stopped at "you'd be at about", R3)
            let rest: f32 = rows[i..]
                .iter()
                .filter(|x| x.4 == *para)
                .map(|x| row_h(x.1))
                .sum();
            if ipx(y + rest) > ipx(bottom + px(4.0)) {
                break;
            }
            let col = if i == 0 && hovered { th.accent_ink } else { *col };
            txt(&p, line, pos2(x, y), *size, col, *weight, Align2::LEFT_TOP, None);
            y += row_h(*size);
        }
        clicked
    }

    /// The card on a Home with nothing played yet: a welcome, an easy song to start with, or with no songs at all a
    /// crate of records and the way to add some. The keys always stay, on a second row in a narrow window: the crate
    /// and then the words give way (D1046).
    fn draw_welcome(&mut self, ui: &Ui, lv: &mut LibView, st: &mut AppState, r: Rect) {
        let p = ui.painter().clone();
        let th = t();
        paint::raised(&p, r, Some(30.0), 8.0, Fill::Base, 0.0);
        let x = r.min.x + px(40.0);
        let msg = if st.scanning() {
            "Reading your library…"
        } else {
            "Welcome to quickRS"
        };
        // no songs at all: the main key adds a folder of them (P54.7), not easy songs there aren't
        let empty = st.songs.is_empty() && !st.scanning();
        let line = if !empty {
            "Pick a song from your library to start. The last one you played will wait for you here.".into()
        } else if self.what_open {
            songs_note(st)
        } else {
            "No songs yet. You can still plug in and play: open the amp room. Songs are .psarc or .feedpak files."
                .to_string()
        };
        // the newcomer's way in (P37.6b, D136): a named easy song (the setup's last page names the same one)
        let song = if empty || st.scanning() {
            None
        } else {
            Self::first_song(st).filter(|s| s.1).map(|s| s.0)
        };
        // (P37.6a: named for what you play)
        let noun = st.instrument().noun();
        let (more_label, more_view) = if song.is_some() {
            ("More easy songs".to_string(), View::Level(0))
        } else {
            (format!("New to {noun}? Start with easy songs"), View::Level(0))
        };
        // the keys: what each is called, its key, and what it does
        #[derive(Clone, Copy, PartialEq)]
        enum Do {
            Main,
            Room,
            More,
            Library,
            Setup,
        }
        let mut keys: Vec<(&str, &str, &str, Do)> = Vec::new();
        if empty {
            keys.push(("home-newcomer", "Add a folder of songs…", "", Do::Main));
            keys.push(("home-second", "Open the amp room", "A", Do::Room));
        } else if song.is_some() {
            keys.push(("home-newcomer", "Play an easy song", "", Do::Main));
            keys.push(("home-second", &more_label, "", Do::More));
        } else {
            keys.push(("home-newcomer", &more_label, "", Do::Main));
        }
        if !empty {
            keys.push(("home-open-lib", "Open the library", "L", Do::Library));
        }
        // the first-time setup again (P23.14; the getting-started welcome's place, P20.2)
        keys.push(("home-welcome", "Set up quickRS", "", Do::Setup));
        let (bh, gap) = (px(52.0), px(14.0));
        let widths: Vec<f32> = keys
            .iter()
            .map(|k| button_width(&st.ctx, k.1, k.2, 16.0, false))
            .collect();
        let all_w = widths.iter().sum::<f32>() + gap * (keys.len() - 1) as f32;
        let inner = r.max.x - px(40.0) - x;
        // (a crate of records at the card's right, where your songs' covers will be, D1033: only where it leaves the
        // keys one row and the words a good line)
        let pic_h = (r.height() - px(72.0))
            .min(px(330.0))
            .min(inner * 0.34 / still::CRATE)
            // (smaller beside wide keys: larger text)
            .min((inner - px(48.0) - all_w - 1.0) / still::CRATE);
        let words_w = inner - pic_h * still::CRATE - px(48.0);
        let pic = empty && pic_h >= px(120.0) && words_w >= all_w.max(px(420.0));
        let words_w = if pic { words_w } else { inner };
        let mut rows: Vec<Vec<(usize, f32)>> = vec![Vec::new()];
        let mut at = 0.0;
        for (i, w) in widths.iter().enumerate() {
            let w = w.min(words_w);
            if at > 0.0 && at + w > words_w {
                rows.push(Vec::new());
                at = 0.0;
            }
            if let Some(row) = rows.last_mut() {
                row.push((i, w));
            }
            at += w + gap;
        }
        let keys_h = rows.len() as f32 * bh + (rows.len() - 1) as f32 * px(10.0);
        // the easy song's name goes under its key: over the second row's when there's one
        let name_h = if song.is_some() { px(24.0) } else { 0.0 };
        // the words, as many lines as leave the keys whole
        let lst = Style::new(15.0, 600, th.text_2);
        let lh = text::line_height(&st.ctx, lst) + px(3.0);
        let big = if words_w >= px(480.0) { 40.0 } else { 30.0 };
        let title = Style::new(big, 800, th.text);
        let title_h = text::line_height(&st.ctx, title);
        let link = if self.what_open { "Less" } else { "What are these?" };
        let link_w = text::width(&st.ctx, link, lst);
        let mut lines = text::wrap(&st.ctx, &line, lst, words_w);
        let fixed = px(16.0) + px(6.0) + title_h + px(14.0) + px(24.0) + keys_h + name_h;
        let most = (((r.height() - px(36.0) - fixed) / lh) as usize).max(1);
        let link_inline = |lines: &[String]| {
            lines
                .last()
                .is_some_and(|l| text::width(&st.ctx, l, lst) + px(8.0) + link_w <= words_w)
        };
        if lines.len() + usize::from(empty && !link_inline(&lines)) > most {
            // (cut at a line's end, the link kept: its tip has the whole of it)
            let keep = most.saturating_sub(usize::from(empty)).max(1);
            lines = text::wrap_max(&st.ctx, &line, lst, words_w, keep);
        }
        let inline = link_inline(&lines);
        let n = lines.len() + usize::from(empty && !inline);
        let block = fixed + n as f32 * lh;
        let mut y = snap(r.min.y + ((r.height() - block) / 2.0).max(px(16.0)));
        if pic {
            let w = pic_h * still::CRATE;
            let at = pos2(r.max.x - px(40.0) - w, r.center().y - pic_h / 2.0);
            crate::drawn::crate_of_records(&p, Rect::from_min_size(at, vec2(w, pic_h)));
        }
        caps(&p, "START HERE", pos2(x, y), 12.0, Align2::LEFT_TOP, None);
        y += px(16.0) + px(6.0);
        text::draw(&p, msg, pos2(x, y), Align2::LEFT_TOP, title, Some(words_w));
        y += title_h + px(14.0);
        let mut end = pos2(x, y);
        for l in &lines {
            end = text::draw(&p, l, pos2(x, y), Align2::LEFT_TOP, lst, None).right_top();
            y += lh;
        }
        if empty {
            // (a link in the text, R3 M9: as a key it stood between the words and the real keys)
            let at = if inline {
                pos2(end.x + px(8.0), end.y)
            } else {
                y += lh;
                pos2(x, y - lh)
            };
            let hit = Rect::from_min_size(at, vec2(link_w, lh)).expand2(vec2(px(6.0), px(4.0)));
            let resp = interact(ui, hit, "home-whatsongs", Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let col = if resp.hovered() || resp.has_focus() {
                th.text
            } else {
                th.accent_ink
            };
            let lr = text::draw(&p, link, at, Align2::LEFT_TOP, Style { color: col, ..lst }, None);
            p.hline(
                lr.x_range(),
                lr.max.y - px(1.0),
                egui::Stroke::new(1.0 / p.pixels_per_point(), col.gamma_multiply(0.7)),
            );
            if resp.clicked() {
                self.what_open = !self.what_open;
            }
        }
        y = snap(y + px(24.0));
        for (k, row) in rows.iter().enumerate() {
            let mut bx = x;
            for &(i, w) in row {
                let (id, label, key, what) = keys[i];
                let b = Rect::from_min_size(pos2(bx, y), vec2(w, bh));
                bx = b.max.x + gap;
                let style = ButtonStyle {
                    primary: what == Do::Main,
                    size: 16.0,
                    r: Some(16.0),
                    // beside the one main action: a text key on the glass look (P34.5)
                    plain: what == Do::Setup,
                    ..Default::default()
                };
                if !button(ui, b, id, label, key, style).clicked() {
                    continue;
                }
                match what {
                    Do::Main if empty => self.reqs.push(Req::AddFolder),
                    Do::Main => match song {
                        Some(g) => self.play(lv, st, g),
                        None => lv.go(st, more_view.clone()),
                    },
                    Do::Room => self.reqs.push(Req::Room),
                    Do::More => lv.go(st, more_view.clone()),
                    Do::Library => lv.go(st, View::All),
                    Do::Setup => self.reqs.push(Req::Setup),
                }
            }
            y += bh;
            if k == 0
                && let Some(g) = song
            {
                let e = st.song(g);
                text::draw(
                    &p,
                    &format!("{}  \u{b7}  {}", e.title, e.artist),
                    pos2(x + px(4.0), y + px(6.0)),
                    Align2::LEFT_TOP,
                    Style::new(13.0, 600, th.text_2),
                    Some(words_w),
                );
                y += name_h;
            }
            y += px(10.0);
        }
    }

    /// One row of covers, each on a raised frame, with title, artist and your best under it; the shelf's tabs
    /// (title, is the starters') along the top. Returns a tab clicked (true: Good to start with).
    #[allow(clippy::too_many_arguments)]
    fn draw_recent(
        &mut self,
        ui: &Ui,
        lv: &mut LibView,
        st: &mut AppState,
        r: Rect,
        songs: &[usize],
        tabs: &[(&str, bool)],
        start: bool,
    ) -> Option<bool> {
        let p = ui.painter().clone();
        let th = t();
        let s = scale();
        let hdr = px(28.0);
        let text_h = px(10.0) + px(54.0);
        let gap = px(24.0);
        let rw = ipx(r.width());
        let cols: usize = if rw >= 900.0 * s {
            6
        } else if rw >= 700.0 * s {
            5
        } else {
            4
        };
        let cw = (rw - ipx(gap) * (cols - 1) as f64) / cols as f64; // pixels, not whole
        let size_px = cw.min(ipx(r.height() - hdr - px(14.0) - text_h)).trunc();
        if size_px < 70.0 * s {
            return None;
        }
        let size = pixels(size_px as f32);
        let hcy = r.min.y + snap(hdr / 2.0);
        // the tabs: the one showing in the page's ink, the other dimmer, a click switches
        let mut tab_hit: Option<bool> = None;
        let mut tx = r.min.x;
        let mut tr = Rect::from_min_size(pos2(tx, hcy), Vec2::ZERO);
        for (i, (label, is_start)) in tabs.iter().enumerate() {
            let on = *is_start == start;
            let w = r.width() * if tabs.len() > 1 { 0.3 } else { 0.6 };
            let rr = txt(
                &p,
                label,
                pos2(tx, hcy),
                20.0,
                if on { th.text } else { th.caption },
                800,
                Align2::LEFT_CENTER,
                Some(w),
            );
            if tabs.len() > 1 {
                let resp = interact(ui, rr.expand(px(6.0)), ("home-shelf-tab", i), Sense::click());
                if resp.hovered() && !on {
                    st.ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if *is_start {
                    resp.clone().tip(
                        "Easy songs (difficulty 1-3) you haven't played to 80% yet: the library's Difficulty \
                         column says how hard every song is",
                    );
                }
                if resp.clicked() && !on {
                    tab_hit = Some(*is_start);
                }
            }
            tr = rr;
            tx = rr.max.x + px(22.0);
        }
        // Random (P37.10): right after the shelf's title, a quiet key that opens a random song of the whole library
        if random_tool(ui, &st.ctx, pos2(tr.max.x + px(14.0), hcy)).clicked() {
            self.random(lv, st);
        }
        let kr = keycap(
            &p,
            "L",
            pos2(r.max.x, hcy),
            Align2::RIGHT_CENTER,
            11.0,
            CapOn::Material,
        );
        let link = txt(
            &p,
            "Open the library",
            pos2(kr.min.x - px(8.0), hcy),
            14.0,
            th.text_2,
            700,
            Align2::RIGHT_CENTER,
            None,
        );
        let hit = inflate(link.union(kr), px(10.0), px(10.0));
        if interact(ui, hit, "home-lib-link", Sense::click()).clicked() {
            lv.go(st, View::All);
        }
        let top = r.min.y + hdr + px(14.0);
        let mut open: Option<usize> = None;
        for (i, &g) in songs.iter().take(cols).enumerate() {
            let x = pixels((ipx(r.min.x) + i as f64 * (cw + ipx(gap))).trunc() as f32);
            let card = Rect::from_min_size(pos2(x, top), vec2(trunc_px(cw), size + text_h));
            let resp = interact(ui, card, ("home-card", g), Sense::click());
            let hot = resp.hovered();
            if hot {
                st.ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let lift = if hot { px(2.0).max(pixels(1.0)) } else { 0.0 };
            let frame = Rect::from_min_size(pos2(x, top), Vec2::splat(size));
            paint::raised(&p, frame, Some(20.0), 3.0, Fill::Base, lift);
            let frame = frame.translate(vec2(0.0, -lift));
            let pad = px(6.0);
            let inner = frame.shrink(pad);
            let e = st.song(g).clone();
            match crate::covers::draw(&p, &st.covers, &e, ipx(size - 2.0 * pad), inner, 15.0, false) {
                true => {}
                false => {
                    paint::rrect(&p, inner, px(15.0), th.screen);
                    icons::icon(
                        &p,
                        Icon::Note,
                        pos2(centerx(inner), centery(inner)),
                        30.0,
                        th.caption,
                    );
                }
            }
            let ty = frame.max.y + lift + px(10.0);
            // (the artist and best lines step by their text's height when the text size makes it more than the
            // 19 / 17 they were set at: at 125% the title ran into the artist, P54.15)
            let ay = ty + px(19.0).max(text::line_height(ui.ctx(), Style::new(14.0, 800, th.text)) + px(1.0));
            let by =
                ay + px(17.0).max(text::line_height(ui.ctx(), Style::new(12.0, 500, th.caption)) + px(1.0));
            let tw = trunc_px(cw) - px(8.0);
            let rank = song_rank(&st.userdata, &st.ids(g));
            let tr = txt(
                &p,
                &e.display_title(),
                pos2(x + px(4.0), ty),
                14.0,
                th.text,
                800,
                Align2::LEFT_TOP,
                Some(if rank.is_some() { tw - px(RANK_W) } else { tw }),
            );
            if let Some((tier, acc, part)) = &rank {
                let bc = pos2(tr.max.x + px(11.0), centery(tr));
                draw_rank(&p, bc, *tier);
                if hot && ui.rect_contains_pointer(Rect::from_center_size(bc, vec2(px(20.0), px(20.0)))) {
                    resp.clone().tip(rank_tip(*acc, part));
                }
            }
            txt(
                &p,
                &e.artist,
                pos2(x + px(4.0), ay),
                12.0,
                th.caption,
                500,
                Align2::LEFT_TOP,
                Some(tw),
            );
            let best = st.userdata.best(&st.ids(g), None);
            let mut items = Vec::new();
            if let Some(lv_) = levels::song_level(&e, st.instrument().is_bass())
                && start
            {
                items.push(format!("{} {lv_}/10", qrs_library::PartLevel::word(lv_)));
            }
            match best {
                Some((score, acc, _)) => {
                    items.push(format!("best {}", group_digits(score as usize)));
                    items.push(format!("{}%", (acc * 100.0).round() as i64));
                }
                None => items.push("no score yet".into()),
            }
            let btxt = whole_items(ui.ctx(), items, Style::new(12.0, 700, th.text_2), tw);
            txt(
                &p,
                &btxt,
                pos2(x + px(4.0), by),
                12.0,
                if best.is_some() { th.text_2 } else { th.caption },
                700,
                Align2::LEFT_TOP,
                Some(tw),
            );
            if resp.clicked() {
                open = Some(g);
            }
        }
        if let Some(g) = open {
            lv.open_picker(st, g); // (over Home: owner request, 2026-11-02)
        }
        tab_hit
    }

    /// Home's foot (P54.6, D223; it was a strip summing up five Settings pages, from the Python app's homeview): a
    /// quiet Settings key (F2). (What stands in the way of playing is in the hero since P54.13, D428.)
    fn draw_settings_foot(&mut self, ui: &Ui, st: &AppState, r: Rect) {
        let cy = centery(r);
        let bw = button_width(&st.ctx, "Settings", "F2", 14.0, true);
        let bh = px(38.0);
        let br = Rect::from_min_size(pos2(r.min.x, cy - bh / 2.0), vec2(bw, bh));
        if button(
            ui,
            br,
            "home-settings",
            "Settings",
            "F2",
            ButtonStyle {
                size: 14.0,
                r: Some(12.0),
                plain: true,
                icon: Some(Icon::Gear),
                ..Default::default()
            },
        )
        .clicked()
        {
            self.reqs.push(Req::Settings(crate::settings::nav::LAST));
        }
    }
}

/// Screenshot mode's Home-with-a-warning shot (`00x_home_warning`): the warning as with no input.
static SHOT_WARNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "shots")]
pub fn shot_warning(on: bool) {
    SHOT_WARNING.store(on, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(feature = "shots")]
static SHOT_LOOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "shots")]
pub fn shot_loop(on: bool) {
    SHOT_LOOP.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// What stands in the way of playing, for Home's hero, and the Settings page that fixes it: no audio engine, no
/// input or output (or one that failed), no song folder. None when all is well (songs waiting for keys have their own
/// line by the heading).
fn warning(st: &AppState) -> Option<(String, &'static str)> {
    let noun = st.instrument().noun();
    if SHOT_WARNING.load(std::sync::atomic::Ordering::Relaxed) {
        return Some((format!("No {noun} input: pick one in Settings › Sound"), "sound"));
    }
    let Some(a) = &st.audio else {
        return Some((
            "Sound is off: quickRS started without its audio engine".into(),
            "sound",
        ));
    };
    let s = a.engine.status();
    let audio = if let Some(e) = &s.input_error {
        Some(format!("No {noun} input: {e}"))
    } else if s.input.is_none() {
        Some(format!("No {noun} input: pick one in Settings \u{203a} Sound"))
    } else if let Some(e) = &s.output_error {
        Some(format!("No sound out: {e}"))
    } else if s.silent_output {
        Some("No sound out: pick an output in Settings \u{203a} Sound".into())
    } else {
        None
    };
    if let Some(m) = audio {
        return Some((m, "sound"));
    }
    st.dirs.is_empty().then(|| {
        (
            "No song folders yet: add one in Settings \u{203a} Library".into(),
            "library",
        )
    })
}

/// 1588 -> "1,588"
/// "1 song", "1,234 songs".
/// Home's Random key, its left edge at `left` (vertically centred there): the shuffle icon, "Random" and Ctrl R, in
/// secondary ink with a plate only under the pointer (P37.10: quiet, as the library's toolbar tools).
fn random_tool(ui: &Ui, ctx: &egui::Context, left: egui::Pos2) -> egui::Response {
    let th = t();
    let p = ui.painter();
    let lw = text::width(ctx, "Random", Style::new(14.0, 700, th.text_2));
    let kw = qrs_ui::keys::keycap_width(ctx, "Ctrl R", 11.0);
    let w = px(12.0) + px(18.0) + px(8.0) + lw + px(8.0) + kw + px(12.0);
    let r = Rect::from_min_size(pos2(left.x, left.y - px(17.0)), vec2(w, px(34.0)));
    let resp = interact(ui, r, "home-random", Sense::click());
    let hot = resp.hovered();
    if hot {
        paint::raised(p, r, Some(12.0), 2.0, Fill::Base, 0.0);
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let col = if hot { th.text } else { th.text_2 };
    let cy = left.y;
    icons::icon(
        p,
        Icon::Shuffle,
        pos2(r.min.x + px(12.0) + px(9.0), cy),
        17.0,
        col,
    );
    let tr = txt(
        p,
        "Random",
        pos2(r.min.x + px(38.0), cy),
        14.0,
        col,
        700,
        Align2::LEFT_CENTER,
        None,
    );
    keycap(
        p,
        "Ctrl R",
        pos2(tr.max.x + px(8.0), cy),
        Align2::LEFT_CENTER,
        11.0,
        CapOn::Material,
    );
    resp.tip(qrs_ui::tip::Tip::new("Open a random song from your whole library").keys("Ctrl R"))
}

pub fn songs(n: usize) -> String {
    format!("{} song{}", group_digits(n), if n == 1 { "" } else { "s" })
}

pub fn group_digits(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// `items` on one line, the last ones left off whole until it fits `w`: never a word cut (D1053: "no scor…").
fn whole_items(ctx: &egui::Context, mut items: Vec<String>, st: Style, w: f32) -> String {
    while items.len() > 1 && text::width(ctx, &items.join("  \u{b7}  "), st) > w {
        items.pop();
    }
    items.join("  \u{b7}  ")
}

/// The loop left behind on this song's part (its seconds, and the button's words), if one was.
fn left_loop(st: &AppState, ids: &[String], part: &str) -> Option<(f64, f64, String)> {
    let l = st.config.get(crate::player::LEFT_LOOP)?;
    if l["part"] != part || !ids.iter().any(|id| l["sid"] == id.as_str()) {
        return None;
    }
    let (a, b) = l["a"].as_f64().zip(l["b"].as_f64())?;
    let words = match (l["bars"][0].as_i64(), l["bars"][1].as_i64()) {
        (Some(x), Some(y)) if x == y => format!("Loop bar {x} again"),
        (Some(x), Some(y)) => format!("Loop bars {x}\u{2013}{y} again"),
        _ => "Loop where you left off".to_string(),
    };
    Some((a, b, words))
}

#[cfg(test)]
mod tests {
    use eframe::egui;

    /// D1053 (R3 M7): a card's line loses its last item whole, never half a word.
    #[test]
    fn a_card_line_drops_whole_items() {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let mut o = ctx.run_ui(egui::RawInput::default(), |ui| {
            let st = qrs_ui::text::Style::new(12.0, 700, egui::Color32::WHITE);
            let items = || vec!["Easy 1/10".to_string(), "best 2,350".into(), "73%".into()];
            let all = super::whole_items(ui.ctx(), items(), st, 1000.0);
            assert_eq!(all, "Easy 1/10  \u{b7}  best 2,350  \u{b7}  73%");
            let w = qrs_ui::text::width(ui.ctx(), &all, st);
            assert_eq!(
                super::whole_items(ui.ctx(), items(), st, w - 2.0),
                "Easy 1/10  \u{b7}  best 2,350"
            );
            assert_eq!(super::whole_items(ui.ctx(), items(), st, 1.0), "Easy 1/10");
        });
        o.textures_delta.clear();
    }

    /// R4 Low 12: with no songs, Enter is the bright "Add a folder of songs" key.
    #[test]
    fn enter_on_an_empty_home_adds_a_folder() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut st = crate::state::AppState::for_test(&ctx, dir.path().to_path_buf(), Default::default());
        st.songs = Default::default();
        st.regroup();
        let mut lv = crate::library::LibView::default();
        let mut home = super::HomeView::default();
        let enter = egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        assert!(home.handle(&mut lv, &mut st, &enter));
        assert!(matches!(home.reqs.as_slice(), [super::Req::AddFolder]));
    }

    /// P54.6 (D223): Home's foot warns only when something stands in the way, and says which page fixes it.
    #[test]
    fn the_foot_warns_only_when_something_is_in_the_way() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("qrs-home-warn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let st = crate::state::AppState::for_test(&ctx, dir.clone(), Default::default());
        // (no audio engine in a test: that comes first; its line opens Sound)
        let (msg, page) = super::warning(&st).expect("no engine");
        assert!(msg.starts_with("Sound is off"), "{msg}");
        assert_eq!(page, "sound");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
