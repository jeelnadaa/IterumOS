# SPDX-License-Identifier: GPL-3.0-or-later
"""The desktop in a virtual machine, with the same functions as tests/desktop.

Keys and mouse go through virtual USB devices, and pictures come from the
virtual screen, so the whole way from the kernel to the screen is tested.
"""
import json
import shlex
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).parents[1] / "desktop"))
from desktop import Desktop, DesktopError, wait  # noqa: E402
from vm import VM  # noqa: E402

KEYS = {"super": "meta_l", "alt": "alt", "ctrl": "ctrl", "shift": "shift", "Tab": "tab", "Escape": "esc", "Return": "ret", "Left": "left", "Right": "right", "Up": "up",
        "Down": "down", "space": "spc", "Print": "print", "minus": "minus", "equal": "equal", "period": "dot", "comma": "comma", "grave": "grave_accent", "BackSpace": "backspace",
        "Delete": "delete", "Home": "home", "End": "end"}
BUTTONS = {"1": "left", "2": "middle", "3": "right", "4": "wheel-up", "5": "wheel-down"}


class RemoteFile:
    """A file in the machine that can be used like a local one."""

    def __init__(self, vm, path):
        self.vm, self.path = vm, path

    def __truediv__(self, name):
        return RemoteFile(self.vm, f"{self.path}/{name}")

    def __str__(self):
        return self.path

    def exists(self):
        return self.vm.run(f"test -e {shlex.quote(self.path)}", check=False)[0] == 0

    def read_text(self):
        code, text = self.vm.run(f"cat {shlex.quote(self.path)}; echo .", check=False)
        return text[:-1] if code == 0 else ""

    def write_text(self, text):
        import base64
        data = base64.b64encode(text.encode()).decode()
        self.vm.run(f"mkdir -p $(dirname {shlex.quote(self.path)}); echo {data} | base64 -d > {shlex.quote(self.path)}", user=self.vm.user)


class VMDesktop(Desktop):
    def __init__(self, vm, user="live"):
        self.vm, self.size = vm, vm.size
        vm.user = user
        self.programs = []
        self.down = set()
        vm.wait_ready(120)
        self.home = RemoteFile(vm, vm.run(f"getent passwd {user} | cut -d: -f6"))
        self.user = self.home / ".config/iterum"
        found = vm.wait(f"ls /run/user/$(id -u {user})/iterum.wayland-*.sock", 60)
        display = found.split("iterum.")[-1].removesuffix(".sock")
        run = found.rsplit("/", 1)[0]
        # Every command for the user gets the desktop's addresses.
        vm.run(f"mkdir -p {run}/iterum; echo WAYLAND_DISPLAY={display} ITERUM_SOCKET={found} XDG_CURRENT_DESKTOP=Iterum > {run}/iterum/test-env; chown -R {user} {run}/iterum")

    def configure(self, text, name="test.kdl"):
        (self.user / name).write_text(text)
        time.sleep(0.3)

    def reset(self):
        """Back to a fresh desktop: no programs, no settings."""
        self.vm.run("rm -rf ~/.config/iterum/*.kdl; pkill foot; pkill firefox; true", user=self.vm.user, check=False)
        wait(lambda: not self.windows(), 10)
        for _ in range(12):
            if len(self.state()["desktops"]) == 1:
                break
            self.do("close-desktop")
        # The window tests expect the whole screen. The shell has tests of its own.
        self.configure("taskbar { enabled #false; }\n", "no-taskbar.kdl")
        wait(lambda: self.state()["screens"][0]["usable"][3] == self.size[1], 5)

    def output(self):
        return self.vm.run("journalctl -b --no-pager -o cat -t iterum | tail -60", check=False)[1]

    def ask(self, request):
        text = json.dumps(request)
        code, out = self.vm.run(f"iterumctl raw {shlex.quote(text)}", user=self.vm.user, check=False)
        if code:
            raise DesktopError(out)
        return json.loads(out)

    def start(self, *command, env=None):
        extra = " ".join(f"{k}={shlex.quote(v)}" for k, v in (env or {}).items())
        line = " ".join(shlex.quote(str(c)) for c in command)
        self.vm.run(f"nohup setsid env {extra} {line} > /dev/null 2>&1 &", user=self.vm.user)

    def xdo(self, *args):
        """Understands the xdotool commands the tests use, and sends them to the virtual hardware."""
        a = [str(x) for x in args]
        code = lambda k: KEYS.get(k, k.lower())  # noqa: E731
        if a[0] == "key":
            self.vm.keys(*[code(k) for k in a[1].split("+")])
        elif a[0] in ("keydown", "keyup"):
            self.vm.key(code(a[1]), a[0] == "keydown")
        elif a[0] == "mousemove":
            self.vm.move(int(a[1]), int(a[2]))
        elif a[0] in ("mousedown", "mouseup"):
            self.vm.button(BUTTONS[a[1]], a[0] == "mousedown")
        elif a[0] == "click":
            times = int(a[a.index("--repeat") + 1]) if "--repeat" in a else 1
            for _ in range(times):
                self.vm.button(BUTTONS[a[-1]], True)
                self.vm.button(BUTTONS[a[-1]], False)
        elif a[0] == "type":
            self.vm.type(a[-1])
        else:
            raise ValueError(a)
        time.sleep(0.05)

    def picture(self, path=None):
        return self.vm.screenshot(path)

    def close(self):
        pass


def start(iso, **options):
    return VM(iso=iso, memory=options.pop("memory", 2560), **options)
