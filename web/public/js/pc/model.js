// The PC page as data: the readings, the AI limits and the power buttons, from the PC's last news. Pure, no DOM.
// The rules are tested in web/test/pc/model.test.js. Thresholds and words are set here.
import { classifySensor, classifyVolumes, primaryTemperatureIndex } from '../pages/system-model.js';
import { clampPercent, providerName, sortProviders, windowName } from '../pages/usage-format.js';
import { powerSectionState } from '../pages/system-power.js';

const GIB = 1024 ** 3, GB = 1e9, TB = 1e12;
const DASH = '–';   // an en dash: nothing known yet
const MIN = 60_000, HOUR = 3_600_000, DAY = 86_400_000;
const OLD_MS = 10 * MIN;   // numbers this old, or older, are shown as out of date

// The power buttons the PC can do, in a fixed order. Lock asks nothing first (`ask` is null); the others ask.
export const POWER = Object.freeze([
  Object.freeze({ action: 'POWER_ACTION_LOCK', name: 'Lock', icon: 'lock-simple', color: 'slate', ask: null }),
  Object.freeze({ action: 'POWER_ACTION_SUSPEND', name: 'Sleep', icon: 'moon', color: 'violet', ask: 'Put the PC to sleep?' }),
  Object.freeze({ action: 'POWER_ACTION_RESTART', name: 'Restart', icon: 'arrow-clockwise', color: 'amber', ask: 'Restart the PC?' }),
  Object.freeze({ action: 'POWER_ACTION_POWER_OFF', name: 'Turn off', icon: 'power', color: 'coral', ask: 'Turn the PC off?' }),
]);

// the PC's window labels in plain words, on the phone only. In a group the words go small: "Gemini Models, this week".
// Any other label stays as the PC sends it.
const PLAIN = Object.freeze({ '5-hour': ['5 hours', '5 hours'], Weekly: ['This week', 'this week'], Monthly: ['This month', 'this month'] });
function plainName(window, inGroup) {
  const label = windowName(window);
  const words = PLAIN[label];
  return words ? words[inGroup ? 1 : 0] : label;
}

// The services that have a colour of their own (CSS data-ai, in look.css). Any other service is 'other' and keeps the cyan.
const AI_SERVICES = new Set(['claude', 'opencode', 'antigravity']);
export function aiService(id) {
  return AI_SERVICES.has(id) ? id : 'other';
}

// one decimal, and a trailing .0 dropped: 17.3, 32
const oneDecimal = (x) => x.toFixed(1).replace(/\.0$/, '');
// whole numbers once they get long, so that a real PC's figures stay on one line
const wholeFrom = (x, from) => (x >= from ? String(Math.round(x)) : oneDecimal(x));
const finite = (x) => Number.isFinite(x);
const dash = (label) => ({ label, big: DASH, small: '', percent: null, graph: false });
// watts: whole from ten on, one decimal below ("14 W", "9.5 W", "8 W"). Nothing when the PC gives no figure, or one that rounds to 0.
function wattsText(x) {
  if (!finite(x)) return '';
  const tenths = Math.round(x * 10) / 10;
  if (tenths <= 0) return '';
  return tenths < 10 ? `${oneDecimal(tenths)} W` : `${Math.round(x)} W`;
}

/** The four readings in the PC page's order. Before any news all four show a dash. Graphics is left out when the PC
 *  reports neither its load nor a temperature for it. Processor and Graphics have a graph; Memory and Disk a meter. */
