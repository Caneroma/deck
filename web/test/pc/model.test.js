import { test } from 'node:test';
import assert from 'node:assert/strict';
import { statsOf, limitsOf, powerOf, powerOutcome, resetTime, agoText, ageOf, startedAgain, aiService, limitLines, roundLocal, untilText, untilShortText, untilNextMinute, limitRowWords } from '../../public/js/pc/model.js';

const WEEKDAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const weekday = (ms) => WEEKDAYS[new Date(ms).getDay()];

const GiB = 1024 ** 3;
const NOW = 1_000_000_000_000;
const MIN = 60_000, HOUR = 3_600_000, DAY = 86_400_000;

const system = (extra = {}) => ({
  cpuUsagePercent: 42.2,
  gpuUsagePercent: 68,
  memoryUsedBytes: 17.3 * GiB,
  memoryTotalBytes: 32 * GiB,
  sensors: [
    { label: 'CPU Package', group: 'CPU', kind: 'SENSOR_KIND_TEMPERATURE_C', value: 55.4 },
    { label: 'GPU Core', group: 'GPU', kind: 'SENSOR_KIND_TEMPERATURE_C', value: 64 },
  ],
  disks: [
    { mount: 'D:', totalBytes: 500e9, usedBytes: 100e9 },
    { mount: 'C:', totalBytes: 2.8e12, usedBytes: 1.6e12 },
  ],
  ...extra,
});
const byLabel = (list) => Object.fromEntries(list.map((s) => [s.label, s]));

test('before the first news every reading shows a dash and nothing else', () => {
  const stats = statsOf(null);
  assert.deepEqual(stats.map((s) => s.label), ['Processor', 'Graphics', 'Memory', 'Disk']);
  for (const s of stats) { assert.equal(s.big, '–'); assert.equal(s.small, ''); assert.equal(s.percent, null); }
});

test('processor and graphics: load as the big number, temperature small, both with a graph', () => {
  const s = byLabel(statsOf(system()));
  assert.equal(s.Processor.big, '42%');
  assert.equal(s.Processor.small, '55 °C');
  assert.equal(s.Processor.graph, true);
  assert.equal(s.Graphics.big, '68%');
  assert.equal(s.Graphics.small, '64 °C');
  assert.equal(s.Graphics.graph, true);
});

test('no temperature: nothing small; no graphics load: its temperature is the big number', () => {
  const s = byLabel(statsOf(system({ sensors: [], gpuUsagePercent: undefined })));
  assert.equal(s.Processor.small, '');
  assert.equal(s.Graphics, undefined);
  const gpu = byLabel(statsOf(system({ gpuUsagePercent: undefined })));
  assert.equal(gpu.Graphics.big, '64 °C');
  assert.equal(gpu.Graphics.small, '');
});

test('graphics with neither a load nor a temperature is left out', () => {
  const list = statsOf(system({ gpuUsagePercent: undefined, sensors: [] }));
  assert.deepEqual(list.map((s) => s.label), ['Processor', 'Memory', 'Disk']);
});

test('memory: used in GiB with one decimal, of the total, no .0', () => {
  const s = byLabel(statsOf(system()));
  assert.equal(s.Memory.big, '17.3');
  assert.equal(s.Memory.small, 'of 32 GB');
  assert.ok(Math.abs(s.Memory.percent - (17.3 / 32) * 100) < 1e-9);
  assert.equal(s.Memory.graph, false);
});

test('disk: the volume that holds C: and powers of 1000, in TB with one decimal', () => {
  const s = byLabel(statsOf(system()));
  assert.equal(s.Disk.big, '1.6');
  assert.equal(s.Disk.small, 'of 2.8 TB');
  assert.ok(Math.abs(s.Disk.percent - (1.6 / 2.8) * 100) < 1e-9);
});

test('disk: the root volume counts, and a small disk shows whole gigabytes', () => {
  const s = byLabel(statsOf(system({ disks: [{ mount: '/', totalBytes: 500e9, usedBytes: 412e9 }] })));
  assert.equal(s.Disk.big, '412');
  assert.equal(s.Disk.small, 'of 500 GB');
});

