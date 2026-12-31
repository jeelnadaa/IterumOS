# SPDX-License-Identifier: GPL-3.0-or-later
"""The habit checklists of SPEC section 4: what people do every day without thinking, in each design.

Every shortcut in the lists of the spec is pressed as real keys, and something has to happen that they expect.
Run on Linux:  python3 tests/desktop/test_habits.py [NAME OF ONE GROUP]
"""
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from desktop import BIN, main, wait  # noqa: E402
from test_shell import Shell  # noqa: E402


class Habits:
    """One desktop, and short ways to say what should happen."""

    def __init__(self, d, check):
        self.d, self.check = d, check

    def panels(self):
        return [p["name"].removeprefix("iterum-") for p in self.d.ask("panels")["panels"]]

    def closed(self):
        """Nothing is open any more, so that the next one begins fresh."""
        self.d.keys("Escape")
        busy = lambda: [p for p in self.panels() if p.startswith("menu-") or p in ("shot", "switcher", "edit")]  # noqa: E731
        if not wait(lambda: not busy(), 1.5):
            self.d.keys("Escape")
            wait(lambda: not busy(), 2)
        time.sleep(0.25)

    def opens(self, keys, panel, what):
        self.d.keys(keys)
        self.check(wait(lambda: panel in self.panels(), 5), f"{keys}: {what}", self.panels())
        self.closed()

    def starts(self, keys, app, what, stays=False):
        before = {w["id"] for w in self.d.windows()}
        self.d.keys(keys)
        new = lambda: next((w for w in self.d.windows() if w["id"] not in before and w["app"] == app), None)  # noqa: E731
        self.check(wait(new, 15), f"{keys}: {what}", [w["app"] for w in self.d.windows()])
        w = new()
        if w and not stays:
            self.d.do("close", window=w["id"])
            wait(lambda: not self.d.window(w["id"]), 5)
        time.sleep(0.2)
        return w

    def makes(self, keys, test, what, seconds=4, more=lambda: ""):
        self.d.keys(keys)
        self.check(wait(test, seconds), f"{keys}: {what}", more())
        time.sleep(0.2)


def pictures(d):
    return list((d.home / "Pictures").rglob("*.png"))


def windows(check):
    with Shell('theme { base "windows"; }\n') as d:
        h = Habits(d, check)
        a, b = d.terminal("One")["id"], d.terminal("Two")["id"]
        d.settle()
        h.opens("super", "menu-start", "the Start menu")
        h.makes("alt+Tab", lambda: d.focused() == a, "the window before")
        h.makes("alt+Tab", lambda: d.focused() == b, "and back again")
        h.opens("super+Tab", "menu-overview", "all windows and desktops")
        full = d.state()["screens"][0]["usable"]
        h.makes("super+Left", lambda: d.window(b)["snapped"] and d.window(b)["x"] == full[0] and abs(d.window(b)["width"] - full[2] / 2) < 12, "the left half", more=lambda: d.window(b))
        h.closed()
        h.makes("super+Right", lambda: not d.window(b)["snapped"] or d.window(b)["x"] > 300, "away from the left", more=lambda: d.window(b))
        h.closed()
        d.do("focus", window=b)
        h.makes("super+Up", lambda: d.window(b)["maximized"] or d.window(b)["snapped"], "up", more=lambda: d.window(b))
        h.makes("super+Down", lambda: not d.window(b)["maximized"], "down again", more=lambda: d.window(b))
        d.do("focus", window=b)
        h.opens("super+z", "menu-layouts", "places for the window")
        h.makes("super+d", lambda: all(w["minimized"] for w in d.windows()), "the desktop")
        h.makes("super+d", lambda: not any(w["minimized"] for w in d.windows()), "and everything back")
        h.starts("super+e", "org.iterum.Files", "Files")
        h.opens("super+r", "menu-run", "a line to run")
        first = subprocess.run([BIN / "iterumctl", "get", "taskbar.pin"], env=d.env, capture_output=True, text=True).stdout
        h.starts("super+1", first.split('"')[1], "the first pinned program")
        n = len(d.state()["desktops"])
        h.makes("super+ctrl+d", lambda: len(d.state()["desktops"]) == n + 1, "a new desktop")
        now = lambda: d.state()["screens"][0]["desktop"]  # noqa: E731
        there = now()
        h.makes("super+ctrl+Left", lambda: now() == there - 1, "the desktop on the left", more=now)
        h.makes("super+ctrl+Right", lambda: now() == there, "and on the right", more=now)
        h.makes("super+ctrl+Left", lambda: now() == there - 1, "back to the windows", more=now)
        h.opens("super+v", "menu-clipboard", "what was copied")
        h.opens("super+shift+s", "shot", "a picture of an area")
        h.opens("super+period", "menu-emoji", "emoji")
        h.starts("super+i", "org.iterum.Settings", "Settings")
        h.opens("super+a", "menu-quick", "quick settings")
        h.opens("super+n", "menu-center", "messages and the calendar")
        h.opens("super+x", "menu-system", "tools of the system")
        h.starts("ctrl+shift+Escape", "org.iterum.TaskManager", "the task manager")
        h.opens("super+p", "menu-screens", "what the screens show")
        d.do("focus", window=b)
        h.makes("alt+F4", lambda: not d.window(b), "closes the window")
        # The mouse habits: a double click on the title, and the edge of the screen.
        w = d.window(a)
        d.click(w["x"] + 120, w["y"] + 12, times=2)
        check(wait(lambda: d.window(a)["maximized"], 4), "a double click on the title makes it large", d.window(a))
        d.click(300, 12, times=2)
        check(wait(lambda: not d.window(a)["maximized"], 4), "and small again", d.window(a))
        d.settle()
        w = d.window(a)
        d.drag((w["x"] + 120, w["y"] + 12), (1, 300))
        check(wait(lambda: d.window(a)["snapped"] and d.window(a)["x"] == full[0], 4), "dragged to the edge it fills that half", d.window(a))
        h.closed()
        h.makes("super+l", lambda: d.state()["locked"], "locks")


