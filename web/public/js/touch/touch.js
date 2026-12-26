// The Touchpad page of the phone: three parts, the touchpad (Left, Drag and Right), the keyboard and the numpad. A sliding
// row chooses between them; where the PC allows the touchpad and the keyboard, the tablet and a phone on its side keep the
// pad at the left and the keyboard or the numpad at the right. "Only the numpad" fills the screen with it. The finger goes
// through the gesture recogniser and the sender in pages/; the rules of Drag are in drag.js; the keys are in keys.js and
// numpad-view.js. Nothing typed here is stored or logged.
import { h, setText, button, seg, buzz, cancelPress } from '../look/core.js';
import { browserStorage } from '../core/persist.js';
import { copy } from '../ui/copy.js';
import { createGestureRecogniser } from '../pages/gestures-recogniser.js';
import { createPointerSender } from '../pages/gestures-send.js';
import { touchpadPrefs } from '../pages/touchpad-prefs.js';
import { keyChordEvent, sendTextAction, textInputEvent, textLimitState } from '../pages/keyboard-model.js';
import { KEYS, SHORTCUTS } from './keys.js';
import { createDrag } from './drag.js';
import { PARTS, effectivePart, readPart, viewsOf, writePart } from './views.js';
import { createNumpadView } from './numpad-view.js';
import { createThreeFingers } from './three.js';
import { actionOf, threePrefs } from './three-prefs.js';

const NAMES = Object.freeze({ touchpad: 'Touchpad', keyboard: 'Keyboard', numpad: 'Numpad' });

const LEFT = 'MOUSE_BUTTON_LEFT';
const RIGHT = 'MOUSE_BUTTON_RIGHT';
const MIDDLE = 'MOUSE_BUTTON_MIDDLE';
const ARROW_PX = 20;        // an arrow key moves the pointer this far, times the speed from Settings
const TAP_MS = 200;         // a tap is shorter than this and moves less than the slop of the recogniser
const CLICK_BUZZ_MS = 10;
const SENT_MS = 1200;       // how long Send says Sent
const TOO_LONG = 'Too long. Send it in parts.';

// Scrolling is always natural now: a saved choice of the old Settings does not count.
const recogniserOptions = (prefs) => ({ sensitivity: prefs.sensitivity, naturalScroll: true });
const stopEvent = (e) => e.preventDefault();

