//! P61.19: Settings over a playing song. Its keys (the cursor's, Space among them) never reach the song behind.

use eframe::egui::{self, Event, Key, Modifiers, Pos2, Rect, vec2};

use super::scenarios::H;
use crate::settings::SettingsView;

#[test]
fn settings_keys_do_not_reach_the_song_behind() {
    let mut h = H::new();
    qrs_ui::text::install(&h.st.ctx.clone());
    h.tick(4.0);
    assert!(h.playing(), "a song playing behind");
    let before = (
        h.p.speed(),
        h.range(),
        h.p.tab_score,
        h.p.tab.zoom,
        h.st.config.get("tab_score").cloned(),
    );
    let mut s = SettingsView::new("display");
    let size = vec2(1200.0, 800.0);
    let mut at = h.now();
    let mut keys = vec![
        Key::Space,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowUp,
        Key::PageDown,
        Key::PageUp,
    ];
    keys.extend([
        Key::Tab,
        Key::ArrowDown,
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::Space,
        Key::W,
        Key::S,
    ]);
    keys.extend([Key::Backspace, Key::Home]);
    for key in keys {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events: [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .to_vec(),
            ..Default::default()
        };
        let ctx = h.st.ctx.clone();
        let (p, st) = (&mut h.p, &mut h.st);
        let mut out = ctx.run_ui(input, |ui| {
            // as `app.rs`'s `settings_frame`: the keys to Settings; the song drawn behind it takes none
            for ev in ui.ctx().input(|i| i.events.clone()) {
                s.handle(st, &ev);
            }
            let area = ui.ctx().content_rect();
            p.ui_behind(ui, st, area);
            s.ui(ui, st, Some(p), area, true);
        });
        out.textures_delta.clear();
        h.tick(0.1);
        assert!(h.playing(), "{key:?} stopped the song");
        assert!(h.now() >= at, "{key:?} moved the song back: {} < {at}", h.now());
        assert!(h.now() < at + 2.0, "{key:?} jumped the song");
        at = h.now();
    }
    let after = (
        h.p.speed(),
        h.range(),
        h.p.tab_score,
        h.p.tab.zoom,
        h.st.config.get("tab_score").cloned(),
    );
    assert_eq!(after, before);
    assert!(!s.closed);
}
