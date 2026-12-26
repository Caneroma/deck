import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createCalm, createCalmChoice, driftAt, isNight, CALM_KEY, IDLE_MS } from '../../public/js/ui/calm.js';
import { clockText } from '../../public/js/ui/clock.js';

// ---- a fake page: nodes with classes, a root that holds the cover, a document that takes events, and timers the test moves
class Node {
  constructor(tag) {
    this.tag = tag;
    this.children = [];
    this.parent = null;
    this.classes = new Set();
    this.attrs = {};
    this.style = { setProperty: (k, v) => { this.style[k] = v; } };
    this.textContent = '';
    this.innerHTML = '';
    this.hidden = false;
    this.classList = {
      add: (c) => this.classes.add(c),
      remove: (c) => this.classes.delete(c),
      toggle: (c, force) => { const on = force ?? !this.classes.has(c); if (on) this.classes.add(c); else this.classes.delete(c); return on; },
      contains: (c) => this.classes.has(c),
    };
  }
  set className(value) { this.classes = new Set(String(value).split(/\s+/).filter(Boolean)); }
  get className() { return [...this.classes].join(' '); }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  append(...nodes) { for (const n of nodes) { n.parent = this; this.children.push(n); } }
  remove() { if (this.parent) { this.parent.children = this.parent.children.filter((c) => c !== this); this.parent = null; } }
  querySelector(sel) {
    for (const c of this.children) {
      if (c.classes.has(sel.slice(1))) return c;
      const inner = c.querySelector(sel);
      if (inner) return inner;
    }
    return null;
  }
}

class Doc extends EventTarget {
  constructor() { super(); this.hidden = false; }
  createElement(tag) { return new Node(tag); }
}

// an event that records whether the page stopped it, so a test can tell "swallowed" from "let through"
class Ev extends Event {
  constructor(type, props = {}) {
    super(type, { cancelable: true, bubbles: true });
    this.stopped = false;
    Object.assign(this, props);
  }
  stopPropagation() { this.stopped = true; super.stopPropagation(); }
}
const swallowed = (ev) => ev.defaultPrevented && ev.stopped;

function world(startMs, { connection = 'ready', view = { kind: 'track', title: 'Night Drive', artist: 'Halden Coast', playing: true }, waiting = null } = {}) {
  const doc = new Doc();
  const root = new Node('div');
  root.classes.add('new');
  let clock = startMs;
  const timers = new Map();
  let next = 1;
  const state = { connection };
  // the waiting chat of these tests is the PC's alert that waits (the calm clock reads the alerts now)
  if (waiting && waiting.state === 'needs') state.alerts = { alerts: [{ id: 1, source: 'Claude Code', what: 'waits', name: '', needsYou: true, sinceMs: 0 }] };
  const watched = new Set();
  const storeListeners = new Set();
  const store = {
    getState: () => state,
    subscribe: (fn) => { storeListeners.add(fn); return () => storeListeners.delete(fn); },
    watch: (s) => watched.add(s),
    unwatch: (s) => watched.delete(s),
  };
  const chatUse = new Map();
  const chats = {
    views: () => (waiting ? [waiting] : []),
    use: (owner, on) => { if (on) chatUse.set(owner, true); else chatUse.delete(owner); },
  };
  const player = { view: () => view };
  const calls = { cover: 0, wake: 0 };
  const storage = memoryStorage();
  const choice = createCalmChoice({ storage });
  const calm = createCalm({
    root, store, chats, player, choice, doc,
    now: () => new Date(clock),
    perf: () => clock - startMs,   // this device's performance.now(), from the page's start
    later: (fn, ms) => { const id = next++; timers.set(id, { fn, due: clock + ms }); return id; },
    cancel: (id) => { timers.delete(id); },
    onCover: () => { calls.cover += 1; },
    onWake: () => { calls.wake += 1; },
  });
  const w = {
    doc, root, store, watched, chats, chatUse, calm, choice, storage, timers, calls, state,
    now: () => clock,
    at: (h, m, s = 0) => new Date(2026, 11, 26, h, m, s).getTime(),
    // runs the timers that come due on the way, in order, and then stands at the new time
    advance(ms) {
      const end = clock + ms;
      for (;;) {
        const due = [...timers.entries()].filter(([, t]) => t.due <= end).sort((a, b) => a[1].due - b[1].due)[0];
        if (!due) break;
        clock = due[1].due;
        timers.delete(due[0]);
        due[1].fn();
      }
      clock = end;
    },
    send(type, props) {
      const ev = new Ev(type, props);
      doc.dispatchEvent(ev);
      return ev;
    },
    down: (pointerId = 1) => w.send('pointerdown', { pointerId }),
    up: (pointerId = 1) => w.send('pointerup', { pointerId }),
    click: () => w.send('click', {}),
    key: (key = 'a') => w.send('keydown', { key }),
    setStore(extra) { Object.assign(state, extra); for (const fn of storeListeners) fn(); },
    cover: () => root.querySelector('.calm'),
    text: (cls) => root.querySelector(cls),
  };
  return w;
}

