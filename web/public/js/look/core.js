// How things feel: press, slide, spring, sheet. Plain module, no libraries.
import { createPictures } from './pictures.js';

const SVG = 'http://www.w3.org/2000/svg';

export function h(tag, props = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === 'class') el.className = v;
    else if (k === 'icon') drawIcon(el, v);
    else if (k.startsWith('--')) el.style.setProperty(k, v);
    else if (k in el && !k.startsWith('aria') && k !== 'role') el[k] = v;
    else el.setAttribute(k, v);
  }
  el.append(...kids.flat().filter(k => k != null && k !== false));
  return el;
}

// The pictures: the page set here at once, the others asked of the PC once (look/pictures.js). A picture that is not
// here yet shows its name; when it arrives, the elements that wait for it are drawn again.
const pictures = createPictures({
  arrived: (name) => document.querySelectorAll('[data-pic-wait]').forEach((el) => { if (el.dataset.picWait === name) drawIcon(el, name); }),
});
/** Asks the PC again for the pictures whose request failed: called when the PC's list arrives. */
export const retryPictures = () => pictures.retry();

// Sets a picture on an element, only when it changed.
export function drawIcon(el, name) {
  const markup = pictures.markupOf(name);
  if (markup === null) {
    if (el.dataset.picWait !== name || el.dataset.n !== '') {
      el.dataset.n = '';
      el.dataset.picWait = name;
      const words = document.createElement('span');
      words.className = 'pic-name';
      words.textContent = name.replace(/-/g, ' ');
      el.replaceChildren(words);
    }
    return;
  }
  if (el.dataset.n !== name) {
    el.dataset.n = name;
    delete el.dataset.picWait;
    el.innerHTML = `<svg class="i" viewBox="0 0 256 256" aria-hidden="true">${markup}</svg>`;
  }
}
export const setText = (el, t) => { if (el.textContent !== String(t)) el.textContent = t; };
/** A name as its words and the spaces between them: ['Visual', ' ', 'Studio']. */
export const wordsOf = (name) => String(name ?? '').split(/(\s+)/).filter((part) => part !== '');
/** A name set as words, each in a span of its own: a word too long for its tile is cut with "…" (client.css, .panel .nm). */
export function setWords(el, name) {
  const text = String(name ?? '');
  if (el.dataset.words === text) return;
  el.dataset.words = text;
  el.replaceChildren(...wordsOf(text).map((part) => (/\s/.test(part) ? part : h('span', {}, part))));
}
export const calm = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
export const buzz = p => { if (navigator.vibrate && navigator.userActivation?.hasBeenActive !== false) navigator.vibrate(p); };   // browsers refuse before the first touch
export const clamp = (x, a, b) => Math.min(b, Math.max(a, x));

// the last thing used was a finger or the mouse, not the keyboard
for (const [t, on] of [['pointerdown', true], ['keydown', false]]) globalThis.addEventListener?.(t, () => document.documentElement.classList.toggle('touched', on), true);

// Reacts on finger down, acts on finger up. Sliding off cancels, sliding back does not. Enter and Space do the same as a finger.
// Two things may be asked for at the touch: `hold()` returns what 0.6 s on the button does, and `keys()` presses keys
// that stay down and returns what lets them go. Either way the lift is then no tap.
const HOLD_MS = 600;
const SLIP = 10;                  // a finger that moved this far is scrolling or swiping, not holding
const pressing = new Set();       // what ends each press that is on
export const cancelPress = () => [...pressing].forEach(end => end());
export function press(el, { tap, hold, keys } = {}) {
  let id = null, timer, held = false, lift = null, at = null;
  // while keys are down the lift is heard on the whole window too: a key that was moved or covered may not get it
  const elsewhere = e => { if (e.pointerId === id) end(); };
  const watch = on => ['pointerup', 'pointercancel'].forEach(type => globalThis[on ? 'addEventListener' : 'removeEventListener']?.(type, elsewhere, true));
  const end = () => {
    id = null; clearTimeout(timer); el.classList.remove('down'); pressing.delete(end);
    const up = lift;
    lift = null;
    if (up) { watch(false); up(); }
  };
  el.letGo = end;
  const inside = e => { const r = el.getBoundingClientRect(); return e.clientX > r.left - 10 && e.clientX < r.right + 10 && e.clientY > r.top - 10 && e.clientY < r.bottom + 10; };
  const start = (who, e) => {
    id = who; held = false; pressing.add(end); el.classList.add('down'); buzz(8);
    at = e && [e.clientX, e.clientY];
    lift = keys?.() || null;
    if (lift) watch(true);
    const later = !lift && hold?.();
    if (later) timer = setTimeout(() => { held = true; buzz([12, 40, 12]); later(); }, HOLD_MS);
  };
  const dead = () => id !== null || el.getAttribute('aria-disabled') === 'true';
  // the lift of the press that is on
  const done = (e, ok) => { const acts = ok && !held && !lift; end(); if (acts) tap(e); };
  el.addEventListener('pointerdown', e => {
    if (e.button || dead()) return;
    el.setPointerCapture(e.pointerId); start(e.pointerId, e);
  });
  const typed = e => e.key === 'Enter' || e.key === ' ';
  el.addEventListener('keydown', e => { if (typed(e)) { e.preventDefault(); if (!e.repeat && !dead()) start('key'); } });
  el.addEventListener('keyup', e => { if (!typed(e)) return; e.preventDefault(); if (id === 'key') done(e, true); });
  el.addEventListener('blur', () => { if (id === 'key') end(); });
  el.addEventListener('pointermove', e => {
    if (e.pointerId !== id) return;
    // keys that are down come up with a finger that leaves, and stay up when it comes back
    if (lift) { if (!inside(e)) end(); return; }
    if (!inside(e) || (at && Math.hypot(e.clientX - at[0], e.clientY - at[1]) > SLIP)) clearTimeout(timer);
    el.classList.toggle('down', inside(e));
  });
  el.addEventListener('pointerup', e => { if (e.pointerId === id) done(e, inside(e)); });
  el.addEventListener('pointercancel', e => { if (e.pointerId === id) end(); });
  el.addEventListener('lostpointercapture', e => { if (lift && e.pointerId === id) end(); });
  // screen readers arrive as a click without a pointer
  el.addEventListener('click', e => { if (e.detail === 0 && el.getAttribute('aria-disabled') !== 'true') tap(e); });
  el.addEventListener('contextmenu', e => e.preventDefault());
  return el;
}

