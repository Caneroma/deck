// The three-finger gestures and what each does, kept on this device (drawerdeck.three). Pure apart from the storage it is
// given: tested in test/touch/three-prefs.test.js. The Settings sheet and the touchpad page share one store.
import { browserStorage } from '../core/persist.js';

export const THREE_KEY = 'drawerdeck.three';

// The five rows of the sheet, in order: the gesture, its name on the row, and its picture (glyph: the way of the arrow, or
// "ring" for the tap: three dots in a ring, as in the mock-up).
export const THREE_ROWS = Object.freeze([
  Object.freeze({ dir: 'up', label: 'Swipe up', glyph: 'up' }),
  Object.freeze({ dir: 'down', label: 'Swipe down', glyph: 'down' }),
  Object.freeze({ dir: 'left', label: 'Swipe left', glyph: 'left' }),
  Object.freeze({ dir: 'right', label: 'Swipe right', glyph: 'right' }),
  Object.freeze({ dir: 'tap', label: 'Tap', glyph: 'ring' }),
]);

// The actions a gesture can do. `desktop` is the host's DesktopActionKind; the others are the page's own (play or pause goes
// through the player, middle click is a press of the middle button).
export const THREE_ACTIONS = Object.freeze([
  Object.freeze({ id: 'all-windows', name: 'All windows', desktop: 'DESKTOP_ACTION_KIND_ALL_WINDOWS' }),
  Object.freeze({ id: 'show-desktop', name: 'Show the desktop', desktop: 'DESKTOP_ACTION_KIND_SHOW_DESKTOP' }),
  Object.freeze({ id: 'next-desktop', name: 'Next desktop', desktop: 'DESKTOP_ACTION_KIND_NEXT_DESKTOP' }),
  Object.freeze({ id: 'previous-desktop', name: 'Previous desktop', desktop: 'DESKTOP_ACTION_KIND_PREVIOUS_DESKTOP' }),
  Object.freeze({ id: 'switch-programs', name: 'Switch programs', desktop: 'DESKTOP_ACTION_KIND_SWITCH_PROGRAMS' }),
  Object.freeze({ id: 'play-pause', name: 'Play or pause' }),
  Object.freeze({ id: 'middle-click', name: 'Middle click' }),
  Object.freeze({ id: 'nothing', name: 'Nothing' }),
]);

export const THREE_DEFAULTS = Object.freeze({
  up: 'all-windows',
  down: 'show-desktop',
  left: 'previous-desktop',
  right: 'next-desktop',
  tap: 'middle-click',
});

export const actionOf = (id) => THREE_ACTIONS.find((a) => a.id === id);

/** The choices as they may be: every gesture has a known action; anything else is the default for that gesture. */
export function sanitizeThree(raw) {
  const source = raw && typeof raw === 'object' ? raw : {};
  const out = {};
  for (const { dir } of THREE_ROWS) {
    const id = source[dir];
    out[dir] = typeof id === 'string' && actionOf(id) ? id : THREE_DEFAULTS[dir];
  }
  return out;
}

export function readThree(storage) {
  try {
    const raw = storage.getItem(THREE_KEY);
    return sanitizeThree(raw === null ? null : JSON.parse(raw));
  } catch {
    return sanitizeThree(null);
  }
}

export function createThreePrefs(storage = browserStorage()) {
  let current = readThree(storage);
  const listeners = new Set();
  return {
    get: () => current,
    set(patch) {
      current = sanitizeThree({ ...current, ...patch });
      try {
        storage.setItem(THREE_KEY, JSON.stringify(current));
      } catch {
        // Storage blocked: the choice lasts for this visit only.
      }
      for (const listener of listeners) listener(current);
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

/** The one store the touchpad page and the Settings sheet share. */
export const threePrefs = createThreePrefs();
