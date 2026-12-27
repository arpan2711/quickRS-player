//! The updater (P20.1, D36): new in quickRS (the Python app had none).
//!
//! On start (at most once a day, `update_check` in config.json turns it off) and from Settings > Updates, a
//! background thread asks GitHub for the public repo's latest release and compares its version with this one.
//! A newer one shows a small notice (Update now / Later / Skip this version). Update now downloads this OS's zip and
//! `SHA256SUMS.txt` from the release, refuses the zip unless its SHA-256 is the one listed, unpacks it into
//! `<install>/.update/<version>/` and swaps it in: each file in place is renamed to `<name>.old` (Windows allows
//! renaming a running exe, not overwriting it), the new one moved in, the app started again and closed; the next
//! start deletes the `.old` files and the staging folder. Files that aren't in the zip are never touched, and the
//! user's own (keys, config.json, userdata.json, dot folders) are skipped even if a zip had them. On macOS the whole
//! `quickRS.app` is swapped the same way (as one entry, so the bundle stays as it was signed). An install folder
//! that can't be written to opens the release page in the browser instead.
//!
//! Release assets (the kit, `../quickRS-public`, makes them; `quickrs-cli sums` writes the checksums):
//!     quickRS-<ver>-windows-x64.zip      one folder `quickRS-<ver>/` with the programs (or the files at the root)
//!     quickRS-<ver>-macos-universal.zip  `quickRS.app` (at the root or in one folder)
//!     SHA256SUMS.txt                     `<sha256 hex>  <file name>` per line (sha256sum's format)
//!
//! `QUICKRS_UPDATE_URL` points the check at another release JSON (another repo's API URL, or a local file: tests);
//! `QUICKRS_UPDATE_AS` pretends this is another version.
//!
//! Trust (P54.13, D411): everything comes over https, and from GitHub's own hosts unless `QUICKRS_UPDATE_URL` says
//! otherwise; the release page opened is GitHub's. A build made with `QUICKRS_UPDATE_PUBKEY` (an Ed25519 public key,
//! hex) also needs `SHA256SUMS.txt.sig`, that file's signature by the owner's key (`quickrs-cli sums --sign`), so a
//! release someone else put up can't pass. Only the shared builds (`--profile dist`) check by themselves: a build
//! from source never offers to replace itself with the release zip.
//!
//! P54.45 (before 0.6.0): the data backup (D594) is made only once the download has passed its checksum and been
//! unpacked, right before the swap, and kept only if the swap went through (D686); a failure shows plain words, the
//! technical detail goes to quickrs.log (`Failure`, D687); Linux (the AppImage / tar.gz) opens the release page (D689).

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use qrs_library::Config;

/// The public repo's latest release (GitHub's API).
pub const LATEST_API: &str = "https://api.github.com/repos/arpan2711/quickRS-player/releases/latest";
/// Its page, for when the app can't update itself.
pub const RELEASES_PAGE: &str = "https://github.com/arpan2711/quickRS-player/releases/latest";
pub const SUMS_NAME: &str = "SHA256SUMS.txt";
/// The signature of `SHA256SUMS.txt` (hex Ed25519), beside it in the release.
pub const SIG_NAME: &str = "SHA256SUMS.txt.sig";
/// The owner's release-signing public key (hex), when the build was given one: then a release must be signed.
pub const PUBKEY: Option<&str> = option_env!("QUICKRS_UPDATE_PUBKEY");
/// A shared build (`--profile dist`: the release zips), which checks for updates by itself (build.rs says).
pub const SHARED: bool = matches!(env!("QUICKRS_PROFILE").as_bytes(), b"dist");
/// Automatic checks at most this often.
const CHECK_EVERY_S: u64 = 24 * 3600;
/// No asset is bigger than this (a guard against a runaway download).
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;
/// No release unpacks to more than this, or holds more files (0.6.1: about 100 MB, a few hundred files): a zip that
/// does is refused before it fills the disk (R3 L8).
const MAX_UNPACKED: u64 = 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 10_000;
/// The staging folder in the install folder.
const STAGING: &str = ".update";
/// Lists the `.old` files a swap left behind (deleted on the next start).
const LEFTOVERS: &str = "leftovers.txt";

// -- failures ---------------------------------------------------------------------------------------------------------

/// Why a check or an update didn't work: plain words for the user (Settings, the notice) and the technical detail for
/// quickrs.log (P54.45, D687).
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub words: String,
    pub detail: String,
}

impl Failure {
    pub fn new(words: impl Into<String>, detail: impl Into<String>) -> Failure {
        Failure {
            words: words.into(),
            detail: detail.into(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} [{}]", self.words, self.detail)
    }
}

/// The words (each a whole sentence or two; "the website" is the release page, the Release page key beside them).
pub mod words {
    pub const NETWORK: &str = "Couldn't reach GitHub. Check your internet connection and try again.";
    pub const BUSY: &str = "GitHub is busy (too many checks from this network). Try again in an hour.";
    pub const NO_RELEASE: &str = "No release was found on GitHub. Try again later.";
    pub const NOT_RELEASE: &str = "GitHub's answer wasn't a release quickRS can read. Try again later.";
    pub const UNFINISHED: &str = "The latest release isn't finished yet. Try again later.";
    pub const INCOMPLETE: &str = "The download was incomplete. Try again, or download it from the website.";
    pub const DAMAGED: &str = "The update's zip isn't one quickRS can install, so nothing was changed. Download it from the website.";
    pub const CHECKSUM: &str = "The update didn't match its checksum, so it wasn't installed. Nothing was changed: try \
        again, or download it from the website.";
    pub const UNCHECKED: &str = "The release has no checksum for this download, so it wasn't installed. Download it \
        from the website.";
    pub const UNSIGNED: &str =
        "The release isn't signed by quickRS, so it wasn't installed. Download it from the website.";
    pub const NOT_GITHUB: &str = "The update's files aren't on GitHub, so it wasn't installed.";
    pub const NO_SPACE: &str =
        "Couldn't unpack the update in quickRS's folder (is the disk full?). Nothing was changed.";
    pub const BACKUP: &str = "Couldn't back up your settings and scores first, so the update wasn't installed. \
        Nothing was changed.";
    pub const SWAP: &str = "Couldn't put the new version in place (a file may be open in another program), so \
        nothing was changed. Try again, or download it from the website.";
    pub const SOURCE: &str = "This is a build from source: git pull and a rebuild update it.";
    pub const READ: &str = "Couldn't read the update's file.";

    /// No download for this system in the release (yet: the Mac build is attached after the Windows one).
    pub fn no_build(os: super::Os) -> String {
        let name = match os {
            super::Os::Windows => "Windows",
            super::Os::Mac => "Mac",
            super::Os::Other => "this system",
        };
        format!(
            "This release has no download for {name} yet. Try again later, or download it from the website."
        )
    }
}

// -- config.json keys (new keys; the Python app ignores them) --------------------------------------------------------
/// Check on start (bool, default true).
pub const KEY_CHECK: &str = "update_check";
/// When the last automatic check ran (epoch seconds).
pub const KEY_LAST: &str = "update_last_check";
/// A version the user said to skip ("0.3.0").
pub const KEY_SKIP: &str = "update_skip";

// -- versions ---------------------------------------------------------------------------------------------------------

/// A semantic version: `1.2.3`, `v1.2.3`, `1.2` (patch 0), `1.2.3-beta.1` (a pre-release, older than `1.2.3`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<String>,
}

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let s = s.split('+').next().unwrap_or(s); // (build metadata doesn't count)
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, p.split('.').map(str::to_string).collect()),
            None => (s, Vec::new()),
        };
        let mut nums = core.split('.').map(|n| n.parse::<u64>());
        let major = nums.next()?.ok()?;
        let minor = nums.next().unwrap_or(Ok(0)).ok()?;
        let patch = nums.next().unwrap_or(Ok(0)).ok()?;
        if nums.next().is_some() {
            return None;
        }
        Some(Version {
            major,
            minor,
            patch,
            pre,
        })
    }

    /// The running program's version.
    pub fn current() -> Version {
        std::env::var("QUICKRS_UPDATE_AS")
            .ok()
            .and_then(|v| Version::parse(&v))
            .unwrap_or_else(|| Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate's version"))
    }
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        (self.major, self.minor, self.patch)
            .cmp(&(o.major, o.minor, o.patch))
            .then_with(|| match (self.pre.is_empty(), o.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    // semver: identifiers left to right, numbers below words, numbers by value
                    for (a, b) in self.pre.iter().zip(&o.pre) {
                        let c = match (a.parse::<u64>(), b.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x.cmp(&y),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => a.cmp(b),
                        };
                        if c != Ordering::Equal {
                            return c;
                        }
                    }
                    self.pre.len().cmp(&o.pre.len())
                }
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

// -- releases ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    /// The release's page (its notes).
    pub page: String,
    pub assets: Vec<Asset>,
}

/// GitHub's release JSON (`tag_name`, `html_url`, `assets[].name`, `assets[].browser_download_url`). Drafts and
/// pre-releases are not offered.
pub fn parse_release(json: &str) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("not a release: {e}"))?;
    if v.get("draft").and_then(|d| d.as_bool()) == Some(true)
        || v.get("prerelease").and_then(|d| d.as_bool()) == Some(true)
    {
        return Err("the latest release is a draft or pre-release".into());
    }
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or("the release has no tag")?;
    let version = Version::parse(tag).ok_or_else(|| format!("the release's tag {tag:?} isn't a version"))?;
    // (only GitHub's page is ever opened from the answer)
    let page = v
        .get("html_url")
        .and_then(|t| t.as_str())
        .filter(|p| p.starts_with("https://github.com/"))
        .unwrap_or(RELEASES_PAGE)
        .to_string();
    let assets = v
        .get("assets")
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    Some(Asset {
                        name: x.get("name")?.as_str()?.to_string(),
                        url: x.get("browser_download_url")?.as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Release {
        version,
        page,
        assets,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
    Other,
}

impl Os {
    pub fn this() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Other
        }
    }
}

