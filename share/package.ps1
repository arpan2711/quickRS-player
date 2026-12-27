# Builds the version to share (GitHub release, Reddit) and zips it: dist\quickRS-<version>-windows-x64.zip (next to
# this script). The source is the repo this script sits in (the public repo keeps it in share\), else the private
# repo next to this folder (..\quickRS-rust: this folder is quickRS-public, the release kit kept outside it).
# It differs from tools\package.ps1 (the owner's own zip) in these ways:
#   - no default features: no Lessons, no brand names, and quickrs-cli without its developer commands (`dev`, D202);
#   - there are no keys, only keys.example.json;
#   - (as the owner's zip) the psarc-to-feedpak converter is a page of quickrs.exe (quickRS-rust P54.31, D502): no
#     Converter exe and no "Convert songs.bat" any more; `quickrs-cli convert-folder` is the console's way;
#   - it writes dist\SHA256SUMS.txt beside the zip, which the in-app updater checks downloads against.
# The zip's README.txt is written from README.template.txt with this version in it (never kept as a file here).
# It builds with the `dist` profile (fat LTO, ../quickRS-rust D212) into target\share\dist, so the owner's own target\release build is left alone (and can stay running).
# Run from anywhere: powershell -ExecutionPolicy Bypass -File package.ps1
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$root = Split-Path -Parent $here
if (-not (Test-Path (Join-Path $root 'Cargo.toml'))) {
    # the kit kept beside the private repo
    $root = Join-Path (Split-Path -Parent $here) 'quickRS-rust'
    if (-not (Test-Path (Join-Path $root 'Cargo.toml'))) { throw "no quickRS source found (looked in $root)" }
}
Push-Location $root
$flagsWas = $env:CARGO_ENCODED_RUSTFLAGS
try {
    # no user folder in the shared programs (quickRS-rust D1007: every Windows zip up to 0.6.1 named the builder's)
    . (Join-Path $root 'tools\remap.ps1')
    if (-not $env:QUICKRS_UPDATE_PUBKEY) {
        Write-Warning "QUICKRS_UPDATE_PUBKEY is not set: this build will install updates WITHOUT checking a signature."
    }
    # (no default features: no brand names, D58, and no screenshot / test harness, the `shots` feature, D445)
    cargo build --profile dist --target-dir target\share -p qrs-app --no-default-features --features qrs-app/nam -p qrs-cli
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    $bin = Join-Path $root 'target\share\dist'
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    $name = "quickRS-$version"
    $dist = if ((Split-Path -Leaf $here) -eq 'share') { Join-Path $root 'dist\share' } else { Join-Path $here 'dist' }
    $out  = Join-Path $dist $name
    if (Test-Path $out) { Remove-Item -Recurse -Force $out }
    New-Item -ItemType Directory -Force (Join-Path $out 'licences') | Out-Null
    Copy-Item (Join-Path $bin 'quickrs.exe'), (Join-Path $bin 'quickrs-cli.exe') $out
    Copy-Item (Join-Path $here 'keys.example.json'), (Join-Path $here 'make_shortcut.ps1') $out
    # README.txt is made here from README.template.txt, its one source (quickRS-rust D331): the version filled in, so
    # it can't name an old one; words from older versions' menus refuse to zip.
    $readme = (Get-Content -Raw -Encoding UTF8 (Join-Path $here 'README.template.txt'))
    $title = "quickRS $version"
    $readme = $readme.Replace('{{VERSION}}', $version).Replace('{{RULE}}', ('=' * $title.Length))
    if ($readme -match '\{\{') { throw "README.template.txt has a placeholder package.ps1 doesn't fill" }
    foreach ($old in 'Directories', 'Settings (F2) > Updates', 'Audio input / output', 'ROCKSMITH KEYS', 'Ctrl+drag', 'Ctrl-drag', 'quickRS Converter.exe', 'Convert songs.bat') {
        if ($readme.Contains($old)) { throw "README.template.txt still says '$old' (an older version's words)" }
    }
    [IO.File]::WriteAllText((Join-Path $out 'README.txt'), ($readme -replace "`r?`n", "`r`n"), (New-Object Text.UTF8Encoding $false))
    Copy-Item LICENSE (Join-Path $out 'licences\quickRS.txt')
    Copy-Item assets\fonts\OFL.txt (Join-Path $out 'licences\Manrope-OFL.txt')
    Copy-Item assets\fonts\Bravura-OFL.txt (Join-Path $out 'licences\Bravura-OFL.txt')
    Copy-Item assets\fonts\pedal-fonts-OFL.txt (Join-Path $out 'licences\pedal-fonts-OFL.txt')
    Copy-Item assets\fonts\room-fonts-OFL.txt (Join-Path $out 'licences\room-fonts-OFL.txt')
    Copy-Item assets\wem\LICENSE-ww2ogg.txt (Join-Path $out 'licences\ww2ogg.txt')
    # the Rust crates' licences (both programs, this build's features; quickRS-rust D906)
    python tools\third_party.py --target x86_64-pc-windows-msvc --features qrs-app/nam --out (Join-Path $out 'licences\THIRD-PARTY-NOTICES.txt')
    if ($LASTEXITCODE -ne 0) { throw "third_party.py failed" }
    # nothing private: no keys, no songs
    foreach ($bad in 'keys.json', 'assets', 'config.json', 'userdata.json') {
        if (Test-Path (Join-Path $out $bad)) { throw "$bad must not be in the shared zip" }
    }
    # and no NUX QuickTone text in the programs (the MG-300 support left the source in P54.3; kept as a check)
    foreach ($exe in Get-ChildItem $out -Filter *.exe) {
        if (Select-String -Path $exe.FullName -Pattern 'QuickTone|BASSGUY' -SimpleMatch -Quiet) { throw "$($exe.Name) has the NUX code in it" }
    }
    $zip = Join-Path $dist "$name-windows-x64.zip"
    if (Test-Path $zip) { Remove-Item -Force $zip }
    # the files at the zip's top (quickRS-rust P54.39d, D613): Extract All makes one folder with quickrs.exe in it,
    # not a folder in a folder; the in-app updater takes either shape (update.rs `staged_root`, since 0.2.0)
    Compress-Archive -Path (Join-Path $out '*') -DestinationPath $zip
    $mb = [math]::Round((Get-Item $zip).Length / 1MB, 1)
    Write-Host "Made $zip ($mb MB)"
    # SHA256SUMS.txt for the updater (D36 in ../quickRS-rust): this zip's line replaces its old one; lines for other
    # zips (the Mac one, added by the public repo's release-mac workflow) are kept.
    $sums = Join-Path $dist 'SHA256SUMS.txt'
    $out_sums = @(& (Join-Path $bin 'quickrs-cli.exe') sums $zip -o -)
    if ($LASTEXITCODE -ne 0 -or $out_sums.Count -lt 1) { throw "quickrs-cli sums failed" }
    $line = $out_sums[0]
    $keep = @()
    if (Test-Path $sums) { $keep = @(Get-Content $sums | Where-Object { $_ -and -not $_.EndsWith("  $name-windows-x64.zip") }) }
    [IO.File]::WriteAllLines($sums, [string[]]($keep + $line))
    Write-Host "Wrote $sums"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $flagsWas
    Pop-Location
}
