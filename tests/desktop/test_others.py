# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 6.1: programs that nobody prepared for IterumOS get the design by themselves.

The programs are samples that come with GTK, libadwaita and Qt. What counts is what is on the
screen: the accent, what shines through, and that an open program follows a change.

Run on Linux:  python3 tests/desktop/test_others.py [GROUP]
"""
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from PIL import Image, ImageStat  # noqa: E402
from desktop import Desktop, main, wait  # noqa: E402

OUT = Path("out")
GREEN, PINK = (0, 200, 83), (255, 45, 149)
# Each opens on a page with buttons, and shows its accent there.
PROGRAMS = {"gtk3": ["gtk3-widget-factory"], "gtk4": ["gtk4-widget-factory"], "libadwaita": ["adwaita-1-demo"], "qt6": ["qt6ct"]}


def near(p, want, by=40):
    return all(abs(a - b) <= by for a, b in zip(p, want))


def count(im, want):
    return sum(near(p, want) for p in im.getdata())


class Others(Desktop):
    """A desktop in one design with the settings of GNOME in its own folder."""

    def __init__(self, design, extra=""):
        self.design = design
        super().__init__(self.text(extra), shell=True, size=(1440, 900), env={"ITERUM_NO_WELCOME": "1", "GSETTINGS_BACKEND": "dconf"})

    def text(self, extra=""):
        return f'theme {{ base "{self.design}"; {extra} }}\n'

    def dressed(self):
        """The shell writes the styles soon after it started."""
        return wait(lambda: (self.home / ".config/gtk-4.0/gtk.css").exists() and "Iterum" in self.gnome("gtk-theme"), 6)

    def run(self, *command):
        return subprocess.run(command, env=self.env, capture_output=True, text=True, timeout=10)

    def gnome(self, key):
        return self.run("gsettings", "get", "org.gnome.desktop.interface", key).stdout.strip().strip("'")

    def launch(self, *command):
        before = {w["id"] for w in self.windows()}
        # As from the Start menu: the desktop itself starts it, with the environment it gives to programs.
        self.do("run", run=" ".join(command))
        w = wait(lambda: next((w for w in self.windows() if w["id"] not in before), None), 12)
        assert w, f"{command[0]} opens no window"
        time.sleep(0.8)
        return w["id"]

    def inside(self, id):
        """The picture of a window, without its corners and frame."""
        w = self.window(id)
        return self.picture().crop((w["x"] + 12, w["y"] + 12, w["x"] + w["width"] - 12, w["y"] + w["height"] - 12))

    def shines(self, id):
        """How much a window changes when what lies behind it does."""
        seen = []
        for color in ("ffffff", "000000"):
            back = self.launch("foot", "-o", f"colors-dark.background={color}", "-o", "csd.preferred=none", "sleep", "60")
            now = self.window(id)
            self.do("resize", window=back, to=f"{now['width'] + 120}x{now['height'] + 80}")
            self.do("move", window=back, to=f"{max(0, now['x'] - 60)},{max(0, now['y'] - 40)}")
            self.do("focus", window=id)
            time.sleep(0.8)
            seen.append(self.inside(id))
            self.do("close", window=back)
            wait(lambda b=back: not self.window(b), 4)
        a, b = (ImageStat.Stat(i.convert("L")).mean[0] for i in seen)
        return a - b


def design(check, name, glass):
    with Others(name, 'accent "#00C853";') as d:
        check(d.dressed(), "the styles are written", d.output()[-300:] if not d.dressed() else "")
        check(d.gnome("color-scheme") == "prefer-dark" and d.gnome("accent-color") == "green", "browsers hear of dark and the accent", (d.gnome("color-scheme"), d.gnome("accent-color")))
        for kind, command in PROGRAMS.items():
            w = d.launch(*command)
            im = d.inside(w)
            im.save(OUT / f"others-{name}-{kind}.png")
            n = count(im, GREEN)
            # Without our style there is none at all. The first page of the libadwaita sample has only a thin line in it.
            check(n > 20, f"{kind}: the accent is ours", f"{n} points")
            by = d.shines(w)
            check(by > 6 if glass else abs(by) < 1.5, f"{kind}: {'what is behind shines through' if glass else 'nothing shines through'}", f"{by:.1f}")
            d.do("close", window=w)
            wait(lambda w=w: not d.window(w), 4)


def windows(check):
    design(check, "windows", True)


def mac(check):
    design(check, "mac", True)


def iterum(check):
    design(check, "iterum", False)


def follow(check):
    """Programs that are open change with the look, and the user's own styles stay."""
    with Others("windows", 'accent "#00C853";') as d:
        d.dressed()
        for kind in ("gtk3", "gtk4"):
            w = d.launch(*PROGRAMS[kind])
            check(count(d.inside(w), GREEN) > 60, f"{kind}: starts with the first accent")
            d.configure(d.text('accent "#FF2D95";'))
            check(wait(lambda w=w: count(d.inside(w), PINK) > 60, 6), f"{kind}: an open window takes the new one", count(d.inside(w), PINK))
            d.configure(d.text('accent "#00C853";'))
            d.do("close", window=w)
            wait(lambda w=w: not d.window(w), 4)
        w = d.launch(*PROGRAMS["libadwaita"])
        bright = lambda: ImageStat.Stat(d.inside(w).convert("L")).mean[0]  # noqa: E731
        dark = bright()
        d.configure(d.text('accent "#00C853"; scheme "light";'))
        check(wait(lambda: bright() > dark + 60, 6), "libadwaita: an open window becomes light", (dark, bright()))

        css = d.home / ".config/gtk-4.0/gtk.css"
        css.write_text(css.read_text() + "/* mine */\n")
        d.configure(d.text('accent "#FF2D95";'))
        time.sleep(1.5)
        check("/* mine */" in css.read_text() and css.read_text().count("@import") == 1, "what the user wrote stays", css.read_text())
        d.configure(d.text("other-programs #false;"))
        check(wait(lambda: css.read_text() == "/* mine */\n", 4), "one switch takes our part away again", css.read_text())
        check(d.gnome("gtk-theme") == "Adwaita", "and programs look as they were made", d.gnome("gtk-theme"))


if __name__ == "__main__":
    main([windows, mac, iterum, follow])
