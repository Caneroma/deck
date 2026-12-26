// One alert as a row (the "key" of an alert): its picture in the colour of where it comes from, its words, and the time
// beside them, or "+N" for the others at the front of the row. A waiting alert is amber and lit; the others are sunk and
// grey. A tap is passed on as it is; deck/alerts-sheet.js says what a tap does. Words come from deck/alert-words.js.
import { h, drawIcon, press } from '../look/core.js';
import { alertWords, alertWordsShort, alertTime, alertLook } from './alert-words.js';

/** One alert: its picture in the colour of where it comes from (alertLook: a chat's program, coral for a failure), its words in
 *  the light text, and the time beside them in the soft colour. `time: false` leaves the time out (the row's wide key). A
 *  waiting alert is amber and lit. `short` takes the shorter words (alertWordsShort). `onTap(alert)` runs on a tap. */
export function alertKey(alert, { pcNow = Date.now(), time = true, short = false, onTap = () => {} } = {}) {
  const look = alertLook(alert);
  const pic = h('span', { class: 'ic', 'aria-hidden': 'true' });
  drawIcon(pic, look.icon);
  const words = short ? alertWordsShort(alert) : alertWords(alert);
  const kids = [pic, h('span', { class: 'x' }, words)];
  const when = time ? alertTime(alert.sinceMs, pcNow) : '';
  if (when) kids.push(h('span', { class: 'q' }, when));
  const el = h('button', { type: 'button', class: 'al' + (alert.needsYou ? ' hot' : '') }, ...kids);
  el.style.setProperty('--b', look.colour);
  el.setAttribute('aria-label', [words, when].filter(Boolean).join(', '));
  return press(el, { tap: () => onTap(alert) });
}
