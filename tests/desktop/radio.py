# SPDX-License-Identifier: GPL-3.0-or-later
"""Stands in for BlueZ in tests: a bus of its own with one radio and three devices nearby.

Real Bluetooth needs hardware. What is tested is what the user sees and what we ask of BlueZ; its
answers follow the documents of BlueZ 5 (doc/org.bluez.*.rst).
"""
import json
import os
import subprocess
import sys

BLUEZ, ADAPTER, DEVICE = "org.bluez", "org.bluez.Adapter1", "org.bluez.Device1"


class Radio:
    def __init__(self):
        self.daemon = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address"], stdout=subprocess.PIPE, text=True)
        self.env = {"DBUS_SYSTEM_BUS_ADDRESS": self.daemon.stdout.readline().strip()}
        self.service = subprocess.Popen([sys.executable, __file__], env={**os.environ, **self.env}, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.service.stdout.readline()

    def asked(self):
        """Everything BlueZ was told so far."""
        self.service.stdin.write("asked\n")
        self.service.stdin.flush()
        return json.loads(self.service.stdout.readline())

    def __enter__(self):
        return self

    def __exit__(self, *_):
        for p in (self.service, self.daemon):
            p.terminate()
            p.wait(5)


def serve():
    from gi.repository import Gio, GLib

    V = GLib.Variant
    log, agent = [], {}
    bus = Gio.DBusConnection.new_for_address_sync(os.environ["DBUS_SYSTEM_BUS_ADDRESS"], Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
    H = "/org/bluez/hci0"
    objects = {H: {ADAPTER: {"Alias": V("s", "test-pc"), "Powered": V("b", False), "Discovering": V("b", False), "Discoverable": V("b", False)}}}

    def device(n, name, icon, **more):
        a = f"00:00:00:00:00:0{n}"
        return f"{H}/dev_{n}", {DEVICE: {"Address": V("s", a), "Alias": V("s", name or a.replace(":", "-")), **({"Name": V("s", name)} if name else {}), "Icon": V("s", icon), "Paired": V("b", False), "Connected": V("b", False), "RSSI": V("n", -50 - n), **more}}

    near = [device(1, "Test Headphones", "audio-headset"), device(2, "Test Keyboard", "input-keyboard"), device(3, "Test Phone", "phone"), device(4, "", "")]

    def change(path, interface, **values):
        objects[path][interface].update(values)
        bus.emit_signal(None, path, "org.freedesktop.DBus.Properties", "PropertiesChanged", V("(sa{sv}as)", (interface, values, [])))

    def later(ms, f):
        GLib.timeout_add(ms, lambda: f() and False)

    def fail(call, name, text="no"):
        call.return_dbus_error(f"org.bluez.Error.{name}", text)

    def ask(method, args, then):
        def done(b, r):
            try:
                b.call_finish(r)
                then(True)
            except GLib.Error:
                then(False)
        bus.call(agent["bus"], agent["path"], "org.bluez.Agent1", method, args, None, Gio.DBusCallFlags.NONE, 30000, None, done)

    def found(path, parts):
        if path not in objects:
            objects[path] = parts
            register(path)
            bus.emit_signal(None, "/", "org.freedesktop.DBus.ObjectManager", "InterfacesAdded", V("(oa{sa{sv}})", (path, parts)))

    def called(_bus, sender, path, interface, method, args, call):
        a = args.unpack()
        log.append([path.split("/")[-1], method, [x for x in a if isinstance(x, (str, int, bool))]])
        name = objects.get(path, {}).get(DEVICE, {}).get("Alias", V("s", "")).unpack()
        if method == "GetManagedObjects":
            call.return_value(V("(a{oa{sa{sv}}})", (objects,)))
        elif method == "Get":
            call.return_value(V("(v)", (objects[path][a[0]][a[1]],)))
        elif method == "Set":
            change(path, a[0], **{a[1]: args.get_child_value(2).get_variant()})
            call.return_value(None)
        elif method == "RegisterAgent":
            agent.update(bus=sender, path=a[0])
            call.return_value(None)
        elif method == "StartDiscovery":
            if not objects[H][ADAPTER]["Powered"].unpack():
                return fail(call, "NotReady")
            change(H, ADAPTER, Discovering=V("b", True))
            later(300, lambda: [found(*d) for d in near])
            call.return_value(None)
        elif method == "StopDiscovery":
            change(H, ADAPTER, Discovering=V("b", False))
            call.return_value(None)
        elif method == "Pair":
            def right(yes=True):
                if not yes:
                    return fail(call, "AuthenticationRejected")
                change(path, DEVICE, Paired=V("b", True))
                call.return_value(None)
            if name == "Test Keyboard":
                # Somebody has to read the number and type it on the keyboard.
                ask("DisplayPasskey", V("(ouq)", (path, 4711, 0)), lambda _: later(5000, right))
            elif name == "Test Phone":
                ask("RequestConfirmation", V("(ou)", (path, 123456)), right)
            else:
                later(300, right)
        elif method in ("Connect", "Disconnect"):
            change(path, DEVICE, Connected=V("b", method == "Connect"))
            if method == "Connect" and "org.bluez.Battery1" not in objects[path]:
                objects[path]["org.bluez.Battery1"] = {"Percentage": V("y", 80)}
            call.return_value(None)
        elif method == "RemoveDevice":
            del objects[a[0]]
            bus.emit_signal(None, "/", "org.freedesktop.DBus.ObjectManager", "InterfacesRemoved", V("(oas)", (a[0], [DEVICE])))
            call.return_value(None)
        else:
            call.return_value(None)

    M = lambda n, i="", o="": f'<method name="{n}">' + "".join(f'<arg type="{t}"/>' for t in i.split()) + "".join(f'<arg type="{t}" direction="out"/>' for t in o.split()) + "</method>"  # noqa: E731
    node = Gio.DBusNodeInfo.new_for_xml("<node>" + "".join(f'<interface name="{n}">{"".join(m)}</interface>' for n, m in {
        "org.freedesktop.DBus.Properties": [M("Get", "s s", "v"), M("Set", "s s v"), M("GetAll", "s", "a{sv}")],
        "org.freedesktop.DBus.ObjectManager": [M("GetManagedObjects", "", "a{oa{sa{sv}}}")],
        ADAPTER: [M("StartDiscovery"), M("StopDiscovery"), M("RemoveDevice", "o")],
        DEVICE: [M("Pair"), M("CancelPairing"), M("Connect"), M("Disconnect")],
        "org.bluez.AgentManager1": [M("RegisterAgent", "o s"), M("RequestDefaultAgent", "o")],
    }.items()) + "</node>")
    known = {i.name: i for i in node.interfaces}

    done = set()

    def register(path):
        if path in done:
            return
        done.add(path)
        for i in ("org.freedesktop.DBus.Properties", ADAPTER if path == H else DEVICE):
            bus.register_object(path, known[i], called, None, None)

    bus.register_object("/", known["org.freedesktop.DBus.ObjectManager"], called, None, None)
    bus.register_object("/org/bluez", known["org.bluez.AgentManager1"], called, None, None)
    register(H)
    Gio.bus_own_name_on_connection(bus, BLUEZ, Gio.BusNameOwnerFlags.NONE, None, None)

    def line(channel, _):
        if not channel.readline():
            loop.quit()
            return False
        print(json.dumps(log), flush=True)
        return True

    loop = GLib.MainLoop()
    GLib.io_add_watch(sys.stdin, GLib.PRIORITY_DEFAULT, GLib.IO_IN | GLib.IO_HUP, line)
    later(150, lambda: print("ready", flush=True))
    loop.run()


if __name__ == "__main__":
    serve()
