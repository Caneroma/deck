import { test } from "node:test";
import assert from "node:assert/strict";

import { createStore } from "../../public/js/core/store.js";
import { decode } from "../../public/js/core/proto.js";
import { DEFAULT_LAYOUT } from "../../public/js/core/layout.js";
import { clearIdentity, clearLayout, memoryStorage, stableDeviceSuffix, writeIdentity, writeLayout } from "../../public/js/core/persist.js";
import { browserDeviceName } from "../../public/js/core/messages.js";
import { FakeSocket, fakeClock, fakeKeys, serverFrame, serverHello } from "./fakes.js";
import { createKept } from "../../public/js/deck/kept.js";
import { createChats } from "../../public/js/deck/chats-watch.js";

const TOKEN = "ef".repeat(32);
const flush = () => new Promise((resolve) => setImmediate(resolve));
const SCOPES = [
  "SCOPE_USAGE_READ",
  "SCOPE_SYSTEM_READ",
  "SCOPE_MACROS_READ",
  "SCOPE_MACROS_RUN",
  "SCOPE_INPUT_CONTROL",
];

function harness({ hash = "", identity = null, layout = null, keys = fakeKeys() } = {}) {
  FakeSocket.reset();
  const clock = fakeClock();
  const storage = memoryStorage();
  if (identity) {
    writeIdentity(storage, identity);
    if (layout) writeLayout(storage, identity.hostId, layout);
  }
  const order = [];
  const replaceCalls = [];
  const target = {
    handlers: {},
    addEventListener(type, handler) {
      this.handlers[type] = handler;
    },
  };
  const store = createStore({
    storage,
    keys,
    clock,
    location: { hash, pathname: "/app", search: "" },
    history: {
      state: null,
      replaceState: (...args) => {
        order.push("replaceState");
        replaceCalls.push(args);
      },
    },
    eventTarget: target,
    socketFactory: (url) => {
      order.push("socket");
      return new FakeSocket(url);
    },
    url: () => "wss://pc.test:47653/",
    deviceName: () => "Browser on iPhone",
    random: () => 1,
  });
  return {
    store,
    storage,
    clock,
    keys,
    order,
    replaceCalls,
    target,
    socket: () => FakeSocket.instances.at(-1),
  };
}

function requestsOf(socket) {
  return socket.sent
    .map((bytes) => decode("Envelope", bytes))
    .filter((env) => env.request)
    .map((env) => env.request);
}

function lastRequest(socket, key) {
  return requestsOf(socket).filter((request) => request[key] !== undefined).at(-1);
}

/** Pairs through a browser link and returns the authenticated socket. */
async function pairThroughLink(h) {
  const outcome = h.store.pairFromLink(`https://pc.test:47653/#pair=${TOKEN}`);
  const first = h.socket();
  first.serverOpen();
  first.serverSend(serverHello());
  await flush();
  first.serverSend(serverFrame({ pairDecision: { accepted: true, deviceId: "dev-1", grantedScopes: SCOPES } }));
  const second = h.socket();
  second.serverOpen();
  second.serverSend(serverHello());
  await flush();
  second.serverSend(serverFrame({ authResult: { ok: true, grantedScopes: SCOPES, reason: "", serverTimeMs: 1 } }));
  return { outcome: await outcome, socket: second };
}

/** Starts a store that already has a stored identity and is ready. */
async function readyStore(options = {}) {
  const identity = { deviceId: "dev-1", hostId: "host-1", hostName: "Studio PC" };
  const h = harness({ identity, ...options });
  h.store.init();
  const socket = h.socket();
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  socket.serverSend(serverFrame({ authResult: { ok: true, grantedScopes: SCOPES, reason: "", serverTimeMs: 1 } }));
  return { ...h, socket };
}

// Signs in with the PC's clock at `pcNow` while this phone's clock reads `phoneNow`; returns the store's state.
async function signInWithClocks({ pcNow, phoneNow }) {
  const identity = { deviceId: "dev-1", hostId: "host-1", hostName: "Studio PC" };
  const h = harness({ identity });
  h.clock.advance(phoneNow);
  h.store.init();
  const socket = h.socket();
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  socket.serverSend(serverFrame({ authResult: { ok: true, grantedScopes: SCOPES, reason: "", serverTimeMs: pcNow } }));
  return h.store.getState();
}

const PC_NOW = 1_800_000_000_000;
const HOUR_MS = 3_600_000;

test("the PC's clock at sign-in sets the offset; the phone's clock may be hours off", async () => {
  const level = await signInWithClocks({ pcNow: PC_NOW, phoneNow: PC_NOW });
  assert.equal(level.pcClockOffsetMs, 0, "the same clock");
  const ahead = await signInWithClocks({ pcNow: PC_NOW, phoneNow: PC_NOW + 5 * HOUR_MS });
  assert.equal(ahead.pcClockOffsetMs, -5 * HOUR_MS, "this phone is 5 hours ahead");
  const behind = await signInWithClocks({ pcNow: PC_NOW, phoneNow: PC_NOW - 5 * HOUR_MS });
  assert.equal(behind.pcClockOffsetMs, 5 * HOUR_MS, "this phone is 5 hours behind");
});

test("this phone's clock plus the offset is the PC's time, whatever the phone's clock says", async () => {
  const phoneNow = PC_NOW + 7 * HOUR_MS;
  const state = await signInWithClocks({ pcNow: PC_NOW, phoneNow });
  assert.equal(phoneNow + state.pcClockOffsetMs, PC_NOW);
});

test("a PC that gives no time leaves the offset at 0", async () => {
  const state = await signInWithClocks({ pcNow: 0, phoneNow: PC_NOW + 5 * HOUR_MS });
  assert.equal(state.pcClockOffsetMs, 0);
});

test("without a stored identity the store is idle and opens nothing", () => {
  const h = harness();
  h.store.init();
  assert.equal(FakeSocket.instances.length, 0);
  assert.equal(h.store.getState().connection, "idle");
});

test("a pairing token in the hash is removed from the address bar before any socket opens", () => {
  const h = harness({ hash: `#pair=${TOKEN}` });
  h.store.init();
  assert.deepEqual(h.order.slice(0, 2), ["replaceState", "socket"]);
  assert.deepEqual(h.replaceCalls[0].slice(1), ["", "/app"]);
  assert.equal(h.store.getState().connection, "connecting");
});

