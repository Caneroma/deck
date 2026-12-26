// The tablet Deck's right side: the sections the person chose, in their order (deck/side-model.js): the PC's readings two by
// two, the alerts (the newest three, and "+N more" for all), the AI limits, the AI chats and the running timers. Each section
// is shown only when it is switched on, the PC lets the device see it and there is something in it. The column scrolls inside
// its own room and Edit stays in sight below. CSS hides the column everywhere but on a tablet.
import { h, setText, button, press } from '../look/core.js';
import { createReadings, paintLimit } from '../pc/parts.js';
import { limitsOf, limitLines, limitRowWords, untilNextMinute, aiService } from '../pc/model.js';
import { sideRowsOf } from './chats-model.js';
import { createChatKeys } from './chats.js';
import { alertKey } from './alert-key.js';
import { waitingKeys, freshOf, startStep } from './row-model.js';
import { alertsSplit } from './alert-words.js';
import { tapAlert, openAlertsSheet } from './alerts-sheet.js';
import { timerView, formatLeft, createRinging } from './timer-model.js';
import { ringKey } from './ring-key.js';
import { openTimerSheet } from './timer-sheet.js';
import { sideOrderOf, sideShown } from './side-model.js';
import { openSideEdit, storedSide, SIDE_EVENT } from './side-edit.js';
import { browserStorage } from '../core/persist.js';

const ALERTS_SHOWN = 3;      // the newest three; the rest is "+N more"

/**
 * `kept` holds the last news the PC sent (deck/kept.js); `store` the app store (alerts, timers, scopes); `onPc()` leads to the
 * PC page. `paint({ system, usage, pcNow, online, chatList, alerts, timers, receivedAt, nowAt })` shows the column: `timers`
 * are the running ones (the PC's Timer entries), counted from `receivedAt` and `nowAt` (timer-model.js). Returns { el, paint,
 * reorder, nextMs }: paint returns the sections shown, nextMs is how soon a timer's line changes.
 */
