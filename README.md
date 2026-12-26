<p align="center">
  <img src="docs/screenshots/hero.png" alt="DrawerDeck on a PC, a phone and a tablet: the same deck of colored buttons with a volume wheel, a brightness slider and a running timer" width="100%">
</p>

<p align="center">
  <a href="https://github.com/Caneroma/DrawerDeck/releases/latest"><img src="https://img.shields.io/github/v/release/Caneroma/DrawerDeck?label=download&color=74A8FF" alt="Download the latest release"></a>
  <img src="https://img.shields.io/badge/PC-Windows%2010%20%7C%2011%20%7C%20Linux-4FD69A" alt="For Windows 10, Windows 11 and Linux">
  <img src="https://img.shields.io/badge/phone%20%26%20tablet-any%20modern%20browser-52CDEB" alt="For any phone or tablet with a modern browser">
  <a href="#license"><img src="https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-AC93FF" alt="License: MIT or Apache-2.0"></a>
  <a href="https://ko-fi.com/rijhanbhatia"><img src="https://img.shields.io/badge/Ko--fi-support-FF7A66?logo=kofi&logoColor=white" alt="Support the project on Ko-fi"></a>
</p>

<h3 align="center">That old phone in your drawer is a control deck for your PC.</h3>

<p align="center">
  Free and open source. No account, no cloud, nothing to install on the phone.<br>
  DrawerDeck is an <b>alpha</b>: it works, and it still changes a lot from one version to the next.<br>
  <a href="#get-started"><b>Get started</b></a> ·
  <a href="#what-you-can-do"><b>What you can do</b></a> ·
  <a href="#questions"><b>Questions</b></a> ·
  <a href="docs/setup.md"><b>Setup guide</b></a>
</p>

---

## See it work

<p align="center">
  <img src="docs/screenshots/make-a-button.gif" alt="A button is made on the PC by typing calc, appears on the phone at once, and shows Running after a tap" width="100%">
</p>

Type what a button should do, press Enter, and it is on your phone. Tap it there, and your PC does it.

## Get started

**1. Install DrawerDeck on your PC**