test('disk: without C: or / the largest volume is the one shown', () => {
  const s = byLabel(statsOf(system({ disks: [{ mount: '/data', totalBytes: 500e9, usedBytes: 100e9 }, { mount: '/srv', totalBytes: 2e12, usedBytes: 1e12 }] })));
  assert.equal(s.Disk.small, 'of 2 TB');
});

test('long figures lose their decimal, so that a real PC stays on one line', () => {
  const memory = (used, total) => byLabel(statsOf(system({ memoryUsedBytes: used * GiB, memoryTotalBytes: total * GiB }))).Memory;
  assert.deepEqual([memory(17.3, 31.2).big, memory(17.3, 31.2).small], ['17.3', 'of 31 GB']);
  assert.deepEqual([memory(101.4, 125.6).big, memory(101.4, 125.6).small], ['101', 'of 126 GB']);
  assert.equal(memory(4.2, 7.7).small, 'of 7.7 GB');
  const disk = (used, total) => byLabel(statsOf(system({ disks: [{ mount: '/', usedBytes: used, totalBytes: total }] }))).Disk;
  assert.deepEqual([disk(1.6e12, 3.9e12).big, disk(1.6e12, 3.9e12).small], ['1.6', 'of 3.9 TB']);
  assert.deepEqual([disk(101.4e12, 125.6e12).big, disk(101.4e12, 125.6e12).small], ['101', 'of 126 TB']);
});

test('the time until a reset is one set of words: "48 min", "1 h 48 min", "2 days", "now"', () => {
  assert.equal(untilText(30_000), 'now');
  assert.equal(untilText(48 * MIN), '48 min');
  assert.equal(untilText(108 * MIN), '1 h 48 min');
  assert.equal(untilText(2 * HOUR), '2 h');
  assert.equal(untilText(DAY), '1 day');
  assert.equal(untilText(2 * DAY + 5 * HOUR), '2 days');
  assert.equal(untilShortText(108 * MIN), '1 h 48', 'a narrow phone drops the word min after the hours');
  assert.equal(untilShortText(2 * HOUR), '2 h');
  assert.equal(untilShortText(48 * MIN), '48 min');
  assert.equal(untilShortText(2 * DAY), '2 days');
});

test('a tablet line says the period at the left and at the right "resets in" the time, or "runs out" when that comes first; old numbers have no time', () => {
  assert.deepEqual(limitRowWords({ period: '5 hours', until: '1 h 48 min', runs: '', old: false }), { period: '5 hours', time: 'resets in 1 h 48 min' });
  assert.deepEqual(limitRowWords({ period: 'This week', until: '2 days', runs: 'runs out Friday 16:00', old: false }), { period: 'This week', time: 'runs out Friday 16:00' });
  assert.deepEqual(limitRowWords({ period: '5 hours', until: '1 h', runs: '', old: true }), { period: '5 hours', time: '' });
  assert.deepEqual(limitRowWords({ period: '5 hours', until: '', runs: '', old: false }), { period: '5 hours', time: '' }, 'no reset time: the place is empty');
  const usage = { providers: [{ id: 'claude', displayName: 'Claude', state: 'USAGE_STATE_OK', updatedAtMs: AT, groups: [{ windows: [windowOf('WINDOW_KIND_FIVE_HOUR', 90, AT + HOURS(4))] }] }] };
  const [line] = limitLines(limitsOf(usage, AT));
  assert.equal(line.runs, 'runs out in about 10 min', 'the line carries what it runs out at, for the tablet column');
});

test('the tile takes its step from the PC clock: the next minute, from any moment', () => {
  assert.equal(untilNextMinute(10 * MIN + 20_000), 40_000);
  assert.equal(untilNextMinute(10 * MIN), MIN);
});

test('each limit row carries its time until the reset on the PC clock; none without a reset time or when it has started again', () => {
  assert.equal(rowOf(windowOf('WINDOW_KIND_FIVE_HOUR', 40, AT + HOURS(1) + 48 * MIN)).until, '1 h 48 min');
  assert.equal(rowOf(windowOf('WINDOW_KIND_FIVE_HOUR', 40, 0)).until, '');
  assert.equal(rowOf(windowOf('WINDOW_KIND_WEEKLY', 40, AT - MIN), AT - HOURS(2), AT).until, '', 'started again');
});

