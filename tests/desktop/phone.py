# SPDX-License-Identifier: GPL-3.0-or-later
"""Stands in for obexd, the part of BlueZ that sends and takes files. It follows BlueZ's doc/org.bluez.obex.*.rst.

It takes what is sent to it into a folder, and sends a file when the test says so.
"""
import json
import os
import subprocess
import sys

NAME, TOP = "org.bluez.obex", "/org/bluez/obex"


class Phone:
    """On the session bus of a desktop."""

    def __init__(self, env, folder):
        self.service = subprocess.Popen([sys.executable, __file__, str(folder)], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.service.stdout.readline()

    def tell(self, **what):
        self.service.stdin.write(json.dumps(what) + "\n")
        self.service.stdin.flush()
        return json.loads(self.service.stdout.readline())

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.service.terminate()
        self.service.wait(5)


def serve(folder):
    from gi.repository import Gio, GLib

    V = GLib.Variant
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    agent, transfers, sessions, answers = {}, {}, {}, []
    refuse = [False]
    counter = [0]

    def new():
        counter[0] += 1
        return counter[0]

    def change(path, **values):
        transfers[path].update(values)
        bus.emit_signal(None, path, "org.freedesktop.DBus.Properties", "PropertiesChanged", V("(sa{sv}as)", ("org.bluez.obex.Transfer1", values, [])))

    def carry(path, source, to, then=None):
        """Copies in four steps, so that it can be watched."""
        data = open(source, "rb").read()
        step = [0]

        def go():
            if path not in transfers:
                return False
            step[0] += 1
            change(path, Status=V("s", "active"), Transferred=V("t", len(data) * step[0] // 4))
            if step[0] < 4:
                return True
            with open(to, "wb") as f:
                f.write(data)
            change(path, Status=V("s", "complete"))
            # BlueZ takes it away at once.
            transfers.pop(path)
            if then:
                then()
            return False

        GLib.timeout_add(150, go)

    def called(_bus, sender, path, interface, method, args, call):
        a = args.unpack()
        if method == "CreateSession":
            s = f"{TOP}/client/session{new()}"
            sessions[s] = a[0]
            register(s, ["org.bluez.obex.ObjectPush1", "org.freedesktop.DBus.Properties"])
            call.return_value(V("(o)", (s,)))
        elif method == "SendFile":
            t = f"{path}/transfer{new()}"
            size = os.path.getsize(a[0])
            transfers[t] = {"Status": V("s", "queued"), "Name": V("s", os.path.basename(a[0])), "Size": V("t", size), "Transferred": V("t", 0), "Session": V("o", path)}
            register(t, ["org.bluez.obex.Transfer1", "org.freedesktop.DBus.Properties"])
            call.return_value(V("(oa{sv})", (t, transfers[t])))
            if refuse[0]:
                GLib.timeout_add(200, lambda: change(t, Status=V("s", "error")) and False)
            else:
                carry(t, a[0], os.path.join(folder, os.path.basename(a[0])))
        elif method == "GetAll":
            if path not in transfers:
                return call.return_dbus_error("org.freedesktop.DBus.Error.UnknownObject", "gone")
            call.return_value(V("(a{sv})", (transfers[path],)))
        elif method == "Get":
            call.return_value(V("(v)", (V("s", sessions[path]),)))
        elif method == "RegisterAgent":
            agent.update(bus=sender, path=a[0])
            call.return_value(None)
        elif method == "UnregisterAgent":
            agent.clear()
            call.return_value(None)
        else:
            call.return_value(None)

    M = lambda n, i="", o="": f'<method name="{n}">' + "".join(f'<arg type="{t}"/>' for t in i.split()) + "".join(f'<arg type="{t}" direction="out"/>' for t in o.split()) + "</method>"  # noqa: E731
    node = Gio.DBusNodeInfo.new_for_xml("<node>" + "".join(f'<interface name="{n}">{"".join(m)}</interface>' for n, m in {
        "org.freedesktop.DBus.Properties": [M("Get", "s s", "v"), M("GetAll", "s", "a{sv}")],
        "org.bluez.obex.Client1": [M("CreateSession", "s a{sv}", "o"), M("RemoveSession", "o")],
        "org.bluez.obex.AgentManager1": [M("RegisterAgent", "o"), M("UnregisterAgent", "o")],
        "org.bluez.obex.ObjectPush1": [M("SendFile", "s", "o a{sv}")],
        "org.bluez.obex.Transfer1": [M("Cancel")],
    }.items()) + "</node>")
    known = {i.name: i for i in node.interfaces}

    def register(path, which):
        for i in which:
            bus.register_object(path, known[i], called, None, None)

    register(TOP, ["org.bluez.obex.Client1", "org.bluez.obex.AgentManager1"])
    Gio.bus_own_name_on_connection(bus, NAME, Gio.BusNameOwnerFlags.NONE, None, None)

    def offer(q):
        """A device wants to send a file."""
        s = f"{TOP}/server/session{new()}"
        t = f"{s}/transfer{new()}"
        sessions[s] = q["from"]
        transfers[t] = {"Status": V("s", "queued"), "Name": V("s", q["name"]), "Size": V("t", os.path.getsize(q["file"])), "Session": V("o", s)}
        register(s, ["org.freedesktop.DBus.Properties"])
        register(t, ["org.bluez.obex.Transfer1", "org.freedesktop.DBus.Properties"])

        def answered(b, r):
            try:
                answers.append(b.call_finish(r).unpack()[0])
                carry(t, q["file"], answers[-1])
            except GLib.Error as e:
                answers.append(e.message)

        bus.call(agent["bus"], agent["path"], "org.bluez.obex.Agent1", "AuthorizePush", V("(o)", (t,)), None, Gio.DBusCallFlags.NONE, 60000, None, answered)

    def line(channel, _):
        text = channel.readline()
        if not text:
            loop.quit()
            return False
        q = json.loads(text)
        if "file" in q:
            offer(q)
        if "refuse" in q:
            refuse[0] = q["refuse"]
        print(json.dumps({"agent": bool(agent), "answers": answers}), flush=True)
        return True

    loop = GLib.MainLoop()
    GLib.io_add_watch(sys.stdin, GLib.PRIORITY_DEFAULT, GLib.IO_IN | GLib.IO_HUP, line)
    GLib.timeout_add(150, lambda: print("ready", flush=True) or False)
    loop.run()


if __name__ == "__main__":
    serve(sys.argv[1])
