// The row at the top of a phone's Deck: one line of cells that scrolls sideways with the finger and snaps to its cells, with
// no bar. The cells are the readings (Processor, Graphics, Memory, Battery, Claude, OpenCode Go, Antigravity), the AI chat
// that is most urgent, a running timer and the alerts, which come first when one waits; Edit is at the end. What shows and in
// which order is in deck/row-model.js; the sheet to change it is deck/row-edit.js. A swipe on the row is the row's own: it
// never turns the Deck. Tested by the model and the pictures (docs/features/alerts-and-timer.md).
import { h, setText, button, press } from '../look/core.js';
import { readingsOf, gauge } from './model.js';
import { batteryOf, limitsOf } from '../pc/model.js';
import { programOf } from './chats-model.js';
import { alertKey } from './alert-key.js';
import { alertsSplit } from './alert-words.js';
import { openAlertsSheet, tapAlert } from './alerts-sheet.js';
import { openTimerSheet } from './timer-sheet.js';
import { timerView, formatLeft, createRinging, ringingOf } from './timer-model.js';
import { ringKey } from './ring-key.js';
import { rowOrderOf, parseRow, rowCells, ROW_KEY, CELL_NAMES, providerCellName, RECENT_TOUCH_MS, waitingKeys, freshOf, startStep, atStartOf } from './row-model.js';
import { openRowEdit } from './row-edit.js';
import { browserStorage } from '../core/persist.js';

const CELL_WIDTH = 84;             // a cell of the row is 84px wide (client.css, .qrow > *)
const READING = { processor: 'Processor', graphics: 'Graphics', memory: 'Memory', claude: 'Claude' };

/**
 * `root` holds the sheets; `store` has getState, clearAlerts, and the timers; `kept` the PC's last readings; `onPc()` leads to the
 * PC page. `paint(s, { pages, views, online })` shows the row: `pages` the pages the PC allows, `views` the AI chats (chatViews),
 * and `s` the store state. `ringing` is the page's registry (timer-model.js): a timer that rings shows its key first.
 * Returns { el, paint, nextMs() } where nextMs is how soon the row wants a paint (a timer counts).
 */
