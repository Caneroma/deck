// The rules of the timer tile (1 by 1): what it shows, the name the phone sends, the lengths its sheet offers and what the
// calm clock says. The PC keeps the countdown and says when it is up; a device counts from the moment its list came, with
// this device's own clock (performance.now), never the clock of the device's time. Nothing is drawn here.

export const TIMER_LENGTHS_MS = [60_000, 180_000, 300_000, 600_000, 1_500_000, 3_600_000];   // 1, 3, 5, 10, 25 min, 1 hour
export const TIMER_MIN_MS = 60_000;          // minus and plus go a minute at a time, from 1 minute
export const TIMER_MAX_MS = 86_400_000;      // to 24 hours
export const NAME_MAX = 40;                  // characters, as the PC cuts it
export const TIMER_UP_PATTERN = [200, 120, 200, 120, 200];   // the vibration when a timer is up on a page that is open

export const RING_MS = 30_000;               // the PC rings 30 seconds at most: a device flashes for as long, from the moment it learns "up"
export const RING_AGAIN_MS = 2_000;          // after a tap, a timer the PC still says is up rings again after this
export const TAP_TO_STOP = 'Tap to stop';
export const UP_WORD = 'Time is up';

// the PC's TimerState by its name and by its number (proto enum)
const STATES = {
  TIMER_STATE_RESTING: 'rest', 1: 'rest',
  TIMER_STATE_RUNNING: 'run', 2: 'run',
  TIMER_STATE_UP: 'up', 3: 'up',
};

/** The time as the tile and the calm clock write it: "3:40", "1:02:05". A part of a second counts as a whole one. */
export function formatLeft(ms) {
  const total = Math.max(0, Math.ceil(ms / 1000));
  const h = Math.floor(total / 3600), m = Math.floor((total % 3600) / 60), s = total % 60;
  const pad = (n) => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}

/** The time of an hour or more, short, for a small tile: "1 h 2", "2 h" (the seconds go). Under an hour it is formatLeft. */
export function shortLeft(ms) {
  const total = Math.max(0, Math.ceil(ms / 1000));
  const h = Math.floor(total / 3600), m = Math.floor((total % 3600) / 60);
  if (h === 0) return formatLeft(ms);
  return m ? `${h} h ${m}` : `${h} h`;
}

/**
 * What a timer tile shows. `entry` is the PC's Timer (or undefined when it was never set); `receivedAt` and `nowAt` are
 * this device's performance.now() when the list came and now. Returns { state: 'rest' | 'run' | 'up', name, lengthMs,
 * leftMs, gone }: `gone` is the part of the edge that has emptied, 0 to 100, while it runs.
 */
export function timerView(entry, { receivedAt = 0, nowAt = 0 } = {}) {
  const state = STATES[entry?.state] ?? 'rest';
  const lengthMs = Number(entry?.lengthMs ?? 0);
  const name = entry?.name ?? '';
  if (state === 'rest' || !entry) return { state: 'rest', name, lengthMs, leftMs: 0, gone: 0 };
  if (state === 'up') return { state: 'up', name, lengthMs, leftMs: 0, gone: 100 };
  const leftMs = Math.max(0, Number(entry.leftMs ?? 0) - Math.max(0, nowAt - receivedAt));
  if (leftMs === 0) return { state: 'up', name, lengthMs, leftMs, gone: 100 };
  const gone = lengthMs > 0 ? Math.min(100, Math.max(0, (1 - leftMs / lengthMs) * 100)) : 0;
  return { state: 'run', name, lengthMs, leftMs, gone: Math.round(gone) };
}

/** The ringing still to come, in ms: RING_MS from `since` (the moment this device learned the timer is up), 0 when over. */
export function ringLeftMs(since, nowAt) {
  return Math.max(0, RING_MS - Math.max(0, nowAt - since));
}

/**
 * The words of an up tile. `flashing` is true while it rings on this device (the tile flashes, and says how to stop it);
 * otherwise it stands still with "Time is up". `narrow` is a tile under 80px: "Time up" for the small line of a name.
 * Returns { big, small, label }: the big line, the small line under it ('' for none) and the screen reader's label.
 */
export function upWords({ name = '', flashing = false, narrow = false } = {}) {
  const named = Boolean(name);
  if (flashing) {
    return { big: named ? name : UP_WORD, small: TAP_TO_STOP, label: named ? `${name}, time is up, tap to stop` : 'Time is up, tap to stop' };
  }
  if (!named) return { big: UP_WORD, small: '', label: UP_WORD };
  return { big: name, small: narrow ? 'Time up' : UP_WORD, label: `${name}, ${UP_WORD}` };
}

/** The name the phone sends: control characters out, at most 40 characters (the PC cuts the same way). */
export function cleanName(text) {
  const plain = String(text ?? '').replace(/\p{Cc}/gu, '');
  return Array.from(plain).slice(0, NAME_MAX).join('');
}

/** One step of the minus or plus beside the time: a minute, kept between 1 minute and 24 hours. */
export function stepLength(ms, direction) {
  return Math.min(TIMER_MAX_MS, Math.max(TIMER_MIN_MS, ms + Math.sign(direction) * 60_000));
}

