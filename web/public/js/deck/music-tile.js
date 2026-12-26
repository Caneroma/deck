// The Music tile (4 by 2) on the Deck: the cover, the title and artist, the music bar's three buttons, and the line of the
// position over the whole width. It is made of the music bar's parts (deck/music-parts.js) and paints what the bar paints
// (paintNowPlaying): no second player and no copy of the rules. A finger on its line does not swipe the deck. Its ticker runs
// only while it can be seen (deck/tiles-model.js musicTicks).
import { h, button } from '../look/core.js';
import { createCover, positionSlider, paintNowPlaying } from './music-parts.js';
import { musicTicks } from './tiles-model.js';

const TICK_MS = 250;   // the line moves 4 times a second while the tile is seen and the song plays

/**
 * `player` is the one player (deck/player.js); `online()` says the PC is there; `repaint()` asks the Deck to paint again after
 * a tap. Returns { el, paint(seen), halt() }: `paint(seen)` paints from player.view(); `seen` says the tile is on the page in
 * view and laid out; `halt()` ends the ticker when the Deck is left.
 */
export function createMusicTile({ store, player, online = () => true, repaint = () => {} }) {
  let seen = false;
  let ticker = null;
  const cover = createCover({ store, onShape: (ratio) => { cover.el.classList.toggle('wide', ratio != null && ratio > 1.3); return null; } });
  const ttl = h('b', { class: 'ttl' }), artist = h('span', { class: 'art soft' });
  const prev = button({ icon: 'skip-back', square: true, title: 'Previous', tap: () => { player.previous(); paint(seen); repaint(); } });
  const play = button({ icon: 'play', square: true, color: 'cyan', title: 'Play', tap: () => { player.playPause(); paint(seen); repaint(); } });
  const next = button({ icon: 'skip-forward', square: true, title: 'Next', tap: () => { player.next(); paint(seen); repaint(); } });
  const pos = positionSlider({ player, changed: () => paintPos() });
  const mtop = h('div', { class: 'mtop' }, cover.el, h('div', { class: 'mcol' }, h('div', { class: 'info' }, ttl, artist), h('div', { class: 'mbtns' }, prev, play, next)));
  const face = h('div', { class: 'face' }, mtop, pos.el);
  const el = h('div', { class: 'key own mus', role: 'group', 'aria-label': 'Music' }, face);
  // a finger on the line is its own: it moves the line and is not a swipe between the decks. The cover and the buttons are
  // deck keys: a sideways move swipes the decks and cancels the press, a tap presses.
  pos.el.addEventListener('pointerdown', (e) => e.stopPropagation());

  function paintPos() {
    const v = player.view();
    pos.update(v);
    tick(musicTicks({ seen, playing: v.playing, duration: v.duration, online: online(), drawn: el.offsetWidth > 0 }));
  }
  function tick(run) {
    if (run && ticker === null) ticker = setInterval(paintPos, TICK_MS);
    else if (!run && ticker !== null) { clearInterval(ticker); ticker = null; }
  }

  /** Paints the tile from the player. The picture is asked for only while the tile is seen. */
  function paint(isSeen) {
    seen = Boolean(isSeen);
    const v = player.view(), on = online();
    paintNowPlaying(v, { ttl, artist, cover, showCover: seen, prev, play, next });
    // what the PC cannot do lies flat, and nothing can be pressed while the PC is away (as the music bar)
    face.inert = !on;
    el.classList.toggle('offline', !on);
    paintPos();
  }

  return { el, paint, halt: () => tick(false) };
}