// damping 1 = no bounce; response = how fast, in seconds. Starts from any place and speed, can be stopped at any moment.
export function spring({ from, to, v = 0, damping = 1, response = .34, step, done }) {
  const w = 2 * Math.PI / response, me = { x: from, v, stop: () => { over = true; cancelAnimationFrame(raf); } };
  let raf, last, over = false;
  const tick = now => {
    const dt = Math.min(.032, (now - (last ?? now - 16)) / 1000) / 4; last = now;
    for (let i = 0; i < 4; i++) { me.v += (-w * w * (me.x - to) - 2 * damping * w * me.v) * dt; me.x += me.v * dt; }
    if (Math.abs(me.x - to) < .3 && Math.abs(me.v) < 8) { me.x = to; me.v = 0; step(to); done && done(); return; }
    step(me.x); if (!over) raf = requestAnimationFrame(tick);   // step() may have stopped it
  };
  if (calm()) { me.x = to; step(to); done && done(); } else raf = requestAnimationFrame(tick);
  return me;
}
export const project = v => (v / 1000) * .99 / (1 - .99);                 // where a flick would come to rest
export const rubber = (over, size) => (over * size * .55) / (size + .55 * Math.abs(over)); // soft edge
// speed over the last 80 ms, in px per second. The time since the last move counts too: a finger that rests has no speed.
export function speedometer() {
  let h = [];
  const recent = t => { h = h.filter(p => t - p[0] < 80); };
  return {
    add: x => { const t = performance.now(); h.push([t, x]); recent(t); },
    get: () => { const t = performance.now(); recent(t); return h.length < 2 ? 0 : (h[h.length - 1][1] - h[0][1]) / Math.max(1, h[h.length - 1][0] - h[0][0], t - h[0][0] - 16) * 1000; },
  };
}

// An ordinary button that presses like a key.
export function button({ label, icon: ic, color = 'slate', lit, square, title, tap, cls = '' }) {
  const el = h('button', { type: 'button', class: `key btn ${lit ? 'lit' : ''} ${square ? 'square' : ''} ${cls}`, 'data-c': color },
    h('span', { class: 'cap' }, ic && h('span', { class: 'ic', icon: ic }), label && h('span', { class: 'lb' }, label)));
  if (title) el.setAttribute('aria-label', title);
  return press(el, { tap });
}

