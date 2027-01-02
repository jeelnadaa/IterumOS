# SPDX-License-Identifier: GPL-3.0-or-later
"""Runs the IterumOS desktop on a virtual screen and uses it with keys and mouse.

The compositor runs in a window of a virtual X server. Keys and clicks come from
xdotool, so they take the same way through the compositor as real ones.
"""
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
BIN = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / os.environ.get("ITERUM_PROFILE", "debug")


class DesktopError(Exception):
    pass


def wait(what, timeout=5.0, every=0.02):
    """Waits until something is true, and returns it. Gives the last value back on timeout."""
    end = time.monotonic() + timeout
    while True:
        value = what()
        if value or time.monotonic() > end:
            return value
        time.sleep(every)


class Desktop:
    lock = threading.Lock()
    number = 0

    def __init__(self, config="", size=(1280, 800), shell=False, env=None):
        self.home = Path(tempfile.mkdtemp(prefix="iterum-desktop-"))
        self.size = size
        self.user = self.home / ".config/iterum"
        self.user.mkdir(parents=True)
        (self.home / "run").mkdir(mode=0o700)
        # The same folders the package makes, but from this checkout.
        share = self.home / "share"
        (share / "iterum").mkdir(parents=True)
        (share / "icons/hicolor/scalable").mkdir(parents=True)
        for link, target in {"iterum/themes": "themes", "iterum/wallpapers": "brand/wallpapers", "applications": "packages/files/applications", "icons/hicolor/scalable/apps": "packages/files/icons", **{f"icons/{p.name}": f"brand/icons/{p.name}" for p in (ROOT / "brand/icons").iterdir()}}.items():
            (share / link).symlink_to(ROOT / target)
        (self.home / ".local/share").mkdir(parents=True)
        (self.home / ".local/share/fonts").symlink_to(ROOT / "brand/fonts")
        self.configure(config)
        if shell:
            self.configure(f'wallpaper {{ picture "{share}/iterum/wallpapers/silk-dark.jpg"; }}\n', "wallpaper.kdl")
        # Tests run side by side, so each needs a screen number of its own.
        with Desktop.lock:
            Desktop.number += 1
            # Somebody who starts a hundred of them one after the other begins again from the front.
            start = 100 + (os.getpid() % 400 + 10 * Desktop.number) % 880
        for number in range(start, 1000):
            self.x = subprocess.Popen(["Xvfb", f":{number}", "-screen", "0", f"{size[0]}x{size[1]}x24", "-nolisten", "tcp"], stderr=subprocess.DEVNULL)
            self.xenv = {"DISPLAY": f":{number}", "PATH": os.environ["PATH"]}
            alive = lambda: self.x.poll() is not None or subprocess.run(["xdotool", "getdisplaygeometry"], env=self.xenv, capture_output=True).returncode == 0  # noqa: E731,B023
            if wait(alive) and self.x.poll() is None:
                break
        base = {"PATH": f"{BIN}:{os.environ['PATH']}", "HOME": str(self.home), "XDG_RUNTIME_DIR": str(self.home / "run"), "LANG": "C.UTF-8",
                "LIBGL_ALWAYS_SOFTWARE": "1", "GSK_RENDERER": "cairo", "NO_AT_BRIDGE": "1", "GSETTINGS_BACKEND": "memory", "XDG_DATA_DIRS": f"{share}:/usr/share", "ITERUM_WALLPAPERS": f"{share}/iterum/wallpapers", **(env or {})}
        self.log = open(self.home / "log", "w+")
        self.process = subprocess.Popen(
            ["dbus-run-session", "--", str(BIN / "iterum-compositor"), "--window", *(["--", str(BIN / "iterum-shell")] if shell else [])],
            env={**self.xenv, **base, "ITERUM_WINDOW_SIZE": f"{size[0]}x{size[1]}", "WINIT_UNIX_BACKEND": "x11"}, stdout=self.log, stderr=self.log, start_new_session=True)
        path = wait(lambda: next((self.home / "run").glob("iterum.*.sock"), None), 15)
        if not path:
            raise DesktopError("the desktop didn't start:\n" + self.output())
        self.display = path.name.split(".")[1]
        self.env = {**base, "WAYLAND_DISPLAY": self.display, "ITERUM_SOCKET": str(path), "XDG_CURRENT_DESKTOP": "Iterum", "GDK_BACKEND": "wayland"}
        self.socket_path = str(path)
        # Programs use the same message bus as the desktop.
        for p in Path("/proc").glob("[0-9]*"):
            try:
                if (p / "comm").read_text().strip() == "iterum-composit" and str(self.home).encode() in (p / "environ").read_bytes():
                    self.compositor = int(p.name)
                    bus = [v for v in (p / "environ").read_bytes().split(b"\0") if v.startswith(b"DBUS_SESSION_BUS_ADDRESS=")]
                    self.env["DBUS_SESSION_BUS_ADDRESS"] = bus[0].split(b"=", 1)[1].decode()
            except (OSError, IndexError):
                pass
        self.connect()
        self.programs = []
        if not wait(lambda: self.state()["screens"], 10):
            raise DesktopError("no screen:\n" + self.output())
        # The virtual screen has no window manager, so nobody else gives our window the keyboard.
        window = wait(lambda: subprocess.run(["xdotool", "search", "--name", "IterumOS"], env=self.xenv, capture_output=True, text=True).stdout.split())
        subprocess.run(["xdotool", "windowfocus", "--sync", window[-1]], env=self.xenv, check=True)
        subprocess.run(["xdotool", "mousemove", str(size[0] // 2), str(size[1] // 2)], env=self.xenv, check=True)
        time.sleep(0.2)

    def connect(self):
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.connect(self.socket_path)
        self.lines = self.socket.makefile("rw")

    def configure(self, text, name="test.kdl"):
        (self.user / name).write_text(text)

    def config_text(self):
        """Every file the desktop has written or read for this user."""
        return "\n".join(p.read_text() for p in sorted(self.user.rglob("*.kdl")))

    def output(self):
        self.log.flush()
        return (self.home / "log").read_text()

    # -- asking
    def ask(self, request):
        self.lines.write(json.dumps(request) + "\n")
        self.lines.flush()
        line = self.lines.readline()
        if not line:
            raise DesktopError("the desktop closed the connection:\n" + self.output()[-3000:])
        answer = json.loads(line)
        if isinstance(answer, dict) and "error" in answer:
            raise DesktopError(answer["error"])
        return answer

    def state(self):
        return self.ask("state")["state"]

    def do(self, action, to="", **more):
        self.ask({"do": {"action": action, "to": to, **more}})

    def windows(self):
        return self.state()["windows"]

    def window(self, id=None, app=None):
        """One window by its number or program. None when there is none."""
        return next((w for w in self.windows() if (id is None or w["id"] == id) and (app is None or w["app"] == app)), None)

    def focused(self):
        return self.state()["focused"]

    def under(self, x, y):
        return self.ask({"under": {"x": x, "y": y}})["under"]["what"]

    # -- programs
    def start(self, *command, env=None):
        p = subprocess.Popen(command, env={**self.env, **(env or {})}, stdout=self.log, stderr=self.log, start_new_session=True)
        self.programs.append(p)
        return p

    def open(self, *command, env=None):
        """Starts a program and waits for its window. Returns the window."""
        before = {w["id"] for w in self.windows()}
        self.start(*command, env=env)
        new = wait(lambda: [w for w in self.windows() if w["id"] not in before], 20)
        if not new:
            raise DesktopError(f"{command} opened no window:\n" + self.output()[-3000:])
        self.settle()
        return self.window(new[0]["id"])

    def terminal(self, title="term", size=(400, 300), **more):
        """A small, fast test window."""
        return self.open("foot", f"--title={title}", f"--app-id={more.get('app', 'foot')}", "--window-size-pixels={}x{}".format(*size), "-o", "colors-dark.background=204060", "cat")

    def settle(self):
        """Waits until windows stop moving."""
        last = None
        for _ in range(200):
            now = [(w["id"], w["x"], w["y"], w["width"], w["height"]) for w in self.windows()]
            if now == last:
                time.sleep(0.3)
                return
            last = now
            time.sleep(0.1)

    # -- keys and mouse
    def xdo(self, *args):
        subprocess.run(["xdotool", *map(str, args)], env=self.xenv, check=True)
        time.sleep(0.06)

    def keys(self, *combos):
        for c in combos:
            self.xdo("key", c)

    def move(self, x, y):
        self.xdo("mousemove", int(x), int(y))

    def pointer_in(self, id):
        """Whether the pointer is in this window, as the desktop itself says."""
        x, y = self.state()["pointer"]
        w = self.window(id)
        return w["x"] <= x < w["x"] + w["width"] and w["y"] <= y < w["y"] + w["height"]

    def click(self, x, y, button=1, times=1):
        self.move(x, y)
        self.xdo("click", "--repeat", times, "--delay", 60, button)

    def drag(self, start, end, button=1, steps=8, hold=None):
        self.move(*start)
        self.xdo("mousedown", button)
        for i in range(1, steps + 1):
            self.move(start[0] + (end[0] - start[0]) * i / steps, start[1] + (end[1] - start[1]) * i / steps)
        if hold:
            hold()
        self.xdo("mouseup", button)
        time.sleep(0.1)

    # -- looking
    def picture(self, path=None):
        target = Path(path) if path else self.home / "screen.png"
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "x11grab", "-video_size", "{}x{}".format(*self.size), "-i", self.xenv["DISPLAY"],
                        "-frames:v", "1", str(target)], check=True)
        with Image.open(target) as im:
            return im.convert("RGB")

    def film(self, seconds, each=10, start=lambda: None):
        """Pictures at an even pace, for movements that are over before one picture is saved."""
        folder = self.home / "film"
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir()
        p = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-f", "x11grab", "-framerate", str(each), "-video_size", "{}x{}".format(*self.size), "-i", self.xenv["DISPLAY"],
                              "-t", str(seconds), "-c:v", "bmp", str(folder / "%04d.bmp")])
        wait(lambda: any(folder.iterdir()), 5)
        start()
        if p.wait(seconds + 20):
            raise DesktopError("filming failed")
        return [Image.open(f).convert("RGB") for f in sorted(folder.iterdir())]

    def close(self):
        for p in self.programs:
            if p.poll() is None:
                p.terminate()
        self.process.terminate()
        try:
            self.process.wait(5)
        except subprocess.TimeoutExpired:
            self.process.kill()
        # dbus-run-session waits for its child, so make sure nothing stays.
        subprocess.run(["pkill", "-g", str(os.getpgid(self.process.pid))], stderr=subprocess.DEVNULL) if self.process.poll() is None else None
        # Services that the message bus started have groups of their own.
        for p in Path("/proc").glob("[0-9]*"):
            try:
                if f"HOME={self.home}\0".encode() in (p / "environ").read_bytes():
                    os.kill(int(p.name), 15)
            except OSError:
                pass
        self.x.terminate()
        self.x.wait()
        self.log.close()
        # Services mount folders in there, and those can't be deleted.
        for line in Path("/proc/self/mounts").read_text().splitlines():
            if str(self.home) in line:
                subprocess.run(["umount", "-l", line.split()[1]], stderr=subprocess.DEVNULL)
        shutil.rmtree(self.home, ignore_errors=True)

    def __enter__(self):
        return self

    def __exit__(self, kind, *_):
        if kind:
            print("\n".join(self.output().splitlines()[-25:]))
        self.close()


