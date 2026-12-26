// A sheet to choose and order a list of things, each with a handle and a switch: the row at the top of a phone (row-edit.js)
// and the tablet's right side (side-edit.js). Drag a handle to move its row, or focus the handle and press up and down; the
// switch shows or hides it. A fixed row (Alerts in the row) cannot be moved, only switched. `onChange(list)` gets
// [{ id, on }] in the order now, after each change. The sheet is the look of a sheet; the rows are the look of a choice.
import { h, toggle, sheet } from '../look/core.js';

/** rows: [{ id, name, note, on, fixed }] in the order shown. Returns close(). */
export function openOrderSheet({ root, title, intro = '', rows, onChange = () => {}, onClose }) {
  const list = h('div', { class: 'olist' });
  const emit = () => onChange([...list.children].map((el) => ({ id: el.dataset.id, on: el.isOn })));
  list.append(...rows.map((row) => orderRow(row, emit)));
  const kids = [h('h2', {}, title)];
  if (intro) kids.push(h('p', { class: 'soft intro' }, intro));
  const body = h('div', { class: 'osheet' }, ...kids, list);
  return sheet(root, title, body, { onClose });
}

// One row: handle, name and note, switch. The row's element carries its switch state as `isOn`.
function orderRow({ id, name, note = '', on, fixed = false }, emit) {
  const el = h('div', { class: 'pick', 'data-id': id });
  el.isOn = Boolean(on);
  const grip = h('button', { type: 'button', class: 'grip', 'aria-label': `Move ${name}`, 'aria-disabled': String(fixed) }, '⋮⋮');
  const sw = toggle({ label: name, get: () => el.isOn, set: (v) => { el.isOn = v; emit(); } });
  el.append(grip, h('span', { class: 'nm2' }, name), h('span', { class: 'sl soft' }, note), sw);
  if (fixed) return el;
  const move = (dir) => {
    const next = dir < 0 ? el.previousElementSibling : el.nextElementSibling;
    if (!next) return;
    if (dir < 0) next.before(el); else next.after(el);
    grip.focus({ preventScroll: true });
    emit();
  };
  grip.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') { e.preventDefault(); move(e.key === 'ArrowUp' ? -1 : 1); }
  });
  let dragging = false;
  grip.addEventListener('pointerdown', (e) => {
    dragging = true;
    grip.setPointerCapture(e.pointerId);
    el.classList.add('drag');
  });
  // the row moves past a neighbour when the finger passes the middle of it
  grip.addEventListener('pointermove', (e) => {
    if (!dragging) return;
    const prev = el.previousElementSibling, next = el.nextElementSibling;
    if (prev && e.clientY < prev.getBoundingClientRect().top + prev.offsetHeight / 2) move(-1);
    else if (next && e.clientY > next.getBoundingClientRect().top + next.offsetHeight / 2) move(1);
  });
  const stop = () => {
    if (!dragging) return;
    dragging = false;
    el.classList.remove('drag');
  };
  grip.addEventListener('pointerup', stop);
  grip.addEventListener('pointercancel', stop);
  return el;
}
