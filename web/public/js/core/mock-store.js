// The mock store: the same interface as store.js, fed by scripted data. UI tests and the
// screenshot harness use it. It never opens a socket and never touches storage.
//
// Extra helpers for tests: setMockState(patch), sentInputs(), mediaCommands(), pairSent(), setPairOutcome(word).
// A pairing waits `pairMs` and then ends with the outcome set by setPairOutcome: null for ready (the default), or a
// reason word (see core/connection.js) for a failure.

import { DEFAULT_LAYOUT } from "./layout.js";
import { requestErrorText, parsePairingInput } from "./messages.js";
import { sampleMacros, sampleMedia, sampleState, sampleSystem, sampleUsage } from "./mock-data.js";
import { initialState } from "./state-shape.js";
import { createStateBox } from "./state-box.js";
import { cleanName } from "../deck/timer-model.js";

const PROVIDER_COOLDOWN_MS = 60000;
const PAIR_MS = 900;   // how long the PC takes to answer a pairing in the mock

const SAMPLE_FOR_STREAM = {
  usage: sampleUsage,
  system: sampleSystem,
  macros: sampleMacros,
  media: sampleMedia,
};

function clamp(value, min, max) {
  return Math.min(max, Math.max(min, value));
}

/**
 * Creates a mock store. Options: `state` (merged over the sample state), `runMs` (how long a
 * macro run takes before it succeeds, default 1200), `artwork` ({ mime, data } for every artwork
 * request, default none), `now` (clock, for tests).
 */