// A deck key, painted from a view: { id, name, color, icon, state, lamp, word, time, say, away }.
// state is ready, sent, running (a moving bar), open (a still amber lamp), done or failed. el.update(view) paints it; call it as often as you like.
export function deckKey(view, { tap, hold, keys } = {}) {
  const ic = h('span', { class: 'ic' }), nm = h('span', { class: 'nm' }), time = h('span', { class: 'num' }), word = h('span');
  const el = h('button', { type: 'button', class: 'key' }, h('span', { class: 'cap' }, ic, h('i', { class: 'lamp' }), nm, h('span', { class: 'st' }, time, word)));
  el.update = k => {
    el.dataset.c = k.color; el.dataset.state = k.state;
    if (k.id != null) el.dataset.id = k.id;
    el.classList.toggle('lamped', !!k.lamp); el.classList.toggle('two', !!(k.word || k.time)); el.classList.toggle('warned', !!k.warn);
    drawIcon(ic, k.icon);
    setWords(nm, k.name); setText(word, k.word || ''); setText(time, k.time || '');
    el.setAttribute('aria-label', [k.name, k.say || k.word || (k.state === 'running' && 'Running')].filter(Boolean).join(', '));
    el.setAttribute('aria-disabled', String(!!k.away));
  };
  el.update(view);
  if (tap) press(el, { tap, hold, keys });
  return el;
}
// Pages side by side, moved by the finger and sprung to one of them. pages(): how many; at(): the chosen one; turn(i): a swipe chose one.
// moving(i) follows it, also between two (1.4); hold(on) says when it starts and when it has come to rest.
export function slider(box, track, { pages, at, turn, moving = () => {}, hold = () => {} }) {
  let x = 0, stopper = null, drag = null, sp = null;
  const W = () => box.clientWidth || 1;
  function setX(v) { x = v; track.style.transform = `translateX(${v}px)`; if (stopper || drag?.taking) moving(-v / W()); }
  const stop = () => { stopper?.stop(); stopper = null; };
  function settle(to, v = 0, damping = 1) {
    stop();
    hold(true);
    let done = false;
    const s = spring({ from: x, to, v, damping, response: .34, step: setX, done: () => { done = true; stopper = null; hold(false); } });
    if (!done) stopper = s;
  }
  box.addEventListener('pointerdown', e => {
    if (e.button || pages() < 2) return;
    stop();   // a new touch stops the spring where it is
    drag = { id: e.pointerId, sx: e.clientX, sy: e.clientY, x0: x, taking: false };
    sp = speedometer();
  });
  box.addEventListener('pointermove', e => {
    if (!drag || e.pointerId !== drag.id) return;
    const dx = e.clientX - drag.sx, dy = e.clientY - drag.sy;
    if (!drag.taking) {
      if (Math.hypot(dx, dy) < 10) return;
      if (Math.abs(dy) > Math.abs(dx)) { drag = null; return; }   // mostly up or down: not ours
      Object.assign(drag, { taking: true, sx: e.clientX, x0: x });
      box.setPointerCapture(e.pointerId); cancelPress(); hold(true);
      return;
    }
    const w = W(), lo = -(pages() - 1) * w;
    let nx = drag.x0 + dx;
    if (nx > 0) nx = rubber(nx, w); else if (nx < lo) nx = lo + rubber(nx - lo, w);
    setX(nx); sp.add(nx);
  });
  const release = e => {
    if (!drag || e.pointerId !== drag.id) return;
    const moved = drag.taking; drag = null;
    if (!moved) return settle(-at() * W());
    const v = sp.get(), w = W(), from = at();
    // a short flick is enough; without speed the nearer page wins
    const near = Math.abs(v) > 350 ? (v < 0 ? Math.floor(-x / w) + 1 : Math.ceil(-x / w) - 1) : Math.round(-x / w);
    const to = clamp(clamp(near, 0, pages() - 1), from - 1, from + 1);
    turn(to);
    settle(-to * w, v, Math.abs(v) > 300 ? .85 : 1);
  };
  box.addEventListener('pointerup', release);
  box.addEventListener('pointercancel', release);
  // the device turned, or the window changed: the open page stays in place
  new ResizeObserver(() => { if (!drag && !stopper) setX(-at() * W()); }).observe(box);
  return {
    go: i => settle(-i * W(), stopper?.v || 0),
    jump(i) { stop(); hold(false); setX(-i * W()); },
    // the pages moved under the finger by dx; `i` is where the chosen one is now
    shift(dx, i) { if (drag) drag.x0 += dx; setX(x + dx); if (stopper) settle(-i * W(), stopper.v); },
    width: W,
  };
}

