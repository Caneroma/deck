// Scripted data for the mock store: the same shapes the codec produces, with plausible values.
// Used by UI tests and the screenshot harness. Nothing here comes from a real PC.

import { DEFAULT_LAYOUT } from "./layout.js";
import { shownAlerts } from "../deck/alert-words.js";

const ALL_SCOPES = [
  "SCOPE_USAGE_READ",
  "SCOPE_SYSTEM_READ",
  "SCOPE_MACROS_READ",
  "SCOPE_MACROS_RUN",
  "SCOPE_INPUT_CONTROL",
];

export function sampleUsage(now = Date.now()) {
  return {
    fetchedAtMs: now,
    providers: [
      {
        id: "claude",
        displayName: "Claude",
        state: "USAGE_STATE_OK",
        message: "",
        groups: [
          {
            id: "plan",
            label: "Plan",
            windows: [
              {
                id: "five_hour",
                label: "5-hour",
                kind: "WINDOW_KIND_FIVE_HOUR",
                usedPercent: 42.5,
                resetsAtMs: now + 6_540_000,
                status: "WINDOW_STATUS_OK",
              },
              {
                id: "weekly",
                label: "Weekly",
                kind: "WINDOW_KIND_WEEKLY",
                usedPercent: 71,
                resetsAtMs: now + 259_200_000,
                status: "WINDOW_STATUS_OK",
              },
            ],
          },
        ],
        updatedAtMs: now - 40_000,
        nextRefreshAtMs: now + 260_000,
        plan: "Pro",
      },
      {
        id: "opencode",
        displayName: "OpenCode Go",
        state: "USAGE_STATE_STALE",
        message: "Showing the last reading.",
        groups: [
          {
            id: "usage",
            label: "Usage",
            windows: [
              {
                id: "rolling",
                label: "5-hour",
                kind: "WINDOW_KIND_FIVE_HOUR",
                usedPercent: 88,
                resetsAtMs: now + 3_600_000,
                status: "WINDOW_STATUS_OK",
              },
            ],
          },
        ],
        updatedAtMs: now - 900_000,
        nextRefreshAtMs: now + 120_000,
        plan: "",
      },
      {
        id: "antigravity",
        displayName: "Antigravity",
        state: "USAGE_STATE_AUTH_REQUIRED",
        message: "Sign in to Antigravity on the PC to see usage.",
        groups: [],
        updatedAtMs: 0,
        nextRefreshAtMs: 0,
        plan: "",
      },
    ],
  };
}

/** The pretended usage of the AI limits pictures (`?mock=1&mockState=limits`): OpenCode Go has its three limits (5 hours, Week,
 *  Month) and Claude its two; the pictures of the words and the times ("1 h 48 min", "2 days") use these numbers. */
export function limitsUsage(now = Date.now()) {
  const usage = sampleUsage(now);
  const window = (id, label, kind, usedPercent, resetsAtMs) => ({ id, label, kind, usedPercent, resetsAtMs, status: "WINDOW_STATUS_OK" });
  return {
    ...usage,
    providers: usage.providers.map((provider) => {
      if (provider.id === "claude") return { ...provider, updatedAtMs: now - 20_000, groups: [{ id: "plan", label: "Plan", windows: [
        window("five_hour", "5-hour", "WINDOW_KIND_FIVE_HOUR", 43, now + 108 * 60_000),
        window("weekly", "Weekly", "WINDOW_KIND_WEEKLY", 71, now + 2 * 86_400_000 + 5 * 3_600_000),
      ] }] };
      if (provider.id === "opencode") return { ...provider, state: "USAGE_STATE_OK", message: "", updatedAtMs: now - 20_000, groups: [{ id: "usage", label: "Usage", windows: [
        window("rolling", "5-hour", "WINDOW_KIND_FIVE_HOUR", 92, now + 59 * 60_000),
        window("weekly", "Weekly", "WINDOW_KIND_WEEKLY", 38, now + 4 * 86_400_000),
        window("monthly", "Monthly", "WINDOW_KIND_MONTHLY", 12, now + 12 * 86_400_000),
      ] }] };
      return provider;
    }),
  };
}

