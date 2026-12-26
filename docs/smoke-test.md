# DrawerDeck release checklist (real devices)

Go through this list on real devices before every release. The automated tests and the browser check
(`scripts/verify-web.sh`) cover the code; they do not replace it. Tick a box only when you have seen the step yourself.
Write the date, the PC system, the phone or tablet and its browser, and the build (its file name and SHA-256) beside the
list, and any failure next to the step that failed.

Use a build from the current commit. Use a PC you own, and a phone or tablet on the same Wi-Fi.

## 1. Install and start the PC app

- [ ] **Linux, AppImage:** `chmod +x DrawerDeck-x86_64.AppImage`, then run it. The DrawerDeck window opens.
- [ ] **Linux, Debian or Ubuntu package:** `sudo apt install ./drawerdeck_<version>_amd64.deb` installs and the menu
      entry says DrawerDeck.
- [ ] **Linux, tarball:** `./install.sh` installs without root into `~/.local`; `./uninstall.sh` removes it.
- [ ] **Windows, installer:** `DrawerDeck-Setup.exe` installs for your user only, with no administrator prompt, and
      the Start Menu entry starts the window.
- [ ] **Windows, portable:** `DrawerDeck.exe` opens the same window.
- [ ] The window has four sections in the sidebar: Your Decks, Devices, Pages and Settings. Ctrl+1 to Ctrl+4 open
      them in that order.

## 2. The PC window

- [ ] **Your Decks:** the decks show as tabs, with the buttons of the open deck. Make a button with **New button**:
      give it a name and a picture, and choose what it does (Program, Website, Keys or Script). **Try it** runs it on
      this PC and says what happened.
- [ ] A program is written as one line, with its arguments after the name. Ask first makes the phone ask before the
      button runs.
- [ ] **Decks:** make one with **New deck**, type its name and press Enter; drag a tab to another place; drag a
      button to another place and onto another deck's tab; delete a deck and press **Undo**. The phone shows the same
      decks and order.
- [ ] **Keyboard:** without the mouse, make a deck and three buttons, move one with Shift and an arrow, delete one
      with Delete, and press **Undo** (down from the last row, then Enter). Esc in a name field keeps the old name.
      The white frame always shows where you are.
- [ ] **Devices:** click the code: it opens large and the phone's camera reads it. Esc closes it.
- [ ] **Pages:** turn Music, Touchpad and PC off, and the phone's tabs go with them. Turn them on again.
- [ ] **Shortcuts:** the row above Quit, **?** and F1 open the list of keys and gestures; Esc closes it.
- [ ] **Version:** above Quit, **Check for updates** says the same as **Check now** in Settings.
- [ ] **Settings:** Start with the PC, Keep running, Power buttons, Touchpad and keyboard, and Updates are all there.
      Each change is kept after you close and open the window.
- [ ] **Notices:** when the PC is off the network (unplug Wi-Fi and cable), the window says so; it goes when you
      reconnect. The notices show one at a time.

## 3. Pairing a phone or tablet

- [ ] **Devices:** the code and the steps show under "Add a device". **Copy link** puts the link on the clipboard.
- [ ] **Scan the code** with the phone camera (Android Chrome, or Safari on iPhone and iPad). The browser warns
      about the certificate once; continue. The connect page says "Now press Allow on your PC".
- [ ] Press **Allow** in the PC window. The phone opens the Deck. The device is listed under "Your devices" with its
      name and a short suffix in brackets.
- [ ] Do not press anything in the PC window for two minutes: the request is refused, and the phone says
      "Your PC did not allow it".
- [ ] Pair a second phone of the same model: it gets its own suffix, so the two are two devices.
- [ ] Open the link again after it was used: the connect page says "This code no longer works".
- [ ] A device removed in the PC window opens the connect page with "This device was removed".
- [ ] **Scan code** on a computer without a camera shows "No camera found."

## 4. The phone or tablet pages

Check each page held upright on a phone, and turned sideways.

- [ ] **Deck:** the row at the top swipes sideways, snaps to its cells, and does not change the deck. **Edit** at its end
      switches a cell off and moves another. On a tablet, **Edit** below the right side does the same with the sections.
- [ ] A deck looks the same in the PC window, on the phone and on the tablet. A button made two tiles wide is so on all three.
- [ ] **Deck, buttons:** press a button: it shows Sent, Running, then Done or Failed. A button that asks first shows "Run <name>?" before it runs.
- [ ] A program's printed text does not reach the phone: the button shows its state only.
- [ ] **Music:** the title, artist and picture of what the PC plays show, with play, pause, previous, next, seek,
      shuffle, repeat and mute. The volume wheel changes the PC's volume when you drag it or press the arrow keys.
- [ ] **Touchpad:** move with one finger, tap to click, two fingers to scroll, and Drag holds the left button until
      you press Drag again or leave the page.
- [ ] **Three fingers:** up shows all windows, down the desktop, left and right change the desktop, a tap is a middle click. A
      label says what will happen before the fingers lift. Settings, **Three fingers**, changes one of them.
- [ ] **Numpad:** type a column of numbers into a spreadsheet, with Num Lock on and with Num Lock off. Hold Delete last: it
      repeats and stops at once when the finger lifts.
