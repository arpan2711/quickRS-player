# Live note detection: what changed

The **live scorer** (`qrs-analysis/src/detect.rs`) judges notes on the highway while you play. This file covers two rounds of changes to it:
- **Round 2** (branch `detection-accuracy`) is the newest.
- **Round 1** is PR #16, already merged.

## Round 2: refusing wrong notes again (branch `detection-accuracy`)

Round 1 made the scorer hear right notes much better, and it also became more forgiving of wrong ones. Round 2 keeps the gain on right notes and wins back the strictness.

### How it was measured

Every test in the scorer was switched off one at a time and re-measured. Changes were judged on wrong notes as well as right ones.
- **Wrong notes come from null tests.** The real takes are replayed with the chart moved a fret (`quickrs-cli chords --take --transpose 1` and `-1`). Everything Sam played is then wrong, so every credit is a false accept. This gives thousands of real wrong strikes, where the corpus had only 29.
- **Takes are split into two sets** (Back in Black, Boston, Buckethead, Burnin' for You). Constants were tuned only on the development set. The headline figures come from songs that nothing was tuned on: Heaven and Hell, Knockin' on Heaven's Door, Freedom and 2112.
- **"Right" is the take report's call.** A note counts as right when the take report says it was played right.

| Songs never tuned on (4) | Right notes credited | Wrong notes (a fret off) refused |
|---|---|---|
| Before round 1 (`0cfdd63`) | 91.4% | 83.6% |
| After round 1 (`9438b6d`) | 95.5% | 74.5% |
| **After round 2** (`873ef26`) | **96.5%** | **84.8%** |

The same four songs, counted over every charted note:

| | Round 1 | Round 2 |
|---|---|---|
| Chords credited | 182/213 | 186/213 |
| Single notes credited | 776/919 | 777/919 |
| Chords a fret off credited (wrong) | 72/407 (18%) | **29/407 (7%)** |
| Single notes a fret off credited (wrong) | 462/1691 (27%) | **290/1691 (17%)** |
| Synthetic wrong playing accepted (mean of 15 cases) | 14% | **9.7%** |
| Real wrong strikes accepted (corpus) | 7/29 | 6/29 |
| Perfect synth, Boston lead | 612/625 | 616/625 |
| Guitar notes called "early" (all takes) | 310 | 90 |

With The Camera Eye as a fifth song: 94.8% / 77.3% after round 1, and 96.8% / 87.4% now. The Camera Eye showed up the ringing problem below, so it isn't counted with the other four. The cost of round 2 shows on the development takes, measured from the round's first audit (`af8c70d`): right single notes 1087 → 1067 of 1192 (−1.7%), right chords 637 → 640 of 678.

### The changes

**Single notes must beat their neighbours** (`beats_neighbours`, `NEIGHBOUR_MIN` 0.7):
- The old tests couldn't see a note a fret off. An 85 ms window's main lobe spans five semitones at E2, so a neighbour's skirt passed the presence test. And once the notes still ringing explained every peak, the wrong-peak test passed too.
- So a single note's own series of true peaks must now be at least 0.7 of the best note one or two frets either way (`salience`, the same measure the bass uses).
- Notes still ringing or struck again are left out of that comparison.

**Learned tuning** (`TUNE_KEEP` 21, `TUNE_MIN` 6, `TUNE_LEEWAY` 25 cents):
- The neighbour test used to let each note search 45 cents either way for its best tuning. A note a fret off could take a tuning halfway to the note really played.
- The scorer now learns the guitar's tuning from the single notes it credits: the median of the last 21, once it has 6, leaving out bends and slides.
- The note and each neighbour are then judged within 25 cents of that tuning.
- Effect: wrong single notes 597 → 412 of 2114, for 3 right ones. The synth with the guitar 35 cents flat or sharp keeps 299–315 of 318.

**Chords must beat their shape moved** (`chord_beats_neighbours`):
- This replaces the 25% wrong-peak limit (`FOREIGN_MAX`) for a guitar's chords. Single notes and bass keep that limit.
- The chord's notes, measured as mean salience at the learned tuning, must sound stronger than the same shape moved one or two frets either way or a string over.
- The string-over shapes get a 10% allowance (`STRING_OVER` 0.9). A power chord a string up shares its octave and much of its series, and a real B5 in 2112 lost to it by 3%.
- The two-pitch-class rule stays, since a root alone isn't a moved shape.
- Effect: wrong chords 74 → 13 of 1252 on the development takes, with right chords +3.
- The take report uses the same test.

**What counts as "still ringing"** (`build_groups`, `DROP_BACK` 1.0 s):
- A note on a string the next note plays can't still be ringing, because picking the string stops it. Before this, an F3 played for F#3 on the same string passed as the previous note ringing.
- On the other strings, ringing now also includes the lower notes each string played in the last second. When the higher finger lifts, a finger left on a lower fret drops the string back to that note without a pick.
- In The Camera Eye, the A string's F#3 fell to F3 at every D-string pick, and that F3 failed the D-string note. Right single notes there went 183 → 200 of 211.
- A quick hammer-on or pull-off after a note sounds within its window, the same as a rake's notes.

**Legato** (`LEGATO_LATE` 0.2 s):
- A hammer-on, pull-off, tap or slide target is listened for every 20 ms without a pluck. The longer the scorer listened, the more often a note a fret off turned up.
- The window is cut from 0.35 s to 0.2 s, and it is now timed by the input as played: input latency plus the plucks' timing calibration. So a player with a large offset keeps the whole window.
- Effect: wrong single notes 412 → 358 of 2114, for 4 right ones.

**Early retake for guitar** (`early_to_retake`):
- When a pluck comes closer to a note already called early, it takes the note back. This was bass-only before; guitar now uses it too.
- A false pluck had pushed whole fast runs early: guitar "early" calls went 310 → 90. On Heaven and Hell and Freedom (38 early calls left), the recordings say 15 really were early.

**Two leniencies removed** (commit `30ecf88`; revert its hunk to bring either back):
- **A repeated power chord counting by root and octave:** it earned 2 right chords for 16 wrong ones.
- **The let-ring retest for single notes:** it earned 4 right notes for 39 wrong ones.

**Smaller fixes:**
- **Peak bands start at the first bin inside them.** Rounded down, the −3% edge of a low string's band reached the note a fret lower, so a semitone step up one string looked "already sounding".
- **No double pitch shift on upstrokes.** The upstroke check applied the song's pitch shift twice.
- **A pluck still waiting for its audio** (up to `IN_FLIGHT`, 0.25 s) keeps its note from being marked missed.
- **The wrong-peak test reads each note's harmonics from where the note really sounds.** It uses the loudest true peak near the fundamental, refined between bins, so a guitar up to about 40 cents out no longer fails its own partials.
- **"Got louder" can be met by either band.** The rise may show in the fundamental or the 2nd harmonic alone. A softly plucked G4 under a ringing C4's 3rd harmonic was being refused.
- **A rake of muted strings into a note is one pluck.** Example: Why Must It Be So.
- **The out-of-tune warning takes no readings while a bent, slid or vibrato note sounds**, so in-tune players who push bends far don't get "sharp".

**Measuring tools** (`quickrs-cli`):
- `chords --take WAV --transpose N` runs the null test. It leaves out groups whose moved pitch the chart plays within 0.5 s, because in a chromatic run that pitch really is sounding.
- `corpus init` adds the `single-letring` exercise: notes left ringing where the chart wants them again, which any future re-pick rule must refuse. It hasn't been recorded yet.

### Tried and dropped (round 2)
- **Judging only "is the right note sounding" with no pluck.** Right notes +5–9%, but wrong single notes 17% → 48% and real wrong corpus strikes 6 → 28 of 29.
- **A "brightness" test for a note struck again while still ringing.** It doesn't separate re-picks from let-ring.
- **Rewriting pluck pairing.** On 2356 right notes the live scorer missed 47, and every one reached the sound check, so pairing loses none.
- **A "got louder" test for hammer-ons, and other drop-back windows (0.6 s, 1.5 s).** They didn't help, or they cost more than they gained.

## Round 1 (PR #16, merged)

Items marked *(round 2)* were later changed or removed.

| Measured on | Before | After round 1 |
|---|---|---|
| Real takes, Back in Black (9 takes): chords | 300/379 (79%) | 342/379 (90%) |
| Real takes, Back in Black: single notes | 315/336 (94%) | 322/336 (96%) |
| Real takes, Boston *Feelin' Satisfied* lead (2 takes) | 192/217 (88%) | 203/217 (94%) |
| Perfect synth playing, Boston lead | 573/625 (92%) | 612/625 (98%) |
| Real wrong strikes accepted (corpus) | 6/29 | 7/29 |
| Synthetic wrong playing accepted (mean of 15 cases) | 8% | 14% |

**Upstrokes in fast repeated strums** (`Scorer::between_hits`):
- A quick repeat strike counts when the strikes within 0.25 s either side are the same chord, both were heard, and the sound shows a restrike. A restrike is a treble rise of 2.7 dB or more (pick noise), or the chord's top strings rising 2 dB or more against its lowest.
- This credits 17 of Sam's 18 real down-up-down upstrokes.
- The last strike of a run still needs its own pluck.

**Slow strums:** a chord that fails at the pluck is tried again 30 ms and 60 ms later.

**Bends:** a bent note is accepted at its fret pitch or at any semitone on the way to the target.

**Rakes and fast arpeggios:** single notes on neighbouring strings within 60 ms of a played note each get a made-up pluck at their own time.

**Linked notes:** a slide or held-bend target needs no pluck, the same as hammer-ons.

**Let-ring retest for single notes:** removed *(round 2)*.

**Semitone steps:** a single note's "got louder" uses the sharper test chords use.

**Wrong-peak limit:**
- `FOREIGN_MAX` went from 0.20 to 0.25. For guitar chords it is replaced by the shape test *(round 2)*.
- A repeated power chord counted by its root and octave: removed *(round 2)*.

**Out-of-tune warning** (`player/tuning.rs` `Drift`):
- The tuner's readings are matched against the notes charted around now.
- Fretted readings have 10 cents taken off (`FRET_SHARP`) for the sharpness that pressing adds.
- Once 8 different notes have been read, a median 26 cents or more off shows a toast once per song.
- On the detuned synth, detection holds to about ±30 cents (−3% of single notes) and collapses past ±35.

Not done in round 1:
- **Rewriting pluck pairing.** It gained nothing on calibrated takes.
- **The take report's offline pluck detector used live.** +5 chords and −3 notes.
- **Following the player's tuning offset.** Round 2's learned tuning does this, for the neighbour tests only.
- StringTheory's detector (GPLv3) was read for ideas only.
