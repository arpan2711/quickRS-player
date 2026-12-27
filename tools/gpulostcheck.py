"""The restart after a lost GPU, a crash and sleep, end to end in drive mode (D968-D970): no sound device, the window
off-screen.

  python tools/gpulostcheck.py --exe target/fast/quickrs.exe --work Y:/scratch/gpulost [--only NAME,...]

Needs a build with the `shots` feature and psutil. Data: a scratch copy of --data (default ../quickRS-testlib/data) in
--work for each case, recordings and takes kept inside it. Only the processes it starts (and the ones quickRS starts
again from them) are stopped. Exit 1 when a check fails.
"""
import argparse
import json
import os
import re
import shutil
import sys
import time
from pathlib import Path

import psutil

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools" / "stress"))

SONG = "Reptilia"
failed = []


def check(what, ok):
    print(f"  {'ok  ' if ok else 'FAIL'} {what}", flush=True)
    if not ok:
        failed.append(what)


class Case:
    def __init__(self, a, name, play=True):
        import qd
        work = Path(a.work) / name
        shutil.rmtree(work, ignore_errors=True)
        data = work / "data"
        shutil.copytree(a.data, data)
        c = json.loads((data / "config.json").read_text(encoding="utf-8"))
        c.update(note_widget=False, note_widget_kept=True, recordings_dir=str(work / "recordings"))
        (data / "config.json").write_text(json.dumps(c, indent=1), encoding="utf-8")
        os.environ["QRS_DRIVE"] = str(work / "drive")
        qd.EXE, qd.DATA = str(Path(a.exe).resolve()), str(data)
        self.work, self.data, self.drive = work, data, work / "drive"
        args = ["--silent"] + (["--play", SONG] if play else [])
        self.app = qd.App(args=args, frames=None, data=str(data), env={"QUICKRS_DEV_SWAP": "0"})
        self.n = 0
        self.children = []
        self.wait(r"library ready")

    def log(self):
        return self.app.logtext()

    def count(self, pat):
        return len(re.findall(pat, self.log()))

    def wait(self, pat, times=1, timeout=90):
        t = time.time()
        while time.time() - t < timeout:
            if self.count(pat) >= times:
                return True
            time.sleep(0.05)
        check(f"the log shows {pat!r} ({times}x)", False)
        print(self.log()[-3000:])
        raise TimeoutError(pat)

    def send(self, line):
        """A drive command, without waiting (a lost GPU never acknowledges its own)."""
        self.n += 1
        with open(self.drive / "cmd.txt", "a", encoding="utf-8") as f:
            f.write(line + "\n")

    def do(self, *lines, timeout=60):
        for line in lines:
            self.send(line)
            want, t = f"ok {self.n} ", time.time()
            while want not in (self.drive / "log.txt").read_text(encoding="utf-8", errors="replace"):
                if time.time() - t > timeout:
                    check(f"{line!r} acknowledged", False)
                    print(self.log()[-3000:])
                    raise TimeoutError(line)
                time.sleep(0.02)

    def restarted(self, k):
        """The k-th restart: its process, once it's back."""
        self.wait(r"graphics: started quickRS again", k)
        pid = int(re.findall(r"graphics: started quickRS again \(process (\d+)\)", self.log())[k - 1])
        self.children.append(psutil.Process(pid))
        return self.children[-1]

    def play_song(self):
        """The song `--play` opened, a few seconds in."""
        self.wait("opened ")
        self.do("wait 6000")

    def quit(self, proc):
        self.send("quit")
        try:
            proc.wait(20)
            return True
        except Exception:
            return False

    def close(self):
        for p in self.children:
            try:
                p.kill()
            except psutil.NoSuchProcess:
                pass
        self.app.close()


def wavs(folder):
    return [p for p in folder.rglob("*.wav") if p.stat().st_size > 50_000] if folder.exists() else []


def parent_gone(c):
    try:
        return c.app.p.wait(20)
    except Exception:
        return None


