Installing quickRS
------------------
quickRS runs on Windows, macOS and Linux. There is no installer: on Windows
it's a folder you unzip, on a Mac an app you drag to Applications, on Linux one
file you run. The Windows and Mac versions aren't signed with a paid
certificate, so both systems warn you the first time. This page says what to
click.

| | You need | Download the file ending in |
| --- | --- | --- |
| [Windows](#windows) | Windows 10 or 11, 64-bit | `-windows-x64.zip` |
| [macOS](#macos) | macOS 11 or later, Apple silicon or Intel | `-macos-universal.dmg` |
| [Linux](#linux) | 64-bit, Ubuntu 22.04+, Debian 12+, Fedora 36+ or newer (glibc 2.35) | `-linux-x86_64.AppImage` |

The Windows version is on the
[latest release](https://github.com/arpan2711/quickRS-player/releases/latest)
page, under *Assets*. **0.7.0 is on Windows first: the Mac and Linux versions
are still 0.6.0**, on
[the 0.6.0 release page](https://github.com/arpan2711/quickRS-player/releases/tag/v0.6.0).
You also need your guitar or bass and a way to plug it
in (RS's Real Tone Cable, an audio interface or a microphone), and RS 2014
songs of your own: quickRS comes with no songs and no keys.

* [Windows](#windows)
* [macOS](#macos)
* [Linux](#linux)
* [The first start](#the-first-start)
* [Where your data lives](#where-your-data-lives)
* [Backups](#backups)
* [Uninstalling](#uninstalling)


### Windows

You need Windows 10 or 11, 64-bit.

1. Open the [latest release](https://github.com/arpan2711/quickRS-player/releases/latest).
2. Under *Assets*, click the file whose name ends in `-windows-x64.zip` (for
   example `quickRS-1.2.3-windows-x64.zip`). Not *Source code*.
3. In your Downloads folder, right-click the zip, choose *Extract All...*, then
   *Extract*. (Double-clicking the zip only looks inside it; quickRS can't run
   from there.)
4. The folder that opens (`quickRS-` with the version number) is the quickRS
   folder, with `quickrs.exe` in it. You can move it anywhere you can write
   to, such as your Documents folder. Avoid `C:\Program Files`: quickRS can't
   update itself there. (Zips before 0.6.0 had a folder inside that folder.)
5. Double-click `quickrs` (Windows may hide the `.exe`). Not `quickrs-cli`.

#### "Windows protected your PC"

The first time, Windows SmartScreen shows a blue box: *"Windows protected your
PC. Microsoft Defender SmartScreen prevented an unrecognised app from
starting."* It has only a *Don't run* button. Click **More info**: the box
then shows *Publisher: Unknown publisher* and a **Run anyway** button. Click
it. Windows remembers the choice for that file (after an update you may see the
box once more).

In short, two clicks (a sketch of where they are, not the box itself):

```
  First box                              After "More info"
  ---------------------------------      ---------------------------------
  Windows protected your PC              Windows protected your PC
  ...prevented an unrecognised app...    App: quickrs.exe
  More info   <-- 1. click this text     Publisher: Unknown publisher

                       [ Don't run ]          [ Run anyway ]  [ Don't run ]
                                                ^-- 2. click this
```

Why: Windows shows this box for any program that isn't signed with a paid
code-signing certificate and hasn't been downloaded by many people yet.
quickRS isn't signed (yet), so it gets the box; it doesn't mean anything was
found in it. Some antivirus programs are just as wary of new unsigned
programs: if yours removes `quickrs.exe`, restore it from its quarantine and
allow it, or download the zip again. The source code is all in this
repository, and every release's zip is listed with its SHA-256 checksum in the
release's `SHA256SUMS.txt`.

For a Desktop shortcut: in quickRS, Settings (`F2`) > *About* > **Create
desktop shortcut**. (Or right-click `quickrs`, *Show more options* > *Send to*
> *Desktop (create shortcut)*; or right-click `make_shortcut.ps1` and choose
*Run with PowerShell*.)

What's in the folder:

| File | What it is |
| --- | --- |
| `quickrs.exe` | the player: the one to start |
| `quickrs-cli.exe` | command-line tools: song info, tabs, conversion, devices, take checks |
| `keys.example.json` | the shape of `keys.json`, with no keys in it |
| `make_shortcut.ps1` | puts a quickRS shortcut on the Desktop (Settings > *About* does the same) |
| `README.txt` | short instructions, offline |
| `licences` | licences |

Converting psarcs to feedpaks is part of quickrs.exe (Settings > Library, see
[the converter](GETTING-SONGS.md#the-converter)); an older version's
`quickRS Converter.exe` and `Convert songs.bat` can be deleted.

Next: [the first start](#the-first-start).


### macOS

You need macOS 11 (Big Sur) or later. One app runs on both Apple silicon and
Intel Macs, built from the same source as the Windows version. It has had far
less testing than the Windows one (this version was run on an Apple-silicon
MacBook Air, its Intel half under Rosetta, not on a real Intel Mac), so please
report what goes wrong.
On a Mac, the app's key hints show ⌘, and the keys written Ctrl in these docs are Cmd (a take is
`Cmd+R`).

1. Open the [0.6.0 release](https://github.com/arpan2711/quickRS-player/releases/tag/v0.6.0)
   (the newest for the Mac) and download the file ending in
   `-macos-universal.dmg`. (The one ending in
   `-macos-universal.zip` holds the same app.)
2. Open the .dmg and drag quickRS to Applications.
3. Open quickRS from Applications. macOS refuses the first time: see below.

#### "Apple could not verify quickRS"

The app is signed ad hoc but not notarised with Apple (that needs a paid
developer account), so macOS refuses it the first time with a box saying
Apple can't check it for malicious software (on some versions, that it "is
damaged"). Nothing is wrong with the file. To open it anyway:

* macOS 15 (Sequoia) and later: click *Done* in the box. Open *System
  Settings* > *Privacy & Security* and scroll down to *Security*: a line says
  quickRS was blocked. Click **Open Anyway** beside it, then *Open Anyway*
  again, and confirm with your password or Touch ID.
* macOS 14 and earlier: in Finder, Control-click (or right-click) quickRS in
  Applications, choose *Open*, then *Open* again in the box.

You do this once. After an update macOS may ask again.

If macOS says the app is damaged, the download's quarantine flag is the
problem, not the file. In Terminal:

```
xattr -dr com.apple.quarantine /Applications/quickRS.app
```

The first time quickRS opens your guitar input, macOS asks whether quickRS may
use the microphone. Say yes. Every audio input counts as a microphone to macOS,
including a Real Tone Cable or an interface. If you said no, turn it on in
*System Settings* > *Privacy & Security* > *Microphone*. Because the app is
signed ad hoc, macOS may ask again after an update.

What's different on a Mac:

* There is no ASIO and no Turbo switch: quickRS uses Core Audio, which has low
  latency on its own.
* *Find my keys* looks in Applications, Downloads and the Desktop, but the
  modding tools that hold RS's keys are Windows programs. If it finds nothing,
  use *Load keys file...* or type the keys in. See
  [GETTING-SONGS](GETTING-SONGS.md#psarcs-and-the-keys).
* Keep quickRS in Applications: started from the .dmg or from Downloads it
  can't [update itself](UPDATING.md).

The command-line tools are inside the app:
`/Applications/quickRS.app/Contents/MacOS/quickrs-cli`. The converter is in
quickRS itself: Settings > Library.


### Linux

The Linux version is new and early. It has been built and run on Ubuntu and
Debian, but it hasn't yet been tried on many real machines or audio
interfaces, so please [report](TROUBLESHOOTING.md#reporting-a-bug) what works
and what doesn't.

You need a 64-bit PC with a distribution from 2022 or later (glibc 2.35 or
newer): Ubuntu 22.04+, Linux Mint 21+, Debian 12+, Fedora 36+, current Arch
and their relatives. Any usual desktop with PipeWire or PulseAudio works.

1. Open the [0.6.0 release](https://github.com/arpan2711/quickRS-player/releases/tag/v0.6.0)
   (the newest for Linux) and download the file ending in
   `-linux-x86_64.AppImage`.
2. Make it executable and run it:

   ```
   chmod +x quickRS-*-linux-x86_64.AppImage
   ./quickRS-*-linux-x86_64.AppImage
   ```

   (Or in your file manager: *Properties* > *Permissions* > *Allow executing
   as program*, then double-click it.)
3. To start it from your desktop's app menu like any other program: in
   quickRS, Settings (`F2`) > *About* > **Add quickRS to the app menu**. It
   remembers where the AppImage is; press it again if you move the file.

The file ending in `-linux-x86_64.tar.gz` holds the same programs in a folder,
for a system where AppImages don't start: unpack it and run `./quickrs` in
its folder.

If it doesn't start:

* *"libasound.so.2: cannot open shared object file"*: install ALSA's library.
  Ubuntu or Debian: `sudo apt install libasound2t64` (older releases:
  `libasound2`). Fedora: `sudo dnf install alsa-lib`. Arch:
  `sudo pacman -S alsa-lib`.
* A message about FUSE and nothing else: run it as
  `./quickRS-*-linux-x86_64.AppImage --appimage-extract-and-run`, or use the
  `.tar.gz`.
* Anything else: run it from a terminal and send what it prints, with the log
  (see [reporting a bug](TROUBLESHOOTING.md#reporting-a-bug)).

What's different on Linux:

* **Your songs.** With RS installed through Steam (Proton), quickRS finds its
  `dlc` folder by itself. Otherwise copy the `dlc` folder from your Windows
  install (or point quickRS at a Windows drive Linux can see) and add it in
  the setup. If no folder box appears when you press *Add folder...*, drag the
  folder from your file manager onto quickRS's window.
* **The keys.** *Find my keys* also looks in `~/.wine` and in RS's Proton
  folder for a modding tool installed there. If it finds nothing, use *Load
  keys file...* or type the keys in.
* **Sound.** quickRS takes your guitar from the desktop's sound system: pick
  your interface as the input in your desktop's sound settings and leave
  quickRS on *System default input*. Your interface may also be listed with
  *(direct)* after its name: that goes straight to the hardware, which can be
  quicker, but only while nothing else is using it. There is no ASIO, Turbo
  or JACK.
* **Updates.** quickRS tells you when there's a new version, but it can't
  replace an AppImage by itself: *Update now* opens the release page, and you
  put the new file in place of the old one. See [UPDATING](UPDATING.md#linux).

The same file also runs the command-line tools:
`./quickRS-*.AppImage cli devices` lists the sound devices quickRS sees, which
is useful in a bug report.


### The first start

The first time you start quickRS, the first-time setup opens over the app.
It has three pages; *Next* goes on, *Back* goes back, *Skip* leaves a page as
it is, and you can close it any time.

1. **Your songs.** The folders quickRS reads songs from. With Steam, RS's
   `dlc` folder is usually found already. Add another with *Add folder...* (or
   drag a folder onto the window). If songs need RS's keys, the page says how
   many: press **Find my keys** (it reads them from an RS modding tool on this
   PC, such as RSMods or the Custom Song Toolkit, and says where it's looking).
   No tool? Install [RSMods](https://github.com/Lovrom8/RSMods/releases) (free,
   for RS on Steam; the page's *Get RSMods...* key opens it), then press *Find
   my keys* again. Or *Load keys file...*, or *Type them in...*. You can also
   convert the songs to feedpaks there: that needs the keys once, then the
   feedpaks play without them. See [GETTING-SONGS](GETTING-SONGS.md#psarcs-and-the-keys).
2. **Your guitar** (*Your bass* once you pick Bass). The guided guitar setup:
   where your guitar comes in, where you hear it, a level check, calibration
   and the open strings. About two minutes; have the guitar plugged in and
   tuned. With a Real Tone Cable it says *Found your Real Tone Cable* and skips
   the steps it doesn't need. On Windows there may be one more box, **Turbo**:
   what you play comes back sooner, but your other apps go silent. It shows the
   delay each way; *Standard* is picked. See
   [AUDIO-SETUP](AUDIO-SETUP.md#the-guided-setup).
3. **Play.** A summary of what's set, and a key that starts an easy song. Its
   *EXTRAS* card has the optional things, each one click: the look (Midnight,
   Graphite, Black or Daylight), the note widget (a small always-on-top window
   with the note you play) and NAM captures (recordings of real amps and pedals
   to play through; the first download needs a free TONE3000 account).

(The Mac and Linux versions, still 0.6.0, call the last page *Done*.)

![The first-time setup: Your songs](../screenshots/setup.png)

To go through it again: Settings (`F2`) > *About* runs the setup again, and
*Set up quickRS* on Home does too. It opens with what you already set.
Everything in it is also in Settings.

Next: [get your songs in](GETTING-SONGS.md).


### Where your data lives

Settings, scores, favourites, playlists, saved licks and saved sounds are
kept apart from the program, so replacing the program (by hand or with the
updater) keeps them.

| | Folder |
| --- | --- |
| Windows | `%APPDATA%\quickRS\data` (paste it into File Explorer's address bar) |
| macOS | `~/Library/Application Support/quickRS` |
| Linux | `~/.local/share/quickrs` |
| Portable | the program's own folder, or a `quickRS Data` folder next to it (on a Mac, next to quickRS.app), if it has a `config.json` or `userdata.json` |

In it: `config.json` (settings and song folders), `userdata.json` (scores,
favourites, playlists, saved licks, the amp room's saved rigs, each song's
pitch and stem mix), `progress.json` (your bests at every speed, and each
song's practised spots and levels), `reviews.json` (the last runs' reviews), `keys.json` if you
saved keys in Settings, `takes` (your recorded takes), `captures` (your NAM
captures), `backups` (see below) and `.quickrs-cache` (the library index,
covers and `quickrs.log`; safe to delete).

Recordings (`R`) go elsewhere: a `quickRS Recordings` folder in your Music
folder, named after the song. Settings > *Library* > *Recordings folders*
changes where recordings and takes go. See
[PLAYING](PLAYING.md#recording).


### Backups

quickRS copies your settings, scores, bests, reviews and captures list into
the data folder's `backups` folder once a day (the last 7 days are kept) and
before each update. Settings (`F2`) > *About* > *YOUR DATA · BACKUPS* lists
the newest ones, each with **Restore...**: it asks first, then quickRS starts
again with that copy. *Open the backups folder* shows them all. Your songs,
keys, takes and recordings aren't in a backup and aren't touched by a restore.

If one of these files is ever damaged (a crash or a full disk while saving),
quickRS doesn't write over it: it keeps the damaged file beside it (ending
`.bad`), starts without it, and tells you which backup has the last good copy.



### Uninstalling

Delete the quickRS folder (Windows), drag quickRS from Applications to the
Bin (macOS), or delete the AppImage (Linux; if you added it to the app menu,
also delete `~/.local/share/applications/quickrs.desktop`). To remove your
settings and scores too, delete the data folder above. quickRS never changes
RS or your song files.
