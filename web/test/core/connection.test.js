import { test } from "node:test";
import assert from "node:assert/strict";

import { createConnection, QUIET_MS, REQUESTED_SCOPES, REQUEST_TIMEOUT_MS } from "../../public/js/core/connection.js";
import { decode, encode } from "../../public/js/core/proto.js";
import { createDeviceKeys, KeyError } from "../../public/js/core/keys.js";
import {
  expectedAuthTranscript,
  expectedPairingTranscript,
  FAKE_SIGNATURE,
  FAKE_SPKI,
  FakeSocket,
  fakeClock,
  fakeKeys,
  serverFrame,
  serverHello,
} from "./fakes.js";
import { memoryKeyStorage } from "./helpers.js";

const TOKEN = "cd".repeat(32);
const IDENTITY = { deviceId: "dev-1", hostId: "host-1", hostName: "Studio PC" };
const decoder = new TextDecoder();
const flush = () => new Promise((resolve) => setImmediate(resolve));

function setup(overrides = {}) {
  FakeSocket.reset();
  const clock = fakeClock();
  const keys = fakeKeys();
  const events = [];
  const conn = createConnection({
    socketFactory: (url) => new FakeSocket(url),
    url: () => "wss://pc.test:47653/",
    keys,
    clock,
    random: () => 1,
    makeNonce: () => new Uint8Array(32).fill(0xcd),
    ...overrides,
  });
  conn.on((event) => events.push(event));
  return { conn, clock, keys, events, socket: () => FakeSocket.instances.at(-1) };
}

function statuses(events) {
  return events.filter((event) => event.type === "status").map((event) => [event.status, event.error]);
}

function sent(socket) {
  return socket.sent.map((bytes) => decode("Envelope", bytes));
}

function lastStatus(events) {
  return statuses(events).at(-1);
}

/** Drives a fresh connection through a paired handshake and leaves it ready. */
async function readyConnection(overrides = {}) {
  const harness = setup(overrides);
  harness.conn.connectPaired(IDENTITY);
  const socket = harness.socket();
  socket.serverOpen();
  socket.serverSend(serverHello({ nonce: 9 }));
  await flush();
  socket.serverSend(serverFrame({ authResult: { ok: true, grantedScopes: REQUESTED_SCOPES, reason: "", serverTimeMs: 1 } }));
  return { ...harness, socket };
}

test("pairing sends a signed pair request with the browser's key and all scopes", async () => {
  const { conn, keys, socket: current } = setup();
  conn.pair(TOKEN, "Browser on iPhone");
  const socket = current();
  assert.equal(socket.url, "wss://pc.test:47653/");
  assert.equal(socket.binaryType, "arraybuffer");
  socket.serverOpen();
  socket.serverSend(serverHello({ nonce: 7 }));
  await flush();
  const [first] = sent(socket);
  assert.equal(first.pairRequest.token, TOKEN);
  assert.equal(first.pairRequest.deviceName, "Browser on iPhone");
  assert.deepEqual(first.pairRequest.devicePublicKey, FAKE_SPKI);
  assert.deepEqual(first.pairRequest.signature, FAKE_SIGNATURE);
  assert.deepEqual(first.pairRequest.requestedScopes, REQUESTED_SCOPES);
  assert.equal(decoder.decode(keys.signed[0]), expectedPairingTranscript(TOKEN, 7));
  assert.equal(conn.getStatus().status, "pairing");
});

