// Which views of the Touchpad and Keyboard page are on show. Both allowed: the tablet shows the pad and the keyboard
// side by side, and the phone shows the one chosen. Only one allowed: that one, and nothing to choose.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { viewsOf } from '../../public/js/touch/views.js';

const BOTH = { touchpad: true, keyboard: true };
const PAD = { touchpad: true, keyboard: false };
const KEYS = { touchpad: false, keyboard: true };

test('both allowed: both views are marked, and the phone shows the pad first', () => {
  assert.deepEqual(viewsOf(BOTH, 0), { both: true, keys: false });
});

test('both allowed: the keyboard is the one the phone shows when it was chosen', () => {
  assert.deepEqual(viewsOf(BOTH, 1), { both: true, keys: true });
});

test('only the pad allowed: the pad, even when the keyboard was chosen before', () => {
  assert.deepEqual(viewsOf(PAD, 1), { both: false, keys: false });
});

test('only the keyboard allowed: the keyboard alone', () => {
  assert.deepEqual(viewsOf(KEYS, 0), { both: false, keys: true });
});

test('nothing allowed: no view', () => {
  assert.deepEqual(viewsOf({ touchpad: false, keyboard: false }, 1), { both: false, keys: false });
});

// The part of the page on show: touchpad, keyboard or numpad. The PC decides which are allowed; the choice is kept on the device.
import { effectivePart, readPart, writePart, PART_KEY } from '../../public/js/touch/views.js';
import { memoryStorage } from '../../public/js/core/persist.js';

test('the chosen part stands when the PC allows it', () => {
  assert.equal(effectivePart('numpad', BOTH), 'numpad');
  assert.equal(effectivePart('keyboard', BOTH), 'keyboard');
  assert.equal(effectivePart('touchpad', BOTH), 'touchpad');
});

test('without the touchpad allowed, the touchpad part is the keyboard', () => {
  assert.equal(effectivePart('touchpad', KEYS), 'keyboard');
  assert.equal(effectivePart('numpad', KEYS), 'numpad');
});

test('without the keyboard allowed, the keyboard and the numpad are not there: the touchpad is', () => {
  assert.equal(effectivePart('numpad', PAD), 'touchpad');
  assert.equal(effectivePart('keyboard', PAD), 'touchpad');
});

test('the part is kept on the device, and a stored value that is not a part is the touchpad', () => {
  const storage = memoryStorage();
  assert.equal(readPart(storage), 'touchpad');
  writePart(storage, 'numpad');
  assert.equal(storage.getItem(PART_KEY), '"numpad"');
  assert.equal(readPart(storage), 'numpad');
  storage.setItem(PART_KEY, '"mouse"');
  assert.equal(readPart(storage), 'touchpad');
  storage.setItem(PART_KEY, '{not json');
  assert.equal(readPart(storage), 'touchpad');
});