export function statsOf(system) {
  if (!system) return [dash('Processor'), dash('Graphics'), dash('Memory'), dash('Disk')];
  const sensors = Array.isArray(system.sensors) ? system.sensors : [];
  const sections = sensors.map(classifySensor);
  const degrees = (section) => {
    const at = primaryTemperatureIndex(section, sensors, sections);
    return at === null || at === undefined ? null : Math.round(sensors[at].value);
  };
  const power = system.power ?? {};
  const out = [];

  const cpuTemp = degrees('CPU');
  const cpu = finite(system.cpuUsagePercent) ? Math.round(clampPercent(system.cpuUsagePercent)) : null;
  out.push({ label: 'Processor', big: cpu === null ? DASH : `${cpu}%`, small: cpuTemp === null ? '' : `${cpuTemp} °C`, percent: cpu, graph: true, watts: wattsText(power.processorWatts), wattsSoft: false });

  // a sleeping card is shown as 0% and Asleep, with no temperature: the driver is not asked while it sleeps
  if (power.graphicsAsleep === true) {
    out.push({ label: 'Graphics', big: '0%', small: '', percent: 0, graph: true, watts: 'Asleep', wattsSoft: true });
  } else {
    const gpuTemp = degrees('GPU');
    if (finite(system.gpuUsagePercent)) {
      const gpu = Math.round(clampPercent(system.gpuUsagePercent));
      out.push({ label: 'Graphics', big: `${gpu}%`, small: gpuTemp === null ? '' : `${gpuTemp} °C`, percent: gpu, graph: true, watts: wattsText(power.graphicsWatts), wattsSoft: false });
    } else if (gpuTemp !== null) {
      out.push({ label: 'Graphics', big: `${gpuTemp} °C`, small: '', percent: clampPercent(gpuTemp), graph: true, watts: wattsText(power.graphicsWatts), wattsSoft: false });
    }
  }

  const used = system.memoryUsedBytes, total = system.memoryTotalBytes;
  if (finite(used) && total > 0) {
    out.push({ label: 'Memory', big: wholeFrom(used / GIB, 100), small: `of ${wholeFrom(total / GIB, 10)} GB`, percent: clampPercent((used / total) * 100), graph: false });
  } else {
    out.push(dash('Memory'));
  }

  // the disk that holds C: or /, else the largest; powers of 1000, and TB from a terabyte
  const volumes = classifyVolumes(Array.isArray(system.disks) ? system.disks : []).primary;
  const at = volumes.find(({ volume }) => volume.value.mount === '/' || /^c:/i.test(String(volume.value.mount))) ?? volumes[0];
  if (at) {
    const { usedBytes, totalBytes } = at.volume.value;
    const tb = totalBytes >= TB, unit = tb ? TB : GB;
    const fmt = (x, from) => (tb ? wholeFrom(x / unit, from) : String(Math.round(x / unit)));
    out.push({ label: 'Disk', big: fmt(usedBytes, 100), small: `of ${fmt(totalBytes, 10)} ${tb ? 'TB' : 'GB'}`, percent: clampPercent((usedBytes / totalBytes) * 100), graph: false });
  } else {
    out.push(dash('Disk'));
  }
  return out;
}

// "about 20 min left", "about 1 h 20 min left": steps of five minutes from ten minutes on, the exact minute below ten,
// "less than a minute left" under one
function leftText(seconds) {
  if (seconds < 60) return 'less than a minute left';
  const exact = Math.round(seconds / 60);
  if (exact < 10) return `about ${exact} min left`;
  const minutes = Math.round(exact / 5) * 5;
  if (minutes < 60) return `about ${minutes} min left`;
  const h = Math.floor(minutes / 60), m = minutes % 60;
  return m ? `about ${h} h ${m} min left` : `about ${h} h left`;
}

/** The Battery box of a PC with a battery of its own, or null: a desktop has none, and nothing about one is said.
 *  { percent, words, left, low, health }. `words` says what the battery does; `left` the time until it is empty while
 *  it is used up ("Nearly empty, about 10 min left" from 15 percent); `low` is true then, for the red meter; `health` is
 *  "Holds 70% of what it did when new", empty when the PC gave none or it holds 95 percent or more. */
export function batteryOf(system) {
  const b = system?.power?.battery;
  if (!b) return null;
  const percent = clampPercent(Number(b.percent));
  const watts = wattsText(Number(b.watts));
  const discharging = b.state === 'BATTERY_STATE_DISCHARGING';
  const words = {
    BATTERY_STATE_DISCHARGING: watts ? `The whole laptop uses ${watts}` : 'On battery',
    BATTERY_STATE_CHARGING: watts ? `Charging, ${watts}` : 'Charging',
    BATTERY_STATE_FULL: 'Full',
    BATTERY_STATE_IDLE: 'Plugged in',
  }[b.state] ?? '';
  const seconds = Number(b.secondsLeft);
  const timed = discharging && finite(seconds) && seconds > 0 ? leftText(seconds) : '';
  const low = discharging && percent <= 15;
  const left = low ? (timed ? `Nearly empty, ${timed}` : 'Nearly empty') : timed;
  const health = finite(Number(b.healthPercent)) && b.healthPercent > 0 && b.healthPercent < 95
    ? `Holds ${Math.round(b.healthPercent)}% of what it did when new` : '';
  return { percent, words, left, low, health };
}

