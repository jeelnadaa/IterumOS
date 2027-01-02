# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 1.4 and 1.5: controls made from the schema, used as a screen reader would.

Run on Linux:  python3 tests/ui/test_settings.py [FOLDER WITH THE PROGRAMS] [PART]
The parts run side by side, each on a screen of its own: "use" is what people do, 1 to 3 open all the pages.
"""
import json
import os
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from screen import ROOT, Program, inside_session, wait, xdo  # noqa: E402

PARTS = ("use", "1", "2", "3")
if len(sys.argv) < 3:
    programs = sys.argv[1] if len(sys.argv) > 1 else os.environ.get("CARGO_TARGET_DIR", str(ROOT / "target")) + "/debug"
    runs = [subprocess.Popen([sys.executable, __file__, programs, part], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True) for part in PARTS]
    bad = 0
    for part, run in zip(PARTS, runs):
        out, _ = run.communicate()
        print(f"-- {part}\n{out}", end="", flush=True)
        # Each says itself that it came to its end.
        bad += run.returncode != 0 or "All passed." not in out
    print(f"{bad} of {len(PARTS)} parts failed" if bad else "All passed.")
    sys.exit(bool(bad))
if sys.argv[2] not in PARTS:
    sys.exit(f"There is no part {sys.argv[2]}. There are: {', '.join(PARTS)}")

# In a container, as at GitHub, no systemd can start the service that knows the drives, and gvfs warns about that in
# every program. A PC always has it, so there the warning still counts.
if not os.path.isdir("/run/systemd/system"):
    os.environ["GVFS_REMOTE_VOLUME_MONITOR_IGNORE"] = "1"
inside_session()
sys.path.insert(0, str(ROOT / "tests/vm"))
BIN = Path(sys.argv[1] if len(sys.argv) > 1 else os.environ.get("CARGO_TARGET_DIR", ROOT / "target") + "/debug")
USER = Path(os.environ["HOME"]) / ".config/iterum"
failed = []


def check(ok, what, detail=""):
    print(f"{'ok  ' if ok else 'FAIL'} {what}{f'  ({detail})' if detail != '' else ''}", flush=True)
    if not ok:
        failed.append(what)


def file(name):
    path = USER / name
    return path.read_text() if path.exists() else ""


def ctl(*args):
    return subprocess.run([BIN / "iterumctl", *args], capture_output=True, text=True, check=True).stdout


def use():
    p = Program(str(BIN / "iterum-settings"), "taskbar")
    check(True, "the window appears to screen readers", f"{time.monotonic() - p.started:.2f} s")

    # A control changes the file, and only that line.
    (USER / "taskbar.kdl").write_text("// mine\ntaskbar {\n    icon-size 30 // big\n}\n")
    check(wait(lambda: p.get("slider", "Icon size") == 30), "an edit in the file moves the slider while the window is open")
    slider = p.one("slider", "Icon size")
    # Five changes. The middle one counts, so that another program that is busy just then doesn't decide it.
    took = []
    for size in (31, 32, 34, 35, 33):
        before = time.monotonic()
        (USER / "taskbar.kdl").write_text(f"// mine\ntaskbar {{\n    icon-size {size} // big\n}}\n")
        wait(lambda s=size: p.atspi.Value.get_current_value(slider) == s, every=0.001)
        took.append((time.monotonic() - before) * 1000)
    check(sorted(took)[2] <= 50, "within 50 ms", ", ".join(f"{t:.0f}" for t in took) + " ms")
    p.set("slider", "Icon size", 40)
    check(wait(lambda: file("taskbar.kdl") == "// mine\ntaskbar {\n    icon-size 40 // big\n}\n"), "moving the slider changes only that value in the file", file("taskbar.kdl"))
    p.press("switch", "Labels")
    check(wait(lambda: "labels #true" in file("taskbar.kdl")), "a switch works")
    p.press("button", "Undo")
    check(wait(lambda: "labels" not in file("taskbar.kdl") and not p.checked("switch", "Labels")), "Undo takes it back, in the file and on screen")
    p.press("button", "Redo")
    check(wait(lambda: p.checked("switch", "Labels")), "Redo makes it again")
    ctl("set", "taskbar.labels", "off")
    check(wait(lambda: not p.checked("switch", "Labels")), "a command shows up in the open window")
    p.press("button", "Remove: Search")
    check(wait(lambda: 'item "search"' not in file("taskbar.kdl") and 'item "start"' in file("taskbar.kdl")), "an item can be removed from a list")
    p.press("button", "Move down: Start")
    check(wait(lambda: 0 < file("taskbar.kdl").find('"overview"') < file("taskbar.kdl").find('"start"')), "items can be reordered")

    p.close()

    # Text in any script, typed on the keyboard. The page opens with the box focused.
    p = Program(str(BIN / "iterum-settings"), "taskbar.date")
    box = p.one("text", "Date format")
    wait(lambda: box.get_state_set().contains(p.atspi.StateType.FOCUSED) or any(box.get_child_at_index(i).get_state_set().contains(p.atspi.StateType.FOCUSED) for i in range(box.get_child_count())), 3)
    for text in ("Zoë ü", "日本語", "Привет", "עברית", "हिन्दी"):
        xdo("key", "ctrl+a")
        # For letters the virtual keyboard doesn't have, xdotool changes its layout for a
        # moment. The pause gives the program time to read the layout before it changes back.
        xdo("type", "--delay", "80", text)
        typed = lambda: p.atspi.Text.get_text(box, 0, -1)  # noqa: E731
        check(wait(lambda: typed() == text, 3), f"typing {text}", typed())
    xdo("key", "Return")
    check(wait(lambda: 'date "हिन्दी"' in file("taskbar.kdl")), "Enter saves the text")
    p.close()

    # A mistake is explained where the user is looking, and nothing breaks.
    (USER / "taskbar.kdl").write_text("taskbar {\n    height 4000\n}\n")
    p = Program(str(BIN / "iterum-settings"), "taskbar")
    check(any("line 2" in n.get_name() for n in p.all("label")), "a mistake in the file is shown on its page")
    p.close()
    (USER / "taskbar.kdl").unlink()

    # Search by what people want to do.
    p = Program(str(BIN / "iterum-settings"))
    p.click("entry", "Find a setting")
    xdo("type", "--delay", "8", "make taskbar smaller height")
    check(wait(lambda: p.all("slider", "Height")), "searching in plain words finds the control")
    p.close()

    # Shortcuts have a page of their own, where keys are pressed. What it does is in tests/desktop/test_apps.py.
    p = Program(str(BIN / "iterum-settings"), "shortcuts")
    check(wait(lambda: p.all("button", "New shortcut")), "a shortcut can be added")
    p.close()


# Every setting of every part has a control with its name and help.
def pages(share):
    missing, count = [], 0
    for part in json.loads(ctl("list", "--json"))[share::len(PARTS) - 1]:
        p = Program(str(BIN / "iterum-settings"), part["name"])
        for e in p.all("button", "Advanced") + p.all("toggle button", "Advanced"):
            p.atspi.Action.do_action(e, 0)
        # `code` in a help text is shown in another typeface. A screen reader gets the words without the marks.
        want = {s["title"]: s["help"].replace("`", "") for s in part["settings"]}
        find = lambda: {n.get_name() for n in p.all() if n.get_description() == want.get(n.get_name())}  # noqa: E731
        got = wait(lambda: want.keys() <= find() and want, 3) or find()
        missing += [f"{part['name']}: {t}" for t in want if t not in got]
        count += len(want)
        bad = [line for line in p.log().splitlines() if "CRITICAL" in line or "panicked" in line or ("WARNING" in line and "portal" not in line)]
        check(not bad, f"page {part['title']} opens without errors", bad[:2] if bad else "")
        p.close()
    check(count and not missing, f"all {count} settings have a control with a name and help", missing[:20])


if sys.argv[2] == "use":
    use()
else:
    pages(int(sys.argv[2]) - 1)
print(f"{len(failed)} failed" if failed else "All passed.")
sys.exit(bool(failed))
