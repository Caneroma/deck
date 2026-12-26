// The two tiles that only show, as far as Node can check them: which kind a button is, whether a deck with a Music tile hides
// the music bar, when the Music tile runs its ticker, and which AI limit rows the AI limits tile shows.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { tileKindOf, hasMusicTile, musicTicks, limitTileOf, limitSentence, shortNote, rowWordsOf } from '../../public/js/deck/tiles-model.js';

const DAY = 86_400_000;
const MIN = 60_000;

test('a button is a Music or AI limits tile by its control, as a name or as a number', () => {
  assert.equal(tileKindOf({ control: 'CONTROL_MUSIC' }), 'music');
  assert.equal(tileKindOf({ control: 4 }), 'music');
  assert.equal(tileKindOf({ control: 'CONTROL_LIMITS' }), 'limits');
  assert.equal(tileKindOf({ control: 5 }), 'limits');
  assert.equal(tileKindOf({ control: 'CONTROL_BUTTON' }), null);
  assert.equal(tileKindOf({ control: 'CONTROL_WHEEL' }), null);
  assert.equal(tileKindOf({}), null);
  assert.equal(tileKindOf(undefined), null);
});

test('a page with a Music tile hides the music bar, a page without one does not', () => {
  assert.equal(hasMusicTile([{ control: 'CONTROL_BUTTON' }, { control: 'CONTROL_MUSIC' }]), true);
  assert.equal(hasMusicTile([{ control: 'CONTROL_LIMITS' }, { control: 'CONTROL_WHEEL' }]), false);
  assert.equal(hasMusicTile([]), false);
});

test('the Music tile ticks only while it can be seen, plays, has a length and the PC is there', () => {
  const seen = { seen: true, playing: true, duration: 215_000, online: true, drawn: true };
  assert.equal(musicTicks(seen), true);
  assert.equal(musicTicks({ ...seen, seen: false }), false, 'on another page');
  assert.equal(musicTicks({ ...seen, playing: false }), false, 'paused');
  assert.equal(musicTicks({ ...seen, duration: 0 }), false, 'no length');
  assert.equal(musicTicks({ ...seen, online: false }), false, 'the PC is away');
  assert.equal(musicTicks({ ...seen, drawn: false }), false, 'not laid out');
});

const usage = (providers) => ({ providers });
const claude = (groups, extra = {}) => ({ id: 'claude', displayName: 'Claude', state: 'USAGE_STATE_OK', updatedAtMs: 0, groups, ...extra });
const window = (label, usedPercent, extra = {}) => ({ label, usedPercent, resetsAtMs: 0, periodMs: 7 * DAY, ...extra });

test('a limit with no numbers says why, in the words the side column uses', () => {
  const tile = limitTileOf({ provider: 'claude', usage: usage([{ id: 'claude', displayName: 'Claude', state: 'USAGE_STATE_AUTH_REQUIRED', groups: [] }]), pcNow: 0, allowed: true });
  assert.equal(tile.head, 'Claude', 'the head is the program\'s name');
  assert.equal(tile.note, 'Sign in to Claude on the PC.');
  assert.deepEqual(tile.rows, []);
});

test('no usage yet, or a provider the PC does not list: the head and the short words, never a number', () => {
  const none = limitTileOf({ provider: 'claude', usage: undefined, pcNow: 0, allowed: true });
  assert.equal(none.head, 'Claude');
  assert.equal(none.rows.length, 0);
  assert.ok(none.note.length > 0);
  const other = limitTileOf({ provider: 'opencode', usage: usage([claude([{ windows: [window('x', 40)] }])]), pcNow: 0, allowed: true });
  assert.equal(other.head, 'OpenCode', 'a provider the PC does not list has the short name');
  assert.equal(other.rows.length, 0);
});

test('usage not allowed on this device says so and shows nothing', () => {
  const tile = limitTileOf({ provider: 'claude', usage: usage([claude([{ windows: [window('x', 40)] }])]), pcNow: 0, allowed: false });
  assert.equal(tile.off, true);
  assert.equal(tile.note, 'Off on this device');
  assert.deepEqual(tile.rows, []);
});

test('one period is one cell over the whole width, with its used percent and meter', () => {
  const tile = limitTileOf({ provider: 'claude', usage: usage([claude([{ label: 'Plan', windows: [window('Session', 37)] }])]), pcNow: 0, allowed: true });
  assert.equal(tile.rows.length, 1);
  assert.equal(tile.rows[0].percent, 37);
  assert.equal(tile.rows[0].used, '37% used');
  assert.equal(tile.rows[0].old, false);
});

test('more than three periods show the three that run out first, in the order the PC lists them', () => {
  const groups = [{ label: 'Plan', windows: [window('A', 10), window('B', 95), window('C', 60), window('D', 20)] }];
  const tile = limitTileOf({ provider: 'claude', usage: usage([claude(groups)]), pcNow: 0, allowed: true });
  assert.deepEqual(tile.rows.map((r) => r.percent), [95, 60, 20]);
});

