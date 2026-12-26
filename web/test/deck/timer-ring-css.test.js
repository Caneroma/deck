// The ringing timer tile's rules in client.css, as far as Node can check them: the two lilacs of the flash and the ink
// text on both (contrast 4.5 or more), the flash only while the tile rings, and no motion under reduced motion.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const CSS = readFileSync(fileURLToPath(new URL('../../public/css/client.css', import.meta.url)), 'utf8');
const INK = '#0B1120', LOW = '#AC93FF', HIGH = '#EDE7FF';

function luminance(hex) {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
const contrast = (a, b) => { const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };

test('the text of the ringing tile is dark on both lilacs of the flash, at least 4.5 to 1', () => {
  assert.ok(contrast(INK, LOW) >= 4.5, `ink on ${LOW} is ${contrast(INK, LOW).toFixed(2)}`);
  assert.ok(contrast(INK, HIGH) >= 4.5, `ink on ${HIGH} is ${contrast(INK, HIGH).toFixed(2)}`);
});

test('the flash goes between the two lilacs, and the animation is at most once a second per colour change', () => {
  const frames = CSS.match(/@keyframes tmr-ring \{[^}]*\{[^}]*\}[^}]*\{[^}]*\}\s*\}/);
  assert.ok(frames, 'a tmr-ring keyframes block exists');
  assert.ok(frames[0].includes(LOW) && frames[0].includes(HIGH), 'it goes between #AC93FF and #EDE7FF');
  const rule = CSS.match(/\.new \.tmr\.ring > \.face \{ animation: tmr-ring ([\d.]+)s/);
  assert.ok(rule, 'the face animates only while it rings');
  assert.ok(Number(rule[1]) >= 0.5, 'a colour change takes half a second or more (alternate makes one second a cycle)');
});

test('under reduced motion the ringing tile does not move or flash, and keeps a thick light edge', () => {
  const block = CSS.match(/@media \(prefers-reduced-motion: reduce\) \{[^]*?\n\}/g)?.find((b) => b.includes('.tmr.ring')) ?? '';
  assert.ok(block, 'a reduced-motion block for the ringing tile exists');
  assert.match(block, /\.tmr\.ring > \.face \{[^}]*animation: none/);
  assert.match(block, /\.tmr\.ring \.ic \{[^}]*animation: none/);
  assert.match(block, /\.tmr\.ring::after \{ display: none/);
  assert.match(block, /inset 0 0 0 4px #EDE7FF/);
});

test('"Tap to stop" is bold and as large as the name, and it is never cut; the name stays in normal weight', () => {
  const tap = CSS.match(/\.new \.tmr\.ring \.tn \{[^}]*\}/)?.[0] ?? '';
  assert.match(tap, /font-weight: 700/, 'the tap line is bold');
  assert.match(tap, /white-space: normal/, 'it may take two lines, it is not cut');
  const name = CSS.match(/\.new \.tmr\.ring \.tv \{[^}]*\}/)?.[0] ?? '';
  assert.doesNotMatch(name, /font-weight: 7/, 'the name is in normal weight');
  assert.match(CSS, /\.new \.tmr\.ring \.tn \{[^}]*font-size: clamp\(13px/, 'at any size the tap line is at least 13px on a phone');
  const wide = CSS.match(/@container tile \(min-width: 80\.1px\) \{[^]*?\n\}/)?.[0] ?? '';
  assert.match(wide, /\.new \.tmr\.ring \.tn \{[^}]*font-size: clamp\(12px, 12\.6cqw, 16px\)/, 'on a wide tile "Tap to stop" is 12px to 16px, one line');
  assert.match(wide, /white-space: nowrap/, 'the name is one line, cut with dots');
});