export function createMockStore(options = {}) {
  const { runMs = 1200, artwork = null, now = () => Date.now(), levelMs = 40 } = options;
  const box = createStateBox({ ...initialState(), ...sampleState(now()), ...(options.state ?? {}) });
  const state = () => box.get();
  const set = (patch) => box.set(patch);
  const watchCounts = new Map();
  const inputs = [];
  const mediaLog = [];
  let runCounter = 0;
  const pairLog = [];
  let pairOutcome = null;
  let pairTimer = null;
  let lastToken = null;
  // a run of a preset that ends by itself, as a run of the PC does (endsInMs, then the state endsAs)
  for (const run of state().macros?.runs ?? []) {
    if (!run.endsInMs) continue;
    setTimeout(() => {
      if (!state().macros) return;
      const runs = state().macros.runs.map((item) => (item.runId === run.runId ? { ...item, state: run.endsAs, finishedAtMs: now() } : item));
      set({ macros: { ...state().macros, runs } });
    }, run.endsInMs);
  }

  function fillStream(key) {
    queueMicrotask(() => {
      if (watchCounts.get(key) > 0 && state()[key] === null) set({ [key]: SAMPLE_FOR_STREAM[key](now()) });
    });
  }

  function clearStream(key) {
    const patch = { [key]: null };
    if (key === "media") patch.mediaReceivedAtMs = null;
    set(patch);
  }

  function lockProviders(ids, untilMs) {
    const locks = { ...state().usageRefreshLocks };
    for (const id of ids) locks[id] = untilMs;
    set({ usageRefreshLocks: locks });
  }

  function applyMediaAction(request) {
    const media = state().media;
    if (!media) return null;
    const next = { ...media, positionUpdatedAtMs: now() };
    switch (request.action) {
      case "MEDIA_ACTION_PLAY":
        next.state = "PLAYBACK_STATE_PLAYING";
        break;
      case "MEDIA_ACTION_PAUSE":
        next.state = "PLAYBACK_STATE_PAUSED";
        break;
      case "MEDIA_ACTION_PLAY_PAUSE":
        next.state = media.state === "PLAYBACK_STATE_PLAYING" ? "PLAYBACK_STATE_PAUSED" : "PLAYBACK_STATE_PLAYING";
        break;
      case "MEDIA_ACTION_STOP":
        next.state = "PLAYBACK_STATE_STOPPED";
        next.positionMs = 0;
        break;
      case "MEDIA_ACTION_NEXT":
      case "MEDIA_ACTION_PREVIOUS":
        next.positionMs = 0;
        break;
      case "MEDIA_ACTION_SEEK_BY":
        next.positionMs = clamp(media.positionMs + request.seekOffsetMs, 0, media.durationMs || Infinity);
        break;
      case "MEDIA_ACTION_SEEK_TO":
        next.positionMs = clamp(request.positionMs, 0, media.durationMs || Infinity);
        break;
      case "MEDIA_ACTION_SET_SHUFFLE":
        next.shuffle = request.flag === true;
        break;
      case "MEDIA_ACTION_SET_REPEAT":
        next.repeat = request.repeat;
        break;
      case "MEDIA_ACTION_SET_VOLUME":
        next.volume = clamp(Number(request.volume), 0, 1);
        break;
      case "MEDIA_ACTION_SET_MUTE":
        next.muted = request.flag === true;
        break;
      case "MEDIA_ACTION_SELECT_PLAYER":
        if (media.players.some((player) => player.id === request.playerId)) next.activePlayerId = request.playerId;
        break;
      default:
        return null;
    }
    set({ media: next, mediaReceivedAtMs: now() });
    return next;
  }

  async function mediaControl(request) {
    mediaLog.push({ ...request });
    if (!state().media) return { ok: false, message: requestErrorText("NOT_CONNECTED") };
    const applied = applyMediaAction(request);
    return applied ? { ok: true, message: null } : { ok: false, message: "This media action is not supported on this PC." };
  }

  // the same answer shape as the real store: a code with the refusal, so that a PC that is gone is told apart from a refusal
  async function systemPower() {
    return { ok: false, message: requestErrorText("NOT_CONNECTED"), code: "NOT_CONNECTED" };
  }

  async function runMacro(macroId, confirmAcknowledged = false) {
    const macro = state().macros?.macros.find((item) => item.id === macroId);
    if (!macro) return { ok: false, message: "Macro not found", runId: null };
    if (macro.confirm && !confirmAcknowledged) {
      return { ok: false, message: requestErrorText("CONFIRM_REQUIRED"), runId: null };
    }
    runCounter += 1;
    const runId = `mock-run-${runCounter}`;
    const startedAtMs = now();
    const update = (runState, finishedAtMs) => {
      if (!state().macros) return;   // the stream went off (the Deck is hidden): nothing to change
      const runs = state().macros.runs.map((run) =>
        run.runId === runId && !run.stopped ? { ...run, state: runState, finishedAtMs } : run,
      );
      set({ macros: { ...state().macros, runs } });
    };
    const run = {
      runId,
      macroId,
      macroLabel: macro.label,
      state: "MACRO_RUN_STATE_RUNNING",
      exitCode: null,
      startedAtMs,
      finishedAtMs: 0,
      outputTail: "",
      error: "",
    };
    set({ macros: { ...state().macros, runs: [run, ...state().macros.runs].slice(0, 20) } });
    setTimeout(() => update("MACRO_RUN_STATE_SUCCEEDED", now()), runMs);
    return { ok: true, message: null, runId };
  }

  // the pretended PC ends the run at once, and holds nothing
  async function stopMacro(macroId) {
    if (!state().macros) return { ok: true, code: null };
    const runs = state().macros.runs.map((run) => (run.macroId === macroId && run.state === "MACRO_RUN_STATE_RUNNING"
      ? { ...run, state: "MACRO_RUN_STATE_FAILED", stopped: true, finishedAtMs: now() } : run));
    set({ macros: { ...state().macros, runs } });
    return { ok: true, code: null };
  }
  const holdKeys = async () => ({ ok: true, code: null });
  const releaseKeys = async () => ({ ok: true, code: null });

  // Levels: the pretended PC keeps a wheel's or a slider's value in its state and answers after `levelMs`, as a PC does.
  // A level with no state is "not here", one that is off is "not playing"; the same codes as the real PC.
  const levelLog = [];
  const answerLater = (result) => new Promise((resolve) => setTimeout(() => resolve(result), levelMs));
  const macroOf = (id) => state().macros?.macros.find((item) => item.id === id);
  const stateOf = (id) => state().macros?.states.find((item) => item.macroId === id);
  const setStateOf = (id, patch) => {
    const states = state().macros.states.map((item) => (item.macroId === id ? { ...item, ...patch } : item));
    set({ macros: { ...state().macros, states } });
  };
  async function setLevel(macroId, value) {
    const number = Number(value);
    if (!Number.isFinite(number)) return { ok: false, code: "INTERNAL" };
    const macro = macroOf(macroId);
    if (!macro || !state().macros || (macro.control !== "CONTROL_WHEEL" && macro.control !== "CONTROL_SLIDER")) return { ok: false, code: "NOT_FOUND" };
    levelLog.push({ kind: "setLevel", macroId, value: clamp(number, 0, 1) });
    const known = stateOf(macroId);
    if (!known || known.state === "SWITCH_STATE_UNKNOWN") return answerLater({ ok: false, code: "NOT_THERE" });
    if (known.state === "SWITCH_STATE_OFF") return answerLater({ ok: false, code: "NOT_PLAYING" });
    // the answer first, then the PC's list with the new number, as a PC that answers and then tells the state
    const answer = answerLater({ ok: true, code: null });
    setTimeout(() => setStateOf(macroId, { value: clamp(number, 0, 1) }), levelMs + 1);
    return answer;
  }
  async function turnKeys(macroId, steps) {
    const number = Math.trunc(Number(steps));
    if (!Number.isFinite(number)) return { ok: false, code: "INTERNAL" };
    levelLog.push({ kind: "turnKeys", macroId, steps: clamp(number, -20, 20) });
    return answerLater({ ok: true, code: null });
  }
  async function choose(macroId, choice) {
    const macro = macroOf(macroId);
    if (!macro || !state().macros) return { ok: false, code: "NOT_FOUND" };
    if (!macro.choices.some((item) => item.id === Number(choice))) return { ok: false, code: "INVALID" };
    levelLog.push({ kind: "choose", macroId, choice: Number(choice) });
    setStateOf(macroId, { state: "SWITCH_STATE_ON", chosen: Number(choice) });
    return answerLater({ ok: true, code: null });
  }

  // The timers: the mock counts them the way the PC does, from the moment the list is set, and rings (is up) at the end.
  const timerRuns = new Map();   // macro id -> the run that may end it
  const timerEntries = () => state().timers?.timers ?? [];
  const setTimerEntry = (id, patch) => {
    const timers = timerEntries().map((item) => (item.macroId === id ? { ...item, ...patch } : item));
    set({ timers: { timers }, timersAt: performance.now() });
  };
  async function setTimer(macroId, name, lengthMs) {
    const macro = macroOf(macroId);
    if (!macro || !state().macros) return { ok: false, code: "NOT_FOUND" };
    if (macro.control !== "CONTROL_TIMER") return { ok: false, code: "INVALID" };
    const length = Math.round(Number(lengthMs));
    if (!Number.isFinite(length) || length < 1000 || length > 86_400_000) return { ok: false, code: "INVALID" };
    const run = {};
    timerRuns.set(macroId, run);
    const entry = { macroId, name: cleanName(name), state: "TIMER_STATE_RUNNING", lengthMs: length, leftMs: length };
    const others = timerEntries().filter((item) => item.macroId !== macroId);
    set({ timers: { timers: [...others, entry] }, timersAt: performance.now() });
    setTimeout(() => { if (timerRuns.get(macroId) === run) { timerRuns.delete(macroId); setTimerEntry(macroId, { state: "TIMER_STATE_UP", leftMs: 0 }); } }, length);
    return answerLater({ ok: true, code: null });
  }
  async function stopTimer(macroId) {
    const macro = macroOf(macroId);
    if (!macro || !state().macros) return { ok: false, code: "NOT_FOUND" };
    if (macro.control !== "CONTROL_TIMER") return { ok: false, code: "INVALID" };
    timerRuns.delete(macroId);
    const entry = timerEntries().find((item) => item.macroId === macroId);
    if (entry) setTimerEntry(macroId, { state: "TIMER_STATE_RESTING", leftMs: 0 });
    return answerLater({ ok: true, code: null });
  }

  // The alerts: a tap takes the ones that do not wait (no ids: all of them), as the PC does; a waiting one stays.
  function clearAlerts(ids = []) {
    if (!state().alerts) return answerLater({ ok: true, code: null });
    const takes = (a) => !a.needsYou && (ids.length === 0 || ids.includes(a.id));
    set({ alerts: { alerts: state().alerts.alerts.filter((a) => !takes(a)) } });
    return answerLater({ ok: true, code: null });
  }

  function startPairing(token) {
    lastToken = token;
    pairLog.push(token);
    set({ pairing: true, pairName: "Browser on Android (Pixel 9)", connectWord: null, connection: "pending", error: null });
    clearTimeout(pairTimer);
    pairTimer = setTimeout(() => {
      pairTimer = null;
      if (pairOutcome === null) {
        set({ ...sampleState(now()), layout: DEFAULT_LAYOUT, pairing: false, connectWord: null });
      } else {
        // a known PC is looked for again, and the word stays until it answers
        set({ connection: state().deviceId ? "connecting" : "failed", error: null, connectWord: pairOutcome, pairing: false });
      }
    }, PAIR_MS);
    return { ok: true, message: null };
  }

  async function refreshUsage(providerIds = []) {
    const ids = providerIds.length ? [...providerIds] : [""];
    const locks = state().usageRefreshLocks;
    const locked = ids.find((id) => (locks[id] ?? 0) > now());
    if (locked !== undefined) {
      const seconds = Math.ceil((locks[locked] - now()) / 1000);
      return { ok: false, message: `Refresh rate limited; try again in ${seconds}s.` };
    }
    lockProviders(ids, now() + PROVIDER_COOLDOWN_MS);
    if (state().usage) set({ usage: { ...state().usage, fetchedAtMs: now() } });
    return { ok: true, message: null };
  }

  return {
    getState: state,
    subscribe: (listener) => box.subscribe(listener),
    init() {},
    async pairFromLink(input) {
      const token = parsePairingInput(input);
      if (!token) {
        set({ connection: state().deviceId ? "connecting" : "failed", error: "That does not look like a DrawerDeck pairing link.", connectWord: "bad-link", pairing: false });
        return { ok: false, message: "That does not look like a DrawerDeck pairing link." };
      }
      return startPairing(token);
    },
    /** Sends the code of the last link once more. */
    async askAgain() {
      if (!lastToken) return { ok: false, message: null };
      return startPairing(lastToken);
    },
    dropConnectWord() {
      set({ connectWord: null });
    },
    /** Ends the pairing that waits; a known PC is looked for again, as in the real store. */
    cancelPairing() {
      clearTimeout(pairTimer);
      pairTimer = null;
      lastToken = null;
      set({ pairing: false, connectWord: null, connection: state().deviceId ? "connecting" : "idle" });
      return { ok: true, message: null };
    },
    async connect() {
      set({ connection: "ready", error: null });
      return { ok: true, message: null };
    },
    async forget() {
      set(initialState());
      return { ok: true, message: null };
    },
    async watch(stream) {
      const key = typeof stream === "string" ? stream.replace(/^STREAM_/, "").toLowerCase() : "";
      if (!SAMPLE_FOR_STREAM[key]) return;
      watchCounts.set(key, (watchCounts.get(key) ?? 0) + 1);
      if (watchCounts.get(key) === 1) fillStream(key);
    },
    async unwatch(stream) {
      const key = typeof stream === "string" ? stream.replace(/^STREAM_/, "").toLowerCase() : "";
      if (!SAMPLE_FOR_STREAM[key] || !watchCounts.has(key)) return;
      const count = watchCounts.get(key) - 1;
      if (count > 0) {
        watchCounts.set(key, count);
        return;
      }
      watchCounts.delete(key);
      clearStream(key);
    },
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
    systemPower,
    mediaControl,
    setVolume(percent) {
      const number = Number(percent);
      const volume = Number.isFinite(number) ? clamp(number, 0, 100) / 100 : 0;
      return mediaControl({ action: "MEDIA_ACTION_SET_VOLUME", volume });
    },
    setMute(muted) {
      return mediaControl({ action: "MEDIA_ACTION_SET_MUTE", flag: muted === true });
    },
    async getMediaArtwork() {
      return artwork;
    },
    async getMacroIcon() {
      return null;
    },
    sendInput(input) {
      inputs.push(input);
      return true;
    },
    /** Test helper: merges `patch` into the state, like a PC update would. */
    setMockState(patch) {
      set(patch);
    },
    /** Test helper: every input event the UI sent, oldest first. */
    sentInputs: () => [...inputs],
    /** Test helper: every media control the UI sent, oldest first. */
    mediaCommands: () => [...mediaLog],
    /** Test helper: every level request the UI sent (setLevel, turnKeys, choose), oldest first. */
    levelCommands: () => [...levelLog],
    /** Test helper: every code sent with a link or ask again, oldest first. */
    pairSent: () => [...pairLog],
    /** Test helper: how the next pairing ends: null for ready, or a reason word. */
    setPairOutcome(word) {
      pairOutcome = word;
    },
  };
}

/** A ready mock store with sample data, for UI work that needs one shared instance. */