// Choosing one of a few. `items` may be a function: names can change, come and go.
// While all names fit they are equally wide. When they do not, they take their own width, the row slides sideways, and `all`
// (a button that shows every name at once) stands beside it. The marker can stand between two (place(1.4)), so it follows a finger.
export function seg({ items, get, set, label, all }) {
  const names = typeof items === 'function' ? items : () => items;
  const thumb = h('i', { class: 'thumb' }), row = h('div', { class: 'segrow', role: 'radiogroup', 'aria-label': label }, thumb);
  const slot = h('div', { class: 'seg' }, row), el = all ? h('div', { class: 'segs' }, slot, all) : slot;
  const btns = row.getElementsByTagName('button');
  let sig = '', at = -1, slide = null, pan = null, slid = false;
  const edges = () => { slot.classList.toggle('before', row.scrollLeft > 1); slot.classList.toggle('after', row.scrollLeft < row.scrollWidth - row.clientWidth - 1); };
  // names in their own width: do they all go into the room there is without the extra button?
  const fits = () => {
    el.classList.remove('many'); row.classList.add('measure');
    const need = [...btns].reduce((sum, b) => sum + b.offsetWidth, 8), room = el.clientWidth;
    row.classList.remove('measure');
    el.classList.toggle('many', need > room);
  };
  el.row = row;
  const choose = b => { const i = [...btns].indexOf(b); if (i === get()) return; buzz(8); set(i); el.update(); };
  // soon after a swipe some browsers swallow the click, so a finger that did not slide chooses as it lifts
  let touch = null, chosenAt = -Infinity;
  row.addEventListener('pointerdown', e => { touch = e.pointerType === 'touch' ? { b: e.target.closest('button'), x: e.clientX, y: e.clientY } : null; });
  row.addEventListener('pointerup', e => { if (touch?.b && Math.hypot(e.clientX - touch.x, e.clientY - touch.y) < 10) { chosenAt = performance.now(); choose(touch.b); } touch = null; });
  // the row has moved under the finger by the time the browser's click comes, so that click lands on a neighbour: drop it
  row.addEventListener('click', e => { if (performance.now() - chosenAt < 500) e.stopPropagation(); }, true);
  el.place = i => {
    if (!btns.length || !row.clientWidth) return;
    const lo = clamp(Math.floor(i), 0, btns.length - 1), a = btns[lo], b = btns[lo + 1] || a, f = i - lo;
    const x = a.offsetLeft + (b === a || f < 0 ? f * 12 : f * (b.offsetLeft - a.offsetLeft)), w = a.offsetWidth + clamp(f, 0, 1) * (b.offsetWidth - a.offsetWidth);
    thumb.style.width = w + 'px'; thumb.style.transform = `translateX(${x}px)`;
    // the open one is always in view, with a piece of the next one on each side
    if (el.classList.contains('many')) { slide?.stop(); slide = null; row.scrollLeft = clamp(row.scrollLeft, x + w + 44 - row.clientWidth, x - 44); }
    edges();
  };
  el.update = () => {
    const list = names(), i = get();
    while (btns.length > list.length) btns[btns.length - 1].remove();
    while (btns.length < list.length) row.append(h('button', { type: 'button', role: 'radio', onclick: e => choose(e.currentTarget) }));
    list.forEach((t, j) => { setText(btns[j], t); btns[j].setAttribute('aria-checked', j === i); btns[j].tabIndex = j === i ? 0 : -1; });
    const now = [list.join('\n'), el.clientWidth, row.className].join('|');
    if (el.classList.contains('dragging') || (now === sig && at === i) || !el.clientWidth) return;
    if (now === sig) { at = i; return el.place(i); }   // only a choice slides the marker; new names and sizes just are there
    sig = now; at = i;
    fits();
    thumb.style.transition = 'none'; el.place(i); thumb.offsetWidth; thumb.style.transition = '';
  };
  row.addEventListener('scroll', edges, { passive: true });
  row.addEventListener('wheel', e => { if (!el.classList.contains('many') || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return; e.preventDefault(); row.scrollLeft += e.deltaY; }, { passive: false });
  // A finger slides the row by itself (the browser does that). The mouse does the same here, for looking at a device on the PC.
  if (all && !all.dataset.sorts) {
    row.addEventListener('pointerdown', e => { slid = false; slide?.stop(); slide = null; if (e.pointerType === 'mouse' && !e.button && el.classList.contains('many')) pan = { x: e.clientX, from: row.scrollLeft, sp: speedometer() }; });
    row.addEventListener('pointermove', e => {
      if (!pan) return;
      const d = (e.clientX - pan.x);
      if (!slid && Math.abs(d) < 8) return;
      if (!slid) { slid = true; row.setPointerCapture(e.pointerId); pan.x = e.clientX; return; }
      row.scrollLeft = pan.from - d; pan.sp.add(row.scrollLeft);
    });
    const up = () => { if (pan && slid) { const v = pan.sp.get(); slide = spring({ from: row.scrollLeft, to: clamp(row.scrollLeft + project(v) * 2, 0, row.scrollWidth - row.clientWidth), v, response: .6, step: x => { row.scrollLeft = x; } }); } pan = null; };
    row.addEventListener('pointerup', up); row.addEventListener('pointercancel', up);
    row.addEventListener('click', e => { if (slid) { e.stopPropagation(); slid = false; } }, true);
  }
  row.addEventListener('keydown', e => {
    const d = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1, Home: -99, End: 99 }[e.key]; if (!d) return;
    e.preventDefault(); set(clamp(get() + d, 0, btns.length - 1)); el.update(); btns[get()].focus({ preventScroll: true });
  });
  new ResizeObserver(() => el.update()).observe(el);
  document.fonts?.ready.then(() => { sig = ''; el.update(); });
  el.update();
  return el;
}
// A value from 0 to 1 that you push along a slot. The knob stays under the finger where it was grabbed.
// done(v) runs when the finger lifts or a key was pressed; grabbing() says whether a finger is on it now.
export function fader({ label, get, set, done = () => {}, text = v => Math.round(v * 100) + '%', wheel: turns = false }) {
  const knob = h('i', { class: 'knob' });
  const el = h('div', { class: 'fader', role: 'slider', tabIndex: 0, 'aria-label': label, 'aria-valuemin': 0, 'aria-valuemax': 100 }, h('i', { class: 'slot' }, h('i')), knob);
  let grab = null, id;
  const move = e => { const r = el.getBoundingClientRect(), w = knob.getBoundingClientRect().width; set(clamp((e.clientX - r.left - grab) / (r.width - w), 0, 1)); };
  el.addEventListener('pointerdown', e => {
    if (e.button || grab !== null) return;
    id = e.pointerId;
    const k = knob.getBoundingClientRect(), on = e.clientX >= k.left && e.clientX <= k.right;
    grab = on ? e.clientX - k.left : k.width / 2; el.setPointerCapture(e.pointerId); el.classList.add('down'); buzz(8); move(e);
  });
  el.addEventListener('pointermove', e => { if (grab !== null && e.pointerId === id) move(e); });
  for (const t of ['pointerup', 'pointercancel', 'lostpointercapture']) el.addEventListener(t, e => {
    if (e.pointerId !== id || grab === null) return;
    grab = null; el.classList.remove('down'); done(get());
  });
  el.addEventListener('keydown', e => {
    const d = { ArrowRight: .05, ArrowUp: .05, ArrowLeft: -.05, ArrowDown: -.05, PageUp: .2, PageDown: -.2, Home: -1, End: 1 }[e.key]; if (!d) return;
    e.preventDefault(); set(clamp(get() + d, 0, 1)); done(get());
  });
  el.grabbing = () => grab !== null;
  // a finger that is on it lets go now (the device turned, the page was left): the value it has is kept and sent
  el.letGo = () => { if (grab === null) return; grab = null; el.classList.remove('down'); done(get()); };
  // a mouse wheel turns it in steps of 5%, as the arrow keys do, when the caller asks for it
  if (turns) {
    let notch = 0;
    el.addEventListener('wheel', e => {
      e.preventDefault();
      notch += (Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? -e.deltaY : e.deltaX) * (e.deltaMode ? 33 : 1);   // up or right is more
      if (Math.abs(notch) < 40) return;   // a touchpad sends many small ones
      const d = Math.sign(notch) * .05;
      notch = 0;
      set(clamp(get() + d, 0, 1)); done(get());
    }, { passive: false });
  }
  el.update = () => { const v = get(); el.style.setProperty('--v', v); el.setAttribute('aria-valuenow', Math.round(v * 100)); el.setAttribute('aria-valuetext', text(v)); };
  el.update();
  return el;
}

