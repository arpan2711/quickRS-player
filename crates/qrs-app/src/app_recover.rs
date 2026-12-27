//! Saving everything, and starting again where you were: a lost GPU (D968), a crash (D969), sleep (D970); and the new
//! dev build's resume (D67).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use eframe::egui;

use super::QuickRs;
use crate::devswap::{Resume, ResumeSong};

/// One thing saved: a panic in it (after a crash, anything may be broken) doesn't stop the others.
fn step(ok: &mut bool, what: &str, f: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(f)).is_err() {
        crate::applog::write(&format!("saving: {what} failed"));
        *ok = false;
    }
}

/// Closing waits this long for the files (scores, settings, progress), and for a loop take to be written.
const FILES_LIMIT: Duration = Duration::from_secs(10);
const TAKES_LIMIT: Duration = Duration::from_secs(5);

impl QuickRs {
    /// Save everything this session holds and wait until it's on disk: closing, a dev build swapping in, and before
    /// starting again after a crash or a lost GPU (P61.28, D971). False when something couldn't be saved.
    pub(crate) fn save_everything(&mut self) -> bool {
        let mut ok = self.save_first();
        step(&mut ok, "the recording", || {
            let _ = crate::recording::stop(&mut self.state); // (a recording running: saved)
            crate::recording::finish_moves(&mut self.state);
        });
        self.wait_saved(FILES_LIMIT, TAKES_LIMIT) && ok
    }

    /// The same at a log-off or shutdown, in `limit` at most (R3 L3, D1065): the most precious first. A recording
    /// comes last and isn't waited for on its way to another drive: whatever the airlock still holds is recovered at
    /// the next start.
    pub(crate) fn save_within(&mut self, limit: Duration) -> bool {
        let end = std::time::Instant::now() + limit;
        let mut ok = self.save_first();
        let left = || end.saturating_duration_since(std::time::Instant::now());
        ok &= self.wait_saved(left() / 2, left() / 2);
        step(&mut ok, "the recording", || {
            let _ = crate::recording::stop(&mut self.state);
        });
        ok
    }

    /// What is handed to the threads that write it: a loop take, then the scores, progress and settings.
    fn save_first(&mut self) -> bool {
        let mut ok = true;
        // (first, as it's written meanwhile: a loop take under way or being analysed, D1013)
        self.keep_take(true);
        self.state.library.closing(); // (files being read now are not to blame for this exit)
        if let Some(p) = &mut self.player {
            step(&mut ok, "the player", || {
                p.keep_timing(&mut self.state, false); // (what was played, kept for the delay learned)
                p.keep_left_loop(&mut self.state.config);
                p.log_practice(None); // (the time played, into practice.jsonl)
            });
        }
        if let Some(mut r) = self.room.take() {
            self.resume_room = true; // (still where you were, if it starts again)
            step(&mut ok, "the amp room", || r.leave(&mut self.state)); // the room's rig and scenes kept
        }
        step(&mut ok, "the settings", || self.state.save_config());
        step(&mut ok, "the scores", || {
            // a save that failed this session: tried once more (P54.39c, D596)
            if qrs_library::paths::save_failing(&self.state.userdata.path) {
                self.state.userdata.save();
            }
        });
        ok
    }

    /// Everything queued (scores, settings, progress, reviews) written, failed saves tried once more; then the takes.
    fn wait_saved(&mut self, files: Duration, takes: Duration) -> bool {
        let written = qrs_library::saver::flush(files);
        if !written {
            crate::applog::write("exit: something couldn't be saved");
        }
        let kept = self.state.takes.close(takes);
        if !kept {
            crate::applog::write("exit: a take couldn't be saved in time");
        }
        written && kept
    }

    /// A loop take under way (or being analysed, when `quitting`): over, its guitar being written.
    pub fn keep_take(&mut self, quitting: bool) {
        if let Some(p) = &mut self.player {
            step(&mut true, "the take", || {
                p.take_keep(quitting);
            });
        }
    }

