// The timer tile as far as Node can check it: the time it shows, the state it is in, the name the phone sends, the lengths
// its sheet offers, and what the calm clock says. The PC keeps the countdown; a device only counts from the moment a list came.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  formatLeft, shortLeft, timerView, cleanName, stepLength, calmTimerLine, TIMER_LENGTHS_MS, NAME_MAX, TIMER_UP_PATTERN,
  RING_MS, RING_AGAIN_MS, ringLeftMs, upWords, createRinging, ringingOf, ringKeyWords,
} from '../../public/js/deck/timer-model.js';
import { tileKindOf } from '../../public/js/deck/tiles-model.js';

const MIN = 60_000;

test('the time reads as m:ss, or h:mm:ss from an hour, and a part of a second counts as a second', () => {
  assert.equal(formatLeft(220_000), '3:40');
  assert.equal(formatLeft(3_725_000), '1:02:05');
  assert.equal(formatLeft(219_500), '3:40');
  assert.equal(formatLeft(0), '0:00');
  assert.equal(formatLeft(-5), '0:00');
});

test('a button is a timer by its control, as a name or as a number', () => {
  assert.equal(tileKindOf({ control: 'CONTROL_TIMER' }), 'timer');
  assert.equal(tileKindOf({ control: 6 }), 'timer');
});

test('a timer that rests shows no time; one that runs counts down from what the PC sent, one that is at zero is up', () => {
  const rest = timerView({ state: 'TIMER_STATE_RESTING', name: 'Tea', lengthMs: 5 * MIN, leftMs: 0 }, { receivedAt: 0, nowAt: 99_000 });
  assert.equal(rest.state, 'rest');
  assert.equal(rest.name, 'Tea');
  const running = { state: 'TIMER_STATE_RUNNING', name: 'Tea', lengthMs: 5 * MIN, leftMs: 220_000 };
  assert.deepEqual(
    { state: timerView(running, { receivedAt: 1_000, nowAt: 11_000 }).state, left: timerView(running, { receivedAt: 1_000, nowAt: 11_000 }).leftMs },
    { state: 'run', left: 210_000 },
    'ten seconds after the list came, ten seconds are gone',
  );
  assert.equal(timerView(running, { receivedAt: 0, nowAt: 220_000 }).state, 'up');
  assert.equal(timerView({ ...running, state: 'TIMER_STATE_UP', leftMs: 0 }, { receivedAt: 0, nowAt: 5 }).state, 'up');
});

test('the edge empties as the time goes: none gone at the start, all gone at the end', () => {
  const running = { state: 'TIMER_STATE_RUNNING', name: '', lengthMs: 4 * MIN, leftMs: 3 * MIN };
  assert.equal(timerView(running, { receivedAt: 0, nowAt: 0 }).gone, 25);
  assert.equal(timerView(running, { receivedAt: 0, nowAt: 2 * MIN }).gone, 75);
});

test('a missing entry is a timer that rests, and the state numbers of the PC count too', () => {
  assert.equal(timerView(undefined, { receivedAt: 0, nowAt: 0 }).state, 'rest');
  assert.equal(timerView({ state: 2, lengthMs: MIN, leftMs: MIN }, { receivedAt: 0, nowAt: 0 }).state, 'run');
});

test('the name the phone sends has no control characters and at most 40 characters', () => {
  assert.equal(cleanName('Tea\u0007 time'), 'Tea time');
  assert.equal(cleanName('x'.repeat(60)).length, NAME_MAX);
  assert.equal(NAME_MAX, 40);
  assert.equal(cleanName('é'.repeat(41)), 'é'.repeat(40), 'counted as characters, not as bytes');
  assert.equal(cleanName(''), '');
});

test('the lengths of the sheet are six, and the minus and plus go a minute at a time from 1 minute to 24 hours', () => {
  assert.deepEqual(TIMER_LENGTHS_MS, [1 * MIN, 3 * MIN, 5 * MIN, 10 * MIN, 25 * MIN, 60 * MIN]);
  assert.equal(stepLength(5 * MIN, 1), 6 * MIN);
  assert.equal(stepLength(5 * MIN, -1), 4 * MIN);
  assert.equal(stepLength(MIN, -1), MIN, 'not under a minute');
  assert.equal(stepLength(24 * 60 * MIN, 1), 24 * 60 * MIN, 'not over 24 hours');
});

