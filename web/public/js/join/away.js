// The box that says the PC does not answer, or that it disconnected this device. It is a box under the header on
// every tab, not a page: on the Deck it takes the place of the readings. The shell shows it (join/model.js says when);
// "Connect again" is the shell's: it connects a device the PC disconnected, and otherwise opens the page for the code.
import { h, button } from '../look/core.js';

export function createAway({ onAgain, onConnect }) {
  let disconnected = false;
  const heading = h('b', {}, 'Your PC does not answer');
  const words = h('p', { class: 'soft' }, 'Is it on, with DrawerDeck open? Is this device in the same Wi-Fi? If the PC changed its Wi-Fi, connect again with the code.');
  // hidden until the shell says the PC does not answer
  const el = h('div', { class: 'gone', role: 'status', hidden: true },
    h('div', { class: 'away-words' }, heading, words),
    button({ label: 'Connect again', tap: () => (disconnected ? onConnect() : onAgain()) }));
  return {
    el,
    /** Says whether the PC disconnected this device (then only "Connect again" connects it) or does not answer. */
    setDisconnected(on) {
      if (on === disconnected) return;
      disconnected = on;
      heading.textContent = on ? 'Disconnected on the PC' : 'Your PC does not answer';
      words.textContent = on
        ? 'Your PC still knows this device. Connect again when you want DrawerDeck back on it.'
        : 'Is it on, with DrawerDeck open? Is this device in the same Wi-Fi? If the PC changed its Wi-Fi, connect again with the code.';
    },
  };
}