/** How long ago a provider's numbers were taken, when that is OLD_MS or more; null while they are newer or the PC gave no time. */
export function ageOf(provider, pcNow) {
  const taken = provider?.updatedAtMs ?? 0;
  if (!(taken > 0)) return null;
  const age = pcNow - taken;
  return age >= OLD_MS ? age : null;
}

// "From 12 minutes ago", "From 2 hours ago", "From 3 days ago": the words for numbers that are out of date.
export function agoText(ms) {
  const minutes = Math.floor(ms / MIN);
  if (minutes < 60) return `From ${minutes} ${minutes === 1 ? 'minute' : 'minutes'} ago`;
  const hours = Math.floor(ms / HOUR);
  if (hours < 24) return `From ${hours} ${hours === 1 ? 'hour' : 'hours'} ago`;
  const days = Math.floor(ms / DAY);
  return `From ${days} ${days === 1 ? 'day' : 'days'} ago`;
}

/** A window whose reset time came after its numbers were taken and has passed: it has started again, so its numbers say nothing. */
export function startedAgain(window, provider, pcNow) {
  const reset = window?.resetsAtMs ?? 0;
  return reset > 0 && reset <= pcNow && reset > (provider?.updatedAtMs ?? 0);
}

/** How far off a time is, in words, the one set for the tile, the side column and the PC page: "48 min", "1 h 48 min",
 *  "2 h", "2 days", "1 day", and "now" under a minute. */
export function untilText(diff) {
  if (diff < MIN) return 'now';
  if (diff < HOUR) return `${Math.floor(diff / MIN)} min`;
  if (diff < DAY) {
    const h = Math.floor(diff / HOUR), m = Math.floor((diff % HOUR) / MIN);
    return m ? `${h} h ${m} min` : `${h} h`;
  }
  const d = Math.floor(diff / DAY);
  return `${d} ${d === 1 ? 'day' : 'days'}`;
}

/** untilText for a narrow phone: "1 h 48" (the word min goes after the hours); the rest as untilText. */
export function untilShortText(diff) {
  const text = untilText(diff);
  return diff >= HOUR && diff < DAY ? text.replace(/ min$/, '') : text;
}

/** The milliseconds until the PC's clock next shows a new minute: the tile and the rows step once a minute. */
export function untilNextMinute(pcNow) {
  return MIN - (pcNow % MIN);
}

// "in 1 h 48 min", "in 2 days", "in 59 min": how far off a time is, in words (from one minute on)
function inWords(diff) {
  return diff < MIN ? 'in 0 min' : `in ${untilText(diff)}`;
}

// "Resets in 1 h 48 min", "Resets in 2 days", "Resets in 59 min", "Resets now". Nothing when the PC gave no time.
export function resetTime(resetsAtMs, now) {
  if (!(resetsAtMs > 0)) return '';
  const diff = resetsAtMs - now;
  if (diff < MIN) return 'Resets now';
  return `Resets ${inWords(diff)}`;
}

// ---- looking ahead: when a window's numbers say it runs out, or that they last until its reset

const WEEKDAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const TEN_MIN = 10 * MIN;
const FORECAST_MIN_ELAPSED = 0.05;   // less of the period gone than this: no forecast
const FORECAST_MIN_USED = 1;         // less used than this (percent): no forecast
const FORECAST_MARGIN = 0.02;        // runs out this much of a period or less before the reset: it still lasts

// The length of the period a window counts in, from its kind; 0 when no forecast is made for the kind. A month is the days
// between the reset and the same day one month earlier (the last day of a shorter month).
function periodMs(window) {
  if (window.kind === 'WINDOW_KIND_FIVE_HOUR') return 5 * HOUR;
  if (window.kind === 'WINDOW_KIND_WEEKLY') return 7 * DAY;
  if (window.kind === 'WINDOW_KIND_MONTHLY') {
    const end = new Date(window.resetsAtMs);
    const y = end.getFullYear(), m = end.getMonth();
    const lastDayBefore = new Date(y, m, 0).getDate();
    const start = new Date(y, m - 1, Math.min(end.getDate(), lastDayBefore), end.getHours(), end.getMinutes(), end.getSeconds(), end.getMilliseconds());
    return window.resetsAtMs - start.getTime();
  }
  return 0;
}

