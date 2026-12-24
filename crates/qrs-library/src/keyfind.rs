//! RS's keys found in the player's own install (P54.2, D198; new code, no Python source).
//!
//! The keys aren't in RS's own files (Rocksmith2014.exe is packed) and quickRS never reads the running game. They are
//! in plain form in the open-source modding tools players install: the RS Custom Song Toolkit's
//! `RocksmithToolkitLib.dll`, which RSMods puts in the RS folder (`RSMods/`) and CFSM ships too, and DLC Builder's
//! `Rocksmith2014.PSARC.dll` / `Rocksmith2014.SNG.dll` (Rocksmith2014.NET). Each file is read whole (files over
//! 64 MB skipped) and every 32-byte window whose SHA-256 is one of three known digests is a key. Only the digests
//! are in this source, never the keys.
//!
//! Where it looks (`stretches`, in this order, stopping once all three are found; each a few stats, nothing walked
//! deeply; P54.39d, D606):
//! - each song folder and up to two folders above it and Steam's RS folders, then (Windows) any folder named
//!   `Rocksmith*` at the top of a local disk (never a network drive): `<dir>/<name>`, `<dir>/RSMods/<name>` (RSMods installs into the RS folder; a song folder
//!   is usually RS's `dlc` or a folder next to it);
//! - Program Files, Program Files (x86), %LOCALAPPDATA%, %APPDATA%: `<base>/*/<name>` (CFSM, DLC Builder, a Toolkit
//!   install);
//! - Downloads and Desktop: `<base>/<name>`, `<base>/*/<name>`, `<base>/*/*/<name>` (an unzipped Toolkit);
//! - on a Mac, /Applications, ~/Applications, Downloads and Desktop the same shallow way, and the dlc folder's
//!   parents as above (DLC Builder's Mac app keeps its dlls deeper inside the bundle: `<app>/Contents/MacOS/`).
//! - on Linux (P54.43, D675), the Windows tools run under Wine or Proton: in Wine's own prefix (`~/.wine`, or
//!   `$WINEPREFIX`) and RS's Proton prefix (`<steam library>/steamapps/compatdata/221680/pfx`), their Program Files,
//!   Program Files (x86) and each user's AppData the shallow way; then Downloads and Desktop.
//!
//! Plus any file the user picks (`scan_file`).

use std::path::{Path, PathBuf};

use qrs_formats::keys::{Key, Keys};
use sha2::{Digest, Sha256};

/// The file names the keys are looked for in.
pub const FILE_NAMES: [&str; 3] = [
    "RocksmithToolkitLib.dll",
    "Rocksmith2014.PSARC.dll",
    "Rocksmith2014.SNG.dll",
];

/// Files bigger than this aren't read.
pub const MAX_FILE: u64 = 64 << 20;

/// The SHA-256 of each key: psarc, SNG (PC), SNG (Mac).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyHashes {
    pub psarc: [u8; 32],
    pub sng: [u8; 32],
    pub sng_mac: [u8; 32],
}

const fn hex32(s: &str) -> [u8; 32] {
    const fn nib(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => panic!("not lower-case hex"),
        }
    }
    let b = s.as_bytes();
    assert!(b.len() == 64);
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = (nib(b[2 * i]) << 4) | nib(b[2 * i + 1]);
        i += 1;
    }
    out
}

/// RS2014's keys, by their SHA-256.
pub const RS_KEY_HASHES: KeyHashes = KeyHashes {
    psarc: hex32("797ed732235e757fe779ae0517d042803d06ac56a10c7ef55672507d7e67c1ca"),
    sng: hex32("3ccc3de4e1d18edae8cca041b0f4ef44ef72e8da2295ef3ada9d1ecb202d239b"),
    sng_mac: hex32("71a008be85dda34fb29a59b5f0900212e10810547716995b82fc52c56fd17f5f"),
};

/// The keys found, and the file each came from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub psarc: Option<(Key, PathBuf)>,
    pub sng: Option<(Key, PathBuf)>,
    pub sng_mac: Option<(Key, PathBuf)>,
}

