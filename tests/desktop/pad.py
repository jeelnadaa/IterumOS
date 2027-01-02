# SPDX-License-Identifier: GPL-3.0-or-later
"""A controller for games that the kernel makes for a test, and the ones that our own part makes."""
import array
import fcntl
import glob
import os
import struct
import threading
import time

CODES = {"South": 0x130, "East": 0x131, "North": 0x133, "West": 0x134}
AXES = {"X": 0, "Y": 1, "Left trigger": 2, "Cross": 16}
EV_SYN, EV_KEY, EV_ABS = 0, 1, 3


def _io(kind, number, size=0):
    """The number of a request, as the kernel's headers make it."""
    return {"none": 0, "write": 1, "read": 2}[kind] << 30 | size << 16 | ord("U") << 8 | number


def _ask(fd, number, size):
    """One of evdev's questions, which fills a buffer."""
    b = array.array("B", bytes(size))
    fcntl.ioctl(fd, 2 << 30 | size << 16 | ord("E") << 8 | number, b)
    return bytes(b)


class Pad:
    """Four buttons, a stick, a lever and a cross."""

    def __init__(self, name, maker=0x1234, product=0x5678):
        self.name, self.ids = name, (3, maker, product, 1)

    def __enter__(self):
        self.fd = os.open("/dev/uinput", os.O_RDWR | os.O_NONBLOCK)
        for bit in (EV_KEY, EV_ABS):
            fcntl.ioctl(self.fd, _io("write", 100, 4), bit)
        for c in CODES.values():
            fcntl.ioctl(self.fd, _io("write", 101, 4), c)
        for name, a in AXES.items():
            least = {"Left trigger": 0, "Cross": -1}.get(name, -32768)
            most = {"Left trigger": 255, "Cross": 1}.get(name, 32767)
            fcntl.ioctl(self.fd, _io("write", 103, 4), a)
            fcntl.ioctl(self.fd, _io("write", 4, 28), struct.pack("Hxxiiiiii", a, 0, least, most, 0, 0, 0))
        fcntl.ioctl(self.fd, _io("write", 3, 92), struct.pack("HHHH80sI", *self.ids, self.name.encode(), 0))
        fcntl.ioctl(self.fd, _io("none", 1))
        end = time.monotonic() + 5
        while not (mine := [p for p in paths() if about(p)[0] == self.name and about(p)[1] == self.ids]):
            assert time.monotonic() < end, "the kernel didn't make the controller"
            time.sleep(0.05)
        self.path = mine[0]
        return self

    def __exit__(self, *_):
        os.close(self.fd)

    def _send(self, *events):
        for kind, code, value in (*events, (EV_SYN, 0, 0)):
            os.write(self.fd, struct.pack("qqHHi", 0, 0, kind, code, value))

    def press(self, name):
        self._send((EV_KEY, CODES[name], 1))
        time.sleep(0.03)
        self._send((EV_KEY, CODES[name], 0))
        time.sleep(0.03)

    def move(self, name, to):
        self._send((EV_ABS, AXES[name], to))

    def taken(self):
        """Whether somebody has it for themselves. Trying to take it says so."""
        fd = os.open(self.path, os.O_RDONLY)
        try:
            fcntl.ioctl(fd, 0x40044590, 1)
            fcntl.ioctl(fd, 0x40044590, 0)
            return False
        except OSError:
            return True
        finally:
            os.close(fd)


def paths():
    return sorted(glob.glob("/dev/input/event*"))


def about(path):
    """Its name, and its numbers: bus, maker, product, version."""
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK)
    except OSError:
        return "", (0, 0, 0, 0)
    try:
        name = _ask(fd, 0x06, 256).split(b"\0")[0].decode()
        ids = struct.unpack("HHHH", _ask(fd, 0x02, 8))
        return name, ids
    except OSError:
        return "", (0, 0, 0, 0)
    finally:
        os.close(fd)


class Other:
    """One of ours, as a game sees it."""

    def __init__(self, path):
        self.path = path

    def __repr__(self):
        return f"{self.path} {about(self.path)}"

    def listen(self):
        return Heard(self.path)


class Heard:
    def __init__(self, path):
        self.fd, self.seen, self.end = os.open(path, os.O_RDONLY | os.O_NONBLOCK), [], False

    def __enter__(self):
        threading.Thread(target=self._read, daemon=True).start()
        return self

    def __exit__(self, *_):
        self.end = True
        time.sleep(0.05)
        os.close(self.fd)

    def _read(self):
        while not self.end:
            try:
                data = os.read(self.fd, 24 * 64)
            except BlockingIOError:
                time.sleep(0.005)
                continue
            except OSError:
                return
            self.seen += [struct.unpack_from("qqHHi", data, i)[2:] for i in range(0, len(data), 24)]

    def keys(self):
        """The buttons that went down, in order."""
        names = {v: k for k, v in CODES.items()}
        return [names.get(c, c) for kind, c, v in self.seen if kind == EV_KEY and v == 1]


def others():
    """Controllers that our own part shows to games."""
    return [Other(p) for p in paths() if about(p)[1] == (6, 0, 0, 0x4954)]
