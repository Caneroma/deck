// The shape of the app state and the stream names. Shared by the store and the mock store so
// both start from the same empty state.

export const STREAM_NAMES = Object.freeze({
  usage: "STREAM_USAGE",
  system: "STREAM_SYSTEM",
  macros: "STREAM_MACROS",
  media: "STREAM_MEDIA",
  config: "STREAM_CONFIG",
  chats: "STREAM_CHATS",
  timers: "STREAM_TIMERS",
  alerts: "STREAM_ALERTS",
});

export function initialState() {
  return {
    connection: "idle",
    error: null,
    hostName: null,
    hostId: null,
    deviceId: null,
    scopes: [],
    layout: null,
    usage: null,
    system: null,
    macros: null,
    media: null,
    mediaReceivedAtMs: null,
    chats: null,         // the last ChatList: { chats: [...] } in the PC's order; null while the stream is not watched
    chatsRight: null,    // what the PC said to the chats stream on this connection: given, missing (no right), older (no stream)
    timers: null,        // the last TimerList the PC sent, while the timers are watched (deck/timer-model.js counts them)
    timersAt: null,      // this device's performance.now() when that list came: the countdown starts from it
    alerts: null,        // the last AlertList the PC sent, while the alerts are watched (deck/alert-words.js reads it)
    rttMs: null,
    pcClockOffsetMs: 0,   // the PC's clock minus this phone's, from the sign-in; the PC's times are read with it
    usageRefreshLocks: {},
    watchErrors: {},
    pairing: false,      // a link is being connected: the page for connecting shows the wait
    pairName: null,      // the name this device sends while it pairs, quoted on the wait page
    connectWord: null,   // the last reason, one word: used, refused, no-answer, storage, removed, bad-link, unreachable, browser
  };
}
