//! quickRS command line. Port of rsplay/cli.py, for psarc and feedpak songs alike.
//!
//!   quickrs-cli info song.psarc|song.feedpak [--files]
//!   quickrs-cli extract song.psarc out/ [--pattern GLOB] [--unpack-sng]
//!   quickrs-cli tab song --arr lead [-o tab.txt] [--width 100] [--resolution 4]
//!   quickrs-cli json song --arr lead [-o chart.json] [--indent 2]
//!
//!   quickrs-cli feedpak song.psarc [-o OUT.feedpak] [--song-key KEY] [--dir]
//!   quickrs-cli lessons check [lesson.json ...] [--no-builtin] [--config C] [--dir D] [--index I]
//!   quickrs-cli sections song --arr rhythm [--spans "a-b,c-d"] [--novel a-b] [--bars]
//!   quickrs-cli take take.wav song --arr lead --from A --to B [--speed S] [--offset-ms N] [--json out.json]
//!   quickrs-cli take-check song --arr lead --from A --to B [--tone dry|clean|...] [--out-dir D]
//!   quickrs-cli transcribe recording.wav [--from s] [--to s]
//!   quickrs-cli jam render [-o DIR] [--key A --scale natural-minor --chords "i VI III VII" --bpm N] / jam scale
//!   quickrs-cli nam info|bench|render capture.nam [--ir cab.wav] / nam standard test.nam
//!   quickrs-cli sums quickRS-0.2.0-windows-x64.zip [more.zip ...] [-o SHA256SUMS.txt] [--sign release-key.p8]
//!   quickrs-cli release-key new release-key.p8   (once: the key that signs releases; prints its public half)
//!   quickrs-cli keys [--find [FILE ...]] [--save] [--check]
//!
//! tab and json also accept a loose .sng or .xml arrangement file.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use qrs_formats::{Keys, Package, ascii_tab, load_keys, package::Format, psarc::Psarc, sng};

mod audio_cmds;
#[cfg(feature = "dev")]
mod board_cmd;
#[cfg(feature = "dev")]
mod board_rigs;
#[cfg(feature = "dev")]
mod chordname_cmd;
#[cfg(feature = "dev")]
mod chords_cmd;
#[cfg(feature = "dev")]
mod corpus_cmd;
#[cfg(feature = "dev")]
mod idle_cmd;
mod jam_cmd;
#[cfg(feature = "lessons")]
mod lessons_cmd;
mod library_cmd;
#[cfg(feature = "dev")]
mod listen_cmd;
mod nam_cmd;
mod sections_cmd;
mod take_cmd;
mod verify;

