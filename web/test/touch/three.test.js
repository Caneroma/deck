// Three fingers on the touchpad: the gesture each finger group makes, as rules. The middle of the three decides the way:
// up, down, left or right after 48 px, the larger direction wins; back inside 32 px is nothing; lifted within 250 ms and
// moved at most 12 px is a tap. The gesture acts once, when the first of the three lifts.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createThreeFingers, SWIPE_PX, BACK_PX, TAP_MS, TAP_PX, SPREAD_MS } from '../../public/js/touch/three.js';

const down = (id, x, y, t) => ({ type: 'down', id, x, y, t });
const move = (id, x, y, t = 0) => ({ type: 'move', id, x, y, t });
const up = (id, x, y, t) => ({ type: 'up', id, x, y, t });

// Three fingers down at once on a spot, with the given start time.
function three(g, at = { x: 200, y: 400 }, t = 1000) {
  return [
    g.handle(down(1, at.x - 30, at.y, t)),
    g.handle(down(2, at.x, at.y, t)),
    g.handle(down(3, at.x + 30, at.y, t)),
  ];
}

test('the constants are the ones the page shows: 48, 32, 250 ms, 12 px and 150 ms', () => {
  assert.equal([SWIPE_PX, BACK_PX, TAP_MS, TAP_PX, SPREAD_MS].join(' '), '48 32 250 12 150');
});

test('three fingers that land within 150 ms begin a gesture; two do not', () => {
  const g = createThreeFingers();
  assert.deepEqual(g.handle(down(1, 0, 0, 0)), []);
  assert.deepEqual(g.handle(down(2, 10, 0, 50)), []);
  assert.deepEqual(g.handle(down(3, 20, 0, 100)), [{ kind: 'begin' }]);
  assert.ok(g.active());
});

test('three fingers that land more than 150 ms apart are not a gesture', () => {
  const g = createThreeFingers();
  g.handle(down(1, 0, 0, 0));
  g.handle(down(2, 10, 0, 100));
  assert.deepEqual(g.handle(down(3, 20, 0, 200)), []);
  assert.equal(g.active(), false);
});

test('a swipe up past 48 px is armed as up, and acts once when the first finger lifts', () => {
  const g = createThreeFingers();
  three(g);
  g.handle(move(1, 170, 340, 1050));
  g.handle(move(2, 200, 340, 1050));
  assert.deepEqual(g.handle(move(3, 230, 340, 1100)), [{ kind: 'arm', dir: 'up' }], 'the middle is 60 px up');
  assert.equal(g.armed(), 'up');
  assert.deepEqual(g.handle(up(2, 200, 340, 1200)), [{ kind: 'act', dir: 'up' }]);
  assert.deepEqual(g.handle(up(1, 170, 340, 1210)), [], 'the others lifting do nothing more');
  assert.deepEqual(g.handle(up(3, 230, 340, 1220)), []);
  assert.equal(g.active(), false);
});

test('the larger direction wins: a slant that goes further across is left or right', () => {
  const g = createThreeFingers();
  three(g);
  g.handle(move(1, 200 - 30 + 60, 400 - 25, 1100));
  g.handle(move(2, 260, 375, 1100));
  g.handle(move(3, 290, 375, 1100));
  assert.equal(g.armed(), 'right');
});

test('each direction names its own way: down, left and right', () => {
  for (const [dx, dy, dir] of [[0, 60, 'down'], [-60, 0, 'left'], [60, 0, 'right']]) {
    const g = createThreeFingers();
    three(g);
    for (const id of [1, 2, 3]) g.handle(move(id, 200 + dx + (id - 2) * 30, 400 + dy, 1100));
    assert.equal(g.armed(), dir, dir);
  }
});

test('back inside 32 px disarms: nothing is done when the fingers lift', () => {
  const g = createThreeFingers();
  three(g);
  for (const [id, x] of [[1, 170], [2, 200], [3, 230]]) g.handle(move(id, x, 340, 1100));
  assert.equal(g.armed(), 'up');
  assert.deepEqual(g.handle(move(1, 170, 390, 1150)), [], 'still armed while the middle is 32 px or more away');
  for (const [id, x] of [[1, 170], [2, 200], [3, 230]]) g.handle(move(id, x, 390, 1160));
  assert.equal(g.armed(), null, 'the middle is 10 px from the start');
  assert.deepEqual(g.handle(up(1, 170, 390, 1300)), [], 'moved, but not a tap and not a swipe');
});

test('three fingers lifted within 250 ms and 12 px are a tap', () => {
  const g = createThreeFingers();
  three(g, { x: 200, y: 400 }, 1000);
  g.handle(move(1, 172, 400, 1100));
  assert.deepEqual(g.handle(up(1, 172, 400, 1200)), [{ kind: 'act', dir: 'tap' }]);
});

test('a tap is not one when the fingers stay down for longer than 250 ms', () => {
  const g = createThreeFingers();
  three(g, { x: 200, y: 400 }, 1000);
  assert.deepEqual(g.handle(up(1, 170, 400, 1000 + TAP_MS + 1)), []);
});

test('a tap is not one when the middle has moved more than 12 px', () => {
  const g = createThreeFingers();
  three(g, { x: 200, y: 400 }, 1000);
  for (const [id, x] of [[1, 195], [2, 215], [3, 245]]) g.handle(move(id, x, 400, 1050));   // the middle 15 px along
  assert.deepEqual(g.handle(up(1, 195, 400, 1100)), [], 'past 12 px it is no tap, and it is not a swipe either');
});

test('a cancelled gesture acts on nothing', () => {
  const g = createThreeFingers();
  three(g);
  for (const [id, x] of [[1, 170], [2, 200], [3, 230]]) g.handle(move(id, x, 340, 1100));
  assert.equal(g.armed(), 'up');
  assert.deepEqual(g.handle({ type: 'cancel', id: 1, x: 170, y: 340, t: 1200 }), []);
  assert.equal(g.active(), true, 'the others are still down');
  assert.deepEqual(g.handle(up(2, 200, 340, 1210)), []);
  assert.deepEqual(g.handle(up(3, 230, 340, 1220)), []);
  assert.equal(g.active(), false);
});

test('a finger that has not come with the three is not part of the gesture', () => {
  const g = createThreeFingers();
  assert.deepEqual(g.handle(down(1, 0, 0, 0)), []);
  assert.deepEqual(g.handle(move(1, 100, 0, 10)), [], 'one finger moves: nothing for the gesture');
  assert.equal(g.active(), false);
});

test('reset ends a gesture without acting', () => {
  const g = createThreeFingers();
  three(g);
  for (const [id, x] of [[1, 170], [2, 200], [3, 230]]) g.handle(move(id, x, 340, 1100));
  g.reset();
  assert.equal(g.active(), false);
  assert.equal(g.armed(), null);
});
