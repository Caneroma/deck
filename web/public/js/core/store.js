// The app state and the actions the pages use. The connection's events become state; actions
// send requests and resolve with plain results. Every action returns a Promise that never rejects,
// except sendInput, which is fire and forget and returns whether the frame was sent.
//
// State: { connection, error, hostName, hostId, deviceId, scopes, layout, usage, system, macros,
//          media, mediaReceivedAtMs, rttMs, usageRefreshLocks, watchErrors }
// - connection: idle | connecting | pairing | pending | ready | reconnecting | offline | failed
// - layout: [{ id, enabled }] or null until known
// - usageRefreshLocks: { [providerId]: epochMs } ('' means "all providers")
// - watchErrors: { [stream]: text } for a stream the PC refused
// - pairing, pairName, connectWord: the page for connecting reads these (join/model.js); never a PC sentence

import { createConnection } from "./connection.js";
import { deviceKeys } from "./keys.js";
import { browserDeviceName, parsePairingInput, parseRetryAfterSeconds, requestErrorText } from "./messages.js";
import { DEFAULT_LAYOUT, LAYOUT_FALLBACK_MS, layoutFromPages } from "./layout.js";
import {
  browserStorage,
  clearIdentity,
  clearLayout,
  readIdentity,
  readLayout,
  stableDeviceSuffix,
  writeIdentity,
  writeLayout,
} from "./persist.js";
import { createStateBox } from "./state-box.js";
import { initialState, STREAM_NAMES } from "./state-shape.js";
import { t } from "../ui/copy.js";
import { shownAlerts } from "../deck/alert-words.js";

export { initialState, STREAM_NAMES };

const PROVIDER_COOLDOWN_MS = 60000;
const ARTWORK_CACHE_SIZE = 16;
const NO_RETRY_CODES = new Set(["LOST", "NOT_CONNECTED", "TIMEOUT"]);
const BAD_PAIRING_LINK = "That does not look like a DrawerDeck pairing link.";

const defaultClock = {
  setTimeout: (callback, ms) => globalThis.setTimeout(callback, ms),
  clearTimeout: (handle) => globalThis.clearTimeout(handle),
  now: () => Date.now(),
};

function streamKey(stream) {
  return Object.keys(STREAM_NAMES).find((key) => key === stream || STREAM_NAMES[key] === stream) ?? null;
}

function withoutKey(object, key) {
  const copy = { ...object };
  delete copy[key];
  return copy;
}

function rememberArtwork(cache, id, value) {
  cache.delete(id);
  cache.set(id, value);
  while (cache.size > ARTWORK_CACHE_SIZE) {
    cache.delete(cache.keys().next().value);
  }
}

/**
 * Creates a store. `deps` exists for tests: storage, keys, clock, location, history,
 * eventTarget, socketFactory, url, random, deviceName. The app uses `store` below.
 */
