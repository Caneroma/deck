// Three fingers on the touchpad: the gesture they make, as rules pure of the DOM (tested in test/touch/three.test.js).
// Three fingers that land within 150 ms of each other begin a gesture. The middle of the three decides the way: up, down,
// left or right once it is 48 px away (the larger direction wins); back inside 32 px disarms it. When the first finger
// lifts, the gesture acts once: its direction if it is armed, a tap if the fingers lifted within 250 ms and the middle moved
// at most 12 px, and nothing otherwise. A cancelled finger acts on nothing.

export const SPREAD_MS = 150;
export const SWIPE_PX = 48;
export const BACK_PX = 32;
export const TAP_MS = 250;
export const TAP_PX = 12;

function centre(points) {
  const list = [...points];
  let x = 0, y = 0;
  for (const p of list) { x += p.x; y += p.y; }
  const n = list.length || 1;
  return { x: x / n, y: y / n };
}

const way = (dx, dy) => (Math.abs(dy) > Math.abs(dx) ? (dy < 0 ? 'up' : 'down') : (dx > 0 ? 'right' : 'left'));

/**
 * Feed it every pointer event of the pad (down, move, up, cancel; x, y, t in ms). It answers with effects:
 * { kind: 'begin' } when three fingers begin a gesture, { kind: 'arm', dir } when the way changes (dir null: disarmed),
 * and { kind: 'act', dir } once, when the first finger lifts ('up', 'down', 'left', 'right' or 'tap').
 */
export function createThreeFingers() {
  const pointers = new Map();   // id -> { x, y, t }
  let gesture = null;           // { ref, t0, armed, most, acted }

  return {
    handle(event) {
      const out = [];
      if (event.type === 'down') {
        pointers.set(event.id, { x: event.x, y: event.y, t: event.t });
        if (!gesture && pointers.size === 3) {
          const times = [...pointers.values()].map((p) => p.t);
          if (Math.max(...times) - Math.min(...times) <= SPREAD_MS) {
            gesture = { ref: centre(pointers.values()), t0: event.t, armed: null, most: 0, acted: false };
            out.push({ kind: 'begin' });
          }
        }
      } else if (event.type === 'move') {
        const p = pointers.get(event.id);
        if (!p) return out;
        p.x = event.x;
        p.y = event.y;
        if (!gesture || gesture.acted) return out;
        const c = centre(pointers.values());
        const dx = c.x - gesture.ref.x, dy = c.y - gesture.ref.y, d = Math.hypot(dx, dy);
        gesture.most = Math.max(gesture.most, d);
        if (gesture.armed === null && d >= SWIPE_PX) {
          gesture.armed = way(dx, dy);
          out.push({ kind: 'arm', dir: gesture.armed });
        } else if (gesture.armed !== null && d <= BACK_PX) {
          gesture.armed = null;
          out.push({ kind: 'arm', dir: null });
        }
      } else if (event.type === 'up' || event.type === 'cancel') {
        if (!pointers.delete(event.id) || !gesture) return out;
        if (!gesture.acted) {
          gesture.acted = true;
          if (event.type === 'up') {
            if (gesture.armed) out.push({ kind: 'act', dir: gesture.armed });
            else if (event.t - gesture.t0 <= TAP_MS && gesture.most <= TAP_PX) out.push({ kind: 'act', dir: 'tap' });
          }
        }
        if (pointers.size === 0) gesture = null;
      }
      return out;
    },
    /** Whether a gesture of three fingers is on, from its beginning until the last finger lifts. */
    active: () => gesture !== null,
    /** The way the gesture is armed to act on, or null. */
    armed: () => gesture?.armed ?? null,
    /** Forgets everything, without acting (the page went out of sight, the connection was lost). */
    reset() {
      pointers.clear();
      gesture = null;
    },
  };
}
