quickRS for Linux
=================

A practice player for your own RS 2014 songs, played with your real guitar or bass. The Linux version is new: it
has been built and run on Ubuntu and Debian, but not yet tried on many real machines or audio interfaces. Please
tell us how it goes on yours (section 8).

You need: a 64-bit PC with a reasonably current distro (Ubuntu 22.04 or newer, Mint 21+, Debian 12+, Fedora 36+,
current Arch, and their relatives); a normal desktop (GNOME, KDE, Cinnamon, Xfce...) with PipeWire or
PulseAudio, which nearly every distro has; your guitar on an audio interface (or a Real Tone Cable, or a
microphone); and your own RS 2014 songs. quickRS comes with no songs and no RS keys.

The full guide, with pictures: https://github.com/arpan2711/quickRS-player (the docs folder there).


1. Run it
---------
    chmod +x quickRS-*-linux-x86_64.AppImage
    ./quickRS-*-linux-x86_64.AppImage
(or in your file manager: Properties > Permissions > "Allow executing as program", then double-click it).

To start it from your desktop's app menu like any other program: Settings (F2) > About > "Add quickRS to the app
menu" (it remembers where the AppImage is; press it again after moving the file).

If it doesn't start:
  - "libasound.so.2: cannot open shared object file": install ALSA's library (every desktop has it; a minimal
    install may not):  Ubuntu/Debian: sudo apt install libasound2t64   (older: libasound2)
                       Fedora: sudo dnf install alsa-lib    Arch: sudo pacman -S alsa-lib
  - "Library libxkbcommon-x11.so could not be loaded" (an X11 desktop such as Xfce on a minimal install):
                       Ubuntu/Debian: sudo apt install libxkbcommon-x11-0
                       Fedora: sudo dnf install libxkbcommon-x11    Arch: sudo pacman -S libxkbcommon-x11
  - a FUSE message and nothing else: run it as
        ./quickRS-*-linux-x86_64.AppImage --appimage-extract-and-run
    or use the .tar.gz instead: unpack it and run ./quickrs in its folder.
  - anything else: run it from a terminal and send what it prints, and the log (section 7).

The same file also holds quickRS's helper:
    ./quickRS-*.AppImage cli devices    what audio devices quickRS sees, and what it picks (useful in a report)


2. Your songs (from RS on Windows)
-----------------------------------------
quickRS plays RS's .psarc files (and feedpaks) straight from a folder. On Windows they are in
    C:\Program Files (x86)\Steam\steamapps\common\Rocksmith2014\dlc
(songs.psarc next to it, in the Rocksmith2014 folder, holds the on-disc songs). Copy the dlc folder to your Linux
home, for example ~/RS/dlc. A Windows drive that Linux can see works too: point quickRS at it there.

With Steam on Linux and RS installed through it (Proton), quickRS finds the dlc folder by itself, and "Find my
keys" (section 3) also looks in RS's Proton prefix and in ~/.wine for modding tools installed there.

Then in quickRS: "Add folder..." on the first-time setup's Your songs page, or in Settings (F2) > Library. If no
folder dialog appears (some minimal desktops have no file-picker service), quickRS says so: drag the folder from
your file manager onto quickRS's window instead, or install xdg-desktop-portal-gtk (or xdg-desktop-portal-kde on
KDE).


3. RS's keys (only for .psarc files)
-------------------------------------------
.psarc files are encrypted. quickRS needs the "PSARC key" and the "SNG key for PC": each is 64 characters of 0-9
and A-F, the same in every copy of RS; they are not a licence key. quickRS can't include them; they're
published in open-source RS modding tools.

  1. The first-time setup's Your songs page, or Settings (F2) > Library, scroll down to RS KEYS.
  2. "Find my keys" looks for them in RS modding tools on this computer (RSMods in the RS folder, the RS Custom
     Song Toolkit, CFSM, DLC Builder), in ~/.wine and in RS's Proton folder too. Those tools are Windows programs,
     so often there is nothing to find here. Then: "Load keys file..." takes a keys.json from a Windows PC, or
     paste the PSARC key and the SNG key (or a whole keys.json text into either box) and press "Save keys".

Or convert your songs once to feedpaks, which then play without keys: Settings (F2) > Library > "Convert songs
to feedpaks" (it needs the keys for that one run; about 2-3 seconds a song, and about as much disk space as the
.psarc files).


4. Plug in your guitar
----------------------
quickRS takes the guitar from your desktop's sound system (PipeWire or PulseAudio), the same as any other app:

  1. In your desktop's Sound settings, pick your audio interface as the INPUT device.
  2. In quickRS, Settings (F2) > Sound: "Automatic" or "System default input" should be picked. Automatic takes a
     Real Tone Cable directly, whatever the desktop's input is.
     Your interface may also be listed as "<its name> (direct)": that takes it straight from the hardware, which
     can be quicker, but only while nothing else uses it. If it says the device is busy, close the other program or
     go back to the system default.
  3. With a 2-input interface (Scarlett Solo and the like) the guitar goes in the instrument jack with INST on;
     quickRS finds the right channel from the signal, so strum a little.
  4. Calibrate (part of the first-time setup): guitar volume and tone knobs all the way up, hands off for 2
     seconds, then strum as hard as you can until the bar fills.

Delay between your strum and what you hear: PipeWire chooses its own buffer size. To try a smaller one while you
play (until the next restart), in a terminal:
    pw-metadata -n settings 0 clock.force-quantum 128
and to undo it:
    pw-metadata -n settings 0 clock.force-quantum 0
Please tell us whether this made a difference (section 8).


5. The first start
------------------
The first-time setup opens, three pages: Your songs (your song folders and RS's keys), Your guitar (input, output,
a level check, calibration and a short tune to play for the timing: about two minutes) and Done, whose EXTRAS card
has the optional things (the look, the note widget, NAM captures). Settings (F2) > About runs it again;
Settings (F2) > Sound > "Set up my guitar again" runs the guitar part alone.

Songs open with every note, and nothing changes the level by itself. Turn on Auto in the Teacher tile and each
phrase adapts as you play. To start new songs easier: Controls > Practise > "NEW SONGS START AT".


6. Updates
----------
quickRS looks for a new version at most once a day. It can't replace an AppImage by itself: on Linux "Update now"
opens the download page. Download the new AppImage, make it executable and put it in place of the old file (if its
name or place changed, press Settings (F2) > About > "Update quickRS in the app menu" once). Your settings and
scores are kept apart (section 7), so the new version finds them. Settings (F2) > About turns the check off.


7. Your data, and the log
-------------------------
Settings, scores, playlists and keys:  ~/.local/share/quickrs/   ($XDG_DATA_HOME/quickrs if you set it)
Backups (a copy a day, 7 kept):        ~/.local/share/quickrs/backups/   (Settings (F2) > About > "Restore...")
The log:                               ~/.local/share/quickrs/.quickrs-cache/quickrs.log
(Settings (F2) > About > "Show the log file" shows it; "Report a bug" there opens a GitHub issue with the
version and your system filled in.) Deleting ~/.local/share/quickrs starts quickRS afresh.


8. What to report
-----------------
Anything that's wrong, and also what works. Most useful:
  - your distro and desktop, and your audio interface;
  - whether quickRS started, and whether your guitar was heard (and on which input);
  - how the timing feels when you play along: fine, a little late, unplayable? With the pw-metadata tip above?
  - anything that looks wrong on screen;
  - the log (section 7), and the output of   ./quickRS-*.AppImage cli devices

Open an issue on
    https://github.com/arpan2711/quickRS-player/issues
(Settings (F2) > About > "Report a bug" opens one with the version and your system filled in.)
