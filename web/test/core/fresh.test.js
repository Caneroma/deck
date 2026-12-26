// The page loads itself again after an update: when the PC's web client is another build than the page has, the page loads
// again at a quiet moment, and only then. Tested with fakes: the reads of version.json, the timers and the state of the hands.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createFresh, quietNow, watchHands } from '../../public/js/core/fresh.js';

// A fake page: each read of version.json answers the next item of `answers` (a build, a missing build, or an error).
function rig({ answers = [], quiet = true } = {}) {
  const reads = [];
  const timers = [];
  let reloads = 0;
  let isQuiet = quiet;
  const read = () => {
    const next = answers.shift();
    reads.push(next);
    if (next instanceof Error) return Promise.reject(next);
    return Promise.resolve(next === undefined ? {} : next);
  };
  const fresh = createFresh({
    read,
    reload: () => { reloads += 1; },
    quiet: () => isQuiet,
    every: 1000,
    wait: (fn, ms) => { timers.push({ fn, ms }); },
  });
  const flush = () => new Promise((r) => setImmediate(r));
  return {
    fresh, reads, timers, flush,
    get reloads() { return reloads; },
    setQuiet(value) { isQuiet = value; },
    tick: async () => { const due = timers.splice(0); for (const t of due) t.fn(); await flush(); },
  };
}

test('a page of the same build as the PC is never loaded again', async () => {
  const r = rig({ answers: [{ build: 'aaaaaaaaaaaaaaaa' }, { build: 'aaaaaaaaaaaaaaaa' }] });
  r.fresh.start();
  await r.flush();
  r.fresh.connected();
  await r.flush();
  await r.tick();
  assert.equal(r.reloads, 0);
});

test('a page of another build loads again when it is quiet, once', async () => {
  const r = rig({ answers: [{ build: 'aaaaaaaaaaaaaaaa' }, { build: 'bbbbbbbbbbbbbbbb' }] });
  r.fresh.start();
  await r.flush();
  r.fresh.connected();
  await r.flush();
  assert.equal(r.reloads, 1);
  assert.equal(r.timers.length, 0, 'no timer is left to load it again');
});

test('another build while a finger or a key is down waits, and loads again at the first quiet second', async () => {
  const r = rig({ answers: [{ build: 'aaaaaaaaaaaaaaaa' }, { build: 'bbbbbbbbbbbbbbbb' }], quiet: false });
  r.fresh.start();
  await r.flush();
  r.fresh.connected();
  await r.flush();
  assert.equal(r.reloads, 0);
  assert.deepEqual(r.timers.map((t) => t.ms), [1000], 'it tries again each second');
  await r.tick();
  assert.equal(r.reloads, 0, 'still busy');
  r.setQuiet(true);
  await r.tick();
  assert.equal(r.reloads, 1);
  assert.equal(r.timers.length, 0);
});

test('a failed read changes nothing: the build kept stays, and no load follows', async () => {
  const r = rig({ answers: [{ build: 'aaaaaaaaaaaaaaaa' }, new Error('offline'), { build: 'aaaaaaaaaaaaaaaa' }] });
  r.fresh.start();
  await r.flush();
  r.fresh.connected();
  await r.flush();
  assert.equal(r.reloads, 0);
  r.fresh.connected();
  await r.flush();
  assert.equal(r.reloads, 0);
});

test('a page that failed its first read takes the first build it reads, and loads only after that', async () => {
  const r = rig({ answers: [new Error('offline'), { build: 'aaaaaaaaaaaaaaaa' }, { build: 'bbbbbbbbbbbbbbbb' }] });
  r.fresh.start();
  await r.flush();
  r.fresh.connected();
  await r.flush();
  assert.equal(r.reloads, 0, 'the first build read is kept, not compared with nothing');
  r.fresh.connected();
  await r.flush();
  assert.equal(r.reloads, 1);
});

