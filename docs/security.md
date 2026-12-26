# DrawerDeck security model

This document describes what DrawerDeck protects against, what it deliberately does not,
and the exact operator procedures for the current code.

## Threat model

**In scope:**

- Malicious devices or apps on the same LAN trying to connect without pairing, replay a
  pairing token, impersonate the host, or authenticate as another phone.
- Passive or active network attackers on Wi-Fi (certificate pinning, TLS 1.3, signed nonce
  challenges, no user data sent in clear).
- A lost or stolen paired phone being used by someone else to reach the PC.
- A malicious client that ignores the web client's UI limits (the host enforces scopes,
  confirmation, busy checks, and input validation).
- Accidental secret leakage into protocol errors, logs, or macro metadata.

**Out of scope:**

- A compromised PC (including malicious host config/macros or a PC already under attacker
  control).
- A compromised phone or browser profile that can use the stored device key.
- Physical coercion or shoulder-surfing the QR code or terminal approval.
- Protecting the PC from the operator's own approved macros.
- Remote access over the internet: there is no cloud relay, port forwarding, or VPN built in.

## Transport and host authentication

- The host generates and persists a self-signed ECDSA P-256 certificate (valid ten years) and
  private key under `<data-dir>/identity/host.json`. `host_id` is a UUID v4 assigned once;
  regenerating the identity requires re-pairing all phones.
- `deck-host` serves **TLS 1.3 only** (rustls, ring provider, no client certificates). The
  WebSocket endpoint is on the same port (default `47653`).
- The pairing QR/URI contains `fp`, the lower-case SHA-256 of the host certificate DER. The
  browser cannot pin a certificate, so it warns once on the first visit (see the browser pairing
  section). A changed host certificate requires re-pairing.
- No system CA store is used. No plaintext WebSocket or fallback transport exists.

## Device authentication

- The browser generates a non-extractable ECDSA P-256 key pair kept in IndexedDB
  (`web/public/js/core/keys.js`). Its X.509 SubjectPublicKeyInfo DER is registered on
  the host at pairing. The private key never leaves the browser's key store.
- Pairing binds the new key to the host's fresh 32-byte `server_nonce` and the one-time QR
  token in the transcript
  `deck-pair-v1\n<token>\n<server_nonce_hex>\n<public_key_spki_base64url_nopad>`.
