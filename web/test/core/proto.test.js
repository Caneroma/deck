import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { decode, encode, ProtoError } from "../../public/js/core/proto.js";
import { bytesToHex, hexToBytes, loadEnvelopeFixtures, loadFixture } from "./helpers.js";

test("every committed fixture decodes and re-encodes to the same bytes", () => {
  const fixtures = loadEnvelopeFixtures();
  assert.ok(fixtures.length >= 30, "expected the full fixture set");
  for (const { name, bytes } of fixtures) {
    const value = decode("Envelope", bytes);
    const again = encode("Envelope", value);
    assert.equal(bytesToHex(again), bytesToHex(bytes), `fixture ${name} re-encodes differently`);
  }
});

test("server hello decodes to camelCase fields and a oneof key", () => {
  const env = decode("Envelope", loadFixture("server-hello"));
  assert.equal(env.protocolVersion, 1);
  assert.deepEqual(Object.keys(env).sort(), ["protocolVersion", "serverHello"]);
  assert.equal(env.serverHello.hostId, "host-123");
  assert.equal(env.serverHello.hostName, "Studio PC");
  assert.equal(env.serverHello.serverNonce.length, 32);
  assert.equal(env.serverHello.serverNonce[31], 31);
  assert.equal(env.serverHello.serverTimeMs, 1_800_000_000_000);
  assert.equal(typeof env.serverHello.serverTimeMs, "number");
});

test("pair request packs its scopes and names the enum values", () => {
  const env = decode("Envelope", loadFixture("pair-request"));
  assert.deepEqual(env.pairRequest.requestedScopes, [
    "SCOPE_USAGE_READ",
    "SCOPE_SYSTEM_READ",
    "SCOPE_MACROS_READ",
    "SCOPE_MACROS_RUN",
    "SCOPE_INPUT_CONTROL",
  ]);
  assert.equal(env.pairRequest.deviceName, "Browser on iPhone");
  assert.equal(env.pairRequest.signature.length, 64);
});

test("an empty oneof message is still present", () => {
  const env = decode("Envelope", loadFixture("pair-pending"));
  assert.deepEqual(env, { protocolVersion: 1, pairPending: {} });
});

test("requests decode with the body under its member name", () => {
  const watch = decode("Envelope", loadFixture("request-watch-usage")).request;
  assert.deepEqual(watch, { id: 1, watch: { stream: "STREAM_USAGE" } });
  const seek = decode("Envelope", loadFixture("request-media-seek")).request;
  assert.equal(seek.mediaControl.action, "MEDIA_ACTION_SEEK_BY");
  assert.equal(seek.mediaControl.seekOffsetMs, -15000);
  assert.equal(seek.mediaControl.playerId, "spotify");
  assert.equal(seek.mediaControl.flag, false);
  const refresh = decode("Envelope", loadFixture("request-refresh-all")).request;
  assert.deepEqual(refresh.refreshUsage, { providerId: "" });
});

test("a 64-bit value above 2^53 decodes to a BigInt and encodes back", () => {
  const env = decode("Envelope", loadFixture("response-pong-large"));
  assert.equal(env.response.pong.clientTimeMs, 1_800_000_123_456);
  assert.equal(env.response.pong.serverTimeMs, (1n << 60n) | 3n);
  assert.equal(bytesToHex(encode("Envelope", env)), bytesToHex(loadFixture("response-pong-large")));
});

test("optional fields keep their presence, including zero", () => {
  const system = decode("Envelope", loadFixture("event-system")).event.system;
  assert.equal(system.gpuUsagePercent, 0);
  assert.equal("gpuMemoryUsedBytes" in system, false);
  const media = decode("Envelope", loadFixture("event-media")).event.media;
  assert.equal(media.volume, 0.5);
  assert.equal(media.muted, false);
  assert.equal(media.repeat, "REPEAT_MODE_ALL");
  assert.equal(media.state, "PLAYBACK_STATE_PLAYING");
});

test("a zero optional value is written even though it equals the default", () => {
  const bytes = encode("Envelope", {
    protocolVersion: 1,
    event: { system: { gpuUsagePercent: 0 } },
  });
  const again = decode("Envelope", bytes);
  assert.equal(again.event.system.gpuUsagePercent, 0);
});

test("plain defaults are omitted on encode, like prost", () => {
  assert.equal(bytesToHex(encode("Envelope", { protocolVersion: 0 })), "");
  assert.equal(bytesToHex(encode("Envelope", { protocolVersion: 1 })), "0801");
  assert.equal(bytesToHex(encode("Request", { id: 0, ping: { clientTimeMs: 0 } })), "7200");
});

test("repeated and nested messages decode to the expected shape", () => {
  const config = decode("Envelope", loadFixture("event-host-config")).event.hostConfig;
  assert.equal(config.revision, 3);
  assert.deepEqual(
    config.pages.map((page) => [page.id, page.enabled]),
    [
      ["usage", true],
      ["system", true],
      ["macros", true],
      ["media", true],
      ["keyboard", false],
      ["touchpad", true],
    ],
  );
});

