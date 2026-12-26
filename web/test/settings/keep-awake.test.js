import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createKeepAwake, KEEP_AWAKE_KEY } from '../../public/js/settings/keep-awake.js';

// The page: a touch runs the document's capture listeners first, then reaches its target; a target that stops the
// event keeps it from the bubble listeners only, as in a browser. `touching` is true while a touch is being handled.
class FakeDoc extends EventTarget {
  constructor(visible = true) {
    super();
    this.visibilityState = visible ? 'visible' : 'hidden';
    this.touching = false;
    this.captures = new Map();
  }
  addEventListener(type, fn, options) {
    if (options === true || options?.capture) {
      if (!this.captures.has(type)) this.captures.set(type, []);
      this.captures.get(type).push(fn);
      return;
    }
    super.addEventListener(type, fn, options);
  }
  touch(type = 'touchend', { stopAtTarget = false } = {}) {
    const event = new Event(type, { bubbles: true });
    this.touching = true;
    try {
      for (const fn of this.captures.get(type) ?? []) fn(event);
      if (!stopAtTarget) this.dispatchEvent(event);
    } finally {
      this.touching = false;
    }
  }
}

// A lock the fake browser hands out: it is held until released, and a release by the browser fires its event.
class FakeLock extends EventTarget {
  constructor() {
    super();
    this.released = false;
  }
  release() {
    if (!this.released) {
      this.released = true;
      this.dispatchEvent(new Event('release'));
    }
    return Promise.resolve();
  }
}

// WebKit's rule: the first request of a page is refused unless it is made during a touch; once the page has been
// granted, later requests need none. Android grants at once. The browser answers when the test calls answerAll().
function fakeWakeLock(doc, { grantsAlways = false } = {}) {
  const asks = [];
  let granted = false;
  const nav = {
    wakeLock: {
      request(type) {
        assert.equal(type, 'screen');
        const verdict = grantsAlways || granted || doc.touching ? 'granted' : 'refused';
        let resolve, reject;
        const promise = new Promise((res, rej) => { resolve = res; reject = rej; });
        const ask = {
          verdict,
          lock: new FakeLock(),
          answered: false,
          got: false,
          answer() {
            if (verdict === 'granted') {
              granted = true;
              ask.got = true;
              resolve(ask.lock);
            } else {
              reject(new Error('Permission was denied'));
            }
          },
          promise,
        };
        asks.push(ask);
        return promise;
      },
    },
  };
  return {
    nav,
    asks,
    answerAll() {
      for (const ask of asks) {
        if (!ask.answered) {
          ask.answered = true;
          ask.answer();
        }
      }
    },
    // the locks that are held now: granted and not released
    held: () => asks.filter((ask) => ask.got && !ask.lock.released).length,
  };
}

// Runs fn as the page does when a touch comes in: a request made inside it is granted.
function during(doc, fn) {
  doc.touching = true;
  try {
    fn();
  } finally {
    doc.touching = false;
  }
}

function show(doc, state) {
  doc.visibilityState = state;
  doc.dispatchEvent(new Event('visibilitychange'));
}

function fakeStorage(initial = null) {
  const values = new Map(initial === null ? [] : [[KEEP_AWAKE_KEY, initial]]);
  return {
    getItem: (key) => (values.has(key) ? values.get(key) : null),
    setItem: (key, value) => { values.set(key, String(value)); },
  };
}

// Lets the promises of the fake browser run.
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

test('keep awake: the switch is on by default', () => {
  const doc = new FakeDoc();
  const keep = createKeepAwake({ doc, nav: fakeWakeLock(doc).nav, storage: fakeStorage() });
  assert.equal(keep.supported, true);
  assert.equal(keep.on(), true);
});

test('keep awake: opened and never touched, the lock is refused and not asked again on a timer', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  keep.connected(true);
  assert.equal(wake.asks.length, 1);
  wake.answerAll();
  await settle();
  assert.equal(keep.refused(), true);
  await settle();
  await settle();
  assert.equal(wake.asks.length, 1, 'no retry without a touch');
  assert.equal(wake.held(), 0);
});

test('keep awake: the first touch gives the lock', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  keep.connected(true);
  wake.answerAll();
  await settle();
  doc.touch('touchend');
  assert.equal(wake.asks.length, 2);
  wake.answerAll();
  await settle();
  assert.equal(keep.refused(), false);
  assert.equal(wake.held(), 1);
});

test('keep awake: a click is a touch too', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  keep.connected(true);
  wake.answerAll();
  await settle();
  doc.touch('click');
  wake.answerAll();
  await settle();
  assert.equal(wake.held(), 1);
});

test('keep awake: a touch on something that stops the event still counts', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  keep.connected(true);
  wake.answerAll();
  await settle();
  doc.touch('touchend', { stopAtTarget: true });
  assert.equal(wake.asks.length, 2);
  wake.answerAll();
  await settle();
  assert.equal(wake.held(), 1);
});

test('keep awake: a request refused while a touch came is asked once more at once, and no more for that touch', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  keep.connected(true);
  assert.equal(wake.asks.length, 1, 'the first request is on its way, no touch yet');
  doc.touch('touchend');   // a touch while that request is on its way
  assert.equal(wake.asks.length, 1, 'never two at once');
  wake.answerAll();
  await settle();
  assert.equal(wake.asks.length, 2, 'refused: asked once more at once');
  assert.equal(keep.refused(), true);
  wake.answerAll();
  await settle();
  await settle();
  assert.equal(wake.asks.length, 2, 'the touch was used up: no third request');
  doc.touch('touchend');
  assert.equal(wake.asks.length, 3);
  wake.answerAll();
  await settle();
  assert.equal(keep.refused(), false);
  assert.equal(wake.held(), 1);
});

