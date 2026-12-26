// The pure rules of the wheels, sliders and one-of-a-few controls in the Deck: what the PC's macro is, how many columns
// it takes, what the PC's state says (a number, or one of two words), which value is shown, and how the values go to
// the PC (at most one on the way, the newest one always goes; whole steps, at most 20 at a time).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  levelKind, isBlind, readOf, shownValue, failWord, percentText, createSetSender, createTurnSender, stepCounter, createLevelView,
} from '../../public/js/deck/level-model.js';

const flush = () => new Promise((resolve) => setImmediate(resolve));

test('levelKind: the PC names the control by its enum name or its number; a button and an unknown kind are no level', () => {
  assert.equal(levelKind({ control: 'CONTROL_WHEEL' }), 'wheel');
  assert.equal(levelKind({ control: 1 }), 'wheel');
  assert.equal(levelKind({ control: 'CONTROL_SLIDER' }), 'slider');
  assert.equal(levelKind({ control: 2 }), 'slider');
  assert.equal(levelKind({ control: 'CONTROL_ONE_OF_A_FEW' }), 'one');
  assert.equal(levelKind({ control: 3 }), 'one');
  assert.equal(levelKind({ control: 'CONTROL_BUTTON' }), null);
  assert.equal(levelKind({}), null, 'an older PC sends no control: the button stays a button');
  assert.equal(levelKind({ control: 9 }), null);
  assert.equal(isBlind({ control: 'CONTROL_WHEEL', blind: true }), true);
  assert.equal(isBlind({ control: 'CONTROL_WHEEL', blind: false }), false);
  assert.equal(isBlind({ control: 'CONTROL_SLIDER', blind: true }), false, 'only a wheel of keys has no number');
});

test('readOf a wheel or slider: a number only when the PC has one; "Not playing" when off, "Not here" when unknown, nothing else', () => {
  const wheel = { control: 'CONTROL_WHEEL' };
  assert.deepEqual(readOf(wheel, { state: 'SWITCH_STATE_ON', value: 0.45 }), { value: 0.45, word: null, chosen: null, missing: [] });
  assert.deepEqual(readOf(wheel, { state: 'SWITCH_STATE_ON', value: 3 }).value, 1, 'a number outside 0 to 1 is clamped');
  assert.equal(readOf(wheel, { state: 'SWITCH_STATE_ON', value: Number.NaN }).value, null, 'not finite: no number');
  assert.deepEqual(readOf(wheel, { state: 'SWITCH_STATE_OFF' }), { value: null, word: 'Not playing', chosen: null, missing: [] });
  assert.deepEqual(readOf(wheel, { state: 'SWITCH_STATE_UNKNOWN' }), { value: null, word: 'Not here', chosen: null, missing: [] });
  assert.deepEqual(readOf(wheel, { state: 'SWITCH_STATE_ON' }), { value: null, word: null, chosen: null, missing: [] }, 'on without a number: cannot be read, nothing claimed');
  assert.deepEqual(readOf(wheel, undefined), { value: null, word: null, chosen: null, missing: [] }, 'not known yet: nothing claimed');
});

test('readOf one of a few: the chosen one when the PC says so, nothing lit when another output is in use, and the outputs not connected', () => {
  const one = { control: 'CONTROL_ONE_OF_A_FEW' };
  assert.equal(readOf(one, { state: 'SWITCH_STATE_ON', chosen: 2 }).chosen, 2);
  assert.equal(readOf(one, { state: 'SWITCH_STATE_ON' }).chosen, null, 'on without a chosen one: nothing is lit');
  assert.equal(readOf(one, { state: 'SWITCH_STATE_UNKNOWN' }).word, 'Not here');
  assert.deepEqual(readOf(one, { state: 'SWITCH_STATE_ON', chosen: 1 }, { gone: [3] }).missing, [3]);
  assert.deepEqual(readOf(one, { state: 'SWITCH_STATE_ON', chosen: 1 }, { gone: undefined }).missing, []);
});

