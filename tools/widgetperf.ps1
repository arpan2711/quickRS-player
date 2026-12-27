# The note widget's cost (P57.4, the 2026-12-17 audit's run.ps1 kept): one run of quickRS in drive mode, the widget
# off-screen (never over the owner's screen), null audio (drive mode plays its stand-in guitar), scratch data copied
# from ../quickRS-testlib/data. Prints the process's CPU (percent of one core) and the main window's frames a second
# (QUICKRS_FRAMES=all's log). Example, Home then a song open:
#   powershell -File tools\widgetperf.ps1 -Exe target\release\quickrs.exe -Name home-on -Widget on
#   powershell -File tools\widgetperf.ps1 -Exe target\release\quickrs.exe -Name song-on -Widget on -Cmds "click 980 477;wait 4000"
# Wait while the owner is in a game; work goes to -Work (default Y:\qrs-build\widgetperf, off C:).
param([string]$Exe, [string]$Name, [string]$In = "null:sine", [string]$Widget = "off", [string]$View = "neck", [int]$Warm = 15, [int]$Secs = 30, [string]$Cmds = "", [string]$Work = "Y:\qrs-build\widgetperf")
$ErrorActionPreference = "Stop"
$W = $Work
if (-not (Test-Path "$W\base")) {
  New-Item -ItemType Directory -Force "$W\base" | Out-Null
  Copy-Item -Recurse "$PSScriptRoot\..\..\quickRS-testlib\data\*" "$W\base\"
}
$D = "$W\run-$Name"
if (Test-Path $D) { Remove-Item -Recurse -Force $D }
New-Item -ItemType Directory -Force "$D\data", "$D\drive" | Out-Null
Copy-Item -Recurse "$W\base\*" "$D\data\"
New-Item -ItemType Directory -Force "$D\data\.quickrs-cache" | Out-Null
Set-Content -Encoding ascii "$D\data\.quickrs-cache\note_widget.json" "[-30000, 400]"
$c = Get-Content -Raw "$D\data\config.json" | ConvertFrom-Json
$on = ($Widget -eq "on")
$more = ($View -eq "all")
$c | Add-Member -Force note_widget $on
$c | Add-Member -Force note_widget_kept $true
$c | Add-Member -Force note_widget_hint $true
$c | Add-Member -Force note_widget_more $more
$c | Add-Member -Force note_widget_view $View
$c | Add-Member -Force note_widget_heat $more
$audio = @{ input = @{ mode = "device"; backend = "Null"; id = $In; name = "Test signal" }; channel = 0;
            output = @{ mode = "device"; backend = "Null"; id = "null"; name = "No sound (silent)" }; use_rocksmith = $false; output_follows_input = $false }
$c | Add-Member -Force audio $audio
[IO.File]::WriteAllText("$D\data\config.json", ($c | ConvertTo-Json -Depth 20), (New-Object System.Text.UTF8Encoding $false))
Set-Content -Encoding ascii "$D\drive\cmd.txt" ""
$env:QUICKRS_DATA = "$D\data"
$env:QUICKRS_DRIVE = "$D\drive"
$env:QUICKRS_FRAMES = "all"
$p = Start-Process -FilePath $Exe -PassThru -WorkingDirectory $D
Start-Sleep -Seconds $Warm
if ($Cmds) { Add-Content -Encoding ascii "$D\drive\cmd.txt" ($Cmds -split ";"); Start-Sleep -Seconds 8 }
$log = Get-ChildItem -Recurse -Filter quickrs.log "$D\data" | Select-Object -First 1
$f0 = if ($log) { (Select-String -Path $log.FullName -Pattern "frame-all" -SimpleMatch).Count } else { 0 }
$p.Refresh()
$cpu0 = $p.TotalProcessorTime.TotalSeconds
$t0 = Get-Date
Start-Sleep -Seconds $Secs
$p.Refresh()
$el = ((Get-Date) - $t0).TotalSeconds
$cpu = ($p.TotalProcessorTime.TotalSeconds - $cpu0) / $el * 100
$log = Get-ChildItem -Recurse -Filter quickrs.log "$D\data" | Select-Object -First 1
$f1 = if ($log) { (Select-String -Path $log.FullName -Pattern "frame-all" -SimpleMatch).Count } else { 0 }
$fps = ($f1 - $f0) / $el
"{0,-18} in={6,-9} widget={1,-3} view={2,-5} cpu%={3,6:N1} (of one core)  main fps={4,6:N1}  secs={5:N0}" -f $Name, $Widget, $View, $cpu, $fps, $el, $In
Add-Content -Encoding ascii "$D\drive\cmd.txt" "quit"
Start-Sleep -Seconds 4
if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
