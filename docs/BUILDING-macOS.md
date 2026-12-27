# Building quickRS on a Mac

quickRS is open source (MIT). The source is at <https://github.com/arpan2711/quickRS-player>; each release page
also has it as *Source code (zip / tar.gz)*. This builds a universal `quickRS.app` for Apple silicon and Intel, macOS
11 or later, the way the releases are built. The newest Mac release is
[0.6.0](https://github.com/arpan2711/quickRS-player/releases/tag/v0.6.0); `main` is ahead of it, and what's new there has had little
testing on a Mac yet.

## What you need (once)

```sh
xcode-select --install                       # Apple's Command Line Tools: compiler, libclang, codesign, lipo
curl https://sh.rustup.rs -sSf | sh          # Rust; then open a new Terminal window
rustup target add aarch64-apple-darwin x86_64-apple-darwin
```

Full Xcode works too, but isn't needed. The repo's `rust-toolchain.toml` pins the Rust version (1.99.0; 1.95 is the oldest that builds) and
installs rustfmt and clippy. Nothing from Homebrew is required.

## Get the source

```sh
git clone https://github.com/arpan2711/quickRS-player.git
cd quickRS-player
```

## Try it (your Mac's own architecture, quick)

```sh
export LIBCLANG_PATH="$(xcode-select -p)/usr/lib"    # bindgen (the time stretcher's C++ binding) needs libclang
# with full Xcode it's in the toolchain instead:
#   export LIBCLANG_PATH="$(xcode-select -p)/Toolchains/XcodeDefault.xctoolchain/usr/lib"
cargo test --workspace                                # all the tests; a few minutes the first time
cargo run --release -p qrs-app                        # starts quickRS
```

`cargo run --release -p qrs-cli -- --help` shows the command-line tools (`devices` lists your audio inputs).

A bare binary run from Terminal borrows Terminal's microphone permission; the bundled app below asks for its own.

## Build the release (universal app, zip, dmg)

```sh
tools/mac/bundle.sh
```

It finds libclang by itself, builds both architectures, joins them with `lipo`, and makes in `dist/mac/`:

| File | What it is |
|---|---|
| `quickRS.app` | the app (the converter is in it: Settings > Library); `quickrs-cli` is inside `Contents/MacOS` |
| `quickRS-<ver>-macos-universal.zip` | the app zipped (the name the in-app updater looks for) |
| `quickRS-<ver>-macos-universal.dmg` | the same app, to drag into Applications (`NO_DMG=1` skips it) |
| `SHA256SUMS.txt` | checksums of the zip and the dmg |

It takes about 4 minutes on an M-series MacBook Air after the first build. `MACOSX_DEPLOYMENT_TARGET`
(default `11.0`) sets the oldest macOS supported.

The app is signed ad hoc (`codesign -s -`): fine on the Mac that built it. A copy downloaded from elsewhere is
quarantined, so its first open goes through System Settings > Privacy & Security > *Open Anyway* (see
[INSTALL](INSTALL.md#macos)). Notarizing needs a paid Apple developer account and isn't done.

## Install your build

```sh
ditto dist/mac/quickRS.app /Applications/quickRS.app
open /Applications/quickRS.app
```

Allow the microphone when asked: macOS needs it for any audio input, interfaces included. Each ad-hoc build is a
new app to macOS's privacy settings; if a rebuilt app hears nothing, reset its permission and open it again:

```sh
tccutil reset Microphone io.github.arpan2711.quickrs
```

Settings and keys are in `~/Library/Application Support/quickRS/`. Rename that folder to start as new, with the
first-time setup.

## Automatic builds

`.github/workflows/release-mac.yml` does the same on GitHub's macOS runner, started by hand: it runs the tests and
`tools/mac/bundle.sh`, and given a tag, attaches the zip and dmg to that tag's release and adds their lines to the
release's `SHA256SUMS.txt`.

## Troubleshooting

- **`libclang.dylib not found`**: install the Command Line Tools (`xcode-select --install`), or set
  `LIBCLANG_PATH` to a folder holding `libclang.dylib`.
- **`can't find crate for std` for `x86_64-apple-darwin`**: `rustup target add x86_64-apple-darwin`.
- **The guitar is silent**: the microphone permission (above), then Settings (F2) > Sound.