test("pairing through the link stores only the identity and becomes ready", async () => {
  const h = harness({ hash: `#pair=${TOKEN}` });
  h.store.init();
  const first = h.socket();
  first.serverOpen();
  first.serverSend(serverHello());
  await flush();
  first.serverSend(serverFrame({ pairDecision: { accepted: true, deviceId: "dev-1", grantedScopes: SCOPES } }));
  const second = h.socket();
  second.serverOpen();
  second.serverSend(serverHello());
  await flush();
  second.serverSend(serverFrame({ authResult: { ok: true, grantedScopes: SCOPES, reason: "", serverTimeMs: 1 } }));
  await flush();

  const state = h.store.getState();
  assert.equal(state.connection, "ready");
  assert.equal(state.hostName, "Studio PC");
  assert.equal(state.hostId, "host-1");
  assert.equal(state.deviceId, "dev-1");
  assert.deepEqual(state.scopes, SCOPES);
  const saved = h.storage.getItem("open-deck.identity");
  assert.deepEqual(JSON.parse(saved), { deviceId: "dev-1", hostId: "host-1", hostName: "Studio PC" });
  assert.equal(saved.includes("privateKey"), false);
});

test("pairFromLink resolves once the PC has approved and the device is ready", async () => {
  const h = harness();
  const { outcome } = await pairThroughLink(h);
  assert.deepEqual(outcome, { ok: true, message: null });
});

test("a denied pairing resolves with the PC's message and keeps nothing", async () => {
  const h = harness();
  const outcome = h.store.pairFromLink(TOKEN);
  const first = h.socket();
  first.serverOpen();
  first.serverSend(serverHello());
  await flush();
  first.serverSend(serverFrame({ pairDecision: { accepted: false, reason: "Denied on host" } }));
  assert.deepEqual(await outcome, { ok: false, message: "The PC did not approve this browser." });
  assert.equal(h.storage.getItem("open-deck.identity"), null);
  assert.equal(h.store.getState().connection, "failed");
});

test("a text that is not a pairing link fails at once", async () => {
  const h = harness();
  const result = await h.store.pairFromLink("hello there");
  assert.equal(result.ok, false);
  assert.equal(FakeSocket.instances.length, 0);
  assert.equal(h.store.getState().connection, "failed");
  assert.match(h.store.getState().error, /pairing link/);
});

test("a stored identity connects on start and authenticates", async () => {
  const h = await readyStore();
  assert.equal(h.store.getState().connection, "ready");
  assert.equal(h.store.getState().hostName, "Studio PC");
  assert.deepEqual(await h.store.connect(), { ok: true, message: null });
});

test("watch sends one Watch for the first watcher and one Unwatch for the last", async () => {
  const h = await readyStore();
  await h.store.watch("usage");
  await h.store.watch("usage");
  const watches = requestsOf(h.socket).filter((request) => request.watch?.stream === "STREAM_USAGE");
  assert.equal(watches.length, 1);

  h.socket.serverSend(serverFrame({ event: { usage: { fetchedAtMs: 7, providers: [] } } }));
  assert.equal(h.store.getState().usage.fetchedAtMs, 7);

  await h.store.unwatch("usage");
  assert.equal(h.store.getState().usage.fetchedAtMs, 7, "one watcher still wants usage");
  assert.equal(lastRequest(h.socket, "unwatch"), undefined);

  await h.store.unwatch("usage");
  assert.equal(lastRequest(h.socket, "unwatch").unwatch.stream, "STREAM_USAGE");
  assert.equal(h.store.getState().usage, null);
});

test("a stream is watched again after a reconnect", async () => {
  const h = await readyStore();
  await h.store.watch("system");
  h.socket.serverClose(1006);
  assert.equal(h.store.getState().connection, "reconnecting");
  h.clock.advance(1000);
  const again = FakeSocket.instances.at(-1);
  again.serverOpen();
  again.serverSend(serverHello());
  await flush();
  again.serverSend(serverFrame({ authResult: { ok: true, grantedScopes: SCOPES, reason: "", serverTimeMs: 1 } }));
  await flush();
  const streams = requestsOf(again).filter((r) => r.watch).map((r) => r.watch.stream);
  assert.deepEqual(streams, ["STREAM_SYSTEM", "STREAM_CONFIG"]);
});

test("the layout falls back to the six default pages when the PC sends none within 3 seconds", async () => {
  const h = await readyStore();
  assert.equal(h.store.getState().layout, null);
  assert.equal(lastRequest(h.socket, "watch").watch.stream, "STREAM_CONFIG");
  h.clock.advance(2999);
  assert.equal(h.store.getState().layout, null);
  h.clock.advance(1);
  assert.deepEqual(h.store.getState().layout, DEFAULT_LAYOUT);
});

test("a HostConfig from the PC sets the layout and is kept for the next launch", async () => {
  const h = await readyStore();
  h.socket.serverSend(
    serverFrame({
      event: {
        hostConfig: {
          revision: 2,
          pages: [
            { id: "media", enabled: true },
            { id: "usage", enabled: true },
            { id: "keyboard", enabled: false },
          ],
        },
      },
    }),
  );
  const layout = h.store.getState().layout;
  assert.deepEqual(layout.map((page) => page.id).slice(0, 2), ["media", "usage"]);
  assert.equal(layout.find((page) => page.id === "keyboard").enabled, false);
  h.clock.advance(5000);
  assert.equal(h.store.getState().layout, layout, "a live layout is not replaced by the fallback");
  assert.equal(JSON.parse(h.storage.getItem("open-deck.layout.host-1")).length, 6);
});

test("an older HostConfig revision does not replace a newer one", async () => {
  const h = await readyStore();
  const config = (revision, id) =>
    serverFrame({ event: { hostConfig: { revision, pages: [{ id, enabled: true }] } } });
  h.socket.serverSend(config(5, "media"));
  h.socket.serverSend(config(4, "keyboard"));
  assert.equal(h.store.getState().layout[0].id, "media");
});

test("a PC without the layout stream gets the default pages at once", async () => {
  const h = await readyStore();
  h.socket.serverSend(serverFrame({ response: { id: lastRequest(h.socket, "watch").id, ok: false, error: { code: "INVALID_ARGUMENT", message: "Invalid stream", retryable: false } } }));
  await flush();
  assert.deepEqual(h.store.getState().layout, DEFAULT_LAYOUT);
});