    /// Where you are, for the app starting again: the song (paused where it is), the amp room, the window.
    pub fn resume_now(&self, ctx: &egui::Context) -> Resume {
        let z = ctx.zoom_factor();
        let (outer, inner, maximized, fullscreen) = ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect, v.inner_rect, v.maximized, v.fullscreen)
        });
        let song = match &self.player {
            Some(p) => Some(ResumeSong {
                path: p.entry.path.clone(),
                part: p.part_key.clone(),
                at: p.transport.position(),
                playing: false,
            }),
            // (lost again before the song was back: still that one)
            None => self.resume_song.clone(),
        };
        Resume {
            song,
            window: outer
                .zip(inner)
                .map(|(o, i)| [o.min.x * z, o.min.y * z, i.width() * z, i.height() * z]),
            maximized: maximized.unwrap_or(false),
            fullscreen: fullscreen.unwrap_or(false),
            room: self.room.is_some() || self.resume_room,
            gpu: 0,
        }
    }

    /// The same, from the app's own context (after a crash, outside any frame).
    pub fn resume_after_crash(&self) -> Resume {
        self.resume_now(&self.state.ctx)
    }

    /// Started again: the song that was open, then the time it was at (or the amp room), and why.
    pub(super) fn resume_step(&mut self) {
        if (self.resume_song.is_some() || self.resume_room || self.resume_gpu > 0)
            && !self.state.scanning()
            && !self.state.groups.is_empty()
        {
            if let Some(song) = self.resume_song.take() {
                let songs = self.state.songs.clone();
                match (0..self.state.groups.len()).find(|&g| {
                    self.state.groups[g]
                        .members
                        .iter()
                        .any(|&i| songs[i].path == song.path)
                }) {
                    Some(g) => {
                        self.open_song(g, &song.part);
                        self.open_paused = !song.playing;
                        self.resume_at = Some((song.at, song.playing));
                    }
                    None => self.state.say("Couldn't find the song you had open"),
                }
            } else if self.resume_room {
                self.open_room();
                crate::applog::write("restart: in the amp room");
            }
            self.resume_room = false;
            if self.resume_at.is_none() {
                self.say_restarted();
            }
        }
        if let Some((at, playing)) = self.resume_at
            && let Some(p) = &mut self.player
        {
            self.resume_at = None;
            p.seek(at);
            crate::applog::write(&format!("restart: back at {at:.1} s"));
            if playing {
                p.start_now();
            }
            self.say_restarted();
        }
    }

    fn say_restarted(&mut self) {
        let (msg, tail) = match std::mem::take(&mut self.resume_gpu) {
            0 => return,
            1 => ("The graphics driver stopped, ", "so quickRS started again"),
            _ => (
                "The graphics stopped again: ",
                "quickRS started again, drawing another way",
            ),
        };
        match &mut self.player {
            Some(p) => p.say_for(msg, tail, 6.0),
            None => self.state.say(format!("{msg}{tail}")),
        }
    }

    /// Every frame: a lost GPU closes the window (`crash` then saves and starts again), and `power_step`.
    pub(super) fn recover_step(&mut self, ctx: &egui::Context) {
        #[cfg(feature = "shots")]
        assert!(
            !crate::drive::CRASH.swap(false, std::sync::atomic::Ordering::Relaxed),
            "drive: crash"
        );
        // a loop take kept (now, or as the last session closed): where it is
        for take in self.state.takes.kept() {
            let chosen = self.state.config.takes_dir(&self.state.data.root);
            self.state.rec.show_take(take, &chosen, self.player.is_none());
        }
        if crate::gpu::lost() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.power_step(ctx);
    }

    /// The PC about to sleep pauses the song with its takes saved; a log-off or shutdown saves everything; awake
    /// again, the sound devices are opened afresh. Also run with the window hidden (`Shell::logic`).
    pub(crate) fn power_step(&mut self, ctx: &egui::Context) {
        if let Some(limit) = crate::endsession::asked() {
            crate::applog::write("log-off: saving everything");
            if let Some(p) = &mut self.player {
                p.hold();
            }
            self.save_within(limit);
            crate::endsession::saved();
        }
        if crate::sleep::suspending() {
            crate::applog::write("sleep: the PC is going to sleep; pausing");
            if let Some((a, b)) = crate::recording::stop(&mut self.state) {
                self.state.say(format!("{a}{b}"));
            }
            self.keep_take(false);
            if let Some(p) = &mut self.player {
                p.sleeping();
            }
            self.state.previewer.stop();
            self.state.save_config();
            self.state.takes.wait(Duration::from_secs(1));
            crate::sleep::paused();
        }
        if crate::sleep::woke(ctx)
            && let Some(a) = &self.state.audio
        {
            crate::applog::write("sleep: awake; opening the sound devices again");
            a.engine.open(a.engine.status().route);
            a.rescan();
        }
    }
}
