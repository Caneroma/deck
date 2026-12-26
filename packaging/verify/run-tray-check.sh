#!/usr/bin/env bash
# Check the icon beside the clock against a pretended tray inside Docker.
#
#   1. Build deck-desktop in the Debian 11 builder image, so the binary links
#      glibc 2.31 and also runs on Debian 12.
#   2. Start a Debian 12 container with its own screen (Xvfb and openbox) and its
#      own private session bus (dbus-run-session), and run tray-fake-panel.py.
#      It starts the app with no device (the pretended count is read from a file,
#      OPEN_DECK_DEVICES_FAKE_FILE, a debug build only), reads the icon's menu the
#      way KDE does, lets pretended devices come and go while the app runs, opens
#      "Devices ..." and clicks "Disconnect", clicks "Open DrawerDeck" and "Quit",
#      restarts the pretended tray and takes it away.
#
# The containers get no --privileged, no /run/user, no host session bus socket
# and no host display. The repository is mounted read-only. Nothing here reads or
# writes the desktop session. Output goes to stdout only.
#
# Usage: packaging/verify/run-tray-check.sh
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd -- "$SCRIPT_DIR/../.." && pwd)"

BUILDER_IMAGE="${DECK_DOCKER_IMAGE:-deck-linux-portable-builder}"
REGISTRY_VOLUME="${DECK_CARGO_REGISTRY_VOLUME:-deck-portable-registry}"
TARGET_VOLUME="${DECK_CARGO_TARGET_VOLUME:-deck-portable-target}"
RUNTIME_IMAGE="${DECK_TRAY_RUNTIME_IMAGE:-debian:12}"
WORK_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/deck-build/tray-check"

if ! command -v docker >/dev/null 2>&1; then
    echo "ERROR: docker is required for this check" >&2
    exit 1
fi

mkdir -p "$WORK_DIR"
rm -f "$WORK_DIR/deck-desktop"

echo "==> building deck-desktop in $BUILDER_IMAGE (Debian 11, glibc 2.31)"
docker run --rm \
    -e HOST_UID="$(id -u)" \
    -e HOST_GID="$(id -g)" \
    -v "$ROOT_DIR:/work:ro" \
    -v "$REGISTRY_VOLUME:/usr/local/cargo/registry" \
    -v "$TARGET_VOLUME:/target" \
    -v "$WORK_DIR:/out" \
    --workdir /work \
    "$BUILDER_IMAGE" \
    bash -euo pipefail -c '
        cargo build --locked -p deck-desktop
        install -m 0755 /target/debug/deck-desktop /out/deck-desktop
        chown "${HOST_UID:-0}:${HOST_GID:-0}" /out/deck-desktop
        echo "==> built /out/deck-desktop"
    '

echo "==> running the check in $RUNTIME_IMAGE on a private screen and session bus"
docker run --rm \
    -v "$WORK_DIR:/check:ro" \
    -v "$SCRIPT_DIR:/verify:ro" \
    "$RUNTIME_IMAGE" \
    sh -euc '
        export DEBIAN_FRONTEND=noninteractive
        apt-get update -qq >/dev/null
        apt-get install -y -qq --no-install-recommends \
            dbus-daemon dbus-bin python3-dbus-next xvfb xauth openbox wmctrl xdotool \
            libgl1 libegl1 libgl1-mesa-dri libx11-xcb1 libxcursor1 libxi6 libxrandr2 \
            libxkbcommon0 libxkbcommon-x11-0 >/dev/null
        Xvfb :99 -screen 0 1600x1000x24 -nolisten tcp >/tmp/xvfb.log 2>&1 &
        export DISPLAY=:99
        sleep 1
        openbox >/tmp/openbox.log 2>&1 &
        sleep 1
        exec dbus-run-session -- python3 /verify/tray-fake-panel.py
    '
