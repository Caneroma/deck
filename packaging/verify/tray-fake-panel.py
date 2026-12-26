#!/usr/bin/env python3
"""A pretended tray for the icon check, which drives the running app.

It owns org.kde.StatusNotifierWatcher and org.freedesktop.Notifications on the
session bus named by DBUS_SESSION_BUS_ADDRESS, starts the app, reads the icon
and its menu the way KDE reads it (see Importer), clicks in the menu, takes the
tray away and brings it back, and checks each time whether a window is on the
screen.

The app starts with no device. The pretended devices come and go while it runs:
the count in FAKE_DEVICES is read again by the app at every look (debug builds).

Run only inside the container made by run-tray-check.sh, with dbus-run-session.
Requires python3-dbus-next (Debian 12), xdotool and wmctrl.
"""

import asyncio
import os
import subprocess
import sys
import time

from dbus_next import BusType, Message, MessageType, Variant
from dbus_next.aio import MessageBus
from dbus_next.constants import PropertyAccess
from dbus_next.service import ServiceInterface, dbus_property, method, signal

APP = "/check/deck-desktop"
DATA = "/tmp/data"
FAKE_DEVICES = "/tmp/fake-devices"
RUN = [APP, "--dev", "--data-dir", DATA, "--bind", "127.0.0.1:47831"]
APP_NAME = "io.github.caneroma.DrawerDeck"
WATCHER = "org.kde.StatusNotifierWatcher"
MENU = "com.canonical.dbusmenu"
ROOT = 0

failures = []
MATCHED = set()


def check(what, ok, detail=""):
    print(f"{'ok  ' if ok else 'FAIL'} {what}" + (f"  [{detail}]" if detail else ""), flush=True)
    if not ok:
        failures.append(what)


class Watcher(ServiceInterface):
    def __init__(self):
        super().__init__(WATCHER)
        self.items = []

    @method()
    def RegisterStatusNotifierItem(self, service: "s"):
        self.items.append(service)

    @dbus_property(access=PropertyAccess.READ)
    def IsStatusNotifierHostRegistered(self) -> "b":
        return True

    @dbus_property(access=PropertyAccess.READ)
    def RegisteredStatusNotifierItems(self) -> "as":
        return self.items

    @signal()
    def StatusNotifierHostRegistered(self):
        pass


class Notifications(ServiceInterface):
    def __init__(self):
        super().__init__("org.freedesktop.Notifications")
        self.shown = []

    @method()
    def Notify(self, app: "s", replaces: "u", icon: "s", summary: "s", body: "s",
               actions: "as", hints: "a{sv}", timeout: "i") -> "u":
        self.shown.append((app, summary, body))
        return len(self.shown)


async def panel():
    """A tray as a panel that has just started: a connection of its own."""
    bus = await MessageBus(bus_type=BusType.SESSION).connect()
    watcher = Watcher()
    bus.export("/StatusNotifierWatcher", watcher)
    await bus.request_name(WATCHER)
    return bus, watcher


async def until(test, seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if test():
            return True
        await asyncio.sleep(0.1)
    return bool(test())


def windows():
    found = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^DrawerDeck$"],
                           capture_output=True, text=True)
    return len(found.stdout.split())


async def call(bus, destination, path, interface, member, signature="", body=()):
    reply = await asyncio.wait_for(bus.call(Message(
        destination=destination, path=path, interface=interface, member=member,
        signature=signature, body=list(body))), 5)
    if reply.message_type == MessageType.ERROR:
        raise RuntimeError(f"{member}: {reply.error_name} {reply.body}")
    return reply.body


async def properties(bus, item, path, interface):
    (values,) = await call(bus, item, path, "org.freedesktop.DBus.Properties", "GetAll",
                           "s", [interface])
    return {name: value.value for name, value in values.items()}