test("a button list carries which buttons are switches and what is known of them", () => {
  const list = decode("Envelope", loadFixture("event-macro-states")).event.macroList;
  const [mic] = list.macros;
  assert.deepEqual([mic.isSwitch, mic.onWord, mic.offWord, mic.warnWhenOff], [true, "On", "Muted", true]);
  assert.deepEqual(list.states.map((s) => [s.macroId, s.state, s.closedAtMs]), [
    ["mic", "SWITCH_STATE_OFF", 0],
    ["browser", "SWITCH_STATE_OFF", 1_800_000_060_000],
    ["notes", "SWITCH_STATE_UNKNOWN", 0],
  ]);
});

test("a button list from an app without states has no switch and an empty list of states", () => {
  const list = decode("Envelope", loadFixture("event-macro-list")).event.macroList;
  assert.deepEqual(list.states, []);
  assert.deepEqual(list.macros.map((m) => m.isSwitch), [false, false]);
});

test("macro lists keep the run exit code and the output tail", () => {
  const list = decode("Envelope", loadFixture("event-macro-list")).event.macroList;
  assert.equal(list.macros[1].confirm, true);
  assert.equal(list.macros[0].group, "Work");
  assert.equal(list.runs[0].exitCode, 0);
  assert.equal(list.runs[0].state, "MACRO_RUN_STATE_SUCCEEDED");
  assert.equal(list.runs[0].outputTail, "[stdout]\nok");
});

test("usage snapshots keep the provider states and windows", () => {
  const usage = decode("Envelope", loadFixture("event-usage")).event.usage;
  assert.equal(usage.providers[0].state, "USAGE_STATE_OK");
  assert.equal(usage.providers[1].state, "USAGE_STATE_STALE");
  assert.equal(usage.providers[0].groups[0].windows[0].kind, "WINDOW_KIND_FIVE_HOUR");
  assert.equal(usage.providers[0].groups[0].windows[0].usedPercent, 42.5);
});

test("input events keep signed deltas and UTF-8 text", () => {
  const move = decode("Envelope", loadFixture("input-pointer-move")).input;
  assert.deepEqual(move, { pointerMove: { dx: -4, dy: 7 } });
  const text = decode("Envelope", loadFixture("input-text")).input.textInput.text;
  assert.equal(text, "hello, Deck \u2713");
  const chord = decode("Envelope", loadFixture("input-key-chord")).input.keyChord;
  assert.deepEqual(chord.modifiers, ["MODIFIER_CTRL", "MODIFIER_SHIFT"]);
});

test("signed and zigzag integers round trip at the edges", () => {
  const input = (dx, dy) => ({ protocolVersion: 1, input: { pointerMove: { dx, dy } } });
  for (const [dx, dy] of [
    [0, 0],
    [-1, 1],
    [2147483647, -2147483648],
    [-300, 300],
  ]) {
    const back = decode("Envelope", encode("Envelope", input(dx, dy))).input.pointerMove;
    assert.deepEqual(back, { dx, dy });
  }
  const seek = { protocolVersion: 1, request: { id: 1, mediaControl: { action: "MEDIA_ACTION_SEEK_BY", seekOffsetMs: -(2 ** 40) } } };
  const back = decode("Envelope", encode("Envelope", seek)).request.mediaControl;
  assert.equal(back.seekOffsetMs, -(2 ** 40));
});

test("uint64 accepts BigInt at the top of the range", () => {
  const max = (1n << 64n) - 1n;
  const bytes = encode("Envelope", {
    protocolVersion: 1,
    response: { id: 1, ok: true, pong: { clientTimeMs: 0, serverTimeMs: max } },
  });
  assert.equal(decode("Envelope", bytes).response.pong.serverTimeMs, max);
});

test("enums accept names and numbers and fall back to numbers when unknown", () => {
  const byNumber = encode("Envelope", {
    protocolVersion: 1,
    request: { id: 1, watch: { stream: 4 } },
  });
  assert.equal(decode("Envelope", byNumber).request.watch.stream, "STREAM_MEDIA");
  const unknown = encode("Envelope", {
    protocolVersion: 1,
    request: { id: 1, watch: { stream: 77 } },
  });
  assert.equal(decode("Envelope", unknown).request.watch.stream, 77);
  assert.throws(
    () => encode("Envelope", { protocolVersion: 1, request: { id: 1, watch: { stream: "STREAM_NOPE" } } }),
    ProtoError,
  );
});

