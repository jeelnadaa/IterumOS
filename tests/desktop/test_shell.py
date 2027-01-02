# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 2.1: the parts around the windows work with keys, mouse and a screen reader.

Run on Linux:  python3 tests/desktop/test_shell.py [NAME OF ONE GROUP]
"""
import json
import os
import random
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timedelta
from pathlib import Path
from zoneinfo import ZoneInfo

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).parents[1] / "system"))
from authority import Authority  # noqa: E402
from desktop import BIN, ROOT, Desktop, main, near, wait  # noqa: E402
from eyes import Eyes  # noqa: E402
from sound_server import SoundServer  # noqa: E402

W, H = 1280, 800
QUIET = {"ITERUM_NO_WELCOME": "1"}


class Shell(Desktop):
    """A desktop with the shell, once its first bar is there."""

    def __init__(self, config="", **more):
        super().__init__(config, shell=True, env={**QUIET, **more.pop("env", {})}, **more)
        self.eyes = Eyes(self)
        wait(lambda: self.panels(), 15)
        time.sleep(1.2)

    def panels(self):
        """The parts on the screen, by name."""
        return {p["name"].removeprefix("iterum-"): p for p in self.ask("panels")["panels"]}

    def opens(self, name, timeout=4):
        return bool(wait(lambda: name in self.panels(), timeout))

    def closes(self, name, timeout=4):
        return bool(wait(lambda: name not in self.panels(), timeout))

    def run(self, *command, **more):
        return subprocess.run(command, env=self.env, capture_output=True, text=True, timeout=20, **more)

    def notify(self, *args):
        return self.run("notify-send", *args).stdout.strip()

    def settings(self, part):
        """What the user's own files say now."""
        return "\n".join(f.read_text() for f in self.user.glob("*.kdl"))


# The Windows-style bar is 56 high and floats 10 above the edge. The space around it belongs to it.
BAR = 66


def taskbar(check):
    with Shell() as d:
        e, p = d.eyes, d.panels()["taskbar"]
        check((p["x"], p["y"], p["width"], p["height"]) == (0, H - BAR, W, BAR), "the taskbar fills the bottom edge", p)
        a = d.open("foot", "--title=One", "cat")["id"]
        d.do("maximize")
        d.settle()
        w = d.window(a)
        check(w["y"] + w["height"] == H - BAR, "a maximized window ends at the taskbar", w["y"] + w["height"])
        d.do("maximize")
        d.settle()
        b = e.one("button", "Foot", "Taskbar")
        check("One" in b["name"] or "1 window" in b["name"], "an open program is in the taskbar, with its window", b["name"])
        d.click(p["x"] + b["x"] + b["width"] / 2, p["y"] + 20)
        check(wait(lambda: not d.window(a)["visible"]), "a click on the active program minimizes it")
        d.click(p["x"] + b["x"] + b["width"] / 2, p["y"] + 20)
        check(wait(lambda: d.window(a)["visible"] and d.focused() == a), "another click brings it back")

        # The button must stay the same one while it changes, or a click in that moment is lost.
        d.move(p["x"] + b["x"] + b["width"] / 2, p["y"] + 20)
        d.xdo("mousedown", 1)
        d.do("minimize", window=a)
        wait(lambda: not d.window(a)["visible"])
        time.sleep(0.4)
        d.xdo("mouseup", 1)
        check(wait(lambda: d.window(a)["visible"]), "a click counts even if the button changes while it is pressed")

        # Pinning, from the menu of the right button.
        d.click(p["x"] + b["x"] + b["width"] / 2, p["y"] + 20, button=3)
        pin = wait(lambda: [x for x in e.all("button") if x["name"].startswith("Pin")])
        check(pin, "a right click shows a menu", e.names("button"))
        e.press("button", pin[0]["name"])
        check(wait(lambda: '"foot"' in d.settings("taskbar") or "foot" in d.settings("taskbar")), "pinning writes the settings file", d.settings("taskbar"))
        d.do("close", window=a)
        wait(lambda: d.window(a) is None)
        time.sleep(0.4)
        check(wait(lambda: e.all("button", "Foot", "Taskbar")), "a pinned program stays after its window closed")
        first = e.one("button", "Foot", "Taskbar")
        d.click(p["x"] + first["x"] + 15, p["y"] + 20)
        check(wait(lambda: d.window(app="foot"), 10), "a click on a pinned program starts it")

        # The corner shows the desktop.
        d.click(W - 1, H - 1)
        check(wait(lambda: not any(w["visible"] for w in d.windows())), "the corner shows the desktop")

        # Changes in the file show at once.
        for side, want in [("top", (0, 0, W, BAR)), ("left", (0, 0, BAR, H)), ("right", (W - BAR, 0, BAR, H))]:
            d.configure(f'taskbar {{ position "{side}"; }}\n')
            ok = wait(lambda: (lambda p: p and near((p["x"], p["y"], p["width"], p["height"]), want))(d.panels().get("taskbar")), 3)
            check(ok, f"the taskbar moves to the {side}", d.panels().get("taskbar"))
        d.configure('taskbar { height 72; margin 10; item "start"; item "space"; item "clock"; }\n')
        ok = wait(lambda: (lambda p: p and p["height"] == 82 and p["width"] == W and p["y"] == H - 82)(d.panels().get("taskbar")), 3)
        check(ok, "height and margin change", d.panels().get("taskbar"))
        time.sleep(0.3)
        names = e.names("button", "Taskbar")
        check(len(names) == 2, "only the chosen items are there", names)
        d.configure('taskbar { autohide "always"; }\n')
        d.move(400, 300)
        hidden = wait(lambda: (lambda p: p and p["y"] >= H - 4)(d.panels().get("taskbar")), 4)
        check(hidden, "it hides by itself", d.panels().get("taskbar"))
        d.move(640, H - 1)
        check(wait(lambda: d.panels()["taskbar"]["y"] == H - BAR, 3), "and comes back when the pointer touches the edge", d.panels()["taskbar"])
        d.configure("taskbar { enabled #false; }\n")
        check(d.closes("taskbar"), "it can be turned off")


def start_menu(check):
    with Shell() as d:
        e = d.eyes
        d.keys("super")
        check(d.opens("menu-start"), "the Windows key opens the Start menu")
        check(wait(lambda: e.one("entry", "Search", "Start menu")["focused"]), "and the keyboard is in the search box")
        for part in ["Pinned", "All programs", "Settings", "Power", "Firefox"]:
            check(e.all(None, part, "Start menu"), f'it has "{part}"')
        d.keys("super")
        check(d.closes("menu-start"), "the Windows key closes it again")

        # Combinations with the Windows key must not open it.
        w = d.terminal()["id"]
        d.keys("super+Left")
        time.sleep(0.5)
        check("menu-start" not in d.panels(), "Win+Left doesn't open it")

        # Many, because a machine shared with others, as at GitHub, is slow for seconds at a time.
        times = []
        for _ in range(15):
            began = time.monotonic()
            d.do("start-menu")
            wait(lambda: "menu-start" in d.panels(), 2, 0.002)
            times.append((time.monotonic() - began) * 1000)
            d.keys("Escape")
            check(d.closes("menu-start"), "Esc closes it") if len(times) == 1 else d.closes("menu-start")
            time.sleep(0.3)
        check(sorted(times)[7] < 150, "it opens quickly, even in the slow test build", [round(t) for t in times])
        check(wait(lambda: d.focused() == w), "the window gets the keyboard back")

        # Without any pause: what is typed while the menu still opens belongs to it.
        subprocess.run(["xdotool", "key", "super", "type", "--delay", "8", "foo"], env=d.xenv, check=True)
        first = wait(lambda: [r for r in e.all("list item", None, "Start menu") if r["selected"]])
        check(first and first[0]["name"].startswith("Foot"), "typing finds a program", first and first[0]["name"])
        n = len(d.windows())
        d.keys("Return")
        check(wait(lambda: len(d.windows()) > n, 10), "Enter starts it")
        check(d.closes("menu-start"), "and the menu closes")

        d.keys("super")
        d.opens("menu-start")
        time.sleep(0.2)
        e.press("button", "All programs", "Start menu")
        rows = wait(lambda: len(e.all("list item", None, "Start menu")) > 3 and e.names("list item", "Start menu"))
        check(rows and rows == sorted(rows, key=str.lower), "all programs are listed by name", rows)
        d.click(60, 60)
        check(d.closes("menu-start"), "a click elsewhere closes it")
        d.click(d.panels()["taskbar"]["x"] + e.one("button", "Start", "Taskbar")["x"] + 15, H - 20)
        check(d.opens("menu-start"), "the Start button opens it")
        d.click(d.panels()["taskbar"]["x"] + e.one("button", "Start", "Taskbar")["x"] + 15, H - 20)
        check(d.closes("menu-start"), "and closes it")


def quick_typing(check):
    """Shortly after closing, the menu is made anew. Letters typed at that moment must not get lost.
    On a fast PC they never were, so everything here shares a single processor core."""
    all_cores = os.sched_getaffinity(0)
    os.sched_setaffinity(0, {random.choice(sorted(all_cores))})
    try:
        with Shell() as d:
            lost = []
            for i in range(12):
                pause = [0, 0.05, 0.1, 0.15, 0.2, 0.25][i % 6]
                d.do("start-menu")
                d.opens("menu-start")
                d.keys("Escape")
                d.closes("menu-start")
                time.sleep(pause)
                subprocess.run(["xdotool", "key", "super", "type", "--delay", "8", "foo"], env=d.xenv, check=True)
                first = wait(lambda: [r for r in d.eyes.all("list item", None, "Start menu") if r["selected"]], 10)
                if not first or not first[0]["name"].startswith("Foot"):
                    lost.append(pause)
                d.keys("Escape", "Escape")
                d.closes("menu-start")
            check(not lost, "letters typed while the menu is made anew arrive", f"lost after {lost} s")
            n = len(d.windows())
            subprocess.run(["xdotool", "-"], input="key super\ntype --delay 8 foot\nkey Return\n", text=True, env=d.xenv, check=True)
            check(wait(lambda: len(d.windows()) > n, 15), "Enter right after the last letter starts the program")
    finally:
        os.sched_setaffinity(0, all_cores)


def weather(check):
    """Everything here is real except the service on the internet: a program called `curl` answers for it."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-weather-"))
    asked, degrees = folder / "asked", folder / "degrees"
    asked.touch()
    degrees.write_text("3.4")
    (folder / "curl").write_text(f"""#!/bin/sh
