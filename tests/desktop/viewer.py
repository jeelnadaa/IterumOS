# SPDX-License-Identifier: GPL-3.0-or-later
"""The other PC: a small program for VNC, with encryption and a password, as in the documents of RFB 3.8 and VeNCrypt."""
import socket
import ssl
import struct


class Viewer:
    def __init__(self, port, user, password, host="127.0.0.1"):
        self.s = socket.create_connection((host, port), timeout=10)
        assert self._read(12).startswith(b"RFB 003.008"), "another version of VNC"
        self.s.sendall(b"RFB 003.008\n")
        kinds = self._read(self._read(1)[0])
        # 1 would be nobody asks for anything.
        self.open = 1 in kinds
        assert 19 in kinds, f"no VeNCrypt, only {list(kinds)}"
        self.s.sendall(b"\x13")
        assert self._read(2) == b"\x00\x02"
        self.s.sendall(b"\x00\x02")
        assert self._read(1) == b"\x00"
        n = self._read(1)[0]
        ways = struct.unpack(f">{n}I", self._read(4 * n))
        # With a certificate of its own, as every PC at home has.
        assert 262 in ways, f"no encryption with a password, only {ways}"
        self.s.sendall(struct.pack(">I", 262))
        assert self._read(1) == b"\x01"
        c = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        c.check_hostname, c.verify_mode = False, ssl.CERT_NONE
        self.s = c.wrap_socket(self.s)
        u, p = user.encode(), password.encode()
        self.s.sendall(struct.pack(">II", len(u), len(p)) + u + p)
        if struct.unpack(">I", self._read(4))[0]:
            raise PermissionError("the password isn't right")
        self.s.sendall(b"\x01")
        self.width, self.height = struct.unpack(">HH", self._read(4))
        self._read(16)
        self.name = self._read(struct.unpack(">I", self._read(4))[0]).decode()
        # Four bytes for a point: blue, green, red, nothing. And no packing.
        self.s.sendall(struct.pack(">BxxxBBBBHHHBBBxxx", 0, 32, 24, 0, 1, 255, 255, 255, 16, 8, 0))
        self.s.sendall(struct.pack(">BxHi", 2, 1, 0))

    def _read(self, n):
        b = b""
        while len(b) < n:
            more = self.s.recv(n - len(b))
            if not more:
                raise ConnectionError("the other side closed the connection")
            b += more
        return b

    def picture(self):
        """The whole screen, as a picture of Pillow."""
        from PIL import Image
        im, seen = Image.new("RGB", (self.width, self.height)), 0
        self.s.sendall(struct.pack(">BBHHHH", 3, 0, 0, 0, self.width, self.height))
        while seen < self.width * self.height:
            kind = self._read(1)[0]
            if kind == 2:
                continue
            if kind == 3:
                self._read(3)
                self._read(struct.unpack(">I", self._read(4))[0])
                continue
            assert kind == 0, kind
            self._read(1)
            for _ in range(struct.unpack(">H", self._read(2))[0]):
                x, y, w, h, way = struct.unpack(">HHHHi", self._read(12))
                assert way == 0, way
                im.paste(Image.frombytes("RGB", (w, h), self._read(w * h * 4), "raw", "BGRX"), (x, y))
                seen += w * h
        return im

    def point(self, x, y, buttons=0):
        self.s.sendall(struct.pack(">BBHH", 5, buttons, x, y))

    def click(self, x, y):
        for b in (0, 1, 0):
            self.point(x, y, b)

    def key(self, sym):
        # A capital letter is Shift and the letter, as from a real keyboard.
        shift = [0xFFE1] if 0x41 <= sym <= 0x5A else []
        for down, order in ((1, [*shift, sym]), (0, [sym, *shift])):
            for k in order:
                self.s.sendall(struct.pack(">BBxxI", 4, down, k))

    def close(self):
        self.s.close()
