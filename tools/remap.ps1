# Dot-sourced by the packaging scripts: sets rustc's --remap-path-prefix for the shared builds, so no user folder is
# in a shipped exe (panic texts name the source file). Run with $root set to the repo. The folders are found at run
# time. Only the packaging builds use it: ordinary dev builds keep their flags, so nothing of theirs rebuilds.
$flags = @()
if ($env:CARGO_ENCODED_RUSTFLAGS) { $flags += $env:CARGO_ENCODED_RUSTFLAGS -split [char]0x1f }
elseif ($env:RUSTFLAGS) { $flags += $env:RUSTFLAGS -split ' ' | Where-Object { $_ } }
# (rustc takes the last prefix that matches: the home folder first, the ones inside it after)
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$flags += "--remap-path-prefix=$($env:USERPROFILE)=~"
$flags += "--remap-path-prefix=$cargoHome=cargo"
$flags += "--remap-path-prefix=$root=quickrs"
if ($env:CARGO_TARGET_DIR) { $flags += "--remap-path-prefix=$($env:CARGO_TARGET_DIR)=target" }
# (joined by 0x1f, so a space in a folder's name doesn't split a flag)
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
