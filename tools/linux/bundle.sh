#!/usr/bin/env bash
# Builds quickRS for Linux (x86_64) and packs it as a release (P28.4):
#   dist/linux/quickRS-<ver>-linux-x86_64.AppImage   one file: make it executable and run it. `<it> cli ...` runs
#                                                    quickrs-cli (the converter is a page of quickRS, P54.31)
#   dist/linux/quickRS-<ver>-linux-x86_64.tar.gz     the same programs in a folder `quickRS-<ver>/` (no FUSE needed)
#   dist/linux/SHA256SUMS.txt                        `<sha256>  <file>` for both
# Build it on the oldest Linux it should run on: the programs need the glibc they were built against or newer
# (Ubuntu 22.04: glibc 2.35, so Ubuntu 22.04+, Mint 21+, Debian 12, Fedora 36+, current Arch). Needs Rust (rustup),
# build-essential, pkg-config, libasound2-dev, clang/libclang-dev, curl and file. The AppImage is made by
# appimagetool (downloaded once into target/, pinned); with no FUSE it runs extracted (APPIMAGE_EXTRACT_AND_RUN).
#
#   tools/linux/bundle.sh                 the public build (no default features: no Lessons, no dev commands, no
#                                         brand names), with NAM captures and TONE3000 as the Windows and Mac builds
#                                         have (P54.43, D671; after mikebyte00's public PR #17)
#   FEATURES= tools/linux/bundle.sh       without NAM;  FEATURES="qrs-app/nam qrs-app/shots": with the screenshot /
#                                         drive harness (a test build only)
#   LABEL=preview1 tools/linux/bundle.sh  the files named quickRS-preview1-linux-x86_64.* (a test build between
#                                         releases; the app still says its Cargo version)
set -euo pipefail
cd "$(dirname "$0")/../.."
root="$(pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
. tools/remap.sh

# signalsmith-stretch's bindgen needs libclang (the private repo's .cargo/config.toml names the Windows one; an
# environment variable wins over it)
if [ -z "${LIBCLANG_PATH:-}" ] || [ ! -d "$LIBCLANG_PATH" ]; then
    lib="$(ls /usr/lib/llvm-*/lib/libclang.so* /usr/lib64/libclang.so* /usr/lib/libclang.so* 2>/dev/null | head -1 || true)"
    [ -n "$lib" ] || { echo "libclang not found: install libclang-dev (or clang-devel)" >&2; exit 1; }
    LIBCLANG_PATH="$(dirname "$lib")"
fi
export LIBCLANG_PATH

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ -n "$version" ] || { echo "no version in Cargo.toml" >&2; exit 1; }
glibc=$(ldd --version 2>&1 | sed -n '1s/.* //p')
features="${FEATURES-qrs-app/nam}"
echo "quickRS $version for Linux x86_64 (features: ${features:-none}, glibc $glibc)"
if [ -z "${QUICKRS_UPDATE_PUBKEY:-}" ]; then
    echo "WARNING: QUICKRS_UPDATE_PUBKEY is not set: this build will install updates WITHOUT checking a signature." >&2
fi

bins=(quickrs quickrs-cli)
cargo build --profile dist -p qrs-app -p qrs-cli --no-default-features ${features:+--features "$features"}

out=dist/linux
rm -rf "$out"
mkdir -p "$out"

# the AppDir: the programs, the desktop entry and icon, and AppRun (which picks the program)
app="$out/quickRS.AppDir"
mkdir -p "$app/usr/bin" "$app/usr/share/applications" "$app/usr/share/icons/hicolor/256x256/apps"
for b in "${bins[@]}"; do
    install -m 755 "target/dist/$b" "$app/usr/bin/$b"
    strip "$app/usr/bin/$b" 2>/dev/null || true
done
# the licences (quickRS's, the compiled-in fonts' and ww2ogg's, and the Rust crates')
lic="$app/usr/share/doc/quickrs/licences"
mkdir -p "$lic"
cp LICENSE "$lic/quickRS.txt"
cp assets/fonts/OFL.txt "$lic/Manrope-OFL.txt"
cp assets/fonts/Bravura-OFL.txt "$lic/Bravura-OFL.txt"
cp assets/fonts/pedal-fonts-OFL.txt "$lic/pedal-fonts-OFL.txt"
cp assets/fonts/room-fonts-OFL.txt "$lic/room-fonts-OFL.txt"
cp assets/wem/LICENSE-ww2ogg.txt "$lic/ww2ogg.txt"
python3 tools/third_party.py --target x86_64-unknown-linux-gnu --features "$features" \
    --out "$lic/THIRD-PARTY-NOTICES.txt"
cat > "$app/quickrs.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=quickRS
GenericName=Guitar practice player
Comment=Play your own RS2014 songs with your real guitar
Exec=quickrs %f
Icon=quickrs
Terminal=false
Categories=AudioVideo;Audio;Music;
Keywords=guitar;bass;rocksmith;tab;practice;
StartupWMClass=quickrs
X-AppImage-Version=$version
EOF
cp "$app/quickrs.desktop" "$app/usr/share/applications/quickrs.desktop"
# 256 px, the window's own icon (made by tools/make_icon.py)
cp assets/icons/rsplay-256.png "$app/quickrs.png"
cp "$app/quickrs.png" "$app/usr/share/icons/hicolor/256x256/apps/quickrs.png"
ln -sf quickrs.png "$app/.DirIcon"
cat > "$app/AppRun" <<'EOF'
#!/bin/sh
# quickRS's AppImage: `quickRS.AppImage` opens quickRS; `quickRS.AppImage cli ...` runs quickrs-cli (devices,
# play, convert-folder...). The song converter is in quickRS: Settings > Library.
here="$(dirname "$(readlink -f "$0")")"
case "${1:-}" in
    cli) shift; exec "$here/usr/bin/quickrs-cli" "$@" ;;
    *) exec "$here/usr/bin/quickrs" "$@" ;;
esac
EOF
chmod 755 "$app/AppRun"
command -v desktop-file-validate >/dev/null && desktop-file-validate "$app/quickrs.desktop"

# appimagetool, pinned (1.9.1, 2025-11-18)
tool=target/appimagetool-1.9.1-x86_64.AppImage
if [ ! -x "$tool" ]; then
    curl -fsSL -o "$tool" https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
    chmod 755 "$tool"
fi
name="${LABEL:-$version}"
image="quickRS-$name-linux-x86_64.AppImage"
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$tool" --no-appstream "$app" "$out/$image"

# the same programs as a plain folder, for a system without FUSE (and to look inside)
tarname="quickRS-$name-linux-x86_64.tar.gz"
stage="$out/quickRS-$name"
mkdir -p "$stage"
cp "$app"/usr/bin/* "$stage/"
cp "$app/quickrs.desktop" "$app/quickrs.png" "$stage/"
cp tools/linux/README-linux.txt "$stage/README.txt"
cp -r "$app/usr/share/doc/quickrs/licences" "$stage/licences"
tar -C "$out" -czf "$out/$tarname" "quickRS-$name"
rm -rf "$stage" "$app"

(cd "$out" && sha256sum "$image" "$tarname" > SHA256SUMS.txt && cat SHA256SUMS.txt)
for b in "${bins[@]}"; do
    echo "$b needs glibc $(objdump -T "target/dist/$b" | grep -oE 'GLIBC_[0-9.]+' | sort -V | tail -1 | cut -d_ -f2)"
done
echo "done: $root/$out"
