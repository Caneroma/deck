// Where the buttons of a deck stand in its grid, without a screen. The PC sends every button its `place` (row and column,
// counted from 0) and its size (`wide` and `high`, in tiles). A page in which a button has no place fills itself: the
// buttons stand in the order the PC lists them, four in a row. Pure: tested in web/test/deck/grid.test.js.

/** The size of a button in tiles: { wide, high }, each at least one. */
export function sizeOf(macro) {
  return { wide: Math.max(1, macro?.wide || 1), high: Math.max(1, macro?.high || 1) };
}

const reading = (a, b) =>
  (a.place.row ?? 0) - (b.place.row ?? 0) || (a.place.column ?? 0) - (b.place.column ?? 0);

/**
 * How `macros` stand in the grid: { macros, places }. `macros` is in the order it is read (row by row). `places` (id ->
 * { row, column }, from 0) is set only when every button has a place; else null, and the page fills itself.
 */
export function arrangementOf(macros) {
  if (macros.length === 0 || !macros.every((m) => m.place)) return { macros, places: null };
  const sorted = [...macros].sort(reading);
  const places = new Map(sorted.map((m) => [m.id, { row: m.place.row ?? 0, column: m.place.column ?? 0 }]));
  return { macros: sorted, places };
}