/** The pretended usage of the states of the AI limits tile (`?mock=1&mockState=limits-states`): Claude has one limit alone, at 100%
 *  with 23 h 59 min to its reset; OpenCode Go's numbers are 40 minutes old (grey, no time); Antigravity has two groups, and one of
 *  its periods has no reset time (its place stays empty). */
export function limitsStatesUsage(now = Date.now()) {
  const MIN = 60_000, HOUR = 3_600_000;
  const window = (id, label, kind, usedPercent, resetsAtMs) => ({ id, label, kind, usedPercent, resetsAtMs, status: "WINDOW_STATUS_OK" });
  const base = sampleUsage(now);
  return {
    ...base,
    providers: [
      { ...base.providers[0], state: "USAGE_STATE_OK", message: "", updatedAtMs: now - 20_000, groups: [{ id: "plan", label: "Plan", windows: [
        window("five_hour", "5-hour", "WINDOW_KIND_FIVE_HOUR", 100, now + 23 * HOUR + 59 * MIN),
      ] }] },
      { ...base.providers[1], state: "USAGE_STATE_OK", message: "", updatedAtMs: now - 40 * MIN, groups: [{ id: "usage", label: "Usage", windows: [
        window("rolling", "5-hour", "WINDOW_KIND_FIVE_HOUR", 92, now + 58 * MIN),
        window("weekly", "Weekly", "WINDOW_KIND_WEEKLY", 38, now + 3 * 86_400_000),
        window("monthly", "Monthly", "WINDOW_KIND_MONTHLY", 12, now + 11 * 86_400_000),
      ] }] },
      { ...base.providers[2], state: "USAGE_STATE_OK", message: "", updatedAtMs: now - 20_000, groups: [
        { id: "gemini", label: "Gemini", windows: [
          window("five_hour", "5-hour", "WINDOW_KIND_FIVE_HOUR", 46, now + 3 * HOUR + 20 * MIN),
          window("weekly", "Weekly", "WINDOW_KIND_WEEKLY", 12, 0),
        ] },
        { id: "claude", label: "Claude", windows: [
          window("weekly", "Weekly", "WINDOW_KIND_WEEKLY", 58, now + 2 * 86_400_000),
        ] },
      ] },
    ],
  };
}

/** The pretended deck of the AI limits pictures: the three services as 2 by 1 tiles, with buttons beside them. */
export function limitsMacros(now = Date.now()) {
  const base = tilesMacros(now);
  const at = (row, column) => ({ row, column });
  const tile = (id, label, control, place) => ({ ...base.macros[0], id, label, icon: ":sparkle", color: "#B094FF", control: "CONTROL_LIMITS", limitsOf: control, place: at(...place), wide: 2, high: 1, isSwitch: false, onWord: "", offWord: "", group: "Everyday" });
  const keep = base.macros.filter((m) => m.group === "Everyday" && m.id !== "vol" && m.id !== "mic" && m.id !== "yt" && m.id !== "night" && m.id !== "notes");
  return {
    macros: [
      tile("claude", "AI limits", "claude", [0, 0]),
      tile("opencode", "AI limits", "opencode", [0, 2]),
      tile("antigravity", "AI limits", "antigravity", [1, 0]),
      ...keep.map((m) => (m.id === "web" ? { ...m, place: at(1, 2) } : m.id === "files" ? { ...m, place: at(1, 3) } : m.id === "lock" ? { ...m, place: at(2, 2) } : m.id === "mail" ? { ...m, place: at(2, 3) } : m.id === "shot" ? { ...m, place: at(2, 0) } : m)),
    ],
    runs: [],
    states: [],
  };
}

/** The page layout of the PC with the Touchpad switched off (`?mock=1&mockState=touch-off`): no touchpad and no keyboard page. */
export function touchOffLayout() {
  return DEFAULT_LAYOUT.map((page) => (page.id === "touchpad" || page.id === "keyboard" ? { ...page, enabled: false } : { ...page }));
}

/** The pretended usage with Claude not signed in on the PC: the AI limits tile shows its words, not numbers. */
export function signedOutUsage(now = Date.now()) {
  const usage = sampleUsage(now);
  return {
    ...usage,
    providers: usage.providers.map((provider) => provider.id === "claude"
      ? { ...provider, state: "USAGE_STATE_AUTH_REQUIRED", message: "Sign in to Claude on the PC.", groups: [], updatedAtMs: 0, nextRefreshAtMs: 0 }
      : provider),
  };
}

