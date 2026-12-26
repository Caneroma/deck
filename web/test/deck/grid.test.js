import { test } from 'node:test';
import assert from 'node:assert/strict';
import { arrangementOf, sizeOf } from '../../public/js/deck/grid.js';

const macro = (id, place, wide, high) => ({ id, place, wide, high });
const ids = (arrangement) => arrangement.macros.map((m) => m.id);

test('a button without a place keeps the order of the PC and no places: the page fills itself, 4 in a row', () => {
  const shown = arrangementOf([macro('b'), macro('a')]);
  assert.deepEqual(ids(shown), ['b', 'a']);
  assert.equal(shown.places, null);
});

test('one button without a place is enough to fill the whole page', () => {
  const shown = arrangementOf([macro('b', { row: 1, column: 0 }), macro('a')]);
  assert.deepEqual(ids(shown), ['b', 'a']);
  assert.equal(shown.places, null);
});

test('an arranged page stands at its places and is read row by row, then column by column', () => {
  const macros = [macro('low', { row: 2, column: 1 }), macro('second', { row: 0, column: 2 }), macro('first', { row: 0, column: 0 })];
  const shown = arrangementOf(macros);
  assert.deepEqual(ids(shown), ['first', 'second', 'low']);
  assert.deepEqual(shown.places.get('low'), { row: 2, column: 1 });
  assert.deepEqual(shown.places.get('first'), { row: 0, column: 0 });
});

test('a place at the first row and column is kept, even though it is 0', () => {
  const shown = arrangementOf([macro('a', { row: 0, column: 0 }), macro('b', { row: 0, column: 1 })]);
  assert.deepEqual(shown.places.get('a'), { row: 0, column: 0 });
});

test('a page with no buttons arranges to nothing', () => {
  const shown = arrangementOf([]);
  assert.deepEqual(ids(shown), []);
  assert.equal(shown.places, null);
});

test('a size is the tiles across and down, one of each when the PC sends none, never less than one', () => {
  assert.deepEqual(sizeOf(macro('a', null, 2, 2)), { wide: 2, high: 2 });
  assert.deepEqual(sizeOf(macro('b', null, 4, 1)), { wide: 4, high: 1 });
  assert.deepEqual(sizeOf({ id: 'c' }), { wide: 1, high: 1 });
  assert.deepEqual(sizeOf(macro('d', null, 0, 0)), { wide: 1, high: 1 });
});

test('the pretended decks of the pictures fit four columns and no button covers another', async () => {
  const { tilesMacros } = await import('../../public/js/core/mock-data.js');
  const cells = new Set();
  for (const m of tilesMacros().macros) {
    const { wide, high } = sizeOf(m);
    assert.ok(m.place.column + wide <= 4, `${m.id} is wider than the four columns`);
    for (let r = m.place.row; r < m.place.row + high; r += 1) {
      for (let c = m.place.column; c < m.place.column + wide; c += 1) {
        assert.ok(!cells.has(`${m.group}:${r}:${c}`), `${m.id} covers another button at ${r},${c}`);
        cells.add(`${m.group}:${r}:${c}`);
      }
    }
  }
});
