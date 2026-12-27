"""The Rig tile and the amp room, used as a player uses them (P56.4): the real app driven off screen (drive mode, D180) on
scratch data, the files read after each step.

    python tools/rigtile-check.py --lib LIB --out OUT                      # no captures
    python tools/rigtile-check.py --lib LIB --out OUT --captures FOLDER    # with a captures folder, nam_songs on

    python tools/rigtile-check.py --lib LIB --out OUT --bare               # a song with no tones of its own

LIB is the test library (songs/ and data/keys.json; see tools/testshots.py), OUT a scratch folder outside the repo: it
gets the data folder, the shots and the log. FOLDER is copied, never written to. Steps:

  1  open a song with two tones; turn a knob on the tile: the Save key is there and lit, the change is kept
  2  Save, type a name (with letters that are the player's keys), Enter: the sound and the link are in userdata.json
  3  home, the song again: the tone is on the sound; the app started again: still
  4  turn the knob again, Save: written over
  5  the list: Song's own: the link and the change are gone; Undo: back
  6  the amp room: the sound is under Mine; deleted there: the song keeps its board
  7  no panic in the log, config.json and userdata.json whole

--bare plays a copy of the song with its tones taken out: your own board saved as a sound, put on the song, there after a
restart, written over, taken off and back with Undo.

The app says where the tile's parts are in the drive log ("at save 1200 340"), so nothing here depends on the layout.
"""
import argparse
import json
import os
import re
import shutil
import sys
import time
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools" / "stress"))

NAME = "Roomy test"
FAILS = []


def check(ok, what):
    print(("ok    " if ok else "FAIL  ") + what, flush=True)
    if not ok:
        FAILS.append(what)
    return ok


