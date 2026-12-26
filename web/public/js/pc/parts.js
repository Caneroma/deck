// What draws the PC's readings and a limit's meter: the PC page (pc.js) and the tablet Deck's side column
// (deck/side.js) both show them. The rules are in model.js.
import { h, setText } from '../look/core.js';
import { gauge } from '../deck/model.js';
import { statsOf } from './model.js';

const SVG = 'http://www.w3.org/2000/svg';
const GRAPH_KEY = { Processor: 'cpu', Graphics: 'gpu' };

// one reading, made once: Processor and Graphics have a graph, Memory and Disk a meter. The PC page shows the watts
// at the right of a graph's name (`watts`); the tablet's side column does not.
function makeReading(label, graph, watts) {
  const big = h('b', { class: 'big num' }), small = h('span', { class: 'sl' });
  const wattsEl = watts ? h('span', { class: 'w' }) : null;
  let meter = null, poly = null, tail;
  if (graph) {
    const svg = document.createElementNS(SVG, 'svg');
    svg.setAttribute('viewBox', '0 0 100 100');
    svg.setAttribute('preserveAspectRatio', 'none');
    svg.setAttribute('aria-hidden', 'true');
    poly = document.createElementNS(SVG, 'polyline');
    for (const [k, v] of [['fill', 'none'], ['stroke', '#52CDEB'], ['stroke-width', '2'], ['stroke-linejoin', 'round'], ['vector-effect', 'non-scaling-stroke']]) poly.setAttribute(k, v);
    svg.append(poly);
    tail = h('div', { class: 'spark' }, svg);
  } else {
    meter = h('div', { class: 'meter' }, h('i'));
    tail = meter;
  }
  const name = wattsEl ? h('div', { class: 'sthead' }, h('span', { class: 'sl' }, label), wattsEl) : h('span', { class: 'sl' }, label);
  const el = h('div', { class: 'well stat', hidden: true }, name, h('p', {}, big, small), tail);
  return { el, big, small, meter, poly, watts: wattsEl };
}

// one line per graph point: the last 60 loads, left to right; a gap where the PC sent none
function pointsOf(values) {
  const n = values.length;
  return values
    .map((v, i) => (v === null ? null : `${(i * 100 / Math.max(1, n - 1)).toFixed(1)},${(100 - v).toFixed(1)}`))
    .filter((p) => p !== null)
    .join(' ');
}

/** The four readings, two by two. Graphics is hidden while the PC gives neither its load nor a temperature for it.
 *  `watts` puts the watts of Processor and Graphics beside their names (the PC page). paint(kept) fills them from the
 *  last news (deck/kept.js). */
export function createReadings({ watts = false } = {}) {
  const readings = new Map(['Processor', 'Graphics', 'Memory', 'Disk'].map((label) => [label, makeReading(label, label in GRAPH_KEY, watts && label in GRAPH_KEY)]));
  const el = h('div', { class: 'grid2' }, [...readings.values()].map((r) => r.el));
  function paint(kept) {
    const list = statsOf(kept.system), shown = new Set(list.map((s) => s.label));
    for (const [label, r] of readings) r.el.hidden = !shown.has(label);
    for (const s of list) {
      const r = readings.get(s.label);
      setText(r.big, s.big);
      setText(r.small, s.small && ` ${s.small}`);   // the gap is a real space, read aloud too
      if (r.watts) {
        setText(r.watts, s.watts ?? '');
        r.watts.classList.toggle('soft', s.wattsSoft === true);
      }
      if (r.meter) {
        const pct = s.percent ?? 0;
        r.meter.style.setProperty('--v', pct / 100);
        r.meter.classList.toggle('warn', gauge(pct, false) === 'warn');
      }
      if (r.poly) r.poly.setAttribute('points', pointsOf(kept.graph?.[GRAPH_KEY[s.label]] ?? []));
    }
  }
  return { el, paint };
}

/** One AI limit's meter: red from 90. Numbers out of date are grey, so they get no warning colour. */
export function paintLimit(meter, percent, old) {
  meter.style.setProperty('--v', percent / 100);
  meter.classList.toggle('bad', !old && gauge(percent, true) === 'bad');
}
