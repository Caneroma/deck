// The timer tile when it rings, as far as Node can check it without a page: the flash for 30 seconds from the moment this
// device learns the timer is up, the tap that ends it at once, the second look 2 seconds after a tap, two timers, the words,
// a device without the right, the PC away, a list that comes again, and halt(). A small fake DOM and a fake clock stand in
// for the page; the tile is the real one (deck/timer-tile.js).
import { test, beforeEach, afterEach } from 'node:test';
import assert from 'node:assert/strict';

class FakeEl {
  constructor(tag) {
    this.tagName = String(tag).toUpperCase();
    this.cls = new Set();
    this.attrs = {};
    this.listeners = {};
    this.dataset = {};
    this.style = { setProperty: (k, v) => { this.style[k] = String(v); } };
    this.children = [];
    this.text = '';
    this.classList = {
      add: (...n) => n.forEach((c) => this.cls.add(c)),
      remove: (...n) => n.forEach((c) => this.cls.delete(c)),
      toggle: (c, force) => { const on = force ?? !this.cls.has(c); if (on) this.cls.add(c); else this.cls.delete(c); return on; },
      contains: (c) => this.cls.has(c),
    };
  }
  get className() { return [...this.cls].join(' '); }
  set className(v) { this.cls = new Set(String(v).split(/\s+/).filter(Boolean)); }
  get textContent() { return this.text; }
  set textContent(v) { this.text = String(v); this.children = []; }
  set innerHTML(v) { this.children = []; this.html = v; }
  append(...kids) { kids.forEach((k) => this.children.push(k)); }
  replaceChildren(...kids) { this.children = [...kids]; }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  getAttribute(k) { return k in this.attrs ? this.attrs[k] : null; }
  addEventListener(type, fn) { (this.listeners[type] ??= []).push(fn); }
  setPointerCapture() {}
  getBoundingClientRect() { return { left: 0, top: 0, right: 100, bottom: 100, width: 100, height: 100 }; }
  get clientWidth() { return 0; }
}
const fakeDocument = { createElement: (tag) => new FakeEl(tag), querySelectorAll: () => [], hidden: false };

// A fake clock: setTimeout and setInterval wait for advance(); pending() counts what is still set.
function fakeClock() {
  let now = 0, seq = 0;
  const queue = new Map();
  const set = (fn, ms = 0, every = 0) => { const id = ++seq; queue.set(id, { at: now + ms, fn, every }); return id; };
  globalThis.setTimeout = (fn, ms) => set(fn, ms, 0);
  globalThis.setInterval = (fn, ms) => set(fn, ms, ms);
  globalThis.clearTimeout = (id) => { queue.delete(id); };
  globalThis.clearInterval = (id) => { queue.delete(id); };
  return {
    now: () => now,
    pending: () => queue.size,
    advance(ms) {
      const end = now + ms;
      for (;;) {
        let next = null;
        for (const [id, t] of queue) if (t.at <= end && (next === null || t.at < next.t.at)) next = { id, t };
        if (next === null) break;
        now = next.t.at;
        if (next.t.every) next.t.at += next.t.every; else queue.delete(next.id);
        next.t.fn();
      }
      now = end;
    },
  };
}

const realTimers = { setTimeout: globalThis.setTimeout, setInterval: globalThis.setInterval, clearTimeout: globalThis.clearTimeout, clearInterval: globalThis.clearInterval };
const realDocument = globalThis.document;
let clock, createTimerTile;

beforeEach(async () => {
  globalThis.document = fakeDocument;
  clock = fakeClock();
  ({ createTimerTile } = await import('../../public/js/deck/timer-tile.js'));
});
afterEach(() => {
  Object.assign(globalThis, realTimers);
  globalThis.document = realDocument;
});

const up = (name = 'Pizza') => ({ state: 'TIMER_STATE_UP', name, lengthMs: 600_000, leftMs: 0 });
const running = (name = 'Tea') => ({ state: 'TIMER_STATE_RUNNING', name, lengthMs: 300_000, leftMs: 220_000 });
const parts = (tile) => {
  const face = tile.el.children[0];
  const [ic, arrow, mid] = face.children;
  const [word, time, name] = mid.children;
  return { face, ic, word: word.textContent, big: time.textContent, small: name.textContent, label: face.getAttribute('aria-label') };
};
const flashing = (tile) => tile.el.classList.contains('ring');
function tap(tile) {
  const face = tile.el.children[0];
  const at = { button: 0, pointerId: 1, clientX: 50, clientY: 50 };
  face.listeners.pointerdown.forEach((fn) => fn({ ...at }));
  face.listeners.pointerup.forEach((fn) => fn({ ...at }));
}
function tileOf(options = {}) {
  const taps = [];
  const tile = createTimerTile({ onTap: (id, s) => taps.push([id, s]), onUp: () => {}, perf: () => clock.now(), ...options });
  return { tile, taps };
}
const show = (tile, entry, more = {}) => tile.paint({ macroId: 't3', entry, receivedAt: clock.now(), nowAt: clock.now(), online: true, canRun: true, seen: true, ...more });

