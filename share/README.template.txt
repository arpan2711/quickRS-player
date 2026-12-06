quickRS {{VERSION}}
{{RULE}}

A practice player for your own RS 2014 songs, played with your real guitar or bass: scrolling tab or a 3D
highway, a teacher that can adapt each phrase to your playing, loops, slow-down, note by note, takes that show
what you got wrong, and an amp room to build your own sound.

You need: Windows 10 or 11 (64-bit), your guitar (a Real Tone Cable, an audio interface, or a mic), and your own
RS 2014 songs. quickRS comes with no songs and no keys.

The full guide, with pictures: https://github.com/arpan2711/quickRS-player (the docs folder there). This zip is
the Windows version; the Mac and Linux downloads are on the same release page.


Start in 3 steps
----------------
  1. Keep this folder (the one with quickrs.exe in it) somewhere you can write to: Documents, Desktop, another
     drive. Not C:\Program Files: quickRS couldn't update itself there.
  2. Double-click quickrs.exe (Windows may show it as just "quickrs"). Windows may say "Windows protected your PC":
     click "More info", then "Run anyway". It says that because quickRS isn't signed with a paid certificate,
     not because anything is wrong with it. Windows remembers your choice.
  3. The first-time setup opens, three pages:
       - Your songs: the folders quickRS reads (RS's dlc folder in Steam is usually found already) and RS's keys
         (press "Find my keys" if songs need them). You can also convert the songs to feedpaks there later: that
         needs the keys once, then they play without them.
       - Your guitar: plug in, play a little; about two minutes.
       - Done: what's set, and EXTRAS you can add any time (the look, Turbo low latency, the note widget, NAM
         captures).
     Then pick a song, press Space and play. Settings (F2) > About runs the setup again.

For a Desktop shortcut: in quickRS, Settings (F2) > About > "Create desktop shortcut" (or right-click
make_shortcut.ps1 and choose "Run with PowerShell").

What's here: quickrs.exe (the player), quickrs-cli.exe (command-line tools), keys.example.json, make_shortcut.ps1,
this file, licences.


Your songs
----------
quickRS plays your .psarc files straight from RS's dlc folder (with Steam it's usually
C:\Program Files (x86)\Steam\steamapps\common\Rocksmith2014\dlc), and feedpaks, an open one-file-per-song format.
You don't need to convert anything. Settings (F2) > Library > SONG FOLDERS: "Add folder..." (or drag a folder onto
the window), "Remove", "Rescan folders" (F5).

Custom songs (CDLC), the fan-made songs people share, are .psarc files too and use the same keys: put them in the
dlc folder or any song folder and they play like the rest.


RS's keys (only for .psarc files)
---------------------------------
.psarc files are locked with two keys, the same in every copy of RS. They are not a licence key and have nothing to
do with your Steam account. quickRS can't include them. Feedpaks don't need them.

The easy way: "Find my keys" (on Home when songs are waiting, in the setup's Your songs page, or Settings (F2) >
Library > RS KEYS) reads them from an RS modding tool on this PC: RSMods in the RS folder, the RS Custom Song
Toolkit, CFSM or DLC Builder. Songs are read straight away. No tool on this PC? Install RSMods (free, for RS on
Steam: https://github.com/Lovrom8/RSMods/releases; the "Get RSMods..." key opens it), then press Find my keys again.

Otherwise paste them in Settings (F2) > Library > RS KEYS and press "Save keys", or use "Load keys file...". Or open
keys.example.json in Notepad, replace each <...> (from < to >, both included) with its key, and save it as keys.json
in this folder (keys.json.txt works too).


Plug in your guitar
-------------------
The Real Tone Cable works as it does in RS: plug it in and quickRS picks it. Audio interfaces (ASIO or Windows
shared), amp modellers and microphones work too. Settings (F2) > Sound shows what's picked; "Set up my guitar again"
walks you through it. If it feels late: Settings (F2) > Timing > "Calibrate timing...".


Playing
-------
Songs open with every note, and nothing changes the level by itself. Turn on Auto in the Teacher tile and each
phrase adapts as you play: one you struggle with eases off a little (its left-out notes drawn faded) and steps up
as you play it cleanly. To start new songs easier: Controls > Practise > "NEW SONGS START AT".

Drag across bars on the tab to loop them; right-click a bar for more. The Tiles | Controls switch at the bottom
right has the speed, the loop, the click, note by note and the rest (Practise), your sound (Sound) and how the tab
and highway look (View, where "Export ... as PDF" is too). On Home, A opens the amp room; its Tutorial key builds
your first sound with you.

NAM captures (recordings of real amps and pedals) are optional: Settings (F2) > Tone > NAM captures. Downloading
them needs a free TONE3000 account; your own .nam files need nothing.


Convert to feedpaks (optional)
------------------------------
quickRS can turn your .psarc files into feedpaks, which play without keys from then on: Settings (F2) > Library >
"Convert songs to feedpaks" (or "Convert my songs" in the setup's Your songs page). It uses the keys saved in quickRS
for that one run and never changes your .psarc files. From is your song folders with .psarc files, To is a feedpak
folder next to dlc (or one you choose); press Convert. It takes about 2-3 seconds a song (about 40 minutes for 1,000
songs), and the feedpaks need about as much disk space as the .psarc files (about 5 MB a song). You can keep playing
meanwhile. The feedpaks join your song folders when it's done. Songs already converted are skipped, so you can stop
and carry on later. From a console: quickrs-cli convert-folder "<songs folder>" "<feedpak folder>".


Updates, bugs, your data
------------------------
quickRS looks for a new version at most once a day and asks before it downloads anything (Settings (F2) > About).
An update replaces the program files only: your keys, settings, scores and sounds stay.

Backups: quickRS copies your settings, scores and bests once a day (7 days are kept) and before each update.
Settings (F2) > About > YOUR DATA - BACKUPS > "Restore..." brings one back.

Report a bug: Settings (F2) > About > "Report a bug" opens a GitHub issue with your version and system filled in;
"Show the log file" finds the log to attach. Or https://github.com/arpan2711/quickRS-player/issues

Settings, scores, playlists, licks, saved sounds, saved keys and takes are in %APPDATA%\quickRS\data (paste that into
File Explorer's address bar). If a config.json or userdata.json is in this folder (or a "quickRS Data" folder in
it), that folder is used instead: a portable install. Recordings (R) go to "quickRS Recordings" in your Music folder.


Keyboard
--------
Every button shows its key; in a song, F1 (or ?) shows them all. F2 settings, F11 full screen, Space play / pause,
Esc back. Drag across bars to loop them (right-click for more), Ctrl+R records a take of the loop and checks it,
R records what you hear, V shows the RS Highway, F full screen, W note by note, E reviews the run, Shift+M the click,
Ctrl+Up / Ctrl+Down harder / easier.


Command-line tools: quickrs-cli.exe --help. quickrs.exe --silent starts without any sound device.
Licences are in the licences folder: quickRS is MIT, the fonts are SIL OFL, and ww2ogg's codebooks are BSD.
quickRS isn't made by or connected with Ubisoft. Rocksmith is a trademark of Ubisoft Entertainment.
quickRS is free, but vibecoding isn't: https://ko-fi.com/arpanmitra