export function sampleSystem(now = Date.now()) {
  return {
    timestampMs: now,
    hostname: "studio-pc",
    osName: "Windows 11",
    uptimeSecs: 93_600,
    cpuUsagePercent: 23.4,
    memoryUsedBytes: 11_400_000_000,
    memoryTotalBytes: 32_000_000_000,
    gpuUsagePercent: 38,
    gpuMemoryUsedBytes: 3_100_000_000,
    gpuMemoryTotalBytes: 8_000_000_000,
    netRxBytesPerSec: 185_000,
    netTxBytesPerSec: 24_000,
    sensors: [
      { id: "cpu-temp", label: "CPU Package", group: "CPU", kind: "SENSOR_KIND_TEMPERATURE_C", value: 61 },
      { id: "gpu-temp", label: "GPU Core", group: "GPU", kind: "SENSOR_KIND_TEMPERATURE_C", value: 54 },
      { id: "cpu-fan", label: "CPU Fan", group: "Cooling", kind: "SENSOR_KIND_FAN_RPM", value: 1180 },
      { id: "cpu-power", label: "CPU Power", group: "CPU", kind: "SENSOR_KIND_POWER_W", value: 48.2 },
    ],
    disks: [
      { mount: "C:", totalBytes: 1_000_000_000_000, usedBytes: 612_000_000_000 },
      { mount: "D:", totalBytes: 2_000_000_000_000, usedBytes: 1_140_000_000_000 },
    ],
    // a laptop on battery
    power: {
      processorWatts: 14.2,
      graphicsAsleep: false,
      battery: { percent: 62, state: "BATTERY_STATE_DISCHARGING", watts: 18.4, secondsLeft: 4800, healthPercent: 88 },
    },
  };
}

export function sampleMacros(now = Date.now()) {
  return {
    macros: [
      { id: "open-docs", label: "Open docs", description: "Opens the docs folder", group: "Work", icon: "D", color: "#5EEAD4", confirm: false, place: { row: 0, column: 0 }, tabletPlace: { row: 0, column: 0 }, wide: 1, high: 1 },
      { id: "standup", label: "Standup", description: "Starts the call", group: "Work", icon: "S", color: "#A78BFA", confirm: false, place: { row: 0, column: 1 }, tabletPlace: { row: 0, column: 1 }, wide: 1, high: 1 },
      { id: "lock", label: "Lock PC", description: "Locks the screen", group: "", icon: "L", color: "#FBBF24", confirm: false, place: { row: 0, column: 0 }, tabletPlace: { row: 0, column: 0 }, wide: 1, high: 1 },
      { id: "restart", label: "Restart", description: "Restarts the PC", group: "", icon: "R", color: "#F87171", confirm: true, place: { row: 0, column: 1 }, tabletPlace: { row: 0, column: 1 }, wide: 2, high: 1 },
    ],
    runs: [
      {
        runId: "run-1",
        macroId: "open-docs",
        macroLabel: "Open docs",
        state: "MACRO_RUN_STATE_SUCCEEDED",
        exitCode: 0,
        startedAtMs: now - 60_000,
        finishedAtMs: now - 59_500,
        outputTail: "",
        error: "",
      },
    ],
  };
}

