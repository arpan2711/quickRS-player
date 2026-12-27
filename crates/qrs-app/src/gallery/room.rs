//! The amp room's look with nothing behind it (P63.3): its wall, lamps, line and controls round real gear, played by a
//! made-up player, for judging the look and for pictures. QUICKRS_GALLERY_ROOM lists what to show, by commas:
//! "Clean", "Metal:hard", "Ambient:soft:piece"... A name is a ready-made rig's, or "Three", "Four", "Eight", "Empty"
//! or "Parts"; after it any of rest, soft, hard (the playing), rec, doze, calm (less motion), piece (one open, with the
//! small chain), off (a piece switched off and one not used), cards. In a window the arrow keys go from one to the
//! next and it plays; a screenshot sequence (QUICKRS_SHOT_SEQ=0,1,2) takes them in turn, one a frame.

use eframe::egui;
use egui::{Align2, Color32, Key as Press, Painter, Pos2, Rect, Ui, pos2, vec2};
use qrs_audio::board::{Block, Board, Kind as Gear, presets};
use qrs_ui::icons::Icon;
use qrs_ui::text;

use crate::pedalfaces::{self, Detail, Hot};
use crate::room::backdrop::{self, Kind, Place};
use crate::room::light::{Lamps, Light, Sound};
use crate::room::line::{self, Signal};
use crate::room::look::{self, Type, px};
use crate::room::parts::{self, Key, Mark, St};
use crate::room::stand::{self, Row};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Player {
    Rest,
    Soft,
    Hard,
}

#[derive(Clone, Debug)]
struct Scene {
    rig: String,
    player: Player,
    rec: bool,
    doze: bool,
    calm: bool,
    piece: bool,
    off: bool,
    cards: bool,
}

pub struct Show {
    scenes: Vec<Scene>,
    at: usize,
    live: Option<(usize, Light, Signal)>,
    /// The scene's rig (made once: a piece made again is a new piece to the line).
    board: Option<(usize, Board)>,
    t: f32,
}

impl Scene {
    fn parse(s: &str) -> Scene {
        let mut w = s.split(':').map(str::trim);
        let rig = w.next().unwrap_or("Clean").to_string();
        let f: Vec<&str> = w.collect();
        let has = |k: &str| f.contains(&k);
        Scene {
            rig,
            player: if has("rest") || has("doze") {
                Player::Rest
            } else if has("hard") {
                Player::Hard
            } else {
                Player::Soft
            },
            rec: has("rec"),
            doze: has("doze"),
            calm: has("calm"),
            piece: has("piece"),
            off: has("off"),
            cards: has("cards"),
        }
    }

    fn board(&self) -> Board {
        let of = |ids: &[&str]| Board::new(ids.iter().filter_map(|i| Block::of(i)).collect());
        let mut b = match self.rig.as_str() {
            "Three" => of(&["green", "amp_crunch", "cab_4x12"]),
            "Four" => of(&["opto_comp", "amp_clean", "cab_2x12", "spring"]),
            "Eight" => of(&[
                "wah",
                "opto_comp",
                "green",
                "amp_crunch",
                "cab_4x12",
                "chorus",
                "analog_delay",
                "hall",
            ]),
            "Empty" | "Parts" => Board::default(),
            n => presets()
                .into_iter()
                .find(|p| p.0.eq_ignore_ascii_case(n))
                .map_or_else(Board::default, |p| p.1),
        };
        if self.off {
            for (i, x) in b.blocks.iter_mut().enumerate() {
                x.on = i != 0;
            }
        }
        b
    }
}

/// A made-up player's peak at `t` seconds: chords struck a little unevenly, each ringing out.
fn played(who: Player, t: f32) -> f32 {
    let (peak, every, ring) = match who {
        Player::Rest => return 0.0,
        Player::Soft => (0.13, 0.62, 0.50),
        Player::Hard => (0.60, 0.34, 0.26),
    };
    let n = (t / every).floor();
    let accent = [1.0, 0.45, 0.75, 0.3][n as usize % 4];
    peak * accent * (-(t - n * every) / ring).exp()
}

/// The softer player's, for the page's own pictures.
pub(crate) fn soft(t: f32) -> f32 {
    played(Player::Soft, t)
}

impl Show {
    pub fn asked() -> Option<Show> {
        let v = std::env::var("QUICKRS_GALLERY_ROOM").ok()?;
        let scenes: Vec<Scene> = v
            .split(',')
            .filter(|s| !s.trim().is_empty())
            .map(Scene::parse)
            .collect();
        (!scenes.is_empty()).then_some(Show {
            scenes,
            at: 0,
            live: None,
            board: None,
            t: 0.0,
        })
    }

