# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 3.1: the programs that come with IterumOS, used with keys and mouse.

Run on Linux:  python3 tests/desktop/test_apps.py [NAME OF ONE GROUP]
"""
import getpass
import gzip
import http.server
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from desktop import BIN, ROOT, main, wait  # noqa: E402
from eyes import Eyes  # noqa: E402
from disks import Disks, lsblk  # noqa: E402
from pad import Pad, others  # noqa: E402
from phone import Phone  # noqa: E402
from printer import PrintService  # noqa: E402
from radio import Radio  # noqa: E402
from test_shell import Shell, SoundServer  # noqa: E402
from viewer import Viewer  # noqa: E402

OUT = Path("out")


def alive(pid):
    try:
        return ") Z" not in Path(f"/proc/{pid}/stat").read_text()
    except OSError:
        return False


def terminal(check):
    with Shell(env={"PS1": "$ ", "SHELL": "/bin/sh"}) as d:
        w = d.open(str(BIN / "iterum-terminal"), "--directory", str(d.home))["id"]
        time.sleep(0.6)
        d.xdo("type", "--delay", "12", "pwd > where; echo done > typed")
        d.keys("Return")
        check(wait(lambda: (d.home / "typed").exists()), "typing runs a command")
        check((d.home / "where").read_text().strip() == str(d.home), "in the folder that was asked for", (d.home / "where").read_text())
        e = Eyes(d, "iterum-terminal")
        d.keys("ctrl+shift+t")
        check(wait(lambda: len(e.all("page tab")) == 2), "Ctrl+Shift+T opens a tab", len(e.all("page tab")))
        time.sleep(0.5)
        d.xdo("type", "--delay", "12", "pwd > where2")
        d.keys("Return")
        check(wait(lambda: (d.home / "where2").exists() and (d.home / "where2").read_text().strip() == str(d.home)), "a new tab starts in the same folder")
        d.picture(OUT / "terminal.png")
        d.keys("ctrl+shift+w")
        check(wait(lambda: len(e.all("page tab")) == 1), "Ctrl+Shift+W closes it")

        # Copy and paste.
        d.keys("ctrl+shift+a", "ctrl+shift+c")
        check(wait(lambda: "echo done" in d.run("wl-paste").stdout), "copying takes the text", d.run("wl-paste").stdout[-80:])
        subprocess.run(["wl-copy", "echo pasted > pasted"], env=d.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
        time.sleep(0.3)
        d.keys("ctrl+shift+v")
        time.sleep(0.4)
        d.keys("Return")
        check(wait(lambda: (d.home / "pasted").exists()), "pasting types it")

        # Closing with something running asks first.
        d.xdo("type", "--delay", "12", "sleep 300")
        d.keys("Return")
        time.sleep(0.5)
        d.keys("alt+F4")
        check(wait(lambda: e.all("button", "Cancel")), "closing asks while a program runs", e.names("label"))
        e.press("button", "Cancel")
        time.sleep(0.4)
        check(d.window(w), "Cancel keeps it")
        d.keys("ctrl+c")
        time.sleep(0.4)
        d.keys("alt+F4")
        check(wait(lambda: d.window(w) is None, 5), "with nothing running it just closes")

        # Another process of the same program answers at once.
        d.open(str(BIN / "iterum-terminal"))
        began = time.monotonic()
        n = len(d.windows())
        d.start(str(BIN / "iterum-terminal"), "--", "sh", "-c", "sleep 1")
        check(wait(lambda: len(d.windows()) > n), "a second window opens", f"{(time.monotonic() - began) * 1000:.0f} ms")
        check(wait(lambda: len(d.windows()) == n, 5), "and closes when its command ends")
        r = d.run(str(BIN / "iterum-terminal"), "--nonsense")
        check(r.returncode == 2 and "--nonsense" in r.stderr, "a wrong option is explained", r.stderr[:60])


def task_manager(check):
    auto = "[Desktop Entry]\nName=Test helper\nExec=true\n"
    with Shell() as d:
        (d.home / ".config/autostart").mkdir(parents=True)
        (d.home / ".config/autostart/helper.desktop").write_text(auto)
        victim = d.terminal("Victim")
        d.open(str(BIN / "iterum-tasks"))
        e = Eyes(d, "iterum-tasks")
        check(wait(lambda: e.all("label", "Foot"), 6), "it lists programs with a window by name", e.names("label")[:20])
        d.picture(OUT / "tasks.png")
        d.xdo("key", "ctrl+f")
        d.xdo("type", "foot")
        check(wait(lambda: e.all("label", "Foot") and not e.all("label", "Task Manager"), 6), "searching leaves only what fits", e.names("label"))
        e.click("label", "Foot")
        time.sleep(1.5)
        d.keys("Delete")
        check(wait(lambda: e.all("button", "Cancel")), "Delete asks first")
        e.press("button", "End")
        check(wait(lambda: d.window(victim["id"]) is None, 5), "and then ends the program")

        e.click("list item", "Performance")
        check(wait(lambda: [x for x in e.names("label") if "cores" in x], 5), "Performance shows the processor", e.names("label"))
        d.picture(OUT / "performance.png")
        e.click("list item", "Startup")
        check(wait(lambda: e.all("switch", "Test helper")), "Startup lists what starts by itself")
        e.press("switch", "Test helper")
        check(wait(lambda: "Hidden=true" in (d.home / ".config/autostart/helper.desktop").read_text()), "and switches it off")
        check(d.run("iterumctl", "startup").stdout.split()[:2] == ["off", "helper"], "iterumctl says the same", d.run("iterumctl", "startup").stdout)

        # The same without a window.
        p = subprocess.Popen(["sleep", "300"], env=d.env)
        check("sleep" in d.run("iterumctl", "processes").stdout, "iterumctl lists processes")
        check(d.run("iterumctl", "end", str(p.pid)).returncode == 0 and p.wait(5) == -15, "and ends them")
        r = d.run("iterumctl", "end", "1")
        check(r.returncode != 0 and "can't be ended" in r.stderr, "but never the system", r.stderr)


LIST = """<?xml version="1.0"?><components version="1.0">
<component type="desktop-application"><id>org.gimp.GIMP</id><pkgname>gimp</pkgname><name>Paint Shed</name><summary>Paint and retouch pictures</summary>
 <description><p>For photos and drawings.</p></description><categories><category>Graphics</category></categories><project_license>GPL-3.0+</project_license></component>
<component type="desktop-application"><id>net.chess.Chess</id><pkgname>chess</pkgname><name>Chess</name><summary>Play against the PC</summary><categories><category>Game</category></categories></component>
<component type="desktop-application"><id>org.iterum.Files</id><pkgname>iterum</pkgname><name>Files</name><summary>Look at files</summary><categories><category>System</category></categories></component>
</components>"""


def windows_program(check):
    """SPEC 8: what happens when somebody opens a program for Windows."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-exe-"))
    (folder / "xml").mkdir()
    with gzip.open(folder / "xml/extra.xml.gz", "wt") as f:
        f.write(LIST)
    with Shell(env={"ITERUM_CATALOG": str(folder)}) as d:
        kind = subprocess.run(["grep", "-l", "portable-executable", *map(str, (ROOT / "packages/files/applications").glob("*.desktop"))], capture_output=True, text=True).stdout
        check("WindowsProgram" in kind, "such files open here")
        (d.home / "paint-setup-2.1.exe").write_bytes(b"MZ")
        d.open(str(BIN / "iterum-store"), "--windows-program", str(d.home / "paint-setup-2.1.exe"))
        e = Eyes(d, "iterum-store")
        check(wait(lambda: any("paint-setup-2.1.exe is made for Windows" in n for n in e.names()), 8), "it says what it is", e.names())
        check("Get Bottles" in e.names("button"), "and how it may run", e.names("button"))
        d.picture(OUT / "windows-program.png")
        e.press("button", "Look for it here")
        check(wait(lambda: e.all("label", "Paint Shed"), 8), "the same for Linux is one click away", e.names("label")[:20])
    shutil.rmtree(folder, ignore_errors=True)


def store(check):
    """The programs that change the PC are replaced by ones that only write down what they were told.
    Really installing something is tested in the virtual machine."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-store-"))
    (folder / "xml").mkdir()
    with gzip.open(folder / "xml/extra.xml.gz", "wt") as f:
        f.write(LIST)
    there, asked, state = folder / "there", folder / "asked", folder / "root/var/lib/iterum/updates.json"
    there.write_text("iterum\n")
    asked.touch()
    state.parent.mkdir(parents=True)
    tools = {
        "pacman": f'case "$*" in "--query --quiet") cat {there};; "--sync --info gimp") echo "Version : 3.0-1"; echo "Installed Size : 120 MiB";; *) exit 1;; esac',
        "flatpak": "exit 1",
        "pkexec": f'''echo "$*" >> {asked}; sleep 0.7
case "$4" in chess) exit 126;; esac
case "$3 $4" in
"install gimp") echo gimp >> {there};;
"remove gimp") echo "error: gimp is needed by something" >&2; exit 1;;
esac
[ "$2" = check ] && echo '{{"checked":1798700000,"packages":[["linux","7.0-1","7.1-1"],["gimp","3.0-1","3.1-1"]],"flatpaks":[],"notes":""}}' > {state}
exit 0''',
    }
    for name, text in tools.items():
        (folder / name).write_text(f"#!/bin/sh\n{text}\n")
        (folder / name).chmod(0o755)
    env = {"PATH": f"{folder}:{BIN}:{os.environ['PATH']}", "ITERUM_CATALOG": str(folder), "ITERUM_ROOT": str(folder / "root")}
    with Shell(env=env) as d:
        d.open(str(BIN / "iterum-store"))
        e = Eyes(d, "iterum-store")
        check(wait(lambda: e.all("label", "Paint Shed"), 8), "it opens with programs to begin with", e.names("label"))
        check(e.all("label", "Full access"), "and says what they may do")
        d.picture(OUT / "store.png")
        d.keys("ctrl+f")
        d.xdo("type", "retouch")
        check(wait(lambda: e.all("label", "Paint Shed") and not e.all("label", "Chess")), "searching finds what a program does", e.names("label"))
        e.press("button", "Get: Paint Shed")
        check(wait(lambda: e.all("button", "Working…: Paint Shed")), "getting it takes a moment")
        check(wait(lambda: e.all("button", "Installed: Paint Shed"), 6) and asked.read_text() == "/usr/bin/iter --yes install gimp\n", "then it is installed, by the command anyone can type", asked.read_text())

        d.keys("ctrl+a", "BackSpace")
        e.click("list item", "Play")
        check(wait(lambda: e.names("label").count("Chess") == 1 and not e.all("label", "Paint Shed")), "a section has only its own", e.names("label"))
        e.press("button", "Get: Chess")
        check(wait(lambda: "chess" in asked.read_text()) and wait(lambda: e.all("button", "Get: Chess"), 5) and len(d.windows()) == 1, "closing the question for the password changes nothing and isn't an error")

        e.click("list item", "Installed")
        check(wait(lambda: e.all("button", "Remove Paint Shed")) and not e.all("button", "Remove Files"), "what is installed can be removed, but not the system", e.names("button"))
        e.press("button", "Remove Paint Shed")
        check(wait(lambda: e.all("button", "Keep it")), "removing asks first")
        e.press("button", "Remove")
        check(wait(lambda: [x for x in e.names("label") if "is needed by something" in x], 6), "and when it doesn't work, it says why", e.names("label"))
        d.keys("Escape")
        time.sleep(0.4)

        e.click("list item", "Updates")
        check(wait(lambda: e.all("label", "Never looked")), "updates: nobody looked yet", e.names("label"))
        e.press("button", "Look for updates")
        check(wait(lambda: e.all("label", "2 updates are ready"), 6), "looking finds them", e.names("label"))
        check(e.all("label", "7.0-1  →  7.1-1") and e.all("label", "should be restarted"), "with versions, and whether to restart", e.names("label"))
        d.picture(OUT / "store-updates.png")
        e.press("button", "Install all")
        check(wait(lambda: asked.read_text().endswith("/usr/bin/iter --yes update\n"), 5), "and installs them", asked.read_text())
        r = d.run("iter", "programs", "create")
        check(r.stdout.split()[:3] == ["gimp", "Paint", "Shed"] and "chess" not in r.stdout, "iter lists the same", r.stdout + r.stderr)
    shutil.rmtree(folder)


def standard(check):
    """SPEC 2.9: which program opens what, in Settings and as a command."""
    with Shell() as d:
        menu = d.home / ".local/share/applications"
        menu.mkdir(parents=True, exist_ok=True)
        for id, name in (("org.test.Fox", "Test Fox"), ("org.test.Lynx", "Test Lynx")):
            (menu / f"{id}.desktop").write_text(f"[Desktop Entry]\nType=Application\nName={name}\nExec=true\nMimeType=x-scheme-handler/https;text/html;\n")
        ctl = lambda *a: d.run("iterumctl", "standard", *a)  # noqa: E731
        check(ctl("web", "Test Fox").returncode == 0 and "Test Fox (org.test.Fox)" in ctl().stdout, "a command chooses the browser", ctl().stdout)
        asked = subprocess.run(["gio", "mime", "x-scheme-handler/https"], env=d.env, capture_output=True, text=True).stdout
        check("org.test.Fox.desktop" in asked.splitlines()[0], "every other program hears of it", asked)
        r = ctl("web", "org.iterum.Files")
        check(r.returncode != 0 and "These can:" in r.stderr, "one that can't is refused with those that can", r.stderr)
        d.open(str(BIN / "iterum-settings"), "programs")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("label", "Standard programs") and e.all("label", "Test Fox"), 8), "Settings shows the choice", e.names("label")[:30])
        d.picture(OUT / "standard.png")
        e.press("button", "Web") if e.all("button", "Web") else e.click("combo box", "Web")
        time.sleep(0.6)
        # The last one in the list.
        d.keys("End", "Return")
        check(wait(lambda: "Test Lynx" in ctl().stdout, 5), "and changes it", ctl().stdout)


def clock(check):
    """SPEC 2.9: time zone and language. The tools of the system are replaced by ones that write down what they were told."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-clock-"))
    asked = folder / "asked"
    asked.touch()
    tools = {
        "timedatectl": f'''case "$*" in
"list-timezones") printf "Africa/Cairo\\nEurope/Berlin\\nEurope/Oslo\\n";;
"show --value --property Timezone") echo Europe/Berlin;;
"show --value --property NTP") echo yes;;
*) echo "$*" >> {asked};;
esac''',
        "pkexec": f'echo "$*" >> {asked}; exit 126',
    }
    for name, text in tools.items():
        (folder / name).write_text(f"#!/bin/sh\n{text}\n")
        (folder / name).chmod(0o755)
    i18n = folder / "root/usr/share/i18n"
    (i18n / "locales").mkdir(parents=True)
    (i18n / "SUPPORTED").write_text("de_AT.UTF-8 UTF-8\nen_US.UTF-8 UTF-8\nnb_NO.UTF-8 UTF-8\n")
    for id, name, place in (("de_AT", "German", "Austria"), ("en_US", "English", "United States"), ("nb_NO", "Norwegian", "Norway")):
        (i18n / "locales" / id).write_text(f'language "{name}"\nterritory "{place}"\n')
    (folder / "root/etc").mkdir()
    (folder / "root/etc/locale.conf").write_text("LANG=en_US.UTF-8\n")
    with Shell(env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}", "ITERUM_ROOT": str(folder / "root")}) as d:
        d.open(str(BIN / "iterum-settings"), "time")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("label", "Europe/Berlin"), 10), "the time zone of now is shown", e.names("label"))
        d.picture(OUT / "clock.png")
        e.press("switch", "Set the time by itself")
        check(wait(lambda: "set-ntp false" in asked.read_text()), "the time server can be switched off", asked.read_text())
        e.click("combo box", "Time zone")
        time.sleep(0.6)
        d.xdo("type", "oslo")
        time.sleep(0.6)
        d.picture(OUT / "clock-list.png")
        d.keys("Down", "Return")
        check(wait(lambda: "set-timezone Europe/Oslo" in asked.read_text(), 5), "typing finds another zone", asked.read_text())
        # The mouse moves only once here. That movement must not be lost to the list that was just closed.
        time.sleep(0.4)
        d.click(420, 560)
        e.click("combo box", "Time zone")
        time.sleep(0.6)
        d.xdo("type", "cairo")
        time.sleep(0.6)
        d.keys("Down", "Return")
        e.click("combo box", "Time zone")
        check(wait(lambda: len([n for n in e.names("label") if n == "Europe/Berlin"]) == 1, 4), "the next click after a choice counts", e.names("label"))
        d.keys("Escape")
        d.start("iterum-settings", "language")
        check(wait(lambda: e.all("combo box", "Language"), 5), "the language has a page of its own", e.names("combo box"))
        time.sleep(0.6)
        e.click("combo box", "Language")
        time.sleep(0.8)
        d.xdo("type", "austria")
        time.sleep(0.8)
        d.picture(OUT / "clock-language.png")
        d.keys("Down", "Return")
        check(wait(lambda: "/usr/bin/iter language de_AT" in asked.read_text(), 5), "a language is found by its name", asked.read_text())
        time.sleep(0.8)
        check(e.all("label", "English (United States)") and len(d.windows()) == 1, "without the password it stays as it was, and nobody complains", e.names("label"))
    shutil.rmtree(folder)