for url; do :; done
echo "$url" >> {asked}
[ -s {degrees} ] || exit 6
case "$url" in
*geocoding*) echo '{{"results":[{{"name":"Oslo","latitude":59.91273,"longitude":10.74609}}]}}';;
*) echo '{{"current":{{"temperature_2m":'$(cat {degrees})',"weather_code":61,"is_day":1}},"hourly":{{"weather_code":[61,61,61,61,3,3]}}}}';;
esac
""")
    (folder / "curl").chmod(0o755)
    bar = "taskbar { start-items weather space; }\n"
    with Shell(bar, env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}"}) as d:
        shown = lambda: next((n for n in d.eyes.names("button", "Taskbar") if n.startswith("Weather")), None)  # noqa: E731
        time.sleep(1)
        check(not shown() and not asked.read_text(), "without a place there is none, and nobody is asked", asked.read_text())
        d.configure(bar + 'weather { place "Oslo"; }\n')
        check(wait(shown) == "Weather, Oslo: 3°, Cloudy later", "with a place it is on the bar", shown())
        urls = asked.read_text().split()
        check(len(urls) == 2 and urls[0].endswith("name=Oslo") and "latitude=59.91&longitude=10.75&" in urls[1], "only the place is told, and only roughly", urls)
        d.picture().save("out/weather.png")
        d.configure(bar + 'weather { place "Oslo"; unit "fahrenheit"; }\n')
        check(wait(lambda: "38°" in (shown() or "")), "in Fahrenheit", shown())
        degrees.write_text("")
        n = len(asked.read_text().split())
        d.configure(bar + 'weather { place "Oslo"; unit "celsius"; }\n')
        wait(lambda: len(asked.read_text().split()) > n)
        time.sleep(0.5)
        check(shown() == "Weather, Oslo: 3°, Cloudy later", "without a network the last answer stays", shown())
        d.configure(bar)
        check(wait(lambda: not shown()), "without the place it is gone again", shown())
    shutil.rmtree(folder)


def permission(check):
    """SPEC section 8: a program that needs more rights gets our question, and only polkit may put it."""
    with Authority() as polkit, Shell(env=polkit.shell) as d:
        e = d.eyes
        a = wait(polkit.agent, 10)
        check(a and a["kind"] == "unix-session" and a["session-id"] == "7", "polkit hears who asks in this session", a)
        w = d.terminal()["id"]
        said = lambda c: wait(lambda: polkit.answer(c), 6)  # noqa: E731

        polkit.ask("one", "Authentication is needed to install programs", command_line="/usr/bin/iter install gimp")
        check(d.opens("menu-permission"), "a question opens the window")
        texts = [x["name"] for x in e.all(None, None, "Allow this?")]
        check("Authentication is needed to install programs" in texts and "/usr/bin/iter install gimp" in texts, "it says what is wanted, and the exact command", texts)
        time.sleep(0.5)
        d.picture().save("out/permission.png")
        d.xdo("type", "--delay", "20", polkit.PASSWORD)
        d.keys("Return")
        check(said("one") == "yes" and polkit.checked == [("root", "one", True)], "the right password allows it", (polkit.answer("one"), polkit.checked))
        check(d.closes("menu-permission") and wait(lambda: d.focused() == w), "the window goes, and the program has the keyboard again")

        polkit.checked.clear()
        polkit.ask("two", "Second")
        polkit.ask("three", "Third")
        d.opens("menu-permission")
        for n in range(3):
            check(wait(lambda: e.one("password text", "Password", "Allow this?")["focused"]), f"try {n + 1}: the keyboard is in the field")
            d.xdo("type", "--delay", "20", f"wrong{n}")
            d.keys("Return")
            wait(lambda n=n: len(polkit.checked) > n, 6)
            if n == 0:
                check(wait(lambda: e.all(None, "That password isn't right.", "Allow this?")), "a wrong one is said")
        check(said("two") == "org.freedesktop.PolicyKit1.Error.Cancelled" and not any(r for *_, r in polkit.checked), "three wrong ones end it", polkit.checked)
        check(wait(lambda: "Third" in e.names(None, "Allow this?")), "then the next question comes")
        d.keys("Escape")
        check(said("three") == "org.freedesktop.PolicyKit1.Error.Cancelled" and d.closes("menu-permission"), "Esc says no")

        polkit.ask("four", "Fourth")
        d.opens("menu-permission")
        polkit.cancel("four")
        check(d.closes("menu-permission") and said("four"), "it goes when the program doesn't need it any more")
        check(polkit.stranger() == "org.freedesktop.DBus.Error.AccessDenied" and "menu-permission" not in d.panels(), "another program can't put such a question")


def searching(check):
    with Shell() as d:
        e = d.eyes
        d.keys("super+s")
        check(d.opens("menu-search"), "Win+S opens search")
        time.sleep(0.2)
        d.xdo("type", "--delay", "30", "12*(3+4)")
        check(wait(lambda: e.all("list item", "= 84", "Search")), "it calculates", e.names("list item", "Search"))
        d.keys("Return")
        check(d.closes("menu-search") and wait(lambda: d.run("wl-paste", "-n").stdout == "84"), "Enter copies the result", d.run("wl-paste", "-n").stdout)
        (d.home / "Documents").mkdir()
        (d.home / "Documents/budget-2027.txt").write_text("x")
        d.keys("super+s")
        d.opens("menu-search")
        time.sleep(0.2)
        d.xdo("type", "--delay", "30", "budget")
        check(wait(lambda: e.all("list item", "budget-2027.txt", "Search")), "it finds files")
        d.keys("ctrl+a", "BackSpace")
        d.xdo("type", "--delay", "30", "accent")
        check(wait(lambda: e.all("list item", "Accent colour", "Search")), "it finds single settings", e.names("list item", "Search"))
        d.keys("Return")
        w = wait(lambda: d.window(app="org.iterum.Settings"), 10)
        check(w, "and opens them in Settings")
        d.keys("super+r")
        check(d.opens("menu-run"), "Win+R opens the Run box")
        time.sleep(0.2)
        d.xdo("type", "--delay", "30", "foot --title=ran cat")
        d.keys("Return")
        check(wait(lambda: any(w["title"] == "ran" for w in d.windows()), 10), "and runs a command", d.windows())


def switching(check):
    with Shell() as d:
        a, b, c = (d.terminal(t)["id"] for t in ("Alpha", "Beta", "Gamma"))
        d.xdo("keydown", "alt")
        d.xdo("key", "Tab")
        check(d.opens("switcher"), "holding Alt+Tab shows the windows")
        names = d.eyes.names(window="Window switcher")
        check(all(any(n in x for x in names) for n in ("Alpha", "Beta", "Gamma")), "all of them are there", names)
        d.xdo("key", "Tab")
        d.picture(Path("out") / "switcher.png")
        d.xdo("keyup", "alt")
        check(wait(lambda: d.focused() == a), "two steps go to the third window", d.window(d.focused())["title"])
        check(d.closes("switcher"), "letting go closes it")
        seen = []
        d.xdo("keydown", "alt")
        d.keys("Tab")
        d.xdo("keyup", "alt")
        end = time.monotonic() + 0.5
        while time.monotonic() < end:
            seen.append("switcher" in d.panels())
        check(d.focused() == c and not any(seen), "a quick Alt+Tab switches without showing anything", (d.window(d.focused())["title"], sum(seen)))

        d.keys("super+Tab")
        check(d.opens("menu-overview"), "Win+Tab shows all windows and desktops")
        time.sleep(0.4)
        d.eyes.press("button", "Beta", "All windows and desktops")
        check(wait(lambda: d.focused() == b) and d.closes("menu-overview"), "choosing one shows it")
        d.keys("super+Tab")
        d.opens("menu-overview")
        time.sleep(0.3)
        d.eyes.press("button", "New desktop", "All windows and desktops")
        check(wait(lambda: len(d.state()["desktops"]) == 2), "a new desktop can be made here")
        time.sleep(0.5)
        d.keys("super+Tab")
        d.opens("menu-overview")
        time.sleep(0.4)
        d.picture(Path("out") / "overview.png")
        d.eyes.press("button", "Desktop 1", "All windows and desktops")
        check(wait(lambda: d.state()["screens"][0]["desktop"] == 1), "and the first one is a click away")


def snap_help(check):
    with Shell() as d:
        a, b = (d.terminal(t)["id"] for t in ("Left one", "Other"))
        d.do("focus", window=a)
        d.keys("super+Left")
        check(d.opens("menu-suggest"), "after snapping, the other windows are offered for the free half")
        # It has a place only once it is drawn.
        p = wait(lambda: (lambda p: p if p and p["width"] else None)(d.panels().get("menu-suggest"))) or {"x": 0}
        check(p["x"] >= W / 2 - 4, "in the free half", p)
        d.do("focus", window=b)
        check(d.closes("menu-suggest"), "they go when I do something else")
        out = d.home / "typed"
        d.open("foot", "--title=typing", "sh", "-c", f"cat > {out}")
        d.keys("super+Left")
        d.opens("menu-suggest")
        d.xdo("type", "at once")
        d.keys("Return")
        check(wait(lambda: out.exists() and out.read_text() == "at once\n"), "typing right after snapping goes to the window", out.read_text())
        d.do("close")
        time.sleep(0.4)
        d.do("focus", window=a)
        d.do("maximize", window=a)
        d.do("maximize", window=a)
        d.keys("super+Left")
        d.opens("menu-suggest")
        time.sleep(0.3)
        d.eyes.press("button", "Other")
        d.settle()
        w = d.window(b)
        check(near((w["x"], w["width"]), (W / 2, W / 2)), "choosing one fills it", w)
        d.keys("super+z")
        check(d.opens("menu-layouts"), "Win+Z shows the layouts")
        time.sleep(0.2)
        d.eyes.press("button", "Layout 3, part 3")
        d.settle()
        w = d.window(d.focused())
        check(near((w["x"], w["width"]), (W * 2 / 3, W / 3), 3), "a part of a layout can be chosen", w)
        d.configure("snapping { suggest #false; }\n")
        d.do("focus", window=a)
        d.keys("super+Right")
        time.sleep(0.8)
        check("menu-suggest" not in d.panels(), "the suggestions can be turned off")


def notifications(check):
    with Shell("notifications { seconds 2; }\n") as d:
        e = d.eyes
        d.notify("-a", "Mail", "New message", "Hello <b>you</b>")
        check(d.opens("notifications"), "a notification appears")
        check(wait(lambda: e.all("label", "Hello you")), "with its text", e.names("label"))
        d.picture(Path("out") / "notification.png")
        check(d.closes("notifications", 6), "and goes away by itself")
        news = lambda: [n for n in e.names("button", "Taskbar") if "notification" in n]  # noqa: E731
        check(any("1 notification," in n for n in news()), "the clock counts it", news())
        d.keys("super+n")
        check(d.opens("menu-center") and wait(lambda: e.all("label", "New message", "Notifications and calendar")), "it stays in the notification centre")
        check(e.all(None, "Calendar", "Notifications and calendar"), "next to the calendar")
        e.press("button", "Clear all", "Notifications and calendar")
        check(wait(lambda: not news() and not e.all("label", "New message")), "and can be cleared", news())
        d.keys("Escape")

        # Answers go back to the program.
        d.configure("notifications { seconds 10; }\n")
        time.sleep(0.3)
        p = subprocess.Popen(["notify-send", "--wait", "-A", "yes=Answer", "Question"], env=d.env, stdout=subprocess.PIPE, text=True)
        e.press("button", "Answer")
        try:
            check(p.communicate(timeout=5)[0].strip() == "yes", "a button on it tells the program")
        except subprocess.TimeoutExpired:
            check(False, "a button on it tells the program")
        p.kill()

        number = d.notify("-p", "First")
        d.notify("-r", number, "Second")
        check(wait(lambda: e.all("label", "Second")) and not e.all("label", "First"), "a program can replace its own notification")
        d.closes("notifications", 15)

        d.configure("notifications { do-not-disturb #true; }\n")
        time.sleep(0.3)
        d.notify("Quiet one")
        time.sleep(0.6)
        check("notifications" not in d.panels(), "do not disturb keeps them away")
        d.configure('notifications {\n    do-not-disturb #true\n    always "Family"\n}\n')
        time.sleep(0.4)
        d.notify("-a", "Family", "Dinner is ready")
        check(d.opens("notifications"), "a program that may always interrupt does")
        d.closes("notifications", 8)
        d.configure('notifications {\n    never "org.shop.App"\n}\n')
        time.sleep(0.4)
        d.notify("-a", "Shop", "-h", "string:desktop-entry:org.shop.App", "Buy more")
        time.sleep(1)
        check("notifications" not in d.panels(), "one that may never doesn't, by the name of its file too")
        d.notify("-u", "critical", "Battery almost empty")
        check(d.opens("notifications"), "but not urgent ones")
        for i in range(120):
            d.notify("-e" if i % 2 else "-t", *([] if i % 2 else ["500"]), f"Many {i}")
        check(d.panels() and d.state(), "120 at once do no harm")


def quick_settings(check):
    with Shell() as d:
        e = d.eyes
        d.keys("super+a")
        check(d.opens("menu-quick"), "Win+A opens quick settings")
        time.sleep(0.3)
        check(e.one("toggle button", "Dark", "Quick settings")["checked"], "dark mode is on")
        before = d.picture().getpixel((W - 200, H - 24))
        e.press("toggle button", "Dark", "Quick settings")
        check(wait(lambda: re.search(r'scheme="?light|scheme "light"', d.settings("theme"))), "turning it off is written to the file", d.settings("theme"))
        after = wait(lambda: (lambda p: p if sum(p) > 450 else None)(d.picture().getpixel((W - 200, H - 24))), 4)
        check(after, "and everything becomes light", (before, after))
        e.press("toggle button", "Tiles", "Quick settings")
        check(wait(lambda: d.state()["desktops"][0]["layout"] == "dwindle"), "layouts can be turned on here", d.state()["desktops"][0])
        d.keys("Escape")
        check(d.closes("menu-quick"), "Esc closes it")
        a, b = d.terminal("A")["id"], d.terminal("B")["id"]
        check(d.window(a)["width"] + d.window(b)["width"] > W - 60, "and windows share the space", (d.window(a), d.window(b)))


def sound(check):
    """Choosing speakers and microphones, with a real sound system and devices made of software."""
    with SoundServer() as s:
        s.plug_in("speakers", "Built-in speakers")
        s.plug_in("headset", "Headset of Ada")
        s.plug_in("mic", "Built-in microphone", microphone=True)
        s.plug_in("webcam", "Webcam", microphone=True)
        s.pactl("set-default-sink", "speakers")
        s.pactl("set-default-source", "mic")
        s.program("Music")
        with Shell(env={"PULSE_SERVER": f"unix:{s.env['XDG_RUNTIME_DIR']}/pulse/native", "PIPEWIRE_REMOTE": f"{s.env['XDG_RUNTIME_DIR']}/pipewire-0"}) as d:
            e = d.eyes
            pick = lambda role, name: (time.sleep(0.3), e.click(role, name, "Quick settings", panel="iterum-menu-quick"))  # noqa: E731
            standard = lambda kind: s.json("info")[f"default_{kind}_name"]  # noqa: E731
            plays_on = lambda: next((x["name"] for x in s.json("list", "sinks") if x["index"] == s.json("list", "sink-inputs")[0]["sink"]), None)  # noqa: E731
            d.keys("super+a")
            check(d.opens("menu-quick"), "quick settings open")
            check(wait(lambda: e.all("slider", "Volume", "Quick settings")) and e.all("slider", "Microphone", "Quick settings"), "with sliders for speaker and microphone")
            e.press("button", "Choose speakers", "Quick settings")
            names = lambda: [x["name"] for x in e.all(window="Quick settings") if x["role"] in ("radio button", "check box")]  # noqa: E731
            check(wait(lambda: {"Built-in speakers", "Headset of Ada", "Built-in microphone", "Webcam"} <= set(names())), "every device is there to choose", names())
            d.picture(Path("out") / "sound.png")
            pick("radio button", "Headset of Ada")
            check(wait(lambda: standard("sink") == "headset" and plays_on() == "headset"), "one click changes the speaker, and the music moves", (standard("sink"), plays_on()))
            pick("radio button", "Webcam")
            check(wait(lambda: standard("source") == "webcam"), "and the microphone", standard("source"))
            check(e.one("radio button", "Headset of Ada", "Quick settings")["checked"], "the chosen one is marked")

            # A device plugged in while the page is open.
            s.plug_in("tv", "TV")
            check(wait(lambda: "TV" in names()), "a new device appears at once", names())
            wait(lambda: e.all("combo box", "Music", "Quick settings"))
            check(e.all("combo box", "Device: Music", "Quick settings"), "each program can be sent somewhere else", e.names("combo box"))
            check(e.all("slider", "Volume Music", "Quick settings"), "and has its own volume", e.names("slider"))

            pick("check box", "Play on several at once")
            wait(lambda: e.all("check box", "TV", "Quick settings"))
            pick("check box", "TV")
            check(wait(lambda: standard("sink") == "iterum-together"), "two can play together", standard("sink"))
            joined = lambda: next((sorted(m["argument"].split("slaves=")[1].split()[0].split(",")) for m in s.json("list", "modules") if "iterum-together" in (m["argument"] or "")), None)  # noqa: E731
            ticked = lambda: sorted(x["name"] for x in e.all("check box", window="Quick settings") if x["checked"] and x["name"] != "Play on several at once")  # noqa: E731
            check(wait(lambda: ticked() == ["Headset of Ada", "TV"]), "both have a tick", ticked())
            pick("check box", "Built-in speakers")
            check(wait(lambda: joined() == ["headset", "speakers", "tv"]), "a third can join", joined())
            check(wait(lambda: len(ticked()) == 3), "and has a tick too", ticked())
            pick("check box", "Built-in speakers")
            check(wait(lambda: joined() == ["headset", "tv"]), "and leave again", joined())
            check(wait(lambda: "together" in d.config_text()), "it is kept for the next login", d.config_text())
            pick("check box", "Play on several at once")
            check(wait(lambda: "iterum-together" not in [x["name"] for x in s.json("list", "sinks")]), "and be separated again")
            d.keys("Escape")
            check(d.closes("menu-quick"), "Esc closes it")

            # Keys work on the chosen device.
            s.pactl("set-default-sink", "headset")
            level = lambda: next(iter(next(x for x in s.json("list", "sinks") if x["name"] == "headset")["volume"].values()))["value_percent"]  # noqa: E731
            wait(lambda: "100 %" in str(e.names("button", "Taskbar")))
            d.do("volume-down")
            check(wait(lambda: level() == "95%"), "the volume keys change the chosen one", level())

            # A player that is asked to pause when its headphones go.
            player = d.start(sys.executable, str(Path(__file__).parent / "player.py"), str(d.home / "asked"))
            wait(lambda: (d.home / "asked").exists())
            time.sleep(0.5)
            s.unplug("headset")
            check(wait(lambda: "Pause" in (d.home / "asked").read_text()), "music pauses when the headset is unplugged", (d.home / "asked").read_text())
            # Not when somebody turned that off.
            (d.home / "asked").write_text("")
            s.plug_in("headset", "Headset of Ada")
            s.pactl("set-default-sink", "headset")
            d.configure("sound { pause-when-unplugged #false; }\n")
            time.sleep(1)
            s.unplug("headset")
            wait(lambda: standard("sink") != "headset")
            time.sleep(1)
            check("Pause" not in (d.home / "asked").read_text(), "but not when that is turned off", (d.home / "asked").read_text())
            player.terminate()


def nameless(check):
    """A program whose name has no last part, or none at all, gets its button like any other."""
    with Shell() as d:
        d.open("foot", "--app-id=odd.", "--title=Who am I", "cat")
        check(wait(lambda: any("Who am I" in n for n in d.eyes.names("button")), 5), "it is on the taskbar", d.eyes.names("button"))
        bad = [line for line in d.output().splitlines() if "CRITICAL" in line]
        check(not bad, "without errors", bad[:3])


def sound_later(check):
    """A speaker that comes while the quick settings are open gets its slider at once, and nobody has to open them again."""
    with SoundServer() as s:
        with Shell(env={"PULSE_SERVER": f"unix:{s.env['XDG_RUNTIME_DIR']}/pulse/native", "PIPEWIRE_REMOTE": f"{s.env['XDG_RUNTIME_DIR']}/pipewire-0"}) as d:
            slider = lambda name: d.eyes.all("slider", name, "Quick settings")  # noqa: E731
            d.keys("super+a")
            check(d.opens("menu-quick"), "quick settings open")
            time.sleep(1)
            check(not slider("Microphone"), "without a microphone there is no slider for one")
            s.plug_in("mic", "Built-in microphone", microphone=True)
            s.pactl("set-default-source", "mic")
            check(wait(lambda: slider("Microphone"), 6), "plugged in, its slider is there")
            s.plug_in("speakers", "Built-in speakers")
            s.pactl("set-default-sink", "speakers")
            check(wait(lambda: slider("Volume"), 6), "and that of a speaker")
            s.unplug("mic")
            check(wait(lambda: not slider("Microphone"), 6) and slider("Volume"), "pulled out, it goes")
            check("menu-quick" in d.panels(), "and the page stays open", list(d.panels()))


READER = r"""#!/usr/bin/python3
# Stands in for Orca, with the same library Orca hears its keys with: it takes Insert+H, and watches the rest.
import gi, os, sys
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib
log = open(os.environ["READER_LOG"], "a", buffering=1)
Atspi.init()
d = Atspi.Device.new_full("org.gnome.Orca")
print("device", type(d).__name__, file=log)
insert = d.map_keysym_modifier(0xff63)
k = Atspi.KeyDefinition()
k.keysym, k.modifiers = 0x68, insert
d.add_key_grab(k, None)
d.add_key_watcher(lambda d, pressed, code, sym, mods, text: print("down" if pressed else "up", hex(sym), file=log))
print("ready", file=log)
GLib.MainLoop().run()
"""


def screen_reader(check):
    """SPEC 13: a switch and a shortcut start it, and it hears its keys, which no other program can."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-reader-"))
    (folder / "orca").write_text(READER)
    (folder / "orca").chmod(0o755)
    log = folder / "log"
    heard = lambda: log.read_text().split("\n") if log.exists() else []  # noqa: E731
    with Shell(env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}", "READER_LOG": str(log)}) as d:
        bus = lambda: subprocess.run(["gdbus", "call", "-e", "-d", "org.freedesktop.a11y.Manager", "-o", "/org/freedesktop/a11y/Manager", "-m", "org.freedesktop.a11y.KeyboardMonitor.WatchKeyboard"], env=d.env, capture_output=True).returncode == 0  # noqa: E731
        check(not bus(), "while it is off, nobody can listen to what is typed")
        t = d.open("foot", "--app-id=foot", "--window-size-pixels=400x300", "sh", "-c", f"cat > {d.home}/typed")
        d.keys("super+ctrl+Return")
        check(wait(lambda: "ready" in heard(), 12), "the shortcut starts it", heard())
        check(d.run("iterumctl", "get", "screen-reader.enabled").stdout.strip().endswith("true"), "and Settings knows")
        time.sleep(0.5)
        d.xdo("type", "a")
        check(wait(lambda: "down 0x61" in heard(), 4), "it hears what is typed", heard())
        d.xdo("keydown", "Insert")
        d.xdo("key", "h")
        d.xdo("keyup", "Insert")
        check(wait(lambda: "down 0x68" in heard(), 4), "and its own commands", heard())
        d.xdo("type", "b")
        d.keys("Return")
        check(wait(lambda: (d.home / "typed").read_text() == "ab\n", 4), "which the program never sees", repr((d.home / "typed").read_text()))
        d.do("screen-reader")
        check(wait(lambda: not bus(), 5), "switched off, nobody can listen any more")
        check(d.window(t["id"]), "and the program is still there")
    shutil.rmtree(folder, ignore_errors=True)