#[derive(Parser)]
#[command(
    name = "quickrs-cli",
    version,
    about = "quickRS song toolkit: RS2014 psarc and feedpak songs."
)]
struct Cli {
    /// keys.json to use (default: the keys quickRS found and saved in its data folder, or a keys.json in this folder
    /// or next to the program; `quickrs-cli keys` says which is in use)
    #[arg(long, global = true, value_name = "PATH")]
    keys: Option<PathBuf>,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List a song's parts, audio and (optionally) every file
    Info {
        file: PathBuf,
        /// also list every file in the package
        #[arg(long)]
        files: bool,
    },
    /// Extract files from a .psarc
    Extract {
        file: PathBuf,
        out_dir: PathBuf,
        /// only extract names matching this glob, e.g. 'songs/*'
        #[arg(long)]
        pattern: Option<String>,
        /// also write decrypted, decompressed *.sng.plain
        #[arg(long)]
        unpack_sng: bool,
    },
    /// Export ASCII tab
    Tab {
        /// .psarc, .feedpak, .sng or .xml
        file: PathBuf,
        /// part: lead, rhythm, bass, combo, a number, or a prefix
        #[arg(long)]
        arr: Option<String>,
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// maximum line width
        #[arg(long, default_value_t = 100)]
        width: usize,
        /// grid slots per beat (4 = sixteenths)
        #[arg(long, default_value_t = 4, value_parser = resolution)]
        resolution: usize,
        /// difficulty between 0 and 1 (1 = the full chart)
        #[arg(long, default_value_t = 1.0)]
        mastery: f64,
    },
    /// Export the note chart as JSON
    Json {
        file: PathBuf,
        #[arg(long)]
        arr: Option<String>,
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// pretty-print with this indent
        #[arg(long)]
        indent: Option<usize>,
        #[arg(long, default_value_t = 1.0)]
        mastery: f64,
    },
    /// Write a song's album cover as PNG
    Cover {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// 128 or 256 pixels
        #[arg(long, default_value_t = 128)]
        size: u32,
        /// one song of a multi-song pack (songs.psarc)
        #[arg(long)]
        song_key: Option<String>,
    },
    /// Write a song's audio (or its preview clip) as Ogg (psarc: rebuilt losslessly from the .wem) or as WAV
    Audio {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        preview: bool,
        #[arg(long)]
        song_key: Option<String>,
    },
    /// List audio devices, ranked for the guitar, with the automatic choice (and the RS setup it used)
    Devices(audio_cmds::DeviceArgs),
    /// Play a song through the audio engine (with the guitar monitored)
    Play(audio_cmds::PlayArgs),
    /// Hear a passage of a part on the synth guitar (or write it as a WAV)
    Synth(audio_cmds::SynthArgs),
    /// The pedalboard: list its models, or render a listening set (riffs through every model and starting
    /// board, or a song's part through its own tones) as WAVs
    #[cfg(feature = "dev")]
    Board(board_cmd::Args),
    /// NAM captures and IR cabs: a capture's details, its CPU cost, a riff through it
    #[command(subcommand)]
    Nam(nam_cmd::Args),
    /// The amp room's jam engine offline: render drum styles, the click, a drone, a chord loop and a looper demo as
    /// WAVs, or print a scale's fretboard map
    Jam(jam_cmd::Args),
    /// Which bars and sections of a part repeat: bar patterns, a similarity matrix, the bars that differ
    Sections(sections_cmd::Args),
    /// A take (a recording of the guitar over a stretch) scored by the live scorer, as the app scores it: right,
    /// wrong (and what was played), missed, extra, timing, bar by bar, the problems in words, the chart's tab and yours
    Take(take_cmd::TakeArgs),
    /// Check the take report on the synth: a passage played clean and with errors put in
    TakeCheck(take_cmd::CheckArgs),
    /// Every pluck in a recording with its pitch and a string/fret (no chart)
    Transcribe(take_cmd::TranscribeArgs),
    /// The chord-scoring bench: strummed chords on the synth (sloppy, partial, distorted, wrong) scored live
    #[cfg(feature = "dev")]
    Chords(chords_cmd::Args),
    /// Labelled recordings to measure note and chord detection: `corpus init DIR` writes the exercises and a recording script, `corpus score DIR` scores your recordings
    #[cfg(feature = "dev")]
    #[command(subcommand)]
    Corpus(corpus_cmd::Cmd),
    /// The note widget's chord names: the synth's strums (clean, sloppy, overdriven) or a take, named live
    #[cfg(feature = "dev")]
    Chordname(chordname_cmd::Args),
    /// Scan the library folders like the app (psarc and feedpak), group duplicates, report
    Library(library_cmd::Args),
    /// Lessons: check every item against the library (song, part, stretch, phrase, scale shape)
    #[cfg(feature = "lessons")]
    #[command(subcommand)]
    Lessons(lessons_cmd::Cmd),
    /// Convert one .psarc song to a feedpak (spec 1.19.0): every part with its difficulty ladder, the audio
    /// rewrapped losslessly, preview, lyrics, cover. Port of `python -m rsfeedpak convert`.
    Feedpak {
        file: PathBuf,
        /// output .feedpak (default: 'Artist - Title.feedpak' in the current folder)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// which song, for multi-song packs like songs.psarc
        #[arg(long)]
        song_key: Option<String>,
        /// write the folder form instead of a zip
        #[arg(long)]
        dir: bool,
    },
    /// Convert every .psarc song under a folder (its subfolders too, every song of a multi-song pack) to
    /// feedpaks in another folder. Songs already converted there are skipped, so it can be run again after
    /// adding songs (a pack an older converter made is made again); one that fails is reported and the rest
    /// carry on.
    ConvertFolder {
        /// the folder with the .psarc files (RS's dlc folder, say)
        from: PathBuf,
        /// where the .feedpak files go (made if needed)
        to: PathBuf,
        /// write each song's folder form instead of a .feedpak zip
        #[arg(long)]
        dir: bool,
        /// convert again songs that are already there
        #[arg(long)]
        force: bool,
    },
    /// Load every song in the library folders (psarc and feedpak), every part at several difficulties, and
    /// report problems. With --python, also compare each chart with the Python reference's output.
    VerifyLibrary(verify::Args),
    /// Where RS's keys are read from; --find looks for them in the RS tools installed here (RSMods, the Toolkit,
    /// CFSM, DLC Builder: D198) or in the files given, --save saves them where quickRS reads them. Keys are never
    /// printed.
    Keys {
        /// look for the keys (in FILES when given, else in the usual places)
        #[arg(long)]
        find: bool,
        /// save the keys found as keys.json in quickRS's data folder (as Settings > Library does)
        #[arg(long)]
        save: bool,
        /// fail (exit code 1) unless psarc songs can be read: the keys in use, else those found here (saved)
        #[arg(long)]
        check: bool,
        files: Vec<PathBuf>,
    },
    /// Write SHA256SUMS.txt for release assets (the updater checks each download against it, P20.1):
    /// `<sha256 hex>  <file name>` per line, sha256sum's format
    Sums {
        /// the files (the release's zips)
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// where to write it (default: SHA256SUMS.txt next to the first file; "-" prints it)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// also sign it with this key (`release-key new` made it): writes SHA256SUMS.txt.sig beside it, which builds
        /// made with QUICKRS_UPDATE_PUBKEY require before they update (D411)
        #[arg(long, value_name = "KEYFILE")]
        sign: Option<PathBuf>,
    },
    /// Make the key that signs releases (once; keep the file private, never in a repo): `release-key new FILE`
    ReleaseKey {
        /// "new"
        action: String,
        file: PathBuf,
    },
}