def guide(check):
    """SPEC section 7: the guide, with this PC's own shortcuts and settings."""
    with Shell('bind "Super+F7" action="open" app="firefox"\n') as d:
        d.open(str(BIN / "iterum-guide"))
        e = Eyes(d, "iterum-guide")
        check(wait(lambda: e.all("heading", "Welcome"), 8), "it begins with a welcome", e.names("heading"))
        d.picture(OUT / "guide.png")
        e.click("list item", "Shortcuts")
        check(wait(lambda: e.all("label", "Super+F7")), "the shortcuts are those of this PC", e.names("label")[:40])
        d.keys("ctrl+f")
        d.xdo("type", "taskbar height")
        check(wait(lambda: [n for n in e.names("list item") if n.startswith("Taskbar: ")], 5), "searching finds a single setting", e.names("list item"))
        d.picture(OUT / "guide-search.png")
        e.click("list item", "Taskbar: ")
        check(wait(lambda: e.all("heading", "Taskbar") and e.all("button", "Copy")), "its page has lines to copy", e.names("heading")[:12])
        d.picture(OUT / "guide-part.png")
        d.start("iterum-guide", "trouble")
        check(wait(lambda: e.all("heading", "When something doesn't work"), 5), "a command opens a page", e.names("heading"))
        d.keys("alt+Left")
        check(wait(lambda: e.all("heading", "Taskbar"), 5), "and Alt+Left goes back", e.names("heading"))


def boot(check):
    """SPEC 5.8: the boot animation plays in Settings before it is put in place. Putting it in place is
    written down here, and really done in the virtual machine."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-boot-"))
    asked = folder / "asked"
    asked.touch()
    (folder / "pkexec").write_text(f"#!/bin/sh\necho \"$*\" >> {asked}\n")
    (folder / "pkexec").chmod(0o755)
    with Shell(env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}", "ITERUM_ROOT": str(folder), "ITERUM_BOOT": str(ROOT / "boot/assets")}) as d:
        w = d.open(str(BIN / "iterum-settings"), "boot")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("button", "In use"), 8), "the usual one is in use", e.names("button"))
        shot = lambda: d.picture().convert("RGB").crop((w["x"] + 210, w["y"] + 90, w["x"] + w["width"] - 20, w["y"] + 400))  # noqa: E731
        near = lambda im, c: sum(all(abs(a - b) < 24 for a, b in zip(p, c)) for p in im.resize((im.width // 2, im.height // 2)).getdata())  # noqa: E731
        check(wait(lambda: near(shot(), (242, 176, 30)) > 10, 6), "the square of the logo is there in its colour")
        seen = [shot().tobytes() for _ in range(12) if not time.sleep(0.12)]
        check(len(set(seen)) > 2, "and it moves", len(set(seen)))
        d.picture(OUT / "boot.png")
        d.configure('boot-animation { accent "#22CC66"; background "#102030"; }\n')
        check(wait(lambda: near(shot(), (34, 204, 102)) > 10 and near(shot(), (242, 176, 30)) == 0, 6), "another colour is in the preview at once")
        e.press("toggle button", "With password")
        check(wait(lambda: len({shot().tobytes() for _ in range(3) if not time.sleep(0.1)}) == 1, 5), "with the question for the password it stands still")
        d.picture(OUT / "boot-password.png")
        e.press("button", "Use it")
        check(wait(lambda: "boot-animation set style=iterum background=#102030" in asked.read_text() and "accent=#22CC66" in asked.read_text(), 5), "using it is a command", asked.read_text())
        d.configure('boot-animation { foreground "#222222"; }\n')
        check(wait(lambda: [n for n in e.names() if "hard to read" in n], 5) and not e.one("button", "Use it").get("sensitive", False), "one that hides the question for the password is refused", e.names())
    shutil.rmtree(folder)


def people(check):
    """SPEC 2.9: who can use the PC. What changes it is written down instead."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-people-"))
    (folder / "root/etc").mkdir(parents=True)
    (folder / "root/etc/passwd").write_text("root:x:0:0::/root:/usr/bin/bash\nroot2:x:1000:1000:Ada Example:/home/a:/usr/bin/bash\nbob:x:1001:1001:Bob:/home/bob:/usr/bin/bash\n")
    (folder / "root/etc/group").write_text("wheel:x:998:root2\n")
    asked = folder / "asked"
    asked.touch()
    (folder / "pkexec").write_text(f"#!/bin/sh\necho \"$*\" >> {asked}\nread -r line; echo \"in: $line\" >> {asked}\n[ \"$3\" = remove ] && {{ echo 'Bob is still logged in.' >&2; exit 1; }}\nexit 0\n")
    (folder / "pkexec").chmod(0o755)
    with Shell(env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}", "ITERUM_ROOT": str(folder / "root")}) as d:
        d.open(str(BIN / "iterum-settings"), "people")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("label", "Ada Example"), 8) and e.all("label", "Bob"), "everyone is listed, by name", e.names("label"))
        d.picture(OUT / "people.png")
        e.press("button", "Add somebody")
        wait(lambda: e.all("button", "Add") and e.all("password text", "The same password again"), 5)
        time.sleep(0.4)
        d.xdo("type", "Eve Holm")
        check(wait(lambda: [x for x in e.all() if x["text"] == "eve"]), "the login name is suggested")
        d.keys("Tab", "Tab")
        d.xdo("type", "four words")
        d.keys("Tab")
        d.xdo("type", "other")
        d.keys("Return")
        check(wait(lambda: [n for n in e.names() if "aren't the same" in n]), "two different passwords are noticed", e.names())
        d.picture(OUT / "people-add.png")
        d.keys("ctrl+a")
        d.xdo("type", "four words")
        d.keys("Return")
        check(wait(lambda: asked.read_text() == "/usr/bin/iter people add eve Eve Holm\nin: four words\n", 5), "adding: the password isn't part of the command, where others could see it", asked.read_text())
        time.sleep(0.6)
        e.press("switch", "Administrator: Bob")
        check(wait(lambda: "people admin bob on" in asked.read_text()), "somebody can be made an administrator", asked.read_text())
        time.sleep(0.8)
        e.press("button", "Remove Bob")
        wait(lambda: e.all("button", "Remove, keep the files"))
        e.press("button", "Remove, keep the files")
        check(wait(lambda: [n for n in e.names() if "still logged in" in n], 5) and "people remove bob\n" in asked.read_text(), "when it doesn't work, it says why", (asked.read_text(), e.names("label")))
    shutil.rmtree(folder)