def playing(a):
    """Lost while a song plays with a recording and a loop take running: saved, back on the song, paused."""
    c = Case(a, "playing")
    try:
        c.play_song()
        c.do("key R", "wait 2500", "key OpenBracket", "wait 12000", "key CloseBracket", "wait 300", "key Ctrl+R", "wait 6000", "shot before")
        c.send("gpulost")
        child = c.restarted(1)
        check("the old process left", parent_gone(c) is not None)
        c.wait("restart: back at")
        at = float(re.search(r"restart: back at ([\d.]+) s", c.log()).group(1))
        check(f"back where it was ({at:.1f} s)", at > 2)
        check("the recording saved", len(wavs(c.work / "recordings")) == 1)
        check("the running take saved", len(wavs(c.data / "takes")) == 1)
        check("'everything saved: true'", "everything saved: true" in c.log())
        c.do("wait 1500", "shot back")
        t0 = time.time()
        c.do("wait 100")
        check("the new one answers", time.time() - t0 < 5)
        check("it quits", c.quit(child))
        check("one restart only", c.count("started quickRS again") == 1)
        check("quitting is not a lost device", c.count(r"graphics: failed") == 1)
    finally:
        c.close()


def settings(a):
    """Lost in Settings over a song."""
    c = Case(a, "settings")
    try:
        c.play_song()
        c.do("key F2", "wait 800")
        c.send("gpulost")
        child = c.restarted(1)
        c.wait("restart: back at")
        c.do("wait 800", "shot back")
        check("it quits", c.quit(child))
    finally:
        c.close()


def room(a):
    """Lost in the amp room."""
    c = Case(a, "room", play=False)
    try:
        c.do("key A", "wait 2000")
        c.send("gpulost")
        child = c.restarted(1)
        c.wait("restart: in the amp room")
        c.do("wait 800", "shot back")
        check("it quits", c.quit(child))
    finally:
        c.close()


def thrice(a):
    """Twice within a minute: the next backend. A third time: stops, with words."""
    c = Case(a, "thrice")
    try:
        c.play_song()
        c.send("gpulost")
        c.restarted(1)
        c.wait("restart: back at")
        check("the same backend after one", c.count(r"graphics: Dx12 on") == 2)
        c.send("gpulost")
        child = c.restarted(2)
        c.wait("restart: back at", 2)
        check("another backend after two", c.count(r"graphics: (Gl|Vulkan) on") == 1)
        c.do("wait 800", "shot back")
        c.send("gpulost")
        c.wait(r"graphics: failed \(3 in a row\)")
        c.wait("message \\(not shown")
        check("it says why", "three times in a row" in c.log())
        try:
            child.wait(20)
            gone = True
        except Exception:
            gone = False
        check("and closes", gone)
        time.sleep(3)
        check("no third restart", c.count("started quickRS again") == 2)
    finally:
        c.close()


def crash(a):
    """A crash: saved, said (not shown in a test run), the panic still in the log, nothing started."""
    c = Case(a, "crash")
    try:
        c.play_song()
        c.do("key R", "wait 2500")
        c.send("crash")
        code = parent_gone(c)
        check(f"it exits as a crash does ({code})", code == 101)
        log = c.log()
        check("the panic is in the log", "drive: crash" in log and "panic:" in log)
        check("plain words", "something went wrong inside it" in log and "quickrs.log" in log)
        check("the recording saved", len(wavs(c.work / "recordings")) == 1)
        check("nothing started again", "started quickRS again" not in log)
    finally:
        c.close()


def sleep(a):
    """Asleep mid-song with a recording and a take: paused, both saved; awake: the devices opened again."""
    c = Case(a, "sleep")
    try:
        c.play_song()
        c.do("key R", "wait 2500", "key OpenBracket", "wait 12000", "key CloseBracket", "wait 300", "key Ctrl+R", "wait 6000", "sleep", "wait 1500")
        check("the recording saved", len(wavs(c.work / "recordings")) == 1)
        check("the take saved", len(wavs(c.data / "takes")) == 1)
        c.do("shot asleep", "wake", "wait 2500", "shot awake")
        check("devices opened again", "awake; opening the sound devices again" in c.log())
        check("it quits", c.quit(c.app.ps))
        check("no lost device", "graphics: failed" not in c.log() and "device lost" not in c.log())
    finally:
        c.close()


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--exe", required=True)
    ap.add_argument("--data", default=str(ROOT.parent / "quickRS-testlib" / "data"))
    ap.add_argument("--work", required=True)
    ap.add_argument("--only", default="playing,settings,room,thrice,crash,sleep")
    a = ap.parse_args()
    if "appdata" in str(Path(a.data).resolve()).lower():
        sys.exit("--data: a scratch folder, not the user's own")
    cases = dict(playing=playing, settings=settings, room=room, thrice=thrice, crash=crash, sleep=sleep)
    for name in a.only.split(","):
        print(name, flush=True)
        try:
            cases[name](a)
        except Exception as e:
            check(f"{name}: {e!r}", False)
    print(f"\n{len(failed)} failed" if failed else "\nall passed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
