// What each three-finger gesture does, kept on this device under drawerdeck.three. Each gesture has one action; a stored
// value that is not a known action is the default for that gesture.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { THREE_KEY, THREE_ROWS, THREE_ACTIONS, THREE_DEFAULTS, sanitizeThree, readThree, createThreePrefs, actionOf } from '../../public/js/touch/three-prefs.js';
import { memoryStorage } from '../../public/js/core/persist.js';

test('the key is drawerdeck.three, and the five rows are up, down, left, right and tap', () => {
  assert.equal(THREE_KEY, 'drawerdeck.three');
  assert.deepEqual(THREE_ROWS.map((r) => r.dir), ['up', 'down', 'left', 'right', 'tap']);
});

test('the defaults are All windows, Show the desktop, Previous desktop, Next desktop and Middle click', () => {
  assert.deepEqual(THREE_DEFAULTS, { up: 'all-windows', down: 'show-desktop', left: 'previous-desktop', right: 'next-desktop', tap: 'middle-click' });
  assert.deepEqual(sanitizeThree(null), THREE_DEFAULTS);
});

test('every action has the name the sheet shows, and the desktop ones name a host action', () => {
  const names = THREE_ACTIONS.map((a) => a.name);
  assert.deepEqual(names, ['All windows', 'Show the desktop', 'Next desktop', 'Previous desktop', 'Switch programs', 'Play or pause', 'Middle click', 'Nothing']);
  for (const a of THREE_ACTIONS.filter((a) => a.desktop)) assert.match(a.desktop, /^DESKTOP_ACTION_KIND_[A-Z_]+$/);
});

test('a stored choice that is known is kept, an unknown one falls back to the default for that gesture', () => {
  const kept = sanitizeThree({ up: 'play-pause', left: 'nothing', right: 'made-up', tap: 42 });
  assert.equal(kept.up, 'play-pause');
  assert.equal(kept.left, 'nothing');
  assert.equal(kept.right, THREE_DEFAULTS.right);
  assert.equal(kept.tap, THREE_DEFAULTS.tap);
  assert.equal(kept.down, THREE_DEFAULTS.down);
});

test('the choices are kept on the device and read back, and unreadable storage is the default', () => {
  const storage = memoryStorage();
  assert.deepEqual(readThree(storage), THREE_DEFAULTS);
  const prefs = createThreePrefs(storage);
  prefs.set({ tap: 'nothing' });
  assert.equal(JSON.parse(storage.getItem(THREE_KEY)).tap, 'nothing');
  assert.equal(readThree(storage).tap, 'nothing');
  storage.setItem(THREE_KEY, '{broken');
  assert.deepEqual(readThree(storage), THREE_DEFAULTS);
});

test('a change tells its listeners at once, and an unsubscribed listener hears nothing more', () => {
  const prefs = createThreePrefs(memoryStorage());
  const heard = [];
  const off = prefs.subscribe((now) => heard.push(now.up));
  prefs.set({ up: 'nothing' });
  off();
  prefs.set({ up: 'all-windows' });
  assert.deepEqual(heard, ['nothing']);
});

test('actionOf finds an action by its id, and nothing for an unknown id', () => {
  assert.equal(actionOf('play-pause').name, 'Play or pause');
  assert.equal(actionOf('nope'), undefined);
});

test('each gesture has its picture: three dots with an arrow, and for the tap three dots in a ring', () => {
  for (const row of THREE_ROWS) assert.ok(row.glyph, row.dir);
  assert.equal(THREE_ROWS.find((r) => r.dir === 'tap').glyph, 'ring');
  assert.deepEqual(THREE_ROWS.map((r) => r.glyph), ['up', 'down', 'left', 'right', 'ring']);
});
