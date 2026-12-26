// The page from the Home Screen fills an iPhone's whole screen. A fake window tells the rules: it grows and is kept tall; it
// does not grow and the strip stands in its place; a browser tab and Android do nothing; sideways does nothing until upright;
// a page already whole needs nothing; a text field with the focus makes no difference.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createTall } from '../../public/js/ui/tall.js';

const IOS = { supports: (p, v) => p === '-webkit-touch-callout' && v === 'none' };
const ANDROID = { supports: () => false };

// a fake window, page and clock: `grow` is the height the viewport takes when iOS grows it (null: never), `later` the wait
function rig({ inner = 797, screenH = 844, screenW = 390, css = IOS, standalone = true, grow = 844, active = null } = {}) {
  const listeners = new Map();
  const timers = [];
  const classes = new Set();
  const win = {
    innerHeight: inner,
    screen: { height: screenH, width: screenW },
    navigator: { standalone },
    matchMedia: () => ({ matches: standalone }),
    addEventListener: (type, fn) => listeners.set(type, [...(listeners.get(type) ?? []), fn]),
    removeEventListener: (type, fn) => listeners.set(type, (listeners.get(type) ?? []).filter((f) => f !== fn)),
  };
  const root = { classList: { add: (c) => classes.add(c), remove: (c) => classes.delete(c), contains: (c) => classes.has(c) } };
  const doc = { documentElement: root, activeElement: active };
  const tall = createTall({ win, doc, css, wait: (fn, ms) => { const t = { fn, ms, done: false }; timers.push(t); return t; }, clear: (t) => { if (t) t.done = true; } });
  return {
    tall, win, classes, timers,
    fire(type) { for (const fn of [...(listeners.get(type) ?? [])]) fn({}); },
    // the page's height as iOS has it: the wait ends at 1.5 s, and a resize may have come by then
    expire() { for (const t of timers.splice(0)) if (!t.done) t.fn(); },
    setInner(v) { win.innerHeight = v; },
  };
}

test('a page from the Home Screen that does not fill the screen is kept tall when iOS grows it to the screen', () => {
  const r = rig();
  r.tall.start();
  assert.ok(r.classes.has('tall'), 'the page asks for the whole height first');
  assert.equal(r.timers.length, 1, 'it waits for the resize, at most 1.5 s');
  assert.equal(r.timers[0].ms, 1500);
  r.setInner(844);
  r.fire('resize');
  assert.ok(r.classes.has('tall'), 'grown to the screen: tall stays');
  assert.ok(!r.classes.has('strip'));
});

test('a page that does not grow loses tall and gets the strip, which is the white line the tabs stand over', () => {
  const r = rig();
  r.tall.start();
  r.expire();                        // 1.5 s, no resize: the viewport did not grow
  assert.ok(!r.classes.has('tall'), 'tall goes');
  assert.ok(r.classes.has('strip'), 'the strip comes');
});

test('a browser tab does nothing', () => {
  const r = rig({ standalone: false });
  r.tall.start();
  assert.equal(r.classes.size, 0);
  assert.equal(r.timers.length, 0);
});

test('Android, which has no black-translucent status bar, does nothing', () => {
  const r = rig({ css: ANDROID });
  r.tall.start();
  assert.equal(r.classes.size, 0);
  assert.equal(r.timers.length, 0);
});

test('sideways does nothing, and turning back upright looks again', () => {
  const r = rig({ screenH: 390, screenW: 844, inner: 340 });
  r.tall.start();
  assert.equal(r.classes.size, 0, 'the gap is not looked at sideways');
  r.win.screen = { height: 844, width: 390 };
  r.win.innerHeight = 797;
  r.fire('orientationchange');
  assert.ok(r.classes.has('tall'), 'upright again: the page asks for the whole height');
});

test('a page that already fills the screen needs nothing', () => {
  const r = rig({ inner: 844 });
  r.tall.start();
  assert.equal(r.classes.size, 0);
  assert.equal(r.timers.length, 0);
});

test('a text field with the focus makes no difference: the keyboard shortens the page, not the bar', () => {
  const r = rig({ active: { tagName: 'INPUT', isContentEditable: false } });
  r.tall.start();
  assert.equal(r.classes.size, 0, 'innerHeight is not read while a field has the focus');
});

test('after a turn the strip goes once the page fills the screen', () => {
  const r = rig();
  r.tall.start();
  r.expire();                        // strip now
  assert.ok(r.classes.has('strip'));
  r.win.innerHeight = 844;
  r.fire('resize');
  assert.ok(!r.classes.has('strip'), 'the page fills the screen: no strip');
});
