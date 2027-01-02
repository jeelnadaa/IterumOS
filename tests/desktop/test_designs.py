# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 5.8: the three designs look and move as approved, and their text always fits.

Run on Linux:  python3 tests/desktop/test_designs.py [NAME OF ONE GROUP]
"""
import shutil
import subprocess
import tempfile
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from PIL import ImageChops  # noqa: E402
from desktop import ROOT, Desktop, main, wait  # noqa: E402
from eyes import Eyes  # noqa: E402

W, H = 1440, 900
OUT = Path("out")
PROGRAMS = {"iterum-files": "org.iterum.Files", "iterum-guide": "org.iterum.Guide", "iterum-settings": "org.iterum.Settings", "iterum-store": "org.iterum.Store", "iterum-tasks": "org.iterum.TaskManager", "iterum-terminal": "org.iterum.Terminal"}


class Design(Desktop):
    """A desktop as a fresh install has it, in one design."""

    def __init__(self, name, scheme="dark", more="", size=(W, H), env=None):
        super().__init__(f'theme {{ base "{name}"; scheme "{scheme}"; }}\n{more}', size=size, shell=True, env={"ITERUM_NO_WELCOME": "1", "ITERUM_CHECK_TEXT": "1", **(env or {})})
        # Its own wallpaper, not the one other tests use.
        (self.user / "wallpaper.kdl").unlink()
        wait(lambda: self.panels(), 10)
        time.sleep(1.5)
        self.eyes = Eyes(self)

    def panels(self):
        return {p["name"].removeprefix("iterum-"): p for p in self.ask("panels")["panels"]}

    def opens(self, name, action):
        self.do(action)
        ok = wait(lambda: name in self.panels(), 4)
        time.sleep(0.6)
        return ok

    def launch(self, program):
        self.start(program)
        w = wait(lambda: self.window(app=PROGRAMS[program]), 15)
        time.sleep(0.8)
        return self.window(w["id"])

    def cut(self):
        """Every text that didn't fit so far."""
        return sorted({line for line in self.output().splitlines() if "text cut:" in line})


def close(a, b, far=14):
    return all(abs(x - y) <= far for x, y in zip(a, b))


def rgb(text):
    return tuple(int(text[i:i + 2], 16) for i in (1, 3, 5))