test('keep awake: refusals are told to the subscribers', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  let told = 0;
  keep.subscribe(() => { told += 1; });
  keep.connected(true);
  wake.answerAll();
  await settle();
  assert.equal(keep.refused(), true);
  assert.equal(told > 0, true);
});

test('keep awake: hidden and visible again holds the lock again without a touch', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  keep.connected(true);
  wake.answerAll();
  await settle();
  doc.touch('touchend');
  wake.answerAll();
  await settle();
  assert.equal(wake.held(), 1);

  show(doc, 'hidden');
  assert.equal(wake.held(), 0);

  show(doc, 'visible');
  assert.equal(wake.asks.length, 3);
  assert.equal(wake.asks[2].verdict, 'granted', 'the page was granted before');
  wake.answerAll();
  await settle();
  assert.equal(wake.held(), 1);
});

test('keep awake: the browser takes the lock away while hidden, and it is taken again when visible', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  keep.connected(true);
  wake.answerAll();
  await settle();
  doc.touch('touchend');
  wake.answerAll();
  await settle();

  show(doc, 'hidden');
  wake.asks[1].lock.release();   // what the browser does by itself
  await settle();
  assert.equal(wake.asks.length, 2, 'nothing is asked while hidden');

  show(doc, 'visible');
  assert.equal(wake.asks.length, 3);
  wake.answerAll();
  await settle();
  assert.equal(wake.held(), 1);
});

test('keep awake: a lock whose released is true without an event counts as not held, and is asked again at the next touch', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  keep.connected(true);
  wake.answerAll();
  await settle();
  doc.touch('touchend');
  wake.answerAll();
  await settle();
  assert.equal(wake.held(), 1);

  wake.asks[1].lock.released = true;   // taken away with no event
  await settle();
  assert.equal(wake.asks.length, 2, 'nothing is asked without a touch');
  assert.equal(wake.held(), 0);

  doc.touch('touchend');
  assert.equal(wake.asks.length, 3);
  wake.answerAll();
  await settle();
  assert.equal(wake.held(), 1);
});

test('keep awake: Android grants at once: one request, and no second one at a touch', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc, { grantsAlways: true });
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  keep.connected(true);
  wake.answerAll();
  await settle();
  assert.equal(wake.held(), 1);
  doc.touch('touchend');
  doc.touch('click');
  await settle();
  assert.equal(wake.asks.length, 1);
  assert.equal(wake.held(), 1);
  assert.equal(keep.refused(), false);
});

test('keep awake: switched off, hidden or the PC away lets the lock go', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  keep.connected(true);
  wake.answerAll();
  await settle();
  doc.touch('touchend');
  wake.answerAll();
  await settle();

  show(doc, 'hidden');
  assert.equal(wake.held(), 0);

  show(doc, 'visible');
  wake.answerAll();
  await settle();
  assert.equal(wake.held(), 1);

  keep.set(false);
  assert.equal(wake.held(), 0);

  keep.set(true);
  wake.answerAll();
  await settle();
  assert.equal(wake.held(), 1);

  keep.connected(false);
  assert.equal(wake.held(), 0);
});

test('keep awake: switched off while a request is on its way releases the lock as it arrives', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  during(doc, () => keep.connected(true));
  keep.set(false);
  wake.answerAll();
  await settle();
  assert.equal(wake.asks[0].lock.released, true);
  assert.equal(wake.held(), 0);
});

test('keep awake: hidden while a request is on its way releases the lock as it arrives', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  during(doc, () => keep.connected(true));
  show(doc, 'hidden');
  wake.answerAll();
  await settle();
  assert.equal(wake.held(), 0);
});

test('keep awake: a second connected(true) asks no second time, also while the first request is on its way', async () => {
  const doc = new FakeDoc();
  const wake = fakeWakeLock(doc);
  const keep = createKeepAwake({ doc, nav: wake.nav, storage: fakeStorage() });
  doc.touch('touchend');   // a touch before the PC connects asks for nothing
  assert.equal(wake.asks.length, 0);
  during(doc, () => {
    keep.connected(true);
    keep.connected(true);
  });
  assert.equal(wake.asks.length, 1);
  wake.answerAll();
  await settle();
  keep.connected(true);
  assert.equal(wake.asks.length, 1);
  assert.equal(wake.held(), 1);
});

test('keep awake: a browser without a screen wake lock has no switch and does nothing', async () => {
  const storage = fakeStorage();
  const keep = createKeepAwake({ doc: new FakeDoc(), nav: {}, storage });
  assert.equal(keep.supported, false);
  keep.connected(true);
  keep.set(false);
  await settle();
  assert.equal(storage.getItem(KEEP_AWAKE_KEY), null);
});

test('keep awake: the choice is kept in the browser, and an unreadable one means on', () => {
  const doc = new FakeDoc();
  const storage = fakeStorage();
  createKeepAwake({ doc, nav: fakeWakeLock(doc).nav, storage }).set(false);
  assert.equal(createKeepAwake({ doc, nav: fakeWakeLock(doc).nav, storage }).on(), false);

  const broken = fakeStorage('{not json');
  assert.equal(createKeepAwake({ doc, nav: fakeWakeLock(doc).nav, storage: broken }).on(), true);
});

test('keep awake: blocked storage keeps the choice for this visit only', () => {
  const doc = new FakeDoc();
  const blocked = {
    getItem() { throw new Error('blocked'); },
    setItem() { throw new Error('blocked'); },
  };
  const keep = createKeepAwake({ doc, nav: fakeWakeLock(doc).nav, storage: blocked });
  assert.equal(keep.on(), true);
  keep.set(false);
  assert.equal(keep.on(), false);
});
