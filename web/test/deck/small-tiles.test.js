import { test } from 'node:test';
import assert from 'node:assert/strict';
import { splitLines, linesFor, nameLayout, stateKind } from '../../public/js/deck/small.js';
import { wordsOf } from '../../public/js/look/core.js';

test('as many whole words as fit stand on the first line, the rest on the second', () => {
  // "Visual Studio Code" at 66 px: "Visual" fits, "Visual Studio" does not; "Studio Code" is the second line
  assert.deepEqual(splitLines([37, 42, 32], { space: 3.5, room: 66, lines: 2 }), [[0], [1, 2]]);
});

test('a name that fits one line has one line', () => {
  assert.deepEqual(splitLines([37, 42], { space: 3.5, room: 100, lines: 2 }), [[0, 1]]);
});

test('a single word too long for the tile stays on one line: it is cut, not wrapped', () => {
  assert.deepEqual(splitLines([150], { space: 3.5, room: 66, lines: 2 }), [[0]]);
});

test('the second line takes all the rest, however many words there are', () => {
  assert.deepEqual(splitLines([30, 30, 30, 30], { space: 4, room: 66, lines: 2 }), [[0, 1], [2, 3]]);
});

test('one line only: every word on it, the end is cut', () => {
  assert.deepEqual(splitLines([37, 42, 32], { space: 3.5, room: 66, lines: 1 }), [[0, 1, 2]]);
});

test('no words, no lines', () => {
  assert.deepEqual(splitLines([], { space: 3.5, room: 66, lines: 2 }), []);
});

test('a tile of 66 px and more has two lines of name; under 66 one', () => {
  assert.equal(linesFor(84), 2);
  assert.equal(linesFor(66), 2);
  assert.equal(linesFor(65.9), 1);
});

test('a name is split into words and the spaces between them', () => {
  assert.deepEqual(wordsOf('Visual Studio  Code'), ['Visual', ' ', 'Studio', '  ', 'Code']);
  assert.deepEqual(wordsOf('Mail'), ['Mail']);
  assert.deepEqual(wordsOf(''), []);
  assert.deepEqual(wordsOf(undefined), []);
});

test('a two-line name that fails: one line of name, and the word Failed under it', () => {
  assert.deepEqual(nameLayout({ tile: 84, state: 'word', fits: true }), { lines: 1, state: true });
});

test('a two-line name that runs: one line of name, and the time under it', () => {
  assert.deepEqual(nameLayout({ tile: 76, state: 'word', fits: true }), { lines: 1, state: true });
});

test('a two-line name that is On: two lines of name, and the lamp says it, so the state line is left out', () => {
  assert.deepEqual(nameLayout({ tile: 84, state: 'lamp', fits: true }), { lines: 2, state: false });
});

test('back to nothing: two lines of name and no state line', () => {
  assert.deepEqual(nameLayout({ tile: 84, state: 'none', fits: true }), { lines: 2, state: false });
  assert.deepEqual(nameLayout({ tile: 60, state: 'none', fits: true }), { lines: 1, state: false });
});

test('under 66 px one line of name, with its state under it', () => {
  assert.deepEqual(nameLayout({ tile: 60, state: 'lamp', fits: true }), { lines: 1, state: true });
});

test('a tablet tile of 100 px and more: two lines and the state when they fit, else one line of name with the state', () => {
  assert.deepEqual(nameLayout({ tile: 150, state: 'word', fits: true }), { lines: 2, state: true });
  assert.deepEqual(nameLayout({ tile: 150, state: 'word', fits: false }), { lines: 1, state: true });
  assert.deepEqual(nameLayout({ tile: 150, state: 'lamp', fits: false }), { lines: 1, state: true });
  assert.deepEqual(nameLayout({ tile: 150, state: 'none', fits: false }), { lines: 1, state: false });
});

test('the state of a key is none, a lamp (On or Off alone) or a word (anything else, the time included)', () => {
  assert.equal(stateKind({ word: '', time: '' }), 'none');
  assert.equal(stateKind({ word: 'On', time: '' }), 'lamp');
  assert.equal(stateKind({ word: 'Off', time: '' }), 'lamp');
  assert.equal(stateKind({ word: 'Failed', time: '' }), 'word');
  assert.equal(stateKind({ word: 'Running', time: '44:27' }), 'word');
  assert.equal(stateKind({ word: '', time: '44:27' }), 'word');
});
