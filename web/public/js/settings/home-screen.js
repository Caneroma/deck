// Home screen: which way this browser puts DrawerDeck on the home screen, and the browser's own install offer.
// homeScreenWay is pure; watchHomeScreen starts listening at once, because the browser offers the install early.
const DOTS = '<svg viewBox="0 0 24 24" fill="currentColor"><circle cx="12" cy="5" r="2"/><circle cx="12" cy="12" r="2"/><circle cx="12" cy="19" r="2"/></svg>';
const SHARE = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v12M8 7l4-4 4 4M8 10.500H6V21h12V10.500h-2"/></svg>';

// The steps of each guide: [words, picture]. The pictures are ours, not text from the PC.
export const HOME_GUIDES = {
  android: [['Tap the three dots beside the address', DOTS], ['Tap "Install and create shortcut"'], ['Tap "Create shortcut", then "Add"']],
  apple: [['Tap the Share sign', SHARE], ['Tap "Add to Home Screen"'], ['Tap "Add"']],
};

// The soft line under the steps: the Android menu's name is not the name every browser uses for the same step.
export const HOME_NOTES = {
  android: 'Some browsers call it "Add to Home screen".',
};

/** 'none' (no row: the page already runs from the home screen, or it is a PC's browser), 'prompt' (the browser
 *  offered the install, so Add asks it), 'apple' (iPhone, iPad) or 'android' (every other phone or tablet).
 *  `coarse` is true when the main pointer is a finger. */
export function homeScreenWay({ userAgent = '', maxTouchPoints = 0, standalone = false, prompted = false, coarse = false } = {}) {
  if (standalone) return 'none';
  // an iPad in desktop mode says Macintosh, and only its touch points show it is a tablet
  const apple = /iPhone|iPad|iPod/.test(userAgent) || (/Macintosh/.test(userAgent) && maxTouchPoints > 1);
  // an Android tablet on the desktop site says Linux; a Linux PC has no finger as its main pointer
  const androidDesktopSite = /X11; Linux/.test(userAgent) && maxTouchPoints > 1 && coarse;
  if (!apple && !/Android/.test(userAgent) && !androidDesktopSite) return 'none';
  if (prompted) return 'prompt';
  return apple ? 'apple' : 'android';
}

// Read once at load: the Fullscreen API changes display-mode later, and full screen is not "installed".
export function runsFromHomeScreen(win) {
  const query = win.matchMedia ? (q) => win.matchMedia(q).matches : () => false;
  return query('(display-mode: standalone)') || query('(display-mode: minimal-ui)') || win.navigator?.standalone === true;
}

/** Starts listening for the browser's install offer. Returns { way(), add(), subscribe(fn) }: add() asks the browser's own
 *  question once per offer (and returns false if there is none); subscribe returns its unsubscribe. */
export function watchHomeScreen(win = globalThis) {
  const nav = win.navigator || {};
  const standalone = runsFromHomeScreen(win);
  // read once at load, beside standalone: the main pointer does not change while the page is open
  const coarse = win.matchMedia ? win.matchMedia('(pointer: coarse)').matches : false;
  const listeners = new Set();
  let offer = null, installed = false;
  const tell = () => { for (const fn of listeners) fn(); };

  win.addEventListener('beforeinstallprompt', (event) => {
    event.preventDefault();   // we ask it ourselves, from the Add button
    offer = event;
    tell();
  });
  win.addEventListener('appinstalled', () => {
    installed = true;
    offer = null;
    tell();
  });

  return {
    way: () => homeScreenWay({
      userAgent: nav.userAgent || '',
      maxTouchPoints: nav.maxTouchPoints || 0,
      standalone: standalone || installed,
      prompted: offer !== null,
      coarse,
    }),
    add() {
      if (!offer) return false;
      const event = offer;
      offer = null;   // an offer can be used once
      event.prompt().catch(() => {});
      tell();
      return true;
    },
    subscribe(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
  };
}
