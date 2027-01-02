# SPDX-License-Identifier: GPL-3.0-or-later
"""A real sound system of its own, with devices that exist only in software.

It uses the same programs as the OS (PipeWire, WirePlumber) in a private folder,
so it never touches the sound of the PC it runs on.
"""
import json
import os
import subprocess
import tempfile
import time
from pathlib import Path


class SoundServer:
    def __init__(self, env=None):
        self.folder = tempfile.TemporaryDirectory(prefix="iterum-sound-")
        d = self.folder.name
        self.env = {**(env or os.environ), "XDG_STATE_HOME": f"{d}/state", "LC_ALL": "C.UTF-8"}
        if env is None:
            self.env["XDG_RUNTIME_DIR"] = d
        for k in ("PULSE_SERVER", "PIPEWIRE_REMOTE", "PIPEWIRE_RUNTIME_DIR", "PULSE_RUNTIME_PATH"):
            self.env.pop(k, None)
        self.programs, self.modules = [], {}

    def __enter__(self):
        bus = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address"], env=self.env, stdout=subprocess.PIPE, text=True) if "DBUS_SESSION_BUS_ADDRESS" not in self.env or self.env["XDG_RUNTIME_DIR"] == self.folder.name else None
        if bus:
            self.programs.append(bus)
            self.env["DBUS_SESSION_BUS_ADDRESS"] = bus.stdout.readline().strip()
        try:
            self.start()
        except Exception:
            self.__exit__()
            raise
        return self

    def start(self):
        begin = lambda p: self.programs.append(subprocess.Popen([p], env=self.env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))  # noqa: E731
        ok = lambda *c: subprocess.run(c, env=self.env, capture_output=True, timeout=10).returncode == 0  # noqa: E731
        begin("pipewire")
        self.until(lambda: ok("pw-cli", "info", "0"), "PipeWire")
        begin("wireplumber")

        def pulse():
            # It ends when it comes too early. In the OS systemd starts it again.
            if self.programs[-1].args != ["pipewire-pulse"] or self.programs[-1].poll() is not None:
                begin("pipewire-pulse")
            return ok("pactl", "info")
        self.until(pulse, "the sound server")
        # Only WirePlumber can say which device is the standard one, and it comes a moment later.
        says = lambda: subprocess.run(["pw-metadata", "-n", "default"], env=self.env, capture_output=True, text=True, timeout=10).stdout  # noqa: E731
        self.until(lambda: "Found" in says(), "WirePlumber")

    def __exit__(self, *_):
        for p in reversed(self.programs):
            p.terminate()
            try:
                p.wait(5)
            except subprocess.TimeoutExpired:
                p.kill()
        # A service that a program started may have mounted a folder in there, which can't be deleted.
        for line in Path("/proc/self/mounts").read_text().splitlines():
            if self.folder.name in line:
                subprocess.run(["umount", "-l", line.split()[1]], stderr=subprocess.DEVNULL)
        self.folder.cleanup()

    @staticmethod
    def until(ready, what, timeout=15):
        end = time.monotonic() + timeout
        while not ready():
            if time.monotonic() > end:
                raise RuntimeError(f"{what} did not start")
            time.sleep(0.05)

    def pactl(self, *args):
        return subprocess.run(["pactl", *args], env=self.env, capture_output=True, text=True, check=True).stdout.strip()

    def plug_in(self, name, label, microphone=False):
        kind = ["media.class=Audio/Source/Virtual", "channel_map=mono"] if microphone else []
        self.modules[name] = self.pactl("load-module", "module-null-sink", f"sink_name={name}", f"sink_properties='device.description=\"{label}\"'", *kind)
        # The answer comes before the device does.
        there = lambda: name in self.pactl("list", "short", "sources" if microphone else "sinks").split()  # noqa: E731
        self.until(there, f"the device {name}")

    def unplug(self, name):
        self.pactl("unload-module", self.modules.pop(name))

    def program(self, name, record=False, args=()):
        """A program that plays silence, or records, until it is ended."""
        p = subprocess.Popen(["pacat", "--record" if record else "--playback", f"--client-name={name}", *args], env=self.env,
                             stdin=None if record else open("/dev/zero", "rb"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.programs.append(p)
        return p

    def loudness(self, device, seconds=0.6):
        """How loud a device plays, left and right, measured from what it really puts out."""
        r = subprocess.Popen(["parec", f"--device={device}.monitor", "--format=s16le", "--channels=2", "--rate=48000"], env=self.env, stdout=subprocess.PIPE)
        data = r.stdout.read(int(48000 * 4 * seconds))
        r.kill()
        r.wait()
        v = memoryview(data[: len(data) // 4 * 4]).cast("h")
        return max(map(abs, v[0::2]), default=0), max(map(abs, v[1::2]), default=0)

    def json(self, *what):
        return json.loads(self.pactl("--format=json", *what))