test("a cached layout shows at launch, then the default after 3 seconds without a live one", async () => {
  const cached = [{ id: "keyboard", enabled: true }];
  const identity = { deviceId: "dev-1", hostId: "host-1", hostName: "Studio PC" };
  const h = harness({ identity, layout: cached });
  h.store.init();
  assert.deepEqual(h.store.getState().layout, cached);
  const socket = h.socket();
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  socket.serverSend(serverFrame({ authResult: { ok: true, grantedScopes: SCOPES, reason: "", serverTimeMs: 1 } }));
  h.clock.advance(3000);
  assert.deepEqual(h.store.getState().layout, DEFAULT_LAYOUT);
});

test("runMacro reports the run id, or the PC's message when it cannot run", async () => {
  const h = await readyStore();
  const running = h.store.runMacro("open-docs", true);
  const request = lastRequest(h.socket, "runMacro");
  assert.equal(request.runMacro.macroId, "open-docs");
  assert.equal(request.runMacro.confirmAcknowledged, true);
  h.socket.serverSend(serverFrame({ response: { id: request.id, ok: true, runAck: { runId: "run-9" } } }));
  assert.deepEqual(await running, { ok: true, message: null, runId: "run-9" });

  const busy = h.store.runMacro("open-docs");
  const again = lastRequest(h.socket, "runMacro");
  h.socket.serverSend(
    serverFrame({ response: { id: again.id, ok: false, error: { code: "BUSY", message: "Macro is busy", retryable: true } } }),
  );
  assert.deepEqual(await busy, { ok: false, message: "Macro is busy", runId: null });
});

test("media controls address the active player and volume is clamped to 0 to 1", async () => {
  const h = await readyStore();
  h.socket.serverSend(
    serverFrame({ event: { media: { available: true, activePlayerId: "spotify", players: [], title: "Song" } } }),
  );
  void h.store.mediaControl({ action: "MEDIA_ACTION_PLAY" });
  assert.equal(lastRequest(h.socket, "mediaControl").mediaControl.playerId, "spotify");
  void h.store.setVolume(150);
  assert.equal(lastRequest(h.socket, "mediaControl").mediaControl.volume, 1);
  void h.store.setVolume(-5);
  assert.equal(lastRequest(h.socket, "mediaControl").mediaControl.volume, 0);
  void h.store.setMute(true);
  const mute = lastRequest(h.socket, "mediaControl").mediaControl;
  assert.equal(mute.action, "MEDIA_ACTION_SET_MUTE");
  assert.equal(mute.flag, true);
});

test("system power sends the action and reports a refusal message", async () => {
  const h = await readyStore();
  const sent = h.store.systemPower("POWER_ACTION_SUSPEND");
  const request = lastRequest(h.socket, "systemPower");
  assert.equal(request.systemPower.action, "POWER_ACTION_SUSPEND");
  h.socket.serverSend(
    serverFrame({ response: { id: request.id, ok: false, error: { code: "PERMISSION_DENIED", message: "", retryable: false } } }),
  );
  const result = await sent;
  assert.equal(result.ok, false);
  assert.equal(typeof result.message, "string");
  assert.equal(result.code, "PERMISSION_DENIED");
});

test("media artwork is fetched once and then served from the cache", async () => {
  const h = await readyStore();
  const first = h.store.getMediaArtwork("0123456789abcdef");
  const request = lastRequest(h.socket, "getMediaArtwork");
  const second = h.store.getMediaArtwork("0123456789abcdef");
  h.socket.serverSend(
    serverFrame({
      response: {
        id: request.id,
        ok: true,
        mediaArtwork: { artworkId: "0123456789abcdef", mimeType: "image/png", data: new Uint8Array([137, 80, 78, 71]) },
      },
    }),
  );
  const value = await first;
  assert.equal(value.mime, "image/png");
  assert.deepEqual(value.data, new Uint8Array([137, 80, 78, 71]));
  assert.equal(await second, value);
  assert.equal(await h.store.getMediaArtwork("0123456789abcdef"), value);
  assert.equal(requestsOf(h.socket).filter((r) => r.getMediaArtwork).length, 1);
});

test("macro icons are requested per icon hash, cached, and answered by the PC", async () => {
  const h = await readyStore();
  const first = h.store.getMacroIcon("open-docs", "0123456789abcdef");
  const request = lastRequest(h.socket, "getMacroIcon");
  assert.equal(request.getMacroIcon.macroId, "open-docs");
  h.socket.serverSend(
    serverFrame({
      response: {
        id: request.id,
        ok: true,
        macroIcon: { mimeType: "image/png", data: new Uint8Array([137, 80, 78, 71]) },
      },
    }),
  );
  const value = await first;
  assert.equal(value.mime, "image/png");
  assert.deepEqual(value.data, new Uint8Array([137, 80, 78, 71]));
  assert.equal(await h.store.getMacroIcon("open-docs", "0123456789abcdef"), value);
  assert.equal(requestsOf(h.socket).filter((r) => r.getMacroIcon).length, 1);
});

test("a changed icon hash asks the PC again instead of returning the old icon", async () => {
  const h = await readyStore();
  const first = h.store.getMacroIcon("open-docs", "0123456789abcdef");
  const one = lastRequest(h.socket, "getMacroIcon");
  h.socket.serverSend(serverFrame({ response: { id: one.id, ok: true, macroIcon: { mimeType: "image/png", data: new Uint8Array([1]) } } }));
  await first;
  const second = h.store.getMacroIcon("open-docs", "fedcba9876543210");
  const two = lastRequest(h.socket, "getMacroIcon");
  assert.notEqual(two.id, one.id);
  h.socket.serverSend(serverFrame({ response: { id: two.id, ok: true, macroIcon: { mimeType: "image/png", data: new Uint8Array([2]) } } }));
  assert.deepEqual((await second).data, new Uint8Array([2]));
});

test("a macro with no icon hash is not requested", async () => {
  const h = await readyStore();
  assert.equal(await h.store.getMacroIcon("open-docs", ""), null);
  assert.equal(await h.store.getMacroIcon("open-docs"), null);
  assert.equal(requestsOf(h.socket).filter((r) => r.getMacroIcon).length, 0);
});