test('reset times: minutes, hours, days, and now', () => {
  assert.equal(resetTime(NOW + 108 * MIN, NOW), 'Resets in 1 h 48 min');
  assert.equal(resetTime(NOW + 2 * HOUR, NOW), 'Resets in 2 h');
  assert.equal(resetTime(NOW + 59 * MIN + 30_000, NOW), 'Resets in 59 min');
  assert.equal(resetTime(NOW + 2 * DAY + 5 * HOUR, NOW), 'Resets in 2 days');
  assert.equal(resetTime(NOW + DAY, NOW), 'Resets in 1 day');
  assert.equal(resetTime(NOW + 30_000, NOW), 'Resets now');
  assert.equal(resetTime(NOW - 5 * MIN, NOW), 'Resets now');
  assert.equal(resetTime(0, NOW), '');
});

const usage = (providers) => ({ providers });
const claude = {
  id: 'claude', displayName: 'Claude', state: 'USAGE_STATE_OK',
  groups: [{ id: 'usage', label: 'Usage', windows: [
    { id: 'rolling', label: '5 hours', usedPercent: 43, resetsAtMs: NOW + 108 * MIN, status: 'WINDOW_STATUS_OK' },
    { id: 'week', label: 'This week', usedPercent: 71, resetsAtMs: NOW + 2 * DAY, status: 'WINDOW_STATUS_OK' },
  ] }],
};

test('limits: one row per window with used, meter value and reset line', () => {
  const [p] = limitsOf(usage([claude]), NOW);
  assert.equal(p.name, 'Claude');
  assert.equal(p.note, null);
  assert.deepEqual(p.rows.map((r) => [r.name, r.percent, r.used, r.reset]), [
    ['5 hours', 43, '43% used', 'Resets in 1 h 48 min'],
    ['This week', 71, '71% used', 'Resets in 2 days'],
  ]);
});

test('limits: from 90 percent nearly used up, at the limit used up, before the reset time', () => {
  const near = { ...claude, groups: [{ windows: [{ label: '5 hours', usedPercent: 92, resetsAtMs: NOW + 59 * MIN }] }] };
  const full = { ...claude, groups: [{ windows: [{ label: '5 hours', usedPercent: 100, resetsAtMs: NOW + 59 * MIN, status: 'WINDOW_STATUS_LIMIT_REACHED' }] }] };
  const noTime = { ...claude, groups: [{ windows: [{ label: '5 hours', usedPercent: 92, resetsAtMs: 0 }] }] };
  assert.equal(limitsOf(usage([near]), NOW)[0].rows[0].reset, 'Nearly used up. Resets in 59 min');
  assert.equal(limitsOf(usage([full]), NOW)[0].rows[0].reset, 'Used up. Resets in 59 min');
  assert.equal(limitsOf(usage([noTime]), NOW)[0].rows[0].reset, 'Nearly used up.');
});

test('limits: more than one group names each row with its group', () => {
  const two = { ...claude, groups: [
    { label: 'Usage', windows: [{ label: '5 hours', usedPercent: 10, resetsAtMs: 0 }] },
    { label: 'Models', windows: [{ label: 'Opus', usedPercent: 20, resetsAtMs: 0 }] },
  ] };
  assert.deepEqual(limitsOf(usage([two]), NOW)[0].rows.map((r) => r.name), ['Usage, 5 hours', 'Models, Opus']);
});

test('limits: a provider with no numbers says why, in plain words, by its state', () => {
  const sign = { id: 'antigravity', displayName: 'Antigravity', state: 'USAGE_STATE_AUTH_REQUIRED', groups: [] };
  const none = { id: 'opencode', displayName: 'OpenCode', state: 'USAGE_STATE_UNAVAILABLE', groups: [] };
  const other = { id: 'x', displayName: 'Other', state: 'USAGE_STATE_ERROR', groups: [] };
  const by = Object.fromEntries(limitsOf(usage([sign, none, other]), NOW).map((p) => [p.id, p]));
  assert.equal(by.antigravity.note, 'Sign in to Antigravity on the PC.');
  assert.equal(by.opencode.note, 'Not set up on the PC.');
  assert.equal(by.x.note, 'No numbers right now. The PC tries again by itself.');
  assert.deepEqual(by.antigravity.rows, []);
});