    pub fn ui(&mut self, ui: &mut Ui, area: Rect) {
        let ctx = ui.ctx().clone();
        let shot = crate::shotclock::shot_now();
        let still = shot.is_some() || std::env::args().any(|a| a == "--screenshots");
        let n = self.scenes.len();
        if let Some(t) = shot {
            self.at = (t as usize).min(n - 1);
        }
        if ctx.input(|i| i.key_pressed(Press::ArrowRight)) {
            self.at = (self.at + 1) % n;
        }
        if ctx.input(|i| i.key_pressed(Press::ArrowLeft)) {
            self.at = (self.at + n - 1) % n;
        }
        let s = self.scenes[self.at].clone();
        let board = match self.board.take() {
            Some((at, b)) if at == self.at => b,
            _ => s.board(),
        };
        let sound = Sound::of(&board);
        if still {
            backdrop::wait();
        }
        // a picture is some seconds into the scene; a window plays on
        let (mut light, mut signal) = match self.live.take() {
            Some((at, l, g)) if !still && at == self.at => (l, g),
            Some((_, l, g)) if !still => (l, g),
            _ => (Light::new(sound), Signal::default()),
        };
        light.calm = s.calm;
        signal.calm = s.calm;
        light.rig(sound);
        light.record(s.rec);
        let narrow = look::narrow(area.width());
        let page = Page::new(area, narrow, s.piece || s.cards);
        let row = row(&ctx, &board, &page, &s);
        let feet = row.feet();
        if still {
            for _ in 0..(if s.doze { 60 * 40 } else { 60 * 5 + 17 }) {
                self.t += 1.0 / 60.0;
                let v = played(s.player, self.t);
                light.tick(1.0 / 60.0, v);
                signal.tick(1.0 / 60.0, v, &feet);
            }
            self.t = 0.0;
        } else {
            let dt = ctx.input(|i| i.stable_dt).min(0.1);
            self.t += dt;
            let v = played(s.player, self.t);
            light.tick(dt, v);
            signal.tick(dt, v, &feet);
            light.pace().and(signal.pace()).ask(&ctx);
            if s.player != Player::Rest {
                ctx.request_repaint(); // (the made-up player doesn't stop)
            }
        }
        let lamps = light.lamps();
        let p = ui.painter().clone();
        p.rect_filled(area, 0.0, look::PAGE);
        if s.rig == "Parts" {
            sheet(&p, area, narrow);
        } else {
            page.draw(&p, &s, &board, &row, &lamps, &signal);
        }
        self.live = Some((self.at, light, signal));
        self.board = Some((self.at, board));
    }
}

fn row(ctx: &egui::Context, board: &Board, page: &Page, s: &Scene) -> Row {
    let (r, kind) = match page.chain {
        Some(r) => (r, Kind::Chain),
        None => (page.stage, Kind::Stage),
    };
    let last = board.blocks.len().saturating_sub(1);
    Row::new(
        ctx,
        board,
        r,
        kind,
        page.narrow,
        &|b| b.def().name.to_string(),
        &|i| !(s.off && i == last && last > 0),
    )
}

/// The page's boxes, as the look's pictures have them.
struct Page {
    narrow: bool,
    top: Rect,
    left: Rect,
    main: Rect,
    /// Over the stage: what the rig is for, or the open piece's name.
    head: Rect,
    stage: Rect,
    deck: Option<Rect>,
    chain: Option<Rect>,
    bottom: Rect,
}

impl Page {
    fn new(area: Rect, narrow: bool, open: bool) -> Page {
        let k = look::text_room().max(1.0);
        let n = |a: f32, b: f32| px(if narrow { a } else { b });
        let (m, gap) = (n(8.0, 14.0), n(8.0, 10.0));
        let r = area.shrink(m);
        let top = Rect::from_min_size(r.min, vec2(r.width(), n(46.0, 52.0)));
        let bottom = Rect::from_min_max(pos2(r.min.x, r.max.y - n(70.0, 84.0) * k), r.max);
        let y = (top.max.y + gap, bottom.min.y - gap);
        let left = Rect::from_min_max(pos2(r.min.x, y.0), pos2(r.min.x + n(206.0, 312.0), y.1));
        let all = Rect::from_min_max(pos2(left.max.x + gap, y.0), pos2(r.max.x, y.1));
        let (chain, main) = if open {
            let h = n(132.0, 186.0);
            (
                Some(Rect::from_min_size(all.min, vec2(all.width(), h))),
                Rect::from_min_max(pos2(all.min.x, all.min.y + h + gap), all.max),
            )
        } else {
            (None, all)
        };
        let head = Rect::from_min_size(
            main.min,
            vec2(main.width(), if open { n(44.0, 60.0) } else { n(32.0, 41.0) }),
        );
        let deck = (!open).then(|| {
            let h = n(103.0, 136.0) * k;
            Rect::from_min_max(pos2(main.min.x, main.max.y - h), main.max)
        });
        let foot = deck.map_or(main.max.y - px(1.0), |d| d.min.y);
        let edge = px(1.0);
        Page {
            narrow,
            top,
            left,
            main,
            head,
            stage: Rect::from_min_max(pos2(main.min.x + edge, head.max.y), pos2(main.max.x - edge, foot)),
            deck,
            chain,
            bottom,
        }
    }