function memoryStorage() {
  const values = new Map();
  return { getItem: (k) => (values.has(k) ? values.get(k) : null), setItem: (k, v) => values.set(k, String(v)), removeItem: (k) => values.delete(k) };
}

const DAY = (h, m, s = 0) => new Date(2026, 11, 26, h, m, s).getTime();

// ---- the choice, the night and the drift

test('the calm clock is on at first, and the choice is kept in the browser under its key', () => {
  const storage = memoryStorage();
  const choice = createCalmChoice({ storage });
  assert.equal(choice.on(), true);
  let told = 0;
  choice.subscribe(() => { told += 1; });
  choice.set(false);
  assert.equal(choice.on(), false);
  assert.equal(storage.getItem(CALM_KEY), 'false');
  assert.equal(told, 1);
  assert.equal(createCalmChoice({ storage }).on(), false, 'read back on the next visit');
});

test('an unreadable choice means on', () => {
  const broken = { getItem: () => '{not json', setItem: () => { throw new Error('full'); } };
  assert.equal(createCalmChoice({ storage: broken }).on(), true);
});

test('night is 22:00 up to 7:00 on the device clock', () => {
  assert.equal(isNight(new Date(2026, 11, 26, 21, 59)), false);
  assert.equal(isNight(new Date(2026, 11, 26, 22, 0)), true);
  assert.equal(isNight(new Date(2026, 11, 26, 6, 59)), true);
  assert.equal(isNight(new Date(2026, 11, 26, 7, 0)), false);
});

test('the clock drifts a few pixels each minute, along a fixed loop, the same in the same minute', () => {
  const at = (m) => driftAt(new Date(2026, 11, 26, 14, m));
  const a = at(0), b = at(1);
  assert.notDeepEqual(a, b, 'it moves from one minute to the next');
  assert.deepEqual(at(0), a, 'the same minute, the same place');
  for (let m = 0; m < 60; m += 1) {
    const { x, y } = at(m);
    assert.ok(Math.abs(x) <= 12 && Math.abs(y) <= 26, `minute ${m} moves a few pixels`);
  }
  const night = driftAt(new Date(2026, 11, 26, 23, 0));
  assert.ok(Math.abs(night.y) <= 26);
});

// ---- when it comes

test('it comes after five minutes without a touch, and not a second before', () => {
  const w = world(DAY(10, 0));
  w.calm.start();
  w.advance(IDLE_MS - 1000);
  assert.equal(w.cover(), null);
  w.advance(1000);
  assert.ok(w.cover(), 'the cover is there at five minutes');
  assert.equal(w.calls.cover, 1);
  assert.ok(w.watched.has('media'), 'the song is watched while it covers');
  assert.equal(w.chatUse.get('calm'), true, 'the chats are watched while it covers');
});

