// The AI chats a phone shows: what each chat says (program, title, state word, time), the strip's two sides, which
// chat leads, what vibrates and when. Pure: no DOM. The screen is in deck/chats.js.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  programOf, stateOf, sinceText, chatWord, chatView, chatViews, sideRowsOf,
  createAlerts, MAX_CHATS, nextTextChangeMs,
} from '../../public/js/deck/chats-model.js';

const PC = 1_800_000_000_000;        // the PC's clock now
const MIN = 60_000;
const chat = (id, state, more = {}) => ({ id, program: 'Claude Code', title: 'Fix the login page', state: 'CHAT_STATE_' + state, sinceMs: PC - 3 * MIN, ...more });
const views = (chats, now = PC) => chatViews({ chats }, { pcNow: now, online: true });

test('the programs have their own names, picture and colour; any other keeps its own name', () => {
  assert.deepEqual(programOf('Claude Code'), { name: 'Claude', icon: 'asterisk', color: '#FF7A66' });
  assert.deepEqual(programOf('OpenCode'), { name: 'OpenCode', icon: 'code', color: '#52CDEB' });
  assert.deepEqual(programOf('Antigravity'), { name: 'Antigravity', icon: 'planet', color: '#AC93FF' });
  assert.deepEqual(programOf('Some Tool'), { name: 'Some Tool', icon: 'chat-circle-dots', color: '#52CDEB' });
  assert.equal(programOf('').name, 'AI chat');
});

test('the PC states map to the five words, and an unknown state drops the chat', () => {
  assert.equal(stateOf('CHAT_STATE_WORKING'), 'working');
  assert.equal(stateOf('CHAT_STATE_NEEDS_YOU'), 'needs');
  assert.equal(stateOf('CHAT_STATE_DONE'), 'done');
  assert.equal(stateOf('CHAT_STATE_STOPPED'), 'stopped');
  assert.equal(stateOf('CHAT_STATE_FAILED'), 'failed');
  assert.equal(stateOf('CHAT_STATE_UNSPECIFIED'), null);
  assert.deepEqual(views([chat(1, 'WORKING'), chat(2, 'UNSPECIFIED')]).map((v) => v.id), [1]);
});

test('the time counts from when the PC first saw the state, in words a glance can take', () => {
  assert.equal(sinceText(20_000), 'Just now');
  assert.equal(sinceText(3 * MIN), '3 min');
  assert.equal(sinceText(59 * MIN + 59_000), '59 min');
  assert.equal(sinceText(2 * 3_600_000 + 5 * MIN), '2 h 5 min');
  assert.equal(sinceText(3 * 3_600_000), '3 h');
  assert.equal(sinceText(-5), 'Just now', 'a clock that is a little ahead does not show a negative time');
});

test('each state has its words: working, asks you, done (with the time it ended), stopped and failed', () => {
  assert.equal(chatWord('working', 0), 'Working');
  assert.equal(chatWord('needs', 0), 'Waiting for your answer');
  assert.equal(chatWord('done', 10_000), 'Done, just now');
  assert.equal(chatWord('done', 2 * MIN), 'Done, 2 min ago');
  assert.equal(chatWord('stopped', 0), 'Stopped');
  assert.equal(chatWord('failed', 0), 'Stopped with an error');
});

test('a chat shows only its program, title, state word and time; the PC id is only a key', () => {
  const [v] = views([chat(7, 'WORKING')]);
  assert.deepEqual(Object.keys(v).sort(), ['away', 'color', 'icon', 'id', 'lamp', 'name', 'state', 'time', 'title', 'word']);
  assert.equal(v.name, 'Claude');
  assert.equal(v.word, 'Working');
  assert.equal(v.time, '3 min');
  assert.equal(v.lamp, false);
  assert.equal(v.away, false);
});

test('a title is text: tags and entities stay as the characters they are', () => {
  const tagged = '<img src=x onerror=alert(1)> &amp; "quoted"';
  const [v] = views([chat(1, 'WORKING', { title: tagged })]);
  assert.equal(v.title, tagged);
});

test('a Hindi title and a very long one are passed on whole, for the one line of the key to cut', () => {
  const hindi = 'लॉगिन पेज ठीक करें';
  const long = 'x'.repeat(80) + ' end';
  assert.equal(views([chat(1, 'WORKING', { title: hindi })])[0].title, hindi);
  assert.equal(views([chat(2, 'WORKING', { title: long })])[0].title, long);
});

test('the list keeps the PC order and is cut at the most the PC sends', () => {
  const many = Array.from({ length: MAX_CHATS + 5 }, (_, i) => chat(i + 1, 'WORKING'));
  const out = views(many);
  assert.equal(out.length, MAX_CHATS);
  assert.deepEqual(views([chat(3, 'NEEDS_YOU'), chat(1, 'WORKING'), chat(2, 'DONE')]).map((v) => v.id), [3, 1, 2]);
});