test("a full pairing ends authenticated, and the identity is announced", async () => {
  const { conn, keys, events } = setup();
  conn.pair(TOKEN, "Browser on iPhone");
  const first = FakeSocket.instances[0];
  first.serverOpen();
  first.serverSend(serverHello({ nonce: 7 }));
  await flush();
  first.serverSend(serverFrame({ pairPending: {} }));
  assert.equal(lastStatus(events)[0], "pending");
  first.serverSend(
    serverFrame({
      pairDecision: { accepted: true, deviceId: "dev-1", grantedScopes: ["SCOPE_USAGE_READ", "SCOPE_SYSTEM_READ"] },
    }),
  );
  const paired = events.find((event) => event.type === "paired");
  assert.deepEqual(paired.identity, IDENTITY);
  assert.deepEqual(paired.scopes, ["SCOPE_USAGE_READ", "SCOPE_SYSTEM_READ"]);
  assert.equal(first.closedWith, 1000);

  const second = FakeSocket.instances[1];
  assert.ok(second && second !== first);
  second.serverOpen();
  second.serverSend(serverHello({ nonce: 9 }));
  await flush();
  const auth = sent(second)[0].clientAuth;
  assert.equal(auth.deviceId, "dev-1");
  assert.deepEqual(auth.clientNonce, new Uint8Array(32).fill(0xcd));
  assert.deepEqual(auth.signature, FAKE_SIGNATURE);
  assert.equal(decoder.decode(keys.signed[1]), expectedAuthTranscript("dev-1", 9, new Uint8Array(32).fill(0xcd)));

  second.serverSend(serverFrame({ authResult: { ok: true, grantedScopes: REQUESTED_SCOPES, reason: "", serverTimeMs: 1_800_000_000_000 } }));
  assert.equal(lastStatus(events)[0], "ready");
  const ready = events.find((event) => event.type === "ready");
  assert.deepEqual(ready.identity, IDENTITY);
  assert.equal(ready.hostName, "Studio PC");
  assert.equal(ready.serverTimeMs, 1_800_000_000_000, "the PC's clock at sign-in comes with ready");
  assert.ok(conn.getStatus().status === "ready");
});

test("a denied pairing fails plainly and does not retry", async () => {
  const { conn, events, clock } = setup();
  conn.pair(TOKEN, "Browser on iPhone");
  const socket = FakeSocket.instances[0];
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  socket.serverSend(serverFrame({ pairDecision: { accepted: false, reason: "Denied on host" } }));
  assert.deepEqual(lastStatus(events), ["failed", "The PC did not approve this browser."]);
  assert.equal(socket.closedWith, 1000);
  clock.advance(60000);
  assert.equal(FakeSocket.instances.length, 1);
});

test("the host's own denial reason is shown when it has one", async () => {
  const { conn, events } = setup();
  conn.pair(TOKEN, "Browser");
  const socket = FakeSocket.instances[0];
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  socket.serverSend(serverFrame({ pairDecision: { accepted: false, reason: "Pairing code invalid or expired" } }));
  assert.deepEqual(lastStatus(events), ["failed", "Pairing code invalid or expired"]);
});

test("pairing gives up when the PC cannot be reached within 10 seconds", () => {
  const { conn, events, clock } = setup();
  conn.pair(TOKEN, "Browser");
  clock.advance(9999);
  assert.equal(lastStatus(events)[0], "connecting");
  clock.advance(1);
  assert.deepEqual(lastStatus(events), ["failed", "Could not reach the PC."]);
});

test("pairing times out with a plain message when the PC stops answering", async () => {
  const { conn, events, clock } = setup();
  conn.pair(TOKEN, "Browser");
  FakeSocket.instances[0].serverOpen();
  clock.advance(10000);
  assert.deepEqual(lastStatus(events), ["failed", "The PC did not answer in time."]);
});

test("a pairing socket closed with a policy code is refused in plain words", () => {
  const { conn, events } = setup();
  conn.pair(TOKEN, "Browser");
  FakeSocket.instances[0].serverOpen();
  FakeSocket.instances[0].serverClose(1008);
  assert.deepEqual(lastStatus(events), ["failed", "The PC refused this connection."]);
});

test("losing the connection while waiting for approval is final for pairing", async () => {
  const { conn, events, clock } = setup();
  conn.pair(TOKEN, "Browser");
  const socket = FakeSocket.instances[0];
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  socket.serverSend(serverFrame({ pairPending: {} }));
  socket.serverClose(1006);
  assert.deepEqual(lastStatus(events), ["failed", "Connection lost."]);
  clock.advance(60000);
  assert.equal(FakeSocket.instances.length, 1);
});