test("an error or empty icon answer gives null and is not cached", async () => {
  const h = await readyStore();
  const failed = h.store.getMacroIcon("open-docs", "0123456789abcdef");
  const one = lastRequest(h.socket, "getMacroIcon");
  h.socket.serverSend(
    serverFrame({
      response: { id: one.id, ok: false, error: { code: "NOT_FOUND", message: "Icon not found.", retryable: false } },
    }),
  );
  assert.equal(await failed, null);
  const empty = h.store.getMacroIcon("open-docs", "0123456789abcdef");
  const two = lastRequest(h.socket, "getMacroIcon");
  assert.notEqual(two.id, one.id);
  h.socket.serverSend(serverFrame({ response: { id: two.id, ok: true, macroIcon: { mimeType: "image/png", data: new Uint8Array() } } }));
  assert.equal(await empty, null);
  assert.equal(requestsOf(h.socket).filter((r) => r.getMacroIcon).length, 2);
});

test("refreshUsage locks each provider for a minute, or for the wait the PC names", async () => {
  const h = await readyStore();
  const pending = h.store.refreshUsage(["claude"]);
  const request = lastRequest(h.socket, "refreshUsage");
  assert.equal(request.refreshUsage.providerId, "claude");
  assert.equal(h.store.getState().usageRefreshLocks.claude, h.clock.now() + 60000);
  h.socket.serverSend(
    serverFrame({
      response: {
        id: request.id,
        ok: false,
        error: { code: "RATE_LIMITED", message: "Refresh rate limited; try again in 42s.", retryable: true },
      },
    }),
  );
  assert.deepEqual(await pending, { ok: false, message: "Refresh rate limited; try again in 42s." });
  assert.equal(h.store.getState().usageRefreshLocks.claude, h.clock.now() + 42000);
});

test("refreshUsage with no ids refreshes everything through the empty provider id", async () => {
  const h = await readyStore();
  const pending = h.store.refreshUsage();
  const request = lastRequest(h.socket, "refreshUsage");
  assert.equal(request.refreshUsage.providerId, "");
  h.socket.serverSend(serverFrame({ response: { id: request.id, ok: true, ack: {} } }));
  assert.deepEqual(await pending, { ok: true, message: null });
  assert.equal(h.store.getState().usageRefreshLocks[""] > 0, true);
});

test("input is sent only while ready", async () => {
  const offline = harness();
  assert.equal(offline.store.sendInput({ keyChord: { modifiers: [], key: "a" } }), false);
  const h = await readyStore();
  assert.equal(h.store.sendInput({ keyChord: { modifiers: ["MODIFIER_CTRL"], key: "c" } }), true);
});

test("forget removes the identity, the layout and the key, and resets the state", async () => {
  let forgotten = 0;
  const keys = fakeKeys();
  keys.forget = async () => {
    forgotten += 1;
  };
  const h = await readyStore({ keys, layout: [{ id: "usage", enabled: true }] });
  await h.store.forget();
  assert.equal(forgotten, 1);
  assert.equal(h.storage.getItem("open-deck.identity"), null);
  assert.equal(h.storage.getItem("open-deck.layout.host-1"), null);
  assert.equal(h.socket.closedWith, 1000);
  const state = h.store.getState();
  assert.equal(state.connection, "idle");
  assert.equal(state.hostId, null);
  assert.equal(state.layout, null);
  assert.deepEqual(await h.store.connect(), { ok: false, message: "This browser is not paired with a PC yet." });
});

test("a PC that no longer knows this device clears the identity and asks for a new pairing", async () => {
  const identity = { deviceId: "dev-1", hostId: "host-1", hostName: "Studio PC" };
  const h = harness({ identity, layout: [{ id: "usage", enabled: true }] });
  h.store.init();
  h.socket().serverOpen();
  h.socket().serverSend(serverHello());
  await flush();
  h.socket().serverSend(serverFrame({ authResult: { ok: false, grantedScopes: [], reason: "Authentication failed", serverTimeMs: 1 } }));
  assert.equal(h.storage.getItem("open-deck.identity"), null);
  assert.equal(h.storage.getItem("open-deck.layout.host-1"), null);
  const state = h.store.getState();
  assert.equal(state.connection, "failed");
  assert.equal(state.error, "This PC no longer knows this device. Scan its QR code again to pair.");
  assert.equal(state.deviceId, null);
  assert.equal(state.hostId, null);
  assert.equal(state.layout, null);
  h.clock.advance(60000);
  assert.equal(FakeSocket.instances.length, 1);
  assert.deepEqual(await h.store.connect(), { ok: false, message: "This browser is not paired with a PC yet." });
});

test("a network drop keeps the identity and the layout", async () => {
  const h = await readyStore({ layout: [{ id: "usage", enabled: true }] });
  h.socket.onclose({ code: 1006 });
  assert.equal(h.storage.getItem("open-deck.identity") !== null, true);
  assert.equal(h.storage.getItem("open-deck.layout.host-1") !== null, true);
  assert.equal(h.store.getState().deviceId, "dev-1");
});

test("the device name keeps one random suffix per browser, also after Disconnect and removal", () => {
  const storage = memoryStorage();
  const ua = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 Chrome/120 Mobile";
  const first = stableDeviceSuffix(storage, () => "3fa9");
  assert.equal(first, "3fa9");
  assert.equal(stableDeviceSuffix(storage, () => "ffff"), "3fa9");
  assert.equal(browserDeviceName(ua, first), "Android phone (3fa9)");
  assert.equal(browserDeviceName(ua, stableDeviceSuffix(storage, () => "1234")), "Android phone (3fa9)");
  // Disconnect and removal clear the identity and the layout of one PC, never the suffix
  clearIdentity(storage);
  clearLayout(storage, "host-1");
  assert.equal(stableDeviceSuffix(storage, () => "1234"), "3fa9");
  const other = stableDeviceSuffix(memoryStorage(), () => "1234");
  assert.notEqual(other, first);
});

test("the browser coming back online retries a waiting connection at once", () => {
  const identity = { deviceId: "dev-1", hostId: "host-1", hostName: "Studio PC" };
  const h = harness({ identity });
  h.store.init();
  FakeSocket.instances[0].serverClose(1006);
  assert.equal(h.store.getState().connection, "offline");
  h.target.handlers.online();
  assert.equal(FakeSocket.instances.length, 2);
});

