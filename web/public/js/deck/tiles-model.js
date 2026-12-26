// The rules of the tiles that are not buttons: the Music tile (4 by 2), the AI limits tile (2 by 1) and the timer tile (1 by 1,
// its rules in deck/timer-model.js). Which kind a button is, whether a page with a Music tile hides the music bar, when the
// Music tile ticks, and which AI limit rows the AI limits tile shows. The AI limits come from the same model as the tablet's
// side column (pc/model.js); nothing is drawn here.

import { limitsOf, limitLines } from '../pc/model.js';

// the control names and numbers of the PC's Control enum (protocol/deck/v1/deck.proto)
const KINDS = { CONTROL_MUSIC: 'music', 4: 'music', CONTROL_LIMITS: 'limits', 5: 'limits', CONTROL_TIMER: 'timer', 6: 'timer' };
const NAMES = { claude: 'Claude', opencode: 'OpenCode', antigravity: 'Antigravity' };
const NO_NUMBERS = 'No numbers right now. The PC tries again by itself.';
const OFF_HERE = 'Off on this device';
const TILE_PERIOD = Object.freeze({ 'This week': 'Week', 'This month': 'Month' });   // the tile's words for the periods
const MOST_ROWS = 3;   // the AI limits tile shows at most this many periods (the ones that run out first)

/** 'music', 'limits' or null: the kind of tile a button is. */
export function tileKindOf(macro) {
  return KINDS[macro?.control] ?? null;
}

/** Whether a page of buttons has a Music tile: then the music bar is hidden while that page is the one in view. */
export function hasMusicTile(macros) {
  return macros.some((macro) => tileKindOf(macro) === 'music');
}

/** Whether the Music tile runs its ticker: only while it can be seen, the PC plays with a length, and the PC is there. */
export function musicTicks({ seen, playing, duration, online, drawn }) {
  return Boolean(seen && playing && duration > 0 && online && drawn);
}

// The head of the tile: the name the owner gave it when it is not one of the tile's own default names ("AI limits", "AI limits,
// Claude"), else the program's name.
function headOf(label, name) {
  const given = String(label ?? '').trim();
  return given && !given.startsWith('AI limits') ? given : name;
}

/**
 * What the AI limits tile of `provider` shows. `usage` is the PC's usage news (kept.usage), `pcNow` the PC's clock,
 * `allowed` whether the PC lets this device see usage, `label` the tile's name in the deck and `most` how many periods it has room
 * for (three, two on a 320 wide phone). Returns { head, off, note, rows }:
 * `head` is the program's name ("Claude", "OpenCode Go"; the owner's own name when it has one), `note` the words when there
 * are no numbers ("Off on this device" when usage is not allowed here), and `rows` at most three periods, each { key, id, period,
 * group, used, percent, old, ahead, until, untilShort }: `period` the plain period ("5 hours", "Week", "Month"), `until` the
 * time to its reset ("" when old or unknown). A period that runs out comes first, then the most used; the rows stay in the order
 * the PC lists them.
 */
export function limitTileOf({ provider, usage, pcNow, allowed, label, most = MOST_ROWS }) {
  const listed = limitsOf(usage, pcNow).find((p) => p.id === provider);
  const head = headOf(label, listed?.name ?? NAMES[provider] ?? provider);
  if (!allowed) return { head, off: true, note: OFF_HERE, rows: [] };
  if (!listed) return { head, off: false, note: NO_NUMBERS, rows: [] };
  if (listed.rows.length === 0) return { head, off: false, note: listed.note ?? NO_NUMBERS, rows: [] };
  const lines = limitLines([listed]).map((line, i) => ({ ...line, runsOut: listed.rows[i]?.ahead?.runsOut === true }));
  const chosen = lines.length <= most ? lines : pickMost(lines, most);
  return {
    head, off: false, note: null,
    rows: chosen.map(({ key, id, plain, group, used, percent, old, ahead, until, untilShort }) => ({
      key, id, period: TILE_PERIOD[plain] ?? plain, group, used, percent, old, ahead, until: old ? '' : until, untilShort: old ? '' : untilShort,
    })),
  };
}

// the ones that run out first: a period that runs out, then the most used; kept in the order the PC lists them
function pickMost(lines, most) {
  const first = lines
    .map((line, index) => ({ line, index }))
    .sort((a, b) => Number(b.line.runsOut) - Number(a.line.runsOut) || b.line.percent - a.line.percent || a.index - b.index)
    .slice(0, most);
  return first.sort((a, b) => a.index - b.index).map(({ line }) => line);
}

const SHORT_PERIOD = Object.freeze({ '5 hours': '5 h', Week: 'wk', Month: 'mo' });

/** The words of one row's period on the tile. A provider with several groups names the group of each row: on a phone "Gemini 5 h"
 *  and "Claude wk" (the short forms), on a tablet "Gemini, 5 hours". With one group the period alone: "5 hours", or "5 h" under 400
 *  wide. `multi` is whether the provider has more than one group; `phone` whether the tile is on a phone. */
export function rowWordsOf(row, { multi = false, phone = true, narrow = false } = {}) {
  if (!phone) return multi && row.group ? `${row.group}, ${row.period}` : row.period;
  const period = multi ? (SHORT_PERIOD[row.period] ?? row.period) : (narrow && row.period === '5 hours' ? '5 h' : row.period);
  return multi && row.group ? `${row.group} ${period}` : period;
}

/** The words of a tile with no numbers, for a narrow phone: "Sign in to Claude on the PC." becomes "Sign in on the PC." so that it
 *  is whole in the tile. Any other note stays as it is. */
export function shortNote(note) {
  return /^Sign in to .+ on the PC\.$/.test(note) ? 'Sign in on the PC.' : note;
}

/**
 * The AI limits tile said in one sentence, for a screen reader: its head, then each period with its use or its forecast,
 * or the note when there are no numbers ("Claude limits. Session, 43% used.").
 */
export function limitSentence(tile) {
  const named = `${tile.head} limits`;
  if (tile.off || tile.rows.length === 0) return `${named}. ${tile.note.replace(/\.?$/, '.')}`;
  const periods = tile.rows.map((row) => {
    const said = row.ahead ?? [`${row.period}, ${row.used}`, row.until && `resets in ${row.until}`].filter(Boolean).join(', ');
    return row.old ? `${said}, out of date` : said;
  });
  return `${named}. ${periods.join('. ')}.`;
}