test('a touch starts the five minutes again', () => {
  const w = world(DAY(10, 0));
  w.calm.start();
  w.advance(4 * 60_000);
  w.down(); w.up();   // a touch of the page: it is not swallowed
  w.advance(4 * 60_000);
  assert.equal(w.cover(), null, 'four minutes after the touch: not yet');
  w.advance(60_000);
  assert.ok(w.cover());
});

test('mouse movement and keys count as activity too', () => {
  const w = world(DAY(10, 0));
  w.calm.start();
  w.advance(4 * 60_000);
  w.send('pointermove', { pointerId: 1 });
  w.advance(4 * 60_000);
  assert.equal(w.cover(), null);
  w.key('x');   // on the page, a key is not swallowed
  w.advance(4 * 60_000);
  assert.equal(w.cover(), null);
});

test('not while a finger is down, and it comes once the finger is up', () => {
  const w = world(DAY(10, 0));
  w.calm.start();
  w.down(1);
  w.advance(IDLE_MS + 5000);
  assert.equal(w.cover(), null, 'a held button holds it back');
  w.up(1);
  w.advance(1000);
  assert.ok(w.cover(), 'the next look, a second later, covers');
});

test('not while a question sheet is open', () => {
  const w = world(DAY(10, 0));
  w.calm.start();
  const sheet = new Node('div');
  sheet.classes.add('sheet');
  const body = new Node('div');
  const question = new Node('div');
  question.classes.add('ask');
  body.append(question);
  sheet.append(body);
  w.root.append(sheet);
  w.advance(IDLE_MS + 5000);
  assert.equal(w.cover(), null, 'a question holds it back');
  sheet.remove();
  w.advance(1000);
  assert.ok(w.cover(), 'and it comes when the question is gone');
});

test('not on the connect page: stopped, nothing comes and no timer is left', () => {
  const w = world(DAY(10, 0));
  w.calm.start();
  w.calm.stop();
  assert.equal(w.timers.size, 0);
  w.advance(10 * 60_000);
  assert.equal(w.cover(), null);
});

test('switched off in Settings: nothing comes, no timer is left, and it is back when switched on', () => {
  const w = world(DAY(10, 0));
  w.calm.start();
  w.choice.set(false);
  assert.equal(w.timers.size, 0, 'no timer left after it is switched off');
  w.advance(10 * 60_000);
  assert.equal(w.cover(), null);
  w.choice.set(true);
  w.advance(IDLE_MS);
  assert.ok(w.cover());
});

test('a chat that starts to need an answer does not wake a screen that covers', () => {
  const w = world(DAY(10, 0), { waiting: { name: 'Claude', state: 'needs', away: false } });
  w.calm.start();
  w.advance(IDLE_MS);
  assert.ok(w.cover());
  w.setStore({ connection: 'ready' });   // news from the store while it covers
  assert.ok(w.cover(), 'still covered: nothing about a chat wakes it');
  assert.equal(w.calls.wake, 0);
});

// ---- the first touch only wakes

test('the first touch only wakes: its down, up and click are swallowed, and the next touch works', () => {
  const w = world(DAY(10, 0));
  w.calm.start();
  w.advance(IDLE_MS);
  const down = w.down(1);
  assert.ok(swallowed(down), 'the page gets no pointer down');
  assert.equal(w.cover(), null, 'the cover is gone');
  assert.equal(w.calls.wake, 1);
  assert.ok(swallowed(w.up(1)), 'nor the pointer up');
  assert.ok(swallowed(w.click()), 'nor the click');
  const next = w.down(2);
  assert.equal(swallowed(next), false, 'the next touch is let through');
  assert.equal(next.defaultPrevented, false);
  assert.equal(swallowed(w.up(2)), false);
  assert.equal(swallowed(w.click()), false, 'and its click too');
});

