// The timer tile (1 by 1) on the Deck. Resting it is sunk: "Set timer", the stopwatch and a small arrow at the top right,
// because a tap opens a list. Running it shows the time in the middle and the name under it, and its edge empties clockwise
// from the top (CSS: --gone, moved by a transition). Up it turns light, with its name and "Time is up". The PC keeps the
// countdown; this tile counts from the moment its list came (deck/timer-model.js), once a second while it is seen and the
// PC is there, and never while the page is hidden. Its tap opens the list (deck/timer-sheet.js), or ends the ringing when up.
// Up and ringing (the PC rings 30 seconds at most) the tile flashes (CSS: .ring) with a bell and "Tap to stop" for 30 seconds
// from the moment this device learns it is up; a tap ends the flashing at once, and if the PC still says up 2 s later it
// flashes again. Then it stands still. A device that may not run buttons, or a PC that is away, never flashes.
import { h, setText, drawIcon, press } from '../look/core.js';
import { timerView, formatLeft, shortLeft, createRinging, upWords } from './timer-model.js';

const TICK_MS = 1000;

/**
 * `onTap(macroId, state)` opens the list, or ends the ringing when the state is 'up'. `onUp(macroId)` is told when a timer
 * that runs turns up on a page in view (the phone vibrates). Returns { el, paint(input), halt() }; `paint` takes
 * { macroId, name, entry, receivedAt, nowAt, online, canRun, seen } (`nowAt` is this device's performance.now()).
 * `ringing` is the page's registry (timer-model.js createRinging), shared with the row and the side column; a tile made
 * without one keeps its own.
 */
export function createTimerTile({ onTap = () => {}, onUp = () => {}, perf = () => performance.now(), ringing = null } = {}) {
  const own = ringing === null;
  const ring = ringing ?? createRinging({ now: perf, changed: () => render() });
  const ic = h('span', { class: 'ic', 'aria-hidden': 'true' });
  const arrow = h('span', { class: 'arrow', 'aria-hidden': 'true' });
  const word = h('span', { class: 'word' });
  const time = h('b', { class: 'tv num' });
  const name = h('span', { class: 'tn' });
  const face = h('button', { type: 'button', class: 'face' }, ic, arrow, h('span', { class: 'mid' }, word, time, name));
  const el = h('div', { class: 'key own tmr', 'data-state': 'rest', role: 'group' }, face);
  let input = { macroId: '', name: '', entry: null, receivedAt: 0, online: true, canRun: true, seen: false };
  let state = 'rest';
  let ticker = null;
  drawIcon(arrow, 'caret-down');
  // a tap on a timer that is up ends its ringing at once (the registry), then asks the PC to stop
  press(face, { tap: () => {
    if (!input.canRun) return;
    if (state === 'up') { ring.stop(input.macroId); onTap(input.macroId, 'up'); } else onTap(input.macroId, state);
  } });

  function render() {
    const view = timerView(input.entry, { receivedAt: input.receivedAt, nowAt: perf() });
    const was = state;
    state = view.state;
    ring.seen(input.macroId, state === 'up');
    const ringing = state === 'up' && ring.leftMs(input.macroId, perf()) > 0;
    const flashing = ringing && input.online && input.canRun;   // a device without the right, or a PC that is away, only shows
    el.dataset.state = state;
    el.style.setProperty('--gone', `${view.gone}%`);
    el.classList.toggle('offline', !input.online);
    el.classList.toggle('ring', flashing);
    face.setAttribute('aria-disabled', String(!input.online));   // the PC is away: nothing can be pressed
    el.classList.toggle('shows', !input.canRun);   // a device without the right to run only shows
    const named = Boolean(view.name);
    el.classList.toggle('named', named);
    el.classList.toggle('hours', state === 'run' && view.leftMs >= 3_600_000);   // h:mm:ss is wider: a smaller time in a small tile
    drawIcon(ic, flashing ? 'bell-ringing' : 'timer');
    let label;
    if (state === 'rest') {
      setText(word, 'Set timer');
      setText(time, '');
      setText(name, '');
      label = 'Set timer';
    } else if (state === 'run') {
      setText(word, '');
      setText(time, formatLeft(view.leftMs));
      // an hour or more: h:mm:ss is cut on a small tile (320 wide), so the short form "1 h 2" takes its place when it is
      if (view.leftMs >= 3_600_000 && time.scrollWidth > time.clientWidth + 1) setText(time, shortLeft(view.leftMs));
      setText(name, view.name);
      label = [view.name || 'Timer', `${formatLeft(view.leftMs)} left`].join(', ');
    } else {
      setText(word, '');
      // a narrow tile (under 80px) says "Time up" for a name's line, and "Tap to stop" may take two lines there
      const words = upWords({ name: view.name, flashing, narrow: el.clientWidth > 0 && el.clientWidth < 80 });
      setText(time, words.big);
      setText(name, words.small);
      label = words.label;
    }
    face.setAttribute('aria-label', label);
    if (was === 'run' && state === 'up' && input.seen && input.online) onUp(input.macroId);
    // one tick a second while the time counts, and none otherwise
    const counting = state === 'run' && input.seen && input.online && !(globalThis.document?.hidden);
    if (counting && ticker === null) ticker = setInterval(render, TICK_MS);
    else if (!counting && ticker !== null) { clearInterval(ticker); ticker = null; }
  }

  return {
    el,
    /** Paints the tile from the PC's list; `seen` says the page is in view. Counts from here on its own. */
    paint(next) {
      input = { ...input, ...next };
      render();
    },
    /** Ends the ticking and the ringing (the tile is left or made again). */
    halt() {
      if (ticker !== null) { clearInterval(ticker); ticker = null; }
      if (own) ring.halt();
      el.classList.remove('ring');
    },
  };
}