test("the Lock power action is number 4 on the wire, by name or by number", () => {
  const byName = encode("Envelope", {
    protocolVersion: 1,
    request: { id: 1, systemPower: { action: "POWER_ACTION_LOCK" } },
  });
  assert.equal(decode("Envelope", byName).request.systemPower.action, "POWER_ACTION_LOCK");
  const byNumber = encode("Envelope", { protocolVersion: 1, request: { id: 1, systemPower: { action: 4 } } });
  assert.deepEqual(byNumber, byName);
});

test("unknown fields are skipped on decode", () => {
  // The ping fixture followed by an unknown varint field 99 and an unknown bytes field 100.
  const base = loadFixture("request-ping");
  const extra = hexToBytes("980605" + "a20603616263");
  const withExtra = new Uint8Array(base.length + extra.length);
  withExtra.set(base);
  withExtra.set(extra, base.length);
  const env = decode("Envelope", withExtra);
  assert.equal(env.request.ping.clientTimeMs, 1_800_000_123_456);
});

test("packed and unpacked repeated enums decode to the same list", () => {
  // PairRequest.requested_scopes is field 5. Packed: tag 0x2a, length 5, five varints.
  // Unpacked: one tag 0x28 before each varint.
  const packed = hexToBytes("2a050102030405");
  const unpacked = hexToBytes("2801" + "2802" + "2803" + "2804" + "2805");
  const expected = [1, 2, 3, 4, 5].map((n) => ["SCOPE_UNSPECIFIED", "SCOPE_USAGE_READ", "SCOPE_SYSTEM_READ", "SCOPE_MACROS_READ", "SCOPE_MACROS_RUN", "SCOPE_INPUT_CONTROL"][n]);
  assert.deepEqual(decode("PairRequest", packed).requestedScopes, expected);
  assert.deepEqual(decode("PairRequest", unpacked).requestedScopes, expected);
  assert.equal(bytesToHex(encode("PairRequest", { requestedScopes: expected })), bytesToHex(packed));
});

test("encode rejects unknown keys, double oneof members and bad values", () => {
  assert.throws(() => encode("Request", { id: 1, nope: 2 }), /Unknown field nope/);
  assert.throws(
    () =>
      encode("Envelope", {
        protocolVersion: 1,
        pairPending: {},
        pairDecision: { accepted: true },
      }),
    /Only one of/,
  );
  assert.throws(() => encode("Response", { id: -1 }), ProtoError);
  assert.throws(() => encode("Response", { id: 1.5 }), ProtoError);
  assert.throws(() => encode("Envelope", { protocolVersion: 2 ** 32 }), ProtoError);
  assert.throws(() => encode("PairRequest", { token: 7 }), ProtoError);
  assert.throws(() => encode("Request", { id: "1" }), ProtoError);
});

test("decode rejects truncated and malformed input", () => {
  const bytes = loadFixture("server-hello");
  assert.throws(() => decode("Envelope", bytes.subarray(0, bytes.length - 3)), ProtoError);
  assert.throws(() => decode("Envelope", hexToBytes("0a02ff")), ProtoError);
  // Field 10 (server_hello) with a string payload that is not UTF-8 in host_id (field 2).
  assert.throws(() => decode("Envelope", hexToBytes("5204" + "1202" + "ffff")), ProtoError);
  assert.throws(() => decode("Envelope", hexToBytes("ffffffffffffffffffff01")), ProtoError);
});

test("the package-qualified name is accepted", () => {
  const bytes = encode("deck.v1.Envelope", { protocolVersion: 1, pairPending: {} });
  assert.equal(bytesToHex(bytes), "0801" + "6200");
});

test("the committed schema is up to date with deck.proto", (t) => {
  const here = dirname(fileURLToPath(import.meta.url));
  const script = join(here, "..", "..", "..", "scripts", "gen-web-proto.py");
  const result = spawnSync("python3", ["-I", script, "--check"], { encoding: "utf8" });
  if (result.error && result.error.code === "ENOENT") {
    t.skip("python3 is not installed");
    return;
  }
  assert.equal(result.status, 0, result.stderr || "proto-schema.js is stale");
});

test("the power readings of a PC with a battery decode with their words and numbers", () => {
  const system = decode("Envelope", loadFixture("event-system-power")).event.system;
  assert.equal(system.power.processorWatts, 14.5);
  assert.equal("graphicsWatts" in system.power, false);
  assert.equal(system.power.graphicsAsleep, true);
  assert.equal(system.power.battery.percent, 62);
  assert.equal(system.power.battery.state, "BATTERY_STATE_DISCHARGING");
  assert.equal(system.power.battery.watts, 18.25);
  assert.equal(system.power.battery.secondsLeft, 4800);
  assert.equal(system.power.battery.healthPercent, 88);
  assert.equal(bytesToHex(encode("Envelope", decode("Envelope", loadFixture("event-system-power")))),
    bytesToHex(loadFixture("event-system-power")));
});

test("a snapshot from an earlier host has no power field at all", () => {
  const system = decode("Envelope", loadFixture("event-system")).event.system;
  assert.equal("power" in system, false);
});
