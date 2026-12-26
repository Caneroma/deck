// The row at the top of a phone: the cells it can hold, their order and switches (kept on this device, `drawerdeck.row`),
// and which of them show now. Alerts always stands first: it can be switched off, not moved. Pure: no DOM. The row is in
// deck/row.js and its sheet in deck/row-edit.js. Tested in web/test/deck/row-model.test.js.
import { parseOrder, mergeOrder, moveIn, setOnIn } from './order-model.js';

// a finger on the row or the column this recently: it stays where the finger left it, and a new waiting thing waits for it
export const RECENT_TOUCH_MS = 5000;

export const ROW_KEY = 'drawerdeck.row';
// the usual order; a cell new to a stored row goes to its place in this list
export const CELLS = Object.freeze(['alerts', 'processor', 'graphics', 'memory', 'battery', 'claude', 'opencode', 'antigravity', 'chats', 'timer']);
export const CELL_NAMES = Object.freeze({
  alerts: 'Alerts', processor: 'Processor', graphics: 'Graphics', memory: 'Memory', battery: 'Battery',
  claude: 'Claude', opencode: 'OpenCode Go', antigravity: 'Antigravity', chats: 'AI chats', timer: 'Timer',
});
const ON_BY_DEFAULT = new Set(['alerts', 'processor', 'graphics', 'memory', 'claude', 'chats']);
const FIRST = 'alerts';

// the period of the limit a provider cell shows, as a short word: "5 h", "week", "month"; any other stays as the PC names it
const SHORT_PERIOD = Object.freeze({ '5 hours': '5 h', 'This week': 'week', 'This month': 'month' });

/** The name of a provider's cell in the row: its name and the limit it shows ("Claude 5 h"); its name alone with no numbers. */
export function providerCellName(id, row) {
  const name = CELL_NAMES[id];
  if (!row?.period) return name;
  return `${name} ${SHORT_PERIOD[row.period] ?? row.period}`;
}

/** The default row: every cell in the usual order, with the default switches. */
export function rowDefault() {
  return CELLS.map((id) => ({ id, on: ON_BY_DEFAULT.has(id) }));
}

/** The row as the device stored it (parsed), or null when the text is not one. */
export const parseRow = parseOrder;

/** The row to show: the stored order and switches, with unknown names and repeats left out, Alerts first, and a cell that is
 *  new to the list put after the one before it in the usual order (its default switch). */
export function rowOrderOf(stored) {
  return mergeOrder(stored, CELLS, ON_BY_DEFAULT, FIRST);
}

/** The row with one cell moved by `step` (-1 up, 1 down). Alerts does not move, and nothing goes in front of it. */
export function moveCell(order, id, step) {
  return moveIn(order, id, step, FIRST);
}

/** The row with one cell switched on or off. */
export function setCellOn(order, id, on) {
  return setOnIn(order, id, on);
}

/** Whether a cell can show now: its news is there. `facts`: system and usage (the PC lets the device see them), laptop,
 *  providers (ids of the AI limits the PC has), alerts (any), chats (any), timerRunning. */
function availableNow(id, f) {
  switch (id) {
    case 'alerts': return f.alerts;
    case 'processor': case 'graphics': case 'memory': return f.system;
    case 'battery': return f.laptop && f.system;
    case 'claude': return f.usage;
    case 'opencode': return f.usage && f.providers.includes('opencode');
    case 'antigravity': return f.usage && f.providers.includes('antigravity');
    case 'chats': return f.chats;
    case 'timer': return f.timerRunning;
    default: return false;
  }
}

/** The ids of the cells that show now, in the row's order. A ringing timer (facts.ringing) stands first of all, whatever its
 *  switch says: it makes a sound, so it is not left out of the row. */
export function rowCells(order, facts) {
  const head = facts.ringing ? ['ring'] : [];
  return [...head, ...order.filter((c) => c.on && availableNow(c.id, facts)).map((c) => c.id)];
}

/** The cells the Edit sheet lists: those the PC could show on this device. Battery only on a laptop; OpenCode and
 *  Antigravity only when the PC has their limits. The rest are always listed. */
export function listedCells(order, facts) {
  return order.filter((c) => {
    if (c.id === 'battery') return facts.laptop;
    if (c.id === 'opencode') return facts.providers.includes('opencode');
    if (c.id === 'antigravity') return facts.providers.includes('antigravity');
    return true;
  });
}

// ---- the start of the row when a new waiting thing comes ----

/** The keys of what waits now: each PC alert that needs the person ("alert:<id>"), and each ringing timer ("ring:<id>"). */
export function waitingKeys(alerts) {
  const keys = new Set();
  for (const a of alerts ?? []) if (a.needsYou) keys.add(`alert:${a.id}`);
  return keys;
}

/** Whether a waiting thing is new: a key that was not waiting before. */
export function freshOf(before, after) {
  for (const key of after) if (!before.has(key)) return true;
  return false;
}

/**
 * What the row (or the column) does about its start. `fresh`: a new waiting thing came. `pending`: a return that was put off
 * before. `waiting`: something still waits. The return is put off, not dropped, while a finger is on it or the last touch is
 * less than RECENT_TOUCH_MS ago; then `waitMs` is when to look again. Returns { goStart, pending, waitMs }.
 */
export function startStep({ fresh, pending, waiting, fingers, sinceTouchMs, recentMs = RECENT_TOUCH_MS }) {
  if (!waiting || !(fresh || pending)) return { goStart: false, pending: false, waitMs: null };
  if (fingers === 0 && sinceTouchMs > recentMs) return { goStart: true, pending: false, waitMs: null };
  const waitMs = fingers > 0 ? recentMs : recentMs - sinceTouchMs;
  return { goStart: false, pending: true, waitMs };
}

/** Whether a row that scrolled by `scrollLeft` stood at its start: less than half a cell. */
export function atStartOf(scrollLeft, cellWidth) {
  return scrollLeft < cellWidth / 2;
}