impl Found {
    /// How many of the three were found.
    pub fn count(&self) -> usize {
        [&self.psarc, &self.sng, &self.sng_mac]
            .iter()
            .filter(|k| k.is_some())
            .count()
    }

    pub fn complete(&self) -> bool {
        self.count() == 3
    }

    /// Both keys psarc songs need.
    pub fn can_read_psarc(&self) -> bool {
        self.psarc.is_some() && self.sng.is_some()
    }

    /// The files the keys came from (each once, in key order).
    pub fn sources(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for (_, p) in [&self.psarc, &self.sng, &self.sng_mac].into_iter().flatten() {
            if !out.contains(p) {
                out.push(p.clone());
            }
        }
        out
    }

    pub fn keys(&self) -> Keys {
        Keys {
            psarc: self.psarc.as_ref().map(|k| k.0),
            sng: self.sng.as_ref().map(|k| k.0),
            sng_mac: self.sng_mac.as_ref().map(|k| k.0),
            source: None,
        }
    }

    /// "found 3 of 3 in <file>" (the files named, never the keys).
    pub fn summary(&self) -> String {
        let n = self.count();
        if n == 0 {
            return "found none of RS's keys".into();
        }
        let from: Vec<String> = self.sources().iter().map(|p| p.display().to_string()).collect();
        format!("found {n} of 3 in {}", from.join(" and "))
    }
}

/// Look for the keys in `data` (a file's bytes), adding to `found` any not found yet (`from`: the file's path).
///
/// Every 32-byte window is hashed, except those with under 18 different bytes (a random key has about 30, and
/// fewer than 18 hardly ever: code, padding, text and UTF-16 strings are skipped this way).
pub fn scan_bytes(data: &[u8], hashes: &KeyHashes, from: &Path, found: &mut Found) {
    const W: usize = 32;
    const MIN_DISTINCT: u32 = 18;
    if data.len() < W || found.complete() {
        return;
    }
    let mut counts = [0u8; 256];
    let mut distinct = 0u32;
    for &b in &data[..W] {
        if counts[b as usize] == 0 {
            distinct += 1;
        }
        counts[b as usize] += 1;
    }
    let mut i = 0;
    loop {
        if distinct >= MIN_DISTINCT {
            let win = &data[i..i + W];
            let h: [u8; 32] = Sha256::digest(win).into();
            let slot = if h == hashes.psarc {
                Some(&mut found.psarc)
            } else if h == hashes.sng {
                Some(&mut found.sng)
            } else if h == hashes.sng_mac {
                Some(&mut found.sng_mac)
            } else {
                None
            };
            if let Some(s) = slot
                && s.is_none()
            {
                let mut k = [0u8; 32];
                k.copy_from_slice(win);
                *s = Some((k, from.to_path_buf()));
                if found.complete() {
                    return;
                }
            }
        }
        if i + W >= data.len() {
            return;
        }
        let (out, inn) = (data[i] as usize, data[i + W] as usize);
        counts[out] -= 1;
        if counts[out] == 0 {
            distinct -= 1;
        }
        if counts[inn] == 0 {
            distinct += 1;
        }
        counts[inn] += 1;
        i += 1;
    }
}

/// Look for the keys in one file (any file: a dll, an exe, a keys.json would not match). Files over `MAX_FILE`
/// are left alone.
pub fn scan_file(path: &Path, hashes: &KeyHashes, found: &mut Found) -> std::io::Result<()> {
    let len = std::fs::metadata(path)?.len();
    if len > MAX_FILE {
        return Err(std::io::Error::other(format!(
            "{} is over {} MB: not read",
            path.display(),
            MAX_FILE >> 20
        )));
    }
    let data = std::fs::read(path)?;
    scan_bytes(&data, hashes, path, found);
    Ok(())
}

/// Look in each of `files` in turn until all three keys are found (files that can't be read are passed over).
pub fn scan_files(files: &[PathBuf], hashes: &KeyHashes) -> Found {
    let mut found = Found::default();
    for f in files {
        if found.complete() {
            break;
        }
        let _ = scan_file(f, hashes, &mut found);
    }
    found
}