- [ ] **Timer:** set one to 1 minute on the phone. The tablet shows the same time. The PC rings and shows a message, the tile
      flashes with "Tap to stop", the row of another deck shows it too, and one tap ends the sound.
- [ ] **Alerts:** let an AI chat ask you something: the phone says that it waits, first in the row. A script button that ends
      with an error gives an alert without what the script said.
- [ ] **Keyboard:** type in "Type here, then send", press Send, and the text appears on the PC. The keys and the
      shortcuts send.
- [ ] **PC:** the readings (Processor, Graphics, Memory and Disk) and the AI limits show, with "Resets in" times.
- [ ] **PC, power buttons:** with the Power buttons switch on in the PC window, Lock, Sleep, Restart and Turn off
      appear. Sleep, Restart and Turn off ask first; Lock does not. Run them only on a PC you can afford to restart.
      With the switch off, the power keys are not shown.
- [ ] **Settings** opens over the tabs. It shows Full screen, Home screen (Add, where the browser allows it), Pointer
      speed, the PC's name and **Disconnect**. Disconnect asks "Disconnect from <PC>?" and says that you need the code
      on the PC to connect again.
- [ ] Keep awake is on in Settings: the screen stays on for longer than the device's own limit while the page is open and
      the PC is connected. Switched off, the screen goes dark as usual.
- [ ] Calm clock: after 5 minutes without a touch the page is black with a dim clock. The first touch only wakes it and
      presses no button. From 22:00 to 7:00 only the time shows.
- [ ] Laptop: the PC page shows the battery, and on battery power what the whole laptop uses. A desktop shows no battery.
- [ ] Laptop with an NVIDIA card: with DrawerDeck running and nothing using the card, it falls asleep after about a minute
      (`cat /sys/bus/pci/devices/<card>/power/runtime_status` says `suspended`), also while a phone shows the readings.

## 5. The PC goes away and comes back

- [ ] Leave the phone on the Deck. Close the PC app completely (Quit in the sidebar). About 20 seconds later the page
      shows the box "Your PC does not answer", over the Deck.
- [ ] **Connect again** opens the connect page. Start the PC app again: the page comes back without a new code, and
      the box goes.
- [ ] Turn off the Wi-Fi on the PC and then on again: the window shows the notice, and the phone reconnects.
- [ ] Keep running: close the window with Keep running on. The phone stays connected. Open the window again.

## 5a. The icon beside the clock (Linux with a tray: KDE Plasma on Wayland and on X11, Xfce, GNOME with AppIndicator)

- [ ] With Keep running on, the X removes the window from the screen and from the taskbar; an icon stands beside the
      clock; the phone stays connected and its buttons work. The first time only, the system says "DrawerDeck is still
      running".
- [ ] Minimise only minimises.
- [ ] A click on the icon, and **Open DrawerDeck** in its menu, open the window in the same section. With the window
      minimised or behind another, they bring it to the front (on Wayland a new window takes its place).
- [ ] KDE: set focus stealing prevention to Medium (System Settings, Window Management, Window Behaviour) and repeat
      the line above, a second start and a new device asking. The window still comes to the front.
- [ ] The menu lists the connected devices, each with **Disconnect**, which ends the connection of that device only.
- [ ] The menu's first line follows the devices that connect and leave. **Quit** ends the app and the phone says that
      the PC is away.
- [ ] Turn Keep running and Start with the PC off: the X quits.
- [ ] Sign out and in with Start with the PC on: no window, only the icon.
- [ ] Start DrawerDeck from the menu while it runs: the window opens, and no second copy stays.
- [ ] With the window closed, restart the panel (Plasma: `systemctl --user restart plasma-plasmashell`): the icon comes
      back and no window opens.
- [ ] With the window closed, let a new device ask to connect: the window opens in Devices with the request.
- [ ] On plain GNOME (no tray) and on Windows: the X minimises, and the notice in the window says so.

## 6. Address and network

- [ ] Move the PC to another Wi-Fi network. Within about five seconds the window shows a new code. A paired phone
      that has lost the PC shows the box, and connecting again with the new code works.
- [ ] A phone on a different network cannot reach the PC (it shows the box).
- [ ] When Windows asks about the firewall, allow DrawerDeck on private networks. The window shows a notice when the
      firewall may keep phones out.

## 7. Updates

- [ ] Settings, Updates: the window shows the version and checks for a new one. A build without the signing key says
      so and downloads nothing.
- [ ] A newer release shows a banner; nothing installs until you click. On Linux the AppImage keeps the old file as
      a backup. On Windows the installer opens only after a second click.

## 8. Platforms

Tick the combinations you have tested. Each one needs sections 1 to 6.

- [ ] Linux PC, Android phone (Chrome)
- [ ] Linux PC, iPhone (Safari)
- [ ] Linux PC, iPad (Safari), landscape and portrait
- [ ] Windows PC, Android tablet (Chrome)
- [ ] Windows PC, iPhone (Safari)
- [ ] Windows PC, iPad (Safari)
- [ ] Windows: the same checks as Linux, with media control, the touchpad and the keyboard on the PC

## Record

| Date | PC system and version | Phone or tablet and browser | Sections done | Failures and notes |
|---|---|---|---|---|
|  |  |  |  |  |
