// The page loads itself again after an update. The PC's web client has a build (version.json, `build`: 16 hex characters of
// its files). The page reads it once when it opens, and again each time the connection comes back. Another build than the
// one the page has means the page is out of date: it loads again, but only at a quiet moment (no finger or key down, no
// sheet, question or list open, no text field with the focus, not while pairing), else it tries again each second. A failed
// read changes nothing, and an older PC without a build never causes a load. After the load the page has the new build, so
// no loop is possible.

const BUSY = '.sheet, .menu, .scrim, .ask, dialog[open]';
const TEXT_FIELDS = new Set(['INPUT', 'TEXTAREA', 'SELECT']);

/**
 * `read()` returns a promise of version.json's answer ({ build } or a missing build); `reload()` loads the page again;
 * `quiet()` says whether a load is safe now; `every` is the wait between tries in ms; `wait(fn, ms)` runs `fn` later.
 * Returns { start(), connected() }: `start()` when the page opens, `connected()` each time the connection comes back.
 */
export function createFresh({ read, reload, quiet, every = 1000, wait = (fn, ms) => setTimeout(fn, ms) }) {
  let build = null;      // the build the page is, as the PC's web client had it when the page loaded
  let waiting = false;   // a load is due and waits for a quiet moment

  function ask() {
    return read().then((answer) => (typeof answer?.build === 'string' ? answer.build : null), () => undefined);
  }

  function check(next) {
    if (!next) return;
    if (build === null) { build = next; return; }
    if (next === build) return;
    loadWhenQuiet();
  }

  function loadWhenQuiet() {
    if (waiting) return;
    if (quiet()) return reload();
    waiting = true;
    const again = () => {
      if (quiet()) { waiting = false; return reload(); }
      wait(again, every);
    };
    wait(again, every);
  }

  return {
    start() {
      ask().then((next) => { if (next && build === null) build = next; });
    },
    connected() {
      ask().then(check);
    },
  };
}

/**
 * Counts the fingers and keys that are down on `target`: `size()` is how many. Listens in the capture phase, so that a
 * finger whose event a control stops further down (a wheel does) is still counted. A finger or key whose end was never
 * heard (another window, a call) does not hold the page for ever: the set is emptied when the page loses focus or is hidden.
 */
export function watchHands(target, doc = target) {
  const held = new Set();
  const on = { capture: true };
  target.addEventListener('pointerdown', (e) => held.add(`p${e.pointerId ?? 0}`), on);
  for (const type of ['pointerup', 'pointercancel']) target.addEventListener(type, (e) => held.delete(`p${e.pointerId ?? 0}`), on);
  target.addEventListener('keydown', (e) => held.add(`k${e.code ?? ''}`), on);
  target.addEventListener('keyup', (e) => held.delete(`k${e.code ?? ''}`), on);
  target.addEventListener('blur', () => held.clear(), on);
  doc.addEventListener?.('visibilitychange', () => held.clear());
  return { size: () => held.size };
}

/** Whether a load is safe now: nothing held, nothing open over the page, no text field with the focus, not pairing. */
export function quietNow({ doc, store, hands }) {
  if (store.getState().pairing) return false;
  if (hands.size() > 0) return false;
  const active = doc.activeElement;
  if (active && (active.isContentEditable || TEXT_FIELDS.has(active.tagName))) return false;
  if (doc.querySelector(BUSY)) return false;
  return true;
}
