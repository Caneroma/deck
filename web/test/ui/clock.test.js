import { test } from 'node:test';
import assert from 'node:assert/strict';
import { clockText, timeValue, msToNextMinute, createClock } from '../../public/js/ui/clock.js';

// A fake page: a document that can be hidden, a node that takes the text, and timers that run only when the test says so.
function fakeWorld(start) {
  const doc = new EventTarget();
  doc.hidden = false;
  let clock = start;   // epoch ms
  const timers = new Map();
  let next = 1;
  const world = {
    doc,
    node: { textContent: '', attrs: {}, setAttribute(k, v) { this.attrs[k] = v; } },
    now: () => new Date(clock),
    later: (fn, ms) => { const id = next++; timers.set(id, { fn, due: clock + ms }); return id; },
    cancel: (id) => { timers.delete(id); },
    timers,
    // moves the device's clock on, and runs the timers that are due, in order
    advance(ms) {
      const end = clock + ms;
      for (;;) {
        const due = [...timers.entries()].filter(([, t]) => t.due <= end).sort((a, b) => a[1].due - b[1].due)[0];
        if (!due) break;
        clock = due[1].due;
        timers.delete(due[0]);
        due[1].fn();
      }
      clock = end;
    },
    hide() { doc.hidden = true; doc.dispatchEvent(new Event('visibilitychange')); },
    show() { doc.hidden = false; doc.dispatchEvent(new Event('visibilitychange')); },
  };
  return world;
}

const at = (h, m, s = 0) => new Date(2026, 11, 26, h, m, s).getTime();

test('the time is the device time as the device sets it, and the value is the same time as HH:MM', () => {
  const d = new Date(2026, 11, 26, 16, 5);
  assert.equal(clockText(d), new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' }).format(d));
  assert.match(clockText(d), /4:05|16:05/);
  assert.equal(timeValue(d), '16:05');
  assert.equal(timeValue(new Date(2026, 11, 26, 7, 5)), '07:05');
});

test('the next wake-up is the next full minute, and a full minute counts as a minute away', () => {
  assert.equal(msToNextMinute(at(10, 0, 0)), 60_000);
  assert.equal(msToNextMinute(at(10, 0, 30)), 30_000);
  assert.equal(msToNextMinute(at(10, 0, 59)), 1_000);
});

test('it paints at once and then changes once a minute, not every second', () => {
  const w = fakeWorld(at(10, 0, 30));
  const clock = createClock({ node: w.node, doc: w.doc, now: w.now, later: w.later, cancel: w.cancel });
  clock.start();
  assert.equal(w.node.textContent, clockText(new Date(at(10, 0, 30))));
  assert.equal(w.node.attrs.datetime, '10:00');
  assert.equal(w.timers.size, 1);
  const seen = [];
  const watch = () => seen.push(w.node.attrs.datetime);
  w.advance(29_000);
  watch();
  w.advance(1_000);   // 10:01:00
  watch();
  w.advance(60_000);  // 10:02:00
  watch();
  assert.deepEqual(seen, ['10:00', '10:01', '10:02']);
  clock.destroy();
});

test('while the page is hidden no timer is left, and it paints at once when it comes back', () => {
  const w = fakeWorld(at(10, 0, 0));
  const clock = createClock({ node: w.node, doc: w.doc, now: w.now, later: w.later, cancel: w.cancel });
  clock.start();
  w.hide();
  assert.equal(w.timers.size, 0, 'no timer while hidden');
  w.advance(10 * 60_000);
  w.show();
  assert.equal(w.node.attrs.datetime, '10:10', 'the time is right at once');
  assert.equal(w.timers.size, 1);
  clock.destroy();
});

test('stop leaves no timer, start again paints and arms again, and a second start is harmless', () => {
  const w = fakeWorld(at(8, 0, 0));
  const clock = createClock({ node: w.node, doc: w.doc, now: w.now, later: w.later, cancel: w.cancel });
  clock.start();
  clock.start();
  assert.equal(w.timers.size, 1);
  clock.stop();
  assert.equal(w.timers.size, 0);
  w.advance(5 * 60_000);
  clock.start();
  assert.equal(w.node.attrs.datetime, '08:05');
  assert.equal(w.timers.size, 1);
  clock.destroy();
});

test('a stopped clock does not paint when the page comes back', () => {
  const w = fakeWorld(at(8, 0, 0));
  const clock = createClock({ node: w.node, doc: w.doc, now: w.now, later: w.later, cancel: w.cancel });
  clock.start();
  clock.stop();
  w.advance(3 * 60_000);
  w.show();
  assert.equal(w.node.attrs.datetime, '08:00');
  assert.equal(w.timers.size, 0);
  clock.destroy();
});

test('destroy removes the listener, so a hidden page later does nothing', () => {
  const w = fakeWorld(at(8, 0, 0));
  const clock = createClock({ node: w.node, doc: w.doc, now: w.now, later: w.later, cancel: w.cancel });
  clock.start();
  clock.destroy();
  w.advance(4 * 60_000);
  w.show();
  assert.equal(w.node.attrs.datetime, '08:00');
  assert.equal(w.timers.size, 0);
});
