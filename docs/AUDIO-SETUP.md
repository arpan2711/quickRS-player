Audio setup
-----------
**On a Mac or Linux?** This page describes quickRS 0.7.0, which is on Windows
first. The Mac and Linux versions are still 0.6.0, where the amp room, the
timing and some of the names here are different: read
[this page as it was for 0.6.0](https://github.com/arpan2711/quickRS-player/blob/v0.6.0/docs/AUDIO-SETUP.md).

quickRS listens to your guitar to score your notes, drive note by note and
ear mode, and record takes. It needs a guitar input and an output. Both are
picked automatically; Settings (`F2`) > *Sound* shows what was
picked and lets you choose something else.

* [The guided setup](#the-guided-setup)
* [Inputs](#inputs)
* [ASIO, WASAPI and Turbo](#asio-wasapi-and-turbo)
* [Calibrating your input](#calibrating-your-input)
* [Hearing your guitar](#hearing-your-guitar)
* [How loud everything is](#how-loud-everything-is)
* [The rig in a song](#the-rig-in-a-song)
* [The amp room](#the-amp-room)
* [NAM captures](#nam-captures)
* [Timing](#timing)


### The guided setup

*Set up my guitar again*, in Settings > *Sound*, walks you through everything
on this page in a couple of minutes. It's also the *Your guitar* page of the
[first-time setup](INSTALL.md#the-first-start).

Every step has *Back*, *Skip* and *Next* (or `Backspace`, `S` and `Enter`).
`Esc` leaves.

1. **Pick your guitar's input.** Plug the guitar in first. *Automatic* picks
   the best input it finds; pick yours if it chose wrong. On an interface,
   pick the channel the guitar is on, or leave it on *Automatic* and play a
   few clear notes.
2. **Pick where you hear it**: speakers or headphones. Left on *Automatic*,
   the output follows your guitar's interface.
3. **What's plugged in?** *Instrument straight in* (a guitar cable into an
   interface, or a Real Tone Cable: quickRS gives it its tone), *Amp
   modeller or processed* (heard as it comes in), or *Microphone*; and
   whether it's a guitar, a bass or a 5-string bass. *Automatic* guesses from
   the device's name.
4. **Is it working?** Play and watch the meter. It says, in words, whether
   nothing is coming in, it's very quiet, it's a good level, a little hot, or
   clipping, and what to turn. If it clips, turn the gain knob on your
   interface down until its light stays off on your hardest strum.
5. **Calibrate.** See [below](#calibrating-your-input). About 10 seconds.
6. **Your input settings.** What calibration recommends: the boost and the
   note sensitivity, as sliders, with meters that move as you play. Leave
   them, or move them and press *Back to recommended* to undo.
7. **Check the open strings.** Play them one at a time; each lights up when
   quickRS hears it. With a song open it asks for that song's tuning (and
   capo); otherwise pick E standard, Eb, D or Drop D.
8. **All set.** A summary of what was set. If you skipped something that
   matters, such as calibration, it says so and offers it again. On Windows,
   when it would bring your sound back noticeably sooner, it may also offer
   [Turbo](#asio-wasapi-and-turbo): *Try it* or *No thanks*.

There's no timing step: quickRS learns your [timing](#timing) from the songs
you play.

With a Real Tone Cable the setup says *Found your Real Tone Cable* and starts
at step 4: there's nothing to pick.

Everything is saved for that input. Plug in another and set it up the same
way.


### Inputs

**Real Tone Cable.** Plug it in. quickRS picks it the way RS does. Its
signal is a dry guitar, so you hear it through quickRS's tones.

**An audio interface** (Focusrite, Behringer, and so on). Plug the guitar into
an instrument (Hi-Z or INST) input. quickRS finds which channel the guitar is
on from the first clear notes you play; *Channel* in Settings > *Sound*
sets it by hand.

**An amp modeller or multi-effects over USB.** It works like an interface.
Set *This input is* to *Amp / modeller* so quickRS plays your sound as it is
and doesn't put its own amp on top.

**A microphone**, for an acoustic guitar or an amp in the room. Set *This
input is* to *Mic*: it's heard as it is, and plucks count over the room's
noise. Calibrate it (below); the room's noise matters more than with a cable.
Hearing a mic back through speakers would howl, so that's off until you turn it
on (`M`).

If quickRS can't tell what an input is, Settings > *Sound* asks *What's plugged
in?*, and you don't hear your guitar until you answer.

If you already set up RS with RS_ASIO, *Start on my RS setup* (Settings >
*Sound* > *RS2014 setup*) picks the same devices.

Plugging in and out while quickRS is open is fine: the song keeps time, and a
new guitar input is offered to you.

On a Mac the first use of an input brings up macOS's microphone question. See
[INSTALL](INSTALL.md#macos). On Linux, pick your interface in your desktop's
sound settings and leave quickRS on *Automatic*, which takes a Real Tone Cable
directly and otherwise the system's default input. See
[INSTALL](INSTALL.md#linux).


### ASIO, WASAPI and Turbo

These are Windows ways of talking to a sound device. You usually don't need
to choose: the device lists say which is which (*ASIO: lowest delay*,
*Windows shared*).

* **ASIO** is the interface maker's own driver, and usually the lowest
  delay. quickRS picks it when your interface has one.
* **WASAPI** ("Windows shared") works with every device, and other programs
  can play sound at the same time.
* **Turbo** takes the output device for quickRS alone: what you play comes back
  sooner, but other programs go silent while quickRS plays. It's off unless
  you turn it on: the first-time setup's *Your guitar* page shows what it would
  save on your PC, and the switch is in Settings > *Timing* > *REDUCE DELAY*
  and on the *Output* card in a song. Crackles with it on? Turn it off again.

*Buffer*, beside it in *REDUCE DELAY*, sets the block size. Smaller is less delay; if you
hear crackles, make it bigger. Settings > *Sound* counts audio glitches (sound
that wasn't made in time) since quickRS started, so you can see whether a
change helped.

quickRS tries each ASIO driver in a separate helper before using it, so a
driver that crashes can't take quickRS with it. A driver that crashed is left
out until quickRS restarts, and Settings > *Sound* > *All devices* names it;
the interface usually still works as *Windows shared*.

On macOS quickRS uses Core Audio, and on Linux your desktop's sound system
(PipeWire or PulseAudio); ASIO and Turbo don't apply there.


### Calibrating your input

Each input keeps its own level settings. Calibrate once per input, and again
after you change the interface's gain or the guitar. It works the way
RS's does: quickRS listens to your loudest playing and sets the level
from it, so nothing clips and soft notes still count.

It's step 5 of the [guided setup](#the-guided-setup), or on its own:
Settings > *Sound* > *INPUT LEVEL* > *Calibrate*, or *Calibrate* on the *Input*
card in a song.

1. Set your interface's gain so its light never goes red on your hardest
   strum. If it clips, turn the gain down.
2. Turn your guitar's volume and tone knobs all the way up.
3. Press *Calibrate* (in the guided setup, `C` does it too).
4. Take your hands off the strings. It listens to the quiet for 2 seconds.
5. A count of 3, 2, 1, then *Go*: strum as hard as you can on all strings,
   again and again, until the bar fills.

It then recommends:

* **Input boost**: brings your guitar to the level quickRS's amps and tones are
  voiced for.
* **Note sensitivity**: how loud a pluck has to be to count. It's set under
  your soft playing and above your room's noise and hum, so plucks count and
  hum doesn't.

In the guided setup both are shown as sliders, with meters, so you can play and
adjust them; *Back to recommended* puts them back. In Settings > *Sound* the
boost is under *ADVANCED* > *Input boost by hand*, and *Back to what Calibrate
found* undoes a change.

If the interface clipped, or the input is very quiet, it says so and asks you
to change the gain on the interface and calibrate again. It can add up to
24 dB, no more.

*This input is* tells quickRS what it's hearing: *Dry guitar* (quickRS's tones
apply), *Amp / modeller* (heard as it is) or *Mic* (heard as it is, plucks
counted over the room's noise). *Auto* guesses from the device's name.

![Input level, labelled](../screenshots/input-level-labelled.png)


### Hearing your guitar

`M` turns your guitar on and off in the output (*Hear my guitar* in Settings >
*Sound*). Settings > *Tone* picks what it sounds like:

* **Tone outside songs**: *Your sound* (your own rig, from the amp room),
  *Clean*, *Crunch* or *Lead*. *Other* has more, with *As is*: your amp or
  modeller's own sound, nothing added.
* **In songs**: *The song's own tone*, or the tone you picked above.

In a song, `T` steps through the tones and `Shift+T` lists the song's own tones,
your sounds and the ready-made rigs.


### How loud everything is

The three knobs at the bottom right of the player are your guitar (`7` `8`), the
song (`9` `0`) and the master volume (`Shift+9` `Shift+0`), which moves both
together.

quickRS evens things out for you. A song's tones all play at about the same
loudness, and so do the amp room's rigs. Loud songs are turned down to match
the rest (never up): *Even out song levels* in Settings > *Sound* turns that off,
or sets how quiet "even" is.


### The rig in a song

The *Rig* card shows what your guitar is playing through: a chain of pedals,
amp, cab and effects, each drawn after the kind of unit it models. An RS song
brings its own rig, with its amps and pedals matched to quickRS's models, and
changes tone where the chart does.

* The song's tones are keys along the card. Click one to stay on it; *FOLLOW*
  goes back to changing with the song.
* Click a unit for its knobs, double-click to turn it off or on, drag to move
  it, `+` to add one. Your changes are kept for that song.
* The name at the top (or `Shift+T`) lists other sounds to play the song
  through. *Play the song's tone* goes back to its own.
* Hold *DRY* to hear your guitar without the rig.
* The expand key opens the rig in the [amp room](#the-amp-room). The song waits
  at its bar.

![The rig in a song, labelled](../screenshots/pedalboard-labelled.png)


### The amp room

A place to try sounds and just play. Open it with the *Amp Room* button at the
foot of the sidebar, `A` on Home, or `F3` from Home, the library or a song.

**Pick a rig and play.** The list at the left has 30 ready-made ones, 22 for
guitar and 8 for bass, all at the same loudness, each with a line on what it's
for and something to try. `↑` `↓` step through them. *Mine* has the ones you
saved, and *Songs* the tones from your songs. None of them needs a NAM capture.

![The amp room: the rigs at the left, the gear along its cable, and the easy knobs under it](../screenshots/amp-room.png)

**Change it.** Your gear stands in the middle, along its cable.

* The **easy knobs** are for the whole rig: *Gain*, *Bass*, *Middle*,
  *Treble*, *Space* and *Level*. *Make it* does it in words: *Dirtier*,
  *Cleaner*, *Brighter*, *Warmer*, *More space*, *Drier*.
* **Click a piece** for its own knobs, its back panel and what it is. Hold `W`
  to hear the rig without it. Drag a piece to move it, double-click to turn it
  off, `+` to add one (12 at most).
* **All your gear** (`C`) lists every amp, pedal, cab and effect. Search by
  name, by sound, or by a player or a song. The play key lets you hear a piece
  in your rig before you put it in, at the same loudness.
* **Compare** switches between your changes and the rig you started from.
  *Put back* drops your changes, *Undo* (`Ctrl+Z`) the last one, and *Save*
  (`Ctrl+S`) keeps them. Change a rig and wander off, and it waits for you in
  *Mine*: nothing is lost.

![All your gear, over a rig: hear a piece in your rig before you put it in](../screenshots/amp-room-gear.png)

**Play and turn knobs at once.** *Loop my riff* (`L`) loops the last thing you
played while you change the sound. Start playing and it waits for you; `L`
again ends it.

**Record** (`R`) starts a take and `R` again stops it. *Takes* lists them: hear
one again, drag across it to loop a part, or play it through another rig (each
take keeps your dry guitar too). They are WAV files in your
[recordings folder](PLAYING.md#recording).

Along the foot are your guitar's meter with *Set level*, a noise gate, a tuner
and the volume. `?` shows every key.

**From a song** (`F3`, or the Rig card's expand key) the song waits at its bar.
What you change on the song's own rig is kept for that song. Another rig is
only on trial until you press *Use in this song*. *Back* counts you in where
you left off.


### NAM captures

A NAM capture is a recording of how a real amp or pedal behaves (a Neural Amp
Modeler file, `.nam`); a cab IR (`.wav`) does the same for a speaker cabinet.
They're optional: quickRS's own amps play every song without them. Anything
NAM in quickRS wears a violet *NAM* badge.

Settings (`F2`) > *Tone* > *NAM captures* sets them up (it's also on the
first-time setup's *EXTRAS* card):

* **Get them on TONE3000.** It's free, but the first time quickRS asks for a
  key from your own TONE3000 account: sign in on tone3000.com, open
  *Settings* > *API Keys*, create one, copy the publishable key (it starts
  `t3k_pub_`) and paste it where quickRS asks. After that,
  *Pick an amp...*, *Pick a pedal...* or *Pick a cab IR...* opens TONE3000 in
  your browser, and what you pick there downloads into quickRS by itself.
* **Or use your own files**: *Add files...* or *Add a folder...* (many at
  once), drop them on the window, or copy them into the captures folder and
  press *Look for new files*. No account needed.
* **In songs**, *Use them for songs* says whether a song's tone plays on your
  captures where you have a matching one, or on quickRS's own models. A song
  never goes silent if a capture is missing.
* **In the amp room**, open an amp, a pedal or a cab, press *Change...* and pick
  *Your captures*: all of them, with a search. You can use two cab IRs
  together.

If a capture sounds too clean or too dirty, set *Interface reference level*
there (raise it if too clean, lower it if too dirty), after
[calibrating](#calibrating-your-input). Crackles with captures on: each one
takes about a fifth of a processor core, so try a bigger *Buffer* or fewer
captures.


### Timing

You shouldn't have to do much here. With *Auto calibrate from my playing* on
(it is, to begin with), quickRS learns how long your guitar takes to reach it
from the songs you play at full speed. When it changes something the results
card says so, with *Undo*.

If something still looks off, Settings (`F2`) > *Timing* has the rest:

* **Your right notes are marked late or early.** Change *Guitar latency*:
  *Longer* (`Ctrl+.`) if they're marked late, *Shorter* (`Ctrl+,`) if early, 5 ms
  a press (with `Shift`, 1 ms). Setting it by hand turns the automatic one off.
* **The picture is ahead of or behind the sound.** Press *Start* by *Screen* and
  move the slider until the flash and the click happen together, then *Use
  this*. On a TV, turn on its Game Mode first.
* **One song is out of step with its own music.** Some custom songs are charted
  a little off. While that song plays, `,` moves its notes earlier and `.`
  later. *Chart sync* is kept for that song only.
* **What you play comes back too late.** That's *REDUCE DELAY*: see
  [ASIO, WASAPI and Turbo](#asio-wasapi-and-turbo).

![Settings > Timing](../screenshots/settings-timing.png)