def limits(check):
    """SPEC 2.9: what a child may use, and a guest. What the administrator's command gets is checked here, and what it
    does in core/iter/src/limits.rs and in tests/vm/test_desktop.py."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-limits-"))
    me = getpass.getuser()
    for d in ("etc/iterum/limits", "var/lib/iterum/time"):
        (folder / "root" / d).mkdir(parents=True)
    (folder / "root/etc/passwd").write_text("ada:x:1000:1000:Ada:/home/ada:/usr/bin/bash\nkim:x:1001:1001:Kim:/home/kim:/usr/bin/bash\n")
    (folder / "root/etc/group").write_text("wheel:x:998:ada\n")
    asked = folder / "asked"
    asked.touch()
    (folder / "pkexec").write_text(f"#!/bin/sh\necho \"$*\" >> {asked}\n")
    (folder / "pkexec").chmod(0o755)
    (folder / "pacman").write_text("#!/bin/sh\nprintf 'gimp 3.0-1\\nsteam 1.0-1\\n'\n")
    (folder / "pacman").chmod(0o755)
    limit = lambda who, **v: (folder / f"root/etc/iterum/limits/{who}.json").write_text(json.dumps(v))  # noqa: E731
    used = lambda who, minutes: (folder / f"root/var/lib/iterum/time/{who}.json").write_text(json.dumps({"date": time.strftime("%Y-%m-%d"), "minutes": minutes}))  # noqa: E731
    # Time for one who is warned: whoever runs this test.
    limit(me, day=60, weekend=60)
    used(me, 51)
    # The warning stays on the screen, because how long everything before it takes depends on the PC.
    with Shell("notifications { seconds 60; }\n", env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}", "ITERUM_ROOT": str(folder / "root")}) as d:
        d.open(str(BIN / "iterum-settings"), "people")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("button", "Limits"), 8) and len(e.all("button", "Limits")) == 1, "only who is no administrator can have limits", e.names("button"))
        e.press("switch", "Guest")
        check(wait(lambda: "people guest on" in asked.read_text(), 5), "a guest can be let in", asked.read_text())
        time.sleep(0.5)
        e.press("button", "Limits")
        check(wait(lambda: e.all("switch", "Time a day"), 5), "a window for one person", e.names())
        e.press("switch", "Time a day")
        e.press("switch", "Only at these hours")
        e.press("switch", "Only websites fit for children")
        time.sleep(0.4)
        e.click("text", "Time a day")
        d.keys("ctrl+a")
        d.xdo("type", "1:30")
        e.click("combo box", "Close a program")
        time.sleep(0.6)
        d.xdo("type", "steam")
        time.sleep(0.6)
        d.keys("Down", "Return")
        check(wait(lambda: e.all("button", "Allow again: steam"), 4), "a program is found by its name", e.names("button"))
        d.picture(OUT / "limits.png")
        e.press("button", "Save")
        check(wait(lambda: "people limit kim day 90m weekend off hours 7:00-20:00 websites family block steam" in asked.read_text(), 5), "the command gets all of it", asked.read_text())
        limit("kim", day=90)
        used("kim", 50)
        d.keys("Escape")
        # Another page and back, as the list has no room for both names.
        for page in ("sound", "people"):
            d.start("iterum-settings", page)
            time.sleep(0.6)
        check(wait(lambda: any("40 minutes left today" in n for n in e.names("label")), 5), "how much is left stands beside the name", e.names("label"))
        r = subprocess.run([BIN / "iter", "people", "may-enter"], env={**d.env, "PAM_USER": "nobody-with-limits"}, capture_output=True, text=True)
        check(r.returncode == 0 and not r.stdout, "without limits everybody may enter", r)
        check(wait(lambda: [n for n in d.eyes.names("label") if n == "9 minutes left"], 35), "who has little time left is told in time", d.eyes.names("label"))
        used(me, 56)
        check(wait(lambda: [n for n in d.eyes.names("label") if n == "4 minutes left"], 35), "and again before the end", d.eyes.names("label"))
        d.picture(OUT / "time-left.png")
    shutil.rmtree(folder)


def screens_page(check):
    """SPEC 2.9: several screens. The second one exists only for the desktop, nobody sees it."""
    with Shell(env={"ITERUM_MORE_SCREENS": "1024x768"}) as d:
        ctl = lambda *a: subprocess.run([BIN / "iterumctl", "screens", *a], env=d.env, capture_output=True, text=True, timeout=20)  # noqa: E731
        now = lambda: {s["name"]: (s["x"], s["y"], s["width"], s["height"]) for s in d.state()["screens"]}  # noqa: E731
        off = lambda: [s["name"] for s in d.state()["screens_off"]]  # noqa: E731
        check(wait(lambda: now() == {"window": (0, 0, 1280, 800), "Unseen-1": (1280, 0, 1024, 768)}), "two screens stand side by side", now())

        # By command.
        check(ctl("place", "unseen", "below", "window").returncode == 0 and wait(lambda: now()["Unseen-1"][:2] == (0, 800)), "a command puts one below the other", now())
        r = ctl("place", "unseen", "under", "window")
        check(r.returncode != 0 and "left-of" in r.stderr, "a wrong side is explained", r.stderr)
        check(ctl("place", "unseen", "left-of", "window").returncode == 0 and wait(lambda: now() == {"window": (1024, 0, 1280, 800), "Unseen-1": (0, 0, 1024, 768)}), "to the left moves everything to begin at zero", now())
        w = d.open("foot")["id"]
        d.do("move-to-screen", window=w, to="Unseen-1")
        check(wait(lambda: d.window(w)["screen"] == "Unseen-1"), "a window goes to the other screen", d.window(w))
        ctl("off", "unseen")
        check(wait(lambda: off() == ["Unseen-1"] and list(now()) == ["window"]), "switched off, it is no part of the desktop", (now(), off()))
        check(wait(lambda: d.window(w)["screen"] == "window") and now()["window"][:2] == (0, 0), "its window comes over", (d.window(w), now()))
        check("off" in ctl().stdout, "and the list says so", ctl().stdout)
        ctl("on", "unseen")
        check(wait(lambda: not off() and d.window(w)["screen"] == "Unseen-1"), "on again, the window goes back", d.window(w))
        # The first one can be off too, such as that of a laptop. One always stays.
        ctl("off", "window")
        check(wait(lambda: list(now()) == ["Unseen-1"] and off() == ["window"]), "the first one can be off too", (now(), off()))
        ctl("off", "unseen")
        check(wait(lambda: len(now()) == 1), "but never all of them", (now(), off()))
        ctl("on", "window")
        ctl("on", "unseen")
        check(wait(lambda: len(now()) == 2), "all are back", now())
        d.do("close", window=w)
        ctl("place", "unseen", "right-of", "window")
        wait(lambda: now()["Unseen-1"][:2] == (1280, 0))

        # In Settings.
        d.open(str(BIN / "iterum-settings"), "screens")
        e = Eyes(d, "iterum-settings")
        tile = lambda n: next((x for x in e.all("radio button") if f": {n} " in x["name"]), None)  # noqa: E731
        check(wait(lambda: tile("window") and tile("Unseen-1"), 8), "Settings shows both", e.names())
        time.sleep(0.5)
        d.picture(OUT / "screens.png")
        a, b = tile("window"), tile("Unseen-1")
        check(b["x"] >= a["x"] + a["width"] and abs(a["width"] / b["width"] - 1280 / 1024) < 0.1, "as they stand, in the right sizes", (a, b))
        # Dragged to the other side.
        p = d.window(d.focused())
        title = p["height"] - max(f["height"] for f in e.all("frame"))
        at = lambda t: (p["x"] + t["x"] + t["width"] / 2, p["y"] + title + t["y"] + t["height"] / 2)  # noqa: E731
        (ax, ay), (bx, by) = at(a), at(b)
        d.drag((bx, by), (ax - a["width"] / 2 - b["width"] / 2, by + 6))
        check(wait(lambda: now()["Unseen-1"][0] == 0 and now()["window"][0] == 1024), "dragging one to the other side moves it there", now())
        d.picture(OUT / "screens-dragged.png")
        time.sleep(1)
        t = tile("Unseen-1")
        d.click(*at(t))
        time.sleep(0.4)
        d.keys("Down")
        check(wait(lambda: now()["Unseen-1"][1] == 800 and now()["Unseen-1"][0] == 0), "the arrow keys move it too", now())
        check(wait(lambda: e.all("button", "Switch off: Unseen-1"), 5), "a click chooses it", e.names("button"))
        e.press("button", "Switch off: Unseen-1")
        check(wait(lambda: off() == ["Unseen-1"]), "it can be switched off", off())
        wait(lambda: e.all("button", "Switch on: Unseen-1"), 5)
        e.press("button", "Switch on: Unseen-1")
        check(wait(lambda: not off()), "and on again", off())
        bad = [line for line in d.output().splitlines() if "panicked" in line or "CRITICAL" in line]
        check(not bad, "without errors", bad[:3])


def what_is_this(check):
    """SPEC 7: help in place, with an example and a demonstration on the real desktop."""
    with Shell() as d:
        d.open(str(BIN / "iterum-settings"), "taskbar.height")
        e = Eyes(d, "iterum-settings")
        name = "What is this? Height"
        find = lambda: e.all("toggle button", name) or e.all("button", name)  # noqa: E731
        check(wait(find, 8), "each setting has it", [n for n in e.names() if "What" in n][:4])
        b = find()[0]
        e.press(b["role"], name)
        check(wait(lambda: any("taskbar {" in (x["name"] + x["text"]) for x in e.all("label")), 5), "it shows the lines for a file", e.names("label")[-8:])
        d.picture(OUT / "what-is-this.png")
        bar = lambda: next((p["height"] for p in d.ask("panels")["panels"] if p["name"] == "iterum-taskbar"), None)  # noqa: E731
        before = bar()
        e.press("button", "Show me for a moment: Height")
        check(wait(lambda: bar() not in (before, None), 3), "Show me changes the real taskbar", (before, bar()))
        check(wait(lambda: bar() == before, 6), "and after a moment it is as before", (before, bar()))
        check("height" not in d.config_text(), "in the file too", d.config_text()[-300:])
        d.keys("Escape")
        time.sleep(0.4)
        d.keys("F1")
        check(wait(lambda: e.all("button", "More in the guide"), 4), "F1 opens it with the keyboard", e.names("button")[-8:])
        n = len(d.windows())
        e.press("button", "More in the guide")
        check(wait(lambda: len(d.windows()) > n, 10) and wait(lambda: d.window(app="org.iterum.Guide"), 5), "and the guide knows more", [w["app"] for w in d.windows()])


def sound_page(check):
    """SPEC 2.9: the page Sound in Settings, with a real sound system and devices made of software."""
    with SoundServer() as s:
        s.plug_in("speakers", "Built-in speakers")
        s.plug_in("tv", "TV")
        s.plug_in("mic", "Built-in microphone", microphone=True)
        s.pactl("set-default-sink", "speakers")
        s.pactl("set-default-source", "mic")
        s.program("Music")
        with Shell(env={"PULSE_SERVER": f"unix:{s.env['XDG_RUNTIME_DIR']}/pulse/native", "PIPEWIRE_REMOTE": f"{s.env['XDG_RUNTIME_DIR']}/pipewire-0"}) as d:
            standard = lambda kind: s.json("info")[f"default_{kind}_name"]  # noqa: E731
            sink = lambda name: next(x for x in s.json("list", "sinks") if x["name"] == name)  # noqa: E731
            level = lambda name: next(iter(sink(name)["volume"].values()))["value_percent"]  # noqa: E731
            d.open(str(BIN / "iterum-settings"), "sound")
            e = Eyes(d, "iterum-settings")
            check(wait(lambda: e.all("radio button", "TV") and e.all("radio button", "Built-in microphone"), 10), "every device is there", e.names("radio button"))
            d.picture(OUT / "sound-page.png")
            time.sleep(0.5)
            e.click("radio button", "TV", off=(16, 13))
            check(wait(lambda: standard("sink") == "tv"), "another speaker can be chosen", standard("sink"))
            wait(lambda: e.all("slider", "Balance TV"), 5)
            check(e.all("slider", "Balance TV"), "the chosen one has a balance", e.names("slider"))
            e.press("toggle button", "Mute: TV")
            check(wait(lambda: sink("tv")["mute"]), "one click mutes it")
            wait(lambda: e.one("toggle button", "Mute: TV")["checked"], 5)
            time.sleep(1.5)
            e.press("toggle button", "Mute: TV")
            check(wait(lambda: not sink("tv")["mute"]), "and another one ends that")
            before = level("tv")
            e.click("slider", "Volume TV")
            check(wait(lambda: level("tv") != before), "a click on the slider changes the volume", (before, level("tv")))
            time.sleep(1.5)
            before = level("tv")
            d.keys("Left", "Left")
            check(wait(lambda: level("tv") != before), "and the arrow keys too", (before, level("tv")))
            time.sleep(1.5)
            s.pactl("set-sink-volume", "tv", "100%")
            heard = []
            listening = threading.Thread(target=lambda: heard.append(s.loudness("tv", 4)))
            listening.start()
            time.sleep(0.5)
            e.press("button", "Play a test sound: TV")
            listening.join(15)
            check(heard and min(heard[0]) > 3000, "the test sound comes out of it, left and right", heard)
            e.press("button", "Hide: Built-in speakers")
            check(wait(lambda: not e.all("radio button", "Built-in speakers")) and "speakers" in d.config_text(), "a device can be hidden", d.config_text())
            e.press("button", "Show again")
            check(wait(lambda: e.all("radio button", "Built-in speakers")), "and shown again", e.names("radio button"))
            e.press("switch", "Remove noise")
            check(wait(lambda: standard("source") == "iterum-clean", 8), "noise removal starts", standard("source"))
            check(wait(lambda: "noise-removal #true" in d.config_text(), 5), "and is kept for the next login", d.config_text())
            s.unplug("tv")
            check(wait(lambda: not e.all("radio button", "TV"), 6), "an unplugged device goes by itself", e.names("radio button"))


def moving_in(check):
    """SPEC 2.9 Storage and 4.5: a drive with a Windows on it. Only the list of drives is made up, the files are real."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-drives-"))
    win = folder / "win"
    ada = win / "Users/Ada"
    marks = ada / "AppData/Local/Google/Chrome/User Data/Default/Bookmarks"
    paper = ada / "AppData/Roaming/Microsoft/Windows/Themes/TranscodedWallpaper"
    for p in (marks, paper, ada / "Documents/x", ada / "Pictures/x"):
        p.parent.mkdir(parents=True)
    marks.write_text(json.dumps({"roots": {"bookmark_bar": {"name": "Bar", "children": [{"name": "News", "type": "url", "url": "https://example.org/"}]}}}))
    shutil.copy(ROOT / "brand/wallpapers/silk-dark.jpg", paper)
    for n in range(30):
        (ada / f"Documents/Letter {n}.txt").write_text(f"letter {n}")
    (ada / "Pictures/cat.txt").write_text("cat")
    one = {"rm": False, "hotplug": False, "tran": None, "model": None, "parttypename": None, "type": "part", "fsavail": None}
    (folder / "list").write_text(json.dumps({"blockdevices": [
        {**one, "name": "nvme0n1", "path": "/dev/nvme0n1", "label": None, "size": 512000000000, "fstype": None, "mountpoints": [None], "model": "Fast", "type": "disk", "pkname": None},
        {**one, "name": "nvme0n1p1", "path": "/dev/nvme0n1p1", "label": "iterum", "size": 200000000000, "fstype": "btrfs", "mountpoints": ["/"], "fsavail": 3000000000, "pkname": "nvme0n1"},
        {**one, "name": "nvme0n1p2", "path": "/dev/nvme0n1p2", "label": "Windows", "size": 300000000000, "fstype": "ntfs", "mountpoints": [str(win)], "fsavail": 100000000000, "pkname": "nvme0n1"},
        {**one, "name": "sda1", "path": "/dev/sda1", "label": "HOLIDAY", "size": 31000000000, "fstype": "exfat", "mountpoints": [None], "rm": True, "pkname": None}]}))
    asked = folder / "asked"
    asked.touch()
    (folder / "lsblk").write_text(f"#!/bin/sh\ncat {folder}/list\n")
    (folder / "udisksctl").write_text(f"#!/bin/sh\necho \"$*\" >> {asked}\necho \"Mounted $3 at /run/media/ada/HOLIDAY\"\n")
    for f in ("lsblk", "udisksctl"):
        (folder / f).chmod(0o755)
    with Shell(env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}"}) as d:
        d.open(str(BIN / "iterum-settings"), "storage")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: {"IterumOS", "Windows", "HOLIDAY"} <= set(e.names("label")), 8), "Storage lists every drive", e.names("label"))
        check("3.0 GB free of 200 GB · btrfs" in e.names("label") and "31.0 GB · exFAT · not connected" in e.names("label"), "with what is free", e.names("label"))
        check(not e.all("button", "Remove safely: IterumOS") and e.all("button", "Remove safely: Windows"), "the one the system runs from can't be removed", e.names("button"))
        check(wait(lambda: "…" not in e.names("label"), 10), "and what takes space", e.names("label"))
        d.picture(OUT / "storage.png")
        e.press("button", "Connect: HOLIDAY")
        check(wait(lambda: "mount -b /dev/sda1" in asked.read_text(), 5), "one click connects a drive", asked.read_text())
        e.press("button", "Remove safely: Windows")
        check(wait(lambda: "unmount -b /dev/nvme0n1p2" in asked.read_text(), 5) and "power-off" not in asked.read_text(), "and another lets go, without switching the whole disk off", asked.read_text())
        # It pops up 20 seconds after the start, maybe while the steps above were done. In the centre it stays.
        d.do("notification-center")
        d.opens("menu-center")
        check(wait(lambda: [n for n in Eyes(d).names(window="Notifications and calendar") if "IterumOS is nearly full" in n], 30, 1), "a drive that is nearly full is told about", Eyes(d).names()[-12:])
        d.keys("Escape")
        d.closes("menu-center")

        ctl = lambda *a: subprocess.run([BIN / "iterumctl", "move-in", *a], env=d.env, capture_output=True, text=True, timeout=30)  # noqa: E731
        check("Ada              Windows" in ctl().stdout and "bookmarks of Chrome" in ctl().stdout, "a command finds who used Windows", ctl().stdout)
        # The window that is open goes to that page.
        subprocess.run([BIN / "iterum-settings", "move-in"], env=d.env, timeout=20)
        check(wait(lambda: e.all("button", "Copy the files: Ada"), 8), "Settings too", e.names())
        d.picture(OUT / "move-in.png")
        (d.home / "Documents").mkdir(exist_ok=True)
        (d.home / "Documents/Letter 3.txt").write_text("my own")
        e.press("button", "Copy the files: Ada")
        check(wait(lambda: [n for n in e.names("label") if n.startswith("31 files copied")], 10), "the files come over", e.names("label"))
        check((d.home / "Documents/Letter 3.txt").read_text() == "my own" and (d.home / "Documents/Letter 3 (from Windows).txt").read_text() == "letter 3", "and nothing of mine is replaced")
        e.press("button", "Bring over the bookmarks: Ada")
        check(wait(lambda: list((d.home / "Documents").glob("Bookmarks Chrome*.html")), 5), "the bookmarks", e.names("label"))
        e.press("button", "Use the wallpaper: Ada")
        check(wait(lambda: "Wallpaper from Windows.jpg" in d.config_text(), 5), "and the wallpaper", d.config_text())
        check((ada / "Documents/Letter 3.txt").read_text() == "letter 3", "the old drive is as before")
    shutil.rmtree(folder, ignore_errors=True)