class Importer:
    """What KDE's importer keeps of the menu (plasma-workspace libdbusmenuqt/dbusmenuimporter.cpp): an action for each
    row id, made once with its children-display; one level per GetLayout; a list's rows fetched when it is opened the
    first time, and after that only when LayoutUpdated names its id. An action whose id is gone is removed with its
    list. The menu is never asked for as a whole."""

    def __init__(self, bus, item):
        self.bus = bus
        self.item = item
        self.pending = []
        self.actions = {ROOT: {"label": "", "enabled": True, "submenu": True, "children": [], "fetched": False}}

    async def start(self):
        if id(self.bus) not in MATCHED:
            MATCHED.add(id(self.bus))
            await call(self.bus, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
                       "AddMatch", "s", [f"type='signal',interface='{MENU}',member='LayoutUpdated'"])
            self.bus.add_message_handler(self._heard)
        await self.layout(ROOT)

    def _heard(self, message):
        if message.message_type == MessageType.SIGNAL and message.member == "LayoutUpdated" \
                and message.interface == MENU:
            self.pending.append(message.body[1])
        return None

    async def drain(self):
        """Handles the LayoutUpdated signals heard since the last look: each for a parent KDE knows."""
        parents, self.pending = self.pending, []
        for parent in parents:
            if parent in self.actions:
                await self.layout(parent)

    async def layout(self, parent):
        _, (_, _, children) = await call(self.bus, self.item, "/MenuBar", MENU, "GetLayout", "iias",
                                         [parent, 1, []])
        kept = []
        for child in children:
            number, values, _below = child.value
            values = {name: value.value for name, value in values.items()}
            # a list row has its room after the words on the bus (menu.rs bus_label): compared without it
            label = "line" if values.get("type") == "separator" else values.get("label", "").rstrip("\u2003")
            enabled = values.get("enabled", True)
            if number in self.actions:
                # known: the words follow the menu, its kind was set when the action was made
                self.actions[number]["label"] = label
                self.actions[number]["enabled"] = enabled
            else:
                self.actions[number] = {"label": label, "enabled": enabled,
                                        "submenu": values.get("children-display") == "submenu",
                                        "children": [], "fetched": False}
            kept.append(number)
        for number in self.actions[parent]["children"]:
            if number not in kept:
                self.remove(number)
        self.actions[parent]["children"] = kept
        self.actions[parent]["fetched"] = True

    def remove(self, number):
        action = self.actions.pop(number, None)
        for child in (action or {}).get("children", []):
            self.remove(child)

    def shown(self, parent=ROOT):
        """The rows the user sees under parent now, as (id, label)."""
        return [(n, self.actions[n]["label"]) for n in self.actions[parent]["children"]]

    def submenu(self, number):
        return self.actions[number]["submenu"]

    async def open(self, number):
        """The user opens a row: a list is fetched the first time; a row that is not a list shows nothing."""
        action = self.actions.get(number)
        if action is None or not action["submenu"]:
            return []
        if not action["fetched"]:
            await self.layout(number)
        return self.shown(number)


async def settle(imp, test, seconds=10):
    """Handles what the app announces until `test` holds, or the time is out."""
    end = time.monotonic() + seconds
    while True:
        await imp.drain()
        if test():
            return True
        if time.monotonic() > end:
            return False
        await asyncio.sleep(0.1)


def set_fake_devices(count):
    with open(FAKE_DEVICES, "w") as file:
        file.write(str(count))


def names_of(rows):
    return [label for _, label in rows if label not in ("line", "Devices ...")]


async def click_id(bus, item, number):
    await call(bus, item, "/MenuBar", MENU, "Event", "isvu",
               [number, "clicked", Variant("i", 0), 0])


async def click_root(imp, bus, item, words):
    number = next(n for n, label in imp.shown(ROOT) if label == words)
    await click_id(bus, item, number)


def close_window():
    subprocess.run(["wmctrl", "-c", "DrawerDeck"], check=True)