fn resolution(s: &str) -> Result<usize, String> {
    match s.parse::<usize>() {
        Ok(n) if [1, 2, 3, 4, 6, 8].contains(&n) => Ok(n),
        _ => Err("choose 1, 2, 3, 4, 6 or 8".into()),
    }
}

/// Where keys.json is looked for after the current folder: next to the exe, then quickRS's data folder (where the app
/// keeps it; a Mac app bundle has nothing next to the exe).
fn keys_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .into_iter()
        .collect();
    let data = qrs_library::DataDir::locate().root;
    if !dirs.contains(&data) {
        dirs.push(data);
    }
    dirs
}

pub fn keys(path: Option<&Path>) -> anyhow::Result<Keys> {
    Ok(load_keys(path, &keys_dirs())?)
}

/// The folders near the RS install (the library's song folders) the key finder starts from.
fn rs_dirs() -> Vec<PathBuf> {
    let data = qrs_library::DataDir::locate();
    qrs_library::Config::load(data.config()).scan_dirs()
}

fn cmd_keys(explicit: Option<&Path>, find: bool, save: bool, files: &[PathBuf]) -> anyhow::Result<()> {
    use qrs_library::keyfind;
    let data = qrs_library::DataDir::locate();
    match load_keys(explicit, &keys_dirs()) {
        Ok(k) => {
            let n = [k.psarc, k.sng, k.sng_mac].iter().filter(|k| k.is_some()).count();
            match &k.source {
                Some(s) => println!("keys in use: {n} of 3, from {}", s.display()),
                None if n > 0 => println!("keys in use: {n} of 3, from the environment"),
                None => println!(
                    "no keys in use (looked for keys.json in the working folder, the program's folder and {})",
                    data.root.display()
                ),
            }
        }
        Err(e) => println!("keys in use: none ({e})"),
    }
    if !find {
        return Ok(());
    }
    let t = std::time::Instant::now();
    let found = if files.is_empty() {
        // (where it looks, in order, with the time each stretch took: P54.39d)
        let mut last: Option<(String, std::time::Instant)> = None;
        let found = keyfind::find_with(&rs_dirs(), |name, _| {
            if let Some((n, t0)) = last.take() {
                println!("  looked in {n} ({:.2} s)", t0.elapsed().as_secs_f64());
            }
            if !name.is_empty() {
                last = Some((name.to_string(), std::time::Instant::now()));
            }
        });
        println!("{} ({:.2} s)", found.summary(), t.elapsed().as_secs_f64());
        if found.count() == 0 {
            println!(
                "no RS tool files here (RocksmithToolkitLib.dll from RSMods, the Toolkit or CFSM; DLC Builder's dlls)"
            );
        }
        found
    } else {
        let found = keyfind::scan_files(files, &keyfind::RS_KEY_HASHES);
        println!(
            "{} ({} file{} read, {:.2} s)",
            found.summary(),
            files.len(),
            if files.len() == 1 { "" } else { "s" },
            t.elapsed().as_secs_f64()
        );
        found
    };
    if save {
        let path = data.keys();
        keyfind::save(&path, &found).map_err(|e| anyhow::anyhow!("not saved: {e}"))?;
        println!("saved as {}", path.display());
    }
    Ok(())
}