def addons(check):
    """SPEC 5.6: the three that come with it, from the command to the bar. What they can't do is tested in
    core/runtime, and here once more with a real one."""
    built = os.environ.get("ITERUM_ADDONS")
    if not built:
        # Built by `bash kit/build.sh FOLDER`. Without them nothing is tested, so that is a failure.
        check(False, "ITERUM_ADDONS says where the built add-ons are")
        return
    folder = Path(tempfile.mkdtemp(prefix="iterum-addons-"))
    (folder / "curl").write_text(f"""#!/bin/sh\necho "$*" >> {folder}/asked\necho '{{"rates":{{"USD":1.2345,"INR":101.5}}}}'\n""")
    (folder / "curl").chmod(0o755)
    path = f"{folder}:{BIN}:{os.environ['PATH']}"
    with Shell(env={"PATH": path}) as d:
        there = d.home / "share/iterum/addons"
        shutil.copytree(built, there)
        e = d.eyes
        ctl = lambda *a, say=None: subprocess.run([BIN / "iterumctl", "addons", *a], env=d.env, input=say, capture_output=True, text=True, timeout=20)  # noqa: E731

        def runs():
            """The process that runs add-ons, of this desktop only."""
            mark = f"HOME={d.home}".encode()
            return [p.name for p in Path("/proc").glob("[0-9]*") if (p / "comm").exists() and (p / "comm").read_text().startswith("iterum-runtime") and mark in (p / "environ").read_bytes()]

        signs = lambda part: [n for n in e.names("button", "Taskbar") if part in n]  # noqa: E731
        check(all(n in ctl().stdout for n in ("world-clock", "focus-timer", "currency")), "all three are listed", ctl().stdout)
        check(not runs(), "while none is on, nothing of it runs")
        r = ctl("on", "currency", say="n\n")
        check("api.frankfurter.dev" in r.stdout and r.returncode != 0 and not signs("euro"), "it says what it wants, and a no is a no", r.stdout)
        ctl("on", "currency", say="y\n")
        check(wait(lambda: signs("One euro is 1.234") or signs("One euro is 1.235"), 8), "allowed, it shows the rate on the bar", e.names("button", "Taskbar"))
        asked = (folder / "asked").read_text()
        check("--proto =https" in asked and "https://api.frankfurter.dev/" in asked, "asked from the one server", asked)
        ctl("deny", "currency", "network", "api.frankfurter.dev")
        check(wait(lambda: signs("One euro was"), 8), "without the right it shows what it knew", e.names("button", "Taskbar"))
        check((folder / "asked").read_text() == asked, "and nobody was asked")
        ctl("off", "currency")
        check(wait(lambda: not signs("euro") and not runs(), 5), "switched off, nothing of it runs", (signs("euro"), runs()))

        d.open(str(BIN / "iterum-settings"), "addons")
        s = Eyes(d, "iterum-settings")
        s.press("switch", "World clock")
        check(wait(lambda: signs("Tokyo"), 8), "one that wants nothing starts at once", e.names("button", "Taskbar"))
        s.press("switch", "Focus timer")
        check(wait(lambda: s.all("button", "Allow and switch on"), 5) and not signs("Focus timer"), "one that wants something asks first")
        d.picture(Path("out") / "addons.png")
        s.press("button", "Allow and switch on")
        check(wait(lambda: signs("Focus timer"), 8), "and then it is there", e.names("button", "Taskbar"))
        e.press("button", signs("Tokyo")[0])
        check(wait(lambda: e.all("button", "New York"), 5), "its menu opens", e.names("button"))
        d.picture(Path("out") / "addons-menu.png")
        e.press("button", "New York")
        check(wait(lambda: signs("New York"), 5), "a choice counts at once", signs("New York"))
        # A mistake in one is none of the others.
        clock = d.home / ".local/share/iterum/addons/world-clock"
        clock.mkdir(parents=True)
        shutil.copy(there / "world-clock/addon.kdl", clock)
        (clock / "addon.wasm").write_bytes(b"this is no program")
        ctl("off", "world-clock")
        ctl("on", "world-clock")
        check(wait(lambda: any("World clock was stopped" in n for n in e.names()), 8), "one that is broken is named", e.names("label")[:30])
        check(signs("Focus timer") and signs("Start"), "and the rest goes on", e.names("button", "Taskbar"))
    shutil.rmtree(folder, ignore_errors=True)


def adding(check):
    """SPEC 5.3: what isn't on the desktop yet is dragged to its place, or put there with the keyboard."""
    built = os.environ.get("ITERUM_ADDONS")
    if not built:
        check(False, "ITERUM_ADDONS says where the built add-ons are")
        return
    with Shell() as d:
        there = d.home / "share/iterum/addons"
        shutil.copytree(built, there)
        ctl = lambda *a: subprocess.run([BIN / "iterumctl", *a], env=d.env, capture_output=True, text=True, timeout=20)  # noqa: E731
        addons = lambda: ctl("get", "addons").stdout  # noqa: E731
        items = lambda: re.findall(r'item "([a-z-]+)"', ctl("get", "taskbar.item").stdout)  # noqa: E731
        e = d.eyes
        d.do("customize")
        check(d.opens("edit"), "the editor opens")
        offered = lambda: [n for n in e.names("button", "Change the desktop")]  # noqa: E731
        check(wait(lambda: "World clock" in offered() and "Monitor" in offered(), 6), "it offers what isn't there yet", offered())
        check("Clock" not in offered(), "but not what is on the bar already")
        d.picture(Path("out") / "adding.png")

        def middle(name):
            b = e.one("button", name, "Change the desktop")
            return b["x"] + b["width"] / 2, b["y"] + b["height"] / 2

        # The monitor goes just before the clock.
        clock = e.one("button", "open the calendar", "Taskbar")
        bar = d.panels()["taskbar"]
        at = (bar["x"] + clock["x"] + 6, bar["y"] + bar["height"] / 2)
        d.drag(middle("Monitor"), at, steps=12)
        check(wait(lambda: "monitor" in items(), 5), "an item is dropped on the bar", items())
        check("monitor" in items() and items().index("monitor") == items().index("clock") - 1, "exactly where it was let go", items())
        check(wait(lambda: "Monitor" not in offered(), 4), "and isn't offered any more", offered())

        d.drag(middle("World clock"), (W * 0.8, H * 0.6), steps=12)
        check(wait(lambda: "addon-world-clock" in d.panels(), 10), "an add-on is dropped on the desktop", (sorted(d.panels()), addons()))
        place = lambda: d.panels()["addon-world-clock"]  # noqa: E731
        check(place()["x"] + place()["width"] <= W and place()["y"] + place()["height"] <= H and place()["x"] > W / 2, "where it was let go, and never off the screen", place())
        time.sleep(1)
        d.picture(Path("out") / "adding-desktop.png")
        before = place()
        d.drag((before["x"] + 30, before["y"] + 20), (150, H * 0.55), steps=12)
        # In one look: while it moves, it can be gone for a moment.
        check(wait(lambda: d.panels().get("addon-world-clock", {"x": W})["x"] < W / 3, 8), "it can be moved", (before, d.panels().get("addon-world-clock")))

        # One that wants something asks first, and it all works without a mouse.
        e.press("button", "Focus timer", "Change the desktop")
        check(wait(lambda: e.all("button", "On the desktop"), 5), "pressed, it asks where", e.names("button"))
        e.press("button", "On the bar")
        check(wait(lambda: e.all("button", "Allow and switch on"), 5) and "focus-timer" not in addons(), "and what it may do", e.names("label")[-8:])
        e.press("button", "Allow and switch on")
        check(wait(lambda: any("Focus timer" in n for n in e.names("button", "Taskbar")), 8), "then it is on the bar", e.names("button", "Taskbar"))
        e.press("button", "Take it all back")
        check(wait(lambda: "addon-world-clock" not in d.panels() and "monitor" not in items() and "focus-timer" not in addons(), 8), "everything can be taken back", (items(), addons()))
        e.press("button", "Done")
        d.closes("edit")
        r = ctl("addons", "on", "world-clock")
        ctl("addons", "place", "world-clock", "desktop", "100", "100")
        check(wait(lambda: "addon-world-clock" in d.panels(), 8), "the command puts it there too", r.stderr)
        check(place()["x"] + place()["width"] in range(W - 2, W + 1), "100 is the very edge", place())
        small = place()["height"]
        check(small < 90, "it is small until it is pressed", place())
        sign = next(n for n in e.names("button") if n.startswith("Tokyo "))
        e.press("button", sign)
        check(wait(lambda: place()["height"] > 300 and place()["y"] + place()["height"] <= d.panels()["taskbar"]["y"] + 1, 5), "pressed, its menu opens, all of it on the screen and not over the bar", place())
        time.sleep(0.5)
        d.picture(Path("out") / "adding-open.png")
        e.press("button", "New York")
        check(wait(lambda: any(n.startswith("New York ") for n in e.names("button")), 5), "and a choice counts", e.names("button"))
        ctl("addons", "place", "world-clock", "bar")
        check(wait(lambda: "addon-world-clock" not in d.panels() and any("New York" in n for n in e.names("button", "Taskbar")), 8), "and back on the bar", e.names("button", "Taskbar"))


def addon_press(check):
    """SPEC 5.6: an add-on may change its words at any moment, also while somebody presses its buttons."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-press-"))
    pressed = folder / "pressed"
    pressed.write_text("")
    # In place of the real one: new words ten times a second.
    (folder / "iterum-runtime").write_text(f"""#!/usr/bin/env python3