test('a second finger on the waking touch and a long press are swallowed too', () => {
  const w = world(DAY(10, 0));
  w.calm.start();
  w.advance(IDLE_MS);
  assert.ok(swallowed(w.down(1)));
  assert.ok(swallowed(w.down(2)), 'a second finger');
  w.advance(3000);
  assert.ok(swallowed(w.up(2)));
  assert.ok(swallowed(w.up(1)), 'the long press ends and is swallowed');
});

test('the touch events of the waking touch are swallowed as well', () => {
  const w = world(DAY(10, 0));
  w.calm.start();
  w.advance(IDLE_MS);
  w.down(1);
  assert.ok(swallowed(w.send('touchstart', {})));
  w.up(1);
  assert.ok(swallowed(w.send('touchend', {})));
  assert.ok(swallowed(w.send('mousedown', {})));
  assert.ok(swallowed(w.send('mouseup', {})));
});

test('a key wakes and does nothing else: the key down is swallowed, the key up is let through', () => {
  const w = world(DAY(10, 0));
  w.calm.start();
  w.advance(IDLE_MS);
  assert.ok(swallowed(w.key('a')));
  assert.equal(w.cover(), null);
  assert.equal(w.calls.wake, 1);
  assert.equal(swallowed(w.send('keyup', { key: 'a' })), false);
});

test('a touch that comes after the waking touch has ended is never swallowed, even when no click came', () => {
  const w = world(DAY(10, 0));
  w.calm.start();
  w.advance(IDLE_MS);
  w.down(1);
  w.up(1);
  w.advance(1000);   // no click came: the waking touch is over
  assert.equal(swallowed(w.down(3)), false);
});

// ---- what the cover shows

test('by day: the time, the date, the song with its artist, and "<chat> waits for your answer" with a lamp', () => {
  const w = world(DAY(14, 5), { waiting: { name: 'Claude', state: 'needs', away: false } });
  w.calm.start();
  w.advance(IDLE_MS);
  const cover = w.cover();
  assert.equal(cover.classes.has('night'), false);
  const time = cover.querySelector('.t');
  assert.equal(time.textContent, clockText(new Date(DAY(14, 10))));
  assert.equal(time.attrs.datetime, '14:10');
  assert.equal(cover.querySelector('.d').hidden, false);
  assert.match(cover.querySelector('.d').textContent, /Saturday|December/);
  assert.equal(cover.querySelector('.m').hidden, false);
  assert.equal(cover.querySelector('.m').children[1].textContent, 'Night Drive, Halden Coast');
  assert.equal(cover.querySelector('.waits').hidden, false, 'the lamp row shows');
  assert.equal(cover.querySelector('.waits').children[1].textContent, 'Claude waits for your answer');
  assert.equal(cover.querySelector('.waits').children[1].hidden, false);
});

test('the calm clock: the first alert that waits in amber, and under it the next one with "and N more"', () => {
  const w = world(DAY(14, 5));
  const alert = (id, source, what, name = '', needsYou = false) => ({ id, source, what, name, needsYou, sinceMs: 0 });
  w.setStore({ alerts: { alerts: [alert(1, 'Claude Code', 'waits', '', true), alert(2, 'Button', 'failed', 'Tests'), alert(3, 'OpenCode', 'done'), alert(4, 'Button', 'failed', 'Back up')] } });
  w.calm.start();
  w.advance(IDLE_MS);
  const cover = w.cover();
  assert.equal(cover.querySelector('.waits').children[1].textContent, 'Claude waits for your answer');
  assert.equal(cover.querySelector('.waitmore').hidden, false);
  assert.equal(cover.querySelector('.waitmore').textContent, 'Tests failed, and 2 more');
});

