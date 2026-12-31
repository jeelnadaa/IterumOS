# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 3.1: the programs that come with IterumOS, used with keys and mouse.

Run on Linux:  python3 tests/desktop/test_apps.py [NAME OF ONE GROUP]
"""
import gzip
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from desktop import BIN, main, wait  # noqa: E402
from eyes import Eyes  # noqa: E402
from test_shell import Shell  # noqa: E402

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
    main([terminal, task_manager, store, standard, file_manager])
