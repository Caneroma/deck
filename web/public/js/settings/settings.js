// The Settings sheet: Keep awake, Full screen, Home screen, pointer speed, the PC's name and Disconnect. It opens from the gear and from #/settings,
// and closes with x, a pull down, a tap beside it, Esc or the Back key. It does not need the PC, so Disconnect works
// while the PC is away. Tested in web/test/settings/settings.test.js (the speed rules) and home-screen.test.js (the rules of the row).
import { h, button, fader, toggle, sheet, setText } from '../look/core.js';
import { HOME_GUIDES, HOME_NOTES, watchHomeScreen } from './home-screen.js';
import { createKeepAwake } from './keep-awake.js';
import { createCalmChoice } from '../ui/calm.js';
import { askSheet } from '../deck/ask.js';
import { touchpadPrefs } from '../pages/touchpad-prefs.js';
import { MIN_SENSITIVITY, MAX_SENSITIVITY } from '../pages/gestures-constants.js';
import { copy } from '../ui/copy.js';
import { openThreeSheet } from './three-fingers.js';
import { openSideEdit } from '../deck/side-edit.js';
import { openGesturesSheet } from './gestures.js';
import { enabledPages } from '../core/layout.js';
import { browserStorage } from '../core/persist.js';

const RANGE = MAX_SENSITIVITY - MIN_SENSITIVITY;
const clamp01 = (v) => Math.min(1, Math.max(0, v));
// the fader's 0..1 is the pointer speed from 0.5 to 2.5, in steps of a tenth
export const sensitivityAt = (v) => Math.round((MIN_SENSITIVITY + clamp01(v) * RANGE) * 10) / 10;
export const faderAt = (sensitivity) => clamp01((sensitivity - MIN_SENSITIVITY) / RANGE);

const row = (label, control) => h('div', { class: 'setrow' }, h('span', { class: 't16' }, label), control);

/** Makes the Settings sheet. `root` is where sheets open; `fullscreen` is { supported, active(), set(on), onChange(fn) } where
 *  onChange returns its unsubscribe; `homeScreen` is watchHomeScreen()'s controller, made at page start; `onClose()` runs however
 *  the sheet closes. Returns { open(), close() }: open() says whether it opened now. */
