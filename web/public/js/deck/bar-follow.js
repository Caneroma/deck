// Which deck the music bar follows. The bar is hidden while the deck in view has a Music tile, and its room goes to the
// tray. The deck in view changes when a swipe has settled, a name or a list picks a deck (settle), or the PC changes the
// decks (set); while a swipe is still moving the decks, the bar keeps what it has (turn). Pure: no DOM.
import { hasMusicTile } from './tiles-model.js';

/** Returns { hidden, set(pages, index), turn(index), settle(index) }. `pages` are the decks as the PC has them now. */
export function createBarFollow() {
  let pages = [];
  let index = 0;
  let hidden = false;
  const update = () => { hidden = hasMusicTile(pages[index]?.macros ?? []); return hidden; };
  return {
    get hidden() { return hidden; },
    /** The PC's decks changed: the deck at `at` is the one in view. */
    set(list, at) {
      pages = list;
      index = Math.max(0, Math.min(at, list.length - 1));
      return update();
    },
    /** A swipe has picked deck `to` but the decks still move: nothing changes yet. */
    turn(to) { return hidden; },
    /** The person has come to rest on deck `at`: a swipe settled, a name or a list picked it. */
    settle(at) {
      index = Math.max(0, Math.min(at, pages.length - 1));
      return update();
    },
  };
}