async def main():
    client = await MessageBus(bus_type=BusType.SESSION).connect()
    messages = await MessageBus(bus_type=BusType.SESSION).connect()
    told = Notifications()
    messages.export("/org/freedesktop/Notifications", told)
    await messages.request_name("org.freedesktop.Notifications")
    tray, watcher = await panel()
    log = open("/tmp/app.log", "w")

    # Debug builds pretend devices: the count is read from FAKE_DEVICES at every look. The app starts with none.
    set_fake_devices(0)
    app = subprocess.Popen(RUN + ["--minimized"], stdout=log, stderr=log,
                           env={**os.environ, "OPEN_DECK_DEVICES_FAKE_FILE": FAKE_DEVICES})
    check("a start with the PC registers the icon", await until(lambda: watcher.items, 15))
    item = watcher.items[0]
    await asyncio.sleep(2)
    check("and shows no window", windows() == 0 and app.poll() is None)

    icon = await properties(client, item, "/StatusNotifierItem", "org.kde.StatusNotifierItem")
    sizes = [(width, height) for width, height, data in icon["IconPixmap"]
             if len(data) == width * height * 4]
    check("the icon has pictures from 22 to 64 px", sizes == [(n, n) for n in (22, 24, 32, 48, 64)], sizes)
    check("its tooltip is DrawerDeck", icon["ToolTip"][2] == "DrawerDeck", icon["ToolTip"][2])
    check("a click activates it and its menu is apart",
          icon["ItemIsMenu"] is False and icon["Menu"] == "/MenuBar")
    imp = Importer(client, item)
    await imp.start()
    check("with no device the menu is a plain count, a line, Open and Quit",
          [label for _, label in imp.shown(ROOT)] == ["No device connected", "line", "Open DrawerDeck", "Quit"],
          imp.shown(ROOT))
    check("and the count is not a list", not imp.submenu(imp.shown(ROOT)[0][0]))

    set_fake_devices(1)
    check("one device: the count becomes a list",
          await settle(imp, lambda: imp.shown(ROOT)[0][1] == "1 device connected"), imp.shown(ROOT))
    count = imp.shown(ROOT)[0][0]
    check("the list is opened and shows the device, a line and Devices ...",
          names_of(await imp.open(count)) == ["Fake device 1"]
          and [label for _, label in await imp.open(count)] == ["Fake device 1", "line", "Devices ..."],
          imp.shown(count))
    device_one = (await imp.open(count))[0][0]
    check("a device opens one entry, Disconnect",
          [label for _, label in await imp.open(device_one)] == ["Disconnect"])

    await click_id(client, item, (await imp.open(count))[2][0])
    check("Devices ... opens the window", await until(lambda: windows() == 1, 10))
    await asyncio.sleep(1.5)
    close_window()
    await until(lambda: windows() == 0, 5)

    set_fake_devices(2)
    check("two devices: the opened list shows both",
          await settle(imp, lambda: names_of(imp.shown(count)) == ["Fake device 1", "Fake device 2"]),
          imp.shown(count))
    device_two = imp.shown(count)[1][0]
    await imp.open(device_two)
    await click_id(client, item, (await imp.open(device_two))[0][0])
    await asyncio.sleep(1)
    check("Disconnect on the second device leaves the app running", app.poll() is None)

    set_fake_devices(1)
    check("one leaves: the opened list shows the one that is left",
          await settle(imp, lambda: names_of(imp.shown(count)) == ["Fake device 1"]), imp.shown(count))

    set_fake_devices(0)
    check("none again: the count is plain",
          await settle(imp, lambda: imp.shown(ROOT)[0][1] == "No device connected"), imp.shown(ROOT))
    check("and not a list", not imp.submenu(imp.shown(ROOT)[0][0]))

    set_fake_devices(1)
    check("one again: the list comes back with the device",
          await settle(imp, lambda: imp.shown(ROOT)[0][1] == "1 device connected"), imp.shown(ROOT))
    count = imp.shown(ROOT)[0][0]
    check("and shows it when opened", names_of(await imp.open(count)) == ["Fake device 1"],
          imp.shown(count))
    await imp.open(imp.shown(count)[0][0])
    check("and the app runs", app.poll() is None)

    await click_root(imp, client, item, "Open DrawerDeck")
    check("Open DrawerDeck opens the window", await until(lambda: windows() == 1, 10))
    await asyncio.sleep(1.5)
    close_window()
    check("the X takes the window away", await until(lambda: windows() == 0, 5))
    check("and the app goes on", app.poll() is None)
    check("the system says once that it still runs",
          await until(lambda: told.shown, 5)
          and told.shown[0][1:] == ("DrawerDeck is still running", "You find it beside the clock."),
          told.shown)

    await call(client, item, "/StatusNotifierItem", "org.kde.StatusNotifierItem", "Activate", "ii", [0, 0])
    check("a click on the icon opens the window", await until(lambda: windows() == 1, 10))
    await asyncio.sleep(1.5)
    close_window()
    await until(lambda: windows() == 0, 5)
    check("the second X says nothing", len(told.shown) == 1, len(told.shown))

    second = await asyncio.to_thread(subprocess.run, RUN, capture_output=True, timeout=10)
    check("a second start ends quietly",
          second.returncode == 0 and not second.stdout and not second.stderr, second.returncode)
    check("and opens the window of the first", await until(lambda: windows() == 1, 10))
    await asyncio.sleep(1.5)
    close_window()
    await until(lambda: windows() == 0, 5)

    tray.disconnect()
    await asyncio.sleep(3)
    check("a tray that is away for a moment opens no window", windows() == 0)
    tray, watcher = await panel()
    check("the icon registers again with the new tray", await until(lambda: watcher.items, 5))
    await asyncio.sleep(1)
    check("still without a window", windows() == 0)

    gone = time.monotonic()
    tray.disconnect()
    opened = await until(lambda: windows() == 1, 30)
    waited = time.monotonic() - gone
    check("a tray that is gone for good brings the window back after 20 s",
          opened and 19 < waited < 25, f"{waited:.1f} s")
    tray, watcher = await panel()
    check("and the icon registers when a tray comes", await until(lambda: watcher.items, 5))
    item = watcher.items[0]
    imp = Importer(client, item)
    await imp.start()

    start = time.monotonic()
    await click_root(imp, client, item, "Quit")
    ended = await until(lambda: app.poll() is not None, 5)
    took = time.monotonic() - start
    check("Quit in the menu ends the app within 2 s", ended and took < 2 and app.returncode == 0,
          f"{took:.2f} s, exit {app.returncode}")

    log.close()
    if app.poll() is None:
        app.kill()
    if failures:
        print(f"{len(failures)} check(s) failed", flush=True)
        print(open("/tmp/app.log").read()[-3000:], flush=True)
        sys.exit(1)
    print("all checks passed", flush=True)


if __name__ == "__main__":
    os.environ.setdefault("LIBGL_ALWAYS_SOFTWARE", "1")
    asyncio.run(main())
