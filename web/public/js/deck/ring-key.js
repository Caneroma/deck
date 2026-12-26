// The key of a ringing timer, in the row at the top and in the tablet's right side: amber and lit like a waiting alert, with
// the bell and "Tea: tap to stop" (a name cut with dots; the tap words are never cut). A tap ends its ringing and asks the PC
// to stop it; it opens nothing. The words are in deck/timer-model.js (ringKeyWords).
import { h, drawIcon, press } from '../look/core.js';
import { ringKeyWords } from './timer-model.js';

/** The key of one ringing timer ({ macroId, name }); `onTap(macroId)` runs on a tap. */
export function ringKey({ macroId, name }, { onTap = () => {} } = {}) {
  const pic = h('span', { class: 'ic', 'aria-hidden': 'true' });
  drawIcon(pic, 'bell-ringing');
  const words = ringKeyWords(name);
  const el = h('button', { type: 'button', class: 'al hot ringkey' },
    pic, h('span', { class: 'x' }, h('span', { class: 'rn' }, words.who), h('span', { class: 'rt' }, words.rest)));
  el.setAttribute('aria-label', words.label);
  return press(el, { tap: () => onTap(macroId) });
}