/// What follows the version in this OS's zip: Windows `-windows-x64.zip` (tools/package.ps1), Mac
/// `-macos-universal.zip` (tools/mac/bundle.sh; the `.dmg` beside it is for people, the updater takes the zip). Linux
/// (`-linux-x86_64.AppImage` / `.tar.gz`, tools/linux/bundle.sh) has none: Update now opens the release page (D689).
fn asset_suffix(os: Os) -> Option<&'static str> {
    match os {
        Os::Windows => Some("-windows-x64.zip"),
        Os::Mac => Some("-macos-universal.zip"),
        Os::Other => None,
    }
}

/// The zip a release has for this OS: `quickRS-<ver>-windows-x64.zip`, `quickRS-<ver>-macos-universal.zip`.
pub fn asset_name(version: &Version, os: Os) -> Option<String> {
    Some(format!("quickRS-{version}{}", asset_suffix(os)?))
}

/// This OS's zip in the release, named for its version (`0.6.0`, or `0.6` for a `v0.6` tag); never another
/// version's (D689).
pub fn pick_asset(rel: &Release, os: Os) -> Option<&Asset> {
    let suffix = asset_suffix(os)?;
    let v = &rel.version;
    let mut names = vec![format!("quickRS-{v}{suffix}")];
    if v.patch == 0 && v.pre.is_empty() {
        names.push(format!("quickRS-{}.{}{suffix}", v.major, v.minor));
    }
    names
        .iter()
        .find_map(|want| rel.assets.iter().find(|a| a.name.eq_ignore_ascii_case(want)))
}

/// `SHA256SUMS.txt` (sha256sum's output: `<64 hex>  <name>`, `*<name>` in binary mode; `#` comments and blank lines
/// skipped): file name to lower-case hex.
pub fn parse_sums(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((hash, name)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let name = name.trim_start();
        let name = name.strip_prefix('*').unwrap_or(name).trim();
        if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && !name.is_empty() {
            out.insert(name.to_string(), hash.to_ascii_lowercase());
        }
    }
    out
}

/// The `SHA256SUMS.txt` line for a file (what `quickrs-cli sums` writes).
#[cfg(test)]
pub fn sums_line(name: &str, bytes: &[u8]) -> String {
    format!("{}  {name}", sha256_hex(bytes))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The download is the file the release lists, or it's refused.
pub fn verify(name: &str, bytes: &[u8], sums: &HashMap<String, String>) -> Result<(), String> {
    let want = sums
        .get(name)
        .ok_or_else(|| format!("{SUMS_NAME} doesn't list {name}"))?;
    let got = sha256_hex(bytes);
    if &got != want {
        return Err(format!(
            "{name} isn't the file the release lists (its checksum doesn't match); nothing was changed"
        ));
    }
    Ok(())
}

// -- unpacking and swapping -----------------------------------------------------------------------------------------

/// A zip entry that is only macOS's metadata (`ditto -k --sequesterRsrc` keeps extended attributes as AppleDouble
/// files under `__MACOSX/`, and some zips carry `._name` files): never unpacked, or the swap would leave a
/// `__MACOSX` folder beside quickRS.app (the 0.6.0 Mac zip had one: D694).
fn mac_metadata(rel: &Path) -> bool {
    rel.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        s == "__MACOSX" || s.starts_with("._")
    })
}

/// Unpack a zip into `dir` (emptied first). Entries that would land outside it are refused; macOS's metadata
/// entries are left out (`mac_metadata`).
pub fn extract_zip(bytes: &[u8], dir: &Path) -> Result<(), Failure> {
    let done = extract_within(bytes, dir, MAX_UNPACKED, MAX_ENTRIES);
    if done.is_err() {
        let _ = std::fs::remove_dir_all(dir); // (nothing half unpacked left behind)
    }
    done
}

/// At most `room` bytes and `entries` entries, counted as they are unpacked: what the zip says of itself is not
/// believed.
fn extract_within(bytes: &[u8], dir: &Path, mut room: u64, entries: usize) -> Result<(), Failure> {
    let too_big = || Failure::new(words::DAMAGED, "the zip unpacks to far more than a release holds");
    let disk =
        |e: std::io::Error, what: &Path| Failure::new(words::NO_SPACE, format!("{}: {e}", what.display()));
    let cut = |e: String| Failure::new(words::INCOMPLETE, format!("not a whole zip: {e}"));
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(|e| disk(e, dir))?;
    }
    std::fs::create_dir_all(dir).map_err(|e| disk(e, dir))?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| cut(e.to_string()))?;
    if zip.len() > entries {
        return Err(too_big());
    }
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| cut(e.to_string()))?;
        let rel = f.enclosed_name().ok_or_else(|| {
            Failure::new(
                words::DAMAGED,
                format!("the zip has an unsafe path: {}", f.name_raw().escape_ascii()),
            )
        })?;
        if mac_metadata(&rel) {
            continue;
        }
        let out = dir.join(rel);
        if f.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| disk(e, &out))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| disk(e, parent))?;
        }
        let mut buf = Vec::with_capacity(f.size().min(room).min(64 << 20) as usize);
        (&mut f)
            .take(room + 1)
            .read_to_end(&mut buf)
            .map_err(|e| cut(e.to_string()))?;
        room = room.checked_sub(buf.len() as u64).ok_or_else(too_big)?;
        std::fs::write(&out, &buf).map_err(|e| disk(e, &out))?;
        #[cfg(unix)]
        if let Some(mode) = f.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode & 0o777));
        }
    }
    Ok(())
}

/// What in an unpacked zip goes into the install folder: Windows, the one folder the zip holds (or its root);
/// macOS, the folder holding `quickRS.app` (the root, or one folder down).
pub fn staged_root(dir: &Path, os: Os) -> Option<PathBuf> {
    let entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    match os {
        Os::Mac => {
            let has_app = |d: &Path| {
                std::fs::read_dir(d).ok().is_some_and(|rd| {
                    rd.filter_map(|e| e.ok())
                        .any(|e| e.path().is_dir() && is_app(&e.path()))
                })
            };
            if has_app(dir) {
                return Some(dir.to_path_buf());
            }
            entries.into_iter().find(|e| e.is_dir() && has_app(e))
        }
        _ => {
            if entries.len() == 1 && entries[0].is_dir() {
                Some(entries[0].clone())
            } else if entries.is_empty() {
                None
            } else {
                Some(dir.to_path_buf())
            }
        }
    }
}

fn is_app(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app"))
}

/// The user's own files and folders: never replaced, whatever a zip holds (keys, settings, scores, licks, bests,
/// reviews, the practice log, captures, recordings, backups, a portable install's `quickRS Data` folder (P54.39c,
/// D603); the data folders, which all start with a dot: `.quickrs-cache`, `.update`).
pub fn protected(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with('.')
        || matches!(
            n.as_str(),
            "keys.json"
                | "keys.json.txt"
                | "config.json"
                | "userdata.json"
                | "progress.json"
                | "reviews.json"
                | "practice.jsonl"
                | "lessons"
                | "takes"
                | "captures"
                | "recordings"
                | "backups"
                | "quickrs data"
        )
        || (n.starts_with("practice.") && n.ends_with(".jsonl"))
        || n.contains(".json.bad")
        || n.ends_with(".old")
}

/// Swap what's in `staged` into `target`: each file there renamed to `<name>.old`, the new one moved in. With
/// `whole_dirs` a folder at the top (macOS's `quickRS.app`) is swapped as one entry; otherwise folders are merged
/// file by file. On a failure everything done is put back. Returns the `.old` files left (still in use; deleted by
/// `cleanup` on the next start).
pub fn swap_in(staged: &Path, target: &Path, whole_dirs: bool) -> Result<Vec<PathBuf>, String> {
    let mut done: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let res = swap_dir(staged, target, whole_dirs, &mut done);
    if let Err(e) = res {
        for (new, old) in done.into_iter().rev() {
            let _ = remove_any(&new);
            if let Some(old) = old {
                let _ = std::fs::rename(&old, &new);
            }
        }
        return Err(e);
    }
    let mut left = Vec::new();
    for (_, old) in done {
        if let Some(old) = old
            && remove_any(&old).is_err()
        {
            left.push(old);
        }
    }
    Ok(left)
}

fn swap_dir(
    from: &Path,
    to: &Path,
    whole_dirs: bool,
    done: &mut Vec<(PathBuf, Option<PathBuf>)>,
) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("couldn't make {}: {e}", to.display()))?;
    let rd = std::fs::read_dir(from).map_err(|e| e.to_string())?;
    let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name();
        if protected(&name.to_string_lossy()) {
            continue;
        }
        let src = e.path();
        let dst = to.join(&name);
        if src.is_dir() && !whole_dirs {
            if dst.is_file() {
                return Err(format!(
                    "{} is a file, the update has a folder there",
                    dst.display()
                ));
            }
            swap_dir(&src, &dst, false, done)?;
            continue;
        }
        let old = if dst.exists() {
            let old = old_name(&dst);
            let _ = remove_any(&old); // (an earlier update's, if it's no longer in use)
            let old = if old.exists() { unique_old(&dst) } else { old };
            std::fs::rename(&dst, &old).map_err(|e| format!("couldn't move {} aside: {e}", dst.display()))?;
            Some(old)
        } else {
            None
        };
        match std::fs::rename(&src, &dst) {
            Ok(()) => done.push((dst, old)),
            Err(e) => {
                if let Some(old) = old {
                    let _ = std::fs::rename(&old, &dst);
                }
                return Err(format!("couldn't put {} in place: {e}", dst.display()));
            }
        }
    }
    Ok(())
}

