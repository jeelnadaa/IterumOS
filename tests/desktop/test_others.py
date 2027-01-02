# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 6.1: programs that nobody prepared for IterumOS get the design by themselves.

The programs are samples that come with GTK, libadwaita and Qt. What counts is what is on the
screen: the accent, what shines through, and that an open program follows a change.

Run on Linux:  python3 tests/desktop/test_others.py [GROUP]
"""
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from PIL import Image, ImageStat  # noqa: E402
from desktop import BIN, Desktop, main, wait  # noqa: E402
from eyes import Eyes  # noqa: E402

OUT = Path("out")
GREEN, PINK, BLUE = (0, 200, 83), (255, 45, 149), (41, 121, 255)
# Each opens on a page with buttons, and shows its accent there.
PROGRAMS = {"gtk3": ["gtk3-widget-factory"], "gtk4": ["gtk4-widget-factory"], "libadwaita": ["adwaita-1-demo"], "qt6": ["qt6ct"]}


def near(p, want, by=40):
    return all(abs(a - b) <= by for a, b in zip(p, want))


def count(im, want):
    return sum(near(p, want) for p in im.get_flattened_data())


def runs(pid):
    try:
        return ") Z" not in Path(f"/proc/{pid}/stat").read_text()
    except OSError:
        # It may end at any moment, also while we look.
        return False


class Others(Desktop):
    """A desktop in one design with the settings of GNOME in its own folder."""

    def __init__(self, design, extra=""):
        self.design = design
        # GTK's demo has a video on one page, and its player can keep it from ending. Here only the look counts.
        env = {"ITERUM_NO_WELCOME": "1", "GSETTINGS_BACKEND": "dconf", "GTK_MEDIA": "none"}
        super().__init__(self.text(extra), shell=True, size=(1440, 900), env=env)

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
        w = wait(lambda: next((w for w in self.windows() if w["id"] not in before), None), 30)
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
            # Its title bar in front, and when another window is.
            strip = lambda w=w: ImageStat.Stat(d.inside(w).convert("RGB").crop((130, 0, d.window(w)["width"] - 160, 24))).mean  # noqa: E731
            front = strip()
            now = d.window(w)
            small = d.launch("foot", "sleep", "60")
            d.do("resize", window=small, to="300x200")
            d.do("move", window=small, to=f"{now['x'] + 40},{now['y'] + now['height'] - 240}")
            time.sleep(0.6)
            back = strip()
            # The desktop draws the one of Qt programs, and dims it.
            check(kind == "qt6" or max(abs(a - b) for a, b in zip(front, back)) < 10, f"{kind}: the title bar keeps its colour behind other windows", (front, back))
            d.do("close", window=small)
            wait(lambda s=small: not d.window(s), 4)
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
            part = d.user / "parts.kdl"
            part.write_text('parts {\n    part "button" color="#2979FF"\n}\n')
            check(wait(lambda w=w: count(d.inside(w), BLUE) > 300, 12), f"{kind}: and a new colour of the buttons", count(d.inside(w), BLUE))
            part.unlink()
            # As long as on the way there. On a busy PC with four desktops at once, GTK needs its time.
            check(wait(lambda w=w: count(d.inside(w), BLUE) < 100, 12), f"{kind}: and goes back", count(d.inside(w), BLUE))
            d.do("close", window=w)
            wait(lambda w=w: not d.window(w), 4)
        # Kvantum reads its pictures only when a program starts. So an open one keeps the whole old look: new
        # colours on old pictures could be unreadable.
        w = d.launch(*PROGRAMS["qt6"])
        old = count(d.inside(w), GREEN)
        d.configure(d.text('accent "#FF2D95";'))
        time.sleep(5)
        check(old > 60 and abs(count(d.inside(w), GREEN) - old) < 60, "qt6: an open window keeps its whole look", (old, count(d.inside(w), GREEN)))
        d.do("close", window=w)
        wait(lambda: not d.window(w), 4)
        time.sleep(1)
        w = d.launch(*PROGRAMS["qt6"])
        check(count(d.inside(w), PINK) > 60, "qt6: started again it has the new one", count(d.inside(w), PINK))
        d.configure(d.text('accent "#00C853";'))
        d.do("close", window=w)
        wait(lambda: not d.window(w), 4)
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
        # The setting follows right after the file, not at the same moment.
        check(wait(lambda: d.gnome("gtk-theme") == "Adwaita", 4), "and programs look as they were made", d.gnome("gtk-theme"))


# The same programs by the names they have in the Start menu.
IDS = {"gtk3": "gtk3-widget-factory", "gtk4": "org.gtk.WidgetFactory4", "libadwaita": "org.gnome.Adwaita1.Demo", "qt6": "qt6ct"}


def one_program(check):
    """SPEC 6.2: one program can look different from all others, and nothing else changes."""
    with Others("mac", 'accent "#00C853";') as d:
        d.dressed()
        for kind, id in IDS.items():
            r = d.run(BIN / "iterumctl", "set", "--app", id, "theme.accent", "#FF2D95")
            check(r.returncode == 0, f"{kind}: a command gives it an accent of its own", r.stderr)
        check(sorted(d.run(BIN / "iterumctl", "apps").stdout.split()) == sorted(IDS.values()), "the command lists them")
        time.sleep(1.5)
        for kind, id in IDS.items():
            before = {w["id"] for w in d.windows()}
            d.do("open", app=id)
            w = wait(lambda: next((w for w in d.windows() if w["id"] not in before), None), 12)
            check(w, f"{kind}: it starts from the menu")
            if not w:
                continue
            time.sleep(1)
            im = d.inside(w["id"])
            im.save(OUT / f"own-{kind}.png")
            # The green button of the title bar belongs to the design.
            im = im.crop((0, 40, im.width, im.height))
            check(count(im, PINK) > 20 and count(im, GREEN) == 0, f"{kind}: it has its own accent", (count(im, PINK), count(im, GREEN)))
            d.do("close", window=w["id"])
            wait(lambda i=w["id"]: not d.window(i), 4)
        # Another program keeps the look of everything.
        # Not the page with the looks: it shows accent colours to choose from, a pink one too.
        w = d.launch("iterum-settings", "windows")
        d.inside(w).save(OUT / "own-other.png")
        check(count(d.inside(w), GREEN) > 60 and count(d.inside(w), PINK) < 20, "every other program stays as it was", (count(d.inside(w), GREEN), count(d.inside(w), PINK)))
        d.do("close", window=w)

        # One of ours, its window frame, and one kind of part only.
        id = "org.iterum.Files"
        d.run(BIN / "iterumctl", "set", "--app", id, "theme.scheme", "light")
        d.run(BIN / "iterumctl", "set", "--app", id, "windows.corner-radius", "0")
        w = d.launch("iterum-files")
        bright = lambda i: ImageStat.Stat(d.inside(i).convert("L")).mean[0]  # noqa: E731
        check(bright(w) > 140, "Files is light", f"{bright(w):.0f}")
        now = d.window(w)
        corner = d.picture().getpixel((now["x"] + 1, now["y"] + 1))
        check(sum(corner) > 380, "and its window has square corners", corner)
        other = d.launch("iterum-tasks")
        check(bright(other) < 110, "while Task Manager stays dark", f"{bright(other):.0f}")
        d.do("close", window=other)
        d.run(BIN / "iterumctl", "reset", "--app", id, "theme.scheme")
        check(wait(lambda: bright(w) < 110, 6), "taking it back works while the window is open", f"{bright(w):.0f}")

        (d.user / "parts.kdl").write_text('parts {\n    part "button" color="#FF2D95"\n}\n')
        w = d.launch(*PROGRAMS["gtk4"])
        wait(lambda: count(d.inside(w), PINK) > 800, 6)
        check(count(d.inside(w), PINK) > 800, "a single part can be changed for everything", count(d.inside(w), PINK))


def scopes(check):
    """SPEC 6.2: one design, one part, and that the narrowest choice wins."""
    with Others("windows", 'accent "#00C853";') as d:
        d.dressed()
        ctl = lambda *a: d.run(BIN / "iterumctl", *a)  # noqa: E731
        check(ctl("set", "theme.accent", "#FF2D95", "--design", "mac").returncode == 0, "a command changes one design only")
        w = d.launch(*PROGRAMS["gtk4"])

        def look():
            # Below the title bar, where the Mac design has a green button.
            im = d.inside(w)
            im = im.crop((0, 40, im.width, im.height))
            return count(im, PINK), count(im, GREEN)

        check(look()[0] == 0 and look()[1] > 60, "the other design stays as it was", look())
        # In the Mac design nothing is written in the file for everything, or that would be the question here.
        d.design = "mac"
        d.configure(d.text())
        # On GitHub's small machines the program needs up to ten seconds, because others start beside it.
        check(wait(lambda: look()[0] > 60 and look()[1] < 60, 25), "in that design it counts", look())
        d.configure(d.text('accent "#00C853";'))
        time.sleep(2)
        check(look()[0] > 60, "and more than what is chosen for everything", look())
        ctl("set", "theme.accent", "#00C853", "--app", IDS["gtk4"])
        # A program reads its style once, when it starts. So it has to be written by then.
        sheet = d.home / f".local/share/iterum/apps/{IDS['gtk4']}/gtk-4.0/iterum.css"
        wait(lambda: sheet.exists() and "#00C853" in sheet.read_text(), 10)
        pid = d.window(w)["pid"]
        d.do("close", window=w)
        # While the old one still runs, it would only open another window with its old look.
        wait(lambda: not runs(pid), 20)
        time.sleep(0.5)
        before = {x["id"] for x in d.windows()}
        d.do("open", app=IDS["gtk4"])
        w = wait(lambda: next((x["id"] for x in d.windows() if x["id"] not in before), None), 12)
        time.sleep(1)
        check(look()[1] > 60 and look()[0] < 60, "one program counts more than one design", look())

        # Such a program reads its look when it starts. Settings offers to start it again.
        eyes = Eyes(d, "iterum-settings")
        mine = d.launch("iterum-settings", "look", "--app", IDS["gtk4"])
        ctl("set", "theme.accent", "#FF2D95", "--app", IDS["gtk4"])
        time.sleep(1)
        eyes.press("button", "Start again")
        old = w
        w = wait(lambda: next((x["id"] for x in d.windows() if x["id"] not in (old, mine)), None), 45)
        # GitHub's machine has shown more than once that a program can take long to close. This says what it does then.
        def doing(pid):
            try:
                stat = lambda: Path(f"/proc/{pid}/stat").read_text().rsplit(") ", 1)[1].split()  # noqa: E731
                one = stat()
                time.sleep(1)
                two = stat()
                used = sum(int(two[i]) - int(one[i]) for i in (11, 12))
                waits = sorted({f"{(t / 'comm').read_text().strip()}:{(t / 'wchan').read_text()}" for t in Path(f"/proc/{pid}/task").iterdir()})
                main = Path(f"/proc/{pid}/task/{pid}/wchan").read_text()
                return f"{two[0]}, {used} % of a processor, the main thread in {main}, {waits}"
            except OSError as e:
                return repr(e)
        state = lambda: ([(x["id"], x["app"], x["pid"]) for x in d.windows()], old, [n for n in eyes.names() if "tart again" in n or "Close its" in n],  # noqa: E731
                         [doing(x["pid"]) for x in d.windows() if x["id"] == old])
        check(w and not d.window(old), "Settings closes an open program and starts it again", None if w else state())
        # One that takes long, because it asks whether to save something or the PC is slow: GitHub's machine was.
        old, pid = w, d.window(w)["pid"]
        os.kill(pid, signal.SIGSTOP)
        try:
            eyes.press("button", "Start again")
            check(wait(lambda: eyes.all("button", "Close its windows first"), 22), "if it doesn't close, Settings says so", eyes.names("button")[:20])
            check(d.window(old), "and it is still there")
        finally:
            os.kill(pid, signal.SIGCONT)
        w = wait(lambda: next((x["id"] for x in d.windows() if x["id"] not in (old, mine)), None), 45)
        check(w and not d.window(old), "once it has closed, it is started again all the same", None if w else state())
        d.do("close", window=mine)
        wait(lambda: not d.window(mine), 4)
        time.sleep(1)
        check(look()[0] > 60, "and then it has its new look", look())
        d.do("close", window=w)
        wait(lambda: not d.window(w), 4)


def parts(check):
    """SPEC 6.2: one part of all programs."""
    with Others("mac") as d:
        d.dressed()
        (d.user / "parts.kdl").write_text('parts {\n    part "button" color="#2979FF"\n}\n')
        time.sleep(1.5)
        for kind in ("gtk3", "libadwaita", "qt6"):
            w = d.launch(*PROGRAMS[kind])
            blue = lambda: count(d.inside(w), BLUE)  # noqa: E731
            wait(lambda: blue() > 300, 4)
            d.inside(w).save(OUT / f"part-{kind}.png")
            check(blue() > 300, f"{kind}: its buttons take a colour of their own", blue())
            d.do("close", window=w)
            wait(lambda: not d.window(w), 4)


def css(check):
    """SPEC 5.10: the same style.css counts in programs that nobody prepared for it."""
    with Others("windows") as d:
        d.dressed()
        style = d.user / "style.css"
        style.write_text("button { background: #FF2D95; border-radius: 0 }\n.taskbar { background: #00C853 }\n")
        sheet = d.home / ".config/gtk-4.0/iterum.css"
        check(wait(lambda: "#FF2D95" in sheet.read_text(), 6), "the style is given to other programs")
        for name, command in PROGRAMS.items():
            w = d.launch(*command)
            pink = lambda: count(d.inside(w), PINK)  # noqa: E731,B023
            check(wait(lambda: pink() > 800, 8), f"{name}: its buttons have the colour", pink())
            d.picture(OUT / f"css-{name}.png")
            d.do("close", window=w)
            wait(lambda: w not in [x["id"] for x in d.windows()], 5)
        # Only one of them, by the short name it has in CSS.
        style.write_text("app.qt6ct button { background: #2979FF }\n")
        wait(lambda: "#FF2D95" not in sheet.read_text(), 6)
        check(wait(lambda: (d.home / ".local/share/iterum/apps/qt6ct/environment").exists(), 6), "one program gets a style of its own", list((d.home / ".local/share/iterum/apps").glob("*")))
        d.do("open", app="qt6ct")
        w = wait(lambda: next((w["id"] for w in d.windows() if "qt6ct" in w["app"]), None), 20)
        check(w and wait(lambda: count(d.inside(w), BLUE) > 800, 8), "and looks like it", w and count(d.inside(w), BLUE))
        d.picture(OUT / "css-one.png")
        other = d.launch(*PROGRAMS["gtk4"])
        check(count(d.inside(other), BLUE) < 300 + 0.02 * 800 * 600, "and the others don't", count(d.inside(other), BLUE))


def adapters(check):
    """SPEC 6.3: the real Firefox with our settings, and as it was before. VS Code by its file only."""
    with Others("windows", 'accent "#00C853";') as d:
        d.env["MOZ_ENABLE_WAYLAND"] = "1"
        d.dressed()
        # Somebody used both before.
        subprocess.run(["timeout", "20", "firefox", "--headless", "--createprofile", "default"], env=d.env, capture_output=True)
        profile = wait(lambda: next(iter([*d.home.glob(".mozilla/firefox/*default*"), *d.home.glob(".config/mozilla/firefox/*default*")]), None), 5)
        check(profile, "Firefox has a profile")
        (profile / "prefs.js").write_text('user_pref("browser.uidensity", 2);\nuser_pref("browser.aboutwelcome.enabled", false);\nuser_pref("datareporting.policy.bypassNotification", true);\n')
        code = d.home / ".config/Code - OSS/User/settings.json"
        code.parent.mkdir(parents=True)
        code.write_text('// my notes\n{\n    "editor.fontSize": 12, // small\n    "mine": true\n}\n')
        d.configure('firefox { enabled #true; tabs "left"; compact #true; bookmarks "always"; home "about:blank"; }\nvscode { enabled #true; font-size 18; minimap #false; }\n', "adapters.kdl")
        check(wait(lambda: (profile / "user.js").exists() and '"sidebar.verticalTabs", true' in (profile / "user.js").read_text(), 5), "our settings are written for it", list(profile.iterdir()))
        # It is written after the one of Firefox.
        wait(lambda: "#00C853" in code.read_text(), 5)
        text = code.read_text()
        check('"editor.fontSize": 18, // small' in text and text.startswith("// my notes") and '"mine": true' in text and "#00C853" in text, "for VS Code too, between what the user wrote", text)
        w = d.launch("firefox", "--profile", str(profile), "about:blank")
        time.sleep(4)
        im = d.inside(w)
        im.save(OUT / "adapter-firefox.png")
        # The column with the tabs on the left has the colour of the design, which is dark and not that of Firefox.
        left, page = im.crop((6, im.height // 2, 30, im.height - 40)), im.crop((im.width // 2, im.height // 2, im.width - 40, im.height - 40))
        colour = lambda i: tuple(round(v) for v in ImageStat.Stat(i.convert("RGB")).mean)  # noqa: E731
        check(max(abs(a - b) for a, b in zip(colour(left), colour(page))) > 6, "the tabs stand in a column on the left", (colour(left), colour(page)))
        d.do("close", window=w)
        wait(lambda: not d.window(w), 6)
        wait(lambda: not list(profile.glob("lock")) or not (profile / "lock").is_symlink(), 8)
        time.sleep(1.5)
        prefs = (profile / "prefs.js").read_text()
        check('"browser.uidensity", 1' in prefs and '"sidebar.verticalTabs", true' in prefs, "Firefox took them over", [x for x in prefs.splitlines() if "uidensity" in x or "sidebar" in x])
        d.configure("", "adapters.kdl")
        check(wait(lambda: not (profile / "user.js").exists(), 5) and wait(lambda: '"browser.uidensity", 2' in (profile / "prefs.js").read_text(), 5), "switched off, it is as before", (profile / "prefs.js").read_text()[-600:])
        check("verticalTabs" not in (profile / "prefs.js").read_text(), "and nothing of ours is left")
        check(wait(lambda: code.read_text() == '// my notes\n{\n    "editor.fontSize": 12, // small\n    "mine": true\n}\n', 5), "VS Code too, to the letter", code.read_text())


if __name__ == "__main__":
    main([windows, mac, iterum, follow, one_program, scopes, parts, css, adapters])
