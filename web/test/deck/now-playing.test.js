// What the music bar and the Music tile paint of the player's view, as far as Node can check it without a page: the words,
// the picture asked for only when it can be seen, the buttons the PC cannot do lying flat, and the play button's pause.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { paintNowPlaying } from '../../public/js/deck/music-parts.js';

// a button as far as paintNowPlaying writes to it: its attributes, its classes and its picture
function fakeButton() {
  const attrs = new Map(), classes = new Set();
  const icon = { dataset: {}, textContent: '' };
  return {
    attrs, classes, dataset: {},
    querySelector: () => icon, icon,
    setAttribute: (k, v) => attrs.set(k, String(v)),
    classList: { toggle: (c, on) => { if (on === undefined ? !classes.has(c) : on) classes.add(c); else classes.delete(c); } },
  };
}

function parts() {
  const pictures = [];
  return {
    pictures,
    ttl: { textContent: '' }, artist: { textContent: '' },
    cover: { set: (args) => pictures.push(args) },
    prev: fakeButton(), play: fakeButton(), next: fakeButton(),
  };
}

const playing = {
  title: 'Night Drive', artist: 'DrawerDeck', artworkId: 'a1', icon: 'music-notes', playing: true,
  can: { previous: true, play: true, next: false },
};

test('the title, the artist and the buttons the PC can do are painted; the one it cannot lies flat', () => {
  const p = parts();
  paintNowPlaying(playing, p);
  assert.equal(p.ttl.textContent, 'Night Drive');
  assert.equal(p.artist.textContent, 'DrawerDeck');
  assert.equal(p.prev.attrs.get('aria-disabled'), 'false');
  assert.equal(p.play.attrs.get('aria-disabled'), 'false');
  assert.equal(p.next.attrs.get('aria-disabled'), 'true');
});

test('a playing song shows pause and a lit cyan play button; nothing playing shows play, slate', () => {
  const p = parts();
  paintNowPlaying(playing, p);
  assert.equal(p.play.attrs.get('aria-label'), 'Pause');
  assert.ok(p.play.classes.has('lit'));
  assert.equal(p.play.dataset.c, 'cyan');
  const q = parts();
  paintNowPlaying({ ...playing, playing: false, title: 'Nothing playing', artist: '' }, q);
  assert.equal(q.play.attrs.get('aria-label'), 'Play');
  assert.ok(!q.play.classes.has('lit'));
  assert.equal(q.play.dataset.c, 'slate');
  assert.equal(q.ttl.textContent, 'Nothing playing');
});

test('the picture is asked for only when it is shown: the bar with its drawer open, the tile when it is seen', () => {
  const p = parts();
  paintNowPlaying(playing, { ...p, showCover: false });
  assert.equal(p.pictures.length, 0);
  paintNowPlaying(playing, p);
  assert.deepEqual(p.pictures, [{ artworkId: 'a1', icon: 'music-notes' }]);
});