test("a paired connection authenticates, then requests and events flow", async () => {
  const { conn, events, socket, clock } = await readyConnection();
  assert.deepEqual(lastStatus(events), ["ready", null]);
  clock.advance(QUIET_MS);
  const pingFrame = sent(socket).find((env) => env.request?.ping);
  assert.ok(pingFrame, "a ping is sent once the link has been quiet for 5 seconds");
  socket.serverSend(
    serverFrame({ response: { id: pingFrame.request.id, ok: true, pong: { clientTimeMs: 0, serverTimeMs: 5 } } }),
  );
  await flush();
  assert.ok(events.some((event) => event.type === "rtt" && typeof event.rttMs === "number"));

  const watching = conn.request({ watch: { stream: "STREAM_USAGE" } });
  const watch = sent(socket).find((env) => env.request?.watch);
  assert.equal(watch.request.watch.stream, "STREAM_USAGE");
  socket.serverSend(serverFrame({ response: { id: watch.request.id, ok: true, ack: {} } }));
  assert.equal((await watching).ok, true);

  socket.serverSend(serverFrame({ event: { usage: { fetchedAtMs: 1, providers: [] } } }));
  const pushed = events.find((event) => event.type === "event");
  assert.deepEqual(pushed.event, { usage: { fetchedAtMs: 1, providers: [] } });
});

test("a request answered with an error resolves with the host's code and message", async () => {
  const { conn, socket } = await readyConnection();
  const pending = conn.request({ runMacro: { macroId: "open-docs", confirmAcknowledged: false } });
  const frame = sent(socket).find((env) => env.request?.runMacro);
  socket.serverSend(
    serverFrame({
      response: {
        id: frame.request.id,
        ok: false,
        error: { code: "BUSY", message: "Macro is busy", retryable: true },
      },
    }),
  );
  assert.deepEqual(await pending, { ok: false, code: "BUSY", message: "Macro is busy", retryable: true });
});

test("requests fail at once when not connected, and time out when the PC answers nothing", async () => {
  const offline = setup();
  assert.equal((await offline.conn.request({ ping: { clientTimeMs: 0 } })).code, "NOT_CONNECTED");

  // The PC keeps sending frames, so the link is alive; only the request goes unanswered.
  const { conn, clock, socket } = await readyConnection();
  const waiting = conn.request({ watch: { stream: "STREAM_MACROS" } });
  for (let elapsed = 0; elapsed < REQUEST_TIMEOUT_MS; elapsed += 3000) {
    clock.advance(3000);
    socket.serverSend(serverFrame({ event: { usage: { fetchedAtMs: 1, providers: [] } } }));
  }
  const result = await waiting;
  assert.equal(result.code, "TIMEOUT");
  assert.equal(result.message, "The PC did not answer in time.");
});

test("input events are sent only while ready and carry the decoded fields", async () => {
  const offline = setup();
  assert.equal(offline.conn.sendInput({ keyChord: { modifiers: [], key: "a" } }), false);

  const { conn, socket } = await readyConnection();
  assert.equal(conn.sendInput({ keyChord: { modifiers: ["MODIFIER_CTRL"], key: "c" } }), true);
  const last = sent(socket).at(-1);
  assert.deepEqual(last.input, { keyChord: { modifiers: ["MODIFIER_CTRL"], key: "c" } });
});

test("a dropped paired connection reconnects with 1, 2, 4 second steps", () => {
  const { conn, events, clock } = setup();
  conn.connectPaired(IDENTITY);
  const steps = [1000, 2000, 4000];
  for (const [index, step] of steps.entries()) {
    const socket = FakeSocket.instances[index];
    socket.serverClose(1006);
    assert.deepEqual(lastStatus(events), ["offline", "Could not reach the PC."]);
    clock.advance(step - 1);
    assert.equal(FakeSocket.instances.length, index + 1);
    clock.advance(1);
    assert.equal(FakeSocket.instances.length, index + 2);
  }
});

test("a drop after ready shows reconnecting with the close reason and retries after one second", async () => {
  const { conn, events, clock, socket } = await readyConnection();
  socket.serverClose(1006);
  assert.deepEqual(lastStatus(events), ["reconnecting", "Connection lost."]);
  clock.advance(1000);
  const again = FakeSocket.instances.at(-1);
  assert.notEqual(again, socket);
  again.serverOpen();
  again.serverSend(serverHello());
  await flush();
  assert.equal(sent(again)[0].clientAuth.deviceId, "dev-1");
  assert.equal(conn.getStatus().status, "connecting");
});

