// The AI limits tile (2 by 1) on the Deck: sunk, as the resting timer is, because it only shows. Its head is the program's
// name and, at the right, "resets in". One line for each limit: the period at the left ("5 hours", "Week", "Month"), the used
// percent and the time until its reset at the right, and a meter under the line in the colour of the service. One limit alone
// is large. Below 400 wide the period is "5 h" and the time "1 h 48". The numbers are the PC's (pc/model.js); out-of-date numbers
// are grey and have no time. Not a button: no press, and it has `role="group"` with the whole sentence as its name.
import { h, setText } from '../look/core.js';
import { paintLimit } from '../pc/parts.js';
import { aiService } from '../pc/model.js';
import { limitTileOf, limitSentence, shortNote, rowWordsOf } from './tiles-model.js';

const NARROW_BELOW = 400;   // CSS px: the phones this narrow say "5 h" and "1 h 48"
const PHONE_BELOW = 600;    // CSS px: under this the tile is a phone's, with the short group words ("Gemini 5 h")
const TWO_ROWS_BELOW = 340; // a phone of 320 wide has room for two periods, not three

const overflows = (el) => el.scrollWidth > el.clientWidth + 1;

/** `paint({ provider, usage, pcNow, allowed, label })` paints it from the PC's usage news. Returns { el, paint }. */
export function createLimitsTile() {
  const hd = h('b', { class: 'hd' }), rs = h('span', { class: 'rs' }, 'resets in');
  const body = h('div', { class: 'cells' });
  const el = h('div', { class: 'key own lims', role: 'group' }, h('div', { class: 'face' }, h('div', { class: 'lhead' }, hd, rs), body));
  let sig = '';

  function paint({ provider, usage, pcNow, allowed, label }) {
    const width = globalThis.innerWidth, narrow = width < NARROW_BELOW;
    const tile = limitTileOf({ provider, usage, pcNow, allowed, label, most: width < TWO_ROWS_BELOW ? 2 : 3 });
    // the rows are made again only when their periods, groups or words change; the numbers and times move in place
    const multi = tile.rows.some((r) => r.group), phone = width < PHONE_BELOW, opts = { multi, phone, narrow };
    const next = JSON.stringify([tile.head, tile.note, narrow, phone, multi, tile.rows.map((r) => [r.key, r.period, r.group])]);
    if (next !== sig) {
      sig = next;
      if (tile.note) {
        // the words take the whole width of the tile, one column, as one period does; a narrow phone has the short words
        body.replaceChildren(h('p', { class: tile.off ? 'note off' : 'note' }, narrow ? shortNote(tile.note) : tile.note));
        body.classList.add('one');
      } else {
        body.replaceChildren(...tile.rows.map((row) => {
          const period = h('span', { class: 'pd' }, rowWordsOf(row, opts)), pct = h('b', { class: 'pc num' }), tm = h('span', { class: 'tm num' });
          const meter = h('div', { class: 'meter' }, h('i'));
          // the same bar as the strip and the side column for the same service: data-ai gives its colour
          return h('div', { class: 'rw', 'data-ai': aiService(row.id) }, period, pct, tm, meter);
        }));
        body.classList.toggle('one', tile.rows.length === 1);
        body.classList.toggle('two', tile.rows.length === 2);
      }
    }
    setText(hd, tile.head);
    // "resets in" stays while the name is whole beside it; where the two do not fit, the name stays and the words go
    const shows = !tile.note && tile.rows.some((row) => row.until);
    rs.hidden = !shows;
    if (shows && hd.scrollWidth > hd.clientWidth + 1) rs.hidden = true;
    if (!tile.note) tile.rows.forEach((row, i) => {
      const cell = body.children[i];
      cell.classList.toggle('old', row.old);
      setText(cell.querySelector('.pc'), row.used.replace(/ used$/, ''));
      cell.querySelector('.pc').classList.toggle('bad', !row.old && row.percent >= 90);
      const until = narrow ? row.untilShort : row.until;
      setText(cell.querySelector('.tm'), until);
      cell.querySelector('.tm').hidden = !until;
      paintLimit(cell.querySelector('.meter'), row.percent, row.old);
      // the words of the period; where the group and the period do not fit beside the time, the time goes first (measured)
      const pd = cell.querySelector('.pd'), tm = cell.querySelector('.tm');
      setText(pd, rowWordsOf(row, opts));
      if (until && overflows(pd)) tm.hidden = true;
    });
    el.setAttribute('aria-label', limitSentence(tile));
  }

  return { el, paint };
}
