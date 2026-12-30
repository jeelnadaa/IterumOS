# SPDX-License-Identifier: GPL-3.0-or-later
"""Runs a program on a virtual screen and uses it the way a screen reader does."""
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def inside_session():
    """Starts this script again with a virtual screen and a message bus."""
    if os.environ.get("ITERUM_UI_TEST"):
        return
    home = Path(tempfile.mkdtemp(prefix="iterum-ui-"))
    for d in ("run", ".config/iterum", ".local/share/iterum", ".local/state"):
        (home / d).mkdir(parents=True)
    (home / "run").chmod(0o700)
    (home / ".local/share/iterum/themes").symlink_to(ROOT / "themes")
    env = {k: v for k, v in os.environ.items() if k in ("PATH", "CARGO_TARGET_DIR", "LANG")}
    env.update(HOME=str(home), XDG_RUNTIME_DIR=str(home / "run"), GDK_BACKEND="x11", GSK_RENDERER="cairo", LANG="C.UTF-8",
               ITERUM_UI_TEST="1", NO_AT_BRIDGE="0", GSETTINGS_BACKEND="memory")
    setup = ("/usr/lib/at-spi-bus-launcher --launch-immediately >/dev/null 2>&1 & sleep 0.4; "
             "gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus --method org.freedesktop.DBus.Properties.Set "
             "org.a11y.Status IsEnabled '<true>' >/dev/null; exec \"$@\"")
    # Several tests can run at once, so each looks for a number nobody uses.
    # (Xvfb's own search needs a folder that is read-only in WSL.)
    for number in range(100 + os.getpid() % 500, 1000):
        server = subprocess.Popen(["Xvfb", f":{number}", "-screen", "0", "1280x900x24", "-nolisten", "tcp"], stderr=subprocess.DEVNULL)
        env["DISPLAY"] = f":{number}"
        ready = lambda: server.poll() is not None or subprocess.run(["xdotool", "getdisplaygeometry"], env=env, capture_output=True).returncode == 0  # noqa: E731,B023
        if wait(ready) and server.poll() is None:
            break
    quiet = open(home / "session.log", "w")
    try:
        code = subprocess.run(["dbus-run-session", "--", "bash", "-c", setup, "x", sys.executable, *sys.argv], env=env, stderr=quiet).returncode
        if code:
            print("\n".join(line for line in (home / "session.log").read_text().splitlines() if "portal" not in line and "Registry" not in line and line)[-2500:], file=sys.stderr)
    finally:
        server.terminate()
        server.wait()
    shutil.rmtree(home, ignore_errors=True)
    sys.exit(code)


def wait(what, timeout=8.0, every=0.05):
    end = time.monotonic() + timeout
    while True:
        value = what()
        if value or time.monotonic() > end:
            return value
        time.sleep(every)


class Program:
    def __init__(self, *command):
        import gi
        gi.require_version("Atspi", "2.0")
        from gi.repository import Atspi
        self.atspi = Atspi
        self.errors = open(Path(os.environ["HOME"]) / "stderr", "w+")
        self.started = time.monotonic()
        self.process = subprocess.Popen(command, stderr=self.errors)
        self.root = wait(self._find)
        if not self.root:
            raise SystemExit(f"{command[0]} doesn't appear to screen readers.\n{self.log()}")

    def log(self):
        self.errors.flush()
        self.errors.seek(0)
        return self.errors.read()

    def _find(self):
        desktop = self.atspi.get_desktop(0)
        for i in range(desktop.get_child_count()):
            app = desktop.get_child_at_index(i)
            try:
                if app and app.get_process_id() == self.process.pid and app.get_child_count():
                    return app
            except Exception:
                pass
        return None

    def all(self, role=None, name=None, showing=True):
        found = []

        def walk(node):
            try:
                states = node.get_state_set()
                if showing and not states.contains(self.atspi.StateType.SHOWING) and node.get_role_name() != "application":
                    return
                if (role is None or node.get_role_name() == role) and (name is None or node.get_name() == name):
                    found.append(node)
                for i in range(node.get_child_count()):
                    child = node.get_child_at_index(i)
                    if child:
                        walk(child)
            except Exception:
                pass
        walk(self.root)
        return found

    def one(self, role, name, timeout=5.0):
        hit = wait(lambda: self.all(role, name), timeout)
        if not hit:
            near = sorted({f"{n.get_role_name()}: {n.get_name()}" for n in self.all() if n.get_name() and (name.split()[0].lower() in n.get_name().lower() or role == n.get_role_name())})
            raise AssertionError(f"no {role} called {name!r}. On screen: {near[:80]}")
        return hit[0]

    def press(self, role, name):
        self.atspi.Action.do_action(self.one(role, name), 0)

    def get(self, role, name):
        return self.atspi.Value.get_current_value(self.one(role, name))

    def set(self, role, name, value):
        self.atspi.Value.set_current_value(self.one(role, name), value)

    def checked(self, role, name):
        return self.one(role, name).get_state_set().contains(self.atspi.StateType.CHECKED)

    def text(self, role, name):
        return self.atspi.Text.get_text(self.one(role, name), 0, -1)

    def click(self, role, name, times=1):
        """Clicks with the mouse."""
        box = self.atspi.Component.get_extents(self.one(role, name), self.atspi.CoordType.WINDOW)
        window = subprocess.run(["xdotool", "search", "--onlyvisible", "--pid", str(self.process.pid)], capture_output=True, text=True).stdout.split()
        xdo("mousemove", "--window", window[-1], str(box.x + box.width // 2), str(box.y + box.height // 2), "click", "--repeat", str(times), "1")

    def close(self):
        self.process.terminate()
        self.process.wait(5)


def xdo(*args):
    subprocess.run(["xdotool", *args], check=True)
    time.sleep(0.15)


def picture(path):
    subprocess.run(["import", "-window", "root", str(path)] if shutil.which("import") else
                   ["ffmpeg", "-loglevel", "error", "-y", "-f", "x11grab", "-video_size", "1280x900", "-i", os.environ["DISPLAY"], "-frames:v", "1", str(path)], check=True)