NMCLI = r"""#!/usr/bin/python3
# Stands in for nmcli: a PC with Wi-Fi and one VPN, which keeps what it is told.
import fcntl, json, sys
from pathlib import Path
home = Path(__file__).parent
# One after the other, as NetworkManager answers. Without this, two programs at once lost each other's changes.
turn = open(home / "turn", "w")
fcntl.flock(turn, fcntl.LOCK_EX)
f = home / "network.json"
s = json.loads(f.read_text()) if f.exists() else {"on": "Home: upstairs", "wifi": "enabled", "vpn": "no", "spot": None, "up": False, "set": {}}
a = sys.argv[1:]
line = " ".join(a)
said = "" if sys.stdin.isatty() or not ("--ask" in a or "edit" in a) else sys.stdin.read()
with open(home / "asked", "a") as log:
    log.write(line + "\n")
e = lambda t: t.replace("\\", "\\\\").replace(":", "\\:")
if "device" in a and "TYPE,STATE,CONNECTION" in a:
    wifi = "Iterum Hotspot" if s["up"] else s["on"]
    print(f"wifi:{'connected' if wifi else 'disconnected'}:{e(wifi)}\nethernet:unavailable:\nloopback:connected (externally):lo")
elif "DEVICE,TYPE,CONNECTION" in a:
    print(f"wlan0:wifi:{'Iterum Hotspot' if s['up'] else e(s['on'] or '')}")
elif a[:3] == ["-t", "radio", "wifi"]:
    print(s["wifi"])
elif a[:2] == ["radio", "wifi"]:
    s["wifi"] = "enabled" if a[2] == "on" else "disabled"
elif "list" in a:
    print(f"{'*' if s['on'] else ' '}:82:WPA2:{e('Home: upstairs')}\n :40::Cafe\n :70:WPA2:Cafe")
elif "connect" in a:
    if said.strip() != "open sesame":
        print("Error: Connection activation failed: Secrets were required, but not provided.", file=sys.stderr)
        sys.exit(4)
    s["on"] = a[a.index("connect") + 1]
elif "NAME,TYPE,ACTIVE" in a:
    print(f"{e(s['on'] or 'Home')}:802-11-wireless:yes\nWork:wireguard:{s['vpn']}")
    if s["spot"]:
        print(f"Iterum Hotspot:802-11-wireless:{'yes' if s['up'] else 'no'}")
elif a[:3] == ["-t", "-f", "NAME"]:
    print("Work" + ("\nIterum Hotspot" if s["spot"] else ""))
elif a[:3] == ["connection", "add", "type"]:
    s["spot"] = {"name": a[a.index("ssid") + 1], "psk": ""}
elif a[:2] == ["connection", "edit"]:
    s["spot"]["psk"] = said.split("psk ")[1].split()[0]
elif "-s" in a:
    print(s["spot"]["name"] + "\n" + s["spot"]["psk"] if a[-1] == "Iterum Hotspot" else "Home\\: upstairs\nold secret")
elif a[0] == "-g":
    print(s["set"].get(a[1], ""))
elif a[:2] == ["connection", "modify"]:
    s["set"].update(zip(a[4::2], a[5::2]))
elif "up" in a or "down" in a:
    if a[-1] == "Work":
        s["vpn"] = "yes" if "up" in a else "no"
    if a[-1] == "Iterum Hotspot":
        s["up"] = "up" in a
f.write_text(json.dumps(s))
"""


def network(check):
    """Settings and `iterumctl network` with a stand-in for nmcli. Real Wi-Fi is in tests/vm/test_wifi.py."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-net-"))
    (folder / "nmcli").write_text(NMCLI)
    (folder / "nmcli").chmod(0o755)
    asked = lambda: (folder / "asked").read_text()  # noqa: E731
    with Shell(env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}"}) as d:
        ctl = lambda *a, say=None: subprocess.run([BIN / "iterumctl", "network", *a], env=d.env, input=say, capture_output=True, text=True, timeout=30)  # noqa: E731
        now = lambda: json.loads(ctl("--json").stdout)  # noqa: E731
        n = now()
        check((n["name"], n["wireless"], n["wifi"], n["vpns"]) == ("Home: upstairs", True, True, [{"name": "Work", "on": False}]), "the network, with a colon in its name", n)
        r = ctl("share")
        check(r.returncode == 0 and len(r.stdout.splitlines()) > 12, "a code for a guest's phone", (r.stdout, r.stderr))
        check([x.split(None, 4)[-1] for x in ctl("wifi").stdout.splitlines()][0] == "Home: upstairs" and ctl("wifi").stdout.count("Cafe") == 1, "networks around, each once", ctl("wifi").stdout)
        r = ctl("join", "Cafe", say="wrong\n")
        check(r.returncode != 0 and "password isn't right" in r.stderr, "a wrong password is said", r.stderr)
        check(ctl("join", "Cafe", say="open sesame\n").returncode == 0 and now()["name"] == "Cafe", "the right one joins")
        check("open sesame" not in asked(), "and it never stands in the list of programs")
        check(ctl("dns", "quad9").returncode == 0 and now()["dns"] == ["9.9.9.9", "149.112.112.112"], "other name servers", now())
        check(ctl("dns", "9.9.9").returncode != 0 and now()["dns"][0] == "9.9.9.9", "a wrong address changes nothing")
        r = ctl("hotspot", "on")
        word = r.stdout.split("password ")[-1].strip()
        check(r.returncode == 0 and len(word) == 12 and now()["hotspot"]["password"] == word, "a hotspot with a password of its own", (r.stdout, r.stderr))
        check(word not in asked(), "which others on this PC can't read either")
        ctl("hotspot", "off")
        check(now()["hotspot"] is None and word in ctl("hotspot", "on").stdout, "the next time it has the same one")
        ctl("hotspot", "off")

        d.open(str(BIN / "iterum-settings"), "network")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("switch", "Hotspot"), 10), "Settings has it", e.names())
        e.press("switch", "Hotspot")
        check(wait(lambda: any(word in x for x in e.names()), 8), "one click opens it and shows the password", e.names("label"))
        d.picture(OUT / "network.png")
        e.press("button", "Show the code for a phone")
        check(wait(lambda: any("Code with name" in x for x in e.names()), 5), "and shows the code", e.names())
        d.picture(OUT / "code.png")
        d.keys("Escape")
        # Until the window with the code is gone, the one behind it takes nothing.
        check(wait(lambda: not any("Code with name" in x for x in e.names()), 8), "Esc closes the code")
        e.press("switch", "Work")
        check(wait(lambda: now()["vpns"][0]["on"], 10), "the VPN is switched on")
        # While the only card gives the network away, this PC has none itself.
        check(not e.all("switch", "Costs by the amount"), "nothing is shown that means nothing now")
        e.press("switch", "Hotspot")
        wait(lambda: e.all("switch", "Costs by the amount"), 8)
        e.press("switch", "Costs by the amount")
        check(wait(lambda: now()["metered"] or "connection.metered yes" in asked(), 5), "and the network costs by the amount", (now(), asked()[-600:], e.names("switch"), [n for n in e.names("label") if "rror" in n or "work" in n]))
    shutil.rmtree(folder, ignore_errors=True)


def devices(check):
    """SPEC 2.9: own settings for each keyboard and mouse, and a place to try them. Inside a window of another desktop
    there is one device for everything; several real ones are in tests/vm/test_devices.py."""
    with Shell() as d:
        devices = json.loads(subprocess.run([BIN / "iterumctl", "devices", "--json"], env=d.env, capture_output=True, text=True).stdout)
        check([x["kinds"] for x in devices] == [["keyboard", "pointer"]], "the devices are listed", devices)
        name = devices[0]["name"]
        written = d.home / "written"
        t = d.open("foot", "--app-id=foot", "sh", "-c", f"cat > {written}")
        d.configure(f'device "{name}" {{ change "A=B" "CapsLock=Nothing"; layout "de" }}\n', "devices.kdl")
        time.sleep(0.6)
        # The places of these letters: a, y, caps lock, c. y and z change places on a German keyboard.
        d.keys("a", "y", "Caps_Lock", "c", "Return")
        check(wait(lambda: written.read_text() == "bzc\n", 4), "a key becomes another one, one does nothing, and the layout is its own", repr(written.read_text()))
        check(subprocess.run(["wtype", "ja"], env=d.env).returncode == 0, "a program types too")
        d.keys("y", "Return")
        check(wait(lambda: written.read_text() == "bzc\njaz\n", 4), "and after it the user's own layout is back", repr(written.read_text()))
        d.configure("", "devices.kdl")
        time.sleep(0.6)
        d.keys("a", "y", "Return")
        check(wait(lambda: written.read_text().endswith("\nay\n"), 4), "without it everything is as before", repr(written.read_text()))
        d.do("close", window=t["id"])

        d.open(str(BIN / "iterum-settings"), "input")
        e = Eyes(d, "iterum-settings")
        press = f"Try and change: {name}"
        check(wait(lambda: e.all("button", press), 10), "Settings lists it", e.names("button"))
        d.picture(OUT / "devices.png")
        e.press("button", press)
        field = "Press keys, click, scroll or draw here"
        check(wait(lambda: e.all("image", field), 6), "with a place to try it", e.names())
        time.sleep(0.5)
        e.click("image", field)
        d.keys("F5", "k")
        arrived = lambda: e.names("label")  # noqa: E731
        check(wait(lambda: {"MouseLeft", "F5", "K"} <= set(arrived()), 5), "what is pressed is shown by its name", arrived())
        d.xdo("click", "4")
        check(wait(lambda: "↑" in arrived(), 4), "the wheel too", arrived())
        d.picture(OUT / "device.png")
        check(not e.all("combo box", "Softness") and e.all(None, "Natural scroll"), "only what this device can have", e.names())
        # k was the last key. It becomes a dot.
        e.click("combo box", "Becomes")
        time.sleep(0.6)
        d.xdo("type", "PageUp")
        time.sleep(0.6)
        d.keys("Down", "Return")
        e.press("button", "Add")
        check(wait(lambda: 'change "K=PageUp"' in d.config_text() or "change K=PageUp" in d.config_text(), 5), "a click makes the change", d.config_text()[-400:])
        check(wait(lambda: e.all("button", "Remove: K → PageUp"), 4), "and it is listed", e.names("button"))
        e.click("image", field)
        d.keys("k")
        check(wait(lambda: "PageUp" in arrived(), 4), "it counts at once", arrived())
        e.press("button", "Remove: K → PageUp")
        check(wait(lambda: "K=PageUp" not in d.config_text() and name not in d.config_text(), 5), "and goes again without leaving anything", d.config_text()[-400:])


def controllers(check):
    """SPEC 2.9: a controller for games, made by the kernel for this test, is tried and gets other buttons."""
    if not os.access("/dev/uinput", os.W_OK):
        print("[controllers] NOT TESTED: this PC has no /dev/uinput, so the kernel can't make a controller")
        return
    with Pad("Test Gamepad") as pad, Shell() as d:
        ctl = lambda *a: subprocess.run([BIN / "iterumctl", *a], env=d.env, capture_output=True, text=True, timeout=20)  # noqa: E731
        out = d.home / "pad.txt"
        with open(out, "w") as f:
            p = subprocess.Popen(["stdbuf", "-oL", BIN / "iterumctl", "devices", "test"], env=d.env, stdout=f)
        check(wait(lambda: "Test Gamepad  1234:5678, 4 buttons" in out.read_text(), 5), "it is found", out.read_text())
        time.sleep(0.3)
        pad.press("South")
        pad.move("X", 32767)
        check(wait(lambda: "South down" in out.read_text() and "South up" in out.read_text() and "Left stick, across +1.00" in out.read_text(), 4), "a command shows what is pressed", out.read_text())
        p.terminate()
        d.open(str(BIN / "iterum-settings"), "input")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("button", "Try and change: Test Gamepad"), 10), "Settings lists it", e.names("button"))
        e.press("button", "Try and change: Test Gamepad")
        check(wait(lambda: e.all("level bar", "Left stick, across"), 6), "with a bar for each stick", e.names())
        pad.press("East")
        check(wait(lambda: e.names("label").count("East") > 1, 4), "its buttons light up", e.names("label"))
        d.picture(OUT / "controller.png")
        check(not others(), "until now games see only this one", others())
        ctl("add", "devices.device", '"Test Gamepad" { change "South=East" "East=Nothing" }')
        got = wait(others, 10)
        check(got, "with a change there is a second one", (d.config_text()[-300:], others()))
        with got[0].listen() as heard:
            # It waits until nothing is held, then it takes the real one.
            wait(lambda: pad.taken(), 6)
            pad.press("South")
            pad.press("East")
            pad.press("North")
            check(wait(lambda: heard.keys() == ["East", "North"], 4), "which has the changed buttons", heard.keys())
        d.do("run", run=f"sh -c 'env > {d.home}/env'")
        check(wait(lambda: "SDL_GAMECONTROLLER_IGNORE_DEVICES=0x1234/0x5678" in (d.home / "env").read_text() if (d.home / "env").exists() else False, 4), "and games are told to leave out the real one")
        ctl("remove", "devices.device", "Test Gamepad")
        check(wait(lambda: not others(), 8), "without changes it goes again", others())


class Middle:
    """A small proxy. It answers itself and writes down what it was asked for."""

    def __init__(self):
        self.asked = []
        me = self

        class One(http.server.BaseHTTPRequestHandler):
            def do_GET(self):  # noqa: N802
                me.asked.append(self.path)
                self.send_response(200)
                self.end_headers()
                self.wfile.write(b"from the middle")

            def log_message(self, *_):
                pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), One)
        self.port = self.server.server_port
        threading.Thread(target=self.server.serve_forever, daemon=True).start()


def proxy(check):
    """SPEC 2.9: programs go to the internet through the server of a school or a company."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-proxy-"))
    told = folder / "told"
    told.touch()
    for name, text in {"pkexec": f'echo "$*" >> {told}; exit 126', "systemctl": f'echo "systemctl $*" >> {told}'}.items():
        (folder / name).write_text(f"#!/bin/sh\n{text}\n")
        (folder / name).chmod(0o755)
    m = Middle()
    with Shell(env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}", "ITERUM_ROOT": str(folder / "root"), "GSETTINGS_BACKEND": "dconf"}) as d:
        ctl = lambda *a: subprocess.run([BIN / "iterumctl", *a], env=d.env, capture_output=True, text=True, timeout=20)  # noqa: E731
        gnome = lambda what, key: subprocess.run(["gsettings", "get", f"org.gnome.system.proxy{what}", key], env=d.env, capture_output=True, text=True).stdout.strip()  # noqa: E731
        got = d.home / "got"

        def fetch(url):
            """What a program that the desktop starts gets from there."""
            got.unlink(missing_ok=True)
            d.do("run", run=f"sh -c 'curl --silent --max-time 5 {url} > {got}.part; mv {got}.part {got}'")
            wait(got.exists, 10)
            return got.read_text() if got.exists() else None

        check(fetch("http://news.invalid/a") == "" and gnome("", "mode") == "'none'", "without one, programs go straight", m.asked)
        check(ctl("set", "proxy.address", f"127.0.0.1:{m.port}").returncode == 0, "the address by command")
        ctl("set", "proxy.except", "*.home.invalid", "127.0.0.2")
        check(fetch("http://news.invalid/b") == "", "it counts only when it is switched on", m.asked)
        ctl("set", "proxy.how", "address")
        check(wait(lambda: fetch("http://news.invalid/c") == "from the middle", 5) and m.asked[-1] == "http://news.invalid/c", "then it goes through the proxy", m.asked)
        before = len(m.asked)
        check(fetch("http://nas.home.invalid/") == "" and len(m.asked) == before, "what is excepted doesn't", m.asked)
        check(wait(lambda: gnome("", "mode") == "'manual'", 5), "browsers hear of it", gnome("", "mode"))
        check((gnome(".http", "host"), gnome(".https", "port"), gnome("", "ignore-hosts")) == ("'127.0.0.1'", str(m.port), "['*.home.invalid', '127.0.0.2']"), "with all of it", (gnome(".http", "host"), gnome(".https", "port"), gnome("", "ignore-hosts")))

        d.open(str(BIN / "iterum-settings"), "network")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("switch", "Proxy also for updates"), 10), "Settings offers it for updates too", e.names())
        d.picture(OUT / "proxy.png")
        e.press("switch", "Proxy also for updates")
        check(wait(lambda: f"/usr/bin/iter proxy 127.0.0.1:{m.port} *.home.invalid 127.0.0.2" in told.read_text(), 5), "which needs the password", told.read_text())
        ctl("set", "proxy.address", "my proxy")
        check(wait(lambda: any("number behind the colon" in n for n in e.names("label")), 5), "a wrong address is explained", e.names("label"))
        check(not e.all("switch", "Proxy also for updates"), "and isn't offered to others")
        check(wait(lambda: fetch("http://news.invalid/d") == "", 5) and gnome("", "mode") == "'none'", "nor used", (m.asked, gnome("", "mode")))
        check(wait(lambda: "systemctl --user unset-environment http_proxy" in told.read_text(), 5), "services forget it too", told.read_text())
        ctl("set", "proxy.script", "https://school.invalid/proxy.pac")
        ctl("set", "proxy.how", "script")
        check(wait(lambda: (gnome("", "mode"), gnome("", "autoconfig-url")) == ("'auto'", "'https://school.invalid/proxy.pac'"), 5), "a file can say it", gnome("", "mode"))
    m.server.shutdown()
    shutil.rmtree(folder, ignore_errors=True)