test('limits: providers keep the order of sortProviders, the ones without numbers last', () => {
  const sign = { id: 'antigravity', displayName: 'Antigravity', state: 'USAGE_STATE_AUTH_REQUIRED', groups: [] };
  assert.deepEqual(limitsOf(usage([sign, claude]), NOW).map((p) => p.id), ['claude', 'antigravity']);
});

test('limits: no usage news gives no limits', () => {
  assert.deepEqual(limitsOf(null, NOW), []);
});

test('power: Lock, Sleep, Restart and Turn off, and only when the PC grants power', () => {
  const granted = { scopes: ['SCOPE_SYSTEM_POWER'], connection: 'ready' };
  const list = powerOf(granted);
  assert.deepEqual(list.map((p) => [p.name, p.action, p.icon, p.color, p.ask]), [
    ['Lock', 'POWER_ACTION_LOCK', 'lock-simple', 'slate', null],
    ['Sleep', 'POWER_ACTION_SUSPEND', 'moon', 'violet', 'Put the PC to sleep?'],
    ['Restart', 'POWER_ACTION_RESTART', 'arrow-clockwise', 'amber', 'Restart the PC?'],
    ['Turn off', 'POWER_ACTION_POWER_OFF', 'power', 'coral', 'Turn the PC off?'],
  ]);
  assert.deepEqual(powerOf({ scopes: ['SCOPE_USAGE_READ'], connection: 'ready' }), []);
  assert.deepEqual(powerOf({ scopes: [], connection: 'ready' }), []);
});

test('power: a PC that is gone before it answers has not failed; only its refusal is a failure', () => {
  assert.equal(powerOutcome({ ok: true }), 'sent');
  for (const code of ['LOST', 'TIMEOUT', 'NOT_CONNECTED']) assert.equal(powerOutcome({ ok: false, code }), 'quiet', code);
  for (const code of ['PERMISSION_DENIED', 'INTERNAL', undefined]) assert.equal(powerOutcome({ ok: false, code }), 'failed', String(code));
});

// ---- numbers that are out of date. `pcNow` is the PC's own clock (the store's offset), so this phone's clock does not matter.
test('out of date: the words say how long ago the numbers were taken', () => {
  assert.equal(agoText(12 * MIN), 'From 12 minutes ago');
  assert.equal(agoText(10 * MIN), 'From 10 minutes ago');
  assert.equal(agoText(59 * MIN + 59_000), 'From 59 minutes ago');
  assert.equal(agoText(HOUR), 'From 1 hour ago');
  assert.equal(agoText(2 * HOUR + 30 * MIN), 'From 2 hours ago');
  assert.equal(agoText(DAY), 'From 1 day ago');
  assert.equal(agoText(3 * DAY + HOUR), 'From 3 days ago');
});

test('out of date: from 10 minutes old, whatever the state says; newer numbers are not old', () => {
  const at = (updatedAtMs) => ({ ...claude, updatedAtMs, state: 'USAGE_STATE_ERROR' });
  const fetched = 5_000_000_000_000;
  const old = limitsOf({ fetchedAtMs: fetched, providers: [at(fetched - 10 * MIN)] }, fetched)[0];
  assert.equal(old.ago, 'From 10 minutes ago');
  assert.equal(old.rows.length, 2, 'the numbers stay on show, grey');
  assert.equal(old.rows[0].percent, 43);
  const fresh = limitsOf({ fetchedAtMs: fetched, providers: [at(fetched - 9 * MIN - 59_000)] }, fetched)[0];
  assert.equal(fresh.ago, null);
});

