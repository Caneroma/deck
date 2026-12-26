// The parts the Deck's music bar and the Music page share: the volume row, the position slider with its times, and the
// picture of what plays. Their rules are in player.js; the look comes from look/core.js.
import { h, setText, drawIcon, button, wheel, fader } from '../look/core.js';
import { formatMediaTime, remainingLabel } from '../pages/media-format.js';

/** Mute, the volume wheel and the number: the same row on the Deck and on the Music page. `away()` says the PC is not there,
 *  which greys the wheel. `halt()` ends a roll that is still running, when the page that shows it goes. */
export function volumeRow({ player, away = () => false }) {
  const spk = button({ icon: 'speaker-high', square: true, color: 'slate', title: 'Mute', tap: () => { player.toggleMute(); update(); } });
  // the words, the speaker and the lamps follow a frame later: inside `set` an update would stop the wheel's roll
  const wh = wheel({
    label: 'Volume',
    get: () => player.view().volume,
    set: (v) => { player.setVolume(v); requestAnimationFrame(update); },
    quiet: () => ({ muted: player.view().muted, away: away() }),
  });
  const val = h('span', { class: 'num val' });
  function update() {
    const v = player.view();
    drawIcon(spk.querySelector('.ic'), v.muted ? 'speaker-slash' : v.volume < .35 ? 'speaker-low' : 'speaker-high');
    spk.classList.toggle('hushed', v.muted);
    spk.setAttribute('aria-pressed', String(v.muted));
    val.classList.toggle('soft', v.muted);
    wh.update();
    setText(val, Math.round(v.volume * 100) + '%');
  }
  return { el: h('div', { class: 'vol' }, spk, wh, val), update, halt: () => wh.halt(), mute: spk, wheel: wh };
}

/**
 * What the music bar and the Music tile both paint of the player's view: the title (or the words "Nothing playing"), the
 * artist, the picture when `showCover` (a picture is asked for only while it can be seen), the three buttons (a button the
 * PC cannot do lies flat) and whether the play button shows pause. Both pass their own parts; nothing else is painted here.
 */
export function paintNowPlaying(v, { ttl, artist, cover, showCover = true, prev, play, next }) {
  setText(ttl, v.title);
  setText(artist, v.artist);
  if (showCover && cover) cover.set({ artworkId: v.artworkId, icon: v.icon });
  for (const [b, can] of [[prev, v.can.previous], [play, v.can.play], [next, v.can.next]]) b.setAttribute('aria-disabled', String(!can));
  drawIcon(play.querySelector('.ic'), v.playing ? 'pause' : 'play');
  play.classList.toggle('lit', v.playing);
  play.dataset.c = v.playing ? 'cyan' : 'slate';
  play.setAttribute('aria-label', v.playing ? 'Pause' : 'Play');
}

/**
 * Where in the song it is: the slider, and the time gone and the time left, which each page places itself. update(view)
 * paints it from player.view(). While a finger holds it, it follows the finger, and the PC is told on lifting. The finger
 * holds a place in one song: when another one comes, the slider lets go and the PC is told nothing. `changed` asks the
 * page to paint again.
 */
export function positionSlider({ player, changed }) {
  let drag = null, grabbed = null, view = player.view();
  const el = fader({
    label: 'Position',
    get: () => (drag !== null ? drag : view.duration ? view.position / view.duration : 0),
    set: (x) => { if (!player.view().can.seek) return; if (grabbed === null) grabbed = view.song; if (grabbed === view.song) drag = x; changed(); },
    done: (x) => {
      const same = grabbed === player.view().song;
      drag = grabbed = null;
      if (same && view.can.seek) player.seekTo(x * view.duration);
      changed();
    },
    text: (x) => formatMediaTime(x * view.duration),
  });
  el.classList.add('pos');
  const gone = h('span', { class: 'num' }), left = h('span', { class: 'num' });
  function update(v) {
    view = v;
    if (v.song !== grabbed) drag = null;
    const at = drag !== null ? drag * v.duration : v.position;
    setText(gone, formatMediaTime(at));
    setText(left, remainingLabel(at, v.duration));
    el.classList.toggle('nolen', !v.can.seek);   // it cannot be moved: grey
    el.setAttribute('aria-disabled', String(!v.can.seek));
    el.update();
  }
  return { el, gone, left, update };
}

/**
 * The picture of what plays, or the player's own picture on a panel when there is none. The picture is loaded
 * into a blob address, which is freed when it changes. `onShape(ratio)` is told the picture's shape before it
 * shows (null when there is none); it returns the shape of the box the picture fills. Without it the picture
 * always fills its box.
 */
export function createCover({ store, onShape }) {
  const art = h('img', { class: 'art-img', alt: '', hidden: true });
  const nopic = h('div', { class: 'nopic' });
  const el = h('div', { class: 'cover' }, art, nopic);
  let artId = null, url = null, token = 0;
  const free = () => { if (url) URL.revokeObjectURL?.(url); url = null; };

  function present(next, ratio) {
    const box = onShape?.(ratio);
    // shown whole on a sunk ground unless its shape is within 3% of the box
    el.classList.toggle('whole', typeof box === 'number' && ratio != null && Math.abs(ratio / box - 1) >= .03);
    free();
    url = next;
    if (next) { art.src = next; art.hidden = false; nopic.hidden = true; }
    else { art.removeAttribute('src'); art.hidden = true; nopic.hidden = false; }
  }

  /** `icon` is the player's picture, for the panel. */
  function set({ artworkId = '', icon = 'music-notes' } = {}) {
    drawIcon(nopic, icon);
    if (artworkId === artId) return;
    artId = artworkId;
    const mine = ++token;
    if (!artworkId) return present(null, null);
    store.getMediaArtwork(artworkId).then((value) => {
      if (mine !== token) return;
      if (!value || !URL.createObjectURL) {
        present(null, null);
        // Lost with the connection: forgotten, so that it is asked for again when the PC is back. Only after
        // present, whose repaint must still find it asked for, or it would ask without end.
        if (store.getState().connection !== 'ready') artId = null;
        return;
      }
      const next = URL.createObjectURL(new Blob([value.data], { type: value.mime }));
      const probe = new Image();
      probe.onload = () => { if (mine === token) present(next, probe.naturalWidth / probe.naturalHeight); else URL.revokeObjectURL?.(next); };
      probe.onerror = () => { URL.revokeObjectURL?.(next); if (mine === token) present(null, null); };
      probe.src = next;
    });
  }

  return { el, set };
}