fn old_name(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(".old");
    PathBuf::from(s)
}

fn unique_old(p: &Path) -> PathBuf {
    (1..)
        .map(|i| {
            let mut s = p.as_os_str().to_os_string();
            s.push(format!(".{i}.old"));
            PathBuf::from(s)
        })
        .find(|c| !c.exists())
        .expect("a free name")
}

fn remove_any(p: &Path) -> std::io::Result<()> {
    if p.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

/// After an update (the next start): delete the `.old` files it left and the staging folder. Ones still in use
/// stay listed for the start after.
pub fn cleanup(install: &Path) {
    let staging = install.join(STAGING);
    if !staging.is_dir() {
        return;
    }
    let list = staging.join(LEFTOVERS);
    let still: Vec<String> = std::fs::read_to_string(&list)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter(|l| {
            let p = Path::new(l.trim());
            // (only `.old` files in the install folder, whatever the list says)
            let ours = p.starts_with(install) && p.to_string_lossy().ends_with(".old");
            ours && p.exists() && remove_any(p).is_err()
        })
        .map(str::to_string)
        .collect();
    if still.is_empty() {
        let _ = std::fs::remove_dir_all(&staging);
    } else {
        let _ = std::fs::write(&list, still.join("\n"));
    }
}

// -- where the app is installed -------------------------------------------------------------------------------------

/// Where an update goes: the folder to swap into, and whether folders are swapped whole.
#[derive(Clone, Debug, PartialEq)]
pub struct Install {
    /// Windows: the exe's folder. macOS: the folder holding `quickRS.app`.
    pub dir: PathBuf,
    pub whole_dirs: bool,
    /// macOS: the bundle (relaunched with `open`).
    pub bundle: Option<PathBuf>,
}

impl Install {
    /// From the running exe's path; None where updating isn't supported (a bare binary on macOS, other OSes).
    pub fn of_exe(exe: &Path, os: Os) -> Option<Install> {
        match os {
            Os::Windows => Some(Install {
                dir: exe.parent()?.to_path_buf(),
                whole_dirs: false,
                bundle: None,
            }),
            Os::Mac => {
                // quickRS.app/Contents/MacOS/quickrs
                let bundle = exe.ancestors().find(|a| is_app(a))?.to_path_buf();
                Some(Install {
                    dir: bundle.parent()?.to_path_buf(),
                    whole_dirs: true,
                    bundle: Some(bundle),
                })
            }
            Os::Other => None,
        }
    }

    pub fn this() -> Option<Install> {
        Install::of_exe(&std::env::current_exe().ok()?, Os::this())
    }

    pub fn staging(&self) -> PathBuf {
        self.dir.join(STAGING)
    }

    /// Whether files can be written here (a test file in the staging folder).
    pub fn writable(&self) -> bool {
        let probe = self.staging().join("probe.tmp");
        let ok = std::fs::create_dir_all(self.staging()).is_ok() && std::fs::write(&probe, b"ok").is_ok();
        let _ = std::fs::remove_file(&probe);
        ok
    }
}

/// The start after an update: tidy up.
pub fn cleanup_this() {
    if let Some(i) = Install::this() {
        cleanup(&i.dir);
    }
}

// -- fetching -------------------------------------------------------------------------------------------------------

/// Where the check asks (QUICKRS_UPDATE_URL, else the public repo).
pub fn source_url() -> String {
    std::env::var("QUICKRS_UPDATE_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| LATEST_API.to_string())
}

/// Whether a download address is GitHub's (the release's assets and its JSON): https, on github.com, its API or its
/// download hosts.
pub fn github_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    !host.contains('@')
        && (host == "github.com" || host == "api.github.com" || host.ends_with(".githubusercontent.com"))
}

/// An https URL, or a local file (a `file://` URL or a path: tests). Plain http is refused (P54.13).
fn fetch(url: &str, progress: &dyn Fn(u64, Option<u64>)) -> Result<Vec<u8>, Failure> {
    if url.starts_with("http://") {
        return Err(Failure::new(
            words::NOT_GITHUB,
            format!("refused plain http: {url}"),
        ));
    }
    if !url.starts_with("https://") {
        let path = url.strip_prefix("file://").unwrap_or(url);
        let path = path
            .strip_prefix('/')
            .filter(|p| p.get(1..2) == Some(":"))
            .unwrap_or(path);
        return std::fs::read(path)
            .map_err(|e| Failure::new(words::READ, format!("couldn't read {path}: {e}")));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(15 * 60)))
        .user_agent(format!("quickRS/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let resp = agent
        .get(url)
        .header(
            "Accept",
            "application/vnd.github+json, application/octet-stream;q=0.9, */*;q=0.8",
        )
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(404) => Failure::new(words::NO_RELEASE, format!("404 for {url}")),
            ureq::Error::StatusCode(403 | 429) => Failure::new(words::BUSY, format!("{e} for {url}")),
            e => Failure::new(words::NETWORK, format!("{e} ({url})")),
        })?;
    let total = resp.body().content_length();
    let mut reader = resp.into_body().into_with_config().limit(MAX_DOWNLOAD).reader();
    let mut out = Vec::with_capacity(total.unwrap_or(0).min(MAX_DOWNLOAD) as usize);
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| Failure::new(words::INCOMPLETE, format!("the download broke off: {e}")))?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        progress(out.len() as u64, total);
    }
    Ok(out)
}

/// Ask for the latest release.
pub fn check_now(url: &str) -> Result<Release, Failure> {
    let bytes = fetch(url, &|_, _| {})?;
    parse_release(&String::from_utf8_lossy(&bytes)).map_err(|e| {
        let w = if e.contains("draft") {
            words::UNFINISHED
        } else {
            words::NOT_RELEASE
        };
        Failure::new(w, e)
    })
}

/// Download, verify, unpack and swap in `rel` for this OS. Ok(Installed) means it's in place and the app should
/// start again; Ok(Browser) that this install can't update itself and the release page was opened instead.
pub fn install(rel: &Release, progress: &dyn Fn(u64, Option<u64>)) -> Result<Installed, Failure> {
    let os = Os::this();
    // (the release's files only from GitHub, unless QUICKRS_UPDATE_URL points elsewhere on purpose)
    if std::env::var_os("QUICKRS_UPDATE_URL").is_none()
        && let Some(a) = rel.assets.iter().find(|a| !github_url(&a.url))
    {
        return Err(Failure::new(
            words::NOT_GITHUB,
            format!("the release's file {} is at {}", a.name, a.url),
        ));
    }
    let Some(inst) = Install::this().filter(|i| i.writable()) else {
        open_url(&rel.page);
        return Ok(Installed::Browser);
    };
    let data = qrs_library::DataDir::locate();
    install_into_with(
        rel,
        os,
        &inst,
        progress,
        PUBKEY,
        Some((&data.backups(), &data.root)),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Installed {
    Done,
    Browser,
}

/// `install`'s work, on a given install folder (tests run it on a temporary one).
#[cfg(test)]
pub fn install_into(
    rel: &Release,
    os: Os,
    inst: &Install,
    progress: &dyn Fn(u64, Option<u64>),
) -> Result<Installed, Failure> {
    install_into_with(rel, os, inst, progress, PUBKEY, None)
}

/// Check `SHA256SUMS.txt`'s signature (hex Ed25519 in `sig`) by the key `pubkey` (hex).
pub fn verify_sig(sums: &[u8], sig: &str, pubkey: &str) -> Result<(), String> {
    let key = hex_bytes(pubkey).ok_or("the build's release key isn't hex")?;
    let sig = hex_bytes(sig.trim()).ok_or("the release's signature isn't hex")?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(sums, &sig)
        .map_err(|_| "the release isn't signed by quickRS's key, so it wasn't installed".to_string())
}

fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// `install_into` with the release key to require (None: the sums are checked, no signature) and the data to back
/// up (`(backups folder, data folder)`; None: no backup, tests). The backup is made only once the download has passed
/// its checksum and been unpacked, right before the swap, and it's kept only if the swap went through: a failed try
/// never pushes out the backup made before the last update that worked (P54.45, D686).
pub fn install_into_with(
    rel: &Release,
    os: Os,
    inst: &Install,
    progress: &dyn Fn(u64, Option<u64>),
    pubkey: Option<&str>,
    data: Option<(&Path, &Path)>,
) -> Result<Installed, Failure> {
    let asset = pick_asset(rel, os).ok_or_else(|| {
        let names: Vec<&str> = rel.assets.iter().map(|a| a.name.as_str()).collect();
        Failure::new(
            words::no_build(os),
            format!(
                "the release has no {} (it has: {})",
                asset_name(&rel.version, os).unwrap_or_else(|| "build for this system".into()),
                names.join(", ")
            ),
        )
    })?;
    let sums_asset = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(SUMS_NAME))
        .ok_or_else(|| Failure::new(words::UNCHECKED, format!("the release has no {SUMS_NAME}")))?;
    let sums_bytes = fetch(&sums_asset.url, &|_, _| {})?;
    if let Some(key) = pubkey.filter(|k| !k.trim().is_empty()) {
        let sig = rel
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(SIG_NAME))
            .ok_or_else(|| Failure::new(words::UNSIGNED, format!("the release has no {SIG_NAME}")))?;
        let sig = fetch(&sig.url, &|_, _| {})?;
        verify_sig(&sums_bytes, &String::from_utf8_lossy(&sig), key)
            .map_err(|e| Failure::new(words::UNSIGNED, e))?;
    }
    let sums = parse_sums(&String::from_utf8_lossy(&sums_bytes));
    if !sums.contains_key(&asset.name) {
        return Err(Failure::new(
            words::UNCHECKED,
            format!("{SUMS_NAME} doesn't list {}", asset.name),
        ));
    }
    let zip = fetch(&asset.url, progress)?;
    verify(&asset.name, &zip, &sums).map_err(|e| Failure::new(words::CHECKSUM, e))?;
    let staging = inst.staging();
    let unpacked = staging.join(rel.version.to_string());
    let tidy = |f: Failure| {
        let _ = std::fs::remove_dir_all(&unpacked);
        f
    };
    extract_zip(&zip, &unpacked).map_err(tidy)?;
    let root = staged_root(&unpacked, os)
        .ok_or_else(|| tidy(Failure::new(words::INCOMPLETE, "the update's zip is empty")))?;
    // the user's files as this version leaves them, before the new one can touch them (P54.39c, D594), now that
    // nothing can fail but the swap itself (D686)
    let backup = match data {
        Some((backups, root_dir)) => {
            let p = qrs_library::backup::pending(
                backups,
                root_dir,
                qrs_library::backup::Why::Update(rel.version.to_string()),
                &Version::current().to_string(),
            )
            .map_err(|e| tidy(Failure::new(words::BACKUP, format!("the backup failed: {e}"))))?;
            crate::applog::write(&format!("update: data backed up first ({:?})", p.dir()));
            Some(p)
        }
        None => None,
    };
    let left = match swap_in(&root, &inst.dir, inst.whole_dirs) {
        Ok(left) => {
            if let Some(b) = backup {
                b.keep();
            }
            left
        }
        Err(e) => {
            if let Some(b) = backup {
                b.discard();
            }
            return Err(tidy(Failure::new(words::SWAP, e)));
        }
    };
    let list: Vec<String> = left.iter().map(|p| p.display().to_string()).collect();
    let _ = std::fs::write(staging.join(LEFTOVERS), list.join("\n"));
    let _ = std::fs::remove_dir_all(&unpacked);
    Ok(Installed::Done)
}