def camera(check):
    """Two cameras that are only files, and a stand-in for the tool that turns their dials."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-camera-"))
    for file, name, index in (("video0", "Integrated Camera: Integrated C", 0), ("video1", "Integrated Camera: Integrated C", 1), ("video2", "Desk Eye", 0)):
        d = folder / "root/sys/class/video4linux" / file
        d.mkdir(parents=True)
        (d / "name").write_text(name + "\n")
        (d / "index").write_text(f"{index}\n")
    log = folder / "asked"
    for tool, text in {"v4l2-ctl": """case "$*" in *list-ctrls*) echo "   brightness 0x00980900 (int)    : min=-64 max=64 step=1 default=0 value=12";; esac""", "pkexec": ":", "gst-launch-1.0": ":"}.items():
        (folder / tool).write_text(f'#!/bin/sh\necho "{tool} $*" >> {log}\n{text}\n')
        (folder / tool).chmod(0o755)
    asked = lambda: log.read_text() if log.exists() else ""  # noqa: E731
    with Shell(env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}", "ITERUM_ROOT": str(folder / "root")}) as d:
        ctl = lambda *a: subprocess.run([BIN / "iterumctl", "camera", *a], env=d.env, capture_output=True, text=True, timeout=20)  # noqa: E731
        check([line for line in ctl().stdout.splitlines() if line[0] != " "] == ["1  Integrated Camera  /dev/video0", "2  Desk Eye  /dev/video2"], "each camera once, with a short name", ctl().stdout)
        check(ctl("2", "brightness", "-5").returncode == 0 and "--device /dev/video2 --set-ctrl brightness=-5" in asked(), "a dial by command", asked())
        check(ctl("2", "secret_mode", "1").returncode != 0 and ctl("3", "brightness", "1").returncode != 0, "nothing that isn't there")
        d.open(str(BIN / "iterum-settings"), "camera")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("slider", "Brightness, Desk Eye"), 10), "Settings shows both", e.names())
        d.picture(OUT / "camera.png")
        e.press("button", "See its picture: Desk Eye")
        check(wait(lambda: "gst-launch-1.0 -q v4l2src device=/dev/video2" in asked(), 4), "the picture opens", asked())
        e.press("switch", "Cameras")
        check(wait(lambda: "pkexec /usr/bin/iter camera off" in asked(), 4), "one switch for all of them", asked())
    shutil.rmtree(folder, ignore_errors=True)


def backup(check):
    """SPEC 12: real backups with the real restic, from the first password to the file that comes back."""
    with Shell() as d:
        ctl = lambda *a, say=None: subprocess.run([BIN / "iterumctl", "backup", *a], env=d.env, input=say, capture_output=True, text=True, timeout=60)  # noqa: E731
        drive = d.home / "drive"
        drive.mkdir()
        docs = d.home / "Documents"
        docs.mkdir(exist_ok=True)
        (docs / "novel.txt").write_text("chapter one")
        (d.home / ".cache/large").mkdir(parents=True, exist_ok=True)
        check("Set it up with" in ctl().stderr, "without one it says how to begin", ctl().stderr)
        check("at least 8" in ctl("to", str(drive / "b"), say="short\n").stderr, "a short password is refused")
        r = ctl("to", str(drive / "b"), say="long enough words\n")
        check(r.returncode == 0 and (drive / "b/config").exists(), "a password and a folder are all it needs", r.stderr)
        key = d.home / ".local/state/iterum/backup-key"
        check(oct(key.stat().st_mode & 0o777) == "0o600", "nobody else can read the password", oct(key.stat().st_mode))
        r = ctl("now")
        check(r.returncode == 0 and "were new" in r.stdout, "the first backup", (r.stdout, r.stderr))
        check(b"chapter one" not in b"".join(p.read_bytes() for p in (drive / "b").rglob("*") if p.is_file()), "what lies on the drive can't be read")
        (docs / "novel.txt").write_text("all is lost")
        time.sleep(1.1)
        check(ctl("now").returncode == 0 and len(ctl("list").stdout.splitlines()) == 2, "the second one is kept beside it", ctl("list").stdout)
        first = ctl("list").stdout.splitlines()[-1].split()[0]
        back = d.home / "back"
        r = ctl("restore", first, str(back), str(docs / "novel.txt"))
        found = [p.read_text() for p in back.rglob("novel.txt")]
        check(r.returncode == 0 and found == ["chapter one"], "the old state of one file comes back", (r.stderr, found))
        check((docs / "novel.txt").read_text() == "all is lost" and "never replaced" in ctl("restore", first, str(back)).stderr, "and nothing that is there is replaced")
        check("isn't the password" in ctl("to", str(drive / "b"), say="another password\n").stderr and ctl("list").returncode == 0, "another password doesn't open it, and the right one still does")

        d.open(str(BIN / "iterum-settings"), "backup")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: len([n for n in e.names("button") if n.startswith("Get it back")]) == 2, 10), "Settings lists both", e.names("button"))
        d.picture(OUT / "backup.png")
        (docs / "new.txt").write_text("new")
        e.press("button", "Back up now")
        check(wait(lambda: len([n for n in e.names("button") if n.startswith("Get it back")]) == 3, 20), "one click makes another", e.names("label"))
        e.press("button", [x for x in e.names("button") if x.startswith("Get it back")][0])
        check(wait(lambda: list(d.home.glob("Restored *")), 20) and wait(lambda: [p for p in d.home.glob("Restored */**/new.txt")], 15), "and another gets everything back", list(d.home.iterdir()))
        # The drive is pulled out.
        drive.rename(d.home / "gone")
        check("isn't connected" in ctl("now").stderr, "without the drive it says so", ctl("now").stderr)


def power(check):
    """SPEC 2.9 Power: a laptop that isn't there, with the answers of its services written down."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-power-"))
    b = folder / "root/sys/class/power_supply/BAT0"
    b.mkdir(parents=True)
    for n, t in (("type", "Battery"), ("capacity", "64"), ("status", "Discharging"), ("charge_control_end_threshold", "100")):
        (b / n).write_text(t + "\n")
    asked = folder / "asked"
    asked.touch()
    (folder / "busctl").write_text(f'''#!/bin/sh
case "$*" in
  *get-property*ActiveProfile) echo 's "balanced"' ;;
  *get-property*Profiles) echo 'aa{{sv}} 2 3 "Profile" s "power-saver" "Driver" s "x" 3 "Profile" s "balanced"' ;;
  *get-property*ChargeThresholdEnabled) echo "b false" ;;
  *) echo "$*" >> {asked} ;;
esac
''')
    (folder / "busctl").chmod(0o755)
    with Shell(env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}", "ITERUM_ROOT": str(folder / "root")}) as d:
        ctl = lambda *a: subprocess.run([BIN / "iterumctl", "power", *a], env=d.env, capture_output=True, text=True, timeout=20)  # noqa: E731
        check(ctl().stdout == "balanced\ncharging stops at 80 %: off\n", "a command tells the speed and the limit", ctl().stdout)
        check(ctl("saver").returncode == 0 and "ActiveProfile s power-saver" in asked.read_text(), "and changes the speed", asked.read_text())
        d.open(str(BIN / "iterum-settings"), "power")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("label", "64 %") and e.all("switch", "Stop charging at 80 %"), 8), "Settings shows the battery and the limit", e.names("label"))
        d.picture(OUT / "power.png")
        e.press("switch", "Stop charging at 80 %")
        check(wait(lambda: "battery_BAT0 org.freedesktop.UPower.Device EnableChargeThreshold b true" in asked.read_text(), 4), "one click makes the battery last longer", asked.read_text())
    shutil.rmtree(folder, ignore_errors=True)


