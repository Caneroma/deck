# Changelog

All notable changes to DrawerDeck (Open Deck before the rename) are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Version numbers follow
[Semantic Versioning](https://semver.org/). The release workflow copies the section for
a tag into the GitHub release notes, so each release heading must read `## [X.Y.Z] - YYYY-MM-DD`.

## [Unreleased]

## [0.2.1] - 2026-12-26

This is an alpha: things still change from one version to the next.

### Added

- The PC page shows how many watts the processor and the graphics card use, and on a laptop the battery: how full it is,
  how long it lasts, what the whole laptop uses, and how much it still holds compared with a new one. Linux only for now.
- Keep awake, in the Settings of the phone: the screen stays on while DrawerDeck is open and the PC is connected.
- The time stands at the top of every page of the phone and tablet.
- Calm clock: after 5 minutes without a touch the page turns black with a dim clock, the song that plays and a word when an
  AI chat waits for an answer. From 22:00 to 7:00 it shows only the time, very dark. The first touch only wakes the page. It
  can be switched off in Settings.
- AI limits look ahead: "Enough until it resets", or about when a limit runs out.
- Music on a deck: a tile four wide and two high with the cover, the buttons and the position. The music bar is hidden on a
  deck that has it.
- AI limits on a deck: a tile two wide with how much of the limit of Claude, OpenCode Go or Antigravity is used.
- After an update of the PC an open page loads itself again at a quiet moment.
- Linux: the menu of the icon beside the clock lists the connected devices, each with Disconnect.
- Numpad, beside Touchpad and Keyboard: the keys of a real number pad, large, with repeat and a short vibration, also over
  the whole screen. A number is always a number, whatever Num Lock says.
- Timer on a deck: a tile with a name and a time that runs and rings on the PC, the same on every device, also on the calm
  clock. While it rings, its tile flashes and says "Tap to stop", and the same stands first in the row at the top of every
  deck. The PC's message says how to stop it too.
- Alerts: an AI chat that waits for an answer, is done or has failed, and a script button that failed. They stand in the row at
  the top of the phone, at the right on a tablet, and on the calm clock. A device gets only what it may see anyway.
- The row at the top of the phone is swiped sideways, and Edit at its end chooses what stands there and in which order.
- The right side of the tablet's Deck is your own: every section can be switched off and moved.
- Shortcuts: a list of all keys and gestures, in the side menu, with ? or F1.
- Three fingers on the touchpad: all windows, the desktop, the desktop before or after, a middle click. Each can be changed in
  the phone's Settings.

### Changed

- Decks are made of square tiles, four in a row, and look the same on the PC, a tablet and a phone: what you arrange on the
  PC is what every device shows. The switch "Phone | Tablet" is gone. Places of 0.2.0 are taken over, the tablet's first.
- A button can be two tiles wide, or two by two.
- `macros.toml` has `at` and `size` in `[macros.place]`. Before the first change the old file is kept as
  `macros-before-tiles.toml`; version 0.2.0 does not read the new form.
- The PC is read only while a phone or tablet looks at the readings. Disk space and names are read every 30 seconds.

### Fixed

- Linux: a laptop's NVIDIA graphics card can sleep while DrawerDeck runs, also with a phone connected.
- iPhone: opened from the Home Screen, the page fills the whole screen, and there is less empty room under the tabs.
- The calm clock keeps a long song title on one line.
- iPhone: "Keep awake" asks for the screen during a touch, as iOS wants it. After the page was opened it takes one touch.
- Windows: a web app such as YouTube has its name on the Music page, not a row of letters.

## [0.2.0] - 2026-12-25

This is an alpha: things still change from one version to the next.

The app is now called DrawerDeck, and so are its files: `DrawerDeck-x86_64.AppImage`, `DrawerDeck-Setup.exe`,
`drawerdeck_<version>_amd64.deb` and `drawerdeck-<version>-linux-x86_64.tar.gz`. An installed Open Deck is updated in
place and keeps its buttons, settings and devices.

### Added

- The PC window has four sections: Your Decks, Devices, Pages and Settings. Ctrl+1 to Ctrl+4 open them.
- Buttons sit in decks. In Your Decks the decks are tabs: click one to rename, move or delete it, drag it to another
  place, or drop a button on it. Pages chooses which pages the phone shows.
- A new button is made in small steps: what it should do, one question at the most, and "This is your button" with
  name, picture and colour filled in. The button and a sentence that says what it does grow beside the questions. The
  search finds things to do and the programs of the PC. A button is changed with the same pages.
- Without a button the window offers four to start with, and gives one short tip after each of the first four.
- The whole picture library, 1,512 pictures, with a search and groups.
- A program button says "Opening" until the program's first window is there, then "Running".
- Experimental, and may not work in all programs: a button for one program only. Keys can go to one program that is in
  the background (on Linux this needs KDE), the mic can be muted in one program while others still hear you, and a wheel
  or slider can set the volume of one program. The window marks them as experimental.
- Your Decks works with the keyboard alone: arrows, Enter, Esc, Shift or Alt with arrows to move, Page up and Page
  down, Home, End, N and Delete.
- The version and "Check for updates" stand above Quit in the PC window.
- Linux with a tray: with Keep running or Start with the PC on, the X closes the window and an icon stays beside the
  clock, with the number of connected devices, Open and Quit. Start with the PC shows only the icon.
- Linux: starting DrawerDeck while it runs opens the window of the running one.
- A click on the code in Devices, or Enter on it, shows it large. It closes by itself when a device asks to
  connect.
- Devices: Scan code on the connect page reads the code the PC shows, with the phone or tablet camera. A device
  without a camera is told so.
- A device's name ends with a short suffix, so two phones of the same model are two devices. A new pairing with the
  same suffix replaces the old one.
- A pairing request waits two minutes for Allow on the PC. After that it is refused.
- If the PC's address changes, the PC checks within five seconds, announces itself again and makes a new pairing code.
- The phone and tablet pages: Deck, Music, Touchpad and Keyboard, PC, and Settings.
- The PC window shows notices, one at a time: when the PC is not on a network, when only this PC can connect, when
  the firewall may keep phones out, when the touchpad and keyboard need permission on the PC, when the app keeps
  running after the window closes, and when an update is ready.
- Music: a list of players, 10 seconds back and forward for videos, and on Linux with KDE previous and next for
  YouTube videos in Chrome.
- A guide in the phone's Settings for putting DrawerDeck on the home screen.
- Lock beside sleep, restart and turn off on the PC page.
- The music bar on the Deck is a drawer: pull its tab down for more room, up to get it back. The tab is bright while
  something plays.
- Lock and Sleep can be buttons on a deck. Sleep asks first.
- Buttons show their state: a program shows "Running" and "Done", also when it was opened elsewhere; Mic and Sound show
  "On" and "Muted". What the PC cannot read is not claimed.
- "Show on and off" is an option of a button for keys, a script or a program: it shows whether it is on. "Show it once"
  finds out how the PC can tell; otherwise the button remembers the last press.
- A deck is a grid: drag a button to any free place, and gaps stay. A phone has 3 columns and a tablet 4, each with an
  arrangement of its own.
- "Hold the keys while I press": the keys of a button stay down as long as the finger is on it.
- A running script can be stopped: hold its button on the phone, or press Stop in the PC window. What it opened stays open.
- Wheels and sliders on a deck: the volume of the PC or of one program, the level of the mic, the brightness of the
  screen (never below 5 percent), or keys used as a wheel, with one shortcut to the right and another to the left. Each takes two places. What the PC
  does not have is not offered. The mic, one program and the brightness need Linux.
- "Speakers or headset": two to four sound outputs side by side, one tap changes where the sound comes out (Linux).
- AI chats: the phone and the tablet show whether the chats of Claude Code, OpenCode and Antigravity are working, done
  or waiting for an answer, on top of the Deck and on the PC page. A chat that waits or is done vibrates once while the
  page is open. Off at first, one switch in Settings for all devices. What is written in a chat never leaves the PC.
- Settings: Start with the PC, Keep running, Power buttons, AI chats, Touchpad and keyboard, and Updates.

### Changed

- New look for the PC window, the phone and the tablet, with one colour look only.
- The phone's tabs are Deck, Music, Touchpad and PC. Settings opens over them.
- Power buttons (sleep, restart and turn off from a device) have one switch in Settings for all paired devices. The
  switch replaces the separate setting for each device.
- Updates are in Settings, not in their own section.
- A device does not receive what a script printed. It sees whether a run succeeded.

### Fixed

- A program or a website that a button opens stays open: it was closed after 30 seconds, or when DrawerDeck
  quit. While a program is open its button shows "Running" with the time, and "Done" when it is closed; a limit
  written into `macros.toml` still holds for a program.
- A second device can connect right after the first one. The PC shows a new code as soon as one is used.
- A pairing request that nobody answers no longer keeps other devices from connecting, and a request that is
  cancelled on the device disappears on the PC.
- Two iPhones, iPads, Macs or Windows browsers no longer replace each other in the list of devices.
- The PC lets go of the mouse button when the connection ends while Drag is on.
- A button that takes longer than 15 seconds shows how it ended, and a failed button says why.
- A phone or tablet says that the PC is away, and shows its last readings in grey instead of as new.
- Shuffle and repeat are only offered for players that can do it. Videos get 10 seconds back and forward instead.
- Ctrl+C, Ctrl+V and Ctrl+X can be recorded for a button, and a website works without `https://`.
- When the PC cannot ask for the permission for mouse and keyboard, the window shows the line to run by hand.
- A script is no longer ended after 30 seconds, together with what it opened. It has a limit only when one is chosen.
- A phone notices within 9 seconds that the connection is gone, instead of when the browser does.
- An error in the log at every disconnect of a device is gone.
- A phone that stops answering can no longer keep its connection, or a mouse button held, after it was removed.

### Removed

- Colour themes and the choice of theme. A theme stored by an earlier version is ignored without an error.
- The switch that turned the browser client off. The browser client is always on.
- Macro presets, the "Details for support" view and the old Connect, Macros, Pages and Settings sections.
- The PC window no longer shows or fetches website icons. A button shows its picture from the icon font.
- Power controls for each device.

## [0.1.2] - 2026-12-21

### Fixed

- The Linux menu entry and package description now say that Open Deck serves a browser client to phones and tablets.
- The pairing steps printed on the command line now describe the browser flow.

## [0.1.1] - 2026-12-21

Open Deck is a PC app that serves a browser client to phones and tablets over the local network.

- Browser client with usage, system readings, macros with site icons, media, keyboard and touchpad.
- Macro and page editor on the PC.
- Pairing by QR code, with approval on the PC.
- PC power actions (shutdown and suspend), off by default for each device.
- Signed in-app updates, checked against a signed file list.
- Downloads for Linux (AppImage, Debian package, tarball) and Windows (portable program and installer).
- Licensed under MIT OR Apache-2.0.

Known limits: Windows is checked by compile only, and a browser cannot send Wake-on-LAN, so a phone cannot wake the PC.