    fn draw(&self, p: &Painter, s: &Scene, board: &Board, row: &Row, l: &Lamps, g: &Signal) {
        let changed = s.piece;
        self.header(p, s, changed);
        self.list(p, s);
        self.tools(p, s, g);
        parts::panel(p, self.main);
        let small = Type::Key.style(look::CAPTION);
        // the stage
        let place = match self.chain {
            Some(_) => Place::new(self.stage, Kind::Piece, self.narrow, false),
            None => row.place,
        };
        if let Some(c) = self.chain {
            backdrop::draw(p, &row.place, l);
            self.standing(&p.with_clip_rect(c), board, row, l, g);
            if let Some(x) = row.pieces.get(open_one(board)) {
                parts::around(p, x.hit(), St::default().on(true));
            }
            backdrop::corners(p, c, px(look::RADIUS), true, look::PAGE);
            p.rect_stroke(
                c,
                px(look::RADIUS),
                egui::Stroke::new(px(1.0), look::LINE),
                egui::StrokeKind::Inside,
            );
        }
        if s.cards {
            return self.cards(p);
        }
        backdrop::draw(p, &place, l);
        if self.chain.is_some() {
            backdrop::corners(
                &p.with_clip_rect(self.main.expand(1.0)),
                self.stage,
                px(look::RADIUS),
                true,
                look::PANEL,
            );
        }
        let q = p.with_clip_rect(self.stage);
        let y = self.head.center().y;
        let x = self.head.min.x + px(18.0);
        if self.chain.is_some() {
            self.open_piece(p, &q, board, &place, l, g);
            return;
        }
        let words = match s.rig.as_str() {
            "Clean" | "Four" => "bright and clean, for chords and picking",
            "Crunch" | "Three" => "a classic rock crunch, for riffs",
            "Metal" => "tight and heavy, for chugging",
            "Ambient" => "clean with long echoes",
            _ => "one of yours",
        };
        text::draw(
            p,
            words,
            pos2(x, y),
            Align2::LEFT_CENTER,
            small,
            Some(self.head.width() * 0.5),
        );
        if !self.narrow {
            let w = "Click a piece for its knobs \u{b7} drag to move it \u{b7} double-click to turn it off";
            text::draw(
                p,
                w,
                pos2(self.head.max.x - px(18.0), y),
                Align2::RIGHT_CENTER,
                small,
                Some(self.head.width() * 0.5),
            );
        }
        if board.blocks.is_empty() {
            self.empty(&q, &place);
        }
        self.standing(&q, board, row, l, g);
        if let Some(d) = self.deck {
            self.easy(p, d);
        }
    }

    fn standing(&self, p: &Painter, board: &Board, row: &Row, l: &Lamps, g: &Signal) {
        row.draw(p, board, l, g);
        for at in &row.gaps {
            parts::plus(p, *at, St::default());
        }
    }

    fn header(&self, p: &Painter, s: &Scene, changed: bool) {
        let t = self.top;
        let k = px(if self.narrow { 36.0 } else { 40.0 });
        let y = t.center().y;
        let square = |x: f32| Rect::from_center_size(pos2(x, y), vec2(k, k));
        parts::key(
            p,
            square(t.min.x + 0.5 * k + px(2.0)),
            "",
            Mark::Icon(Icon::Left),
            Key::Main,
            St::default(),
        );
        let x = t.min.x + k + px(18.0);
        let name = text::draw(
            p,
            &s.rig,
            pos2(x, y - px(9.0)),
            Align2::LEFT_CENTER,
            Type::Title.style(look::TEXT),
            None,
        );
        let mut nx = name.max.x + px(9.0);
        if changed {
            let r = text::draw(
                p,
                "changed",
                pos2(nx, y - px(8.0)),
                Align2::LEFT_CENTER,
                Type::Key.style(look::AMBER),
                None,
            );
            nx = r.max.x + px(8.0);
        }
        parts::star(p, pos2(nx + px(7.0), y - px(9.0)), St::default());
        let sub = if changed {
            "Save keeps yours in Mine"
        } else {
            "Ready-made \u{b7} plays when no song is open"
        };
        let r = text::draw(
            p,
            sub,
            pos2(x, y + px(12.0)),
            Align2::LEFT_CENTER,
            Type::Small.style(look::CAPTION),
            None,
        );
        let h = parts::key_h();
        let at = |x: f32, w: f32| Rect::from_min_size(pos2(x, y - 0.5 * h), vec2(w, h));
        parts::key(
            p,
            at(r.max.x.max(nx) + px(14.0), px(50.0)),
            "\u{2022}\u{2022}\u{2022}",
            Mark::None,
            Key::Main,
            St::default(),
        );
        parts::key(
            p,
            square(t.max.x - 0.5 * k - px(2.0)),
            "?",
            Mark::None,
            Key::Main,
            St::default(),
        );
        let mut x = t.max.x - k - px(12.0);
        let mut key = |w: &str, m: Mark, l: Key, st: St| {
            let kw = parts::key_w(p.ctx(), w, m);
            x -= kw;
            parts::key(p, at(x, kw), w, m, l, st);
            x -= px(8.0);
        };
        if changed {
            key("Save", Mark::None, Key::Amber, St::default());
            key("Put back", Mark::None, Key::Main, St::default());
            key("Compare", Mark::None, Key::Main, St::default());
            key("Undo", Mark::Icon(Icon::Undo), Key::Main, St::default());
        } else {
            let off = St {
                off: true,
                ..St::default()
            };
            key("Undo", Mark::Icon(Icon::Undo), Key::Quiet, off);
        }
    }