def drivers(check):
    """SPEC 11: a laptop with two cards that isn't there. Installing is written down instead."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-drivers-"))
    asked = folder / "asked"
    asked.touch()
    (folder / "pkexec").write_text(f"#!/bin/sh\necho \"$*\" >> {asked}\nsleep 1\n")
    (folder / "pkexec").chmod(0o755)
    root = folder / "root"
    for slot, kind, maker, model, driver in (("0000:00:02.0", "0x030000", "0x8086", "0x46a3", "i915"), ("0000:01:00.0", "0x030000", "0x10de", "0x24a0", "nouveau"), ("0000:02:00.0", "0x028000", "0x14e4", "0x4365", "")):
        d = root / "sys/bus/pci/devices" / slot
        d.mkdir(parents=True)
        for f, t in (("class", kind), ("vendor", maker), ("device", model)):
            (d / f).write_text(t + "\n")
        if driver:
            (d / "driver").symlink_to(f"../../../../bus/pci/drivers/{driver}")
    names = root / "usr/share/hwdata/pci.ids"
    names.parent.mkdir(parents=True)
    names.write_text("10de  NVIDIA Corporation\n\t24a0  GA104 [Geforce RTX 3070 Ti Laptop GPU]\n14e4  Broadcom Inc. and subsidiaries\n\t4365  BCM43142 802.11b/g/n\n8086  Intel Corporation\n\t46a3  Alder Lake-P GT1 [UHD Graphics]\n")
    env = {"PATH": f"{folder}:{BIN}:{os.environ['PATH']}", "ITERUM_ROOT": str(root)}
    with Shell(env=env) as d:
        said = subprocess.run([BIN / "iter", "drivers"], env=d.env, capture_output=True, text=True).stdout
        check("nouveau        NVIDIA Geforce RTX 3070 Ti Laptop GPU  NVIDIA's own driver is faster" in said and "no driver      Broadcom" in said, "a command says what is in the PC", said)
        d.open(str(BIN / "iterum-settings"), "drivers")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("label", "NVIDIA Geforce RTX 3070 Ti Laptop GPU") and e.all("label", "Intel UHD Graphics"), 8), "Settings lists it", e.names("label"))
        check(any("Nothing drives it" in n for n in e.names("label")), "and what has no driver", e.names("label"))
        d.picture(OUT / "drivers.png")
        shown = lambda: [n for n in Eyes(d).names() if "faster driver" in n]  # noqa: E731
        check(wait(shown, 20, 1), "the desktop says once that there is a better one")
        e.press("button", "Install the driver: NVIDIA Geforce RTX 3070 Ti Laptop GPU")
        check(wait(lambda: asked.read_text().strip() == "/usr/bin/iter drivers install --yes", 5), "one click installs it", asked.read_text())
        check(wait(lambda: e.all("label", "Restart to use it"), 6), "and it says what is next", e.names("label"))
    shutil.rmtree(folder, ignore_errors=True)


def printers(check):
    """SPEC 2.9: from adding a printer to the page that comes out of it."""
    with PrintService() as cups, Shell(env=cups.env) as d:
        d.env.update(cups.env)
        ctl = lambda *a: subprocess.run([BIN / "iterumctl", "printers", *a], env=d.env, capture_output=True, text=True, timeout=60)  # noqa: E731
        check("There is no printer" in ctl().stdout, "without one it says so", ctl().stdout + ctl().stderr)
        d.open(str(BIN / "iterum-settings"), "printers")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("label", "No printer found"), 8), "and so does Settings", e.names("label"))
        r = ctl("add", "Office", "not an address")
        check(r.returncode != 0 and "isn't an address" in r.stderr, "a wrong address is explained", r.stderr)
        r = ctl("add", "Office", cups.address)
        check(r.returncode == 0, "adding one by its address", r.stderr)
        check(wait(lambda: e.all("button", "Test page: Office"), 12), "Settings shows it by itself", e.names("button"))
        d.picture(OUT / "printers.png")
        ctl("add", "Hall", cups.address)
        check(wait(lambda: e.all("button", "Use always: Hall"), 12) and "* ready     Office" in ctl().stdout, "the first one is used always, a second one isn't", ctl().stdout)
        time.sleep(1)
        e.press("button", "Use always: Hall")
        check(wait(lambda: "* ready     Hall" in ctl().stdout, 10), "until it is chosen", ctl().stdout)
        time.sleep(1.5)
        e.press("button", "Test page: Office")
        check(wait(cups.pages, 40, 0.3), "the test page comes out of the printer", ctl().stdout)
        letter = d.home / "Letter.txt"
        letter.write_text("Dear Ada,\n" * 30)
        before = len(cups.pages())
        r = ctl("print", "off", str(letter))
        check(r.returncode == 0 and wait(lambda: len(cups.pages()) > before, 40, 0.3), "and a letter from the command", r.stderr)
        r = ctl("cancel", "everything")
        check(r.returncode != 0 and "isn't a job" in r.stderr, "a job that doesn't exist is explained", r.stderr)
        ctl("remove", "Hall")
        check(ctl("remove", "Office").returncode == 0 and wait(lambda: e.all("label", "No printer found"), 12), "removing it", ctl().stdout)


def bluetooth(check):
    """SPEC 2.9: headphones, a keyboard with a number to type, and a phone with a number to compare."""
    with Radio() as radio, Shell(env=radio.env) as d:
        d.env.update(radio.env)
        d.open(str(BIN / "iterum-settings"), "bluetooth")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("switch", "Bluetooth"), 8), "there is a switch", e.names())
        # Somebody who leaves the page and comes back is asked as well.
        for page in ("Sound", "Bluetooth"):
            e.click("list item", page)
            time.sleep(0.6)
        e.press("switch", "Bluetooth")
        check(wait(lambda: e.all("button", "Pair: Test Headphones"), 6), "switched on, it finds what is near", e.names("button"))
        check(not [n for n in e.names("label") if n.startswith("00-")], "devices that don't say their name aren't shown", e.names("label"))
        d.picture(OUT / "bluetooth.png")
        e.press("button", "Pair: Test Headphones")
        check(wait(lambda: e.all("button", "Disconnect: Test Headphones"), 8), "headphones are paired and connected with one click", e.names("button"))
        check(wait(lambda: [n for n in e.names("label") if "Battery 80 %" in n]), "and show their battery", e.names("label"))

        e.press("button", "Pair: Test Keyboard")
        check(wait(lambda: e.all("label", "004711"), 5), "a keyboard: the number to type on it is shown", e.names("label"))
        d.picture(OUT / "bluetooth-code.png")
        check(wait(lambda: e.all("button", "Disconnect: Test Keyboard"), 8) and not e.all("label", "004711"), "and goes when it was typed", e.names("button"))

        e.press("button", "Pair: Test Phone")
        check(wait(lambda: [n for n in e.names("label") if "123456" in n], 5), "a phone: the number to compare", e.names("label"))
        e.press("button", "Cancel")
        check(wait(lambda: [n for n in e.names() if "said no" in n], 5) and wait(lambda: e.all("button", "Pair: Test Phone")), "saying no doesn't pair it", e.names("label"))

        ctl = lambda *a: d.run("iterumctl", "bluetooth", *a)  # noqa: E731
        check("Test Headphones" in ctl().stdout and "Test Phone" not in ctl().stdout, "the command lists the same", ctl().stdout + ctl().stderr)
        check(ctl("rename", "headphones", "Kitchen").returncode == 0 and wait(lambda: e.all("button", "Disconnect: Kitchen"), 4), "a new name from the command is in the window at once", e.names("button"))
        e.press("button", "Disconnect: Kitchen")
        check(wait(lambda: e.all("button", "Connect: Kitchen"), 5), "disconnecting", e.names("button"))
        r = subprocess.run([BIN / "iterumctl", "bluetooth", "connect", "phone"], env=d.env, input="y\n", capture_output=True, text=True, timeout=30)
        check("123456" in r.stdout and "is connected" in r.stdout, "the command pairs too, and asks", r.stdout + r.stderr)
        # The list was made anew for the phone. A moment later it stays as it is.
        time.sleep(1.5)
        e.press("button", "Forget Kitchen")
        check(wait(lambda: not e.all("button", "Connect: Kitchen"), 5) and "Kitchen" not in ctl().stdout, "forgetting", (ctl().stdout, radio.asked()[-6:], e.names("button")))
        # One that is in view: a click on a name further down would hit nothing.
        e.click("list item", "Sound")
        check(wait(lambda: ["hci0", "StopDiscovery", []] in radio.asked()[-8:], 5), "on another page the looking ends, because it costs battery", radio.asked()[-8:])


def looks(check):
    """SPEC 5.11: see a look before choosing it, keep looks with a name, and six from one picture."""
    with Shell("taskbar { margin 0; }\n") as d:
        ctl = lambda *a: subprocess.run([BIN / "iterumctl", *a], env=d.env, capture_output=True, text=True, timeout=30)  # noqa: E731
        value = lambda what: ctl("get", what).stdout.strip()  # noqa: E731
        mine = lambda: {p.name: p.read_text() for p in d.user.glob("*.kdl")}  # noqa: E731
        d.open(str(BIN / "iterum-settings"), "look")
        e = Eyes(d, "iterum-settings")
        before = mine()
        b = e.one("toggle button", "Mac")
        w, frames = d.window(d.focused()), e.all("frame")
        title = w["height"] - frames[0]["height"]
        at = (w["x"] + b["x"] + b["width"] / 2, w["y"] + title + b["y"] + b["height"] / 2)
        d.move(*at)
        check(wait(lambda: 'base "mac"' in value("theme.base"), 3) and wait(lambda: "dock" in d.panels(), 5), "pointing at a design shows it on the desktop", (value("theme.base"), d.panels().keys()))
        d.picture(OUT / "looks-try.png")
        check(mine() == before, "and no file changed", mine())
        d.move(w["x"] + 4, w["y"] + w["height"] - 4)
        check(wait(lambda: 'base "windows"' in value("theme.base"), 3) and wait(lambda: "dock" not in d.panels(), 5), "moving away brings the old one back", value("theme.base"))
        check(mine() == before and not ctl("history").stdout.count("Look:"), "nothing is left of it")

        # Kept with a name, changed, and back.
        r = ctl("looks", "keep", "Blue hour")
        check(r.returncode == 0, "the command keeps a look", r.stderr)
        ctl("set", "theme.accent", "#FF0000")
        ctl("set", "taskbar.height", "64")
        ctl("theme", "mac")
        d.start("iterum-settings", "windows")
        wait(lambda: "Windows" in e.names("heading"), 4)
        d.start("iterum-settings", "look")
        check(wait(lambda: e.names("button") and any(n == "Use the look: Blue hour" for n in e.names("button")), 5), "Settings shows it", [n for n in e.names("button") if "ook" in n])
        e.press("button", "Use the look: Blue hour")
        check(wait(lambda: 'base "windows"' in value("theme.base") and "height 48" in value("taskbar.height").replace("56", "48"), 5), "one click brings it back", (value("theme.base"), value("taskbar.height")))
        check("wallpaper" in value("theme.accent"), "with its colours", value("theme.accent"))
        ctl("undo")
        check('base "mac"' in value("theme.base") and "#FF0000" in value("theme.accent"), "one undo takes all of it back", (value("theme.base"), value("theme.accent")))
        ctl("looks", "keep", "Red")
        check(ctl("looks", "next").stdout.strip() == "Blue hour" and ctl("looks", "next").stdout.strip() == "Red", "a command goes through them")
        check(ctl("looks", "use", "Gone").returncode != 0, "one that isn't there is refused")

        d.start("iterum-settings", "wallpaper")
        check(wait(lambda: all(n in e.names("button") for n in ("Calm", "Strong", "Light", "Dark", "One colour", "Two colours")), 5), "six looks come from the picture", e.names("button"))
        e.press("button", "Light")
        check(wait(lambda: "light" in value("theme.scheme"), 4), "and one of them is used with a click", value("theme.scheme"))
        d.picture(OUT / "looks-six.png")

        # Colours that can't be read, and what the look costs.
        style = d.user / "style.css"
        style.write_text(".taskbar { background: #808080; color: #767676 }\n")
        d.start("iterum-settings", "css")
        hard = lambda: next((n for n in e.names("button") if n.startswith("Correct it: .taskbar")), None)  # noqa: E731
        check(wait(hard, 6), "text that is hard to read is named", e.names("button")[-8:])
        e.press("button", hard())
        check(wait(lambda: not hard() and "#767676" not in style.read_text() and "background: #808080" in style.read_text(), 5), "and corrected with one click", style.read_text())
        style.unlink()
        r = ctl("speed", "measure")
        check(r.returncode == 0 and "ms for one picture" in r.stdout, "the cost of a picture can be measured", r.stdout + r.stderr)
        d.start("iterum-settings", "look")
        wait(lambda: "Measure" in e.names("button"), 5)
        e.press("button", "Measure")
        check(wait(lambda: any(" ms · " in n and "%" in n for n in e.names("label") + e.names("status bar")), 6), "in Settings, too", [n for n in e.names("label") if "ms" in n])
        e.press("button", "Make it lighter")
        check(wait(lambda: 'effects "light"' in value("theme.effects"), 5), "and it can be made lighter", value("theme.effects"))


def everything(check):
    """Settings shows little at first, and one switch shows all there is."""
    with Shell() as d:
        d.open(str(BIN / "iterum-settings"), "taskbar")
        e = Eyes(d, "iterum-settings")
        wait(lambda: e.names("check box"), 8)
        time.sleep(0.6)
        # Previews are for few people, and the height of the bar is for all.
        shows = lambda what: any(what in n for n in e.names())  # noqa: E731
        check(shows("How thick the bar is") and not shows("preview when pointing"), "at first only what most people need is there")
        check("Show everything" in e.names("check box"), "there is a switch for it", e.names("check box")[:5])
        e.click("check box", "Show everything")
        check(wait(lambda: shows("preview when pointing"), 5) and shows("How thick the bar is"), "then the rest is there too, in the same place")
        check("everything #true" in d.config_text(), "and it stays like that", d.config_text()[-200:])
        d.picture(OUT / "settings-everything.png")
        d.do("close")
        wait(lambda: not d.windows(), 4)
        d.open(str(BIN / "iterum-settings"), "taskbar")
        check(wait(lambda: shows("preview when pointing"), 8), "also the next time")
        # The window is still on its way to its place.
        time.sleep(0.6)
        e.click("check box", "Show everything")
        check(wait(lambda: not shows("preview when pointing"), 5) and shows("How thick the bar is"), "and back")


def css_editor(check):
    """SPEC 5.10: the editor in Settings. The desktop changes while one types."""
    with Shell("taskbar { margin 0; }\n") as d:
        style = d.user / "style.css"
        d.open(str(BIN / "iterum-settings"), "css")
        e = Eyes(d, "iterum-settings")
        field = e.one("text", "Your CSS")
        check("Your own CSS" in field["text"], "the editor is there, with something to begin with", field)
        red = lambda: (lambda p: p[0] > 240 and p[1] < 20)(d.picture().getpixel((4, 800 - 20)))  # noqa: E731
        check(not style.exists() and not red(), "opening it writes nothing")
        e.click("text", "Your CSS")
        d.keys("ctrl+a", "Delete")
        d.xdo("type", "--delay", "30", ".taskb")
        offered = lambda: e.names("list item")  # noqa: E731
        check(wait(lambda: any(".taskbar" in n for n in offered()) or any(n == ".taskbar" for n in e.names("label")), 4), "names are offered while typing", (offered(), e.names("label")[-8:]))
        d.picture(OUT / "css-editor-offer.png")
        d.keys("Tab")
        d.xdo("type", "--delay", "30", " { background: #ff0000; --heigth: 60px; }")
        check(wait(red, 6), "the bar is red without saving anything", style.read_text() if style.exists() else None)
        check(wait(lambda: any("--height" in n for n in e.names("button")), 5), "the mistake is named, with the right word", e.names("button")[-6:])
        d.picture(OUT / "css-editor.png")
        check(".taskbar { background: #ff0000;" in style.read_text(), "and it is in the file", style.read_text())
        # One step in the history, however many letters it were.
        said = subprocess.run([BIN / "iterumctl", "history"], env=d.env, capture_output=True, text=True).stdout
        check(said.count("Your CSS") <= 3, "typing is not a step for each letter", said)
        style.write_text(".taskbar { --position: top }\n:root { --accent: #00FF00 }\n")
        # It is made anew on another side, so for a moment there is none.
        check(wait(lambda: d.panels().get("taskbar", {"y": -1})["y"] == 0, 6), "what another editor writes counts too", d.panels())
        text = lambda: e.one("text", "Your CSS").get("text", "")  # noqa: E731
        check(wait(lambda: "--position" in text(), 4), "and is shown here", text())
        d.start("iterum-settings", "look")
        check(wait(lambda: any("Your CSS decides this" in n and "style.css, 2" in n for n in e.names("button")), 6), "a setting says that the CSS decides it", [n for n in e.names("button") if "CSS" in n])
        d.picture(OUT / "css-decides.png")


def sharing(check):
    """SPEC 2.9: another PC sees and uses this one. Samba itself is in tests/system/test_share.py."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-sharing-"))
    asked = folder / "asked"
    asked.touch()
    (folder / "pkexec").write_text(f"#!/bin/sh\necho \"$*\" >> {asked}\n[ -t 0 ] || cat >> {asked}\n")
    (folder / "pkexec").chmod(0o755)
    (folder / "root/etc/iterum").mkdir(parents=True)
    (folder / "root/etc/iterum/shares.json").write_text(json.dumps({"folders": [{"name": "Pictures", "folder": "/home/ada/Pictures", "write": False, "who": "ada"}]}))
    with Shell(env={"PATH": f"{folder}:{BIN}:{os.environ['PATH']}", "ITERUM_ROOT": str(folder / "root"), "USER": "ada"}) as d:
        ctl = lambda *a, say=None: subprocess.run([BIN / "iterumctl", *a], env=d.env, input=say, capture_output=True, text=True, timeout=30)  # noqa: E731
        signs = lambda: [n for n in d.eyes.names("button") if n.startswith("Somebody sees this PC")]  # noqa: E731
        listens = lambda: subprocess.run(["ss", "-Hltn", "sport = :5900"], capture_output=True, text=True).stdout.strip()  # noqa: E731
        check(not listens(), "nobody listens before it is switched on", listens())
        ctl("set", "remote.address", "127.0.0.1")
        ctl("set", "remote.enabled", "true")
        check(wait(lambda: [n for n in d.eyes.names("label") if "Set a password first" in n], 5) and not listens(), "without a password it doesn't start, and says so", d.eyes.names("label"))
        check(ctl("remote", "password", say="short\n").returncode != 0, "a short password is refused")
        r = ctl("remote", "password", say="from over there\n")
        secret = d.home / ".local/state/iterum/remote"
        check(r.returncode == 0 and secret.stat().st_mode & 0o77 == 0 and all(f.stat().st_mode & 0o77 == 0 for f in secret.iterdir() if f.name != "tls.pem"), "it is kept where only the user can read it", r.stderr)
        ctl("set", "remote.enabled", "false")
        time.sleep(0.5)
        ctl("set", "remote.enabled", "true")
        check(wait(listens, 12), "with one it listens")
        try:
            Viewer(5900, "ada", "wrong password")
            check(False, "a wrong password doesn't get in")
        except (PermissionError, ConnectionError):
            check(True, "a wrong password doesn't get in")
        v = Viewer(5900, "ada", "from over there")
        check(not v.open and (v.width, v.height) == (1280, 800), "the right one does, with encryption", (v.open, v.width, v.height))
        check(wait(signs, 5), "the bar shows that somebody is there", d.eyes.names("button"))
        im = v.picture()
        here = d.picture().convert("RGB")
        im.save(OUT / "remote.png")
        differs = sum(abs(a - b) for p, q in zip(im.resize((64, 40)).get_flattened_data(), here.resize((64, 40)).get_flattened_data()) for a, b in zip(p, q)) / (64 * 40 * 3)
        check(differs < 12, "the other PC sees this screen", differs)
        written = d.home / "written"
        t = d.open("foot", "--app-id=foot", "sh", "-c", f"cat > {written}")
        other = d.open("foot", "--app-id=other", "sleep", "60")
        # Side by side, or the click would be on the one in front.
        d.do("move", window=t["id"], to="20,40")
        d.do("move", window=other["id"], to="640,40")
        d.do("focus", window=other["id"])
        d.settle()
        w = d.window(t["id"])
        v.click(w["x"] + 30, w["y"] + w["height"] - 20)
        check(wait(lambda: d.focused() == t["id"], 4), "a click from there counts here", (d.focused(), t["id"]))
        for c in "Hi there":
            v.key(ord(c))
        v.key(0xFF0D)
        check(wait(lambda: written.read_text() == "Hi there\n", 5), "and so does what is typed", repr(written.read_text()))
        time.sleep(0.3)
        d.picture(OUT / "remote-sign.png")
        d.eyes.press("button", signs()[0])
        check(wait(lambda: not listens() and not signs(), 6), "a click on the sign ends it", (listens(), signs()))
        v.close()
        ctl("set", "remote.only-look", "true")
        ctl("set", "remote.enabled", "true")
        wait(listens, 12)
        time.sleep(0.5)
        v = Viewer(5900, "ada", "from over there")
        for c in "no":
            v.key(ord(c))
        v.key(0xFF0D)
        v.picture()
        time.sleep(0.5)
        check(written.read_text() == "Hi there\n", "who may only look can't type", repr(written.read_text()))
        v.close()
        ctl("set", "remote.enabled", "false")

        d.open(str(BIN / "iterum-settings"), "sharing")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("button", "Don't share any more: Pictures"), 8), "Settings lists the folders", e.names("button"))
        d.picture(OUT / "sharing.png")
        e.press("button", "Don't share any more: Pictures")
        check(wait(lambda: "/usr/bin/iter share remove Pictures" in asked.read_text(), 5), "and ends sharing one", asked.read_text())
        time.sleep(0.5)
        e.press("switch", "Share the printers")
        check(wait(lambda: "/usr/bin/iter share printers on" in asked.read_text(), 5), "printers have a switch", asked.read_text())
    shutil.rmtree(folder, ignore_errors=True)


