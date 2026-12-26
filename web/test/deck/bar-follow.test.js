// The music bar follows the deck in view, however the deck is reached: a swipe (the bar changes once the swipe has settled),
// a tap on a deck's name, the list of all decks, and a deck that gets or loses its Music tile on the PC while it is open.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createBarFollow } from '../../public/js/deck/bar-follow.js';

const music = { id: 'now', control: 'CONTROL_MUSIC' };
const button = { id: 'web', control: 'CONTROL_BUTTON' };
const withMusic = { name: 'Media', macros: [music, button] };
const without = { name: 'Everyday', macros: [button] };

test('a swipe: the bar changes only when the swipe has settled, not while the finger moves the decks', () => {
  const bar = createBarFollow();
  bar.set([without, withMusic], 0);
  assert.equal(bar.hidden, false, 'the first deck has no Music tile: the bar shows');
  bar.turn(1);                       // the finger has picked the next deck; the decks are still moving
  assert.equal(bar.hidden, false, 'still shown while it moves');
  bar.settle(1);
  assert.equal(bar.hidden, true, 'hidden once the swipe has settled');
});

test('a tap on a deck\'s name brings the bar on the same way', () => {
  const bar = createBarFollow();
  bar.set([withMusic, without], 0);
  assert.equal(bar.hidden, true);
  bar.settle(1);                     // goTo(1): the decks slide to it and settle
  assert.equal(bar.hidden, false);
  bar.settle(0);
  assert.equal(bar.hidden, true);
});

test('the list of all decks is a tap on a name: the bar follows the deck it picks', () => {
  const bar = createBarFollow();
  bar.set([without, without, withMusic], 0);
  bar.settle(2);                     // a pick in the list jumps there and settles
  assert.equal(bar.hidden, true);
  bar.settle(1);
  assert.equal(bar.hidden, false);
});

test('a deck that gets a Music tile on the PC while it is open hides the bar, and loses it when the tile goes', () => {
  const bar = createBarFollow();
  bar.set([without], 0);
  assert.equal(bar.hidden, false);
  bar.set([{ name: 'Everyday', macros: [button, music] }], 0);
  assert.equal(bar.hidden, true, 'the open deck gained the tile');
  bar.set([{ name: 'Everyday', macros: [button] }], 0);
  assert.equal(bar.hidden, false, 'the open deck lost the tile');
});

test('the page the PC removes from under it: the bar follows the deck that takes its place', () => {
  const bar = createBarFollow();
  bar.set([withMusic, without], 0);
  bar.set([without], 0);             // the Media deck went; the one beside it is in view now
  assert.equal(bar.hidden, false);
});