class Checks:
    def __init__(self, name):
        self.name, self.failed, self.count = name, [], 0

    def __call__(self, ok, what, detail=""):
        self.count += 1
        if not ok:
            self.failed.append(what)
        print(f"[{self.name}] {'ok  ' if ok else 'FAIL'} {what}{f'  ({detail})' if detail != '' else ''}", flush=True)
        return bool(ok)


def near(a, b, slack=2):
    return all(abs(x - y) <= slack for x, y in zip(a, b))


def run(group):
    check = Checks(group.__name__)
    try:
        group(check)
    except Exception:
        traceback.print_exc()
        check(False, "ran to the end")
    print(f"[{check.name}] {check.count - len(check.failed)} of {check.count} passed", flush=True)
    return check.failed


def main(groups):
    """Runs the groups named on the command line, or all, four at a time."""
    unknown = set(sys.argv[1:]) - {g.__name__ for g in groups}
    if unknown:
        sys.exit(f"There is no group called {', '.join(unknown)}")
    (Path("out")).mkdir(exist_ok=True)
    wanted = [g for g in groups if len(sys.argv) < 2 or g.__name__ in sys.argv[1:]]
    # What measures times runs by itself, or it would measure the others.
    failed = [f for g in wanted if getattr(g, "alone", False) for f in run(g)]
    with ThreadPoolExecutor(4) as pool:
        failed += [f for r in pool.map(run, [g for g in wanted if not getattr(g, "alone", False)]) for f in r]
    print(json.dumps({"failed": failed}) if failed else "All passed.")
    sys.exit(bool(failed))
