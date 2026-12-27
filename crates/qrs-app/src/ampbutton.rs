//! The AMP ROOM button at the foot of the sidebar, on Home and every library page (PLAN.md P22.1): since D73 an amp
//! head (head.rs, the owner's mockup A6): its VU meter's needle follows the guitar's input with a VU's ballistics,
//! the peak lamp in the meter glows with how hard you play, the room's rig is engraved under "Amp Room"; click it or
//! press A for the amp room. New code (no Python source).

use eframe::egui;
use egui::{Align2, Color32, CursorIcon, Painter, Rect, Response, Sense, Ui, pos2};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::interact;
use qrs_ui::{glass, paint};

use crate::listen::Listen;

mod head;
pub use head::meter;

use crate::state::AppState;

/// How far inside the glass plate the head is drawn (points): its 4 unit corners then sit within the plate's 16 point
/// ones.
const GLASS_IN: f32 = 3.5;

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// What the button shows under its label.
pub struct Look<'a> {
    /// The rig ("Reptilia lead, warmer", or its chain).
    pub rig: &'a str,
}

/// The button in `r` (it stays still under the pointer: no lift on hover. Owner request, 2026-11-03). Returns its
/// response.
pub fn button(ui: &Ui, r: Rect, listen: &Listen, look: &Look) -> Response {
    let resp = interact(ui, r, "amp-room-button", Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    // on the dark themes a glass key lies over it; it stays still on hover, as the head does, and sinks when pressed
    let glass = Some(glass::State::of(false, resp.is_pointer_button_down_on()));
    draw(ui.painter(), r, listen, look.rig, glass);
    resp
}

/// The head in `r`; with `glass` (the dark themes) the Crown glass plate over it in that state, as a glass key: the head
/// drawn a little inside it (so the plate's 16 point corners cover the head's), seen through the glass, which takes
/// the acrylic sheet's place, the room reflected in it and its soft shadow round it.
pub fn draw(p: &Painter, r: Rect, listen: &Listen, rig: &str, glass: Option<glass::State>) {
    let hot = listen.hot();
    let body = r;
    // a red glow under it while the input is too hot (the green one while it heard you went: owner, 2026-11-03)
    if hot {
        paint::glow(
            p,
            body,
            Color32::from_rgb(0xf0, 0x64, 0x5a),
            px(16.0),
            Some(0.45),
            Some(body.height() * 0.11),
        );
    }
    // the amp head (D73): the lamp in its meter glows with how hard you play
    let sub = if hot {
        format!("Too hot · input {:.0} dB", listen.peak_db.min(0.0).round() + 0.0)
    } else {
        format!("Rig · {rig}")
    };
    let head_r = if glass.is_some() {
        body.shrink(px(GLASS_IN))
    } else {
        body
    };
    // Daylight lays its own plate, one face and one rim: the head's plate inside the glass's rim and hairline read
    // as a doubled rim with broken corners (R1 M5)
    let own = glass.filter(|_| !qrs_ui::theme::is_dark());
    if let Some(state) = own {
        light_plate(p, body, state == glass::State::Pressed);
    }
    head::draw(
        p,
        head_r,
        listen.needle,
        head::lamp_glow(listen),
        &sub,
        hot,
        glass.is_none(),
        own.is_none(),
    );
    if let Some(state) = glass.filter(|_| own.is_none()) {
        glass::key(p, body, state);
    }
}

/// Daylight's button: the theme's raised card with a soft shadow and one 1.5 px white rim.
fn light_plate(p: &Painter, r: Rect, pressed: bool) {
    let rad = px(16.0);
    let shadow = egui::epaint::Shadow {
        offset: [0, if pressed { 1 } else { 2 }],
        blur: if pressed { 4 } else { 9 },
        spread: 0,
        color: Color32::from_black_alpha(34),
    };
    p.add(shadow.as_shape(r, rad));
    let face = if pressed { t().base_hi } else { t().card };
    let rim = egui::Stroke::new(1.5 / p.pixels_per_point(), Color32::from_white_alpha(204));
    p.rect(r, rad, face, rim, egui::StrokeKind::Inside);
}

/// The button's state: the guitar's input, and the room's rig as it names it (read again every 2 s).
#[derive(Default)]
pub struct Amp {
    pub listen: Listen,
    rig_text: Option<(String, std::time::Instant)>,
    /// Screenshots: the button shown hovered.
    pub shot_hover: bool,
}

impl Amp {
    /// The button in `body`: the input on its VU, the rig and the note; it repaints only while there's sound or
    /// the needle is still moving (and looks for sound four times a second otherwise). True when clicked.
    pub fn ui(&mut self, ui: &Ui, st: &AppState, body: Rect, key: bool) -> bool {
        let engine = st.audio.as_ref().map(|a| a.engine.clone());
        self.listen.set_instrument(st.instrument());
        let live = self.listen.update(engine.as_deref());
        // (through `repaint`, P57.8: egui takes a frame off a raw 33 ms, so a guitar ringing on Home drew it 60 times
        // a second, not D632's 30)
        if live {
            crate::repaint::request_after(ui.ctx(), crate::repaint::LIVE);
        } else if engine.as_ref().is_some_and(|e| e.status().input.is_some()) {
            crate::repaint::request_after(ui.ctx(), crate::repaint::REST);
        }
        if self
            .rig_text
            .as_ref()
            .is_none_or(|(_, at)| at.elapsed().as_secs_f32() > 2.0)
        {
            self.rig_text = Some((crate::room::rig_label(&st.config), std::time::Instant::now()));
        }
        let rig = self.rig_text.as_ref().map(|r| r.0.clone()).unwrap_or_default();
        let look = Look { rig: &rig };
        let resp = button(ui, body, &self.listen, &look);
        if resp.hovered() || self.shot_hover {
            let l = &self.listen;
            let how = if engine.is_none() {
                "Audio is off".to_string()
            } else if l.hot() {
                format!("Input {:.0} dB, too hot", l.peak_shown())
            } else if l.level_db < -60.0 {
                "Nothing heard yet".into()
            } else {
                // (the peak, judged by the guitar setup's own marks, D1089)
                let db = l.peak_shown();
                let word = crate::guitar_setup::level_word(db);
                match l.note() {
                    Some((n, o, c)) => {
                        format!("Input {db:.0} dB, {word} \u{b7} {n}{o} {c:+}\u{a2}")
                    }
                    None => format!("Input {db:.0} dB, {word}"),
                }
            };
            // (over the page drawn after the strip)
            let top = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::new("amp-room-tip"),
            ));
            crate::player::draw_tip(
                &top,
                &qrs_ui::tip::Tip::new("Open the amp room")
                    .note(how)
                    .keys(if key { "A / F3" } else { "F3" }),
                pos2(body.center().x, body.min.y - px(10.0)),
                Align2::CENTER_BOTTOM,
                st.ctx.content_rect(),
            );
        }
        resp.clicked()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// P57.8 (D632): Home's amp button asks for at most 4 frames a second with a silent input, and 30 (not 60) while
    /// a guitar is heard. Its raw 33 ms request came out at 16 ms once egui took a frame off it; drive mode's stand-in
    /// guitar showed it as "Home draws 60 a second at rest".
    #[test]
    fn an_idle_page_asks_for_no_more_than_4_frames_a_second() {
        assert_eq!(frames_asked("null"), Duration::from_millis(250));
    }

    #[test]
    fn a_guitar_heard_on_home_asks_for_30_frames_a_second_not_60() {
        let wait = frames_asked("null:sine");
        assert!(wait >= Duration::from_millis(32), "{wait:?}");
    }

    /// The shortest wait the amp button asks for between frames, once its needle has settled (after 1.5 s of frames
    /// 15 ms apart), on a running engine with the null input `id`.
    fn frames_asked(id: &str) -> Duration {
        use qrs_audio::backend::Backend;
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let dir = std::env::temp_dir().join(format!("qrs-ampbutton-{}-{}", std::process::id(), id.len()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = AppState::for_test(&ctx, dir.clone(), Default::default());
        let device = || {
            qrs_audio::Choice::Device(qrs_audio::DevicePref {
                backend: Backend::Null,
                id: id.into(),
                name: "Test signal".into(),
            })
        };
        st.audio_mode = crate::state::AudioMode::Devices;
        st.audio = Some(qrs_audio::Audio::start(
            qrs_audio::AudioPrefs {
                input: device(),
                channel: Some(0),
                output: device(),
                use_rs_setup: false,
                ..Default::default()
            },
            Vec::new(),
        ));
        let delays = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&delays);
        ctx.set_request_repaint_callback(move |info| seen.lock().unwrap().push(info.delay));
        let mut amp = Amp::default();
        let t = Instant::now();
        let mut shortest = Duration::MAX;
        while t.elapsed() < Duration::from_secs(3) {
            delays.lock().unwrap().clear();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let r = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 120.0));
                amp.ui(ui, &st, r, false);
            });
            out.textures_delta.clear();
            if t.elapsed() > Duration::from_millis(1500)
                && let Some(&d) = delays.lock().unwrap().iter().min()
            {
                shortest = shortest.min(d);
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        shortest
    }
}
