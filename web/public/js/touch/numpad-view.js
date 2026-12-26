// The numpad's keys on the page. A key sends its host key at the finger's down; held, it repeats (numpad.js), and each
// repeat is a whole press on the PC. Every key is a press (look/core.js): the short buzz, a slide off ends it, and a
// second finger on another key is a second press. The grid is sized to its box by fit().
import { h, press } from '../look/core.js';
import { NUMPAD_KEYS, numpadGrid, startRepeat } from './numpad.js';

const GAP = 8;

/** `send(name)` sends one press of a host key. Returns { el, fit }: el is the box to place, fit() sizes the grid to it. */
export function createNumpadView({ send }) {
  const keys = NUMPAD_KEYS.map((spec) => {
    const el = h('button', {
      type: 'button',
      class: ['key', 'btn', 'np-key', spec.lit && 'lit', spec.op && 'op', spec.bump && 'bump', spec.small && 'small', /^[0-9]$/.test(spec.label) && 'dig']
        .filter(Boolean).join(' '),
      'data-c': spec.color ?? 'slate',
      'aria-label': spec.title ?? spec.label,
      style: `grid-column: ${spec.col} / span ${spec.span ?? 1}; grid-row: ${spec.row} / span ${spec.rows ?? 1};`,
    }, h('span', { class: 'cap' }, spec.icon && h('span', { class: 'ic', icon: spec.icon }), h('span', { class: 'lb' }, spec.label)));
    press(el, { keys: () => { send(spec.key); return startRepeat(() => send(spec.key)); } });
    return el;
  });
  const grid = h('div', { class: 'npgrid', role: 'group', 'aria-label': 'Numpad' }, keys);
  const box = h('div', { class: 'np-box' }, grid);
  function fit() {
    // 44 px at least, 38 on a phone on its side (480 high or less)
    const side = globalThis.matchMedia?.('(max-height: 480px)').matches === true;
    const { width, keyH, rowGap, dot } = numpadGrid({ width: box.clientWidth, height: box.clientHeight, gap: GAP, minKey: side ? 38 : 44 });
    grid.style.width = `${width}px`;
    grid.style.gridTemplateRows = `repeat(6, ${keyH}px)`;
    grid.style.rowGap = `${rowGap}px`;
    grid.classList.toggle('nodot', !dot);
  }
  if (typeof globalThis.ResizeObserver === 'function') new ResizeObserver(fit).observe(box);
  return { el: box, fit };
}
