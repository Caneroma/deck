// The numpad of the Touchpad page: its keys and their grid, the repeat of a held key, and the size of the grid.
// The host names are the ones docs/protocol.md lists for KeyChord; a typo here would send a key the host refuses.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { NUMPAD_KEYS, numpadGrid, startRepeat } from '../../public/js/touch/numpad.js';

const HOST_NAMES = new Set([
  'tab', 'backspace', 'equal', 'escape', 'kp_divide', 'kp_multiply', 'kp_minus', 'kp_plus', 'kp_enter', 'kp_dot',
  ...Array.from({ length: 10 }, (_, d) => `kp${d}`),
]);

// A clock that the test moves by hand: timers fire in order of their time, repeats again and again.
function fakeClock() {
  let now = 0, id = 0;
  const timers = new Map();
  const add = (fn, at, every) => { const n = ++id; timers.set(n, { fn, at, every }); return n; };
  return {
    timers: {
      setTimeout: (fn, ms) => add(fn, now + ms, null),
      clearTimeout: (n) => timers.delete(n),
      setInterval: (fn, ms) => add(fn, now + ms, ms),
      clearInterval: (n) => timers.delete(n),
    },
    advance(ms) {
      const end = now + ms;
      for (;;) {
        const due = [...timers.entries()].filter(([, t]) => t.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
        if (!due) break;
        const [n, t] = due;
        now = t.at;
        if (t.every === null) timers.delete(n);
        else t.at += t.every;
        t.fn();
      }
      now = end;
    },
    count: () => timers.size,
  };
}

test('the keys send the names the host accepts', () => {
  for (const key of NUMPAD_KEYS) assert.ok(HOST_NAMES.has(key.key), `${key.label} sends ${key.key}`);
});

test('the keys are the numpad of the mock-up: twenty keys, with their labels', () => {
  assert.equal(NUMPAD_KEYS.length, 20);
  const labels = NUMPAD_KEYS.map((k) => k.label).sort();
  assert.deepEqual(labels, [
    '*', '+', '.', '/', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9',
    'Delete last', 'Enter', 'Esc', 'Tab', '=', '\u2212',
  ].sort());
});

test('every key fits the grid of four columns and six rows, and no two keys share a cell', () => {
  const cells = new Set();
  for (const k of NUMPAD_KEYS) {
    const span = k.span ?? 1, rows = k.rows ?? 1;
    assert.ok(k.col >= 1 && k.col + span - 1 <= 4, `${k.label} columns`);
    assert.ok(k.row >= 1 && k.row + rows - 1 <= 6, `${k.label} rows`);
    for (let c = k.col; c < k.col + span; c++) for (let r = k.row; r < k.row + rows; r++) {
      assert.ok(!cells.has(`${c},${r}`), `${k.label} overlaps at ${c},${r}`);
      cells.add(`${c},${r}`);
    }
  }
  assert.equal(cells.size, 4 * 6, 'the grid is full');
});

test('the operators and Enter are blue, the number keys slate, and only the 5 has the dot', () => {
  for (const k of NUMPAD_KEYS) {
    if (['kp_divide', 'kp_multiply', 'kp_minus', 'kp_plus'].includes(k.key)) assert.equal(k.color, 'blue', k.label);
    if (k.key === 'kp_enter') assert.equal(k.color, 'blue');
    if (/^kp\d$/.test(k.key)) assert.equal(k.color ?? 'slate', 'slate', k.label);
  }
  assert.deepEqual(NUMPAD_KEYS.filter((k) => k.bump).map((k) => k.key), ['kp5']);
});

test('a key is at most 1.25 times as high as it is wide, and the grid never goes wider than its maximum', () => {
  for (const [width, height] of [[412, 785], [785, 412], [1180, 820], [320, 300], [2000, 2000]]) {
    const g = numpadGrid({ width, height, gap: 8, max: 520 });
    const cell = (g.width - 3 * 8) / 4;
    assert.ok(g.width <= 520 && g.width <= width);
    assert.ok(g.keyH <= cell * 1.25 + 1e-9, `${width}x${height}`);
  }
});

test('the rows take the height when the box is short, and the width when it is tall', () => {
  const tall = numpadGrid({ width: 380, height: 1000, gap: 8 });
  assert.ok(Math.abs(tall.keyH - 1.25 * ((380 - 24) / 4)) < 1e-9, 'capped by the width');
  const short = numpadGrid({ width: 380, height: 400, gap: 8 });
  assert.ok(Math.abs(short.keyH - (400 - 40) / 6) < 1e-9, 'capped by the height');
  const cramped = numpadGrid({ width: 380, height: 200, gap: 8 });
  assert.equal(cramped.keyH, 44, 'never below 44 px: the block scrolls instead');
});

test('a held key repeats after 400 ms and then every 40 ms, until it lets go', () => {
  const clock = fakeClock();
  let fired = 0;
  const stop = startRepeat(() => { fired += 1; }, { timers: clock.timers });
  clock.advance(399);
  assert.equal(fired, 0, 'nothing before 400 ms');
  clock.advance(1);
  assert.equal(fired, 1, 'the first repeat at 400 ms');
  clock.advance(120);
  assert.equal(fired, 4, 'then every 40 ms: 440, 480, 520');
  stop();
  clock.advance(1000);
  assert.equal(fired, 4, 'nothing after the key lets go');
  assert.equal(clock.count(), 0, 'no timer is left behind');
});

test('a key that lets go before 400 ms repeats nothing', () => {
  const clock = fakeClock();
  let fired = 0;
  const stop = startRepeat(() => { fired += 1; }, { timers: clock.timers });
  clock.advance(200);
  stop();
  clock.advance(2000);
  assert.equal(fired, 0);
});

test('the dot under the 5 is drawn only on keys of at least 60 px', () => {
  assert.equal(numpadGrid({ width: 412, height: 785, gap: 8 }).dot, true);
  assert.equal(numpadGrid({ width: 300, height: 200, gap: 8, minKey: 38 }).dot, false, 'low keys on a small phone on its side');
});

test('when six rows of 44 px do not fit with the usual gap, the gap between rows shrinks (down to 4 px), and nothing overflows', () => {
  const g = numpadGrid({ width: 320, height: 297, gap: 8 });
  assert.equal(g.keyH, 44, 'the key stays at 44 px');
  assert.ok(g.rowGap < 8 && g.rowGap >= 4, `row gap ${g.rowGap}`);
  assert.ok(6 * g.keyH + 5 * g.rowGap <= 297 + 1e-9, 'the six rows fit the box');
  const roomy = numpadGrid({ width: 412, height: 785, gap: 8 });
  assert.equal(roomy.rowGap, 8, 'with room, the gap stays as it is');
});