export function createStore(deps = {}) {
  const clock = deps.clock ?? defaultClock;
  const storage = deps.storage ?? browserStorage();
  const keys = deps.keys ?? deviceKeys;
  // this device's own clock for the timers: the PC's countdown is counted from the moment a list came, not the device's time
  const perfNow = deps.perfNow ?? (() => globalThis.performance.now());
  const location = deps.location ?? globalThis.location;
  const history = deps.history ?? globalThis.history;
  const eventTarget = deps.eventTarget ?? globalThis;
  // the model the browser gives on request (Chrome on Android): it is asked once, and used when it has come
  let model = "";
  const nav = globalThis.navigator;
  if (!deps.deviceName && typeof nav?.userAgentData?.getHighEntropyValues === "function") {
    nav.userAgentData.getHighEntropyValues(["model"]).then(
      (values) => { model = String(values?.model ?? ""); },
      () => {},
    );
  }
  const deviceName =
    deps.deviceName ??
    (() => browserDeviceName(nav?.userAgent, stableDeviceSuffix(storage), {
      model,
      touchPoints: nav?.maxTouchPoints ?? 0,
      coarse: Boolean(globalThis.matchMedia?.("(pointer: coarse)").matches),
    }));
  const connection = createConnection({
    keys,
    clock,
    url: deps.url,
    socketFactory: deps.socketFactory,
    random: deps.random,
  });

  const box = createStateBox(initialState());
  const state = () => box.get();
  const set = (patch) => box.set(patch);
  const isReady = () => connection.getStatus().status === "ready";
  const watchCounts = new Map();
  const artwork = new Map();
  const artworkPending = new Map();
  const iconCache = new Map();
  let layoutRevision = -1;
  let layoutLive = false;
  let layoutTimer = null;
  let initialised = false;

  function cancelLayoutFallback() {
    if (layoutTimer !== null) clock.clearTimeout(layoutTimer);
    layoutTimer = null;
  }

  function startLayoutFallback() {
    cancelLayoutFallback();
    layoutTimer = clock.setTimeout(() => {
      layoutTimer = null;
      if (!layoutLive) set({ layout: DEFAULT_LAYOUT });
    }, LAYOUT_FALLBACK_MS);
  }

  function acceptLayout(config) {
    if (config.revision < layoutRevision) return;
    layoutRevision = config.revision;
    layoutLive = true;
    cancelLayoutFallback();
    const layout = layoutFromPages(config.pages);
    set({ layout });
    const hostId = state().hostId;
    if (hostId) writeLayout(storage, hostId, layout);
  }

  // A PC without the chats right (PERMISSION_DENIED) or without the chats stream (INVALID_ARGUMENT) gets no second
  // Watch on the same connection: its answer does not change until the next connection.
  const chatsRefused = () => state().chatsRight === "missing" || state().chatsRight === "older";

  function sendWatch(key) {
    if (key === "chats" && chatsRefused()) return;
    connection.request({ watch: { stream: STREAM_NAMES[key] } }).then((result) => {
      const errors = state().watchErrors;
      if (key === "chats" && !NO_RETRY_CODES.has(result.code)) {
        // a PC that does not give the chats any more sends none: what was kept of them is no longer shown
        if (result.ok) set({ chatsRight: "given" });
        else set({ chatsRight: result.code === "PERMISSION_DENIED" ? "missing" : "older", chats: null });
      }
      if (result.ok) {
        if (errors[key] !== undefined) set({ watchErrors: withoutKey(errors, key) });
        return;
      }
      if (!NO_RETRY_CODES.has(result.code) && key !== "chats") {
        set({ watchErrors: { ...errors, [key]: result.message } });
      }
      // A PC without the layout stream refuses it: show the default pages at once.
      if (key === "config" && !layoutLive) {
        cancelLayoutFallback();
        set({ layout: DEFAULT_LAYOUT });
      }
    });
  }

  /** Looks for the known PC, if there is one. It ends a search that already runs; a ready connection is left alone. */
  function lookForPc() {
    const identity = readIdentity(storage);
    // A PC that ended the link with Disconnect is connected again only by "Connect again" or a load of the page.
    if (identity && !isReady() && !connection.getStatus().disconnectedOnPc) connection.connectPaired(identity);
  }

  function onStatus({ status, error, reason }) {
    if (status === "idle") cancelLayoutFallback();
    // a pairing ends with its outcome: ready, failed or idle (cancelled)
    const ends = status === "ready" || status === "failed" || status === "idle";
    const pairingFailed = status === "failed" && state().pairing;
    // looking for the PC keeps the word, so that the page that says why stays until the PC answers
    let { connectWord } = state();
    if (status === "failed") connectWord = reason ?? null;
    else if (status === "ready" || status === "idle") connectWord = null;
    set({
      connection: status,
      error: status === "ready" ? null : (error ?? null),
      connectWord,
      ...(ends ? { pairing: false } : {}),
    });
    if (pairingFailed) lookForPc();
  }

  function onPaired({ identity }) {
    writeIdentity(storage, identity);
    set({
      hostId: identity.hostId,
      hostName: identity.hostName,
      deviceId: identity.deviceId,
      layout: readLayout(storage, identity.hostId),
    });
  }

  /** The PC answered the sign-in with ok=false: forget this PC's identity so the pairing screen shows. */
  function onRejected({ hostId }) {
    const forgotten = readIdentity(storage)?.hostId ?? state().hostId ?? hostId ?? null;
    cancelLayoutFallback();
    clearIdentity(storage);
    if (forgotten) clearLayout(storage, forgotten);
    watchCounts.clear();
    artwork.clear();
    artworkPending.clear();
    iconCache.clear();
    set({ ...initialState(), connection: "failed", error: t("pair.unknownDevice"), connectWord: "removed" });
  }

  function onReady({ identity, hostName, scopes, serverTimeMs }) {
    const name = hostName || identity.hostName;
    writeIdentity(storage, { ...identity, hostName: name });
    layoutRevision = -1;
    layoutLive = false;
    set({
      hostId: identity.hostId,
      hostName: name,
      deviceId: identity.deviceId,
      scopes: [...scopes],
      error: null,
      // the PC's last news can be hours old: its times are read on the PC's clock, not this phone's
      pcClockOffsetMs: serverTimeMs > 0 ? serverTimeMs - clock.now() : 0,
    });
    lastToken = null;
    startLayoutFallback();
    set({ chatsRight: null });
    for (const key of watchCounts.keys()) sendWatch(key);
    sendWatch("config");
  }

  function onEvent(event) {
    if (event.usage) set({ usage: event.usage });
    else if (event.system) set({ system: event.system });
    else if (event.macroList) set({ macros: event.macroList });
    else if (event.media) set({ media: event.media, mediaReceivedAtMs: clock.now() });
    else if (event.chatList) set({ chats: event.chatList });
    else if (event.timerList) set({ timers: event.timerList, timersAt: perfNow() });
    else if (event.alertList) set({ alerts: { ...event.alertList, alerts: shownAlerts(event.alertList.alerts) } });   // what says nothing is left out
    else if (event.hostConfig) acceptLayout(event.hostConfig);
  }

  connection.on((event) => {
    switch (event.type) {
      case "status":
        onStatus(event);
        break;
      case "paired":
        onPaired(event);
        break;
      case "ready":
        onReady(event);
        break;
      case "rejected":
        onRejected(event);
        break;
      case "event":
        onEvent(event.event);
        break;
      case "rtt":
        set({ rttMs: event.rttMs });
        break;
      default:
        break;
    }
  });

  function waitForOutcome() {
    return new Promise((resolve) => {
      const stop = connection.on((event) => {
        if (event.type !== "status") return;
        if (event.status === "ready") {
          stop();
          resolve({ ok: true, message: null });
        } else if (event.status === "failed") {
          stop();
          resolve({ ok: false, message: event.error || "Pairing failed." });
        } else if (event.status === "idle") {
          stop();
          resolve({ ok: false, message: "Pairing was cancelled." });
        }
      });
    });
  }

  // The code of the last link, kept in memory only: "ask again" sends it once more. Never stored.
  let lastToken = null;

  function startPairing(token) {
    lastToken = token;
    set({ pairing: true, pairName: deviceName(), connectWord: null });
    const outcome = waitForOutcome();
    connection.pair(token, state().pairName);
    return outcome;
  }

  async function pairFromLink(input) {
    const token = parsePairingInput(input);
    if (!token) {
      // with a known PC the connection says how the search for it goes, not how the link went
      const failed = readIdentity(storage) ? {} : { connection: "failed" };
      set({ ...failed, error: BAD_PAIRING_LINK, connectWord: "bad-link", pairing: false });
      lookForPc();
      return { ok: false, message: BAD_PAIRING_LINK };
    }
    return startPairing(token);
  }

  /** Sends the code of the last link once more. Does nothing when there is none. */
  async function askAgain() {
    if (!lastToken) return { ok: false, message: null };
    return startPairing(lastToken);
  }

  /** The page for connecting was left: what it said is old news. */
  function dropConnectWord() {
    set({ connectWord: null });
  }

  /**
   * Ends the pairing that waits. The PC takes its question away when the socket closes. A PC that is known is looked
   * for again, since "Connect again" keeps it.
   */
  function cancelPairing() {
    lastToken = null;
    connection.close();
    set({ pairing: false, connectWord: null });
    lookForPc();
    return { ok: true, message: null };
  }

  async function connect() {
    const status = connection.getStatus().status;
    if (status === "ready" || status === "connecting" || status === "pairing" || status === "pending") {
      return { ok: true, message: null };
    }
    if (status === "reconnecting" || status === "offline") {
      connection.retryNow();
      return { ok: true, message: null };
    }
    const identity = readIdentity(storage);
    if (!identity) return { ok: false, message: "This browser is not paired with a PC yet." };
    set({ connectWord: null });
    connection.connectPaired(identity);
    return { ok: true, message: null };
  }

  async function forget() {
    lastToken = null;
    const hostId = state().hostId ?? readIdentity(storage)?.hostId ?? null;
    connection.close();
    cancelLayoutFallback();
    clearIdentity(storage);
    if (hostId) clearLayout(storage, hostId);
    watchCounts.clear();
    artwork.clear();
    artworkPending.clear();
    iconCache.clear();
    try {
      await keys.forget();
    } catch {
      // The key may already be gone; the identity is forgotten either way.
    }
    set(initialState());
    return { ok: true, message: null };
  }

  async function watch(stream) {
    const key = streamKey(stream);
    if (!key || key === "config") return;
    const count = (watchCounts.get(key) ?? 0) + 1;
    watchCounts.set(key, count);
    if (count === 1 && isReady()) sendWatch(key);
  }

  async function unwatch(stream) {
    const key = streamKey(stream);
    if (!key || key === "config" || !watchCounts.has(key)) return;
    const count = watchCounts.get(key) - 1;
    if (count > 0) {
      watchCounts.set(key, count);
      return;
    }
    watchCounts.delete(key);
    const cleared = { [key]: null, watchErrors: withoutKey(state().watchErrors, key) };
    if (key === "media") cleared.mediaReceivedAtMs = null;
    if (key === "timers") cleared.timersAt = null;
    set(cleared);
    if (isReady()) connection.request({ unwatch: { stream: STREAM_NAMES[key] } });
  }

  function lockProviders(ids, untilMs) {
    const locks = { ...state().usageRefreshLocks };
    for (const id of ids) locks[id] = untilMs;
    set({ usageRefreshLocks: locks });
  }

  async function refreshUsage(providerIds = []) {
    if (!isReady()) return { ok: false, message: requestErrorText("NOT_CONNECTED") };
    const ids = providerIds.length ? [...providerIds] : [""];
    lockProviders(ids, clock.now() + PROVIDER_COOLDOWN_MS);
    const results = await Promise.all(
      ids.map((id) =>
        connection.request({ refreshUsage: { providerId: id } }).then((result) => {
          if (!result.ok && result.code === "RATE_LIMITED") {
            const seconds = parseRetryAfterSeconds(result.message) ?? 60;
            lockProviders([id], clock.now() + seconds * 1000);
          }
          return result;
        }),
      ),
    );
    const failed = results.find((result) => !result.ok);
    return failed ? { ok: false, message: failed.message } : { ok: true, message: null };
  }

  async function runMacro(macroId, confirmAcknowledged = false) {
    const result = await connection.request({
      runMacro: { macroId, confirmAcknowledged: confirmAcknowledged === true },
    });
    if (!result.ok) return { ok: false, message: result.message, runId: null };
    return { ok: true, message: null, runId: result.response.runAck?.runId ?? "" };
  }

  // of these the page needs only whether the PC did it, and the code when it did not
  async function ask(body) {
    const result = await connection.request(body);
    return result.ok ? { ok: true, code: null } : { ok: false, code: result.code };
  }
  /** Ends the running script of a button. */
  const stopMacro = (macroId) => ask({ stopMacro: { macroId } });
  /** Presses the keys of a button that holds them; with `again` it only keeps them down. */
  const holdKeys = (macroId, again = false) => ask({ holdKeys: { macroId, again: again === true } });
  const releaseKeys = (macroId) => ask({ releaseKeys: { macroId } });

  // Levels (a wheel or a slider, one of a few). A value that is not finite is never sent; the rest is clamped as the PC
  // clamps it. The PC refuses a level that cannot be read or moved with a code (NOT_PLAYING, NOT_THERE, ...).
  const refused = () => Promise.resolve({ ok: false, code: "INTERNAL" });
  const setLevel = (macroId, value) => {
    const number = Number(value);
    if (!Number.isFinite(number)) return refused();
    return ask({ setLevel: { macroId, value: Math.min(1, Math.max(0, number)) } });
  };
  /** Presses the keys of a wheel of keys: whole steps, a minus is left, at most 20 at a time. */
  const turnKeys = (macroId, steps) => {
    const number = Math.trunc(Number(steps));
    if (!Number.isFinite(number)) return refused();
    return ask({ turnKeys: { macroId, steps: Math.min(20, Math.max(-20, number)) } });
  };
  const choose = (macroId, choice) => ask({ choose: { macroId, choice: Number(choice) } });
  // The timer tile: the PC starts it for a length (1 second to 24 hours) and a name it cleans; stopping rests it.
  const setTimer = (macroId, name, lengthMs) => ask({ setTimer: { macroId, name: String(name ?? ""), lengthMs: Math.round(Number(lengthMs)) } });
  const stopTimer = (macroId) => ask({ stopTimer: { macroId } });
  // Takes alerts that do not wait (no ids: every one that does not wait). A waiting alert is never taken by a tap.
  const clearAlerts = (ids = []) => ask({ clearAlerts: { ids: [...ids] } });

  async function mediaControl(request) {
    const body = { ...request };
    if (!body.playerId) {
      const active = state().media?.activePlayerId;
      if (active) body.playerId = active;
    }
    const result = await connection.request({ mediaControl: body });
    return result.ok ? { ok: true, message: null } : { ok: false, message: result.message };
  }

  /** Asks the PC to power off, sleep or restart. The PC enforces scope 6; a refusal comes back as a message. */
  async function systemPower(action) {
    const result = await connection.request({ systemPower: { action } });
    return result.ok ? { ok: true, message: null, code: null } : { ok: false, message: result.message, code: result.code };
  }

  function setVolume(percent) {
    const number = Number(percent);
    const clamped = Number.isFinite(number) ? Math.min(100, Math.max(0, number)) : 0;
    return mediaControl({ action: "MEDIA_ACTION_SET_VOLUME", volume: clamped / 100 });
  }

  function setMute(muted) {
    return mediaControl({ action: "MEDIA_ACTION_SET_MUTE", flag: muted === true });
  }

  async function getMediaArtwork(artworkId) {
    if (!artworkId) return null;
    if (artwork.has(artworkId)) {
      const hit = artwork.get(artworkId);
      rememberArtwork(artwork, artworkId, hit);
      return hit;
    }
    if (artworkPending.has(artworkId)) return artworkPending.get(artworkId);
    if (!isReady()) return null;
    const pending = connection.request({ getMediaArtwork: { artworkId } }).then((result) => {
      artworkPending.delete(artworkId);
      const item = result.ok ? result.response.mediaArtwork : null;
      if (!item || !item.data || item.data.length === 0) return null;
      const value = { mime: item.mimeType, data: item.data };
      rememberArtwork(artwork, artworkId, value);
      return value;
    });
    artworkPending.set(artworkId, pending);
    return pending;
  }

  /** The site icon for a macro, or null. Cached per icon hash, so a changed icon is asked for again. */
  async function getMacroIcon(macroId, iconHash = "") {
    if (!macroId || !iconHash || !isReady()) return null;
    const key = macroId + "\n" + iconHash;
    if (iconCache.has(key)) return iconCache.get(key);
    const result = await connection.request({ getMacroIcon: { macroId } });
    const icon = result.ok ? result.response.macroIcon : null;
    if (!icon || !icon.data || icon.data.length === 0) return null;
    const value = { mime: icon.mimeType, data: icon.data };
    iconCache.set(key, value);
    return value;
  }

  function sendInput(inputEvent) {
    return connection.sendInput(inputEvent);
  }

  function init() {
    if (initialised) return;
    initialised = true;
    const hash = location?.hash ?? "";
    // the known PC is in the state also while a link is tried: it is only replaced when the new one is allowed
    const identity = readIdentity(storage);
    if (identity) {
      set({
        hostId: identity.hostId,
        hostName: identity.hostName,
        deviceId: identity.deviceId,
        layout: readLayout(storage, identity.hostId),
      });
    }
    if (/(?:^#|&)pair=/.test(hash)) {
      // Take the token out of the address bar before anything else can read it.
      history?.replaceState?.(history.state ?? null, "", `${location.pathname}${location.search ?? ""}`);
      pairFromLink(hash);
    } else if (identity) {
      connection.connectPaired(identity);
    }
    eventTarget.addEventListener?.("online", () => connection.retryNow());
  }

  return {
    getState: state,
    subscribe: (listener) => box.subscribe(listener),
    init,
    pairFromLink,
    askAgain,
    cancelPairing,
    dropConnectWord,
    connect,
    forget,
    watch,
    unwatch,
    refreshUsage,
    runMacro,
    stopMacro,
    holdKeys,
    releaseKeys,
    setLevel,
    turnKeys,
    choose,
    setTimer,
    stopTimer,
    clearAlerts,
    mediaControl,
    setVolume,
    setMute,
    systemPower,
    getMediaArtwork,
    getMacroIcon,
    sendInput,
  };
}

/** The app's store. Call `store.init()` once at boot. */
export const store = createStore();