test("subscribers hear about a batch of changes once, and earlier states do not change", async () => {
  const h = await readyStore();
  const before = h.store.getState();
  let notified = 0;
  const stop = h.store.subscribe(() => {
    notified += 1;
  });
  h.socket.serverSend(serverFrame({ event: { usage: { fetchedAtMs: 1, providers: [] } } }));
  h.socket.serverSend(serverFrame({ event: { usage: { fetchedAtMs: 2, providers: [] } } }));
  await flush();
  assert.equal(notified, 1);
  assert.equal(before.usage, null);
  assert.equal(h.store.getState().usage.fetchedAtMs, 2);
  stop();
  h.socket.serverSend(serverFrame({ event: { usage: { fetchedAtMs: 3, providers: [] } } }));
  await flush();
  assert.equal(notified, 1);
});

test("rtt is reported after the first ping is answered", async () => {
  const h = await readyStore();
  h.clock.advance(5000);
  const ping = requestsOf(h.socket).find((request) => request.ping);
  h.socket.serverSend(serverFrame({ response: { id: ping.id, ok: true, pong: { clientTimeMs: 0, serverTimeMs: 1 } } }));
  await flush();
  assert.equal(typeof h.store.getState().rttMs, "number");
});

// ---- the page for connecting: the words, the name in the wait, ask again and cancel

const LINK = `https://pc.test:47653/#pair=${TOKEN}`;

test("while the PC asks, the state says the device is pairing and the name it sends", async () => {
  const h = harness();
  h.store.pairFromLink(LINK);
  const socket = h.socket();
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  socket.serverSend(serverFrame({ pairPending: {} }));
  const state = h.store.getState();
  assert.equal(state.connection, "pending");
  assert.equal(state.pairing, true);
  assert.equal(state.pairName, "Browser on iPhone");
  assert.equal(state.connectWord, null);
});

test("a refused pairing keeps the PC's word and stops pairing", async () => {
  const h = harness();
  const outcome = h.store.pairFromLink(LINK);
  const socket = h.socket();
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  socket.serverSend(serverFrame({ pairDecision: { accepted: false, reason: "Pairing code invalid or expired" } }));
  await outcome;
  const state = h.store.getState();
  assert.equal(state.connectWord, "used");
  assert.equal(state.pairing, false);
  assert.equal(state.connection, "failed");
});

test("a link that is not one is 'bad-link' and nothing is sent", async () => {
  const h = harness();
  await h.store.pairFromLink("not a link");
  assert.equal(h.store.getState().connectWord, "bad-link");
  assert.equal(FakeSocket.instances.length, 0);
});

test("ask again sends the same code once more, and keeps it only in memory", async () => {
  const h = harness();
  h.store.pairFromLink(LINK);
  let socket = h.socket();
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  socket.serverSend(serverFrame({ pairDecision: { accepted: false, reason: "No answer on the PC. Try again." } }));
  assert.equal(h.store.getState().connectWord, "no-answer");
  h.store.askAgain();
  assert.equal(FakeSocket.instances.length, 2, "one new socket");
  socket = h.socket();
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
  const sent = socket.sent.map((bytes) => decode("Envelope", bytes)).find((env) => env.pairRequest);
  assert.equal(sent.pairRequest.token, TOKEN);
  assert.equal(h.store.getState().pairing, true);
});

test("cancel ends the pairing, and a PC that was known is looked for again", async () => {
  const h = harness({ identity: { deviceId: "dev-1", hostId: "host-1", hostName: "Studio PC" } });
  h.store.init();
  h.store.pairFromLink(LINK);
  const first = h.socket();
  first.serverOpen();
  first.serverSend(serverHello());
  await flush();
  first.serverSend(serverFrame({ pairPending: {} }));
  h.store.cancelPairing();
  const state = h.store.getState();
  assert.equal(state.pairing, false);
  assert.equal(state.connectWord, null);
  assert.equal(state.connection, "connecting");
  assert.equal(h.store.getState().deviceId, "dev-1", "the PC is kept");
  assert.equal(first.closedWith, 1000, "the PC takes its question away when the socket closes");
});

test("a PC that no longer knows this device says 'removed' in its word", async () => {
  const again = harness({ identity: { deviceId: "dev-1", hostId: "host-1", hostName: "Studio PC" } });
  again.store.init();
  const s = again.socket();
  s.serverOpen();
  s.serverSend(serverHello());
  await flush();
  s.serverSend(serverFrame({ authResult: { ok: false, grantedScopes: [], reason: "", serverTimeMs: 0 } }));
  assert.equal(again.store.getState().connectWord, "removed");
  assert.equal(again.store.getState().deviceId, null);
});

// ---- a pairing that ends without success: the known PC is looked for again

const KNOWN = { deviceId: "dev-1", hostId: "host-1", hostName: "Studio PC" };
const sentBodies = (socket) => socket.sent.map((bytes) => decode("Envelope", bytes));

/** Takes the newest socket through the hello. */
async function helloOn(socket) {
  socket.serverOpen();
  socket.serverSend(serverHello());
  await flush();
}

const refuse = (reason) => async (h) => {
  await helloOn(h.socket());
  h.socket().serverSend(serverFrame({ pairDecision: { accepted: false, reason } }));
};

// every way a pairing ends without success, with the word the page reads
const ENDINGS = [
  { name: "used code", word: "used", end: refuse("Pairing code invalid or expired") },
  { name: "refused", word: "refused", end: refuse("Denied on host") },
  { name: "no answer", word: "no-answer", end: refuse("No answer on the PC. Try again.") },
  { name: "storage error", word: "storage", end: refuse("Pairing failed") },
  { name: "PC not reached", word: "unreachable", end: async (h) => h.socket().serverClose() },
  { name: "cancelled", word: null, end: async (h) => h.store.cancelPairing() },
];

