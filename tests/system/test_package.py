# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC 3.2: the package `iterum` can be put together, and everything in it finds what it needs.

Run on Arch Linux:  python3 tests/system/test_package.py [FOLDER WITH THE PROGRAMS]
Building the whole image shows the same, but takes many minutes.
"""
import configparser
import re
import shutil
import subprocess
import sys
import tempfile
import xml.dom.minidom
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BIN = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "target/debug").absolute()
failed = []


def check(ok, what, detail=""):
    print(f"{'ok  ' if ok else 'FAIL'} {what}{f'  ({detail})' if detail and not ok else ''}", flush=True)
    if not ok:
        failed.append(what)


def entry(file):
    c = configparser.ConfigParser(interpolation=None, strict=False)
    c.optionxform = str
    c.read_string(file.read_text())
    return c


def main():
    to = Path(tempfile.mkdtemp(prefix="iterum-package-"))
    try:
        r = subprocess.run(["bash", str(ROOT / "packages/install.sh"), str(to), str(BIN)], capture_output=True, text=True)
        check(r.returncode == 0, "the script puts every file in its place", r.stderr[-600:])
        if r.returncode:
            return
        there = lambda p: (to / p.lstrip("/")).exists() or Path(p).exists()  # noqa: E731
        program = lambda p: (to / "usr/bin" / p).exists() or shutil.which(p) if "/" not in p else there(p)  # noqa: E731

        apps = sorted((to / "usr/share/applications").glob("*.desktop"))
        check(len(apps) >= 6, "the programs are in the menu", [a.name for a in apps])
        icons = {p.stem for p in (to / "usr/share/icons").rglob("*.svg")}
        for a in apps:
            e = entry(a)["Desktop Entry"]
            check(program(e["Exec"].split()[0]), f"{a.name} starts something that exists", e["Exec"])
            check(e["Icon"] in icons, f"{a.name} has its picture", e["Icon"])

        # A lock that was left over goes when the PC starts, and only then.
        lock = to / "var/lib/pacman/db.lck"
        lock.parent.mkdir(parents=True)
        lock.touch()
        tidy = lambda *a: subprocess.run(["systemd-tmpfiles", f"--root={to}", *a, "iterum-pacman.conf"], capture_output=True, text=True).stderr  # noqa: E731
        said = tidy("--remove", "--create")
        check(lock.exists(), "while the PC runs a lock of pacman stays", said)
        said = tidy("--remove", "--create", "--boot")
        check(not lock.exists(), "when it starts, one that was left over goes", said)

        units = sorted((to / "usr/lib/systemd/system").glob("*.service"))
        check(units, "there are services")
        for u in units:
            for line in re.findall(r"^Exec\w+=[-+!@:]*(\S+)", u.read_text(), re.M):
                check(program(line), f"{u.name} runs something that exists", line)
        names = {u.name for u in (to / "usr/lib/systemd/system").iterdir()} | {u.name for u in Path("/usr/lib/systemd/system").iterdir()}
        for p in (to / "usr/lib/systemd/system-preset").iterdir():
            wanted = re.findall(r"^(?:enable|disable) (\S+)", p.read_text(), re.M)
            missing = [w for w in wanted if "*" not in w and w not in names]
            # Those of packages that only the image has are checked by the virtual machine.
            print(f"     {p.name}: {len(wanted)} services, not on this PC: {', '.join(missing) or 'none'}")
        for p in (to / "usr/share/dbus-1/services").iterdir():
            check(program(entry(p)["D-BUS Service"]["Exec"].split()[0]), f"{p.name} starts something that exists")
        for p in (to / "usr/share/polkit-1/actions").iterdir():
            doc = xml.dom.minidom.parse(str(p))
            for a in doc.getElementsByTagName("annotate"):
                if a.getAttribute("key").endswith("exec.path"):
                    check(program(a.firstChild.data.rsplit("/", 1)[1]), f"{p.name} allows a program that exists", a.firstChild.data)
        # A program that is missing on the image makes a button that does nothing.
        known = {line for line in (ROOT / "tests/programs.txt").read_text().splitlines() if line and not line.startswith("#")}
        used = set()
        for top in ("core", "shell", "apps", "compositor", "ui"):
            for f in (ROOT / top).rglob("*.rs"):
                used |= set(re.findall(r'Command::new\("([a-z][a-z0-9.+_-]+)"\)', f.read_text().split("#[cfg(test)]")[0]))
        new = sorted(u for u in used if u not in known and not u.startswith("iter"))
        check(not new, "every program the code starts is in tests/programs.txt", new)
        loose = [str(p.relative_to(to)) for p in to.rglob("*") if p.is_file() and p.stat().st_mode & 0o022]
        check(not loose, "nobody else can write to any file", loose[:5])

        # Every package it needs, and every one on the image, exists in the package lists of this day.
        recipe = (ROOT / "packages/iterum/PKGBUILD").read_text()
        needs = re.search(r"^depends=\((.*?)^\)", recipe, re.M | re.S)[1].split()
        lines = (ROOT / "image/profile/packages.x86_64").read_text().splitlines()
        image = [n for line in lines if (n := line.split("#")[0].strip()) and n != "iterum"]
        r = subprocess.run(["pacman", "--sync", "--print", "--print-format", "%n", *needs, *image], capture_output=True, text=True)
        check(r.returncode == 0, f"all {len(needs) + len(image)} packages of the system exist", r.stderr[-500:])
    finally:
        shutil.rmtree(to, ignore_errors=True)


main()
print(f"{len(failed)} failed" if failed else "All passed.")
sys.exit(bool(failed))
