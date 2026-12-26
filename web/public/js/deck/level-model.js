// The rules of the controls that are not a button: a wheel (volume-like, or a wheel of keys), a slider, and one of a few.
// What the PC's macro is, how wide it is in the Deck's grid, what the PC's state says, which value is shown, and how
// values go to the PC: at most one on the way, the newest waiting value goes next, so the last one always arrives.
// Pure: no DOM. The screen is in deck/level.js; tested in web/test/deck/level-model.test.js.

const KINDS = {
  CONTROL_WHEEL: 'wheel', 1: 'wheel',
  CONTROL_SLIDER: 'slider', 2: 'slider',
  CONTROL_ONE_OF_A_FEW: 'one', 3: 'one',
};
const ON = 'SWITCH_STATE_ON';
const OFF = 'SWITCH_STATE_OFF';
const UNKNOWN = 'SWITCH_STATE_UNKNOWN';
const STEPS = 50;               // a wheel's whole steps: 2% each
const MAX_STEPS = 20;           // the most steps in one TurnKeys

const clamp = (x, a, b) => Math.min(b, Math.max(a, x));
const finite = (x) => typeof x === 'number' && Number.isFinite(x);

/** 'wheel' | 'slider' | 'one' for a macro that is a level; null for a button, and for anything an older PC sends. */
export function levelKind(macro) {
  return KINDS[macro?.control] ?? null;
}

/** A wheel of keys: it presses keys for each step, and has no number. */
export function isBlind(macro) {
  return levelKind(macro) === 'wheel' && macro.blind === true;
}

const NOTHING = Object.freeze({ value: null, word: null, chosen: null, missing: Object.freeze([]) });

/**
 * What the PC's state says of a level. `state` is the PC's MacroState (or undefined when none is known yet); `gone` the
 * ids of the choices that are not connected now. A number is given only when the PC says one. "Not playing" and
 * "Not here" are the two words the PC may be taken at its word for; anything else is not claimed.
 */
export function readOf(macro, state, { gone = [] } = {}) {
  const kind = levelKind(macro);
  if (!state) return NOTHING;
  if (kind === 'one') {
    const missing = (gone ?? []).slice();
    if (state.state === UNKNOWN) return { value: null, word: 'Not here', chosen: null, missing };
    const chosen = state.state === ON && finite(state.chosen) ? state.chosen : null;   // nothing lit: another output is in use
    return { value: null, word: null, chosen, missing };
  }
  if (state.state === ON && finite(state.value)) return { value: clamp(state.value, 0, 1), word: null, chosen: null, missing: [] };
  if (state.state === OFF) return { value: null, word: 'Not playing', chosen: null, missing: [] };
  if (state.state === UNKNOWN) return { value: null, word: 'Not here', chosen: null, missing: [] };
  return NOTHING;
}

/**
 * The value a wheel or slider shows. While a finger is on it, or a value the device sent has not been read back by the
 * PC yet (`awaiting`), the device's own value stays; the PC's answers do not move it. Otherwise the PC's number, and
 * without one (not playing, not here) the last value, dimmed by the caller.
 */
export function shownValue({ value, local, held, awaiting }) {
  if ((held || awaiting) && local !== null) return local;
  return value ?? local ?? 0;
}

/**
 * What a wheel or slider shows over time, for one control. `wrote(v)` is a value the device sent (a finger, the keys, the
 * mouse wheel); `answered(answer, busy, state)` is the PC's answer to the last value, with whether another one is still
 * waiting and the PC's state at that time; `show({ value, state, held, online, busy })` is what the control shows now.
 * While a finger is on it, or a value the device sent is not yet read back, its own value stays. The value counts as read
 * back at the first PC state that comes after the answer. Out of reach, it does not move.
 */
export function createLevelView() {
  let local = null, awaiting = false, answeredWith = null;
  return {
    wrote(v) { local = v; awaiting = true; answeredWith = null; },
    moved(v) { local = v; },   // a move that was not sent: only what the finger sees
    answered(answer, busy, state) {
      if (!answer.ok) { if (!busy) awaiting = false; return; }   // refused: back to what the PC has
      if (!busy) answeredWith = state ?? null;
    },
    show({ value, state, held, online, busy }) {
      if (!online) return local ?? 0;
      if (awaiting && answeredWith !== null && state !== answeredWith && value !== null && !busy) { awaiting = false; answeredWith = null; }
      local = shownValue({ value, local, held, awaiting });
      return local;
    },
    pending: () => awaiting,
    reset() { local = null; awaiting = false; answeredWith = null; },
  };
}

/** The two words a failed change says on the control for 3 s. */
export function failWord(code, kind) {
  if (code === 'NOT_PLAYING') return 'Not playing';
  if (code === 'NOT_THERE') return kind === 'one' ? 'Not connected' : 'Not here';
  return 'Went wrong';
}

/** The number a wheel or slider shows: 46%. */
export function percentText(v) {
  return Math.round(v * 100) + '%';
}

/**
 * Turns a wheel's position into whole steps. `move(v)` returns how many whole 2% steps lie between the last position and
 * `v`; a part of a step is kept for the next move.
 */
export function stepCounter(start = 0) {
  let last = Math.round(start * STEPS);
  return {
    move(v) {
      const now = Math.round(v * STEPS);
      const steps = now - last;
      last = now;
      return steps;
    },
  };
}

/**
 * Sends a level's values one at a time. `push(v)` keeps only the newest value that waits; `send(v)` returns a promise of
 * the PC's answer ({ ok, code }), and `onAnswer(answer, v)` is told each one. The value that waits goes when the answer
 * comes, so the last one always goes.
 */
export function createSetSender({ send, onAnswer }) {
  let waiting = null, flying = false;
  function pump() {
    if (flying || waiting === null) return;
    const v = waiting;
    waiting = null;
    flying = true;
    let done;
    try { done = Promise.resolve(send(v)); } catch { done = Promise.resolve({ ok: false, code: 'INTERNAL' }); }
    done.then((answer) => { flying = false; onAnswer(answer, v); pump(); },
      () => { flying = false; onAnswer({ ok: false, code: 'INTERNAL' }, v); pump(); });
  }
  return {
    push(v) { waiting = v; pump(); },
    busy: () => flying || waiting !== null,
  };
}

/**
 * Sends a wheel of keys' steps: one TurnKeys on the way at a time, the steps that build up meanwhile go in the next one,
 * at most 20 at a time. `pump()` sends what waits when nothing is on the way; the caller calls it while the wheel turns,
 * so that something goes out at least every 100 ms.
 */
export function createTurnSender({ send, onAnswer }) {
  let owed = 0, flying = false;
  function pump() {
    if (flying || owed === 0) return;
    const n = clamp(owed, -MAX_STEPS, MAX_STEPS);
    owed -= n;
    flying = true;
    let done;
    try { done = Promise.resolve(send(n)); } catch { done = Promise.resolve({ ok: false, code: 'INTERNAL' }); }
    done.then((answer) => { flying = false; onAnswer(answer, n); pump(); },
      () => { flying = false; onAnswer({ ok: false, code: 'INTERNAL' }, n); pump(); });
  }
  return {
    add(steps) { owed += steps; pump(); },
    pump,
    busy: () => flying || owed !== 0,
  };
}
