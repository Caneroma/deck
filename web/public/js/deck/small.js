// What stands on a small tile (a 1x1 key on a phone): how many lines its name takes, and how the words of a name are
// put on those lines. A tile of 66 px and more has two lines; under that one. A name that takes two lines has its words
// split as many as fit on the first line and all the rest on the second, the second cut with "…" when too long (a word
// too long for the tile is cut, never broken). Pure: tested in web/test/deck/small-tiles.test.js.

/** How many lines the name of a 1x1 tile of `tile` px has: 2 from 66 px, else 1. */
export function linesFor(tile) {
  return tile >= 66 ? 2 : 1;
}

/**
 * The words of a name on its lines, as indexes into `widths` (the width of each word, `space` the width of a space, `room`
 * the width of the line, `lines` how many there may be). The last line takes all the words that are left.
 */
export function splitLines(widths, { space, room, lines }) {
  const rows = [];
  let row = [], used = 0;
  widths.forEach((w, i) => {
    const grown = row.length ? used + space + w : w;
    if (row.length && grown > room && rows.length + 1 < lines) {
      rows.push(row);
      row = [i];
      used = w;
    } else {
      row.push(i);
      used = grown;
    }
  });
  if (row.length) rows.push(row);
  return rows;
}

/**
 * What a 1x1 key shows of its name and its state. `state` is 'none' (nothing under the name), 'lamp' (On or Off alone) or
 * 'word' (any other word, or a time). On a tile under 100 px (a phone's): a lamp may give way to a second line of name,
 * since the lamp says it; a word never does, so its name has one line and the word stands under it. On a tile of 100 px
 * and more two lines and the state are kept when `fits` (they fit the tile), else one line of name, with the state.
 */
export function nameLayout({ tile, state, fits }) {
  const small = tile < 100;
  if (small) {
    if (state === 'none') return { lines: linesFor(tile), state: false };
    if (state === 'lamp') return linesFor(tile) === 2 ? { lines: 2, state: false } : { lines: 1, state: true };
    return { lines: 1, state: true };
  }
  if (state === 'none') return { lines: fits ? 2 : 1, state: false };
  return { lines: fits ? 2 : 1, state: true };
}

/** The state of a key: 'none', 'lamp' (only On or Off) or 'word' (any other word, or a time). */
export function stateKind({ word = '', time = '' }) {
  if (!word && !time) return 'none';
  if (!time && (word === 'On' || word === 'Off')) return 'lamp';
  return 'word';
}