test('the up pattern is three short tones with pauses', () => {
  assert.deepEqual(TIMER_UP_PATTERN, [200, 120, 200, 120, 200]);
});

test('the calm clock names the timer that ends first, then says it is up; nothing when none runs', () => {
  const ctx = { receivedAt: 0, nowAt: 0 };
  const tea = { macroId: 'a', name: 'Tea', state: 'TIMER_STATE_RUNNING', lengthMs: 5 * MIN, leftMs: 222_000 };
  const pizza = { macroId: 'b', name: 'Pizza', state: 'TIMER_STATE_RUNNING', lengthMs: 10 * MIN, leftMs: 600_000 };
  assert.deepEqual(calmTimerLine([tea, pizza], ctx), { text: 'Tea in 3:42', up: false, leftMs: 222_000 });
  assert.deepEqual(calmTimerLine([{ ...tea, leftMs: 0, state: 'TIMER_STATE_UP' }, pizza], ctx), { text: 'Tea: time is up', up: true, leftMs: 0 });
  assert.deepEqual(calmTimerLine([{ ...tea, name: '', state: 'TIMER_STATE_UP' }], ctx), { text: 'Time is up', up: true, leftMs: 0 });
  assert.deepEqual(calmTimerLine([{ ...tea, name: '', state: 'TIMER_STATE_RUNNING', leftMs: 65_000 }], ctx), { text: 'Timer: 1:05 left', up: false, leftMs: 65_000 });
  assert.equal(calmTimerLine([{ ...tea, state: 'TIMER_STATE_RESTING' }], ctx), null);
  assert.equal(calmTimerLine(undefined, ctx), null);
});

test('an hour or more has a short form for a small tile: "1 h 2", "2 h"; under an hour the time stays as it is', () => {
  assert.equal(shortLeft(3_720_000), '1 h 2');
  assert.equal(shortLeft(3_750_000), '1 h 2', 'the seconds go in the short form');
  assert.equal(shortLeft(7_200_000), '2 h');
  assert.equal(shortLeft(3_540_000), '59:00', 'under an hour: the same as formatLeft');
});

test('a timer that is up rings for 30 seconds from the moment this device learns it, and at most that', () => {
  assert.equal(RING_MS, 30_000);
  assert.equal(ringLeftMs(10_000, 10_000), 30_000);
  assert.equal(ringLeftMs(10_000, 39_999), 1);
  assert.equal(ringLeftMs(10_000, 40_000), 0);
  assert.equal(ringLeftMs(10_000, 90_000), 0);
  assert.equal(RING_AGAIN_MS, 2_000, 'after a tap, a timer the PC still says is up flashes again after 2 s');
});

test('the words of an up tile: the name or "Time is up", and while it rings "Tap to stop" under it', () => {
  assert.deepEqual(upWords({ name: 'Tea', flashing: true }), { big: 'Tea', small: 'Tap to stop', label: 'Tea, time is up, tap to stop' });
  assert.deepEqual(upWords({ name: '', flashing: true }), { big: 'Time is up', small: 'Tap to stop', label: 'Time is up, tap to stop' });
  assert.deepEqual(upWords({ name: 'Tea', flashing: false }), { big: 'Tea', small: 'Time is up', label: 'Tea, Time is up' });
  assert.deepEqual(upWords({ name: 'Tea', flashing: false, narrow: true }), { big: 'Tea', small: 'Time up', label: 'Tea, Time is up' });
  assert.deepEqual(upWords({ name: '', flashing: false }), { big: 'Time is up', small: '', label: 'Time is up' });
});

test('a long name keeps its words: the tap line is never cut, the name is', () => {
  const long = 'Pizza in the oven, the second batch for the garden party';
  assert.equal(upWords({ name: long, flashing: true }).small, 'Tap to stop');
  assert.equal(upWords({ name: long, flashing: true }).big, long);
});