const NO_KEYS: &str = "RS's keys aren't set up, and no RS tool with them was found here (RSMods, the Toolkit, CFSM). In quickRS: Settings > Library > Find my keys, or paste them there; or put keys.json next to this program (see Keys in README.txt).";

/// `keys --check`: Ok when psarc songs can be read (the keys in use, else those found here, saved for next time).
fn check_keys(explicit: Option<&Path>) -> anyhow::Result<()> {
    let k = keys(explicit).unwrap_or_default();
    if k.can_read_psarc() {
        match &k.source {
            Some(s) => println!("RS's keys: from {}", s.display()),
            None => println!("RS's keys: from the environment"),
        }
        return Ok(());
    }
    if find_keys_for_convert(k).can_read_psarc() {
        return Ok(());
    }
    anyhow::bail!("{NO_KEYS}")
}

/// convert-folder without keys: RS's keys from the tools installed here, saved in quickRS's data folder.
fn find_keys_for_convert(keys: Keys) -> Keys {
    use qrs_library::keyfind;
    let found = keyfind::find(&rs_dirs());
    if !found.can_read_psarc() {
        return keys;
    }
    let path = qrs_library::DataDir::locate().keys();
    match keyfind::save(&path, &found) {
        Ok(k) => {
            println!("RS's keys: {}; saved as {}", found.summary(), path.display());
            k
        }
        Err(_) => found.keys(),
    }
}

fn size(n: u64) -> String {
    let mut x = n as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if x < 1024.0 || unit == "GB" {
            return if unit == "B" {
                format!("{x:.0} {unit}")
            } else {
                format!("{x:.1} {unit}")
            };
        }
        x /= 1024.0;
    }
    n.to_string()
}

fn duration(s: f64) -> String {
    format!("{}:{:02}", (s / 60.0) as i64, (s % 60.0) as i64)
}

fn write_out(text: &str, out: Option<&Path>) -> anyhow::Result<()> {
    match out {
        Some(p) => {
            std::fs::write(p, text)?;
            eprintln!("Wrote {}", p.display());
        }
        None => {
            let mut so = std::io::stdout().lock();
            if so.write_all(text.as_bytes()).is_err() {
                return Ok(()); // broken pipe
            }
        }
    }
    Ok(())
}

