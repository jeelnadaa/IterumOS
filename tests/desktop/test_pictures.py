# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC task 5.8: the OS looks like the approved designs.

`pictures/` holds photographs of the prototype, taken by `design/check/pictures.mjs`. Here the OS is
put into the same scenes, and both pictures are compared at a size at which letters no longer count
but every panel, its place, its size and its colours do. The measure is the share of the screen that
is clearly different. Contents differ, since those of the prototype are made up, so it is never zero:

- it must stay below a limit for each scene, and
- the picture must be far closer to its own design than to the other two.

Run on Linux:  python3 tests/desktop/test_pictures.py [GROUP]
Both pictures side by side are written to out/pictures/.
"""
import shutil
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).parents[1] / "system"))
from PIL import Image, ImageChops, ImageFilter  # noqa: E402
from desktop import ROOT, Desktop, main, wait  # noqa: E402
from eyes import Eyes  # noqa: E402
from sound_server import SoundServer  # noqa: E402

HERE, OUT = Path(__file__).parent / "pictures", Path("out/pictures")
DESIGNS = ["windows", "mac", "iterum"]
# In percent of the screen. A little above what was measured when both pictures had been compared by eye.
LIMITS = {"desk": 6, "start": 12, "quick": 10, "notes": 7, "search": 7, "files": 12, "settings": 12, "tasks": 7, "lock": 7}
# Where the big clock of the lock screen is, in a picture of 160 by 100. It shows another time than the design, and how
# well 07:12 fits on 18:50 says nothing. That a clock is there is checked by itself.
CLOCKS = {"iterum": (4, 3, 50, 62), "windows": (5, 75, 40, 93), "mac": (62, 8, 99, 27)}
FOLDERS = {"Projects": 14, "Holiday 2026": 21, "Invoices": 8, "Music drafts": 9}


def small(im):
    return im.convert("RGB").resize((160, 100), Image.BOX).filter(ImageFilter.GaussianBlur(1.2))


def apart(a, b):
    """The share of the picture, in percent, where a colour is off by more than a seventh."""
    r, g, b = ImageChops.difference(small(a), small(b)).split()
    most = ImageChops.lighter(ImageChops.lighter(r, g), b)
    return 100 * sum(most.histogram()[37:]) / (160 * 100)


class Scene(Desktop):
    def __init__(self, design, sound):
        self.design = design
        # Files and programs only: the prototype finds two things for the word below, not all settings.
        super().__init__(f'theme {{ base "{design}"; }}\nsearch {{ source "apps"; source "files"; }}\n', size=(1440, 900), shell=True, env={
            "ITERUM_NO_WELCOME": "1", "PULSE_SERVER": f"unix:{sound}/pulse/native", "PIPEWIRE_REMOTE": f"{sound}/pipewire-0"})
        # The wallpaper of the design, not the one the other tests use.
        (self.user / "wallpaper.kdl").unlink(missing_ok=True)
        docs = self.home / "Documents"
        for name in ("Documents", "Downloads", "Pictures", "Music", "Videos"):
            (self.home / name).mkdir()
        for name, n in FOLDERS.items():
            (docs / name).mkdir()
            for i in range(n):
                (docs / name / f"{i}.txt").write_text("x")
        for name, wall in (("Lofoten", "moonrise-dark"), ("Dunes", "dune-light"), ("Forest", "snow-light")):
            shutil.copy(ROOT / f"brand/wallpapers/{wall}.jpg", docs / f"{name}.jpg")
        for name in ("Budget 2027", "Letter to Ada", "Recipe", "Notes"):
            (docs / f"{name}.txt").write_text("Dear Ada,\n" * 30)
        self.docs = docs
        # The programs of the ISO that aren't on every test machine. Their buttons are part of the picture.
        menu = self.home / ".local/share/applications"
        menu.mkdir(parents=True, exist_ok=True)
        for app, name in (("org.gnome.Decibels", "Music"), ("org.gnome.Loupe", "Pictures"), ("org.gnome.TextEditor", "Notes")):
            (menu / f"{app}.desktop").write_text(f"[Desktop Entry]\nType=Application\nName={name}\nIcon={app}\nExec=true\n")

    def say(self, icon, title, text):
        subprocess.run(["notify-send", "-t", "1200", "-i", icon, title, text], env=self.env, check=True, timeout=10)

    def program(self, app, *command):
        self.start(*command)
        w = wait(lambda: self.window(app=app), 15)
        assert w, f"{command[0]} opens no window"
        self.do("move", window=w["id"], to="240,120")
        time.sleep(1.6)
        return w["id"]


def look(check, design):
    OUT.mkdir(parents=True, exist_ok=True)

    def compare(d, scene):
        ours = d.picture().convert("RGB")
        want = {k: Image.open(HERE / f"{k}-{scene}.jpg").convert("RGB") for k in DESIGNS}
        both = Image.new("RGB", (1448, 450), "magenta")
        both.paste(want[design].resize((720, 450)), (0, 0))
        both.paste(ours.resize((720, 450)), (728, 0))
        both.save(OUT / f"{design}-{scene}.png")
        if scene == "lock":
            # Not in the small, soft pictures: there the thin numbers are gone.
            place = tuple(round(v * 4.5) for v in CLOCKS[design])
            bright = lambda im: sum(min(p) > 190 for p in im.resize((720, 450)).crop(place).get_flattened_data())  # noqa: E731
            check(1000 < bright(want[design]) / 2 < bright(ours) < bright(want[design]) * 2, "lock: a big clock where the design has it", (bright(ours), bright(want[design])))
            for im in (ours, *want.values()):
                x = im.width / 160, im.height / 100
                im.paste("black", tuple(round(v * x[i % 2]) for i, v in enumerate(CLOCKS[design])))
        own = apart(ours, want[design])
        other = min(apart(ours, want[k]) for k in DESIGNS if k != design)
        check(own < LIMITS[scene], f"{scene}: like the approved design", f"{own:.1f} % differ")
        check(own * 2 < other, f"{scene}: and like no other design", f"{own:.1f} % against {other:.1f} %")

    with SoundServer() as sound:
        sound.plug_in("speakers", "Built-in")
        # Listed first, usable a moment later.
        for command in (["set-default-sink", "speakers"], ["set-sink-volume", "speakers", "62%"]):
            check(wait(lambda c=command: subprocess.run(["pactl", *c], env=sound.env, capture_output=True).returncode == 0, 10), f"the speakers are ready: {command[0]}")
        with Scene(design, sound.env["XDG_RUNTIME_DIR"]) as d:
            wait(lambda: subprocess.run(["gdbus", "introspect", "-e", "-d", "org.freedesktop.Notifications", "-o", "/org/freedesktop/Notifications"], env=d.env, capture_output=True).returncode == 0, 10)
            d.say("firefox", "Ada", "The tickets are booked. Ferry at 16:45, bring a jacket.")
            d.say("org.iterum.Store", "3 updates", "Ready to install. No restart needed.")
            d.say("org.iterum.Viewer", "Pictures", "48 new photos from your phone.")
            # Until the messages are gone and the wallpaper is there in its best size.
            time.sleep(5.5)
            eyes = Eyes(d)
            compare(d, "desk")
            for action, scene in (("start-menu", "start"), ("quick-settings", "quick"), ("notification-center", "notes")):
                d.do(action)
                time.sleep(1.4)
                compare(d, scene)
                d.keys("Escape")
                time.sleep(0.7)
            d.do("search")
            time.sleep(0.7)
            d.xdo("type", "letter")
            # Files are found a moment after programs, on a slow PC a long one.
            check(wait(lambda: eyes.all("list item", "Letter to Ada"), 10), "search finds a file", eyes.names("list item"))
            time.sleep(0.8)
            compare(d, "search")
            d.keys("Escape", "Escape")
            time.sleep(0.6)
            for scene, app, command in (("files", "org.iterum.Files", ["iterum-files", str(d.docs)]), ("settings", "org.iterum.Settings", ["iterum-settings"]), ("tasks", "org.iterum.TaskManager", ["iterum-tasks"])):
                w = d.program(app, *command)
                if scene == "files":
                    d.xdo("type", "lofo")
                    time.sleep(1)
                compare(d, scene)
                d.do("close", window=w)
                wait(lambda w=w: not d.window(w), 5)
                time.sleep(0.4)
            d.do("lock")
            # The PC counts as locked at once, before the lock screen has drawn anything.
            face = Eyes(d, "iterum-lock")
            check(wait(lambda: d.state().get("locked") and face.all("password text", "Password"), 20), "the lock screen comes")
            time.sleep(1.5)
            compare(d, "lock")


def windows(check):
    look(check, "windows")


def mac(check):
    look(check, "mac")


def iterum(check):
    look(check, "iterum")


if __name__ == "__main__":
    main([windows, mac, iterum])