// a fake clock for the ringing registry: later() waits for advance(); cancel() drops what is waiting
function fakeClock() {
  let at = 0, seq = 0;
  const waiting = new Map();
  return {
    now: () => at,
    later: (fn, ms) => { const id = ++seq; waiting.set(id, { due: at + ms, fn }); return id; },
    cancel: (id) => { waiting.delete(id); },
    pending: () => waiting.size,
    advance(ms) {
      const end = at + ms;
      for (;;) {
        let next = null;
        for (const [id, w] of waiting) if (w.due <= end && (next === null || w.due < next[1].due)) next = [id, w];
        if (next === null) break;
        at = next[1].due;
        waiting.delete(next[0]);
        next[1].fn();
      }
      at = end;
    },
  };
}

test('a timer the PC says is up rings for 30 seconds from the moment this device learns it; a list that says up again does not restart it', () => {
  const clock = fakeClock();
  let changes = 0;
  const ring = createRinging({ now: clock.now, later: clock.later, cancel: clock.cancel, changed: () => { changes += 1; } });
  ring.seen('t3', true);
  assert.equal(ring.since('t3'), 0);
  clock.advance(20_000);
  ring.seen('t3', true);
  assert.equal(ring.leftMs('t3', clock.now()), 10_000, 'the list said up again: the 30 seconds run on from the first');
  clock.advance(10_000);
  assert.equal(ring.leftMs('t3', clock.now()), 0);
  assert.equal(ring.since('t3'), null, 'it stopped ringing by itself');
  assert.equal(changes, 1, 'the screen is told when a ringing ends by itself');
});

test('a tap ends the ringing at once; if the PC still says up after 2 s it rings again; a rest from the PC ends it for good', () => {
  const clock = fakeClock();
  const ring = createRinging({ now: clock.now, later: clock.later, cancel: clock.cancel });
  ring.seen('t3', true);
  clock.advance(5_000);
  ring.stop('t3');
  assert.equal(ring.leftMs('t3', clock.now()), 0, 'the tap ends it at once');
  ring.seen('t3', true);
  clock.advance(1_999);
  assert.equal(ring.leftMs('t3', clock.now()), 0, 'not yet 2 s after the tap');
  clock.advance(1);
  assert.equal(ring.leftMs('t3', clock.now()), 30_000, 'the PC still says up: it rings again for 30 seconds');
  ring.seen('t3', false);
  assert.equal(ring.leftMs('t3', clock.now()), 0);
  assert.equal(clock.pending(), 0, 'a rest from the PC clears every timer of the ringing');
});

test('halt() clears every timer of the ringing; a timer the list no longer has is forgotten', () => {
  const clock = fakeClock();
  const ring = createRinging({ now: clock.now, later: clock.later, cancel: clock.cancel });
  ring.seen('t3', true);
  ring.seen('t5', true);
  ring.stop('t5');
  ring.halt();
  assert.equal(clock.pending(), 0);
  assert.equal(ring.leftMs('t3', clock.now()), 0);
});

test('what rings on this device: the one that went up first first; none for a device without the right or a PC that is away', () => {
  const clock = fakeClock();
  const ring = createRinging({ now: clock.now, later: clock.later, cancel: clock.cancel });
  const up = (macroId, name) => ({ macroId, name, state: 'TIMER_STATE_UP', lengthMs: 60_000, leftMs: 0 });
  const timers = [up('t5', ''), up('t3', 'Pizza')];
  ring.seen('t5', true);
  clock.advance(4_000);
  ring.seen('t3', true);
  const list = ringingOf(timers, ring, { canRun: true, online: true, receivedAt: 0, nowAt: clock.now() });
  assert.deepEqual(list.map((t) => [t.macroId, t.name]), [['t5', ''], ['t3', 'Pizza']]);
  assert.deepEqual(ringingOf(timers, ring, { canRun: false, online: true, nowAt: clock.now() }), []);
  assert.deepEqual(ringingOf(timers, ring, { canRun: true, online: false, nowAt: clock.now() }), []);
  assert.deepEqual(ringingOf([{ macroId: 't2', name: 'Tea', state: 'TIMER_STATE_RUNNING', lengthMs: 60_000, leftMs: 30_000 }], ring, { nowAt: 0 }), []);
});

test('the words of a ringing key: the name or "Timer", then ": tap to stop" (the tap words are never cut)', () => {
  assert.deepEqual(ringKeyWords('Tea'), { who: 'Tea', rest: ': tap to stop', label: 'Tea: tap to stop' });
  assert.deepEqual(ringKeyWords(''), { who: 'Timer', rest: ': tap to stop', label: 'Timer: tap to stop' });
});