// The pretended decks of the tiles pictures (`?mock=1&mockState=tiles`, docs/features/tiles.md). "Everyday" is the deck of
// the approved mock-up (docs/mockups/step-23) at the same places, without its timer, Music and AI limits, which come later.
// "Sizes" has one button of each size with long names, a running button with its time, a switch whose name needs two lines,
// a slider, a one of a few with 3 outputs. "Media" has the Music tile, the AI limits tile, two buttons and a wheel.
export function tilesMacros(now = Date.now()) {
  const at = (row, column) => ({ row, column });
  const button = (id, label, icon, color, place, wide = 1, high = 1, extra = {}) => ({
    id, label, description: "", group: "", icon: `:${icon}`, color, confirm: false, iconHash: "", isSwitch: false,
    onWord: "", offWord: "", warnWhenOff: false, holdsKeys: false, stoppable: false, control: "CONTROL_BUTTON",
    blind: false, choices: [], place: at(...place), wide, high, ...extra,
  });
  const lamp = (id, label, icon, color, place, extra = {}) =>
    button(id, label, icon, color, place, 1, 1, { isSwitch: true, onWord: "On", offWord: "Off", ...extra });
  const level = (id, label, icon, color, place, control, wide) => button(id, label, icon, color, place, wide, 1, { control });
  const macros = [
    lamp("mic", "Mic", "microphone", "#4FD69A", [0, 0], { wide: 2, warnWhenOff: true }),
    button("web", "Browser", "globe", "#74A6FF", [0, 2]),
    button("files", "Files", "folder", "#FFBE55", [0, 3]),
    button("yt", "YouTube", "youtube-logo", "#FF7A66", [1, 0]),
    lamp("night", "Night light", "moon", "#B094FF", [1, 1]),
    level("vol", "Game volume", "game-controller", "#52CDEB", [2, 0], "CONTROL_WHEEL", 2),
    button("notes", "Notes", "note-pencil", "#52CDEB", [2, 2]),
    button("lock", "Lock PC", "lock-simple", "#74A6FF", [3, 2]),
    button("mail", "Mail", "envelope-simple", "#74A6FF", [3, 3]),
    button("code", "Visual Studio Code", "code", "#B094FF", [0, 0], 1, 1, { group: "Sizes" }),
    button("whatsapp", "WhatsApp Web", "chat-circle-dots", "#4FD69A", [0, 1], 2, 1, { group: "Sizes" }),
    button("sync", "Sync calendar", "arrow-clockwise", "#74A6FF", [0, 3], 1, 1, { group: "Sizes" }),
    button("rog", "ROG Control Center", "desktop-tower", "#FF7A66", [1, 0], 2, 2, { group: "Sizes" }),
    button("record", "Bildschirmaufnahme", "record", "#FF7A66", [1, 2], 1, 1, { group: "Sizes" }),
    button("photos", "Backup photos", "floppy-disk", "#74A6FF", [1, 3], 1, 1, { group: "Sizes" }),
    button("shot", "Screenshot", "camera", "#FFBE55", [1, 2]),
    { ...lamp("dnd", "Do not disturb", "bell-slash", "#FFBE55", [3, 3]), group: "Sizes" },
    { ...level("bright", "Brightness", "sparkle", "#FFBE55", [2, 2], "CONTROL_SLIDER", 2), group: "Sizes" },
    {
      ...level("output", "Output", "speaker-high", "#52CDEB", [3, 0], "CONTROL_ONE_OF_A_FEW", 3),
      group: "Sizes",
      choices: [
        { id: 1, label: "Speakers", icon: ":speaker-high" },
        { id: 2, label: "Headphones", icon: ":headphones" },
        { id: 3, label: "Monitor", icon: ":desktop-tower" },
      ],
    },
    button("present", "Presentation mode", "play", "#4FD69A", [4, 0], 4, 1, { group: "Sizes" }),
    button("movie", "Movie night", "video-camera", "#B094FF", [5, 0], 4, 2, { group: "Sizes" }),
    // "Media": the Music tile and the AI limits tile, with two buttons and a wheel beside them
    button("now", "Music", "music-notes", "#52CDEB", [0, 0], 4, 2, { control: "CONTROL_MUSIC", group: "Media" }),
    button("limits", "AI limits", "gauge", "#B094FF", [2, 0], 2, 1, { control: "CONTROL_LIMITS", limitsOf: "claude", group: "Media" }),
    button("lights", "Lights", "sparkle", "#FFBE55", [2, 2], 1, 1, { group: "Media" }),
    button("fan", "Fan", "moon", "#4FD69A", [2, 3], 1, 1, { group: "Media" }),
    { ...level("pads", "Pads volume", "headphones", "#52CDEB", [3, 0], "CONTROL_WHEEL", 2), group: "Media" },
  ];
  for (const m of macros) if (!m.group) m.group = "Everyday";
  const states = [
    { macroId: "mic", state: "SWITCH_STATE_ON", sinceMs: 0, closedAtMs: 0, opening: false },
    { macroId: "night", state: "SWITCH_STATE_OFF", sinceMs: 0, closedAtMs: 0, opening: false },
    { macroId: "vol", state: "SWITCH_STATE_ON", value: 0.8 },
    { macroId: "bright", state: "SWITCH_STATE_ON", value: 0.6 },
    { macroId: "output", state: "SWITCH_STATE_ON", chosen: 2, gone: [] },
    { macroId: "photos", state: "SWITCH_STATE_ON", sinceMs: now - 2_664_000, closedAtMs: 0, opening: false },
    { macroId: "dnd", state: "SWITCH_STATE_OFF", sinceMs: 0, closedAtMs: 0, opening: false },
    { macroId: "pads", state: "SWITCH_STATE_ON", value: 0.5 },
  ];
  // a run that starts with the page and ends by itself after a moment, as a run of the PC does: "Sync calendar" fails
  const runs = [{
    runId: "tiles-sync", macroId: "sync", macroLabel: "Sync calendar", state: "MACRO_RUN_STATE_RUNNING", exitCode: null,
    startedAtMs: now, finishedAtMs: 0, outputTail: "", error: "", endsInMs: 700, endsAs: "MACRO_RUN_STATE_FAILED",
  }];
  return { macros, runs, states };
}

