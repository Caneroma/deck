// The numpad of the Touchpad page, as rules: its keys and where they stand, the repeat of a held key, and the size of the
// grid. Pure (no DOM): the view is numpad-view.js. Key names are the ones the host accepts (docs/protocol.md, KeyChord).

// One key: its label, the host key it sends, and its place in a grid of four columns and six rows (1-based).
const key = (label, keyName, col, row, more = {}) => Object.freeze({ label, key: keyName, col, row, ...more });

export const NUMPAD_KEYS = Object.freeze([
  key('Tab', 'tab', 1, 1, { small: true }),
  key('Delete last', 'backspace', 2, 1, { span: 2, icon: 'backspace', small: true }),
  key('=', 'equal', 4, 1),
  key('Esc', 'escape', 1, 2, { small: true }),
  key('/', 'kp_divide', 2, 2, { color: 'blue', op: true }),
  key('*', 'kp_multiply', 3, 2, { color: 'blue', op: true }),
  key('\u2212', 'kp_minus', 4, 2, { color: 'blue', op: true, title: 'Minus' }),
  key('+', 'kp_plus', 4, 3, { rows: 2, color: 'blue', op: true, title: 'Plus' }),
  key('7', 'kp7', 1, 3),
  key('8', 'kp8', 2, 3),
  key('9', 'kp9', 3, 3),
  key('4', 'kp4', 1, 4),
  key('5', 'kp5', 2, 4, { bump: true }),
  key('6', 'kp6', 3, 4),
  key('1', 'kp1', 1, 5),
  key('2', 'kp2', 2, 5),
  key('3', 'kp3', 3, 5),
  key('Enter', 'kp_enter', 4, 5, { rows: 2, color: 'blue', lit: true, small: true }),
  key('0', 'kp0', 1, 6, { span: 2 }),
  key('.', 'kp_dot', 3, 6),
]);

/** Starts a repeat: `fire` runs at `after` ms, then every `every` ms, until the returned stop is called. */
export function startRepeat(fire, { after = 400, every = 40, timers = globalThis } = {}) {
  let wait = null, again = null;
  wait = timers.setTimeout(() => {
    wait = null;
    fire();
    again = timers.setInterval(fire, every);
  }, after);
  return () => {
    if (wait !== null) timers.clearTimeout(wait);
    if (again !== null) timers.clearInterval(again);
    wait = null;
    again = null;
  };
}

/**
 * The grid's width and key height for a box of `width` x `height` px. Four columns of square-ish keys, at most `max` wide;
 * a key is at most `ratio` times as high as it is wide, and the six rows take the height when there is less of it.
 * Keys are never lower than `minKey` where the width allows it (a row then scrolls rather than squeezing).
 */
export function numpadGrid({ width, height, gap = 8, max = 520, cols = 4, rows = 6, ratio = 1.25, minKey = 44 }) {
  const w = Math.max(0, Math.min(width, max));
  const cell = Math.max(0, (w - (cols - 1) * gap) / cols);
  const byWidth = cell * ratio;
  const floor = Math.min(minKey, byWidth);
  // the rows of the floor first: when they do not fit with the usual gap, the gap between the rows gives way (to 4 px at least)
  let rowGap = gap;
  if ((height - (rows - 1) * rowGap) / rows < floor) rowGap = Math.max(4, (height - rows * floor) / (rows - 1));
  const byHeight = Math.max(0, (height - (rows - 1) * rowGap) / rows);
  const keyH = Math.max(Math.min(byWidth, byHeight), floor);
  // the dot under the 5 needs room: it is drawn only on keys of at least 60 px
  return { width: w, keyH, rowGap, dot: keyH >= 60 };
}
