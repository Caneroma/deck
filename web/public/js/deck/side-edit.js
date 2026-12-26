// The sheet "Right side": the tablet's sections, each with a handle and a switch. It is opened from the Edit under the column
// and from Settings. A change is kept on this device (drawerdeck.side) and every open column takes it at once (SIDE_EVENT).
import { SIDE_KEY, SIDE_NAMES, sideOrderOf } from './side-model.js';
import { parseOrder } from './order-model.js';
import { openOrderSheet } from './order-sheet.js';

export const SIDE_EVENT = 'drawerdeck-side';   // a change of the right side, on this page

/** The right side as the device keeps it (parsed), in order: with the usual order and the defaults where nothing is stored. */
export function storedSide(storage) {
  let text = null;
  try { text = storage.getItem(SIDE_KEY); } catch { /* blocked: the default */ }
  return sideOrderOf(parseOrder(text));
}

/** Keeps the new order and switches, and tells the columns on this page. */
export function saveSide(storage, list) {
  try { storage.setItem(SIDE_KEY, JSON.stringify(list)); } catch { /* not kept this time */ }
  globalThis.dispatchEvent?.(new Event(SIDE_EVENT));
}

/** Opens the sheet "Right side". Returns close(). `onClose` runs when it shuts (Settings opens again then). */
export function openSideEdit({ root, storage, onClose }) {
  const rows = storedSide(storage).map((c) => ({ id: c.id, name: SIDE_NAMES[c.id], note: '', on: c.on }));
  return openOrderSheet({
    root,
    title: 'Right side',
    intro: 'Drag to change the order. Switch off what you do not want.',
    rows,
    onChange: (list) => saveSide(storage, list),
    onClose,
  });
}
