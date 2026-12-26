// Entry point. Mock mode (?mock=1) runs the UI on scripted data, and only over plain http, so a
// real session served by the PC never uses it.
import { mountShell } from './ui/shell.js';
import { watchHomeScreen } from './settings/home-screen.js';

// before anything else: the browser offers the install early, and Settings may open later
const homeScreen = watchHomeScreen();

// Start states for the screenshot harness (?mock=1&mockState=...). Mock mode only.
const MOCK_PRESETS = Object.freeze({
  unpaired: Object.freeze({ connection: 'idle', deviceId: null, hostId: null, hostName: null, layout: null }),
  offline: Object.freeze({ connection: 'offline' }),
  disconnected: Object.freeze({ connection: 'failed', connectWord: 'disconnected' }),
});

async function loadStore() {
  const params = new URLSearchParams(globalThis.location.search);
  const useMock = params.get('mock') === '1' && globalThis.location.protocol === 'http:';
  if (useMock) {
    const mock = await import('./core/mock-store.js');
    const name = params.get('mockState');
    const data = await import('./core/mock-data.js');
    const state = name === 'tiles' ? { macros: data.tilesMacros() }
      : name === 'tiles-signed-out' ? { macros: data.tilesMacros(), usage: data.signedOutUsage() }
      : name === 'tiles-quiet' ? { macros: data.tilesMacros(), media: data.quietMedia() }
      : name === 'limits' ? { macros: data.limitsMacros(), usage: data.limitsUsage() }
      : name === 'limits-states' ? { macros: data.limitsMacros(), usage: data.limitsStatesUsage() }
      : name === 'touch-off' ? { layout: data.touchOffLayout() }
      : name === 'timers' ? { ...data.timersMacros(), timersAt: performance.now() }
      : name === 'alerts' ? { alerts: data.alertsList() }
      : name === 'alerts-quiet' ? { alerts: data.alertsList('quiet') }
      : name === 'alerts-sources' ? { alerts: data.alertsList('sources') }
      : name === 'row-full' ? { ...data.timersMacros(), alerts: data.alertsList(), chats: data.chatsList(), timersAt: performance.now() }
      : name === 'row-chats' ? { chats: data.chatsList(), ...data.timersMacros(), timersAt: performance.now() }
      : (MOCK_PRESETS[name] ?? {});
    const store = mock.createMockStore({ state });
    globalThis.__mockStore = store;   // the screenshot and touch checks read what the page sent (mock mode only)
    return store;
  }
  const core = await import('./core/store.js');
  return core.createStore();
}

async function start() {
  const store = await loadStore();
  mountShell({ root: document.getElementById('app'), store, homeScreen });
  // Takes a #pair= link out of the address bar and restores a saved identity.
  store.init?.();
}

start();