/// The folders a tool with the keys may be in, from the song folders (`dirs`: RS's dlc folder or folders near the
/// RS install) and Steam's RS folders: each folder and up to two above it.
fn rs_folders(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let steam = crate::config::steam_rs_dlc();
    for d in dirs.iter().chain(steam.iter()) {
        let mut cur = Some(d.as_path());
        for _ in 0..3 {
            let Some(c) = cur else { break };
            if !out.iter().any(|o| o == c) {
                out.push(c.to_path_buf());
            }
            cur = c.parent();
        }
    }
    out
}

/// The drives looked at for an RS folder: the computer's own disks (Windows only; P54.39d, D606: a network drive,
/// a card reader or a disc drive is passed over, as one that's asleep or gone can hold the search up for seconds).
#[cfg(windows)]
fn local_drives() -> Vec<PathBuf> {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::core::PCWSTR;
    const DRIVE_FIXED: u32 = 3;
    (b'C'..=b'Z')
        .map(|l| format!("{}:\\", l as char))
        .filter(|r| {
            let w: Vec<u16> = r.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: `w` is a NUL-terminated UTF-16 string that outlives the call.
            unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) == DRIVE_FIXED }
        })
        .map(PathBuf::from)
        .collect()
}

#[cfg(not(windows))]
fn local_drives() -> Vec<PathBuf> {
    Vec::new()
}

/// Folders named `Rocksmith*` at the top of each of the computer's own disks (an RS install outside Steam's
/// folders; Windows only).
fn drive_rs_folders() -> Vec<PathBuf> {
    local_drives()
        .iter()
        .flat_map(|r| subdirs(r))
        .filter(|d| {
            d.file_name()
                .is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("rocksmith"))
        })
        .collect()
}

/// Sub-folders of `dir` (none when it can't be read; at most 400, so a huge folder can't stall the search).
fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    rd.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .take(400)
        .collect()
}

/// `<dir>/<name>` for each file name that's there.
fn named_in(dir: &Path, out: &mut Vec<PathBuf>) {
    for n in FILE_NAMES {
        let f = dir.join(n);
        if f.is_file() && !out.contains(&f) {
            out.push(f);
        }
    }
}

/// The tools' files in each folder (and its `RSMods`).
fn in_rs_folders(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for d in folders {
        named_in(d, &mut out);
        named_in(&d.join("RSMods"), &mut out);
    }
    out
}

/// The tools' files in `base` and the folders in it (`deep` 2: and the folders in those); a Mac app's bundle too.
fn under(base: &Path, deep: u8) -> Vec<PathBuf> {
    let mut out = Vec::new();
    named_in(base, &mut out);
    for d in subdirs(base) {
        named_in(&d, &mut out);
        if d.extension().is_some_and(|e| e == "app") {
            // (a Mac app keeps its dlls inside the bundle)
            named_in(&d.join("Contents").join("MacOS"), &mut out);
        }
        if deep >= 2 {
            for dd in subdirs(&d) {
                named_in(&dd, &mut out);
            }
        }
    }
    out
}

/// RS's Steam app id: Proton keeps the game's Windows prefix in `steamapps/compatdata/<id>/pfx`.
pub const RS_STEAM_APP_ID: &str = "221680";

/// The Wine prefixes the Windows modding tools may be installed in (Linux; P54.43): `$WINEPREFIX`, `~/.wine`, and
/// RS's Proton prefix in each Steam library (the one beside each dlc folder found, and each Steam install's own).
pub fn wine_prefixes() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("WINEPREFIX") {
        out.push(PathBuf::from(p));
    }
    if let Some(h) = directories::BaseDirs::new() {
        out.push(h.home_dir().join(".wine"));
    }
    // <library>/steamapps/common/Rocksmith2014/dlc -> <library>/steamapps
    let libraries = crate::config::steam_rs_dlc()
        .into_iter()
        .filter_map(|d| d.ancestors().nth(3).map(Path::to_path_buf))
        .chain(
            crate::config::steam_roots()
                .into_iter()
                .map(|r| r.join("steamapps")),
        );
    for lib in libraries {
        let p = lib.join("compatdata").join(RS_STEAM_APP_ID).join("pfx");
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out.retain(|p| p.join("drive_c").is_dir());
    out
}