test("a paired connection that never answers the hello is retried", () => {
  const { conn, events, clock } = setup();
  conn.connectPaired(IDENTITY);
  FakeSocket.instances[0].serverOpen();
  clock.advance(10000);
  assert.deepEqual(lastStatus(events), ["offline", "The PC did not answer in time."]);
  assert.equal(conn.getStatus().status, "offline");
});

test("an authentication refusal stops the connection with a plain message", async () => {
  const { conn, events, clock } = setup();
  conn.connectPaired(IDENTITY);
  const socket = FakeSocket.instances[0];
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  socket.serverSend(serverFrame({ authResult: { ok: false, grantedScopes: [], reason: "Authentication failed", serverTimeMs: 1 } }));
  assert.deepEqual(lastStatus(events), [
    "failed",
    "This PC no longer knows this device. Scan its QR code again to pair.",
  ]);
  const rejected = events.find((event) => event.type === "rejected");
  assert.deepEqual(rejected, { type: "rejected", hostId: "host-1" });
  clock.advance(60000);
  assert.equal(FakeSocket.instances.length, 1);
});

test("a network failure while signing in is not a rejection and keeps retrying", async () => {
  const { conn, events, clock } = setup();
  conn.connectPaired(IDENTITY);
  const socket = FakeSocket.instances[0];
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  socket.onclose({ code: 1006 });
  assert.equal(events.some((event) => event.type === "rejected"), false);
  assert.equal(conn.getStatus().status, "offline");
  clock.advance(1000);
  assert.ok(FakeSocket.instances.length > 1, "a new attempt opens after the drop");
});

test("an unreadable frame from the PC reconnects and fails pending requests", async () => {
  const { conn, events, socket } = await readyConnection();
  const waiting = conn.request({ watch: { stream: "STREAM_SYSTEM" } });
  socket.serverSend(new Uint8Array([0xff, 0xff]).buffer);
  assert.deepEqual(lastStatus(events), [
    "reconnecting",
    "The PC sent something this browser does not understand.",
  ]);
  assert.equal((await waiting).code, "LOST");
});

test("a text frame is a protocol error", async () => {
  const { events, socket } = await readyConnection();
  socket.serverSend("hello");
  assert.equal(lastStatus(events)[0], "reconnecting");
});

test("a socket that cannot be created is reported, and paired connections retry", () => {
  const { conn, events, clock } = setup({
    socketFactory: () => {
      throw new Error("bad url");
    },
  });
  conn.connectPaired(IDENTITY);
  assert.deepEqual(lastStatus(events), ["offline", "Could not set up a secure connection."]);
  clock.advance(1000);
  assert.equal(lastStatus(events)[0], "offline");
});

test("a key failure during authentication is terminal and says what happened", async () => {
  const keyError = new KeyError("This browser cannot keep a device key.");
  const { conn, events } = setup({ keys: fakeKeys({ failSign: keyError }) });
  conn.connectPaired(IDENTITY);
  const socket = FakeSocket.instances[0];
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  assert.deepEqual(lastStatus(events), ["failed", "This browser cannot keep a device key."]);
});

test("retryNow reconnects straight away instead of waiting", () => {
  const { conn, events } = setup();
  conn.connectPaired(IDENTITY);
  FakeSocket.instances[0].serverClose(1006);
  assert.equal(lastStatus(events)[0], "offline");
  conn.retryNow();
  assert.equal(FakeSocket.instances.length, 2);
});

test("close stops everything, resolves pending requests and returns to idle", async () => {
  const { conn, events, clock, socket } = await readyConnection();
  const waiting = conn.request({ watch: { stream: "STREAM_USAGE" } });
  conn.close();
  assert.equal(socket.closedWith, 1000);
  assert.deepEqual(lastStatus(events), ["idle", null]);
  assert.equal((await waiting).code, "NOT_CONNECTED");
  clock.advance(120000);
  assert.equal(FakeSocket.instances.length, 1);
  assert.equal(clock.pendingCount(), 0);
});

test("unsubscribing stops events", () => {
  const { conn } = setup();
  const seen = [];
  const stop = conn.on((event) => seen.push(event));
  stop();
  conn.connectPaired(IDENTITY);
  assert.equal(seen.length, 0);
});

test("the encoder is used for every outgoing frame", async () => {
  const { socket } = await readyConnection();
  for (const frame of socket.sent) {
    assert.deepEqual(encode("Envelope", decode("Envelope", frame)), frame);
  }
});