test('a timer that turns up flashes for 30 seconds from the moment this device learns it, then stands still', () => {
  const { tile } = tileOf();
  show(tile, up('Pizza'));
  assert.equal(flashing(tile), true);
  assert.deepEqual([parts(tile).big, parts(tile).small, parts(tile).label], ['Pizza', 'Tap to stop', 'Pizza, time is up, tap to stop']);
  clock.advance(29_999);
  assert.equal(flashing(tile), true, 'still flashing one ms before 30 s');
  clock.advance(1);
  assert.equal(flashing(tile), false, 'at 30 s it stands still');
  assert.deepEqual([parts(tile).big, parts(tile).small, parts(tile).label], ['Pizza', 'Time is up', 'Pizza, Time is up']);
  assert.equal(clock.pending(), 0, 'nothing is left running once it stands still');
});

test('without a name the words are "Time is up" with "Tap to stop" under it', () => {
  const { tile } = tileOf();
  show(tile, up(''));
  assert.deepEqual([parts(tile).big, parts(tile).small, parts(tile).label], ['Time is up', 'Tap to stop', 'Time is up, tap to stop']);
});

test('a tap ends the flashing at once and asks the PC to stop; it flashes again only if the PC still says up after 2 s', () => {
  const { tile, taps } = tileOf();
  show(tile, up('Pizza'));
  tap(tile);
  assert.deepEqual(taps, [['t3', 'up']], 'the stop is asked at once');
  assert.equal(flashing(tile), false, 'the flashing ends with the tap, before the PC answers');
  clock.advance(1_999);
  assert.equal(flashing(tile), false);
  clock.advance(1);
  assert.equal(flashing(tile), true, 'the PC still says up after 2 s: it flashes again');
  show(tile, { state: 'TIMER_STATE_RESTING', name: 'Pizza', lengthMs: 600_000, leftMs: 0 });
  assert.equal(flashing(tile), false);
  assert.equal(clock.pending(), 0, 'a rest from the PC clears the second look');
  clock.advance(5_000);
  assert.equal(flashing(tile), false);
});

test('a tap on a timer that is up but no longer flashes still asks the PC to stop', () => {
  const { tile, taps } = tileOf();
  show(tile, up('Pizza'));
  clock.advance(30_000);
  tap(tile);
  assert.deepEqual(taps, [['t3', 'up']]);
});

test('a list that comes again while it is up does not start the 30 seconds anew', () => {
  const { tile } = tileOf();
  show(tile, up('Pizza'));
  clock.advance(20_000);
  show(tile, up('Pizza'));
  clock.advance(9_999);
  assert.equal(flashing(tile), true);
  clock.advance(1);
  assert.equal(flashing(tile), false, 'the 30 seconds count from the first list that said up');
});

test('two timers that go up flash on their own, each for its own 30 seconds', () => {
  const first = tileOf(), second = tileOf();
  show(first.tile, up('Pizza'));
  clock.advance(10_000);
  show(second.tile, up(''));
  clock.advance(20_000);
  assert.equal(flashing(first.tile), false, 'the first has rung its 30 seconds');
  assert.equal(flashing(second.tile), true, 'the second rings for its own 30 seconds');
  assert.equal(parts(second.tile).big, 'Time is up');
  clock.advance(10_000);
  assert.equal(flashing(second.tile), false);
});

test('a device that may not run buttons only shows: "Time is up", no flashing, no "Tap to stop", and a tap does nothing', () => {
  const { tile, taps } = tileOf();
  show(tile, up('Pizza'), { canRun: false });
  assert.equal(flashing(tile), false);
  assert.deepEqual([parts(tile).big, parts(tile).small], ['Pizza', 'Time is up']);
  assert.equal(parts(tile).label.includes('tap to stop'), false);
  tap(tile);
  assert.deepEqual(taps, []);
  const bare = tileOf();
  show(bare.tile, up(''), { canRun: false });
  assert.deepEqual([parts(bare.tile).big, parts(bare.tile).small], ['Time is up', '']);
});

test('the PC away does not flash, and a tap does nothing', () => {
  const { tile, taps } = tileOf();
  show(tile, up('Pizza'), { online: false });
  assert.equal(flashing(tile), false);
  assert.equal(parts(tile).label.includes('tap to stop'), false);
  tap(tile);
  assert.deepEqual(taps, []);
});

test('a timer that runs does not flash; a timer that is up and then runs again stops flashing', () => {
  const { tile } = tileOf();
  show(tile, running('Tea'));
  assert.equal(flashing(tile), false);
  show(tile, up('Tea'));
  assert.equal(flashing(tile), true);
  show(tile, running('Tea'));
  assert.equal(flashing(tile), false);
  clock.advance(31_000);
  assert.equal(flashing(tile), false, 'the 30 seconds of the earlier ringing do not come back');
});

test('a rest from the PC ends the flashing and clears its timers', () => {
  const { tile } = tileOf();
  show(tile, up('Pizza'));
  show(tile, { state: 'TIMER_STATE_RESTING', name: 'Pizza', lengthMs: 600_000, leftMs: 0 });
  assert.equal(flashing(tile), false);
  assert.equal(clock.pending(), 0);
});

test('halt() clears every timer the tile has set, and the page does not change after it', () => {
  const { tile } = tileOf();
  show(tile, up('Pizza'));
  tile.halt();
  assert.equal(clock.pending(), 0);
  clock.advance(60_000);
  assert.equal(flashing(tile), false, 'halt() ends the flashing, and nothing runs after it');
});
