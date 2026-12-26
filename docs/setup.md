# DrawerDeck setup guide

This guide covers building and running the desktop app, DrawerDeck, on Linux and Windows,
the Linux input fix, the notices, media control, discovery, provider setup,
pairing from a phone or tablet browser, the browser pages, and troubleshooting. For the
security model and limitations see [security.md](security.md). For the systems it runs on
see [compatibility.md](compatibility.md).

> Phone and PC traffic stays on the LAN with no relay or account service. The PC host makes
> outbound HTTPS requests to the configured Claude and OpenCode provider APIs, and it runs the
> optional local `agy` CLI and the optional LibreHardwareMonitor web server. The PC needs outbound
> network access for those providers.

## 0. Desktop app

The desktop app is the way to run the host on Linux and Windows. It opens the **DrawerDeck**
window, starts the host, shows the pairing QR code, and handles approval requests. It does not
need a terminal, flags, or a separate `deck-host` process. On Windows it is installed in
`%LOCALAPPDATA%\Programs\Deck Host`, a folder name kept from earlier versions.

### Build the artifacts

Run these from the repository root:

```bash
./scripts/build-desktop.sh --no-smoke
```

| Flag | Effect |
|---|---|
| `--no-smoke` | Skip the short launch test of the Linux artifacts on the current display. Use it on a machine where you do not want a window opened. |
| `--linux-only` | Skip the Windows executable and installer. |
| `--no-appimage` | Build the binary, `.deb` and tarball, but not the AppImage. |
| `--host-linux-build` | Build the Linux binary on the host instead of in Docker. The result is not portable (see below). |
| `--rebuild-image` | Rebuild the Docker builder image without its cache. |

What each part needs:

- **Linux binary, AppImage, `.deb` and tarball:** Docker. The binary is compiled inside
  `packaging/linux/Dockerfile.build` (Debian 11, glibc 2.31, Rust 1.100.1). The build fails if the
  binary needs a `GLIBC_` symbol newer than 2.31. The Docker image, the Cargo caches and the
  `appimagetool` download are reused across builds. The AppImage's tool cache is kept under
  `${XDG_CACHE_HOME:-$HOME/.cache}/deck-build/`.
- **Windows executable:** `x86_64-w64-mingw32-gcc`. The build strips the executable and embeds the
  icon, version information and a manifest.
- **Windows installer:** Docker, using a Debian 12 container with the `nsis` package.

If Docker is not running, `build-desktop.sh` falls back to a host build of the Linux binary and
prints a warning. That binary links this machine's glibc, so it does not start on older
distributions, and no AppImage, `.deb` or tarball is produced. `./scripts/build-linux-portable.sh`
builds only the Linux artifacts. `--no-smoke` works there too.

### Artifacts

Artifacts are written to `dist/`, which is gitignored. The build prints each file's size and
SHA-256 at the end.

| Platform | File | How to use it |
|---|---|---|
| Linux | `dist/linux/DrawerDeck-x86_64.AppImage` (+ `.sha256`) | One file. Make it executable and run it. Without FUSE, use `APPIMAGE_EXTRACT_AND_RUN=1 ./DrawerDeck-x86_64.AppImage`. Its launcher (`AppRun`) checks the desktop libraries before it starts the host. |
| Linux, Debian and Ubuntu family | `dist/linux/drawerdeck_0.1.2_amd64.deb` | `sudo apt install ./drawerdeck_0.1.2_amd64.deb`. Installs the binary, menu entry, icons, the udev rule and the modules-load file. The package declares its library dependencies, so apt installs them. Remove it with `sudo apt remove drawerdeck`. |
| Linux, any distribution | `dist/linux/drawerdeck-0.1.2-linux-x86_64.tar.gz` | Unpack it, then run `./install.sh`. It installs into `~/.local` (or `--prefix DIR`) without root. `./uninstall.sh` removes the same files. The installer does not check for desktop libraries. |
| Linux | `dist/linux/drawerdeck` | The plain stripped binary. It needs the desktop libraries already installed, and it does not check for them. Use it only when you know the libraries are present. |
| Windows 10 and 11 (x64) | `dist/windows/DrawerDeck-Setup.exe` (+ `.sha256`) | Per-user installer. No administrator rights are needed. It installs to `%LOCALAPPDATA%\Programs\Deck Host`, adds a DrawerDeck Start Menu shortcut, and has an unchecked option "Start DrawerDeck when I sign in". Uninstall from Windows Settings, Apps, or run `Uninstall.exe` in the install folder. The uninstaller keeps your data in `%LOCALAPPDATA%\deck`. Silent install: `DrawerDeck-Setup.exe /S`. The installer does not check whether the app is already running. |
| Windows 10 and 11 (x64) | `dist/windows/DrawerDeck.exe` (+ `.sha256`) | Portable copy with no installer. It is a GUI-subsystem executable, so no console window opens. It embeds the app icon, version information and a per-monitor DPI manifest. |

The Windows resource version is `0.1.2.0`. It is written by hand in
`packaging/windows/deck-host.rc` and `packaging/windows/deck-host.manifest`. A version change must
update those two files. The installer version comes from `crates/desktop/Cargo.toml`.

### Linux: what the packages check and install

The AppImage launcher checks for these libraries before it starts the host:

- `libxkbcommon.so.0` (keyboard support)
- `libGL.so.1` or `libEGL.so.1` (OpenGL)
- `libwayland-client.so.0`, or the X11 set: `libX11.so.6`, `libX11-xcb.so.1`, `libXcursor.so.1`,
  `libXi.so.6` and `libxkbcommon-x11.so.0`

If one is missing, it prints this message to stderr and, when a display is set, shows it in
`zenity` or `kdialog` if one is installed. The message lists the package names for the detected
distribution:

```text
DrawerDeck cannot start because a required system library is missing:
  keyboard support (libxkbcommon.so.0)

Install the packages for your distribution, then start DrawerDeck again.
Debian/Ubuntu: libxkbcommon0 libxkbcommon-x11-0 libgl1 libegl1 libwayland-client0 libx11-6 libx11-xcb1 libxcursor1 libxi6
Fedora: libxkbcommon libxkbcommon-x11 mesa-libGL mesa-libEGL libwayland-client libX11 libX11-xcb libXcursor libXi
Arch: libxkbcommon libxkbcommon-x11 mesa libglvnd wayland libx11 libxcursor libxi
openSUSE: libxkbcommon0 libxkbcommon-x11-0 Mesa-libGL1 Mesa-libEGL1 libwayland-client0 libX11-6 libX11-xcb1 libXcursor1 libXi6
```

Known gap: the plain binary, and the binary inside the tarball, do not check. When a library is
missing, the Rust program panics from inside its windowing dependency instead of showing this
message. The `.deb` declares the same libraries, so apt installs them. Running the AppImage is
the path that gives the explained message.

Package files: the `.deb` installs the menu entry with `Name=DrawerDeck`, the icon ladder
(16 to 512 px PNG files) under `/usr/share/icons/hicolor`, the udev rule and the modules-load
file. The AppImage uses the 256 px icon as its `.DirIcon`.

The `.deb` installs the udev rule (`/usr/lib/udev/rules.d/70-deck-uinput.rules`) and the
modules-load file (`/usr/lib/modules-load.d/deck-uinput.conf`). The tarball contains the same two
files, but `install.sh` does not copy them. Tarball users get input access from the Fix button or
from the manual steps in the next section.

### Linux: the Fix button (input access)

Linux needs write access to `/dev/uinput` to create the virtual mouse and keyboard. When that access is
missing, the window shows the notice **The touchpad and keyboard need your permission**. Press **Allow**, then
approve the system prompt. The window runs this fixed script through `/usr/bin/pkexec`:

```sh
set -eu
mkdir -p /etc/udev/rules.d /etc/modules-load.d
printf '%s\n' 'KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"' > /etc/udev/rules.d/70-deck-uinput.rules
printf '%s\n' 'uinput' > /etc/modules-load.d/deck-uinput.conf
modprobe uinput
udevadm control --reload-rules
udevadm trigger --subsystem-match=misc --sysname-match=uinput
```

What it changes:

- `/etc/udev/rules.d/70-deck-uinput.rules` tags `/dev/uinput` with `uaccess`. systemd-logind then
  gives an ACL on that device to the user who is logged in on the active local seat. No other user
  gains access.
- `/etc/modules-load.d/deck-uinput.conf` loads the `uinput` module at boot.
- `modprobe uinput` loads the module now, and the two `udevadm` commands apply the rule to the
  existing device node.

Nothing else is changed, and nothing runs as a background service. The Fix button waits up to 90 s
for the prompt. After the script succeeds, the window restarts the host and checks again.

The exact outcomes shown in the window:

- The prompt is cancelled: the window shows "Cancelled. Nothing was changed."
- Exit 127: "Couldn't get permission, or a tool this step needs is missing. Use the manual steps."
- `pkexec` is not installed at `/usr/bin/pkexec`: "This PC has no permission prompt installed
  (polkit). Use the manual steps."
- Timeout: "The permission prompt timed out. Try again or use the manual steps."
- Any other failure: "The change didn't finish. Try again or use the manual steps."