test('out of date: a snapshot sent again on watch is old at once when its own times are hours old', () => {
  // the PC sends its last news again when a phone starts watching: fetchedAtMs is as old as the numbers
  const pcNow = 5_000_000_000_000;
  const usage = { fetchedAtMs: pcNow - 3 * HOUR, providers: [{ ...claude, updatedAtMs: pcNow - 3 * HOUR }] };
  assert.equal(limitsOf(usage, pcNow)[0].ago, 'From 3 hours ago');
});

test('out of date: fresh numbers are not old and "Resets in" counts from the PC clock', () => {
  const pcNow = 5_000_000_000_000;
  const window = { label: '5 hours', usedPercent: 43, resetsAtMs: pcNow + 108 * MIN, status: 'WINDOW_STATUS_OK' };
  const usage = { fetchedAtMs: pcNow, providers: [{ ...claude, updatedAtMs: pcNow - MIN, groups: [{ label: 'Usage', windows: [window] }] }] };
  const [p] = limitsOf(usage, pcNow);
  assert.equal(p.ago, null);
  assert.equal(p.rows[0].reset, 'Resets in 1 h 48 min');
});

test('out of date: numbers with no time of their own are not old', () => {
  const usage = { fetchedAtMs: NOW, providers: [{ ...claude, updatedAtMs: 0 }] };
  assert.equal(limitsOf(usage, NOW + DAY)[0].ago, null);
  assert.equal(ageOf({ updatedAtMs: 0 }, NOW), null);
});

test('reset passed: a window that started again since its numbers were taken shows a dash, an empty meter and the words', () => {
  const fetched = NOW;
  const usage = { fetchedAtMs: fetched, providers: [{ ...claude, updatedAtMs: fetched - 2 * MIN, groups: [{ label: 'Usage', windows: [
    { label: '5 hours', usedPercent: 43, resetsAtMs: fetched - MIN, status: 'WINDOW_STATUS_OK' },
    { label: 'This week', usedPercent: 71, resetsAtMs: fetched + 2 * DAY, status: 'WINDOW_STATUS_OK' },
  ] }] }] };
  const [p] = limitsOf(usage, fetched);
  assert.deepEqual(p.rows[0], { key: 'g0w0', name: '5 hours', group: '', period: '5 hours', percent: 0, used: '–', reset: 'Has started again since', until: '', untilShort: '', started: true, ahead: null });
  assert.equal(p.rows[1].used, '71% used', 'the other window keeps its numbers');
  assert.equal(p.ago, null, 'the numbers are only two minutes old');
});

test('reset passed: not started again when the reset came before the numbers were taken', () => {
  const window = { usedPercent: 43, resetsAtMs: NOW - 10 * MIN };
  assert.equal(startedAgain(window, { updatedAtMs: NOW - 5 * MIN }, NOW), false);
  assert.equal(startedAgain(window, { updatedAtMs: NOW - 30 * MIN }, NOW), true);
  assert.equal(startedAgain({ usedPercent: 43, resetsAtMs: 0 }, { updatedAtMs: NOW - 30 * MIN }, NOW), false, 'no time from the PC');
  assert.equal(startedAgain({ usedPercent: 43, resetsAtMs: NOW + MIN }, { updatedAtMs: NOW - 30 * MIN }, NOW), false, 'still to come');
});

test('names: the PC\'s window labels in plain words; other labels stay as they are', () => {
  const names = (labels, groupLabel = 'Usage') => limitsOf(usage([{ ...claude, groups: [{ label: groupLabel, windows: labels.map((label) => ({ label, usedPercent: 1, resetsAtMs: 0 })) }] }]), NOW)[0].rows.map((r) => r.name);
  assert.deepEqual(names(['5-hour', 'Weekly', 'Monthly', 'Opus']), ['5 hours', 'This week', 'This month', 'Opus']);
});

test('names: with more than one group the group comes first and the plain words go small', () => {
  const two = { ...claude, groups: [
    { label: 'Gemini Models', windows: [{ label: 'Weekly', usedPercent: 1, resetsAtMs: 0 }, { label: 'Monthly', usedPercent: 1, resetsAtMs: 0 }] },
    { label: 'Claude', windows: [{ label: '5-hour', usedPercent: 1, resetsAtMs: 0 }, { label: 'Opus', usedPercent: 1, resetsAtMs: 0 }] },
  ] };
  assert.deepEqual(limitsOf(usage([two]), NOW)[0].rows.map((r) => r.name), [
    'Gemini Models, this week', 'Gemini Models, this month', 'Claude, 5 hours', 'Claude, Opus',
  ]);
});

