# SPDX-License-Identifier: GPL-3.0-or-later
"""Stands in for UDisks in tests: a good disk, one that fails soon, and a stick. It writes down what it is asked to do
and changes nothing. The real UDisks, with a real stick, is in tests/vm/test_desktop.py.
"""
import json
import os
import subprocess
import sys

NAME, TOP = "org.freedesktop.UDisks2", "/org/freedesktop/UDisks2"
GB = 1_000_000_000


class Disks:
    def __init__(self):
        self.daemon = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address"], stdout=subprocess.PIPE, text=True)
        self.env = {"DBUS_SYSTEM_BUS_ADDRESS": self.daemon.stdout.readline().strip()}
        self.service = subprocess.Popen([sys.executable, __file__], env={**os.environ, **self.env}, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.service.stdout.readline()

    def asked(self):
        self.service.stdin.write("asked\n")
        self.service.stdin.flush()
        return json.loads(self.service.stdout.readline())

    def __enter__(self):
        return self

    def __exit__(self, *_):
        for p in (self.service, self.daemon):
            p.terminate()
            p.wait(5)


def lsblk():
    """What lsblk says about the same disks."""
    def one(name, size, **more):
        return {"name": name, "path": f"/dev/{name}", "size": size, "label": None, "fstype": None, "mountpoints": [None], "fsavail": None, "rm": False, "hotplug": False, "tran": None, "model": None, "parttypename": None, "type": "part", "pkname": None, **more}
    return json.dumps({"blockdevices": [
        one("sda", 500 * GB, type="disk", model="Good Disk", tran="sata"),
        one("sda1", 400 * GB, pkname="sda", fstype="btrfs", mountpoints=["/"], fsavail=300 * GB),
        one("sda2", 100 * GB, pkname="sda", fstype="ntfs", label="Old things"),
        one("sdb", 32 * GB, type="disk", model="Stick", tran="usb", rm=True),
        one("sdb1", 32 * GB, pkname="sdb", fstype="vfat", label="HOLIDAY", rm=True),
    ]})


def serve():
    from gi.repository import Gio, GLib

    V = GLib.Variant
    bus = Gio.DBusConnection.new_for_address_sync(os.environ["DBUS_SYSTEM_BUS_ADDRESS"], Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
    B, D = f"{NAME}.Block", f"{NAME}.Drive"
    block = lambda dev, drive: {"Device": V("ay", dev.encode() + b"\0"), "Drive": V("o", f"{TOP}/drives/{drive}")}  # noqa: E731
    ata = lambda bad: {"SmartUpdated": V("t", 1), "SmartFailing": V("b", bad), "SmartNumBadSectors": V("x", 7 if bad else 0), "SmartTemperature": V("d", 308.15), "SmartPowerOnSeconds": V("t", 3600 * 900)}  # noqa: E731
    b = f"{TOP}/block_devices"
    things = {
        f"{b}/sda": {B: block("/dev/sda", "good"), f"{NAME}.PartitionTable": {}},
        f"{b}/sda2": {B: block("/dev/sda2", "good"), f"{NAME}.Partition": {}},
        f"{b}/sdb": {B: block("/dev/sdb", "stick"), f"{NAME}.PartitionTable": {}},
        f"{b}/sdb1": {B: block("/dev/sdb1", "stick"), f"{NAME}.Partition": {}},
        f"{b}/sdc": {B: block("/dev/sdc", "bad")},
        f"{TOP}/drives/good": {D: {"Vendor": V("s", ""), "Model": V("s", "Good Disk")}, f"{D}.Ata": ata(False)},
        f"{TOP}/drives/bad": {D: {"Vendor": V("s", ""), "Model": V("s", "Old Disk")}, f"{D}.Ata": ata(True)},
        f"{TOP}/drives/stick": {D: {"Vendor": V("s", ""), "Model": V("s", "Stick")}},
    }
    log = []

    def called(_bus, _sender, path, _interface, method, args, call):
        if method == "GetManagedObjects":
            return call.return_value(V("(a{oa{sa{sv}}})", (things,)))
        log.append([path.split("/")[-1], method, args.unpack()])
        call.return_value(V("(o)", (f"{b}/new",)) if method == "CreatePartitionAndFormat" else None)

    M = lambda n, i="", o="": f'<method name="{n}">' + "".join(f'<arg type="{t}"/>' for t in i.split()) + "".join(f'<arg type="{t}" direction="out"/>' for t in o.split()) + "</method>"  # noqa: E731
    node = Gio.DBusNodeInfo.new_for_xml("<node>" + "".join(f'<interface name="{n}">{"".join(m)}</interface>' for n, m in {
        "org.freedesktop.DBus.ObjectManager": [M("GetManagedObjects", "", "a{oa{sa{sv}}}")],
        B: [M("Format", "s a{sv}")],
        f"{NAME}.PartitionTable": [M("CreatePartitionAndFormat", "t t s s a{sv} s a{sv}", "o")],
        f"{D}.Ata": [M("SmartUpdate", "a{sv}")],
    }.items()) + "</node>")
    known = {i.name: i for i in node.interfaces}
    bus.register_object(TOP, known["org.freedesktop.DBus.ObjectManager"], called, None, None)
    for path, parts in things.items():
        for i in parts:
            if i in known:
                bus.register_object(path, known[i], called, None, None)
    Gio.bus_own_name_on_connection(bus, NAME, Gio.BusNameOwnerFlags.NONE, None, None)

    def line(channel, _):
        if not channel.readline():
            loop.quit()
            return False
        print(json.dumps(log), flush=True)
        return True

    loop = GLib.MainLoop()
    GLib.io_add_watch(sys.stdin, GLib.PRIORITY_DEFAULT, GLib.IO_IN | GLib.IO_HUP, line)
    GLib.timeout_add(150, lambda: print("ready", flush=True) or False)
    loop.run()


if __name__ == "__main__":
    serve()