export function createSettings({ root, store, fullscreen, homeScreen = watchHomeScreen(), keepAwake = createKeepAwake(), calm = createCalmChoice(), onClose = () => {} }) {
  let shutSheet = null;     // the sheet's close, while it is open
  let shutGuide = null;     // the home screen guide's close, while it is open
  let quiet = false;        // Settings closes for the guide without telling the shell, which would move the hash
  let unsubscribes = [];
  let shutQuestion = () => {};

  const pcName = () => store.getState().hostName?.trim() || copy.header.unnamedPc;

  function shut() {
    shutSheet?.();
  }

  // The guide takes the place of Settings: the browser's menu, where its steps point, is not there in full screen, so it is left first.
  function openGuide(way) {
    if (fullscreen.active()) fullscreen.set(false);
    quiet = true;
    shut();
    quiet = false;
    const title = 'Put DrawerDeck on your home screen';
    const steps = HOME_GUIDES[way].map(([words, picture], i) => {
      const sign = h('span', { class: 'sign', 'aria-hidden': 'true' });
      if (picture) sign.innerHTML = picture;   // our own picture, never text from the PC
      return h('li', {}, h('span', { class: 'n num' }, String(i + 1)), h('span', {}, words), picture ? sign : null);
    });
    shutGuide = sheet(root, title, h('div', { class: 'how' },
      h('h2', {}, title),
      h('p', { class: 'soft' }, 'Then you open it with one tap.'),
      h('ol', {}, steps),
      HOME_NOTES[way] ? h('p', { class: 'soft' }, HOME_NOTES[way]) : null,
      button({ label: 'Got it', color: 'blue', lit: true, tap: () => shutGuide?.() })), {
      onClose: () => {
        shutGuide = null;
        onClose();   // as Settings: from #/settings the hash goes back to the Deck
      },
    });
  }

  function addToHome() {
    if (homeScreen.add()) return;   // the browser's own question, no guide
    const way = homeScreen.way();
    if (way === 'apple' || way === 'android') openGuide(way);
  }

  // The Three fingers sheet takes the place of Settings; closing it brings Settings back.
  let shutThree = null;
  function openThree() {
    shut();
    shutThree = openThreeSheet({ root, onClose: () => { shutThree = null; open(); } });
  }

  // The Gestures sheet takes the place of Settings too; "Change" on the three-finger row goes to the Three fingers sheet.
  let shutGestures = null;
  function openGestures() {
    shut();
    shutGestures = openGesturesSheet({
      root,
      enabled: () => enabledPages(store.getState().layout),
      onChange: () => { shutGestures = null; openThree(); },
      onClose: () => { shutGestures = null; open(); },
    });
  }

  // The Right side sheet takes the place of Settings too. It is the tablet's: the row is there only on a tablet.
  let shutSide = null;
  function openSide() {
    shut();
    shutSide = openSideEdit({ root, storage: browserStorage(), onClose: () => { shutSide = null; open(); } });
  }

  function askDisconnect() {
    shut();   // the question takes the place of the sheet; Cancel brings the page back, as the Deck's questions do
    shutQuestion = askSheet({
      root,
      question: `Disconnect from ${pcName()}?`,
      note: 'To connect again you need the code on the PC.',
      action: 'Disconnect',
      onGo: () => store.forget(),
    });
  }

  function open() {
    if (shutSheet || shutGuide) return false;
    const name = h('span', { class: 'pc-name soft' });
    const speed = fader({
      label: 'Pointer speed',
      get: () => faderAt(touchpadPrefs.get().sensitivity),
      set: (v) => touchpadPrefs.set({ sensitivity: sensitivityAt(v) }),
      text: (v) => `${sensitivityAt(v).toFixed(1)}x`,
    });
    const rows = [];
    // Keep awake, first. The soft note under its label is there only when it is shown, so the label stands in the middle when it is not.
    if (keepAwake.supported) {
      const awake = toggle({ label: 'Keep awake', get: () => keepAwake.on(), set: (on) => keepAwake.set(on) });
      const note = h('span', { class: 'keep-note soft' }, 'Your phone does not allow it right now.');
      const paintAwake = () => {
        awake.update();
        note.classList.toggle('shown', keepAwake.on() && keepAwake.refused());
      };
      paintAwake();
      rows.push(h('div', { class: 'setrow' }, h('span', { class: 'keep-label' }, h('span', { class: 't16' }, 'Keep awake'), note), awake));
      unsubscribes.push(keepAwake.subscribe(paintAwake));
    }
    // the calm clock, after Keep awake: a dim clock after five minutes without a touch (ui/calm.js)
    const calmSwitch = toggle({ label: 'Calm clock', get: () => calm.on(), set: (on) => calm.set(on) });
    rows.push(h('div', { class: 'setrow' },
      h('span', { class: 'keep-label' }, h('span', { class: 't16' }, 'Calm clock'), h('span', { class: 'keep-note soft shown' }, 'A dim clock after 5 minutes without a touch.')),
      calmSwitch));
    unsubscribes.push(calm.subscribe(() => calmSwitch.update()));
    if (fullscreen.supported) {
      const full = toggle({ label: 'Full screen', get: () => fullscreen.active(), set: (on) => fullscreen.set(on) });
      rows.push(row('Full screen', full));
      unsubscribes.push(fullscreen.onChange(() => full.update()));
    }
    // no row where the page already runs from the home screen; it goes when the browser reports the install
    const homeRow = homeScreen.way() === 'none' ? null : row('Home screen', button({ label: 'Add', tap: addToHome }));
    if (homeRow) rows.push(homeRow);
    const sideRow = row('Right side', button({ label: 'Edit', tap: openSide }));
    sideRow.classList.add('tabletonly');
    rows.push(row('Pointer speed', speed), row('Three fingers', button({ label: 'Change', tap: openThree })), sideRow, row('PC', name));
    // the Gestures row: what the fingers can do, with its list one tap away
    rows.push(h('div', { class: 'setrow' },
      h('span', { class: 'keep-label' }, h('span', { class: 't16' }, 'Gestures'), h('span', { class: 'keep-note soft shown' }, 'What your fingers can do')),
      button({ label: 'Show', tap: openGestures })));
    const paintName = () => setText(name, pcName());
    paintName();
    unsubscribes.push(store.subscribe(paintName), touchpadPrefs.subscribe(() => speed.update()));
    unsubscribes.push(homeScreen.subscribe(() => { if (homeScreen.way() === 'none') homeRow?.remove(); }));
    const body = h('div', { class: 'set' },
      h('div', { class: 'set-head' }, h('h2', {}, 'Settings'), button({ icon: 'x', square: true, title: 'Close', tap: shut })),
      rows,
      button({ label: 'Disconnect', color: 'coral', cls: 'disc', tap: askDisconnect }));
    shutSheet = sheet(root, 'Settings', body, {
      onClose: () => {
        shutSheet = null;
        for (const off of unsubscribes) off();
        unsubscribes = [];
        if (!quiet) onClose();
      },
    });
    return true;
  }

  return { open, close: () => { shut(); shutGuide?.(); shutThree?.(); shutGestures?.(); } };
}