test('the calm clock: nothing in amber when no alert waits', () => {
  const w = world(DAY(14, 5));
  w.setStore({ alerts: { alerts: [{ id: 3, source: 'OpenCode', what: 'done', name: '', needsYou: false, sinceMs: 0 }] } });
  w.calm.start();
  w.advance(IDLE_MS);
  assert.equal(w.cover().querySelector('.waits').hidden, true);
  assert.equal(w.cover().querySelector('.waitmore').hidden, true);
});

test('by day nothing playing gives no song row', () => {
  const w = world(DAY(14, 5), { view: { kind: 'track', title: 'Song', artist: 'Band', playing: false } });
  w.calm.start();
  w.advance(IDLE_MS);
  assert.equal(w.cover().querySelector('.m').hidden, true);
});

test('at night only the time shows, darker, and a waiting chat shows only its lamp', () => {
  const w = world(DAY(23, 0), { waiting: { name: 'Claude', state: 'needs', away: false } });
  w.calm.start();
  w.advance(IDLE_MS);
  const cover = w.cover();
  assert.equal(cover.classes.has('night'), true);
  assert.equal(cover.querySelector('.d').hidden, true, 'no date');
  assert.equal(cover.querySelector('.m').hidden, true, 'no song');
  assert.equal(cover.querySelector('.waits').hidden, false, 'the lamp shows');
  assert.equal(cover.querySelector('.waits').children[1].hidden, true, 'and no words');
  assert.equal(cover.querySelector('.t').textContent, clockText(new Date(DAY(23, 5))));
});

test('a chat that does not need an answer, or is away, shows no lamp', () => {
  const w = world(DAY(14, 5), { waiting: { name: 'Claude', state: 'working', away: false } });
  w.calm.start();
  w.advance(IDLE_MS);
  assert.equal(w.cover().querySelector('.waits').hidden, true);
});

test('the time changes at the next minute, without a timer every second', () => {
  const w = world(DAY(14, 5, 30));
  w.calm.start();
  w.advance(IDLE_MS);   // 14:10:30
  const time = () => w.cover().querySelector('.t').textContent;
  const before = time();
  w.advance(29_000);
  assert.equal(time(), before);
  w.advance(1000);      // 14:11:00
  assert.equal(time(), clockText(new Date(DAY(14, 11))));
});

test('the drift is applied by a transform, and the page stands still between minutes', () => {
  const w = world(DAY(14, 5));
  w.calm.start();
  w.advance(IDLE_MS);
  const first = w.cover().querySelector('.in').style.transform;
  assert.match(first, /^translate\(-?\d+px, -?\d+px\)$/);
  w.advance(60_000);
  assert.notEqual(w.cover().querySelector('.in').style.transform, first, 'moves once a minute');
});

test('with the PC away the clock stays, and the song and the chats go', () => {
  const w = world(DAY(14, 5), { connection: 'offline', waiting: { name: 'Claude', state: 'needs', away: true } });
  w.calm.start();
  w.advance(IDLE_MS);
  const cover = w.cover();
  assert.ok(cover, 'the clock covers');
  assert.equal(cover.querySelector('.t').textContent, clockText(new Date(DAY(14, 10))));
  assert.equal(cover.querySelector('.m').hidden, true);
  assert.equal(cover.querySelector('.waits').hidden, true);
});

test('when it covers the page behind is told, and it wakes up as before with the streams let go', () => {
  const w = world(DAY(14, 5));
  w.calm.start();
  w.advance(IDLE_MS);
  assert.equal(w.calls.cover, 1);
  w.down(1); w.up(1);
  assert.equal(w.calls.wake, 1);
  assert.equal(w.watched.has('media'), false, 'the song is let go on waking');
  assert.equal(w.chatUse.has('calm'), false, 'and the chats');
});

test('after it has covered and woken, the next five minutes start again', () => {
  const w = world(DAY(14, 5));
  w.calm.start();
  w.advance(IDLE_MS);
  w.down(1); w.up(1); w.click();
  w.advance(4 * 60_000);
  assert.equal(w.cover(), null);
  w.advance(60_000);
  assert.ok(w.cover());
});

