quickRS
-------

[**⬇ Download**](https://github.com/arpan2711/quickRS-player/releases/latest) for [Windows](docs/INSTALL.md#windows) or [Mac](docs/INSTALL.md#macos) · [0.6.0 for Linux](https://github.com/arpan2711/quickRS-player/releases/tag/v0.6.0) · [Help](docs/TROUBLESHOOTING.md) · [Report a bug](https://github.com/arpan2711/quickRS-player/issues) · [**☕ Support it**](https://ko-fi.com/arpanmitra)

quickRS is a free practice player for the RS 2014 songs you already own. You
play along with your real guitar or bass, and it shows the song as scrolling
tab or as a 3D note highway and listens to what you play. You can loop a hard
bit, slow it down, make the song wait for each note, record a take and see what
you got wrong. It has an amp room to play in, with 30 ready-made rigs. It runs
on Windows, Mac and Linux, and it doesn't change your RS install.

![The player](screenshots/player.png)


### Start in 3 steps (Windows)

1. **Download.** Open the
   [latest release](https://github.com/arpan2711/quickRS-player/releases/latest)
   and, under *Assets*, click the file whose name ends in
   **`-windows-x64.zip`** (not *Source code*). Right-click it in your Downloads
   folder, choose *Extract All...*, then *Extract*.
2. **Start it.** In the `quickRS-...` folder that opens, double-click
   **`quickrs`** (not *quickrs-cli*). You
   can move that folder anywhere you can write to, such as Documents, but not
   `C:\Program Files` (quickRS couldn't update itself there).
   **Windows will warn you the first time.** A blue box says *"Windows
   protected your PC"*, with only a *Don't run* button. Click **More info**,
   then **Run anyway**. This happens because quickRS isn't signed with a paid
   certificate (an unknown, unsigned program always gets this box), not
   because anything is wrong with it. Windows remembers your choice.
3. **Follow the setup.** It has three pages: **Your songs** (quickRS finds your
   RS songs in Steam by itself; press *Find my keys* if it asks), **Your
   guitar** (plug in, play a little; about two minutes) and **Play**, which
   offers you an easy song to start with. `Space` plays and pauses.

You need Windows 10 or 11 (64-bit), RS 2014 songs of your own, and a way to
plug your guitar in: RS's Real Tone Cable, an audio interface, or a
microphone. quickRS comes with no songs and no keys.

More help: [Installing](docs/INSTALL.md) (what each file is, where your data is
kept, backups) and [Troubleshooting](docs/TROUBLESHOOTING.md).


### On a Mac or Linux

**Mac:** the steps are the same, with the `.dmg` instead of the zip. macOS
refuses the app the first time: [Installing on a Mac](docs/INSTALL.md#macos)
shows how to open it. The Mac version has had less testing than the Windows one.

**Linux:** the newest version is still 0.6.0, on the
[0.6.0 release page](https://github.com/arpan2711/quickRS-player/releases/tag/v0.6.0).
It doesn't have the new amp room yet, and a few of the keys below differ (`F1`
shows yours).

* **Mac** (macOS 11 or later, Apple silicon and Intel): download the file
  ending **`-macos-universal.dmg`**, open it and drag quickRS to Applications.
  It isn't notarised by Apple, so the first time macOS won't open it: go to
  *System Settings* > *Privacy & Security*, scroll down and click **Open
  Anyway**. On a Mac the keys written Ctrl here are Cmd. See
  [Installing on a Mac](docs/INSTALL.md#macos).
* **Linux** (64-bit; Ubuntu 22.04+, Debian 12+, Fedora 36+ or newer):
  download the file ending **`-linux-x86_64.AppImage`**, make it executable
  (`chmod +x quickRS-*.AppImage`) and run it. It's new: it hasn't been tried
  on many real machines yet, and it can't update itself (it tells you when
  there's a new version to download). See
  [Installing on Linux](docs/INSTALL.md#linux).

Both have had far less testing than the Windows version. If something's off,
please [report it](#reporting-a-bug).


### Your songs, the keys and custom songs

* **Your RS songs** are `.psarc` files in RS's `dlc` folder. quickRS finds that
  folder in your Steam libraries by itself and plays the songs from there. You
  don't need to copy or convert anything.
* **The keys.** psarc files are locked with two keys, the same in every copy of
  RS (not a licence key, nothing to do with your Steam account). quickRS can't
  include them. If you have an RS modding tool installed (RSMods, the Custom
  Song Toolkit, CFSM or DLC Builder), *Find my keys* reads them from it: in the
  setup's *Your songs* page, on Home when songs are waiting, or in Settings
  (`F2`) > *Library* > *RS KEYS*. If you don't have one, install
  [RSMods](https://github.com/Lovrom8/RSMods/releases) first (free, for RS on
  Steam), then press *Find my keys*. Or paste the keys in there. (Those tools
  are Windows programs: on a Mac or Linux, bring a keys file or feedpaks from
  a Windows PC.) See
  [Psarcs and the keys](docs/GETTING-SONGS.md#psarcs-and-the-keys).
* **Custom songs (CDLC)**, the fan-made songs people share (for example on
  CustomsForge), are psarc files too and use the same keys. Put them in RS's
  `dlc` folder or any folder you add in Settings > *Library*, and they play
  like any other song. See [Custom songs](docs/GETTING-SONGS.md#custom-songs-cdlc).
* **Feedpaks** (`.feedpak`) are an open one-file-per-song format that needs no
  keys. quickRS's converter (Settings > *Library* > *Convert songs to
  feedpaks*, or *Convert my songs* in the setup) turns your psarcs into
  feedpaks while you keep playing. It's optional: it takes about 2-3 seconds a song (about 40 minutes for 1,000
  songs) and the feedpaks take about as much disk space as the psarcs (about
  5 MB a song, so about 5 GB for 1,000). Your psarcs are left as they are. See
  [The converter](docs/GETTING-SONGS.md#the-converter).


### Takes: feedback on your playing, straight away

Loop a stretch, press `Ctrl+R`, play it once, and a second later quickRS shows
how it went: each note and chord right, wrong (and what you played instead),
missed or extra, your timing (rushing or dragging, and by how much), bar by
bar, and your own tab drawn over the song's. It suggests one thing to
practise next, and *Do it* sets that up. `B` plays the take back over the
song.

It's signal processing checked against the chart, done on your computer: no
AI model, no upload, and the same take always gets the same answer. See
[Takes](docs/PLAYING.md#takes).

![A take's result, labelled](screenshots/take-labelled.png)


### What it does

* **Tab or highway.** The part as pages of tab with rhythm notation, standard
  notation if you like (`S`), or RS's 3D note highway (`V`). Lead, rhythm and
  bass are a key apart. Full screen (`F`) is all tab or all highway. 7- and
  8-string songs show every string.
* **Loops and slowing down.** Drag across bars on the tab to loop them
  (right-click a bar for more), `L` loops the section, and `-` and `=` take the
  speed from 25% to 150% without changing the pitch. Hard spots are remembered:
  come back to one and it carries on at the speed you'd got to.
* **Note by note** (`W`): the song waits at each note until you play it.
  **Ear mode** (`H`): the notes stay hidden until you've played them.
* **Scores that count at every speed.** Your best run is kept for each speed.
  After a song, *Review* (`E`) lists the bits that cost you the most; click one
  to loop it. If quickRS can't hear your guitar it says so, and doesn't mark you
  wrong.
* **An amp room** (`F3`). 30 ready-made rigs for guitar and bass, every amp,
  pedal and cab to try, a looper for the riff you just played, and takes. In a
  song you play through pedals and amps built from the song's own tone. NAM
  captures (recordings of real amps and pedals) are optional: Settings > *Tone*
  > *NAM captures*; downloading them needs a free TONE3000 account.
* **Your tuning.** A song in another tuning asks once: retune, or have its pitch
  shifted to your guitar. The tuner is on the song's own tuning. **Capo songs**
  say where it goes, or play without one.
* **Chord shapes, lyrics, a click** (`Shift+M`) and a count-in (`Shift+C`).
  **Export the tab as a PDF** (Controls > *View*). **Record** what you hear
  (`R`) to a WAV file.
* **Easy to read.** Four looks (Midnight, Graphite, Black, Daylight), three text
  sizes, nine highway backgrounds including a light one, and right, late and
  missed notes told apart by shape as well as colour.
* **Your data is looked after.** Scores and settings are backed up every day
  and before each update; Settings > *About* can restore a copy.
* **To try:** RS's difficulty levels, phrase by phrase. They're off until you
  turn them on in Settings > *Experimental*.

![The highway, labelled](screenshots/highway-labelled.png)

![The amp room](screenshots/amp-room.png)

More, with pictures: [Playing](docs/PLAYING.md) and [Audio setup](docs/AUDIO-SETUP.md).


### Documentation

* [Installing](docs/INSTALL.md): Windows, Mac and Linux, the warnings on the
  first start, the first-time setup, where your data is kept, backups,
  uninstalling.
* [Getting your songs in](docs/GETTING-SONGS.md): song folders, finding a
  song, the keys, custom songs, feedpaks and the converter.
* [Audio setup](docs/AUDIO-SETUP.md): the guided guitar setup, Real Tone
  Cable, interfaces, Turbo, calibrating your input, the amp room and NAM
  captures.
* [Playing](docs/PLAYING.md): tab, highway, shapes, loops, slow-down, note by
  note, ear mode, scoring, takes, capo songs, PDF export, recording, pitch and
  stems.
* [Updating](docs/UPDATING.md): quickRS updates itself, after asking, and
  what's different after updating to 0.7.0.
* [Troubleshooting](docs/TROUBLESHOOTING.md), and how to report a bug.

What's new in each version is in its
[release notes](https://github.com/arpan2711/quickRS-player/releases).


### Keyboard shortcuts

Every button shows its key, and `F1` (or `?`) in a song shows them all on one
sheet. On a Mac, Ctrl is Cmd.

In a song:

| Key | What it does |
| --- | --- |
| `Space` | Play / pause |
| `←` `→` | Back / forward (held: further; with `Shift`: one second) |
| `-` / `=` | Slower / faster (pitch kept) |
| `Shift+-` / `Home` | Back 5 seconds / restart |
| `PgUp` / `PgDn` | Previous / next section |
| `L` / `Shift+L` | Loop this section / this phrase |
| `[` `]` / `\` | Loop start, end / clear the loop |
| drag across the tab | Select bars (they loop); `Ctrl+click` selects one bar; right-click for what it can do |
| `P` / `S` | Hear the selection alone / slowly |
| `Ctrl+S` | Save the loop as a lick |
| `Z` | Replay this bar |
| `W` / `Enter` | Note by note / skip the note it waits for |
| `H` | Ear mode |
| `Ctrl+R` / `B` | Record a take of the loop and check it / listen back |
| `E` | Review the run |
| `O` | Continuous loop: every pass scored |
| `Shift+C` / `Shift+M` | Count-in / click on the song's beats |
| `M` | Hear your guitar on / off |
| `G` | Synth or real guitar in the song |
| `T` / `Shift+T` | Next tone / every sound you can pick |
| `U` | Open the tuner |
| `7` `8` / `9` `0` / `Shift+9` `Shift+0` | Your guitar / the song / the master volume, down and up |
| `Shift+↑` / `Shift+↓` | Transpose the song |
| `,` `.` / `Ctrl+,` `Ctrl+.` | This song's chart sync / your guitar's latency |
| `R` / `Shift+R` | Record what you hear (again: pause) / stop and save |
| `A` / `Shift+A`, `1`-`6` | Next / previous part, a part |
| `V` / `F` | Tab or highway / full screen |
| `S` | Tab, tab and notation, notation |
| `↑` `↓` | Zoom the tab, or the highway's note size |
| `C` / `N` / `K` | Compact rows / rhythm notation / chord names as charted or in the key |
| `Y` | Lyrics on / off |
| `I` / `D` | Highway: low E at the bottom / the next background |
| `F3` | The amp room, on this song's rig |
| `F1` or `?` | Every key |
| `Esc` | Back to the library |

Anywhere: `F2` Settings, `F11` full screen. In the library: type to search,
`Enter` plays, `Ctrl+D` favourite, `F5` reads the song folders again. You can
also drop a song file or a folder on the window.


### Building from source and contributing

See [CONTRIBUTING.md](CONTRIBUTING.md): what to install, the build and test
commands, and how pull requests are handled. Every pull request is built and
tested on GitHub's Windows machines. The Mac build is in
[docs/BUILDING-macOS.md](docs/BUILDING-macOS.md); `tools/linux/bundle.sh`
makes the Linux packages.


### Reporting a bug

In quickRS: Settings (`F2`) > *About* > *Report a bug*. It opens a new issue
on [GitHub Issues](https://github.com/arpan2711/quickRS-player/issues) with
your quickRS version and system filled in; say what happened and what you did
just before. *Show the log file* finds the log to attach if quickRS crashed.
You need a free GitHub account. See
[Troubleshooting](docs/TROUBLESHOOTING.md#reporting-a-bug).


### Legal

quickRS is not made by or affiliated with Ubisoft. Rocksmith is a trademark of
Ubisoft Entertainment. quickRS includes no songs and no decryption keys. It
plays songs you own and custom songs (CDLC); please don't share what you
extract. quickRS is a hobby project made by one person with a lot of help from
an AI coding assistant. It is MIT licensed; the fonts are SIL OFL and ww2ogg's
codebooks are BSD (the licences come with the download).


### Support

quickRS is free. If it helps your practice, you can buy me a coffee at
[ko-fi.com/arpanmitra](https://ko-fi.com/arpanmitra).
