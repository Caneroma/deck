// The PC page's power: the watts beside the readings, and the Battery box of a PC with a battery of its own.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { statsOf, batteryOf } from '../../public/js/pc/model.js';

const GiB = 1024 ** 3;
const DISCHARGING = 'BATTERY_STATE_DISCHARGING', CHARGING = 'BATTERY_STATE_CHARGING';
const system = (extra = {}) => ({
  cpuUsagePercent: 42.2,
  gpuUsagePercent: 68,
  memoryUsedBytes: 17.3 * GiB,
  memoryTotalBytes: 32 * GiB,
  sensors: [
    { label: 'CPU Package', group: 'CPU', kind: 'SENSOR_KIND_TEMPERATURE_C', value: 55.4 },
    { label: 'GPU Core', group: 'GPU', kind: 'SENSOR_KIND_TEMPERATURE_C', value: 64 },
  ],
  disks: [{ mount: 'C:', totalBytes: 2.8e12, usedBytes: 1.6e12 }],
  ...extra,
});
const byLabel = (list) => Object.fromEntries(list.map((s) => [s.label, s]));
const battery = (extra = {}) => system({ power: { processorWatts: 14, battery: { percent: 62, state: DISCHARGING, watts: 18, secondsLeft: 4800, healthPercent: 88 }, ...extra } });

test('the processor shows its watts: whole from ten, one decimal below', () => {
  assert.equal(byLabel(statsOf(system({ power: { processorWatts: 14.4 } }))).Processor.watts, '14 W');
  assert.equal(byLabel(statsOf(system({ power: { processorWatts: 9.46 } }))).Processor.watts, '9.5 W');
  assert.equal(byLabel(statsOf(system({ power: { processorWatts: 9.96 } }))).Processor.watts, '10 W');
  assert.equal(byLabel(statsOf(system({ power: { processorWatts: 47.6 } }))).Processor.watts, '48 W');
});

test('a watt figure the PC cannot give is left out, never 0 W', () => {
  assert.equal(byLabel(statsOf(system())).Processor.watts, '');
  assert.equal(byLabel(statsOf(system({ power: { processorWatts: 0.02 } }))).Processor.watts, '');
  assert.equal(byLabel(statsOf(system({ power: { processorWatts: NaN } }))).Processor.watts, '');
});

test('a graphics card of its own shows its watts; with none the reading has no watts', () => {
  assert.equal(byLabel(statsOf(system({ power: { graphicsWatts: 62 } }))).Graphics.watts, '62 W');
  assert.equal(byLabel(statsOf(system())).Graphics.watts, '');
  assert.equal(byLabel(statsOf(system())).Graphics.wattsSoft, false);
});

test('a sleeping graphics card says Asleep, soft, shows 0% and no temperature', () => {
  const g = byLabel(statsOf(system({ gpuUsagePercent: 38, power: { graphicsAsleep: true } }))).Graphics;
  assert.equal(g.big, '0%');
  assert.equal(g.small, '');
  assert.equal(g.percent, 0);
  assert.equal(g.watts, 'Asleep');
  assert.equal(g.wattsSoft, true);
});

test('a sleeping card is shown even when the PC sent no load for it', () => {
  const list = statsOf(system({ gpuUsagePercent: undefined, sensors: [], power: { graphicsAsleep: true } }));
  assert.deepEqual(list.map((s) => s.label), ['Processor', 'Graphics', 'Memory', 'Disk']);
});

test('an older PC that sends no power shows no watts and no battery', () => {
  const stats = byLabel(statsOf(system()));
  assert.equal(stats.Processor.watts, '');
  assert.equal(batteryOf(system()), null);
});

test('a desktop has no battery box, whatever else it reports', () => {
  assert.equal(batteryOf(system({ power: { processorWatts: 48, graphicsWatts: 145 } })), null);
});

test('a laptop on battery: percent, the whole laptop uses, time left and health', () => {
  const b = batteryOf(battery());
  assert.equal(b.percent, 62);
  assert.equal(b.words, 'The whole laptop uses 18 W');
  assert.equal(b.left, 'about 1 h 20 min left');
  assert.equal(b.health, 'Holds 88% of what it did when new');
  assert.equal(b.low, false);
});

test('on battery without watts the words are On battery, and no time left without a time', () => {
  const b = batteryOf(battery({ battery: { percent: 62, state: DISCHARGING } }));
  assert.equal(b.words, 'On battery');
  assert.equal(b.left, '');
  assert.equal(b.health, '');
});

test('time left goes in steps of five minutes from ten minutes on', () => {
  const left = (secondsLeft) => batteryOf(battery({ battery: { percent: 50, state: DISCHARGING, secondsLeft } })).left;
  assert.equal(left(1200), 'about 20 min left');
  assert.equal(left(1000), 'about 15 min left');
  assert.equal(left(600), 'about 10 min left');
  assert.equal(left(780), 'about 15 min left');
  assert.equal(left(7200), 'about 2 h left');
});

test('under ten minutes the exact minute is said: 3 minutes is not 10', () => {
  const left = (secondsLeft) => batteryOf(battery({ battery: { percent: 50, state: DISCHARGING, secondsLeft } })).left;
  assert.equal(left(420), 'about 7 min left');
  assert.equal(left(180), 'about 3 min left');
  assert.equal(left(60), 'about 1 min left');
  assert.equal(left(59), 'less than a minute left');
  assert.equal(left(30), 'less than a minute left');
});

test('charging says so with its watts, or alone without them', () => {
  const with8 = batteryOf(battery({ battery: { percent: 99, state: CHARGING, watts: 8 } }));
  assert.equal(with8.words, 'Charging, 8 W');
  assert.equal(with8.left, '');
  assert.equal(batteryOf(battery({ battery: { percent: 99, state: CHARGING } })).words, 'Charging');
});

test('full and plugged in (idle) are said in plain words', () => {
  assert.equal(batteryOf(battery({ battery: { percent: 100, state: 'BATTERY_STATE_FULL' } })).words, 'Full');
  assert.equal(batteryOf(battery({ battery: { percent: 100, state: 'BATTERY_STATE_IDLE' } })).words, 'Plugged in');
});

test('at 15 percent or less while discharging it is low, and says nearly empty with the time', () => {
  const low = batteryOf(battery({ battery: { percent: 15, state: DISCHARGING, secondsLeft: 300 } }));
  assert.equal(low.low, true);
  assert.equal(low.left, 'Nearly empty, about 5 min left');
  assert.equal(batteryOf(battery({ battery: { percent: 16, state: DISCHARGING, secondsLeft: 300 } })).low, false);
  assert.equal(batteryOf(battery({ battery: { percent: 10, state: DISCHARGING } })).left, 'Nearly empty');
  assert.equal(batteryOf(battery({ battery: { percent: 10, state: CHARGING } })).low, false);
});

test('health is shown only below 95 percent', () => {
  const health = (healthPercent) => batteryOf(battery({ battery: { percent: 50, state: CHARGING, healthPercent } })).health;
  assert.equal(health(95), '');
  assert.equal(health(96), '');
  assert.equal(health(94.4), 'Holds 94% of what it did when new');
  assert.equal(health(undefined), '');
});