// A switch: on or off, shown by the slot and its knob. get() says what it is now; set(v) is asked the new value.
export function toggle({ label, get, set }) {
  const el = press(h('button', { type: 'button', class: 'switch', role: 'switch', 'aria-label': label }), { tap: () => { set(!get()); el.update(); } });
  el.update = () => el.setAttribute('aria-checked', !!get());
  el.update();
  return el;
}

// The volume as a thumb wheel: a soft rubber grip ring lying in a slot, like the one on a good lens, with 25 lamps above it.
// Inside, everything is measured in px of wheel surface: 0 is silent, SPAN is full, STEP is 2%. The ribs are wider than a step.
const RUBBER = { deep: [12, 12, 14], body: [60, 59, 62], soft: [112, 109, 110], still: [44, 46, 52] };
const mix = (a, b, t) => a.map((x, i) => x + (b[i] - x) * t);
const smooth = (a, b, x) => { const t = clamp((x - a) / (b - a), 0, 1); return t * t * (3 - 2 * t); };
let buzzed = 0;   // when the wheel last vibrated: never closer than 28 ms
// `notches` is how many steps a tick marks (50: every 2%; 10: every tenth). `free` takes away the two ends: a wheel of keys
// turns on without limit. `numbered: false` leaves out a number for screen readers; `text(v, quiet)` says the value in words.
export function wheel({ label, get, set, quiet = () => ({ muted: false, away: false }), notches = 50, free = false, numbered = true, text }) {
  const STEP = 7, SPAN = STEP * 50, RIB = 11, LIP = 4, EDGE = 75 * Math.PI / 180;
  const bound = (x, a, b) => (free ? x : clamp(x, a, b));
  const row = h('div', { class: 'lamps' }), svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('width', '100%'); svg.setAttribute('height', '100%');
  for (let i = 0; i < 25; i++) {
    const c = document.createElementNS(SVG, 'circle');
    c.setAttribute('cx', `${i / .24}%`); c.setAttribute('cy', '50%'); c.setAttribute('r', 2.5);
    svg.append(c);
  }
  row.append(svg);
  const lamps = [...row.querySelectorAll('circle')];
  const cv = h('canvas', { 'aria-hidden': true }), g = cv.getContext('2d');
  const strip = document.createElement('canvas'), sg = strip.getContext('2d');
  const el = h('div', { class: 'wheel', role: 'slider', tabIndex: 0, 'aria-label': label, 'aria-valuemin': 0, 'aria-valuemax': 100 }, row, cv);
  let over = 0;          // px the rubber is stretched past an end
  let finger = null;     // the touch on the wheel
  let thumb = 0;         // where it is, or was: px from the middle
  let dent = 0, denting; // how far the ribs are pressed in there, 0 to 1, and the spring that does it
  let motion = null;     // the roll or spring now running: { stop() }
  let aim = null;        // the step the mouse wheel and the keys are heading for
  let mine = null;       // the value this wheel wrote last: anything else came from another screen
  let drawn = '', last = 0, again, clicked = null;

  // One row of pixels holds the ribs, one the lip. The rows near the two edges blend them; the rows between are all alike.
  function draw() {
    const w = cv.clientWidth, h = cv.clientHeight;
    if (!w) return;
    const v = get(), k = devicePixelRatio, W = Math.round(w * k), H = Math.round(h * k), q = quiet(), dim = q.muted || q.away;
    const key = [v, over, dent, thumb, dim, W, H].join();
    if (key === drawn) return;
    drawn = key;
    if (cv.width !== W || cv.height !== H) { cv.width = W; cv.height = H; }
    const R = w / 2 / Math.sin(EDGE), at = v * SPAN, sf = R * Math.asin(clamp(thumb / R, -1, 1)), reach = w * .3;
    const smear = clamp(Math.abs(at - last) - 1, 0, RIB) * Math.sign(last - at), n = smear ? 8 : 4;   // fast ribs blur, as they do to the eye
    last = at;
    const ribs = new Float32Array(W), lip = new Float32Array(W);
    for (let x = 0; x < W; x++) {
      let sum = 0;
      const light = t => .1 + .9 * Math.max(0, Math.cos(t + .22)) ** 1.6;   // one broad soft light, a little left of the middle
      for (let i = 0; i < n; i++) {
        const a = Math.asin(((x + (i + .5) / n) / k - w / 2) / R), s = R * a, d = s - sf;
        // pressed in, the ribs under the thumb flatten and spread; pushed past an end, the skin stretches most where the thumb is
        const spread = dent * RIB * .34 * (d / RIB) * Math.exp(-d * d / (4.5 * RIB * RIB));
        const u = (s - spread - at - over * Math.exp(-d * d / (2 * reach * reach)) - smear * i / n) / RIB;
        const c = u - Math.round(u), t = clamp((Math.abs(c) - .26) / .24, 0, 1);
        const flat = 1 - .5 * dent * Math.exp(-d * d / (3 * RIB * RIB));
        const lean = (c * 1.1 + Math.sign(c) * 6 * t * (1 - t) * .36) * flat;     // the rib is a little round, its shoulders more
        const shade = 1 - .22 * dent * Math.exp(-d * d / (2.2 * RIB * RIB));
        sum += light(a + lean) * (1 - .58 * flat * t * t * (3 - 2 * t)) * shade * (.3 + .7 * Math.cos(a));
      }
      const a = Math.asin(((x + .5) / k - w / 2) / R);
      ribs[x] = sum / n; lip[x] = light(a) * .5;
    }
    const E = Math.min(Math.ceil((LIP + 5) * k), H >> 1), rows = 2 * E + 1;
    strip.width = W; strip.height = rows;
    const img = sg.createImageData(W, rows), px = img.data;
    const body = mix(RUBBER.body, RUBBER.still, dim ? .7 : 0), soft = mix(RUBBER.soft, RUBBER.still, dim ? .8 : 0);
    for (let y = 0, o = 0; y < rows; y++) {
      const low = y > E, c = (low ? rows - y - .5 : y + .5) / k;   // px from the nearer edge
      const m = y === E ? 1 : smooth(LIP - .5, LIP + 4, c);        // 0 on the lip, 1 on the ribs
      const round = (.45 + .55 * smooth(0, 2, c)) * (low ? .72 : 1) * (1 - .45 * Math.exp(-(((c - LIP) / .9) ** 2)));
      for (let x = 0; x < W; x++, o += 4) {
        const b = lip[x] * round * (1 - m) + ribs[x] * m, t = b * 1.7;
        for (let i = 0; i < 3; i++) px[o + i] = t < 1 ? RUBBER.deep[i] + (body[i] - RUBBER.deep[i]) * t : body[i] + (soft[i] - body[i]) * (t - 1);
        px[o + 3] = 255;
      }
    }
    sg.putImageData(img, 0, 0);
    g.imageSmoothingEnabled = false;
    g.drawImage(strip, 0, 0, W, E, 0, 0, W, E);
    g.drawImage(strip, 0, E, W, 1, 0, E, W, H - 2 * E);
    g.drawImage(strip, 0, E + 1, W, E, 0, H - E, W, E);
    clearTimeout(again);
    if (smear) again = setTimeout(() => { drawn = ''; draw(); }, 80);   // sharp again once it stands
  }
  // the rubber gives under the thumb and comes back when it lifts
  function squash(to) {
    denting?.stop();
    denting = spring({ from: dent * 100, to: to * 100, v: denting?.v || 0, damping: to ? 1 : .55, response: to ? .16 : .3, step: p => { dent = p / 100; draw(); } });
  }

  // short and light for a step, longer and softer for an end
  const TICK = 5, END = 35;
  function tick(ms) {
    if (ms === TICK && performance.now() - buzzed < 29) return;
    const go = () => { buzzed = performance.now(); buzz(ms); };
    const wait = buzzed + 29 - performance.now();
    if (wait > 0) setTimeout(go, wait); else go();
  }
  // every local movement goes through here: the value, the clicks, the picture
  function write(v) {
    if (motion && !finger && mine !== null && get() !== mine) return halt();   // another screen took over while this one rolled on
    v = bound(v, 0, 1);
    const was = get() * notches, now = v * notches;
    // the step reached or passed last on the way here: the same one again (settling back onto it) stays silent
    const at = n => now > was ? Math.floor(n + 1e-6) : Math.ceil(n - 1e-6);
    if (get() !== mine) clicked = null;
    if (at(now) !== at(was) && at(now) !== clicked) { clicked = at(now); tick(v === 0 || v === 1 ? END : TICK); }
    set(v);
    mine = get();
    draw();
  }
  const halt = () => { const running = !!motion; motion?.stop(); motion = null; return running; };
  // from where it is, to the step at `to` px
  function settle(to, v = 0) {
    halt();
    const from = get() * SPAN;
    let done = false;
    const s = spring({ from, to: bound(to, 0, SPAN), v, damping: .82, response: .24, step: p => write(p / SPAN), done: () => { done = true; motion = null; aim = null; } });
    if (!done) motion = s;
  }
  const nearest = px => Math.round(px / STEP) * STEP;
  // stretched past an end, it pulls back like rubber
  function bounce(v = 0) {
    halt();
    let done = false;
    const s = spring({ from: over, to: 0, v, damping: .6, response: .3, step: p => { over = p; draw(); }, done: () => { done = true; motion = null; } });
    if (!done) motion = s;
  }
  // let go with speed: it rolls on for a short way, losing 1% of its speed every millisecond
  function roll(v) {
    const K = -Math.log(.99) * 1000;
    let px = get() * SPAN, before = performance.now(), raf = requestAnimationFrame(function frame(now) {
      const keep = Math.exp(-K * Math.max(0, now - before) / 1000);
      px += v * (1 - keep) / K; v *= keep; before = Math.max(before, now);
      if (!free && (px <= 0 || px >= SPAN)) { motion = null; write(px <= 0 ? 0 : 1); return bounce(clamp(v, -400, 400)); }
      write(px / SPAN);
      if (!motion) return;
      if (Math.abs(v) < 90) return settle(nearest(px + v / K), v);
      raf = requestAnimationFrame(frame);
    });
    motion = { stop: () => cancelAnimationFrame(raf) };
  }

  const GIVE = 26;   // px the rubber stretches at most
  const feel = e => { const r = cv.getBoundingClientRect(); thumb = clamp((e.clientX - r.left - r.width / 2), -cv.clientWidth * .45, cv.clientWidth * .45); };
  el.addEventListener('pointerdown', e => {
    if (e.button || finger) return;
    el.setPointerCapture(e.pointerId);
    const stopped = halt();
    aim = null;
    // where the surface really is, also while it is still springing back from an end
    const o = clamp(over, -GIVE + 1, GIVE - 1), stretch = o * GIVE / (.55 * (GIVE - Math.abs(o)));
    finger = { id: e.pointerId, x: e.clientX, from: get() * SPAN + stretch, moving: false, stopped, speed: speedometer() };
    feel(e); squash(1);
  });
  el.addEventListener('pointermove', e => {
    if (!finger || e.pointerId !== finger.id) return;
    feel(e);
    const d = (e.clientX - finger.x);
    if (!finger.moving && Math.abs(d) < 3) return draw();   // a resting thumb changes nothing
    finger.moving = true;
    const px = finger.from + d, inside = bound(px, 0, SPAN);
    finger.speed.add(d);
    over = rubber(px - inside, GIVE);
    write(inside / SPAN);
  });
  const lift = e => {
    if (!finger || e.pointerId !== finger.id) return;
    const { moving, stopped, speed } = finger;
    finger = null;
    squash(0);
    if (over) return bounce();
    if (!moving && !stopped) return;   // a touch without movement changes nothing
    const v = clamp(speed.get(), -2500, 2500);
    const px = get() * SPAN;
    if (calm() || Math.abs(v) < 60) settle(nearest(px), calm() ? 0 : v); else roll(v);
  };
  el.addEventListener('pointerup', lift); el.addEventListener('pointercancel', lift); el.addEventListener('lostpointercapture', lift);
  el.grabbing = () => finger !== null;
  el.moving = () => motion !== null;   // a roll or a settle of its own is on its way
  el.letGo = () => { if (finger) lift({ pointerId: finger.id }); };

  // mouse wheel and keys: whole steps, rolled into place so that the movement can be seen
  function stepBy(n) {
    const speed = motion?.v || 0;
    if (!motion) aim = null;
    aim = bound((aim ?? Math.round(get() * 50)) + n, 0, 50);
    const to = aim;
    settle(to * STEP, speed);
    if (motion) aim = to;
  }
  let notch = 0;
  el.addEventListener('wheel', e => {
    e.preventDefault();
    const d = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : -e.deltaY;   // up or right is louder
    notch += d * (e.deltaMode ? 33 : 1);
    if (Math.abs(notch) < 50) return;   // a touchpad sends many small ones
    stepBy(Math.sign(notch));
    notch = 0;
  }, { passive: false });
  el.addEventListener('keydown', e => {
    const n = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1, PageUp: 5, PageDown: -5, Home: -50, End: 50 }[e.key];
    if (!n) return;
    e.preventDefault(); stepBy(n);
  });

  // what the lamps, the words and the screen reader say of the value now; it does not stop a turn, so the page may call it while one runs
  el.say = () => {
    const v = get(), pct = Math.round(v * 100), q = quiet();
    lamps.forEach((l, i) => l.classList.toggle('on', i < Math.ceil(v * 25 - 1e-6)));
    el.classList.toggle('muted', q.muted || q.away);
    if (numbered) el.setAttribute('aria-valuenow', pct); else el.removeAttribute('aria-valuenow');
    el.setAttribute('aria-valuetext', text ? text(v, q) : pct + '%' + (q.muted ? ', muted' : ''));
  };
  el.update = () => {
    const v = get();
    if (mine !== null && v !== mine) { halt(); over = 0; aim = null; mine = null; }
    if (!motion && !finger) last = v * SPAN;   // at rest it stands at the value: nothing smears from a place it left long ago
    el.say();
    draw();
  };
  new ResizeObserver(() => draw()).observe(cv);
  el.update();
  el.halt = halt;   // a roll still running ends where it is, when the page that holds it goes
  return el;
}

