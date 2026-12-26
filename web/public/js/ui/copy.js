// Every sentence the web client shows. One file, so the tone can be reviewed in one place.
// Plain words for someone who is not technical. No exclamation marks, no dashes used as
// punctuation, and no jargon (see test/ui/copy.test.js). `{name}` marks a value filled in by t().

export const copy = Object.freeze({
  app: Object.freeze({
    name: 'DrawerDeck',
    unnamedPc: 'your PC',
  }),
  header: Object.freeze({
    unnamedPc: 'Your PC',
    connected: 'Connected',
    looking: 'Looking for your PC',
    disconnected: 'Disconnected',
  }),
  banner: Object.freeze({
    reconnecting: 'Reconnecting to {host}',
    offline: 'Offline. {host} is not connected',
  }),
  status: Object.freeze({
    ready: 'Connected',
    readyWithPing: 'Connected, {ms} ms',
    connecting: 'Connecting',
    pairing: 'Waiting for approval',
    pending: 'Waiting for approval on your PC',
    reconnecting: 'Reconnecting',
    offline: 'Not connected',
    failed: 'Could not connect',
    idle: 'Not connected',
  }),
  home: Object.freeze({
    title: 'Home',
    back: 'Back',
    pages: 'Pages',
    cpu: 'CPU',
    gpu: 'GPU',
    settings: 'Settings',
    settingsCaption: 'theme, haptics, updates',
    openSettings: 'Open settings',
  }),
  pair: Object.freeze({
    title: 'Connect this browser',
    intro: 'Pair this browser with DrawerDeck on your PC. It takes a minute.',
    stepOne: 'On your PC, open DrawerDeck and go to Connect.',
    stepTwo: 'Paste the browser link it shows, or scan its code with this device.',
    stepThree: 'Approve this browser on your PC when it asks.',
    linkLabel: 'Browser link',
    linkPlaceholder: 'Paste the browser link here',
    submit: 'Pair this browser',
    certificateNote: 'Your browser warned you because this PC issues its own certificate. That is normal here.',
    waiting: 'Waiting for approval on your PC...',
    failed: 'Pairing did not finish. Copy a new browser link from DrawerDeck on your PC and try again.',
    linkEmpty: 'Paste the browser link first.',
    linkNotRead: 'This browser could not read that link. Copy the browser link again from DrawerDeck on your PC.',
    unknownDevice: 'This PC no longer knows this device. Scan its QR code again to pair.',
  }),
  state: Object.freeze({
    loadingTitle: 'Loading',
    loadingBody: 'Keep this page open while DrawerDeck gets the details.',
    errorTitle: 'Something went wrong',
    errorBody: 'Try again in a moment. If it keeps happening, check that DrawerDeck is open on your PC.',
    retry: 'Try again',
    emptyTitle: 'Nothing here yet',
  }),
  page: Object.freeze({
    notReady: 'This page is not ready in the web app yet.',
  }),
  settings: Object.freeze({
    title: 'Settings',
    appearance: 'Appearance',
    colourTheme: 'Colour theme',
    colourThemeHint: 'Changes apply at once on this browser.',
    connection: 'Connection',
    connectionState: 'Status',
    pcName: 'PC name',
    notPaired: 'Not paired yet',
    pages: 'Pages',
    pagesNote: 'Pages are set in DrawerDeck on your PC.',
    display: 'Display',
    fullScreen: 'Full screen',
    fullScreenCaption: 'Hides the browser bar. Choose Exit full screen to go back.',
    fullScreenHomeHint: 'Add to Home Screen for full screen',
    fullScreenHomeBody: 'On iPhone and iPad, open the Share menu and choose Add to Home Screen. The app then opens full screen.',
    forget: 'Forget this PC',
    forgetConfirm: 'Forget this PC? This browser will need a new browser link to connect again.',
    forgetYes: 'Forget',
    forgetNo: 'Cancel',
    about: 'About',
    version: 'DrawerDeck version',
    versionUnknown: 'Unavailable',
    close: 'Close settings',
  }),
  toast: Object.freeze({
    dismiss: 'Dismiss message',
  }),
  pull: Object.freeze({
    refreshing: 'Refreshing',
  }),
  fullscreen: Object.freeze({
    enter: 'Full screen',
    exit: 'Exit full screen',
  }),
});

// Looks up a dotted path such as 'banner.offline' and fills {name} values.
// An unknown key returns the key itself, so a missing string is visible during development.
export function t(path, values = {}) {
  const found = path.split('.').reduce((node, key) => (node && typeof node === 'object' ? node[key] : undefined), copy);
  if (typeof found !== 'string') return path;
  return found.replace(/\{(\w+)\}/g, (match, name) => (name in values ? String(values[name]) : match));
}
