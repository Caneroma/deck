// The music bar on the Deck is a drawer: a tab on its top edge is pulled or tapped, and the bar comes up with the finger
// or goes down again. The rules (what a flick decides, what is a tap, what is remembered) are plain functions, tested in
// web/test/deck/drawer.test.js. The bar itself is moved by a spring from look/core.js, in px, so that it can be caught
// on its way. Its look is in css/client.css (the tab is `.lip`).
import { h, spring, speedometer, clamp } from '../look/core.js';

export const FLICK_PX_S = 350;   // a flick: faster than 0.35 px per ms decides the way
export const TAP_PX = 5;         // a finger that moved less than this is a tap
export const STORE_KEY = 'drawerdeck.music';
export const DOCK_ID = 'deck-music';

/** Whether the bar ends up open. `pos` is where it is now (0 open, 1 shut); `speed` is px per second, + down. */
export function settleOpen({ pos, speed }) {
  if (Math.abs(speed) > FLICK_PX_S) return speed < 0;
  return pos < 0.5;
}

export const isTap = (dy) => Math.abs(dy) < TAP_PX;

/** Where the bar is after the finger moved `dy` px from `start`, between open (0) and shut (`travel`). */
export const dragTo = (start, dy, travel) => clamp(start + dy, 0, travel);

/** Open, unless a device has been told to keep it shut; a storage that cannot be read gives open (the first-time state). */
export function startsOpen(storage) {
  try { return storage.getItem(STORE_KEY) !== 'shut'; } catch { return true; }
}
export function saveOpen(storage, open) {
  try { storage.setItem(STORE_KEY, open ? 'open' : 'shut'); } catch { /* not kept this time */ }
}

export const lipWords = ({ playing }) => (playing ? 'Music, playing' : 'Music');

// How far the bar drops from open to shut, in px: the grid gives the bar's room to the deck, so it is read from the layout.
// The bar is put back where it stood (`pos`) afterwards.
function travelOf(dock, pos) {
  dock.style.setProperty('--dockh', dock.offsetHeight + 'px');
  const at = (v) => { dock.style.setProperty('--shut', v); return parseFloat(getComputedStyle(dock).marginBottom) || 0; };
  const travel = at(0) - at(1);
  dock.style.setProperty('--shut', pos);
  return travel;
}

/**
 * The drawer on `dock` (the music bar). `storage` remembers open or shut per device. `onChange(open)` is told when it has
 * been decided. Returns the tab (`lip`), `show()` and `hide()` for the Deck, `isOpen()`, and `playing({ playing, online })`.
 */
export function createDrawer({ dock, storage, onChange = () => {} }) {
  const lip = h('button', { type: 'button', class: 'lip', 'aria-controls': DOCK_ID, 'aria-expanded': 'true' },
    h('span', { class: 'ic', icon: 'music-notes' }), h('span', { class: 'ribs' }, h('i'), h('i')), h('span', { class: 'bars' }, h('i'), h('i'), h('i')));
  dock.id = DOCK_ID;
  dock.prepend(lip);
  let pos = 1;            // where the bar stands: 0 open, 1 shut
  let span = 0;           // how far it drops, in px, as the layout gave it last time it was measured
  let open = true;        // where it was sent: the last decision
  let run = null;         // the spring on its way, if any
  let grab = null;        // the finger on the tab

  // how far the bar drops depends on its height: when that changes, or the bar appears, the drop is read again
  if (globalThis.ResizeObserver) new ResizeObserver(() => { measure(); paint(pos); }).observe(dock);

  function paint(p) {
    pos = clamp(p, 0, 1);
    dock.style.setProperty('--dockh', dock.offsetHeight + 'px');
    dock.style.setProperty('--shut', pos);
    dock.classList.toggle('shut', pos > 0.96);
    lip.setAttribute('aria-expanded', String(open));
  }
  // a bar that is not shown (no music page, or a phone on its side) has no drop: nothing else makes room for it
  function measure() { span = dock.offsetHeight ? travelOf(dock, pos) : 0; }
  function stop() {
    run?.stop();
    run = null;
  }
  // from where it stands now, to open or shut; a spring with no overshoot, at once for reduced motion
  function rest(to, speed = 0) {
    stop();
    measure();
    const travel = span;
    open = to;
    saveOpen(storage, to);
    const target = to ? 0 : travel;
    let settled = false;
    const s = spring({
      from: pos * travel, to: target, v: speed, damping: 1, response: 0.34,
      step: (x) => paint(travel ? x / travel : 0),
      done: () => { settled = true; run = null; paint(to ? 0 : 1); onChange(to); },
    });
    if (!settled) run = s;
  }

  lip.addEventListener('pointerdown', (e) => {
    if (e.button) return;
    stop();   // caught on its way: the bar goes on from where the finger finds it
    lip.setPointerCapture(e.pointerId);
    measure();
    grab = { id: e.pointerId, y: e.clientY, from: pos * span, travel: span, moved: false, speed: speedometer() };
  });
  lip.addEventListener('pointermove', (e) => {
    if (!grab || e.pointerId !== grab.id) return;
    const dy = e.clientY - grab.y;
    if (!isTap(dy)) grab.moved = true;
    if (!grab.moved) return;
    grab.speed.add(e.clientY);
    paint(grab.travel ? dragTo(grab.from, dy, grab.travel) / grab.travel : 0);
  });
  const lift = (e) => {
    if (!grab || e.pointerId !== grab.id) return;
    const g = grab;
    grab = null;
    if (!g.moved) return rest(!open);   // a tap flips the last decision: open turns shut, shut turns open
    const speed = g.speed.get();
    rest(settleOpen({ pos, speed }), speed);
  };
  lip.addEventListener('pointerup', lift);
  lip.addEventListener('pointercancel', lift);
  // the keys: arrow up opens, arrow down shuts; Enter and Space come as a click without a pointer
  lip.addEventListener('keydown', (e) => {
    if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
    e.preventDefault();
    rest(e.key === 'ArrowUp');
  });
  lip.addEventListener('click', (e) => { if (e.detail === 0) rest(!open); });

  return {
    lip,
    show() {
      stop();
      open = startsOpen(storage);
      paint(open ? 0 : 1);
    },
    hide() {
      stop();
      grab = null;
    },
    isOpen: () => open,
    playing({ playing, online }) {
      measure();   // the bar's height is read again: it was hidden when the drawer was shown
      paint(pos);
      lip.classList.toggle('on', playing && online);
      lip.setAttribute('aria-label', lipWords({ playing: playing && online }));
    },
  };
}
