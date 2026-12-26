// The row at the top of a phone: which cells there are, their order and switches (kept on the device), and which of them
// are shown now. Pure: no DOM. The row is in deck/row.js; the sheet to change it in deck/row-edit.js.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { CELLS, rowDefault, rowOrderOf, parseRow, moveCell, setCellOn, rowCells, listedCells, providerCellName, waitingKeys, freshOf, startStep, atStartOf } from '../../public/js/deck/row-model.js';

const ids = (order) => order.map((c) => c.id);
const on = (order) => order.filter((c) => c.on).map((c) => c.id);
const NONE = { system: true, usage: true, laptop: false, providers: [], alerts: false, chats: false, timerRunning: false };

test('the default row: as today (Processor, Graphics, Memory, Claude), plus Alerts and AI chats; Alerts first', () => {
  const d = rowDefault();
  assert.equal(d[0].id, 'alerts', 'Alerts stands first');
  assert.deepEqual(on(d), ['alerts', 'processor', 'graphics', 'memory', 'claude', 'chats']);
  assert.deepEqual(ids(d), CELLS, 'every cell is in the list, in the usual order');
});

test('a stored row keeps its order and switches; unknown names and repeats are ignored; a broken text gives the default', () => {
  const stored = parseRow(JSON.stringify([{ id: 'memory', on: true }, { id: 'nope', on: true }, { id: 'processor', on: false }, { id: 'memory', on: false }]));
  const order = rowOrderOf(stored);
  assert.equal(order[0].id, 'alerts', 'Alerts is put back first');
  assert.ok(ids(order).indexOf('memory') < ids(order).indexOf('processor'), 'the stored order is kept');
  assert.equal(order.find((c) => c.id === 'processor').on, false);
  assert.equal(order.find((c) => c.id === 'memory').on, true, 'the first entry of a repeat counts');
  assert.deepEqual(rowOrderOf(parseRow('{not json')), rowDefault());
  assert.deepEqual(rowOrderOf(parseRow(null)), rowDefault());
});

test('a cell that is new to the stored row appears at its usual place, switched as the default says', () => {
  const stored = [{ id: 'alerts', on: true }, { id: 'processor', on: true }, { id: 'graphics', on: true }, { id: 'memory', on: true }, { id: 'claude', on: true }, { id: 'chats', on: true }];
  const order = rowOrderOf(stored);
  assert.deepEqual(ids(order), CELLS, 'the new ones are put in the usual order');
  assert.equal(ids(order).indexOf('battery'), ids(order).indexOf('memory') + 1, 'after Memory, its usual neighbour');
  assert.equal(order.find((c) => c.id === 'battery').on, false, 'not switched on by default');
  assert.equal(order.find((c) => c.id === 'timer').on, false);
});

test('moving a cell swaps it with its neighbour; Alerts never moves, and no cell goes in front of it', () => {
  const d = rowDefault();
  const up = moveCell(d, 'memory', -1);
  assert.deepEqual(ids(up).slice(1, 4), ['processor', 'memory', 'graphics']);
  assert.equal(moveCell(d, 'processor', -1)[0].id, 'alerts', 'the first place stays Alerts');
  assert.deepEqual(ids(moveCell(d, 'alerts', 1)), ids(d), 'Alerts does not move');
  assert.deepEqual(ids(moveCell(d, 'timer', 1)), ids(d), 'the last one stays where it is');
});

test('a switch: Alerts can be switched off, nothing else changes', () => {
  const off = setCellOn(rowDefault(), 'alerts', false);
  assert.equal(off[0].on, false);
  assert.equal(off[0].id, 'alerts');
});

test('the cells shown: switched on and there now; Battery only with a battery, OpenCode and Antigravity only with them', () => {
  const laptop = { ...NONE, laptop: true, alerts: true, chats: true, providers: ['opencode'], timerRunning: true };
  const d = setCellOn(setCellOn(setCellOn(rowDefault(), 'battery', true), 'opencode', true), 'antigravity', true);
  assert.deepEqual(rowCells(d, laptop), ['alerts', 'processor', 'graphics', 'memory', 'battery', 'claude', 'opencode', 'chats']);
  assert.deepEqual(rowCells(d, { ...laptop, laptop: false, providers: [] }), ['alerts', 'processor', 'graphics', 'memory', 'claude', 'chats'], 'no battery, no OpenCode');
  assert.deepEqual(rowCells(rowDefault(), { ...NONE, alerts: false }), ['processor', 'graphics', 'memory', 'claude'], 'no alerts, no chats');
  assert.deepEqual(rowCells(setCellOn(rowDefault(), 'timer', true), { ...NONE, timerRunning: false }), ['processor', 'graphics', 'memory', 'claude'], 'the timer shows while one runs');
  assert.deepEqual(rowCells(d, { ...NONE, system: false, usage: false }), [], 'a page the PC does not allow shows no reading');
});