test('aiService: the three known services keep their id, any other service is "other"', () => {
  assert.equal(aiService('claude'), 'claude');
  assert.equal(aiService('opencode'), 'opencode');
  assert.equal(aiService('antigravity'), 'antigravity');
  assert.equal(aiService('something-new'), 'other');
  assert.equal(aiService(undefined), 'other');
});

test('the tablet column says one line per limit window: service, use and period; a service without numbers says why', () => {
  const usage = {
    providers: [
      { id: 'claude', displayName: 'Claude', state: 'USAGE_STATE_OK', updatedAtMs: NOW, groups: [{ label: 'Plan', windows: [
        { label: '5-hour', usedPercent: 43, resetsAtMs: NOW + HOUR }, { label: 'Weekly', usedPercent: 91, resetsAtMs: NOW + DAY },
      ] }] },
      { id: 'antigravity', displayName: 'Antigravity', state: 'USAGE_STATE_AUTH_REQUIRED', groups: [] },
    ],
  };
  const lines = limitLines(limitsOf(usage, NOW));
  assert.deepEqual(lines.map((l) => [l.id, l.name, l.period, l.used, l.old, l.note]), [
    ['claude', 'Claude', '5 hours', '43% used', false, undefined],
    ['claude', 'Claude', 'This week', '91% used', false, undefined],
    ['antigravity', 'Antigravity', undefined, undefined, undefined, 'Sign in to Antigravity on the PC.'],
  ]);
  assert.equal(new Set(lines.map((l) => l.key)).size, 3);
});

test('a column line is marked old with its numbers, and a window that started again shows a dash', () => {
  const usage = { providers: [{ id: 'claude', state: 'USAGE_STATE_STALE', updatedAtMs: NOW - HOUR, groups: [{ windows: [{ label: '5-hour', usedPercent: 60, resetsAtMs: NOW - MIN }] }] }] };
  const [line] = limitLines(limitsOf(usage, NOW));
  assert.equal(line.old, true);
  assert.equal(line.used, '–');
  assert.equal(line.percent, 0);
});

// ---- looking ahead. Times are local, made with the Date constructor, so the words come out the same in any time zone.
const AT = new Date(2027, 0, 20, 10, 0).getTime();        // a Wednesday, 10:00
const HOURS = (h) => h * HOUR;
const LABEL_OF = { WINDOW_KIND_FIVE_HOUR: '5-hour', WINDOW_KIND_WEEKLY: 'Weekly', WINDOW_KIND_MONTHLY: 'Monthly', WINDOW_KIND_OTHER: 'Other' };
const windowOf = (kind, percent, resetsAtMs, extra = {}) => ({ id: kind, label: LABEL_OF[kind], kind, usedPercent: percent, resetsAtMs, status: 'WINDOW_STATUS_OK', ...extra });
const providerOf = (window, takenMs = AT) => ({ id: 'claude', displayName: 'Claude', state: 'USAGE_STATE_OK', updatedAtMs: takenMs, groups: [{ label: 'Usage', windows: [window] }] });
const rowOf = (window, takenMs = AT, now = AT) => limitsOf(usage([providerOf(window, takenMs)]), now)[0].rows[0];
// a window of `periodMs` in which `elapsedMs` has gone, so its reset is that much later than the period's end
const resetAfter = (periodMs, elapsedMs) => AT + periodMs - elapsedMs;

test('ahead: five hours that last: the period is 5 h, and "Enough until it resets in ..." says so', () => {
  const row = rowOf(windowOf('WINDOW_KIND_FIVE_HOUR', 43, AT + 108 * MIN));
  assert.equal(row.reset, 'Enough until it resets in 1 h 48 min');
  assert.equal(row.ahead.runsOut, false);
  assert.equal(row.ahead.side, null);
});

