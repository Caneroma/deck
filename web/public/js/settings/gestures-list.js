// The Gestures list (Settings, "Show"): every gesture of the phone and the tablet, in one table. The words are the PC window's
// table of gestures (crates/desktop/src/shortcuts.rs), and web/test/settings/gestures.test.js reads that table and fails when
// the two differ. `needs` names the pages the PC must allow for the device to use a gesture; a group with none stays always.
// The order is the phone's (docs/mockups/step-32); the tablet puts Deck, Numpad and Calm clock at the left and Touchpad and
// Keyboard at the right (`column`).
// `drawing` is the picture of the gesture (settings/gestures-art.js); `change` leads a row to a sheet of its own.

export const GESTURE_GROUPS = Object.freeze([
  Object.freeze({
    name: 'Deck', column: 'left', needs: null,
    gestures: Object.freeze([
      Object.freeze({ drawing: 'swipe', words: 'Swipe sideways: next deck' }),
      Object.freeze({ drawing: 'hold', words: 'Hold a running script: it stops' }),
      Object.freeze({ drawing: 'wheel', words: 'Slide on a wheel or a slider: change it' }),
      Object.freeze({ drawing: 'list', words: 'A tile with an arrow: opens a list' }),
    ]),
  }),
  Object.freeze({
    name: 'Touchpad', column: 'right', needs: Object.freeze(['touchpad']),
    gestures: Object.freeze([
      Object.freeze({ drawing: 'slide', words: 'Slide: move the pointer' }),
      Object.freeze({ drawing: 'tap', words: 'Tap: click' }),
      Object.freeze({ drawing: 'twotap', words: 'Two-finger tap: right click' }),
      Object.freeze({ drawing: 'scroll', words: 'Two fingers: scroll' }),
      Object.freeze({ drawing: 'three', words: 'Three fingers up, down, left, right or tap', change: 'three' }),
    ]),
  }),
  Object.freeze({
    name: 'Keyboard', column: 'right', needs: Object.freeze(['keyboard']),
    gestures: Object.freeze([
      Object.freeze({ drawing: 'keyboard', words: 'Type, then Send: the text goes to the PC' }),
      Object.freeze({ drawing: 'keyboard', words: 'The keys and shortcuts under it: one tap each' }),
    ]),
  }),
  Object.freeze({
    name: 'Numpad', column: 'left', needs: Object.freeze(['touchpad', 'keyboard']),
    gestures: Object.freeze([Object.freeze({ drawing: 'repeat', words: 'Hold a key: it repeats' })]),
  }),
  Object.freeze({
    name: 'Calm clock', column: 'left', needs: null,
    gestures: Object.freeze([Object.freeze({ drawing: 'wake', words: 'The first touch only wakes the screen' })]),
  }),
]);

/** The groups this device may use, given the page ids the PC allows (core/layout.js enabledPages), in the table's order. */
export function gesturesShown(enabledIds) {
  return GESTURE_GROUPS.filter((group) => group.needs === null || group.needs.some((id) => enabledIds.includes(id)));
}