for (const { name, word, end } of ENDINGS) {
  test(`${name}: the known PC is looked for again and the word stays until it answers`, async () => {
    const h = harness({ identity: KNOWN, layout: DEFAULT_LAYOUT, hash: `#pair=${TOKEN}` });
    h.store.init();
    assert.equal(h.store.getState().deviceId, "dev-1", "the known PC is in the state while the link is tried");
    assert.equal(h.store.getState().hostName, "Studio PC");
    await end(h);
    assert.equal(FakeSocket.instances.length, 2, "one socket for the link, one for the search");
    assert.equal(h.store.getState().pairing, false);
    assert.equal(h.store.getState().connection, "connecting");
    assert.equal(h.store.getState().connectWord, word);

    // the PC does not answer the first try: the word outlasts the wait and the next try
    h.socket().serverClose();
    assert.equal(h.store.getState().connection, "offline");
    assert.equal(h.store.getState().connectWord, word);
    h.clock.advance(1000); // the first wait before trying again
    const search = h.socket();
    assert.equal(h.store.getState().connection, "connecting");
    assert.equal(h.store.getState().connectWord, word);

    await helloOn(search);
    const sent = sentBodies(search);
    assert.equal(sent.length, 1);
    assert.equal(sent[0].clientAuth.deviceId, "dev-1", "it signs in as the known device and asks for nothing new");
    search.serverSend(serverFrame({ authResult: { ok: true, grantedScopes: SCOPES, reason: "", serverTimeMs: 1 } }));
    assert.equal(h.store.getState().connection, "ready");
    assert.equal(h.store.getState().connectWord, null);
    assert.deepEqual(JSON.parse(h.storage.getItem("open-deck.identity")), KNOWN, "the known PC is kept");
  });

  test(`${name}: without a known PC nothing more is tried`, async () => {
    const h = harness({ hash: `#pair=${TOKEN}` });
    h.store.init();
    await end(h);
    h.clock.advance(60000);
    assert.equal(FakeSocket.instances.length, 1);
    assert.equal(h.store.getState().connectWord, word);
    assert.equal(h.store.getState().deviceId, null);
  });
}

test("a link that is not one: the known PC is looked for and the word stays", async () => {
  const h = harness({ identity: KNOWN, hash: "#pair=nonsense" });
  h.store.init();
  assert.equal(FakeSocket.instances.length, 1, "only the search: nothing is sent for the link");
  assert.equal(h.store.getState().connection, "connecting");
  assert.equal(h.store.getState().connectWord, "bad-link");
  h.socket().serverClose();
  h.clock.advance(1000);
  assert.equal(h.store.getState().connectWord, "bad-link");
  await helloOn(h.socket());
  assert.deepEqual(sentBodies(h.socket()).map((env) => Boolean(env.clientAuth)), [true]);
});

test("a link that is not one, without a known PC, opens nothing", async () => {
  const h = harness();
  await h.store.pairFromLink("not a link");
  h.clock.advance(60000);
  assert.equal(FakeSocket.instances.length, 0);
  assert.equal(h.store.getState().connection, "failed");
});

for (const [name, again] of [["ask again", (h) => h.store.askAgain()], ["a new link", (h) => h.store.pairFromLink(LINK)]]) {
  test(`${name} ends the search for the known PC first`, async () => {
    const h = harness({ identity: KNOWN });
    h.store.init();
    h.store.pairFromLink(LINK);
    await refuse("No answer on the PC. Try again.")(h);
    assert.equal(FakeSocket.instances.length, 3, "the known PC is being looked for");
    const search = h.socket();
    again(h);
    assert.equal(search.closedWith, 1000);
    assert.equal(h.store.getState().pairing, true);
    assert.equal(h.store.getState().connectWord, null);
    const socket = h.socket();
    await helloOn(socket);
    assert.equal(sentBodies(socket)[0].pairRequest.token, TOKEN);
    h.clock.advance(5000);
    assert.equal(h.socket(), socket, "the ended search opens nothing");
  });
}

test("a known PC that refuses the sign-in during the search is forgotten", async () => {
  const h = harness({ identity: KNOWN });
  h.store.init();
  h.store.pairFromLink(LINK);
  await refuse("Pairing code invalid or expired")(h);
  await helloOn(h.socket());
  h.socket().serverSend(serverFrame({ authResult: { ok: false, grantedScopes: [], reason: "", serverTimeMs: 0 } }));
  assert.equal(h.store.getState().connectWord, "removed");
  assert.equal(h.store.getState().deviceId, null);
  assert.equal(h.storage.getItem("open-deck.identity"), null);
});

test("leaving the page for connecting drops its word, while the search goes on", async () => {
  const h = harness({ identity: KNOWN });
  h.store.init();
  h.store.pairFromLink(LINK);
  await refuse("Pairing code invalid or expired")(h);
  h.store.dropConnectWord();
  assert.equal(h.store.getState().connectWord, null);
  assert.equal(h.store.getState().connection, "connecting");
  assert.equal(FakeSocket.instances.length, 3);
});

test("levels: SetLevel, TurnKeys and Choose send their fields and the PC's refusal comes back as its code", async () => {
  const h = await readyStore();
  const level = h.store.setLevel("game", 0.42);
  const set = lastRequest(h.socket, "setLevel");
  assert.equal(set.setLevel.macroId, "game");
  assert.equal(set.setLevel.value, 0.42);
  h.socket.serverSend(serverFrame({ response: { id: set.id, ok: true } }));
  assert.deepEqual(await level, { ok: true, code: null });

  const keys = h.store.turnKeys("zoom", -3);
  const turn = lastRequest(h.socket, "turnKeys");
  assert.equal(turn.turnKeys.macroId, "zoom");
  assert.equal(turn.turnKeys.steps, -3);
  h.socket.serverSend(serverFrame({ response: { id: turn.id, ok: false, error: { code: "NOT_THERE", message: "Not connected", retryable: false } } }));
  assert.deepEqual(await keys, { ok: false, code: "NOT_THERE" });

  const picked = h.store.choose("out", 2);
  const choose = lastRequest(h.socket, "choose");
  assert.equal(choose.choose.macroId, "out");
  assert.equal(choose.choose.choice, 2);
  h.socket.serverSend(serverFrame({ response: { id: choose.id, ok: true } }));
  assert.deepEqual(await picked, { ok: true, code: null });
});

test("levels: a value that is not a number is never sent; the steps are whole and at most 20 either way", async () => {
  const h = await readyStore();
  const before = requestsOf(h.socket).length;
  assert.deepEqual(await h.store.setLevel("game", Number.NaN), { ok: false, code: "INTERNAL" });
  assert.deepEqual(await h.store.turnKeys("zoom", Number.POSITIVE_INFINITY), { ok: false, code: "INTERNAL" });
  assert.equal(requestsOf(h.socket).length, before);
  void h.store.setLevel("game", 7);
  assert.equal(lastRequest(h.socket, "setLevel").setLevel.value, 1);
  void h.store.turnKeys("zoom", 45.6);
  assert.equal(lastRequest(h.socket, "turnKeys").turnKeys.steps, 20);
});

// ---- AI chats: the chats stream, its answers from a PC that has or lacks the right, and what it keeps

const CHAT_TITLE = "<img src=x onerror=alert(1)> Fix the login page";

