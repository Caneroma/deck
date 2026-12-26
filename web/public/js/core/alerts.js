// The alerts the PC keeps (STREAM_ALERTS) are watched while the page is seen, on every page: the store has them while a
// device with the right is looking. Hidden, the stream is let go; seen again, it is watched again. Tested in
// web/test/core/alerts-feed.test.js.

/** `store` has watch and unwatch; `doc` is the page (visibilityState and visibilitychange). start() takes the stream when
 *  the page is seen; stop() lets it go and stops listening. */
export function createAlertFeed({ store, doc = globalThis.document }) {
  let on = false;
  const seen = () => doc.visibilityState !== 'hidden';
  function set(want) {
    if (want === on) return;
    on = want;
    if (on) store.watch('alerts');
    else store.unwatch('alerts');
  }
  const onChange = () => set(seen());
  return {
    start() {
      doc.addEventListener('visibilitychange', onChange);
      set(seen());
    },
    stop() {
      doc.removeEventListener('visibilitychange', onChange);
      set(false);
    },
  };
}
