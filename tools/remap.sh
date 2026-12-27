# Sourced by the Mac and Linux packaging scripts: rustc's --remap-path-prefix (and the C++ compiler's
# -ffile-prefix-map) for the shared builds, so no user folder is in a shipped program. $root is the repo. The folders
# are found at run time; ordinary dev builds keep their flags.
remap_flags=()
if [ -n "${CARGO_ENCODED_RUSTFLAGS:-}" ]; then
    IFS=$'\x1f' read -r -a remap_flags <<<"$CARGO_ENCODED_RUSTFLAGS"
elif [ -n "${RUSTFLAGS:-}" ]; then
    read -r -a remap_flags <<<"$RUSTFLAGS"
fi
# (rustc takes the last prefix that matches: the home folder first, the ones inside it after)
remap_flags+=("--remap-path-prefix=$HOME=~" "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"
    "--remap-path-prefix=$root=quickrs")
[ -z "${CARGO_TARGET_DIR:-}" ] || remap_flags+=("--remap-path-prefix=$CARGO_TARGET_DIR=target")
CARGO_ENCODED_RUSTFLAGS="$(printf '%s\x1f' "${remap_flags[@]}")"
export CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS%$'\x1f'}"
# (the C++ in signalsmith-stretch: __FILE__ in its asserts; a home folder with a space is left as it is)
case "$HOME" in *' '*) ;; *) export CXXFLAGS="${CXXFLAGS:-} -ffile-prefix-map=$HOME=~" CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=~" ;; esac
