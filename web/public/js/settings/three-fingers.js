// The Three fingers sheet, from Settings: five rows, each with its gesture (three dots and an arrow; for the tap, three dots
// in a ring) and the action it does. A row opens the usual list of actions (look/core.js menu); the words stand at the left
// and the arrow at the right end, as on every list button. The choice is kept on this device (touch/three-prefs.js).
import { h, button, menu, setText, sheet } from '../look/core.js';
import { THREE_ACTIONS, THREE_ROWS, actionOf, threePrefs } from '../touch/three-prefs.js';

const TOP_NOTE = "Some phones take a screenshot with three fingers. Turn that off in the phone's settings.";
const ARROWS = Object.freeze({
  up: 'M20 14V3M14 9l6-6 6 6',
  down: 'M20 26v11M14 31l6 6 6-6',
  left: 'M32 33H8M14 27l-6 6 6 6',
  right: 'M8 33h24M26 27l6 6-6 6',
});
const DOTS = '<circle cx="12" cy="20" r="3.5"/><circle cx="20" cy="20" r="3.5"/><circle cx="28" cy="20" r="3.5"/>';

/** The picture of a gesture: three dots with an arrow, or for the tap three dots in a ring (the mock-up's pictures). */
export function gestureGlyph(glyph) {
  const shape = glyph === 'ring' ? '<circle cx="20" cy="20" r="15"/>' : `<path d="${ARROWS[glyph]}"/>`;
  return `<svg viewBox="0 0 40 40" aria-hidden="true"><g fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round">${shape}</g><g fill="currentColor">${DOTS}</g></svg>`;
}

/** Opens the sheet over `root`; `onClose()` runs however it closes. Returns its close. */
export function openThreeSheet({ root, onClose = () => {} }) {
  const rows = THREE_ROWS.map((row) => {
    const nameOf = () => actionOf(threePrefs.get()[row.dir])?.name ?? '';
    const pick = button({ label: nameOf(), cls: 'pick', title: row.label, tap: () => list(row, pick) });
    pick.querySelector('.cap').append(h('span', { class: 'ic', icon: 'caret-down', 'aria-hidden': 'true' }));
    const picture = h('span', { class: 'three-ic', 'aria-hidden': 'true' });
    picture.innerHTML = gestureGlyph(row.glyph);
    const paint = () => setText(pick.querySelector('.lb'), nameOf());
    return { el: h('div', { class: 'setrow three-row' }, picture, h('span', { class: 't16' }, row.label), pick), paint };
  });
  function list(row, trigger) {
    const current = threePrefs.get()[row.dir];
    menu(root, trigger, THREE_ACTIONS.map((a) => ({ name: a.name, chosen: a.id === current })), {
      label: row.label,
      onPick: (i) => { threePrefs.set({ [row.dir]: THREE_ACTIONS[i].id }); },
    });
  }
  const unsubscribe = threePrefs.subscribe(() => rows.forEach((r) => r.paint()));
  let shut = () => {};
  const body = h('div', { class: 'set three' },
    h('div', { class: 'set-head' }, h('h2', {}, 'Three fingers'), button({ icon: 'x', square: true, title: 'Close', tap: () => shut() })),
    rows.map((r) => r.el),
    h('p', { class: 'soft three-note' }, TOP_NOTE));
  shut = sheet(root, 'Three fingers', body, {
    onClose: () => {
      unsubscribe();
      onClose();
    },
  });
  return shut;
}
