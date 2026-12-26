// The page from the Home Screen fills an iPhone's whole screen. On iOS with black-translucent and viewport-fit=cover, a page
// opened upright from the Home Screen can get a viewport one status bar too short (797 of 844): the strip at the bottom is
// never drawn. When iOS grows the viewport to the screen it sends a resize, so the page asks for the whole height (`tall`) and
// waits for that resize, at most 1.5 s. Grown: done, `tall` stays. Not grown: `tall` goes and `strip` comes, which gives the
// tabs no room for a status bar. After a turn the page looks again. Nothing is stored, and a text field with the focus makes
// no difference (the keyboard shortens the page, not the bar, and innerHeight is not read then).
import { runsFromHomeScreen } from '../settings/home-screen.js';

const LOW = 20, HIGH = 80;      // the gap between the screen and the page, in px, that means the bug
const WHOLE = 2;                // within this many px the page fills the screen
const WAIT_MS = 1500;

/**
 * `win` is the window, `doc` the document, `css` the CSS object (for supports). `wait(fn, ms)` returns a handle and
 * `clear(handle)` ends it. start() returns whether the page is on an iPhone from the Home Screen and is looked after.
 */
export function createTall({ win = globalThis, doc = globalThis.document, css = globalThis.CSS,
  wait = (fn, ms) => setTimeout(fn, ms), clear = (handle) => clearTimeout(handle) } = {}) {
  const root = doc.documentElement;
  const has = (name) => root.classList.contains(name);
  let timer = null;             // the wait for a grow, while `tall` asks for it

  const gap = () => win.screen.height - win.innerHeight;
  const whole = () => Math.abs(gap()) <= WHOLE;
  const upright = () => win.screen.height > win.screen.width;
  const typing = () => {
    const active = doc.activeElement;
    return Boolean(active && (active.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(active.tagName)));
  };
  function stopWait() { if (timer !== null) { clear(timer); timer = null; } }
  function finish() { stopWait(); root.classList.remove('strip'); }   // tall stays
  // the wait is over: grown to the screen or not
  function judge() {
    timer = null;
    if (whole()) return finish();
    root.classList.remove('tall');
    root.classList.add('strip');
  }
  function ask() {
    if (typing() || !upright()) return;
    const g = gap();
    if (g < LOW || g > HIGH) return;
    root.classList.add('tall');
    stopWait();
    timer = wait(judge, WAIT_MS);
  }
  // a resize or a turn: a wait that the grow ends, else the strip goes once the page fills the screen, else look again
  function look() {
    if (timer !== null) { if (whole()) finish(); return; }
    if (has('strip') && whole()) root.classList.remove('strip');
    if (!has('tall')) ask();
  }

  return {
    start() {
      if (!css?.supports?.('-webkit-touch-callout', 'none') || !runsFromHomeScreen(win)) return false;
      win.addEventListener('resize', look);
      win.addEventListener('orientationchange', look);
      ask();
      return true;
    },
  };
}
