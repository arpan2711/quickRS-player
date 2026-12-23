Audio setup
-----------
quickRS listens to your guitar to score your notes, drive note by note and
ear mode, and record takes. It needs a guitar input and an output. Both are
picked automatically; Settings (`F2`) > *Sound* shows what was
picked and lets you choose something else.

* [The guided setup](#the-guided-setup)
* [Inputs](#inputs)
* [ASIO, WASAPI and Turbo](#asio-wasapi-and-turbo)
* [Calibrating your input](#calibrating-your-input)
* [Hearing your guitar](#hearing-your-guitar)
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
3. **What's plugged in?** *Guitar straight in* (a guitar cable into an
   interface, or a Real Tone Cable: quickRS gives it its tone), *Amp
   modeller or processed* (heard as it comes in), or *Microphone*; and
   whether it's a guitar or a bass. *Automatic* guesses from the device's
   name.
4. **Is it working?** Play and watch the meter. It says, in words, whether
   nothing is coming in, it's very quiet, it's a good level, a little hot, or
   clipping, and what to turn. If it clips, turn the gain knob on your
   interface down until its light stays off on your hardest strum.
5. **Calibrate.** See [below](#calibrating-your-input). About 10 seconds.
6. **Your input settings.** What calibration recommends: the trim and the
   pluck sensitivity, as sliders, with meters that move as you play. Leave
   them, or move them and press *Back to recommended* to undo.
7. **Check the notes.** Play the open strings one at a time; each lights up
   when quickRS hears it. With a song open it asks for that song's tuning (and
   capo); otherwise pick E standard, Eb, D or Drop D.
8. **Timing.** Play a few bars along with a short tune on a tab, and quickRS
   sets your delay from how you played. An *Advanced* fold has a click
   measurement and the screen's timing.
9. **All set.** A summary of what was set. If you pressed *Next* past
   calibration or the timing step it says so ("Done, with 2 parts left to
   do") and offers them again. On Windows, when it would bring your sound
   back noticeably sooner, it also offers [Turbo](#asio-wasapi-and-turbo):
   *Try it* or *No thanks*.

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

If you already set up RS with RS_ASIO, *Start on my RS setup* picks the same
devices.

Plugging in and out while quickRS is open is fine: the song keeps time, and a
new guitar input is offered to you.

On a Mac the first use of an input brings up macOS's microphone question. See
[INSTALL](INSTALL.md#macos). On Linux, pick your interface in your desktop's
sound settings and leave quickRS on *System default input*. See
[INSTALL](INSTALL.md#linux).


### ASIO, WASAPI and Turbo

These are Windows ways of talking to a sound device. You usually don't need
to choose: the device lists say which is which (*ASIO: lowest delay*,
*Windows shared*).

* **ASIO** is the interface maker's own driver, and usually the lowest
  delay. quickRS picks it when your interface has one.
* **WASAPI** ("Windows shared") works with every device, and other programs
  can play sound at the same time.
* **Turbo** is the *Low-latency output* switch (Settings > *Timing* > *REDUCE
  DELAY*, with a TURBO badge; also in a song's Controls > *Sound* > *TIMING*).
  It takes the output device for quickRS alone: what you play comes back
  sooner, but other programs go quiet while quickRS plays. It's off unless
  you turn it on. Crackles with it on? Turn it off again.

*Buffer*, in the same card, sets the block size. Smaller is less delay; if you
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
Settings > *Sound* > *INPUT LEVEL* > *Check level*.

1. Set your interface's gain so its light never goes red on your hardest
   strum. If it clips, turn the gain down.
2. Turn your guitar's volume and tone knobs all the way up.
3. Press *Check level* (or `C`).
4. Take your hands off the strings. It listens to the quiet for 2 seconds.
5. A count of 3, 2, 1, then *Go*: strum as hard as you can on all strings,
   again and again, until the bar fills.

It then recommends:

* **Trim**: the level quickRS's amps and tones are voiced for.
* **Pluck sensitivity**: how loud a pluck has to be to count. It's set under
  your soft playing and above your room's noise and hum, so plucks count and
  hum doesn't.

In the guided setup both are shown as sliders, with meters, so you can play and
adjust them; *Back to recommended* puts them back. In Settings > *Sound* the
level is under *ADVANCED* > *Input boost by hand*, and *Back to what Check level
found* undoes a change.

If the interface clipped, or the input is very quiet, it says so and asks you
to change the gain on the interface and calibrate again. It can add up to
24 dB, no more.

*This input is* tells quickRS what it's hearing: *Dry guitar* (quickRS's tones
apply), *Amp / modeller* (heard as it is) or *Mic* (heard as it is, plucks
counted over the room's noise). *Auto* guesses from the device's name.

![Input level, labelled](../screenshots/input-level-labelled.png)


### Hearing your guitar

`M` turns your guitar on and off in the output. `T` steps through the tones.
Settings > *Tone* picks what you hear in songs: the song's own tone, Clean,
Crunch, Lead, one of your saved rigs, or *As is* (your amp or modeller's
own sound, nothing added). *Edit in the amp room* takes you there to change
it.

`9` `0` set the song's volume, `7` `8` your guitar's (the two knobs at the
bottom right of the player).


### The rig in a song

The *Rig* tile, at the top of the player's tiles, shows what your guitar is
playing through: a chain of pedals, amp, cab and effects, each drawn after
the kind of unit it models. An RS song brings its own rig, with its amps and
pedals matched to quickRS's models, and changes tone where the chart does.

*My Rigs* (or `Shift+T`) lists the rigs you saved in the amp room; pick one to
play the song through it instead, or step through them with the arrows beside
it. Going back to a rig you had changed is one click (*Back*, first in the
list). The arrows by a unit's name change that unit only. The tile's expand
key opens the rig large.

![The rig in a song, labelled](../screenshots/pedalboard-labelled.png)


### The amp room

The *Amp Room* button at the foot of the sidebar (or `A` on Home) opens a page
where you play through your rig with no song, and build rigs of your own.
It's one screen:

* **Across the top**: where the sound comes from (*My rig*, *Blank*, and
  the *Song tone* when you came from a song), the rig's name with arrows to
  step through your rigs, *Undo* and *Redo* (`Ctrl+Z` / `Ctrl+Y`; hover
  either and it names the step), *COMPARE* (*Now* or *Saved*: hear your last
  save without losing your changes), *Save as...*, *Save* (`Ctrl+S`),
  *Tutorial*, and the record key (`R`, as in a song: see
  [PLAYING](PLAYING.md#recording)).
* **CHAIN**: your gear in order, as you'd lay it on the floor. Click a unit
  to see its knobs, drag it to move it, press `+` to add one. *SCENES*, at
  the right, are four versions of the same chain (`1`-`4`).
* **The knobs**: *Whole rig* gives six controls for the sound as a whole
  (Drive, Bass, Middle, Treble, Effects mix, Level) and goal keys such as
  *More crunch*. Or the unit you clicked, large, with *Face*, *Back panel*
  (an amp's tubes, sag and bias), *Info* (what it's inspired by, its sweet
  spot, what each knob does) and *Starting points*; under it *On*,
  *Defaults*, *Swap* and *Remove*. An amp has a *MODELLED | NAM* switch:
  quickRS's own model, or a [capture](#nam-captures) of the real thing.
* **The browser**, at the right: *Rigs* (starters to begin from, your own,
  and every song's tone; search by name, tag or gear; four favourite slots)
  and *Gear* (every amp, cab, pedal and capture). While you're adding a unit
  a line across it says where it will go; `Esc` cancels.
* **Along the bottom**: your input with its meter and *Calibrate...*, a noise
  gate with *Learn noise*, a tuner, how songs use this rig (*IN SONGS*) and
  the output level.

**The tutorial.** *Tutorial* offers *Build your first rig*: eight small
steps (play something, load a starting rig, turn it up, undo, add a delay,
set its mix, save it, use it in songs), each one passed by doing it, with the
rest of the room dimmed. *Quick tour* is five cards that just show you
around. Neither starts by itself.

Leaving the room puts your tone and monitoring back as they were.

![The amp room: the rig at the top, the chain, the knobs, and one browser for rigs and gear](../screenshots/amp-room.png)

![Build your first rig: each step is passed by doing it](../screenshots/amp-room-tutorial.png)


### NAM captures

A NAM capture is a recording of how a real amp or pedal behaves (a Neural Amp
Modeler file, `.nam`); an IR (`.wav`) does the same for a speaker cabinet, a
room, a reverb or an echo.
They're optional: quickRS's own amps play every song without them. Anything
NAM in quickRS wears a violet *NAM* badge.

Settings (`F2`) > *Tone* > *NAM captures* sets them up (it's also on the
first-time setup's *EXTRAS* card):

* **Tell quickRS where your captures are**: *Choose your NAM folder...*. It
  plays them from there, folders inside it included, never changes your files,
  and finds new ones by itself. No account needed. Without a folder, *Add
  files...* or dropping files on the window works too.
* **Get them on TONE3000.** It's free, but the first time quickRS asks for a
  key from your own TONE3000 account: sign in on tone3000.com, open
  *Settings* > *API Keys*, create one, copy the publishable key (it starts
  `t3k_pub_`) and paste it where quickRS asks. After that, each pick opens
  TONE3000's page in your browser and the capture downloads into your NAM
  folder by itself, with its picture and description. quickRS suggests
  captures for the gear your songs use. Captures you downloaded on the site
  yourself get theirs with *Get their pictures*, when quickRS can tell which
  tone they are.
* **In songs**, a song's tone uses a matching capture where you have one,
  keeps quickRS's own model beside it to flip back to (*MODELLED | NAM*), and
  never goes silent if a capture is missing.

In the amp room, *Gear* > *See all your captures* shows them all with their
pictures: amps, pedals, cabs, reverbs and echoes, and studio gear, with a
search. Click one to hear it. If quickRS put one in the wrong place, *This is:*
beside its picture moves it. A cab IR takes over
from quickRS's own cab; *Add another cab* puts a second one beside it, and the
two play together.

If a capture sounds too clean or too dirty, set *Interface reference level*
there (raise it if too clean, lower it if too dirty), after
[calibrating](#calibrating-your-input). Crackles with captures on: each one
takes a good share of a processor core, so try a bigger *Buffer* or switch
one amp back to *MODELLED*.


### Timing

If the notes on screen don't line up with what you hear, use `,` and `.` to
move them (5 ms steps). If all your hits show as late or early, use `Ctrl+,`
and `Ctrl+.` to shift when your playing counts. Both are in Settings >
*Timing* too, with *Calibrate timing...*, which sets them for you: play a few
bars along with a tab and quickRS works out your delay.
