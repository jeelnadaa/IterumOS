# SPDX-License-Identifier: GPL-3.0-or-later
"""A music player with nothing to play. It writes down what it is asked to do."""
import sys

from gi.repository import Gio, GLib

XML = """<node><interface name="org.mpris.MediaPlayer2.Player"><method name="Pause"/><method name="PlayPause"/><method name="Next"/><method name="Previous"/>
<property name="PlaybackStatus" type="s" access="read"/><property name="Metadata" type="a{sv}" access="read"/></interface></node>"""


def call(_c, _s, _p, _i, method, _args, answer):
    with open(sys.argv[1], "a") as f:
        f.write(method + "\n")
    answer.return_value(None)


def get(_c, _s, _p, _i, name):
    if name == "PlaybackStatus":
        return GLib.Variant("s", "Playing")
    return GLib.Variant("a{sv}", {"xesam:title": GLib.Variant("s", "Again, slower")})


def ready(bus, _name):
    bus.register_object("/org/mpris/MediaPlayer2", Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0], call, get, None)
    bus.emit_signal(None, "/org/mpris/MediaPlayer2", "org.freedesktop.DBus.Properties", "PropertiesChanged", GLib.Variant("(sa{sv}as)", ("org.mpris.MediaPlayer2.Player", {}, [])))
    open(sys.argv[1], "a").close()


Gio.bus_own_name(Gio.BusType.SESSION, "org.mpris.MediaPlayer2.test", Gio.BusNameOwnerFlags.NONE, ready, None, None)
GLib.MainLoop().run()
