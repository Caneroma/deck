// Which views of the Touchpad and Keyboard page are on show. Both allowed: the tablet shows the pad and the keyboard
// side by side (the page is marked `both`), and the phone shows the one chosen. Only one allowed: that one.
// Pure: tested in test/touch/views.test.js.
export function viewsOf(allowed, chosen) {
  const both = Boolean(allowed.touchpad && allowed.keyboard);
  const keys = Boolean(allowed.keyboard && (!allowed.touchpad || chosen === 1));
  return { both, keys };
}

// The part of the page: the touchpad, the keyboard or the numpad. The PC allows some of them; a part it does not allow is
// replaced by the one that is allowed. The keyboard and the numpad go together: without the keyboard, no numpad.
export const PARTS = Object.freeze(['touchpad', 'keyboard', 'numpad']);
export const PART_KEY = 'drawerdeck.touchPart';

export function effectivePart(part, allowed) {
  if (part === 'touchpad') return allowed.touchpad ? 'touchpad' : (allowed.keyboard ? 'keyboard' : 'touchpad');
  return allowed.keyboard ? part : 'touchpad';
}

/** The part kept on this device; anything that is not a part (or cannot be read) is the touchpad. */
export function readPart(storage) {
  try {
    const raw = JSON.parse(storage.getItem(PART_KEY) ?? 'null');
    return PARTS.includes(raw) ? raw : 'touchpad';
  } catch {
    return 'touchpad';
  }
}

export function writePart(storage, part) {
  try {
    storage.setItem(PART_KEY, JSON.stringify(PARTS.includes(part) ? part : 'touchpad'));
  } catch {
    // Storage blocked: the choice lasts for this visit only.
  }
}
