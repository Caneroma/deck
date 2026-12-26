// Keep awake: while DrawerDeck is open and the PC is connected, the phone's screen stays on (the browser's screen wake lock).
// The lock is held exactly while the switch is on, the page is visible and the PC is connected; otherwise it is let go.
import { browserStorage } from '../core/persist.js';

export const KEEP_AWAKE_KEY = 'open-deck.keep-awake';

function readChoice(storage) {
  try {
    return JSON.parse(storage.getItem(KEEP_AWAKE_KEY)) !== false;   // anything unreadable means on
  } catch {
    return true;
  }
}

function writeChoice(storage, on) {
  try {
    storage.setItem(KEEP_AWAKE_KEY, JSON.stringify(on));
  } catch {
    // Storage blocked: the choice lasts for this visit.
  }
}

/** Returns { supported, on(), set(on), refused(), connected(yes), subscribe(fn) }. `refused()` is true while the browser
 *  says no to the lock (battery saving, for example); subscribers are told when it changes. Without a wake lock every
 *  call does nothing, and Settings shows no row. */
export function createKeepAwake({ doc = document, nav = navigator, storage = browserStorage() } = {}) {
  const supported = typeof nav?.wakeLock?.request === 'function';
  const listeners = new Set();
  let wanted = readChoice(storage);
  let linked = false;       // the PC is connected
  let lock = null;          // the lock held now
  let asking = false;       // a request is on its way: never two at once
  let touchWhileAsking = false;   // a touch came while that request was on its way: if it is refused, it is asked once more
  let refusedNow = false;

  const tell = () => { for (const fn of listeners) fn(); };
  const wantLock = () => wanted && doc.visibilityState === 'visible' && linked;

  function setRefused(value) {
    if (refusedNow === value) return;
    refusedNow = value;
    tell();
  }

  function sync() {
    if (wantLock()) take();
    else drop();
  }

  // a lock the browser has let go (released) is not held, even when its release event did not come
  const held = () => lock !== null && !lock.released;

  function touched() {
    if (asking) touchWhileAsking = true;
    sync();
  }

  function take() {
    if (asking || held()) return;
    lock = null;
    asking = true;
    let request;
    try {
      request = Promise.resolve(nav.wakeLock.request('screen'));
    } catch (error) {
      request = Promise.reject(error);
    }
    request.then((sentinel) => {
      asking = false;
      touchWhileAsking = false;
      if (!wantLock()) {   // switched off, hidden or away while the browser was answering
        Promise.resolve(sentinel.release?.()).catch(() => {});
        return;
      }
      lock = sentinel;
      sentinel.addEventListener?.('release', () => {
        // the browser takes the lock away by itself, when the page is hidden; sync asks again once it is visible
        if (lock === sentinel) {
          lock = null;
          sync();
        }
      });
      setRefused(false);
    }, () => {
      asking = false;
      const again = touchWhileAsking;
      touchWhileAsking = false;
      setRefused(true);
      if (again) sync();   // the touch that came while it was on its way gets one more request, and no more
    });
  }

  function drop() {
    const held = lock;
    if (!held) return;
    lock = null;   // cleared first, so that the release event of our own call is ignored
    Promise.resolve(held.release?.()).catch(() => {});
  }

  if (supported) {
    doc.addEventListener('visibilitychange', sync);
    // While the lock is wanted and not held, a touch asks again; a refusal is tried again on the next touch, never on a timer.
    // Capture phase, so that no element's stopPropagation hides a touch. pointerup is not used: iOS may not count it as a touch.
    for (const type of ['touchend', 'click']) doc.addEventListener(type, touched, true);
  }

  return {
    supported,
    on: () => wanted,
    set(on) {
      if (!supported) return;
      wanted = Boolean(on);
      writeChoice(storage, wanted);
      if (!wanted) setRefused(false);
      sync();
      tell();
    },
    refused: () => refusedNow,
    connected(yes) {
      if (!supported) return;
      linked = Boolean(yes);
      sync();
    },
    subscribe(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
  };
}