import json, sys, threading, time
def hear():
    for line in sys.stdin:
        open({str(pressed)!r}, "a").write(json.loads(line)["click"] + "\\n")
threading.Thread(target=hear, daemon=True).start()
n = 0
while True:
    n += 1
    menu = [{{"id": i, "text": t, "about": f"{{n}} times", "on": n % 2 == 0, "icon": ""}} for i, t in (("one", "First"), ("two", "Second"))]
    print(json.dumps({{"addon": "busy", "view": {{"text": f"Busy {{n}}", "tip": "Busy", "icon": "", "menu": menu}}}}), flush=True)
    time.sleep(0.1)
""")
    (folder / "iterum-runtime").chmod(0o755)
    with Shell('addons { use "busy"; }\n', env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}"}) as d:
        e = d.eyes
        check(wait(lambda: e.all("button", "Busy"), 8), "it is on the bar", e.names("button", "Taskbar"))
        # GTK lets a button that is pressed this way wait for a quarter of a second until it counts.
        e.press("button", "Busy")
        check(wait(lambda: e.all("button", "Second"), 5), "its menu opens while its sign changes", e.names("button"))
        for _ in range(3):
            e.press("button", "Second")
            time.sleep(0.5)
        check(wait(lambda: pressed.read_text() == "two\n" * 3, 3), "no press is lost", pressed.read_text())
        e.click("button", "First", panel="iterum-menu-addon")
        d.xdo("mousedown", "1")
        time.sleep(0.4)
        d.xdo("mouseup", "1")
        check(wait(lambda: pressed.read_text() == "two\n" * 3 + "one\n" * 2, 3), "nor a slow one with the mouse", pressed.read_text())
        about = lambda: [n for n in e.names("label") if n.endswith(" times")]  # noqa: E731
        before = about()
        check(before and wait(lambda: about() != before, 3), "and the words in the menu go on", (before, about()))
    shutil.rmtree(folder, ignore_errors=True)


def stuck_services(check):
    """SPEC section 9: the bar and the lock screen wait for nobody. Here every service they might ask never answers."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-stuck-"))
    services = folder / "dbus-1/services"
    services.mkdir(parents=True)
    for n in ("org.gtk.vfs.UDisks2VolumeMonitor", "ca.desrt.dconf", "org.freedesktop.portal.Desktop", "org.freedesktop.portal.Documents"):
        (services / f"{n}.service").write_text(f"[D-BUS Service]\nName={n}\nExec=/usr/bin/sleep 300\n")
    # These can be told to work after all.
    for n in ("org.a11y.Bus", "org.gtk.vfs.Daemon", "org.gtk.vfs.Metadata"):
        real = next(line[5:] for line in Path(f"/usr/share/dbus-1/services/{n}.service").read_text().splitlines() if line.startswith("Exec="))
        (folder / n).write_text(f"#!/bin/sh\necho $$ > {folder}/{n}.pid\n[ -e {folder}/answers ] && exec {real}\nexec sleep 300\n")
        (folder / n).chmod(0o755)
        (services / f"{n}.service").write_text(f"[D-BUS Service]\nName={n}\nExec={folder}/{n}\n")
    (folder / "orca").write_text("#!/bin/sh\nexec sleep 300\n")
    (folder / "orca").chmod(0o755)
    give_way = lambda n: os.kill(int((folder / f"{n}.pid").read_text()), signal.SIGTERM)  # noqa: E731
    # Asked by the compositor, because nobody can read the names of things without the service for it.
    with Desktop(shell=True, env={**QUIET, "XDG_DATA_HOME": str(folder), "PATH": f"{folder}:{BIN}:{os.environ['PATH']}"}) as d:
        began = time.monotonic()
        panels = lambda: [p["name"] for p in d.ask("panels")["panels"]]  # noqa: E731
        check(wait(lambda: "iterum-taskbar" in panels(), 8), "the bar is there", f"{time.monotonic() - began:.1f} s, {panels()}")
        time.sleep(1)
        d.keys("super")
        check(wait(lambda: any("start" in p for p in panels()), 3), "the Start menu opens", panels())
        # foot asks none of these services itself. Most other programs would wait for them, and we can't change that.
        time.sleep(0.5)
        d.xdo("type", "foot")
        time.sleep(1)
        d.keys("Return")
        check(wait(lambda: d.windows(), 8), "and starts a program")
        if d.windows():
            inherited = Path(f"/proc/{d.windows()[0]['pid']}/environ").read_bytes()
            check(not any(v in inherited for v in (b"ITERUM_ALONE", b"GTK_A11Y", b"GIO_USE_VFS")), "which doesn't inherit what is only for the bar")

        def is_ours(p):
            try:
                return (p / "comm").read_text() == "iterum-shell\n" and str(d.home).encode() in (p / "environ").read_bytes()
            except OSError:
                # It ended while this looked at it.
                return False
        shell = next(p for p in Path("/proc").glob("[0-9]*") if is_ours(p))
        env = lambda: (shell / "environ").read_bytes()  # noqa: E731
        check(b"GTK_A11Y=none" in env() and b"GIO_USE_VFS=local" in env(), "without screen readers and drives, as nobody answers")
        d.do("lock")
        # Somebody who needs a screen reader after all: the bar begins again, this time with more patience.
        (folder / "answers").touch()
        give_way("org.a11y.Bus")
        subprocess.run([BIN / "iterumctl", "set", "screen-reader.enabled", "#true"], env=d.env, capture_output=True, text=True, timeout=20, check=True)
        check(wait(lambda: b"GTK_A11Y=none" not in env() and "iterum-taskbar" in panels(), 20), "switched on, a screen reader can read the bar", panels())
        check(wait(lambda: Eyes(d).all("button", "Start"), 8), "and finds its buttons")
        time.sleep(1)
        give_way("org.gtk.vfs.Daemon")
        give_way("org.gtk.vfs.Metadata")
        check(wait(lambda: b"GIO_USE_VFS" not in env() and "iterum-taskbar" in panels(), 20), "once their service answers, the bar has drives too", panels())
        # The screen is closed off at once, and then it is nearly black. The lock screen has the clock and the wallpaper.
        colors = lambda: len(set(d.picture().resize((160, 100)).get_flattened_data()))  # noqa: E731
        check(wait(lambda: d.under(W / 2, H / 2) == "lock screen" and colors() > 100, 10), "and the lock screen comes", (d.under(W / 2, H / 2), colors()))
    shutil.rmtree(folder, ignore_errors=True)


def turning_off(check):
    """SPEC 4.2: switching the PC off during an update asks first. Nothing is really switched off: systemctl only writes
    down what it was told, and busctl says what the test wants."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-turn-"))
    told, busy = folder / "told", folder / "busy"
    told.touch()
    (folder / "systemctl").write_text(f"#!/bin/sh\necho \"$*\" >> {told}\n")
    (folder / "busctl").write_text(f"""#!/bin/sh
case "$*" in *ListInhibitors*) ;; *) exec /usr/bin/busctl "$@" ;; esac
[ -e {busy} ] && held=',["shutdown:sleep","IterumOS","Programs are being changed","block",0,42]'
echo '{{"type":"a(ssssuu)","data":[[["handle-power-key","IterumOS","The desktop handles these","block",1000,5]'"$held"']]}}'
""")
    for f in ("systemctl", "busctl"):
        (folder / f).chmod(0o755)
    with Shell(env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}"}) as d:
        e = d.eyes
        said = lambda: [line for line in told.read_text().splitlines() if "poweroff" in line or "reboot" in line or "suspend" in line]  # noqa: E731
        run = lambda *a: subprocess.run([BIN / "iterumctl", "turn", *a], env=d.env, capture_output=True, text=True, timeout=20)  # noqa: E731

        def choose(name):
            d.do("power-menu")
            check(d.opens("menu-power"), f"the menu opens ({name})")
            e.press("button", name)

        choose("Shut down")
        check(wait(lambda: said() == ["poweroff"], 5), "usually it switches off at once", said())
        told.write_text("")
        busy.touch()
        choose("Shut down")
        check(wait(lambda: e.all("button", "Shut down when it is done"), 5) and said() == [], "during an update it asks first", (e.names("button"), said()))
        d.picture(Path("out") / "turn-off.png")
        check(any("Programs are being changed" in n for n in e.names("label")), "and says why", e.names("label")[:20])
        e.press("button", "Stay on")
        check(d.closes("menu-turn") and said() == [], "Stay on leaves everything", said())
        choose("Restart")
        wait(lambda: e.all("button", "Restart when it is done"), 5)
        e.press("button", "Restart when it is done")
        time.sleep(2)
        check(said() == [], "it waits as long as the update goes on", said())
        busy.unlink()
        check(wait(lambda: said() == ["reboot"], 5), "and restarts once it is done", said())
        told.write_text("")
        busy.touch()
        choose("Shut down")
        wait(lambda: e.all("button", "Shut down anyway"), 5)
        e.press("button", "Shut down anyway")
        check(wait(lambda: said() == ["--ignore-inhibitors poweroff"], 5), "whoever insists gets it", said())
        told.write_text("")
        r = run("sleep")
        check(r.returncode != 0 and "Programs are being changed" in r.stderr and said() == [], "the command says no too, and why", (r.returncode, r.stderr))
        check("Programs are being changed" in run("off", "busy").stdout and "IterumOS" in run("off", "busy", "--json").stdout, "and tells what is going on", run("off", "busy").stdout)
        busy.unlink()
        check(run("sleep").returncode == 0 and said() == ["suspend"], "otherwise it does it", said())
    shutil.rmtree(folder, ignore_errors=True)


def shortcut_menu(check):
    """SPEC section 4: a menu with every shortcut, the user's own among them, and a set that no theme takes away."""
    for base, keys, last in (("windows", "super+slash", "Snap left"), ("mac", "alt+slash", "Show or hide the Dock"), ("iterum", "super+slash", "Turn the split")):
        with Shell(f'theme {{ base "{base}"; }}\n', size=(1440, 900), env={"ITERUM_CHECK_TEXT": "1"}) as d:
            (d.user / "shortcuts.kdl").write_text('bind "Ctrl+Alt+B" action="run" run="touch $HOME/backed-up" name="Back up now"\n')
            time.sleep(1)
            e = d.eyes
            there = lambda: e.names("button", window="Shortcuts")  # noqa: E731, B023
            d.keys(keys)
            check(d.opens("menu-shortcuts"), f"{base}: its keys open the menu")
            check(wait(lambda: any(n.startswith("Back up now, Ctrl Alt B") for n in there())), f"{base}: the user's own is in it", there()[:12])
            check(any(n.startswith(last) for n in there()), f"{base}: and those of the set", there())
            groups = [n for n in e.names("list item") if n]
            check(groups[:3] == ["All", "Your own", "Open and find"] and "Desktops" in groups, f"{base}: they are in groups, the own ones first", groups)
            time.sleep(0.6)
            d.picture(Path("out") / f"shortcut-menu-{base}.png")
            cut = sorted({line for line in d.output().splitlines() if "text cut:" in line})
            check(not cut, f"{base}: no text is cut", cut)
            if base != "windows":
                continue
            d.keys("Escape")
            check(d.closes("menu-shortcuts"), "Esc closes it")
            d.keys(keys)
            d.opens("menu-shortcuts")
            check(len([n for n in there() if n.startswith("Search, ")]) == 1 and "Search, Win S or Win Q" in there(), "two ways to do one thing share a line", [n for n in there() if "Search" in n])
            check(not any("Pinned program" in n for n in there()), "and ten numbers are one line, which can't be pressed")
            d.xdo("type", "new desk")
            lines = lambda: [n for n in there() if ", " in n]  # noqa: E731
            check(wait(lambda: lines() == ["New desktop, Win Ctrl D"]), "typing finds what it does", lines())
            d.picture(Path("out") / "shortcut-menu-found.png")
            n = len(d.state()["desktops"])
            d.keys("Return")
            check(wait(lambda: len(d.state()["desktops"]) == n + 1) and d.closes("menu-shortcuts"), "and Enter does it", len(d.state()["desktops"]))
            d.keys(keys)
            d.opens("menu-shortcuts")
            d.xdo("type", "win e")
            check(wait(lambda: lines() == ["Files, Win E"]), "typing keys finds them too", lines())
            d.keys("Escape")
            d.closes("menu-shortcuts")
            d.keys("ctrl+alt+b")
            check(wait(lambda: (d.home / "backed-up").exists()), "the user's own shortcut works")
            # Somebody edits the file while the desktop runs.
            with (d.user / "shortcuts.kdl").open("a") as f:
                f.write('bind "Super+Ctrl+Y" action="new-desktop" name="One more"\n')
            time.sleep(0.8)
            d.keys(keys)
            d.opens("menu-shortcuts")
            check(wait(lambda: "One more, Win Ctrl Y" in there()), "one that was written into the file is there at once", lines()[:5])
            d.keys("Escape")

            # Several things in a row, and a text.
            (d.user / "more.kdl").write_text('bind "Super+Ctrl+U" action="new-desktop" name="Three things" {\n    then "wait 0.3"\n    then "run touch $HOME/after"\n    then "new-desktop"\n}\nbind "Super+Ctrl+I" action="type-text" to="Grüße, 5 € & more" name="My greeting"\n')
            time.sleep(0.8)
            n = len(d.state()["desktops"])
            d.keys("super+ctrl+u")
            check(wait(lambda: (d.home / "after").exists() and len(d.state()["desktops"]) == n + 2), "one shortcut does several things in a row", len(d.state()["desktops"]) - n)
            d.keys(keys)
            d.opens("menu-shortcuts")
            check(wait(lambda: "Three things, Win Ctrl U" in there()), "and has its line in the menu", lines()[:6])
            d.keys("Escape")
            d.closes("menu-shortcuts")
            subprocess.run(["wl-copy", "from before"], env=d.env, timeout=5, check=True)
            d.open(str(BIN / "iterum-terminal"), "--", "sh", "-c", "head -n 1 > $HOME/typed")
            time.sleep(1)
            d.keys("super+ctrl+i")
            time.sleep(1.2)
            d.keys("Return")
            typed = d.home / "typed"
            check(wait(lambda: typed.exists() and typed.read_text() == "Grüße, 5 € & more\n"), "a text is typed, with every letter", typed.read_text() if typed.exists() else None)
            check(subprocess.run(["wl-paste", "-n"], env=d.env, capture_output=True, text=True, timeout=5).stdout == "from before", "and the clipboard has what it had")
            d.open(str(BIN / "iterum-terminal"), "--", "sh", "-c", "head -n 1 > $HOME/twice")
            time.sleep(1)
            d.keys("super+ctrl+i")
            time.sleep(0.3)
            d.keys("super+ctrl+i")
            time.sleep(1.2)
            d.keys("Return")
            twice = d.home / "twice"
            check(wait(lambda: twice.exists() and twice.read_text() == "Grüße, 5 € & more" * 2 + "\n"), "two texts right after each other", twice.read_text() if twice.exists() else None)
            check(subprocess.run(["wl-paste", "-n"], env=d.env, capture_output=True, text=True, timeout=5).stdout == "from before", "and it still has what the person had copied")

            # Another theme changes how it looks, and no key.
            ctl = lambda *a: subprocess.run([BIN / "iterumctl", *a], env=d.env, capture_output=True, text=True, timeout=20)  # noqa: E731, B023
            before = json.loads(ctl("shortcuts", "--json").stdout)
            r = ctl("theme", "mac")
            check(r.returncode == 0 and "shortcuts stay those of" in r.stdout, "the command says that they stay", (r.stdout, r.stderr))
            check(json.loads(ctl("shortcuts", "--json").stdout) == before, "another theme changes no shortcut")
            time.sleep(2)
            n = len(d.state()["desktops"])
            d.keys("super+ctrl+d")
            check(wait(lambda: len(d.state()["desktops"]) == n + 1), "the keys from before still work")
            d.keys(keys)
            check(d.opens("menu-shortcuts") and wait(lambda: "New desktop, Win Ctrl D" in there()), "and the menu still has them")
            time.sleep(1)
            d.picture(Path("out") / "shortcut-menu-after-theme.png")
            d.keys("Escape")

            # Another set: the command doesn't decide about the user's own ones by itself.
            r = ctl("shortcuts", "preset", "mac")
            check(r.returncode != 0 and "--unchanged" in r.stderr, "another set asks what to do with the own ones", r.stderr)
            names = lambda: {(x["title"], x["keys"]) for x in json.loads(ctl("shortcuts", "--json").stdout)}  # noqa: E731
            check(ctl("shortcuts", "preset", "mac", "--unchanged").returncode == 0, "it can keep them")
            got = names()
            check(("Back up now", "Ctrl+Alt+B") in got and ("Close the window", "Super+W") in got and ("Snap layouts", "Super+Z") not in got, "the rest is from the new set", sorted(got)[:20])
            ctl("shortcuts", "preset", "windows", "--all")
            got = names()
            check(("Back up now", "Ctrl+Alt+B") not in got and ("Snap layouts", "Super+Z") in got, "or replace all of them", sorted(got)[:20])
            ctl("undo")
            check(("Back up now", "Ctrl+Alt+B") in names() and ("Close the window", "Super+W") in names(), "one undo brings everything back", ctl("history").stdout)

            # Moving one.
            ctl("shortcuts", "preset", "windows", "--unchanged")
            r = ctl("shortcuts", "set", "New desktop", "Super+E")
            check(r.returncode != 0 and "Files" in r.stderr, "keys that are in use are not taken silently", r.stderr)
            check("needed for typing" in ctl("shortcuts", "set", "New desktop", "J").stderr, "and a letter alone isn't given away")
            check(ctl("shortcuts", "set", "New desktop", "Super+J").returncode == 0, "free ones are given")
            time.sleep(0.8)
            n = len(d.state()["desktops"])
            d.keys("super+ctrl+d")
            time.sleep(0.5)
            check(len(d.state()["desktops"]) == n, "the old keys do nothing any more")
            d.keys("super+j")
            check(wait(lambda: len(d.state()["desktops"]) == n + 1), "the new ones do it")
            ctl("shortcuts", "reset", "New desktop")
            check(("New desktop", "Super+Ctrl+D") in names() and ("New desktop", "Super+J") not in names(), "and it goes back")