/** `store` is the app store. Returns { el, show({ touchpad, keyboard }), hide, interrupt }. */
export function createTouch({ store }) {
  const online = () => store.getState().connection === 'ready';
  const pcName = () => store.getState().hostName?.trim() || copy.header.unnamedPc;
  const storage = browserStorage();
  let showing = false, unsubs = [], allowed = { touchpad: true, keyboard: true };
  let part = readPart(storage);   // the part on show, kept on this device
  let onlyMode = false;           // "Only the numpad": the header, the row and the tabs go
  let lastPart = null;            // the part on show at the last paint, to let go when it changes
  let wasOn = online();
  let sentT = null;
  const partsAllowed = () => PARTS.filter((p) => (p === 'touchpad' ? allowed.touchpad : allowed.keyboard));
  const effPart = () => effectivePart(part, allowed);

  const sender = createPointerSender({ send: (event) => store.sendInput(event) });
  const recogniser = createGestureRecogniser({ ...recogniserOptions(touchpadPrefs.get()), tapTimeoutMs: TAP_MS });
  const drag = createDrag({ press: () => sender.button(LEFT, true), release: () => sender.button(LEFT, false), changed: paintDrag });
  const click = (b) => { sender.button(b, true); sender.button(b, false); };
  const letGo = () => drag.letGo();
  const pressName = (name) => store.sendInput(keyChordEvent([], name));

  // ---- the pad
  const finger = h('i', { class: 'finger', hidden: true });
  const hint = h('p', { class: 'hint' }, 'Slide to move. Tap to click. Two fingers to scroll.', h('span', { class: 'hint2' }, 'Three fingers: swipe to change desktops.'));
  const heldText = h('p', { class: 'held soft', hidden: true }, 'Drag is on. Press Drag again to let go.');
  // Three fingers: a circle under each, and a sunk label that says what letting go does
  const triFingers = [0, 1, 2].map(() => h('i', { class: 'tri-f', hidden: true }));
  const triLabel = h('div', { class: 'tri-l', hidden: true });
  const pad = h('div', { class: 'well pad', tabIndex: 0, role: 'application', 'aria-label': 'Touchpad. Arrow keys move the pointer, Enter clicks.' }, hint, heldText, finger, ...triFingers, triLabel);
  const active = new Map();   // pointer id -> { x, y } for each finger on the pad
  let primary = null;         // the finger the circle follows
  const three = createThreeFingers();
  let triActed = false;       // the gesture of three has acted: its label goes

  // The circle moves with a transform, so it moves smoothly; its box starts at the pad's corner.
  function placeFinger({ x, y }) {
    const r = pad.getBoundingClientRect();
    finger.style.transform = `translate(${x - r.left}px, ${y - r.top}px)`;
  }
  const toEvent = (type, e) => ({ type, id: e.pointerId, x: e.clientX, y: e.clientY, t: e.timeStamp, width: e.width, height: e.height });
  function apply(actions) {
    for (const a of actions) {
      if (a.kind === 'move') sender.move(a.dx, a.dy);
      else if (a.kind === 'scroll') sender.scroll(a.dx, a.dy);
      else if (a.kind === 'tap' && !drag.on()) { buzz(CLICK_BUZZ_MS); click(a.fingers === 2 ? RIGHT : LEFT); }
    }
  }
  function endFinger(id) {
    active.delete(id);
    if (id !== primary) return;
    primary = null;
    const next = active.entries().next();
    if (next.done) { finger.hidden = true; return; }
    primary = next.value[0];
    placeFinger(next.value[1]);
  }
  // Three fingers that begin a gesture take the pad over: what one or two fingers had begun stops, a held Drag is let go
  // first, and nothing more of those fingers is sent. Until the last of the three lifts, only the three see the pad.
  function beginThree() {
    letGo();
    recogniser.reset();
    sender.discard();
    primary = null;
    finger.hidden = true;
    triActed = false;
  }
  function actThree(dir) {
    triActed = true;
    buzz(12);
    const action = actionOf(threePrefs.get()[dir]);
    if (!action || action.id === 'nothing') return;
    if (action.desktop) store.sendInput({ desktopAction: { action: action.desktop } });
    else if (action.id === 'play-pause') store.mediaControl({ action: 'MEDIA_ACTION_PLAY_PAUSE' });
    else if (action.id === 'middle-click') click(MIDDLE);
  }
  function threeEvent(type, e) {
    for (const f of three.handle(toEvent(type, e))) if (f.kind === 'act') actThree(f.dir);
    paintThree();
  }
  // The circles follow the three fingers; the label names the action the way it is armed for (none when it is not).
  function paintThree() {
    const on = three.active();
    if (!on) triActed = false;
    const spots = [...active.values()];
    const r = pad.getBoundingClientRect();
    triFingers.forEach((el, i) => {
      const at = on ? spots[i] : null;
      el.hidden = !at;
      if (at) el.style.transform = `translate(${at.x - r.left}px, ${at.y - r.top}px)`;
    });
    const dir = on && !triActed ? three.armed() : null;
    const action = dir ? actionOf(threePrefs.get()[dir]) : null;
    setText(triLabel, action && action.id !== 'nothing' ? action.name : '');
    triLabel.hidden = !triLabel.textContent;
  }
  const onDown = (e) => {
    if (e.button || !online()) return;
    pad.setPointerCapture?.(e.pointerId);
    active.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (primary === null && !three.active()) { primary = e.pointerId; finger.hidden = false; placeFinger(e); }
    hint.hidden = true;
    if (three.handle(toEvent('down', e)).some((f) => f.kind === 'begin')) beginThree();
    if (three.active()) { paintThree(); return; }
    apply(recogniser.handle(toEvent('down', e)));
  };
  const onMove = (e) => {
    if (active.has(e.pointerId)) active.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (e.pointerId === primary) placeFinger(e);
    if (three.active()) { threeEvent('move', e); return; }
    apply(recogniser.handle(toEvent('move', e)));
  };
  const onUp = (e) => {
    if (three.active()) threeEvent('up', e);
    else apply(recogniser.handle(toEvent('up', e)));
    endFinger(e.pointerId);
    paintThree();
  };
  const onCancel = (e) => {
    if (three.active()) threeEvent('cancel', e);
    else apply(recogniser.handle(toEvent('cancel', e)));
    endFinger(e.pointerId);
    paintThree();
  };
  pad.addEventListener('pointerdown', onDown);
  pad.addEventListener('pointermove', onMove);
  pad.addEventListener('pointerup', onUp);
  pad.addEventListener('pointercancel', onCancel);
  pad.addEventListener('lostpointercapture', onCancel);
  // A touch on the pad must not scroll the page, pull to refresh or zoom.
  pad.addEventListener('touchstart', stopEvent, { passive: false });
  pad.addEventListener('touchmove', stopEvent, { passive: false });
  for (const t of ['contextmenu', 'gesturestart', 'gesturechange']) pad.addEventListener(t, stopEvent);

  const arrows = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  pad.addEventListener('keydown', (e) => {
    if (arrows[e.key]) {
      e.preventDefault();
      const [x, y] = arrows[e.key], speed = touchpadPrefs.get().sensitivity;
      sender.move(x * ARROW_PX * speed, y * ARROW_PX * speed);
    } else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      if (!drag.on()) click(LEFT);
    }
  });

  // Left and Right: while Drag is on they only let it go, without a click.
  const side = (b) => { if (drag.on()) letGo(); else click(b); };
  const dragBtn = button({ label: 'Drag', icon: 'hand-palm', cls: 'drag', tap: () => drag.toggle() });
  dragBtn.querySelector('.cap').append(h('i', { class: 'lamp' }));
  const duo = h('div', { class: 'duo' },
    button({ label: 'Left', tap: () => side(LEFT) }), dragBtn, button({ label: 'Right', tap: () => side(RIGHT) }));
  const padView = h('div', { class: 'pv' }, pad, duo);
  // Run by drag.js at every change. It paints only Drag: paint() itself lets go, so calling it here would go in a circle.
  function paintDrag() {
    const pressed = drag.on();
    dragBtn.classList.toggle('lit', pressed);
    dragBtn.dataset.c = pressed ? 'amber' : 'slate';
    dragBtn.setAttribute('aria-pressed', String(pressed));
    heldText.hidden = !pressed;
  }
  paintDrag();

  // ---- the keyboard
  const field = h('input', { class: 'field', type: 'text', placeholder: 'Type here, then send', autocomplete: 'off', enterkeyhint: 'send', 'aria-label': 'Text for the PC' });
  const tooLong = h('p', { class: 'toolong soft', hidden: true }, TOO_LONG);
  const sendBtn = button({ label: 'Send', color: 'blue', lit: true, tap: send });
  const sendLb = sendBtn.querySelector('.lb');
  function send() {
    const text = sendTextAction(field.value);
    // An empty field: Send puts the cursor into it, so the phone's keyboard opens.
    if (text === null) return field.focus({ preventScroll: true });
    if (textLimitState(text) !== 'ok') return;
    // The field empties only when the frame really went out; otherwise the text stays for another try.
    if (!store.sendInput(textInputEvent(text))) return;
    field.value = '';
    setText(sendLb, 'Sent');
    clearTimeout(sentT);
    sentT = setTimeout(() => setText(sendLb, 'Send'), SENT_MS);
    paintText();
  }
  const sendKey = (modifiers, key) => store.sendInput(keyChordEvent(modifiers, key));
  const kbGrid = h('div', { class: 'kgrid' }, KEYS.map((k) => button({ label: k.label, icon: k.icon, title: k.title, tap: () => sendKey([], k.key) })));
  const sGrid = h('div', { class: 'sgrid' }, SHORTCUTS.map((s) => button({ label: s.label, tap: () => sendKey(s.modifiers, s.key) })));
  const kbView = h('div', { class: 'kb' }, h('div', { class: 'well' }, field), tooLong, sendBtn, kbGrid, h('h3', {}, 'Shortcuts'), sGrid);
  // A press on Send or a key does not take the cursor from the field, so the phone's keyboard stays open.
  kbView.addEventListener('mousedown', (e) => { if (e.target.closest('button')) e.preventDefault(); });
  field.addEventListener('input', paintText);
  field.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.isComposing) {
      e.preventDefault();
      if (field.value.length > 0) send();
    }
  });
  // When the phone's keyboard closes, the page stands where it stood.
  field.addEventListener('blur', () => globalThis.scrollTo?.(0, 0));
  function paintText() {
    const tooMuch = textLimitState(field.value) !== 'ok';
    tooLong.hidden = !tooMuch;
    sendBtn.setAttribute('aria-disabled', String(tooMuch));
  }

  // ---- the numpad
  const numpad = createNumpadView({ send: pressName });
  const npName = h('span', { class: 'here' }, pcName());
  const npHead = h('div', { class: 'nphead' },
    h('p', { class: 'npc' }, h('i', { class: 'dot' }), npName, h('span', { class: 'away' }, 'Looking for your PC')),
    button({ icon: 'arrows-in', square: true, title: 'Leave the numpad', cls: 'nround', tap: () => leaveOnly(true) }));
  const npView = h('div', { class: 'npview' }, npHead, numpad.el);

  // ---- the parts: the row in a phone's portrait, the second row beside the pad on a tablet and a phone on its side
  const choose = (p) => { part = p; writePart(storage, p); paint(); };
  const seg3 = seg({
    items: () => partsAllowed().map((p) => NAMES[p]),
    get: () => Math.max(0, partsAllowed().indexOf(effPart())),
    set: (i) => choose(partsAllowed()[i]),
    label: 'Touchpad, keyboard or numbers',
  });
  const seg2 = seg({ items: ['Keyboard', 'Numpad'], get: () => (effPart() === 'numpad' ? 1 : 0), set: (i) => choose(i ? 'numpad' : 'keyboard'), label: 'Keyboard or numbers' });
  const goOnly = button({ icon: 'arrows-out', square: true, title: 'Only the numpad', cls: 'nfull', tap: () => enterOnly() });
  const goOnlyBeside = button({ icon: 'arrows-out', square: true, title: 'Only the numpad', cls: 'nfull', tap: () => enterOnly() });
  const row3 = h('div', { class: 'nrow3' }, seg3, goOnly);
  const row2 = h('div', { class: 'nrow2' }, seg2, goOnlyBeside);
  const rcol = h('div', { class: 'rcol' }, row2, kbView, npView);
  const touchPage = h('section', { class: 'page p-touch', hidden: true }, row3, padView, rcol);
  // On a phone on its side the row of two stands in the header, between the PC's name and the time (as in the mock-up).
  const onSide = globalThis.matchMedia?.('(min-width: 481px) and (max-height: 480px)');
  function placeRow2() {
    const top = document.querySelector('.new .top'), now = top?.querySelector('.now');
    if (showing && onSide?.matches && allowed.keyboard && top && now) {
      if (row2.parentNode !== top || row2.nextSibling !== now) top.insertBefore(row2, now);
    } else if (row2.parentNode !== rcol) {
      rcol.prepend(row2);
    }
  }
  onSide?.addEventListener?.('change', placeRow2);

  // "Only the numpad" is a page of its own on the device: the Back key leaves it, and it leaves with the page.
  function enterOnly() {
    if (!allowed.keyboard) return;
    onlyMode = true;
    document.documentElement.classList.add('numpad-only');
    globalThis.history?.pushState?.({ numpadOnly: true }, '');
    choose('numpad');
  }
  function leaveOnly(fromButton) {
    if (!onlyMode) return;
    onlyMode = false;
    document.documentElement.classList.remove('numpad-only');
    if (fromButton && globalThis.history?.state?.numpadOnly) globalThis.history.back();
    paint();
  }
  const onPop = () => { if (onlyMode) leaveOnly(false); };

  // ---- letting go and dropping the finger
  // The finger ends its gesture and nothing more is sent. A press that is on is let go, so the PC gets one release.
  // Also when the page goes out of sight (the app in the background, a sheet over it): nobody drags on without
  // seeing the button that stops it.
  function endGesture() {
    recogniser.reset();
    sender.discard();
    letGo();
    cancelPress();   // a key of the numpad that is held: its repeat ends
    three.reset();
    active.clear();
    primary = null;
    finger.hidden = true;
    paintThree();
  }
  // A lost connection: the PC has let go by itself, so no release is sent. The numpad's keys end, and nothing is queued.
  function lose() {
    recogniser.reset();
    sender.discard();
    drag.lost();
    cancelPress();
    three.reset();
    active.clear();
    primary = null;
    finger.hidden = true;
    paintThree();
  }
  const onBackground = () => { if (document.visibilityState === 'hidden') endGesture(); };
  // Turning the device can take the pad out of sight by the CSS alone, with nothing new to paint; it then has no width.
  new ResizeObserver(() => { if (!pad.offsetWidth) endGesture(); }).observe(pad);

  function paint() {
    if (!showing) return;
    const on = online();
    const now = effPart();
    if (onlyMode && now !== 'numpad') leaveOnly(false);
    if (now !== lastPart) { endGesture(); lastPart = now; }
    if (on !== wasOn) { wasOn = on; if (!on) lose(); }
    touchPage.classList.toggle('offline', !on);
    touchPage.inert = !on;
    touchPage.classList.toggle('only', onlyMode);
    touchPage.classList.toggle('pad-on', now === 'touchpad');
    touchPage.classList.toggle('keys', now === 'keyboard');
    touchPage.classList.toggle('numpad', now === 'numpad');
    touchPage.classList.toggle('both', viewsOf(allowed, 0).both);   // the tablet shows the pad and a second part at once
    seg3.hidden = partsAllowed().length < 2;
    if (!seg3.hidden) seg3.update();
    seg2.hidden = !allowed.keyboard;
    if (!seg2.hidden) seg2.update();
    goOnly.hidden = goOnlyBeside.hidden = !allowed.keyboard;
    setText(npName, pcName());
    paintText();
    placeRow2();
  }

  function show(next) {
    allowed = { touchpad: Boolean(next?.touchpad), keyboard: Boolean(next?.keyboard) };
    if (!showing) {
      showing = true;
      touchPage.hidden = false;
      unsubs = [
        store.subscribe(paint),
        touchpadPrefs.subscribe((prefs) => recogniser.setOptions(recogniserOptions(prefs))),
      ];
      globalThis.document?.addEventListener('visibilitychange', onBackground);
      globalThis.addEventListener?.('pagehide', endGesture);
      globalThis.addEventListener?.('popstate', onPop);
      // the window lost its focus (another app, the browser's menu): a numpad key that is held lets go and does not repeat
      globalThis.addEventListener?.('blur', cancelPress);
      recogniser.setOptions(recogniserOptions(touchpadPrefs.get()));
    }
    paint();
  }

  function hide() {
    if (!showing) return;
    showing = false;
    // Leaving the page: the pending movement is dropped first, so only the release is sent.
    endGesture();
    for (const off of unsubs) off();
    unsubs = [];
    globalThis.document?.removeEventListener('visibilitychange', onBackground);
    globalThis.removeEventListener?.('pagehide', endGesture);
    globalThis.removeEventListener?.('popstate', onPop);
    globalThis.removeEventListener?.('blur', cancelPress);
    if (onlyMode) { onlyMode = false; document.documentElement.classList.remove('numpad-only'); }
    lastPart = null;
    touchPage.hidden = true;
    placeRow2();
  }

  return { el: touchPage, show, hide, interrupt: endGesture };
}