test('the Edit list: the cells there could be, Battery only on a laptop, the AI limits only when the PC has them', () => {
  assert.deepEqual(listedCells(rowDefault(), { ...NONE, providers: ['claude'] }).map((c) => c.id), ['alerts', 'processor', 'graphics', 'memory', 'claude', 'chats', 'timer']);
  assert.deepEqual(listedCells(rowDefault(), { ...NONE, laptop: true, providers: ['claude', 'opencode'] }).map((c) => c.id), ['alerts', 'processor', 'graphics', 'memory', 'battery', 'claude', 'opencode', 'chats', 'timer']);
});

test('a provider cell names the limit it shows: "Claude 5 h", "Claude week", "OpenCode Go month"; with no numbers its own name', () => {
  assert.equal(providerCellName('claude', { period: '5 hours' }), 'Claude 5 h');
  assert.equal(providerCellName('claude', { period: 'This week' }), 'Claude week');
  assert.equal(providerCellName('opencode', { period: 'This month' }), 'OpenCode Go month');
  assert.equal(providerCellName('antigravity', { period: 'Monthly, Gemini' }), 'Antigravity Monthly, Gemini', 'an unknown period stays as the PC names it');
  assert.equal(providerCellName('claude', undefined), 'Claude');
});

// ---- the start of the row when a new waiting thing comes (a PC alert, or an ask of its own) ----

const pcWait = (id) => ({ id, source: 'Claude Code', what: 'waits', name: 'Fix', needsYou: true, sinceMs: 1 });
const pcDone = (id) => ({ id, source: 'Button', what: 'done', name: 'Build', needsYou: false, sinceMs: 1 });

test('what waits: a PC alert that needs the person, and nothing else', () => {
  assert.deepEqual([...waitingKeys([pcWait(7), pcDone(2)])].sort(), ['alert:7']);
  assert.deepEqual([...waitingKeys(null)], []);
});

test('the same waiting things again are not new', () => {
  const same = waitingKeys([pcWait(7)]);
  assert.equal(freshOf(same, waitingKeys([pcWait(7)])), false);
  assert.equal(freshOf(new Set(), new Set()), false);
});

test('a new waiting thing with no finger on the row and five seconds since the last touch: the row goes to its start now', () => {
  assert.deepEqual(startStep({ fresh: true, pending: false, waiting: true, fingers: 0, sinceTouchMs: 6000 }), { goStart: true, pending: false, waitMs: null });
});

test('a finger on the row lately: the return is put off, not dropped, and the next look is when the five seconds are over', () => {
  assert.deepEqual(startStep({ fresh: true, pending: false, waiting: true, fingers: 0, sinceTouchMs: 2000 }), { goStart: false, pending: true, waitMs: 3000 });
  assert.deepEqual(startStep({ fresh: true, pending: false, waiting: true, fingers: 1, sinceTouchMs: 0 }), { goStart: false, pending: true, waitMs: 5000 });
});

test('a put-off return happens later, when the five seconds have passed with no finger down and an alert still waits', () => {
  const put = startStep({ fresh: true, pending: false, waiting: true, fingers: 0, sinceTouchMs: 2000 });
  assert.deepEqual(startStep({ fresh: false, pending: put.pending, waiting: true, fingers: 0, sinceTouchMs: 6000 }), { goStart: true, pending: false, waitMs: null });
});

test('a put-off return is dropped when nothing waits any more', () => {
  assert.deepEqual(startStep({ fresh: false, pending: true, waiting: false, fingers: 0, sinceTouchMs: 9000 }), { goStart: false, pending: false, waitMs: null });
});

test('nothing new and nothing put off: the row stays where it is', () => {
  assert.deepEqual(startStep({ fresh: false, pending: false, waiting: true, fingers: 0, sinceTouchMs: 9000 }), { goStart: false, pending: false, waitMs: null });
});

test('a row that stood at its start before a change stays at its start: less than half a cell scrolled', () => {
  assert.equal(atStartOf(0, 84), true);
  assert.equal(atStartOf(41, 84), true);
  assert.equal(atStartOf(43, 84), false);
});

test('a ringing timer stands first in the row, before the waiting alert, even with Alerts and Timer switched off', () => {
  const order = rowOrderOf(parseRow(JSON.stringify([{ id: 'alerts', on: false }, { id: 'timer', on: false }, { id: 'processor', on: true }])));
  const facts = { system: true, usage: false, laptop: false, providers: [], alerts: true, chats: false, timerRunning: false, ringing: true };
  const shown = rowCells(order, facts);
  assert.equal(shown[0], 'ring');
  assert.equal(shown.includes('alerts') || shown.includes('timer'), false, 'the switched-off cells stay off');
  assert.equal(rowCells(order, { ...facts, ringing: false }).includes('ring'), false);
});

test('a ringing timer is a new waiting thing: the row goes back to its start for it, as for a waiting alert', () => {
  const alerts = [{ id: 'a1', needsYou: true }];
  const before = waitingKeys(alerts);
  const after = new Set([...before, 'ring:t3']);
  assert.equal(freshOf(before, after), true);
  assert.equal(startStep({ fresh: true, pending: false, waiting: true, fingers: 0, sinceTouchMs: 9_000 }).goStart, true);
  const kept = new Set(['ring:t3']);
  assert.equal(freshOf(kept, new Set(['ring:t3'])), false, 'the same ringing does not bring the row back again');
});
