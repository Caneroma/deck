// The AI chats a phone shows: what each chat says (its program, title, state word and time), the strip's two sides
// (the most urgent chat in front, the others on the other side), and which change vibrates. Pure: no DOM. The screen is
// in deck/chats.js; what watches the stream and says when is in deck/chats-watch.js. Tested in
// web/test/deck/chats-model.test.js.
// A device gets only the program, the title, the state and since when. Titles are data: they are only ever put in as text.

export const MAX_CHATS = 30;
const MIN = 60_000, HOUR = 3_600_000;
const SIDE_KEYS = 2;          // the tablet's column shows two chats when there are more than three; the rest is counted
const COLUMN_KEYS = 3;        // the tablet's column shows three; from four on, two and the count of the rest
const BUZZ_NEEDS = 200;       // a chat that starts to ask
const BUZZ_DONE = 40;         // a chat that is done
const BUZZ_GAP = 120;         // between the two when both come in one list

const STATES = Object.freeze({
  CHAT_STATE_WORKING: 'working',
  CHAT_STATE_NEEDS_YOU: 'needs',
  CHAT_STATE_DONE: 'done',
  CHAT_STATE_STOPPED: 'stopped',
  CHAT_STATE_FAILED: 'failed',
});

/** The name, picture and colour of a chat program. Claude Code is shown as Claude. Any other program keeps its name. */
export function programOf(program) {
  const text = String(program ?? '').trim();
  if (/^claude/i.test(text)) return { name: 'Claude', icon: 'asterisk', color: '#FF7A66' };
  if (/^opencode/i.test(text)) return { name: 'OpenCode', icon: 'code', color: '#52CDEB' };
  if (/^antigravity/i.test(text)) return { name: 'Antigravity', icon: 'planet', color: '#AC93FF' };
  return { name: text || 'AI chat', icon: 'chat-circle-dots', color: '#52CDEB' };
}

/** The state a chat has as this model names it, or null for a state this phone does not know (that chat is left out). */
export function stateOf(state) {
  return STATES[state] ?? null;
}

/** How long ago, in words for a glance: "Just now", "3 min", "2 h 5 min", "3 h". */
export function sinceText(ms) {
  const minutes = Math.floor(Math.max(0, ms) / MIN);
  if (minutes < 1) return 'Just now';
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60), rest = minutes % 60;
  return rest ? `${hours} h ${rest} min` : `${hours} h`;
}

/** The words of a chat's state. A done chat says when it ended, so it has no second time beside it. */
export function chatWord(state, ms) {
  switch (state) {
    case 'working': return 'Working';
    case 'needs': return 'Waiting for your answer';
    case 'done': return ms < MIN ? 'Done, just now' : `Done, ${sinceText(ms)} ago`;
    case 'stopped': return 'Stopped';
    case 'failed': return 'Stopped with an error';
    default: return '';
  }
}

/**
 * One chat as the screen shows it, from the PC's chat and the PC's clock now (`pcNow`). `online` is false while the PC is
 * away: the chat is then shown dimmed, with its last words, and its lamp stands still. Returns null for an unknown state.
 * The title is returned exactly as the PC sent it.
 */
export function chatView(chat, { pcNow, online = true }) {
  const state = stateOf(chat?.state);
  if (!state) return null;
  const who = programOf(chat.program);
  const known = Number(chat.sinceMs) > 0;   // the PC's time when it first saw the state; none when it sent none
  const since = known ? pcNow - Number(chat.sinceMs) : 0;
  return {
    id: chat.id,
    name: who.name,
    icon: who.icon,
    color: who.color,
    title: String(chat.title ?? ''),
    state,
    word: chatWord(state, known ? since : 0),
    time: known && state !== 'done' ? sinceText(since) : '',
    lamp: online && state === 'needs',
    away: !online,
  };
}

/** The chats of a ChatList in the PC's order, as views; at most MAX_CHATS. `list` is the store's `chats` ({ chats: [...] }) or null. */
export function chatViews(list, { pcNow, online = true } = {}) {
  const chats = Array.isArray(list?.chats) ? list.chats : [];
  const out = [];
  for (const chat of chats) {
    const view = chatView(chat, { pcNow, online });
    if (view) out.push(view);
    if (out.length === MAX_CHATS) break;
  }
  return out;
}

/**
 * The milliseconds until the first chat's shown time or words change. The time is shown in whole minutes, so it changes at a
 * minute boundary of each chat's own time; `pcNow` is the PC's clock now. Null when no shown time is counting.
 */
export function nextTextChangeMs(list, pcNow) {
  const chats = Array.isArray(list?.chats) ? list.chats : [];
  let best = null;
  for (const chat of chats.slice(0, MAX_CHATS)) {
    const since = Number(chat?.sinceMs);
    if (!(since > 0) || !stateOf(chat.state)) continue;
    const elapsed = pcNow - since;
    if (elapsed < 0) continue;
    const wait = MIN - (elapsed % MIN);
    if (best === null || wait < best) best = wait;
  }
  return best;
}

/** The tablet's column: up to three chats; from four on, two and the count of the rest. */
export function sideRowsOf(views) {
  const keys = views.length > COLUMN_KEYS ? views.slice(0, SIDE_KEYS) : views;
  return { keys, rest: views.length - keys.length };
}

/**
 * Vibration for the changes between two lists. The first list after a reset is the baseline: nothing vibrates for what
 * was already so. A chat whose state changed to asking (200 ms) or to done (40 ms) counts, including one that is new.
 * `update(views)` returns the pattern for this list (a number, an array when both happen, or null).
 */
export function createAlerts() {
  let known = null;   // chat id -> state, as of the last list; null until the baseline is taken
  return {
    reset() { known = null; },
    update(views) {
      const before = known;
      known = new Map(views.map((v) => [v.id, v.state]));
      if (!before) return null;
      let asks = false, done = false;
      for (const v of views) {
        if (before.get(v.id) === v.state) continue;
        if (v.state === 'needs') asks = true;
        else if (v.state === 'done') done = true;
      }
      return vibrationOf({ asks, done });
    },
  };
}

/** One pattern for a list's changes: a number, [200, 120, 40] when both come, or null. */
export function vibrationOf(change) {
  if (change === null || change === undefined) return null;
  if (change.asks && change.done) return [BUZZ_NEEDS, BUZZ_GAP, BUZZ_DONE];
  if (change.asks) return BUZZ_NEEDS;
  if (change.done) return BUZZ_DONE;
  return null;
}
