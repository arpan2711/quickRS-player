Troubleshooting
---------------
If your problem isn't here, please [report it](#reporting-a-bug).

* [Reporting a bug](#reporting-a-bug)
* [Windows, macOS or Linux won't open it](#windows-macos-or-linux-wont-open-it)
* [It says quickRS is already running](#it-says-quickrs-is-already-running)
* [The window flashes and closes](#the-window-flashes-and-closes)
* [Songs say "needs keys"](#songs-say-needs-keys)
* [No songs at all](#no-songs-at-all)
* [Some songs are missing](#some-songs-are-missing)
* [A song is listed twice, or the wrong copy plays](#a-song-is-listed-twice-or-the-wrong-copy-plays)
* [A song opens with notes missing](#a-song-opens-with-notes-missing)
* [A feedpak plays only one instrument](#a-feedpak-plays-only-one-instrument)
* [Notes don't count](#notes-dont-count)
* [It says there's no sound from my guitar](#it-says-theres-no-sound-from-my-guitar)
* [Chords or strums don't count](#chords-or-strums-dont-count)
* [Everything is late or early](#everything-is-late-or-early)
* [Clicks or crackles](#clicks-or-crackles)
* [No sound, or no guitar, on Linux](#no-sound-or-no-guitar-on-linux)
* [NAM captures](#nam-captures)
* [A recording isn't in the folder](#a-recording-isnt-in-the-folder)
* [My scores or settings are gone](#my-scores-or-settings-are-gone)
* [The update didn't install](#the-update-didnt-install)
* [A song needs the Mac SNG key](#a-song-needs-the-mac-sng-key)
* [quickRS closed when I switched my interface on](#quickrs-closed-when-i-switched-my-interface-on)
* [The screen goes dark during a song](#the-screen-goes-dark-during-a-song)
* [The text is too small](#the-text-is-too-small)


### Reporting a bug

In quickRS: Settings (`F2`) > *About*.

* *Report a bug* opens a new issue on
  [GitHub Issues](https://github.com/arpan2711/quickRS-player/issues) in your
  browser, with your quickRS version and system already filled in, and a
  short form: what happened, what you did just before, what you expected, and
  your audio setup (interface, amp modeller, Real Tone Cable or mic).
* *Show the log file* opens the folder with `quickrs.log` selected. If quickRS
  crashed or showed an error, drag the log into the issue.

Nothing is sent by quickRS itself: you see the issue before you post it. You
need a (free) GitHub account. If quickRS won't start at all, open an issue on
the [Issues page](https://github.com/arpan2711/quickRS-player/issues/new)
yourself; the log is `.quickrs-cache/quickrs.log` in the
[data folder](INSTALL.md#where-your-data-lives).

On Mac and Linux especially, please say what you're running it on (the Mac or
distribution, and your audio interface): those versions have had far less
testing. On Linux, `./quickRS-*.AppImage cli devices` prints the sound devices
quickRS sees; paste that in too.


### Windows, macOS or Linux won't open it

The Windows and Mac versions aren't signed with a paid certificate, so both
systems warn you the first time. Nothing is wrong with the download.

* **Windows**: the blue *"Windows protected your PC"* box. Click *More info*,
  then *Run anyway*. Why, and what to do if antivirus removes quickrs.exe: see
  [INSTALL](INSTALL.md#windows-protected-your-pc).
* **Windows, nothing happens**: you may be running it from inside the zip.
  Right-click the zip, *Extract All...*, and start it from the extracted folder.
* **macOS**: "Apple could not verify quickRS" (or "is damaged"). Open *System
  Settings* > *Privacy & Security*, scroll down and click *Open Anyway*. See
  [INSTALL](INSTALL.md#apple-could-not-verify-quickrs).
* **Linux**: the AppImage must be made executable first (`chmod +x`). A
  message about FUSE, or about `libasound.so.2`: see
  [INSTALL](INSTALL.md#linux).


### It says quickRS is already running

Only one quickRS runs at a time, so two copies can't write over each other's
scores. Starting it again brings the running one forward; if it can't, it
says "quickRS is already running. Look for its window or its icon on the
taskbar." If you can't find it, it may be stuck: end *quickrs* in Task Manager
(Activity Monitor on a Mac) and start it again.


### The window flashes and closes

Some graphics drivers crash before the window appears (Intel's Vulkan driver,
`igvk64.dll` in Windows' Event Viewer, did with 0.1.0). quickRS draws with
DirectX 12 on Windows. If a start closes before the window shows, the next start tries OpenGL, then Vulkan, by itself:
open it two or three times.

To pick one by hand, start it from a command prompt in quickRS's folder with
`set QUICKRS_GPU=gl` (or `dx12`, `vulkan`) and then `quickrs`. Updating the
graphics driver from Intel's site also helps.


### Songs say "needs keys"

The psarc songs can't be read because quickRS has no keys, or the keys are
wrong. Home says how many songs are waiting.

1. Press *Find my keys* (on Home, or in Settings (`F2`) > *Library* >
   *RS KEYS*). It reads the keys from an RS modding tool installed on this PC
   (RSMods in the RS folder, the Custom Song Toolkit, CFSM, DLC Builder) and
   says which file it found them in. The waiting songs are read straight away.
2. No tool on this PC? Install RSMods (free, for RS on Steam:
   <https://github.com/Lovrom8/RSMods/releases>; quickRS's *Get RSMods…* key
   opens it), then press *Find my keys* again. Or paste the two keys into their
   boxes in *RS KEYS* and press *Save keys*. See
   [GETTING-SONGS](GETTING-SONGS.md#paste-them-in-settings).
3. *RS KEYS* says whether keys were found, where it looked, and what is wrong
   with a keys file that doesn't read.
4. If you use `keys.json`: Notepad likes to save it as `keys.json.txt`.
   quickRS reads that name too, but check the keys inside: no example text
   left in, each key 64 characters, quotes and commas in place.

On a Mac or Linux the modding tools aren't there to read from (they're
Windows programs): bring a `keys.json` from a Windows PC and use *Load keys
file...*, or paste the keys in. See
[GETTING-SONGS](GETTING-SONGS.md#find-my-keys).

The converter (Settings > *Library* > *Convert songs to feedpaks*) uses the
keys saved in quickRS: without them it says so, and *Find my keys* is the
first thing to press. `quickrs-cli convert-folder` looks for them the same way
when there are none.

If you'd rather not deal with keys at all, convert your songs to feedpaks once
(the converter needs the keys for that one run) and turn off *Search RS's dlc
folder*. See [GETTING-SONGS](GETTING-SONGS.md#song-folders).


### No songs at all

quickRS didn't find your `dlc` folder. That happens when RS isn't in a
Steam library, or Steam is somewhere unusual.

The empty library has an *Add a folder...* key (and so does Settings >
*Library*): pick the folder with your `.psarc` or `.feedpak` files. Or drag
that folder onto the quickRS window.


### Some songs are missing

* Press `F5` in the library to read the folders again. New files are picked
  up.
* Check the folder is listed in Settings > *Library* > *SONG FOLDERS*.
  Subfolders are read, so adding the top folder is enough.
* If you turned off *Search RS's dlc folder*, the psarcs in RS's
  `dlc` folder (and `songs.psarc`) are skipped on purpose.
* A pack with several songs is listed song by song, so search by song title,
  not pack name.
* A damaged file (cut short by a download, say) can't be played, but it
  can't stop quickRS reading the rest: download it again.


### A song is listed twice, or the wrong copy plays

A song you have as both a psarc and a feedpak is listed once and marked
`feedpak + psarc` (the first one named plays). Settings > *Library* > *SONGS
IN BOTH FORMATS* picks which copy plays.

If it's listed twice, the two copies differ (title, artist or length), so
quickRS treats them as different songs.


### A song opens with notes missing

Songs show every note unless you turned on *Difficulty levels* in Settings
(`F2`) > *Experimental*. With it on, a song may start simpler, or ease off a
phrase you struggled with; the notes left out are drawn faded on the tab. Turn
it off there to see every note of every song, or press `Ctrl+↑` until this one is
at 100%. See [Levels and the Teacher](PLAYING.md#levels-and-the-teacher).

(On Linux, with 0.6.0, levels are on the *Teacher* tile and in Controls
> *Practise*.)


### A feedpak plays only one instrument

quickRS plays all the stems of a feedpak with stems. If one is silent, check
*Controls* > *Sound* > *STEMS*: it may be off, turned down, or another stem may be soloed. *As
the pack sets them* puts the mix back.


### Notes don't count

* Run *Set up my guitar again* in Settings > *Sound*. It checks
  the input, the level and the open strings, and calibrates. See
  [AUDIO-SETUP](AUDIO-SETUP.md#the-guided-setup).
* Or check the input by hand: the meter by the guitar input in Settings >
  *Sound* should move when you play.
* Calibrate it: Settings > *Sound* > *INPUT LEVEL* >
  *Calibrate*. See [AUDIO-SETUP](AUDIO-SETUP.md#calibrating-your-input).
* On an interface, check the channel in Settings > *Sound* (each has a
  meter), or let quickRS find it by playing a few clear notes.
* Tune up. The tuner (`U`) uses the song's tuning, and follows a pitch shift.
  If quickRS tells you during a song that your guitar sounds flat or sharp,
  believe it: a guitar that has drifted loses notes.
* A capo song: put the capo where the count-in says ("Put a capo on fret 2"),
  or turn on Controls > *View* > *CAPO* > *Play without a capo*.
* If you shifted the pitch, quickRS expects the shifted notes. *Original
  pitch* in *Controls* > *Sound* > *PITCH* puts it back.
* All your hits are marked late or early: see
  [below](#everything-is-late-or-early).


### It says there's no sound from my guitar

quickRS stops judging when nothing comes in from your guitar, and doesn't save
the run, so your scores aren't spoilt. Check the guitar's volume knob, the
cable, and that it's in the channel quickRS listens to: the *Input* card in the
song shows the meter, and Settings (`F2`) > *Sound* the channels. On Windows,
check that microphone access is on for desktop apps (Windows' *Settings* >
*Privacy & security* > *Microphone*).


### Chords or strums don't count

A chord counts when at least half its notes sound, as in RS; the root on its
own isn't enough. If rhythm parts still score low:

* Turn the gain on your interface down until its light stays off on your
  hardest strum, and calibrate again.
* On an amp modeller, a clean or lightly driven sound is easier to score
  than heavy distortion. With a dry input, quickRS's own distortion
  doesn't matter: it listens to the guitar before it.
* A take (`Ctrl+R`) shows which chords it heard wrong and what it heard
  instead.


### Everything is late or early

quickRS learns your guitar's delay from the songs you play at full speed, so play
two or three first. Check that *Auto calibrate from my playing* is on in
Settings (`F2`) > *Timing*. Still off?

* **Your right notes are marked late or early** (blue, with a short bar under the
  note): `Ctrl+.` if they're late, `Ctrl+,` if they're early, until they turn
  green.
* **Only one song is off**: it's charted out of step with its music. `,` moves its
  notes earlier and `.` later, for that song only.
* **The picture is ahead of or behind the sound**: Settings > *Timing* > *Screen*.

More in [AUDIO-SETUP](AUDIO-SETUP.md#timing). (On Linux, with 0.6.0, use
Settings > *Timing* > *Calibrate timing...* instead.)

If what you play comes back to your ears too late to play along with, see
*Turbo* in [AUDIO-SETUP](AUDIO-SETUP.md#asio-wasapi-and-turbo) (Windows).


### Clicks or crackles

Settings (`F2`) > *Sound* counts the audio glitches since quickRS started, so
you can tell whether a change helped.

* Make the buffer bigger: Settings > *Timing* > *REDUCE DELAY* > *Buffer*.
* On Windows, if your interface has an ASIO driver (listed as *ASIO: lowest
  delay* in Settings > *Sound*), try it. If Turbo is on, try turning it off:
  it's in *REDUCE DELAY* too.
* With NAM captures in the chain: each one takes about a fifth of a processor
  core. Use fewer at once, or have songs play on quickRS's own models: Settings
  > *Tone* > *NAM captures* > *Use them for songs*.


### No sound, or no guitar, on Linux

The Linux version is new, and sound is the part most likely to need work.

* In your desktop's sound settings, pick your interface as the input (and
  your speakers or headphones as the output). In quickRS, Settings (`F2`) >
  *Sound* should be on *Automatic* or *System default input*.
* An entry ending *(direct)* takes the hardware for quickRS alone. If it says
  the device is busy, another program has it: close that program, or go back
  to the system default. *Automatic* takes a Real Tone Cable this way.
* If the system's default input is a microphone, hearing it through the
  speakers is off, so it doesn't feed back: `M` turns it on.
* To try a smaller buffer on PipeWire while you play (until the next
  restart): `pw-metadata -n settings 0 clock.force-quantum 128` in a terminal;
  `... clock.force-quantum 0` undoes it.
* If the sound drops out and comes back every few seconds, please
  [report it](#reporting-a-bug) with the log and what `cli devices` prints.


### NAM captures

* **It asks for a key.** Downloads come from TONE3000, through your own free
  account there. Sign in on tone3000.com, open *Settings* > *API Keys*,
  create a key, copy the publishable one (it starts `t3k_pub_`) and paste it
  where quickRS asks. You do this once. Your own `.nam` files need no key:
  Settings > *Tone* > *NAM captures* > *Add files...*.
* **Too clean or too dirty.** Settings > *Tone* > *NAM captures* > *Interface
  reference level*: raise it if captures sound too clean, lower it if too
  dirty. Calibrate your input first.
* **A file doesn't show up.** It has to be a NAM file that runs; *Look for
  new files* says why one was left out.
* **Crackles.** See [above](#clicks-or-crackles).

See [AUDIO-SETUP](AUDIO-SETUP.md#nam-captures).


### A recording isn't in the folder

A recording appears in your recordings folder when you stop it (`Shift+R`),
or when you leave the song or the amp room. Until then it's written in
quickRS's own cache folder, so a recording that's running or paused isn't in
the folder yet. A recording under a second long isn't kept. If quickRS closed
mid-recording, the next start puts what was recorded in the folder, marked
*(recovered)*.

Recordings from a song start with the song's name
(`<song> - quickRS <date> <time>.wav`). Settings > *Library* >
*Recordings folders* says where they go and has *Open*. See
[PLAYING](PLAYING.md#recording).

(`R` records what you hear. A take, the loop checked against the chart, is
`Ctrl+R`.)


### My scores or settings are gone

quickRS keeps a copy of your settings, scores, bests and reviews for each of
the last 7 days, and one from before each update.

1. Settings (`F2`) > *About*, scroll to *YOUR DATA · BACKUPS*.
2. Press *Restore...* beside the day you want. It asks first, then quickRS
   starts again with that copy. Your songs, keys, takes and recordings aren't
   touched.

If a file was damaged (a crash or a full disk while saving), quickRS says so
when it starts, keeps the damaged file beside the good ones (its name ends
`.bad`) and names the backup that can bring it back. If it says a file
couldn't be saved, something else has it open or the disk is full: nothing is
lost yet, but fix that before you close quickRS.

See [INSTALL](INSTALL.md#backups).


### The update didn't install

When an update can't be installed, quickRS says why, and nothing is changed:

* *"This release has no download for Mac yet"*: the Mac version of 0.7.0 came out
  a little after the Windows one. Try again: it's there now.
* A release page with no Linux file on it: the Linux version is still 0.6.0. See
  [UPDATING](UPDATING.md#on-linux-with-060).
* *"Couldn't reach GitHub"*, *"The download was incomplete"*: try again in a
  while, or download the new version from the release page.
* *"The update didn't match its checksum"*: the download was damaged on the
  way. Try again.
* The release page opened in your browser instead: quickRS's folder can't be
  written to (for example it is in `C:\Program Files`, or on a Mac the app
  runs from the .dmg or Downloads). Move quickRS somewhere you can write to,
  or update [by hand](UPDATING.md#by-hand). On Linux this is how every update
  goes: see [UPDATING](UPDATING.md#linux).
* No notice at all: check *Check for updates on start* in Settings >
  *About*, or press *Check for updates* there. A version you skipped shows
  there with *Offer it again*.


### A song needs the Mac SNG key

Songs from RS's Mac edition (files ending `_m.psarc`) are encrypted with a
third key. Open Settings (`F2`) > *Library* > *RS KEYS*, paste it into *Mac
SNG key* and press *Save keys*; your other keys stay as they are. See
[GETTING-SONGS](GETTING-SONGS.md#paste-them-in-settings).


### quickRS closed when I switched my interface on

An interface whose ASIO driver crashes (a Line 6 HX Stomp's did, #1) used to
close quickRS (before 0.5.6). Now each driver is tried in a separate helper
first; one that crashes is left out and Settings > *Sound* > *All devices*
says so. Pick the interface's *Windows shared* entry, and check the maker's
site for a newer driver.


### The screen goes dark during a song

quickRS keeps the screen on while a song plays or a recording runs, and lets
it sleep again when you pause. On Linux it asks your desktop to do this; if
yours doesn't listen, set the screen's blank time longer in your desktop's
settings and [tell us](#reporting-a-bug) which desktop it is.


### The text is too small

Settings (`F2`) > *Display* > *Text size*: *Standard*, *Large* or *Larger*.
quickRS also grows with its window, so a bigger window makes everything
bigger.
