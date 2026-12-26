// The sheet "Row at the top": the cells the PC can show on this phone, each with a handle and a switch. Changes are kept on
// this device (drawerdeck.row) and shown at once. Alerts stays first: it can be switched off, not moved.
import { batteryOf, limitsOf } from '../pc/model.js';
import { CELL_NAMES, ROW_KEY, listedCells } from './row-model.js';
import { openOrderSheet } from './order-sheet.js';

/** `order()` is the row now; `change(next)` takes the new row (the Deck repaints it). Returns close(). */
export function openRowEdit({ root, storage, kept, pcNow = Date.now(), order, change }) {
  const facts = {
    laptop: Boolean(batteryOf(kept.system)),
    providers: limitsOf(kept.usage, pcNow).map((p) => p.id),
  };
  const shown = listedCells(order(), facts);
  return openOrderSheet({
    root,
    title: 'Row at the top',
    intro: 'Drag to change the order. Switch off what you do not want.',
    rows: shown.map((c) => ({ id: c.id, name: CELL_NAMES[c.id], note: c.id === 'alerts' ? 'Always first' : '', on: c.on, fixed: c.id === 'alerts' })),
    onChange: (list) => {
      // the cells this sheet does not list keep their place and switch; the listed ones take the new order
      const queue = list.map(({ id, on }) => ({ id, on }));
      const next = order().map((c) => (shown.some((s) => s.id === c.id) ? queue.shift() : c));
      try { storage.setItem(ROW_KEY, JSON.stringify(next)); } catch { /* not kept this time */ }
      change(next);
    },
  });
}