    fn list(&self, p: &Painter, s: &Scene) {
        parts::panel(p, self.left);
        let k = look::text_room().max(1.0);
        let r = self.left.shrink(px(if self.narrow { 10.0 } else { 14.0 }));
        let h = parts::key_h();
        text::draw(
            p,
            "Rigs",
            pos2(r.min.x, r.min.y + 0.5 * h),
            Align2::LEFT_CENTER,
            Type::Head.style(look::TEXT),
            None,
        );
        let w = parts::key_w(p.ctx(), "New", Mark::Icon(Icon::Plus));
        let new = Rect::from_min_size(pos2(r.max.x - w, r.min.y), vec2(w, h));
        parts::key(p, new, "New", Mark::Icon(Icon::Plus), Key::Main, St::default());
        let mut y = r.min.y + h + px(10.0);
        let tabs = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), px(32.0) * k));
        parts::tabs(p, tabs, &["Songs", "Ready-made", "Mine"], 1, |_| St::default());
        y = tabs.max.y + px(9.0);
        let f = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), px(36.0) * k));
        parts::field(p, f, Some(Icon::Search), Some("Find a rig"), St::default());
        y = f.max.y + px(9.0);
        let all = Rect::from_min_max(pos2(r.min.x, r.max.y - px(39.0) * k), r.max);
        parts::key(p, all, "All your gear", Mark::None, Key::Main, St::default());
        let foot = all.min.y - px(8.0);
        let q = p.with_clip_rect(Rect::from_min_max(pos2(r.min.x, y), pos2(r.max.x, foot)));
        for (name, b) in presets() {
            let words = match name {
                "Clean" => "bright and clean, for chords",
                "Crunch" => "a classic rock crunch",
                "Lead" => "smooth and singing, for solos",
                "Metal" => "tight and heavy, for chugging",
                "Blues" => "warm, a little hairy",
                _ => "for picking",
            };
            let th = if self.narrow { 0.0 } else { px(36.0) };
            let small = Type::Small.style(look::CAPTION);
            let lines = text::wrap_max(p.ctx(), words, small, r.width() - px(44.0), 2);
            let h = px(29.0 + 16.0 * lines.len() as f32) * k + th + px(6.0);
            let c = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), h));
            if c.min.y > foot {
                break;
            }
            let on = name.eq_ignore_ascii_case(&s.rig) || (name == "Crunch" && s.rig == "Three");
            parts::row(&q, c, St::default().on(on));
            let x = c.min.x + px(11.0);
            let w = c.width() - px(40.0);
            text::draw(
                &q,
                name,
                pos2(x, c.min.y + px(9.0)),
                Align2::LEFT_TOP,
                Type::Name.style(look::TEXT),
                Some(w),
            );
            for (i, l) in lines.iter().enumerate() {
                let at = pos2(x, c.min.y + px(9.0) + px(17.0 + 16.0 * i as f32) * k);
                text::draw(&q, l, at, Align2::LEFT_TOP, small, None);
            }
            parts::star(
                &q,
                pos2(c.max.x - px(17.0), c.min.y + px(24.0)),
                St::default().on(name == "Crunch"),
            );
            if th > 0.0 {
                let mut x = x;
                for b in &b.blocks {
                    let sz = pedalfaces::board_size(b);
                    let tall = match b.def().kind {
                        Gear::Cab => 27.0,
                        _ if sz.x > sz.y * 1.4 => 17.0,
                        _ => 18.0,
                    };
                    let m = px(tall) / sz.y * sz;
                    let r = Rect::from_min_size(pos2(x, c.max.y - px(10.0) - m.y), m);
                    if r.max.x > c.max.x - px(8.0) {
                        break;
                    }
                    stand::thumb(&q, r, b);
                    x += m.x + px(8.0);
                }
            }
            y += h + px(1.0);
        }
    }

    fn easy(&self, p: &Painter, d: Rect) {
        parts::deck(p, d);
        let knobs = [
            ("Gain", 0.3, "Amp: Volume"),
            ("Bass", 0.5, "Amp: Bass"),
            ("Middle", 0.5, "Amp: Middle"),
            ("Treble", 0.6, "Amp: Treble"),
            ("Space", 0.3, "Spring: Mix"),
            ("Level", 0.6, "whole rig"),
        ];
        let n = knobs.len() as f32;
        let k = look::text_room().max(1.0);
        for (i, (name, u, of)) in knobs.iter().enumerate() {
            let v = format!("{:.1}", u * 10.0);
            let (a, b) = (Type::Key.style(look::TEXT), Type::Number.style(look::TEXT_2));
            let runs: [(&str, text::Style); 3] = [(*name, a), (" ", a), (&v, b)];
            let small = Type::Tiny.style(look::CAPTION);
            if self.narrow {
                let c = pos2(d.min.x + d.width() * (i as f32 + 0.5) / n, d.min.y + px(34.0));
                parts::knob(p, c, px(look::KNOB_NARROW), *u, St::default());
                text::draw_runs(p, &runs, pos2(c.x, c.y + px(27.0)), Align2::CENTER_TOP);
                text::draw(
                    p,
                    of,
                    pos2(c.x, c.y + px(27.0) + px(17.0) * k),
                    Align2::CENTER_TOP,
                    small,
                    None,
                );
            } else {
                let w = (d.width() - px(150.0)) / n;
                let c = pos2(d.min.x + px(75.0) + w * i as f32 + px(34.0), d.min.y + px(44.0));
                parts::knob(p, c, px(look::KNOB), *u, St::default());
                let x = c.x + px(40.0);
                text::draw_runs(p, &runs, pos2(x, c.y - px(9.0) * k), Align2::LEFT_CENTER);
                text::draw(
                    p,
                    of,
                    pos2(x, c.y + px(9.0) * k),
                    Align2::LEFT_CENTER,
                    small,
                    None,
                );
            }
        }
        if !self.narrow {
            let words = [
                "Heavier",
                "Cleaner",
                "Brighter",
                "Warmer",
                "More space",
                "Less noise",
            ];
            let h = parts::key_h();
            let ws: Vec<f32> = words
                .iter()
                .map(|w| parts::key_w(p.ctx(), w, Mark::None))
                .collect();
            let all = ws.iter().sum::<f32>() + px(8.0) * 5.0;
            let mut x = d.center().x - 0.5 * all;
            let y = d.max.y - px(16.0) - h;
            let small = Type::Key.style(look::CAPTION);
            text::draw(
                p,
                "Make it",
                pos2(x - px(14.0), y + 0.5 * h),
                Align2::RIGHT_CENTER,
                small,
                None,
            );
            for (t, w) in words.iter().zip(ws) {
                let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
                parts::key(p, r, t, Mark::None, Key::Main, St::default());
                x += w + px(8.0);
            }
        }
    }

    fn tools(&self, p: &Painter, s: &Scene, g: &Signal) {
        let b = self.bottom;
        parts::panel(p, b);
        let n = |a: f32, b: f32| px(if self.narrow { a } else { b });
        let c = b.center().y;
        let mut x = b.min.x + n(12.0, 22.0);
        let y = b.min.y + n(7.0, 10.0);
        let k = look::text_room().max(1.0);
        let level = match s.player {
            Player::Rest => -60.0,
            _ => (-36.0 + 31.0 * g.swell(0.0)).max(-50.0),
        };
        let mr = Rect::from_min_size(pos2(x, y + px(16.0) * k), vec2(n(124.0, 212.0), n(27.0, 32.0)));
        let t = parts::caps(p, "YOUR GUITAR", pos2(x, y), Align2::LEFT_TOP);
        let v = if s.player == Player::Rest {
            "\u{2013}".into()
        } else {
            format!("{level:.0} dB")
        };
        text::draw(
            p,
            &v,
            pos2(t.max.x + px(10.0), t.center().y),
            Align2::LEFT_CENTER,
            Type::Number.style(look::TEXT),
            None,
        );
        parts::meter(p, mr, level, Some(level + 6.0), self.narrow, k < 1.05);
        x = mr.max.x + n(20.0, 20.0);
        let h = parts::key_h();
        let key = |x: &mut f32, w: &str, m: Mark, l: Key, st: St| {
            let kw = parts::key_w(p.ctx(), w, m);
            parts::key(
                p,
                Rect::from_min_size(pos2(*x, c - 0.5 * h), vec2(kw, h)),
                w,
                m,
                l,
                st,
            );
            *x += kw + n(8.0, 16.0);
        };
        if !self.narrow {
            key(&mut x, "Set level", Mark::None, Key::Quiet, St::default());
        }
        key(&mut x, "Noise gate off", Mark::None, Key::Quiet, St::default());
        parts::rule(p, pos2(x, b.min.y + px(18.0)), pos2(x, b.max.y - px(18.0)));
        x += n(12.0, 18.0);
        let tr = Rect::from_min_size(pos2(x, y + px(16.0) * k), vec2(n(150.0, 214.0), n(36.0, 42.0)));
        parts::caps(p, "TUNER", pos2(x, y), Align2::LEFT_TOP);
        parts::tuner(p, tr, (s.player != Player::Rest).then_some(("A", 4.0)));
        x = tr.max.x + n(18.0, 160.0);
        if s.rec {
            key(
                &mut x,
                "Stop 0:12",
                Mark::Lamp(look::RED),
                Key::Main,
                St::default().on(true),
            );
        } else {
            key(&mut x, "Record", Mark::Lamp(look::RED), Key::Main, St::default());
        }
        key(&mut x, "Takes 3", Mark::None, Key::Quiet, St::default());
        let w = n(96.0, 170.0);
        let f = Rect::from_min_size(pos2(b.max.x - n(12.0, 22.0) - w, c - px(8.0)), vec2(w, px(30.0)));
        let t = parts::caps(p, "VOLUME", pos2(f.min.x, y), Align2::LEFT_TOP);
        text::draw(
            p,
            "60%",
            pos2(t.max.x + px(10.0), t.center().y),
            Align2::LEFT_CENTER,
            Type::Number.style(look::TEXT),
            None,
        );
        parts::fader(p, f, 0.6, St::default());
    }

    /// The first rig's three places.
    fn empty(&self, p: &Painter, at: &Place) {
        let n = |a: f32, b: f32| px(if self.narrow { a } else { b });
        let sizes = [
            (n(110.0, 170.0), n(110.0, 150.0)),
            (n(170.0, 270.0), n(130.0, 170.0)),
            (n(150.0, 230.0), n(150.0, 260.0)),
        ];
        let words = [
            ("Pedals", "in front of the amp"),
            ("Amp", "start here"),
            ("Cab", "after the amp"),
        ];
        let gap = n(24.0, 48.0);
        let all = sizes.iter().map(|s| s.0).sum::<f32>() + 2.0 * gap;
        let mut x = at.rect.center().x - 0.5 * all;
        for (i, ((w, h), (a, b))) in sizes.into_iter().zip(words).enumerate() {
            let r = Rect::from_min_size(pos2(x, at.base - h), vec2(w, h));
            parts::place(p, r, a, b, St::default().on(i == 1));
            x += w + gap;
        }
    }

    fn open_piece(&self, p: &Painter, q: &Painter, board: &Board, at: &Place, l: &Lamps, g: &Signal) {
        let Some(b) = board.blocks.get(open_one(board)) else {
            return;
        };
        let h = parts::key_h();
        let y = self.head.center().y;
        let mut x = self.head.min.x + px(18.0);
        let w = parts::key_w(p.ctx(), "Whole rig", Mark::Icon(Icon::Left));
        let r = Rect::from_min_size(pos2(x, y - 0.5 * h), vec2(w, h));
        parts::key(
            p,
            r,
            "Whole rig",
            Mark::Icon(Icon::Left),
            Key::Main,
            St::default(),
        );
        x += w + px(12.0);
        text::draw(
            p,
            b.def().name,
            pos2(x, y),
            Align2::LEFT_CENTER,
            Type::Head.style(look::TEXT),
            None,
        );
        let mut x = self.head.max.x - px(18.0);
        let keys = [
            ("About", Mark::None, Key::Quiet),
            ("Back panel", Mark::None, Key::Quiet),
            ("Take out", Mark::None, Key::Quiet),
            ("On", Mark::Lamp(look::GREEN), Key::Main),
            ("Change", Mark::None, Key::Main),
        ];
        for (t, m, k) in keys.into_iter().skip(usize::from(self.narrow)) {
            let w = parts::key_w(p.ctx(), t, m);
            x -= w;
            parts::key(
                p,
                Rect::from_min_size(pos2(x, y - 0.5 * h), vec2(w, h)),
                t,
                m,
                k,
                St::default(),
            );
            x -= px(8.0);
        }
        let r = stand::alone(at, b, Detail::Full);
        let shown = pedalfaces::standing_in(b, r);
        stand::shadow(q, at, shown, l);
        stand::piece(q, r, b, l, 1.0, Detail::Full, Hot::default());
        let run = line::Run {
            x0: at.rect.min.x + px(12.0),
            x1: at.rect.max.x - px(12.0),
            y: at.line,
            drop: 0.0,
            clear: 1.0,
            tall: px(look::LINE_TALL),
        };
        q.add(egui::Shape::mesh(line::mesh(
            &run,
            g,
            &[],
            1.0 / p.pixels_per_point(),
        )));
    }

    /// Gear cards: the wall as it stands behind one piece.
    fn cards(&self, p: &Painter) {
        let r = Rect::from_min_max(self.head.min, self.main.max).shrink(px(14.0));
        let l = Lamps::still();
        let (cols, gap) = (if self.narrow { 4 } else { 6 }, px(8.0));
        let w = (r.width() - gap * (cols - 1) as f32) / cols as f32;
        let h = px(150.0);
        let ids = [
            "green",
            "round_fuzz",
            "wah",
            "amp_clean",
            "amp_crunch",
            "amp_modern",
            "cab_1x12",
            "cab_4x12",
            "chorus",
            "tape_echo",
            "spring",
            "plate",
        ];
        for (i, b) in ids.iter().filter_map(|i| Block::of(i)).enumerate() {
            let at = r.min + vec2((i % cols) as f32 * (w + gap), (i / cols) as f32 * (h + gap));
            let c = Rect::from_min_size(at, vec2(w, h));
            if c.max.y > r.max.y {
                break;
            }
            parts::well(p, c);
            let pic = Rect::from_min_size(c.min, vec2(w, h - px(46.0))).shrink(px(1.0));
            let place = Place::new(pic, Kind::Card, self.narrow, false);
            backdrop::draw(p, &place, &l);
            let b_r = stand::alone(&place, &b, Detail::Board);
            stand::shadow(&p.with_clip_rect(pic), &place, b_r, &l);
            stand::piece(
                &p.with_clip_rect(pic),
                b_r,
                &b,
                &l,
                1.0,
                Detail::Board,
                Hot::default(),
            );
            backdrop::corners(p, pic, px(look::RADIUS_KEY - 1.0), false, look::PANEL);
            let st = St {
                hover: i == 1,
                on: i == 4,
                ..St::default()
            };
            parts::around(p, c, st);
            if i == 4 {
                parts::tag(
                    p,
                    "In the rig",
                    c.right_top() + vec2(-px(5.0), px(5.0)),
                    look::TEXT,
                );
            }
            let x = c.min.x + px(11.0);
            let (a, s) = (Type::Name.style(look::TEXT), Type::Small.style(look::CAPTION));
            text::draw(
                p,
                b.def().name,
                pos2(x, pic.max.y + px(7.0)),
                Align2::LEFT_TOP,
                a,
                Some(w - px(20.0)),
            );
            let kind = stand::word(&b).to_lowercase();
            text::draw(
                p,
                &kind,
                pos2(x, pic.max.y + px(25.0)),
                Align2::LEFT_TOP,
                s,
                Some(w - px(20.0)),
            );
        }
    }
}