**Manual equivalent.** If you prefer to run the steps yourself, run these as an administrator
(the `sudo` prefix needs a password):

```sh
sudo mkdir -p /etc/udev/rules.d /etc/modules-load.d
printf '%s\n' 'KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"' | sudo tee /etc/udev/rules.d/70-deck-uinput.rules > /dev/null
printf '%s\n' 'uinput' | sudo tee /etc/modules-load.d/deck-uinput.conf > /dev/null
sudo modprobe uinput
sudo udevadm control --reload-rules
sudo udevadm trigger --subsystem-match=misc --sysname-match=uinput
```

Then start DrawerDeck again. The notice goes once the access is there.

### Linux: media control

The Music tab reads what the desktop session plays. Start DrawerDeck from your desktop (the app
menu or the autostart entry), not from an SSH session or a root shell. The host connects to the
session bus named by `DBUS_SESSION_BUS_ADDRESS`, or to `$XDG_RUNTIME_DIR/bus` when that is unset.
Without a session bus the phone shows "Media control needs a desktop session. Start DrawerDeck
from your desktop."

- **Players.** Any player that publishes MPRIS (the standard media interface on Linux) can show up:
  Spotify, Firefox and Chromium or Chrome (YouTube and Netflix tabs), VLC, mpv with its MPRIS script,
  and most other media apps. The title and artwork shown for a browser tab are the ones the browser
  publishes. Players that do not publish a field leave that field empty on the phone.
- **Active player.** The player chosen on the phone is used while it still exists. Otherwise the
  host uses a player that is playing, then the most recently active one, then the first by name.
- **Volume and mute.** Volume needs PipeWire (`wpctl`) or PulseAudio (`pactl`). The host calls them
  with fixed arguments and no shell. Without either, the phone shows no volume level. The volume
  and mute controls then press the media keys. The host assumes each press changes the level by
  5 percent, and the real step depends on the desktop.

Dependency: the Linux backend uses the `zbus` crate (pure Rust D-Bus, tokio runtime, default
features off). No system D-Bus library is linked.

### Windows: media control

The Music tab shows whatever appears in the Windows media overlay (the volume flyout's
"now playing" card): Spotify, Media Player, VLC, and browser tabs such as YouTube in Chrome or
Netflix in Edge. The host reads the title, artist, artwork and timeline, and sends play, pause,
seek, next, previous, shuffle and repeat to the active session. The player names come from the
app id, and known apps such as `Spotify.exe`, `chrome.exe` and `msedge.exe` get their display names.
Volume and mute use the default output device through Core Audio. If that fails, the volume and
mute controls press the media keys, and the host assumes each press changes the level by 5 percent.
A PC where the media manager is missing or blocked by policy shows "Windows media sessions are not
available on this PC."

### Background running, start at login and settings

- **The X, where the desktop has a tray** (Linux with a StatusNotifierItem tray, such as KDE Plasma or Xfce, and GNOME
  with an AppIndicator extension): with **Keep running** or **Start with the PC** on, the window closes, the host keeps
  running and an icon stands beside the clock. The first time, the system shows the message "DrawerDeck is still
  running". With both switches off, the X quits. Minimise only minimises.
- **On KDE** the window is brought to the front through KWin when you ask for it, or when a device or a failure brings
  it up, also with focus stealing prevention set higher than usual.
- **The icon** is there as long as the app runs. A click on it, or **Open DrawerDeck** in its menu, opens the window in
  the section it showed last. The menu's first line says how many devices are connected, and each connected device
  stands below it with **Disconnect**, which ends its connection until you open the page there again. **Quit** in the
  menu stops the host at once. A device that asks to connect while there is no window opens the window in Devices, and so does a
  failure to start.
- **The X without a tray** (plain GNOME, and Windows for now): with **Keep running** on, the window is minimised and the
  host keeps running. Turn it off and closing the window stops the host and releases TCP 47653.
- **Starting DrawerDeck again** (Linux) with the same data directory opens the window of the running one and ends.
  A start with another `--data-dir` is a separate app with its own icon.
- **Quit** in the sidebar stops the host. It asks first when a device is connected or a timer runs, and names the timer.
- **Start at login** is off by default. Turn it on in **Settings** and the window applies it
  immediately. On Linux it writes `~/.config/autostart/deck-host.desktop`, with an `Exec` line that
  points at the AppImage when `$APPIMAGE` is set. On Windows it writes a value named `Deck Host`
  under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. The value keeps its old name so that
  existing installs are not orphaned. Both start the program with `--minimized`.
- Settings are stored in `desktop.json` in the data directory. The keys are `keep_running_on_close` (default `true`),
  `start_at_login` (default `false`), `last_section` (default `connect`, which opens Devices), `auto_update_check`
  (default `true`), `power_buttons` (the Power buttons switch; absent until the first start with this version) and
  `kept_running_told`. A stored `theme_id` is ignored. Each key falls back on its own, and an unreadable file gives the
  defaults. The file is written owner-only on Unix.
- With a tray, `--minimized` opens no window: only the icon shows. At sign-in the tray may start after the app, so it
  is waited for up to 20 seconds. Without a tray the window starts minimised, by a minimise command on its first frame;
  it may flash for a moment. A tray that goes away while there is no window (and stays away for 20 seconds) brings the
  window back.

### The PC window: sections and notices

The window has four sections in the sidebar: **Your Decks**, **Devices**, **Pages** and **Settings**.
Ctrl+1 to Ctrl+4 open them in that order, and the section you were in is remembered as `last_section`.

