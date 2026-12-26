// The browser's connection to the PC: one WebSocket to the page's own origin, the handshake
// (pairing or device authentication), requests with responses, pushed events, pings, and
// reconnects with backoff. Nothing here renders anything. The store turns its events into state.

import { encode, decode } from "./proto.js";
import { authTranscript, pairingTranscript, KeyError } from "./keys.js";
import { randomBytes, toHex, utf8 } from "./bytes.js";
import { closeReasonText, pairRefusalWord, reconnectDelayMs } from "./messages.js";
import { createRequestTracker, failure } from "./requests.js";
import { t } from "../ui/copy.js";

export const PROTOCOL_VERSION = 1;
export const HANDSHAKE_TIMEOUT_MS = 10000;
export const REQUEST_TIMEOUT_MS = 15000;
// A ready link that hears nothing for QUIET_MS gets one ping; a ping unanswered for PING_WAIT_MS
// means the link is gone. Every frame from the PC counts as a sign of life.
export const QUIET_MS = 5000;
export const PING_WAIT_MS = 4000;
// A watch timer that fires this long after it was due means the page was paused: no proof of silence.
const LATE_MS = 1000;
export const REQUESTED_SCOPES = [
  "SCOPE_USAGE_READ",
  "SCOPE_SYSTEM_READ",
  "SCOPE_MACROS_READ",
  "SCOPE_MACROS_RUN",
  "SCOPE_INPUT_CONTROL",
];

const NONCE_BYTES = 32;
// The close code of a connection that the PC ended with Disconnect. The page then stays off until
// somebody asks for it: "Connect again" or a load of the page (docs/protocol.md).
export const CLOSE_DISCONNECTED_ON_PC = 4001;
const DISCONNECTED_TEXT = "Disconnected on the PC.";
const DENIED_BY_HOST = "Denied on host";
const NOT_APPROVED = "The PC did not approve this browser.";
const PROTOCOL_TEXT = "The PC sent something this browser does not understand.";

const defaultClock = {
  setTimeout: (callback, ms) => globalThis.setTimeout(callback, ms),
  clearTimeout: (handle) => globalThis.clearTimeout(handle),
  now: () => Date.now(),
};

/** The PC serves the web app, so the socket goes to the page's own host and port. */
export function defaultSocketUrl() {
  return `wss://${globalThis.location.host}/`;
}

/**
 * Creates a connection. Events go to `on(listener)`:
 * - `{ type: 'status', status, error, reason }` where status is connecting, pairing, pending, ready,
 *   reconnecting, offline, failed or idle. A failed status may carry `reason`, one word for the screens:
 *   used, refused, no-answer, storage (a refused pairing), unreachable (pairing), browser (pairing on this
 *   browser) or removed (the PC no longer knows this device). Null for everything else.
 * - `{ type: 'paired', identity, scopes }` once the PC accepts a pairing.
 * - `{ type: 'ready', identity, hostName, scopes, serverTimeMs }` after the device is authenticated; `serverTimeMs` is
 *   the PC's clock at sign-in (0 when the PC gives none).
 * - `{ type: 'event', event }` for each pushed Event (the decoded object, e.g. `{ usage: {...} }`).
 * - `{ type: 'rtt', rttMs }` after each answered ping.
 * - `{ type: 'rejected', hostId }` when the PC answers the sign-in with ok=false (it does not know
 *   this device). Followed by a `failed` status. Network failures never send this.
 */
