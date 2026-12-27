//! "Less motion" (Settings › Display, P63.7): things fade in place and nothing travels. Until it's set here it's what the
//! system asks of every app. New code (no Python source).

use qrs_library::Config;

/// Its config key.
pub const KEY: &str = "less_motion";

pub fn less(cfg: &Config) -> bool {
    cfg.bool(KEY, asked())
}

/// The system's own switch: Windows' "Animation effects", off. (The other systems' aren't read: the switch in Settings is
/// theirs.)
pub fn asked() -> bool {
    #[cfg(all(windows, not(test)))]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        };
        static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ASKED.get_or_init(|| {
            let mut on = windows::core::BOOL(1);
            let to = std::ptr::from_mut(&mut on).cast();
            let flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
            // SAFETY: this query writes one BOOL, which `on` is.
            let read = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(to), flags) };
            read.is_ok() && !on.as_bool()
        })
    }
    #[cfg(not(all(windows, not(test))))]
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn less_motion_is_what_the_system_asks_until_its_set() {
        let mut c = Config::default();
        assert_eq!(less(&c), asked());
        for on in [true, false] {
            c.set(KEY, on);
            assert_eq!(less(&c), on);
        }
    }
}
