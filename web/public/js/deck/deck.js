// The Deck: the first screen. The readings, the page names and pages of buttons, the music bar under them, and how a
// press looks while it runs; on a tablet the readings and the AI limits are a column at the right (side.js). The rules
// are in model.js and player.js; the look comes from look/core.js.
import { h, setText, setWords, drawIcon, retryPictures, button, deckKey, sheet, menu, seg, slider, buzz, cancelPress } from '../look/core.js';
import { createChatSay } from './chats.js';
import { createRow } from './row.js';
import { createHolding } from './holding.js';
import { askSheet } from './ask.js';
import { pagesOf, nearestColour, pictureFor, createRunMemory, LIST_WORDS, pressPlan } from './model.js';
import { createStates, stateView } from './states.js';
import { arrangementOf, sizeOf } from './grid.js';
import { setSmallName, stateKindOf } from './small-name.js';
import { nameLayout } from './small.js';
import { createLevel } from './level.js';
import { levelKind, isBlind } from './level-model.js';
import { createMusicTile } from './music-tile.js';
import { tileKindOf } from './tiles-model.js';
import { untilNextMinute } from '../pc/model.js';
import { createBarFollow } from './bar-follow.js';
import { createLimitsTile } from './limits-tile.js';
import { createTimerTile } from './timer-tile.js';
import { openTimerSheet } from './timer-sheet.js';
import { TIMER_UP_PATTERN, createRinging, ringingOf, timerView } from './timer-model.js';
import { volumeRow, createCover, positionSlider, paintNowPlaying } from './music-parts.js';
import { createSide } from './side.js';
import { SIDE_EVENT } from './side-edit.js';
import { createDrawer } from './drawer.js';
import { enabledPages } from '../core/layout.js';
import { browserStorage } from '../core/persist.js';

const WATCHED = ['macros', 'system', 'media', 'usage', 'timers'];
const CLOCK_MS = 30_000;        // the numbers that are out of date turn so while one looks
const WAVE_MS = 900;
const TICK_MS = 250;            // the position in the tablet's music bar moves 4 times a second while it plays
const FIRST_FLAT_MS = 250;   // on first load the keys lie flat this long, then come up in a wave
const SAVED_PAGE = 'drawerdeck.page';
const HINT_MS = 1200;           // "Hold to stop" after a tap on a running script
const HINT = 'Hold to stop';
const COPY = {
  empty: 'No buttons here yet. You make them in DrawerDeck on the PC.',
};

const countOf = (n) => (n === 1 ? '1 button' : (n || 'No') + ' buttons');

// the open page is remembered by name; a blocked storage just forgets it
function savedPage() {
  try { return localStorage.getItem(SAVED_PAGE); } catch { return null; }
}
function savePage(name) {
  try { localStorage.setItem(SAVED_PAGE, name); } catch { /* not kept this time */ }
}

// What a button's key shows: the run memory's view of it, and what the PC says about its state.
function viewOf(macro, look, online, known, pcNow) {
  const base = { id: macro.id, name: macro.label || macro.id, color: nearestColour(macro.color), away: !online, lamp: false, word: '', time: '', say: '' };
  return stateView(base, look, pictureFor(macro), macro, known, pcNow);
}

/** Builds the Deck once. `root` is the screen's root (it holds the sheets and the .say line); `store` is the app store;
 *  `kept` holds the last news the PC sent (deck/kept.js), so the readings and the music bar never start empty; `player` is
 *  the one player the Music page shares (made in ui/shell.js), so that the volume is the same on both. `chats` is the AI
 *  chats (deck/chats-watch.js); `onPc()` leads to the PC page. */
