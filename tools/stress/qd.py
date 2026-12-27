"""Drive-mode helper for the stress harnesses (P54.41; after the round-3 speed review's scratch tool).

Environment:
  QRS_EXE    the quickrs.exe to run (a default-features build: drive mode needs the `shots` feature)
  QRS_DATA   a scratch data folder (QUICKRS_DATA). Required: never the owner's.
  QRS_DRIVE  the drive folder (default <QRS_DATA>/../drive)

`App` starts the exe in drive mode (QUICKRS_DRIVE, the window off-screen, no sound device unless asked), sends
drive commands (`cmd`), waits for log lines (`wait_log`) and samples the process (`sample`: memory, handles,
threads, CPU). Needs psutil.
"""
import os
import re
import shutil
import statistics
import subprocess
import time

import psutil

EXE = os.environ.get("QRS_EXE", "")
DATA = os.environ.get("QRS_DATA", "")


def need_env():
    if not EXE or not os.path.isfile(EXE):
        raise SystemExit("set QRS_EXE to a default-features quickrs.exe")
    if not DATA:
        raise SystemExit("set QRS_DATA to a scratch data folder (never the owner's)")


class App:
    def __init__(self, args=(), drive=True, frames="all", env=None, data=None, exe=None, fresh_log=True):
        need_env()
        self.data = data or DATA
        self.log = os.path.join(self.data, ".quickrs-cache", "quickrs.log")
        self.dd = os.environ.get("QRS_DRIVE") or os.path.join(os.path.dirname(os.path.abspath(self.data)), "drive")
        if drive:
            if os.path.isdir(self.dd):
                shutil.rmtree(self.dd, ignore_errors=True)
            os.makedirs(self.dd, exist_ok=True)
        if fresh_log:
            try:
                os.remove(self.log)
            except OSError:
                pass
        e = dict(os.environ)
        e["QUICKRS_DATA"] = self.data
        if frames:
            e["QUICKRS_FRAMES"] = frames
        if drive:
            e["QUICKRS_DRIVE"] = self.dd
        e.update(env or {})
        self.t0 = time.perf_counter()
        self.p = subprocess.Popen([exe or EXE, *args], env=e, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        self.ps = psutil.Process(self.p.pid)
        self.n = 0

    def alive(self):
        return self.p.poll() is None

    def logtext(self):
        try:
            with open(self.log, encoding="utf-8", errors="replace") as f:
                return f.read()
        except OSError:
            return ""

    def wait_log(self, pat, timeout=120):
        t = time.time()
        while time.time() - t < timeout:
            m = re.search(pat, self.logtext())
            if m:
                return m
            if not self.alive():
                raise RuntimeError(f"quickrs exited ({self.p.returncode}) waiting for {pat!r}")
            time.sleep(0.05)
        raise TimeoutError(pat)

    def cmd(self, line, timeout=120):
        """Send one drive command and wait for its `ok`."""
        self.n += 1
        with open(os.path.join(self.dd, "cmd.txt"), "a", encoding="utf-8") as f:
            f.write(line + "\n")
        want = f"ok {self.n} "
        t = time.time()
        while time.time() - t < timeout:
            try:
                with open(os.path.join(self.dd, "log.txt"), encoding="utf-8") as f:
                    txt = f.read()
            except OSError:
                txt = ""
            if want in txt:
                return time.time() - t
            if f"error {self.n} " in txt:
                raise ValueError(f"the app doesn't know {line!r}")
            if not self.alive():
                raise RuntimeError(f"quickrs exited ({self.p.returncode}) during {line!r}")
            time.sleep(0.01)
        raise TimeoutError(line)

    def mark(self):
        return len(re.findall(r"frame-all", self.logtext()))

    def frames_since(self, k):
        lines = re.findall(r"frame-all: ui ([\d.]+) ms, gap ([\d.]+) ms", self.logtext())[k:]
        return [float(a) for a, _ in lines], [float(b) for _, b in lines]

    def sample(self):
        """rss MB, private MB, handles, threads, cumulative CPU seconds."""
        with self.ps.oneshot():
            mi = self.ps.memory_info()
            ct = self.ps.cpu_times()
            return dict(rss=round(mi.rss / 2**20, 1), priv=round(mi.private / 2**20, 1),
                        handles=self.ps.num_handles(), threads=self.ps.num_threads(),
                        cpu_s=round(ct.user + ct.system, 2))

    def gpu_mb(self):
        """Dedicated GPU memory the process holds (the Windows GPU Process Memory counter), or None."""
        try:
            ps = (f"((Get-Counter '\\GPU Process Memory(pid_{self.p.pid}_*)\\Dedicated Usage').CounterSamples"
                  " | Measure-Object CookedValue -Sum).Sum")
            out = subprocess.run(["powershell", "-NoProfile", "-c", ps], capture_output=True, text=True,
                                 timeout=30).stdout.strip()
            return round(float(out) / 2**20, 1)
        except Exception:
            return None

    def close(self):
        try:
            self.p.kill()
        except Exception:
            pass
        self.p.wait()


def stats(xs):
    if not xs:
        return {}
    s = sorted(xs)
    q = lambda p: s[min(len(s) - 1, int(p * len(s)))]
    return dict(n=len(s), med=round(statistics.median(s), 2), p95=round(q(0.95), 2), p99=round(q(0.99), 2),
                max=round(s[-1], 2))


def panics(text):
    """Panic / error lines in a quickrs.log."""
    return [l for l in text.splitlines() if re.search(r"panic|panicked|thread '.*' ", l, re.I)]
