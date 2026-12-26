# Compatibility

## The PC

| System | What you need |
|---|---|
| Windows 10 and 11 | 64-bit |
| Linux | 64-bit (x86_64), glibc 2.31 or newer: for example Debian 11, Ubuntu 20.04, Fedora 32, or anything later. X11 or Wayland, with OpenGL |

The Linux packages:

| File | For |
|---|---|
| `DrawerDeck-x86_64.AppImage` | Any distribution. It says which library is missing, if one is |
| `drawerdeck_<version>_amd64.deb` | Debian, Ubuntu, Linux Mint and their relatives |
| `drawerdeck-<version>-linux-x86_64.tar.gz` | Any distribution, installed without root into `~/.local` |

A few buttons depend on what the system offers, such as the brightness. The setup guide has [the list](setup.md#what-works-where).
Buttons for one program only are experimental and may not work in all programs.

## The phone or tablet

A phone or tablet with an up-to-date browser, on the same network as the PC. There is no app to install. The page needs
JavaScript modules, WebSocket and Web Crypto, which every current browser has.

- **Scan code** needs a camera and your permission for it. Without a camera, open the code's link with **Copy link** on
  the PC.
- **Full screen** is not offered where the browser does not have it, for example on an iPhone.
- **Vibration** works where the browser has it: on Android, not on an iPhone or iPad.
- **Keep awake** works where the browser can keep the screen on. An iPhone wants one touch after the page was opened.

## AI limits and AI chats

| | Limits | Chats |
|---|---|---|
| Claude | Signed in with Claude Code on the PC | Claude Code |
| OpenCode | OpenCode Go, with its API key | OpenCode |
| Antigravity | The `agy` program, version 1.5.22 or newer, signed in with an account | Antigravity |

## Before a release

The automated checks run on every change: `scripts/check.sh`, `scripts/verify-web.sh`, `scripts/verify-linux-matrix.sh`
(eight Linux distributions) and `scripts/verify-windows-wine.sh`. Real PCs, phones and tablets are checked by hand with
the [release checklist](smoke-test.md).
