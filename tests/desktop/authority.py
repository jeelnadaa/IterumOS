# SPDX-License-Identifier: GPL-3.0-or-later
"""Stands in for polkit in tests: a bus of its own, the part that asks, and the part that checks the password.

What is tested, our window and what it sends, is real. The messages are those of polkit 128. The real
polkit is used in the virtual machine.
"""
import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

BUS = "org.freedesktop.PolicyKit1"


class Authority:
    PASSWORD = "right horse"

    def __init__(self):
        self.folder = Path(tempfile.mkdtemp(prefix="iterum-authority-"))
        self.daemon = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address"], stdout=subprocess.PIPE, text=True)
        self.address = self.daemon.stdout.readline().strip()
        self.env = {**os.environ, "DBUS_SYSTEM_BUS_ADDRESS": self.address}
        self.asker = subprocess.Popen([sys.executable, __file__], env=self.env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.checked = []
        self.server = socket.socket(socket.AF_UNIX)
        self.server.bind(str(self.folder / "helper"))
        self.server.listen()
        threading.Thread(target=self._check, daemon=True).start()
        # What the desktop needs to come here.
        self.shell = {"DBUS_SYSTEM_BUS_ADDRESS": self.address, "ITERUM_POLKIT_SOCKET": str(self.folder / "helper"), "XDG_SESSION_ID": "7", "USER": "root"}

    def _check(self):
        while True:
            try:
                c, _ = self.server.accept()
            except OSError:
                return
            threading.Thread(target=self._one, args=(c,), daemon=True).start()

    def _one(self, c):
        f = c.makefile("rw")
        user, cookie = f.readline().strip(), f.readline().strip()
        f.write("PAM_PROMPT_ECHO_OFF Password: \n")
        f.flush()
        typed = f.readline()
        if typed:
            right = typed == self.PASSWORD + "\n"
            self.checked.append((user, cookie, right))
            f.write("SUCCESS\n" if right else "FAILURE\n")
            f.flush()
        c.close()

    def _line(self, **what):
        self.asker.stdin.write(json.dumps(what) + "\n")
        self.asker.stdin.flush()
        return json.loads(self.asker.stdout.readline())

    def agent(self):
        """The session that wants to hear questions, once it has said so."""
        return self._line(do="agent")["agent"]

    def ask(self, cookie, message, **details):
        self._line(do="ask", cookie=cookie, message=message, details=details)

    def cancel(self, cookie):
        self._line(do="cancel", cookie=cookie)

    def answer(self, cookie):
        """None while it is open, "yes", or the name of the error."""
        return self._line(do="answer", cookie=cookie)["answer"]

    def stranger(self):
        """Another program puts the same question. It must be refused."""
        return self._line(do="stranger")["answer"]

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.server.close()
        for p in (self.asker, self.daemon):
            p.terminate()
            p.wait(5)


def serve():
    from gi.repository import Gio, GLib

    agents, answers = [], {}
    bus = Gio.DBusConnection.new_for_address_sync(os.environ["DBUS_SYSTEM_BUS_ADDRESS"], Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
    node = Gio.DBusNodeInfo.new_for_xml(f'<node><interface name="{BUS}.Authority"><method name="RegisterAuthenticationAgent"><arg type="(sa{{sv}})"/><arg type="s"/><arg type="s"/></method></interface></node>')

    def called(_bus, sender, _path, _interface, _method, args, call):
        (kind, about), _words, path = args.unpack()
        agents.append({"bus": sender, "path": path, "kind": kind, **about})
        call.return_value(None)

    bus.register_object("/org/freedesktop/PolicyKit1/Authority", node.interfaces[0], called, None, None)
    Gio.bus_own_name_on_connection(bus, BUS, Gio.BusNameOwnerFlags.NONE, None, None)

    def question(of, cookie, message, details, done):
        a = agents[-1]
        who = [("unix-user", {"uid": GLib.Variant("u", 0)})]
        of.call(a["bus"], a["path"], f"{BUS}.AuthenticationAgent", "BeginAuthentication", GLib.Variant("(sssa{ss}sa(sa{sv}))", ("org.test", message, "", details, cookie, who)), None, Gio.DBusCallFlags.NONE, 60000, None, done)

    def result(source, r):
        try:
            source.call_finish(r)
            return "yes"
        except GLib.Error as e:
            return Gio.DBusError.get_remote_error(e) or e.message

    def line(channel, _):
        text = channel.readline()
        if not text:
            loop.quit()
            return False
        d = json.loads(text)
        out = {}
        if d["do"] == "agent":
            out = {"agent": agents[-1] if agents else None}
        elif d["do"] == "ask":
            question(bus, d["cookie"], d["message"], d["details"], lambda s, r, c=d["cookie"]: answers.__setitem__(c, result(s, r)))
        elif d["do"] == "cancel":
            a = agents[-1]
            bus.call(a["bus"], a["path"], f"{BUS}.AuthenticationAgent", "CancelAuthentication", GLib.Variant("(s)", (d["cookie"],)), None, Gio.DBusCallFlags.NONE, 5000, None, None)
        elif d["do"] == "answer":
            out = {"answer": answers.get(d["cookie"])}
        elif d["do"] == "stranger":
            other = Gio.DBusConnection.new_for_address_sync(os.environ["DBUS_SYSTEM_BUS_ADDRESS"], Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
            question(other, "stranger", "Give me your password", {}, lambda s, r: print(json.dumps({"answer": result(s, r)}), flush=True))
            return True
        print(json.dumps(out), flush=True)
        return True

    loop = GLib.MainLoop()
    GLib.io_add_watch(sys.stdin, GLib.PRIORITY_DEFAULT, GLib.IO_IN | GLib.IO_HUP, line)
    loop.run()


if __name__ == "__main__":
    serve()
