// The order and switches of a list the person arranges (the row at the top, the tablet's right side): kept as JSON on this
// device, read back with unknown names and repeats left out, a new name put at its usual place, and moved or switched
// without touching the rest. A first place (`first`) can be fixed: that item cannot be moved and stays first. Pure.
// Tested through web/test/deck/row-model.test.js and web/test/deck/side-model.test.js.

/** The list as it was stored: [{ id, on }] in order. Null when the text is not a list. */
export function parseOrder(text) {
  if (typeof text !== 'string') return null;
  try {
    const list = JSON.parse(text);
    return Array.isArray(list) ? list : null;
  } catch {
    return null;
  }
}

/** The order to show. `cells` is the usual order, `onByDefault` a Set of the ids on by default, `first` the id that stays first (or null). */
export function mergeOrder(stored, cells, onByDefault, first) {
  const out = [];
  const seen = new Set();
  for (const entry of Array.isArray(stored) ? stored : []) {
    const id = entry?.id;
    if (!cells.includes(id) || seen.has(id)) continue;
    seen.add(id);
    out.push({ id, on: typeof entry.on === 'boolean' ? entry.on : onByDefault.has(id) });
  }
  for (const id of cells) {
    if (seen.has(id)) continue;
    const before = cells.slice(0, cells.indexOf(id)).reverse().find((c) => seen.has(c));
    const at = before === undefined ? 0 : out.findIndex((c) => c.id === before) + 1;
    out.splice(at, 0, { id, on: onByDefault.has(id) });
    seen.add(id);
  }
  const fixed = out.findIndex((c) => c.id === first);
  if (first && fixed > 0) out.unshift(...out.splice(fixed, 1));
  return out;
}

/** The order with one item moved by `step` (-1 up, 1 down). The fixed first item does not move, and nothing goes before it. */
export function moveIn(order, id, step, first) {
  const at = order.findIndex((c) => c.id === id);
  const to = at + step;
  const floor = first && order[0]?.id === first ? 1 : 0;
  if (at < 0 || id === first || to < floor || to >= order.length) return order.slice();
  const next = order.slice();
  [next[at], next[to]] = [next[to], next[at]];
  return next;
}

/** The order with one item switched on or off. */
export function setOnIn(order, id, on) {
  return order.map((c) => (c.id === id ? { ...c, on: Boolean(on) } : c));
}