test('a needs-you chat is lit: its word and its lamp', () => {
  const [v] = views([chat(1, 'NEEDS_YOU')]);
  assert.equal(v.lamp, true);
  assert.equal(v.word, 'Waiting for your answer');
});

test('a done chat carries its time in the word and has no second time', () => {
  const [v] = views([chat(1, 'DONE', { sinceMs: PC - 2 * MIN })]);
  assert.equal(v.word, 'Done, 2 min ago');
  assert.equal(v.time, '');
});

test('with the PC away the chats are shown dimmed with their last words, and no lamp moves', () => {
  const [v] = chatViews({ chats: [chat(1, 'NEEDS_YOU')] }, { pcNow: PC, online: false });
  assert.equal(v.away, true);
  assert.equal(v.lamp, false);
});

test('the tablet column shows up to three chats, and from four on two and the count of the rest', () => {
  const three = views([1, 2, 3].map((i) => chat(i, 'WORKING')));
  assert.deepEqual(sideRowsOf(three), { keys: three, rest: 0 });
  const four = views([1, 2, 3, 4].map((i) => chat(i, 'WORKING')));
  const rows = sideRowsOf(four);
  assert.equal(rows.keys.length, 2);
  assert.equal(rows.rest, 2);
});

test('nothing vibrates for the chats of the first list, nor for one that was asking before', () => {
  const alerts = createAlerts();
  assert.equal((alerts.update(views([chat(1, 'NEEDS_YOU'), chat(2, 'DONE')]))), null, 'the first list is the baseline');
  assert.equal((alerts.update(views([chat(1, 'NEEDS_YOU'), chat(2, 'DONE')]))), null);
});

test('a chat with no time from the PC shows no time, not "Just now"', () => {
  const [v] = views([chat(1, 'WORKING', { sinceMs: 0 })]);
  assert.equal(v.time, '');
});

test('a chat that starts to ask vibrates once (200 ms), one that is done once (40 ms)', () => {
  const alerts = createAlerts();
  alerts.update(views([chat(1, 'WORKING')]));
  assert.equal((alerts.update(views([chat(1, 'NEEDS_YOU')]))), 200);
  assert.equal((alerts.update(views([chat(1, 'NEEDS_YOU')]))), null, 'once, not on every list');
  assert.equal((alerts.update(views([chat(1, 'DONE')]))), 40);
  assert.equal((alerts.update(views([chat(1, 'DONE')]))), null);
});

test('a chat that is new after the baseline vibrates by its state; a stopped one does not', () => {
  const alerts = createAlerts();
  alerts.update(views([chat(1, 'WORKING')]));
  assert.equal((alerts.update(views([chat(1, 'WORKING'), chat(2, 'NEEDS_YOU')]))), 200);
  assert.equal((alerts.update(views([chat(1, 'WORKING'), chat(2, 'NEEDS_YOU'), chat(3, 'STOPPED')]))), null);
});

test('two changes in one list make one vibration: the asking one first, then the done one', () => {
  const alerts = createAlerts();
  alerts.update(views([chat(1, 'WORKING'), chat(2, 'WORKING')]));
  assert.deepEqual((alerts.update(views([chat(1, 'NEEDS_YOU'), chat(2, 'DONE')]))), [200, 120, 40]);
});

test('after a reset (a new connection or the page opened again) the next list is the baseline again', () => {
  const alerts = createAlerts();
  alerts.update(views([chat(1, 'WORKING')]));
  alerts.reset();
  assert.equal((alerts.update(views([chat(1, 'NEEDS_YOU')]))), null);
});

test('a list the PC sends with no chats changes nothing to vibrate for', () => {
  const alerts = createAlerts();
  alerts.update(views([chat(1, 'NEEDS_YOU')]));
  assert.equal((alerts.update([])), null);
  assert.equal(alerts.update(views([chat(1, 'NEEDS_YOU')])), 200, 'it came back asking: that is news again');
});

test('the time text changes every minute, so the next change is at the next minute boundary of the chats', () => {
  const at = (ms) => ({ chats: [{ id: 1, program: 'Claude Code', title: 't', state: 'CHAT_STATE_WORKING', sinceMs: PC - ms }] });
  assert.equal(nextTextChangeMs(at(20_000), PC), 40_000, '"Just now" becomes "1 min" in 40 s');
  assert.equal(nextTextChangeMs(at(60_000), PC), 60_000, 'exactly a minute: the next minute is a minute away');
  assert.equal(nextTextChangeMs(at(90_000), PC), 30_000);
  assert.equal(nextTextChangeMs({ chats: [] }, PC), null, 'nothing shown: nothing to wait for');
  assert.equal(nextTextChangeMs({ chats: [{ id: 2, state: 'CHAT_STATE_DONE', sinceMs: 0 }] }, PC), null, 'a chat without its time does not tick');
  assert.equal(nextTextChangeMs(null, PC), null);
});