- **Your Decks** holds the decks and their buttons. The decks are tabs; click one to open it, and change its name or
  place, or delete it, in the column on the right. Drag a tab to move its deck. **New deck** stands at the end of the
  row. Click a button to change it in the same column: each button has a name, a picture and a colour, and one of
  four actions: a program, a website, keys or a script. **Ask first** makes the phone ask before the button runs, and
  **Try it** runs it on this PC. Drag a button to another place, or onto another deck's tab to move it there. The
  size of a button (one tile, two side by side, or two by two) is chosen in the column, and a deck looks the same on the PC,
  a tablet and a phone: four tiles in a row. The order is saved with the buttons in `macros.toml`, and the phones follow it live. A deck is stored by its buttons,
  so a deck without any lasts only until DrawerDeck quits. See [Macros file](#macros-file) and
  [Keys in Your Decks](#keys-in-your-decks).
- **Devices** shows the code to add a phone or tablet (and **Copy link**), lists the paired devices by name, and asks
  you to press **Allow** for each new request. A request waits two minutes for Allow; after that it is refused. A
  click on the code, or Enter while it has the keyboard focus, shows it large; a click, Esc or Enter closes it.
- **Pages** chooses which pages the phone and tablet show. The Deck is always there; Music, Touchpad (with the
  keyboard) and PC (the readings, the AI limits and the power buttons) each have a switch. The choice is saved to
  `layout.toml`, and the phones follow it live.
- **Settings** holds Start with the PC, Keep running (the phone stays connected when the window closes), Power
  buttons (one switch for all paired devices), Touchpad and keyboard (they need your permission once), Updates, and
  the **PC name**. The PC name defaults to the computer's own name, and a new name applies at once; a phone shows it
  the next time it connects.

#### Keys in Your Decks

The white frame shows where the keyboard is. None of these keys acts while you type in a field or record keys.

| Key | What it does |
|---|---|
| Arrows | Go from button to button, up to the decks, and from choice to choice. Left from the first column goes to the menu; in the menu, right goes into the section |
| Enter | Change the button or deck (into the first field on the right), or take a choice. In a name field, save it |
| Esc | Back to the button or deck; close a list or a question. In a name field, keep the old name |
| Shift or Alt with arrows | Move the button, or the deck, to another place |
| Page up, Page down | The deck before, the next deck |
| Home, End | The first and the last button |
| N | New button |
| Delete | Delete the button or the deck, with Undo |

Every key of the window is in **Shortcuts**, the row above **Quit** (or **?** or **F1**), which also lists the gestures of the phone and the tablet. This table leaves out Ctrl+1 to Ctrl+4, Ctrl+Q, **?**, **F1**, Tab and Shift+Tab, Space, and the keys of wheels, sliders, one of a few and of making a button, which only **Shortcuts** lists.

Above **Quit**, the sidebar shows the version and **Check for updates**, which does what **Check now** in Settings
does and shows the same state.

The window shows notices, one at a time, when it needs your attention: the PC is not on a network; only this PC can
connect (the `bind` line in `config.toml` is set that way); the firewall may keep phones out; the touchpad and keyboard
need your permission on the PC; the app keeps running after the window closes (where there is no tray); and an update is ready. A notice goes
by itself when its reason is gone. **Later** hides a notice until the next start.

The network check does not read `advertised_addrs` from `config.toml`. It uses the detected LAN
addresses only.

### Updates

The window checks GitHub for a newer release. **Updates**, in **Settings** (Ctrl+4), shows a
dot when a release that has `SHA256SUMS` and `SHA256SUMS.sig` is known. The section shows:

- the running version and when the last check ran;
- **Check for updates**, which asks GitHub now;
- an automatic check switch. With it on, the app checks at most once every 24 hours while it is open;
- the first 20 lines of the release notes;
- one step button. On Linux AppImage and Windows it reads **Download and install**. On a Linux package
  or tarball it reads **Download**, and with no verified file yet it reads **Download from GitHub**
  and opens the release page in the browser.

A banner above every section appears only while an offer is pending. It has **Later** (hides the
banner for that version) and **View update** (opens the Updates section).

Nothing installs without a click. What the button does depends on how the app was started:

- **Linux AppImage.** The verified file is saved in `<data folder>/updates`, its hash is checked
  again, and it is copied beside the running AppImage. The old file is kept as `<name>.previous`.
  The previous file is one backup and is overwritten by the next update. **Restart now** starts the
  new file and quits the old window.
- **Linux package or tarball, or a development run.** The tarball is saved to `<data folder>/updates`
  and the window shows the path. You install it yourself and restart DrawerDeck.
- **Windows.** **Install update** asks you to confirm. After **Run installer**, DrawerDeck closes and
  the installer opens. The hash is checked again before the installer runs. The signature was checked
  when the file was downloaded. There is no silent install.

The download only goes through when the release lists `SHA256SUMS` and `SHA256SUMS.sig` and the
signature verifies with the key built into the app. A build with the placeholder key shows
"Updates are not set up in this build yet." and downloads are refused. The app looks for these
release files: `DrawerDeck-x86_64.AppImage`, `DrawerDeck-Setup.exe`, `drawerdeck-<version>-linux-x86_64.tar.gz`,
`SHA256SUMS` and `SHA256SUMS.sig`.

### Phone pairing from the window

Open the phone's or tablet's camera app and scan the QR code shown in the window. The QR encodes the
`https://` browser pairing link, so the camera opens the browser pairing page, and the browser pairs.
The PC window also has **Copy pairing link**, which copies the same `https://` link to paste into the
phone's or tablet's browser. Both carry the same single-use token.

When the phone's request reaches the PC, a **<name> wants to connect** card appears at
the top of the window. It lists the device name, the remote address, and the access the phone asked
for, in plain words: Usage limits, PC metrics, Macros (view), Macros (run), and Mouse and keyboard.
Click **Allow** to admit the device or **Refuse** to reject it. Nothing is allowed automatically. After
allowing, a short "Connected <name>" note appears and the device is listed in **Your devices**.

If the phone's browser already has a pairing with this PC, the pairing page shows a plain note instead of pairing again.

The QR code and links are replaced automatically every `max(pairing_ttl_secs - 60, 30)` seconds
(240 seconds by default). Each code is single-use.

If the same device pairs again under the same name, the approval card says that it replaces the older
entry. The older entry's key is revoked, so only the new pairing works. If older duplicates are already
in the list, the device list has one button that removes them.

### Removing a paired phone

In **Devices**, press **Remove** next to a device. The row asks "Remove <name>?" and says that the device has to
be connected again; press **Remove** to confirm. The window removes the phone from `devices.json`, closes
its live connection, and makes its next sign-in fail. The phone's page then says "This device was removed".

### Power buttons and Wake-on-LAN

The PC window's **Settings** section has one switch, **Power buttons**, for sleep, restart and turn off from a device.
Turning it on gives that right to every paired phone or tablet, and turning it off takes the right from each of them.
A phone paired while the switch is on gets the right too. The phone's PC page shows the power keys (Lock, Sleep,
Restart and Turn off) only while the right is there; Sleep, Restart and Turn off ask first.

A phone cannot wake the PC: a browser cannot send Wake-on-LAN packets.

A **Lock** or **Sleep** button made in the PC window works without this switch, for every paired device
that may press buttons. The reason is in `docs/security.md`, "Lock and sleep buttons".

### Discovery and its limits

The host advertises itself on the local network with mDNS. The phone looks for it when it cannot
reach the address it saved.

- **What is advertised:** the service `_deck._tcp.local.`, the host name (as the instance name),
  the bound port, the TXT records `v=1` and `id=<host id>`, and the PC's LAN IPv4 addresses. It
  does not advertise loopback, link-local or IPv6 addresses. Discovery is not started when the host
  listens only on loopback.
- **Address changes:** the host checks its LAN addresses every 30 seconds. When the set changes, it
  registers the service again with the same name, so a DHCP renewal or a switch to another network
  takes effect within about 30 seconds without a restart.
- **What the phone does:** it waits 5 seconds after the connection leaves the ready state. It then
  browses for the paired host id and tries the addresses it finds before the saved ones. It keeps at
  most eight addresses. The phone label reads "Looking for this PC on your network" while this runs.
- **Certificate pinning is unchanged.** A discovered address still has to present the certificate
  whose fingerprint was saved at pairing. A host that presents a different certificate is rejected by the pin check.
- **When it fails silently:** discovery does nothing useful when the router or access point isolates
  Wi-Fi clients, when UDP port 5353 is blocked by the PC's firewall, when multicast is filtered, when
  the PC has only a VPN or a container network, or when the phone's network stack does not resolve the PC's mDNS name. In each case the host logs a warning or nothing, and the phone keeps trying the saved
  addresses. Check the Phone connection row and the saved address first.
- **Limit of the refresh:** the host re-reads its addresses only from its own network interfaces. Explicit
  entries in `advertised_addrs` that are not on any interface are dropped from mDNS at the first
  refresh after a network change. They stay in the QR code and in the phone's saved list.

### What works where

DrawerDeck runs on Windows 10 and 11 and on Linux. Everything in this guide works on both, except what the system itself
decides:

| | Windows 10, 11 | Linux |
|---|---|---|
| Programs, websites, folders, shortcuts, holding keys, scripts | Yes | Yes |
| Touchpad, keyboard and numpad | Yes | Yes, after you allow it once |
| Three fingers: all windows, the desktop, the desktop before or after | Yes | With KDE by its own shortcuts, elsewhere with the usual keys |
| Timer that rings on the PC | Yes | With PipeWire, PulseAudio or ALSA tools (`pw-play`, `paplay` or `aplay`) |
| Alerts of AI chats and script buttons | Yes | Yes |
| Watts of the processor and the graphics card, the battery of a laptop | | Yes, where the PC reports them |
| Music, volume of the PC, muting the mic and the sound | Yes | Yes |
| Lock, sleep, restart, turn off | Yes | Yes |
| Level of the mic, volume or mic of one program, "Speakers or headset", one certain mic or speaker | | With PipeWire or PulseAudio |
| Brightness | | With KDE, or on a built-in screen |
| Shortcuts for a program in the background | | With KDE |
| An icon beside the clock | | Where the desktop has a tray |

DrawerDeck offers only what your PC can do. What works in one program only (its shortcuts, its volume, its mic) is
**experimental** and may not work in all programs.

### Starting it with options

**Advanced flags** (optional; end users do not need them):

```text
--data-dir <PATH>   Use another data directory (config, macros, identity, devices, cache)
--bind <ADDR>       Listen address override, e.g. 0.0.0.0:47653 or 127.0.0.1:47654
--dev               Development only: simulated usage, sensors, and input; loopback default bind
--minimized         Start with only the tray icon, or minimised without a tray (used by start at login)
-h, --help          Show help
```

`--dev` is for development and testing only. It serves clearly labelled simulated usage, sensors and
input, and switches the default bind to `127.0.0.1:47653` when no `--bind` is given. The terminal host
(`deck-host`, section 5) remains available for scripted workflows and keeps writing the same data files.

**Loopback-only notice:** when the host is bound to loopback (for example with `--dev`), an amber
banner in the window says that real phones cannot reach this PC. It tells you to set
`bind = "0.0.0.0:47653"` in `config.toml` and restart. Add `advertised_addrs` in `config.toml` if
discovery picks the wrong network interface.

**If startup fails** (for example another process already uses TCP 47653, `config.toml` or
`macros.toml` is invalid, or the data directory is not writable), the window shows "Couldn't start
DrawerDeck" with the error text and **Retry** and **Quit** buttons. Fix the problem and click Retry.

## 1. Windows host prerequisites

- **Rust toolchain** installed via [rustup](https://rustup.rs/) (the project baseline is
  stable Rust 1.100.1, edition 2024). Verify with `rustc --version` and `cargo --version` in
  a new terminal after installation.
- **Visual Studio Build Tools** with the "Desktop development with C++" workload (MSVC
  linker and Windows SDK). rustup's default `stable-x86_64-pc-windows-msvc` toolchain needs
  these to link the host executable. No WebView2 or Node.js is required; `deck-host` is a
  terminal program.
- Git is optional unless you want to inspect/update a checkout.

Build the release binary from the repository root (PowerShell or cmd):

```powershell
cargo build -p deck-host --release
```

The binary is:

```text
target\release\deck-host.exe
```

## 2. Configuration and data directory

By default the host stores everything under the user's local app data directory:

- **Windows:** `%LOCALAPPDATA%\deck\`
- **Linux:** `~/.local/share/deck/` (or `$XDG_DATA_HOME/deck` when set)
- Override with `--data-dir <path>` (for example `.deck-dev` during development).
- The desktop app also writes `desktop.json` (window settings: keep running on close, start at
  login, and the section that opens) and appends host diagnostics to `deck-desktop.log`.

On first run the host creates missing files in the data directory:

```text
config.toml          host/usage/system config
macros.toml          host-owned macro definitions (empty in real mode, with a comment header;
                     two sample macros with --dev)
layout.toml          which pages the phone shows (written when a switch in the Pages section changes)
identity/host.json   generated host id, name, self-signed TLS certificate and private key
devices.json         paired devices (created after the first successful pairing)
cache/usage.bin      normalized usage snapshot cache
```

You can pass a different config file with `--config <path>` and macros file with
`--macros <path>`. The complete runnable examples are
[examples/config.example.toml](../examples/config.example.toml) and
[examples/macros.example.toml](../examples/macros.example.toml).

### CLI flags

```text
Pair a phone or tablet browser with this PC over your local network.

Usage: deck-host [OPTIONS]

Options:
      --data-dir <DATA_DIR>    Directory for all DrawerDeck data files and cache
      --config <CONFIG>        Host settings file (TOML); defaults in data dir
      --macros <MACROS>        Macros file (TOML); defaults in data dir
      --bind <BIND>            Address to listen on, e.g. 0.0.0.0:47653
      --dev                    Simulate usage, sensors, and input for testing
      --advertise <ADVERTISE>  Extra address:port for phones (may be repeated)
  -h, --help                   Print help
  -V, --version                Print version

Examples:
  # Local simulated host for development (loopback only):
  deck-host --dev --data-dir .deck-dev --bind 127.0.0.1:47653

  # Live host on the LAN, advertising this PC's address:
  deck-host --advertise 192.168.1.20:47653

  # Custom config, macros, and data directory:
  deck-host --data-dir ./deck-data --config deck.toml --macros macros.toml

Run `deck-host --dev` to try pairing without provider credentials or PC input.
```

On Windows the default data directory is `%LOCALAPPDATA%\deck`; on Linux it is
`~/.local/share/deck`.

Behavior notes:

- **Real mode (default):** binds `0.0.0.0:47653` unless configured otherwise; advertises
  `host.advertised_addrs`, `--advertise` values, and (for a non-loopback bind) discovered
  non-loopback IPv4 interface addresses on the bound port; uses real
  Claude/OpenCode/Antigravity adapters, native system telemetry (plus optional LHM on any
  platform, native Linux `/sys/class/hwmon` + best-effort `nvidia-smi` sensors on Linux), and
  the platform input sink: Windows `SendInput`; Linux `/dev/uinput` virtual mouse and
  keyboard devices when the user has write access to `/dev/uinput` (otherwise an unsupported
  no-op sink), working system-wide under KDE Wayland and X11; other platforms unsupported.
  Linux text input supports printable ASCII plus newline/tab only (uinput has no Unicode
  codepoint event), while special keys, shortcuts, and pointer input work.
- **`--dev` (or `host.dev = true` in config):** forces simulated usage, system telemetry
  (including mock sensor values), and `MockInputSink`; if no `--bind` is given and the config bind is still the default
  `0.0.0.0:47653`, it binds `127.0.0.1:47653`. A loopback bind advertises only the loopback
  address (`127.0.0.1:<port>`, plus any explicit `host.advertised_addrs`/`--advertise`) and
  skips LAN address discovery; a non-loopback dev bind also advertises `127.0.0.1:<port>`
  and discovered LAN addresses. With a loopback bind the panel warns that a real phone
  requires `--bind 0.0.0.0:47653`; `--advertise` only adds another advertised address and
  cannot make a loopback listener reachable. Use `--bind 0.0.0.0:47653` (and optionally
  `--advertise`) to reach a real phone on the LAN. Dev mode creates two harmless sample
  macros (`echo_hello`, `list_data_directory`) on first run.
- Command-line `--bind` overrides config. `--dev` cannot be disabled by config once passed.
- Logging uses `tracing` and writes to stderr (ANSI colors only when stderr is a
  terminal); set `RUST_LOG=debug` (or `info`, the default) for verbosity.
- `--config` / `host.name`: `host.name` is only used when the identity file is first created. When it
  is not set, the PC's own name is used: `COMPUTERNAME` on Windows, and on Linux the first usable of
  `/proc/sys/kernel/hostname`, `/etc/hostname`, `HOSTNAME` and `HOST`. `DrawerDeck` is used when none of
  these gives a name. Changing `host.name` later does not rename an existing identity. Use the PC name field
  in the desktop Settings section instead. Edit `identity/host.json` only if you accept re-pairing
  implications.

### Config fields

`config.toml` is TOML with defaults for omitted fields:

```toml
[host]
# name = "DrawerDeck"           # optional; used when creating a new identity (default: the PC's name)
bind = "0.0.0.0:47653"         # listen address
advertised_addrs = []          # extra addr:port entries shown in the QR
pairing_ttl_secs = 300         # QR token lifetime; reprint interval = max(ttl - 60, 30)
dev = false                    # same as --dev

[usage]
manual_cooldown_secs = 60      # min 30: seconds between manual refreshes of one provider
idle_retry_secs = 600          # min 120: retry delay for providers that are not installed or signed out
max_backoff_secs = 1800        # min 300: longest wait after rate limits or repeated errors

[usage.claude]
enabled = true
poll_secs = 300                # min 120
# credentials_path = "C:\\Users\\you\\.claude\\.credentials.json"
# api_url = "https://api.anthropic.com/api/oauth/usage"

[usage.opencode]
enabled = true
poll_secs = 120                # min 30
api_key_env = "OPENCODE_API_KEY"
# credentials_db = "C:\\Users\\you\\.local\\share\\opencode\\opencode.db"
# usage_url = "https://opencode.ai/inference/go/v1/usage"

[usage.antigravity]
enabled = true
poll_secs = 180                # min 60
command = "agy"

[system]
sample_interval_ms = 1000
# lhm_url = "http://127.0.0.1:8085/data.json"
```

### Macros file

Buttons are made in DrawerDeck on the PC, in **Your Decks**. The list is saved to `macros.toml`
in the data directory, and every paired phone or tablet shows it live. A new install has no macros.
The phone shows "No buttons here yet. You make them in DrawerDeck on the PC."

Phones only see `id`, `label`, `description`, `group`, `icon`, `color`, and `confirm`. Keys, URLs,
commands, arguments, working folders, environment variables and script text stay on the PC.

#### Making and editing macros

- **New button**, the dashed **Add** place or the key N makes a button in the open deck; **New deck** makes a deck.
- A new button starts with "What should your button do?". Type what you want or the name of a program, or choose a
  tile. One question follows at the most, then "This is your button" shows it with its name, picture and colour
  filled in. **Try it** runs it on this PC, and **Add to my deck** puts it in the deck.
- Click a button to change it. The column on the right shows what it does as a sentence, and **Change** opens the same
  pages again. **Ask me first** makes the phone ask before the button runs.
- **Only in one program** (keys, experimental) sends the keys to one program, also when it is in the background: DrawerDeck brings it
  to the front, presses the keys and goes back. On Linux this needs the KDE desktop.
- **Only in one program** (a mic button, experimental) mutes the mic in one program. Other programs still hear you. The program itself
  does not show that you are muted. A press while the program does not use the mic counts from the next call on.
- The picture is one of 1,512 from the library that DrawerDeck carries. The file stores its name with a colon in front,
  for example `:star`.

#### The file

- Saving writes `macros.toml` in one step, and the previous version is kept as `macros.toml.bak`.
- Hand edits still work. They take effect the next time DrawerDeck starts, or after **Reload from file**.
- Saving from the window writes the whole file again, so comments written by hand are lost on the first
  save.
- A file that fails validation stops DrawerDeck from starting. The start-up card names the macro and the
  rule that failed. Fix the file and click **Retry**.

The rules below describe the file format. Every macro has a `kind`. The default is `command`.

| Kind | Required field | What it does |
|---|---|---|
| `command` | `command`, optional `args`, `cwd`, `env` | Runs one program with an argument array. No shell is involved. |
| `hotkey` | `keys` | Presses a key combination on this PC. |
| `url` | `url` | Opens an `http://` or `https://` link in the default browser. |
| `script` | `interpreter`, `script` | Runs a script with the chosen interpreter. |
| `mic`, `sound` | none; optional `device` | Mutes and unmutes the mic or the sound of this PC. |
| `lock` | none | Locks this PC's session. Like `command`, it takes no other field. |
| `level` | table `[macros.level]` | A wheel or a slider for a level of this PC, or a wheel that presses keys. |
| `few` | table `[macros.few]` | Two to four sound outputs side by side. A tap makes one the default output. |
| `timer` | none | A timer: one tile. Its name and time are set on a phone or tablet, and the PC rings. |
| `music` | none | The music the PC plays, with its cover and buttons: four tiles wide, two high. |
| `limits` | `limits`: `claude`, `opencode` or `antigravity` | The limits of one AI service and when they reset: two tiles wide. |
| `sleep` | none | Puts this PC to sleep. Its button asks first when the editor sets `confirm`. Restart and turn off are not kinds: the file refuses them. |

Fields that belong to another kind are an error. For example, `command` on a hotkey macro
or `keys` on a command macro stops the host from starting.

A `hotkey` may have a `[macros.to]` table and a `mic` a `[macros.of]` table, each with `command` and optional `args`:
the one program that the button is for. An older version of the app does not read a file with these tables, or with the
kinds `level`, `few`, `timer`, `music` and `limits`. The last three have a `label`, a `group` and a place, and no `icon`
or `color`.

Common fields for every kind:

- `id`: required. Lowercase letters, digits, `-` or `_`, up to 64 characters. Ids must be unique.
- `label`: required. 1 to 48 characters after trimming.
- `description`, `group`: optional text. `group` is the deck the button is in.
- `icon`: optional. A colon and a picture's name, such as `:star`, or a short symbol of at most 4 characters.
- `color`: optional `#RRGGBB`. Defaults to `#5EEAD4`.
- `confirm`: optional. When `true`, the phone asks before the macro runs. Defaults to `false`.
- `timeout_secs`: optional, 1 to 3600. Not written: no time limit. A script with a limit is stopped after
  this time; what it started that has a window of its own stays open. A command macro opens a program, which
  is stopped only if the file gives it a value other than 30. Url and hotkey macros accept it and ignore it:
  no limit closes a browser. In the window a script's limit is **Stop it if it takes too long**; it is
  off unless you turn it on. A running script is ended with **Stop** in the window, or on the phone by holding its button.

Hotkey macros (`kind = "hotkey"`):

- `keys` is a list of 1 to 5 lowercase entries. The entries before the last are modifiers:
  `ctrl`, `alt`, `shift`, or `meta`, each at most once. The last entry is the key.
- The last entry must be a letter (`a` to `z`), a digit (`0` to `9`), `f1` to `f12`, or one
  of: `enter`, `escape`, `tab`, `backspace`, `delete`, `insert`, `home`, `end`, `page_up`,
  `page_down`, `up`, `down`, `left`, `right`, `space`, `volume_up`, `volume_down`, `mute`,
  `play_pause`, `next_track`, `prev_track`, `stop_media`.
- `hold`: optional. When `true`, the keys stay down as long as a finger is on the button (**Hold the keys
  while I press** in the window), for push to talk and the like. Such a button cannot have `confirm`. The
  keys are let go at the latest after 5 minutes, and after 5 seconds without a word from the phone.
- `["volume_up"]` and `["ctrl", "shift", "escape"]` are valid. `["ctrl"]` alone is not, and
  neither is a modifier listed twice.
- Hotkeys need mouse-and-keyboard access on the PC. On Linux, the window's permission notice offers the fix for
  `/dev/uinput` access. On Windows, keys reach ordinary desktop
  windows only (see troubleshooting).
- A paired phone with the Macros (run) scope can run hotkey macros. The Mouse & keyboard
  scope is not needed for them.
- The run record reads `Pressed ctrl+alt+t` after a press. A failed press reads
  "Couldn't press the keys on this PC".

URL macros (`kind = "url"`):

- `url` must start with `http://` or `https://` (the scheme is case-insensitive). Other
  schemes such as `file:` or `javascript:` are rejected.
- The URL has no spaces or control characters, is at most 2048 bytes, and includes a host
  after `://`.
- The host opens the link with `xdg-open` on Linux, `open` on macOS, and
  `rundll32 url.dll,FileProtocolHandler` on Windows. No shell is used. The run is done when this opener
  ends with exit code 0, or when it is still running after 3 seconds, because it has then become the
  browser. An opener that ends with an error before that has failed. The page itself is not checked.
- The browser is on its own: DrawerDeck never closes it, also not when it quits, and it does not say
  whether a page is still open. A press opens the page once more.
- The run record shows only the host name, for example `Opened example.com`. Paths, queries,
  and user information in the URL are never written to the run record or the logs.

Command macros (`kind = "command"`) open a program. The `command` must not be empty, `args` is an
array of strings passed as argv, and `env` maps strings to strings. Commands never run through an
implicit shell.

- The program is on its own once it is open. Quitting or updating DrawerDeck leaves it open. What it
  prints is not read, so **Try it** has no "What it said" for a program; use a script button for that.
- While it is open the button shows "Running" with the time, and **Try it** says "It is open." A second
  press does not start a second copy.
- When it is closed the button says "Done". Only a program that ends with an error within 5 seconds
  has failed; later on any exit code counts as closed.
- Open programs do not count toward the four runs that can go at the same time.
- DrawerDeck does not look for programs it opened before it was started again: their buttons are ready,
  and a press opens whatever the program itself does when it is started twice.

Script macros (`kind = "script"`):

- `interpreter` is one of `sh`, `bash`, `python`, `powershell`, `cmd` or `autohotkey`. The editor
  offers only the interpreters found on this PC. The others are shown disabled, with the reason.
  `python` runs `python3` on Linux. `powershell` runs `pwsh` on Linux and Windows PowerShell on Windows.
  `cmd` and `autohotkey` are for Windows only.
- `script` is the script text, 1 to 16384 bytes of UTF-8. The text is saved in `macros.toml` on this PC
  and is never sent to a phone or written to the logs.
- A run writes the script to an owner-only temporary file, runs it with the interpreter, and deletes the
  file when the run ends. A missing interpreter fails the run with "Interpreter not found on this PC".
  The rules are in [security.md](security.md#script-macros).
- The editor offers an example script for each system. On Linux, `sh` runs `xdg-open "$HOME"`. On
  Windows, PowerShell runs `Start-Process $env:USERPROFILE`, and AutoHotkey v2 sends a key chord.

Level macros (`kind = "level"`) have the table `[macros.level]`:

- `of` says what it sets: `pc` (the volume), `mic` (the level of the default mic), `light` (the brightness of the screen,
  never below 5 percent), `program` (the volume of one program, with `command` and optional `args`) or `keys`.
- `how` is `wheel` or `slider`. `keys` is a wheel only: it presses `right` for each step to the right and `left` for each
  step to the left, and shows no number.
- The volume of a program works while the program plays something. DrawerDeck keeps no level: what you change elsewhere
  on the PC stays.
- `mic`, `program` and `light` work on Linux only for now. The brightness needs KDE or a built-in screen.

Every macro may have the table `[macros.place]`. It says where the button stands in its deck, counted from 0, and how
many tiles it takes. A deck has 4 tiles in a row on the PC, on a tablet and on a phone:

```toml
[macros.place]
at = [2, 0]     # third row, first of 4 tiles
size = [2, 1]   # two wide, one high; a button can also be [1, 1] or [2, 2]
```

Without it a deck fills itself in order. DrawerDeck writes it when a button is dragged or gets another size. A place that
is taken or does not fit moves to the next free one. The places of version 0.2.0 (`phone = ...` and `tablet = ...`) are
still read. Before DrawerDeck writes the new form for the first time, it keeps your file as `macros-before-tiles.toml` in
the same folder: version 0.2.0 does not read the new form, so rename that copy to `macros.toml` if you go back.

One of a few (`kind = "few"`) has the table `[macros.few]` with `outputs`, two to four of them:

- `name` and optional `port` are the sound system's own names of the output. They stay on the PC.
- `label` is the word on the button, 1 to 14 characters, never the same twice. `icon` is its picture.
- A tap changes the default output and nothing else: what plays follows, unless it was tied to an output elsewhere.
- An output that is not connected says so and cannot be chosen. It works on Linux only for now.

The complete runnable examples are
[examples/macros.example.toml](../examples/macros.example.toml).

## 3. Provider setup

Set up only the providers you use; disabled providers can be turned off with `enabled =
false` (they then do not appear in usage snapshots). All provider state is read on the host;
no credentials are sent to the phone.

### Claude (Claude Code credentials)

1. Sign in with Claude Code on the PC so it creates its credentials file. The host reads
   `claudeAiOauth.accessToken` (and optional `subscriptionType`) from:
   - `usage.claude.credentials_path` if set, else
   - `%CLAUDE_CONFIG_DIR%\.credentials.json` if `CLAUDE_CONFIG_DIR` is set, else
   - `%USERPROFILE%\.claude\.credentials.json` (on Linux/macOS:
     `$HOME/.claude/.credentials.json`).
2. If the login is expired or missing, the PC page shows `Sign in needed` with "Claude
   login expired. Open Claude Code to refresh." / credentials not found. Open Claude Code on
   the PC to refresh the login, then tap the refresh icon (or wait for the next poll).
3. The host calls `https://api.anthropic.com/api/oauth/usage` with the bearer token and
   `anthropic-beta: oauth-2025-04-20`. This endpoint is **undocumented by Anthropic** and is
   a community-verified contract as of December 2026, not an official API guarantee. It may
   change; if it breaks, the provider shows an error/stale state rather than fabricated data.

### OpenCode Go

1. Sign in to OpenCode Go with OpenCode on the PC. The host automatically reads the active
   `opencode-go` credential (read-only) from OpenCode's local store:
   - `~/.local/share/opencode/opencode.db` on Linux/macOS
     (`$XDG_DATA_HOME/opencode/opencode.db` if `XDG_DATA_HOME` is set;
     `%USERPROFILE%\.local\share\opencode\opencode.db` on Windows); `OPENCODE_DB`
     overrides the path if set.
   - `usage.opencode.credentials_db` overrides the path if configured (useful for custom or
     nonstandard OpenCode installs).
   The database is only opened read-only and is never created, modified, or migrated. The
   stored key is sent only as a bearer token to the usage endpoint and is never sent to the
   phone or logged.
2. Optional environment override: set the env var named by `usage.opencode.api_key_env`
   (default `OPENCODE_API_KEY`) if you prefer an explicit key. A non-empty env key takes
   precedence over the stored credential even when the store has a key.

   ```powershell
   setx OPENCODE_API_KEY "your-key-here"
   ```

   `setx` updates the persistent user environment, but **only new terminals/windows** see
   it. Open a new terminal before starting DrawerDeck. To set it only for the current
   session, use `$env:OPENCODE_API_KEY = "your-key-here"` instead.
3. On each fetch the host uses the env key if set, otherwise the stored key, and calls
   `https://opencode.ai/inference/go/v1/usage` with a bearer token. If neither is available,
   the page shows `Sign in needed` with "OpenCode Go API key is unavailable. Set
   OPENCODE_API_KEY on the host or sign in to OpenCode Go." If a stored key is rejected
   (401/403), sign in to OpenCode Go again or update the key env var on the host; if an env
   key is rejected, update that env var. After changing an env var, open a new
   terminal/restart the host.

### Antigravity

1. Install Antigravity CLI **1.5.22 or newer** so `agy usage --json` exists, and sign in
   with a supported account. Quota usage is **not available with API-key login**; `agy
   usage --json` must be usable from the same environment that runs DrawerDeck.
2. Verify on the PC:

   ```powershell
   agy usage --json
   ```

   The host requires top-level `status == "SUCCESS"`, `command.name == "usage"`, and
   `command.data.groups[]` buckets. It runs the command from `usage.antigravity.command`
   (default `agy`) with arguments `usage --json`, a 15 s timeout, and a 1 MiB output cap.
3. If `agy` is not on PATH for the host process, set `command` to its full path in
   `config.toml`, or ensure it is on PATH before launching DrawerDeck. Missing binary shows
   `Unavailable` with "Antigravity CLI (agy) not found. Install Antigravity CLI 1.5.22+."
   Antigravity CLI versions before 1.5.22 cannot report usage, so the PC page shows them as Not available with a hint to update.

### Usage polling, rate limits and missing providers

The host only asks providers for usage while a phone is on the PC page. With no phone
watching, there are no provider requests and no `agy` runs.

- **Poll intervals:** Claude 300 s, OpenCode Go 120 s, Antigravity 180 s by default. A
  configured `poll_secs` below the minimum (Claude 120, OpenCode 30, Antigravity 60) is
  raised to that minimum, so a config file cannot make the host poll faster than this.
- **When a phone starts watching:** if the last successful reading is younger than the poll
  interval, the host sends the cached reading and makes no request. Otherwise it fetches once.
- **Restarts:** the cache (`cache/usage.bin`) keeps each provider's next allowed check. A
  restart does not clear an active rate-limit wait or fetch a fresh reading that is still
  within its poll interval.
- **Rate limits:** after a provider answers "too many requests", the next attempt waits the
  longer of the provider's `Retry-After` and twice the poll interval. Each further
  consecutive rate limit doubles that wait, adds up to 10 percent random jitter, and is
  capped by `max_backoff_secs` (default 1800). A successful fetch resets the wait. Other
  errors back off from the poll interval, doubling up to the same cap.
- **Manual refresh:** each provider can be refreshed once per `manual_cooldown_secs`
  (default 60). A refresh during a backoff does not call the provider; the phone shows the
  remaining wait instead. Pull to refresh on the phone asks for each provider that is not in the Not
  available state. A provider that is backing off is not called.
- **Not available:** a provider that is not installed or not signed in, and has no cached
  windows, is checked again after `idle_retry_secs` (default 600), not after every poll
  interval. It is shown on the phone as a compact "Not available" row with the host's reason,
  and "Check again" works once per cooldown.
- **Phone buttons:** the refresh icons lock for 30 s after a tap. When the host rate-limits a
  refresh, the icon stays locked for the wait the host gives, and its accessible name reads the
  remaining time. The rate-limit message is "Refresh rate limited; try again in Ns." and it carries
  the seconds in its text, so the phone reads the wait from there.
- **Cards:** the cards show a state badge (`Live`, `Stale`, `Sign in needed` and so on) and a warning
  banner when a provider has a problem. They do not show update times or a countdown to the next
  check.

Check the values in `config.toml` if a provider still returns rate limits. Raising
`poll_secs` and `max_backoff_secs` reduces requests further.

### Live-mode hardware sensors

Base CPU/memory/network/disk metrics come from `sysinfo` and need no extra software.
Hardware sensor collection depends on the platform; `--dev` values are simulated and do
not read real sensors.

**Linux (native, no extra setup):** the host reads `/sys/class/hwmon` directly, read-only
and without root. Temperature (`temp*_input`, millidegrees Celsius), fan (`fan*_input`,
RPM; 0 RPM is preserved), and plausible power (`power*_average`), voltage (`in*_input`),
and clock (`freq*_input`) readings are included with readable labels/groups, for example
`CPU Tctl` (group CPU), `GPU edge` (GPU), `NVMe Composite` (Storage), `CPU fan`/`GPU fan`
(Fans), and Wi-Fi/motherboard/other readings. Unreadable, negative, non-finite, or
implausible values are skipped, and output is capped at 64 sensors.

When `nvidia-smi` is installed locally, the host also runs it, at most every 2 seconds and only while a device
looks at the readings, with a short
(~700 ms) timeout to read the first GPU's temperature, utilization, and memory
(`GPU Core`, usage %, used/total bytes). Missing `nvidia-smi`, failures, timeouts, or
`[N/A]` values silently omit the NVIDIA fields; no output is logged. AMD/Intel GPU hwmon
chips (for example `amdgpu`) still contribute `GPU ...` sensors. On Linux without any
readable sensors, the PC page honestly shows "No temperature or fan sensors reported."

On a laptop whose NVIDIA card can sleep (`power/control` is `auto`), a sleeping card is never asked, because every
question wakes it: the device shows 0% and "Asleep". An idle card is left alone for 45 seconds after ten readings without
load, so that it can fall asleep.

The PC page also shows watts and, on a laptop, the battery (Linux): the chip of an AMD processor with built-in graphics
and AMD graphics cards from `/sys/class/hwmon`, NVIDIA cards from `nvidia-smi`, the battery from
`/sys/class/power_supply`. The energy counter of other processors can be read by the administrator only, so their watts
are left out.

**Windows (optional LibreHardwareMonitor):** temperature, fan, power, load, voltage, and
clock sensors come from a **user-run** LibreHardwareMonitor (LHM) web server:

1. Download and run LibreHardwareMonitor on Windows (run as administrator if you need
   motherboard/CPU sensor access; some sensors require admin/kernel driver access).
2. In LHM: **Options → Remote Web Server → Run**, port `8085` (default), bound to localhost.
3. Verify `http://127.0.0.1:8085/data.json` returns JSON in a browser on the PC.
4. Set `lhm_url` in `config.toml`:

   ```toml
   [system]
   sample_interval_ms = 1000
   lhm_url = "http://127.0.0.1:8085/data.json"
   ```

5. Restart DrawerDeck. The host fetches `lhm_url` each sample with a 2 s timeout and no
   redirects. If LHM is not running or returns invalid data, the PC page still works and
   simply shows no LHM sensors ("No temperature or fan sensors reported." if no native Linux
   sensors exist either). Keep the LHM web server bound to localhost; it has no
   authentication. On Linux, LHM is only fetched if configured and native hwmon sensors are
   appended alongside it; macOS and systems with no sensors show the honest no-sensor state.

## 4. Windows Firewall (private network only)

The default host listens on TCP `47653` on all interfaces. To allow phones on your trusted
private LAN and block public networks, create an inbound rule for the Private profile. In an
**administrator** PowerShell:

```powershell
New-NetFirewallRule -DisplayName "DrawerDeck (Private)" `
  -Direction Inbound -Protocol TCP -LocalPort 47653 `
  -Profile Private -Action Allow
```

Or use **Windows Defender Firewall with Advanced Security → Inbound Rules → New Rule →
Port → TCP → 47653 → Allow the connection → Private only**.

Discovery also needs multicast DNS, which uses UDP port 5353. The host advertises itself on the
Private network and the phone browses for it. If phones never find the PC on their own, check
that inbound UDP 5353 is not blocked on the Private profile. Saved addresses still work without
discovery, so this is not needed for pairing that already succeeded. Do **not** enable the rule for
Public networks, and do not port-forward `47653` on your router. If you change `host.bind`
to another port, allow that port instead and make sure advertised addresses include it.

## 5. Run the host and pair (CLI alternative)

The desktop app in section 0 is the primary way to run the host. The CLI below remains fully
supported, uses the same data files/credentials, and prints the same pairing QR and link in a
terminal instead of a window.

From the repository root (or wherever `deck-host.exe`/your checkout is):

```powershell
# Dev/simulated mode on loopback (emulator or local testing):
cargo run -p deck-host -- --dev --data-dir .deck-dev --bind 127.0.0.1:47653

# Real mode, LAN:
.\target\release\deck-host.exe
# or explicitly advertise the PC's LAN address if auto-discovery picks the wrong NIC:
.\target\release\deck-host.exe --advertise 192.168.1.20:47653
```

On startup the host prints a pairing panel with:

- host name and `host_id`, `Mode` (`Development: simulated usage, sensors, and input`
  or `Live: real providers and PC sensors`), advertised addresses, data dir, config and
  macros paths, and the certificate `SHA-256 fingerprint`;
- a `PAIR A PHONE` block with the steps;
- a terminal QR code for the browser pairing link
  `https://<PC address>:<port>/#pair=<token>&fp=<fingerprint>&host=<id>&name=<name>&addr=<address>`, and the
  single-line `Pairing link: https://...` (the same link the QR encodes);
- the reprint cadence, a reminder that each code is single-use, and a note to approve only
  a phone you just tried to pair.

The QR/token is freshly generated at startup and rotated/reprinted every
`max(pairing_ttl_secs - 60, 30)` seconds (240 s at the default 300 s TTL). The previous
token becomes invalid immediately on rotation; the printed QR/link always corresponds to the
currently active token. Leave the terminal open; pairing notifications and audit logs also
appear there. Stop the host with Ctrl+C.

When a phone submits a valid pairing request, it receives `PairPending` and the terminal
prints:

```text
PAIRING REQUEST

Device            <device name>
Address           <ip:port>
Requested access  Usage limits
                  PC metrics
                  Macros (view)
                  Macros (run)
                  Mouse & keyboard

Only approve if you just scanned or pasted a pairing code from this PC.
Approve this phone? [y/N]
```

Type `y` or `yes` and press Enter to approve; anything else (or closing stdin) denies. A request
left unanswered for two minutes is refused. Until then other pairing requests wait behind it.

### Pairing steps on the phone

1. Connect the phone or tablet to the **same LAN/Wi-Fi as the PC** (guest/AP isolation can block this).
2. Open the camera app and scan the QR code shown on the PC window or terminal. The camera opens the
   `https://` browser pairing link, and the browser pairs. The first time, the browser shows a certificate
   warning; open the details and continue to the page. The web page shows the certificate note once per
   browser.
3. Or type the address into the browser yourself: copy the pairing link from the PC window and paste it into
   the browser's address bar.
4. The page shows "Waiting for approval on your PC...". Approve the request on the PC (above). If you deny,
   the page shows that the pairing was denied, and you can retry with a fresh QR. A phone that is already
   paired to this PC shows an "already paired" note instead of pairing again.
5. After approval the browser saves the pairing, reconnects by signing the auth challenge, and opens the
   home screen.

## Use DrawerDeck in a browser

The PC serves the phone and tablet pages on its port. Any browser on the same network can use them, with nothing
to install. Browser access is always on.

1. Start DrawerDeck on the PC. The **Devices** section shows the code. Scan it with the phone's or tablet's camera
   app, or press **Copy link** and paste the link into the browser. The link has the form
   `https://<PC address>:<port>/#pair=<token>&fp=<fingerprint>&host=<id>&name=<name>&addr=<address>`. The code is
   single-use and expires, so use the one that is showing now.
2. Or open the browser's **Scan code** on the connect page: its camera reads the code on the PC's screen. A device
   with no camera is told so.
3. The page asks the PC for approval. Press **Allow** in the PC window's Devices section, and only when you just
   opened the link from this PC. A request waits two minutes; after that it is refused.
4. The first visit shows a certificate warning (see below). Continue only from the link you have just opened.
5. The phone opens the Deck. The four tabs are Deck, Music, Touchpad and PC, and Settings opens over them (see
   [Phone and tablet pages](#6-phone-and-tablet-pages)).

**The certificate warning.** DrawerDeck makes its own certificate on the PC, and no browser trusts that certificate,
so the browser warns once for this PC. The connection is encrypted, but the browser cannot check who the PC is. That
check is why the PC asks you to allow the device, and why you should continue only from a link that came from your
own PC window.

**Home screen.** On iPhone and iPad, Settings has a **Home screen** row with **Add**, which explains how to add
DrawerDeck to the home screen from the Share menu. **Full screen** is shown where the browser allows it.

**Browser limits.**

- The PC must be running and reachable. When the connection is lost, the page shows the box "Your PC does not
  answer" with **Connect again**, and it returns by itself when the PC is back.
- Pairing is kept by this browser: a random device key stays in the browser's storage and cannot be exported. Clearing
  the site data forgets the pairing. **Disconnect** in Settings forgets it too, and then asks you to scan the code on
  the PC again. The PC still lists the device until it is removed there.
- Keyboard and touchpad input use the browser's own events, so some keys and gestures may behave differently from the
  phone's own keyboard. Settings, **Gestures**, shows what one, two and three fingers do.
- Only the pages the PC allows in its Pages section show. The Deck is always there.

## 6. Phone and tablet pages

### Phone pages and Settings

The phone has four tabs. Which of the three tabs after the Deck show depends on the PC's Pages section.

The time stands at the top of every page.

- **Deck.** Your decks of buttons; swipe sideways for the next one. The buttons show Sent, Running, Done or Failed after a
  press. A button that asks first shows "Run <name>?" before it runs. Above the decks a phone has a row that you swipe
  sideways: alerts, Processor, Graphics, Memory, your AI limits, the battery of a laptop, AI chats and a running timer.
  **Edit** at its end chooses what stands there and in which order. A tablet has the same at the right, in sections that
  can be switched off and moved, with **Edit** below them.
- **Music.** What is playing, with play, pause, previous, next, seek, shuffle, repeat and mute, and the volume wheel.
  The wheel changes the PC's volume when you drag it or press the arrow keys.
- **Touchpad.** Pointer movement, tap to click, two fingers to scroll, a two-finger tap for a right click, and **Drag**,
  which holds the left button until you press Drag again or leave the page. Three fingers: up shows all windows, down the
  desktop, left and right change the desktop, and a tap is a middle click. A phone shows Touchpad, Keyboard and Numpad as
  three segments; a tablet has the touchpad at the left and the other two at the right.
- **Keyboard** (in the Touchpad tab). A field for text, a Send button, the special keys and the shortcuts.
- **Numpad** (in the Touchpad tab). The keys of a number pad, large; a key held down repeats, and the button beside the
  segments gives it the whole screen. A number is always a number: with Num Lock on the PC gets the numpad's own keys,
  with Num Lock off the numbers above the letters. DrawerDeck never switches Num Lock.
- **PC.** The readings (Processor, Graphics, Memory and Disk; on Linux also watts, and on a laptop the battery), your AI
  chats, the AI limits with their reset times and whether they last until then, and the power keys. Lock does not ask
  first; Sleep, Restart and Turn off do. The power keys show only while the PC's Power buttons switch is on.

#### Timer

Make one with **New button**, "Control this PC", **Timer**, or type "timer". A tap on the tile opens its list: a name, a
time from 1 minute to 24 hours, and **Start**. Every device shows the same countdown, because the PC counts. When the time
is up the PC rings for at most 30 seconds and shows a message, and the tile flashes with **Tap to stop**; the same stands
first in the row at the top of every deck. A tap on any device ends it. Quitting DrawerDeck ends its timers, and asks
first. With no sound tool on Linux the message and the tile still say that the time is up.

#### Alerts

An alert is one line: an AI chat waits for your answer, is done or has failed, or a script button has failed. What waits
for you is amber and stands first. A tap opens the AI chats on the PC page, or clears the alert when it only tells you
something; **Clear** in the list of all alerts clears those too. A device gets only what it may see anyway, and never what
a chat or a script says. The PC keeps at most 30, for a day at the longest, and none after it quits.

#### Keep awake and the calm clock

**Keep awake** in the phone's Settings keeps the screen on while the page is open and the PC is connected. After 5 minutes
without a touch the page turns black with a dim clock, the song that plays, a running timer and a word when a chat waits.
From 22:00 to 7:00 it shows only the time, very dark. The first touch only wakes the page. **Calm clock** switches it off.
On an iPhone it takes one touch after the page was opened, because iOS asks for one.

The **Settings** sheet opens over the tabs, from the gear in the header. It has these rows:

- **Full screen**, where the browser allows it.
- **Home screen**, with **Add**, on iPhone and iPad and where the browser allows it.
- **Keep awake** and **Calm clock**, see above.
- **Pointer speed**, for the touchpad.
- **Three fingers**, what each of their gestures does on this device.
- **Gestures**, a list of everything your fingers can do.
- **Right side** on a tablet, the sections beside the deck.
- **PC**, the name of the paired PC.
- **Disconnect**, which asks "Disconnect from <PC>?" first.

A PC that does not answer is shown by the box over the tabs, not by a page of its own.

## 7. Troubleshooting

- **Desktop window says "Couldn't start DrawerDeck":** the card shows the exact error. For
  `Couldn't listen on 0.0.0.0:47653: Address already in use`, another host/process owns TCP
  47653. Close it (or set another `bind` in `config.toml`) and click **Retry**. For config or
  macros errors, fix the named file and click **Retry**; no relaunch is needed. Diagnostics
  are appended to `deck-desktop.log` in the data directory.
- **Desktop window shows the amber "Loopback only" banner:** the host is bound to
  `127.0.0.1`, so phones cannot connect. Edit `bind = "0.0.0.0:47653"` in `config.toml` (or
  launch with `--bind 0.0.0.0:47653`), then close and reopen the window (or use **Retry** only
  when the host is in the error state). `--dev` intentionally defaults to loopback.
- **Desktop pairing request never appears / phone waits:** keep the DrawerDeck window open
  and check its **<name> wants to connect** card; the approval gate serializes requests, so answer
  Allow or Refuse on the current card first. Closing the window denies a pending request.
- **Windows shows a warning before `DrawerDeck-Setup.exe` or `DrawerDeck.exe` runs:** the files are not
  code signed. Run only a build you made yourself or downloaded from the releases page
  of this project.
- **Pairing link/QR expired or rejected:** the token rotates every
  `max(pairing_ttl_secs - 60, 30)` seconds (240 s default) and expires after
  `pairing_ttl_secs`. Wait for the next QR/reprint in the host terminal (or restart the host)
  and scan/paste the fresh link. Rotating immediately invalidates the old token, so an old
  link cannot be approved; "Pairing code invalid or expired" is deliberately generic. If
  scanning a stale terminal screenshot or copied link, it will fail.
- **Phone cannot reach the host / "Could not reach the host at any listed address.":**
  confirm phone and PC are on the same LAN and that client isolation is off. Ensure the host
  binds an address the phone can reach (`0.0.0.0:47653`, not `127.0.0.1:47653`; loopback is
  only for local/emulator testing). Check the `Addresses` lines in the pairing panel; if the
  discovered LAN IP is wrong (VPN/virtual adapters), pass `--advertise <pc-lan-ip>:47653` or
  set `host.advertised_addrs` and re-pair/scan a fresh QR. Allow inbound TCP 47653 on the
  Windows Firewall **Private** profile and confirm the network profile is Private. If the phone
  never finds the PC, see [Discovery and its limits](#discovery-and-its-limits).
- **The browser shows a privacy warning on the first visit:** this is expected. This PC issues its
  own certificate, so the browser warns you before it trusts the page. Open the details and
  continue to the page.
  The connection is still encrypted, and the PC still asks you to approve the browser. Only
  continue when the link came from your own PC window. The pairing page shows this note once per
  browser, and the PC window's pairing steps say the same.
- **The touchpad does not move the pointer in a phone browser:** use one finger on the pad and keep
  the finger on the pad while dragging. Two fingers scroll. The page uses the browser's own pointer
  and touch events. Record the browser, phone and what happened for [smoke-test.md](smoke-test.md).
- **Scanning the QR code on the phone does nothing with the camera app:** the camera app should open the
  `https://` browser link. If it does not, copy the pairing link from the PC window and paste it into the
  browser's address bar. On iPhone, choose Add to Home Screen from the Share menu if you want full screen.
- **"Denied on host":** the operator answered anything other than `y`/`yes` (or stdin
  closed) in the CLI, or clicked **Refuse** in the desktop window (closing the window while a
  request is pending also denies). Start pairing again with a fresh QR and approve.
- **"No answer on the PC. Try again.":** nobody answered within two minutes. Start pairing again,
  with a fresh QR if the old one has expired.
- **Another pairing waits:** the pairing gate serializes approvals. Answer the prompt/card, or
  wait up to two minutes for it to be refused.
- **"Authentication failed" / stale pairing after host changes:** if the device was removed
  from `devices.json` or the stored key no longer matches, the host returns authentication
  failure. If the host identity/certificate was deleted/regenerated, the phone fails the TLS
  pin before opening the socket and keeps reconnecting; there is no separate re-pair flow
  without Forget. In either case on the phone open **Settings** and press **Disconnect** in Settings, then pair again
  with a fresh QR. On the host, verify `devices.json` and `identity/host.json` were not
  unintentionally deleted/regenerated.
- **Provider shows "Sign in needed" / stale:** for Claude, sign in/refresh in Claude Code and
  confirm the credentials path (or set `credentials_path` / `CLAUDE_CONFIG_DIR`); for
  OpenCode, sign in to OpenCode Go on the PC so OpenCode's local store has an active
  `opencode-go` credential (the host reads it read-only), or confirm `OPENCODE_API_KEY` /
  the configured `api_key_env` is set in the environment of the terminal/window that
  launched DrawerDeck (after `setx`, open a new terminal) and the key is valid; for custom
  OpenCode installs set `usage.opencode.credentials_db`; for
  Antigravity, confirm CLI 1.5.22+, a non-API-key login with quota access, and that `agy
  usage --json` succeeds from the same environment. Check the host terminal logs and the
  provider's message on the PC page. Cached windows remain visible marked `Stale` when
  refresh fails. A manual refresh is limited to once per `manual_cooldown_secs` (60 s by default)
  per provider, and a refresh during a provider's rate-limit wait is refused until the wait ends.
- **Live-mode sensors missing or show "No sensor":** `--dev` always shows simulated mock
  values; live mode reads real sensors. On **Linux**, confirm `/sys/class/hwmon/hwmon*`
  exists and is readable (no root is required; the host reads `name`, `temp*_input`/
  `*_label`, `fan*_input`/`*_label`, and optional power/voltage/clock files). For NVIDIA GPU
  temp/util/memory, confirm `nvidia-smi --query-gpu=temperature.gpu,utilization.gpu,memory.used,memory.total,power.draw --format=csv,noheader,nounits`
  works in the same environment as the host; if it is missing/fails/times out, NVIDIA fields
  are simply omitted while AMD/Intel hwmon sensors and the rest of the snapshot still work.
  On **Windows**, confirm LibreHardwareMonitor is running with the Remote Web Server
  enabled, the URL matches `system.lhm_url` (default `http://127.0.0.1:8085/data.json`),
  `http://127.0.0.1:8085/data.json` loads in a PC browser, and run LHM as administrator if
  temperatures/fans require it. Base CPU/memory/network/disk still work without sensors, and
  platforms with no sensors (such as macOS) honestly show "No temperature or fan sensors
  reported."
- **Input does nothing on Windows:** clicks/keys only work on ordinary desktop windows; UIPI
  blocks elevated windows, and the secure desktop (UAC/lock screen) is not reachable. Confirm
  the device was granted `input control` at pairing.
- **The notice says the touchpad and keyboard need your permission (Linux):** press **Allow** and approve the prompt,
  or run the manual steps in section 0. The tarball installer does not install the udev rule, so
  this row is the usual way to set it up after a tarball install. Check that `/dev/uinput` is
  writable afterwards with `ls -l /dev/uinput`, and that the active user has an ACL on it with
  `getfacl /dev/uinput`.
- **Phone shows "Not available" for a provider:** the host could not find a usable login or CLI for
  that provider. The row shows the host's reason. The host checks the provider again after
  `idle_retry_secs` (600 s by default), and **Check again** works once per cooldown.
- **Phone label reads "Looking for this PC on your network":** the saved address failed and the
  phone is browsing with mDNS. It stops when the connection is ready again. If the label stays,
  check the notices in the PC window, then the discovery limits in section 0.
- **Desktop binary panics with a message about a missing library:** the plain `drawerdeck` binary and
  the tarball's installed binary do not check for desktop libraries. Install the packages listed in
  section 0 for your distribution, or run the AppImage, whose launcher prints them.
- **Input does nothing on Linux:** real mode (without `--dev`) needs write access to
  `/dev/uinput` for the user running DrawerDeck (`[ -w /dev/uinput ]` should succeed; grant
  it with a udev ACL or `input` group membership, then restart the host). Without access the
  host falls back to an unsupported no-op sink. Check `/proc/bus/input/devices` for
  `Deck Virtual Mouse` and `Deck Virtual Keyboard` after startup (these are the device names the host creates), and confirm the paired
  device has `input control` scope. `--dev` always uses mock input. Linux text input is
  printable ASCII plus newline/tab only; non-ASCII characters are rejected (special keys
  and shortcuts still work). Virtual uinput devices work under KDE Wayland and X11 at the
  compositor level; secure/locked sessions or exclusive grabs may still block input.
- **Camera scanner unavailable:** the camera app may need permission, or type the pairing link into the browser
  by hand.
- **A pinned version/toolchain fails to resolve or build:** stop and ask the user before
  changing versions; the project versions (Rust 1.100.1 and the library pins) are frozen. `scripts/check.sh` runs the Windows
  GNU target check when `x86_64-w64-mingw32-gcc` is present (it passes here with mingw
  16.2.0) and prints a clear `SKIPPED` line otherwise; never install toolchains
  automatically.
- **Windows build fails during `ring` with a missing C compiler/headers:** ensure the MSVC
  Build Tools are installed for the default `x86_64-pc-windows-msvc` toolchain when building
  natively on Windows. On Linux, the Windows GNU target check requires
  `x86_64-w64-mingw32-gcc` (and the Windows headers it needs for `ring`); it is skipped when
  unavailable. Passing that type-check does not verify Windows runtime or hardware behavior.