def safe_mode(check):
    """SPEC 5.5: settings that break the desktop don't lock anybody out."""
    # The script that starts the session, with programs around it that only pretend.
    folder = Path(tempfile.mkdtemp(prefix="iterum-safe-"))
    asked, how = folder / "asked", folder / "how"
    tools = {"systemd-inhibit": f'echo "safe=$ITERUM_SAFE" >> {asked}\n. {how}', "systemctl": ":", "dbus-update-activation-environment": ":"}
    for name, text in tools.items():
        (folder / name).write_text(f"#!/bin/sh\n{text}\n")
        (folder / name).chmod(0o755)
    env = {"PATH": f"{folder}:/usr/bin", "HOME": str(folder), "XDG_RUNTIME_DIR": str(folder), "ITERUM_LOGIN_SHELL": "1", "SHELL": "/bin/sh"}

    def log_in(does, *args):
        how.write_text(does)
        subprocess.run(["sh", ROOT / "packages/files/bin/iterum-session", *args], env=env, timeout=20)
        return asked.read_text().splitlines()[-1]

    check(log_in("exit 1") == "safe=" and log_in("exit 1") == "safe=", "two starts that fail are with the user's settings")
    check(log_in("exit 0") == "safe=1", "the third one is without them")
    check(log_in("exit 1") == "safe=", "then they are tried again")
    check(log_in("exit 0") == "safe=1", "and once is enough now")
    check(log_in("exit 0") == "safe=" and log_in("exit 1") == "safe=" and log_in("exit 0") == "safe=" and log_in("exit 0") == "safe=", "a start that works counts for more than one that didn't")
    check(log_in("exit 0", "--safe") == "safe=1" and log_in("exit 0") == "safe=", "it can be asked for once")
    kill = "kill -TERM $PPID; exit 143"
    check([log_in(kill) for _ in range(3)] == ["safe="] * 3, "logging out soon isn't a failure")
    shutil.rmtree(folder, ignore_errors=True)

    with Shell(env={"ITERUM_SAFE": "1"}) as d:
        broken = "taskbar {\n    position \"top\"\n}\n"
        (d.user / "taskbar.kdl").write_text(broken)
        e = d.eyes
        check(wait(lambda: any("Safe mode" in n for n in e.names()), 8), "it says so", e.names())
        d.picture(Path("out") / "safe.png")
        bar = d.panels()["taskbar"]
        check(bar["y"] > H / 2, "and the user's settings count for nothing", bar)
        subprocess.run([BIN / "iterumctl", "set", "taskbar.height", "72"], env=d.env, check=True)
        # The bar is made again, so for a moment there is none.
        check(wait(lambda: d.panels().get("taskbar", bar)["height"] > bar["height"], 5), "what is changed now is used")
        check((d.user / "taskbar.kdl").read_text() == broken, "but not written into them")