// a clock time "16:05", as the words say it (24 hours, whatever the device says)
const clockOf = (d) => `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;

// `ms` rounded to a step of the local clock (ten minutes or an hour), so that a zone with a half-hour offset rounds to its own :00
export function roundLocal(ms, step) {
  const offset = -new Date(ms).getTimezoneOffset() * MIN;   // the zone's offset at that moment
  return Math.round((ms + offset) / step) * step - offset;
}

// The words for the time it runs out, as `text` (the line) and `side` (the tablet's line, without "about" in front).
function runsOutWords(at, resetsAt, pcNow) {
  const until = at - pcNow;
  const resetPart = resetsAt - pcNow < DAY ? resetTime(resetsAt, pcNow) : `Resets on ${WEEKDAYS[new Date(resetsAt).getDay()]}`;
  if (until < HOUR) {
    const minutes = Math.max(10, Math.round(until / TEN_MIN) * 10);
    return { runsOut: true, text: `Runs out in about ${minutes} min. ${resetPart}`, side: `runs out in about ${minutes} min` };
  }
  // the time is rounded to ten minutes under a day, and to the hour above
  const step = until < DAY ? TEN_MIN : HOUR;
  const when = new Date(roundLocal(at, step));
  const clock = clockOf(when);
  const today = when.toDateString() === new Date(pcNow).toDateString();
  const said = today ? clock : `${WEEKDAYS[when.getDay()]} ${clock}`;
  return { runsOut: true, text: `Runs out about ${said}. ${resetPart}`, side: `runs out ${said}` };
}

/** What a window's numbers say ahead, or null when they say nothing: { runsOut, text, side }. Nothing when the numbers are out
 *  of date or the period started again, when less than 5 percent of the period is gone or less than 1 percent is used, at the
 *  limit, with no reset time, or for a kind with no period. The time they were taken counts for how far the period has run. */
export function forecastOf(window, provider, percent, pcNow) {
  const resetsAt = Number(window?.resetsAtMs ?? 0), taken = Number(provider?.updatedAtMs ?? 0);
  if (!(resetsAt > 0) || !(taken > 0)) return null;
  if (window.status === 'WINDOW_STATUS_LIMIT_REACHED' || percent >= 100 || percent < FORECAST_MIN_USED) return null;
  if (ageOf(provider, pcNow) !== null || startedAgain(window, provider, pcNow)) return null;
  if (resetsAt - pcNow < MIN) return null;   // it resets now
  const length = periodMs(window);
  if (!(length > 0)) return null;
  const elapsedMs = Math.min(length, Math.max(0, length - (resetsAt - taken)));
  if (elapsedMs / length < FORECAST_MIN_ELAPSED) return null;
  const used = percent / 100;
  // the pace of the use so far, carried on from the time the numbers were taken
  const runsOutAt = Math.max(pcNow, taken + ((1 - used) * elapsedMs) / used);
  if (runsOutAt >= resetsAt - FORECAST_MARGIN * length) return { runsOut: false, text: `Enough until it resets ${inWords(resetsAt - pcNow)}`, side: null };
  return runsOutWords(runsOutAt, resetsAt, pcNow);
}

// The reset line of one window. From 90 percent it says so first; at the limit, used up. A forecast takes the place of the
// plain reset time.
function resetLine(window, percent, pcNow, forecast) {
  const limit = window.status === 'WINDOW_STATUS_LIMIT_REACHED' || percent >= 100;
  const word = limit ? 'Used up.' : percent >= 90 ? 'Nearly used up.' : '';
  const time = forecast ? forecast.text : resetTime(window.resetsAtMs, pcNow);
  if (!time) return word;
  return word ? `${word} ${time}` : time;
}

// Why a provider has no numbers, in plain words (never the PC's own text).
function noteFor(state, name) {
  if (state === 'USAGE_STATE_AUTH_REQUIRED') return `Sign in to ${name} on the PC.`;
  if (state === 'USAGE_STATE_UNAVAILABLE') return 'Not set up on the PC.';
  return 'No numbers right now. The PC tries again by itself.';
}

/** One entry per provider, in sortProviders order: { id, name, rows, note, ago }. A row is one window:
 *  { key, name, percent, used, reset, started }. With more than one group the row is named `<group>, <window>`.
 *  `ago` is the words for numbers that are out of date ("From 12 minutes ago"), else null. `pcNow` is the PC's clock
 *  now (the store's pcClockOffsetMs added to this phone's clock). */
export function limitsOf(usage, pcNow) {
  const providers = Array.isArray(usage?.providers) ? usage.providers : [];
  return sortProviders(providers).map((provider) => {
    const name = providerName(provider);
    const groups = (provider.groups ?? []).filter((group) => (group.windows ?? []).length > 0);
    const rows = [];
    groups.forEach((group, g) => {
      const label = String(group.label ?? '').trim();
      group.windows.forEach((window, w) => {
        const started = startedAgain(window, provider, pcNow);
        const percent = started ? 0 : clampPercent(window.usedPercent);
        const ahead = started ? null : forecastOf(window, provider, percent, pcNow);
        const reset = Number(window.resetsAtMs ?? 0);
        const grouped = groups.length > 1 && label;
        rows.push({
          key: `g${g}w${w}`,
          name: grouped ? `${label}, ${plainName(window, true)}` : plainName(window, false),
          group: grouped ? label : '',
          period: plainName(window, false),
          percent,
          used: started ? DASH : `${Math.round(percent)}% used`,
          reset: started ? 'Has started again since' : resetLine(window, percent, pcNow, ahead),
          // the time until the reset, counted on the PC's clock: "1 h 48 min" and, on a narrow phone, "1 h 48"; none when unknown
          until: !started && reset > 0 ? untilText(reset - pcNow) : '',
          untilShort: !started && reset > 0 ? untilShortText(reset - pcNow) : '',
          started,
          ahead,   // null, or { runsOut, text, side }: a limit that runs out is shown in the light colour
        });
      });
    });
    const age = rows.length ? ageOf(provider, pcNow) : null;
    return { id: provider.id, name, rows, note: rows.length ? null : noteFor(provider.state, name), ago: age === null ? null : agoText(age) };
  });
}

/** The words of one tablet line, from limitLines: the period, and at the right "resets in 1 h 48 min", or "runs out Friday
 *  16:00" when the numbers say it runs out first; nothing for numbers that are out of date, or with no reset time. */
export function limitRowWords(line) {
  const time = line.old ? '' : line.runs || (line.until ? `resets in ${line.until}` : '');
  return { period: line.period, time };
}

/** The tablet's side column says the limits shortly, from limitsOf: one line per window with the service, its use and its
 *  period, `old` when its numbers are out of date; a service without numbers has one line with its note. Only a window that
 *  runs out says more: `ahead` is "This week, runs out Friday 16:00" then, else null. */
export function limitLines(list) {
  return list.flatMap((p) => (p.rows.length
    ? p.rows.map((r) => ({
      key: `${p.id} ${r.key}`, id: p.id, name: p.name, period: r.name, plain: r.period, group: r.group, used: r.used, percent: r.percent, old: p.ago !== null,
      until: r.until, untilShort: r.untilShort, runs: r.ahead?.runsOut ? r.ahead.side : '',
      ahead: r.ahead?.runsOut ? `${r.name}, ${r.ahead.side}` : null,
    }))
    : [{ key: p.id, id: p.id, name: p.name, note: p.note }]));
}

/** The power buttons the PC lets this device use: none without the power scope. */
export function powerOf(state) {
  return powerSectionState(state).granted ? POWER.map((p) => ({ ...p })) : [];
}

// A PC that sleeps, restarts or turns off can be gone before its answer arrives: these mean no answer came, not a refusal.
const NO_ANSWER = new Set(['LOST', 'TIMEOUT', 'NOT_CONNECTED']);

/** How a power request ended, from the store's answer: 'sent', 'failed' (the PC refused), or 'quiet' (nothing to say). */
export function powerOutcome(result) {
  if (result.ok) return 'sent';
  return NO_ANSWER.has(result.code) ? 'quiet' : 'failed';
}