Get it from the [latest release](https://github.com/Caneroma/DrawerDeck/releases/latest):

| Your PC | Download | Then |
|---|---|---|
| **Windows 10, 11** | `DrawerDeck-Setup.exe` | Run it. It needs no administrator rights. |
| **Linux** | `DrawerDeck-x86_64.AppImage` | Make it executable and open it. |
| **Debian, Ubuntu, Mint** | `drawerdeck_…_amd64.deb` | `sudo apt install ./drawerdeck_*_amd64.deb` |

There is also a portable `DrawerDeck.exe` and a [Linux archive](docs/setup.md) that installs without root.

**2. Scan the code**

DrawerDeck shows a code. Point your phone's or tablet's camera at it and open the link. Both have to be on the same
network.

**3. Press Allow on the PC**

That's it. Your browser warns you once about the certificate: [here is why](#why-does-my-browser-warn-me).

> [!TIP]
> In the phone's Settings, **Home screen** shows you how to put DrawerDeck beside your apps, so it opens with one tap.

## What you can do

### Make a button for almost anything

<img src="docs/screenshots/pc-new-button.png" alt="The page What should your button do, with a search field and the choices Open something, Sound and mic, Press keys for me, Control this PC and Run a script" width="100%">

| | |
|---|---|
| **Open** | A program, a website or a folder |
| **Press keys** | Any shortcut, once or for as long as you hold the button |
| **Sound and mic** | Mute, volume, or switch between speakers and headset |
| **On and off** | Dictation, a recording, a VPN: the button shows whether it is on |
| **Control the PC** | Lock, sleep, brightness |
| **Run a script** | sh, bash, Python, PowerShell, cmd or AutoHotkey |

Not everything is a button. **Wheels** and **sliders** set the volume, your mic's level or the brightness, and a wheel
of your own presses any two shortcuts: zoom in and out, next and previous tab, a bigger or smaller brush.

Buttons tell you what is going on: *Opening*, *Running*, *Done*, *On*, *Muted*. Choose from 1,500 pictures and seven
colors, sort your buttons into decks, and drag them where you want them. A button can be one, two or four tiles large, and
a deck looks the same on every device.

Three more tiles do something of their own: a **timer** that rings on your PC, your **music** with its cover, and your
**AI limits** with the time until they reset.

### Everything else on your phone

<img src="docs/screenshots/phone-pages.png" alt="Four phone pages: Music with cover and volume wheel, the numpad, PC readings with battery, AI chats and AI limits, and the deck with the music drawer open" width="100%">

- **Music.** Play, skip, seek and set the volume of whatever plays on your PC. On the deck, the player waits in a drawer
  at the bottom until you pull it up.
- **Touchpad, keyboard and numpad.** Move, click, scroll and drag, or type on your phone and send the text to your PC.
  Three fingers show all windows or change the desktop, and the numpad has large keys for long columns of numbers.
- **PC.** Processor, graphics, memory and disk at a glance, and buttons to lock, sleep, restart or turn off.
- **AI.** How much of your Claude, OpenCode Go and Antigravity limits is used and when they reset, and which chat is
  working, done, or waiting for your answer.
- **Alerts.** An AI chat that waits for you, or a script that failed, stands at the top of your deck. Swipe that row for
  your PC's readings, and choose what it shows.
- **A calm clock.** With **Keep awake** on, the phone stays on beside your PC, and turns into a dim clock when you leave it
  alone.

### Made for tablets too

<img src="docs/screenshots/tablet-deck.png" alt="A deck on a tablet: buttons and the large music tile on the left, readings, alerts, AI chats and AI limits on the right" width="100%">

<p align="center">
  <img src="docs/screenshots/tablet-touchpad.png" alt="Touchpad and keyboard side by side on a tablet" width="49%">
  <img src="docs/screenshots/tablet-pc.png" alt="The PC page on a tablet: readings, AI chats and AI limits" width="49%">
</p>

## Private by design

- **It stays at home.** Phone and PC talk directly over your own network, encrypted. There is no server in between.
- **You decide who gets in.** Every code works once, and nothing connects until you press Allow on the PC. You can remove
  a device at any time.
- **Your secrets stay on the PC.** A phone sees a button's name, picture and color, never its command, script or keys.
  Your logins and the text of your AI chats are never sent to it.
- **What goes online:** a daily look for updates on GitHub, and a question to the AI services you use, while a device
  shows their limits.
- **Safe updates.** An update is installed only after your click, and only when its signature is right.

More in the [security guide](docs/security.md).

## Questions

#### Why does my browser warn me?

The connection is encrypted with a certificate your PC made for itself, so no company vouches for it. Continue only when
you have just scanned the code from your own PC. You see the warning once for each device.

#### Windows warns me before the installer runs

The installer is not signed with a paid certificate, so Windows does not know its publisher. Get it only from the
[releases page](https://github.com/Caneroma/DrawerDeck/releases). Every release lists the checksums of its files.

#### Do I need an app on my phone?

No. It is a web page that comes from your PC. Any phone or tablet will do, also an old one, as long as its
browser is up to date.

#### My phone cannot reach the PC

Check that both are on the same network, and not on a guest Wi-Fi. If your PC has a firewall, allow DrawerDeck (port
47653). The [troubleshooting notes](docs/setup.md#7-troubleshooting) go through the rest.

#### The touchpad does nothing on Linux

Linux asks for your permission once. Press **Allow** in DrawerDeck's window and type your password.

#### Does every button work on every PC?

Nearly. A few depend on what the system offers. The setup guide has [the list](docs/setup.md#what-works-where). Buttons
that work in one program only are marked **Experimental**: they may not work in all programs.

#### What happens when I close the window?

With **Keep running** on, DrawerDeck goes on in the background and your phone stays connected. **Quit** really ends it.

## Learn more

| | |
|---|---|
| [Setup guide](docs/setup.md) | Installing, connecting, AI limits, troubleshooting |
| [Security](docs/security.md) | What is protected, how, and where the limits are |
| [Compatibility](docs/compatibility.md) | Systems and browsers |
| [Changelog](CHANGELOG.md) | What is new |
| [Development](docs/development.md) | Architecture, tests, decisions |
| [Protocol](docs/protocol.md) | How phone and PC talk |

## Build it yourself

You need Rust 1.100.1, Node 22 for the web tests, and Docker for the Linux packages.

```bash
git clone https://github.com/Caneroma/DrawerDeck.git
cd DrawerDeck
./scripts/check.sh                        # format, lint and all tests
./scripts/build-desktop.sh --no-smoke     # the files for Linux and Windows, in dist/

# or try it with made-up data, in the browser of this PC
cargo run -p deck-host -- --dev --data-dir .deck-dev --bind 127.0.0.1:47653
```

Found a bug, or missing something? [Open an issue](https://github.com/Caneroma/DrawerDeck/issues). Before you change
code, read the [development guide](docs/development.md). Please report security problems [privately](SECURITY.md).

## Support

DrawerDeck is free and made in spare time. If you like it, a star helps others find it, and a
[coffee](https://ko-fi.com/rijhanbhatia) helps it grow.

## License

The code is available under the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), as you prefer.
Fonts, artwork and libraries keep their own terms: see [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md). The name
DrawerDeck and its logo are not covered by these licenses.
