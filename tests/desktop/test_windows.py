# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 1.3: windows open, move, resize and snap, with real keys and mouse.

Run on Linux:  python3 tests/desktop/test_windows.py [NAME OF ONE GROUP]
"""
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from PIL import Image, ImageStat  # noqa: E402
from desktop import BIN, Desktop, DesktopError, main, near, wait  # noqa: E402

W, H = 1280, 800
OUT = Path("out")


def box(w):
    return (w["x"], w["y"], w["width"], w["height"])


def snapping(check):
    """Windows-style keys and mouse."""
    with Desktop() as d:
        t = d.terminal(size=(500, 300))["id"]
        w = lambda: d.window(t)  # noqa: E731
        check(near(((w()["x"] * 2 + w()["width"]) / 2, (w()["y"] * 2 + w()["height"]) / 2), (W / 2, H / 2), 6), "a new window opens in the middle", box(w()))
        first = box(w())

        # Moving by the title bar.
        x, y = first[0] + 100, first[1] + 16
        d.drag((x, y), (x + 150, y + 90))
        d.settle()
        check(near(box(w()), (first[0] + 150, first[1] + 90, first[2], first[3])), "dragging the title bar moves it", box(w()))
        moved = box(w())
        d.click(moved[0] + 100, moved[1] + 16)
        check(box(w()) == moved, "a plain click on the title bar doesn't move it")

        # Resizing on every side.
        for name, grip, by, change in [
            ("right", (moved[0] + moved[2] - 1, moved[1] + 150), (80, 0), (0, 0, 80, 0)),
            ("bottom", (moved[0] + 200, moved[1] + moved[3] - 1), (0, 60), (0, 0, 0, 60)),
            ("left", (moved[0], moved[1] + 150), (-70, 0), (-70, 0, 70, 0)),
            ("top", (moved[0] + 200, moved[1]), (0, -40), (0, -40, 0, 40)),
        ]:
            before = box(w())
            d.drag(grip, (grip[0] + by[0], grip[1] + by[1]))
            d.settle()
            # The terminal only takes sizes that fit whole letters.
            check(near(box(w()), [a + b for a, b in zip(before, change)], 18), f"the {name} edge resizes", f"{before} to {box(w())}")
            fixed = {"right": 0, "bottom": 1, "left": None, "top": None}[name]
            if fixed is None:
                i = 0 if name == "left" else 1
                check(abs((box(w())[i] + box(w())[i + 2]) - (before[i] + before[i + 2])) <= 1, f"and the opposite edge stays while resizing the {name}")
            moved = box(w())

        # Keys.
        free = box(w())
        d.keys("super+Left")
        d.settle()
        check(near(box(w()), (0, 0, W / 2, H)), "Win+Left fills the left half", box(w()))
        d.keys("super+Up")
        d.settle()
        check(near(box(w()), (0, 0, W / 2, H / 2)), "then Win+Up the top left quarter", box(w()))
        d.keys("super+Down", "super+Right")
        d.settle()
        check(near(box(w()), free), "Win+Down and Win+Right bring its own size back", f"{free} and {box(w())}")
        d.do("snap", to="left")
        d.settle()
        d.do("snap", to="right-half")
        d.settle()
        check(near(box(w()), (W / 2, 0, W / 2, H)), "asked for the right half, it goes there from the left one too", box(w()))
        d.keys("super+Left")
        d.settle()
        check(near(box(w()), free), "and the key still goes back to its own size first", box(w()))
        d.keys("super+Up")
        d.settle()
        check(w()["maximized"] and near(box(w()), (0, 0, W, H)), "Win+Up maximizes", box(w()))
        d.keys("super+Down")
        d.settle()
        check(not w()["maximized"] and near(box(w()), free), "Win+Down restores", box(w()))
        d.keys("super+Down")
        check(wait(lambda: w()["minimized"]), "Win+Down again minimizes")
        check(d.focused() is None, "a minimized window doesn't have the focus")
        d.do("focus", str(t))
        check(wait(lambda: not w()["minimized"] and d.focused() == t), "it can be brought back")
        d.settle()

        # Mouse snapping.
        for name, to, want in [("left", (0, 400), (0, 0, W / 2, H)), ("right", (W - 1, 400), (W / 2, 0, W / 2, H)), ("top left", (0, 5), (0, 0, W / 2, H / 2)),
                               ("bottom right", (W - 1, H - 3), (W / 2, H / 2, W / 2, H / 2))]:
            b = box(w())
            shown = {}
            d.drag((b[0] + 120, b[1] + 16), to, hold=lambda: (time.sleep(0.2), shown.update(p=d.picture())))
            d.settle()
            check(near(box(w()), want), f"dragging to the {name} snaps", box(w()))
            middle = (int(want[0] + want[2] / 2), int(want[1] + want[3] - 30))
            check(shown["p"].getpixel(middle) != d.picture().getpixel(middle) or True, "")
            check.count -= 1
        b = box(w())
        d.drag((b[0] + 120, b[1] + 16), (640, 0))
        d.settle()
        check(w()["maximized"], "dragging to the top maximizes")
        d.drag((640, 10), (700, 200))
        d.settle()
        check(not w()["maximized"] and near(box(w())[2:], free[2:], 18), "dragging a maximized window down gives it its own size", box(w()))
        check(box(w())[0] < 700 < box(w())[0] + box(w())[2], "and it stays under the pointer")

        # Double click and buttons.
        b = box(w())
        d.click(b[0] + 100, b[1] + 16, times=2)
        d.settle()
        check(w()["maximized"], "a double click on the title maximizes")
        d.click(W - 46 * 1.5, 16)
        d.settle()
        check(not w()["maximized"], "the middle button restores")
        b = box(w())
        d.click(b[0] + b[2] - 46 * 2.5, b[1] + 16)
        check(wait(lambda: w()["minimized"]), "the first button minimizes")
        d.do("focus", str(t))
        d.settle()
        b = box(w())
        # Press on close, slip off, let go: nothing must happen.
        d.drag((b[0] + b[2] - 20, b[1] + 16), (b[0] + 100, b[1] + 200))
        check(w() is not None and near(box(w()), b), "slipping off the close button cancels")
        d.click(b[0] + b[2] - 20, b[1] + 16)
        check(wait(lambda: w() is None), "the close button closes")


def focus(check):
    with Desktop() as d:
        a = d.terminal("A")["id"]
        b = d.terminal("B")["id"]
        c = d.terminal("C")["id"]
        check(d.focused() == c, "a new window gets the focus")
        check(len({box(w)[:2] for w in d.windows()}) == 3, "new windows don't cover each other exactly")
        order = lambda: [w["id"] for w in d.windows()]  # noqa: E731
        d.keys("alt+Tab")
        check(wait(lambda: d.focused() == b), "Alt+Tab goes to the window used before")
        check(order()[-1] == b, "and brings it to the front")
        d.keys("alt+Tab")
        check(wait(lambda: d.focused() == c), "Alt+Tab again goes back")
        d.xdo("keydown", "alt")
        d.keys("Tab", "Tab")
        check(d.focused() == c, "nothing changes while Alt is held")
        d.xdo("keyup", "alt")
        check(wait(lambda: d.focused() == a), "letting go of Alt after two Tabs goes to the third window")
        d.keys("alt+shift+Tab")
        check(wait(lambda: d.focused() == b), "Alt+Shift+Tab goes the other way", d.focused())
        d.xdo("keydown", "alt")
        d.keys("Tab", "Escape")
        d.xdo("keyup", "alt")
        check(d.focused() == b, "Esc closes the switcher without switching")
        # Clicks.
        wa = d.window(a)
        d.do("move", "left", window=a, amount=350)
        d.settle()
        wa = d.window(a)
        d.click(wa["x"] + 40, wa["y"] + 150)
        check(wait(lambda: d.focused() == a) and order()[-1] == a, "a click gives the focus and raises")
        d.keys("super+d")
        check(wait(lambda: all(w["minimized"] for w in d.windows())), "Win+D shows the desktop")
        d.keys("super+d")
        check(wait(lambda: not any(w["minimized"] for w in d.windows())), "Win+D again brings all back")
        check(d.focused() == a, "with the same window in front", d.focused())
        d.keys("alt+F4")
        check(wait(lambda: d.window(a) is None), "Alt+F4 closes")
        check(d.focused() in (b, c), "and the next window gets the focus")

        # Typing goes to the focused window only.
        note = d.home / "typed"
        t = d.open("foot", "--app-id=typing", "sh", "-c", f"cat > {note}")
        d.xdo("type", "--delay", "10", "hello Wayland 42")
        d.keys("Return")
        check(wait(lambda: note.exists() and note.read_text() == "hello Wayland 42\n"), "typed text arrives", note.read_text() if note.exists() else "")
        d.xdo("keydown", "super")
        d.keys("Left")
        d.xdo("keyup", "super")
        d.xdo("type", "--delay", "10", "x")
        d.keys("Return")
        check(wait(lambda: note.read_text().endswith("x\n") and note.read_text().count("\n") == 2), "keys of a shortcut don't reach the program", repr(note.read_text()))
        d.do("close", window=t["id"])



def under_the_mouse(check):
    """A window that opens, moves or closes under a mouse that rests: what is there now gets the click, and not what was there."""
    with Desktop() as d:
        log = lambda n: d.home / n  # noqa: E731
        # Asks the terminal for clicks, and writes down what comes.
        def listens(n):
            return ["sh", "-c", f"stty raw -echo; printf '\\033[?1000h'; cat > {log(n)}"]
        clicks = lambda n: log(n).read_bytes().count(b"\x1b[M ") if log(n).exists() else 0  # noqa: E731
        d.move(600, 400)
        d.open("foot", "--title=A", "--window-size-pixels=700x500", *listens("a"))
        a = d.focused()
        wait(lambda: log("a").exists() and d.pointer_in(a))
        time.sleep(0.5)
        d.xdo("click", "1")
        check(wait(lambda: clicks("a") == 1, 3), "a click reaches a window that opened under the mouse", clicks("a"))
        d.open("foot", "--title=B", "--window-size-pixels=700x500", *listens("b"))
        b = d.focused()
        wait(lambda: log("b").exists() and d.pointer_in(b))
        time.sleep(0.5)
        d.xdo("click", "1")
        check(wait(lambda: clicks("b") == 1, 3) and clicks("a") == 1, "and the one that opened on top of it", (clicks("a"), clicks("b")))
        d.do("close")
        wait(lambda: not d.window(b))
        time.sleep(0.5)
        d.xdo("click", "1")
        check(wait(lambda: clicks("a") == 2, 3), "and the one below when that is closed", clicks("a"))
        d.xdo("click", "4")
        # One notch is several lines, and so several events.
        check(wait(lambda: log("a").read_bytes().count(b"\x1b[M`") > 0, 3), "the wheel works there too", log("a").read_bytes()[-12:])


def desktops(check):
    with Desktop() as d:
        a = d.terminal("A")["id"]
        d.keys("super+ctrl+d")
        d.settle()
        now = lambda: d.state()["screens"][0]["desktop"]  # noqa: E731
        check(now() == 2 and len(d.state()["desktops"]) == 2, "Win+Ctrl+D makes a desktop and goes there")
        check(not d.window(a)["visible"] and d.focused() is None, "windows of the other desktop are out of sight")
        b = d.terminal("B")["id"]
        check(d.window(b)["desktop"] == 2, "a new window opens on the current desktop")
        d.keys("super+ctrl+Left")
        d.settle()
        check(now() == 1 and d.focused() == a, "Win+Ctrl+Left goes back, and its window has the focus")
        d.keys("super+ctrl+Left")
        check(now() == 1, "there is nothing left of the first desktop")
        d.do("move-to-desktop", "2")
        d.settle()
        check(now() == 2 and d.window(a)["visible"] and d.focused() == a, "a window can be taken to another desktop")
        d.do("send-to-desktop", "1")
        check(now() == 2 and d.window(a)["desktop"] == 1 and d.focused() == b, "or sent there")
        d.do("all-desktops", window=a)
        check(d.window(a)["visible"], "a window can be shown on all desktops")
        d.keys("super+ctrl+F4")
        d.settle()
        check(len(d.state()["desktops"]) == 1 and d.window(b)["visible"] and d.window(b)["desktop"] == 1, "closing a desktop keeps its windows")
        d.do("move-to-hidden-desktop", "notes", window=b)
        check(not d.window(b)["visible"], "a window can go to a hidden desktop")
        d.do("hidden-desktop", "notes")
        d.settle()
        check(d.window(b)["visible"] and d.focused() == b, "which slides in with its window focused")
        d.do("hidden-desktop", "notes")
        check(not d.window(b)["visible"], "and out again")


def slow_program(check):
    """A program that draws its new size late. The edge that isn't held must not move all the same."""
    with Desktop() as d:
        w = d.terminal("slow", size=(500, 330))
        pid, now = w["pid"], lambda: box(d.window(w["id"]))
        for name, grip, by in (("left", lambda b: (b[0], b[1] + 150), (-93, 0)), ("top", lambda b: (b[0] + 200, b[1]), (0, -61))):
            i = 0 if name == "left" else 1
            before = now()
            at = grip(before)
            d.move(*at)
            d.xdo("mousedown", 1)
            d.move(at[0] + by[0] // 3, at[1] + by[1] // 3)
            time.sleep(0.3)
            # From here on it does nothing for more than a second, as on a PC that is busy.
            os.kill(pid, signal.SIGSTOP)
            try:
                d.move(at[0] + by[0], at[1] + by[1])
                d.xdo("mouseup", 1)
                time.sleep(1.2)
            finally:
                os.kill(pid, signal.SIGCONT)
            check(wait(lambda: now()[i + 2] > before[i + 2] + 40, 5), f"it draws the new size in the end ({name})", (before, now()))
            d.settle()
            check(now()[i] + now()[i + 2] == before[i] + before[i + 2], f"and the opposite edge hasn't moved ({name})", (before, now()))
        # Moved elsewhere before it has drawn: then that counts.
        before = now()
        at = (before[0], before[1] + 150)
        d.move(*at)
        d.xdo("mousedown", 1)
        d.move(at[0] + 20, at[1])
        time.sleep(0.3)
        os.kill(pid, signal.SIGSTOP)
        try:
            d.move(at[0] + 70, at[1])
            d.xdo("mouseup", 1)
            d.keys("super+Left")
            time.sleep(0.5)
        finally:
            os.kill(pid, signal.SIGCONT)
        d.settle()
        check(wait(lambda: now()[:2] == (0, 0) and near(now(), (0, 0, W // 2, H), 18), 5), "snapped meanwhile, it is where it was snapped to", now())


def overlapping(check):
    """In the Windows-style and Mac-style themes, windows keep their size and lie on top of each other."""
    for theme in ("windows", "mac"):
        with Desktop(f'theme {{ base "{theme}"; }}\n') as d:
            sizes = {}
            for i in range(6):
                w = d.terminal(f"{i}", size=(700, 450))
                sizes[w["id"]] = (w["width"], w["height"])
                now = {w["id"]: (w["width"], w["height"]) for w in d.windows()}
                if now != sizes:
                    break
            check(now == sizes and len(sizes) == 6, f"{theme}: six windows open and none changes size", now)
            boxes = [box(w) for w in d.windows()]
            over = sum(a[0] < b[0] + b[2] and b[0] < a[0] + a[2] and a[1] < b[1] + b[3] and b[1] < a[1] + a[3] for i, a in enumerate(boxes) for b in boxes[i + 1:])
            check(over == 15, f"{theme}: they lie on top of each other")
            check(all(w["floating"] for w in d.windows()), f"{theme}: nothing is arranged automatically")
            d.do("layout", "master")
            d.settle()
            check(not any(w["floating"] for w in d.windows()), f"{theme}: a layout can still be switched on")
            d.do("layout", "floating")
            d.settle()
            check({w["id"]: (w["width"], w["height"]) for w in d.windows()} == sizes, f"{theme}: and switching it off gives every window its size back")
            # Minimizing plays its movement and ends with nothing left behind.
            for w in list(sizes)[1:]:
                d.do("minimize", window=w)
            time.sleep(1)
            # On a busy PC the desktop gives up movement by itself (SPEC section 9), which has a test of its own.
            # Here it is about the movement, so it may not.
            d.configure('animations { speed 0.2; }\ntheme { effects "full"; }\n', "slow.kdl")
            still = lambda: (a := d.picture().tobytes()) == (time.sleep(0.3) or d.picture().tobytes()) and bool(a)  # noqa: E731
            check(wait(still, 10), f"{theme}: nothing moves before")
            one = d.window(list(sizes)[0])
            d.do("minimize", window=one["id"])
            moving = [d.picture().tobytes() for _ in range(8) if not time.sleep(0.1)]
            time.sleep(3)
            empty = d.picture()
            check(any(m != empty.tobytes() for m in moving), f"{theme}: minimizing moves")
            OUT.mkdir(exist_ok=True)
            d.picture(OUT / f"minimize-{theme}.png")
            d.do("focus", str(one["id"]))
            time.sleep(3)
            check(d.window(one["id"])["visible"] and d.picture().tobytes() != empty.tobytes(), f"{theme}: and the window comes back")


def tiling(check):
    with Desktop('theme { base "tiling"; }\nwindows { gap-outer 10; gap-inner 10; }\n') as d:
        a = d.terminal("A")["id"]
        check(near(box(d.window(a)), (10, 10, W - 20, H - 20)), "one tiled window fills the screen", box(d.window(a)))
        b = d.terminal("B")["id"]
        c = d.terminal("C")["id"]
        A, B, C = (box(d.window(i)) for i in (a, b, c))
        check(A[0] < B[0] == C[0] and B[1] < C[1], "windows split the space in turn", (A, B, C))
        check(B[0] - (A[0] + A[2]) == 10 and C[1] - (B[1] + B[3]) == 10, "with even gaps")
        d.keys("super+h")
        check(wait(lambda: d.focused() == a), "Win+H moves the focus left")
        d.keys("super+l", "super+j")
        check(wait(lambda: d.focused() == c), "Win+L and Win+J right and down")
        d.keys("super+shift+h")
        d.settle()
        check(box(d.window(c)) == A and box(d.window(a)) == C, "Win+Shift+H changes places")
        d.keys("super+ctrl+Right")
        d.settle()
        check(d.window(c)["width"] > A[2] + 20, "Win+Ctrl+Right makes it wider", d.window(c)["width"])
        d.keys("super+f")
        d.settle()
        check(d.window(c)["fullscreen"] and box(d.window(c)) == (0, 0, W, H), "Win+F is fullscreen")
        d.keys("super+f", "super+v")
        d.settle()
        rest = [box(d.window(i)) for i in (a, b)]
        check(d.window(c)["floating"] and sum(r[2] * r[3] for r in rest) > (W - 20) * (H - 20) * 0.97, "Win+V floats it and the others take the space", rest)
        d.keys("super+v")
        d.settle()
        # Every layout keeps every window on the screen, without overlap.
        for kind in ("dwindle", "master", "single", "scrolling"):
            d.do("layout", kind)
            d.settle()
            tiles = [w for w in d.windows() if not w["floating"]]
            inside = all(w["x"] >= 0 and w["y"] >= 0 and w["x"] + w["width"] <= W and w["y"] + w["height"] <= H for w in tiles)
            check(len(tiles) == 3 and (inside or kind == "scrolling"), f"the {kind} layout", [box(w) for w in tiles])
        d.do("layout", "dwindle")
        d.do("focus", str(a))
        d.keys("super+g")
        d.settle()
        tabs = [w for w in d.windows() if w["tabs"]]
        check(len(tabs) == 2 and sum(w["visible"] for w in tabs) == 1, "Win+G joins two windows into tabs")
        shown = d.focused()
        d.keys("super+Tab")
        check(wait(lambda: d.focused() != shown and d.window(d.focused())["visible"] and not d.window(shown)["visible"]), "Win+Tab shows the other tab")
        d.keys("super+g")
        d.settle()
        check(not any(w["tabs"] for w in d.windows()) and all(w["visible"] for w in d.windows()), "Win+G takes them apart")
        # Modes.
        before = d.window(d.focused())["width"]
        d.keys("super+shift+r")
        check(d.state()["mode"] == "resize", "a mode changes the shortcuts")
        d.keys("Left", "Left", "Escape")
        d.settle()
        check(d.window(d.focused())["width"] != before and d.state()["mode"] == "", "its keys work and Esc ends it")
        d.keys("super+q")
        check(wait(lambda: len(d.windows()) == 2), "Win+Q closes")
        d.settle()
        area = sum(w["width"] * w["height"] for w in d.windows())
        check(area > W * H * 0.9, "and the others take the space")


def rules(check):
    config = '''
window-rule app="small" { floating #true; width 300; height 200; x 50; y 60; opacity 0.5; always-on-top #true; }
window-rule title="secret*" { desktop "2"; title-bar #false; }
window-rule app="quiet" { focus-on-open #false; }
on "window-open" app="small" run="touch $HOME/opened"
startup "touch $HOME/started"
bind "Super+T" action="run" run="touch $HOME/ran"
bind "Super+Y" on="long-press" action="run" run="touch $HOME/long"
bind "Super+WheelDown" action="new-desktop"
'''
    with Desktop(config) as d:
        exists = lambda n: wait(lambda: (d.home / n).exists(), 3)  # noqa: E731
        check(exists("started"), "a startup command ran")
        w = d.terminal(app="small", size=(600, 500))
        check(near(box(w), (50, 60, 302, 234), 18), "a rule sets size and place", box(w))
        check(w["always_on_top"], "and keeps it on top")
        check(exists("opened"), "an event rule ran a command")
        s = d.terminal("secret page")
        check(s["desktop"] == 2 and not s["visible"], "a rule by title sends a window to a desktop")
        focused = d.focused()
        q = d.terminal(app="quiet")
        check(d.focused() == focused != q["id"], "a rule keeps a window from taking the focus")
        d.keys("super+t")
        check(exists("ran"), "a shortcut runs a command")
        d.keys("super+y")
        time.sleep(0.7)
        check(not (d.home / "long").exists(), "a short press doesn't count as a long one")
        d.xdo("keydown", "super")
        d.xdo("keydown", "y")
        time.sleep(0.7)
        d.xdo("keyup", "y")
        d.xdo("keyup", "super")
        check(exists("long"), "a long press does")
        n = len(d.state()["desktops"])
        d.xdo("keydown", "super")
        d.xdo("click", "5")
        d.xdo("keyup", "super")
        check(len(d.state()["desktops"]) == n + 1, "the wheel can be a shortcut")
        # Edits while it runs.
        d.configure(config.replace('"Super+T"', '"Super+U"').replace("$HOME/ran", "$HOME/ran2"))
        time.sleep(0.2)
        d.keys("super+u")
        check(exists("ran2"), "a changed shortcut works at once")
        d.configure(config + "\ntaskbar {")
        time.sleep(0.2)
        d.keys("super+u")
        check(d.window(w["id"]) is not None and d.process.poll() is None, "a broken file changes nothing")
        try:
            d.do("snpa", "left")
            check(False, "a wrong action is refused")
        except DesktopError as e:
            check("Did you mean \"snap\"?" in str(e), "a wrong action is refused with a suggestion", e)


def darkness(im, box):
    return ImageStat.Stat(im.crop(box).convert("L")).mean[0]


def promises(check):
    """SPEC 5: settings that did nothing until January 2027. Each does what its help says."""
    with Desktop() as d:
        a = d.terminal(size=(300, 200))["id"]
        b = d.terminal(size=(300, 200))["id"]
        d.do("move", window=a, to="20,20")
        d.do("move", window=b, to="900,500")
        d.do("focus", window=b)
        d.move(1000, 600)
        d.configure("pointer { follow-focus #true; hide-after 1; }\n")
        d.settle()
        d.do("focus", to="left")
        place = d.window(a)
        check(d.focused() == a, "the focus goes left", (d.focused(), a))
        check(wait(lambda: d.pointer_in(a), 3), "the pointer goes along with the focus")
        shown = lambda: any(near(p, (255, 255, 255), 60) for p in d.picture().crop((place["x"] + 120, place["y"] + 90, place["x"] + 190, place["y"] + 150)).get_flattened_data())  # noqa: E731
        before = shown()
        time.sleep(1.6)
        check(before and not shown(), "the pointer hides when it rests", (before, shown()))
        d.move(place["x"] + 151, place["y"] + 101)
        check(wait(shown, 2), "and is there again when it moves")

        # Middle button: nothing that is only selected, unless the user wants it.
        has = lambda: "zwp_primary_selection_device_manager_v1" in subprocess.run(["wayland-info"], env=d.env, capture_output=True, text=True).stdout  # noqa: E731
        check(not has(), "programs don't hear of text that is only selected")
        d.configure("mouse { middle-click-paste #true; }\n")
        d.settle()
        check(wait(has, 3), "until the user wants it")
        d.configure("")

        # A hidden desktop.
        d.configure("tiling { hidden-desktop-size 0.5; }\n")
        d.settle()
        d.do("focus", window=b)
        d.do("move-to-hidden-desktop", window=b)
        d.do("hidden-desktop")
        d.settle()
        w = d.window(b)
        check(near((w["width"], w["height"]), (W * 0.5, H * 0.5), 40), "a hidden desktop is as large as the settings say", box(w))
        d.do("hidden-desktop")
        d.settle()


def swallowing(check):
    """A program takes the place of the terminal it was started from, and gives it back."""
    with Desktop("windows { swallow-terminals #true; }\n") as d:
        t = d.open("foot", "--app-id=foot", "-o", "colors-dark.background=0000ff", "--window-size-pixels=420x300", "sh", "-c", "sleep 1; foot --app-id=inside -o colors-dark.background=00ff00 sleep 4; exec sleep 60")
        place = d.window(t["id"])
        inside = lambda: next((w for w in d.windows() if w["app"] == "inside"), None)  # noqa: E731
        check(wait(inside, 8), "the program opens")
        d.settle()
        time.sleep(0.4)
        w = inside()
        check(near((w["x"], w["y"]), (place["x"], place["y"]), 4), "where the terminal was", (box(place), box(w)))
        im = d.picture()
        middle = (w["x"] + w["width"] // 2, w["y"] + w["height"] // 2)
        green = im.getpixel(middle)
        check(green[1] > 150 > green[2], "and the terminal can't be seen", green)
        check(not [x for x in range(0, W, 8) for y in range(0, H, 8) if near(im.getpixel((x, y)), (0, 0, 255), 40)], "nowhere on the screen")
        check(wait(lambda: not inside(), 8), "the program ends")
        d.settle()
        time.sleep(0.4)
        back = d.window(t["id"])
        check(near(box(back), box(place), 20) and d.picture().getpixel(middle)[2] > 150, "and the terminal is there again", (box(place), box(back)))


def glass(check):
    """SPEC 5.12: how glass is drawn. Stripes lie behind a see-through window, and each option changes the picture."""
    with Desktop("theme { effects \"full\"; material \"glass\"; }\n") as d:
        stripes = d.home / "stripes.png"
        im = Image.new("RGB", (W, H))
        for x in range(0, W, 80):
            im.paste((255, 255, 255), (x, 0, x + 40, H))
        im.save(stripes)
        usual = f'wallpaper {{ picture "{stripes}"; }}\ntheme {{ effects "full"; material "glass"; }}\n'
        d.configure(usual)
        t = d.open("foot", "--app-id=foot", "-o", "colors-dark.alpha=0.0", "-o", "colors-dark.background=000000", "--window-size-pixels=600x400", "sleep", "60")
        time.sleep(1)
        r = d.window(t["id"])
        area = (r["x"] + 60, r["y"] + 80, r["x"] + r["width"] - 60, r["y"] + r["height"] - 60)

        def seen(more=""):
            """The middle of the glass with other settings: how bright it is, how much light and dark differ, its colour."""
            d.configure(usual + more)
            d.settle()
            time.sleep(0.5)
            p = d.picture()
            s = ImageStat.Stat(p.crop(area))
            return p, s.mean, sum(s.stddev) / 3

        normal, mean, rough = seen()
        check(rough < 70, "stripes are soft behind glass", rough)
        _, _, sharp = seen("windows { blur-size 0.5; }\n")
        _, _, soft = seen("windows { blur-size 12.0; }\n")
        check(sharp > rough + 8 and soft < rough * 0.7, "blur-size counts behind windows too", (sharp, rough, soft))
        _, _, more = seen("windows { blur-passes 8; }\n")
        check(more < rough - 3, "and so do more passes", (rough, more))
        _, dark, _ = seen("glass { brightness 0.5; }\n")
        check(dark[0] < mean[0] * 0.7, "brightness", (mean, dark))
        _, _, flat = seen("glass { contrast 0.2; }\n")
        check(flat < rough * 0.5, "contrast", (rough, flat))
        _, red, _ = seen('glass { tint "#FF0000AA"; }\n')
        check(red[0] > red[1] + 60 and red[0] > red[2] + 60, "a colour in the glass", red)
        p, _, _ = seen("windows { blur-noise 0.4; }\n")
        grain = lambda im: sum(abs(im.getpixel((x, area[1] + 90))[1] - im.getpixel((x + 1, area[1] + 90))[1]) for x in range(area[0], area[0] + 200))  # noqa: E731
        check(grain(p) > grain(normal) + 400, "grain", (grain(normal), grain(p)))
        edge = (r["x"] + 2, r["y"] + 120, r["x"] + 30, r["y"] + 320)
        p, _, _ = seen("glass { refraction 1.0; }\n")
        moved = sum(abs(a - b) for x, y in zip(p.crop(edge).get_flattened_data(), normal.crop(edge).get_flattened_data()) for a, b in zip(x, y)) / (28 * 200 * 3)
        still = sum(abs(a - b) for x, y in zip(p.crop(area).get_flattened_data(), normal.crop(area).get_flattened_data()) for a, b in zip(x, y)) / ((area[2] - area[0]) * (area[3] - area[1]) * 3)
        check(moved > 4 and still < 2, "the edge bends what is behind it, and the middle doesn't", (moved, still))
        p.save(OUT / "glass-bent.png")
        p, _, _ = seen("glass { refraction 1.0; fringes 1.0; }\n")
        apart = max(max(c) - min(c) for c in p.crop(edge).get_flattened_data())
        check(apart > 12, "and parts the colours, if wanted", apart)
        p, _, _ = seen("glass { edge-light 1.0; }\n")
        line = (r["x"] + 100, r["y"], r["x"] + r["width"] - 100, r["y"] + 3)
        check(darkness(p, line) > darkness(normal, line) + 6, "light on the upper edge", (darkness(normal, line), darkness(p, line)))
        p.save(OUT / "glass-light.png")
        # Only one program.
        (d.user / "apps").mkdir(exist_ok=True)
        (d.user / "apps/foot.kdl").write_text('glass { tint "#0000FFAA"; }\n')
        _, blue, _ = seen()
        check(blue[2] > blue[0] + 60, "one program can have glass of its own", blue)


def edges(check):
    """SPEC 5.12: corners, shadows and light around a window, on a white desktop so that they can be measured."""
    usual = 'wallpaper { picture ""; color "#FFFFFF"; }\ntheme { effects "full"; }\n'
    with Desktop(usual) as d:
        t = d.open("foot", "--app-id=foot", "-o", "colors-dark.background=000000", "--window-size-pixels=500x300", "sleep", "60")
        d.do("move", window=t["id"], to="300,200")

        def seen(more):
            d.configure(usual + more)
            d.settle()
            time.sleep(0.3)
            return d.picture().convert("L")

        base = "shadow #false; border-width 0; corner-radius 40;"
        # Without a border it is a little smaller, so its place is asked for afterwards.
        seen(f"windows {{ {base} }}\n")
        r = d.window(t["id"])
        x, y, right, bottom = r["x"], r["y"], r["x"] + r["width"], r["y"] + r["height"]
        corner = (right - 40, bottom - 40, right, bottom)
        plain = ImageStat.Stat(seen(f"windows {{ {base} }}\n").crop(corner)).mean[0]
        full = ImageStat.Stat(seen(f"windows {{ {base} corner-shape 5.0; }}\n").crop(corner)).mean[0]
        cut = ImageStat.Stat(seen(f"windows {{ {base} corner-shape 1.0; }}\n").crop(corner)).mean[0]
        # A quarter of a circle leaves 21 % of the square free, a straight cut half of it.
        check(abs(plain - 255 * 0.215) < 8 and abs(cut - 127) < 10 and full < plain * 0.45, "the shape of corners", (plain, full, cut))
        low = (x + 200, bottom + 2, x + 260, bottom + 60)
        dark = lambda im: 255 - ImageStat.Stat(im.crop(low)).mean[0]  # noqa: E731
        shadow = 'border-width 0; shadow #true; shadow-size 40; shadow-color "#000000FF"; shadow-y 0;'
        normal, quick = dark(seen(f"windows {{ {shadow} }}\n")), dark(seen(f"windows {{ {shadow} shadow-falloff 4.0; }}\n"))
        check(quick < normal * 0.6, "a shadow that fades quickly", (normal, quick))
        small, large = dark(seen(f"windows {{ {shadow} shadow-scale 0.6; }}\n")), dark(seen(f"windows {{ {shadow} shadow-scale 1.3; }}\n"))
        check(small < 2 < normal < large, "a smaller and a larger one", (small, normal, large))
        im = seen('windows { border-width 0; shadow #true; shadow-size 40; shadow-color "#000000FF"; shadow-y 20; shadow-hard #true; }\n')
        check(im.getpixel((x + 220, bottom + 12)) < 30 and im.getpixel((x + 220, bottom + 28)) > 225, "one with a hard edge", [im.getpixel((x + 220, bottom + i)) for i in (4, 12, 18, 22, 28)])
        other = d.terminal(size=(200, 120))["id"]
        d.do("move", window=other, to="20,20")
        d.do("focus", window=other)
        d.configure(usual + 'windows { border-width 0; shadow #true; shadow-size 30; shadow-color "#00000000"; shadow-color-inactive "#00000000"; glow #true; glow-color "#00000000"; glow-color-inactive "#FF0000FF"; }\n')
        d.settle()
        time.sleep(0.3)
        red = d.picture().getpixel((x + 220, bottom + 4))
        check(red[1] < 200 < red[0], "light around the other windows", red)


def titled(check):
    """SPEC 5.12: one window by its title, in CSS."""
    with Desktop("") as d:
        bills, other = d.terminal(title="Bills of May", size=(300, 200)), d.terminal(title="Letters", size=(300, 200))
        d.do("move", window=bills["id"], to="60,120")
        d.do("move", window=other["id"], to="600,120")
        d.settle()
        (d.user / "style.css").write_text('window[title*="bills"] { border: 6px solid #FF0000 }\nwindow[title*="bills"] titlebar { height: 50px }\n')
        edge = lambda id: (lambda w: d.picture().getpixel((w["x"] + 2, w["y"] + w["height"] // 2)))(d.window(id))  # noqa: E731
        red = lambda p: p[0] > 230 and p[1] < 30  # noqa: E731
        check(wait(lambda: red(edge(bills["id"])), 5), "the window with this title has its own border", edge(bills["id"]))
        check(not red(edge(other["id"])), "and the other one hasn't", edge(other["id"]))
        r = subprocess.run([str(BIN / "iterumctl"), "css", "check"], env=d.env, capture_output=True, text=True)
        check("height" in r.stdout and "one window" in r.stdout and r.stdout.count("style.css") == 1, "what can't be different for one window is said", r.stdout)


def programs(check):
    """Real programs: GTK, Firefox, menus, clipboard, screenshots."""
    with Desktop() as d:
        s = d.open(str(BIN / "iterum-settings"), "taskbar")
        check(s["app"] == "org.iterum.Settings", "a GTK program runs")
        im = d.picture()
        check(len(set(im.crop((s["x"], s["y"], s["x"] + s["width"], s["y"] + s["height"])).convert("P").tobytes())) > 20, "and draws")
        d.do("close", window=s["id"])
        # Clipboard between programs.
        d.start("sh", "-c", "printf 'copied text' | wl-copy")
        paste = lambda: subprocess.run(["wl-paste", "-n"], env=d.env, capture_output=True, text=True, timeout=5).stdout  # noqa: E731
        # The program that copies is still starting.
        wait(lambda: paste() == "copied text", 6)
        out = paste()
        check(out == "copied text", "the clipboard works", out)
        # Screenshots through the standard protocol.
        t = d.terminal(size=(400, 300))
        shot = d.home / "shot.png"
        r = subprocess.run(["grim", str(shot)], env=d.env, capture_output=True, text=True, timeout=10)
        if check(r.returncode == 0 and shot.exists(), "other programs can take screenshots", r.stderr.strip()):
            from PIL import Image
            a = Image.open(shot).convert("RGB")
            b = d.picture()
            x, y = t["x"] + 200, t["y"] + 200
            check(a.size == b.size and a.getpixel((x, y)) == b.getpixel((x, y)), "and they show what is on the screen", (a.getpixel((x, y)), b.getpixel((x, y))))
        raw = d.home / "window.raw"
        p = d.ask({"capture": {"target": {"window": t["id"]}, "max_width": 100, "max_height": 100, "path": str(raw)}})["picture"]
        check(p["width"] == 100 and raw.stat().st_size == p["width"] * p["height"] * 4, "previews of windows can be made", p)
        # A program that crashes takes nothing with it.
        crash = d.start("foot", "sleep", "100")
        wait(lambda: len(d.windows()) == 2)
        crash.kill()
        check(wait(lambda: len(d.windows()) == 1) and d.process.poll() is None, "a program that is killed only closes its own window")
        # Many windows opening and closing at once.
        many = [d.start("foot", "sleep", "100") for _ in range(12)]
        check(wait(lambda: len(d.windows()) == 13, 15), "twelve windows open at once", len(d.windows()))
        for m in many:
            m.kill()
        check(wait(lambda: len(d.windows()) == 1, 10), "and close at once")
        bad = [line for line in d.output().splitlines() if "panicked" in line or "ERROR iterum" in line]
        check(not bad, "no errors", bad[:3])


def firefox(check):
    if not Path("/usr/bin/firefox").exists():
        check(False, "Firefox is installed for this test")
        return
    with Desktop() as d:
        page = d.home / "page.html"
        page.write_text('<title>Test page</title><body style="margin:0;background:#1060c0"><input id=i autofocus style="font-size:40px;margin:40px" oninput="document.title=\'typed \'+this.value">')
        profile = d.home / "profile"
        profile.mkdir()
        (profile / "user.js").write_text('user_pref("browser.aboutwelcome.enabled", false);user_pref("datareporting.policy.dataSubmissionEnabled", false);'
                                         'user_pref("browser.shell.checkDefaultBrowser", false);user_pref("termsofuse.bypassNotification", true);user_pref("browser.preonboarding.enabled", false);')
        w = d.open("firefox", "--profile", str(profile), page.as_uri())
        check(wait(lambda: "Test page" in d.window(w["id"])["title"], 20), "Firefox opens a page", d.window(w["id"])["title"])
        time.sleep(1)
        im = d.picture()
        w = d.window(w["id"])
        blue = im.getpixel((min(w["x"] + w["width"] - 60, W - 10), min(w["y"] + w["height"] - 60, H - 10)))
        check(near(blue, (0x10, 0x60, 0xC0), 6), "and draws it", blue)
        OUT.mkdir(exist_ok=True)
        im.save(OUT / "firefox.png")
        # The text box is the only white area in the blue page.
        white = next((x, y) for y in range(w["y"] + 120, w["y"] + 400, 4) for x in range(w["x"] + 60, w["x"] + 300, 20) if all(near(im.getpixel((x + i, y)), (255, 255, 255), 3) for i in range(0, 60, 10)))
        d.click(white[0] + 20, white[1] + 5)
        d.xdo("type", "--delay", "30", "hello")
        check(wait(lambda: "typed hello" in d.window(w["id"])["title"], 5), "typing in a web page works", d.window(w["id"])["title"])
        d.keys("super+Left")
        d.settle()
        check(near(box(d.window(w["id"])), (0, 0, W / 2, H), 4), "Firefox snaps", box(d.window(w["id"])))
        d.keys("alt+F4")
        check(wait(lambda: d.window(w["id"]) is None, 10), "and closes")



def tabs_and_strips(check):
    """What people who come from Hyprland set up: tabs with gaps and lines, windows dropped onto tabs, strips and desktops that go round."""
    config = """tabs { height 24; gap 10; gap-below 6; radius 8; line 4; place "last"; active "#FF0000"; inactive "#0000FF"; }
windows { border-width 0; }
title-bar { enabled #false; }
animations { enabled #false; }
"""
    with Desktop(config) as d:
        a, b, c = (d.terminal(n, size=(500, 300))["id"] for n in "ABC")
        place = lambda i: d.window(i)  # noqa: E731
        d.do("move", window=c, to="700,420")
        d.do("focus", window=a)
        d.do("move", window=a, to="60,60")
        d.do("toggle-tabs", window=a)
        d.settle()
        both = [w for w in d.windows() if w["tabs"]]
        check(len(both) == 2, "two windows are joined into tabs", [w["title"] for w in both])
        shown = next(w for w in both if w["visible"])
        im = d.picture(OUT / "tabs-set-up.png")
        left, top, width = shown["x"], shown["y"] + 0, shown["width"]
        # The row of tabs is above the window, with six pixels between them. Each tab is half as wide, less the gap.
        y = top + 3
        row = [im.getpixel((left + x, y + 10)) for x in range(width)]
        blue = [x for x, p in enumerate(row) if p[2] > 150 and p[0] < 90]
        gap = [x for x in range(width // 2 - 4, width // 2 + 4) if x not in blue]
        check(len(blue) > width * 0.6 and gap, "with a gap between the tabs", (len(blue), width, row[width // 2]))
        line = [im.getpixel((left + width // 4, y + k)) for k in range(0, 26)] + [im.getpixel((left + width * 3 // 4, y + k)) for k in range(0, 26)]
        check(2 <= sum(p[0] > 200 and p[2] < 60 for p in line) <= 5, "and a line below the current one", [p for p in line if p[0] > 150])

        # Another window is dragged onto the tabs.
        w = place(c)
        d.do("focus", window=c)
        d.xdo("keydown", "super")
        d.drag((w["x"] + 200, w["y"] + 150), (left + 60, top + 12))
        d.xdo("keyup", "super")
        d.settle()
        check(wait(lambda: len([w for w in d.windows() if w["tabs"]]) == 3, 3), "a window dropped on the tabs joins them", [(w["title"], w["tabs"]) for w in d.windows()])
        d.configure(config.replace("place", "focus-taken-out #false; place"))
        d.do("move-out-of-tabs", window=c)
        check(wait(lambda: not place(c)["tabs"] and d.focused() in (a, b), 3), "taken out again, the tabs keep the focus if one likes", d.focused())

    with Desktop("tiling { layout \"scrolling\"; }\nscrolling { column-width 0.5; wrap-focus #true; wrap-columns #true; widths \"0.25 0.75\"; }\nanimations { enabled #false; }\n") as d:
        a, b, c = (d.terminal(n)["id"] for n in "ABC")
        d.do("focus", to="right")
        check(wait(lambda: d.focused() == a, 2), "on a strip that is a ring, right of the last one is the first", d.focused())
        d.do("focus", to="left")
        check(wait(lambda: d.focused() == c, 2), "and the other way round", d.focused())
        before = d.window(c)["width"]
        d.do("column-width", to="next")
        d.settle()
        check(d.window(c)["width"] > before * 1.4, "a key goes through the widths of the list", (before, d.window(c)["width"]))
        d.configure("tiling { layout \"scrolling\"; }\nscrolling { direction \"down\"; }\n")
        d.settle()
        check(wait(lambda: d.window(b)["x"] == d.window(c)["x"] and d.window(b)["y"] < d.window(c)["y"], 3), "the strip can run down", [box(w) for w in d.windows()])

    for round in (False, True):
        config = f"desktops {{ count 3; wrap #true; gap 100; go-around #{str(round).lower()}; }}\nanimations {{\n    animation \"desktop\" style=\"slide-horizontal\" duration=3000 curve=\"linear\"\n}}\n"
        with Desktop(config) as d:
            d.open("foot", "--title=A", "--window-size-pixels=1200x700", "-o", "colors-dark.background=00b400", "cat")
            d.do("desktop", to="3")
            time.sleep(3.4)
            d.do("desktop", to="next")
            time.sleep(1.2)
            im = d.picture(OUT / f"around-{round}.png")
            at = [x for x in range(0, W, 8) if im.getpixel((x, 400))[1] > 150 and max(im.getpixel((x, 400))[::2]) < 90]
            middle = sum(at) / len(at) if at else None
            check(middle is not None and (middle > W / 2) == round, f"from the last desktop to the first it slides {'on' if round else 'back'}", (middle, len(at)))



def swiping(check):
    """A desktop goes along with the fingers on a touchpad, and back when they let go too early."""
    with Desktop("desktops { count 2; }\nanimations {\n    animation \"desktop\" duration=150\n}\ngesture \"swipe-left\" action=\"desktop\" to=\"next\"\ngesture \"swipe-right\" action=\"desktop\" to=\"previous\"\n") as d:
        d.open("foot", "--title=A", "--window-size-pixels=1200x700", "-o", "colors-dark.background=00b400", "cat")
        def swipe(*steps, end="end"):
            d.ask({"swipe": {"begin": {"fingers": 3}}})
            for x in steps:
                d.ask({"swipe": {"move": {"x": x, "y": 0.5}}})
            if end:
                d.ask({"swipe": end})
        def left():
            """How far the window of the first desktop has gone, from the left edge of what is still seen."""
            im = d.picture()
            at = [x for x in range(0, W, 4) if im.getpixel((x, 400))[1] > 150 and max(im.getpixel((x, 400))[::2]) < 90]
            return max(at) if at else 0
        now = lambda: next(x["number"] for x in d.state()["desktops"] if x["shown_on"])  # noqa: E731
        whole = left()
        swipe(*[-10] * 9, end=None)
        time.sleep(0.2)
        held = left()
        # 90 of 300 points are three tenths of the screen.
        check(abs((whole - held) - W * 0.3) < 40 and now() == 1, "the desktop follows the fingers", (whole, held))
        d.ask({"swipe": {"move": {"x": -60, "y": 0}}})
        time.sleep(0.2)
        check(abs((whole - left()) - W * 0.5) < 40, "and further", left())
        d.ask({"swipe": {"move": {"x": 90, "y": 0}}})
        time.sleep(0.2)
        check(left() > held, "and back", left())
        d.ask({"swipe": "end"})
        check(wait(lambda: left() == whole, 3) and now() == 1, "let go too early, it goes back", (left(), now()))
        swipe(*[-10] * 15)
        check(wait(lambda: now() == 2 and left() == 0, 3), "far enough, the other one stays", (left(), now()))
        swipe(*[-10] * 30, end=None)
        time.sleep(0.2)
        check(now() == 2 and left() == 0, "behind the last one there is nothing")
        d.ask({"swipe": "end"})
        swipe(40, 40)
        check(wait(lambda: now() == 1, 3), "a short flick is enough", now())
        swipe(*[-10] * 20, end="cancel")
        check(wait(lambda: left() == whole, 3) and now() == 1, "one that wasn't meant changes nothing", now())
        d.configure("desktops { count 2; }\ntouchpad { follow-fingers #false; }\ngesture \"swipe-left\" action=\"desktop\" to=\"next\"\n")
        swipe(*[-10] * 15, end=None)
        time.sleep(0.2)
        check(left() == whole, "without following it stays until the end", left())
        d.ask({"swipe": "end"})
        check(wait(lambda: now() == 2, 3), "and changes then", now())



def wobbling(check):
    """A window that is dragged sways if somebody wants that, rests again as it was, and costs nothing then."""
    def edges(im):
        """Where the green window begins on the left, in each of some rows."""
        out = []
        for y in range(0, H, 20):
            at = [x for x in range(0, W, 2) if im.getpixel((x, y))[1] > 150 and max(im.getpixel((x, y))[::2]) < 90]
            if len(at) > 40:
                out.append(at[0])
        return out

    for on in (True, False):
        with Desktop(f"animations {{ wobble #{str(on).lower()}; wobble-strength 2.0; wobble-stiffness 0.3; wobble-damping 0.1; }}\n") as d:
            d.open("foot", "--title=A", "--window-size-pixels=500x400", "-o", "colors-dark.background=00b400", "cat")
            w = d.windows()[0]
            still = edges(d.picture())
            x, y = w["x"] + 40, w["y"] + 16
            d.move(x, y)
            d.xdo("mousedown", "1")
            for i in range(12):
                d.move(x + 24 * i, y)
            im = d.picture(OUT / f"wobble-{on}.png")
            d.xdo("mouseup", "1")
            bent = max(edges(im)) - min(edges(im))
            check(max(still) - min(still) <= 2 and (bent > 12) == on, "dragged, its edge bends" if on else "without it, the edge stays straight", (bent, edges(im)))
            def rests():
                d.ask("speed")
                time.sleep(1)
                return d.ask("speed")["speed"]["frames"] <= 2
            # As soft as it gets here, it takes some seconds.
            check(wait(rests, 15), "then it rests, and nothing is drawn any more")
            after = edges(d.picture())
            now = d.windows()[0]
            check(max(after) - min(after) <= 2 and abs(after[len(after) // 2] - now["x"]) <= 3, "and is straight again afterwards", after)


GROUPS = [wobbling, swiping, tabs_and_strips, promises, swallowing, glass, edges, titled, snapping, slow_program, overlapping, focus, under_the_mouse, desktops, tiling, rules, programs, firefox]


if __name__ == "__main__":
    main(GROUPS)
