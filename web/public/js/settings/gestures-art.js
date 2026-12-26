// The small drawings of the Gestures list (docs/mockups/step-32): finger dots with an arrow, a ring for a tap or a hold, a phone
// for the calm clock. Two are pictures of the picture font (the keys and the repeat). Drawn with currentColor; no words.
import { gestureGlyph } from './three-fingers.js';

const svg = (inner) => `<svg viewBox="0 0 40 40" aria-hidden="true"><g fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round">${inner}</g></svg>`;
const dot = (x, y, r = 3.5) => `<circle cx="${x}" cy="${y}" r="${r}" fill="currentColor" stroke="none"/>`;
const ring = `<circle cx="20" cy="20" r="13"/>${dot(20, 20, 4.5)}`;

const ART = Object.freeze({
  swipe: svg(`<path d="M8 14h22M23 8l7 6-7 6"/>${dot(12, 30)}`),
  hold: svg(ring),
  wheel: svg(`${dot(20, 12)}<path d="M8 28h24M13 23l-5 5 5 5M27 23l5 5-5 5"/>`),
  list: svg('<rect x="8" y="8" width="24" height="24" rx="7"/><path d="M14 18l6 6 6-6"/>'),
  slide: svg('<path d="M12 28L28 12M17 12h11v11"/>'),
  tap: svg(ring),
  twotap: svg(`${dot(14, 20, 4.5)}${dot(26, 20, 4.5)}`),
  scroll: svg(`<path d="M20 4v16M14 10l6-6 6 6"/>${dot(15, 31)}${dot(25, 31)}`),
  three: gestureGlyph('up'),
  wake: svg(`<rect x="13" y="6" width="14" height="28" rx="4"/>${dot(20, 28, 2.5)}`),
});
// the two pictures of the picture font: a key cap and the arrow that repeats
const ICON = Object.freeze({ keyboard: 'keyboard', repeat: 'arrow-clockwise' });

/** How a gesture is drawn: { html } for a drawing of its own, or { icon } for a picture of the picture font. */
export function gestureArt(drawing) {
  if (ICON[drawing]) return { icon: ICON[drawing] };
  return { html: ART[drawing] ?? '' };
}