// What a list and a sheet share: a layer over everything that catches taps beside them, and Esc, wherever the focus is
// (after a touch the browser moves it to the page). leave() gives the page back at once; the layer goes with the tap that closed it,
// so that this tap does nothing else, and never stays behind.
function layer(root, cls, close) {
  const el = h('div', { class: cls }), others = [...root.children].filter(o => !o.inert);
  others.forEach(o => { o.inert = true; });
  root.append(el);
  const esc = e => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(); } };
  let tapped = false;
  addEventListener('keydown', esc, true);
  el.addEventListener('mousedown', e => e.preventDefault());   // keeps the focus where it is
  el.addEventListener('pointerdown', () => { tapped = true; close(); });
  return {
    el,
    leave() {
      removeEventListener('keydown', esc, true);
      others.forEach(o => { o.inert = false; });
      const off = () => { el.style.pointerEvents = 'none'; };
      if (!tapped) return off();
      el.addEventListener('click', off);
      for (const t of ['pointerup', 'pointercancel']) addEventListener(t, () => setTimeout(off, 60), { once: true });
    },
  };
}

// Opens inside `root` (a positioned box). Pull down, tap beside it or press Esc to close. Returns close().
export function sheet(root, title, body, { onClose } = {}) {
  root.querySelectorAll('.sheet, .scrim').forEach(o => o.remove());   // one that is still on its way out
  const back = document.activeElement, grab = h('div', { class: 'grab' }), under = layer(root, 'scrim', () => close()), scrim = under.el;
  const el = h('div', { class: 'sheet', role: 'dialog', 'aria-modal': true, 'aria-label': title, tabIndex: -1 }, grab, h('div', { class: 'body' }, body));
  root.append(el);
  const H = el.offsetHeight; let y = H, run, closing = false;
  const paint = v => { y = v; el.style.transform = `translateY(${Math.max(v, -40)}px)`; scrim.style.opacity = clamp(1 - v / H, 0, 1) * .66; };
  const go = (to, v = 0, bounce = false) => { run && run.stop(); run = spring({ from: y, to, v, damping: bounce ? .8 : 1, response: .32, step: paint, done: () => { if (to) gone(); } }); };
  const gone = () => { scrim.remove(); el.remove(); };
  const close = (v = 0) => { if (closing) return; closing = true; under.leave(); el.inert = true; back && back.focus && back.focus({ preventScroll: true }); onClose && onClose(); go(H, v); };
  paint(H); go(0); el.focus({ preventScroll: true });
  let from = null, base, sp;
  grab.addEventListener('pointerdown', e => { if (closing) return; run && run.stop(); from = e.clientY; base = y; sp = speedometer(); grab.setPointerCapture(e.pointerId); });
  grab.addEventListener('pointermove', e => { if (from === null) return; let d = base + (e.clientY - from); if (d < 0) d = rubber(d, 200); sp.add(d); paint(d); });
  const up = () => { if (from === null) return; from = null; const v = sp.get(); y + project(v) > H / 2 ? close(v) : go(0, v, true); };
  grab.addEventListener('pointerup', up); grab.addEventListener('pointercancel', up);
  return close;
}