test('an older host with no build is never a reason to load again', async () => {
  const r = rig({ answers: [{ name: 'DrawerDeck' }, { name: 'DrawerDeck' }] });
  r.fresh.start();
  await r.flush();
  r.fresh.connected();
  await r.flush();
  assert.equal(r.reloads, 0);
  assert.equal(r.timers.length, 0);
});

test('version.json is read once when the page opens and again each time the connection comes back', async () => {
  const r = rig({ answers: [{ build: 'aaaaaaaaaaaaaaaa' }, { build: 'aaaaaaaaaaaaaaaa' }, { build: 'aaaaaaaaaaaaaaaa' }] });
  r.fresh.start();
  await r.flush();
  assert.equal(r.reads.length, 1);
  r.fresh.connected();
  await r.flush();
  assert.equal(r.reads.length, 2);
});

test('quiet is no finger or key down, no sheet, question, list or text field, and not while pairing', () => {
  const doc = fakeDoc();
  const store = { getState: () => ({ pairing: false }) };
  const target = fakeTarget();
  const hands = watchHands(target);
  assert.equal(quietNow({ doc, store, hands }), true);

  target.dispatch('pointerdown', { pointerId: 3 });
  assert.equal(quietNow({ doc, store, hands }), false, 'a finger is down');
  target.dispatch('pointerup', { pointerId: 3 });
  assert.equal(quietNow({ doc, store, hands }), true);

  target.dispatch('keydown', { code: 'KeyA' });
  assert.equal(quietNow({ doc, store, hands }), false, 'a key is down');
  target.dispatch('keyup', { code: 'KeyA' });

  doc.open = '.sheet';
  assert.equal(quietNow({ doc, store, hands }), false, 'a sheet is open');
  doc.open = null;

  doc.active = { tagName: 'INPUT', isContentEditable: false };
  assert.equal(quietNow({ doc, store, hands }), false, 'a text field has the focus');
  doc.active = null;

  const pairing = { getState: () => ({ pairing: true }) };
  assert.equal(quietNow({ doc, store: pairing, hands }), false, 'pairing');
});

// --- fakes for the hands and the page ---------------------------------------------------------

function fakeTarget() {
  const handlers = new Map();
  return {
    addEventListener(type, fn, options) {
      const capture = options === true || options?.capture === true;
      handlers.set(type, [...(handlers.get(type) ?? []), { fn, capture }]);
    },
    // a stopped event still reaches the capture listeners first, as in a browser
    dispatch(type, event) { for (const { fn } of handlers.get(type) ?? []) fn(event); },
    listeners(type) { return handlers.get(type) ?? []; },
  };
}

function fakeDoc() {
  return {
    open: null, active: null, hidden: [],
    addEventListener(type, fn) { if (type === 'visibilitychange') this.hidden.push(fn); },
    get activeElement() { return this.active; },
    querySelector(selector) { return this.open && selector.includes(this.open) ? {} : null; },
  };
}

test('fingers are counted in the capture phase, so a control that stops the event further down does not hide them', () => {
  const target = fakeTarget();
  watchHands(target);
  for (const type of ['pointerdown', 'pointerup', 'keydown', 'keyup']) {
    assert.ok(target.listeners(type).every((l) => l.capture === true), `${type} listens in the capture phase`);
  }
});

test('a finger or key whose end was never heard does not hold the page: blur and a hidden page empty the set', () => {
  const target = fakeTarget();
  const doc = fakeDoc();
  const hands = watchHands(target, doc);
  target.dispatch('pointerdown', { pointerId: 1 });
  target.dispatch('keydown', { code: 'KeyB' });
  assert.equal(hands.size(), 2);
  target.dispatch('blur', {});
  assert.equal(hands.size(), 0, 'a window that loses focus lets go of everything');
  target.dispatch('pointerdown', { pointerId: 2 });
  for (const fn of doc.hidden) fn({});
  assert.equal(hands.size(), 0, 'a page that is hidden lets go of everything');
});
