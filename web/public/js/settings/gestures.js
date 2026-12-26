// The Gestures sheet, from Settings ("Show"): the gestures this device may use, in the table of gestures-list.js, with a small
// drawing at the left of each. On a phone one column; on a tablet (and a phone on its side) two. The drawings move once when the
// sheet opens and when a row is tapped; with reduced motion they stand still (CSS). "Change" on the three-finger row closes this
// sheet and calls onChange, which opens the Three fingers sheet; onClose runs only when the sheet is closed otherwise.
import { h, button, sheet } from '../look/core.js';
import { gesturesShown } from './gestures-list.js';
import { gestureArt } from './gestures-art.js';

// a drawing plays its one movement again: the class goes and comes back in the next frame
function play(el) {
  el.classList.remove('play');
  void el.offsetWidth;
  el.classList.add('play');
}

/** Opens the sheet over `root`. `enabled()` gives the page ids the PC allows now. Returns its close. */
export function openGesturesSheet({ root, enabled = () => [], onChange = () => {}, onClose = () => {} }) {
  let shut = () => {};
  let changing = false;
  const rows = [];   // the drawings, to play once when the sheet opens
  const drawingOf = (gesture) => {
    const art = gestureArt(gesture.drawing);
    const pic = art.icon ? h('span', { class: 'gest-ic gest-pic', 'aria-hidden': 'true', icon: art.icon }) : h('span', { class: 'gest-ic', 'aria-hidden': 'true' });
    if (art.html) pic.innerHTML = art.html;
    return pic;
  };
  const rowOf = (gesture) => {
    const pic = drawingOf(gesture);
    const change = gesture.change ? button({ label: 'Change', cls: 'gest-change', tap: () => { changing = true; shut(); onChange(); } }) : null;
    const el = h('div', { class: 'gest-row', onpointerdown: () => play(pic) }, pic, h('span', { class: 't16 gest-words' }, gesture.words), change);
    rows.push(pic);
    return el;
  };
  // the groups in the table's order: on a phone one list in that order (CSS `order`); on a tablet and a phone on its side two
  // columns, each with its own groups (the paper's left and right)
  const groups = gesturesShown(enabled());
  const groupOf = (group, index) => h('div', { class: 'gest-group', '--o': String(index) }, h('h3', {}, group.name), group.gestures.map(rowOf));
  const column = (side) => h('div', { class: `gest-col col-${side}` }, groups.map((g, i) => (g.column === side ? groupOf(g, i) : null)));
  const body = h('div', { class: 'set gest' },
    h('div', { class: 'set-head' }, h('h2', {}, 'Gestures'), button({ icon: 'x', square: true, title: 'Close', tap: () => shut() })),
    h('p', { class: 'soft gest-sub' }, 'What your fingers can do'),
    h('div', { class: 'gest-cols' }, column('left'), column('right')));
  shut = sheet(root, 'Gestures', body, {
    onClose: () => {
      if (!changing) onClose();
    },
  });
  for (const pic of rows) play(pic);
  return shut;
}