/**
 * What the calm clock says of the timers: the one that ends first (a running one by its time left, an up one first), as
 * "Tea in 3:42" while it runs and "Tea: time is up" when it is up; without a name "Timer: 1:05 left" and "Time is up".
 * `timers` is the PC's list (an array of Timer), `ctx` as timerView's. Returns { text, up, leftMs } (leftMs 0 when up), or null
 * when none runs or is up.
 */
export function calmTimerLine(timers, ctx = {}) {
  let best = null;
  for (const entry of timers ?? []) {
    const view = timerView(entry, ctx);
    if (view.state === 'rest') continue;
    if (!best || view.leftMs < best.view.leftMs) best = { entry, view };
  }
  if (!best) return null;
  const { view } = best, name = view.name;
  if (view.state === 'up') return { text: name ? `${name}: time is up` : 'Time is up', up: true, leftMs: 0 };
  return { text: name ? `${name} in ${formatLeft(view.leftMs)}` : `Timer: ${formatLeft(view.leftMs)} left`, up: false, leftMs: view.leftMs };
}

/**
 * What rings on this device. For each timer the PC says is up (or that ran out here) it keeps the moment this device learned
 * that: the ringing runs RING_MS from it, and a list that says up again does not start it anew. A tap ends the ringing at
 * once (`stop`); if the PC still says up RING_AGAIN_MS later, it rings again. `changed()` is called when a ringing ends by
 * itself or starts again, so that the screen paints again. The clock and the timers are passed in (the page gives its own;
 * the tests give fakes). One registry serves the tile, the row and the side column: they see the same moment.
 */
export function createRinging({
  now = () => performance.now(),
  later = (fn, ms) => setTimeout(fn, ms),
  cancel = (id) => clearTimeout(id),
  changed = () => {},
} = {}) {
  const since = new Map();   // macro id -> when this device learned it is up (the ringing runs from there)
  const ends = new Map();    // macro id -> the timer that ends the ringing
  const again = new Map();   // macro id -> the timer that looks again after a tap
  const up = new Set();      // macro ids the PC says are up
  const forget = (id) => {
    cancel(ends.get(id)); ends.delete(id);
    cancel(again.get(id)); again.delete(id);
    since.delete(id);
  };
  const start = (id) => {
    cancel(ends.get(id));
    since.set(id, now());
    ends.set(id, later(() => { ends.delete(id); since.delete(id); changed(); }, RING_MS));
  };
  return {
    /** The PC's word for one timer: `isUp` is true while it says the timer is up. */
    seen(macroId, isUp) {
      if (!isUp) { up.delete(macroId); forget(macroId); return; }
      if (up.has(macroId)) return;             // a list that says up again does not start the 30 seconds anew
      up.add(macroId);
      if (!again.has(macroId)) start(macroId);
    },
    /** The moment this device learned the timer is up, or null when no ringing runs for it. */
    since: (macroId) => since.get(macroId) ?? null,
    /** The ringing still to come for a timer, in ms (0 when it does not ring). */
    leftMs: (macroId, nowAt = now()) => (since.has(macroId) ? ringLeftMs(since.get(macroId), nowAt) : 0),
    /** A tap on a timer that is up: the ringing ends at once; a timer the PC still says is up rings again after RING_AGAIN_MS. */
    stop(macroId) {
      cancel(ends.get(macroId)); ends.delete(macroId);
      since.delete(macroId);
      cancel(again.get(macroId));
      again.set(macroId, later(() => {
        again.delete(macroId);
        if (up.has(macroId)) { start(macroId); changed(); }
      }, RING_AGAIN_MS));
      changed();
    },
    /** Forgets the timers that the list no longer has. */
    keep(macroIds) {
      const have = new Set(macroIds);
      for (const id of [...up]) if (!have.has(id)) { up.delete(id); forget(id); }
    },
    /** Ends every timer of the ringing and its waits (the page is left). */
    halt() {
      for (const id of new Set([...since.keys(), ...ends.keys(), ...again.keys()])) forget(id);
      up.clear();
    },
  };
}

/**
 * The timers that ring on this device now, the one that went up first first: each { macroId, name, since, leftMs }. A device
 * that may not run buttons (`canRun`), or a PC that is away (`online`), rings none. `timers` is the PC's list.
 */
export function ringingOf(timers, ringing, { canRun = true, online = true, receivedAt = 0, nowAt = 0 } = {}) {
  if (!canRun || !online) return [];
  const list = [];
  for (const entry of timers ?? []) {
    const view = timerView(entry, { receivedAt, nowAt });
    if (view.state !== 'up') continue;
    const leftMs = ringing.leftMs(entry.macroId, nowAt);
    if (leftMs <= 0) continue;
    list.push({ macroId: entry.macroId, name: view.name, since: ringing.since(entry.macroId), leftMs });
  }
  return list.sort((a, b) => a.since - b.since);
}

/** The words of a ringing timer's key in the row and the side column: "Tea: tap to stop", "Timer: tap to stop" without a name. */
export function ringKeyWords(name) {
  const who = name || 'Timer';
  return { who, rest: ': tap to stop', label: `${who}: tap to stop` };
}