test('ahead: a limit that runs out before its reset says when, and the reset time comes after it', () => {
  // 5 h period with 2 h gone and 3 h to go: 80% used runs out 30 min from now
  const row = rowOf(windowOf('WINDOW_KIND_FIVE_HOUR', 80, AT + HOURS(3)));
  assert.equal(row.reset, 'Runs out in about 30 min. Resets in 3 h');
  assert.equal(row.ahead.runsOut, true);
});

test('ahead: under an hour the time is in minutes, rounded to ten, at least ten: "Runs out in about 10 min. Resets in 59 min"', () => {
  const row = rowOf(windowOf('WINDOW_KIND_FIVE_HOUR', 97, AT + 59 * MIN));
  assert.equal(row.reset, 'Nearly used up. Runs out in about 10 min. Resets in 59 min', 'at 97 percent "Nearly used up." comes first');
});

test('ahead: under an hour at less than 90 percent: "Runs out in about 40 min. Resets in 59 min"', () => {
  // 5 h period, 241 min gone: 85% used runs out 0.15 / 0.85 of 241 min from now, 42.5 min
  const row = rowOf(windowOf('WINDOW_KIND_FIVE_HOUR', 85, AT + 59 * MIN));
  assert.equal(row.reset, 'Runs out in about 40 min. Resets in 59 min');
});

test('ahead: from 90 percent "Nearly used up." stays in front of the forecast', () => {
  const row = rowOf(windowOf('WINDOW_KIND_FIVE_HOUR', 92, AT + 59 * MIN));
  assert.equal(row.reset, 'Nearly used up. Runs out in about 20 min. Resets in 59 min');
});

test('ahead: later the same day the clock time is said, rounded to ten minutes under a day', () => {
  // weekly period: 16 h 16 min gone and 80% used: 4 h 4 min more, so it runs out at 14:04, said as 14:00
  const elapsed = HOURS(16) + 16 * MIN;
  const resetsAt = resetAfter(7 * DAY, elapsed);
  const row = rowOf(windowOf('WINDOW_KIND_WEEKLY', 80, resetsAt));
  assert.equal(row.reset, `Runs out about 14:00. Resets on ${weekday(resetsAt)}`);
  assert.equal(row.ahead.side, 'runs out 14:00');
});