export function createSide({ root, kept, store, onPc = () => {}, storage = browserStorage(), ringing = createRinging() }) {
  let order = storedSide(storage);
  const readings = createReadings();
  const chatKeys = createChatKeys({ tap: () => onPc() });

  // the alerts: the newest three as keys; "+N more" opens them all
  const alertList = h('div', { class: 'alslist' });
  const alertMore = press(h('button', { type: 'button', class: 'almore' }), { tap: () => openAlertsSheet({ root, store, onPc }) });
  const alertsBox = h('div', { class: 'well als' }, h('div', { class: 'hd' }, h('h3', {}, 'Alerts'), alertMore), alertList);

  // the AI limits: one box with a line per limit; a line that is out of date is grey
  const lh = h('h3', {}, 'AI limits');
  const lim = h('div', { class: 'well lim' }, lh);
  let limSig = '', lines = [];

  // the AI chats: up to three, or two and "N more" that leads to the PC page
  const head = h('h3', {}, 'AI chats');
  const chatList = h('div', { class: 'chatlist' });
  const more = button({ label: '+0', cls: 'chatmore', tap: () => onPc() });
  const chatBox = h('div', { class: 'well chatbox', hidden: true }, head, chatList);

  // the running timers: a line each, with its name and the time left; a tap opens the timer's list
  const tmHead = h('h3', {}, 'Timers');
  const tmList = h('div', { class: 'tmlines' });
  const tmBox = h('div', { class: 'well tmbox', hidden: true }, tmHead, tmList);
  const tmLines = new Map();     // macro id -> its line, made once

  // the timer that rings now, first of the column (it makes a sound, so it shows whatever the sections say)
  const ringBox = h('div', { class: 'ringlist', hidden: true });
  let ringSig = '';
  const sections = { readings: readings.el, alerts: alertsBox, limits: lim, chats: chatBox, timers: tmBox };
  const sidelist = h('div', { class: 'sidelist' });
  const edit = button({ label: 'Edit', cls: 'sidebtn', tap: () => openSideEdit({ root, storage }) });
  const el = h('div', { class: 'side', hidden: true }, sidelist, edit);
  // a new waiting alert brings the alerts into view when the column is scrolled
  // away from them; a finger on the column lately puts it off (row-model.startStep), as the row does
  let waitingNow = new Set();
  let returnPending = false;
  let fingers = 0;
  let touchedAt = 0;
  let waitMs = null;
  const touchDown = () => { fingers += 1; touchedAt = Date.now(); };
  const touchUp = () => { fingers = Math.max(0, fingers - 1); touchedAt = Date.now(); };
  sidelist.addEventListener('pointerdown', touchDown, { passive: true });
  sidelist.addEventListener('touchstart', touchDown, { passive: true });
  sidelist.addEventListener('pointerup', touchUp, { passive: true });
  sidelist.addEventListener('pointercancel', touchUp, { passive: true });
  sidelist.addEventListener('touchend', touchUp, { passive: true });
  sidelist.addEventListener('touchcancel', touchUp, { passive: true });
  sidelist.addEventListener('wheel', () => { touchedAt = Date.now(); }, { passive: true });
  let lastArgs = null;
  let nextAt = null;
  let minuteWait = null;   // ms until the PC's clock shows a new minute, while a limit's time is shown

  function repaint() { if (lastArgs) paint(lastArgs); }
  // a change made here or in Settings: the column takes the device's order and switches at once
  globalThis.addEventListener?.(SIDE_EVENT, () => { order = storedSide(storage); repaint(); });

  // one line of a limit: the period at the left and the time at the right ("resets in 1 h 48 min", or "runs out Friday 16:00"),
  // then the meter with the used percent; the service's name stands over its first line (pc/model.js limitRowWords)
  function makeLine(line, first) {
    const head = first ? h('h4', { class: 'lhd' }, line.name) : null;
    if (line.used === undefined) {   // no numbers: why
      const note = h('p', { class: 'sl' });
      return { head, note, el: h('div', { class: 'lrow note' }, note) };
    }
    const pd = h('span', { class: 'pd' }), tm = h('span', { class: 'tm num' });
    const used = h('span', { class: 'num' }), meter = h('div', { class: 'meter' }, h('i'));
    const el = h('div', { class: 'lrow', 'data-ai': aiService(line.id) },
      h('div', { class: 'lline' }, pd, tm), h('div', { class: 'l2' }, meter, used));
    return { head, pd, tm, used, meter, el };
  }
  function paintLimits(pcNow, kept) {
    const list = limitLines(limitsOf(kept.usage, pcNow));
    const firsts = list.map((line, i) => i === 0 || list[i - 1].id !== line.id);
    // made again only when the lines or their words change; the box keeps its place while numbers move
    const sig = JSON.stringify(list.map((l, i) => [l.key, l.name, l.period, l.note, firsts[i]]));
    if (sig !== limSig) {
      limSig = sig;
      lines = list.map((line, i) => makeLine(line, firsts[i]));
      lim.replaceChildren(lh, ...lines.flatMap((l) => (l.head ? [l.head, l.el] : [l.el])));
    }
    list.forEach((line, i) => {
      const l = lines[i];
      if (l.note) return setText(l.note, line.note);
      const words = limitRowWords(line);
      l.el.classList.toggle('old', line.old);
      setText(l.pd, words.period);
      setText(l.tm, words.time);
      l.tm.classList.toggle('ahead', Boolean(line.runs) && !line.old);
      setText(l.used, line.used);
      paintLimit(l.meter, line.percent, line.old);
    });
    // the times step once a minute, on the PC's clock
    minuteWait = list.some((line) => line.until && !line.old) ? untilNextMinute(pcNow) : null;
  }

  function paintAlerts(alerts, pcNow) {
    const { waiting, others } = alertsSplit(alerts);
    const first = [...waiting, ...others].slice(0, ALERTS_SHOWN);
    alertList.replaceChildren(...first.map((a) => alertKey(a, { pcNow, onTap: (x) => tapAlert(x, { store, onPc }) })));
    const rest = alerts.length - first.length;
    alertMore.hidden = rest <= 0;
    setText(alertMore, `+${rest} more`);
    alertMore.setAttribute('aria-label', `${rest} more alerts, show all`);
  }

  function paintTimers(timers, receivedAt, nowAt) {
    const can = (store.getState().scopes ?? []).includes('SCOPE_MACROS_RUN');
    const seen = new Set();
    nextAt = null;
    for (const entry of timers) {
      const view = timerView(entry, { receivedAt, nowAt });
      seen.add(entry.macroId);
      if (!tmLines.has(entry.macroId)) {
        const time = h('span', { class: 'num tmtime' }), name = h('span', { class: 't14' });
        tmLines.set(entry.macroId, { el: press(h('button', { type: 'button', class: 'tmline' }, name, time), { tap: () => { if (can) openTimerSheet({ root, store, macroId: entry.macroId }); } }), name, time, macroId: entry.macroId });
      }
      const line = tmLines.get(entry.macroId);
      line.macroId = entry.macroId;
      setText(line.name, view.name || 'Timer');
      setText(line.time, formatLeft(view.leftMs));
      nextAt = nextAt === null ? 1000 : Math.min(nextAt, 1000);
    }
    for (const id of [...tmLines.keys()]) if (!seen.has(id)) tmLines.delete(id);
    tmList.replaceChildren(...timers.map((t) => tmLines.get(t.macroId).el));
  }

  // the chats: up to three, or two and the count that leads to the PC page
  function paintChats(views, online) {
    chatBox.hidden = views.length === 0;
    if (views.length === 0) { chatKeys.arrange(chatList, []); return; }
    const { keys, rest } = sideRowsOf(views);
    setText(more.querySelector('.lb'), `${rest} more`);
    more.setAttribute('aria-label', `${rest} more AI ${rest === 1 ? 'chat' : 'chats'}, show all on the PC`);
    more.setAttribute('aria-disabled', String(!online));
    chatKeys.arrange(chatList, [...keys.map((v) => chatKeys.keyOf(v)), ...(rest ? [more] : [])]);
    chatKeys.prune(new Set(views.map((v) => v.id)));
  }

  /** Shows the sections the device chose and the PC lets it see; returns their ids in order. */
  function paintRing(list) {
    ringBox.hidden = list.length === 0;
    if (!list.length) { ringSig = ''; return; }
    const first = list[0], sig = `${first.macroId} ${first.name}`;
    if (sig !== ringSig) {
      ringSig = sig;
      ringBox.replaceChildren(ringKey(first, { onTap: (id) => { ringing.stop(id); store.stopTimer(id); } }));
    }
  }
  function paint(args) {
    const { system, usage, pcNow, online, chatList: views = [], alerts = [], timers = [], receivedAt = 0, nowAt = 0, ringList = [] } = args;
    lastArgs = args;
    const facts = { system, usage, alerts: alerts.length > 0, chats: views.length > 0, timerRunning: timers.length > 0 };
    const shown = sideShown(order, facts);
    // the sections in their order: each one is only hidden or shown
    const ordered = order.map((c) => sections[c.id]);
    if (!sameNodes(sidelist.children, [ringBox, ...ordered])) sidelist.replaceChildren(ringBox, ...ordered);
    paintRing(ringList);
    for (const [id, node] of Object.entries(sections)) node.hidden = !shown.includes(id);
    if (shown.includes('readings')) readings.paint(kept);
    if (shown.includes('alerts')) paintAlerts(alerts, pcNow);
    const keys = waitingKeys(alerts);
    for (const r of ringList) keys.add(`ring:${r.macroId}`);
    const fresh = freshOf(waitingNow, keys);
    waitingNow = keys;
    const step = startStep({ fresh, pending: returnPending, waiting: keys.size > 0, fingers, sinceTouchMs: Date.now() - touchedAt });
    returnPending = step.pending;
    waitMs = step.waitMs;
    if (step.goStart) intoView(ringList.length ? ringBox : alertsBox, sidelist);
    minuteWait = null;
    if (shown.includes('limits')) paintLimits(pcNow, kept);
    if (shown.includes('chats')) paintChats(views, online);
    if (shown.includes('timers')) paintTimers(timers, receivedAt, nowAt); else nextAt = null;
    el.hidden = shown.length === 0 && ringList.length === 0;
    el.classList.toggle('offline', !online);
    return ringList.length ? [...shown, 'ring'] : shown;   // the caller asks only whether anything shows
  }

  const nextOf = () => [nextAt, minuteWait, waitMs].filter((ms) => ms !== null);
  return { el, paint, nextMs: () => { const all = nextOf(); return all.length ? Math.min(...all) : null; } };
}

// scrolls the column so that the box is in its view (the box is not hidden here)
function intoView(box, column) {
  const b = box.getBoundingClientRect(), c = column.getBoundingClientRect();
  if (b.top < c.top) column.scrollTop += b.top - c.top;
  else if (b.bottom > c.bottom) column.scrollTop += b.bottom - c.bottom;
}

function sameNodes(list, nodes) {
  return list.length === nodes.length && nodes.every((n, i) => list[i] === n);
}
