// The alerts a phone shows: one line of words per alert (who and what, then the name), the time beside it, the split of
// what waits from the rest, and the calm clock's two lines. Pure: no DOM. The screen is in deck/alert-key.js.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { alertWords, alertTime, alertsSplit, calmAlertLines, isChatAlert, alertLook, shownAlerts } from '../../public/js/deck/alert-words.js';

const PC = 1_800_000_000_000;
const MIN = 60_000, HOUR = 3_600_000, DAY = 86_400_000;
const alert = (id, source, what, name = '', needs = what === 'waits', since = PC - 4 * MIN) =>
  ({ id, source, what, name, needsYou: needs, sinceMs: since });

test('one line for each matter: who, what, and the name of a chat after a colon', () => {
  assert.equal(alertWords(alert(1, 'Claude Code', 'waits')), 'Claude waits for your answer');
  assert.equal(alertWords(alert(2, 'OpenCode', 'done')), 'OpenCode is done');
  assert.equal(alertWords(alert(3, 'Claude Code', 'failed')), 'Claude has failed');
  assert.equal(alertWords(alert(4, 'Antigravity', 'waits', 'Refactor the login')), 'Antigravity waits for your answer: Refactor the login');
});

test('a button says its own name and what happened to it: "Back up failed"', () => {
  assert.equal(alertWords(alert(5, 'Button', 'failed', 'Back up')), 'Back up failed');
  assert.equal(alertWords(alert(6, 'Button', 'failed', '')), 'A button failed', 'a button without a name has no name to say');
});

test('the time beside an alert: now, minutes, hours, yesterday, then days', () => {
  assert.equal(alertTime(PC - 20_000, PC), 'now');
  assert.equal(alertTime(PC - 4 * MIN, PC), '4 min');
  assert.equal(alertTime(PC - HOUR, PC), '1 h');
  assert.equal(alertTime(PC - 5 * HOUR, PC), '5 h');
  assert.equal(alertTime(PC - DAY - HOUR, PC), 'yesterday');
  assert.equal(alertTime(PC - 3 * DAY, PC), '3 days');
  assert.equal(alertTime(0, PC), '', 'no time from the PC: no time shown');
});

test('what waits comes first, then the others in their order; a chat is any alert that is not a button', () => {
  const list = [alert(1, 'OpenCode', 'done'), alert(2, 'Claude Code', 'waits'), alert(3, 'Button', 'failed', 'Back up')];
  const { waiting, others } = alertsSplit(list);
  assert.deepEqual(waiting.map((a) => a.id), [2]);
  assert.deepEqual(others.map((a) => a.id), [1, 3]);
  assert.equal(isChatAlert(alert(1, 'OpenCode', 'done')), true);
  assert.equal(isChatAlert(alert(3, 'Button', 'failed')), false);
});

test('the calm clock: the first alert that waits, and the next one with "and N more"', () => {
  const six = [alert(1, 'Claude Code', 'waits'), alert(2, 'Button', 'failed', 'Tests'), alert(3, 'OpenCode', 'done'),
    alert(4, 'Button', 'failed', 'Back up'), alert(5, 'OpenCode', 'done'), alert(6, 'Button', 'failed', 'Build')];
  assert.deepEqual(calmAlertLines(six), { waiting: 'Claude waits for your answer', under: 'Tests failed, and 4 more' });
  assert.deepEqual(calmAlertLines([alert(1, 'Claude Code', 'waits')]), { waiting: 'Claude waits for your answer', under: '' });
  assert.deepEqual(calmAlertLines([alert(3, 'OpenCode', 'done')]), { waiting: '', under: '' }, 'nothing waits: nothing in amber');
  assert.deepEqual(calmAlertLines([]), { waiting: '', under: '' });
});

test('a waiting chat has a short line for a narrow row: "Claude waits for you"; the others keep their line', async () => {
  const { alertWordsShort } = await import('../../public/js/deck/alert-words.js');
  assert.equal(alertWordsShort(alert(1, 'Claude Code', 'waits')), 'Claude waits for you');
  assert.equal(alertWordsShort(alert(1, 'Antigravity', 'waits', 'Refactor')), 'Antigravity waits for you');
  assert.equal(alertWordsShort(alert(2, 'Button', 'failed', 'Back up')), 'Back up failed');
  assert.equal(alertWordsShort(alert(3, 'OpenCode', 'done')), 'OpenCode is done');
});

test('a script says its words: the line is the words, with a picture of its own and no coral', () => {
  const says = alert(20, 'Script', 'says', 'Backup is done', false);
  assert.equal(alertWords(says), 'Backup is done');
  assert.equal(alertLook(says).icon, 'terminal-window');
  assert.notEqual(alertLook(says).colour, '#FF7A66');
});

test('GitHub: a review waits for you, with the project; two or more are counted from the number at the start of the name', () => {
  assert.equal(alertWords(alert(21, 'GitHub', 'waits', 'website', true)), 'A review waits for you: website');
  assert.equal(alertWords(alert(22, 'GitHub', 'waits', '2 reviews in acme/site', true)), '2 reviews wait for you');
  assert.equal(alertLook(alert(21, 'GitHub', 'waits', 'website', true)).icon, 'github-logo');
});

test('GitHub: a failed build is coral, a mention says where', () => {
  assert.equal(alertWords(alert(23, 'GitHub', 'failed', 'website', false)), 'Build failed: website');
  assert.equal(alertLook(alert(23, 'GitHub', 'failed', 'website', false)).colour, '#FF7A66');
  assert.equal(alertWords(alert(24, 'GitHub', 'mentioned', 'website', false)), 'Mentioned in website');
});

test('an unknown source or matter never breaks the line: its name, a neutral picture; an empty one is left out of the list', () => {
  const odd = alert(25, 'Mystery', 'odd', 'Some words', false);
  assert.equal(alertWords(odd), 'Some words');
  assert.equal(alertLook(odd).icon, 'bell');
  assert.equal(alertWords({}), '', 'a missing alert has no words and does not throw');
  const kept = shownAlerts([odd, alert(26, 'Mystery', 'odd', '', false), alert(27, 'Script', 'says', '', false), alert(28, 'Button', 'failed', 'Back up', false)]);
  assert.deepEqual(kept.map((a) => a.id), [25, 28], 'the nameless script and the nameless unknown one are left out');
});
