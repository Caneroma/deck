# DrawerDeck wire protocol (version 1)

**Authority:** `protocol/deck/v1/deck.proto` is the source of truth for message names, field
numbers, and enum numeric values. This document records the semantics the schema cannot
express. Wire protocol version is `1` (`Envelope.protocol_version = 1`,
`PROTOCOL_VERSION = 1` on both Rust and the browser client).

## Transport

- TCP with TLS 1.3 (rustls; no client certificates). The host presents a persisted
  self-signed ECDSA P-256 certificate; the phone pins its lower-case SHA-256 certificate DER
  fingerprint.
- One WebSocket endpoint at `https://<addr>/` (any address/port advertised in the pairing
  URI). Binary frames only; every binary frame is one serialized protobuf `Envelope`.
  The same port also serves the browser client; see [Browser clients](#browser-clients).
- The host accepts TLS within 5 seconds, completes the WebSocket HTTP upgrade within 5
  seconds, supports WebSocket frames up to 128 KiB per message/frame, and rejects text
  frames, malformed envelopes, and unexpected envelopes by closing the connection.
  `protocol_version` must be `1` on every envelope.
- Application-level frames are protobuf-encoded `Envelope` messages. WebSocket Ping/Pong
  control frames are handled normally.

## Handshake

1. On connect, the host sends `ServerHello { protocol_version = 1, host_id, host_name,
   server_nonce (32 random bytes), server_time_ms }`.
2. The client has **10 seconds** to send its first envelope, which must be `PairRequest` or
   `ClientAuth`. Any other first envelope, a wrong/malformed envelope, or timeout closes the
   connection. Handshake-only connections reject post-auth messages.
3. The web client bounds each connect/handshake attempt to about 10 seconds, including
   TLS/WebSocket setup before the socket opens, awaiting `ServerHello`, awaiting the pair
   response, and awaiting `AuthResult`. On expiry it closes/cancels the socket and fails the
   attempt (next candidate, pairing failure, or paired reconnect/backoff). After
   `PairPending` it runs no timer of its own: the host answers within two minutes.
4. Pairing connections end after `PairDecision`; the phone then reconnects and authenticates.

### Pairing flow

1. The browser generates or loads its non-extractable ECDSA P-256 key (kept in IndexedDB), takes the
   `ServerHello.server_nonce`, and sends:

   `PairRequest { token, device_name, device_public_key, signature, requested_scopes }`

   Before sending, the phone rejects an invalid `ServerHello` or one whose `host_id` does
   not equal the QR payload `host` (invalid handshake). Paired reconnects rely on the
   stored pin and device authentication as before.

   - `token`: 64 lower-case hex characters from the QR URI.
   - `device_name`: trimmed, 1..=64 characters.
   - `device_public_key`: X.509 SubjectPublicKeyInfo DER bytes of the device key.
   - `signature`: ASN.1 DER ECDSA P-256 SHA-256 signature over the pairing transcript.
   - `requested_scopes`: non-empty list of the five pairing scopes: `USAGE_READ`,
     `SYSTEM_READ`, `MACROS_READ`, `MACROS_RUN` and `INPUT_CONTROL`; `SCOPE_UNSPECIFIED`
     and any unknown scope are invalid, duplicates are removed preserving order. The host
     rejects `SYSTEM_POWER` here (`InvalidScopes`, reported as the generic pairing failure):
     the PC grants or revokes power control per device later, never at pairing (off by
     default).
2. The host validates token existence/expiry (constant-time comparison), scopes, name,
   public-key SPKI, and signature. On failure it sends
   `PairDecision { accepted: false, reason: "Pairing code invalid or expired" }` and closes.
   (The reason is deliberately generic and does not reveal which check failed.)
3. On a valid request the host sends `PairPending {}` at once, then asks the PC operator (window or
   terminal) to approve. Approval is serialized behind a server-wide pairing gate so a single
   token can never admit two devices; the gate is held for at most two minutes from when the
   request is shown. A device that leaves while it waits in line or on the card gets no card,
   and at its turn the code is checked again, so a code used meanwhile is refused with
   `Pairing code invalid or expired` and no card.
4. Denied: `PairDecision { accepted: false, reason: "Denied on host" }`, then close. No answer
   within the two minutes: the same, with `reason: "No answer on the PC. Try again."`. In both
   cases nothing is persisted and the token is not consumed.
5. Approved: the host persists the device (`device_id` is a UUID v4 assigned by the host,
   name, SPKI public key, scope numbers, paired timestamp), consumes that token so it cannot
   be reused, sends `PairDecision { accepted: true, device_id, granted_scopes }`, and closes.
   The phone reconnects and performs authentication.

### Authentication flow

1. On a new connection the phone receives `ServerHello`, generates a fresh 32-byte
   `client_nonce`, and sends `ClientAuth { device_id, client_nonce, signature }` where the
   signature covers the authentication transcript.
2. The host looks up the device record, requires a 32-byte nonce and a DER signature of
   8..=128 bytes, and verifies the signature against the stored SPKI public key.
3. Success: `AuthResult { ok: true, granted_scopes, reason: "", server_time_ms }`.
   Failure (unknown device, bad signature, bad lengths): generic
   `AuthResult { ok: false, granted_scopes: [], reason: "Authentication failed",
   server_time_ms }` then close. The connection proceeds only after a successful
   `AuthResult`.

### Close codes

- `4001` (`CLOSE_DISCONNECTED_ON_PC`): the PC ended a signed-in connection with Disconnect in
  DrawerDeck. Only the connections of that device close with it, and the device stays
  paired: nothing is stored, and the device may sign in again. A browser client that gets
  `4001` does not connect again by itself (no timer, no network event, no visible page):
  only its own "Connect again" or a load of the page connects it. A browser client that
  does not know the code connects again as it does after any other close.
- Removing a device closes its connections with the normal close, without a code.

## Signatures

- Device keys are ECDSA P-256. Signatures use SHA-256 over the exact UTF-8 transcript bytes.
  They are ASN.1 DER encoded (the `SHA256withECDSA` form; Rust `p256::ecdsa` default SHA-256),
  or the 64-byte raw `r||s` form that WebCrypto produces. The host accepts both; see
  [Browser clients](#browser-clients).
- Nonces are 32 bytes; in text they are 64 lower-case hex characters.
- Device public keys are X.509 SubjectPublicKeyInfo DER; inside the pairing transcript they
  are base64url without padding (`URL_SAFE_NO_PAD`).
- Tokens are 32 random bytes encoded as 64 lower-case hex characters.
- Transcript fields are separated by literal newline bytes (`0x0A`). There is no trailing
  newline.

Pairing transcript:

```text
deck-pair-v1\n<token>\n<server_nonce_hex>\n<public_key_spki_base64url_nopad>
```

Authentication transcript:

```text
deck-auth-v1\n<device_id>\n<server_nonce_hex>\n<client_nonce_hex>
```

## Browser clients

The host serves the browser client, the phone and tablet client, on its TLS port, next to the WebSocket
endpoint. Browsers cannot pin the host certificate, so the browser warns about the
self-signed certificate once. Pairing still needs the single-use token and an explicit
approval on the PC.

- **Static files.** A `GET` or `HEAD` request that is not a WebSocket upgrade returns an
  embedded file of the web client, `/version.json`, or a 404 page. The query string is
  ignored. Paths are matched exactly against the embedded table, so `..`, empty segments,
  backslashes and percent-encoding never match. Other methods get 405 with
  `Allow: GET, HEAD`.
- **`/version.json`** returns `{"name":"DrawerDeck","version":"<host version>","protocol":1,"web":true}`.
  It carries no host id and no host name.
- **Headers on every static response.** `Content-Security-Policy: default-src 'self'; script-src 'self';
  style-src 'self'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self' wss:; base-uri 'none';
  form-action 'none'; frame-ancestors 'none'`, `X-Content-Type-Options: nosniff`,
  `Referrer-Policy: no-referrer`, `Cache-Control: no-store`, `Cross-Origin-Opener-Policy: same-origin`
  and `Permissions-Policy: camera=(self), microphone=(), geolocation=()` (the camera only for this page, to scan the code).
- **Request heads.** The host reads the request head within 5 seconds, up to 8 KiB. Larger heads get
  431, malformed ones 400.
- **Origin rule.** An upgrade that carries an `Origin` header comes from a browser. It is refused with
  403 unless the header equals `https://<Host header>`. Native clients send no `Origin`, so they are
  unaffected.
- **`web.enabled`.** The `[web]` section of the config (default `enabled = true`). When it is off,
  static requests get a 503 page that says browser access is off, and browser upgrades get 503 before
  any pairing request is read. Native clients are not affected.
- **Approval.** A browser's pairing request reaches the operator with the client kind `Browser`. The
  PC window says that a browser asks to pair and that browsers cannot check the PC's identity.
- **Raw signatures.** Device signatures on `PairRequest` and `ClientAuth` may be the 64-byte raw
  `r||s` form instead of ASN.1 DER. The rest of the rules are unchanged, including the `8..=128`
  length check on `ClientAuth.signature` and the generic errors.
- **Browser link.** The PC shows `https://<first advertised address>/#pair=<token>&fp=…&host=…&name=…&addr=…`
  (the form below). The browser opens it and the page reads the fields from the fragment, which browsers never
  send to the host. A pasted link works as well.

## Pairing link and QR

```text
https://<first addr>/#pair=<token hex>&fp=<sha256 hex>&host=<id>&name=<urlencoded host name>&addr=<urlencoded ip:port>&addr=...
```

- Scheme and host: `https`, with the first advertised address as the authority. The fragment carries the
  fields. The fragment is never sent to the server.
- Fragment keys: `pair` (the token, 64 lower-case hex chars, single-use), `fp` (lower-case SHA-256 hex of the
  host certificate DER, 64 chars), `host` (non-blank, single value), `name` (non-blank, single value, UTF-8
  percent-encoded), and `addr` (one or more, repeated in preferred connection order). Unknown keys are
  ignored; missing, duplicate single-value fields, invalid percent-encoding, invalid addresses or ports
  are rejected.
- `addr` is `ip:port`, `hostname:port`, or `[ipv6]:port`; ports must be 1..=65535. Clients try addresses
  in order.
- Rust percent-encodes every value with uppercase hex escapes for bytes outside
  unreserved ASCII (`A-Z a-z 0-9 - . _ ~`).
- The host prints the link as a terminal Unicode QR code plus the raw link. The token is
  single-use and expires after `host.pairing_ttl_secs` (default 300 s). The host reprints
  and rotates the token every `max(pairing_ttl_secs - 60, 30)` seconds (240 s by default);
  rotation immediately invalidates the previous token. A new token also appears as soon as one has been used.

## Post-authentication messages

Every post-auth envelope must contain either `Request` or `InputEvent`. Other envelope bodies
are protocol violations and close the connection.

### Requests and responses

- `Request { id, oneof body }` with a client-chosen `uint64 id`; `Response { id, ok, error,
  oneof result }` correlates by `id`. Errors carry `ProtocolError { code, message, retryable }`.
- Stable error codes: `PERMISSION_DENIED`, `INVALID_ARGUMENT`, `NOT_FOUND`,
  `CONFIRM_REQUIRED`, `BUSY`, `RATE_LIMITED`, `INTERNAL`.

| Request body | Required scope | Success result | Errors (code, retryable, message) |
|---|---|---|---|
| `Watch { stream }` | stream's scope: `USAGE`→`USAGE_READ`, `SYSTEM`→`SYSTEM_READ`, `MACROS`→`MACROS_READ`, `MEDIA`→`SYSTEM_READ`, `TIMERS`→`MACROS_READ`, `ALERTS`→none (each device gets what its rights allow), `CONFIG`→none (any paired device) | `Ack` first, then current `Event` | `INVALID_ARGUMENT` (false, "Invalid stream"); `PERMISSION_DENIED` (false, "Permission denied") |
| `Unwatch { stream }` | stream's scope (same mapping; `CONFIG` needs none) | `Ack` | `INVALID_ARGUMENT`; `PERMISSION_DENIED` |
| `RefreshUsage { provider_id }` | `USAGE_READ` | `Ack` after the refresh attempt | `PERMISSION_DENIED`; `NOT_FOUND` (false, "Provider not found") for unknown id; `RATE_LIMITED` (true, "Refresh rate limited; try again in Ns.") during the per-provider manual cooldown (`manual_cooldown_secs`, default 60 s), or while the provider is backing off; `INTERNAL` (true, "Provider refresh failed") when a named provider fetch fails; `INTERNAL` (false, "Internal error") |
| `RunMacro { macro_id, confirm_acknowledged }` | `MACROS_RUN` | `MacroRunAck { run_id }` once accepted | `PERMISSION_DENIED`; `NOT_FOUND` (false, "Macro not found"); `CONFIRM_REQUIRED` (false, "Macro requires confirmation"); `BUSY` (true, "Macro is busy") for same-macro or concurrency limit; `INTERNAL` |
| `StopMacro { macro_id }` | `MACROS_RUN` | `Ack`, also when nothing of the button is running | `PERMISSION_DENIED`; `NOT_FOUND` (false, "Macro not found") |
| `ClearAlerts { ids }` | none: a device clears only what its rights let it see | `Ack`; empty `ids` takes every alert that does not wait, and a waiting alert is never taken by a tap | none; an id that is not there or not seen is skipped |
| `SetTimer { macro_id, name, length_ms }` | `MACROS_RUN` | `Ack` once the timer runs (again when it runs or is up) | `PERMISSION_DENIED`; `NOT_FOUND` (false, "Macro not found"); `INVALID_ARGUMENT` (false, "Not a timer tile") for another kind; `INVALID_ARGUMENT` (false, "A timer runs from 1 second to 24 hours") for a length outside 1000 to 86400000 ms |
| `StopTimer { macro_id }` | `MACROS_RUN` | `Ack`, also when the timer rests already; a ringing timer stops ringing | `PERMISSION_DENIED`; `NOT_FOUND`; `INVALID_ARGUMENT` (false, "Not a timer tile") |
| `HoldKeys { macro_id, again }` | `MACROS_RUN` | `Ack`: the keys are down | `PERMISSION_DENIED`; `NOT_FOUND` (false, "Macro not found") for a button that does not hold keys; `NOT_HELD` (false, "Those keys are not held") for `again` when this connection holds nothing for the button; `INTERNAL` (false, "Couldn't press the keys on this PC") |
| `ReleaseKeys { macro_id }` | `MACROS_RUN` | `Ack`, also when nothing is held | `PERMISSION_DENIED` |
| `MediaControl { action, ... }` | `INPUT_CONTROL` | `Ack` after the backend call | `PERMISSION_DENIED`; `INVALID_ARGUMENT` (false, "Invalid media control.") for an unspecified action, a missing repeat mode or player id, or a non-finite volume; `INVALID_ARGUMENT` (false, "This media action is not supported on this PC.") when the backend cannot do the action; `NOT_FOUND` (false, "Media player not found.") for an unknown player id; `RATE_LIMITED` (true, "Too many media controls. Slow down.") above 20 controls per second on one connection; `INTERNAL` (true, "Media is not available right now.") |
| `GetMediaArtwork { artwork_id }` | `SYSTEM_READ` | `MediaArtwork { artwork_id, mime_type, data }` | `PERMISSION_DENIED`; `INVALID_ARGUMENT` (false, "Invalid artwork id") for an empty id; `NOT_FOUND` (false, "Artwork not found.") for an unknown id; `INTERNAL` (true, "Artwork is not available right now.") |
| `GetMacroIcon { macro_id }` | `MACROS_READ` | `MacroIcon { mime_type, data }` | `PERMISSION_DENIED`; `INVALID_ARGUMENT` (false, "Invalid macro id") for an empty id; `NOT_FOUND` (false, "Icon not found.") for an unknown macro or one with no site icon; `INTERNAL` (true, "Icon is not available right now.") |
| `SystemPower { action }` | `SYSTEM_POWER` | `SystemPowerResult { action }` after the backend call | `PERMISSION_DENIED`; `INVALID_ARGUMENT` (false, "Invalid power action") for an unspecified or unknown action; `INTERNAL` (false) with one of the fixed plain messages "Power controls are off in development mode.", "The system did not allow this power action.", "Power controls are not available right now.", "The PC did not accept the power action." when the backend refuses or fails (never system output) |
| `Ping { client_time_ms }` | any non-unspecified granted scope | `Pong { client_time_ms, server_time_ms }` | `PERMISSION_DENIED` |

Details:

- `Watch` sends `Ack` before starting the stream forwarder, and the forwarder immediately
  sends the current state as an `Event`. Watching an already watched stream replaces the
  existing forwarder (old one cancelled) rather than duplicating events. Streams use
  latest-value channels (`tokio::sync::watch`): the initial value followed by each newer
  value; if updates outpace the socket, intermediate values may collapse to the latest and a
  stale value never replaces a newer one. `Unwatch` stops the forwarder and replies `Ack`
  (even if the stream was not watched). Disconnecting drops all forwarders.
- `RefreshUsage` with an empty `provider_id` refreshes all configured providers. For an
  all-providers refresh the host still returns `Ack` when individual fetches fail (their
  failure/stale state is published on the usage stream); it returns `RATE_LIMITED` if any
  provider is within the manual cooldown. For a named provider, a fetch failure returns
  `INTERNAL` retryable while still updating provider state. If no usage stream is watched,
  the snapshot still updates and is returned on the next watch.
- `RunMacro` validates existence and `confirm_acknowledged` (when `confirm = true`) before
  accepting. Accepted runs publish `RUNNING` first, then `SUCCEEDED` / `FAILED` / `TIMED_OUT`
  through the `MacroList` stream; `run_id` is a UUID v4. A client need not watch macros to
  run them, though state transitions are only pushed while watched.
- `StopMacro` (added in version 1, request field 19) ends the running script of a button, as a person asked.
  Only a `script` run can be stopped; for anything else the `Ack` changes nothing. The script and what it
  started that has no window of its own are asked to end (`SIGTERM`) and ended three seconds later
  (`SIGKILL`); on Windows they are ended at once. On Linux a program with a connection to the display server
  is left, with what it started, and so is everything in a session of its own. The run then ends as `FAILED`
  with `stopped` true and `error` "Stopped": a device that does not know `stopped` shows a failed run.
- `HoldKeys` and `ReleaseKeys` (request fields 20 and 21) are for a button with `holds_keys`. They are handled
  in connection order. `HoldKeys` without `again` presses the keys; sending it again, with or without `again`,
  keeps them down. The host lets them go when `ReleaseKeys` arrives, when the connection ends, after 5 seconds
  without a `HoldKeys` for the button, after 5 minutes at the latest, and when the host ends. A key that two
  connections or two buttons hold goes up when the last one lets go, and a `KeyChord` or a button press does
  not lift a held key. With `again` nothing is ever pressed, so a late message after a release changes nothing.
  The page sends `HoldKeys` with `again` once a second while the finger is on the button.
- `MediaControl` and `GetMediaArtwork` are awaited in connection order, so controls reach the
  player in the order the phone sent them. `GetMediaArtwork` runs in its own task like
  `RunMacro`. The `RATE_LIMITED` guard is a token bucket per connection: it starts with 20
  tokens and refills 20 per second. A rejected control consumes nothing and is not applied.
- `Ping` is the only request allowed with any authenticated scope; a device with no valid
  scopes is rejected. The web client uses the echoed `client_time_ms` to compute RTT.
- `SystemPower` requires `SCOPE_SYSTEM_POWER` (6), a per-device grant made on the PC and off
  by default. `PowerAction` is `POWER_OFF`, `SUSPEND`, `RESTART` or `LOCK` (additive, value 4; a PC
  that does not know it answers with an error). `POWER_ACTION_UNSPECIFIED` is invalid. A successful
  request returns `SystemPowerResult` with the performed action. Failures are short plain messages and never echo system output.
- Errors are deliberately generic for permission and internal failures.

### Events

`Event` carries exactly one of `UsageSnapshot`, `SystemSnapshot`, `MacroList`,
`MediaSnapshot`, or `HostConfig`, matching the watched stream. Events are only sent to connections that currently watch that stream.

#### Usage stream (`STREAM_USAGE`)

- `UsageSnapshot { fetched_at_ms, providers[] }`, where each `ProviderUsage` has `id`,
  `display_name`, `state` (`USAGE_STATE_OK`, `STALE`, `AUTH_REQUIRED`, `UNAVAILABLE`,
  `ERROR`), short `message`, `groups[]`, `updated_at_ms`, `next_refresh_at_ms`, `plan`.
- `UsageGroup { id, label, windows[] }`; `UsageWindow { id, label, kind (FIVE_HOUR, WEEKLY,
  MONTHLY, OTHER), used_percent (0..100), resets_at_ms (0 = unknown), status (OK,
  LIMIT_REACHED, UNKNOWN) }`. `used_percent` is always normalized used percentage; clients
  derive remaining text.
- Provider IDs/display names: `claude`/`Claude`, `opencode`/`OpenCode Go`,
  `antigravity`/`Antigravity`. Providers stay in the snapshot when unhealthy; cached windows
  remain visible with state `STALE`.
- Scheduler defaults: Claude poll 300 s, OpenCode 120 s, Antigravity 180 s, polling only while
  a connection watches usage. Manual refresh cooldown is 60 s per provider; requests during
  cooldown or backoff get a `RATE_LIMITED` error (`retryable = true`) whose message ends in
  the remaining seconds, `Refresh rate limited; try again in <N>s.` (the wait is carried in
  the message text; the wire has no separate field). Failures keep previous windows as
  `STALE` (or `AUTH_REQUIRED`/`UNAVAILABLE`/`ERROR` if
  there are none) and back off: doubling from the poll interval, at least
  `max(poll_interval, Retry-After)` for rate limits, capped at `max_backoff_secs` (1800 s by
  default). Normalized snapshots (no secrets) are cached as protobuf at
  `<data-dir>/cache/usage.bin`. At startup a cached reading younger than its poll interval is
  shown as current and not fetched again. An older reading is shown as `STALE` and fetched once a
  phone watches. The next allowed check and any active rate-limit wait are kept in the cache.
- Adapters:
  - **Claude** reads `claudeAiOauth.accessToken` from the Claude Code credentials file
    (`usage.claude.credentials_path`, else `$CLAUDE_CONFIG_DIR/.credentials.json`, else
    `~/.claude/.credentials.json`), then `GET https://api.anthropic.com/api/oauth/usage`
    with `Authorization: Bearer`, `anthropic-beta: oauth-2025-04-20`,
    `User-Agent: deck-host/0.1`, no redirects, 15 s timeout. Parses `five_hour` (label
    `5-hour`, `FIVE_HOUR`), `seven_day` (label `Weekly`, `WEEKLY`), and object-valued
    `seven_day_*` keys with numeric `utilization` as `WEEKLY` labeled from the suffix.
    `utilization` is used directly as percent clamped 0..100; `resets_at` is RFC 3339.
    Missing/unreadable/invalid credentials or 401/403 → `AUTH_REQUIRED`; 429 →
    rate-limited (uses `Retry-After`, capped 300 s); other statuses/parse errors →
    transient. The endpoint is undocumented by Anthropic and may change.
  - **OpenCode Go** checks env var `usage.opencode.api_key_env` (default
    `OPENCODE_API_KEY`) on each fetch, then falls back to the active `opencode-go` credential
    read-only from OpenCode's local store (`usage.opencode.credentials_db` override or the
    default path), and calls `GET https://opencode.ai/inference/go/v1/usage` with
    `Authorization: Bearer <key>`, no redirects, 15 s timeout. Parses
    `usage.{rolling,weekly,monthly}` with labels `5-hour`, `Weekly`, `Monthly`; `percent` is
    used percent; status `rate-limited` (or used ≥ 100) maps to `LIMIT_REACHED`.
    Missing/unusable key or 401/403 → `AUTH_REQUIRED`; 429 → rate-limited; other
    failures/parse errors → transient.
  - **Antigravity** runs `<usage.antigravity.command> usage --json` (default `agy`), 15 s
    timeout, bounded 1 MiB stdout, stdin null, and a bounded 4 KiB prefix of stderr and stdout that is
    read only to classify a failure (never returned). Requires top-level
    `status == "SUCCESS"`, `command.name == "usage"`, and `command.data.groups[]` buckets.
    Buckets with numeric `remaining_fraction` and not `disabled` become windows:
    `used = (1 - remaining_fraction) * 100`; window `"5h"` → `FIVE_HOUR` label `5-hour`,
    `"weekly"` → `WEEKLY` label `Weekly`, otherwise `OTHER` with the raw window label;
    `reset_time` is RFC 3339; remaining 0 → `LIMIT_REACHED`. Missing binary → `UNAVAILABLE`.
    A CLI that has no `usage` command (its failure text says `unexpected argument "usage"`,
    `unrecognized subcommand`, `unknown command` or `unknown subcommand`) → `UNAVAILABLE` with
    `Antigravity CLI <version> cannot report usage. Update it to 1.5.22 or newer.` (the version
    comes from `agy --version`, and the message omits it when that cannot be read). A sign-in hint
    (`login`, `sign in`, `not authenticated`, `authenticate`) → `AUTH_REQUIRED`. Other non-zero
    exit codes → transient, with the message `Antigravity CLI could not read usage (exit code N).`
    Timeouts, bad JSON and oversized output are transient too.
  - **`--dev`** uses deterministic mock adapters for all three providers with display/group
    labels or plan text marking them as simulated (`Dev mock (simulated)`, `(simulated)`).
    Real mode never mixes mocks into real providers.

#### System stream (`STREAM_SYSTEM`)

- `SystemSnapshot { timestamp_ms, hostname, os_name, uptime_secs, cpu_usage_percent,
  memory_used_bytes, memory_total_bytes, optional gpu_usage_percent, optional
  gpu_memory_used_bytes, optional gpu_memory_total_bytes, net_rx_bytes_per_sec,
  net_tx_bytes_per_sec, sensors[], disks[], wake_targets[], optional PowerReadings power }`.
- The host samples only while at least one connection watches this stream. The first snapshot after a pause
  covers the time since the watch began, and nothing older is sent. Disks, wake targets, the host name and the
  OS name are read again at most every 30 seconds.
- `PowerReadings { optional processor_watts, optional graphics_watts, graphics_asleep, optional battery }`.
  `processor_watts` is the whole processor chip, with graphics built into it; `graphics_watts` is a graphics card of its
  own. While `graphics_asleep` is true the card was not asked, so that it is not woken; the load is then 0 and there is no
  graphics memory, temperature or watts. A number the PC cannot give is missing, never 0.
- `BatteryReading { percent, BatteryState state, optional watts, optional seconds_left, optional health_percent }` is there
  only on a PC with a battery of its own. The battery of a mouse, a headset or a UPS does not count. `watts` is what goes
  into or out of the battery, always positive; `seconds_left` is there only while it discharges; `health_percent` is what
  it holds now against when it was new. `BatteryState` is `CHARGING`, `DISCHARGING`, `FULL` or `IDLE`. Today only a
  Linux host sends `power`.
- Wake-on-LAN has no request in this protocol. A native client may send the magic packet itself, as a UDP
  broadcast to port 9 at each stored target, and the host cannot acknowledge it. The browser client cannot
  send UDP broadcasts, so it has no Wake button.
- `WakeTarget { mac, broadcast }` is one Wake-on-LAN target for the PC: a lowercase
  colon-separated unicast MAC address and its IPv4 broadcast address. The host collects
  active non-loopback, non-point-to-point interfaces with a valid MAC and broadcast on
  Linux (`/sys/class/net/<iface>/address` plus `if-addrs` broadcast) and Windows
  (`GetAdaptersAddresses`), skipping down interfaces and invalid addresses, and removes
  duplicates. The dev mock reports one deterministic target.
- `HardwareSensor { id, label, group, kind, value }` with kinds `TEMPERATURE_C`, `FAN_RPM`,
  `POWER_W`, `PERCENT`, `VOLTAGE_V`, `CLOCK_MHZ`. `DiskUsage { mount, total_bytes,
  used_bytes }`.
- Sampled at `system.sample_interval_ms` (default 1000 ms; zero is treated as 1 ms) by
  `sysinfo` (CPU, memory, aggregate non-loopback network rates using monotonic elapsed time,
  non-zero disks, uptime, hostname, OS). The native source currently leaves the optional GPU
  fields unset; the dev mock reports a simulated GPU load.
- Optional sensors come from a user-run LibreHardwareMonitor web server at
  `system.lhm_url` (for example `http://127.0.0.1:8085/data.json`). The host fetches it each
  sample with a 2 s timeout and no redirects, walks the recursive `{Text, Value, Children}`
  tree, keeps numeric temperature (`°C`), fan (`RPM`), power (`W`), load (`%`), voltage (`V`),
  and clock (`MHz`) readings, and skips `N/A`, disabled, generic nodes, and unknown units.
  LHM errors only omit sensors; the base snapshot still succeeds. `--dev` uses a
  deterministic mock source.
- If sampling fails, the service keeps the previous snapshot and logs a warning. A newly
  watched system stream sends the current snapshot if one exists, then newer snapshots.

#### Macro stream (`STREAM_MACROS`)

- `MacroList { macros[], runs[], states[] }`. `Macro { id, label, description, group, icon, color,
  confirm, icon_hash, is_switch, on_word, off_word, warn_when_off, holds_keys, stoppable }` never includes command, args, cwd, env, keys,
  an audio device, or a program a state is read from. `icon_hash` is empty when the
  macro has no site icon; otherwise it is the id to pass to `GetMacroIcon` (see the icon flow below). `icon` is a short symbol of at most 4
  characters (an emoji or a short symbol), or `:` and a picture name such as `:youtube-logo` (1 to 30
  lowercase letters, digits or hyphens); the host rejects any other icon when it loads or saves
  `macros.toml`. A picture name the phone's picture set does not have shows a star. The colour is
  `#RRGGBB`; the PC offers seven, stored as their bright values (`#FF7A66` coral, `#FFBE55` amber,
  `#4FD69A` green, `#52CDEB` cyan, `#74A8FF` blue, `#AC93FF` violet, `#D5DDEE` slate), and any other
  colour shows as the nearest of the seven. `MacroRun { run_id, macro_id,
  macro_label, state (RUNNING, SUCCEEDED, FAILED, TIMED_OUT), optional exit_code,
  started_at_ms, finished_at_ms, output_tail, error, stopped }`. `holds_keys` (field 13) says the button's keys
  stay down while it is pressed, `stoppable` (field 14) that its run can be ended with `StopMacro`, and
  `stopped` (`MacroRun` field 10) that a person ended the run. A PC that does not know these fields never sets
  them, so a newer page neither holds nor stops there; a page that does not know them presses a button that
  holds as any other, and the host taps its keys once. The host always sends `output_tail` empty to
  phones: what a program printed stays on the PC, and only the PC window reads it. `error` is sent.
- `runs` is newest first, up to 20 recent runs, active runs included. Latest finished render
  state is published as a `MacroList` event on every run state change; subscribers see
  ordered updates.
- States (added in version 1 as additive fields; `states` is `MacroList` field 3, the switch fields are
  `Macro` fields 9 to 12). `MacroState { macro_id, state (UNKNOWN, ON, OFF), since_ms, closed_at_ms, opening }`.
  There is one for every switch and for every `command` button that opens a program (not one that only
  hands a folder or a file to the desktop, such as `xdg-open`). `UNKNOWN` is 0: the PC cannot tell, and a
  device claims nothing. Times are the PC's clock in milliseconds.
  - A switch (`is_switch`): `on_word` and `off_word` are the words to show; `warn_when_off` is set for a
    mute, where off is a warning. `since_ms` is when the state last changed.
  - A program button (`is_switch` false): `ON` while the program is open, whether the button or anything
    else opened it, with `since_ms` the time it has been open since. `closed_at_ms` is set when the program
    was closed (it was open for a second and seen as a process, or its run lasted at least 5 seconds); it
    stays 0 when a run ends without that, as with a starter that hands over. A device shows "Done" when
    `closed_at_ms` changes while it is looking.
  - `opening` (`MacroState` field 5, false when a device does not know it): a program button that is ON and
    was started while the PC was looked at, and whose window is not there yet. It is true from the start of
    the program until a window of one of its processes is shown, or until the wait is over, whichever comes
    first. The wait is 15 seconds from the start where the PC's windows can be read, and 3 seconds where they
    cannot. Once the wait is over it does not come back until the program is closed and started again. A
    program that was already open at the first reading is never opening, nor one that started more than 15
    seconds before it was seen. Switches and scripts are never opening. A change of `opening` is sent like a
    change of the state.
  - The host reads the PC only while at least one connection watches the macro stream (or its own window
    shows the buttons): right after a press and then every second. Otherwise every state is `UNKNOWN`,
    except a program whose run is going. A `MediaControl` with `SET_MUTE` reads again at once.
  - The end of a run and what it changed are published in the same `MacroList`.
- Compatibility: an app that does not know these fields skips them; a button list without them has no
  switch and no states, and a device then shows runs as before. An earlier web client that presses a mic or
  sound button gets an ordinary run that ends at once.
- Macro kinds: `command` (default), `hotkey`, `url`, `script`, `mic`, `sound`, `lock` and `sleep`. A `lock` or
  `sleep` button locks the PC or puts it to sleep through the power backend, with no field of its own. A `mic` or `sound`
  button mutes and unmutes the microphone or the sound output the PC uses now, or the one named in its
  `device` (a source or sink name for `pactl` on Linux, an endpoint id on Windows). Its run fails with
  "Couldn't mute or unmute on this PC". A `script` macro sets
  `interpreter` (`sh`, `bash`, `python`, `powershell`, `cmd`, or `autohotkey`) and `script`
  (1 to 16384 bytes of UTF-8 text). The host writes the script to an owner-only file in the
  temp directory, runs it with an explicit argv, and deletes the file when the run ends. An
  interpreter that is not on the PC fails the run with "Interpreter not found on this PC".
  Script text, interpreter, and file paths never appear in `Macro` metadata or logs.
- Host `macros.toml` validation: top-level key only `macros`; each `[[macros]]` allows only
  `id` (`[a-z0-9_-]{1,64}`, unique), `label` (1..=48 chars after trim),
  `description`, `group`, `icon` (at most 4 characters, or `:` and a picture name), `color` (`#RRGGBB`, default `#5EEAD4`), `confirm`
  (default false), `command` (required non-blank), `args` (string array), `cwd` (optional),
  `timeout_secs` (1..=3600; not written: no limit), `env` (string map), for `hotkey` the optional `hold`
  (boolean, not together with `confirm`), and for `mic` and `sound` the optional
  `device`. Any button may have a `[macros.switch]` table: `on` and `off` (words of at most 24
  characters), and `when`: how the state is known, `"mic"` or `"sound"` (with an optional `device`) or
  `"running"` (with `command` and optional `args`). A `mic` or `sound` button takes only the words; the
  table of any other button needs `when`. A `hotkey` may have `[macros.to]` and a `mic` may have `[macros.of]`,
  each with `command` and optional `args`: the one program the keys go to, or whose recordings are muted
  (`[macros.of]` not together with `device`). Neither table is part of the `Macro` metadata. Unknown fields are
  rejected.
- A `hotkey` with `[macros.to]` can fail with "The program is not open.", "This desktop does not let DrawerDeck
  bring a program forward.", "Couldn't look at the windows on this PC", "Couldn't bring the program to the front on
  this PC" or "Another button is being held."; nothing is pressed then. No program is named to a device. A `mic`
  with `[macros.of]` is `UNKNOWN` while its program is not recording, when only some of its recordings are muted,
  and when they cannot be read.
- Processes run directly with the args array (no implicit shell), optional cwd/env, and
  `stdin` null. Stdout and stderr are captured separately, combined as `[stdout]\n...` and
  `[stderr]\n...`, and truncated to the last 8 KiB on a UTF-8 boundary. At most 4 macros run
  concurrently (opened programs and mutes do not count, and a run counts only in its first 60 seconds); a
  second run of the same macro returns `BUSY`. A script has no time limit unless `timeout_secs` is written; at
  a written limit it is ended as `StopMacro` ends it, and marked `TIMED_OUT`. A program button has a limit only
  when `timeout_secs` is written with another value than 30; its process group is then killed (Windows
  `taskkill /PID <pid> /T /F`). Exit 0 → `SUCCEEDED`; non-zero → `FAILED` with exit code; spawn error →
  `FAILED` with no exit code.

#### Levels and one of a few

- Added in version 1 as an additive change. An older device ignores the fields and shows these buttons as ordinary
  ones; a `RunMacro` for them is refused with `INVALID_ARGUMENT`.
- `Macro.control` (field 15) says what a button is: `CONTROL_BUTTON`, `CONTROL_WHEEL`, `CONTROL_SLIDER` or
  `CONTROL_ONE_OF_A_FEW`, `CONTROL_MUSIC` (4, the Music tile: cover, title, artist and the music bar's buttons),
  `CONTROL_LIMITS` (5, the AI limits tile: it only shows) or `CONTROL_TIMER` (6, the timer tile: set, stopped and rung
  by the PC; a `RunMacro` for it is refused). `Macro.blind` (16) marks a wheel without a number: it presses keys.
  `Macro.choices` (17) are the parts of one of a few: `Choice { id, label, icon }`, where `id` is the place in the button's list, from 1.
  `Macro.limits_of` (23) names the provider an AI limits tile shows (`claude`, `opencode` or `antigravity`); empty for the
  other buttons. Both tiles are never run: a `RunMacro` for them is refused with `INVALID_ARGUMENT`.
- `MacroState` of a level: `ON` with `value` (field 6, 0 to 1) when it works, `OFF` without `value` when there is
  nothing to turn (the program is not playing), `UNKNOWN` without `value` when it cannot be read. A blind wheel is `ON`
  without `value`. For one of a few: `ON` with `chosen` (field 7), or without it when something else is in use; `gone`
  (field 8) lists the ids of the choices that are not connected now.
- `SetLevel { macro_id, value }` sets a level. A value that is not finite is refused, others are clamped to 0 to 1
  (brightness never below 0.05). The newest value wins: the answer comes when this value, or the one that replaced it,
  has been set. `TurnKeys { macro_id, steps }` presses the keys of a blind wheel, to the right when positive, at most 20
  steps a request and 40 a second; what waits is dropped when no request comes for 300 ms, when the connection ends and
  when the button changes. `Choose { macro_id, choice }` chooses an output.
- All three need `SCOPE_MACROS_RUN`. Errors besides the general ones: `NOT_PLAYING` "Not playing" and `NOT_THERE` "Not
  connected".
- The host reads the levels once a second for everybody, and only while at least one device or its own window looks. A
  slow reading never holds up the list of the buttons. The names of programs, outputs, ports and screens are never sent:
  a choice carries only the label its owner gave it.
- In `macros.toml`: `kind = "level"` with `[macros.level]` (`of`: `pc`, `program`, `mic`, `light` or `keys`; `how`:
  `wheel` or `slider`; `command` and `args` for a program; `right` and `left` for keys), and `kind = "few"` with
  `[macros.few]` (`outputs`: two to four of `name`, optional `port`, `label`, optional `icon`). Neither takes `confirm`.
  `kind = "music"` (the Music tile, 4x2) and `kind = "limits"` with `limits = "claude"` (the AI limits tile, 2x1; the
  providers are `claude`, `opencode` and `antigravity`) take only a label, group, colour, place and no command, keys or press.
  `kind = "timer"` (the timer tile, 1x1) takes only a label, description, group, colour and place: no command, icon,
  confirm, keys or press. Its countdown is the PC's own, not the file's.

#### Tiles: places and sizes in a deck

- Added in version 1 as an additive change. An older device ignores the fields and fills the page in order.
- A deck is a grid of square tiles, 4 in a row on every device. `Macro.place` (field 20) is a `GridPlace { row, column }`,
  counted from 0; `Macro.wide` (21) and `Macro.high` (22) say how many tiles the button takes from there to the right and
  down. The host sends all three for every button of every deck, arranged by hand or not. It has settled every overlap;
  nothing leaves the row. A device shows them as they are, with the gaps.
- Sizes, wide by high: a button that is pressed 1x1, 2x1 or 2x2; a wheel or slider 2x1; one of a few as wide as it has
  choices, at most 4; the Music tile 4x2; the AI limits tile 2x1.
- `Macro.tablet_place` (19) carries the same place, for a page that is still open from before. `Macro.phone_place` (18)
  is not sent any more.
- In `macros.toml`: `[macros.place]` with the optional `at = [row, column]` (rows 0 to 99) and `size = [wide, high]`.
  What overlaps or does not fit goes to the next free place; the file stays valid. The older `phone = [row, column]`
  and `tablet = [row, column]` are still read: in a deck without a single `at` the tablet's places count, else the phone's.

#### Chats stream (`STREAM_CHATS`)

- Added in version 1 as an additive change: `SCOPE_CHATS_READ` (7), `STREAM_CHATS` (6), `Event.chat_list` (6). A PC that
  predates it answers the `Watch` with an error.
- It needs `SCOPE_CHATS_READ`, which is refused at pairing and is given on the PC for all devices with one switch,
  off at first. When the right is given or taken, the PC ends the connection and the device signs in again; a device that
  watched the chats gets an empty list before that.
- `ChatList { chats[] }`, `Chat { id, program, title, state, since_ms }`. `state` is working, needs you, done, stopped or
  failed. `since_ms` is when the PC first saw the state. `id` is a number of the host's own and stays the same while the
  chat is in the list. The order is: needs you, failed, working, done, stopped, and within it the newest first; at most 30.
- A chat that was already over when the PC first saw it is not in the list. One that ends stays for ten minutes. A chat
  that pauses for less than two seconds is not done.
- The host reads Claude Code (`claude agents --json`), OpenCode (its session table, opened read-only, and
  `opencode api permission.request.list` while its service runs already) and Antigravity (its summary table, opened
  read-only) every two seconds, and only while a device watches the stream.

#### Timers stream (`STREAM_TIMERS`)

- Added in version 1 as an additive change: `STREAM_TIMERS` (7), `Event.timer_list` (7), `Request.set_timer` (25) and
  `Request.stop_timer` (26). A PC that predates it answers the `Watch` with an error. It needs `SCOPE_MACROS_READ`; the
  two requests need `SCOPE_MACROS_RUN`.
- `TimerList { timers[] }`, one `Timer { macro_id, name, state, length_ms, left_ms }` for each timer tile that has been
  set since the PC started. `state` is `TIMER_STATE_RESTING` (1), `TIMER_STATE_RUNNING` (2) or `TIMER_STATE_UP` (3).
  `length_ms` is the length it was set to; `left_ms` is the time to its end, counted when the list was sent, and zero
  unless it runs. The list is sent when watched and at each change, never each second.
- The countdown is the PC's: it goes on when every device has left, and it ends with DrawerDeck. A timer that is up
  stays up until a `StopTimer`, a new `SetTimer` or the tile's removal. On the PC it is told as the system's message
  ("Tea: time is up", or "Time is up" without a name) and rings three short tones, a pause, at most 30 seconds; a stop
  ends the ringing at once, and so does the removal of the tile.
- `SetTimer` starts the timer of a timer tile (`kind = "timer"`) for `length_ms`, from 1000 to 86400000. The PC cleans
  the name: control characters are removed and it is cut to 40 characters. A timer that runs or is up starts again.
  `StopTimer` rests it and keeps its name and length for the next start. A timer whose tile is removed ends.
- The name is typed text: it is never written to a log. The PC shows it only in the system's message when the timer
  is up, and a dev host shows no message and makes no sound.

#### Alerts stream (`STREAM_ALERTS`)

- Added in version 1 as an additive change: `STREAM_ALERTS` (8), `Event.alert_list` (8) and `Request.clear_alerts` (27).
  A PC that predates it answers the `Watch` with an error. The stream needs no scope: each device gets what its rights
  allow, and what the connections' device lists give it: a device with neither right and in no list gets an empty list.
- `AlertList { alerts[] }`, `Alert { id, source, what, name, needs_you, since_ms }`. `source` is who says it: the chat's
  program (`Claude Code`, `OpenCode`, `Antigravity`), `Button`, `Script` (the person's own `drawerdeck alert`), or
  `GitHub`. `what` is the matter as a word for the page to write: `waits` (the chat asks, or reviews wait; `needs_you` is
  true), `failed` (a chat or a button failed, or a pull request's checks failed), `done`, `says` (the words of a script),
  or `mentioned` (somebody mentioned the person on GitHub); all but `waits` have `needs_you` false. `name` is the chat's
  title, the button's name, the script's words, the project of a GitHub matter, or a count of reviews with their project
  (`2 reviews in acme/site`), and may be empty. Nothing else of a chat or of a run leaves the PC: no output, command, path or error text.
- A chat alert needs `SCOPE_CHATS_READ`, a button alert `SCOPE_MACROS_READ`. The chats are read only while a device with
  the chats right watches the alerts, so with the AI chats switch off nothing is read for the alerts.
- A GitHub alert needs no scope either: the GitHub connection is on and the device is in its list. Its matters are the
  reviews asked for (one alert, `waits`), a failed build of the person's own open pull request (one for each), and each
  unread mention. The first look after switching on raises at most five; a matter that is gone is settled.
- A script's alert needs no scope. It goes to the devices in the list of its connection, while the connection is on; a
  device added later is in no list, and a removed device leaves every list. A change of a list is sent to an open watch
  at once. The words come to the PC over the session bus, not over this protocol (`docs/security.md`, "Alerts").
- The list is at most 30. What waits comes first; the others follow, the newest first inside each group. An alert that
  waits goes when the chat stops asking; the others go when a tap takes them (`ClearAlerts`), or after a day. Quitting the
  PC clears them all. A list is sent when what the device sees changes.
- A chat is `done` only after it worked for at least 30 seconds. A script or command button raises `failed` when its run
  failed or timed out, and not when a person stopped it; a later run that succeeds takes the alert away.
- A script's `says` alert stays until a tap takes it or after a day, as the others do. At most 120 characters are kept,
  and at most 20 script alerts are taken in a minute; a refused one is never sent to a device.

#### Config stream (`STREAM_CONFIG`)

- Added in version 1 as an additive change. It needs no scope: the message holds no secrets,
  so every paired device may watch it.
- `HostConfig { revision, pages[] }`. `PageConfig { id, enabled }`. `revision` starts at 1
  and goes up by one on each saved change. `pages` is the order the phone shows them in.
- Page ids: `usage`, `system`, `macros`, `media`, `keyboard`, `touchpad`. The default layout
  lists all six, enabled, in that order.
- The PC owns the layout and saves it in `layout.toml` in the data directory. The host
  drops unknown ids, appends any known id that is missing (enabled), and keeps at least one
  page enabled. A phone should show the pages in `pages` order and skip disabled ones.
- Watch semantics match the other streams: `Ack`, then the current `HostConfig`, then each
  newer value.
- A PC that predates this stream answers the `Watch` with an error. The phone then shows all six
  pages in the default order, enabled. It does this after 3 seconds without a `HostConfig`, even when
  the phone has a stored layout for that PC.
- The phone keeps the last `HostConfig` it received for each paired PC, so its tabs are right at launch
  and while the PC is offline. A newer live value replaces it.

#### Media stream (`STREAM_MEDIA`)

Requires `SYSTEM_READ`. Media is sampled only while at least one connection watches it, once
per second, and a control triggers one extra sample about 250 ms after it succeeds. Watching
sends the current snapshot first (or the next one, if the first sample is still running).
Events are latest-value: a stale sample never replaces a newer one.

`MediaSnapshot` fields:

- `timestamp_ms`: host wall-clock time of the sample.
- `available` and `unavailable_reason`: when `available` is false, the phone shows the reason
  and the other fields are not meaningful. The reasons the host sends are:
  - Linux, no session bus reachable: `Media control needs a desktop session. Start DrawerDeck from your desktop.`
  - Windows, media manager not created: `Windows media sessions are not available on this PC.`
  - A platform without a media backend (not Linux or Windows): `Media control is not set up on this PC yet.`

  With `available` true and no player running, `players` is empty and the title is empty.
- `players[]` (`MediaPlayer { id, name, state }`) and `active_player_id`: the operating
  system's media sessions. Controls with `player_id` address one of these ids.
- `can_previous` and `can_next` are also true for a YouTube video on Linux with KDE when the browser
  offers neither: the host then uses the browser's Back and YouTube's own next key (`docs/security.md`).
- `can_shuffle` and `can_repeat` are true only when the player really has them.
- `title`, `artist`, `album`, and `artwork_id`. `artwork_id` is a 16-character lower-case hex
  string derived from the source. It is empty when there is no artwork. Artwork bytes are not
  in the stream; see the artwork flow below.
- `state` (`PLAYING`, `PAUSED`, `STOPPED`), `position_ms`, `duration_ms` (0 means unknown,
  for example a live stream), and `position_updated_at_ms`.
- `can_control`, `can_seek`, `can_next`, `can_previous`, `can_shuffle`, `can_repeat`: what the
  current player accepts. The phone hides or disables controls it cannot use.
- `shuffle`, `repeat` (`OFF`, `TRACK`, `ALL`), `optional double volume` (system output
  volume, 0.0 to 1.0), and `optional bool muted`. A missing `volume` or `muted` means the host
  cannot read them; the phone hides that control.

Position extrapolation: `position_ms` is the position read at `position_updated_at_ms` on the
host clock. Phones must not compare `position_updated_at_ms` with their own clock. While
`state` is `PLAYING`, a phone shows `position_ms` plus the time elapsed since it received
that snapshot, capped at `duration_ms` when `duration_ms` is not 0. When `PAUSED` or
`STOPPED`, it shows `position_ms` unchanged. The next snapshot replaces the estimate.

Controls (`MediaControl { action, player_id, seek_offset_ms, position_ms, flag, repeat,
volume }`). Each action reads only the fields named here:

- `PLAY`, `PAUSE`, `PLAY_PAUSE`, `STOP`, `NEXT`, `PREVIOUS`: no arguments.
- `SEEK_BY`: `seek_offset_ms` (signed). The backend clamps the result to the track.
- `SEEK_TO`: `position_ms`. Zero is a valid position.
- `SET_SHUFFLE`: `flag` is the new shuffle state.
- `SET_REPEAT`: `repeat` must be `OFF`, `TRACK`, or `ALL`. `UNSPECIFIED` is invalid.
- `SET_VOLUME`: `volume` must be finite. Values outside 0.0 to 1.0 are clamped.
- `SET_MUTE`: `flag` is the new mute state.
- `SELECT_PLAYER`: `player_id` must be non-empty and must name a player in the current
  snapshot. An unknown id returns `NOT_FOUND`.

`UNSPECIFIED` (0) is invalid for every action. Actions the backend cannot perform return
`INVALID_ARGUMENT` with the unsupported message. Backend failures never echo OS error text.

Artwork flow: the phone sends `GetMediaArtwork { artwork_id }` and should cache the result
by id, so each id is fetched once. The host returns `MediaArtwork { artwork_id, mime_type, data }`, where `mime_type` is
one of `image/png`, `image/jpeg`, `image/webp`, or `image/gif`, sniffed from the bytes. The
host refuses artwork over 1 MiB (1,048,576 bytes) and keeps the 8 most recently used items in
its own cache. A phone must accept a binary frame of about 1 MiB plus protobuf overhead on
this path. The stream itself stays small.

Site icon flow: when `Macro.icon_hash` is not empty, the phone sends
`GetMacroIcon { macro_id }` and should cache the result by macro id and `icon_hash`. The host
returns `MacroIcon { mime_type, data }`, where `mime_type` is one of `image/png`, `image/jpeg`,
`image/gif`, `image/webp`, or `image/x-icon`, sniffed from the bytes. The host refuses icons over
64 KiB (65,536 bytes). A phone should treat a missing icon as a normal result and show the
macro's text icon instead.

Scope mapping: stream and artwork need `SYSTEM_READ`; site icons need `MACROS_READ`; every control needs `INPUT_CONTROL`.
No new scope was added for media. Phones paired before this change keep their scopes.
Power control adds the separate `SYSTEM_POWER` (6) scope. It is never requested or accepted at
pairing (the host rejects it there); the PC grants or revokes it per device later, off by default.

Backward compatibility within version 1: `STREAM_MEDIA`, the `MediaSnapshot` event, the two
request bodies, the artwork response, `Macro.icon_hash`, `GetMacroIcon` and `MacroIcon`, the new enums and fields are additions only.
`STREAM_CONFIG`, the `HostConfig` event and the `PageConfig` and `HostConfig` messages follow the same
rule. `SCOPE_SYSTEM_POWER`, `PowerAction`, `SystemPowerRequest`, `SystemPowerResult`,
`Request.system_power` (field 18) and `Response.system_power_result` (field 15) follow the same
rule as well. `WakeTarget` and `SystemSnapshot.wake_targets` (field 15) are additive too, and so are
`PowerReadings`, `BatteryReading`, `BatteryState` and `SystemSnapshot.power` (field 16).
`DesktopAction` with `DesktopActionKind`, and `InputEvent.desktop_action` (field 6), are additions too.
No field number or enum value was reused or renumbered. A phone that does not know these
messages ignores them. An older host answers a `Watch` for `STREAM_MEDIA` with
`INVALID_ARGUMENT` (Invalid stream) and an unknown request body with `INVALID_ARGUMENT`
(Invalid request), so a phone can treat media as unavailable on that host.

### Input events

`InputEvent` is fire-and-forget: it has no response. After auth the host checks
`INPUT_CONTROL`; missing scope logs a permission denial and drops the event. Invalid input
events and backend errors are dropped silently (never echoed or logged with contents).

| Body | Validation / meaning |
|---|---|
| `PointerMove { dx, dy }` | Relative pointer pixels (sint32). A move of 0,0 moves nothing: the page sends one every second while it holds a button. The host releases a connection's held buttons when it ends, or after 5 seconds with no message from it; a button another connection holds stays down. |
| `PointerButton { button, pressed }` | `LEFT`, `RIGHT`, or `MIDDLE`; `UNSPECIFIED` invalid. |
| `PointerScroll { dx, dy }` | Wheel notches; positive `dy` scrolls down, positive `dx` scrolls right. Windows sends `-120 * dy` via `MOUSEEVENTF_WHEEL` and `+120 * dx` via `MOUSEEVENTF_HWHEEL`. |
| `KeyChord { modifiers, key }` | Modifiers `CTRL`, `ALT`, `SHIFT`, `META` (no `UNSPECIFIED`). `key` is lowercase: `a`..`z`, `0`..`9`, or one of `enter`, `escape`, `tab`, `backspace`, `delete`, `insert`, `home`, `end`, `page_up`, `page_down`, `up`, `down`, `left`, `right`, `space`, `f1`..`f12`, or media keys `volume_up`, `volume_down`, `mute`, `play_pause`, `next_track`, `prev_track`, `stop_media`, or `print_screen` (the key labelled Print), or the numpad names `kp0`..`kp9`, `kp_dot`, `kp_divide`, `kp_multiply`, `kp_minus`, `kp_plus`, `kp_enter`. Unknown names invalid. On Linux a digit or `kp_dot` is the numpad key while Num Lock is on (read from the keyboard LEDs at a press, at most once a second) and the number above the letters otherwise, also when Num Lock cannot be read; the other numpad names are always the numpad's own keys. On Windows the digits and `kp_dot` are the numpad's own keys (`VK_NUMPAD0`..`VK_NUMPAD9`, `VK_DECIMAL`), which type the same whatever Num Lock says. |
| `TextInput { text }` | UTF-8 text of 1..=4096 bytes; empty or oversized rejected. Windows sends UTF-16 code units with `KEYEVENTF_UNICODE`. |
| `DesktopAction { action }` | `action` is a `DesktopActionKind`: `ALL_WINDOWS` (`DESKTOP_ACTION_KIND_ALL_WINDOWS`), `SHOW_DESKTOP`, `NEXT_DESKTOP`, `PREVIOUS_DESKTOP` or `SWITCH_PROGRAMS`. `UNSPECIFIED` and unknown numbers are invalid. The PC does what its desktop calls the action: on KDE it runs the PC's own shortcut of that name (`Overview`, `Show Desktop`, `Switch to Next Desktop`, `Switch to Previous Desktop`, `Walk Through Windows`) through the shortcut service `org.kde.kglobalaccel` on the session bus, looked up once; when that service is not on the bus, or on other desktops, it presses keys: Windows Win+Tab, Win+D, Ctrl+Win+arrow and Alt+Tab; elsewhere the Super key alone, Super+D, Ctrl+Alt+arrow and Alt+Tab. A shortcut call that does not answer within one second is not repeated with keys. |

The media key names and the numpad names were added to wire version 1 without a version bump; the proto is unchanged for them. A host built before them rejects these names as invalid input. Input is fire-and-forget, so the phone shows nothing when that happens.

`InputController` validates and dispatches to an `InputSink`, and the desktop actions to a `Desktop`. `--dev` uses `MockInputSink`
(records calls for tests) and `PretendDesktop` (counts the actions, presses nothing); non-Windows production builds use `UnsupportedInputSink`; Windows
uses `WindowsInputSink` (`SendInput`). Input injection cannot target the Windows secure
desktop, UAC prompts, or elevated windows (UIPI).