test('shownValue: a finger on the control, or a choice not yet read back, shows the device\'s own value; otherwise the PC\'s', () => {
  assert.equal(shownValue({ value: 0.3, local: null, held: false, awaiting: false }), 0.3);
  assert.equal(shownValue({ value: 0.9, local: 0.2, held: true, awaiting: false }), 0.2, 'the PC does not move a finger\'s control');
  assert.equal(shownValue({ value: 0.9, local: 0.2, held: false, awaiting: true }), 0.2, 'after the lift: its own value until the PC reads one back');
  assert.equal(shownValue({ value: 0.9, local: 0.2, held: false, awaiting: false }), 0.9);
  assert.equal(shownValue({ value: null, local: 0.5, held: false, awaiting: false }), 0.5, 'no number from the PC: the last one stays, dimmed');
  assert.equal(shownValue({ value: null, local: null, held: false, awaiting: false }), 0);
});

test('failWord: two words for a failure, the one that fits the control', () => {
  assert.equal(failWord('NOT_PLAYING', 'wheel'), 'Not playing');
  assert.equal(failWord('NOT_THERE', 'wheel'), 'Not here');
  assert.equal(failWord('NOT_THERE', 'one'), 'Not connected');
  assert.equal(failWord('INTERNAL', 'slider'), 'Went wrong');
  assert.equal(failWord('TIMEOUT', 'wheel'), 'Went wrong');
});

test('percentText: the number shown, rounded', () => {
  assert.equal(percentText(0.456), '46%');
  assert.equal(percentText(0), '0%');
  assert.equal(percentText(1), '100%');
});

test('stepCounter: the whole steps of 2% crossed since the last move, forwards and backwards', () => {
  const c = stepCounter(0);
  assert.equal(c.move(0.02), 1);
  assert.equal(c.move(0.1), 4);
  assert.equal(c.move(0.08), -1);
  assert.equal(c.move(0.081), 0, 'a part of a step is kept until it is whole');
});

test('createSetSender: at most one value on the way; the newest waiting one goes next and always arrives', async () => {
  const sent = [], answered = [];
  const answers = [];
  const sender = createSetSender({
    send: (v) => { sent.push(v); return new Promise((resolve) => answers.push(resolve)); },
    onAnswer: (res, v) => answered.push([v, res.ok]),
  });
  sender.push(0.1);
  sender.push(0.2);
  sender.push(0.3);
  sender.push(0.4);
  assert.deepEqual(sent, [0.1], 'one on the way');
  assert.equal(sender.busy(), true);
  answers[0]({ ok: true, code: null });
  await flush();
  assert.deepEqual(sent, [0.1, 0.4], 'only the newest of those waiting goes');
  answers[1]({ ok: false, code: 'NOT_PLAYING' });
  await flush();
  assert.deepEqual(answered, [[0.1, true], [0.4, false]]);
  assert.equal(sender.busy(), false);
});

test('createSetSender: a value that is refused or fails still lets the newest one go', async () => {
  const sent = [];
  const answers = [];
  const sender = createSetSender({
    send: (v) => { sent.push(v); return new Promise((resolve) => answers.push(resolve)); },
    onAnswer: () => {},
  });
  sender.push(0.5);
  sender.push(0.6);
  answers[0]({ ok: false, code: 'NOT_THERE' });
  await flush();
  assert.deepEqual(sent, [0.5, 0.6]);
});

test('createTurnSender: one on the way; steps wait and go in pieces of at most 20; none is lost', async () => {
  const sent = [];
  const answers = [];
  const turn = createTurnSender({
    send: (n) => { sent.push(n); return new Promise((resolve) => answers.push(resolve)); },
    onAnswer: () => {},
  });
  turn.add(5);
  assert.deepEqual(sent, [5]);
  turn.add(3);
  turn.add(-2);
  assert.deepEqual(sent, [5], 'waits while one is on the way');
  turn.add(45);
  answers[0]({ ok: true, code: null });
  await flush();
  assert.deepEqual(sent, [5, 20], 'the next piece is at most 20');
  answers[1]({ ok: true, code: null });
  await flush();
  answers[2]({ ok: true, code: null });
  await flush();
  answers[3]({ ok: true, code: null });
  await flush();
  assert.equal(sent.reduce((a, b) => a + b, 0), 5 + 3 - 2 + 45, 'every step arrives');
  assert.ok(sent.every((n) => Math.abs(n) <= 20));
  assert.equal(turn.busy(), false);
});