fn cmd_info(keys: &Keys, file: &Path, files: bool) -> anyhow::Result<()> {
    let mut pkg = Package::open(file, keys, None)?;
    let head: Vec<String> = [pkg.title(), pkg.artist()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    println!(
        "{}",
        if head.is_empty() {
            file.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            head.join(" - ")
        }
    );
    if !pkg.album().is_empty() {
        println!("Album: {}", pkg.album());
    }
    if pkg.year() != 0 {
        println!("Year: {}", pkg.year());
    }
    if pkg.duration() > 0.0 {
        println!("Length: {}", duration(pkg.duration()));
    }
    match pkg.format() {
        Format::Psarc => {
            let a = pkg.psarc_ref().unwrap();
            println!(
                "Archive: PSARC v{}.{}, {} files, TOC {}{}",
                a.version.0,
                a.version.1,
                a.entries.len(),
                if a.encrypted_toc { "encrypted" } else { "plain" },
                if a.platform == qrs_formats::psarc::Platform::Mac {
                    ", Mac package"
                } else {
                    ""
                }
            );
            let keys = pkg.song_keys();
            if keys.len() > 1 {
                println!("Songs in this pack: {}", keys.join(", "));
            }
        }
        Format::Feedpak => {
            let f = pkg.feedpak_ref().unwrap();
            println!(
                "Package: feedpak {}{}",
                f.version,
                if f.path.is_dir() { " (folder)" } else { "" }
            );
            if !f.source_id().is_empty() {
                println!("Converted from: {}", f.source_id());
            }
        }
    }
    println!("\nArrangements:");
    if pkg.arrangements.is_empty() {
        println!("  (none found)");
    }
    for (i, a) in pkg.arrangements.iter().enumerate() {
        let mut tmp = qrs_formats::Arrangement::new(&a.name);
        tmp.tuning = a.tuning.clone();
        tmp.is_bass = a.is_bass;
        let capo = if a.capo != 0 {
            format!(", capo {}", a.capo)
        } else {
            String::new()
        };
        let bonus = if a.bonus { " [bonus]" } else { "" };
        println!(
            "  {}. {:<8} {}{bonus}: {} ({}){capo}  <{}>",
            i + 1,
            a.key,
            a.name,
            tmp.tuning_name(),
            tmp.string_labels().join(" "),
            a.chart.describe()
        );
    }
    let audio = pkg.audio_files();
    if !audio.is_empty() {
        println!("\nAudio:");
        for (i, (name, n)) in audio.iter().enumerate() {
            let role = match (pkg.format(), i) {
                (Format::Psarc, 0) => "  (full song)",
                (Format::Psarc, 1) => "  (preview)",
                _ => "",
            };
            println!("  {name}  {}{role}", size(*n));
        }
    }
    if files {
        println!("\nFiles:");
        if let Some(a) = pkg.psarc_ref() {
            for e in &a.entries {
                println!("  {:>10}  {}", e.length, e.raw_name);
            }
        }
    }
    Ok(())
}

fn cmd_extract(
    keys: &Keys,
    file: &Path,
    out: &Path,
    pattern: Option<&str>,
    unpack: bool,
) -> anyhow::Result<()> {
    let mut a = Psarc::open(file, keys.psarc.as_ref())?;
    let written = a.extract(out, pattern)?;
    let mut unpacked = 0;
    if unpack {
        for p in &written {
            if p.extension()
                .map(|e| e.eq_ignore_ascii_case("sng"))
                .unwrap_or(false)
            {
                let data = std::fs::read(p)?;
                if sng::is_packed_sng(&data) {
                    let plain = sng::decrypt_chart(&data, keys, a.platform)?;
                    let mut target = p.clone().into_os_string();
                    target.push(".plain");
                    std::fs::write(PathBuf::from(target), plain)?;
                    unpacked += 1;
                }
            }
        }
    }
    let extra = if unpacked > 0 {
        format!("; unpacked {unpacked} SNG charts (*.sng.plain)")
    } else {
        String::new()
    };
    println!("Extracted {} files to {}{extra}", written.len(), out.display());
    Ok(())
}

fn load(
    keys: &Keys,
    file: &Path,
    arr: Option<&str>,
    mastery: f64,
) -> anyhow::Result<qrs_formats::Arrangement> {
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if matches!(ext.as_str(), "psarc" | "feedpak" | "sloppak") || file.is_dir() {
        return Ok(Package::open(file, keys, None)?.load(arr, mastery)?);
    }
    Ok(qrs_formats::load_arrangement(file, arr, keys)?)
}

fn run(cli: Cli) -> anyhow::Result<()> {
    if let Cmd::Sums { files, output, sign } = &cli.command {
        return cmd_sums(files, output.as_deref(), sign.as_deref());
    }
    if let Cmd::ReleaseKey { action, file } = &cli.command {
        return cmd_release_key(action, file);
    }
    if let Cmd::Keys {
        find,
        save,
        check,
        files,
    } = &cli.command
    {
        if *check {
            return check_keys(cli.keys.as_deref());
        }
        return cmd_keys(cli.keys.as_deref(), *find || !files.is_empty(), *save, files);
    }
    let mut keys = keys(cli.keys.as_deref())?;
    if matches!(cli.command, Cmd::ConvertFolder { .. }) && !keys.can_read_psarc() {
        // (no keys yet: look for them in the RS tools installed here, and keep them for next time)
        keys = find_keys_for_convert(keys);
        if !keys.can_read_psarc() {
            anyhow::bail!("{NO_KEYS}");
        }
    }
    match cli.command {
        Cmd::Info { file, files } => cmd_info(&keys, &file, files),
        Cmd::Feedpak {
            file,
            output,
            song_key,
            dir,
        } => cmd_feedpak(&keys, &file, output, song_key.as_deref(), dir),
        Cmd::ConvertFolder { from, to, dir, force } => cmd_convert_folder(&keys, &from, &to, dir, force),
        Cmd::Extract {
            file,
            out_dir,
            pattern,
            unpack_sng,
        } => cmd_extract(&keys, &file, &out_dir, pattern.as_deref(), unpack_sng),
        Cmd::Tab {
            file,
            arr,
            output,
            width,
            resolution,
            mastery,
        } => {
            let a = load(&keys, &file, arr.as_deref(), mastery)?;
            write_out(&ascii_tab::render(&a, width, resolution, true), output.as_deref())
        }
        Cmd::Json {
            file,
            arr,
            output,
            indent,
            mastery,
        } => {
            let a = load(&keys, &file, arr.as_deref(), mastery)?;
            let v = a.to_json();
            let text = match indent {
                Some(n) => {
                    let mut buf = Vec::new();
                    let ind = " ".repeat(n);
                    let fmt = serde_json::ser::PrettyFormatter::with_indent(ind.as_bytes());
                    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
                    serde::Serialize::serialize(&v, &mut ser)?;
                    String::from_utf8(buf)?
                }
                None => serde_json::to_string(&v)?,
            };
            write_out(&(text + "\n"), output.as_deref())
        }
        Cmd::Cover {
            file,
            output,
            size,
            song_key,
        } => {
            let mut pkg = Package::open(&file, &keys, song_key.as_deref())?;
            let img = qrs_library::art::cover(&mut pkg, size)
                .ok_or_else(|| anyhow::anyhow!("no album art in this song"))?;
            img.save(&output)?;
            eprintln!("Wrote {}", output.display());
            Ok(())
        }
        Cmd::Audio {
            file,
            output,
            preview,
            song_key,
        } => {
            let mut pkg = Package::open(&file, &keys, song_key.as_deref())?;
            let enc = qrs_formats::song_audio::song_audio(&mut pkg, preview)?
                .ok_or_else(|| anyhow::anyhow!("this song has no preview clip"))?;
            let ext = output
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if ext == "wav" {
                let pcm = qrs_audio::decode::decode(&enc)?;
                let samples: Vec<i16> = pcm
                    .samples
                    .iter()
                    .map(|&s| qrs_audio::decode::f32_to_i16(s))
                    .collect();
                qrs_audio::decode::write_wav_i16(&output, pcm.rate, pcm.channels, &samples)?;
                eprintln!(
                    "Wrote {} ({} Hz, {} ch, {:.1} s) from {}",
                    output.display(),
                    pcm.rate,
                    pcm.channels,
                    pcm.duration(),
                    enc.origin
                );
            } else {
                std::fs::write(&output, &enc.data)?;
                eprintln!(
                    "Wrote {} ({}, {} bytes) from {}",
                    output.display(),
                    enc.codec.ext(),
                    enc.data.len(),
                    enc.origin
                );
            }
            Ok(())
        }
        Cmd::Devices(args) => audio_cmds::devices(args),
        Cmd::Play(args) => audio_cmds::play(&keys, args),
        Cmd::Library(args) => library_cmd::run(&keys, args),
        #[cfg(feature = "lessons")]
        Cmd::Lessons(c) => lessons_cmd::run(&keys, c),
        #[cfg(feature = "dev")]
        Cmd::Board(args) => board_cmd::run(&keys, args),
        Cmd::Nam(args) => nam_cmd::run(args),
        Cmd::Jam(args) => jam_cmd::run(args),
        Cmd::Synth(args) => {
            let arr = load(&keys, &args.file, args.arr.as_deref(), args.mastery)?;
            audio_cmds::synth(&arr, args)
        }
        Cmd::Sections(args) => {
            let arr = load(&keys, &args.file, args.arr.as_deref(), args.mastery)?;
            sections_cmd::run(&arr, args)
        }
        Cmd::Take(args) => {
            let arr = load(&keys, &args.song, args.arr.as_deref(), 1.0)?;
            take_cmd::take(arr, args)
        }
        Cmd::TakeCheck(args) => {
            let arr = load(&keys, &args.song, args.arr.as_deref(), args.mastery)?;
            take_cmd::check(arr, args)
        }
        Cmd::Transcribe(args) => take_cmd::transcribe(args),
        #[cfg(feature = "dev")]
        Cmd::Chords(args) => {
            let song = match &args.song {
                Some(f) => Some(load(&keys, f, args.arr.as_deref(), 1.0)?),
                None => None,
            };
            chords_cmd::run_bench(song, &args)
        }
        #[cfg(feature = "dev")]
        Cmd::Corpus(cmd) => corpus_cmd::run(cmd),
        #[cfg(feature = "dev")]
        Cmd::Chordname(args) => chordname_cmd::run(&args),
        Cmd::VerifyLibrary(args) => verify::run(&keys, args),
        Cmd::Sums { .. } | Cmd::Keys { .. } | Cmd::ReleaseKey { .. } => Ok(()), // (done before the keys are read: a release machine has none)
    }
}

fn cmd_feedpak(
    keys: &Keys,
    file: &Path,
    output: Option<PathBuf>,
    song_key: Option<&str>,
    dir: bool,
) -> anyhow::Result<()> {
    use qrs_library::feedpak_export;
    // the current folder, not next to the source (which would put it in RS's dlc folder)
    let out = output.unwrap_or_else(|| feedpak_export::default_out(file, keys, song_key));
    let converter = format!("quickRS {}", env!("CARGO_PKG_VERSION"));
    let r = feedpak_export::export(file, keys, &out, song_key, dir, &converter)?;
    println!(
        "{} - {}: parts {}; audio {}; {:.1}s -> {}",
        r.artist,
        r.title,
        r.parts.join(", "),
        r.audio,
        r.seconds,
        out.display()
    );
    for w in &r.warnings {
        println!("  warning: {w}");
    }
    Ok(())
}

fn cmd_convert_folder(keys: &Keys, from: &Path, to: &Path, dir: bool, force: bool) -> anyhow::Result<()> {
    use qrs_library::feedpak_export::folder::{Event, convert_folder};
    let total = std::sync::atomic::AtomicUsize::new(0);
    let stop = std::sync::atomic::AtomicBool::new(false);
    let on = |e: Event| {
        let n = total.load(std::sync::atomic::Ordering::Relaxed);
        match e {
            Event::Found(k) => {
                total.store(k, std::sync::atomic::Ordering::Relaxed);
                println!(
                    "{k} psarc files under {}; feedpaks go to {}",
                    from.display(),
                    to.display()
                );
            }
            Event::Made(i, name) => println!("[{i}/{n}] {name}"),
            Event::Updated(i, name) => println!("[{i}/{n}] {name} (updated from an older converter)"),
            Event::Skipped(..) => {}
            Event::Failed(i, name, why) => println!("[{i}/{n}] {name}: FAILED ({why})"),
        }
    };
    let s = convert_folder(keys, from, to, dir, force, &stop, &on).map_err(anyhow::Error::msg)?;
    println!(
        "done: {} converted, {} updated, {} already there, {} failed",
        s.made, s.updated, s.skipped, s.failed
    );
    // (a script can tell: songs that failed make the exit code an error, as verify-library's problems do; P54.41)
    if s.failed > 0 {
        anyhow::bail!("{} song(s) couldn't be converted (listed above)", s.failed);
    }
    Ok(())
}

fn main() -> ExitCode {
    // (the ASIO helper, run by this program itself, exits here; issue #1, D186)
    qrs_audio::backend::asio_helper();
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// SHA256SUMS.txt for a release (the format `qrs-app`'s update.rs `parse_sums` reads).
fn cmd_sums(files: &[PathBuf], output: Option<&Path>, sign: Option<&Path>) -> anyhow::Result<()> {
    use sha2::{Digest, Sha256};
    let mut text = String::new();
    for f in files {
        let bytes = std::fs::read(f).map_err(|e| anyhow::anyhow!("{}: {e}", f.display()))?;
        let hex: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        text.push_str(&format!(
            "{hex}  {name}
"
        ));
    }
    let out = match output {
        Some(p) if p == Path::new("-") => {
            print!("{text}");
            return Ok(());
        }
        Some(p) => p.to_path_buf(),
        None => files[0].parent().unwrap_or(Path::new(".")).join("SHA256SUMS.txt"),
    };
    std::fs::write(&out, &text)?;
    println!("wrote {} ({} files)", out.display(), files.len());
    if let Some(key) = sign {
        let pkcs8 = std::fs::read(key).map_err(|e| anyhow::anyhow!("{}: {e}", key.display()))?;
        let pair = ring::signature::Ed25519KeyPair::from_pkcs8(&pkcs8)
            .map_err(|_| anyhow::anyhow!("{} isn't a key `release-key new` made", key.display()))?;
        let sig: String = pair
            .sign(text.as_bytes())
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let mut sig_path = out.as_os_str().to_owned();
        sig_path.push(".sig");
        std::fs::write(
            &sig_path,
            format!(
                "{sig}
"
            ),
        )?;
        println!("signed: {}", Path::new(&sig_path).display());
    }
    Ok(())
}

/// The release-signing key (D411): a new Ed25519 key in a PKCS#8 file, its public half printed for
/// QUICKRS_UPDATE_PUBKEY.
fn cmd_release_key(action: &str, file: &Path) -> anyhow::Result<()> {
    use ring::signature::KeyPair as _;
    anyhow::ensure!(
        action == "new",
        "release-key: only \"new\" (release-key new FILE)"
    );
    anyhow::ensure!(
        !file.exists(),
        "{} is there already: not overwritten",
        file.display()
    );
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 =
        ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| anyhow::anyhow!("no key made"))?;
    let pair = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| anyhow::anyhow!("bad key"))?;
    std::fs::write(file, pkcs8.as_ref())?;
    let public: String = pair
        .public_key()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    println!("wrote {} (private: keep it out of every repo)", file.display());
    println!("QUICKRS_UPDATE_PUBKEY={public}");
    Ok(())
}