test('ahead: on another day the weekday comes first, rounded to the hour from a day on', () => {
  // 71% used and 36 h to go: the use runs out at Thursday 22:00 (36 h from 10:00), the reset comes after
  const elapsed = HOURS(36) * 0.71 / 0.29;
  const resetsAt = resetAfter(7 * DAY, elapsed);
  const at = AT + HOURS(36);
  const d = new Date(at);
  const clock = `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  const row = rowOf(windowOf('WINDOW_KIND_WEEKLY', 71, resetsAt));
  assert.equal(row.reset, `Runs out about ${weekday(at)} ${clock}. Resets on ${weekday(resetsAt)}`);
  assert.equal(row.ahead.side, `runs out ${weekday(at)} ${clock}`);
});

test('ahead: a weekly window that lasts says so until its reset', () => {
  const elapsed = HOURS(24);   // a day of the week gone, 10% used: it lasts well past the reset
  const row = rowOf(windowOf('WINDOW_KIND_WEEKLY', 10, resetAfter(7 * DAY, elapsed)));
  assert.equal(row.reset, 'Enough until it resets in 6 days');
});

test('ahead: a monthly window is a month long, the days between its reset and the same day a month before', () => {
  // reset on 1 February: January is 31 days, and 10 days of it are still to come, 40% used: it lasts
  const resetsAt = new Date(2027, 1, 1).getTime();
  const row = rowOf(windowOf('WINDOW_KIND_MONTHLY', 40, resetsAt), AT, AT);
  assert.equal(row.reset, `Enough until it resets in ${Math.floor((resetsAt - AT) / DAY)} days`);
});

test('ahead: a monthly window uses the days of February, which is shorter than March', () => {
  // reset on 1 March: February has 28 days, 19 of them gone. At 80% used the use runs out after 0.25 of those 19 days (4 d 18 h)
  const resetsAt = new Date(2027, 2, 1).getTime();
  const now = new Date(2027, 1, 20).getTime();
  const row = rowOf(windowOf('WINDOW_KIND_MONTHLY', 80, resetsAt), now, now);
  const at = new Date(roundLocal(now + 0.25 * (19 * DAY), HOUR));
  const clock = `${String(at.getHours()).padStart(2, '0')}:${String(at.getMinutes()).padStart(2, '0')}`;
  assert.equal(row.reset, `Runs out about ${weekday(at.getTime())} ${clock}. Resets on ${weekday(resetsAt)}`);
});

test('ahead: the half-hour zones round to their own hour, not to the UTC one', () => {
  const elapsed = HOURS(36) * 0.71 / 0.29;
  const row = rowOf(windowOf('WINDOW_KIND_WEEKLY', 71, resetAfter(7 * DAY, elapsed)));
  const at = new Date(AT + HOURS(36));
  assert.equal(at.getMinutes(), 0, 'the words say the hour the local clock shows');
  assert.match(row.reset, new RegExp(`Runs out about ${weekday(at.getTime())} ${String(at.getHours()).padStart(2, '0')}:00\\.`));
});

test('ahead: no forecast when the numbers are out of date: the reset time stands', () => {
  const window = windowOf('WINDOW_KIND_FIVE_HOUR', 80, AT + HOURS(3));
  const row = rowOf(window, AT - 20 * MIN, AT);
  assert.equal(row.reset, 'Resets in 3 h');
  assert.equal(row.ahead, null);
});

test('ahead: no forecast before 5 percent of the period is gone', () => {
  const row = rowOf(windowOf('WINDOW_KIND_FIVE_HOUR', 80, AT + HOURS(4) + 48 * MIN));   // 12 min gone: 4 %
  assert.equal(row.reset, 'Resets in 4 h 48 min');
  assert.equal(row.ahead, null);
});

test('ahead: no forecast below 1 percent used', () => {
  const row = rowOf(windowOf('WINDOW_KIND_FIVE_HOUR', 0.5, AT + HOURS(3)));
  assert.equal(row.reset, 'Resets in 3 h');
  assert.equal(row.ahead, null);
});

test('ahead: no forecast at the limit, with no reset time, or for a kind with no period', () => {
  const atLimit = rowOf(windowOf('WINDOW_KIND_FIVE_HOUR', 100, AT + HOURS(3), { status: 'WINDOW_STATUS_LIMIT_REACHED' }));
  assert.equal(atLimit.reset, 'Used up. Resets in 3 h');
  assert.equal(atLimit.ahead, null);
  assert.equal(rowOf(windowOf('WINDOW_KIND_FIVE_HOUR', 80, 0)).ahead, null, 'no reset time');
  const other = rowOf(windowOf('WINDOW_KIND_OTHER', 80, AT + HOURS(3)));
  assert.equal(other.ahead, null, 'a kind with no period');
  assert.equal(other.reset, 'Resets in 3 h');
});

test('ahead: the tablet column adds "runs out" only to a limit that runs out', () => {
  const runs = { ...providerOf(windowOf('WINDOW_KIND_FIVE_HOUR', 80, AT + HOURS(3))), id: 'claude', name: 'Claude' };
  const lasts = { ...providerOf(windowOf('WINDOW_KIND_WEEKLY', 10, resetAfter(7 * DAY, HOURS(24)))), id: 'opencode', displayName: 'OpenCode' };
  const lines = limitLines(limitsOf(usage([runs, lasts]), AT));
  assert.equal(lines[0].ahead, '5 hours, runs out in about 30 min', 'the period, then what runs out');
  assert.equal(lines[1].ahead, null);
  assert.equal(lines[1].used, '10% used', 'the others keep their use');
});

test('ahead: lines do not change for a limit that is not forecast', () => {
  const lines = limitLines(limitsOf(usage([providerOf(windowOf('WINDOW_KIND_FIVE_HOUR', 43, AT + 108 * MIN))]), AT));
  assert.equal(lines[0].ahead, null);
});
