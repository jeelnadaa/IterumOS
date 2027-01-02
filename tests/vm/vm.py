# SPDX-License-Identifier: GPL-3.0-or-later
"""Runs IterumOS in a QEMU virtual machine and controls it like a person would.

Keys and mouse go through virtual hardware, and pictures come from the virtual
screen, so a test sees what a user sees.

Commands inside the machine run through a small helper service. It is handed
over by the virtual firmware as a systemd credential, so the tested image is
exactly the one users get: nothing for testing is built into it.
"""
import base64
import json
import os
import shutil
import socket
import subprocess
import tempfile
import time
from pathlib import Path

from PIL import Image

AGENT = """[Unit]
Description=Test helper, only present when a test adds it
DefaultDependencies=no
After=systemd-udevd.service systemd-remount-fs.service
IgnoreOnIsolate=yes
# It is also started before the disk is there, where there is no bash. With the usual limit of five
# tries it would sometimes have given up before the system began.
StartLimitIntervalSec=0
[Service]
ExecStart=/bin/bash -c 'until [ -e /dev/virtio-ports/iterum.test ]; do sleep 0.1; done; exec 3<>/dev/virtio-ports/iterum.test; while true; do echo __READY__ >&3; exec bash --norc --noprofile <&3 >&3 2>&3; done'
Restart=always
RestartSec=0.2
"""
OVMF = Path("/usr/share/edk2/x64")
KEYS = {" ": "spc", "\n": "ret", "-": "minus", "=": "equal", ".": "dot", ",": "comma", "/": "slash",
        ";": "semicolon", "'": "apostrophe", "`": "grave_accent", "[": "bracket_left", "]": "bracket_right", "\\": "backslash"}
SHIFTED = dict(zip('!@#$%^&*()_+{}|:"<>?~', "1234567890-=[]\\;',./`"))


class VMError(Exception):
    pass