// The pretended deck of the timer pictures (`?mock=1&mockState=timers`): the states a timer tile has, in two rows of four:
// resting; "Tea" running (3:40 of 5 minutes); "Pizza" up; a running one with a name of 40 characters and an hour's time left;
// up without a name; "Eggs" running short (0:45). Buttons follow. The list is counted from the page's start (main.js sets timersAt).
export function timersMacros() {
  const at = (row, column) => ({ row, column });
  const base = { description: "", group: "Everyday", confirm: false, iconHash: "", isSwitch: false, onWord: "", offWord: "", warnWhenOff: false, holdsKeys: false, stoppable: false, blind: false, choices: [], wide: 1, high: 1 };
  const timer = (id, label, place) => ({ ...base, id, label, icon: ":timer", color: "#AC93FF", control: "CONTROL_TIMER", place: at(...place) });
  const button = (id, label, icon, color, place) => ({ ...base, id, label, icon: `:${icon}`, color, control: "CONTROL_BUTTON", place: at(...place) });
  const macros = [
    timer("t1", "Set timer", [0, 0]),
    timer("t2", "Tea", [0, 1]),
    timer("t3", "Pizza", [0, 2]),
    timer("t4", "Long name", [0, 3]),
    timer("t5", "Timer", [1, 0]),
    timer("t6", "Eggs", [1, 1]),
    button("web", "Browser", "globe", "#74A6FF", [2, 0]),
    button("files", "Files", "folder", "#FFBE55", [2, 1]),
    button("shot", "Screenshot", "camera", "#FFBE55", [2, 2]),
    button("lock", "Lock PC", "lock-simple", "#74A6FF", [2, 3]),
  ];
  const timers = [
    { macroId: "t2", name: "Tea", state: "TIMER_STATE_RUNNING", lengthMs: 300_000, leftMs: 220_000 },
    { macroId: "t3", name: "Pizza", state: "TIMER_STATE_UP", lengthMs: 600_000, leftMs: 0 },
    { macroId: "t4", name: "Sourdough proofing, the long loaf of the", state: "TIMER_STATE_RUNNING", lengthMs: 7_200_000, leftMs: 3_725_000 },
    { macroId: "t5", name: "", state: "TIMER_STATE_UP", lengthMs: 60_000, leftMs: 0 },
    { macroId: "t6", name: "Eggs", state: "TIMER_STATE_RUNNING", lengthMs: 60_000, leftMs: 45_000 },
  ];
  return { macros: { macros, runs: [], states: [] }, timers: { timers } };
}

// Nothing plays on the PC: the words "Nothing playing", the buttons that cannot be pressed lie flat, the line is grey.
export function quietMedia(now = Date.now()) {
  return {
    ...sampleMedia(now),
    players: [],
    activePlayerId: "",
    title: "",
    artist: "",
    state: "PLAYBACK_STATE_STOPPED",
    positionMs: 0,
    durationMs: 0,
    artworkId: "",
    canControl: false,
    canSeek: false,
    canNext: false,
    canPrevious: false,
  };
}