test('the tile says the time until each reset, on the PC clock; old numbers have none', () => {
  const pcNow = 10 * DAY;
  const fresh = claude([{ windows: [window('5 hours', 43, { resetsAtMs: pcNow + 108 * MIN })] }], { updatedAtMs: pcNow });
  const [row] = limitTileOf({ provider: 'claude', usage: usage([fresh]), pcNow, allowed: true }).rows;
  assert.equal(row.until, '1 h 48 min');
  assert.equal(row.untilShort, '1 h 48');
  const old = claude([{ windows: [window('5 hours', 43, { resetsAtMs: pcNow + 108 * MIN })] }], { updatedAtMs: pcNow - 40 * MIN });
  assert.equal(limitTileOf({ provider: 'claude', usage: usage([old]), pcNow, allowed: true }).rows[0].until, '');
});

test('a limit that goes by a name the owner gave keeps it as its head; the default names of the tile do not', () => {
  const one = usage([claude([{ windows: [window('Session', 43)] }])]);
  assert.equal(limitTileOf({ provider: 'claude', usage: one, pcNow: 0, allowed: true, label: 'Work Claude' }).head, 'Work Claude');
  assert.equal(limitTileOf({ provider: 'claude', usage: one, pcNow: 0, allowed: true, label: 'AI limits, Claude' }).head, 'Claude');
  assert.equal(limitTileOf({ provider: 'claude', usage: one, pcNow: 0, allowed: true, label: 'AI limits' }).head, 'Claude');
});

test('numbers out of date are shown as old, so the tile can grey them', () => {
  const pcNow = 10 * DAY;
  const old = claude([{ windows: [window('A', 50)] }], { updatedAtMs: pcNow - 40 * MIN });
  const tile = limitTileOf({ provider: 'claude', usage: usage([old]), pcNow, allowed: true });
  assert.equal(tile.rows[0].old, true);
});

test('the AI limits tile is named by one sentence: its head, then each period with its use or its forecast', () => {
  const one = limitTileOf({ provider: 'claude', usage: usage([claude([{ windows: [window('Session', 43)] }])]), pcNow: 0, allowed: true });
  assert.equal(limitSentence(one), 'Claude limits. Session, 43% used.');
  const off = limitTileOf({ provider: 'claude', usage: usage([]), pcNow: 0, allowed: false });
  assert.equal(limitSentence(off), 'Claude limits. Off on this device.');
  const none = limitTileOf({ provider: 'claude', usage: undefined, pcNow: 0, allowed: true });
  assert.equal(limitSentence(none), 'Claude limits. No numbers right now. The PC tries again by itself.');
});

test('each row names its service, so its meter takes the same colour as the strip and the side column', () => {
  const tile = limitTileOf({ provider: 'claude', usage: usage([claude([{ windows: [window('Session', 95)] }])]), pcNow: 0, allowed: true });
  assert.equal(tile.rows[0].id, 'claude');
});

test('the periods read "5 hours", "Week" and "Month" on the tile, whatever the PC calls them', () => {
  const groups = [{ label: 'Plan', windows: [window('5-hour', 10), window('Weekly', 20), window('Monthly', 30)] }];
  const tile = limitTileOf({ provider: 'claude', usage: usage([claude(groups)]), pcNow: 0, allowed: true });
  assert.deepEqual(tile.rows.map((r) => r.period), ['5 hours', 'Week', 'Month']);
});

test('a narrow phone says the short sign-in words that fit the tile: "Sign in on the PC."; other notes stay as they are', () => {
  assert.equal(shortNote('Sign in to Claude on the PC.'), 'Sign in on the PC.');
  assert.equal(shortNote('Sign in to OpenCode Go on the PC.'), 'Sign in on the PC.');
  assert.equal(shortNote('Off on this device'), 'Off on this device');
  assert.equal(shortNote('No numbers right now. The PC tries again by itself.'), 'No numbers right now. The PC tries again by itself.');
});

test('a provider with more than one group says the group of every row: "Gemini 5 h", "Gemini wk" on a phone, "Gemini, 5 hours" on a tablet', () => {
  const gemini = { period: '5 hours', group: 'Gemini' };
  assert.equal(rowWordsOf(gemini, { multi: true, phone: true, narrow: false }), 'Gemini 5 h');
  assert.equal(rowWordsOf({ period: 'Week', group: 'Claude' }, { multi: true, phone: true, narrow: true }), 'Claude wk');
  assert.equal(rowWordsOf({ period: 'Month', group: 'Claude' }, { multi: true, phone: true, narrow: false }), 'Claude mo');
  assert.equal(rowWordsOf(gemini, { multi: true, phone: false, narrow: false }), 'Gemini, 5 hours');
});

test('one group only: the period alone, "5 h" under 400 wide; the tablet keeps the whole words', () => {
  assert.equal(rowWordsOf({ period: '5 hours', group: '' }, { multi: false, phone: true, narrow: false }), '5 hours');
  assert.equal(rowWordsOf({ period: '5 hours', group: '' }, { multi: false, phone: true, narrow: true }), '5 h');
  assert.equal(rowWordsOf({ period: 'Week', group: '' }, { multi: false, phone: true, narrow: true }), 'Week');
  assert.equal(rowWordsOf({ period: 'Week', group: '' }, { multi: false, phone: false, narrow: false }), 'Week');
});