/// Start the (new) app; it waits for this one to close (`--after-update <pid>`).
pub fn relaunch() -> std::io::Result<()> {
    qrs_library::saver::flush(std::time::Duration::from_secs(5)); // (the new one reads these)
    let pid = std::process::id().to_string();
    let inst = Install::this();
    if let Some(bundle) = inst.as_ref().and_then(|i| i.bundle.as_ref()) {
        std::process::Command::new("open")
            .arg("-n")
            .arg(bundle)
            .args(["--args", "--after-update", &pid])
            .spawn()?;
        return Ok(());
    }
    // (the path it was started from, where the new exe now is; never the renamed old one)
    let exe = std::env::current_exe()?;
    let exe = match exe.to_str().and_then(|s| s.strip_suffix(".old")) {
        Some(s) => PathBuf::from(s),
        None => exe,
    };
    std::process::Command::new(exe)
        .args(["--after-update", &pid])
        .spawn()?;
    Ok(())
}

/// The longest the new app waits for the old one: its worst case is well under this (10 s to write what's queued,
/// 10 s to stop the writer, a recording still being moved), and it goes on the moment the old one has gone.
const OLD_EXIT_WAIT: Duration = Duration::from_secs(60);

/// The new app's first step after an update: wait for the old one to have closed, so the sound devices and files are
/// free.
pub fn wait_for_exit(pid: u32) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, OLD_EXIT_WAIT.as_millis() as u32);
            let _ = CloseHandle(h);
        }
    }
    #[cfg(not(windows))]
    {
        let alive = || {
            std::process::Command::new("kill")
                .args(["-0", &pid.to_string()])
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        let t0 = std::time::Instant::now();
        while alive() && t0.elapsed() < OLD_EXIT_WAIT {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// A new issue on the public repo (Settings > Updates > Report a bug; owner request, 2026-10-29).
pub const ISSUES_NEW: &str = "https://github.com/arpan2711/quickRS-player/issues/new";

/// The bug report's page: a new issue with the version and OS filled in and a short form to fill (nothing else from
/// this computer: no paths, no device names).
pub fn bug_report_url() -> String {
    let body = format!(
        "**quickRS {}** on {} ({})

**What happened**


**What you did just before (song, part, keys pressed)**


         **What you expected**


**Your audio setup** (interface or cable, Settings › Sound: input / output)


         If quickRS crashed or showed an error, please attach quickrs.log (Settings › About › Show the log file).",
        Version::current(),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    format!(
        "{ISSUES_NEW}?title={}&body={}",
        url_encode("Bug: "),
        url_encode(&body)
    )
}

/// Percent-encoding for a URL's query (everything but unreserved characters).
fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Open a web page in the default browser: https addresses only (P54.13: never a file or another protocol, even
/// if an answer from the network named one). Windows asks the shell for the browser (`ShellExecuteW`, on a thread
/// of its own), not rundll32.
pub fn open_url(url: &str) {
    if crate::drive::intercept_url(url) {
        return;
    }
    if !url.starts_with("https://") || url.chars().any(|c| c.is_control() || c == '"') {
        crate::applog::write(&format!("update: not opened (not an https address): {url}"));
        return;
    }
    #[cfg(windows)]
    let r: std::io::Result<()> = {
        let url = url.to_string();
        std::thread::Builder::new()
            .name("open-url".into())
            .spawn(move || {
                use windows::Win32::System::Com::{
                    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx,
                };
                use windows::Win32::UI::Shell::ShellExecuteW;
                use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
                use windows::core::{HSTRING, w};
                // SAFETY: plain Win32 calls with strings that live across them; COM is set up for the shell on this
                // thread first, as ShellExecute asks.
                let h = unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
                    ShellExecuteW(
                        None,
                        w!("open"),
                        &HSTRING::from(url.as_str()),
                        None,
                        None,
                        SW_SHOWNORMAL,
                    )
                };
                // (32 or below is an error code)
                if h.0 as isize <= 32 {
                    crate::applog::write(&format!(
                        "update: couldn't open {url} (shell error {})",
                        h.0 as isize
                    ));
                }
            })
            .map(|_| ())
    };
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(url).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = r {
        crate::applog::write(&format!("update: couldn't open {url}: {e}"));
    }
}

// -- the background worker the UI polls -------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    /// The latest release is this version or older.
    UpToDate(Version),
    Available(Release),
    /// Downloading (bytes so far, of).
    Downloading(u64, Option<u64>),
    /// Swapped in: the app starts again.
    Restart,
    /// This install can't update itself: the release page was opened.
    Browser,
    Failed(String),
}

impl Phase {
    pub fn busy(&self) -> bool {
        matches!(self, Phase::Checking | Phase::Downloading(..) | Phase::Restart)
    }
}

pub struct Updater {
    phase: Arc<Mutex<Phase>>,
    ctx: Option<eframe::egui::Context>,
    /// "Later": the notice is gone until the next start (or a check from Settings).
    pub later: bool,
    /// The last check was asked for from Settings (its answer shows there, not as a notice).
    pub manual: bool,
    /// The release being installed (Update now).
    pub installing: Option<Release>,
}

impl Updater {
    pub fn new(ctx: Option<eframe::egui::Context>) -> Updater {
        Updater {
            phase: Arc::new(Mutex::new(Phase::Idle)),
            ctx,
            later: false,
            manual: false,
            installing: None,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase.lock().map(|p| p.clone()).unwrap_or(Phase::Idle)
    }

    fn set(phase: &Arc<Mutex<Phase>>, ctx: &Option<eframe::egui::Context>, p: Phase) {
        if let Ok(mut g) = phase.lock() {
            *g = p;
        }
        if let Some(c) = ctx {
            c.request_repaint();
        }
    }

    /// The check on start: when it's on and the last one was a day ago or more.
    pub fn auto_check(&mut self, config: &mut Config) {
        // (a build from source never checks by itself: QUICKRS_UPDATE_URL turns it on for tests, P54.13)
        if !config.bool(KEY_CHECK, true) || !(SHARED || std::env::var_os("QUICKRS_UPDATE_URL").is_some()) {
            return;
        }
        let now = now_s();
        let last = config.f64(KEY_LAST, 0.0) as u64;
        if now.saturating_sub(last) < CHECK_EVERY_S {
            return;
        }
        config.set(KEY_LAST, now);
        let _ = config.save();
        self.check(false);
    }

    /// Ask GitHub (in the background).
    pub fn check(&mut self, manual: bool) {
        if self.phase().busy() {
            return;
        }
        self.manual = manual;
        self.installing = None;
        if manual {
            self.later = false;
        }
        let (phase, ctx) = (self.phase.clone(), self.ctx.clone());
        if !SHARED && std::env::var_os("QUICKRS_UPDATE_URL").is_none() {
            Self::set(&phase, &ctx, Phase::Failed(words::SOURCE.into()));
            return;
        }
        Self::set(&phase, &ctx, Phase::Checking);
        let url = source_url();
        let _ = std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let p = match check_now(&url) {
                    Ok(rel) if rel.version > Version::current() => Phase::Available(rel),
                    Ok(rel) => Phase::UpToDate(rel.version),
                    Err(e) => {
                        // (the detail for the log, the words for the user: D687)
                        crate::applog::write(&format!("update check: {e}"));
                        Phase::Failed(e.words)
                    }
                };
                Self::set(&phase, &ctx, p);
            });
    }

    /// Update now.
    pub fn install(&mut self, rel: Release) {
        if self.phase().busy() {
            return;
        }
        self.installing = Some(rel.clone());
        let (phase, ctx) = (self.phase.clone(), self.ctx.clone());
        Self::set(&phase, &ctx, Phase::Downloading(0, None));
        let _ = std::thread::Builder::new()
            .name("update-install".into())
            .spawn(move || {
                let last = Mutex::new(0u64);
                let progress = |n: u64, total: Option<u64>| {
                    // (a repaint every quarter of a megabyte is plenty)
                    if let Ok(mut l) = last.lock()
                        && n - *l >= 256 * 1024
                    {
                        *l = n;
                        Self::set(&phase, &ctx, Phase::Downloading(n, total));
                    }
                };
                let p = match install(&rel, &progress) {
                    Ok(Installed::Done) => Phase::Restart,
                    Ok(Installed::Browser) => Phase::Browser,
                    Err(e) => {
                        crate::applog::write(&format!("update to {} failed: {e}", rel.version));
                        Phase::Failed(e.words)
                    }
                };
                crate::applog::write(&format!("update to {}: {p:?}", rel.version));
                Self::set(&phase, &ctx, p);
            });
    }

    /// Start quickRS again now (a backup restored: P54.39c).
    pub fn restart_now(&mut self) {
        Self::set(&self.phase, &self.ctx, Phase::Restart);
    }

    /// The app is to start again (taken once).
    pub fn take_restart(&mut self) -> bool {
        if self.phase() == Phase::Restart {
            Self::set(&self.phase, &None, Phase::Idle);
            return true;
        }
        false
    }

    /// The release to offer in the notice: newer, not skipped, not put off.
    pub fn offer(&self, config: &Config) -> Option<Release> {
        if self.later || self.manual {
            return None;
        }
        match self.phase() {
            Phase::Available(rel) if config.str(KEY_SKIP, "") != rel.version.to_string() => Some(rel),
            _ => None,
        }
    }
}

fn now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// -- what the user sees -----------------------------------------------------------------------------------------------

/// Settings > Updates and the notice: `update:<what>` (check, install, notes, page, skip, unskip, later).
pub fn act(st: &mut crate::state::AppState, what: &str) {
    match what {
        "check" => st.updater.check(true),
        "install" => {
            let rel = match st.updater.phase() {
                Phase::Available(rel) => Some(rel),
                _ => st.updater.installing.clone(),
            };
            if let Some(rel) = rel {
                st.updater.install(rel);
            }
        }
        "notes" => {
            let page = match st.updater.phase() {
                Phase::Available(rel) => rel.page,
                _ => st
                    .updater
                    .installing
                    .as_ref()
                    .map(|r| r.page.clone())
                    .unwrap_or_else(|| RELEASES_PAGE.into()),
            };
            open_url(&page);
        }
        "page" => open_url(RELEASES_PAGE),
        "bug" => open_url(&bug_report_url()),
        "log" => match crate::applog::path() {
            Some(p) if p.exists() => crate::recording::reveal(&p),
            Some(p) => {
                if let Some(dir) = p.parent() {
                    crate::recording::open_dir(dir);
                }
            }
            None => {}
        },
        "skip" => {
            if let Phase::Available(rel) = st.updater.phase() {
                st.config.set(KEY_SKIP, rel.version.to_string());
                st.save_config();
            }
            st.updater.later = true;
        }
        "unskip" => {
            st.config.remove(KEY_SKIP);
            st.save_config();
            st.updater.later = false;
        }
        "later" => {
            st.updater.later = true;
            st.updater.installing = None;
        }
        _ => {}
    }
}

/// The phase in words (Settings, and the notice while installing).
pub fn describe(phase: &Phase) -> String {
    match phase {
        Phase::Idle => String::new(),
        Phase::Checking => "Checking for a newer version\u{2026}".into(),
        Phase::UpToDate(latest) => format!("quickRS is up to date (the latest release is {latest})"),
        Phase::Available(rel) => format!("quickRS {} is out", rel.version),
        Phase::Downloading(n, total) => match total {
            Some(t) if *t > 0 => format!("Downloading\u{2026} {:.1} of {:.1} MB", mb(*n), mb(*t)),
            _ => format!("Downloading\u{2026} {:.1} MB", mb(*n)),
        },
        Phase::Restart => "Installed: quickRS is starting again\u{2026}".into(),
        Phase::Browser => browser_words(Os::this()).into(),
        // (whole sentences already: D687)
        Phase::Failed(e) => e.clone(),
    }
}

/// The update card's title while an update goes: "Updating to quickRS X", or, when only the release page opened
/// (Linux's AppImage, a folder that can't be written; D689), "quickRS X: download it" (nothing is updating; 0.6.0 QA).
pub fn installing_title(phase: &Phase, version: &str) -> String {
    match phase {
        Phase::Browser => format!("quickRS {version}: download it"),
        _ => format!("Updating to quickRS {version}"),
    }
}

/// Why the release page opened instead of an update (Linux's AppImage is replaced by hand: D689).
pub fn browser_words(os: Os) -> &'static str {
    match os {
        Os::Other => {
            "The release page is open in your browser: download the new AppImage (or .tar.gz) there and replace the old one"
        }
        _ => {
            "This folder can't be written to, so the release page is open in your browser: download it from there"
        }
    }
}

fn mb(n: u64) -> f64 {
    n as f64 / (1024.0 * 1024.0)
}

/// The notice at the bottom left, over the page: a newer version (Update now, Later, Skip this version, its
/// notes), then how the update is going. Not over a song (it waits until the song is closed).
pub fn notice(ui: &eframe::egui::Ui, st: &mut crate::state::AppState, area: eframe::egui::Rect) {
    use eframe::egui::{Align2, CursorIcon, Rect, Sense, pos2, vec2};
    use qrs_ui::paint;
    use qrs_ui::text::{self, Style};
    use qrs_ui::theme::t;
    use qrs_ui::widgets::{self, ButtonStyle, interact};

    let phase = st.updater.phase();
    let installing = st
        .updater
        .installing
        .clone()
        .filter(|_| !st.updater.manual && !st.updater.later);
    let offer = st.updater.offer(&st.config);
    let title = match (&offer, &installing) {
        (Some(rel), _) => format!("quickRS {} is out", rel.version),
        (None, Some(rel)) => installing_title(&phase, &rel.version.to_string()),
        _ => return,
    };
    let th = t();
    let p = ui.painter().clone();
    let ctx = ui.ctx().clone();
    let (pad, w) = (22.0, (420.0f32).min(area.width() - 40.0));
    // the status, wrapped (a failure's words run to two or three lines: D687)
    let failed = matches!(phase, Phase::Failed(_));
    let status_st = Style::new(12.0, 500, if failed { th.text } else { th.caption });
    let status: Vec<String> = if offer.is_some() {
        Vec::new()
    } else {
        text::wrap_max(&ctx, &describe(&phase), status_st, w - 2.0 * pad, 4)
    };
    let line_h = 17.0;
    let h = pad + 16.0 + 26.0 + 20.0 + (status.len().max(1) - 1) as f32 * line_h + 16.0 + 44.0 + pad;
    let card = Rect::from_min_size(pos2(area.min.x + 28.0, area.max.y - 110.0 - h), vec2(w, h));
    // (clicks on the card don't reach the page under it)
    let _ = interact(ui, card, "update-card", Sense::click());
    paint::floating(&p, card, Some(22.0));
    let x = card.min.x + pad;
    text::caps(
        &p,
        if offer.is_some() {
            "UPDATE AVAILABLE"
        } else {
            "UPDATE"
        },
        pos2(x, card.min.y + pad),
        11.0,
        th.caption,
        Align2::LEFT_TOP,
        None,
    );
    text::draw(
        &p,
        &title,
        pos2(x, card.min.y + pad + 16.0),
        Align2::LEFT_TOP,
        Style::new(17.0, 800, th.text),
        Some(card.width() - 2.0 * pad),
    );
    let line_y = card.min.y + pad + 16.0 + 26.0;
    let mut acts: Vec<&str> = Vec::new();
    if offer.is_some() {
        let r = text::draw(
            &p,
            &format!("You have {}.", Version::current()),
            pos2(x, line_y),
            Align2::LEFT_TOP,
            Style::new(12.0, 500, th.caption),
            None,
        );
        let link_st = Style::new(12.0, 700, th.accent_ink);
        let lr = text::draw(
            &p,
            "Release notes",
            pos2(r.max.x + 8.0, line_y),
            Align2::LEFT_TOP,
            link_st,
            None,
        );
        let resp = interact(ui, lr.expand(3.0), "update-notes", Sense::click());
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            p.line_segment(
                [pos2(lr.min.x, lr.max.y), pos2(lr.max.x, lr.max.y)],
                (1.0, th.accent_ink),
            );
        }
        if resp.clicked() {
            acts.push("notes");
        }
    } else {
        for (i, l) in status.iter().enumerate() {
            text::draw(
                &p,
                l,
                pos2(x, line_y + i as f32 * line_h),
                Align2::LEFT_TOP,
                status_st,
                Some(card.width() - 2.0 * pad),
            );
        }
        if phase.busy() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
    let by = card.max.y - pad - 44.0;
    let style = |primary: bool| ButtonStyle {
        size: 14.0,
        r: Some(14.0),
        primary,
        ..Default::default()
    };
    // the buttons from the right
    let buttons: Vec<(&str, &str, bool)> = if offer.is_some() {
        vec![
            ("Update now", "install", true),
            ("Later", "later", false),
            ("Skip this version", "skip", false),
        ]
    } else {
        match phase {
            Phase::Failed(_) => vec![("Close", "later", false), ("Release page", "notes", false)],
            Phase::Browser => vec![("Close", "later", false)],
            _ => Vec::new(),
        }
    };
    let mut right = card.max.x - pad;
    for (label, what, primary) in buttons {
        let bw = widgets::button_width(&ctx, label, "", 14.0, false);
        let r = Rect::from_min_size(pos2(right - bw, by), vec2(bw, 44.0));
        if widgets::button(ui, r, ("update-btn", what), label, "", style(primary)).clicked() {
            acts.push(what);
        }
        right = r.min.x - 10.0;
    }
    for a in acts {
        act(st, a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P61 L1: the old app can take longer than 15 s to go (saves, a recording being moved); the new one waits.
    #[cfg(windows)]
    #[test]
    fn the_new_app_waits_for_a_slow_old_one() {
        // (about 17 s of pings)
        let mut old = std::process::Command::new("ping")
            .args(["-n", "18", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        wait_for_exit(old.id());
        assert!(old.try_wait().unwrap().is_some(), "gave up while it still ran");
        let _ = old.wait();
    }

    /// A bug report opens a new issue on the public repo with the version filled in, the query encoded.
    #[test]
    fn a_bug_report_is_a_filled_in_issue() {
        let u = bug_report_url();
        assert!(u.starts_with(ISSUES_NEW));
        assert!(u.contains(&url_encode(&Version::current().to_string())));
        assert!(!u.contains(' ') && !u.contains('\n'), "{u}");
        assert_eq!(url_encode("a b/c\n"), "a%20b%2Fc%0A");
    }
    use std::io::Write;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn versions_compare() {
        assert!(v("0.2.0") > v("0.1.0"));
        assert!(v("v0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert_eq!(v("v0.2"), v("0.2.0"));
        assert_eq!(v("0.2.0+build.5"), v("0.2.0"));
        assert!(v("0.2.0-beta.1") < v("0.2.0"));
        assert!(v("0.2.0-beta.2") > v("0.2.0-beta.1"));
        assert!(v("0.2.0-beta.10") > v("0.2.0-beta.2"));
        assert!(v("0.2.0-alpha") < v("0.2.0-beta"));
        assert!(v("0.2.0-1") < v("0.2.0-alpha"));
        assert_eq!(v("1.2.3-rc.1").to_string(), "1.2.3-rc.1");
        assert!(Version::parse("latest").is_none());
        assert!(Version::parse("1.2.3.4").is_none());
        assert_eq!(
            Version::parse(env!("CARGO_PKG_VERSION")).unwrap().to_string(),
            env!("CARGO_PKG_VERSION")
        );
    }

    fn release_json(tag: &str) -> String {
        serde_json::json!({
            "tag_name": tag,
            "html_url": "https://github.com/arpan2711/quickRS-player/releases/tag/v0.3.0",
            "draft": false,
            "prerelease": false,
            "assets": [
                {"name": "quickRS-0.3.0-windows-x64.zip", "browser_download_url": "https://x/w.zip"},
                {"name": "quickRS-0.3.0-macos-universal.zip", "browser_download_url": "https://x/m.zip"},
                {"name": "SHA256SUMS.txt", "browser_download_url": "https://x/sums"},
            ]
        })
        .to_string()
    }

    #[test]
    fn releases_parse_and_assets_are_picked_per_os() {
        let rel = parse_release(&release_json("v0.3.0")).unwrap();
        assert_eq!(rel.version, v("0.3.0"));
        assert!(rel.page.ends_with("/v0.3.0"));
        assert_eq!(pick_asset(&rel, Os::Windows).unwrap().url, "https://x/w.zip");
        assert_eq!(pick_asset(&rel, Os::Mac).unwrap().url, "https://x/m.zip");
        assert!(pick_asset(&rel, Os::Other).is_none());
        // a tag that isn't this version's assets: nothing to pick
        let other = parse_release(&release_json("v0.4.0")).unwrap();
        assert!(pick_asset(&other, Os::Windows).is_none());
        let mut pre: serde_json::Value = serde_json::from_str(&release_json("v0.3.0")).unwrap();
        pre["prerelease"] = true.into();
        assert!(parse_release(&pre.to_string()).is_err());
        assert!(parse_release("{}").is_err());
    }

    #[test]
    fn sums_parse_and_mismatches_are_refused() {
        let zip = b"pretend zip".to_vec();
        let text = format!(
            "# quickRS 0.3.0\n{}\n{} *quickRS-0.3.0-macos-universal.zip\n\nnot a line\n",
            sums_line("quickRS-0.3.0-windows-x64.zip", &zip),
            "AB".repeat(32)
        );
        let sums = parse_sums(&text);
        assert_eq!(sums.len(), 2);
        assert_eq!(sums["quickRS-0.3.0-macos-universal.zip"], "ab".repeat(32));
        assert!(verify("quickRS-0.3.0-windows-x64.zip", &zip, &sums).is_ok());
        assert!(verify("quickRS-0.3.0-windows-x64.zip", b"tampered", &sums).is_err());
        assert!(verify("quickRS-0.3.0-macos-universal.zip", &zip, &sums).is_err());
        assert!(verify("missing.zip", &zip, &sums).is_err());
        // (sha256 of "abc", the standard test vector)
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("qrs-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in files {
                z.start_file(*name, opts).unwrap();
                z.write_all(data).unwrap();
            }
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn the_swap_replaces_programs_and_leaves_user_files() {
        let d = tmp("swap");
        let install = d.join("quickRS");
        std::fs::create_dir_all(install.join("licences")).unwrap();
        std::fs::create_dir_all(install.join(".quickrs-cache")).unwrap();
        for (f, t) in [
            ("quickrs.exe", "old exe"),
            ("README.txt", "old readme"),
            ("licences/quickRS.txt", "old licence"),
            ("keys.json", "my keys"),
            ("config.json", "my config"),
            ("userdata.json", "my scores"),
            ("mine.txt", "not in the zip"),
            (".quickrs-cache/library.json", "index"),
        ] {
            std::fs::write(install.join(f), t).unwrap();
        }
        // the zip: one folder, with programs and (wrongly) a keys.json and config.json
        let zip = zip_of(&[
            ("quickRS-0.3.0/quickrs.exe", b"new exe"),
            ("quickRS-0.3.0/README.txt", b"new readme"),
            ("quickRS-0.3.0/licences/quickRS.txt", b"new licence"),
            ("quickRS-0.3.0/licences/extra.txt", b"new file"),
            ("quickRS-0.3.0/keys.json", b"zip keys"),
            ("quickRS-0.3.0/config.json", b"zip config"),
            ("quickRS-0.3.0/.quickrs-cache/library.json", b"zip index"),
        ]);
        let unpacked = install.join(".update/0.3.0");
        extract_zip(&zip, &unpacked).unwrap();
        let root = staged_root(&unpacked, Os::Windows).unwrap();
        assert!(root.ends_with("quickRS-0.3.0"));
        // Windows: quickrs.exe really running (a copy of ping, held for a few seconds): it can be renamed, not
        // overwritten or deleted
        #[cfg(windows)]
        let mut running = {
            let sys = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            std::fs::copy(
                Path::new(&sys).join(r"System32\PING.EXE"),
                install.join("quickrs.exe"),
            )
            .unwrap();
            std::process::Command::new(install.join("quickrs.exe"))
                .args(["-n", "30", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        let left = swap_in(&root, &install, false).unwrap();
        let read = |f: &str| std::fs::read_to_string(install.join(f)).unwrap();
        assert_eq!(read("quickrs.exe"), "new exe");
        assert_eq!(read("README.txt"), "new readme");
        assert_eq!(read("licences/quickRS.txt"), "new licence");
        assert_eq!(read("licences/extra.txt"), "new file");
        assert_eq!(read("keys.json"), "my keys");
        assert_eq!(read("config.json"), "my config");
        assert_eq!(read("userdata.json"), "my scores");
        assert_eq!(read("mine.txt"), "not in the zip");
        assert_eq!(read(".quickrs-cache/library.json"), "index");
        // the running exe's .old couldn't be deleted: it's left for the next start
        #[cfg(windows)]
        assert_eq!(left, vec![install.join("quickrs.exe.old")]);
        assert!(!install.join("README.txt.old").exists());
        std::fs::write(
            install.join(".update").join(LEFTOVERS),
            left.iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        // a listed path outside the install folder is never deleted
        let outside = d.join("outside.old");
        std::fs::write(&outside, "x").unwrap();
        let mut list = std::fs::read_to_string(install.join(".update").join(LEFTOVERS)).unwrap();
        list.push_str(&format!(
            "
{}",
            outside.display()
        ));
        std::fs::write(install.join(".update").join(LEFTOVERS), list).unwrap();
        #[cfg(windows)]
        {
            // still running: the next start leaves it listed
            cleanup(&install);
            assert!(install.join("quickrs.exe.old").exists());
            let _ = running.kill();
            let _ = running.wait();
        }
        cleanup(&install);
        assert!(outside.exists());
        assert!(!install.join("quickrs.exe.old").exists());
        assert!(!install.join(".update").exists());
        assert_eq!(read("quickrs.exe"), "new exe");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_failed_swap_puts_everything_back() {
        let d = tmp("rollback");
        let install = d.join("app");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("a.exe"), "old a").unwrap();
        // "b" is a file in the install and a folder in the update: the swap stops there
        std::fs::write(install.join("b"), "old b").unwrap();
        let staged = d.join("staged");
        std::fs::create_dir_all(staged.join("b")).unwrap();
        std::fs::write(staged.join("a.exe"), "new a").unwrap();
        std::fs::write(staged.join("b/inner.txt"), "x").unwrap();
        assert!(swap_in(&staged, &install, false).is_err());
        assert_eq!(std::fs::read_to_string(install.join("a.exe")).unwrap(), "old a");
        assert_eq!(std::fs::read_to_string(install.join("b")).unwrap(), "old b");
        assert!(!install.join("a.exe.old").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_mac_bundle_is_swapped_whole() {
        let d = tmp("mac");
        let apps = d.join("Applications");
        let bundle = apps.join("quickRS.app");
        std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        std::fs::write(bundle.join("Contents/MacOS/quickrs"), "old").unwrap();
        std::fs::write(bundle.join("Contents/old-only.txt"), "gone after").unwrap();
        let inst = Install::of_exe(&bundle.join("Contents/MacOS/quickrs"), Os::Mac).unwrap();
        assert_eq!(inst.dir, apps);
        assert!(inst.whole_dirs);
        let zip = zip_of(&[("quickRS.app/Contents/MacOS/quickrs", b"new")]);
        let unpacked = inst.staging().join("0.3.0");
        extract_zip(&zip, &unpacked).unwrap();
        let root = staged_root(&unpacked, Os::Mac).unwrap();
        assert_eq!(root, unpacked);
        swap_in(&root, &inst.dir, true).unwrap();
        assert_eq!(
            std::fs::read_to_string(bundle.join("Contents/MacOS/quickrs")).unwrap(),
            "new"
        );
        assert!(!bundle.join("Contents/old-only.txt").exists());
        assert!(Install::of_exe(Path::new("/usr/local/bin/quickrs"), Os::Mac).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A Mac zip made with `ditto -k --sequesterRsrc` from files with extended attributes holds `__MACOSX/...`
    /// AppleDouble entries (the 0.6.0 zip did, D694): they're not unpacked, so no `__MACOSX` lands beside the app.
    #[test]
    fn macos_metadata_in_a_zip_is_left_out() {
        let d = tmp("macosx");
        let apps = d.join("Applications");
        std::fs::create_dir_all(apps.join("quickRS.app/Contents/MacOS")).unwrap();
        std::fs::write(apps.join("quickRS.app/Contents/MacOS/quickrs"), "old").unwrap();
        let zip = zip_of(&[
            ("quickRS.app/Contents/MacOS/quickrs", b"new"),
            ("quickRS.app/Contents/Resources/licences/quickRS.txt", b"MIT"),
            (
                "__MACOSX/quickRS.app/Contents/Resources/licences/._quickRS.txt",
                b"\x00\x05\x16\x07",
            ),
            ("quickRS.app/Contents/Resources/._stray", b"\x00\x05\x16\x07"),
        ]);
        let unpacked = d.join("staged");
        extract_zip(&zip, &unpacked).unwrap();
        assert!(!unpacked.join("__MACOSX").exists());
        assert!(!unpacked.join("quickRS.app/Contents/Resources/._stray").exists());
        assert!(
            unpacked
                .join("quickRS.app/Contents/Resources/licences/quickRS.txt")
                .is_file()
        );
        let root = staged_root(&unpacked, Os::Mac).unwrap();
        swap_in(&root, &apps, true).unwrap();
        let mut names: Vec<String> = std::fs::read_dir(&apps)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["quickRS.app"]);
        assert_eq!(
            std::fs::read_to_string(apps.join("quickRS.app/Contents/MacOS/quickrs")).unwrap(),
            "new"
        );
        assert!(mac_metadata(Path::new("__MACOSX/x")) && mac_metadata(Path::new("a/._b")));
        assert!(!mac_metadata(Path::new("quickRS.app/Contents/Info.plist")));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The real GitHub API (network: `cargo test -p qrs-app live_check -- --ignored`).
    #[test]
    #[ignore]
    fn live_check() {
        let rel = check_now(&source_url()).unwrap();
        println!(
            "latest: {} at {} ({} assets)",
            rel.version,
            rel.page,
            rel.assets.len()
        );
        for a in &rel.assets {
            println!("  {} {}", a.name, a.url);
        }
    }

    #[test]
    fn unsafe_zip_paths_are_refused() {
        let d = tmp("slip");
        let zip = zip_of(&[("../evil.txt", b"x")]);
        assert!(extract_zip(&zip, &d.join("out")).is_err());
        assert!(!d.join("evil.txt").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// R3 L8: a zip may not unpack to more, or into more files, than any release holds.
    #[test]
    fn a_zip_that_unpacks_without_end_is_refused() {
        let d = tmp("bomb");
        let out = d.join("out");
        let zeros = vec![0u8; 40_000];
        let zip = zip_of(&[("a/one.bin", &zeros), ("a/two.bin", &zeros)]);
        assert!(extract_within(&zip, &out, 80_000, 10).is_ok());
        assert!(extract_within(&zip, &out, 79_999, 10).is_err());
        assert!(!out.join("a/two.bin").exists());
        assert!(extract_within(&zip, &out, 80_000, 1).is_err());
        // (a refused one leaves nothing half unpacked)
        assert!(extract_zip(&zip[..zip.len() / 2], &out).is_err());
        assert!(!out.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The whole install from local files (QUICKRS_UPDATE_URL can point at such a release JSON too).
    #[test]
    fn the_users_files_are_protected_from_a_zip() {
        for n in [
            "config.json",
            "progress.json",
            "reviews.json",
            "practice.jsonl",
            "practice.2.jsonl",
            "captures",
            "Recordings",
            "backups",
            "quickRS Data",
            "userdata.json.bad",
            "config.json.bad-1765000000",
            ".quickrs-cache",
        ] {
            assert!(protected(n), "{n}");
        }
        for n in ["quickrs.exe", "quickrs-cli.exe", "README.txt", "assets"] {
            assert!(!protected(n), "{n}");
        }
    }

    #[test]
    fn install_from_a_local_release_checks_the_sum() {
        let d = tmp("local");
        let install = d.join("quickRS");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("quickrs.exe"), "old").unwrap();
        let zip = zip_of(&[("quickRS-0.3.0/quickrs.exe", b"new")]);
        let zip_path = d.join("w.zip");
        std::fs::write(&zip_path, &zip).unwrap();
        let sums_path = d.join("sums.txt");
        let rel = |zip_url: &Path| Release {
            version: v("0.3.0"),
            page: RELEASES_PAGE.into(),
            assets: vec![
                Asset {
                    name: "quickRS-0.3.0-windows-x64.zip".into(),
                    url: zip_url.display().to_string(),
                },
                Asset {
                    name: SUMS_NAME.into(),
                    url: format!("file://{}", sums_path.display()),
                },
            ],
        };
        let inst = Install {
            dir: install.clone(),
            whole_dirs: false,
            bundle: None,
        };
        // a wrong sum: refused, nothing changed
        std::fs::write(
            &sums_path,
            format!("{}  quickRS-0.3.0-windows-x64.zip\n", "0".repeat(64)),
        )
        .unwrap();
        assert!(install_into(&rel(&zip_path), Os::Windows, &inst, &|_, _| {}).is_err());
        assert_eq!(
            std::fs::read_to_string(install.join("quickrs.exe")).unwrap(),
            "old"
        );
        // the right one
        std::fs::write(&sums_path, sums_line("quickRS-0.3.0-windows-x64.zip", &zip)).unwrap();
        assert_eq!(
            install_into(&rel(&zip_path), Os::Windows, &inst, &|_, _| {}),
            Ok(Installed::Done)
        );
        assert_eq!(
            std::fs::read_to_string(install.join("quickrs.exe")).unwrap(),
            "new"
        );
        assert!(!install.join(".update/0.3.0").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Every platform's 0.6.0 download (P54.45, D689): Windows and Mac zips by their exact names (the Mac `.dmg`
    /// beside it is never taken), Linux none (the release page opens), a `v0.6` tag's short names, never another
    /// version's zip.
    #[test]
    fn the_0_6_0_assets_are_picked_on_every_platform() {
        let asset = |n: &str| Asset {
            name: n.into(),
            url: format!("https://github.com/x/{n}"),
        };
        let rel = Release {
            version: v("0.6.0"),
            page: RELEASES_PAGE.into(),
            assets: [
                "quickRS-0.6.0-macos-universal.dmg",
                "quickRS-0.6.0-linux-x86_64.AppImage",
                "quickRS-0.6.0-linux-x86_64.tar.gz",
                "quickRS-0.6.0-windows-x64.zip",
                "quickRS-0.6.0-macos-universal.zip",
                "SHA256SUMS.txt",
            ]
            .map(asset)
            .to_vec(),
        };
        assert_eq!(
            pick_asset(&rel, Os::Windows).unwrap().name,
            "quickRS-0.6.0-windows-x64.zip"
        );
        assert_eq!(
            pick_asset(&rel, Os::Mac).unwrap().name,
            "quickRS-0.6.0-macos-universal.zip"
        );
        assert!(pick_asset(&rel, Os::Other).is_none());
        assert!(browser_words(Os::Other).contains("AppImage"));
        // a Mac build not attached yet: nothing for the Mac, the words say so
        let win_only = Release {
            assets: rel
                .assets
                .iter()
                .filter(|a| !a.name.contains("macos"))
                .cloned()
                .collect(),
            ..rel.clone()
        };
        assert!(pick_asset(&win_only, Os::Mac).is_none());
        assert!(words::no_build(Os::Mac).contains("no download for Mac"));
        // a `v0.6` tag: 0.6.0, its files may say 0.6
        let short = Release {
            assets: vec![asset("quickRS-0.6-windows-x64.zip")],
            ..rel.clone()
        };
        assert!(pick_asset(&short, Os::Windows).is_some());
        // 0.5.6's zip is never 0.6.0's
        let stale = Release {
            assets: vec![asset("quickRS-0.5.6-windows-x64.zip")],
            ..rel.clone()
        };
        assert!(pick_asset(&stale, Os::Windows).is_none());
    }

    /// A fake 0.6.0 release on disk, an install of "0.5.6" and a data folder: (dir, release, install, backups,
    /// data root, zip path, sums path).
    struct Fake {
        d: PathBuf,
        rel: Release,
        inst: Install,
        backups: PathBuf,
        data: PathBuf,
        zip: PathBuf,
        sums: PathBuf,
    }

    fn fake(name: &str, files: &[(&str, &[u8])]) -> Fake {
        let d = tmp(name);
        let dir = d.join("quickRS");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("quickrs.exe"), "old").unwrap();
        let data = d.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("config.json"), r#"{"theme": "midnight"}"#).unwrap();
        std::fs::write(data.join("userdata.json"), r#"{"scores": {}}"#).unwrap();
        let zip_bytes = zip_of(files);
        let zip = d.join("quickRS-0.6.0-windows-x64.zip");
        std::fs::write(&zip, &zip_bytes).unwrap();
        let sums = d.join("SHA256SUMS.txt");
        std::fs::write(&sums, sums_line("quickRS-0.6.0-windows-x64.zip", &zip_bytes)).unwrap();
        let rel = Release {
            version: v("0.6.0"),
            page: RELEASES_PAGE.into(),
            assets: vec![
                Asset {
                    name: "quickRS-0.6.0-windows-x64.zip".into(),
                    url: zip.display().to_string(),
                },
                Asset {
                    name: SUMS_NAME.into(),
                    url: format!("file://{}", sums.display()),
                },
            ],
        };
        Fake {
            backups: data.join("backups"),
            data,
            inst: Install {
                dir,
                whole_dirs: false,
                bundle: None,
            },
            rel,
            zip,
            sums,
            d,
        }
    }

    impl Fake {
        fn run(&self) -> Result<Installed, Failure> {
            install_into_with(
                &self.rel,
                Os::Windows,
                &self.inst,
                &|_, _| {},
                None,
                Some((&self.backups, &self.data)),
            )
        }
        fn update_backups(&self) -> Vec<String> {
            qrs_library::backup::list(&self.backups)
                .into_iter()
                .filter_map(|b| match b.why {
                    qrs_library::backup::Why::Update(v) => Some(v),
                    _ => None,
                })
                .collect()
        }
        fn exe(&self) -> String {
            std::fs::read_to_string(self.inst.dir.join("quickrs.exe")).unwrap()
        }
    }

    /// The pre-update backup is made only once the download is verified and unpacked, kept only when the swap went
    /// through; failed tries leave the earlier backups alone (stress.md open issue 4; P54.45, D686).
    #[test]
    fn failed_tries_make_no_backup_and_keep_the_good_ones() {
        let f = fake("bk", &[("quickRS-0.6.0/quickrs.exe", b"new")]);
        // three backups from earlier updates that worked
        for old in ["0.5.4", "0.5.5", "0.5.6"] {
            qrs_library::backup::pending(
                &f.backups,
                &f.data,
                qrs_library::backup::Why::Update(old.into()),
                "x",
            )
            .unwrap()
            .keep();
        }
        let before = f.update_backups();
        assert_eq!(before.len(), 3);
        let good_zip = std::fs::read(&f.zip).unwrap();
        // a wrong sum, four times
        std::fs::write(
            &f.sums,
            format!("{}  quickRS-0.6.0-windows-x64.zip\n", "0".repeat(64)),
        )
        .unwrap();
        for _ in 0..4 {
            assert_eq!(f.run().unwrap_err().words, words::CHECKSUM);
        }
        // the zip cut short (its sum matching: the release itself is broken)
        let cut = &good_zip[..good_zip.len() / 2];
        std::fs::write(&f.zip, cut).unwrap();
        std::fs::write(&f.sums, sums_line("quickRS-0.6.0-windows-x64.zip", cut)).unwrap();
        for _ in 0..4 {
            assert_eq!(f.run().unwrap_err().words, words::INCOMPLETE);
        }
        assert_eq!(f.update_backups(), before, "failed tries touched the backups");
        assert_eq!(f.exe(), "old");
        assert!(
            !f.inst.staging().join("0.6.0").exists(),
            "the unpacked copy is tidied"
        );
        // a swap that fails after the backup was made: the backup goes again, the others stay
        std::fs::write(f.inst.dir.join("b"), "a file").unwrap();
        let swap_fail = zip_of(&[
            ("quickRS-0.6.0/quickrs.exe", b"new"),
            ("quickRS-0.6.0/b/inner.txt", b"x"),
        ]);
        std::fs::write(&f.zip, &swap_fail).unwrap();
        std::fs::write(&f.sums, sums_line("quickRS-0.6.0-windows-x64.zip", &swap_fail)).unwrap();
        assert_eq!(f.run().unwrap_err().words, words::SWAP);
        assert_eq!(f.update_backups(), before);
        assert_eq!(f.exe(), "old");
        // the good one: installed, its backup kept (the oldest pruned)
        std::fs::remove_file(f.inst.dir.join("b")).unwrap();
        std::fs::write(&f.zip, &good_zip).unwrap();
        std::fs::write(&f.sums, sums_line("quickRS-0.6.0-windows-x64.zip", &good_zip)).unwrap();
        assert_eq!(f.run(), Ok(Installed::Done));
        assert_eq!(f.exe(), "new");
        assert_eq!(f.update_backups(), vec!["0.6.0", "0.5.6", "0.5.5"]);
        let _ = std::fs::remove_dir_all(&f.d);
    }

    /// Failures say plain words; the technical detail is kept for the log (stress.md open issue 5; P54.45, D687).
    #[test]
    fn failures_say_plain_words_with_the_detail_for_the_log() {
        let f = fake("words", &[("quickRS-0.6.0/quickrs.exe", b"new")]);
        let good_zip = std::fs::read(&f.zip).unwrap();
        // the cut zip of the stress run: "Could not find EOCD" only in the detail
        let cut = &good_zip[..good_zip.len() - 10];
        std::fs::write(&f.zip, cut).unwrap();
        std::fs::write(&f.sums, sums_line("quickRS-0.6.0-windows-x64.zip", cut)).unwrap();
        let e = f.run().unwrap_err();
        assert_eq!(
            e.words,
            "The download was incomplete. Try again, or download it from the website."
        );
        assert!(e.detail.contains("zip"), "{e}");
        assert!(!e.words.contains("EOCD") && e.to_string().contains(&e.detail));
        // no sums file listing it, no Windows zip, no sums at all
        std::fs::write(&f.sums, format!("{}  other.zip\n", "0".repeat(64))).unwrap();
        assert_eq!(f.run().unwrap_err().words, words::UNCHECKED);
        let mut no_zip = f.rel.clone();
        no_zip.assets.retain(|a| a.name == SUMS_NAME);
        let e = install_into_with(&no_zip, Os::Windows, &f.inst, &|_, _| {}, None, None).unwrap_err();
        assert_eq!(e.words, words::no_build(Os::Windows));
        assert!(e.detail.contains("quickRS-0.6.0-windows-x64.zip"));
        let mut no_sums = f.rel.clone();
        no_sums.assets.retain(|a| a.name != SUMS_NAME);
        let e = install_into_with(&no_sums, Os::Windows, &f.inst, &|_, _| {}, None, None).unwrap_err();
        assert_eq!(e.words, words::UNCHECKED);
        // a signed build and an unsigned release
        let e = install_into_with(&f.rel, Os::Windows, &f.inst, &|_, _| {}, Some("00"), None).unwrap_err();
        assert_eq!(e.words, words::UNSIGNED);
        // GitHub out of reach (nothing listens on port 9 here), and an answer that isn't a release
        let e = check_now("https://127.0.0.1:9/repos/x/releases/latest").unwrap_err();
        assert_eq!(e.words, words::NETWORK);
        std::fs::write(f.d.join("garbage.json"), [0x9fu8, 0x00, 0x13, 0x37]).unwrap();
        let e = check_now(&f.d.join("garbage.json").display().to_string()).unwrap_err();
        assert_eq!(e.words, words::NOT_RELEASE);
        assert!(e.detail.contains("not a release"));
        // what Settings and the notice show is the words alone
        assert_eq!(describe(&Phase::Failed(words::CHECKSUM.into())), words::CHECKSUM);
        assert_eq!(f.exe(), "old");
        let _ = std::fs::remove_dir_all(&f.d);
    }

    /// 0.6.0's Linux QA: the card said "Updating to quickRS 0.5.6" when it had only opened the release page.
    #[test]
    fn the_card_says_download_when_only_the_page_opened() {
        assert_eq!(
            installing_title(&Phase::Browser, "0.6.1"),
            "quickRS 0.6.1: download it"
        );
        assert_eq!(
            installing_title(&Phase::Downloading(1, Some(2)), "0.6.1"),
            "Updating to quickRS 0.6.1"
        );
    }
}
