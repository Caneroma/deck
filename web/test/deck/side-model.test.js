// The tablet's right side: which sections there are, their order and switches (kept on the device, `drawerdeck.side`), and
// which of them show now. Pure: no DOM. The column is in deck/side.js; its sheet is deck/side-edit.js.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { SIDE_CELLS, SIDE_KEY, sideDefault, sideOrderOf, sideShown, sideMove, sideSetOn } from '../../public/js/deck/side-model.js';

const ids = (order) => order.map((c) => c.id);
const on = (order) => order.filter((c) => c.on).map((c) => c.id);
const FULL = { system: true, usage: true, alerts: true, chats: true, timerRunning: true };
const NONE = { system: false, usage: false, alerts: false, chats: false, timerRunning: false };

test('the default right side: Readings, Alerts, AI chats, AI limits, Timers; Timers is off', () => {
  assert.deepEqual(ids(sideDefault()), ['readings', 'alerts', 'chats', 'limits', 'timers']);
  assert.deepEqual(on(sideDefault()), ['readings', 'alerts', 'chats', 'limits']);
  assert.equal(SIDE_KEY, 'drawerdeck.side');
});

test('the stored order and switches are kept; unknown names and repeats are left out; every section is listed once', () => {
  const stored = JSON.parse(JSON.stringify([{ id: 'timers', on: true }, { id: 'nope', on: true }, { id: 'readings', on: false }, { id: 'timers', on: false }]));
  const order = sideOrderOf(stored);
  assert.deepEqual(ids(order).slice(0, 2), ['timers', 'readings']);
  assert.equal(order.find((c) => c.id === 'timers').on, true, 'the first entry of a repeat counts');
  assert.equal(order.find((c) => c.id === 'readings').on, false);
  assert.deepEqual(ids(order).sort(), [...SIDE_CELLS].sort());
  assert.deepEqual(ids(sideOrderOf(null)), SIDE_CELLS, 'nothing stored: the usual order');
});

test('moving a section swaps it with its neighbour, and the first one does not go up', () => {
  const d = sideDefault();
  assert.deepEqual(ids(sideMove(d, 'alerts', -1)).slice(0, 2), ['alerts', 'readings']);
  assert.deepEqual(ids(sideMove(d, 'readings', -1)), ids(d));
  assert.deepEqual(ids(sideMove(d, 'timers', 1)), ids(d), 'the last one does not go down');
});

test('a switch changes its own section only', () => {
  const off = sideSetOn(sideDefault(), 'alerts', false);
  assert.equal(off.find((c) => c.id === 'alerts').on, false);
  assert.deepEqual(ids(off), ids(sideDefault()));
});

test('a section shows when it is switched on, the PC lets the device see it, and there is something in it', () => {
  const all = sideDefault().map((c) => ({ ...c, on: true }));
  assert.deepEqual(sideShown(all, FULL), ['readings', 'alerts', 'chats', 'limits', 'timers']);
  assert.deepEqual(sideShown(all, { ...FULL, alerts: false, chats: false }), ['readings', 'limits', 'timers']);
  assert.deepEqual(sideShown(all, NONE), [], 'nothing the PC allows, nothing in it: no column');
  assert.deepEqual(sideShown(sideDefault(), FULL), ['readings', 'alerts', 'chats', 'limits'], 'Timers is off by default');
});

test('all switched off: no section shows, so there is no column', () => {
  const off = sideDefault().map((c) => ({ ...c, on: false }));
  assert.deepEqual(sideShown(off, FULL), []);
});