/// Where in a Wine prefix the tools are installed: `drive_c/Program Files`, `drive_c/Program Files (x86)`, and each
/// user's `AppData/Local` and `AppData/Roaming` (each then looked in one folder deep).
pub fn wine_tool_dirs(prefixes: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in prefixes {
        let c = p.join("drive_c");
        out.push(c.join("Program Files"));
        out.push(c.join("Program Files (x86)"));
        for u in subdirs(&c.join("users")) {
            out.push(u.join("AppData").join("Local"));
            out.push(u.join("AppData").join("Roaming"));
        }
    }
    out.retain(|d| d.is_dir());
    out
}

/// One stretch of the search: what it's called while it's looked in ("RS's folder", "Program Files") and how to
/// list the tools' files there (run only when the search gets that far).
pub struct Stretch {
    pub name: String,
    list: Box<dyn Fn() -> Vec<PathBuf> + Send>,
}

impl Stretch {
    fn new(name: impl Into<String>, list: impl Fn() -> Vec<PathBuf> + Send + 'static) -> Stretch {
        Stretch {
            name: name.into(),
            list: Box::new(list),
        }
    }

    /// The tools' files there.
    pub fn files(&self) -> Vec<PathBuf> {
        (self.list)()
    }
}

/// Where the search looks, in order, likeliest and cheapest first (P54.39d, D606): RS's own folders (the song
/// folders and Steam's RS, each with two folders above; RSMods installs into the RS folder), an `Rocksmith*` folder
/// at the top of a local disk, then where tools are installed (Program Files, AppData; on a Mac Applications), then
/// Downloads and Desktop (an unzipped Toolkit). Each stretch is only listed once the ones before it haven't found
/// all three keys.
pub fn stretches(dirs: &[PathBuf]) -> Vec<Stretch> {
    let dirs = dirs.to_vec();
    let mut out = vec![
        Stretch::new("RS's folder", move || in_rs_folders(&rs_folders(&dirs))),
        Stretch::new("your drives", || in_rs_folders(&drive_rs_folders())),
    ];
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    if cfg!(windows) {
        for (k, name) in [
            ("ProgramFiles", "Program Files"),
            ("ProgramFiles(x86)", "Program Files (x86)"),
            ("LOCALAPPDATA", "AppData"),
            ("APPDATA", "AppData"),
        ] {
            if let Some(b) = env(k) {
                out.push(Stretch::new(name, move || under(&b, 1)));
            }
        }
    } else if cfg!(target_os = "linux") {
        out.push(Stretch::new("Wine and Proton", || {
            wine_tool_dirs(&wine_prefixes())
                .iter()
                .flat_map(|d| under(d, 1))
                .collect()
        }));
    } else {
        out.push(Stretch::new("Applications", || {
            under(Path::new("/Applications"), 1)
        }));
        if let Some(h) = directories::BaseDirs::new() {
            let a = h.home_dir().join("Applications");
            out.push(Stretch::new("Applications", move || under(&a, 1)));
        }
    }
    if let Some(u) = directories::UserDirs::new() {
        for (d, name) in [(u.download_dir(), "Downloads"), (u.desktop_dir(), "Desktop")] {
            if let Some(d) = d.map(Path::to_path_buf) {
                out.push(Stretch::new(name, move || under(&d, 2)));
            }
        }
    }
    out
}

