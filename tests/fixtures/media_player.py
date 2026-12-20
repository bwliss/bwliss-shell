#!/usr/bin/env python3
# SPDX-License-Identifier: LicenseRef-Unknown
"""MPRIS player for the nested KitWM harness's private bus."""

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

ROOT = "org.mpris.MediaPlayer2"
PLAYER = ROOT + ".Player"
PROPS = dbus.PROPERTIES_IFACE
TRACK = dbus.ObjectPath("/fixture/one")


class Player(dbus.service.Object):
    state = "Paused"
    position = dbus.Int64(30_000_000)

    @dbus.service.method(PROPS, in_signature="s", out_signature="a{sv}")
    def GetAll(self, interface):
        if interface == ROOT:
            return {"CanRaise": True, "Identity": "Fixture"}
        return {
            "PlaybackStatus": self.state,
            "Position": self.position,
            "CanControl": True,
            "CanPlay": True,
            "CanPause": True,
            "CanGoNext": True,
            "CanGoPrevious": True,
            "CanSeek": True,
            "Metadata": dbus.Dictionary({
                "mpris:trackid": TRACK,
                "mpris:length": dbus.Int64(120_000_000),
                "xesam:title": "Test track",
                "xesam:artist": ["Fixture"],
            }, signature="sv"),
        }

    @dbus.service.method(PROPS, in_signature="ss", out_signature="v")
    def Get(self, interface, key):
        return self.GetAll(interface)[key]

    @dbus.service.signal(PROPS, signature="sa{sv}as")
    def PropertiesChanged(self, interface, changed, invalid):
        pass

    @dbus.service.method(ROOT)
    def Raise(self):
        print("raise", flush=True)

    @dbus.service.method(PLAYER)
    def PlayPause(self):
        self.state = "Playing" if self.state == "Paused" else "Paused"
        self.PropertiesChanged(PLAYER, {"PlaybackStatus": self.state}, [])
        print("toggle", flush=True)

    @dbus.service.method(PLAYER)
    def Previous(self):
        print("previous", flush=True)

    @dbus.service.method(PLAYER)
    def Next(self):
        print("next", flush=True)

    @dbus.service.method(PLAYER, in_signature="ox")
    def SetPosition(self, track, position):
        assert track == TRACK
        self.position = position
        print("seek", int(position), flush=True)


if __name__ == "__main__":
    DBusGMainLoop(set_as_default=True)
    name = dbus.service.BusName(ROOT + ".fixture", bus=dbus.SessionBus())
    player = Player(name, "/org/mpris/MediaPlayer2")
    GLib.MainLoop().run()