function chatList(chats) {
  return { chats };
}

function oneChat(id, state, more = {}) {
  return { id, program: "Claude Code", title: "Fix the login page", state, sinceMs: 1000, ...more };
}

test("a ChatList event is kept as the chats, in the order the PC sent them", async () => {
  const h = await readyStore();
  h.socket.serverSend(
    serverFrame({
      event: { chatList: chatList([oneChat(2, "CHAT_STATE_NEEDS_YOU"), oneChat(1, "CHAT_STATE_WORKING")]) },
    }),
  );
  assert.deepEqual(
    h.store.getState().chats.chats.map((c) => [c.id, c.state]),
    [[2, "CHAT_STATE_NEEDS_YOU"], [1, "CHAT_STATE_WORKING"]],
  );
});

test("an empty ChatList is kept too, so that a list that goes empty shows as empty", async () => {
  const h = await readyStore();
  h.socket.serverSend(serverFrame({ event: { chatList: chatList([oneChat(1, "CHAT_STATE_WORKING")]) } }));
  h.socket.serverSend(serverFrame({ event: { chatList: chatList([]) } }));
  assert.deepEqual(h.store.getState().chats, { chats: [] });
});

test("the chats are watched with STREAM_CHATS, and unwatching the last watcher clears them", async () => {
  const h = await readyStore();
  await h.store.watch("chats");
  assert.equal(lastRequest(h.socket, "watch").watch.stream, "STREAM_CHATS");
  h.socket.serverSend(serverFrame({ event: { chatList: chatList([oneChat(1, "CHAT_STATE_WORKING")]) } }));
  await h.store.unwatch("chats");
  assert.equal(lastRequest(h.socket, "unwatch").unwatch.stream, "STREAM_CHATS");
  assert.equal(h.store.getState().chats, null);
});

test("a PC that refuses the chats right answers PERMISSION_DENIED: the state says so, and nothing is asked again until the next connection", async () => {
  const h = await readyStore();
  const first = h.store.watch("chats");
  h.socket.serverSend(
    serverFrame({ response: { id: lastRequest(h.socket, "watch").id, ok: false, error: { code: "PERMISSION_DENIED", message: "Permission denied", retryable: false } } }),
  );
  await first;
  await flush();
  assert.equal(h.store.getState().chatsRight, "missing");
  assert.equal(h.store.getState().watchErrors.chats, undefined, "the refusal is not a stream error to show");
  const before = requestsOf(h.socket).filter((r) => r.watch?.stream === "STREAM_CHATS").length;
  await h.store.unwatch("chats");
  await h.store.watch("chats");
  const after = requestsOf(h.socket).filter((r) => r.watch?.stream === "STREAM_CHATS").length;
  assert.equal(after, before, "a PC that refused is not asked again on the same connection");
});

test("a PC without the chats stream answers INVALID_ARGUMENT: the state says older, and it is asked only once per connection", async () => {
  const h = await readyStore();
  const first = h.store.watch("chats");
  h.socket.serverSend(
    serverFrame({ response: { id: lastRequest(h.socket, "watch").id, ok: false, error: { code: "INVALID_ARGUMENT", message: "Invalid stream", retryable: false } } }),
  );
  await first;
  await flush();
  assert.equal(h.store.getState().chatsRight, "older");
  await h.store.unwatch("chats");
  await h.store.watch("chats");
  const asked = requestsOf(h.socket).filter((r) => r.watch?.stream === "STREAM_CHATS").length;
  assert.equal(asked, 1);
});

test("a new connection asks for the chats again and forgets the old answer", async () => {
  const h = await readyStore();
  void h.store.watch("chats");
  h.socket.serverSend(
    serverFrame({ response: { id: lastRequest(h.socket, "watch").id, ok: false, error: { code: "INVALID_ARGUMENT", message: "Invalid stream", retryable: false } } }),
  );
  await flush();
  h.socket.serverClose(1006);
  h.clock.advance(1000);
  const again = FakeSocket.instances.at(-1);
  again.serverOpen();
  again.serverSend(serverHello());
  await flush();
  again.serverSend(serverFrame({ authResult: { ok: true, grantedScopes: SCOPES, reason: "", serverTimeMs: 1 } }));
  await flush();
  const streams = requestsOf(again).filter((r) => r.watch).map((r) => r.watch.stream);
  assert.ok(streams.includes("STREAM_CHATS"), "the stream is asked for on the new connection");
});

test("a chat title is kept as data: nothing about a chat is logged or written to storage", async () => {
  const h = await readyStore();
  const logged = [];
  const saved = [];
  const methods = ["log", "info", "warn", "error", "debug"];
  const originals = methods.map((m) => console[m]);
  methods.forEach((m) => { console[m] = (...args) => logged.push(args.map(String).join(" ")); });
  const setItem = h.storage.setItem;
  h.storage.setItem = (key, value) => { saved.push(`${key}=${value}`); setItem(key, value); };
  try {
    void h.store.watch("chats");
    h.socket.serverSend(serverFrame({ event: { chatList: chatList([oneChat(1, "CHAT_STATE_NEEDS_YOU", { title: CHAT_TITLE })]) } }));
    await flush();
    assert.equal(h.store.getState().chats.chats[0].title, CHAT_TITLE, "the title arrives as it was sent");
  } finally {
    methods.forEach((m, i) => { console[m] = originals[i]; });
    h.storage.setItem = setItem;
  }
  assert.deepEqual(logged, []);
  assert.equal(saved.some((line) => line.includes("login page")), false);
});

test("a PC that stops giving the chats right clears the chats, and what the screens kept of them", async () => {
  const h = await readyStore();
  const kept = createKept(h.store);
  void h.store.watch("chats");
  h.socket.serverSend(serverFrame({ event: { chatList: chatList([oneChat(1, "CHAT_STATE_WORKING")]) } }));
  await flush();
  assert.equal(kept.chats.chats.length, 1);
  h.socket.serverClose(1006);
  h.clock.advance(1000);
  const again = FakeSocket.instances.at(-1);
  again.serverOpen();
  again.serverSend(serverHello());
  await flush();
  again.serverSend(serverFrame({ authResult: { ok: true, grantedScopes: SCOPES, reason: "", serverTimeMs: 1 } }));
  await flush();
  const watch = requestsOf(again).find((r) => r.watch?.stream === "STREAM_CHATS");
  again.serverSend(serverFrame({ response: { id: watch.id, ok: false, error: { code: "PERMISSION_DENIED", message: "Permission denied", retryable: false } } }));
  await flush();
  assert.equal(h.store.getState().chatsRight, "missing");
  assert.equal(h.store.getState().chats, null);
  assert.equal(kept.chats, null, "the screens show no chat once the right is gone");
});

