//! The Windows exe's resources: the app icon (Explorer, the taskbar, shortcuts) and its version information.

#[cfg_attr(not(windows), allow(clippy::needless_return))] // the early return is only needless off Windows
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/rsplay.ico");
    // the profile's folder (".../<profile>/build/<pkg>/out"): "dist" for the shared builds, which alone check for
    // updates by themselves (P54.13, D411; Cargo's PROFILE says only release or debug)
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());
    let profile = out
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "build"))
        .and_then(|b| b.parent())
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    println!("cargo:rustc-env=QUICKRS_PROFILE={profile}");
    println!("cargo:rerun-if-env-changed=QUICKRS_UPDATE_PUBKEY");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icons/rsplay.ico")
            .set("ProductName", "quickRS Bristol 2026")
            .set(
                "FileDescription",
                "quickRS Bristol 2026: RS song library and player",
            )
            .set("OriginalFilename", "quickrs.exe")
            .set("InternalName", "quickrs");
        if let Err(e) = res.compile() {
            // no Windows SDK resource compiler: the exe works, just without its icon in Explorer
            println!("cargo:warning=the exe has no icon resource: {e}");
        }
    }
}
