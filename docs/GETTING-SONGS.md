Getting your songs in
---------------------
quickRS plays two kinds of song file:

* **feedpak** (`.feedpak`): an open format, one plain file per song with its
  parts, audio, stems and lyrics. Not encrypted, so it needs no keys.
* **psarc** (`.psarc`): RS 2014's own format. Encrypted, so quickRS
  needs RS's two keys to read it. One psarc can hold one song or many
  (the game's `songs.psarc` holds its base songs).

No songs come with quickRS. It plays the ones you own and custom songs (CDLC).

The [first-time setup](INSTALL.md#the-first-start)'s *Your songs* page does
the first part of this page (song folders and keys); everything here is also
in Settings (`F2`) > *Library*.

* [Song folders](#song-folders)
* [Finding a song](#finding-a-song)
* [Feedpaks](#feedpaks)
* [Psarcs and the keys](#psarcs-and-the-keys)
* [Custom songs (CDLC)](#custom-songs-cdlc)
* [The converter](#the-converter)


### Song folders

Settings (`F2`) > *Library* > *SONG FOLDERS* lists every folder quickRS reads
songs from, and where each came from: *added by you*, or RS's `dlc`
folder (and a `feedpak` folder next to it) found by itself.

![Settings > Library, labelled](../screenshots/settings-library-labelled.png)

* *Add folder...* picks another folder. Dragging a folder onto the quickRS
  window does the same. Subfolders are read too.
* *Remove* stops reading a folder. A folder quickRS found by itself stays
  removed until you add it again.
* *Rescan folders* (or `F5` anywhere in the library) reads the folders again
  and picks up new files.
* *Search RS's dlc folder* (on by default): quickRS looks for
  RS's `dlc` folder in every Steam library on the computer. With Steam
  on Windows it is usually:

  ```
  C:\Program Files (x86)\Steam\steamapps\common\Rocksmith2014\dlc
  ```

  and on a Mac:

  ```
  ~/Library/Application Support/Steam/steamapps/common/Rocksmith2014/dlc
  ```

  On Linux, with RS installed through Steam (Proton), it's found the same
  way. Without Steam, copy the `dlc` folder from a Windows install (or point
  quickRS at a Windows drive Linux can see) and add it with *Add folder...*.

  Turn it off when you have converted your songs to feedpaks and only want
  those: the `dlc` folder and `songs.psarc` are then left alone, while a
  `feedpak` folder next to `dlc` and the folders you added are still read.

Each song in the list is marked `feedpak`, `psarc`, or `feedpak + psarc` when
you have it in both formats; the first one named is the copy that plays. A
song you have in both formats is listed once, and *SONGS IN BOTH FORMATS* in
Settings > Library picks which copy plays (*The psarc* or *The feedpak*). Your
scores are shared by both copies.

![The library, labelled](../screenshots/library-labelled.png)


### Finding a song

In the library, just type: the list narrows as you go. `Enter` plays the
selected song, `Shift+Enter` picks the part first, `Ctrl+D` makes it a
favourite. A custom song you rename or move on disk keeps its favourites,
playlists and scores.

The sidebar sorts your songs for you:

* *All songs*, *Favourites*, *Recently played*, and your own playlists.
* *PROGRESS*: *Finished*, *Not played yet*, *Due again* (songs you've played
  but not for two weeks, and haven't got to 90% on yet, the longest-waiting
  first), and *65%*, *80%* and *90% and up*.
* *DIFFICULTY*: easy, medium and hard songs for the instrument you play.
* *TUNING*: one entry per tuning, and *Capo songs*.
* *TECHNIQUES*: songs whose part has bends, slides, tapping, harmonics and
  so on, when you want to practise one thing.

In the list, *PARTS* shows which parts a song has (a legend at the foot says
what the letters mean), *LEVEL* its difficulty, and *BEST* your best run: a
slow best shows with its speed ("88% at 75%") until you have one at full
speed. Home adds *Good to start with*, a shelf of easy
songs, while you're new.


### Feedpaks

If you have feedpaks, put them in a folder and add that folder (see
[Song folders](#song-folders)). That's all. They play without keys.

You can make feedpaks from your own psarcs with [the converter](#the-converter).

A feedpak split into stems (separate guitar, bass, drums, vocals tracks) plays
them all together, and *Controls* > *Sound* > *STEMS* sets each one's level. See
[PLAYING](PLAYING.md#pitch-and-stems).


### Psarcs and the keys

RS encrypts its psarc files. quickRS needs two keys to read them:

* the **PSARC key**, and
* the **SNG key for PC** (for psarcs from a Mac install, the **SNG key for
  Mac**, see [keys.json](#or-make-keysjson)).

Each key is 64 characters long, made of `0`-`9` and `A`-`F`. They are the same
in every copy of RS. They are not a licence key and have nothing to do
with your Steam account. quickRS can't include them. They are published in
open-source RS modding tools: if you have none, install
[RSMods](https://github.com/Lovrom8/RSMods/releases) (free, for RS on Steam)
and press *Find my keys*.

Without keys, psarc songs are listed but marked *needs keys*, with `?` for the
tuning and `0:00` for the length, and Home says how many songs are waiting.

#### Find my keys

If an RS modding tool is installed on this PC, quickRS can read the keys from
it: RSMods (in the RS folder), the Custom Song Toolkit, CFSM (CustomsForge
Song Manager) or DLC Builder. Press *Find my keys*: in the setup's *Your
songs* page, on Home beside "N songs need RS's keys", or in Settings (`F2`) >
*Library* > *RS KEYS*. It says where it found them ("Found 3 of 3 keys in
RSMods\RocksmithToolkitLib.dll") and saves them; the waiting songs are read
straight away. quickRS also looks by itself once when it starts with songs
waiting and no keys.

It looks in your song folders and the folders above them and Steam's RS
folder first, then a `Rocksmith...` folder at the top of each of the PC's own
drives (never a network drive), then Program Files, AppData, your Downloads and
Desktop, and stops once it has all three keys. While it looks it says where
("Looking in Program Files... found 2 of 3"); with RSMods in the RS folder it
takes well under a second. A tool somewhere else: *Load keys
file...* and pick the tool's `RocksmithToolkitLib.dll` (or a `keys.json`).

**On a Mac or Linux.** The tools that hold the keys are Windows programs, so
there's often nothing to find. On a Mac *Find my keys* looks in Applications,
Downloads and the Desktop; on Linux it also looks in `~/.wine` and in RS's
Proton folder, in case a tool is installed there. If it finds nothing, copy
your `keys.json` over from a Windows PC and use *Load keys file...*, or paste
the keys in (below). Or convert your songs to feedpaks on the Windows PC and
copy those: feedpaks need no keys.

#### Paste them in Settings

1. Press `F2` (Settings) and open *Library*. Scroll down to *RS KEYS* (once
   keys are found it's folded: click it). (In
   the first-time setup: *Type them in...*.)
2. Paste the PSARC key into *PSARC key*, and the SNG key into *SNG key*. Each
   box checks the key as you type. If you have a whole `keys.json` text,
   paste it into any box and they are all filled. Songs from RS's Mac edition
   (files ending `_m.psarc`) also need the Mac SNG key: paste it into
   *Mac SNG key*. If your other keys already work, paste only that one.
3. Press *Save keys*. quickRS writes `keys.json` to its
   [data folder](INSTALL.md#where-your-data-lives) and reads the songs that
   were waiting for keys straight away. There's no need to restart or press
   `F5`.

*Load keys file...* uses a `keys.json` you already have instead (or a modding
tool's file, see [Find my keys](#find-my-keys)).

The top of the card says what quickRS found: *Keys found: psarc songs play*
(with *the Mac key too* when it has that one, and which file), *No keys yet* (and where it looked), *Only one of the two
keys*, or *Your keys file doesn't read* (and why).

![The keys in Settings > Library, labelled](../screenshots/settings-keys-labelled.png)

#### Or make keys.json

quickRS also reads a file called `keys.json`. It looks in the data folder
first, then in the quickRS folder (next to `quickrs.exe`). The file looks like
this:

```
{
  "psarc_key": "the PSARC key, 64 characters",
  "sng_key": "the SNG key for PC, 64 characters"
}
```

(For Mac psarcs add a line `"sng_mac_key": "..."`. Remember the comma at the
end of the line before it. *Save keys* in Settings keeps a Mac key that is
already in the data folder's `keys.json`.)

On Windows the easiest way is to start from `keys.example.json`:

1. Right-click `keys.example.json` in the quickRS folder, *Open with* >
   *Notepad*.
2. Replace each `<...>` with its key. Select from `<` to `>`, both included,
   and paste. Leave the quotes.
3. *File* > *Save as*. In *File name*, type `"keys.json"` with the quotes.
4. Save it in the quickRS folder.

If you type `keys.json` without quotes, Notepad saves `keys.json.txt`, and
Windows hides the `.txt`, so the file looks right but isn't. quickRS reads
`keys.json.txt` (and `keys.json.json`) too, so this no longer matters. To see
real file names anyway, in File Explorer choose *View* > *Show* > *File name
extensions*.

A key written as `0x1A, 0x2B, ...` works too.

quickRS checks its keys files every 2 seconds while it is open. If you make or
change `keys.json` while it runs, it reads the keys and the waiting songs
without a restart.


### Custom songs (CDLC)

Custom songs ("CDLC") are songs fans have charted themselves and share, for
example on CustomsForge. They are psarc files like RS's own, locked with the
same keys, so once your keys work they play like any other song:

* Put them in RS's `dlc` folder (or a folder inside it), or in any folder you
  add in Settings > *Library* > *SONG FOLDERS*. Then press `F5` in the library.
* A file whose name ends in `_p.psarc` is for PC, `_m.psarc` for Mac (that one
  needs the Mac SNG key, see above). quickRS plays both.
* They are made by fans, so some differ from RS's own charts (techniques
  written another way, say). If one is out of step with its own music, `,` and
  `.` move its notes, for that song only. If one looks wrong in quickRS but
  right in RS, please [report it](TROUBLESHOOTING.md#reporting-a-bug).


### The converter

The converter turns your psarcs into feedpaks. It is part of quickRS:
Settings (`F2`) > *Library* > *Convert songs to feedpaks*, and *Convert my
songs* in the setup's *Your songs* page. It is optional: quickRS plays psarcs
as they are. It reads your psarc files and never changes them, so RS keeps
working. It needs the keys this one time, because it has to read the psarcs;
it uses the ones saved in quickRS (see [Find my keys](#find-my-keys)). After
that the feedpaks play without keys.

**How long and how much disk:** about 2-3 seconds a song on a usual PC, so
about 40 minutes for 1,000 songs; you can keep playing meanwhile. A feedpak is
about the same size as its psarc (about 5 MB a song; 1,328 psarcs of 6.5 GB
made 6.9 GB of feedpaks), so you need about as much free space as your `dlc`
folder takes. You can stop it and run it again later: songs already converted
are skipped. (Feedpaks made by an older quickRS are made again once, so they
carry what newer versions use: each phrase's levels, the light show and the
section marks.)

![Settings > Library > Convert songs to feedpaks](../screenshots/converter.png)

1. Open Settings (`F2`) > *Library* and click *Convert songs to feedpaks*.
2. *From* is your song folders that hold psarcs (your `dlc` folder, usually).
   *Choose...* picks another folder; *Default* goes back.
3. *To* defaults to a `feedpak` folder next to `dlc`, which quickRS reads by
   itself. *Change...* picks another; it's added to your song folders when the
   conversion is done.
4. Press *Convert*. The line beside it counts the songs; *Stop* stops after
   the songs being converted. When it's done the feedpaks are in your library,
   and any song that couldn't be converted is listed with the reason. Run it
   again after you buy songs; only new ones are converted.

Without the window, from a command prompt in the quickRS folder (on a Mac,
`quickRS.app/Contents/MacOS/quickrs-cli`; on Linux,
`./quickRS-*.AppImage cli`):

```
quickrs-cli.exe convert-folder "C:\...\Rocksmith2014\dlc" "C:\...\Rocksmith2014\feedpak"
```
