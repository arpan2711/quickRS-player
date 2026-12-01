Playing
-------
Pick a song in the library and press `Enter` (or `Shift+Enter` to pick the
part). `Space` plays and pauses. `Esc` goes back to the library. Every button
shows its key (on a Mac, Ctrl is Cmd); `F1` (or `?`) shows every key on one sheet, and the
[README](../README.md#keyboard-shortcuts) has the full list.

![The player, labelled](../screenshots/player-labelled.png)

* [The tab](#the-tab)
* [The highway](#the-highway)
* [Loops and slowing down](#loops-and-slowing-down)
* [Selections and licks](#selections-and-licks)
* [Note by note](#note-by-note)
* [Ear mode](#ear-mode)
* [Scoring](#scoring)
* [Takes](#takes)
* [Recording](#recording)
* [Synth or real guitar](#synth-or-real-guitar)
* [Pitch and stems](#pitch-and-stems)
* [What's switched on](#whats-switched-on)
* [Tiles](#tiles)


### The tab

The whole part as pages of tab. The current bar is lit, the cursor moves
through it, and the next notes are ringed. The row you're on sits near the top
so you see what's coming. Scroll away and the page waits; it follows again
after a few seconds of playing. Click anywhere to jump there.

* `↑` `↓` zoom.
* `Alt+←` `Alt+→` make bars narrower or wider; `Alt+↑` `Alt+↓` move the
  strings further apart or closer. `Alt+0` puts both back.
* `C` compact rows: more rows on screen.
* `F` full-screen tab: no header, transport or console. `F` or `Esc` leaves.
  `F11` makes the window itself full screen.
* `N` rhythm notation under the tab.
* `S` sight reading: standard notation over each row of tab, then notation
  alone, then back to tab (also the staff key on the toolbar). Guitar is
  written on a treble clef an octave up, as guitar music is; bass on a bass
  clef.
* `A` / `Shift+A` next or previous part; `1`-`6` pick one.
* `Ctrl+↑` / `Ctrl+↓` harder or easier, like Rocksmith's difficulty.

The same controls are on the toolbar in its own row over the tab. Its first
key is *RS Highway* (`V`); then zoom, bar width, string spacing, and round keys
for compact rows, chord numbers, notation and full screen.

![The tab toolbar](../screenshots/tab-tools.png)

![The full-screen tab](../screenshots/tab-full.png)


### The highway

`V` swaps the tab for a Rocksmith-style 3D note highway (or click *RS
Highway*, the first key on the tab's toolbar). `V` again, or the same key on
the highway's toolbar, goes back.

The highway is drawn through one camera, as Rocksmith's is. Each note
travels along its own string toward you and reaches it at its fret. Chords
come as a box with the fingers ringed, and a chord played again as a
staircase. Hits light up, misses say MISS. The camera follows the hand's
position the way Rocksmith's does: it only pans and moves in or out, seldom
and early. On the highway's own toolbar:

* *Speed*: how far apart the notes are. Turning it up spreads them out but
  never makes them show up later.
* *Size*: the notes bigger or smaller (the camera closer or further).
* *Camera*: *Rocksmith*, or *Steady*, which holds a view as long as it can.
* Invert (`I`): low E at the bottom instead of the top.
* Chord names as charted or as numbers in the song's key, and the background
  (Live, Still or Plain).
* Full screen (`F`): the highway fills the whole window, with your score in a
  tile at the top right. Hover the tile for its fold key: it folds to a strip
  with the score and accuracy.

Technique marks ride on the notes: hammer-ons and pull-offs (also to open
strings), palm mutes, harmonics, taps, slides, bend arrows with their amount,
and a white frame around an accented note.

![The highway, labelled](../screenshots/highway-labelled.png)

![The highway with the strings inverted](../screenshots/highway-inverted.png)


### Loops and slowing down

* `[` and `]` set the loop's start and end. They snap to the beat, and each
  pass has a short lead-in.
* `L` loops the section you're in. `\` clears the loop.
* `PgUp` / `PgDn` go to the previous or next section. Click the section name
  over the seek bar for a list.
* `=` and `Ctrl+=` speed up and slow down, 25% to 150%. The pitch stays the
  same.

The *Controls* key at the bottom right opens all of this: the speed and
difficulty dials, the loop keys, and *Level up after a clean loop*, which
raises the difficulty each time you play the loop cleanly.

![The practice controls, labelled](../screenshots/controls-labelled.png)

![A loop, labelled](../screenshots/loop-labelled.png)


### Selections and licks

`Ctrl+drag` across bars (or `Ctrl+click` one bar) to select them. A small
toolbar appears:

* *Play* (`P`) plays the selection once, *Loop* repeats it.
* *Slow* (`S`) takes it to 70%, then 50%.
* The key on the left picks what you hear: a synth guitar playing exactly
  what's written, or the song's own recording.

`Ctrl+S` saves the selection (or else the loop) as a lick. The *Saved licks*
page, in the sidebar under Home, lists them with song, part, section and bars.
`Enter` opens one with the loop set; `Del` deletes it.


### Note by note

`W`, or the small lamp above the transport. The song stops at each note or
chord and waits until you play it, then goes on. Practise at your own speed,
with the band.

The lamp is a dark garnet when note by note is off. It lights up when it's on,
and breathes while it waits for you. On the tab, the note it waits for
breathes too, and a wrong note rings red.

* `Enter` skips the note it's waiting on.
* `Space` pauses for real.
* Seeking carries on from the new place.

Note by note isn't scored, and loops don't level up while it's on. It turns
itself off if the guitar input goes away.

![Note by note, labelled](../screenshots/note-by-note-labelled.png)

![A wrong note while it waits](../screenshots/note-by-note-wrong.png)


### Ear mode

`H` hides the tab's notes. Each one appears when you play it right. Use it to
work a part out by ear with the song as your guide.

![Ear mode](../screenshots/ear-mode.png)


### Reviewing a run

This is experimental. After a song, *Review* on the results card (or `E` at any time in the
song) opens the run's review:

* At the top, the accuracy of the run, what it would be with the listed
  parts clean, and a short write-up.
* A map of every bar, red where notes were lost, with a lane under it naming
  each bar's part. Click any bar to practise its part.
* The parts that cost the most notes, worst first. A part is a riff or phrase
  found by what repeats in the song (not by the chart's section names), so a
  riff that plays 14 times is listed once, at the time you played it worst.
  Each row has a small tab of it.

Click a part (or `Enter`) to loop it. Every practice tool still works. A strip
at the foot of the tab shows which part it is, its passes and best, and keys
for continuous mode, the previous and next part, the list, and stop.

The last 4 runs of each song and part are kept. The list in the review's
header picks one. `E` on a song you've only just opened shows the newest saved
run.

### Continuous mode

`O` on any loop (or the first key on the review strip) plays the loop over and
over: its end runs straight into its start, with no count-in, and every pass
is scored. A panel shows the last pass, the pass so far, the best three, clean
passes in a row, and a bar for each pass.

A score panel beside it counts up as you play. A hit is 100 and late or early
is 50, times a multiplier that goes up a step every 8 notes in a row (to 4x)
and back to 1x on a miss. A pass with no misses adds a quarter, a perfect pass
doubles it (more for perfects in a row), with confetti. Level-up is off while
it's on, so passes stay comparable. `O` again, or clearing the loop, stops it.

### Scoring

As you play, each note is judged: green for a hit, orange for early or late,
red for a miss. At the end a card gives accuracy, score, hits, early and late
notes, misses, and your best three runs for that part. Its close key (or
`Esc`) hides the card and leaves you on the song, to play it again;
`Backspace` goes to the library.

A chord is one hit or one miss, as in Rocksmith. It counts when at least half
its notes sound (both notes of a double stop), so up-strums and loose
down-strums count, while a wrong shape doesn't.

For good scoring, [calibrate your input](AUDIO-SETUP.md#calibrating-your-input)
and check [timing](AUDIO-SETUP.md#timing).


### Takes

`Ctrl+R` records a take of the loop (or the selection): a count-in, the loop
once at the speed you're at, then an analysis. `Ctrl+R` again stops it. (`R`
on its own [records what you hear](#recording).)

The result card shows accuracy and timing, the bars coloured by how they went
(click one to go there), and the problems in words, by bar number. On the tab,
your notes are drawn over the chart: right, early, late, wrong (with the fret
you played) and missed. `B` plays the take back over the song.

The analysis is done on your computer, without AI or a server. When it can't
hear a note clearly (a quick hammer-on, a muted strum) it gives you the benefit
of the doubt.

Takes are saved as WAV files in the takes folder, the last 10 per passage.
It's the data folder's `takes` folder unless you pick another in Settings >
*Library* > *RECORDINGS*.

![A take, labelled](../screenshots/take-labelled.png)


### Recording

`R` records what you hear: the song (or the synth) and your
guitar through the rig, the whole mix, to a WAV file. It works in a song and
in the [amp room](AUDIO-SETUP.md#the-amp-room).

* `R` starts. While it runs, a red lamp, the time and the keys show.
* `R` again pauses, and `R` once more carries on in the same file.
* `Shift+R` stops and saves it. A notice gives the file's name and *Open
  folder*, which opens the folder with the file selected.

![Recording: the rec lamp, the time and the keys](../screenshots/recording.png)

The garnet *rec* key above the transport does what `R` does. Leaving the song
or the room stops and saves the recording too. Your guitar is in it even when
you've turned off hearing it (`M`). Any length works.

While it runs, the recording is written to quickRS's own cache folder. It
appears in your recordings folder when you stop it, as a complete file that
any player or editor can open, so the folder only ever holds finished
recordings. A recording under a second long isn't kept. If quickRS closes
unexpectedly mid-recording, the next start repairs what was recorded and puts
it in the folder with *(recovered)* in its name.

A recording from a song is named after the song, then the date and time:
`Reptilia - quickRS 2026-10-29 14-03-22.wav`, so a folder sorted by name keeps
a song's recordings together. From the amp room it's
`quickRS <date> <time> <rig>.wav`. They go to a `quickRS Recordings` folder in
your Music folder (or Documents, if there is no Music folder). Settings >
*Library* > *RECORDINGS* has *Change...*, *Open* and *Default* for it.

A recording isn't scored or checked; for that, use a [take](#takes).


### Synth or real guitar

`G` (or the *synth / real* key above the transport) swaps the
recording's guitar for quickRS's synth playing exactly what the tab says for
the part you're on. `G` again brings the real recording back. The choice is
remembered.

For a feedpak with stems, the part's own stem is left out and the synth takes
its place. For a song without stems (every psarc), the song is turned down and
the synth plays over it, since the recording's guitar can't be taken out.

Speed, loops, seeking and pitch shift work as usual. After a change of part,
difficulty or sync the synth is made again, which takes a moment; the old one
plays until then.


### Pitch and stems

Both are in *Controls* > *PITCH & STEMS* (just *PITCH* for a song without
stems).

![The PITCH & STEMS group, labelled](../screenshots/stems-labelled.png)

(The picture is from a small example pack with guitar, drums, vocals and click
stems.)

**Pitch.** `Shift+↑` and `Shift+↓` (or *Higher* and *Lower*, or the `−` and
`+` of *TRANSPOSE* in the header, beside the tuning) move the song up
or down a semitone at a time, from 12 down to 12 up. *Original pitch* puts it
back. The tab stays as written: the frets don't change, only what you hear.
Scoring, the tuner's *this song* tuning, the synth guitar and takes all expect
the shifted pitch, so you can play a song in E standard along with a record
tuned down a half step, or use a capo and play the tab's shapes. Pitch shift
works together with slow-down. A change takes a moment: the old version plays
until the new one is ready.

![TRANSPOSE in the header: as written, and two semitones up](../screenshots/transpose.png)

**Stems.** A feedpak can carry the song as separate stems: guitar, bass,
drums, vocals and so on. quickRS plays all of them together. For each stem
you get on/off, a level (`−` and `+`) and *SOLO*; a muted stem stays silent
even when soloed. Turn the guitar down to play the part yourself, or solo the
bass to hear what it's doing. *Stems as the pack sets them* goes back to the
pack's own mix (when the pack has a full mixdown, that plays then).

Psarcs have one mixed track, so they have pitch but no stems.

The pitch and the mix are remembered per song.


### What's switched on

The player shows what you've changed. Red means something is taken away: with
your guitar muted (`M`) the GUITAR knob reads MUTED. Amber means something is
changed from normal: the speed knob off 100%, a pitch shift (the header's
*TRANSPOSE* shows the amount and what to tune to), a loop, a tone picked
with `T`, an easier difficulty, a sync or guitar timing change.

The lamps above the transport (note by note, loop, ear mode, take) can be
clicked, and so can the *synth / real* and *rec* keys after them. A key that
does something shows its keycap and what it did at the tab's foot.


### Tiles

The console at the right has tiles: note and chord (on a piano or the guitar
neck), lyrics (`Y`), score, a tuner, and the
pedalboard (`Shift+T` lists your saved sounds there). Drag a tile to move
it; its close key hides it; *Tiles* brings it back. Hover a tile and the grey
key beside its grab bar folds it to a slim strip; click the strip to open it
again.

When a song has lyrics, the tab and the staff also carry a lyric line: each
word under the note it is sung on, between the staff and the tab (under the
tab when the staff is off). The word being sung is lit, as in the Lyrics tile.
A syllable that runs on into the next ends with a hyphen.

![The lyric line between the staff and the tab](../screenshots/lyric-line.png)

The line can be turned on or off: Settings (`F2`) > *Display* > *SONG SCREEN* >
*Lyrics: under the notes*, next to the Lyrics tile's own switches. It is on
unless you turn it off, and rows only get taller in songs that have lyrics.

![Settings > Display, with the Lyrics: under the notes switch](../screenshots/lyric-line-setting.png)

**The tuner** opens on the song's own tuning (what it sounds like, with a pitch
shift) and works out by itself whether you're on guitar or bass: a bass part
gets a bass tuner, with five strings if Settings has a 5-string bass. The dots
beside *TUNER* pick its face: rack lamps, a needle meter, a strobe, a pedal, or
the digital one (also in Settings > *Display*). Click a string to tune that one
alone, however far off it is; click it again to go back. The sliders key opens
the string editor: up and down keys set any string to any note (a dropped
string for a song the chart has in standard, say), and the round arrow goes
back to the song's tuning.

The note widget is a small window that stays on top of everything: the note
you're playing, the key quickRS thinks you're in, and that key's scale on the
whole neck. Click the scale to make it big. Right-click hides it. Turn it on in
the first-time setup or in Settings > *Sound* > *Note
widget*.