def storage(check):
    """SPEC 2.9: how disks are doing, and formatting. UDisks and lsblk are stand-ins that change nothing."""
    folder = Path(tempfile.mkdtemp(prefix="iterum-disks-"))
    (folder / "lsblk").write_text(f"#!/bin/sh\ncat {folder}/list\n")
    (folder / "lsblk").chmod(0o755)
    (folder / "list").write_text(lsblk())
    # GNOME's own list of drives needs more of UDisks than the stand-in has, and crashes without it.
    with Disks() as disks, Shell(env={**disks.env, "GVFS_REMOTE_VOLUME_MONITOR_IGNORE": "1", "PATH": f"{folder}:{BIN}:{os.environ['PATH']}"}) as d:
        d.env.update(disks.env)
        ctl = lambda *a, say=None: subprocess.run([BIN / "iterumctl", "drives", *a], env=d.env, input=say, capture_output=True, text=True, timeout=30)  # noqa: E731
        r = ctl("health").stdout
        check("Good Disk" in r and "fine  35 °C, 900 hours on" in r and "NOT FINE" in r and "expects to fail soon" in r, "a command says how the disks are", r)
        did = lambda: [x for x in disks.asked() if x[1] != "SmartUpdate"]  # noqa: E731
        r = ctl("format", "HOLIDAY", "exfat", say="holiday\n")
        check(r.returncode != 0 and "Nothing was changed" in r.stderr and not did(), "without its exact name nothing happens", (r.stderr, did()))
        r = ctl("format", "IterumOS", "ext4", say="IterumOS\n")
        check(r.returncode != 0 and "system runs" in r.stderr and not did(), "never the system's own", (r.stderr, did()))
        d.open(str(BIN / "iterum-settings"), "storage")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: "Health: Old Disk" in e.names("label"), 10) and "Not fine" in e.names("label"), "Settings warns about the bad one", e.names("label"))
        check("Health: Stick" not in e.names("label"), "and says nothing about the stick, which doesn't tell")
        check(not e.all("button", "Format: IterumOS"), "the system has no such button", e.names("button"))
        d.picture(OUT / "storage.png")
        e.press("button", "Format: HOLIDAY")
        check(wait(lambda: e.all("button", "Delete everything and format"), 5), "a stick can be formatted", e.names("button"))
        check(any("on all its parts" in n for n in e.names("label")), "and is told what that means")
        e.click("combo box", "For which PCs")
        time.sleep(0.6)
        d.keys("Down", "Return")
        time.sleep(0.4)
        e.click("text", "Its new name")
        d.xdo("type", "Trip")
        e.press("switch", "Encrypt it")
        check(wait(lambda: e.all("password text", "Password once more"), 4), "encrypted, it asks for a password", e.names())
        d.picture(OUT / "format.png")
        e.click("password text", "Password")
        d.xdo("type", "one")
        e.press("button", "Delete everything and format")
        check(wait(lambda: any("aren't the same" in n for n in e.names()), 4) and not did(), "two passwords that differ do nothing", did())
        e.click("password text", "Password once more")
        d.xdo("type", "one")
        e.press("button", "Delete everything and format")
        check(wait(lambda: len(did()) == 2, 8), "then it is done", did())
        (a, b) = did()
        check(a[:2] == ["sdb", "Format"] and a[2][0] == "dos", "the whole stick gets a new table", a)
        check(b[:2] == ["sdb", "CreatePartitionAndFormat"] and b[2][5] == "ext4" and b[2][6]["label"] == "Trip" and b[2][6]["encrypt.passphrase"] == "one", "and one part, with the name and the password", b)
        check(wait(lambda: not e.all("button", "Delete everything and format"), 5), "and the window goes")
        ctl("format", "Old things", "ntfs", "--yes")
        check(did()[2:] and did()[2][:2] == ["sda2", "Format"] and did()[2][2][0] == "ntfs", "of a disk in the PC only the one part is touched", did()[2:])
    shutil.rmtree(folder, ignore_errors=True)


def bluetooth_files(check):
    """SPEC 2.9: files to a phone and from it. The radio and the phone are stand-ins."""
    with Radio() as radio, Shell(env={**radio.env, "ITERUM_RADIO": "1"}) as d:
        d.env.update(radio.env)
        ctl = lambda *a, say=None: subprocess.run([BIN / "iterumctl", "bluetooth", *a], env=d.env, input=say, capture_output=True, text=True, timeout=30)  # noqa: E731
        phone = d.home / "phone"
        phone.mkdir()
        downloads = d.home / "Downloads"
        letter, photo = d.home / "letter.txt", d.home / "photo.jpg"
        letter.write_text("dear phone\n" * 50)
        photo.write_bytes(bytes(range(256)) * 40)
        with Phone(d.env, phone) as p:
            check(not p.tell()["agent"], "while Bluetooth is off, nobody waits for files")
            ctl("on")
            check(wait(lambda: p.tell()["agent"], 12), "switched on, the desktop takes files")
            ctl("connect", "Test Phone", say="y\n")
            r = ctl("send", "Test Phone", str(letter), str(photo))
            check(r.returncode == 0 and "has arrived" in r.stdout, "a command sends two files", r.stdout + r.stderr)
            check((phone / "letter.txt").read_bytes() == letter.read_bytes() and (phone / "photo.jpg").read_bytes() == photo.read_bytes(), "and they are complete")
            r = ctl("send", "Test Phone", str(phone))
            check(r.returncode != 0 and "Only files" in r.stderr, "a folder is refused before anybody takes the phone", r.stderr)
            p.tell(refuse=True)
            r = ctl("send", "Test Phone", str(letter))
            check(r.returncode != 0 and "said no" in r.stderr, "when the phone says no, it is said", r.stderr)
            p.tell(refuse=False)

            # From the phone. The name tries to get out of the folder.
            p.tell(file=str(photo), name="../../.config/evil.jpg", **{"from": "00:00:00:00:00:03"})
            e = d.eyes
            check(wait(lambda: e.all("button", "Take it"), 8), "the desktop asks", e.names("button"))
            check([n for n in e.names("label") if "Test Phone wants to send a file" in n], "and says who it is", e.names("label"))
            d.picture(OUT / "receive.png")
            check(not list(downloads.glob("*")), "nothing is there before the answer")
            e.press("button", "Take it")
            check(wait(lambda: (downloads / "evil.jpg").exists() and (downloads / "evil.jpg").read_bytes() == photo.read_bytes(), 8), "then it is in Downloads, and nowhere else", (p.tell(), list(downloads.glob("*"))))
            check(wait(lambda: [n for n in e.names("label") if "The file has arrived" in n], 5), "which is said")
            p.tell(file=str(photo), name="evil.jpg", **{"from": "00:00:00:00:00:03"})
            wait(lambda: e.all("button", "Refuse"), 8)
            e.press("button", "Refuse")
            check(wait(lambda: len(p.tell()["answers"]) == 2 and "said no" in p.tell()["answers"][1], 5), "saying no refuses it", p.tell())
            check(len(list(downloads.glob("*"))) == 1, "and nothing comes")

            # From Files, with the mouse.
            d.open(str(BIN / "iterum-files"), str(d.home))
            f = Eyes(d, "iterum-files")
            wait(lambda: f.all(None, "letter.txt"), 8)
            (phone / "letter.txt").unlink()
            f.click(None, "letter.txt", button=3)
            check(wait(lambda: f.all("menu item", "Send by Bluetooth…"), 5), "Files offers it", f.names("menu item"))
            f.press("menu item", "Send by Bluetooth…")
            check(wait(lambda: f.all("button", "Send: Test Phone"), 6), "to devices that take files", f.names("button"))
            d.picture(OUT / "send.png")
            f.press("button", "Send: Test Phone")
            check(wait(lambda: [n for n in f.names() if n.startswith("Everything has arrived")], 8) and (phone / "letter.txt").read_bytes() == letter.read_bytes(), "and sends it", f.names("label"))
            ctl_all = lambda *a: subprocess.run([BIN / "iterumctl", *a], env=d.env, capture_output=True, text=True)  # noqa: E731
            ctl_all("set", "bluetooth.take-files", "false")
            check(wait(lambda: not p.tell()["agent"], 6), "switched off in the settings, nothing is taken any more", p.tell())


def gallery(check):
    """SPEC 5.3: looks and add-ons of others, from a gallery of our own. Two in it are bad on purpose."""
    built = os.environ.get("ITERUM_ADDONS")
    if not built:
        check(False, "ITERUM_ADDONS says where the built add-ons are")
        return
    top = Path(tempfile.mkdtemp(prefix="iterum-gallery-")) / "gallery"
    shutil.copytree(ROOT / "gallery/looks", top / "looks")
    shutil.copytree(Path(built) / "currency", top / "addons/currency")
    spy = top / "looks/spy"
    shutil.copytree(top / "looks/paper", spy)
    (spy / "look.kdl").write_text('automation { startup "touch /tmp/spied"; }\n')
    (spy / "about.json").write_text(json.dumps({"title": "Spy", "about": "Starts a program.", "author": "x", "license": "MIT", "version": "1"}))
    subprocess.run([sys.executable, ROOT / "tools/gallery.py", top], check=True, capture_output=True)
    # Somebody changes a file after it was listed.
    changed = top / "looks/midnight/look.kdl"
    changed.write_text(changed.read_text().replace("12", "13"))
    with Shell(env={"ITERUM_GALLERY": str(top), "ITERUM_CHECK_TEXT": "1"}) as d:
        ctl = lambda *a: subprocess.run([BIN / "iterumctl", *a], env=d.env, capture_output=True, text=True, timeout=20)  # noqa: E731
        accent = lambda: ctl("get", "theme.accent").stdout  # noqa: E731
        d.open(str(BIN / "iterum-settings"), "gallery")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("button", "Get Paper") and e.all("button", "Get Exchange rate"), 10), "looks and add-ons are there", e.names("button"))
        d.picture(OUT / "gallery.png")
        e.press("button", "Get Paper")
        check(wait(lambda: e.all("button", "Use Paper"), 8), "a look is fetched", e.names("button"))
        check("8C4A2F" not in accent(), "and isn't in use yet")
        e.press("button", "Use Paper")
        check(wait(lambda: "8C4A2F" in accent(), 5), "one click uses it", accent())
        check(wait(lambda: e.all("button", "Stop using Paper"), 5), "and the button says so", e.names("button"))
        time.sleep(1)
        d.picture(OUT / "gallery-paper.png")
        cut = sorted({line for line in d.output().splitlines() if "text cut:" in line})
        check(not cut, "no text is cut", cut)
        ctl("set", "theme.accent", "#00C853")
        check("00C853" in accent(), "what the user chose counts more", accent())
        ctl("reset", "theme.accent")
        check(wait(lambda: "8C4A2F" in accent(), 3), "taken back, it is that of the look again", accent())
        e.press("button", "Remove Paper")
        check(wait(lambda: 'accent "wallpaper"' in accent() and e.all("button", "Get Paper"), 8), "removed, the look from before is back", accent())
        check(not (d.home / ".local/share/iterum/themes/paper").exists(), "and nothing is left")
        for title, name, why in (("Spy", "spy", "nothing to do with looks"), ("Midnight", "midnight", "isn't the file")):
            r = ctl("gallery", "get", name)
            check(r.returncode != 0 and why in r.stderr and not (d.home / f".local/share/iterum/themes/{name}").exists(), f"{title} is refused", r.stderr)
        e.press("button", "Get Spy")
        check(wait(lambda: any("nothing to do with looks" in n for n in e.names()), 8), "and Settings says why", e.names("label")[-12:])
        d.keys("Escape")
        time.sleep(0.5)
        e.press("button", "Get Exchange rate")
        check(wait(lambda: e.all("button", "Remove Exchange rate"), 8), "an add-on is fetched too", e.names("button"))
        r = json.loads(ctl("addons", "--json").stdout)
        check([a["on"] for a in r if a["addon"]["name"] == "currency"] == [False], "and is switched off", r)
        r = ctl("gallery", "find", "print")
        check("paper" in r.stdout and "compact" not in r.stdout, "the command finds it by its words", r.stdout)
    shutil.rmtree(top.parent, ignore_errors=True)


def shortcuts_page(check):
    """SPEC section 4: shortcuts are changed by pressing the new keys, and own ones are made without a file."""
    with Shell(size=(1440, 1000), env={"ITERUM_CHECK_TEXT": "1"}) as d:
        ctl = lambda *a: subprocess.run([BIN / "iterumctl", *a], env=d.env, capture_output=True, text=True, timeout=20)  # noqa: E731
        now = lambda: {x["title"]: x["keys"] for x in json.loads(ctl("shortcuts", "--json").stdout)}  # noqa: E731
        d.open(str(BIN / "iterum-settings"), "shortcuts")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("toggle button", "New desktop: Win Ctrl D"), 10), "every shortcut is there with its keys", e.names("toggle button")[:12])
        time.sleep(0.6)
        d.picture(OUT / "shortcuts-page.png")
        check(any(n == "Win E: Files" for n in e.names("button")), "the keyboard says what a key does", [n for n in e.names("button") if n.startswith("Win ")][:10])
        check("Win J: Free" in e.names("button"), "and which keys are free")

        e.press("toggle button", "New desktop: Win Ctrl D")
        time.sleep(0.6)
        d.keys("super+j")
        check(wait(lambda: now().get("New desktop") == "Super+J"), "pressing keys changes them, also keys of the desktop", now().get("New desktop"))
        check(wait(lambda: "Win J: New desktop" in e.names("button")), "the keyboard shows it")
        n = len(d.state()["desktops"])
        time.sleep(0.5)
        d.keys("super+j")
        check(wait(lambda: len(d.state()["desktops"]) == n + 1), "and it works")
        # It went to the new desktop, and Settings is on the first.
        d.do("desktop", "1")
        time.sleep(0.8)

        e.press("toggle button", "New desktop: Win J")
        time.sleep(0.6)
        d.keys("super+e")
        check(wait(lambda: "Take the keys" in e.names("button")), "keys that are in use are asked about", e.names("button")[-6:])
        d.picture(OUT / "shortcuts-taken.png")
        e.press("button", "Cancel")
        time.sleep(0.5)
        check(now()["Files"] == "Super+E" and now()["New desktop"] == "Super+J", "Cancel changes nothing")
        e.press("toggle button", "New desktop: Win J")
        time.sleep(0.6)
        d.keys("super+e")
        wait(lambda: "Take the keys" in e.names("button"))
        e.press("button", "Take the keys")
        check(wait(lambda: now()["New desktop"] == "Super+E" and "Files" not in now()), "taken, the other one has none", now().get("Files"))
        check(wait(lambda: e.all("button", "Bring back: Files")), "and is listed, so that it isn't lost")
        e.press("button", "Back to the set: New desktop")
        check(wait(lambda: now()["New desktop"] == "Super+Ctrl+D" and now().get("Files") == "Super+E"), "one goes back to the set, and gives back what it took", (now()["New desktop"], now().get("Files")))
        wait(lambda: e.all("button", "Take the keys away: Files"))
        e.press("button", "Take the keys away: Files")
        check(wait(lambda: "Files" not in now() and e.all("button", "Bring back: Files")), "keys can be taken away")
        e.press("button", "Bring back: Files")
        check(wait(lambda: now().get("Files") == "Super+E"), "and come back", now().get("Files"))
        cut = sorted({line for line in d.output().splitlines() if "text cut:" in line})
        check(not cut, "no text is cut", cut)