/// The tools' files that are there, in the order they're looked in (every stretch listed; `quickrs-cli keys`).
pub fn places(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for s in stretches(dirs) {
        for f in s.files() {
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out
}

/// Look in `stretches` in turn until all three keys are found. `seen(name, found)` is called as each stretch
/// begins (its name, the keys found so far), and once more at the end with "" (for "looking in Downloads…, 2 of 3
/// found"). Files over `MAX_FILE`, or that can't be read, are passed over.
pub fn find_in(stretches: &[Stretch], hashes: &KeyHashes, mut seen: impl FnMut(&str, &Found)) -> Found {
    let mut found = Found::default();
    let mut looked: Vec<PathBuf> = Vec::new();
    for s in stretches {
        if found.complete() {
            break;
        }
        seen(&s.name, &found);
        for f in s.files() {
            if found.complete() {
                break;
            }
            if looked.contains(&f) {
                continue;
            }
            let _ = scan_file(&f, hashes, &mut found);
            looked.push(f);
        }
    }
    seen("", &found);
    found
}

/// Look for the keys in the usual places (`stretches(dirs)`), saying where it is through `seen` (see `find_in`).
pub fn find_with(dirs: &[PathBuf], seen: impl FnMut(&str, &Found)) -> Found {
    find_in(&stretches(dirs), &RS_KEY_HASHES, seen)
}

/// Look for the keys in the usual places.
pub fn find(dirs: &[PathBuf]) -> Found {
    find_with(dirs, |_, _| {})
}

/// Save the keys found to `path` (keys.json, the same shape Settings saves), keeping any key already in the file
/// that wasn't found. Only when both keys psarc songs need are known after it.
pub fn save(path: &Path, found: &Found) -> std::io::Result<Keys> {
    let old = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| qrs_formats::keys_from_text(&t, "keys.json").ok())
        .unwrap_or_default();
    let new = found.keys();
    let k = Keys {
        psarc: new.psarc.or(old.psarc),
        sng: new.sng.or(old.sng),
        sng_mac: new.sng_mac.or(old.sng_mac),
        source: None,
    };
    if !k.can_read_psarc() {
        return Err(std::io::Error::other("both the psarc and the SNG key are needed"));
    }
    crate::paths::write_atomic(path, &qrs_formats::keys::keys_to_json(&k))?;
    Ok(k)
}

/// RS's `dlc` folder beside a file the keys came from (`<RS>/RSMods/x.dll`, `<RS>/x.dll`: the file's folder and two
/// above it), when it has songs: an RS install outside Steam's folders that the library doesn't read yet (P54.13).
pub fn rs_dlc_near(sources: &[PathBuf]) -> Option<PathBuf> {
    sources.iter().find_map(|f| {
        f.ancestors().skip(1).take(3).find_map(|d| {
            let dlc = d.join("dlc");
            let songs = std::fs::read_dir(&dlc).is_ok_and(|rd| {
                rd.flatten()
                    .any(|e| e.file_name().to_string_lossy().to_lowercase().ends_with(".psarc"))
            });
            songs.then_some(dlc)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dlc_folder_beside_the_tool_is_found() {
        let root = std::env::temp_dir().join(format!("qrs-keyfind-dlc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let rs = root.join("Rocksmith 2014");
        std::fs::create_dir_all(rs.join("RSMods")).unwrap();
        std::fs::create_dir_all(rs.join("dlc")).unwrap();
        let tool = rs.join("RSMods").join("RocksmithToolkitLib.dll");
        std::fs::write(&tool, b"x").unwrap();
        // no songs in it yet: not offered
        assert_eq!(rs_dlc_near(std::slice::from_ref(&tool)), None);
        std::fs::write(rs.join("dlc").join("song_p.psarc"), b"x").unwrap();
        assert_eq!(rs_dlc_near(&[tool]), Some(rs.join("dlc")));
        let _ = std::fs::remove_dir_all(&root);
    }

    fn sha(b: &[u8]) -> [u8; 32] {
        Sha256::digest(b).into()
    }

    /// Made-up keys (random-looking bytes from a little LCG; never real ones) and their hashes.
    fn fake() -> ([Key; 3], KeyHashes) {
        let mut s = 0x1234_5678u32;
        let mut k = [[0u8; 32]; 3];
        for key in &mut k {
            for b in key.iter_mut() {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *b = (s >> 24) as u8;
            }
        }
        let h = KeyHashes {
            psarc: sha(&k[0]),
            sng: sha(&k[1]),
            sng_mac: sha(&k[2]),
        };
        (k, h)
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("qrs-keyfind-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn embedded_hashes_are_three_different_digests() {
        let h = RS_KEY_HASHES;
        assert_ne!(h.psarc, h.sng);
        assert_ne!(h.sng, h.sng_mac);
        assert_eq!(hex32(&"ab".repeat(32)), [0xab; 32]);
    }

    #[test]
    fn finds_keys_anywhere_in_the_bytes() {
        let (k, h) = fake();
        // keys at odd offsets, among zeros, text and UTF-16
        let mut data = vec![0u8; 1001];
        data.extend_from_slice(&k[1]);
        data.extend("RocksmithToolkitLib".encode_utf16().flat_map(|c| c.to_le_bytes()));
        data.extend_from_slice(&k[0]);
        data.extend_from_slice(b"some text in between");
        data.extend_from_slice(&k[2]);
        let mut f = Found::default();
        scan_bytes(&data, &h, Path::new("x.dll"), &mut f);
        assert_eq!(f.count(), 3);
        assert_eq!(f.psarc.as_ref().unwrap().0, k[0]);
        assert_eq!(f.sng.as_ref().unwrap().0, k[1]);
        assert_eq!(f.sng_mac.as_ref().unwrap().0, k[2]);
        assert_eq!(f.summary(), "found 3 of 3 in x.dll");
        // the key at the very end and the very start
        let mut f = Found::default();
        let mut data = k[0].to_vec();
        data.extend_from_slice(&k[1]);
        scan_bytes(&data, &h, Path::new("y"), &mut f);
        assert!(f.can_read_psarc() && f.sng_mac.is_none());
        assert_eq!(f.count(), 2);
    }

    #[test]
    fn nothing_found_in_other_bytes() {
        let (k, h) = fake();
        let mut f = Found::default();
        let mut data = k[0].to_vec();
        data[31] ^= 1; // one bit off
        scan_bytes(&data, &h, Path::new("x"), &mut f);
        scan_bytes(&k[1][..31], &h, Path::new("x"), &mut f); // too short
        scan_bytes(&[], &h, Path::new("x"), &mut f);
        assert_eq!(f.count(), 0);
        assert_eq!(f.summary(), "found none of RS's keys");
        // the real hashes don't match made-up keys
        let mut f = Found::default();
        scan_bytes(&k.concat(), &RS_KEY_HASHES, Path::new("x"), &mut f);
        assert_eq!(f.count(), 0);
    }

    #[test]
    fn files_scanned_in_turn_and_saved_as_keys_json() {
        let d = scratch("files");
        let (k, h) = fake();
        let a = d.join("RocksmithToolkitLib.dll");
        let b = d.join("Rocksmith2014.SNG.dll");
        std::fs::write(&a, [vec![7u8; 100], k[0].to_vec()].concat()).unwrap();
        std::fs::write(&b, [k[1].to_vec(), k[2].to_vec()].concat()).unwrap();
        let found = scan_files(&[d.join("missing.dll"), a.clone(), b.clone()], &h);
        assert!(found.complete());
        assert_eq!(found.sources(), vec![a.clone(), b.clone()]);
        // saved in the keys.json shape, readable as keys
        let kj = d.join("keys.json");
        let saved = save(&kj, &found).unwrap();
        let back = qrs_formats::keys_from_text(&std::fs::read_to_string(&kj).unwrap(), "k").unwrap();
        assert!(back.same_keys(&saved));
        assert_eq!(back.psarc, Some(k[0]));
        assert_eq!(back.sng_mac, Some(k[2]));
        // only the Mac key found: the two already there kept
        let mac_only = Found {
            sng_mac: Some(([9u8; 32], b.clone())),
            ..Default::default()
        };
        let saved = save(&kj, &mac_only).unwrap();
        assert_eq!((saved.psarc, saved.sng_mac), (Some(k[0]), Some([9u8; 32])));
        // nothing to save without both keys
        assert!(save(&d.join("other.json"), &mac_only).is_err());
        assert!(!d.join("other.json").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_search_goes_stretch_by_stretch_says_where_and_stops_once_all_are_found() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let (k, h) = fake();
        let d = scratch("stretches");
        let (a, b) = (d.join("a.dll"), d.join("b.dll"));
        std::fs::write(&a, [k[0].to_vec(), vec![0u8; 100], k[1].to_vec()].concat()).unwrap();
        std::fs::write(&b, k[2]).unwrap();
        let listed_last = Arc::new(AtomicBool::new(false));
        let flag = listed_last.clone();
        let (fa, fb) = (a.clone(), b.clone());
        let stretches = vec![
            Stretch::new("RS's folder", move || vec![fa.clone()]),
            Stretch::new("Program Files", move || vec![fb.clone()]),
            Stretch::new("Downloads", move || {
                flag.store(true, Ordering::Relaxed);
                Vec::new()
            }),
        ];
        let mut seen: Vec<(String, usize)> = Vec::new();
        let f = find_in(&stretches, &h, |name, f| seen.push((name.to_string(), f.count())));
        assert!(f.complete());
        assert_eq!(f.psarc.as_ref().unwrap().1, a);
        assert_eq!(f.sng_mac.as_ref().unwrap().1, b);
        // where it looked, with what it had found by then; Downloads never listed (all three found before it)
        assert_eq!(
            seen,
            vec![
                ("RS's folder".into(), 0),
                ("Program Files".into(), 2),
                (String::new(), 3)
            ]
        );
        assert!(!listed_last.load(Ordering::Relaxed));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The usual places start with RS's own folders (the cheap and likely ones), and Downloads comes last-ish.
    #[test]
    fn rs_folders_are_looked_in_first() {
        let names: Vec<String> = stretches(&[]).into_iter().map(|s| s.name).collect();
        assert_eq!(names[0], "RS's folder");
        assert_eq!(names[1], "your drives");
        if let (Some(r), Some(dl)) = (
            names.iter().position(|n| n == "RS's folder"),
            names.iter().position(|n| n == "Downloads"),
        ) {
            assert!(r < dl);
        }
    }

    #[test]
    fn places_finds_rsmods_beside_a_dlc_folder() {
        let d = scratch("places");
        let dlc = d.join("RS").join("dlc");
        std::fs::create_dir_all(&dlc).unwrap();
        std::fs::create_dir_all(d.join("RS").join("RSMods")).unwrap();
        let dll = d.join("RS").join("RSMods").join("RocksmithToolkitLib.dll");
        std::fs::write(&dll, b"x").unwrap();
        assert!(places(std::slice::from_ref(&dlc)).contains(&dll));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_tool_in_a_wine_prefix_is_found() {
        let d = scratch("wine");
        let pf = d.join("drive_c").join("Program Files (x86)").join("CFSM");
        let roaming = d
            .join("drive_c")
            .join("users")
            .join("me")
            .join("AppData")
            .join("Roaming")
            .join("DLCBuilder");
        std::fs::create_dir_all(&pf).unwrap();
        std::fs::create_dir_all(&roaming).unwrap();
        std::fs::write(pf.join("RocksmithToolkitLib.dll"), b"x").unwrap();
        std::fs::write(roaming.join(FILE_NAMES[1]), b"x").unwrap();
        let found: Vec<PathBuf> = wine_tool_dirs(std::slice::from_ref(&d))
            .iter()
            .flat_map(|t| under(t, 1))
            .collect();
        assert!(found.contains(&pf.join("RocksmithToolkitLib.dll")));
        assert!(found.contains(&roaming.join(FILE_NAMES[1])));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn big_files_left_alone() {
        let d = scratch("big");
        let f = d.join("big.dll");
        let file = std::fs::File::create(&f).unwrap();
        file.set_len(MAX_FILE + 1).unwrap();
        let mut found = Found::default();
        assert!(scan_file(&f, &fake().1, &mut found).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