export function createRow({ root, store, kept, storage = browserStorage(), onPc = () => {}, ringing = createRinging() }) {
  let order = rowOrderOf(parseRow(readStored(storage)));
  const el = h('div', { class: 'qrow', role: 'group', 'aria-label': 'Readings, alerts, AI chats and timers' });
  const cells = new Map();          // cell id -> its element, made once
  const edit = button({ label: 'Edit', cls: 'rowedit', tap: () => openRowEdit({ root, storage, store, kept, order: () => order, change: (next) => { order = next; paintNow(); } }) });
  let touchedAt = 0;
  let waiting = new Set();          // the waiting alerts the row showed last (row-model.waitingKeys)
  let returnPending = false;        // a return to the start that waits for the finger to leave the row
  let last = null;                  // what the row was painted with, for the start rule
  let nextAt = null;
  // a finger on the row: down now, or lifted less than RECENT_TOUCH_MS ago; a new waiting alert does not move the row then
  let fingers = 0;
  const down = () => { fingers += 1; touchedAt = Date.now(); };
  const up = () => { fingers = Math.max(0, fingers - 1); touchedAt = Date.now(); };
  el.addEventListener('pointerdown', down, { passive: true });
  el.addEventListener('touchstart', down, { passive: true });
  el.addEventListener('pointerup', up, { passive: true });
  el.addEventListener('pointercancel', up, { passive: true });
  el.addEventListener('touchend', up, { passive: true });
  el.addEventListener('touchcancel', up, { passive: true });
  el.addEventListener('wheel', () => { touchedAt = Date.now(); }, { passive: true });

  function readStored(s) {
    try { return s.getItem(ROW_KEY); } catch { return null; }
  }
  function paintNow() { if (last) paint(last.s, last.opts); }

  // one reading cell, made once for its id
  function readingCell(id) {
    if (!cells.has(id)) {
      const v = h('b', { class: 'v num' }), m = h('div', { class: 'meter' }, h('i'));
      cells.set(id, { el: h('div', { class: 'rd', 'data-cell': id }, h('span', { class: 'rl soft' }, CELL_NAMES[id]), v, m), v, m });
    }
    return cells.get(id);
  }
  function paintReading(id, r) {
    const c = readingCell(id);
    setText(c.v, r.text);
    c.el.dataset.ai = r.ai ? (id === 'claude' ? 'claude' : id) : '';
    c.el.classList.toggle('old', Boolean(r.old));
    c.m.style.setProperty('--v', r.percent / 100);
    const g = gauge(r.percent, r.ai);
    c.m.classList.toggle('warn', g === 'warn');
    c.m.classList.toggle('bad', g === 'bad');
    return c.el;
  }

  // the AI chats: the most urgent one that is not already the waiting alert, with its program and its state on two lines,
  // and "+N" for the rest (which leads to the PC page)
  function chatCell(views) {
    if (!cells.has('chats')) {
      const more = button({ label: '+0', cls: 'chatmore', tap: () => onPc() });
      cells.set('chats', { el: h('div', { class: 'rchat', 'data-cell': 'chats' }), more, keys: new Map() });
    }
    const c = cells.get('chats');
    const [lead, ...rest] = views;
    setText(c.more.querySelector('.lb'), `+${rest.length}`);
    c.more.hidden = rest.length === 0;
    const kids = [];
    if (lead) kids.push(chatKey(c, lead), c.more);
    c.el.replaceChildren(...kids);
    for (const id of [...c.keys.keys()]) if (!views.some((v) => v.id === id)) c.keys.delete(id);
    return c.el;
  }
  // one chat's key: the program in its colour, and the state word under it; a tap leads to the PC page
  function chatKey(c, v) {
    let key = c.keys.get(v.id);
    if (!key) {
      const who = h('span', { class: 'rc-who' }), word = h('span', { class: 'rc-state' });
      key = press(h('button', { type: 'button', class: 'rchatkey' }, who, word), { tap: () => onPc() });
      key.who = who; key.word = word;
      c.keys.set(v.id, key);
    }
    setText(key.who, v.name);
    key.who.style.color = v.color;
    setText(key.word, v.word);
    key.classList.toggle('needs', v.state === 'needs');
    key.setAttribute('aria-label', `${v.name}, ${v.word}`);
    return key;
  }

  // the key of a ringing timer, first in the row: a tap ends its ringing and asks the PC to stop it (nothing else)
  function ringCell(first) {
    if (!cells.has('ring')) cells.set('ring', { el: h('div', { class: 'ralerts wide ringcell', 'data-cell': 'ring' }), sig: '' });
    const c = cells.get('ring');
    const sig = `${first.macroId} ${first.name}`;
    if (sig !== c.sig) {
      c.sig = sig;
      c.el.replaceChildren(ringKey(first, { onTap: (id) => { ringing.stop(id); store.stopTimer(id); } }));
    }
    return c.el;
  }

  function timerCell(s) {
    const running = (s.timers?.timers ?? []).filter((t) => t.state === 'TIMER_STATE_RUNNING' || t.state === 2);
    if (!cells.has('timer')) {
      const v = h('b', { class: 'v num' }), name = h('span', { class: 'rl soft' });
      cells.set('timer', { el: cellButton('rd rtimer', [name, v], () => tapTimer()), v, name });
    }
    const c = cells.get('timer');
    let best = null;
    for (const t of running) {
      const view = timerView(t, { receivedAt: s.timersAt ?? 0, nowAt: performance.now() });
      if (!best || view.leftMs < best.view.leftMs) best = { entry: t, view };
    }
    c.current = best?.entry.macroId ?? null;
    setText(c.name, best?.view.name || CELL_NAMES.timer);
    setText(c.v, best ? formatLeft(best.view.leftMs) : '');
    if (best) nextAt = nextAt === null ? 1000 : Math.min(nextAt, 1000);
    return c.el;
  }
  const tapTimer = () => {
    const c = cells.get('timer');
    if (c?.current && (store.getState().scopes ?? []).includes('SCOPE_MACROS_RUN')) openTimerSheet({ root, store, macroId: c.current });
  };

  // the alerts: the one that waits, wide. Its words are the whole line when the row holds it; else the same line tighter
  // (fitWaiting), else the short line. "+N" is at its right end, a button of its own. Else a small cell with the count.
  function alertCell(list, pcNow) {
    const { waiting } = alertsSplit(list);
    const others = list.length - (waiting.length ? 1 : 0);
    if (!cells.has('alerts')) cells.set('alerts', { el: h('div', { class: 'ralerts', 'data-cell': 'alerts' }), mode: 0, sig: '' });
    const c = cells.get('alerts');
    if (waiting.length) {
      const a = waiting[0];
      const sig = `${a.id} ${a.source} ${a.what} ${a.name} ${a.needsYou}`;
      if (sig !== c.sig) { c.sig = sig; c.mode = 0; }
      const open = (x) => tapAlert(x, { store, onPc });
      c.more ??= press(h('button', { type: 'button', class: 'almore' }), { tap: () => openAlertsSheet({ root, store, onPc }) });
      c.more.textContent = `+${others}`;
      c.more.hidden = !others;
      c.alert = a; c.open = open;
      c.el.className = 'ralerts wide';
      // the key is made again only when its words or its mode change: a press on it is not lost to a repaint
      if (!c.key || c.keyMode !== c.mode || c.keySig !== sig) { keyFor(c); c.keyMode = c.mode; c.keySig = sig; }
      if (c.el.children[0] !== c.key || c.el.children[1] !== c.more) c.el.replaceChildren(c.key, c.more);
    } else {
      c.sig = '';
      c.key = null;
      c.keySig = '';
      const words = `${list.length} alert${list.length === 1 ? '' : 's'}`;
      c.el.className = 'ralerts small';
      c.el.replaceChildren(cellButton('rd ralert-small', [h('span', { class: 'v num' }, words)], () => openAlertsSheet({ root, store, onPc })));
    }
    return c.el;
  }
  // the key of the waiting alert for the cell's mode: 0 the whole line, 1 the same tighter, 2 the short line, 3 the short line tighter
  function keyFor(c) {
    const key = alertKey(c.alert, { time: false, short: c.mode >= 2, onTap: c.open });
    key.classList.toggle('tight', c.mode === 1 || c.mode === 3);
    if (c.key && c.el.contains(c.key)) c.key.replaceWith(key);
    c.key = key;
  }
  // the words that do not fit their key are tried tighter, then short; measured once the row is on the screen
  function fitWaiting() {
    const c = cells.get('alerts');
    if (!c?.key || !c.key.isConnected) return;
    for (let i = 0; i < 3 && c.mode < 3 && !wordsFit(c.key); i++) { c.mode += 1; keyFor(c); }
  }
  function wordsFit(key) {
    const words = key.querySelector('.x');
    const range = document.createRange();
    range.selectNodeContents(words);
    return range.getBoundingClientRect().width <= words.getBoundingClientRect().width + 1;
  }

  /** Paints the row. */
  function paint(s, opts) {
    last = { s, opts };
    nextAt = null;
    const { pages = [], views = [], online = true, pcNow = Date.now() } = opts;
    // a row that stood at its start keeps standing there: the browser's own anchoring is off (client.css), and this is the rest
    const atStart = atStartOf(el.scrollLeft, CELL_WIDTH);
    const system = pages.includes('system'), usage = pages.includes('usage');
    const alerts = s.alerts?.alerts ?? [];
    const readings = new Map(readingsOf(kept.system, kept.usage, pages, { pcNow }).map((r) => [r.label, r]));
    const battery = system ? batteryOf(kept.system) : null;
    const providers = usage ? limitsOf(kept.usage, pcNow).map((p) => ({ id: p.id, name: p.name, row: p.rows[0] })) : [];
    const timers = (s.timers?.timers ?? []).some((t) => t.state === 'TIMER_STATE_RUNNING' || t.state === 2);
    // the timers that ring on this device now: their keys wait like an alert (the return to the start), and they go first
    const ringList = ringingOf(s.timers?.timers, ringing, {
      canRun: (s.scopes ?? []).includes('SCOPE_MACROS_RUN'), online, receivedAt: s.timersAt ?? 0, nowAt: performance.now(),
    });
    // the chat that stands as the waiting alert is shown there, not again here
    const waitingChat = alertsSplit(alerts).waiting[0];
    const chatsLeft = waitingChat ? dropWaitingChat(views, waitingChat) : views;
    const facts = {
      system, usage, laptop: Boolean(battery), providers: providers.map((p) => p.id),
      alerts: alerts.length > 0, chats: chatsLeft.length > 0, timerRunning: timers, ringing: ringList.length > 0,
    };
    const made = [];
    for (const id of rowCells(order, facts)) {
      if (id === 'ring') made.push(ringCell(ringList[0]));
      else if (id === 'alerts') made.push(alertCell(alerts, pcNow));
      else if (id === 'chats') made.push(chatCell(chatsLeft));
      else if (id === 'timer') made.push(timerCell(s));
      else if (id === 'battery') made.push(batteryCell(battery));
      else if (id === 'claude' || id === 'opencode' || id === 'antigravity') made.push(providerCell(id, providers, pcNow));
      else if (readingOf(id, readings)) made.push(paintReading(id, readingOf(id, readings)));
    }
    made.push(edit);
    if (!sameNodes(el.children, made)) el.replaceChildren(...made);
    fitWaiting();
    // a new waiting alert brings the row back to its start; a finger on the row lately puts it off
    const keys = waitingKeys(alerts);
    for (const r of ringList) keys.add(`ring:${r.macroId}`);
    const fresh = freshOf(waiting, keys);
    waiting = keys;
    const step = startStep({ fresh, pending: returnPending, waiting: keys.size > 0, fingers, sinceTouchMs: Date.now() - touchedAt });
    returnPending = step.pending;
    if (step.waitMs !== null) nextAt = nextAt === null ? step.waitMs : Math.min(nextAt, step.waitMs);
    // a return that is put off keeps the row unsnapped, so that the browser does not move it to a cell meanwhile (client.css, .still)
    el.classList.toggle('still', step.pending);
    if (step.goStart || atStart) el.scrollLeft = 0;
  }
  function readingOf(id, readings) {
    return id === 'processor' || id === 'graphics' || id === 'memory' || id === 'claude' ? readings.get(READING[id]) : null;
  }
  function batteryCell(b) {
    if (!cells.has('battery')) {
      const v = h('b', { class: 'v num' }), m = h('div', { class: 'meter' }, h('i'));
      cells.set('battery', { el: h('div', { class: 'rd', 'data-cell': 'battery' }, h('span', { class: 'rl soft' }, CELL_NAMES.battery), v, m), v, m });
    }
    const c = cells.get('battery');
    setText(c.v, `${b.percent}%`);
    c.m.style.setProperty('--v', b.percent / 100);
    c.m.classList.toggle('bad', b.low);
    return c.el;
  }
  function providerCell(id, providers, pcNow) {
    const p = providers.find((x) => x.id === id);
    const key = `limit-${id}`;
    if (!cells.has(key)) {
      const v = h('b', { class: 'v num' }), m = h('div', { class: 'meter' }, h('i'));
      cells.set(key, { el: h('div', { class: 'rd', 'data-cell': id, 'data-ai': id }, h('span', { class: 'rl soft' }, CELL_NAMES[id]), v, m), v, m, label: null });
    }
    const c = cells.get(key);
    const named = providerCellName(id, p?.row);
    if (c.label !== named) { c.label = named; setText(c.el.querySelector('.rl'), named); }
    const pct = p?.row?.started ? 0 : Math.round(p?.row?.percent ?? 0);
    setText(c.v, p?.row ? (p.row.started ? '–' : `${pct}%`) : '–');
    c.m.style.setProperty('--v', pct / 100);
    c.m.classList.toggle('bad', pct >= 90);
    return c.el;
  }

  return { el, paint, nextMs: () => nextAt, reorder: (next) => { order = next; paintNow(); } };
}

// the chats without the one the waiting alert stands for: the first asking chat of the alert's program
function dropWaitingChat(views, alert) {
  const who = programOf(alert.source).name;
  const at = views.findIndex((v) => v.state === 'needs' && v.name === who);
  return at < 0 ? views : views.filter((_, i) => i !== at);
}

function sameNodes(list, nodes) {
  return list.length === nodes.length && nodes.every((n, i) => list[i] === n);
}
// a cell that is pressed: a plain button in the row's cell box (the look of a reading, pressed with the same feel)
const cellButton = (cls, kids, tap) => press(h('button', { type: 'button', class: cls }, ...kids), { tap });