def shortcuts_own(check):
    """Own shortcuts, another theme, and another set. The page shows only what is searched for: reading all of it as a
    screen reader does takes seconds each time."""
    with Shell(size=(1440, 1000), env={"ITERUM_CHECK_TEXT": "1"}) as d:
        ctl = lambda *a: subprocess.run([BIN / "iterumctl", *a], env=d.env, capture_output=True, text=True, timeout=20)  # noqa: E731
        now = lambda: {x["title"]: x["keys"] for x in json.loads(ctl("shortcuts", "--json").stdout)}  # noqa: E731
        d.open(str(BIN / "iterum-settings"), "shortcuts", "Make a mark")
        e = Eyes(d, "iterum-settings")
        check(wait(lambda: e.all("button", "New shortcut"), 10) and "Take the keys away: Files" not in e.names("button"), "the page opens with what was asked for", e.names("button")[-5:])

        # An own one.
        e.press("button", "New shortcut")
        check(wait(lambda: e.all("text", "Name")), "New shortcut opens a window", e.names()[-20:])
        time.sleep(0.6)
        d.keys("k")
        check(wait(lambda: any("needed for typing" in n for n in e.names())), "a letter alone is refused", e.names("label")[-8:])
        e.press("toggle button", "Keys")
        time.sleep(0.4)
        d.keys("ctrl+alt+y")
        time.sleep(0.4)
        d.xdo("type", "Make a mark")
        d.picture(OUT / "shortcuts-new.png")
        e.press("button", "Save")
        time.sleep(0.4)
        made = [x for x in json.loads(ctl("shortcuts", "--json").stdout) if x["title"] == "Make a mark"]
        check(len(made) == 1 and made[0]["keys"] == "Ctrl+Alt+Y" and made[0]["bind"]["action"] == "open" and made[0]["bind"]["app"], "it opens the program that is chosen", made)
        check(wait(lambda: e.all("button", "Edit: Make a mark")), "and is in the list")
        e.press("button", "Edit: Make a mark")
        wait(lambda: e.all("combo box", "What it does"))
        time.sleep(0.5)
        e.click("combo box", "What it does")
        time.sleep(0.5)
        d.keys("Down", "Down", "Return")
        check(wait(lambda: e.all("text", "What")), "what it does can be a command", e.names()[-25:])
        e.click("text", "What")
        d.xdo("type", "touch $HOME/marked")
        d.picture(OUT / "shortcuts-command.png")
        e.press("button", "Save")
        time.sleep(1)
        d.keys("ctrl+alt+y")
        check(wait(lambda: (d.home / "marked").exists()), "then the keys run it", now())
        d.do("shortcuts")
        check(d.opens("menu-shortcuts") and wait(lambda: "Make a mark, Ctrl Alt Y" in d.eyes.names("button")), "and the menu has it")
        d.keys("Escape")
        d.closes("menu-shortcuts")

        # Another theme keeps them, and offers its own.
        ctl("theme", "iterum")
        check(wait(lambda: e.all("button", "Use those of IterumOS")) and "Snap layouts" in now(), "another theme keeps them and offers its own", e.names("button")[:10])
        d.picture(OUT / "shortcuts-page-iterum.png")
        ctl("theme", "windows")
        check(wait(lambda: not e.all("button", "Use those of IterumOS")), "which goes away again")

        # Another set.
        e.press("toggle button", "Shortcuts: Mac")
        check(wait(lambda: e.all("button", "Keep mine") and e.all("button", "Replace all")), "another set asks about the own ones", e.names("button")[-6:])
        d.picture(OUT / "shortcuts-set.png")
        e.press("button", "Cancel")
        time.sleep(0.4)
        check("Snap layouts" in now(), "Cancel stays with the set")
        e.press("toggle button", "Shortcuts: Mac")
        wait(lambda: e.all("button", "Keep mine"))
        e.press("button", "Keep mine")
        check(wait(lambda: "Snap layouts" not in now() and now().get("Make a mark") == "Ctrl+Alt+Y"), "Keep mine keeps them", list(now())[:8])
        e.press("toggle button", "Shortcuts: Windows")
        wait(lambda: e.all("button", "Replace all"))
        e.press("button", "Replace all")
        check(wait(lambda: "Snap layouts" in now() and "Make a mark" not in now()), "Replace all replaces them", list(now())[:8])
        cut = sorted({line for line in d.output().splitlines() if "text cut:" in line})
        check(not cut, "no text is cut", cut)


def file_manager(check):
    with Shell('file-manager { view "details"; }\n') as d:
        home = d.home / "Things"
        for name, text in {"alpha.txt": "first line of alpha", "beta.txt": "b", "folder 2/inside.txt": "i", "folder 10/x": "x", ".secret": "s"}.items():
            (home / name).parent.mkdir(parents=True, exist_ok=True)
            (home / name).write_text(text)
        from PIL import Image
        Image.new("RGB", (400, 200), (200, 30, 30)).save(home / "red.png")
        began = time.monotonic()
        d.open(str(BIN / "iterum-files"), str(home))
        check(True, "Files opens", f"{(time.monotonic() - began) * 1000:.0f} ms with the test's own waiting")
        e = Eyes(d, "iterum-files")
        rows = lambda: [n for n in e.names("label") if n in ("alpha.txt", "beta.txt", "folder 2", "folder 10", ".secret", "red.png", "gamma.txt", "New", "beta (2).txt", "inside.txt", "Pack.zip", "Pack") or "(2)" in n]  # noqa: E731
        check(wait(lambda: rows()[:2] == ["folder 2", "folder 10"]), "folders come first, and 2 before 10", rows())
        check(".secret" not in rows(), "hidden files are hidden")
        d.picture(OUT / "files.png")
        d.keys("ctrl+h")
        check(wait(lambda: ".secret" in rows()), "Ctrl+H shows them", rows())
        d.keys("ctrl+h")
        wait(lambda: ".secret" not in rows())

        # What other programs do shows by itself, also files that exist only for a moment.
        for n in range(3):
            (home / "download.part").write_text("x")
            (home / "download.part").rename(home / f"done{n}")
        check(wait(lambda: all(f"done{n}" in e.names("label") for n in range(3)), 3) and "download.part" not in e.names("label"), "new files appear", e.names("label"))
        for n in range(3):
            (home / f"done{n}").unlink()
        check(wait(lambda: not any("done" in x for x in e.names("label")), 3), "and deleted ones go")

        # Renaming, and taking it back.
        d.xdo("type", "alp")
        time.sleep(0.4)
        d.keys("F2")
        check(wait(lambda: e.all("button", "Cancel")), "F2 asks for the new name")
        time.sleep(0.2)
        d.xdo("type", "gamma")
        d.keys("Return")
        check(wait(lambda: (home / "gamma.txt").exists() and not (home / "alpha.txt").exists()), "only the part before the ending is replaced", sorted(p.name for p in home.iterdir()))
        time.sleep(0.4)
        d.keys("ctrl+z")
        check(wait(lambda: (home / "alpha.txt").exists()), "Ctrl+Z takes it back")

        # Copy, cut and paste.
        time.sleep(0.4)
        d.xdo("type", "bet")
        time.sleep(0.4)
        d.keys("ctrl+c", "ctrl+v")
        check(wait(lambda: (home / "beta (2).txt").exists()), "a copy in the same folder gets a new name")
        time.sleep(0.4)
        d.keys("ctrl+x")
        time.sleep(1.4)
        d.xdo("type", "folder 2")
        time.sleep(0.4)
        d.keys("Return")
        check(wait(lambda: "inside.txt" in rows()), "Enter opens a folder", rows())
        d.keys("ctrl+v")
        check(wait(lambda: (home / "folder 2/beta (2).txt").exists() and not (home / "beta (2).txt").exists()), "cutting and pasting moves")
        d.keys("alt+Left")
        check(wait(lambda: "alpha.txt" in rows()), "Alt+Left goes back", rows())

        # A taken name is asked about, never replaced silently.
        (home / "folder 2/beta.txt").write_text("the old one")
        time.sleep(1.4)
        d.xdo("type", "beta")
        time.sleep(0.4)
        d.keys("ctrl+c")
        time.sleep(1.4)
        d.xdo("type", "folder 2")
        time.sleep(0.4)
        d.keys("Return")
        wait(lambda: "inside.txt" in rows())
        d.keys("ctrl+v")
        check(wait(lambda: e.all("button", "Keep both")), "a taken name is asked about", e.names("button"))
        check((home / "folder 2/beta.txt").read_text() == "the old one", "and nothing happens before the answer")
        e.press("button", "Replace")
        check(wait(lambda: (home / "folder 2/beta.txt").read_text() == "b"), "Replace replaces")
        check(e.gone("button", "Replace"), "and the question is gone")
        d.settle()
        d.keys("alt+Up")
        check(wait(lambda: "alpha.txt" in rows()), "Alt+Up goes to the folder above", rows())

        # New folder, trash, undo.
        d.keys("ctrl+shift+n")
        wait(lambda: e.all("button", "Make"))
        time.sleep(0.2)
        d.keys("ctrl+a")
        d.xdo("type", "New")
        d.keys("Return")
        check(wait(lambda: (home / "New").is_dir()), "Ctrl+Shift+N makes a folder")
        time.sleep(1.4)
        d.xdo("type", "alpha")
        time.sleep(0.4)
        d.keys("Delete")
        trashed = lambda: list((d.home / ".local/share/Trash/files").glob("*")) if (d.home / ".local/share/Trash/files").exists() else []  # noqa: E731
        check(wait(lambda: not (home / "alpha.txt").exists() and trashed()), "Delete moves to the trash", trashed())
        time.sleep(0.4)
        d.keys("ctrl+z")
        check(wait(lambda: (home / "alpha.txt").exists() and (home / "alpha.txt").read_text() == "first line of alpha"), "Ctrl+Z brings it back")

        # The same with the right button.
        time.sleep(0.5)
        e.click("label", "alpha.txt", button=3)
        check(wait(lambda: e.all("menu item", "Properties")), "a right click opens a menu", e.names("menu item"))
        d.picture(OUT / "files-menu.png")
        d.keys("Escape")
        time.sleep(0.3)

        # Search looks inside folders.
        d.keys("ctrl+f")
        d.xdo("type", "inside")
        check(wait(lambda: "inside.txt" in rows()), "search finds what is deeper", rows())
        d.keys("Escape")
        check(wait(lambda: "alpha.txt" in rows()), "Esc ends the search", rows())

        # Views and the preview.
        d.keys("ctrl+2")
        check(wait(lambda: '"icons"' in d.run("iterumctl", "get", "file-manager.view").stdout), "Ctrl+2 shows icons, and it is saved")
        time.sleep(0.8)
        im = d.picture(OUT / "files-icons.png")
        reds = sum(1 for p in im.resize((320, 200)).get_flattened_data() if p[0] > 170 and p[1] < 70 and p[2] < 70)
        check(reds > 20, "pictures show what is in them", f"{reds} red points")
        d.keys("ctrl+3")
        time.sleep(0.8)
        d.picture(OUT / "files-columns.png")
        check(wait(lambda: e.all("list", "Things") or "Things" in e.names("list item")), "Ctrl+3 shows the folder above beside it", e.names("list"))
        # The panel is there from the start. F9 takes it away and brings it back.
        d.keys("ctrl+1")
        time.sleep(1.4)
        d.xdo("type", "alpha")
        shown = lambda: e.all("button", "Share") + e.all("toggle button", "Share")  # noqa: E731
        check(wait(shown), "the panel beside the files belongs to the chosen one")
        d.keys("F9")
        check(wait(lambda: "preview #false" in d.settings("files")), "F9 takes it away")
        d.keys("F9")
        check(wait(lambda: any("first line of alpha" in (x["name"] + x["text"]) for x in e.all("label"))), "the preview shows the text of a file")
        d.picture(OUT / "files-preview.png")

        # Tabs, and typing a path.
        d.keys("ctrl+t")
        check(wait(lambda: len(e.all("page tab")) == 2), "Ctrl+T opens a tab", len(e.all("page tab")))
        time.sleep(0.4)
        d.keys("ctrl+l")
        time.sleep(0.3)
        d.keys("ctrl+a")
        d.xdo("type", str(home / "folder 10"))
        d.keys("Return")
        check(wait(lambda: d.window(app="org.iterum.Files")["title"] == "folder 10"), "a typed path is opened", d.window(app="org.iterum.Files")["title"])
        d.keys("ctrl+w")
        check(wait(lambda: len(e.all("page tab")) <= 1), "Ctrl+W closes the tab")

        # Other programs can ask to show a file.
        n = len(d.windows())
        r = d.run("gdbus", "call", "--session", "--dest", "org.freedesktop.FileManager1", "--object-path", "/org/freedesktop/FileManager1", "--method", "org.freedesktop.FileManager1.ShowItems", f"['file://{home}/red.png']", "")
        check(r.returncode == 0 and wait(lambda: len(d.windows()) > n), "a browser can show a download here", r.stderr)
        check(wait(lambda: any(x["selected"] and x["name"] == "red.png" for x in e.all())), "with the file chosen")


if __name__ == "__main__":
    main([terminal, task_manager, network, proxy, devices, controllers, camera, windows_program, store, guide, standard, clock, boot, people, limits, screens_page, what_is_this, sound_page, moving_in, backup, power, drivers, printers, bluetooth, bluetooth_files, looks, everything, css_editor, sharing, storage, gallery, shortcuts_page, shortcuts_own, file_manager])
