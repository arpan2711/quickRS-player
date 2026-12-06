Updating
--------
Your keys (if you saved them in Settings), settings, scores, playlists, saved
licks and saved sounds live in the
[data folder](INSTALL.md#where-your-data-lives), not in the program's folder.
Updating replaces the program and leaves them alone, and quickRS makes a
[backup](INSTALL.md#backups) of them before each update.

* [The updater (Windows and Mac)](#the-updater-windows-and-mac)
* [Linux](#linux)
* [After updating to 0.6.0](#after-updating-to-060)
* [By hand](#by-hand)
* [From 0.1.0](#from-010)


### The updater (Windows and Mac)

When quickRS starts, it asks GitHub for the latest quickRS release, at most
once a day. If there is a newer version, a notice appears at the bottom left of
Home, the library and Settings (never over a song you're playing), with:

* *Update now*: downloads the new version and installs it.
* *Later*: the notice goes away until the next start.
* *Skip this version*: it isn't offered again on start.
* *Release notes*: the release page, in your browser.

Nothing is downloaded until you press *Update now*. Then quickRS downloads the
zip for your system and the release's `SHA256SUMS.txt`, and refuses a download
that doesn't match its checksum before anything is changed. It copies your
settings and scores to a backup, puts the new program files in place of the
old ones and starts again. If something fails halfway, the old files are put
back, and quickRS says what went wrong in plain words ("The download was
incomplete. Try again, or download it from the website.").

After it restarts, Home shows what's new in the version you now have (and in
any versions you skipped), and offers to run the setup again. Settings >
*About* > *What's new* shows the same list later.

An update never touches your keys (`keys.json`, `keys.json.txt`),
`config.json`, `userdata.json`, your bests and reviews, your captures, your
takes or your recordings, even when they are in the program's folder.

If quickRS's folder can't be written to (for example under
`C:\Program Files`), it opens the release page in your browser instead, and
you update [by hand](#by-hand).

Settings (`F2`) > *About* has the rest:

* *Check for updates on start*: turn it off and quickRS never asks GitHub by
  itself.
* *Check for updates*: ask now. When there is a new version, *Update now* and
  *Release notes* appear next to it.
* *What's new*: this version's notes.
* A skipped version shows here with *Offer it again*.
* *YOUR DATA · BACKUPS*, with *Restore...*: see
  [INSTALL](INSTALL.md#backups).
* *Report a bug* and *Show the log file*: see
  [TROUBLESHOOTING](TROUBLESHOOTING.md#reporting-a-bug).

![Settings > About, labelled](../screenshots/updates-labelled.png)

The check asks GitHub's public API for the latest release, and the request
says which version of quickRS is asking. Nothing about you or your songs is
sent.

**On a Mac** the updater replaces `quickRS.app` as a whole. Keep quickRS in
Applications (or another folder you can write to): an app started from the
.dmg or straight from Downloads can't replace itself, so you get the release
page instead. Because the Mac app isn't notarised, macOS may ask you to allow
it again after an update (*System Settings* > *Privacy & Security* > *Open
Anyway*, see [INSTALL](INSTALL.md#macos)), and may ask for the microphone
again.

**On Windows** SmartScreen may show its *"Windows protected your PC"* box once
more after an update: *More info*, then *Run anyway*, as the first time.


### Linux

On Linux quickRS tells you about a new version the same way, but it can't
replace an AppImage by itself. *Update now* opens the release page in your
browser:

1. Download the new file ending in `-linux-x86_64.AppImage` (or the
   `.tar.gz`).
2. Make it executable (`chmod +x`), and put it where the old one was, or
   delete the old one.
3. If you added quickRS to your app menu and the file's name or place
   changed, press Settings (`F2`) > *About* > *Update quickRS in the app
   menu* once in the new version.

Your settings and scores are in `~/.local/share/quickrs`, so the new version
finds them.


### After updating to 0.6.0

Your settings, scores, favourites, playlists and saved sounds carry over.
A few things work differently:

* **Each phrase can have its own level.** Songs still open with every note,
  and the new Teacher tile starts at *By hand*, so nothing changes by itself.
  Turn on *Auto* there and a phrase you struggle with (under 60% twice in a
  row) eases off a little and steps up as you play it clean, with the
  left-out notes shown faded. *Auto* also makes a clean loop speed up (the
  0.5 *Step up after clean loops*). To start new songs easier: Controls > *Practise* > *NEW SONGS
  START AT* > *Auto*, *Easy* or *Medium*. See
  [Levels and the Teacher](PLAYING.md#levels-and-the-teacher).
* **The player's layout.** The song's title, part, tuning and speed are on a
  card at the top of the right-hand column, and the tab is about a third
  taller. The row of lamps is gone: a chip shows only while a mode is on,
  beside the *note by note*, *rec* and *review* keys. Zoom, bar width and
  string spacing are under *Tab size* on the tab's toolbar; the highway's
  note speed, note size and camera under *Highway size*. The count-in switch
  is in Controls > *Practise* (`Shift+C`).
* **Drag to loop.** A plain drag across the tab selects bars and loops them
  (it was `Ctrl+drag`); right-click a bar for the rest.
* **Settings has six pages**: *Sound, Timing, Tone, Display, Library, About*.
  NAM captures are in *Tone*, the note widget in *Display*.
* **The converter is inside quickRS**: Settings > *Library* > *Convert songs
  to feedpaks*. An older version's `quickRS Converter.exe` and `Convert
  songs.bat` in your quickRS folder can be deleted.
* **Low-latency output is called Turbo** for short (Settings > *Timing*).
* **The amp room is rearranged** around one browser; its *Tutorial* key
  shows you round. Your saved sounds are all still there.
* **New files in the data folder**: `progress.json` (bests at every speed,
  and each song's levels), a `backups` folder, and a practice log.

The [release notes](https://github.com/arpan2711/quickRS-player/releases)
have the whole list.


### By hand

Windows: close quickRS, extract the new zip, and copy the new files over the
old ones in the quickRS folder (or use the new folder and copy `keys.json`
across, if you kept it there).

macOS: download the new `.dmg` and drag quickRS to Applications again,
replacing the old one. macOS may ask you to allow it again (see
[INSTALL](INSTALL.md#macos)).

Linux: see [above](#linux).


### From 0.1.0

0.1.0 can't update itself, so download the latest zip by hand, this once.
After that, quickRS updates itself: Settings > *About*.

1. Close quickRS.
2. Download the file ending in `-windows-x64.zip` from the
   [latest release](https://github.com/arpan2711/quickRS-player/releases/latest)
   and extract it (right-click, *Extract All...*).
3. Either:
   * copy everything in the new `quickRS-...` folder over your old quickRS
     folder (say yes to replacing the files), or
   * keep the new folder beside the old one and copy your `keys.json` from the
     old folder into the new one, next to `quickrs.exe`. (Or skip this and
     press *Find my keys* in the new version, or paste the keys in Settings >
     *Library*.)
4. Start the new `quickrs.exe`. If you kept both folders, delete the old one
   once you're happy. For a Desktop shortcut: Settings (`F2`) > *About* >
   *Create desktop shortcut*.

Your settings, song folders and scores are in `%APPDATA%\quickRS\data` and
carry over by themselves.

If you ran 0.1.0 as a portable install (a `config.json` next to
`quickrs.exe`), copying over the old folder keeps it as it is; with a new
folder, copy `config.json`, `userdata.json` and `keys.json` into it as well.

The [first-time setup](INSTALL.md#the-first-start) may not open by itself
for you, since quickRS sees you've used it before. Settings (`F2`) >
*About* runs it again. At least run *Your guitar* once: calibration, scoring
and nearly everything else are new since 0.1.0. Keys go in Settings >
*Library* > *RS KEYS*, song folders in Settings > *Library* > *SONG FOLDERS*,
and `F1` in a song shows every key.