test("the real device key module signs through a fake WebCrypto", async () => {
  const fakeSubtle = {
    generateKey: async () => ({ privateKey: { type: "private" }, publicKey: { type: "public" } }),
    exportKey: async () => FAKE_SPKI.slice().buffer,
    sign: async () => FAKE_SIGNATURE.slice().buffer,
  };
  const keys = createDeviceKeys({ subtle: fakeSubtle, storage: memoryKeyStorage() });
  const { conn, events } = setup({ keys });
  conn.pair(TOKEN, "Browser on iPhone");
  const socket = FakeSocket.instances[0];
  socket.serverOpen();
  socket.serverSend(serverHello({ nonce: 3 }));
  await flush();
  const [first] = sent(socket);
  assert.deepEqual(first.pairRequest.devicePublicKey, FAKE_SPKI);
  assert.deepEqual(first.pairRequest.signature, FAKE_SIGNATURE);
  socket.serverSend(serverFrame({ pairPending: {} }));
  assert.equal(lastStatus(events)[0], "pending");
});

// The reason word of each failed status: what the pairing screens read instead of the PC's sentence.
function failedReasons(events) {
  return events.filter((event) => event.type === "status" && event.status === "failed").map((event) => event.reason);
}

test("each refused pairing reason reaches the screens as its word", async () => {
  const cases = [
    ["Pairing code invalid or expired", "used"],
    ["Denied on host", "refused"],
    ["No answer on the PC. Try again.", "no-answer"],
    ["Pairing failed", "storage"],
  ];
  for (const [reason, word] of cases) {
    const { conn, events } = setup();
    conn.pair(TOKEN, "Browser");
    const socket = FakeSocket.instances.at(-1);
    socket.serverOpen();
    socket.serverSend(serverHello());
    await flush();
    socket.serverSend(serverFrame({ pairDecision: { accepted: false, reason } }));
    assert.deepEqual(failedReasons(events), [word], reason);
  }
});

test("a pairing the PC never answers, or that is closed, is 'unreachable' for the screens", () => {
  const timed = setup();
  timed.conn.pair(TOKEN, "Browser");
  timed.clock.advance(10000);
  assert.deepEqual(failedReasons(timed.events), ["unreachable"]);

  const closed = setup();
  closed.conn.pair(TOKEN, "Browser");
  FakeSocket.instances.at(-1).serverOpen();
  FakeSocket.instances.at(-1).serverClose(1008);
  assert.deepEqual(failedReasons(closed.events), ["unreachable"]);
});

test("a device the PC no longer knows is 'removed' when it signs in", async () => {
  const { conn, events } = setup();
  conn.connectPaired(IDENTITY);
  const socket = FakeSocket.instances.at(-1);
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  socket.serverSend(serverFrame({ authResult: { ok: false, grantedScopes: [], reason: "", serverTimeMs: 0 } }));
  assert.deepEqual(failedReasons(events), ["removed"]);
});

test("a Disconnect on the PC ends the link with 4001: no timer, no retry, and only connectPaired connects", async () => {
  const { conn, events, clock, socket } = await readyConnection();
  socket.serverClose(4001);
  assert.deepEqual(lastStatus(events), ["failed", "Disconnected on the PC."]);
  assert.equal(conn.getStatus().disconnectedOnPc, true);
  const sockets = FakeSocket.instances.length;
  clock.advance(10 * 60 * 1000);
  conn.retryNow();
  assert.equal(FakeSocket.instances.length, sockets, "no timer and no retry");
  assert.equal(conn.getStatus().status, "failed");
  conn.connectPaired(IDENTITY);
  assert.equal(FakeSocket.instances.length, sockets + 1, "Connect again connects");
  assert.equal(conn.getStatus().disconnectedOnPc, false);
});

test("a new pairing after a Disconnect on the PC is an explicit act and opens a socket", async () => {
  const { conn, socket } = await readyConnection();
  socket.serverClose(4001);
  const sockets = FakeSocket.instances.length;
  conn.pair(TOKEN, "Browser");
  assert.equal(FakeSocket.instances.length, sockets + 1);
  assert.equal(conn.getStatus().disconnectedOnPc, false);
});