def bare_copy(songs, title, to):
    """A folder with the song alone, its arrangements without tones."""
    src = next(f for f in songs.glob("*.feedpak") if title in f.name)
    to.mkdir()
    with zipfile.ZipFile(src) as z, zipfile.ZipFile(to / src.name, "w") as o:
        for n in z.namelist():
            d = z.read(n)
            if n.startswith("arrangements/"):
                arr = json.loads(d)
                arr.pop("tones", None)
                d = json.dumps(arr).encode()
            o.writestr(n, d)
    return to


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--lib", default=str(ROOT.parent / "quickRS-testlib"))
    ap.add_argument("--out", required=True)
    ap.add_argument("--exe", default=str(ROOT / "target" / "fast" / "quickrs.exe"))
    ap.add_argument("--captures", help="a captures folder to copy in (nam_songs on)")
    ap.add_argument("--song", default="Here Without You", help="a song whose lead part has two tones")
    ap.add_argument("--bare", action="store_true", help="the song with its tones taken out")
    ap.add_argument("--size", default="1600x900")
    a = ap.parse_args()
    lib, out = Path(a.lib).resolve(), Path(a.out).resolve()
    if ROOT in out.parents:
        sys.exit("--out is inside the repo: real songs' pictures never go in git")
    shutil.rmtree(out, ignore_errors=True)
    data = out / "data"
    data.mkdir(parents=True)
    songs = lib / "songs"
    if a.bare:
        songs = bare_copy(songs, a.song, out / "songs")
    cfg = {
        "library_dirs": [str(songs)],
        "search_rocksmith_dlc": False,
        "tiles": [["board", True], ["note", False], ["score", False], ["tuner", False]],
        "tone_v2": "board",
        "nam_songs": bool(a.captures),
        "setup_done": True,
    }
    (data / "config.json").write_text(json.dumps(cfg), encoding="utf-8")
    for f in ("keys.json",):
        if (lib / "data" / f).exists():
            shutil.copy(lib / "data" / f, data / f)
    if a.captures:
        shutil.copytree(a.captures, data / "captures")

    os.environ["QRS_EXE"] = a.exe
    os.environ["QRS_DATA"] = str(data)
    os.environ["QRS_DRIVE"] = str(out / "drive")
    import qd

    qd.EXE, qd.DATA = a.exe, str(data)

    def start():
        app = qd.App(args=["--size", a.size, "--play", a.song], frames=None)
        app.wait_log(r"library ready at", 300)
        return app

    def log():
        try:
            return (out / "drive" / "log.txt").read_text(encoding="utf-8")
        except OSError:
            return ""

    def spots():
        got = {}
        for line in log().splitlines():
            if m := re.match(r"at (\S+) (-?\d+) (-?\d+)$", line):
                got[m[1]] = (int(m[2]), int(m[3]))
            elif m := re.match(r"gone (\S+)$", line):
                got.pop(m[1], None)
        return got

    def wait_spot(name, there=True, secs=40):
        t = time.time()
        while time.time() - t < secs:
            s = spots()
            if (name in s) == there:
                return s.get(name)
            time.sleep(0.1)
        return None

    def click(name):
        name = name.replace(" ", "_")
        at = wait_spot(name)
        if not at:
            app.cmd("shot missing")
            app.close()
            sys.exit(f"FAIL  no {name} on the screen; there: {sorted(spots())}")
        app.cmd(f"click {at[0]} {at[1]}")
        app.cmd("wait 400")

    def shot(name):
        app.cmd(f"shot {name}")
        shutil.copy(out / "drive" / f"{name}.png", out / f"{name}.png")

    def user():
        return json.loads((data / "userdata.json").read_text(encoding="utf-8"))

    def leaves(root):
        """[(song, part, tone, value)] of rigs or rig_sounds."""
        return [(s, p, t, v) for s, ps in (user().get(root) or {}).items() for p, ts in ps.items()
                for t, v in ts.items()]

    def sounds():
        return {r["name"]: r for r in user().get("room_rigs") or []}

    def turn(notches):
        at = wait_spot("knob")
        app.cmd(f"move {at[0]} {at[1]}")
        app.cmd("wait 100")
        for _ in range(abs(notches)):
            app.cmd(f"scroll {40 if notches > 0 else -40}")
            app.cmd("wait 40")
        app.cmd("wait 1200")  # (kept once the wheel rests)

    def on_nam(board):
        return any(b.get("asset") for b in board.get("blocks", []))

    # (a first run reads the songs into the library: --play only finds what is in it at the start)
    app = qd.App(args=["--size", a.size], frames=None)
    app.wait_log(r"library ready at", 300)
    app.cmd("wait 8000")
    app.cmd("quit")
    app.p.wait(30)
    def tone():
        """With captures: the song's second tone, an amp's (its first may have no amp to be on a capture)."""
        if a.captures:
            click("tone-1")
            app.cmd("wait 1500")

    def bare():
        check(wait_spot("sounds", secs=90) is not None, "the song opens with the tile")
        app.cmd("wait 1500")
        shot("b1_yours")
        check(not (data / "userdata.json").exists() or not leaves("rig_sounds"), "no sound on the song")
        turn(4)
        shot("b2_changed")
        click("saveas")
        app.cmd("text " + NAME)
        app.cmd("key Enter")
        app.cmd("wait 600")
        shot("b3_saved")
        check(list(sounds()) == [NAME] and not leaves("rig_sounds"), "saved, the song as it was")
        click("usehere")
        shot("b4_on_the_song")
        links = leaves("rig_sounds")
        check(len(links) == 1 and links[0][2:] == ("*", NAME), f"the song is on it as a whole ({links})")

    def bare_again():
        check(wait_spot("sounds", secs=90) is not None, "the app starts again on the song")
        app.cmd("wait 2000")
        shot("b5_restarted")
        check("saveas" not in spots() and len(leaves("rig_sounds")) == 1, "after a restart: on the sound")
        was = sounds()[NAME]["board"]
        turn(-3)
        shot("b6_edited")
        click("save")
        app.cmd("wait 400")
        check(sounds()[NAME]["board"] != was and not leaves("rigs"), "Save writes over it")
        click("sounds")
        shot("b7_list")
        click("row-own")
        shot("b8_off")
        check(not leaves("rig_sounds"), "off the song")
        click("undo")
        check(len(leaves("rig_sounds")) == 1, "Undo: on it again")
        click("sounds")
        click("row:" + NAME)
        check(len(leaves("rig_sounds")) == 1, "picked in the list: on it")

    if a.bare:
        app = start()
        try:
            bare()
            app.cmd("quit")
            app.p.wait(30)
            app = start()
            bare_again()
            app.cmd("quit")
            app.p.wait(30)
            check(not qd.panics(app.logtext()), "no panic in the log")
        finally:
            app.close()
        print(f"\n{'PASS' if not FAILS else str(len(FAILS)) + ' FAILED'}; shots in {out}")
        sys.exit(bool(FAILS))

    app = start()
    try:
        # 1. a knob turned
        check(wait_spot("sounds", secs=90) is not None, "the song opens with the tile")
        app.cmd("wait 1500")
        tone()
        shot("1_own")
        check("saveas" not in spots() and "save" not in spots(), "nothing to save on RS's own tone")
        turn(4)
        s = spots()
        check("saveas" in s and "lit" in s, "a turned knob lights the Save key")
        shot("2_changed")
        kept = leaves("rigs")
        check(len(kept) == 1 and not leaves("rig_sounds") and not sounds(), "the change is kept, no sound made")
        if a.captures:
            check(bool(kept) and on_nam(kept[0][3]), "the tone plays on a capture")
        board = kept[0][3] if kept else {}

        # 2. named
        click("saveas")
        check(wait_spot("name") is not None, "Save asks for a name")
        shot("3_naming")
        for k in ("Space", "S", "R", "V", "ArrowLeft"):
            app.cmd(f"key {k}")  # the player's own keys: the field's while it's open
        app.cmd("key Home")
        for _ in range(45):
            app.cmd("key Backspace")
        app.cmd("text " + NAME)
        check("name" in spots(), "the player's keys don't close the field")
        name = NAME
        app.cmd("key Enter")
        app.cmd("wait 600")
        shot("4_saved")
        check(list(sounds()) == [name], f"the sound is in room_rigs ({list(sounds())})")
        links = leaves("rig_sounds")
        check(len(links) == 1 and links[0][3] == name, f"the tone is linked to it ({links})")
        check(not leaves("rigs"), "the change is the sound now")
        saved = sounds().get(name, {})
        same = saved.get("board", {}).get("blocks") == board.get("blocks")
        check(same, "the sound is the board that was changed")
        check(bool(saved.get("captures")) == bool(a.captures), "what its captures are is kept with it")
        check("saveas" not in spots(), "nothing left to save")

        # 3. home and back, then the app again
        for _ in range(3):
            app.cmd("key Escape")
            app.cmd("wait 500")
        app.cmd("key L")
        app.cmd("wait 500")
        app.cmd("text " + a.song)
        app.cmd("wait 600")
        app.cmd("key Enter")
        app.cmd("wait 4000")
        tone()
        shot("5_again")
        if not re.search(r"opened .*\n(?:.*\n)*.*opened ", app.logtext()):
            check(False, "the song opened a second time")
        check("saveas" not in spots() and len(leaves("rig_sounds")) == 1, "opened again: still on the sound")
        app.cmd("quit")
        app.p.wait(30)
        app = start()
        check(wait_spot("sounds", secs=90) is not None, "the app starts again on the song")
        app.cmd("wait 2000")
        tone()
        shot("6_restarted")
        check("saveas" not in spots() and "save" not in spots(), "after a restart: the sound, unchanged")

        # 4. written over
        turn(-3)
        check({"save", "saveas", "lit"} <= set(spots()), "the sound changed: Save and Save as")
        shot("7_edited")
        click("save")
        app.cmd("wait 400")
        now = sounds()
        check(list(now) == [name] and now[name]["board"] != saved["board"], "Save writes over the sound")
        check(not leaves("rigs") and "save" not in spots(), "nothing left to save")

        # 5. the song's own, and Undo
        click("sounds")
        shot("8_list")
        click("row-own")
        check(not leaves("rig_sounds") and not leaves("rigs"), "Song's own: the link and the change are gone")
        shot("9_own_again")
        click("undo")
        check([x[3] for x in leaves("rig_sounds")] == [name], "Undo: on the sound again")

        # 6. the amp room
        def room_row():
            """The rig's row in the room's list ("room:<name>:_<what's said of it>")."""
            head = "room:" + name.replace(" ", "_") + ":"
            return next((n for n in spots() if n.startswith(head)), None)

        click("sounds")
        click("room")
        app.cmd("wait 1500")
        click("room:Mine")
        app.cmd("wait 600")
        shot("10_room")
        check(room_row() is not None, "the sound is under Mine in the amp room")
        before = sounds()[name]["board"]
        click(room_row())
        app.cmd("wait 600")
        click("room:More to do with this rig")
        shot("11_room_delete")
        click("room:Delete this rig")
        app.cmd("wait 500")
        check(not sounds() and not leaves("rig_sounds"), "deleted: the sound and the link are gone")
        left = leaves("rigs")
        check(len(left) == 1 and left[0][3].get("blocks") == before.get("blocks"), "the song keeps its board")
        app.cmd("key Escape")
        app.cmd("wait 300")
        app.cmd("key Escape")
        app.cmd("wait 1500")
        tone()
        shot("12_after")

        # 7. the files and the log
        app.cmd("quit")
        app.p.wait(30)
        bad = qd.panics(app.logtext())
        check(not bad, f"no panic in the log {bad[:2]}")
        json.loads((data / "config.json").read_text(encoding="utf-8"))
        user()
    finally:
        app.close()
    print(f"\n{'PASS' if not FAILS else str(len(FAILS)) + ' FAILED'}; shots in {out}")
    sys.exit(bool(FAILS))


if __name__ == "__main__":
    main()