/// The piece the open view shows: the amp.
fn open_one(b: &Board) -> usize {
    b.blocks
        .iter()
        .position(|x| x.def().kind == Gear::Amp)
        .unwrap_or(0)
}

/// Every control in every state, one kind a row.
fn sheet(p: &Painter, area: Rect, narrow: bool) {
    let r = area.shrink(px(14.0));
    parts::panel(p, r);
    let rest = St::default();
    let states = [
        ("rest", rest),
        ("hover", St { hover: true, ..rest }),
        (
            "pressed",
            St {
                hover: true,
                down: true,
                ..rest
            },
        ),
        ("on", St { on: true, ..rest }),
        ("disabled", St { off: true, ..rest }),
        ("focused", St { focus: true, ..rest }),
    ];
    let x0 = r.min.x + px(if narrow { 80.0 } else { 120.0 });
    let col = (r.max.x - x0) / states.len() as f32;
    let head = |y: f32, w: &str| {
        parts::caps(p, w, pos2(r.min.x + px(14.0), y), Align2::LEFT_CENTER);
    };
    for (i, (n, _)) in states.iter().enumerate() {
        parts::caps(
            p,
            &n.to_uppercase(),
            pos2(x0 + col * (i as f32 + 0.5), r.min.y + px(18.0)),
            Align2::CENTER_CENTER,
        );
    }
    let step = (r.height() - px(40.0)) / 11.5;
    let y = |i: usize| r.min.y + px(40.0) + step * (i as f32 + 0.5);
    let names = [
        "MAIN",
        "QUIET",
        "AMBER",
        "TABS",
        "FIELD",
        "ROW",
        "KNOB",
        "FADER",
        "+ AND STAR",
        "METER",
        "TUNER",
    ];
    for (i, n) in names.iter().enumerate() {
        head(y(i), n);
    }
    let h = parts::key_h();
    for (i, (_, st)) in states.iter().enumerate() {
        let c = |row: usize| pos2(x0 + col * (i as f32 + 0.5), y(row));
        let st = *st;
        let w = (col - px(20.0)).min(px(200.0));
        for (row, (words, mark, k)) in [
            ("Record", Mark::Lamp(look::RED), Key::Main),
            ("Take out", Mark::None, Key::Quiet),
            ("Save", Mark::None, Key::Amber),
        ]
        .into_iter()
        .enumerate()
        {
            let kw = parts::key_w(p.ctx(), words, mark);
            parts::key(p, Rect::from_center_size(c(row), vec2(kw, h)), words, mark, k, st);
        }
        let b = |row: usize, h: f32| Rect::from_center_size(c(row), vec2(w, h));
        parts::tabs(p, b(3, px(32.0)), &["Songs", "Mine"], usize::from(!st.on), |i| {
            if i == 0 { st } else { rest }
        });
        parts::field(p, b(4, px(34.0)), Some(Icon::Search), Some("Find a rig"), st);
        parts::row(p, b(5, px(36.0)), st);
        text::draw(
            p,
            "Crunch",
            b(5, px(36.0)).left_center() + vec2(px(11.0), 0.0),
            Align2::LEFT_CENTER,
            Type::Name.style(look::TEXT),
            None,
        );
        parts::knob(p, c(6), px(30.0), 0.2 + 0.12 * i as f32, st);
        parts::fader(p, b(7, px(28.0)), 0.6, st);
        parts::plus(p, c(8) - vec2(px(22.0), 0.0), st);
        parts::star(p, c(8) + vec2(px(22.0), 0.0), st);
        let db = [-60.0, -40.0, -24.0, -12.0, -5.0, 0.0][i];
        parts::meter(p, b(9, px(30.0)), db, Some(db + 5.0), w < px(190.0), true);
        let heard = [
            None,
            Some(("A", 0.0)),
            Some(("E", -18.0)),
            Some(("B", 32.0)),
            Some(("F\u{266f}", 4.0)),
            Some(("G", -49.0)),
        ][i];
        parts::tuner(p, b(10, px(38.0)), heard);
    }
    let at: Pos2 = pos2(r.max.x - px(20.0), r.max.y - px(24.0));
    parts::tag(p, "Yours", at, Color32::from_rgb(0xc4, 0xc3, 0xbe));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scene_is_read_from_its_words() {
        let s = Scene::parse("Metal:hard:rec");
        assert!(s.rig == "Metal" && s.player == Player::Hard && s.rec && !s.piece);
        assert_eq!(Scene::parse("Clean:doze").player, Player::Rest);
        for r in ["Three", "Four", "Eight", "Clean", "ambient"] {
            assert!(!Scene::parse(r).board().blocks.is_empty(), "{r}");
        }
    }

    /// A window of the page at 2560 x 1440, `n` frames of 1/60 s; the CPU each took (ms), drawing and cutting into
    /// triangles, and what the last asked for next.
    fn frames(scene: &str, n: usize) -> (Vec<f64>, std::time::Duration) {
        let s = (2560.0f64 / 1400.0).min(1440.0 / 820.0);
        qrs_ui::units::with_scale(s, || {
            let ctx = egui::Context::default();
            text::install(&ctx);
            let area = Rect::from_min_size(Pos2::ZERO, vec2(2560.0, 1440.0) / s as f32);
            let mut show = Show {
                scenes: vec![Scene::parse(scene)],
                at: 0,
                live: None,
                board: None,
                t: 0.0,
            };
            backdrop::wait();
            ctx.set_pixels_per_point(s as f32);
            let (mut took, mut next) = (Vec::new(), std::time::Duration::ZERO);
            for i in 0..n {
                let input = egui::RawInput {
                    screen_rect: Some(area),
                    time: Some(i as f64 / 60.0),
                    ..Default::default()
                };
                let t = crate::perf::own_ms();
                let mut out = ctx.run_ui(input, |ui| show.ui(ui, area));
                out.textures_delta.clear();
                let made = ctx.tessellate(out.shapes, s as f32);
                took.push(crate::perf::own_ms() - t);
                assert!(!made.is_empty());
                next = out
                    .viewport_output
                    .values()
                    .map(|v| v.repaint_delay)
                    .min()
                    .unwrap_or(std::time::Duration::MAX);
            }
            (took, next)
        })
    }

    /// A room nobody plays in comes to rest: once settled it asks for no frame at all.
    #[test]
    fn a_silent_settled_room_asks_for_no_frames() {
        let (_, next) = frames("Clean:rest", 60 * 45);
        assert!(next > std::time::Duration::from_secs(60), "{next:?}");
        let (_, next) = frames("Clean:soft", 30);
        assert_eq!(next, std::time::Duration::ZERO, "it does while it's played");
    }

    /// For the numbers: cargo test --profile fast -p qrs-app what_a_frame_costs -- --ignored --nocapture
    #[test]
    #[ignore = "prints times"]
    fn what_a_frame_costs() {
        for s in ["Clean:hard", "Eight:hard", "Clean:hard:piece"] {
            let (mut t, _) = frames(s, 400);
            let mut t = t.split_off(100);
            t.sort_by(f64::total_cmp);
            println!(
                "{s}: {:.2} ms in the middle, {:.2} ms at 95 %",
                t[t.len() / 2],
                t[t.len() * 95 / 100]
            );
        }
    }
}
