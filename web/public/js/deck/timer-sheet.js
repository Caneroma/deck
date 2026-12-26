// The list of a timer tile: a sheet with the Name (at most 40 characters), the time large, six times and a minus and a plus
// (one minute each; held, they repeat), and Start. While it runs: the time left, Stop (coral) beside Start again. The PC
// starts, stops and counts; the sheet only sends what the person chose. Nothing is sent that the PC would refuse for a
// reason the sheet knows (the length is from 1 second to 24 hours, the name is cleaned as the PC cleans it).
import { h, setText, button, sheet } from '../look/core.js';
import { timerView, formatLeft, cleanName, stepLength, TIMER_LENGTHS_MS, NAME_MAX } from './timer-model.js';
import { requestErrorText } from '../core/messages.js';

const DEFAULT_MS = 600_000;   // the ten minutes that stand lit when nothing was set yet
const CLOCK_MS = 1000;
const REPEAT_AFTER_MS = 400;
const REPEAT_EVERY_MS = 120;
const LABELS = { 60_000: '1 min', 180_000: '3 min', 300_000: '5 min', 600_000: '10 min', 1_500_000: '25 min', 3_600_000: '1 hour' };

/** A button that repeats while it is held; `took()` says whether the last hold repeated (so its tap is not counted again). */
function holdRepeat(el, step) {
  let first = null, every = null, repeated = false;
  const stop = () => { clearTimeout(first); clearInterval(every); first = every = null; };
  el.addEventListener('pointerdown', () => {
    stop();
    repeated = false;
    first = setTimeout(() => { repeated = true; every = setInterval(step, REPEAT_EVERY_MS); }, REPEAT_AFTER_MS);
  });
  for (const type of ['pointerup', 'pointerleave', 'pointercancel']) el.addEventListener(type, stop);
  return { took: () => { const was = repeated; repeated = false; return was; } };
}

/**
 * Opens the list of the timer tile `macroId`. `store` has getState (timers, timersAt), setTimer, stopTimer; `now()` is this
 * device's performance.now(). Returns the sheet's close function.
 */
export function openTimerSheet({ root, store, macroId, now = () => performance.now() }) {
  const current = () => {
    const s = store.getState();
    return { entry: (s.timers?.timers ?? []).find((t) => t.macroId === macroId), receivedAt: s.timersAt ?? 0 };
  };
  const first = current();
  let len = first.entry?.lengthMs > 0 ? first.entry.lengthMs : DEFAULT_MS;
  let picked = false;           // a length was chosen here: the time shows it, not the time left
  let running = null;
  let close = () => {};
  let clock = null;

  const nm = h('input', { class: 'field', type: 'text', maxlength: String(NAME_MAX), placeholder: 'Tea', autocomplete: 'off', 'aria-label': 'Name of the timer', enterkeyhint: 'done' });
  nm.value = first.entry?.name ?? '';
  const big = h('p', { class: 'bigtime num' });
  const note = h('p', { class: 'note soft', role: 'status' });
  const actions = h('div', { class: 'acts' });

  const stepBy = (direction) => { len = stepLength(len, direction); picked = true; paint(); };
  const minusKey = button({ label: '\u2212', square: true, title: 'A minute less', tap: () => { if (!minusRep.took()) stepBy(-1); } });
  const plusKey = button({ label: '+', square: true, title: 'A minute more', tap: () => { if (!plusRep.took()) stepBy(1); } });
  const minusRep = holdRepeat(minusKey, () => stepBy(-1));
  const plusRep = holdRepeat(plusKey, () => stepBy(1));
  const choices = TIMER_LENGTHS_MS.map((ms) => button({ label: LABELS[ms], tap: () => { len = ms; picked = true; paint(); } }));

  async function send(result) {
    if (result.ok) close();
    else setText(note, requestErrorText(result.code));
  }
  const start = () => store.setTimer(macroId, cleanName(nm.value), len).then(send);
  const stop = () => store.stopTimer(macroId).then(send);
  const startAgain = button({ label: 'Start again', color: 'green', lit: true, tap: start });
  const stopIt = button({ label: 'Stop', color: 'coral', tap: stop });
  const startIt = button({ label: 'Start', color: 'green', lit: true, tap: start });

  function paint() {
    const cur = current();
    const view = timerView(cur.entry, { receivedAt: cur.receivedAt, nowAt: now() });
    const counting = view.state !== 'rest';
    setText(big, formatLeft(counting && !picked ? view.leftMs : len));
    choices.forEach((el, i) => el.classList.toggle('lit', TIMER_LENGTHS_MS[i] === len));
    if (counting !== running) {
      running = counting;
      actions.replaceChildren(...(counting ? [stopIt, startAgain] : [startIt]));
      actions.classList.toggle('two', counting);
    }
  }

  const body = h('div', { class: 'alsheet tmsheet' },
    h('h2', {}, 'Timer'),
    h('div', { class: 'nmgrp' }, h('h3', {}, 'Name'), h('div', { class: 'well nmwell' }, nm)),
    h('div', { class: 'timerow' }, minusKey, big, plusKey),
    h('div', { class: 'times' }, choices),
    note,
    actions);
  // the keyboard of a phone covers the bottom of the screen: while the name is typed the sheet rises above it, so Start stays in view
  const vv = globalThis.visualViewport;
  const sheetEl = () => body.closest('.sheet');
  const lift = () => {
    const keyboard = vv ? Math.max(0, globalThis.innerHeight - vv.height - vv.offsetTop) : 0;
    sheetEl()?.style.setProperty('--kb', `${Math.round(keyboard)}px`);
  };
  const unlift = () => sheetEl()?.style.removeProperty('--kb');
  nm.addEventListener('focus', lift);
  nm.addEventListener('blur', unlift);
  vv?.addEventListener('resize', lift);
  close = sheet(root, 'Timer', body, {
    onClose: () => {
      clearInterval(clock);
      clock = null;
      vv?.removeEventListener('resize', lift);
    },
  });
  paint();
  clock = setInterval(paint, CLOCK_MS);
  return close;
}