def windows(check):
    with Design("windows") as d:
        bar = d.panels()["taskbar"]
        im = d.picture(OUT / "windows-desk.png")
        # Below and beside it lies the picture.
        dark = {k: im.getpixel(at) for k, at in {"left": (4, H - 40), "below": (W // 2, H - 4), "bar": (W // 3, H - 40)}.items()}
        check(not close(dark["below"], dark["bar"], 8) and not close(dark["left"], dark["bar"], 8) and bar["y"] + bar["height"] == H, "the taskbar floats over the picture", (dark, bar))
        behind, glass = im.getpixel((W // 2, bar["y"] - 20)), im.getpixel((200, bar["y"] + 28))
        check(not close(glass, (26, 31, 35), 6), "it is glass, not grey", (behind, glass))
        w = d.launch("iterum-files")
        d.do("maximize", window=w["id"])
        d.settle()
        now = d.window(w["id"])
        check(now["height"] + now["y"] <= bar["y"], "a maximized window leaves the bar free", now)
        d.picture(OUT / "windows-maximized.png")
        check(d.opens("menu-start", "start-menu"), "the Start menu opens")
        d.picture(OUT / "windows-start.png")


def mac(check):
    with Design("mac") as d:
        p = d.panels()
        check({"menubar", "dock"} <= set(p), "a menu bar and a Dock", list(p))
        w = d.launch("iterum-files")
        im = d.picture(OUT / "mac-files.png")
        # The buttons lie on the program's own row.
        red = (0xE5, 0x53, 0x4B)
        found = [(x, y) for x in range(w["x"], w["x"] + 100, 2) for y in range(w["y"], w["y"] + 40, 2) if close(im.getpixel((x, y)), red)]
        check(found, "the close button lies on the program's own row")
        x, y = found[len(found) // 2]
        d.click(x, y)
        check(wait(lambda: not d.window(w["id"]), 4), "and closes it")


def iterum(check):
    with Design("iterum") as d:
        # One bar can be drawn a moment before the other.
        wait(lambda: {"taskbar", "strip"} <= set(d.panels()), 10)
        p = d.panels()
        bar, strip = p["taskbar"], p["strip"]
        check((bar["x"], bar["y"], bar["width"], bar["height"]) == (0, 0, 64, H), "the thick bar fills the left side", bar)
        check(strip["x"] == 73 and strip["width"] == 8, "the thin bar lies beside it", strip)
        frame = rgb("#0D2B31")
        im = d.picture(OUT / "iterum-desk.png")
        places = {"above": (W // 2, 4), "below": (W // 2, H - 5), "right": (W - 5, H // 2), "bar": (3, H // 2), "corner": (W - 12, 12)}
        check(all(close(im.getpixel(at), frame) for at in places.values()), "the frame is all around, in the colour of the picture", {k: im.getpixel(v) for k, v in places.items()})
        check(not close(im.getpixel((W - 40, 40)), frame, 8), "with the picture inside", im.getpixel((W - 40, 40)))

        first = d.eyes.names("button", "Desktops")
        check(len(first) == 4, "one piece for each desktop", first)
        # The current desktop has the longest piece.
        y = lambda color: sum(close(im.getpixel((77, y)), color, 40) for y in range(H))  # noqa: E731
        check(y(rgb("#FF7A5A")) > 300, "the current one longest", y(rgb("#FF7A5A")))
        d.move(77, 200)
        check(wait(lambda: d.panels()["strip"]["width"] == 44, 3), "it widens under the pointer", d.panels()["strip"])
        d.picture(OUT / "iterum-strip.png")
        d.click(90, H - 60)
        check(wait(lambda: d.state()["screens"][0]["desktop"] == 4, 3), "a click goes to that desktop")
        d.do("desktop", "1")
        d.move(W // 2, H // 2)
        check(wait(lambda: d.panels()["strip"]["width"] == 8, 3), "and it gets thin again")

        w = d.launch("iterum-files")
        area = (86, 10, W - 10, H - 10)
        d.do("maximize", window=w["id"])
        d.settle()
        now = d.window(w["id"])
        check(now["x"] >= area[0] and now["y"] >= area[1] and now["x"] + now["width"] <= area[2] and now["y"] + now["height"] <= area[3], "a maximized window stays inside the frame", now)
        d.do("maximize", window=w["id"])
        d.settle()
        now = d.window(w["id"])
        im = d.picture(OUT / "iterum-files.png")
        # The circle is the last of the three shapes.
        x, y = now["x"] + now["width"] - 10 - 16, now["y"] + 28
        check(close(im.getpixel((x, y)), rgb("#FF7A5A"), 30), "the window has the circle of the logo", im.getpixel((x, y)))
        d.click(x - 64, y)
        check(wait(lambda: d.window(w["id"])["minimized"], 3), "the thin bar of the logo minimizes")
        d.do("focus", window=w["id"])
        time.sleep(0.6)
        d.click(x, y)
        check(wait(lambda: not d.window(w["id"]), 4), "and the circle closes")

        for name, action, side in [("menu-start", "start-menu", "left"), ("menu-quick", "quick-settings", "left"), ("menu-center", "notification-center", "left"), ("menu-search", "search", "top")]:
            check(d.opens(name, action), f"{name} opens")
            g = d.panels()[name]
            touches = g["x"] == 64 if side == "left" else g["y"] == 0
            im = d.picture(OUT / f"iterum-{name}.png")
            check(touches, f"{name} is a piece of the frame", g)
            at = (66, H - 100) if side == "left" else (g["x"] + g["width"] // 2, 3)
            check(close(im.getpixel(at), frame), f"{name} has its colour", im.getpixel(at))
            d.keys("Escape")
            check(wait(lambda n=name: n not in d.panels(), 3), f"Esc closes {name}")
            time.sleep(0.4)


def new_look(check):
    """Changing the look plays its movement, shows only complete pictures and never blocks."""
    for name, other, scheme in [("windows", "mac", "dark"), ("mac", "iterum", "dark"), ("iterum", "windows", "dark")]:
        with Design(name, scheme, "animations { speed 0.4; }\n") as d:
            before = d.picture()
            shots = d.film(5, start=lambda o=other: (d.user / "test.kdl").write_text(f'theme {{ base "{o}"; }}\nanimations {{ speed 0.4; }}\n'))
            after = d.picture()
            same = lambda a, b: sum(ImageChops.difference(a, b).convert("L").histogram()[24:]) < W * H * 0.01  # noqa: E731
            check(not same(before, after), f"{name} to {other}: the desktop changes")
            half = [s for s in shots if not same(s, before) and not same(s, after)]
            check(len(half) >= 5, f"{name} to {other}: with a movement in between", len(half))
            # In the middle, each part of the screen shows either the old or the new look.
            m = half[len(half) // 2]
            a, b = ImageChops.difference(m, before).convert("L"), ImageChops.difference(m, after).convert("L")
            mixed = ImageChops.darker(a, b).histogram()
            m.save(OUT / f"look-{name}-{other}.png")
            check(sum(mixed[40:]) < W * H * 0.2, f"{name} to {other}: of whole pieces", sum(mixed[40:]) / (W * H))
    with Design("windows", more="animations { speed 0.2; }\n") as d:
        t = d.terminal("Under it")["id"]
        d.do("minimize", window=t)
        time.sleep(1.5)
        (d.user / "test.kdl").write_text('theme { base "windows"; scheme "light"; }\nanimations { speed 0.2; }\n')
        time.sleep(0.8)
        d.keys("super+e")
        check(wait(lambda: d.window(app="org.iterum.Files"), 6), "keys work while the look changes")
    with Design("windows", more="") as d:
        # A clock that stands still. The minute changed in the middle of the film once, and that isn't the movement meant here.
        still = 'taskbar { clock "12:00"; date "Monday"; }\n'
        d.configure(still + 'theme { base "windows"; reduce-motion #true; }\n')
        time.sleep(0.5)
        # Loading the light picture takes its time. What counts is how long something moves.
        film = d.film(3.5, 20, lambda: d.configure(still + 'theme { base "windows"; reduce-motion #true; scheme "light"; }\n'))
        steps = [n for n in range(1, len(film)) if film[n].tobytes() != film[n - 1].tobytes()]
        check(steps and sum(film[-1].getpixel((W // 2, 40))) != sum(film[0].getpixel((W // 2, 40))), "the light look is there", len(steps))
        check(steps and (steps[-1] - steps[0]) / 20 <= 0.35, "with less motion it is over at once", [n / 20 for n in steps])


def fits(check, name, scheme, env=None, says=None):
    """Every word of ours is shown whole, at every window size from 380 × 260."""
    with Design(name, scheme, env=env) as d:
        for program in PROGRAMS:
            w = d.launch(program)
            for size in ((1000, 640), (720, 480), (520, 380), (380, 260)):
                d.ask({"do": {"action": "resize", "to": f"{size[0]}x{size[1]}", "window": w["id"]}})
                d.settle()
                now = d.window(w["id"])
                check((now["width"], now["height"]) == size, f"{name}: {program} can be {size[0]} × {size[1]}", (now["width"], now["height"])) if size[0] == 380 else None
                time.sleep(1.2)
                d.picture(OUT / f"fit-{'german-' if says else ''}{name}-{program}-{size[0]}.png")
            if says:
                e = Eyes(d, program)
                check(wait(lambda e=e, p=program: any(says[p] in n for n in e.names()), 5), f"{program} speaks German", e.names()[:20])
            d.do("close", window=w["id"])
            wait(lambda i=w["id"]: not d.window(i), 4)
        for panel, action in [("menu-start", "start-menu"), ("menu-quick", "quick-settings"), ("menu-center", "notification-center"), ("menu-power", "power-menu"), ("menu-screens", "display-mode"), ("menu-shortcuts", "shortcuts")]:
            if d.opens(panel, action):
                time.sleep(0.5)
                d.keys("Escape")
                wait(lambda p=panel: p not in d.panels(), 3)
        check(not d.cut(), f"{name}: no text is cut", d.cut())


def text_windows(check):
    fits(check, "windows", "dark")


def text_mac(check):
    fits(check, "mac", "light")


def text_iterum(check):
    fits(check, "iterum", "dark")


def text_german(check):
    """The same in German, whose words are long. The computer needs no German of its own for it."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-german-"))
    (folder / "locales").mkdir()
    texts = folder / "texts/de/LC_MESSAGES"
    texts.mkdir(parents=True)
    # It warns about the names of some signs, which is no failure.
    subprocess.run(["localedef", "-i", "de_DE", "-f", "UTF-8", str(folder / "locales/de_DE.UTF-8")], capture_output=True)
    subprocess.run(["msgfmt", "-o", str(texts / "iterum.mo"), str(ROOT / "po/de.po")], check=True)
    says = {"iterum-files": "Papierkorb", "iterum-guide": "In der Anleitung suchen", "iterum-settings": "Einstellung suchen", "iterum-store": "Programme suchen", "iterum-tasks": "Leistung", "iterum-terminal": "Neuer Tab"}
    env = {"LANG": "de_DE.UTF-8", "LC_ALL": "de_DE.UTF-8", "LOCPATH": str(folder / "locales"), "TEXTDOMAINDIR": str(folder / "texts")}
    fits(check, "windows", "dark", env, says)
    shutil.rmtree(folder, ignore_errors=True)


if __name__ == "__main__":
    assert (ROOT / "brand/fonts").is_dir()
    main([windows, mac, iterum, new_look, text_windows, text_mac, text_iterum, text_german])
