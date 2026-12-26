#!/usr/bin/env bash
# Run the desktop action tests (the KDE shortcut service) against a pretended service in Docker.
#
#   1. Build the host's test program in the Debian 11 builder image.
#   2. Run its shortcut bus tests in a Debian 12 container with its own private session
#      bus (dbus-run-session).
#
# The containers get no --privileged, no /run/user, no host session bus socket
# and no devices. The repository is mounted read-only. No key is pressed and no desktop is switched.
#
# Usage: packaging/verify/run-kde-desktop-check.sh
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd -- "$SCRIPT_DIR/../.." && pwd)"

BUILDER_IMAGE="${DECK_DOCKER_IMAGE:-deck-linux-portable-builder}"
REGISTRY_VOLUME="${DECK_CARGO_REGISTRY_VOLUME:-deck-portable-registry}"
TARGET_VOLUME="${DECK_CARGO_TARGET_VOLUME:-deck-portable-target}"
RUNTIME_IMAGE="${DECK_KDE_RUNTIME_IMAGE:-debian:12}"
WORK_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/deck-build/kde-desktop-check"

mkdir -p "$WORK_DIR"
rm -f "$WORK_DIR/host_tests"

echo "==> building the host's tests in $BUILDER_IMAGE"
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
        built=$(cargo test --locked -p deck-host --lib --no-run 2>&1 | tee /dev/stderr \
            | sed -n "s/^ *Executable .*(\(.*\))$/\1/p" | tail -1)
        install -m 0755 "$built" /out/host_tests
        chown "${HOST_UID:-0}:${HOST_GID:-0}" /out/host_tests
    '

echo "==> running the bus tests in $RUNTIME_IMAGE on a private session bus"
docker run --rm \
    -v "$WORK_DIR:/check:ro" \
    "$RUNTIME_IMAGE" \
    sh -euc '
        export DEBIAN_FRONTEND=noninteractive
        apt-get update -qq >/dev/null
        apt-get install -y -qq --no-install-recommends dbus-daemon >/dev/null
        exec dbus-run-session -- /check/host_tests --ignored --test-threads=1 input::kde::bus_tests
    '