class VM:
    def __init__(self, iso=None, disk=None, uefi=True, memory=2048, cpus=4, units=None, picture=None,
                 size=(1280, 800), share=None, extra=(), firmware_vars=None, wrap=(), secure=False):
        self.dir = Path(tempfile.mkdtemp(prefix="iterum-vm-"))
        self.size = size
        self.started = time.monotonic()
        # A firmware that checks signatures needs a place that programs can't reach (SMM).
        machine = ["q35,smm=on", "-global", "driver=cfi.pflash01,property=secure,value=on"] if secure else ["q35"]
        args = ["qemu-system-x86_64", "-machine", *machine, "-enable-kvm", "-cpu", "host", "-smp", str(cpus),
                "-m", str(memory), "-display", "none", "-no-reboot",
                "-device", f"virtio-vga,xres={size[0]},yres={size[1]}",
                "-device", "qemu-xhci", "-device", "usb-kbd", "-device", "usb-tablet",
                "-nic", "user,model=virtio-net-pci",
                "-device", "virtio-rng-pci",
                "-qmp", f"unix:{self.dir}/qmp,server=on,wait=off",
                "-serial", f"file:{self.dir}/serial.log",
                "-device", "virtio-serial", "-chardev", f"socket,id=agent,path={self.dir}/agent,server=on,wait=off",
                "-device", "virtserialport,chardev=agent,name=iterum.test"]
        if uefi:
            self.vars = Path(firmware_vars) if firmware_vars else self.dir / "vars.fd"
            if not self.vars.exists():
                shutil.copy(OVMF / "OVMF_VARS.4m.fd", self.vars)
            args += ["-drive", f"if=pflash,format=raw,readonly=on,file={OVMF}/OVMF_CODE{'.secboot' if secure else ''}.4m.fd",
                     "-drive", f"if=pflash,format=raw,file={self.vars}"]
        if iso:
            # A stick that is there is meant to be used, also when a system is installed already.
            args += ["-drive", f"file={iso},format=raw,if=none,id=cd,media=cdrom,readonly=on",
                     "-device", "ide-cd,drive=cd,bootindex=0"]
        for i, d in enumerate(disk if isinstance(disk, (list, tuple)) else [disk] if disk else []):
            args += ["-drive", f"file={d},if=none,id=disk{i},discard=unmap,cache=unsafe",
                     "-device", f"virtio-blk-pci,drive=disk{i},bootindex={1 if i == 0 else 10 + i},serial=disk{i}"]
        if share:
            args += ["-virtfs", f"local,path={share},mount_tag=share,security_model=none,readonly=on"]
        units = {"iterum-test.service": AGENT, **(units or {})}
        wants = " ".join(units)
        creds = {f"systemd.extra-unit.{name}": text for name, text in units.items()}
        creds["systemd.unit-dropin.sysinit.target"] = f"[Unit]\nWants={wants}\n"
        for name, text in creds.items():
            args += ["-smbios", f"type=11,value=io.systemd.credential.binary:{name}={base64.b64encode(text.encode()).decode()}"]
        self.errors = open(self.dir / "qemu.log", "w")
        self.process = subprocess.Popen([*wrap, *args, *extra], stdout=self.errors, stderr=subprocess.STDOUT, cwd=self.dir)
        self.qmp_socket = self._connect("qmp")
        self.qmp_file = self.qmp_socket.makefile("rw")
        try:
            self.qmp_file.readline()
        except OSError:
            # It ended at once, and its own words say why.
            raise VMError("QEMU stopped: " + (self.dir / "qemu.log").read_text()[-2000:]) from None
        self.qmp("qmp_capabilities")
        self.agent = self._connect("agent")
        self.buffer = b""
        self.agent_ready = False
        self.picture = picture  # where the screen is saved when a test ends with an error

    def _connect(self, name):
        end = time.monotonic() + 15
        while time.monotonic() < end:
            s = socket.socket(socket.AF_UNIX)
            try:
                s.connect(str(self.dir / name))
                return s
            except OSError:
                s.close()
                if self.process.poll() is not None:
                    raise VMError("QEMU stopped: " + (self.dir / "qemu.log").read_text()[-2000:])
                time.sleep(0.05)
        raise VMError(f"QEMU's {name} connection did not open")

    # -- machine control
    def qmp(self, command, **arguments):
        try:
            self.qmp_file.write(json.dumps({"execute": command, "arguments": arguments}) + "\n")
            self.qmp_file.flush()
        except OSError:
            raise VMError("the virtual machine stopped") from None
        while True:
            line = self.qmp_file.readline()
            if not line:
                raise VMError("the virtual machine stopped")
            answer = json.loads(line)
            if "error" in answer:
                raise VMError(f"{command}: {answer['error']['desc']}")
            if "return" in answer:
                return answer["return"]

    def plug_in(self, file, name="stick"):
        """A USB stick whose content is a file on the computer that runs the test."""
        self.qmp("blockdev-add", **{"node-name": name, "driver": "raw", "file": {"driver": "file", "filename": str(Path(file).resolve())}})
        self.qmp("device_add", driver="usb-storage", drive=name, id=f"usb-{name}", removable=True, serial=f"IT-{name}")

    def pull_out(self, name="stick"):
        self.qmp("device_del", id=f"usb-{name}")
        # The machine tells later that it let go, and only then the file is free.
        for _ in range(50):
            try:
                return self.qmp("blockdev-del", **{"node-name": name})
            except VMError:
                time.sleep(0.1)
        raise VMError(f"{name} is still in use")

    def screenshot(self, path=None):
        target = Path(path) if path else self.dir / "screen.png"
        target.parent.mkdir(parents=True, exist_ok=True)
        self.qmp("screendump", filename=str(target.resolve()), format="png")
        with Image.open(target) as im:
            return im.convert("RGB")

    def keys(self, *names, hold=0.03):
        """Presses keys together, such as keys("meta_l", "e")."""
        for down, order in ((True, names), (False, names[::-1])):
            for n in order:
                self.qmp("input-send-event", events=[{"type": "key", "data": {"down": down, "key": {"type": "qcode", "data": n}}}])
                time.sleep(hold / max(1, len(names)))

    def key(self, name, down):
        self.qmp("input-send-event", events=[{"type": "key", "data": {"down": down, "key": {"type": "qcode", "data": name}}}])

    def type(self, text, delay=0.02):
        for c in text:
            shift = c.isupper() or c in SHIFTED
            c = SHIFTED.get(c, c.lower())
            code = KEYS.get(c, c)
            self.keys(*(["shift"] if shift else []), code, hold=0.01)
            time.sleep(delay)

    def move(self, x, y):
        """Moves the pointer to a place on the screen, in pixels."""
        self.qmp("input-send-event", events=[
            {"type": "abs", "data": {"axis": a, "value": round(v * 0x7FFF / (s - 1))}}
            for a, v, s in (("x", x, self.size[0]), ("y", y, self.size[1]))])
        time.sleep(0.03)

    def button(self, name="left", down=True):
        self.qmp("input-send-event", events=[{"type": "btn", "data": {"button": name, "down": down}}])
        time.sleep(0.03)

    def click(self, x, y, button="left", times=1):
        self.move(x, y)
        for _ in range(times):
            self.button(button, True)
            self.button(button, False)

    def drag(self, start, end, steps=12):
        self.move(*start)
        self.button("left", True)
        for i in range(1, steps + 1):
            self.move(*(round(a + (b - a) * i / steps) for a, b in zip(start, end)))
        self.button("left", False)

    # -- commands inside
    def _read_until(self, mark, timeout):
        end = time.monotonic() + timeout
        while mark not in self.buffer:
            left = end - time.monotonic()
            if left <= 0:
                raise VMError(f"no answer after {timeout} s. Last output: {self.buffer[-600:]!r}")
            self.agent.settimeout(min(left, 1))
            try:
                data = self.agent.recv(65536)
            except TimeoutError:
                if self.process.poll() is not None:
                    raise VMError("the virtual machine stopped") from None
                continue
            if not data:
                raise VMError("the virtual machine stopped")
            self.buffer += data
        before, _, self.buffer = self.buffer.partition(mark)
        return before

    def wait_ready(self, timeout=90):
        if not self.agent_ready:
            self._read_until(b"__READY__\n", timeout)
            self.agent_ready = True

    def wait_started(self, timeout=90):
        """Waits until the disks are there and services run. The helper itself answers long before."""
        self.wait_ready(timeout)
        self.wait("systemctl is-active -q basic.target && systemctl is-active -q local-fs.target", timeout)

    def run(self, command, timeout=30, check=True, user=None):
        """Runs a shell command as root, or as a user, and returns its output."""
        self.wait_ready()
        if user:
            quoted = base64.b64encode(command.encode()).decode()
            command = (f'u=$(id -u {user}); setpriv --reuid $u --regid $(id -g {user}) --init-groups env -i HOME=$(getent passwd {user} | cut -d: -f6) '
                       f'USER={user} LOGNAME={user} PATH=/usr/bin SHELL=/bin/bash LANG=en_US.UTF-8 XDG_RUNTIME_DIR=/run/user/$u DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$u/bus '
                       f'$(cat /run/user/$u/iterum/test-env 2>/dev/null) bash -c "$(echo {quoted} | base64 -d)"')
        mark = f"__END_{time.monotonic_ns()}__"
        script = base64.b64encode(command.encode()).decode()
        self.agent.settimeout(10)
        self.agent.sendall(f"(eval \"$(echo {script} | base64 -d)\") < /dev/null 2>&1; echo {mark}$?\n".encode())
        output = self._read_until(mark.encode(), timeout).decode(errors="replace")
        code = int(self._read_until(b"\n", 5))
        if check and code:
            raise VMError(f"`{command[:300]}` failed with {code}: {output[-1500:]}")
        return output.strip() if check else (code, output.strip())

    def wait(self, command, timeout=60, user=None, every=0.25):
        """Waits until a command succeeds and returns its output."""
        end = time.monotonic() + timeout
        while True:
            code, output = self.run(command, check=False, user=user)
            if code == 0:
                return output
            if time.monotonic() > end:
                raise VMError(f"`{command}` did not succeed in {timeout} s: {output[-800:]}")
            time.sleep(every)

    def wait_stopped(self, timeout=60):
        self.process.wait(timeout)

    def close(self, keep=False):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(10)
            except subprocess.TimeoutExpired:
                self.process.kill()
        self.errors.close()
        for s in (self.agent, self.qmp_socket):
            s.close()
        if not keep:
            shutil.rmtree(self.dir, ignore_errors=True)

    def __enter__(self):
        return self

    def __exit__(self, kind, *_):
        if kind and self.picture and self.process.poll() is None:
            try:
                self.screenshot(self.picture)
            except (VMError, OSError):
                pass  # the machine is gone, and the first error is the one to report
        self.close(keep=bool(os.environ.get("KEEP_VM")))


def near(im, color, tolerance=10):
    """How many pixels are close to a colour."""
    bands = im.split()
    from PIL import ImageChops
    masks = [b.point(lambda v, c=c: 255 if abs(v - c) <= tolerance else 0) for b, c in zip(bands, color)]
    both = ImageChops.multiply(ImageChops.multiply(masks[0], masks[1]), masks[2])
    return both.histogram()[255]


class Checks:
    """Collects results so one failure doesn't hide the others."""

    def __init__(self, name):
        self.name, self.failed, self.count = name, 0, 0

    def __call__(self, ok, what, detail=""):
        self.count += 1
        self.failed += not ok
        print(f"[{self.name}] {'ok  ' if ok else 'FAIL'} {what}{f'  ({detail})' if detail != '' else ''}", flush=True)
        return ok

    def finish(self):
        print(f"[{self.name}] {self.count - self.failed} of {self.count} passed", flush=True)
        return self.failed == 0
