//! What a build without the `shots` feature (the shared builds: tools/package.ps1, the public kit, the Mac and Linux
//! bundles) keeps of the screenshot and test harness: the few calls ordinary code makes into it, as nothing at all
//! (P54.13, D445). The harness itself (`shots`, `shotclock`, `layoutcheck`, `gallery`, `drive`, `songtones`, the NAM
//! check) is compiled only with the feature, which dev builds have on by default.

/// The song clock a screenshot sets (`crate::shotclock` in a build with shots): never set here.
pub mod shotclock {
    pub fn shot_now() -> Option<f64> {
        None
    }
}

/// The layout checker's record of drawn art (`crate::layoutcheck`): nothing to record.
pub mod layoutcheck {
    pub fn art(_ctx: &eframe::egui::Context, _r: eframe::egui::Rect) {}
    pub fn read_in_art(_ctx: &eframe::egui::Context, _r: eframe::egui::Rect) {}
    pub fn soft(_tex: eframe::egui::TextureId) {}
    pub fn expect_label(_ctx: &eframe::egui::Context, _r: eframe::egui::Rect, _what: &str) {}
    pub fn shortened(_ctx: &eframe::egui::Context, _r: eframe::egui::Rect, _shown: &str, _whole: &str) {}
    pub fn floating(
        _ctx: &eframe::egui::Context,
        _layer: eframe::egui::LayerId,
        _r: eframe::egui::Rect,
        _what: &str,
        _standing: bool,
    ) {
    }
    pub fn control(
        _ctx: &eframe::egui::Context,
        _layer: eframe::egui::LayerId,
        _r: eframe::egui::Rect,
        _what: &str,
    ) {
    }
    pub fn scroll_view(_ctx: &eframe::egui::Context, _r: eframe::egui::Rect) {}
    pub fn popover(_ctx: &eframe::egui::Context, _r: eframe::egui::Rect, _what: &str) {}
    pub fn whole_words(_ctx: &eframe::egui::Context, _r: eframe::egui::Rect) {}
    pub fn keep_clear(_ctx: &eframe::egui::Context, _r: eframe::egui::Rect, _what: &str) {}
}

/// Drive mode, scripted input for tests (`crate::drive`, D180): never on.
pub mod drive {
    pub fn on() -> bool {
        false
    }

    pub fn check() -> anyhow::Result<()> {
        Ok(())
    }

    /// The real file dialog always opens.
    pub fn pick(_title: &str) -> Option<Option<std::path::PathBuf>> {
        None
    }

    /// A web page always opens.
    pub fn intercept_url(_url: &str) -> bool {
        false
    }
}
