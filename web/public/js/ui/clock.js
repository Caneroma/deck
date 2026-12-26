// The device's own time: in the header, and on the calm clock. 12 or 24 hours as the device is set. One timer wakes at
// the next full minute (not every second); it stops while the page is hidden and paints at once when it comes back.
// Tested in web/test/ui/clock.test.js.
const MIN = 60_000;
const pad = (n) => String(n).padStart(2, '0');

/** The words for a time: "4:05 PM" or "16:05", as the device is set. */
export function clockText(date) {
  return new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' }).format(date);
}

/** The machine-readable value of a time: "16:05". */
export function timeValue(date) {
  return `${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

/** Milliseconds from `ms` (epoch time) to the next full minute; a whole minute gives a full one more. */
export function msToNextMinute(ms) {
  return MIN - (ms % MIN);
}

/** Keeps `node` (a <time>) at the device's time. start() and stop() may be called any number of times. Returns { start(), stop(), destroy() }. */
export function createClock({ node, doc = document, now = () => new Date(), later = setTimeout, cancel = clearTimeout }) {
  let timer = null;
  let running = false;

  function paint() {
    const date = now();
    node.textContent = clockText(date);
    node.setAttribute('datetime', timeValue(date));
  }

  function arm() {
    cancel(timer);
    timer = later(tick, msToNextMinute(now().getTime()));
  }

  function tick() {
    timer = null;
    if (!running) return;
    paint();
    arm();
  }

  function onVisibility() {
    if (!running) return;
    if (doc.hidden) {
      cancel(timer);
      timer = null;
    } else {
      paint();
      arm();
    }
  }

  doc.addEventListener('visibilitychange', onVisibility);

  return {
    start() {
      if (running) return;
      running = true;
      if (!doc.hidden) {
        paint();
        arm();
      }
    },
    stop() {
      running = false;
      cancel(timer);
      timer = null;
    },
    destroy() {
      this.stop();
      doc.removeEventListener('visibilitychange', onVisibility);
    },
  };
}
