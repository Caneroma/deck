// The calm clock. After 5 minutes without a touch, key or mouse movement the page is covered in black (#000) with a dim
// clock: the time, and by day the date, the song while something plays and "<chat> waits for your answer" with a red lamp
// while a chat needs you; at night (22:00 to 7:00 on the device's clock) only the time, and the lamp.
// The first touch only wakes: its pointer down, up and click are swallowed, and so is a second finger of that touch; a key
// wakes and does nothing else. The calm clock does not come while a finger or a button is down, or while a question sheet
// is open. While it covers the page, the page behind takes its streams off (the shell's onCover) and only the song and the
// AI chats are watched again (here). Tested in web/test/ui/calm.test.js with a fake page and a fake clock.
import { ICONS } from '../look/icons.js';
import { browserStorage } from '../core/persist.js';
import { clockText, timeValue, msToNextMinute } from './clock.js';
import { calmTimerLine } from '../deck/timer-model.js';
import { calmAlertLines } from '../deck/alert-words.js';

export const CALM_KEY = 'open-deck.calm-clock';
export const IDLE_MS = 5 * 60_000;     // without a touch, key or mouse movement
const RECHECK_MS = 1_000;              // while a finger or a question keeps it back
const EAT_MS = 500;                    // after the last finger of the waking touch: the time its click may take

// ---- the rules (pure)

/** True from 22:00 to 7:00 on the device's clock. */
export function isNight(date) {
  const hour = date.getHours();
  return hour >= 22 || hour < 7;
}

// the few pixels the clock moves by, once a minute, along a short fixed loop (the day loop and the night one)
const DAY_WAY = [[0, 0], [8, -6], [-6, 8], [4, 10], [-8, -4]];
const NIGHT_WAY = [[-10, 26], [8, 10], [-4, -18], [12, -6]];

/** Where the clock stands in this minute: { x, y } in pixels. The same minute always gives the same place. */
export function driftAt(date) {
  const way = isNight(date) ? NIGHT_WAY : DAY_WAY;
  const [x, y] = way[Math.floor(date.getTime() / 60_000) % way.length];
  return { x, y };
}

function readChoice(storage) {
  try {
    return JSON.parse(storage.getItem(CALM_KEY)) !== false;   // anything unreadable means on
  } catch {
    return true;
  }
}

function writeChoice(storage, on) {
  try {
    storage.setItem(CALM_KEY, JSON.stringify(on));
  } catch {
    // Storage blocked: the choice lasts for this visit.
  }
}