// A list that grows out of its button: the choice of a player, and the like. onPick(i) gets the index of the row.
// A row with `chosen` is marked; `off` cannot be chosen; `icon` is a picture name. cols: 2 for the page list.
export function menu(root, trigger, items, { onPick, label, actions, cols = 1 }) {
  let p = 0, run, closing = false;
  const rows = items.map((it, i) => press(h('button', { type: 'button', class: 'opt', role: actions ? 'menuitem' : 'option', ...(actions ? {} : { 'aria-selected': !!it.chosen }), 'aria-disabled': !!it.off, tabIndex: it.chosen ? 0 : -1 },
    it.icon && h('span', { class: 'ic', icon: it.icon }),
    h('span', { class: 'tx' }, h('b', {}, it.name), it.note && h('span', { class: 'soft' }, it.note)),
    it.chosen && h('span', { class: 'ic', icon: 'check' })), { tap: () => { if (closing) return; close(); onPick(i); } }));
  const el = h('div', { class: 'menu' + (cols > 1 ? ' cols' : ''), role: actions ? 'menu' : 'listbox', 'aria-label': label }, rows);
  const under = layer(root, 'catcher', close);
  root.append(el);
  const paint = v => { p = v; el.style.opacity = clamp(v / 100, 0, 1); el.style.transform = `scale(${.92 + v * .0008})`; };
  const go = to => { run && run.stop(); run = spring({ from: p, to, damping: 1, response: .25, step: paint, done: () => { if (!to) { el.remove(); under.el.remove(); } } }); };
  function close() {
    if (closing) return;
    closing = true;
    removeEventListener('resize', close);
    under.leave();
    el.inert = true;
    trigger.setAttribute('aria-expanded', false);
    trigger.focus({ preventScroll: true });
    go(0);
  }
  const inset = side => parseFloat(getComputedStyle(root).getPropertyValue(side)) || 0;   // what the device keeps for itself
  // under the button, right edges lined up; above it if there is no room below
  const r = root.getBoundingClientRect(), t = trigger.getBoundingClientRect(), hgt = el.offsetHeight;
  const below = (t.bottom - r.top) + 6, over = (t.top - r.top) - 14 - inset('--st'), room = root.offsetHeight - below - 8 - inset('--sb');
  const up = hgt > room && over > room;
  el.style.maxHeight = (up ? over : room) + 'px';
  el.style.top = (up ? (t.top - r.top) - Math.min(hgt, over) - 6 : below) + 'px';
  el.style.right = (r.right - t.right) + 'px';
  if (cols < 2 && t.width > 240) el.style.width = t.width + 'px';
  el.style.transformOrigin = `calc(100% - ${t.width / 2}px) ${up ? '100%' : '0'}`;
  trigger.setAttribute('aria-expanded', true);
  paint(0); go(100);
  (rows.find((_, i) => items[i].chosen) || rows.find((_, i) => !items[i].off)).focus();
  addEventListener('resize', close);
  el.addEventListener('keydown', e => {
    if (e.key === 'Tab') return close();
    const i = rows.indexOf(document.activeElement);
    const to = { ArrowDown: i + cols, ArrowUp: i - cols, ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: rows.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    const row = rows[clamp(to, 0, rows.length - 1)];
    rows.forEach(o => { o.tabIndex = o === row ? 0 : -1; });
    row.focus();
  });
  return close;
}
