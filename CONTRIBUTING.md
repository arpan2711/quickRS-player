Contributing to quickRS
=======================

Thanks for helping. Bug reports, ideas and pull requests are all welcome.

How this repository works
-------------------------

quickRS is developed in a private repository, and this public one is exported from it: the source here is
the same code as the release (minus private development notes and a few tools that need software that isn't
public). What that means for you:

* Pull requests are reviewed here. A merged change is brought into the private repository, sometimes with
  fixes from the review, and comes back here with the next export.
* An export replaces `crates/`, `assets/`, `tools/`, `share/`, `.github/`, `docs/` and `screenshots/` as a
  whole, so please keep each pull request small and focused, and rebase on the latest `main` before asking
  for a review.
* The owner aims to reply to every pull request and issue within 7 days, and to decide on a pull request
  within 30.

Building on Windows
-------------------

You need, once:

1. Rust: `winget install Rustlang.Rustup` (or https://rustup.rs). The repository's `rust-toolchain.toml`
   picks the exact Rust version, with rustfmt and clippy, the first time you build.
2. The Visual Studio Build Tools with "Desktop development with C++" (the MSVC compiler and the Windows SDK):
   https://visualstudio.microsoft.com/visual-cpp-build-tools/
3. LLVM, for libclang (the ASIO bindings and the time-stretcher need it): `winget install LLVM.LLVM`. The build
   finds it in `C:\Program Files\LLVM` (or Visual Studio's own LLVM) by itself. Only if LLVM is somewhere else,
   tell the build where `libclang.dll` is:

   ```
   $env:LIBCLANG_PATH = "D:\LLVM\bin"        # PowerShell
   set LIBCLANG_PATH=D:\LLVM\bin              # cmd
   ```

The first build downloads the ASIO SDK from steinberg.net into `%TEMP%\asio_sdk`, so it needs the internet.
If that folder is incomplete, the build notices and downloads it again.

Then:

```
cargo build --release -p qrs-app -p qrs-cli
cargo test --workspace
```

The first build takes about 5-10 minutes. The programs are in `target\release`: `quickrs.exe` (the player),
`quickrs-cli.exe` (song info, tabs, conversion, devices, take checks); the psarc-to-feedpak converter is a part
of quickrs.exe (Settings > Library). The release zip is made with `share\package.ps1`.

**Run your build on its own data.** A build started as it is uses your real quickRS data folder
(`%APPDATA%\quickRS\data`: settings, scores, keys). Point it at a scratch folder instead:

```
$env:QUICKRS_DATA = "C:\scratch\quickRS-dev"
.\target\release\quickrs.exe
```

`quickrs --screenshots OUT --size 1440x900` renders every screen to PNG files (with `QUICKRS_DATA` set to a
scratch folder), which is handy for checking a change to the look. It needs a build with the `shots` feature:
`cargo build --release -p qrs-app --features shots`.

Building on Mac or Linux
------------------------

* macOS: [docs/BUILDING-macOS.md](docs/BUILDING-macOS.md) (`bash tools/mac/bundle.sh`).
* Linux: `tools/linux/bundle.sh` lists the packages it needs at its top (build-essential, pkg-config,
  libasound2-dev, clang / libclang-dev, ...) and builds an AppImage and a .tar.gz; `cargo build` and
  `cargo test` work as on the other systems. Build a release on the oldest distribution it should run on
  (Ubuntu 22.04: glibc 2.35). The Linux release is new: reports from real machines are especially welcome.

Before you open a pull request
------------------------------

Every pull request runs the same three checks on GitHub's Windows machines (`.github/workflows/ci.yml`); run
them first:

```
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

* Add a test for what you change where it can be tested: formats and analysis especially. Tests use
  synthetic songs made in the test code, never real ones.
* Say in the pull request what you changed and how you checked it. For a change you can see, add a
  before / after screenshot (made with a test song or a feedpak of your own, not a commercial song's art).
* Nothing on the audio thread may allocate, lock or do file I/O (that code lives in
  `crates/qrs-audio/src/rt/`).
* `config.json` and `userdata.json` keep their shapes, so people's settings, favourites and scores carry over.

Never commit
------------

* Song files or anything taken from them: `.psarc`, `.feedpak` of real songs, `.wem`, `.sng`, charts,
  decoded audio, album art, lyrics. They are copyrighted.
* The RS decryption keys (`keys.json`, or the keys written anywhere in code, tests or issues).
* Your own `config.json` or `userdata.json`.

`.gitignore` covers the usual file names, but please check `git status` before you commit.

Licence
-------

quickRS is MIT licensed. By opening a pull request you agree that your change is released under the same
licence.