/** The Settings switch's choice, kept in the browser: { on(), set(on), subscribe(fn) }. On at first. */
export function createCalmChoice({ storage = browserStorage() } = {}) {
  const listeners = new Set();
  let wanted = readChoice(storage);
  return {
    on: () => wanted,
    set(on) {
      wanted = Boolean(on);
      writeChoice(storage, wanted);
      for (const fn of listeners) fn();
    },
    subscribe(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
  };
}

// ---- the screen

/**
 * `root` is where the cover goes; `store` has getState, subscribe, watch, unwatch; `chats` is the AI chats (deck/chats-watch.js:
 * use, views); `player` is the media player (deck/player.js: view); the timers come from the store (the timers stream, with
 * `timersAt`, this device's performance.now() when the list came; `perf()` reads that clock). `onCover()` runs when the cover comes, before the calm
 * clock watches anything, so that the page behind can take its streams off. `onWake()` runs after the cover is gone.
 * Returns { start(), stop(), destroy() }: start() when the page may be covered (not on the connect page), stop() when not.
 */
export function createCalm({
  root,
  store,
  chats,
  player,
  choice = createCalmChoice(),
  doc = document,
  now = () => new Date(),
  perf = () => performance.now(),
  later = (fn, ms) => setTimeout(fn, ms),
  cancel = (id) => clearTimeout(id),
  onCover = () => {},
  onWake = () => {},
}) {
  let wanted = false;          // the page may be covered
  let armed = false;           // the listeners are on and the idle timer runs
  let covered = false;
  let overlay = null;          // the cover's nodes, while it is there
  let idleTimer = null;
  let minuteTimer = null;
  let secondTimer = null;      // while a timer counts on the cover: its time is drawn each second
  let eatTimer = null;
  let eatOn = false;           // the touch that woke the screen is not over: its events are swallowed
  const eatIds = new Set();    // its fingers still down
  const pointers = new Set();  // fingers and buttons down while the page is not covered
  let unsubscribeStore = null;

  const swallow = (e) => { e.preventDefault(); e.stopPropagation(); };

  // ---- the idle timer: a touch, key or mouse movement starts five minutes again
  function resetIdle() {
    cancel(idleTimer);
    idleTimer = later(tryCover, IDLE_MS);
  }

  // a finger or a button down, or a question open, holds the cover back; it is looked at again every second
  function busy() {
    return pointers.size > 0 || eatOn || Boolean(root.querySelector('.ask'));
  }

  function tryCover() {
    idleTimer = null;
    if (!armed || covered) return;
    if (busy()) {
      idleTimer = later(tryCover, RECHECK_MS);
      return;
    }
    cover();
  }

  // ---- the cover
  function cover() {
    covered = true;
    onCover();
    store.watch('media');          // the song, and the chats: what the clock shows
    store.watch('timers');         // and the timers
    chats?.use('calm', true);
    unsubscribeStore = store.subscribe(paint);
    buildOverlay();
    paint();
    armMinute();
  }

  function wake() {
    if (!covered) return;
    covered = false;
    unsubscribeStore?.();
    unsubscribeStore = null;
    cancel(minuteTimer);
    minuteTimer = null;
    cancel(secondTimer);
    secondTimer = null;
    overlay?.el.remove();
    overlay = null;
    store.unwatch('media');
    store.unwatch('timers');
    chats?.use('calm', false);
    if (armed) resetIdle();
    onWake();
  }

  function buildOverlay() {
    const make = (tag, cls) => {
      const node = doc.createElement(tag);
      if (cls) node.className = cls;
      return node;
    };
    const el = make('div', 'calm');
    const inner = make('div', 'in');
    const time = make('time', 't');
    const date = make('div', 'd');
    const timerLine = make('div', 'tl');
    const timerDot = make('i');
    const timerWords = make('span', 'w');
    timerLine.append(timerDot, timerWords);
    const song = make('div', 'm');
    const songIcon = make('span', 'ic');
    const songWords = make('span', 'w');
    const waits = make('div', 'waits');
    const lamp = make('i');
    const waitWords = make('span', 'w');
    songIcon.innerHTML = `<svg viewBox="0 0 256 256" fill="currentColor" aria-hidden="true">${ICONS['music-notes']}</svg>`;
    song.append(songIcon, songWords);
    waits.append(lamp, waitWords);
    const alertMore = make('div', 'waitmore');
    inner.append(time, date, timerLine, song, waits, alertMore);
    el.append(inner);
    root.append(el);
    overlay = { el, inner, time, date, timerLine, timerDot, timerWords, song, songWords, waits, waitWords, alertMore };
  }

  // the words and places of the cover, now: at the start, every minute, and whenever the store has news while it is there
  function paint() {
    if (!overlay) return;
    const date = now();
    const night = isNight(date);
    const online = store.getState().connection === 'ready';
    overlay.el.classList.toggle('night', night);
    overlay.time.textContent = clockText(date);
    overlay.time.setAttribute('datetime', timeValue(date));
    overlay.date.hidden = night;
    overlay.date.textContent = new Intl.DateTimeFormat(undefined, { weekday: 'long', month: 'long', day: 'numeric' }).format(date);
    // the timer that ends first: its words by day, and at night only the amber dot when it is up; nothing when the PC is away
    const line = online ? calmTimerLine(store.getState().timers?.timers, { receivedAt: store.getState().timersAt ?? 0, nowAt: perf() }) : null;
    overlay.timerLine.hidden = !line || (night && !line.up);
    overlay.timerDot.hidden = !(line && line.up);
    overlay.timerWords.hidden = !line || night;
    overlay.timerWords.textContent = line && !night ? line.text : '';
    // a running timer's time changes each second by day (the cover draws it so); at night it is drawn only when it is up
    cancel(secondTimer);
    const wait = line && !line.up ? (night ? line.leftMs : 1000) : null;
    secondTimer = wait !== null && covered ? later(paint, wait) : null;
    const view = online && !night ? player.view() : null;
    const playing = Boolean(view && view.kind === 'track' && view.playing);
    overlay.song.hidden = !playing;
    overlay.songWords.textContent = playing ? [view.title, view.artist].filter(Boolean).join(', ') : '';
    // the first alert that waits, in amber, and the next one under it: the lamp stays at night, the words do not
    const lines = online ? calmAlertLines(store.getState().alerts?.alerts) : { waiting: '', under: '' };
    overlay.waits.hidden = !lines.waiting;
    overlay.waitWords.hidden = !lines.waiting || night;
    overlay.waitWords.textContent = lines.waiting;
    overlay.alertMore.hidden = !lines.under || night;
    overlay.alertMore.textContent = lines.under;
    const drift = driftAt(date);
    overlay.inner.style.setProperty('transform', `translate(${drift.x}px, ${drift.y}px)`);
  }

  function armMinute() {
    cancel(minuteTimer);
    minuteTimer = later(minuteTick, msToNextMinute(now().getTime()));
  }

  function minuteTick() {
    minuteTimer = null;
    if (!covered) return;
    paint();
    armMinute();
  }

  // ---- the first touch only wakes: its events are swallowed, and so is a second finger of it and its click
  function endEating() {
    eatOn = false;
    eatIds.clear();
    cancel(eatTimer);
    eatTimer = null;
  }

  function onDown(e) {
    if (covered) {
      swallow(e);
      wake();
      eatOn = true;
      eatIds.add(e.pointerId);
      return;
    }
    if (eatOn) {
      if (eatIds.size > 0) {          // a second finger on the same touch
        swallow(e);
        eatIds.add(e.pointerId);
        return;
      }
      endEating();                    // a new touch: it works as always
    }
    pointers.add(e.pointerId);
    resetIdle();
  }

  function onUp(e) {
    pointers.delete(e.pointerId);
    if (eatOn && eatIds.has(e.pointerId)) {
      swallow(e);
      eatIds.delete(e.pointerId);
      if (eatIds.size === 0) {
        cancel(eatTimer);
        eatTimer = later(endEating, EAT_MS);
      }
    }
  }

  function onClick(e) {
    if (!eatOn) return;
    swallow(e);
    endEating();
  }

  function onEatOnly(e) {
    if (eatOn) swallow(e);
  }

  function onMove() {
    if (!covered && !eatOn) resetIdle();
  }

  function onKey(e) {
    if (covered) {
      swallow(e);
      wake();
    } else {
      resetIdle();
    }
  }

  const listeners = [
    ['pointerdown', onDown, false],
    ['pointerup', onUp, false],
    ['pointercancel', onUp, false],
    ['pointermove', onMove, true],
    ['click', onClick, false],
    ['touchstart', onEatOnly, false],
    ['touchend', onEatOnly, false],
    ['mousedown', onEatOnly, false],
    ['mouseup', onEatOnly, false],
    ['keydown', onKey, false],
  ];

  // ---- on and off
  function arm() {
    if (armed) return;
    armed = true;
    for (const [type, fn, passive] of listeners) doc.addEventListener(type, fn, { capture: true, passive });
    resetIdle();
  }

  function disarm() {
    if (!armed) return;
    armed = false;
    for (const [type, fn] of listeners) doc.removeEventListener(type, fn, { capture: true });
    cancel(idleTimer);
    idleTimer = null;
    pointers.clear();
    endEating();
    wake();   // with `armed` off: nothing starts again
  }

  const unsubscribeChoice = choice.subscribe(() => {
    if (choice.on() && wanted) arm();
    else disarm();
  });

  return {
    start() {
      wanted = true;
      if (choice.on()) arm();
    },
    stop() {
      wanted = false;
      disarm();
    },
    destroy() {
      disarm();
      unsubscribeChoice();
    },
  };
}