test("a held empty list through the real store: the screens are told when it counts, and draw it then", async () => {
  const h = await readyStore();
  let t = 0;
  const timers = [];
  const kept = createKept(h.store, {
    now: () => t,
    setTimer: (fn, ms) => { timers.push({ at: t + ms, fn }); return timers.length; },
    clearTimer: (id) => { if (timers[id - 1]) timers[id - 1].fn = null; },
  });
  const chats = createChats({ store: h.store, kept, vibrate: () => {}, now: () => t });
  const advance = (ms) => {
    t += ms;
    for (const timer of timers) if (timer.fn && timer.at <= t) { const fn = timer.fn; timer.fn = null; fn(); }
  };
  chats.use("deck", true);
  h.socket.serverSend(serverFrame({ event: { chatList: chatList([oneChat(1, "CHAT_STATE_WORKING", { sinceMs: 1 })]) } }));
  await flush();
  assert.equal(kept.chats.chats.length, 1);
  // the connection goes, and comes back with the PC's first answer being an empty list
  h.socket.serverClose(1006);
  h.clock.advance(1000);
  const again = FakeSocket.instances.at(-1);
  again.serverOpen();
  again.serverSend(serverHello());
  await flush();
  again.serverSend(serverFrame({ authResult: { ok: true, grantedScopes: SCOPES, reason: "", serverTimeMs: 1 } }));
  await flush();
  again.serverSend(serverFrame({ event: { chatList: chatList([]) } }));
  await flush();
  assert.equal(kept.chats.chats.length, 1, "the known chat stands while the empty list is held");
  assert.equal(chats.nextChangeMs(), 1500, "the screens are told when the empty list counts");
  advance(1500);
  assert.deepEqual(kept.chats, chatList([]));
  assert.deepEqual(chats.views(), []);
  assert.equal(chats.nextChangeMs(), null);
});

test("a Disconnect on the PC stays off until Connect again, and loading the page connects", async () => {
  const h = await readyStore();
  const sockets = FakeSocket.instances.length;
  h.socket.serverClose(4001);
  assert.equal(h.store.getState().connection, "failed");
  assert.equal(h.store.getState().connectWord, "disconnected");
  h.clock.advance(10 * 60 * 1000);
  h.target.handlers.online?.();
  assert.equal(FakeSocket.instances.length, sockets, "no timer and the network coming back do not connect");
  assert.deepEqual(await h.store.pairFromLink("not a link"), { ok: false, message: "That does not look like a DrawerDeck pairing link." });
  assert.equal(FakeSocket.instances.length, sockets, "a bad link does not connect the PC that was disconnected");
  await h.store.connect();
  assert.equal(FakeSocket.instances.length, sockets + 1, "one press of Connect again connects");
  assert.equal(h.store.getState().connectWord, null);
});

test("loading the page after a Disconnect on the PC connects it", async () => {
  const identity = { deviceId: "dev-1", hostId: "host-1", hostName: "Studio PC" };
  const h = await readyStore();
  h.socket.serverClose(4001);
  // a new page load is a new store with the stored identity
  const again = harness({ identity });
  again.store.init();
  assert.equal(FakeSocket.instances.length, 1, "a page that loads connects as it always does");
});

test("timers: the timer list is kept with the moment it came, watched like the other streams, and cleared when unwatched", async () => {
  const h = await readyStore();
  h.store.watch("timers");
  const watch = requestsOf(h.socket).find((r) => r.watch?.stream === "STREAM_TIMERS");
  assert.ok(watch, "the stream is watched");
  const timer = { macroId: "tea", name: "Tea", state: "TIMER_STATE_RUNNING", lengthMs: 300_000, leftMs: 220_000 };
  h.socket.serverSend(serverFrame({ event: { timerList: { timers: [timer] } } }));
  await flush();
  assert.deepEqual(h.store.getState().timers, { timers: [timer] });
  assert.equal(typeof h.store.getState().timersAt, "number", "the moment it came, on this device's clock");
  h.store.unwatch("timers");
  assert.equal(h.store.getState().timers, null);
  assert.equal(h.store.getState().timersAt, null);
});

test("alerts: the list is kept while the stream is watched, and ClearAlerts sends the ids", async () => {
  const h = await readyStore();
  h.store.watch("alerts");
  const watch = requestsOf(h.socket).find((r) => r.watch?.stream === "STREAM_ALERTS");
  assert.ok(watch, "the stream is watched");
  const list = { alerts: [{ id: 7, source: "Claude Code", what: "waits", name: "Tea", needsYou: true, sinceMs: 1 }] };
  h.socket.serverSend(serverFrame({ event: { alertList: list } }));
  await flush();
  assert.deepEqual(h.store.getState().alerts, list);
  const cleared = h.store.clearAlerts([7]);
  const clear = lastRequest(h.socket, "clearAlerts");
  assert.deepEqual(clear.clearAlerts.ids, [7]);
  h.socket.serverSend(serverFrame({ response: { id: clear.id, ok: true } }));
  assert.deepEqual(await cleared, { ok: true, code: null });
  h.store.unwatch("alerts");
  assert.equal(h.store.getState().alerts, null);
});

test("timers: SetTimer and StopTimer send their fields, and a refusal comes back as its code", async () => {
  const h = await readyStore();
  const started = h.store.setTimer("tea", "Tea", 300_000);
  const set = lastRequest(h.socket, "setTimer");
  assert.deepEqual(set.setTimer, { macroId: "tea", name: "Tea", lengthMs: 300_000 });
  h.socket.serverSend(serverFrame({ response: { id: set.id, ok: true } }));
  assert.deepEqual(await started, { ok: true, code: null });

  const stopped = h.store.stopTimer("tea");
  const stop = lastRequest(h.socket, "stopTimer");
  assert.equal(stop.stopTimer.macroId, "tea");
  h.socket.serverSend(serverFrame({ response: { id: stop.id, ok: false, error: { code: "NOT_FOUND", message: "Macro not found", retryable: false } } }));
  assert.deepEqual(await stopped, { ok: false, code: "NOT_FOUND" });
});