test('stop removes the cover, the listeners and every timer', () => {
  const w = world(DAY(14, 5));
  w.calm.start();
  w.advance(IDLE_MS);
  w.calm.stop();
  assert.equal(w.cover(), null);
  assert.equal(w.timers.size, 0);
  assert.equal(swallowed(w.down(1)), false, 'the page gets touches again');
});

test('destroy leaves no timer and no listener', () => {
  const w = world(DAY(14, 5));
  w.calm.start();
  w.calm.destroy();
  assert.equal(w.timers.size, 0);
  w.advance(10 * 60_000);
  assert.equal(w.cover(), null);
  assert.equal(swallowed(w.key('a')), false);
});

test('the song and the chat\'s words are one line each, cut with dots at the end; the icon or lamp stays beside the first letter', () => {
  const w = world(DAY(14, 5), { waiting: { name: 'Claude', state: 'needs', away: false } });
  w.calm.start();
  w.advance(IDLE_MS);
  const cover = w.cover();
  const song = cover.querySelector('.m'), waits = cover.querySelector('.waits');
  assert.ok(song.children[1].classList.contains('w'), 'the song words are cut with dots, not wrapped');
  assert.ok(waits.children[1].classList.contains('w'), 'the chat words are cut with dots, not wrapped');
  assert.ok(song.children[0].classList.contains('ic'), 'the note is first, so it stands beside the first letter');
});

test('the cover says the timer that ends first, counts it each second, and says when it is up', () => {
  const w = world(dayAt());
  w.setStore({ timers: { timers: [{ macroId: 'a', name: 'Tea', state: 'TIMER_STATE_RUNNING', lengthMs: 600_000, leftMs: 400_000 }] }, timersAt: 0 });
  w.calm.start();
  w.advance(IDLE_MS);
  assert.ok(w.watched.has('timers'), 'the timers are watched while the cover is there');
  const line = w.text('.tl');
  assert.equal(line.hidden, false);
  assert.equal(line.children[1].textContent, 'Tea in 1:40');
  assert.equal(line.children[0].hidden, true, 'no amber dot while it runs');
  w.advance(1000);
  assert.equal(line.children[1].textContent, 'Tea in 1:39', 'the time is drawn each second');
  w.advance(100_000);
  assert.equal(line.children[1].textContent, 'Tea: time is up');
  assert.equal(line.children[0].hidden, false, 'the amber dot says it is up');
});

test('at night the timer shows only its amber dot when it is up, and nothing while it runs', () => {
  const w = world(dayAt(23, 30));
  w.setStore({ timers: { timers: [{ macroId: 'a', name: 'Tea', state: 'TIMER_STATE_RUNNING', lengthMs: 600_000, leftMs: 400_000 }] }, timersAt: 0 });
  w.calm.start();
  w.advance(IDLE_MS);
  assert.equal(w.text('.tl').hidden, true);
  w.advance(100_000);
  assert.equal(w.text('.tl').hidden, false);
  assert.equal(w.text('.tl').children[0].hidden, false);
  assert.equal(w.text('.tl').children[1].hidden, true, 'the words are not shown at night');
});

test('the PC away: no timer line, and the timers are let go when the cover goes', () => {
  const w = world(dayAt(), { connection: 'reconnecting' });
  w.setStore({ timers: { timers: [{ macroId: 'a', name: 'Tea', state: 'TIMER_STATE_UP', lengthMs: 600_000, leftMs: 0 }] }, timersAt: 0 });
  w.calm.start();
  w.advance(IDLE_MS);
  assert.equal(w.text('.tl').hidden, true);
  w.down();
  w.up();
  assert.equal(w.watched.has('timers'), false, 'the timers are let go on waking');
});

function dayAt(h = 10, m = 0) { return new Date(2026, 11, 26, h, m).getTime(); }
