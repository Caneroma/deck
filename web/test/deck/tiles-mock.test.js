// The pretended decks of the tile pictures (core/mock-data.js): the colours are the PC's own hex values, and the
// Everyday deck has no empty row (Music comes later and takes its rows then).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { tilesMacros } from '../../public/js/core/mock-data.js';

test('every colour of the pretended decks is a hex colour as the PC sends it', () => {
  for (const m of tilesMacros().macros) {
    assert.match(m.color, /^#[0-9A-F]{6}$/, `${m.id} has the colour ${m.color}`);
  }
});

test('the Everyday deck has no empty row: its rows run 0, 1, 2 and 3', () => {
  const rows = new Set(tilesMacros().macros.filter((m) => m.group === 'Everyday').map((m) => m.place.row));
  assert.deepEqual([...rows].sort((a, b) => a - b), [0, 1, 2, 3]);
});

test('the Sizes deck has a two-word button whose run fails and one that runs, so the pictures show both words', () => {
  const sizes = tilesMacros().macros.filter((m) => m.group === 'Sizes');
  const { runs, states } = tilesMacros();
  const failed = runs.find((run) => run.endsAs === 'MACRO_RUN_STATE_FAILED');
  assert.ok(failed, 'a run that fails by itself');
  const failing = sizes.find((m) => m.id === failed.macroId);
  assert.ok(failing && failing.label.includes(' '), 'the failing button has two words');
  const open = states.find((st) => st.state === 'SWITCH_STATE_ON' && sizes.some((m) => m.id === st.macroId && m.label.includes(' ') && m.id !== failing.id));
  assert.ok(open, 'a two-word button that runs');
});
