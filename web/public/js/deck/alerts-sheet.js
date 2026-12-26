// All the alerts: the waiting ones first, then the others. A tap on a chat's alert leads to the chats on the PC page; a tap on
// a button's alert tells the PC it was seen, and it goes. Clear takes every alert that does not wait; with nothing to clear
// it is not there. Nothing waits and nothing is left: "Nothing needs you". The list follows the store while it is open.
import { h, button, sheet } from '../look/core.js';
import { alertsSplit, isChatAlert } from './alert-words.js';
import { alertKey } from './alert-key.js';

/** What a tap on one alert does: a chat's alert goes to the PC page; a button's is taken (the PC is told it was seen). */
export function tapAlert(alert, { store, onPc = () => {} }) {
  if (isChatAlert(alert)) return onPc();
  return store.clearAlerts([alert.id]);
}

/** Opens the sheet over `root`; it follows the store while it is open. Returns close(). */
export function openAlertsSheet({ root, store, onPc = () => {} }) {
  const list = h('div', { class: 'alslist' });
  const clear = button({ label: 'Clear', cls: 'alclear', tap: () => store.clearAlerts([]) });
  const none = h('p', { class: 'soft alnone', hidden: true }, 'Nothing needs you');
  const body = h('div', { class: 'alsheet' }, h('div', { class: 'alhead' }, h('h2', {}, 'Alerts'), clear), list, none);
  let unsubscribe = () => {};
  function paint() {
    const s = store.getState(), pcNow = Date.now() + (s.pcClockOffsetMs ?? 0);
    const all = s.alerts?.alerts ?? [];
    const { waiting, others } = alertsSplit(all);
    const rows = [...waiting, ...others].map((a) => alertKey(a, { pcNow, onTap: (x) => { if (isChatAlert(x)) close(); tapAlert(x, { store, onPc }); } }));
    list.replaceChildren(...rows);
    clear.hidden = others.length === 0;
    none.hidden = all.length > 0;
  }
  const close = sheet(root, 'Alerts', body, { onClose: () => unsubscribe() });
  unsubscribe = store.subscribe(paint);
  paint();
  return close;
}
