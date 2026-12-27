Updating
--------
Your keys (if you saved them in Settings), settings, scores, playlists, saved
licks and saved sounds live in the
[data folder](INSTALL.md#where-your-data-lives), not in the program's folder.
Updating replaces the program and leaves them alone, and quickRS makes a
[backup](INSTALL.md#backups) of them before each update.

**0.7.0 is on Windows first.** The Mac and Linux versions are still
[0.6.0](https://github.com/arpan2711/quickRS-player/releases/tag/v0.6.0):
see [On a Mac or Linux with 0.6.0](#on-a-mac-or-linux-with-060).

* [The updater (Windows and Mac)](#the-updater-windows-and-mac)
* [Linux](#linux)
* [On a Mac or Linux with 0.6.0](#on-a-mac-or-linux-with-060)
* [After updating to 0.7.0](#after-updating-to-070)
* [Coming from 0.5 or older](#coming-from-05-or-older)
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


### On a Mac or Linux with 0.6.0

quickRS may tell you about 0.7.0, but there's no Mac or Linux version of it to
install yet. Stay on 0.6.0 and press *Skip this version*: you'll still be told
about the next one. If you press *Update now* anyway, nothing is changed:

* **On a Mac** it says "This release has no download for Mac yet. Try again
  later, or download it from the website." Press *Close*. The website doesn't
  have one either.
* **On Linux** it opens the release page and says to download the new AppImage
  there. There isn't one, so just close the page.

To install quickRS again meanwhile, use the
[0.6.0 release page](https://github.com/arpan2711/quickRS-player/releases/tag/v0.6.0).


### After updating to 0.7.0

Your settings, scores, favourites, playlists and saved sounds carry over.
A few things work differently:

* **`-` slows the song down** and `=` speeds it up. Back 5 seconds is now
  `Shift+-`.
* **The amp room is new.** Pick one of 30 ready-made rigs and play, or change
  it piece by piece. The tutorial, the scenes and the favourite slots are gone.
  Your saved sounds are in *Mine*, and your scenes are there too, as rigs of
  their own. See [the amp room](AUDIO-SETUP.md#the-amp-room).
* **Difficulty levels and the Teacher are off.** Every song shows every note.
  To have them back: Settings (`F2`) > *Experimental*. Your levels are kept.
* **The player.** *Tiles* is now *Live*, a column of cards, with your input, rig
  and output among them. Your order and what you had folded stay as they were.
  Lyrics are under the tab and over the highway instead of on a tile (`Y`).
* **Timing.** *Calibrate timing...* is gone: quickRS can learn your guitar's
  delay from the songs you play. If you had set it yourself, your setting is
  kept and learning is off; turn on *Auto calibrate from my playing* in
  Settings > *Timing* to let it learn. `,` and `.` now move one song's notes, not
  every song's, so an old sync for all songs is no longer used. See
  [Timing](AUDIO-SETUP.md#timing).
* **Loudness.** Songs and tones are evened out, so some will sound louder or
  quieter than before. There's a master volume too (`Shift+9` `Shift+0`). See
  [How loud everything is](AUDIO-SETUP.md#how-loud-everything-is).
* **Songs in another tuning ask once** whether you've retuned, or want the
  song's pitch shifted to your guitar.
* **Settings has eight pages**: *Sound, Timing, Tone, Display, Widget, Library,
  About, Experimental*. *Check level* is called *Calibrate*.


### Coming from 0.5 or older

The above, and from 0.6.0:

* **Drag to loop.** A plain drag across the tab selects bars and loops them
  (it was `Ctrl+drag`); right-click a bar for the rest.
* **The player's layout.** The song's title, part, tuning and speed are on a
  card at the top of the right-hand column. Zoom, bar width and string spacing
  are under *Tab size* on the tab's toolbar; the highway's note speed, note size
  and camera under *Highway size*.
* **The converter is inside quickRS**: Settings > *Library* > *Convert songs
  to feedpaks*. An older version's `quickRS Converter.exe` and `Convert
  songs.bat` in your quickRS folder can be deleted.
* **Low-latency output is called Turbo** (Settings > *Timing*).

The [release notes](https://github.com/arpan2711/quickRS-player/releases)
have the whole list.


### By hand

Windows: close quickRS, extract the new zip, and copy the new files over the
old ones in the quickRS folder (or use the new folder and copy `keys.json`
across, if you kept it there).

macOS: when there's a new version for the Mac, download its `.dmg` and drag quickRS to Applications again,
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