- Each later connection sends a `ClientAuth` signature over
  `deck-auth-v1\n<device_id>\n<server_nonce_hex>\n<client_nonce_hex>` with fresh server and
  client nonces. Signatures are ASN.1 DER ECDSA P-256 with SHA-256 (see
  [protocol.md](protocol.md#signatures)).
- The host stores only the device's public key and granted scope numbers. Unknown device
  IDs, bad nonce/signature lengths, and bad signatures all receive the same generic
  `AuthResult { ok: false, reason: "Authentication failed" }` and close.

## Pairing gates

A phone is paired only if **all** of these succeed:

1. It possesses a currently active QR token (32 random bytes, 64 lower-case hex chars).
2. The token is unexpired (`host.pairing_ttl_secs`, default 300 s) and not rotated away.
   The host reprints and rotates the token every `max(pairing_ttl_secs - 60, 30)` seconds
   (default 240 s), immediately invalidating the previous token. A new token also appears as soon as one has been used.
3. It supplies a valid SPKI public key, valid non-empty requested scopes (no
   `SCOPE_UNSPECIFIED`), a valid trimmed device name (1..=64 chars), and a valid signature
   over the pairing transcript for this connection's server nonce.
4. A human at the PC explicitly approves the request: in the CLI, `y` or `yes` at the
   terminal prompt (anything else, or EOF, denies); in the desktop app, an explicit click on
   **Allow** in the request card (clicking **Refuse**, closing the window, or quitting
   denies). No answer within two minutes denies too. Nothing is auto-approved.

Implementation details and prototype limits:

- Token comparison is constant-time; a single-use token is consumed only after the device
  is persisted, and pairing verification, approval, persistence, and consumption are
  serialized behind one server-wide gate so two concurrent requests cannot both use one
  token. A second concurrent request waits behind the gate and is rejected once the token
  is consumed.
- Invalid/expired token, bad signature, bad scopes, or bad key all return
  `PairDecision { accepted: false, reason: "Pairing code invalid or expired" }`; denial
  returns `PairDecision { accepted: false, reason: "Denied on host" }`. Neither reveals which
  verification factor failed.
- The **first envelope** after `ServerHello` must arrive within 10 seconds or the connection
  closes. TLS accept and the WebSocket HTTP upgrade each time out after 5 seconds, so a
  client that completes TCP/TLS but stalls the upgrade cannot hold a socket or task
  indefinitely.
- A request waits at most two minutes (`APPROVAL_TIMEOUT` in `crates/host/src/pairing.rs`) for
  an answer, counted from when it is shown, not while it waits behind another request. The
  server enforces this for every approver: from the deadline on the answer is ignored, nothing
  is stored, the token is not consumed, the gate is released, and the device receives
  `PairDecision { accepted: false, reason: "No answer on the PC. Try again." }`. The reason says
  nothing about the credentials, which had already passed.
- The approver cannot be cancelled, so each one also stops waiting at the deadline. The window
  drops the request card. The command-line host discards everything typed at the terminal before
  a prompt, half-typed lines included (answers piped in before the first request are not typed and
  still count). After a request has run out it also ignores the next line and asks again, so a
  late "y" cannot approve a later request.
- The web client bounds each connect/handshake attempt to about 10 seconds, including
  TLS/WebSocket setup (before the socket opens), awaiting `ServerHello`, awaiting the pair
  response, and awaiting `AuthResult`. On expiry it closes/cancels the socket and fails the
  attempt (next candidate, pairing failure, or paired reconnect/backoff). After the host
  sends `PairPending`, the phone runs no timer of its own: the host answers within two
  minutes.
- During pairing, the phone also requires `ServerHello.host_id` to match the QR payload
  `host` binding before sending `PairRequest`; paired authentication keeps its existing
  stored-pin/device-auth checks.
- The host terminal or desktop window displays the requesting device name, requested
  scopes in plain names, and remote address. Anyone with access to the host terminal/window
  can approve; protect the PC session.
- **Desktop window approval:** `crates/desktop` wraps the same server and pairing gates; it
  does not weaken or bypass them. `GuiApprover` implements the existing `PairingApprover`
  trait: it sends only sanitized display copies (device name ≤64 chars, address ≤96 chars
  with control/bidi characters removed; the full scope list) over a `std::sync::mpsc` channel
  to the GUI and blocks on a one-shot reply channel inside the server's `spawn_blocking`
  task, so the Tokio runtime and pairing gate are never blocked on a GUI thread. The window
  shows the card at the top of the content with amber emphasis, the trust cue "Only allow
  if you just scanned or pasted a pairing code from this PC.", and separate **Allow** /
  **Refuse** buttons. **Allow** stays off for one second after a request takes the card, and each
  request's buttons are separate controls, so a click aimed at an earlier card cannot approve the
  next one. Only an explicit click replies `true`; the server's pairing gate already
  serializes requests (additional queued approvals are shown one at a time, defensively
  behind a `VecDeque`). A dropped reply channel (for example closing the window while a card
  is pending) makes the receive fail and returns `false`, denying the phone, and the GUI sends
  `false` to any pending card during shutdown before joining the host thread. Closing the
  window stops the in-process host and releases its listening port; the same core server,
  identity, certificate, `devices.json`, scopes, and data directory are used as the CLI.

### One-scan pairing

The pairing QR encodes the browser pairing link and carries the pairing fields in its URL fragment:
`pair` (the token), `fp` (the certificate fingerprint), `host`, `name` and one `addr` per advertised
address. Browsers never send the fragment to the server. The browser opens that link and pairs directly,
with the same single-use token, device signature, explicit owner approval and certificate fingerprint rules.

### Duplicate devices

Approving a pairing whose device name matches a device already paired replaces that older entry, and
the old key is revoked. The approval card says so before the owner approves. The device list shows when
each device was last seen.

## Scopes

Scopes are granted per device from the phone's requested list during pairing (the web client
requests all five). They are persisted in `devices.json` and checked on the host for every
request and input event; the phone UI is not a security boundary.

| Scope | Value | Allows |
|---|---|---|
| `SCOPE_USAGE_READ` | 1 | `Watch`/`Unwatch` `STREAM_USAGE`, `RefreshUsage` |
| `SCOPE_SYSTEM_READ` | 2 | `Watch`/`Unwatch` `STREAM_SYSTEM` |
| `SCOPE_MACROS_READ` | 3 | `Watch`/`Unwatch` `STREAM_MACROS` |
| `SCOPE_MACROS_RUN` | 4 | `RunMacro` |
| `SCOPE_INPUT_CONTROL` | 5 | `InputEvent` (touchpad, keyboard, text) |
| `SCOPE_SYSTEM_POWER` | 6 | `SystemPower` (power off, suspend, restart, lock) |

`Ping` requires any authenticated non-unspecified scope. `Watch`/`Unwatch` require the scope
matching the requested stream; `Unwatch` with a valid stream but missing scope returns
`PERMISSION_DENIED`. There is currently no host CLI to edit scopes after pairing; change
`scope_numbers` in `devices.json` with the host stopped, or re-pair.

Hotkey macros run under `SCOPE_MACROS_RUN` and do not check `SCOPE_INPUT_CONTROL`. The PC owner
writes each chord in `macros.toml`, and a phone can only trigger the macros that are defined there.
A phone with the macro run scope can therefore press any chord that the owner has written, including
the media keys that the owner added as Keys buttons, but it cannot send a chord that is not in `macros.toml`.
See [Macro kinds and the scopes they need](#macro-kinds-and-the-scopes-they-need).

The page layout stream (`STREAM_CONFIG`) needs no scope. Its message holds only page ids and an enabled
flag, so there is no secret to protect, and every paired device may watch it. This lets a phone show the
PC's pages without a scope change for phones paired earlier. No wire message changes the layout. Only the
desktop window does, through `layout.toml`, so a phone cannot reorder or hide pages on the PC.

## Credentials and privacy

Host-side provider credentials stay on the PC. They are never included in wire messages,
protocol errors, or logs, and the phone only receives normalized usage windows and generic
state messages.

- **Claude:** the host reads `claudeAiOauth.accessToken` (and optional
  `subscriptionType`) from the Claude Code credentials file on every fetch:
  `usage.claude.credentials_path` if configured, else
  `$CLAUDE_CONFIG_DIR/.credentials.json`, else `~/.claude/.credentials.json`
  (`%USERPROFILE%\.claude\.credentials.json` on Windows). It calls
  `GET https://api.anthropic.com/api/oauth/usage` with `Authorization: Bearer <token>` and
  `anthropic-beta: oauth-2025-04-20`. The endpoint is undocumented by Anthropic and may
  change; error messages include only generic guidance (for example "Claude login expired.
  Open Claude Code to refresh.") and never response bodies or tokens. Missing/unreadable
  credentials or 401/403 produce `AUTH_REQUIRED`; cached windows remain as `STALE`.
- **OpenCode Go:** on every fetch the host first checks the environment variable named by
  `usage.opencode.api_key_env` (default `OPENCODE_API_KEY`); a non-empty trimmed value is an
  explicit override. Otherwise it reads the active `opencode-go` row (newest `time_updated`)
  from OpenCode's local SQLite store read-only: `usage.opencode.credentials_db` if set, else
  `OPENCODE_DB` if non-empty, else `$XDG_DATA_HOME/opencode/opencode.db` if set, else
  `~/.local/share/opencode/opencode.db`
  (`%USERPROFILE%\.local\share\opencode\opencode.db` on Windows). The database is opened
  read-only/no-mutex and is never created, written, or migrated; only the JSON `key` field
  is extracted. The host calls `GET https://opencode.ai/inference/go/v1/usage` with
  `Authorization: Bearer <key>`; the key is never sent to the phone, logged, or echoed in
  errors. Missing/unusable key or 401/403 produce `AUTH_REQUIRED` with static guidance
  naming only the configured env variable (store rejections say to sign in again or update
  it; env rejections say to update it), while fixed/test keys use generic configured-key
  wording.
- **Antigravity:** the host executes the configured `agy` (default `agy` from PATH) with
  arguments `usage --json`, stdin null, a 15 s timeout, and a 1 MiB output cap. On failure, only a
  4 KiB prefix of stderr and stdout is read, to recognise an unsupported CLI or a sign-in prompt. That
  text is never returned or logged.
  Output is parsed for quota windows only; raw output is never returned or logged. Parse or
  exit failures produce generic transient messages.
- **HTTP clients:** provider requests and the optional LibreHardwareMonitor fetch use
  `reqwest` with redirects disabled (so a bearer token cannot follow a redirect to another
  host) and timeouts (15 s provider requests, 2 s LHM fetch). Tokens are sent only to the
  configured provider URL. The default URLs are HTTPS, but overridden `usage.claude.api_url`
  and `usage.opencode.usage_url` values are **not scheme-validated**: a custom `http://` URL
  would send the bearer token over plaintext HTTP. Only override them with `https://` URLs
  you trust.
- **Linux native sensors are local and read-only:** on Linux the host reads world-readable
  `/sys/class/hwmon` sysfs files without root and, when installed, runs the local
  `nvidia-smi` CLI at most every 2 seconds, only while a device watches the readings, with a ~700 ms timeout. No secrets are read; `nvidia-smi`
  stdout is parsed for the first GPU's temp/utilization/memory and raw output is never
  logged. Missing binary, non-zero exit, timeout, invalid UTF-8, or malformed CSV silently
  omits the NVIDIA fields. LHM and Linux sensors are supplementary; base metrics still work
  without them.
- **Dev mode:** `--dev` uses simulated usage/system/input. Real mode never mixes mock data
  into real providers. Mock labels/readings explicitly say simulated; real-mode sensors on
  Linux come only from `/sys/class/hwmon` and optional local `nvidia-smi`.
- **System/input privacy:** system snapshots include hostname, OS, CPU/memory/network/disk
  metrics, and optional hardware sensor readings from LHM and (on Linux) `/sys/class/hwmon`
  plus first-GPU temp/utilization/memory from local `nvidia-smi`. Input events (pointer, key
  chords, typed text) are processed in memory, are not logged, and invalid events are
  dropped without echoing contents. Macro run state, IDs, exit codes, and stale/timed-out
  errors are logged; macro stdout/stderr is **not** logged (the last 8 KiB of it is kept for
  the PC window only; `MacroRun.output_tail` is always empty on what phones receive).
- **Macro metadata:** `Macro` sent to phones contains only id, label, description, group,
  icon, color, confirm flag, and the icon hash. Command, args, cwd, and env stay on the host.
  The label is what stands on the button: the PC window fills it in with a program's, folder's
  or file's name (never its path) until the owner writes another one.
- **The list of programs** ("Choose a program") is read by the PC window from the desktop
  entries (Linux) or the start menu shortcuts (Windows), and the running processes of the same
  user are looked at to show which are open. The list, the paths, the arguments and what is
  open stay in the window: they are not sent to any device, written to a file or logged. Only
  the program that is chosen is stored, as `command` and `args` in `macros.toml`, and it is
  started with those words, never through a shell. A desktop entry is treated as data that
  may be hostile: names lose control characters and signs that turn or hide text, files and
  icons are read with size limits, and only ordinary files are opened.
- **Folder or file** buttons run `xdg-open` (Windows: `explorer.exe`) with the path as one
  argument. The path is chosen in the desktop portal's file window or written by the owner.
- **Audit logs:** the host logs pairing accept/deny/reject/timeout (with device name/id and
  non-secret reject reason categories), auth failures (device id and reason category),
  permission denials (scope), usage refresh rate limiting, and macro starts/finishes/timeouts.
  It does not log tokens, keys, nonces, typed text, provider response bodies, or full macro
  output. `tracing` verbosity is controlled by `RUST_LOG` (default `info`); avoid `trace`
  level when sharing logs.

## Files and permissions

The data directory defaults to `%LOCALAPPDATA%\deck` on Windows and
`~/.local/share/deck` on Linux (or `--data-dir`). Contents:

```text
config.toml          host/usage/system config (created with mode 0600 on Unix)
macros.toml          host-owned macro definitions (created 0600 on Unix); the previous version is kept as
                     macros.toml.bak, and a save writes macros.toml.tmp first (0600 on Unix)
layout.toml          the PC's page order and enabled flags (created on the first change; 0600 on Unix)
identity/host.json   host id, name, self-signed cert PEM, private key PEM (0600; dir 0700)
devices.json         paired device records: device_id, name, public_key_der (base64),
                     scope_numbers, paired_at_ms (0600 on Unix; atomic temp+rename)
cache/usage.bin      protobuf usage snapshot cache (normalized data, no secrets)
desktop.json         desktop window settings: keep_running_on_close, start_at_login,
                     auto_update_check, power_buttons, last_section (0600 on Unix)
deck-desktop.log     desktop-app diagnostics only (append-only; no tokens, keys, or text)
```

The desktop app uses the same data directory layout and permissions as the CLI (it creates
`config.toml`/`macros.toml` with mode 0600 and `identity/` with mode 0700 on Unix). Its log
file records startup/connection diagnostics and never contains pairing tokens, pairing URIs,
credentials, or typed text.

- On Unix, the identity directory is `0700`, and identity/config/macros/devices files are
  created/rewritten with owner-only `0600` permissions (atomic writes via temp + rename for
  identity and devices). Protect the account and filesystem; the identity file contains the
  TLS private key in plaintext PEM.
- On Windows the prototype relies on the user-profile ACL inherited by
  `%LOCALAPPDATA%\deck`; there is no explicit per-file ACL hardening. Moving the host private
  key into DPAPI/CNG and code-signing the binary are future hardening tasks, **not** claims
  of this prototype.
- The browser keeps the paired host record and the device key in its own storage on the device
  (the key is non-extractable and stays in IndexedDB). Clearing site data forgets the pairing.
- On the host, `devices.json` is the device allowlist. Back it up only if you accept the
  public-key/scope data in it; it contains no private keys.

## Power control and Wake-on-LAN

Power buttons are a separate grant, `SCOPE_SYSTEM_POWER`. Pairing does not request it. The PC owner turns it on with
the **Power buttons** switch in Settings: the switch gives the grant to every paired device, takes it from each one
when it is turned off, and gives it to a device paired while it is on. It is off by default. A phone with the grant can power off, suspend, restart or lock the PC through the host's
power backend. The host does not run a shell for this: Linux asks logind over the system bus without
interaction, and Windows calls the shutdown, suspend and lock APIs. Lock covers only the session of the
user who runs the app. Backend failures return fixed plain
messages.

Treat the grant as strong. A stolen phone that still holds a valid pairing and the grant can power
off or restart the PC, so revoke the grant or remove the phone as soon as the phone is lost.
Turning the grant on or off closes that phone's live connection; the browser client reconnects and
authenticates again, so the new scope applies without a reload. Revoking means the next request is refused. Removing the
phone also deletes its record, as described under the lost-phone procedure below.

Wake-on-LAN is not sent from the browser client, because a browser cannot send UDP broadcast packets.
The phone Wake button is therefore gone. The host still publishes the wake targets (MAC address and
broadcast address) in its system snapshot for native clients, and it cannot check or acknowledge a wake
packet. Because
the packet is plain broadcast traffic, the network cannot authenticate it, and any device on the same
network can send one. The real switch is the BIOS or UEFI setting and the network adapter's wake
option. Turn wake off there if you do not want the PC woken from the LAN.

## Lost or stolen phone

The desktop window can remove a paired device. In **Devices**, press **Remove** and then
**Remove** again to confirm. The window deletes the record from `devices.json` (through the same
atomic write as pairing), closes that phone's live connection, and refuses its next sign-in with the
generic `Authentication failed`. Use this first. Removing all phones with **Remove all** closes
every live connection and requires each phone to pair again, so use it when you cannot tell which
phone was lost. The phone's Forget action does not remove the host record. Without the desktop
window, for example when you run the terminal host, do this:

1. Stop `deck-host` on the PC (Ctrl+C) so no connection can be accepted while editing.
2. Edit `<data-dir>/devices.json` (a JSON array of objects with `device_id`, `name`,
   `public_key_der`, `scope_numbers`, `paired_at_ms`). Remove the lost phone's object (or
   delete the file to remove all devices).
3. Restart `deck-host`. The host loads `devices.json` at startup only. All further login
   attempts from the removed device receive the generic `Authentication failed` result.
4. Optional: restart the host also generates and prints a fresh pairing QR/token, so any old
   pairing link is no longer valid.
5. On any remaining phone you want to keep, the removed record does not affect it; it
   continues authenticating with its own device_id/key. If the host identity file was
   deleted/regenerated, all phones must re-pair.

What **Forget this PC** on the phone does:

- Clears this browser's pairing and device key, and the page returns to the pairing screen. The key
  is replaced on the next pairing, so a later pairing creates a new host-side device record.
- The host keeps the old device entry in `devices.json` until you remove it as above. If the
  phone is lost, always remove the entry on the host.

If you suspect the host identity file leaked, stop the host, delete
`<data-dir>/identity/host.json`, restart (new host_id/certificate/fingerprint), and re-pair
every phone. Old QR links and old pins stop working. On a phone that was already paired, a
changed host certificate fails the TLS pin before the socket opens, so the phone keeps
reconnecting/failing until the user opens the Settings sheet from the gear and taps **Disconnect**,
then pairs with a fresh QR; there is no re-pair flow without Forget.

## Linux input helper (pkexec)

The window's permission notice can give the app access to `/dev/uinput`, which the host needs to create
its virtual mouse and keyboard. The **Allow** button on the notice runs this fixed script as root through
`/usr/bin/pkexec`. The window checks that `/usr/bin/pkexec` exists before it starts anything:

```sh
set -eu
mkdir -p /etc/udev/rules.d /etc/modules-load.d
printf '%s\n' 'KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"' > /etc/udev/rules.d/70-deck-uinput.rules
printf '%s\n' 'uinput' > /etc/modules-load.d/deck-uinput.conf
modprobe uinput
udevadm control --reload-rules
udevadm trigger --subsystem-match=misc --sysname-match=uinput
```

The script is a constant in `crates/host/src/health.rs`. It contains no user input, so the path,
the device name and the rule text cannot be changed from the phone or from a config file. The two
written files match `packaging/linux/70-deck-uinput.rules` and `packaging/linux/deck-uinput.conf`,
and tests check that they match.

What it grants:

- The udev rule tags `/dev/uinput` with `uaccess`. systemd-logind then gives an ACL on that device to
  the user who is logged in on the active local seat. Other local users get no access.
- The modules-load file loads the `uinput` module at boot. The helper does not add a sudoers rule,
  does not start a service, and does not change other devices.
- The administrator password is requested by polkit, not by DrawerDeck.
- The same steps can be run by hand with `sudo`. The commands are in [setup.md](setup.md#linux-the-fix-button-input-access).

The automated tests check the script text, the argument list and the exit-code messages with a fake
spawner. The real polkit prompt is part of the [release checklist](smoke-test.md).

To remove the helper, delete `/etc/udev/rules.d/70-deck-uinput.rules` and
`/etc/modules-load.d/deck-uinput.conf` as an administrator, then run `udevadm control --reload-rules`.
The access on the existing device node may remain until the device is created again, usually after a
reboot.

## Discovery (mDNS)

The host advertises the service `_deck._tcp.local.` on the LAN when it listens on a non-loopback
address and has at least one LAN IPv4 address. The record carries:

- the host name, as the instance name (control characters removed, at most 63 bytes),
- the bound TCP port,
- the TXT records `v=1` and `id=<host id>`,
- the LAN IPv4 addresses. Loopback, link-local, unspecified, multicast and IPv6 addresses are not
  advertised.

Nothing else is advertised: no certificate, no fingerprint, no devices, no scopes and no provider
data. The host checks its addresses every 30 seconds and registers the service again when the set
changes.

The host id is not secret. It is in the pairing QR code, and anyone on the LAN can read it from the
advertisement. The protection is the certificate pin, not the id. The phone accepts a discovered
address only if the certificate there matches the fingerprint saved at pairing. A device that
advertises the right id but presents another certificate is rejected. Such a device can be saved as a
candidate address for one attempt, until the eight-address cap pushes it out.

## Media scopes and artwork

The Music tab uses the scopes that already exist. No new scope was added, so phones paired before
the media work keep their scopes and do not need to pair again.

- `SCOPE_SYSTEM_READ` lets a phone watch the media stream and fetch artwork. Watching shows the
  title, artist, album, the active player, the playback state and the position. Artwork is requested
  by id with `GetMediaArtwork`, so the phone never sends a URL.
- `SCOPE_INPUT_CONTROL` lets a phone send media controls: play, pause, stop, next, previous, seek,
  shuffle, repeat, volume and mute. Controls are the same kind of input as the keyboard and pointer
  events, and the media keys in the keyboard page already need this scope.
  On Linux with KDE, previous and next for a YouTube video (not Shorts, not YouTube Music) press a fixed key when the browser reports
  no previous or next: Alt+Left, and Shift+N (YouTube's next video). The host first looks for the browser
  window that shows this video, by its title and window class (`org.kde.KWin`), and brings it to the front;
  without such a window no key is pressed. The phone cannot choose the key or the window, and titles and
  addresses are not logged. A key goes to the window in front, so a switch to another window in the 200 ms
  between the two would send it there.

A phone without the scope gets `PERMISSION_DENIED` for the stream, the artwork or a control. Controls
are also rate limited to 20 per second per connection (a burst of 20, refilled at 20 a second). A control
above the limit is refused with `RATE_LIMITED` and is not applied.

Artwork. The host fetches artwork itself only when a local player supplies an image URL in its metadata.
On Linux that is the MPRIS `mpris:artUrl` value. On Windows the session supplies the image bytes, and no
URL is fetched. The rules for a URL are these:

- `file://` URLs are read only when the canonical path (after resolving `..` and symlinks) lies under one
  of these roots: the system temporary directory, `$XDG_CACHE_HOME` or `~/.cache`, `~/.local/share`, and
  `$XDG_RUNTIME_DIR`. Roots that do not exist are ignored.
- `https://` URLs are fetched with the shared HTTP client. `http://`, `data:` and any other scheme are refused.
- Redirects are not followed. The request has a 5 second timeout and asks for `image/*`.
- The response must be `image/png`, `image/jpeg`, `image/webp` or `image/gif`. The type is then sniffed
  from the first bytes, and a mismatch with the declared type is refused. Empty data is refused.
- The body is read in chunks and refused above 1 MiB (1,048,576 bytes). Oversized data is never sent
  to a phone.
- The artwork id is the first 16 hex characters of the SHA-256 of the source string. It is not a secret
  and only names the cache entry. The host keeps the eight most recently used images.

The host fetches a URL that a player on the PC supplied. A player that publishes a `file://` or `https://`
artwork URL therefore decides what the host reads or requests, within the rules above. The phone cannot
choose a URL.

Media state is read from the operating system session only while a phone watches the stream. The host does
not use a provider login for media.

## Macro kinds and the scopes they need

| Kind | Scope to run | What the host does | What the phone and logs see |
|---|---|---|---|
| `command` | `SCOPE_MACROS_RUN` | Opens the program in `command` with `args`, `cwd` and `env` from `macros.toml`, using an argument array and no shell. Confirmation and busy checks apply. See [Opened programs](#opened-programs). | Name, icon, colour and state only. |
| `hotkey` | `SCOPE_MACROS_RUN` | Presses the chord in `keys` through the host's input controller. Chords are written by the PC owner. No `SCOPE_INPUT_CONTROL` check is made. A button with `hold = true` keeps them down (see [Held keys](#held-keys)). | Name, icon, colour, state and that it holds. The keys are not sent. |
| `url` | `SCOPE_MACROS_RUN` | Starts the platform opener (`xdg-open`, `open` or `rundll32 url.dll,FileProtocolHandler`) with the link as one argument. Only `http` and `https` links are accepted. The opener is on its own, as an [opened program](#opened-programs) is. | Name, icon, colour and state only. The link, path and query are not logged. The output tail reads `Opened <host>`. |
| `script` | `SCOPE_MACROS_RUN` | Writes the script text to a new file in the temp directory and runs it with an explicit interpreter argv (see below). | Name, icon, colour and state only. The script text, the interpreter and the file path are not sent or logged. What the script printed is not sent. |

### Opened programs

A program that a button opens belongs to the PC, not to DrawerDeck, and so does the opener of a website
button with the browser it may become. Quitting or updating DrawerDeck, or a phone that is lost or removed,
does not close it.

- On Unix it starts in a session of its own, with input and output on `/dev/null`. On Linux 5.11 and newer
  none of the app's open files or sockets go with it. On Windows it gets its own console and process group.
  The Windows behaviour has only been type-checked.
- It gets the environment DrawerDeck has, plus the button's `env`. When DrawerDeck runs as an AppImage, the
  variables the AppImage added for itself (`APPDIR`, `APPIMAGE`, `ARGV0`, `OWD`) are taken out.
- A program has no time limit unless `macros.toml` sets `timeout_secs` to another value than 30. Then its
  process group is killed at the limit, while DrawerDeck runs. A website's opener never has one.
- One button runs at most once at a time. The limit of four runs at the same time is for scripts, links and
  keys, and a run counts towards it only in its first 60 seconds: a phone with the Macros (run) scope can open
  every program button, each once, and can start every script button, four a minute.

### Held keys

A `hotkey` button with `hold = true` keeps its keys down while a finger is on it (`HoldKeys` and
`ReleaseKeys`, `SCOPE_MACROS_RUN`, as pressing it). The host lets the keys go when the device says so, when
its connection ends or it is removed, after 5 seconds without a sign from it, after 5 minutes at the latest,
and when the host ends. A device can only let go of what its own connection holds. A key that would not go up
is tried again every second. On Linux the kernel also lifts every key when the host's virtual keyboard goes,
however the process ended. **Windows keeps an injected key down when the process that pressed it is killed**
(Task Manager, a crash): pressing that key on the PC's own keyboard lifts it. Quitting the app and Ctrl+C on
the console program lift held keys first. The Windows behaviour has only been type-checked.

### Mic, sound, and what buttons show

| Kind | Scope to run | What the host does | What the phone and logs see |
|---|---|---|---|
| `mic`, `sound` | `SCOPE_MACROS_RUN` | Mutes or unmutes with `wpctl`, else `pactl`, as argument lists (Windows: Core Audio). A device name from `macros.toml` that begins with `-` is refused. | Name, icon, colour, the two words and on or off. No device name. |
| `lock`, `sleep` | `SCOPE_MACROS_RUN` | Locks the session or sleeps the PC through the power backend that `SystemPower` uses (logind on Linux, the lock and suspend APIs on Windows). Restart and turn off are not button kinds. | Name, icon, colour. Nothing else. |

### Lock and sleep buttons

A button of kind `lock` or `sleep` is made by the person at the PC, in the PC window, on purpose: it is one
more button, like a key press or a program. So any paired device that holds `SCOPE_MACROS_RUN` may press it,
also when the **Power buttons** switch is off. The switch still guards what a device can ask for on its own:
the `SystemPower` requests. A lock or sleep button does not let a device restart or turn off the PC.
Sleep asks first when the window makes the button, and the host checks the acknowledgement for every button
that asks first. A refused action ends the run as failed with the power backend's plain sentence.

To show that a button is on, muted or running, the host reads the mute of the mic and the sound and the
list of this user's processes (names, the first argument's file name, arguments and control group). It does
so only while a device watches the buttons or the window shows them. What is read stays in memory: it is not
logged or stored, and a device is told only a button's id, on, off or unknown, and two times. The names of
the programs, processes and audio devices are never sent.

### AI chats

With the switch "AI chats" on, a device sees of each chat of Claude Code, OpenCode and Antigravity: the program, the title
(at most 80 characters, without control characters and marks that turn text around), its state, and since when. It never
gets what is written in a chat, a question, a folder or an id of the program, and it cannot answer, stop or start a chat.
Titles can be private, so the switch is off at first; it holds for all paired devices.

### Alerts

An alert of a chat goes only to a device with the chats right, and an alert of a button only to a device with the buttons
right (`MACROS_READ`). The PC reads the chats for alerts only while such a device watches them. An alert holds the
program's name, a word for what happened, and the chat's title or the button's name, which the device could see already.
Never a run's output, a command, a path or an error text, and no alert text is logged.

Alerts from other places, such as GitHub or a script of your own, are prepared in the code but switched off: this version
has no page to switch them on, and it asks GitHub for nothing but updates.

The host asks for a fixed list of columns and fields and keeps nothing on disk. It does not open the files under
`~/.claude` or OpenCode's `service.json`, which holds a password, and it never starts OpenCode's service. Titles are not
logged.

### Levels and outputs

A wheel or a slider sets the sound of the PC, of the mic or of one program, or the brightness of the screen; one of a few
chooses the output. A device can only turn the buttons that the PC's owner made, with `SCOPE_MACROS_RUN`. Names of
programs, sinks, ports and screens stay on the PC and are not logged. Tools are run with an argument array. The
brightness never goes below 5 %. Choosing an output changes the PC's default output and nothing else: no stream is moved,
because the sound server would tie that program to the output for good.

### Keys for one program

A keys button can be for one program. The host brings that program's window to the front, and presses the keys only
after the desktop has said that a window of this program is in front. If that is not proven within a second, nothing is
pressed. One press runs at a time, and a held button keeps its turn until it is let go. The window from before comes
back afterward, unless the person has gone to another window. Between the last look and the key press the focus can
still change, for a few milliseconds.

On KDE the host asks KWin with short scripts of its own. A script holds only a random word, the host's own bus name and
window ids that were checked for their form. It lies in the temp directory in an owner-only file, which is removed after
the question, also after a failure. An answer counts only when it comes from KWin's connection and carries the word of
the question. Window titles are not read.

### The mic of one program

A mic button can be for one program. Only what this program records is muted, never the mic itself and never another
program. The sound server remembers a muted recording and would start the program's next one muted. So the host unmutes
what it muted when it quits, and clears that memory with a recording of the PC's own output that lasts about a quarter
of a second and is thrown away. The mic is not opened for it. What is still owed is kept in `program-mics.json` in the
data directory, owner-only: it holds the names under which the sound server knows the program. After a crash it is made
good at the next start.

## Website icons (not fetched by the app)

The app does not fetch website icons any more. The window and the phones make no request to a website, and a button
shows its picture from the picture library that DrawerDeck carries. A device gets a picture as a small file from the
PC (`/pictures/<name>.svg`), made only from the library's own data. The host still has the code that fetches a site icon and converts it to PNG, and
the `GetMacroIcon` request that serves a stored icon (it needs `SCOPE_MACROS_READ`). No app code calls them now; they
are kept with the protocol and tested.

## Script macros

A script macro (`kind = "script"`) is code that the PC owner wrote, so it is treated like a command macro
with more steps. The points that matter:

- **Who writes scripts.** Only the PC owner, in Your Decks in the desktop window or in `macros.toml`.
  Phones cannot create, edit or read a script. The `Macro` metadata sent to phones has no script text and no
  interpreter.
- **Who can run them.** Any paired device with `SCOPE_MACROS_RUN`. A phone with that scope can run every
  script macro, and the scripts are the owner's own code. The trust boundary is the same as for command
  macros, and the owner should give the macro run scope only to devices they trust.
- **Interpreters.** `sh`, `bash`, `python` (`python3` on Linux), `powershell` (`pwsh` on Linux) are offered
  where they are installed. `cmd` and `autohotkey` are Windows only. The run is the interpreter's argv with the script
  file as an argument, and no shell in between. A missing interpreter fails the run with "Interpreter not found on this PC".
- **Temp file.** The script is written with create-new (it never overwrites a file) to
  `<temp dir>/<run id>.<extension>`. On Unix the file is owner-only (`0600`). On Windows it lives in the
  per-user temp directory and relies on that directory's permissions, as the rest of the prototype does. The
  file is removed when the run ends, including after a failed write. If the host process is killed during a
  run, the file can stay in the temp directory until the system clears it.
- **Limits and stopping.** A script has no time limit unless its button has `timeout_secs`. A person ends a
  running script with **Stop** in the window or by holding its button on a device that may press it
  (`StopMacro`, `SCOPE_MACROS_RUN`); a written limit ends it the same way. The script and what it started that
  has no window of its own get `SIGTERM`, and `SIGKILL` three seconds later (on Windows they are ended at
  once). On Linux a script runs in a session of its own. Left alone are: everything in another session, and
  every program connected to the display server (Wayland or X11, asked of the kernel), with what it started.
  A process whose open files cannot be seen is left alone too. Quitting DrawerDeck ends the script's own
  process only. A program the script opened may go on printing into the pipe it was given: a `cat` of its own
  reads it, and ends when nobody prints any more. The
  last 8 KiB of what it printed is kept. No extra environment variables are added. The script text is capped
  at 16384 bytes.
- **Logs.** The host logs the macro id, kind, run id, state and exit code. It does not log the script text, the
  file path or the output. The output tail, up to 8 KiB, stays on the PC for the window's "What it said":
  the run list that phones receive has it empty.
- **The desktop Test button.** **Test on this PC** in the editor runs a saved, unchanged script on this PC
  without the phone's confirmation step. Only someone at the PC can press it.

The reason for the hotkey row is the trust boundary. Only the chords written in `macros.toml` exist. The
phone can only trigger those macros, so it does not need the input scope to press a chord the owner
already defined. The owner who writes `macros.toml` should treat each hotkey macro as an action that
any paired phone with the macro run scope can take.

## Browser clients

The same port serves the browser version of the phone pages (see [setup.md](setup.md#use-drawerdeck-in-a-browser)).
A browser is a second client kind, with these rules on top of the phone rules:

- **Trust model.** The browser cannot pin the PC's certificate, so it warns once about the
  self-signed certificate. The PC's identity is therefore not checked by the browser. The operator
  approval is what stops an unknown browser: the PC window says that a browser asks to pair and that
  browsers cannot check the PC's identity. Approve only a link you just opened from this PC.
- **Token.** The browser link carries the single-use pairing token in the URL fragment. Browsers do
  not send the fragment to the server, so the token only reaches the page's own script. The token is
  single-use and expires, the same as the phone pairing code. Constant-time comparison applies as for phones.
- **Origin.** A WebSocket upgrade that has an `Origin` header comes from a browser and is refused
  with 403 unless the header is `https://<Host header>`. Native clients send no `Origin` and are not
  affected. A cross-site page cannot open the socket.
- **Headers.** Static responses send a Content Security Policy that allows only same-origin scripts,
  styles and fonts and WebSocket connections to the same host, `frame-ancestors 'none'`, `no-referrer`,
  `no-store`, and `nosniff`. The Permissions-Policy allows the camera only for this page (`camera=(self)`, for scanning the pairing code) and no microphone or location. The web client has no external requests, no analytics and no CDN.
- **`web.enabled`.** The `[web]` section of the config (default on). Turning it off gives browsers
  an "off" page for static files and a 503 for upgrades, before any pairing request is read. Phone
  apps are not affected. The same switch is in Settings on the PC window.
- **What the browser stores.** The paired identity (never the key) is
  kept in the browser's local storage. The device key is an ECDSA P-256 key pair generated by the
  browser with `extractable: false` and kept in IndexedDB, so page script cannot read the private key
  as bytes. Forget this PC clears the identity and the key in that browser only. The PC keeps the
  device record until it is removed on the PC.
- **Credentials and typed text.** The same rules as the native phone protocol apply: provider credentials, typed text
  and macro output are never sent to the page beyond what the page's pages show, and are not logged by the host.

Limits: a browser keeps whatever the page script can read, so anyone who can run script in that
browser origin can use a paired browser session. Use a browser profile you trust. The web client is
verified in headless Chromium only (see [smoke-test.md](smoke-test.md)).

## Update checks and trust

- The PC app asks `api.github.com` for the latest release at most once every 24 hours on its own
  (the timestamp lives in `update.json` in the data folder); a manual check ignores that limit.
- Only https requests to `api.github.com`, `github.com`, `objects.githubusercontent.com` and
  `release-assets.githubusercontent.com` are made, and redirects are followed only to those hosts.
- A download is trusted only when `SHA256SUMS` verifies against `SHA256SUMS.sig` with the public
  key embedded in the app (`crates/host/src/update_key.pem`, ECDSA P-256 SHA-256, DER or raw). The
  file's SHA-256 must appear in that signed list. Nothing is replaced or run before both checks pass.
- Size caps: 64 KiB for `SHA256SUMS`, 200 MiB for an asset. The file is written to a temp file in the
  same folder, synced, then renamed over the target; an existing file keeps its mode.
- Nothing installs without a click. The public key in the app is the project's own; a build that
  carries the placeholder key instead refuses every download.
- Besides `SHA256SUMS` and its signature, only the asset this install needs is fetched: the AppImage
  on Linux AppImage, the setup program on Windows, and the tarball on other Linux installs and
  development runs. Nothing is run by the download.
- Before a verified file is used it is checked again. The name must match the expected asset, and the
  bytes must still hash to the value from the signed list.
- Linux AppImage: the file is copied beside the running AppImage under a temporary name, hashed again,
  made executable, then renamed over the AppImage in one step. The previous file is kept as
  `<name>.previous`, one backup that the next update overwrites. If any step fails the current file is
  left as it was.
- Windows: the setup program runs only after the second click (**Run installer**). DrawerDeck closes
  first. The signature was checked at download time; the hash is checked again before the run.
- Linux packages and tarballs are only saved to `<data folder>/updates`. DrawerDeck does not install
  them.
- Update errors are plain sentences with no URLs, paths or tokens. Tokens and full URLs with query
  strings are never logged.

## Known limitations

- **No remote access or VPN built in.** Phone and PC control traffic is LAN-only with no
  relay or account service; do not port-forward TCP 47653 to the internet. The PC host still
  makes outbound requests to the configured Claude/OpenCode APIs (and optional local `agy`
  CLI / optional local LibreHardwareMonitor server); see the credential section above. Use a
  VPN such as WireGuard or Tailscale later if remote access is needed. Bind `0.0.0.0:47653`
  only on networks you trust (Windows Firewall should allow only the Private profile).
- **Device removal is in the desktop window only.** The terminal host has no remove command. Edit
  `devices.json` with the host stopped, as described above. Phone Forget leaves the host record
  intact.
- **No per-device scope editing UI** after pairing; scopes are granted at pairing time and
  stored in `devices.json`.
- **A device that leaves gets no card, or loses its card.** A request waits in line behind the
  one on the PC, one at a time, and the two minutes start when its card shows; on Linux they do not
  count time the PC is asleep. While it waits in line or on the card, a device that closes or sends
  anything but a ping or pong is dropped: its card goes within about half a second, and nothing is
  stored or used up. A wrong, used or expired code is refused at once, and checked again at the
  device's turn. A phone whose Wi-Fi dropped without a word still looks open until its request
  ends.
- **Windows protection relies on user-profile ACLs.** DPAPI/CNG protection for the host key
  and Authenticode code signing are future hardening, not present. `dist/windows/DrawerDeck.exe`
  and `dist/windows/DrawerDeck-Setup.exe` are cross-built and unsigned.
- **Linux input helper.** The Allow button on the permission notice grants the active local user access to
  `/dev/uinput` through `pkexec`. See [the Linux input helper](#linux-input-helper-pkexec). The
  tarball installer does not install the udev rule, so tarball users rely on the notice's Allow button or the
  manual steps.
- **Discovery is public on the LAN.** Anyone on the same network can read the advertised host name,
  host id, port and LAN IPv4 addresses. See [Discovery (mDNS)](#discovery-mdns).
- **Input backend limits.** On Windows, `SendInput` cannot inject into the secure desktop
  (UAC/lock screen), elevated windows (UIPI), or some games/protected apps. On Linux real
  mode creates `/dev/uinput` virtual mouse and keyboard devices; this requires write access
  to `/dev/uinput` (for example a udev ACL or the `input` group) and otherwise falls back to
  an unsupported sink. No root is required with that access. Virtual uinput devices work
  system-wide under KDE Wayland and X11 at the compositor level (locked sessions or
  exclusive grabs may still block). `--dev` records mock input and never opens uinput.
  Linux text input supports printable ASCII plus newline/tab only (uinput has no Unicode
  codepoint event); non-ASCII text is rejected. There are no anti-cheat or game input
  guarantees.
- **Held mouse buttons are released when a connection is lost, with limits.** The host releases
  what a connection pressed when that connection ends, or after 5 seconds with no message from it
  while a button is held (the page sends a 0,0 `PointerMove` every second). A button that another
  connection also holds stays down. The command-line host does not handle Ctrl+C or signals, so
  stopping it that way releases nothing; on Windows the button can stay down until clicked.
- **LibreHardwareMonitor is an optional user-run local web server.** The host fetches
  `lhm_url` (for example `http://127.0.0.1:8085/data.json`) without authentication; keep it
  bound to localhost. If LHM is not running or fails, LHM sensors are simply absent.
- **Linux sensor coverage depends on sysfs and `nvidia-smi`.** The host reads only what
  `/sys/class/hwmon` and the local `nvidia-smi` expose; missing chips, unreadable files, or
  an absent/failing `nvidia-smi` simply omit those sensors (no root needed). Only the first
  NVIDIA GPU is queried. AMD/Intel GPU temps appear from hwmon when the driver exposes them;
  NVIDIA utilization/memory come from `nvidia-smi`. Mock `--dev` values are simulated, and a
  machine with no readable sensors honestly shows the no-sensor state.
- **Antigravity quotas require a supported CLI login.** Antigravity API-key login does not
  expose quota usage through `agy usage --json`; the provider will show an error/unavailable
  state instead of data. CLI 1.5.22+ is required for the `usage --json` form.
- **Third-party usage endpoints are undocumented and may change.** Claude's OAuth usage
  endpoint is a community contract, not an official Anthropic API guarantee; OpenCode Go's
  usage endpoint is likewise subject to change. Failures are shown visibly as
  `STALE`/`ERROR`/`AUTH_REQUIRED`/`UNAVAILABLE`; the host never fabricates data.
- **Generic errors.** Protocol and auth errors are intentionally non-enumerating and short;
  detailed failure reasons stay in host logs (without secrets). Some diagnostics are
  therefore coarse.
- **What the automated tests do not cover.** Windows Firewall, `SendInput`, LHM, real sensors, `/dev/uinput` devices,
  phone and tablet browsers (camera, touch, home screen) and the providers' real endpoints need real systems. They are
  checked by hand before a release, with the [release checklist](smoke-test.md). In the automated suite they are
  replaced by fakes and fixtures.

## Release and supply chain

Releases are built by the GitHub workflows in `.github/workflows/`. Every action they use is pinned to
a full commit SHA, with the tag in a comment, so a moved tag cannot change the code that runs. Dependabot
proposes newer pins weekly. A CI job runs `cargo audit` against `Cargo.lock` and fails on known
vulnerabilities. The update signing key signs `SHA256SUMS`. Its private half lives only in the
protected `release` environment secret and in the owner's password manager. The publish step waits for
a required reviewer, and a tag must point at a commit on `main`. See [releasing.md](releasing.md).