// What a wheel or slider shows over time: the device's own value while a finger is on it and until the PC's first number
// that is read after its answer; the PC's number after that; the PC's answers never move a control under a finger.
test('createLevelView: the device\'s value stays after the lift until a list that came after the answer', () => {
  const v = createLevelView();
  const S0 = { value: 0.9 }, S1 = { value: 0.3 }, S2 = { value: 0.6 };
  v.wrote(0.3);
  assert.equal(v.show({ value: 0.9, state: S0, held: false, online: true, busy: true }), 0.3, 'on the way: its own value');
  v.answered({ ok: true }, false, S0);
  assert.equal(v.show({ value: 0.9, state: S0, held: false, online: true, busy: false }), 0.3, 'the list that came before the answer does not count');
  assert.equal(v.show({ value: 0.3, state: S1, held: false, online: true, busy: false }), 0.3, 'the first list after the answer: its number is shown');
  assert.equal(v.show({ value: 0.6, state: S2, held: false, online: true, busy: false }), 0.6, 'and from then on the PC\'s');
});

test('createLevelView: a finger on the control keeps it where the finger has it, whatever the PC says', () => {
  const v = createLevelView();
  v.wrote(0.4);
  assert.equal(v.show({ value: 0.9, state: {}, held: true, online: true, busy: true }), 0.4);
  assert.equal(v.show({ value: 0.1, state: {}, held: true, online: true, busy: true }), 0.4);
});

test('createLevelView: a value the PC refuses goes back to what the PC has; out of reach, nothing moves', () => {
  const v = createLevelView();
  const S0 = {};
  v.wrote(0.4);
  v.answered({ ok: false, code: 'NOT_PLAYING' }, false, S0);
  assert.equal(v.show({ value: 0.9, state: S0, held: false, online: true, busy: false }), 0.9);
  v.wrote(0.2);
  assert.equal(v.show({ value: 0.9, state: S0, held: false, online: false, busy: false }), 0.2, 'out of reach: it stays where it is');
});

test('createLevelView: the last value of several must be answered before the PC\'s list counts', () => {
  const v = createLevelView();
  const S0 = {}, S1 = {}, S2 = {};
  v.wrote(0.1);
  v.wrote(0.2);
  v.answered({ ok: true }, true, S0);            // another value is on the way
  assert.equal(v.show({ value: 0.5, state: S1, held: false, online: true, busy: true }), 0.2);
  v.answered({ ok: true }, false, S1);           // the last one is answered
  assert.equal(v.show({ value: 0.5, state: S1, held: false, online: true, busy: false }), 0.2);
  assert.equal(v.show({ value: 0.2, state: S2, held: false, online: true, busy: false }), 0.2);
  assert.equal(v.show({ value: 0.7, state: {}, held: false, online: true, busy: false }), 0.7);
});

test('createLevelView: a move that is not sent (less than a percent) is shown under the finger, and does not wait for the PC', () => {
  const v = createLevelView();
  const S0 = {};
  v.wrote(0.5);
  v.answered({ ok: true }, false, S0);
  assert.equal(v.show({ value: 0.5, state: S0, held: false, online: true, busy: false }), 0.5);
  v.moved(0.503);
  assert.equal(v.show({ value: 0.5, state: S0, held: true, online: true, busy: false }), 0.503, 'the finger sees its move');
  assert.equal(v.show({ value: 0.5, state: S0, held: false, online: true, busy: false }), 0.503, 'until the first list after the answer');
  assert.equal(v.show({ value: 0.5, state: {}, held: false, online: true, busy: false }), 0.5, 'then the PC\'s number again');
});