export function sampleMedia(now = Date.now()) {
  return {
    timestampMs: now,
    available: true,
    unavailableReason: "",
    players: [
      { id: "spotify", name: "Spotify", state: "PLAYBACK_STATE_PLAYING" },
      { id: "browser", name: "Browser", state: "PLAYBACK_STATE_PAUSED" },
    ],
    activePlayerId: "spotify",
    title: "Night Drive",
    artist: "DrawerDeck",
    album: "Sample",
    artworkId: "",
    state: "PLAYBACK_STATE_PLAYING",
    positionMs: 61_000,
    durationMs: 215_000,
    positionUpdatedAtMs: now,
    canControl: true,
    canSeek: true,
    canNext: true,
    canPrevious: true,
    canShuffle: true,
    canRepeat: true,
    shuffle: false,
    repeat: "REPEAT_MODE_OFF",
    volume: 0.5,
    muted: false,
  };
}

/** The whole app state after a successful connection to a PC. */
export function sampleState(now = Date.now()) {
  return {
    connection: "ready",
    error: null,
    hostName: "Studio PC",
    hostId: "mock-host",
    deviceId: "mock-device",
    scopes: [...ALL_SCOPES],
    layout: DEFAULT_LAYOUT,
    usage: sampleUsage(now),
    system: sampleSystem(now),
    macros: sampleMacros(now),
    media: sampleMedia(now),
    mediaReceivedAtMs: now,
    rttMs: 23,
    usageRefreshLocks: {},
    watchErrors: {},
  };
}

// The pretended alerts (`?mock=1&mockState=alerts`): six, one of them a chat waiting for an answer (the first); `quiet` has
// no waiting one, and two others. Times are counted from the page's start, so they read "now", "4 min", "1 h", "yesterday".
export function alertsList(kind = "six", now = Date.now()) {
  const MIN = 60_000, HOUR = 3_600_000;
  const all = [
    { id: 1, source: "Claude Code", what: "waits", name: "", needsYou: true, sinceMs: now - 20_000 },
    { id: 2, source: "Button", what: "failed", name: "Back up", needsYou: false, sinceMs: now - 4 * MIN },
    { id: 3, source: "OpenCode", what: "done", name: "Tests", needsYou: false, sinceMs: now - 20 * MIN },
    { id: 4, source: "Button", what: "failed", name: "Build: release", needsYou: false, sinceMs: now - HOUR },
    { id: 5, source: "Antigravity", what: "done", name: "", needsYou: false, sinceMs: now - 26 * HOUR },
    { id: 6, source: "Button", what: "failed", name: "Tests", needsYou: false, sinceMs: now - 2 * 24 * HOUR },
  ];
  if (kind === "quiet") return { alerts: [all[2], all[1]] };
  // the sources of the connections: a script's words, GitHub's reviews, a failed build and a mention, and one this phone does not know
  if (kind === "sources") return { alerts: shownAlerts([
    { id: 11, source: "GitHub", what: "waits", name: "website", needsYou: true, sinceMs: now - 3 * MIN },
    { id: 12, source: "Script", what: "says", name: "Backup is done", needsYou: false, sinceMs: now - 6 * MIN },
    { id: 13, source: "GitHub", what: "failed", name: "website", needsYou: false, sinceMs: now - 12 * MIN },
    { id: 14, source: "GitHub", what: "mentioned", name: "website", needsYou: false, sinceMs: now - 40 * MIN },
    { id: 15, source: "GitHub", what: "waits", name: "2 reviews in acme/site", needsYou: true, sinceMs: now - 2 * MIN },
    { id: 16, source: "Mystery", what: "odd", name: "", needsYou: false, sinceMs: now - 50 * MIN },
  ]) };
  return { alerts: all };
}

// The pretended AI chats for the row and the side (`?mock=1&mockState=row-full`): the first one asks, the second works.
export function chatsList(now = Date.now()) {
  const MIN = 60_000;
  return {
    chats: [
      { id: 1, program: "Claude Code", title: "Fix the login page", state: "CHAT_STATE_NEEDS_YOU", sinceMs: now - 3 * MIN },
      { id: 2, program: "OpenCode", title: "Release notes", state: "CHAT_STATE_WORKING", sinceMs: now - 12 * MIN },
    ],
  };
}