export function createDeck({ root, store, kept, player, chats, onPc = () => {} }) {
  let memory = createRunMemory();   // for the life of the page, so that a run's end is not lost on another tab
  let states = createStates();      // on, muted and running, as the PC says it
  let deviceSeen;                   // the PC the memory belongs to: another PC starts with none
  let showing = false;
  let unsubscribe = null;
  let timer = null;
  let clock = null;
  let waveTimer = null;
  let ticker = null;
  let first = true;               // still in the flat first load
  let lastOnline = false;
  let lastMacros = null;
  let catalog = null;             // the PC's buttons, kept while the stream is off so the keys stay painted
  let shutAsk = () => {};
  let shutAll = () => {};
  const macroOf = new Map();      // macro id -> the latest macro
  const keyEls = new Map();       // macro id -> its key, made once
  const levelEls = new Map();     // macro id -> { sig, lv }: a wheel, slider or one of a few, made once per kind
  const tileEls = new Map();      // macro id -> { kind, tile }: the Music tile, made once per kind
  const bar = createBarFollow();  // the music bar follows the deck in view: hidden under a deck with a Music tile (deck/bar-follow.js)
  const wasState = new Map();     // macro id -> the state it was painted in, for the line for screen readers
  const hints = new Map();        // macro id -> until when its key says how to stop it
  // the keys of the buttons that are held: down with the finger
  const holding = createHolding({
    hold: (id, again) => store.holdKeys(id, again),
    release: (id) => store.releaseKeys(id),
    lost: (id) => keyEls.get(id)?.letGo?.(),
    failed: (id) => { memory.refused(id, 'Failed'); paint(); },
  });
  // whatever is held comes up: the button cannot be seen any more, or cannot be trusted to hear the finger lift
  function letGo() {
    holding.upAll();
    cancelPress();
    letLevelsGo();
  }
  // a finger on a wheel or slider lets go: the device turned or the page was left, so nothing stays stuck
  function letLevelsGo() {
    for (const { lv } of levelEls.values()) lv.letGo();
  }
  // the same when the keys are only moved about, and nothing else that is being pressed is disturbed
  const letGoHeld = () => { if (holding.ids().length > 0) letGo(); };

  // ---- the strip: the row at the top of a phone (deck/row.js). Its cells are the PC's readings, the most urgent AI chat,
  // a running timer and the alerts, in the order and with the switches the device keeps (deck/row-model.js).
  // what rings on this device: one registry for the tile, the row and the side column (timer-model.js)
  const ringing = createRinging({ changed: () => paint() });
  // the timers that ring now, by what the PC's list says: learned here once, the moment the list came
  function ringingNow(s) {
    const list = s.timers?.timers ?? [], at = s.timersAt ?? 0, t0 = performance.now();
    ringing.keep(list.map((t) => t.macroId));
    for (const t of list) ringing.seen(t.macroId, timerView(t, { receivedAt: at, nowAt: t0 }).state === 'up');
    return ringingOf(list, ringing, { canRun: (s.scopes ?? []).includes('SCOPE_MACROS_RUN'), online: online(), receivedAt: at, nowAt: t0 });
  }
  const row = createRow({ root, store, kept, onPc, ringing });
  const say = createChatSay(root);
  const strip = h('div', { class: 'strip', role: 'group', 'aria-label': 'Readings, alerts, AI chats and timers' }, row.el);
  function paintStrip(s, ringNow) {
    if (!s) return;
    const on = online();
    const views = chats ? chats.views() : [];
    const allowed = enabledPages(s.layout);
    const pcNow = Date.now() + s.pcClockOffsetMs;
    row.paint(s, { pages: allowed, views, online: on, pcNow });
    say.update(views);
    strip.hidden = !allowed.includes('system') && !allowed.includes('usage') && views.length === 0 && !(s.alerts?.alerts ?? []).length && !ringNow.length;
    strip.classList.toggle('offline', !on);
  }

  // ---- the tablet's side column: the same news, shown at length
  const side = createSide({ root, kept, store, onPc, ringing });
  function paintSide(s, ringNow) {
    const allowed = enabledPages(s.layout);
    const views = chats ? chats.views() : [];
    const alerts = s.alerts?.alerts ?? [];
    const running = (s.timers?.timers ?? []).filter((t) => t.state === 'TIMER_STATE_RUNNING' || t.state === 2);
    const shown = side.paint({
      system: allowed.includes('system'), usage: allowed.includes('usage'), pcNow: Date.now() + s.pcClockOffsetMs, online: online(),
      chatList: views, alerts, timers: running, receivedAt: s.timersAt ?? 0, nowAt: performance.now(), ringList: ringNow,
    });
    el.classList.toggle('noside', shown.length === 0);   // the column shows nothing: the keys take the whole width
  }

  // ---- the pages of buttons: one panel per page name, moved by the finger
  const track = h('div', { class: 'track' });
  const pager = h('div', { class: 'pager offline' }, track);
  const panels = new Map();       // page name -> { panel, tray, grid, none, sig }
  let pageList = [];              // the pages on show, in the PC's order
  let namesSig = null;
  let target = 0;                 // the page in view
  let mine = savedPage();         // the open page by name: it stays open while pages come, go or move

  // the tiles are squares of the same size on every page (client.css, .panel): the short key is used on all of them,
  // because the normal key with a name of two lines and its state line does not fit a tile
  function makePanel() {
    const grid = h('div', { class: 'grid short' });
    const none = h('p', { class: 'none soft', hidden: true }, COPY.empty);
    const tray = h('div', { class: 'tray tight' }, grid, none);
    const panel = h('section', { class: 'panel' }, tray);
    return { panel, tray, grid, none, macros: [], data: null, sig: null };
  }
  function panelFor(name) {
    if (!panels.has(name)) panels.set(name, makePanel());
    return panels.get(name);
  }
  function keyFor(id) {
    if (!keyEls.has(id)) {
      keyEls.set(id, deckKey({ id, name: '', color: 'slate', icon: 'star', state: 'ready' }, {
        tap: () => pressId(id), hold: () => stopFor(id), keys: () => keysFor(id),
      }));
    }
    return keyEls.get(id);
  }
  // a wheel, slider or one of a few: made for its kind, and made again when the PC makes it another kind
  function levelFor(m) {
    const sig = levelKind(m) + (isBlind(m) ? ' blind' : '');
    let entry = levelEls.get(m.id);
    if (!entry || entry.sig !== sig) {
      entry?.lv.stop();
      entry = { sig, lv: createLevel({ id: m.id, kind: levelKind(m), blind: isBlind(m), store, repaint: () => paint() }) };
      levelEls.set(m.id, entry);
    }
    return entry.lv;
  }
  // the timer tile's tap: the list opens while the PC lets this device run buttons; an up timer is stopped at once
  const timerTap = (id, state) => {
    if (!canRun()) return;
    if (state === 'up') store.stopTimer(id);
    else openTimerSheet({ root, store, macroId: id });
  };
  const canRun = () => (store.getState().scopes ?? []).includes('SCOPE_MACROS_RUN');
  // the Music tile, the AI limits tile and the timer tile: made once per macro, and made again when the PC makes it another kind
  function tileFor(m) {
    const kind = tileKindOf(m);
    let entry = tileEls.get(m.id);
    if (!entry || entry.kind !== kind) {
      entry?.tile?.halt?.();
      const tile = kind === 'limits' ? createLimitsTile()
        : kind === 'timer' ? createTimerTile({ onTap: timerTap, onUp: () => buzz(TIMER_UP_PATTERN), ringing })
        : createMusicTile({ store, player, online, repaint: () => paint() });
      entry = { kind, tile };
      tileEls.set(m.id, entry);
    }
    return entry.tile;
  }
  const elementOf = (m) => (levelKind(m) ? levelFor(m).el : tileKindOf(m) ? tileFor(m).el : keyFor(m.id));
  // A 1x1 key's name is put on its lines, and its state is kept or left out (deck/small.js decides; deck/small-name.js
  // measures). That is worked out only when the name, the kind of state (not its time) or the size of the tiles changes
  // (sizeGen counts the changes of size): a paint that changes nothing reads no layout.
  let sizeGen = 0;
  // whether what stands in the tile's face fits it: the picture, the name and the state each at their own height (a flex
  // column shrinks them, so their natural heights are read, not the box's)
  function naturalFits(key) {
    const cap = key.querySelector('.cap'), cs = getComputedStyle(cap);
    const room = cap.clientHeight - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom);
    let need = 0;
    for (const part of cap.children) {
      const ps = getComputedStyle(part);
      if (ps.display === 'none' || ps.position === 'absolute') continue;
      need += Math.max(part.offsetHeight, part.scrollHeight) + (parseFloat(ps.marginTop) || 0) + (parseFloat(ps.marginBottom) || 0);
    }
    return need <= room + 0.5;
  }
  function fitName(key) {
    const nm = key.querySelector('.nm');
    const kind = stateKindOf(key);
    const sig = `${nm.dataset.words}\n${kind}\n${sizeGen}`;
    if (key.dataset.fit === sig) return;
    if (!nm.clientWidth) return;   // not shown: measured when it is
    key.dataset.fit = sig;
    const name = nm.dataset.words;
    key.classList.remove('tight');
    if (key.dataset.size !== '1x1') { delete nm.dataset.words; setWords(nm, name); return; }   // a wider key keeps its words
    const tile = key.offsetWidth;
    let layout = nameLayout({ tile, state: kind, fits: true });
    if (tile >= 100) {
      // a tablet's tile: two lines and the state, if they fit in the tile; else one line of name
      setSmallName(key, 2);
      layout = nameLayout({ tile, state: kind, fits: naturalFits(key) });
    }
    setSmallName(key, layout.lines);
    key.classList.toggle('tight', tile < 100 && !layout.state);   // a phone's lamp says On or Off; the line under the name is left out
  }
  function fitAll() { sizeGen += 1; for (const key of keyEls.values()) fitName(key); }
  // The buttons in the order they are read (row by row when the PC arranged the page), each at its place and its size
  // (deck/grid.js). A page's buttons are put in its grid again only when their list, places or sizes change.
  function arrange(p) {
    const shown = arrangementOf(p.macros);
    const sig = shown.macros.map((m) => `${m.id} ${levelKind(m) ?? tileKindOf(m) ?? ''} ${JSON.stringify([m.place, m.wide, m.high])}`).join('\n');
    if (p.sig !== sig) {
      p.sig = sig;
      letGoHeld();   // a key that is moved under a finger no longer hears it lift
      p.grid.replaceChildren(...shown.macros.map((m, n) => { const key = elementOf(m); key.style.setProperty('--n', n); return key; }));
    }
    for (const m of shown.macros) {
      const el = elementOf(m), at = shown.places?.get(m.id), size = sizeOf(m);
      el.dataset.size = `${size.wide}x${size.high}`;
      el.style.gridColumn = at ? `${at.column + 1} / span ${size.wide}` : `span ${size.wide}`;
      el.style.gridRow = at ? `${at.row + 1} / span ${size.high}` : `span ${size.high}`;
    }
  }
  function fill(p, macros) {
    p.macros = macros;
    const data = JSON.stringify(macros.map((m) => [m.id, levelKind(m), tileKindOf(m), m.choices?.length, m.place, m.wide, m.high]));
    if (p.data === data) return;
    p.data = data;
    arrange(p);
  }
  function setPanels() {
    pageList.forEach((page, i) => {
      const { panel } = panelFor(page.name);
      panel.inert = i !== target;
      panel.classList.toggle('far', Math.abs(i - target) > 1);
    });
  }
  // pages come, go and change places on the PC; the open one stays under the eye, or the one beside it if it went
  function syncPages(pages, loaded) {
    pageList = pages;
    const sig = pages.map((p) => p.name).join('\n');
    if (sig !== namesSig) {
      namesSig = sig;
      letGoHeld();
      shutAll();
      track.replaceChildren(...pages.map((p) => panelFor(p.name).panel));
      const i = pages.findIndex((p) => p.name === mine);
      const to = i < 0 ? Math.min(target, pages.length - 1) : i;
      const dx = (target - to) * swipe.width();
      target = to;
      // the placeholder page (no buttons yet) does not replace the one remembered
      if (pages.some((page) => page.macros.length > 0)) { mine = pages[to].name; savePage(mine); }
      swipe.shift(dx, to);
      setPanels();
    }
    for (const page of pages) {
      const p = panelFor(page.name);
      p.panel.setAttribute('aria-label', page.name);
      p.none.hidden = !(loaded && page.macros.length === 0);
      fill(p, page.macros);
    }
    namesAll.forEach((n) => { n.hidden = pages.length < 2 || !showing; });
    bar.set(pageList, target);
    paintNames();
  }

  // ---- the names of the pages, and every page at once. A tablet lists them under the button; a phone shows a sheet.
  function openAll(trigger) {
    letGo();
    if (root.clientWidth >= 900 && root.clientHeight > 480) {
      shutAll = menu(root, trigger, pageList.map((page, i) => ({ name: page.name, note: countOf(page.macros.length), chosen: i === target })), { label: LIST_WORDS.title, cols: 2, onPick: goTo });
      return;
    }
    const body = h('div', { class: 'all' }, h('h2', {}, LIST_WORDS.title), h('div', { class: 'allgrid' }, pageList.map((page, i) => {
      const el = button({ label: page.name, lit: i === target, cls: 'pgkey', tap: () => { shutAll(); goTo(i); } });
      el.querySelector('.cap').append(h('span', { class: 'cnt' }, countOf(page.macros.length)));
      if (i === target) el.setAttribute('aria-current', 'page');
      return el;
    })));
    shutAll = sheet(root, LIST_WORDS.title, body);
    const current = body.querySelector('[aria-current]'), box = body.parentElement;
    if (current && box) box.scrollTop = current.offsetTop - box.offsetTop - (box.clientHeight - current.offsetHeight) / 2;
  }
  // the page names come twice: under the readings (phone) and in the header (tablet); both show the one page state
  const allButton = () => {
    const b = button({ icon: 'squares-four', square: true, title: LIST_WORDS.all, tap: () => openAll(b) });
    return b;
  };
  const pageNames = (cls) => {
    const names = seg({ items: () => pageList.map((p) => p.name), get: () => target, set: goTo, label: LIST_WORDS.title, all: allButton() });
    names.classList.add(cls);
    return names;
  };
  const namesSeg = pageNames('seg1');
  const names2 = pageNames('seg2');   // the header's row, for the tablet and the phone on its side
  names2.hidden = true;   // shown by syncPages, once the Deck shows
  const namesAll = [namesSeg, names2];
  const paintNames = () => namesAll.forEach((n) => n.update());

  function openPage(i) {
    target = i; mine = pageList[i].name; savePage(mine);
    setPanels();
  }
  function goTo(i) {
    const far = Math.abs(i - target) > 1;
    openPage(i);
    if (!far) return swipe.go(i);
    swipe.jump(i); paintNames();   // further than the next page: it is just there, nothing rushes by
  }
  const swipe = slider(pager, track, {
    pages: () => pageList.length, at: () => target,
    turn: (i) => openPage(i),
    moving: (i) => namesAll.forEach((n) => n.place(i)),
    hold: (on) => { namesAll.forEach((n) => n.classList.toggle('dragging', on)); if (!on) { paintNames(); bar.settle(target); paint(); } },
  });

  const el = h('section', { class: 'page p-deck', hidden: true }, strip, namesSeg, pager, side.el);

  function online() { return store.getState().connection === 'ready'; }

  // ---- presses
  function runMacro(id, confirmed) {
    memory.pressed(id);
    states.press(id, Date.now());
    paint();
    store.runMacro(id, confirmed).then((result) => {
      memory.answered(id);
      if (result.ok) { memory.started(result.runId); vibrate(); }   // the run may have ended before this answer
      // refused because it is running already (another device opened it): no failure, its own run shows
      else if (!memory.holds(id)) memory.refused(id, 'Failed');
      if (!result.ok) {
        states.refused(id);
        // refused while its script still runs: the PC is busy with it, so the key says how it is stopped
        if (macroOf.get(id)?.stoppable && memory.going(id)) hints.set(id, Date.now() + HINT_MS);
      }
      paint();
    });
  }
  // the one place that turns what ended into a vibration
  function vibrate() {
    for (const e of memory.events()) buzz(e.ok ? 20 : [30, 60, 30]);
  }
  function askFirst(id) {
    letGo();
    const name = macroOf.get(id)?.label || id;
    shutAsk = askSheet({ root, question: `Run ${name}?`, action: name, onGo: () => runMacro(id, true) });
  }
  // what 0.6 s on the key does: ends the script that runs behind it
  function stopFor(id) {
    if (!macroOf.get(id)?.stoppable || !online() || !memory.going(id)) return null;
    return () => {
      hints.delete(id);
      store.stopMacro(id);
      paint();
    };
  }
  // a key that holds its keys puts them down at the touch; returns what lifting the finger does
  function keysFor(id) {
    if (!macroOf.get(id)?.holdsKeys || !online()) return null;
    memory.pressed(id);      // an earlier failure is over
    memory.answered(id);
    const lift = holding.down(id);
    paint();
    return lift;
  }
  function pressId(id) {
    const macro = macroOf.get(id);
    if (!macro || !online() || levelKind(macro)) return;
    const plan = pressPlan({ isSwitch: macro.isSwitch, stoppable: macro.stoppable, going: memory.going(id), holds: memory.holds(id) });
    // a tap on a running script says how it is stopped; a running button does nothing, and one press is enough
    if (plan === 'hint') {
      hints.set(id, Date.now() + HINT_MS);
      paint();
      return;
    }
    if (plan === 'none') return;
    if (macro.confirm) return askFirst(id);
    runMacro(id, false);
  }

  // ---- the music bar: the same picture, position and volume as the Music page (deck/music-parts.js). The position
  // shows on a tablet only. A wide picture makes the tablet's cover wide; it is trimmed to fill it, so no box is named.
  const cover = createCover({ store, onShape: (ratio) => { cover.el.classList.toggle('wide', ratio != null && ratio > 1.3); return null; } });
  const ttl = h('b', { class: 'ttl' }), artist = h('span', { class: 'art soft' });
  // what the finger did shows at once: the PC answers later, and its news repaints the bar
  const dPrev = button({ icon: 'skip-back', square: true, title: 'Previous', tap: () => { player.previous(); paint(); } });
  const dPlay = button({ icon: 'play', square: true, color: 'cyan', title: 'Play', tap: () => { player.playPause(); paint(); } });
  const dNext = button({ icon: 'skip-forward', square: true, title: 'Next', tap: () => { player.next(); paint(); } });
  const vol = volumeRow({ player, away: () => !online() });
  const pos = positionSlider({ player, changed: () => paintPos() });
  pos.gone.classList.add('soft');
  pos.left.classList.add('soft');
  const dpos = h('div', { class: 'dpos' }, pos.gone, pos.el, pos.left);
  const row1 = h('div', { class: 'row1' }, cover.el, h('div', { class: 'info' }, ttl, artist), dPrev, dPlay, dNext);
  const dock = h('div', { class: 'dock', hidden: true }, row1, dpos, vol.el);
  // the bar is a drawer: its tab is the first thing in the bar, and the bar's rows are what is shut away when it is down
  const drawer = createDrawer({ dock, storage: browserStorage(), onChange: () => paint() });
  const barRows = [row1, dpos, vol.el];
  // no slider when there is no length; its room stays, so that nothing beside it moves. It runs on its own only while
  // it can be seen; a turn of the device shows or hides it, which the observer tells.
  function paintPos() {
    const v = player.view();
    dpos.classList.toggle('nolen', !v.duration);
    pos.update(v);
    const run = showing && v.playing && v.duration > 0 && online() && dpos.offsetWidth > 0;
    if (run && ticker === null) ticker = setInterval(paintPos, TICK_MS);
    else if (!run && ticker !== null) { clearInterval(ticker); ticker = null; }
  }
  new ResizeObserver(() => { if (showing) paintPos(); }).observe(dpos);
  function paintDock() {
    const v = player.view(), on = online();
    dock.hidden = !(showing && v.shown) || bar.hidden;
    el.classList.toggle('nodock', dock.hidden);
    dock.classList.toggle('offline', !on);
    drawer.playing({ playing: v.playing, online: on });
    // what is shut away cannot be reached; the pictures are asked for only while the bar is open
    for (const part of barRows) part.inert = !on || !drawer.isOpen();
    // the words, the picture and the buttons are the same paint as the Music tile's (deck/music-parts.js)
    paintNowPlaying(v, { ttl, artist, cover, showCover: drawer.isOpen(), prev: dPrev, play: dPlay, next: dNext });
    vol.update();
    paintPos();
  }

  // ---- paint: the one place that changes the screen
  function announce(key) {
    const say = root.querySelector('.say');
    if (say && key.say) setText(say, `${key.name}, ${key.say}`);
  }
  function paint() {
    const ringNow = ringingNow(store.getState());   // learned even when the Deck is not shown: the 30 seconds start with the list
    if (!showing) return;
    const now = Date.now(), on = online(), s = store.getState();
    if (on !== lastOnline) {
      lastOnline = on;
      if (!on) { shutAsk(); shutAll(); }
      if (on && !first) wave();
    }
    pager.classList.toggle('offline', !on || first);

    const shown = pagesOf(catalog);
    const pages = shown.length ? shown : [{ name: 'Buttons', macros: [] }];
    macroOf.clear();
    for (const page of shown) for (const m of page.macros) macroOf.set(m.id, m);
    syncPages(pages, catalog !== null);
    for (const id of holding.ids()) if (!macroOf.get(id)?.holdsKeys) { holding.up(id); keyEls.get(id)?.letGo?.(); }
    for (const id of [...keyEls.keys()]) if (!macroOf.has(id)) { keyEls.delete(id); wasState.delete(id); hints.delete(id); }
    for (const [id, { lv }] of [...levelEls]) if (!macroOf.has(id)) { lv.stop(); levelEls.delete(id); }
    for (const [id, { tile }] of [...tileEls]) if (!macroOf.has(id)) { tile.halt?.(); tileEls.delete(id); }
    let limitsTick = null;   // ms until the PC's clock shows a new minute, when a limits tile shows a time
    const stateOf = new Map((s.macros?.states ?? []).map((st) => [st.macroId, st]));
    for (const page of shown) for (const m of page.macros) {
      if (levelKind(m)) { levelFor(m).update(m, stateOf.get(m.id), { online: on }); continue; }
      if (tileKindOf(m) === 'music') { tileFor(m).paint(page.name === pageList[target]?.name); continue; }
      if (tileKindOf(m) === 'timer') {
        const entry = (s.timers?.timers ?? []).find((t) => t.macroId === m.id);
        tileFor(m).paint({ macroId: m.id, entry, receivedAt: s.timersAt ?? 0, nowAt: performance.now(), online: on, canRun: canRun(), seen: page.name === pageList[target]?.name });
        continue;
      }
      if (tileKindOf(m) === 'limits') {
        const pcNow = now + s.pcClockOffsetMs;
        tileFor(m).paint({ provider: m.limitsOf, usage: kept.usage, pcNow, allowed: enabledPages(s.layout).includes('usage'), label: m.label });
        limitsTick = untilNextMinute(pcNow);
        continue;
      }
      const key = keyFor(m.id), look = { ...memory.look(m.id, now), failedAtMs: memory.failedAt(m.id) };
      let view = viewOf(m, look, on, states.of(m.id, now), now + s.pcClockOffsetMs);
      if (on && (hints.get(m.id) ?? 0) > now && memory.going(m.id)) view = { ...view, word: HINT, time: '', say: HINT };
      else hints.delete(m.id);
      key.update(view);
      fitName(key);
      const was = wasState.get(m.id);
      if (was !== view.state) {
        wasState.set(m.id, view.state);
        if (view.state === 'sent' || view.state === 'done' || view.state === 'failed' || view.say === 'Stopped') announce(view);
        // a switch that changes under the eye is said too, not one that only appears
        else if (m.isSwitch && view.word && (was === 'on' || was === 'off')) announce({ ...view, say: view.word });
      }
    }
    paintStrip(s, ringNow);
    paintSide(s, ringNow);
    paintDock();
    schedule(now, limitsTick);
  }
  // one timer, for the next change the memory knows of; nothing ticks otherwise
  function schedule(now, limitsTick = null) {
    clearTimeout(timer);
    timer = null;
    // a chat's shown time changes by the minute: the page wakes for it, so "Just now" turns into "1 min" on its own
    const waits = [memory.next(now), states.next(now), chats?.nextChangeMs() ?? null, row.nextMs(), side.nextMs(), limitsTick, ...[...hints.values()].map((until) => Math.max(1, until - now))].filter((ms) => ms !== null);
    if (waits.length) timer = setTimeout(paint, Math.min(...waits));
  }
  function wave() {
    pager.classList.add('wave');
    clearTimeout(waveTimer);
    waveTimer = setTimeout(() => pager.classList.remove('wave'), WAVE_MS);
  }

  function onStore() {
    if (!showing) return;
    const s = store.getState();
    if (s.deviceId !== deviceSeen) {
      // another PC, or the same one after "Forget this PC": nothing of the old one stays on the keys
      deviceSeen = s.deviceId;
      holding.lost();
      cancelPress();
      memory = createRunMemory();
      states = createStates();
      for (const { lv } of levelEls.values()) lv.reset();
      catalog = null;
      lastMacros = null;
    }
    if (s.macros && s.macros !== lastMacros) {
      lastMacros = s.macros;
      retryPictures();
      catalog = s.macros;
      const now = Date.now();
      const known = new Set((s.macros.macros ?? []).map((m) => m.id));
      memory.update(s.macros.runs ?? [], now, now + s.pcClockOffsetMs, known);
      states.update(s.macros, now, now + s.pcClockOffsetMs);
      vibrate();
    }
    // out of reach, nothing it said counts until it says it again
    if (s.connection !== 'ready') {
      states.stale();
      // the connection is gone: the PC lets held keys go by itself, and the buttons come up
      if (holding.ids().length > 0) { holding.lost(); cancelPress(); }
    }
    paint();
  }

  // out of sight (another app, the lock screen): nothing stays held behind it
  const onHidden = () => { if (document.visibilityState === 'hidden') letGo(); };
  const AWAY_EVENTS = ['pagehide', 'blur'];
  function listen(on) {
    const how = on ? 'addEventListener' : 'removeEventListener';
    globalThis.document?.[how]('visibilitychange', onHidden);
    globalThis.document?.[how]('freeze', letGo);
    for (const type of AWAY_EVENTS) globalThis[how]?.(type, letGo);
    globalThis[how]?.('resize', letLevelsGo);   // a turn of the device: a finger on a wheel lets go, nothing stays stuck
    globalThis[how]?.('resize', fitAll);        // a turn changes the size of a tile: its name is measured again
    globalThis[how]?.(SIDE_EVENT, paint);       // the right side changed (Settings or its own sheet): the keys take the room it leaves
  }

  setTimeout(() => { first = false; if (lastOnline) wave(); paint(); }, FIRST_FLAT_MS);

  function show() {
    if (showing) return;
    showing = true;
    lastMacros = null;
    el.hidden = false;
    drawer.show();
    say.reset();
    chats?.use('deck', true);
    unsubscribe = store.subscribe(onStore);
    clock = setInterval(() => paint(), CLOCK_MS);
    globalThis.requestAnimationFrame?.(fitAll);   // shown now: the names are measured once the page is laid out
    for (const stream of WATCHED) store.watch(stream);
    listen(true);
    onStore();
  }
  function hide() {
    if (!showing) return;
    letGo();
    listen(false);
    drawer.hide();
    hints.clear();
    showing = false;
    unsubscribe?.();
    unsubscribe = null;
    for (const stream of WATCHED) store.unwatch(stream);
    chats?.use('deck', false);
    for (const { lv } of levelEls.values()) lv.stop();
    for (const { tile } of tileEls.values()) tile.halt?.();
    memory.rest();
    states.stale();
    vol.halt();   // a roll that is still on ends here: the Music page shows the same number
    clearTimeout(timer);
    timer = null;
    clearInterval(clock);
    clock = null;
    clearInterval(ticker);
    ticker = null;
    el.hidden = true;
    dock.hidden = true;
    names2.hidden = true;   // the header's names belong to the Deck only
    shutAsk();
    shutAll();
  }

  return { el, dock, names2, show, hide, interrupt: letGo };
}
