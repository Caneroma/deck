// The name of a 1x1 key, put on its lines, and what its state is (deck/small.js decides the layout; the words are measured
// with the font the name is set in). Called only when the name, the kind of state or the tiles' size changes, never at
// every paint: deck.js keeps the last result.
import { h, wordsOf } from '../look/core.js';
import { splitLines } from './small.js';
import { stateKind } from './small.js';

let measure = null;   // a canvas context: the width of a word in the name's font

/** The kind of state a key shows: 'none', 'lamp' (only On or Off) or 'word' (any other word, or a time). The time itself
 *  is not read: it changes every second, and nothing else about the key changes with it. */
export function stateKindOf(key) {
  const st = key.querySelector('.st');
  const time = st?.querySelector('.num')?.textContent ?? '';
  const word = [...(st?.children ?? [])].filter((c) => !c.classList.contains('num')).map((c) => c.textContent).join(' ');
  return stateKind({ word: word.trim(), time: time.trim() });
}

/** Puts the name of the 1x1 key `key` on `lines` lines (one or two). Returns how many lines it has. */
export function setSmallName(key, lines) {
  const nm = key.querySelector('.nm');
  const parts = wordsOf(nm.dataset.words ?? '');
  const words = parts.filter((part) => !/\s/.test(part));
  const style = getComputedStyle(nm);
  measure ??= document.createElement('canvas').getContext('2d');
  measure.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
  const widths = words.map((word) => measure.measureText(word).width);
  const rows = splitLines(widths, { space: measure.measureText(' ').width, room: nm.clientWidth, lines });
  nm.replaceChildren(...rows.map((ids) => h('span', { class: 'ln' }, ids.map((i) => words[i]).join(' '))));
  return rows.length;
}