def mac(check):
    # On a PC keyboard Cmd is the key beside the space bar, and Option the one with the logo.
    with Shell('theme { base "mac"; }\n') as d:
        h = Habits(d, check)
        a, b = d.terminal("One", app="one")["id"], d.terminal("Two", app="two")["id"]
        c = d.terminal("Three", app="two")["id"]
        d.settle()
        h.opens("alt+space", "menu-search", "search")
        h.makes("alt+Tab", lambda: d.focused() == a, "the program before", more=d.focused)
        h.makes("alt+Tab", lambda: d.focused() == c, "and back again", more=d.focused)
        h.makes("alt+grave", lambda: d.focused() == b, "another window of this program", more=d.focused)
        h.opens("ctrl+Up", "menu-overview", "all windows")
        h.opens("ctrl+Down", "menu-overview", "the windows of this program")
        now = lambda: d.state()["screens"][0]["desktop"]  # noqa: E731
        d.do("new-desktop")
        d.do("desktop", "1")
        wait(lambda: now() == 1)
        h.makes("ctrl+Right", lambda: now() == 2, "the next desktop", more=now)
        h.makes("ctrl+Left", lambda: now() == 1, "and the one before", more=now)
        h.starts("alt+super+Escape", "org.iterum.TaskManager", "ends programs that hang")
        h.starts("alt+comma", "org.iterum.Settings", "settings")
        n = len(pictures(d))
        h.makes("alt+shift+3", lambda: len(pictures(d)) > n, "a picture of the screen", 6)
        h.opens("alt+shift+4", "shot", "a picture of an area")
        h.opens("alt+shift+5", "shot", "the picture tools")
        h.opens("ctrl+alt+space", "menu-emoji", "emoji")
        d.do("focus", window=a)
        h.makes("alt+m", lambda: d.window(a)["minimized"], "into the Dock")
        d.do("focus", window=c)
        h.makes("alt+h", lambda: d.window(b)["minimized"] and d.window(c)["minimized"], "hides the program", more=lambda: (d.window(b), d.window(c)))
        d.do("focus", window=c)
        wait(lambda: not d.window(c)["minimized"])
        h.makes("alt+w", lambda: not d.window(c), "closes the window")
        d.do("focus", window=b)
        h.makes("alt+q", lambda: not d.window(b), "quits the program")
        # Closing with the red button doesn't need the keyboard, and it is on the left.
        d.do("focus", window=a)
        wait(lambda: not d.window(a)["minimized"])
        d.settle()
        w = d.window(a)
        red = (w["x"] + 20, w["y"] + 14)
        d.click(*red)
        check(wait(lambda: not d.window(a), 4), "the first button on the left closes", w)
        h.makes("ctrl+alt+q", lambda: d.state()["locked"], "locks")


def iterum(check):
    with Shell('theme { base "iterum"; }\n') as d:
        h = Habits(d, check)
        a, b = d.terminal("One")["id"], d.terminal("Two")["id"]
        d.settle()
        h.opens("super", "menu-start", "programs")
        h.opens("super+space", "menu-search", "search")
        h.starts("super+Return", "org.iterum.Terminal", "the terminal")
        h.starts("super+e", "org.iterum.Files", "Files")
        h.opens("super+c", "menu-quick", "controls")
        h.opens("super+n", "menu-center", "messages")
        d.do("focus", window=b)
        h.makes("super+Tab", lambda: d.focused() == a, "the window before", more=d.focused)
        h.opens("super+Up", "menu-overview", "all windows and desktops")
        h.makes("super+Down", lambda: all(w["minimized"] for w in d.windows()), "the desktop")
        h.makes("super+Down", lambda: not any(w["minimized"] for w in d.windows()), "and everything back")
        d.do("focus", window=b)
        h.makes("super+Left", lambda: d.window(b)["snapped"], "the left half", more=lambda: d.window(b))
        h.closed()
        d.do("focus", window=b)
        layout = lambda: d.state()["desktops"][0]["layout"]  # noqa: E731
        was = layout()
        h.makes("super+t", lambda: layout() != was, "windows arrange themselves", more=layout)
        d.do("layout", was)
        h.makes("super+f", lambda: d.window(b)["fullscreen"], "the whole screen")
        h.makes("super+f", lambda: not d.window(b)["fullscreen"], "and back")
        now = lambda: d.state()["screens"][0]["desktop"]  # noqa: E731
        h.makes("super+2", lambda: now() == 2, "the second desktop", more=now)
        h.makes("super+1", lambda: now() == 1, "and the first", more=now)
        d.do("focus", window=b)
        h.makes("super+shift+2", lambda: d.window(b)["desktop"] == 2, "takes the window along", more=lambda: d.window(b))
        d.do("focus", window=b)
        h.opens("super+b", "menu-clipboard", "what was copied")
        d.do("focus", window=b)
        h.makes("super+q", lambda: not d.window(b), "closes the window")
        h.makes("super+Escape", lambda: d.state()["locked"], "locks")


if __name__ == "__main__":
    main([windows, mac, iterum])
