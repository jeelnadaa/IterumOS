# SPDX-License-Identifier: GPL-3.0-or-later
"""Photographs and films the real desktop for the website and the trailer.

Nothing here is a drawing: the compositor, the shell and the programs run on a virtual screen, as
in tests/desktop, and are used with keys and commands.

Run on Linux, with the programs built for release:
  sudo bash site/tools/capture.sh OUTPUT GROUP...       (which sets up a neutral PC name and calls this)
Groups: windows mac iterum settings films
"""
import subprocess
import shutil
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tests/desktop"), str(ROOT / "tests/system")]
from desktop import Desktop, wait  # noqa: E402
from sound_server import SoundServer  # noqa: E402

SIZE = (1600, 900)
OUT = Path(sys.argv[1])


class Stage(Desktop):
    def __init__(self, config, sound, size=SIZE):
        super().__init__(config + '\nsearch { source "apps"; source "files"; }\n', size=size, shell=True, env={
            "ITERUM_NO_WELCOME": "1", "PULSE_SERVER": f"unix:{sound}/pulse/native", "PIPEWIRE_REMOTE": f"{sound}/pipewire-0"})
        (self.user / "wallpaper.kdl").unlink(missing_ok=True)
        (self.home / ".bashrc").write_text("PS1='\\[\\e[33m\\]ada\\[\\e[0m\\] ~ > '\ncd ~\n")
        docs = self.docs = self.home / "Documents"
        for name in ("Documents", "Downloads", "Pictures", "Music", "Videos"):
            (self.home / name).mkdir()
        for name, n in {"Projects": 14, "Holiday 2026": 21, "Invoices": 8, "Final": 3, "Final final": 9}.items():
            (docs / name).mkdir()
            for i in range(n):
                (docs / name / f"{i}.txt").write_text("x")
        for name, wall in (("Lofoten", "moonrise-dark"), ("Dunes", "dune-light"), ("Forest", "snow-light"), ("Cello", "cello-dark")):
            shutil.copy(ROOT / f"brand/wallpapers/{wall}.jpg", docs / f"{name}.jpg")
        for name in ("Budget 2027", "Letter to Ada", "Prompt ideas", "Notes"):
            (docs / f"{name}.txt").write_text("Again, but better.\n" * 30)
        time.sleep(5)

    def program(self, app, to, *command):
        self.start(*command)
        w = wait(lambda: self.window(app=app), 20)
        assert w, f"{command[0]} opens no window"
        self.do("move", window=w["id"], to=to)
        time.sleep(1.8)
        return w["id"]

    def ctl(self, *words):
        subprocess.run(["iterumctl", *words], env=self.env, check=True, capture_output=True, text=True, timeout=20)

    def shot(self, name):
        # The pointer isn't part of the picture.
        self.move(self.size[0] - 1, self.size[1] // 2)
        time.sleep(0.3)
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "x11grab", "-draw_mouse", "0", "-video_size", "{}x{}".format(*self.size), "-i", self.xenv["DISPLAY"],
                        "-frames:v", "1", str(OUT / f"{name}.png")], check=True)
        print(name, flush=True)


def design(name, sound):
    with Stage(f'theme {{ base "{name}"; }}\n', sound) as d:
        d.shot(f"{name}-desk")
        for action, scene in (("start-menu", "start"), ("quick-settings", "quick")):
            d.do(action)
            time.sleep(1.5)
            d.shot(f"{name}-{scene}")
            d.keys("Escape")
            time.sleep(0.7)
        files = d.program("org.iterum.Files", "150,90", "iterum-files", str(d.docs))
        d.xdo("type", "cell")
        d.program("org.iterum.Terminal", "760,330", "iterum-terminal")
        d.xdo("type", "iterumctl about\n")
        time.sleep(2)
        d.shot(f"{name}-work")
        d.do("focus", window=files)
        time.sleep(0.8)
        d.shot(f"{name}-files")
        for w in d.windows():
            d.do("close", window=w["id"])
        time.sleep(1)
        w = d.program("org.iterum.Settings", "330,80", "iterum-settings")
        d.shot(f"{name}-settings")
        d.do("close", window=w)
        time.sleep(0.8)
        d.do("lock")
        wait(lambda: d.state().get("locked"), 20)
        time.sleep(2)
        d.shot(f"{name}-lock")


def settings(sound):
    """One setting at a time, each state a photograph of its own, for the demo on the page."""
    with Stage('theme { base "windows"; }\n', sound) as d:
        d.program("org.iterum.Files", "300,110", "iterum-files", str(d.docs))
        for scheme in ("dark", "light"):
            d.ctl("set", "theme.scheme", scheme)
            time.sleep(3)
            for place in ("bottom", "left", "top", "right"):
                d.ctl("set", "taskbar.position", place)
                time.sleep(1.6)
                d.shot(f"set-{scheme}-{place}")


def films(sound):
    """The change of the look, as it moves."""
    d = Stage('theme { base "windows"; }\n', sound, size=(1280, 720))
    with d:
        d.program("org.iterum.Files", "160,70", "iterum-files", str(d.docs))
        for name in ("mac", "iterum", "windows"):
            d.ctl("theme", name)  # Once before, so that its pictures are ready.
            time.sleep(4)
        for name in ("mac", "iterum", "windows"):
            frames = OUT / f"film-{name}"
            shutil.rmtree(frames, ignore_errors=True)
            frames.mkdir(parents=True)
            for i, im in enumerate(d.film(3.2, 30, lambda n=name: (time.sleep(0.5), d.ctl("theme", n)))):
                im.save(frames / f"{i:03}.jpg", quality=93)
            print("film", name, flush=True)
            time.sleep(2)


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    with SoundServer() as server:
        server.plug_in("speakers", "Built-in")
        time.sleep(1)
        runtime = server.env["XDG_RUNTIME_DIR"]
        for group in sys.argv[2:]:
            {"settings": settings, "films": films}.get(group, lambda s, g=group: design(g, s))(runtime)