def screen_colors(check):
    """SPEC 2.9 and 13: warmer in the evening, and filters for people who see colours differently."""
    from PIL import Image

    with Shell() as d:
        w = d.terminal()["id"]
        d.settle()
        w = d.window(w)
        at = (w["x"] + w["width"] // 2, w["y"] + w["height"] // 2)

        def seen(file="colors.png"):
            d.picture(Path("out") / file)
            return Image.open(Path("out") / file).convert("RGB").getpixel(at)

        def becomes(want, off=3):
            return wait(lambda: all(abs(a - b) <= off for a, b in zip(seen(), want)), 4, 0.1)

        check(becomes((0x20, 0x40, 0x60)), "colours are what programs draw", seen())
        d.configure('screen-colors {\n    warm "always"\n    warmth 100\n}\n', "screen-colors.kdl")
        check(wait(lambda: seen()[2] < 0x10 and abs(seen()[0] - 0x20) < 4, 4, 0.1), "in the evening light the blue is nearly gone, and the red stays", seen())
        d.picture(Path("out") / "evening.png")
        shot = d.home / "true.png"
        subprocess.run([BIN / "iterumctl", "screenshot", str(shot), f"window={w['id']}"], env=d.env, check=True, timeout=20)
        middle = Image.open(shot).convert("RGB")
        c = middle.getpixel((middle.width // 2, middle.height // 2))
        check(near(c, (0x20, 0x40, 0x60)), "a screenshot keeps the true colours", c)
        d.configure('screen-colors {\n    filter "grey"\n}\n', "screen-colors.kdl")
        check(wait(lambda: max(seen()) - min(seen()) <= 2, 4, 0.1), "without colours all three are the same", seen())
        d.configure('screen-colors {\n    filter "inverted"\n}\n', "screen-colors.kdl")
        check(becomes((0xDF, 0xBF, 0x9F)), "inverted", seen())
        # What changes is still drawn, and only that.
        d.xdo("mousemove", at[0] + 60, at[1])
        d.click(*at)
        d.do("close", window=w["id"])
        check(wait(lambda: not d.window(w["id"]), 4) and wait(lambda: any(abs(a - b) > 8 for a, b in zip(seen(), (0xDF, 0xBF, 0x9F))), 4), "a window that closes disappears", seen())
        d.configure("", "screen-colors.kdl")
        t = d.terminal()["id"]
        d.settle()
        t = d.window(t)
        at = (t["x"] + t["width"] // 2, t["y"] + t["height"] // 2)
        d.xdo("mousemove", 20, 20)
        check(becomes((0x20, 0x40, 0x60)), "and switched off everything is as before", seen())


def clocks(check):
    """SPEC 2.9: clocks of other places under the calendar, and a week that begins as people expect."""
    with Shell() as d:
        ctl = lambda *a: subprocess.run([BIN / "iterumctl", *a], env=d.env, capture_output=True, text=True, timeout=20)  # noqa: E731
        r = [ctl("add", "clocks.place", '"Asia/Tokyo" { label "Grandma" }'), ctl("add", "clocks.place", '"America/New_York"'), ctl("add", "clocks.place", '"Asia/Atlantis"')]
        check(all(x.returncode == 0 for x in r), "places by command", [x.stderr for x in r])
        ctl("set", "clocks.week-numbers", "true")
        e = d.eyes
        weekdays = lambda: [x["name"] for x in sorted((n for n in e.all("label") if len(n["name"]) == 1 and n["name"].isalpha()), key=lambda n: (n["y"], n["x"]))][:7]  # noqa: E731
        d.do("notification-center")
        check(wait(lambda: "Grandma" in e.names("label"), 5), "they are under the calendar", e.names("label"))
        want = datetime.now(ZoneInfo("Asia/Tokyo")).strftime("%H:%M")
        later = (datetime.now(ZoneInfo("Asia/Tokyo")) + timedelta(minutes=1)).strftime("%H:%M")
        names = e.names("label")
        check("New York" in names and ({want, later} & set(names)), "with their time", (want, names))
        check("there is no such place" in names, "a place that doesn't exist is said", names)
        check([n for n in names if n.endswith("+9 h") or n.endswith("+8 h")] or time.timezone != 0, "and how far it is from here", names)
        weeks = [n for n in names if n.startswith("Week ")]
        check(4 <= len(weeks) <= 6, "the weeks have numbers", names)
        d.picture(Path("out") / "clocks.png")
        check(weekdays() == list("MTWTFSS"), "a week begins on Monday here", weekdays())
        d.keys("Escape")
        ctl("set", "clocks.first-day", "sunday")
        time.sleep(0.4)
        d.do("notification-center")
        check(wait(lambda: weekdays() == list("SMTWTFS"), 5), "and on Sunday where that is usual", weekdays())


def scripts(check):
    """SPEC 13: Korean with the real fcitx, in a program for Wayland, and the look of its suggestions."""
    with Shell() as d:
        typed = d.home / "typed.txt"
        typed.write_text("")
        t = d.open("foot", "--app-id=foot", "sh", "-c", f"cat > {typed}")
        subprocess.run([BIN / "iterumctl", "set", "typing.use", "korean"], env=d.env, check=True)
        profile = d.home / ".config/fcitx5/profile"
        check(wait(lambda: profile.exists() and "Name=hangul" in profile.read_text(), 5), "its list is written", profile.read_text() if profile.exists() else "")
        runs = lambda: subprocess.run(["pgrep", "-x", "fcitx5"], capture_output=True, text=True).stdout.split()  # noqa: E731
        check(wait(runs, 8), "and it runs")
        time.sleep(2)
        d.do("focus", window=t["id"])
        d.keys("g", "k", "s", "Return")
        check(wait(lambda: typed.read_text() == "gks\n", 4), "the keyboard is as it was before", repr(typed.read_text()))
        d.keys("ctrl+space")
        time.sleep(0.6)
        d.keys("g", "k", "s", "r", "m", "f", "Return")
        d.picture(Path("out") / "korean.png")
        check(wait(lambda: typed.read_text().endswith("한글\n"), 5), "after Ctrl+Space letters become syllables", repr(typed.read_text()))
        d.keys("ctrl+space")
        time.sleep(0.4)
        d.keys("a", "Return")
        check(wait(lambda: typed.read_text().endswith("\na\n"), 4), "and back again", repr(typed.read_text()))
        look = (d.home / ".local/share/fcitx5/themes/iterum/theme.conf").read_text()
        subprocess.run([BIN / "iterumctl", "set", "theme.accent", "#00C853"], env=d.env, check=True)
        check(wait(lambda: "#00C853" in (d.home / ".local/share/fcitx5/themes/iterum/theme.conf").read_text().upper(), 5), "its window has the colours of the desktop", look[:300])
        subprocess.run([BIN / "iterumctl", "reset", "typing.use"], env=d.env, check=True)
        check(wait(lambda: not runs(), 5), "without a language it ends", runs())


def screen_keyboard(check):
    """SPEC 13: a keyboard on the screen types into any program, with the letters of the user's layout."""
    with Shell() as d:
        d.configure('keyboard {\n    layout "de"\n}\n', "keyboard.kdl")
        time.sleep(0.5)
        t = d.open("foot", "--app-id=foot", "--window-size-pixels=400x300", "sh", "-c", f"cat > {d.home}/typed")
        d.do("screen-keyboard")
        e = d.eyes
        check(wait(lambda: e.all("button", "Close the keyboard"), 6), "it opens", e.names("button"))
        names = e.names("button", "Keyboard")
        check({"ö", "z", "ß", "Backspace", "Shift"} <= set(names), "with the letters of the layout", names)
        d.picture(Path("out") / "keyboard.png")
        check(d.focused() == t["id"], "the program keeps the keyboard")

        def key(name):
            """Exactly this one. After Shift the letters change, which takes a moment on a slow PC, and until then
            "l" would be found in "All windows and desktops"."""
            wait(lambda: name in e.names("button", "Keyboard"), 8)
            held = lambda: [b["checked"] for b in e.all("button", name, "Keyboard") if b["name"] == name]  # noqa: E731
            before = held()
            e.press("button", name, "Keyboard")
            # GTK shows a press by a screen reader for a quarter of a second and drops a second one on the same key
            # meanwhile. Who presses waits until the key shows that it is held, or that it no longer is.
            if name in ("Shift", "Ctrl", "Alt"):
                wait(lambda: held() != before, 8)

        key("Shift")
        check(wait(lambda: "Ö" in e.names("button", "Keyboard"), 3), "Shift shows what comes next")
        for k in ("Ö", "l", "e", "Space", "z", "ß", "Backspace", "u", "Enter"):
            key(k)
        good = wait(lambda: (d.home / "typed").read_text() == "Öle zu\n", 4)
        if not good:
            d.picture(Path("out") / "keyboard-wrong.png")
        check(good, "what is pressed arrives", (repr((d.home / "typed").read_text()), d.focused(), t["id"]))
        key("Alt")
        key("Shift")
        key("Ctrl")
        key("Ctrl")
        key("Shift")
        key("Alt")
        key("Ctrl")
        key("d")
        check(wait(lambda: not d.window(t["id"]), 4), "Ctrl and a letter belong together: the file ends and the window closes")
        e.press("button", "Close the keyboard")
        check(wait(lambda: not e.all("button", "Backspace"), 4), "and it goes away again")


def in_use(check):
    """SPEC 10: a sign while the microphone is used, which no program can leave out."""
    with SoundServer() as s:
        s.plug_in("mic", "Built-in microphone", microphone=True)
        with Shell(env={"PULSE_SERVER": f"unix:{s.env['XDG_RUNTIME_DIR']}/pulse/native", "PIPEWIRE_REMOTE": f"{s.env['XDG_RUNTIME_DIR']}/pipewire-0"}) as d:
            sign = lambda: [n for n in d.eyes.names("button", "Taskbar") if n.startswith("The microphone is used by")]  # noqa: E731
            time.sleep(1.5)
            check(not sign(), "nobody listens, so there is no sign", sign())
            p = s.program("Eavesdropper", record=True)
            check(wait(lambda: sign() == ["The microphone is used by Eavesdropper"], 6), "a program that records is named", d.eyes.names("button", "Taskbar"))
            d.picture(Path("out") / "in-use.png")
            p.terminate()
            check(wait(lambda: not sign(), 6), "and the sign goes when it ends", sign())
            said = lambda: d.run("iterumctl", "privacy").stdout  # noqa: E731
            check(wait(lambda: "microphone" in said() and "Eavesdropper" in said() and " now " not in said(), 5), "it stands in the list of what was used", said())
            d.start("iterum-settings", "privacy")
            e = Eyes(d, "iterum-settings")
            check(wait(lambda: "Eavesdropper" in e.names("label"), 8), "which Settings shows", e.names("label"))
            d.picture(Path("out") / "privacy.png")
            e.press("button", "Forget what was used")
            check(wait(lambda: "Eavesdropper" not in said() and "Eavesdropper" not in e.names("label"), 4), "and can be forgotten", said())


def sound_kept(check):
    """SPEC 2.9: what was chosen for sound is there again after the next login, and a file can say it."""
    with SoundServer() as s:
        for n, label in (("speakers", "Built-in speakers"), ("tv", "TV"), ("old", "Old monitor")):
            s.plug_in(n, label)
        s.plug_in("mic", "Built-in microphone", microphone=True)
        s.pactl("set-default-source", "mic")
        s.pactl("set-default-sink", "speakers")
        names = lambda kind: [x["name"] for x in s.json("list", kind)]  # noqa: E731
        env = {"PULSE_SERVER": f"unix:{s.env['XDG_RUNTIME_DIR']}/pulse/native", "PIPEWIRE_REMOTE": f"{s.env['XDG_RUNTIME_DIR']}/pipewire-0"}
        with Shell('sound { noise-removal #true; together "speakers" "headset"; hide "old"; }\n', env=env) as d:
            check(wait(lambda: "iterum-clean" in names("sources"), 10), "noise removal is on after the login", names("sources"))
            time.sleep(1)
            check("iterum-together" not in names("sinks"), "outputs aren't joined while one is missing", names("sinks"))
            s.plug_in("headset", "Headset of Ada")
            check(wait(lambda: "iterum-together" in names("sinks"), 10), "and are once it is there", names("sinks"))
            time.sleep(1)
            check(s.json("info")["default_sink_name"] == "speakers", "which doesn't change what was chosen since", s.json("info")["default_sink_name"])
            e = d.eyes
            d.keys("super+a")
            d.opens("menu-quick")
            wait(lambda: e.all("button", "Choose speakers", "Quick settings"))
            e.press("button", "Choose speakers", "Quick settings")
            wait(lambda: e.all(window="Quick settings", name="TV"))
            shown = [x["name"] for x in e.all(window="Quick settings")]
            check("TV" in shown and "Old monitor" not in shown, "a hidden device isn't in the list", shown)
            d.keys("Escape")
            d.configure('sound { noise-removal #false; together "speakers" "tv"; }\n')
            joined = lambda: next((m["argument"].split("slaves=")[1].split()[0] for m in s.json("list", "modules") if "iterum-together" in (m["argument"] or "")), None)  # noqa: E731
            check(wait(lambda: "iterum-clean" not in names("sources") and joined() == "speakers,tv", 10), "a changed file changes it at once", (names("sources"), joined()))
            check(wait(lambda: s.json("info")["default_sink_name"] == "iterum-together", 5), "and then that is what plays", s.json("info")["default_sink_name"])
            d.configure("")
            check(wait(lambda: "iterum-together" not in names("sinks"), 10), "an empty one ends it", names("sinks"))


def small_menus(check):
    with Shell() as d:
        e = d.eyes
        for keys, panel, title in [("super+x", "menu-system", "Terminal"), ("ctrl+alt+Delete", "menu-power", "Shut down"), ("super+p", "menu-screens", None)]:
            d.keys(keys)
            check(d.opens(panel), f"{keys} opens a menu")
            if title:
                check(wait(lambda t=title: e.all("button", t)), f"with {title}", e.names("button"))
            d.keys("Escape")
            check(d.closes(panel), "and Esc closes it")
            time.sleep(0.3)
        t = d.terminal("Target")["id"]
        d.keys("alt+space")
        check(d.opens("menu-window"), "Alt+Space opens the window menu")
        time.sleep(0.2)
        e.press("button", "Always on top")
        check(wait(lambda: d.window(t)["always_on_top"]), "and it acts on the window")

        # Clipboard history.
        for text in ("first text", "second text"):
            # It stays in the background, so its output must not be waited for.
            subprocess.run(["wl-copy", text], env=d.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True, timeout=10)
            time.sleep(0.4)
        d.do("close", window=t)
        reader = d.open("foot", "--title=reader", "sh", "-c", f"head -c 10 > {d.home}/pasted; sleep 1")
        d.keys("super+v")
        check(d.opens("menu-clipboard"), "Win+V shows what was copied")
        rows = wait(lambda: len(e.all("list item")) >= 2 and [r for r in e.all("list item")])
        check(rows, "both texts are there", e.names())
        time.sleep(0.2)
        d.keys("Down", "Return")
        check(wait(lambda: d.run("wl-paste", "-n").stdout == "first text"), "choosing an older one copies it again", d.run("wl-paste", "-n").stdout)
        # The terminal hands over whole lines, so Enter has to come after the text.
        time.sleep(0.6)
        d.keys("Return")
        check(wait(lambda: (d.home / "pasted").exists() and (d.home / "pasted").read_text() == "first text", 5), "and pastes it into the window", (d.home / "pasted").read_text())
        check(reader is not None, "the window was there")
        p = subprocess.Popen(["wl-copy", "--foreground", "from a program that closes"], env=d.env)
        time.sleep(0.5)
        p.kill()
        time.sleep(0.6)
        check(d.run("wl-paste", "-n").stdout == "from a program that closes", "what a program copied stays after it closed", d.run("wl-paste", "-n").stdout)
        subprocess.run(["wl-copy", "--sensitive", "a secret"], env=d.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True, timeout=10)
        time.sleep(0.5)
        d.keys("super+v")
        d.opens("menu-clipboard")
        time.sleep(0.4)
        check(not any("a secret" in (x["name"] + x["text"]) for x in e.all()), "a password isn't remembered")
        d.keys("Escape")
        d.closes("menu-clipboard")
        d.keys("super+period")
        check(d.opens("menu-emoji"), "Win+. opens the emoji")
        p = d.panels()["menu-emoji"]
        check(abs(p["x"] + p["width"] / 2 - W / 2) <= 2 and p["width"] > 400, "in the middle", p)
        time.sleep(0.6)
        d.picture().save("out/emoji.png")


def screenshots(check):
    from PIL import Image
    with Shell() as d:
        folder = d.home / "Pictures/Screenshots"
        d.terminal("Subject", size=(500, 300))
        d.settle()  # else it is still opening in the first picture and not in the second
        d.keys("super+Print")
        first = wait(lambda: list(folder.glob("*.png")), 5)
        check(first, "Win+Print saves the screen", list(d.home.glob("*")))
        time.sleep(0.4)
        im = Image.open(first[0])
        check(im.size == (W, H), "at full size", im.size)
        a = im.convert("RGB").resize((64, 40))
        b = d.picture().resize((64, 40))
        off = sum(abs(x - y) for p, q in zip(a.getdata(), b.getdata()) for x, y in zip(p, q)) / (64 * 40 * 3)
        check(off < 6, "it shows what the screen showed", f"{off:.1f} off on average")
        check("image/png" in d.run("wl-paste", "-l").stdout, "and it is in the clipboard", d.run("wl-paste", "-l").stdout[:80])
        d.keys("super+shift+s")
        check(d.opens("shot"), "Win+Shift+S lets me draw an area")
        time.sleep(0.4)
        d.drag((300, 200), (700, 500))
        check(d.closes("shot"), "letting go takes it")
        new = wait(lambda: [f for f in folder.glob("*.png") if f not in first], 5)
        time.sleep(0.3)
        check(new and near(Image.open(new[0]).size, (400, 300)), "with exactly that size", new and Image.open(new[0]).size)
        count = len(list(folder.glob("*.png")))
        d.keys("Print")
        d.opens("shot")
        time.sleep(0.3)
        d.keys("Escape")
        check(d.closes("shot") and len(list(folder.glob("*.png"))) == count, "Esc takes none")


def tray(check):
    item = r"""
import gi, sys
from gi.repository import Gio, GLib
xml = '''<node><interface name="org.kde.StatusNotifierItem"><property name="Id" type="s" access="read"/><property name="Title" type="s" access="read"/><property name="Status" type="s" access="read"/>
<property name="IconName" type="s" access="read"/><property name="Menu" type="o" access="read"/><method name="Activate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method></interface>
<interface name="com.canonical.dbusmenu"><method name="AboutToShow"><arg type="i" direction="in"/><arg type="b" direction="out"/></method>
<method name="GetLayout"><arg type="i" direction="in"/><arg type="i" direction="in"/><arg type="as" direction="in"/><arg type="u" direction="out"/><arg type="(ia{sv}av)" direction="out"/></method>
<method name="Event"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="in"/><arg type="u" direction="in"/></method></interface></node>'''
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
node = Gio.DBusNodeInfo.new_for_xml(xml)
values = {"Id": ("s", "test"), "Title": ("s", "Test program"), "Status": ("s", "Active"), "IconName": ("s", "applications-games"), "Menu": ("o", "/Item")}
def call(bus, who, path, face, method, args, inv):
    print(method, args.print_(False), flush=True)
    if method == "GetLayout":
        child = lambda i, name: GLib.Variant("v", GLib.Variant("(ia{sv}av)", (i, {"label": GLib.Variant("s", name)}, [])))
        root = GLib.Variant.new_tuple(GLib.Variant("i", 0), GLib.Variant("a{sv}", {}), GLib.Variant("av", [GLib.Variant("(ia{sv}av)", (7, {"label": GLib.Variant("s", "_Quit test")}, []))]))
        inv.return_value(GLib.Variant.new_tuple(GLib.Variant("u", 1), root))
    elif method == "AboutToShow": inv.return_value(GLib.Variant("(b)", (False,)))
    else: inv.return_value(None)
for i in node.interfaces:
    bus.register_object("/Item", i, call, lambda b, w, p, f, name: GLib.Variant(*values[name]), None)
bus.call_sync("org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher", "org.kde.StatusNotifierWatcher", "RegisterStatusNotifierItem", GLib.Variant("(s)", ("/Item",)), None, 0, -1, None)
GLib.MainLoop().run()
"""
    with Shell() as d:
        log = d.home / "item.log"
        p = subprocess.Popen([sys.executable, "-c", item], env=d.env, stdout=open(log, "w"), stderr=d.log)
        d.programs.append(p)
        check(wait(lambda: d.eyes.all("button", "Test program", "Taskbar"), 6), "a background program shows its icon")
        d.eyes.press("button", "Test program", "Taskbar")
        check(wait(lambda: "Activate" in log.read_text()), "a click reaches the program", log.read_text())
        b = d.eyes.one("button", "Test program", "Taskbar")
        bar = d.panels()["taskbar"]
        d.click(bar["x"] + b["x"] + b["width"] / 2, bar["y"] + 20, button=3)
        check(wait(lambda: d.eyes.all("button", "Quit test")), "a right click shows its menu", log.read_text())
        d.eyes.press("button", "Quit test")
        check(wait(lambda: "Event (7, 'clicked'" in log.read_text()), "and the choice reaches it", log.read_text()[-200:])
        p.kill()
        check(d.eyes.gone("button", "Test program", "Taskbar", 5), "the icon goes when the program ends")


def mac(check):
    with Shell('theme { base "mac"; }\n') as d:
        e, p = d.eyes, d.panels()
        check("menubar" in p and p["menubar"]["y"] == 0 and p["menubar"]["width"] == W, "a menu bar at the top", p.get("menubar"))
        check("dock" in p and p["dock"]["y"] > H - 90 and p["dock"]["width"] < W, "a Dock at the bottom", p.get("dock"))
        check("taskbar" not in p, "and no taskbar")
        d.terminal("Doc")
        check(wait(lambda: any("Foot" in n for n in e.names(window="Menu bar"))), "the menu bar names the program", e.names(window="Menu bar"))
        menus = [n for n in dict.fromkeys(e.names(window="Menu bar")) if n in ("File", "Edit", "View", "Go", "Window", "Help")]
        check(menus == ["File", "Edit", "View", "Go", "Window", "Help"], "and has the menus of a Mac", menus)
        before = d.panels()["dock"]["width"]
        d.move(W / 2, H - 40)
        time.sleep(0.5)
        check(d.panels()["dock"]["width"] > before, "icons grow under the pointer", (before, d.panels()["dock"]["width"]))
        d.picture(Path("out") / "dock.png")
        d.move(300, 300)
        d.keys("alt+space")  # The Cmd key is where Alt is on other keyboards.
        check(d.opens("menu-search"), "Cmd+Space opens search")
        d.keys("Escape")
        d.closes("menu-search")
        d.do("start-menu")
        check(d.opens("menu-start"), "all programs are on one sheet")
        time.sleep(0.4)
        d.xdo("type", "--delay", "30", "fire")
        time.sleep(0.4)
        found = lambda: [n for n in e.names("list item", "Start menu")]  # noqa: E731
        check(wait(lambda: found() and found()[0].startswith("Firefox")), "typing finds a program", found()[:5])


def processes(d, name):
    """The running programs of this desktop with this name."""
    out = []
    for p in Path("/proc").glob("[0-9]*"):
        try:
            if (p / "comm").read_text().strip() == name[:15] and str(d.home).encode() in (p / "environ").read_bytes():
                out.append(p)
        except OSError:
            pass  # it ended meanwhile, or ended before and nobody cleared it away, as in a container without an init
    return out


def first_start(check):
    with Desktop(shell=True) as d:
        e = Eyes(d)
        panels = lambda: [p["name"] for p in d.ask("panels")["panels"]]  # noqa: E731
        check(wait(lambda: "iterum-menu-welcome" in panels(), 10), "the first start asks a question")
        check(wait(lambda: e.all("heading", "How should your desktop feel?")), "how the desktop should feel")
        # Screen readers hear of the parts one after the other.
        check(wait(lambda: {"Windows", "Mac", "IterumOS"} <= set(e.names("button"))), "with all three designs", e.names("button"))
        time.sleep(0.5)
        d.picture(Path("out") / "welcome.png")
        d.keys("Escape")
        check(e.one("button", "Windows")["focused"], "the first answer has the keyboard")
        d.keys("Tab", "Return")
        check(wait(lambda: "iterum-dock" in panels(), 4), "choosing Mac gives the Mac style at once", panels())
        check("mac" in (d.user / "theme.kdl").read_text(), "and it is in the settings file", (d.user / "theme.kdl").read_text())
        mine = [p.name for p in processes(d, "iterum-shell")]
        w = d.terminal("Survivor")["id"]
        for p in mine:
            os.kill(int(p), signal.SIGKILL)
        check(wait(lambda: "iterum-dock" not in panels(), 3), "when the shell crashes its parts go")
        check(d.window(w), "but windows stay open")
        check(wait(lambda: "iterum-dock" in panels(), 8), "and it comes back by itself")
        time.sleep(1)
        check("iterum-menu-welcome" not in panels(), "without asking again")


def recording(check):
    """SPEC 2.9: a video of the screen or a part of it, with sound, and a sign on the bar."""
    videos = lambda d: sorted((d.home / "Videos").glob("*.mp4"))  # noqa: E731

    def about(f):
        """Size, seconds, and whether there is sound."""
        r = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,width,height:format=duration", "-of", "json", str(f)], capture_output=True, text=True)
        v = json.loads(r.stdout or "{}")
        s = {x["codec_type"]: x for x in v.get("streams", [])}
        return (s.get("video", {}).get("width"), s.get("video", {}).get("height")), float(v.get("format", {}).get("duration", 0)), "audio" in s

    def last_picture(f, d):
        to = d.home / "last.png"
        # A still picture is stored once, however long it stays, so the last one is found by reading all.
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(f), "-fps_mode", "passthrough", "-update", "1", str(to)], check=True)
        from PIL import Image
        return Image.open(to).convert("RGB")

    with SoundServer() as s:
        s.plug_in("speakers", "Built-in speakers")
        s.plug_in("mic", "Built-in microphone", microphone=True)
        s.pactl("set-default-sink", "speakers")
        s.pactl("set-default-source", "mic")
        with Shell(env={"PATH": f"{BIN}:{os.environ['PATH']}", "PULSE_SERVER": f"unix:{s.env['XDG_RUNTIME_DIR']}/pulse/native", "PIPEWIRE_REMOTE": f"{s.env['XDG_RUNTIME_DIR']}/pipewire-0"}) as d:
            e = d.eyes
            ctl = lambda *a: subprocess.run([BIN / "iterumctl", "record", *a], env=d.env, capture_output=True, text=True, timeout=40)  # noqa: E731
            r = ctl("stop")
            check(r.returncode != 0 and "Nothing is being recorded" in r.stderr, "ending nothing is explained", r.stderr)
            w = d.terminal("Film", (400, 300))
            p = d.start(BIN / "iterumctl", "record", f"window={w['id']}", "--sound", "--microphone")
            sign = lambda: [n for n in e.names("button") if n.startswith("Recording. End it")]  # noqa: E731
            check(wait(sign, 8), "a sign on the bar says that it records", e.names("button"))
            time.sleep(1)
            d.picture(Path("out") / "recording.png")
            subprocess.run([BIN / "iterumctl", "set", "theme.accent", "#18B7A6"], env=d.env, check=True)
            d.xdo("type", "--delay", "60", "something new")
            time.sleep(1.5)
            r = ctl("stop")
            check(r.returncode == 0 and len(videos(d)) == 1, "it ends by command, and the file is there", (r.stdout, r.stderr, videos(d)))
            size, seconds, sound = about(videos(d)[0])
            check(size == (w["width"] // 2 * 2, w["height"] // 2 * 2), "the size of the window", (size, w))
            check(seconds > 1 and sound, "with time and sound", (seconds, sound))
            im = last_picture(videos(d)[0], d)
            near_blue = sum(near(im.resize((40, 30)).getpixel((x, y)), (0x20, 0x40, 0x60), 30) for x in range(40) for y in range(30))
            check(near_blue > 500, "and the window is what is seen", near_blue)
            check(not [m for m in s.json("list", "modules") if "iterum-record" in (m["argument"] or "")], "nothing of it is left in the sound system")
            check(wait(lambda: not sign(), 5), "the sign is gone", sign())
            p.wait(5)

            # With the tools: video, whole screen, and ended by a click on the sign.
            d.do("screenshot", to="tools")
            wait(lambda: e.all("toggle button", "Video") or e.all("radio button", "Video"), 6)
            time.sleep(0.4)
            v = (e.all("toggle button", "Video") or e.all("radio button", "Video"))[0]
            e.press(v["role"], "Video")
            check(wait(lambda: e.all("check box", "Microphone"), 3), "for a video it asks for the sound", e.names())
            d.picture(Path("out") / "record-tools.png")
            e.press("button", "Whole screen")
            check(wait(sign, 8), "it begins", e.names("button"))
            d.do("open", app="org.iterum.Terminal")
            time.sleep(2.5)
            e.press("button", "Recording. End it: ")
            check(wait(lambda: len(videos(d)) == 2 and not sign(), 15), "a click on the sign ends it", videos(d))
            check(wait(lambda: [n for n in e.names() if "The recording is saved" in n], 5), "and a message has the video")
            size, seconds, sound = about(videos(d)[1])
            check(size == (W, H) and not sound, "the whole screen, silent as wished", (size, sound))
            # Other programs of Linux can take pictures too.
            grim = subprocess.run(["grim", str(d.home / "grim.png")], env=d.env, capture_output=True, text=True)
            from PIL import Image
            check(grim.returncode == 0 and Image.open(d.home / "grim.png").size == (W, H), "the usual picture tool of Linux works", grim.stderr)


def visual_editor(check):
    """SPEC 5.3: click a part of the desktop and change it where it is."""
    with Shell() as d:
        e = Eyes(d)
        panels = lambda: {p["name"]: p for p in d.ask("panels")["panels"]}  # noqa: E731
        w = d.terminal("Mine")["id"]
        d.click(1200, 60, button=3)
        check(d.opens("menu-desktop") and abs(panels()["iterum-menu-desktop"]["y"] - 60) < 3, "a right click on the desktop opens its menu there", panels().get("iterum-menu-desktop"))
        m = panels()["iterum-menu-desktop"]
        check(m["x"] + m["width"] <= W, "all of it is on the screen", m)
        e.press("button", "Change the desktop")
        check(wait(lambda: "iterum-edit" in panels(), 5), "it leads to the editor", list(panels()))
        wait(lambda: e.all("button", "Taskbar"), 5)
        names = {x["name"] for x in e.all("button")}
        check({"Taskbar", "Wallpaper", "Windows", "Title bar", "Start menu", "Window switcher"} <= names, "every part can be chosen", sorted(names))
        time.sleep(0.5)
        d.picture(Path("out") / "editor.png")
        # As a new user does it: click the bar itself.
        d.click(300, H - 30)
        check(wait(lambda: e.all("slider", "Height"), 5), "a click on the taskbar shows its settings", e.names("heading"))
        time.sleep(0.5)
        d.picture(Path("out") / "editor-taskbar.png")
        bar = lambda: panels().get("iterum-taskbar", {"height": 0})["height"]  # noqa: E731
        before = bar()
        e.press("switch", "Labels")
        check(wait(lambda: "labels #true" in d.config_text(), 5), "a change is there at once", d.config_text())
        subprocess.run([BIN / "iterumctl", "set", "taskbar.height", "72"], env=d.env, check=True)
        check(wait(lambda: bar() > before, 5), "the editor follows what else changes", (before, bar()))
        part = lambda: next((x for x in e.all("button", "Taskbar") if x["width"] > 300), None)  # noqa: E731
        check(wait(lambda: part() and part()["height"] == bar(), 4), "and its frame lies around the new size", (part(), bar()))
        e.press("button", "Take it all back")
        check(wait(lambda: bar() == before and "labels" not in d.config_text(), 6), "everything can be taken back at once", (bar(), before, d.config_text()))
        d.keys("Escape")
        check(wait(lambda: not e.all("slider", "Height"), 3) and "iterum-edit" in panels(), "Esc goes back to the choice")
        d.keys("Escape")
        check(wait(lambda: "iterum-edit" not in panels(), 3) and d.window(w), "and then out", list(panels()))
        # The switcher isn't on the screen, but can be changed too.
        d.do("customize", to="switcher")
        check(wait(lambda: any("switcher" in n.lower() for n in e.names("heading")), 5), "what isn't on the screen can be chosen too", e.names("heading"))
        e.press("button", "Done")
        check(wait(lambda: "iterum-edit" not in panels(), 3), "Done closes it")


def pulling(check):
    """SPEC 5.11: a part is pulled into shape in the visual editor."""
    with Shell("taskbar { margin 0; }\n") as d:
        e = d.eyes
        value = lambda k: int(d.run("iterumctl", "get", k).stdout.split()[-1])  # noqa: E731
        d.do("customize", "taskbar")
        d.opens("edit")
        before, bar = value("taskbar.height"), d.panels()["taskbar"]
        # The handle is in the middle of the edge that looks to the screen.
        time.sleep(0.8)
        top = bar["y"]
        d.picture(Path("out") / "pull-before.png")
        d.drag((W / 2, top), (W / 2, top - 30), steps=10)
        check(wait(lambda: before + 20 <= value("taskbar.height") <= before + 34, 4), "pulling the edge makes the bar thicker", (before, value("taskbar.height")))
        check(wait(lambda: d.panels().get("taskbar", bar)["height"] > bar["height"] + 15, 4), "on the screen, too", (bar, d.panels()))
        d.picture(Path("out") / "pull-after.png")
        r = d.run("iterumctl", "history").stdout
        check(len(r.splitlines()) <= 2, "it is one step, not one for each pixel", r)
        d.keys("Escape", "Escape")
        d.closes("edit")


def tour(check):
    """SPEC 7: a tour that waits until each thing was really done, and ends with a real change."""
    with Desktop(shell=True) as d:
        e = Eyes(d)
        panels = lambda: [p["name"] for p in d.ask("panels")["panels"]]  # noqa: E731
        wait(lambda: e.all("button", "Windows"), 12)
        time.sleep(0.6)
        e.press("button", "Windows")
        says = lambda t: wait(lambda: any(t in n for n in e.names("heading")), 6)  # noqa: E731
        check(wait(lambda: "iterum-tour" in panels(), 8) and says("Everything starts here"), "after the question comes a short tour", e.names("heading"))
        check(any("Press Super" in n for n in e.names("label")), "with the keys of this PC", e.names("label"))
        time.sleep(0.4)
        d.picture(Path("out") / "tour.png")
        time.sleep(1)
        check(says("Everything starts here"), "it waits")
        d.keys("super")
        check(says("Two windows side by side"), "opening Start goes on", e.names("heading"))
        d.keys("Escape")
        w = d.terminal("Tour")["id"]
        d.do("focus", window=w)
        d.keys("super+Left")
        check(says("Make it yours"), "a window at the side goes on", (e.names("heading"), d.window(w)["snapped"]))
        e.press("button", "Teal")
        check(says("That was your first change") and "#18B7A6" in (d.user / "theme.kdl").read_text(), "a colour is really changed", (d.user / "theme.kdl").read_text())
        e.press("button", "Done")
        check(wait(lambda: "iterum-tour" not in panels(), 4), "and it is gone", panels())
        d.do("tour")
        check(wait(lambda: "iterum-tour" in panels(), 4), "it can be started again")
        time.sleep(0.4)
        e.press("button", "End the tour")
        check(wait(lambda: "iterum-tour" not in panels(), 4), "and left at any time")
    with Desktop(shell=True) as d:
        e = Eyes(d)
        panels = lambda: [p["name"] for p in d.ask("panels")["panels"]]  # noqa: E731
        wait(lambda: e.all("button", "Skip"), 12)
        time.sleep(0.6)
        e.press("button", "Skip")
        wait(lambda: "iterum-menu-welcome" not in panels(), 4)
        time.sleep(2.5)
        check("iterum-tour" not in panels(), "who skips the question gets no tour", panels())


def from_hyprland(check):
    """SPEC 5.7: someone who used Hyprland gets their config at the first start."""
    with Desktop(shell=True) as d:
        e = Eyes(d)
        (d.home / ".config/hypr").mkdir()
        (d.home / ".config/hypr/hyprland.conf").write_text("general {\n    gaps_in = 13\n}\nbind = SUPER, F7, exec, foot --title=from-hyprland sleep 30\nbind = SUPER, P, pseudo\nexec-once = waybar\n")
        check(wait(lambda: e.all("button", "I already use Linux"), 12), "the first start has a place for people from Linux")
        time.sleep(0.6)
        e.press("button", "I already use Linux")
        there = d.user / "from-hyprland.kdl"
        check(wait(there.exists, 8) and "gap-inner 13" in there.read_text(), "their config is brought over", there.exists() and there.read_text())
        check(wait(lambda: [n for n in e.names() if "2 converted, 2 not" in n], 8), "and a message says what became of it", e.names()[-12:])
        d.keys("super+F7")
        check(wait(lambda: [w for w in d.windows() if w["title"] == "from-hyprland"], 8), "their shortcuts work at once", d.windows())
        now = subprocess.run([BIN / "iterumctl", "get", "windows.gap-inner"], env=d.env, capture_output=True, text=True).stdout.strip()
        check(now == "gap-inner 13", "and their settings", now)


def locking(check):
    """The right password needs a real account, so tests/vm/test_desktop.py covers it."""
    root = Path(tempfile.mkdtemp(prefix="iterum-locking-"))
    (root / "run/iterum/usb-waiting").mkdir(parents=True)
    with Shell(env={"ITERUM_ROOT": str(root)}) as d:
        t = d.terminal()["id"]
        locked = lambda: d.state()["locked"]  # noqa: E731
        # Nobody may use anything from that moment on, however long the lock screen takes to start.
        d.xdo("key", "super+l", "a", "b", "alt+F4")
        check(wait(locked, 0.5, 0.005), "Win+L locks at once")
        check(d.window(t), "and keys pressed right after it reach nothing")
        eyes = Eyes(d, "iterum-lock")
        wait(lambda: eyes.all("password text", "Password"), 15)
        time.sleep(1)
        d.picture(Path("out") / "locked.png")
        check(d.under(W / 2, H / 2) == "lock screen", "the desktop is covered", d.under(W / 2, H / 2))
        frame = d.window(t)
        d.click(frame["x"] + frame["width"] - 15, frame["y"] + 12)
        time.sleep(0.3)
        check(d.window(t), "a click where the close button was does nothing")
        d.click(W / 2, 503)
        check(eyes.one("password text", "Password")["focused"], "the keyboard is in the password field")
        d.xdo("type", "nonsense")
        d.keys("Return")
        check(wait(lambda: [x for x in eyes.names() if "isn't right" in x or "can't be checked" in x or "locked" in x], 12), "a wrong password is refused with a reason", eyes.names())
        check(locked(), "and the PC stays locked")
        # Somebody who can't use a real keyboard has to get in, too.
        eyes.press("toggle button", "Keyboard on the screen")
        check(wait(lambda: eyes.all("button", "Backspace"), 4), "there is a keyboard on the screen", eyes.names("button"))
        d.picture(Path("out") / "locked-keys.png")
        for k in ("a", "b"):
            eyes.press("button", k)
            time.sleep(0.2)
        typed = lambda: len(eyes.one("password text", "Password")["text"])  # noqa: E731
        check(wait(lambda: typed() == 2, 3), "what is pressed on it is in the field", typed())
        eyes.press("button", "Close the keyboard")
        # `iter usb` puts a file there for each device that has to wait.
        (root / "run/iterum/usb-waiting/1-2").write_text("")
        check(wait(lambda: any("plugged in" in x for x in eyes.names()), 5), "it says that something was plugged in", eyes.names())
        try:
            d.ask({"capture": {"target": {"screen": "window"}, "max_width": 0, "max_height": 0, "path": str(d.home / "x")}})
            check(False, "programs can't take a picture of what is behind it")
        except Exception as e:
            check("lock" in str(e).lower(), "programs can't take a picture of what is behind it", e)


def resting(check):
    """An idle desktop must not use the processor."""
    with Shell() as d:
        d.terminal()
        # Once, six seconds after the login, the light copy of the wallpaper is made for later.
        kept = d.home / ".cache/iterum/wallpapers"
        wait(lambda: len(list(kept.glob("*"))) >= 2, 20, 0.2)
        time.sleep(7)
        check(len(list(kept.glob("*"))) >= 2, "the wallpaper is ready in light and dark", list(kept.glob("*")))
        time.sleep(3)
        busy = lambda: {c: sum(sum(map(int, (p / "stat").read_text().rsplit(")", 1)[1].split()[11:13])) for p in processes(d, c))  # noqa: E731
                        for c in ("iterum-shell", "iterum-compositor")}
        check(all(len(processes(d, c)) == 1 for c in ("iterum-shell", "iterum-compositor")), "both run once")
        # At each full minute the clock draws the new time, which isn't resting. Ten seconds without one, and
        # then a full minute by itself.
        left = 60 - time.time() % 60
        if left < 11.5:
            time.sleep(left + 1.5)
        before = busy()
        time.sleep(10)
        used = {k: (v - before[k]) / 10 for k, v in busy().items()}
        check(all(v < 1.0 for v in used.values()), "both programs use less than 1 % of one processor", used)
        time.sleep(max(0, 60 - time.time() % 60 - 0.5))
        before = busy()
        time.sleep(2)
        used = {k: (v - before[k]) * 10 for k, v in busy().items()}
        # This virtual screen is drawn by the processor. Half a percent of a minute is 300 ms.
        check(sum(used.values()) <= 300, "the clock at a full minute takes less than 300 ms of work", used)


def css(check):
    """SPEC 5.10: what is written in style.css is how the desktop looks, and there is always a way back."""
    with Shell("taskbar { margin 0; }\n") as d:
        e = d.eyes
        ctl = lambda *a: d.run("iterumctl", *a)  # noqa: E731
        style = d.user / "style.css"

        def seen(x, y):
            return d.picture().getpixel((int(x), int(y)))

        def write(text):
            style.write_text(text)

        red, blue, pink = (lambda p: p[0] > 240 and p[1] < 20 and p[2] < 20), (lambda p: p[2] > 240 and p[0] < 20), (lambda p: p[0] > 240 and p[2] > 240 and p[1] < 20)
        names = lambda: e.names("button", "Taskbar")  # noqa: E731
        check(any(n == "Search" for n in names()), "before, the button for searching is there", names())
        check("no CSS yet" in ctl("css").stdout, "and no CSS", ctl("css").stdout)

        clock = lambda: e.one("button", "open the calendar", "Taskbar")["x"]  # noqa: E731
        first = clock()
        write(".taskbar {\n  background: #FF0000;\n  --height: 64px;\n  .search { display: none }\n  .clock { order: -1 }\n}\n")
        # It is made anew with another height, so for a moment there is none.
        check(wait(lambda: d.panels().get("taskbar", {}).get("height") == 64, 5), "a setting of the bar counts at once", d.panels())
        check(wait(lambda: red(seen(4, H - 30)), 5), "and so does its colour", seen(4, H - 30))
        check(wait(lambda: "Search" not in names(), 5), "a button is gone", names())
        check(wait(lambda: clock() < first - 60, 5), "the clock stands before its neighbours", (first, clock()))
        d.picture(Path("out") / "css-bar.png")
        got = ctl("get", "taskbar.height")
        check("64" in got.stdout and "style.css:3" in got.stderr, "the command says where it comes from", (got.stdout, got.stderr))

        # The frame of windows, which GTK has nothing to do with.
        write("window { border: 6px solid #0000FF; border-radius: 0 }\nwindow.foot titlebar { background: #FF00FF }\n:root { --accent: #00FF00 }\n")
        check(wait(lambda: "Search" in names() and abs(clock() - first) < 3, 5), "without the rules, everything is as it was", (names(), first, clock()))
        t = d.terminal(size=(400, 300))
        d.do("move", window=t["id"], to="300,200")
        d.settle()
        w = d.window(t["id"])
        side, top = (w["x"] + 2, w["y"] + w["height"] / 2), (w["x"] + w["width"] / 2, w["y"] + 10)
        check(wait(lambda: blue(seen(*side)), 5), "the border of a window", seen(*side))
        check(wait(lambda: pink(seen(*top)), 5), "the title bar of one program only", seen(*top))
        accent = ctl("get", "theme.accent").stdout
        check("#00FF00" in accent, "the accent of everything", accent)

        # A mistake costs only its own line.
        write(".taskbar {\n  colr: #00FF00;\n  background: #FF0000;\n  --heigth: 90px;\n}\n.tasbar { color: red }\n")
        check(wait(lambda: red(seen(4, H - 30)), 5), "with mistakes, the rest counts", seen(4, H - 30))
        said = ctl("css", "check")
        check(said.returncode != 0 and all(w in said.stdout for w in ("style.css:2", '"color"', "style.css:4", '"--height"', "style.css:6", '".taskbar"')), "and each one is named with the right word", said.stdout)

        # A design somebody drew that leaves nothing to click.
        write(".taskbar, .panel { display: none; opacity: 0 }\n.start-menu { background: #FF0000 }\n")
        check(d.closes("taskbar", 6) or wait(lambda: not names(), 4), "a style can hide everything", d.panels())
        d.keys("super+ctrl+shift+Escape")
        check(wait(lambda: "css #false" in d.settings("theme"), 5), "the keys for it turn the style off", d.settings("theme"))
        check(wait(lambda: "taskbar" in d.panels() and "Search" in names(), 8), "and everything is back", d.panels().keys())
        check(wait(lambda: any("switched off" in n for n in e.names("label")), 5), "it says what happened", e.names("label")[-6:])
        check(style.read_text().startswith(".taskbar, .panel"), "the file is as it was", style.read_text())
        write(".taskbar { background: #FF0000 }\n")
        e.press("button", "Turn it on again")
        check(wait(lambda: red(seen(4, H - 30)), 6), "it can be turned on again", seen(4, H - 30))

        listed = ctl("css", "names", "taskbar").stdout
        check(".indicator" in listed and "--height" in listed and "--run" not in listed, "the names of a part are listed", listed)
        now = ctl("css", "of", "taskbar").stdout
        check("--position: bottom;" in now and "--height: 56px;" in now.replace("48px", "56px"), "a part can be had as CSS", now)
        (d.home / "sent.css").write_text("@import \"https://example.org/x.css\";\n.taskbar { background: url(http://example.org/a.png); --pin: a }\n.shortcuts { --bind: x }\n")
        sent = ctl("css", "check", str(d.home / "sent.css"))
        check(sent.returncode != 0 and sent.stdout.count("internet") + sent.stdout.count("Only files") >= 2, "a style of somebody else can't ask the internet for anything", sent.stdout)
        problems = [l for l in d.output().splitlines() if "The CSS" in l]
        check(not problems, "GTK understands everything that was made of it", problems[:5])


def look_inside(check):
    """SPEC 5.11, 5.12: point at a piece, learn its name, change only this one, and go back."""
    with Shell("taskbar { margin 0; }\n") as d:
        e = d.eyes
        style = d.user / "style.css"
        css = lambda: style.read_text() if style.exists() else ""  # noqa: E731
        # The pointer is in the picture, too.
        d.move(W / 2, H / 3)
        time.sleep(0.3)
        before = d.picture()
        d.keys("super+shift+i")
        check(d.opens("inside"), "the keys open it")
        hit = e.one("button", "open the calendar", "Taskbar")
        bar = d.panels()["taskbar"]
        at = (bar["x"] + hit["x"] + hit["width"] / 2, bar["y"] + hit["y"] + hit["height"] / 2)
        d.move(*at)
        time.sleep(0.4)
        d.picture(Path("out") / "inside-point.png")
        d.click(*at)
        said = lambda: e.names("label", "Look inside")  # noqa: E731
        check(wait(lambda: any(".taskbar .clock" in n for n in said()), 5), "what was clicked on has its name", said())
        check("menu-center" not in d.panels(), "and isn't pressed", d.panels().keys())
        # The label in it was under the pointer. The button around it is one step out.
        check(any(n == "Time and date." for n in said()) or any("clock" in n for n in e.names("toggle button", "Look inside")), "and what it is", said())
        e.press("toggle button", ".clock", "Look inside")
        wait(lambda: any(n == ".taskbar .clock" for n in said()), 3)
        d.picture(Path("out") / "inside.png")
        spin = e.one("spin button", "Corners", "Look inside")
        check(spin is not None, "there are dials for it")
        field = e.one("text", "Any line of CSS", "Look inside")
        p = d.panels()["inside"]
        # GTK leaves out the space between the frame of a panel and its content.
        d.click(p["x"] + 17 + field["x"] + field["width"] / 2, p["y"] + 17 + field["y"] + field["height"] / 2)
        d.xdo("type", "--delay", "25", "background: #ff0000")
        d.keys("Return")
        check(wait(lambda: ".taskbar .clock {" in css() and "background: #ff0000;" in css(), 4), "a change is written as CSS", css())
        red = lambda: (lambda c: c[0] > 200 and c[1] < 90)(d.picture().getpixel((int(at[0] - hit["width"] / 2 + 8), int(at[1]))))  # noqa: E731
        check(wait(red, 4), "and is there at once", css())
        e.press("button", "Back to the theme", "Look inside")
        check(wait(lambda: ".taskbar .clock" not in css(), 4), "one click takes it back", css())

        # One of several that are alike.
        apps = [b for b in e.all("button", None, "Taskbar") if b["name"].startswith(("Files", "Terminal", "Settings"))]
        b = apps[0]
        d.click(bar["x"] + b["x"] + b["width"] / 2, bar["y"] + b["y"] + b["height"] / 2)
        check(wait(lambda: e.all("toggle button", "Only this one", "Look inside"), 5), "one of several can be chosen alone", said())
        e.press("toggle button", ".app", "Look inside")
        time.sleep(0.3)
        e.press("toggle button", "Only this one", "Look inside")
        time.sleep(0.3)
        names = lambda: [n["name"] for n in e.all("button", None, "Taskbar")]  # noqa: E731
        had = names()
        e.press("switch", "Hide it", "Look inside")
        check(wait(lambda: len(names()) == len(had) - 1 and b["name"] not in names(), 5), "only this one is hidden", (b["name"], names(), css()))
        d.keys("Escape")
        check(d.closes("inside"), "Esc ends it")
        d.keys("super+shift+i")
        d.opens("inside")
        shown = wait(lambda: next((n for n in e.names("button", "Look inside") if n.startswith("Show it again")), None), 4)
        check(shown, "what is hidden is in a list", e.names("button", "Look inside"))
        e.press("button", shown, "Look inside")
        check(wait(lambda: names() == had, 5), "and comes back from there", names())
        d.keys("Escape")
        d.closes("inside")
        d.move(W / 2, H / 3)
        time.sleep(0.8)
        from PIL import ImageChops
        box = ImageChops.difference(before.convert("RGB").crop((0, 0, W - 150, H)), d.picture().convert("RGB").crop((0, 0, W - 150, H))).getbbox()
        check(box is None or (box[2] - box[0]) * (box[3] - box[1]) < 2500, "everything is as before, to the picture", box)


if __name__ == "__main__":
    main([taskbar, start_menu, quick_typing, weather, permission, searching, switching, snap_help, notifications, quick_settings, sound, sound_later, nameless, in_use, clocks, scripts, screen_keyboard, screen_colors, screen_reader, addons, adding, addon_press, stuck_services, turning_off, shortcut_menu, safe_mode, sound_kept, small_menus, screenshots, tray, mac, first_start, recording, visual_editor, pulling, tour, from_hyprland, locking, resting, css, look_inside])
