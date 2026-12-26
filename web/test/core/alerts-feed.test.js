// The alerts stream is watched while the page is seen, on every page, and let go when it is hidden. Fake store and page.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createAlertFeed } from '../../public/js/core/alerts.js';

function fakes(visibility = 'visible') {
  const calls = [];
  const listeners = new Map();
  const doc = {
    visibilityState: visibility,
    addEventListener: (type, fn) => listeners.set(type, fn),
    removeEventListener: (type) => listeners.delete(type),
  };
  const store = {
    watch: (stream) => calls.push(['watch', stream]),
    unwatch: (stream) => calls.push(['unwatch', stream]),
  };
  return { calls, doc, store, change(state) { doc.visibilityState = state; listeners.get('visibilitychange')?.(); } };
}

test('the alerts are watched while the page is seen, and let go when it is hidden', () => {
  const f = fakes('visible');
  const feed = createAlertFeed({ store: f.store, doc: f.doc });
  feed.start();
  assert.deepEqual(f.calls, [['watch', 'alerts']]);
  f.change('hidden');
  assert.deepEqual(f.calls, [['watch', 'alerts'], ['unwatch', 'alerts']]);
  f.change('visible');
  assert.deepEqual(f.calls.at(-1), ['watch', 'alerts']);
});

test('a page that starts hidden watches nothing until it is seen', () => {
  const f = fakes('hidden');
  const feed = createAlertFeed({ store: f.store, doc: f.doc });
  feed.start();
  assert.deepEqual(f.calls, []);
  f.change('visible');
  assert.deepEqual(f.calls, [['watch', 'alerts']]);
});

test('stop lets the stream go once and ignores later changes of the page', () => {
  const f = fakes('visible');
  const feed = createAlertFeed({ store: f.store, doc: f.doc });
  feed.start();
  feed.stop();
  f.change('hidden');
  f.change('visible');
  assert.deepEqual(f.calls, [['watch', 'alerts'], ['unwatch', 'alerts']]);
});
