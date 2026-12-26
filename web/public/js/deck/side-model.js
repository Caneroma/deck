// The tablet's right side: the sections the column can show, their usual order, the switches and the order the device keeps
// (`drawerdeck.side`), and which sections show now. Pure: no DOM. The column is in deck/side.js and its sheet in
// deck/side-edit.js. Tested in web/test/deck/side-model.test.js.
import { mergeOrder, moveIn, setOnIn } from './order-model.js';

export const SIDE_KEY = 'drawerdeck.side';
export const SIDE_CELLS = Object.freeze(['readings', 'alerts', 'chats', 'limits', 'timers']);
export const SIDE_NAMES = Object.freeze({ readings: 'Readings', alerts: 'Alerts', limits: 'AI limits', chats: 'AI chats', timers: 'Timers' });
const ON_BY_DEFAULT = new Set(['readings', 'alerts', 'limits', 'chats']);

/** The sections in the usual order, with the default switches. */
export function sideDefault() {
  return SIDE_CELLS.map((id) => ({ id, on: ON_BY_DEFAULT.has(id) }));
}

/** The order to show: the stored one (parsed), with the usual order and defaults for the rest. */
export function sideOrderOf(stored) {
  return mergeOrder(stored, SIDE_CELLS, ON_BY_DEFAULT, null);
}

export const sideMove = (order, id, step) => moveIn(order, id, step, null);
export const sideSetOn = (order, id, on) => setOnIn(order, id, on);

/** The sections that show now, in order: switched on, the PC lets the device see them, and there is something in them.
 *  `facts`: system (the readings), usage (the AI limits), alerts (any), chats (any), timerRunning. */
export function sideShown(order, facts) {
  const ok = {
    readings: facts.system,
    alerts: facts.alerts,
    limits: facts.usage,
    chats: facts.chats,
    timers: facts.timerRunning,
  };
  return order.filter((c) => c.on && ok[c.id]).map((c) => c.id);
}

/** The switched-on sections in order, whether they have anything now (the Edit sheet and Settings read this). */
export function sideOn(order) {
  return order.filter((c) => c.on);
}