export function createConnection(options = {}) {
  const {
    socketFactory = (url) => new globalThis.WebSocket(url),
    url = defaultSocketUrl,
    keys,
    clock = defaultClock,
    random = Math.random,
    makeNonce = () => randomBytes(NONCE_BYTES),
    handshakeTimeoutMs = HANDSHAKE_TIMEOUT_MS,
    requestTimeoutMs = REQUEST_TIMEOUT_MS,
    quietMs = QUIET_MS,
    pingWaitMs = PING_WAIT_MS,
  } = options;

  const listeners = new Set();
  const requests = createRequestTracker({
    clock,
    timeoutMs: requestTimeoutMs,
    encode: (id, body) => frame({ request: { id, ...body } }),
    send: (bytes) => sendBytes(bytes),
  });
  let status = "idle";
  let statusError = null;
  let statusReason = null;
  let mode = "idle"; // idle | pairing | paired
  let phase = "idle"; // idle | opening | hello | signing | pairResponse | pendingApproval | authResult | ready
  let identity = null;
  let pairing = null;
  let socket = null;
  let attemptId = 0;
  let opened = false;
  let wasReady = false;
  let reconnectAttempt = 0;
  let announcedHostName = "";
  let handshakeTimer = null;
  let reconnectTimer = null;
  let watchTimer = null;
  let watchDueAt = 0;
  let heardAt = 0;
  let pingSentAt = null;
  // Set by Disconnect on the PC; only connectPaired and pair clear it, never a timer or a network event.
  let heldByPc = false;

  function emit(event) {
    for (const listener of [...listeners]) {
      try {
        listener(event);
      } catch {
        // A failing listener must not break the connection.
      }
    }
  }

  function setStatus(next, error = null, reason = null) {
    if (next === status && error === statusError && reason === statusReason) return;
    status = next;
    statusError = error;
    statusReason = reason;
    emit({ type: "status", status, error, reason });
  }

  function cancelHandshake() {
    if (handshakeTimer !== null) clock.clearTimeout(handshakeTimer);
    handshakeTimer = null;
  }

  function cancelReconnect() {
    if (reconnectTimer !== null) clock.clearTimeout(reconnectTimer);
    reconnectTimer = null;
  }

  function stopWatch() {
    if (watchTimer !== null) clock.clearTimeout(watchTimer);
    watchTimer = null;
  }

  function clearTimers() {
    cancelHandshake();
    cancelReconnect();
    stopWatch();
  }

  /** Detaches and closes the current socket without reporting anything. */
  function dropSocket() {
    const ws = socket;
    socket = null;
    if (!ws) return;
    ws.onopen = null;
    ws.onmessage = null;
    ws.onclose = null;
    ws.onerror = null;
    try {
      ws.close(1000);
    } catch {
      // Already closed or still connecting: nothing more to do.
    }
  }

  function fail(message, reason = null) {
    clearTimers();
    attemptId += 1;
    dropSocket();
    requests.failAll("LOST");
    mode = "idle";
    phase = "idle";
    pairing = null;
    setStatus("failed", message, reason);
  }

  function scheduleReconnect(reason) {
    clearTimers();
    dropSocket();
    requests.failAll("LOST");
    phase = "idle";
    const delay = reconnectDelayMs(reconnectAttempt, random());
    reconnectAttempt += 1;
    setStatus(wasReady ? "reconnecting" : "offline", reason);
    reconnectTimer = clock.setTimeout(() => {
      reconnectTimer = null;
      openSocket();
    }, delay);
  }

  function protocolError() {
    if (mode === "pairing") fail(PROTOCOL_TEXT, "unreachable");
    else scheduleReconnect(PROTOCOL_TEXT);
  }

  /** A failure before or during the handshake: pairing stops, a paired connection retries. */
  function attemptFailed(reason) {
    if (mode === "pairing") fail(reason, "unreachable");
    else scheduleReconnect(reason);
  }

  function armHandshake(id) {
    cancelHandshake();
    handshakeTimer = clock.setTimeout(() => {
      handshakeTimer = null;
      if (id !== attemptId) return;
      attemptFailed(opened ? "The PC did not answer in time." : "Could not reach the PC.");
    }, handshakeTimeoutMs);
  }

  /** Encodes an Envelope body. Throws ProtoError for a body the schema does not accept. */
  function frame(body) {
    return encode("Envelope", { protocolVersion: PROTOCOL_VERSION, ...body });
  }

  function transmit(body) {
    return sendBytes(frame(body));
  }

  function sendBytes(bytes) {
    const ws = socket;
    if (!ws) return false;
    try {
      ws.send(bytes);
      return true;
    } catch {
      return false;
    }
  }

  function isCurrent(id) {
    return id === attemptId && socket !== null;
  }

  function openSocket() {
    const id = ++attemptId;
    opened = false;
    phase = "opening";
    setStatus("connecting", null);
    let ws;
    try {
      ws = socketFactory(url());
    } catch {
      attemptFailed("Could not set up a secure connection.");
      return;
    }
    ws.binaryType = "arraybuffer";
    socket = ws;
    ws.onopen = () => {
      if (id !== attemptId) return;
      opened = true;
      phase = "hello";
      armHandshake(id);
    };
    ws.onmessage = (event) => {
      if (id !== attemptId) return;
      onFrame(id, event.data);
    };
    ws.onclose = (event) => {
      if (id !== attemptId) return;
      onClosed(event.code);
    };
    ws.onerror = () => {
      // The close event that follows carries the outcome.
    };
    armHandshake(id);
  }

  function onClosed(code) {
    socket = null;
    if (mode === "paired" && code === CLOSE_DISCONNECTED_ON_PC) {
      heldByPc = true;
      fail(DISCONNECTED_TEXT, "disconnected");
      return;
    }
    const reason = closeReasonText(code, opened);
    if (mode === "pairing") {
      fail(reason, "unreachable");
    } else if (mode === "paired") {
      scheduleReconnect(reason);
    }
  }

  function onFrame(id, data) {
    if (!(data instanceof ArrayBuffer)) {
      protocolError();
      return;
    }
    let env;
    try {
      env = decode("Envelope", new Uint8Array(data));
    } catch {
      protocolError();
      return;
    }
    if (env.protocolVersion !== PROTOCOL_VERSION) {
      protocolError();
      return;
    }
    heardAt = clock.now();
    pingSentAt = null;
    switch (phase) {
      case "hello":
        onHello(id, env);
        return;
      case "pairResponse":
      case "pendingApproval":
        onPairing(env);
        return;
      case "authResult":
        onAuthResult(env);
        return;
      case "ready":
        onReady(env);
        return;
      default:
        protocolError();
    }
  }

  function onHello(id, env) {
    const hello = env.serverHello;
    if (
      !hello ||
      hello.protocolVersion !== PROTOCOL_VERSION ||
      !hello.serverNonce ||
      hello.serverNonce.length !== NONCE_BYTES ||
      !hello.hostId ||
      !hello.hostName
    ) {
      protocolError();
      return;
    }
    announcedHostName = hello.hostName;
    phase = "signing";
    if (mode === "pairing") answerPairing(id, hello);
    else answerAuth(id, hello);
  }

  async function answerPairing(id, hello) {
    try {
      const spki = await keys.exportSpki();
      const message = utf8(pairingTranscript(pairing.token, toHex(hello.serverNonce), spki));
      const signature = await keys.sign(message);
      if (!isCurrent(id)) return;
      pairing.hostId = hello.hostId;
      pairing.hostName = hello.hostName;
      const sent = transmit({
        pairRequest: {
          token: pairing.token,
          deviceName: pairing.deviceName,
          devicePublicKey: spki,
          signature,
          requestedScopes: REQUESTED_SCOPES,
        },
      });
      if (!sent) {
        fail("Connection lost during pairing.", "unreachable");
        return;
      }
      phase = "pairResponse";
      armHandshake(id);
      setStatus("pairing", null);
    } catch (error) {
      if (isCurrent(id)) fail(error instanceof KeyError ? error.message : "This browser could not pair.", "browser");
    }
  }

  async function answerAuth(id, hello) {
    try {
      const clientNonce = makeNonce();
      const message = utf8(authTranscript(identity.deviceId, toHex(hello.serverNonce), toHex(clientNonce)));
      const signature = await keys.sign(message);
      if (!isCurrent(id)) return;
      const sent = transmit({ clientAuth: { deviceId: identity.deviceId, clientNonce, signature } });
      if (!sent) {
        scheduleReconnect("Connection lost.");
        return;
      }
      phase = "authResult";
      armHandshake(id);
      setStatus("connecting", null);
    } catch (error) {
      if (!isCurrent(id)) return;
      const text = error instanceof KeyError ? error.message : "This browser could not sign in.";
      fail(text);
    }
  }

  function onPairing(env) {
    if (env.pairPending) {
      if (phase !== "pairResponse") {
        protocolError();
        return;
      }
      phase = "pendingApproval";
      cancelHandshake();
      setStatus("pending", null);
      return;
    }
    const decision = env.pairDecision;
    if (!decision) {
      protocolError();
      return;
    }
    if (!decision.accepted) {
      const reason = decision.reason && decision.reason !== DENIED_BY_HOST ? decision.reason : NOT_APPROVED;
      fail(reason, pairRefusalWord(decision.reason));
      return;
    }
    if (!decision.deviceId) {
      protocolError();
      return;
    }
    identity = { deviceId: decision.deviceId, hostId: pairing.hostId, hostName: pairing.hostName };
    emit({ type: "paired", identity: { ...identity }, scopes: [...decision.grantedScopes] });
    // The PC closes the pairing socket after its decision. Authenticate on a new one.
    clearTimers();
    attemptId += 1;
    dropSocket();
    mode = "paired";
    pairing = null;
    wasReady = false;
    reconnectAttempt = 0;
    openSocket();
  }

  function onAuthResult(env) {
    const result = env.authResult;
    if (!result) {
      protocolError();
      return;
    }
    if (!result.ok) {
      emit({ type: "rejected", hostId: identity?.hostId ?? "" });
      fail(t("pair.unknownDevice"), "removed");
      return;
    }
    phase = "ready";
    cancelHandshake();
    wasReady = true;
    reconnectAttempt = 0;
    setStatus("ready", null);
    emit({
      type: "ready",
      identity: { ...identity },
      hostName: announcedHostName,
      scopes: [...result.grantedScopes],
      serverTimeMs: Number(result.serverTimeMs) || 0,
    });
    // The sign-in frame just arrived, so the first silence check is QUIET_MS after it.
    armWatch(heardAt + quietMs);
  }

  function onReady(env) {
    if (env.response) {
      requests.resolve(env.response);
      return;
    }
    if (env.event) {
      emit({ type: "event", event: env.event });
      return;
    }
    protocolError();
  }

  /** A request, or an immediate NOT_CONNECTED result when the session is not ready. */
  function request(body) {
    if (status !== "ready" || socket === null) return Promise.resolve(failure("NOT_CONNECTED"));
    return requests.request(body);
  }

  /** The one timer of a ready link: it runs at `dueAt`, then decides again. */
  function armWatch(dueAt) {
    stopWatch();
    watchDueAt = dueAt;
    watchTimer = clock.setTimeout(() => {
      watchTimer = null;
      watchLink();
    }, Math.max(0, dueAt - clock.now()));
  }

  function watchLink() {
    if (status !== "ready" || socket === null) return;
    const now = clock.now();
    // After a pause the answer to an old ping cannot be trusted either way, so the page asks again.
    if (now - watchDueAt > LATE_MS) {
      sendPing(now);
      return;
    }
    if (pingSentAt !== null) {
      if (now - pingSentAt >= pingWaitMs) {
        lostLink();
        return;
      }
      armWatch(pingSentAt + pingWaitMs);
      return;
    }
    if (now - heardAt < quietMs) {
      armWatch(heardAt + quietMs);
      return;
    }
    sendPing(now);
  }

  function sendPing(now) {
    pingSentAt = now;
    pingOnce();
    armWatch(now + pingWaitMs);
  }

  /** The PC did not answer a ping in time: the socket is treated as closed by the network. */
  function lostLink() {
    attemptId += 1;
    scheduleReconnect(closeReasonText(1006, true));
  }

  function pingOnce() {
    const sentAt = clock.now();
    request({ ping: { clientTimeMs: sentAt } }).then((result) => {
      if (result.ok && result.response.pong && status === "ready") {
        emit({ type: "rtt", rttMs: Math.max(0, clock.now() - sentAt) });
      }
    });
  }

  return {
    /** Subscribes to connection events. Returns the unsubscribe function. */
    on(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    /** The current status, its plain error text and reason, and whether the PC ended the link with Disconnect. */
    getStatus() {
      return { status, error: statusError, reason: statusReason, disconnectedOnPc: heldByPc };
    },
    /** Starts pairing with a token from the browser link. No retries: a failure is final. */
    pair(token, deviceName) {
      clearTimers();
      attemptId += 1;
      dropSocket();
      requests.failAll("LOST");
      mode = "pairing";
      heldByPc = false;
      pairing = { token, deviceName, hostId: "", hostName: "" };
      identity = null;
      wasReady = false;
      reconnectAttempt = 0;
      openSocket();
    },
    /** Connects with a stored identity and authenticates. Retries after drops. */
    connectPaired(next) {
      clearTimers();
      attemptId += 1;
      dropSocket();
      requests.failAll("LOST");
      mode = "paired";
      heldByPc = false;
      identity = { deviceId: next.deviceId, hostId: next.hostId, hostName: next.hostName };
      pairing = null;
      wasReady = false;
      reconnectAttempt = 0;
      openSocket();
    },
    /** Skips the wait and tries again now, e.g. when the browser comes back online. */
    retryNow() {
      if (mode !== "paired" || reconnectTimer === null) return;
      cancelReconnect();
      openSocket();
    },
    /** Sends a request body (for example `{ watch: { stream: 'STREAM_USAGE' } }`). Never rejects. */
    request(body) {
      return request(body);
    },
    /** Sends an InputEvent. Fire and forget; returns false when it was not sent. */
    sendInput(input) {
      if (status !== "ready") return false;
      let bytes;
      try {
        bytes = frame({ input });
      } catch {
        return false;
      }
      return sendBytes(bytes);
    },
    /** Closes everything and forgets the identity in memory. Stored data is the store's job. */
    close() {
      clearTimers();
      attemptId += 1;
      dropSocket();
      requests.failAll("NOT_CONNECTED");
      mode = "idle";
      phase = "idle";
      identity = null;
      pairing = null;
      wasReady = false;
      reconnectAttempt = 0;
      setStatus("idle", null);
    },
  };
}
