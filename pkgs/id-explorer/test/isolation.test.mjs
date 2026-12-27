import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { Worker } from "node:worker_threads";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { digest } from "../graph/pack.mjs";
import { instrument } from "../player/isolation/instrument.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const encode = s => new TextEncoder().encode(s);
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const key = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const original = buildSyntheticRocWasmBytes();
const tick = { op: "time.tick" };
const priv = { askedFor: [tick], canAskFor: [], noAdditional: true };
const hash = sha("fixture");
async function fixture(bytes = original, overrides = {}) {
  const record = JSON.stringify({
    schema: "id.roc.admission/v1", app: "fixture", publisher: "probe",
    expires: Date.now() + 60_000, buildSha256: sha(bytes), abi: "id.roc-web-wasm/v1",
    route: "service-roc", source: hash, compiler: hash, build: hash,
    libraries: [], priv, ...overrides,
  });
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", key.privateKey, encode(record)));
  return { bytes, record, signature, seed: 13n };
}

function host(workerData = {}, policy = {}) {
  const harness = {
    authority: key.publicKey, grants: new Set(["time.tick"]), status: () => "active",
    createWorker() {
      const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData });
      harness.exitCode = new Promise(resolve => thread.once("exit", resolve));
      const adapter = { terminate: () => thread.terminate(), postMessage: (...args) => thread.postMessage(...args) };
      thread.on("message", data => adapter.onmessage({ data }));
      thread.on("error", err => adapter.onerror(err));
      return adapter;
    },
    ...policy,
  };
  return harness;
}
const refused = async (reason, input, policy = host()) => {
  const result = await runIsolated(input, policy);
  assert.equal(result.ok, false);
  assert.equal(result.reason, reason);
  assert.equal(result.metering.outcome, reason);
  assert.ok(!("results" in result));
  return result;
};

test("oracle: original Roc ABI and isolated worker agree for both admission paths, touch, save and reload", async () => {
  const plain = await WebWasmApp.instantiate(original, 13n);
  const actions = [], expected = [];
  for (let n = 0; n < 32; ++n) {
    const text = ["left", "go", "é", "🧊"][n % 4], participant = n % 3 + 1;
    plain.update(participant, text);
    actions.push({ op: n % 2 ? "input" : "touch", text, participant }, { op: "view" }, { op: "records" });
    expected.push(plain.view(), plain.recordsRaw());
  }
  const save = plain.snapshot();
  actions.push({ op: "snapshot" });
  expected.push(save);
  for (const overrides of [{}, { route: "reviewed", approval: hash }, { route: "first-party", approval: hash }]) {
    const input = await fixture(original, overrides);
    const result = await runIsolated({ ...input, actions }, host());
    assert.equal(result.ok, true, result.reason);
    assert.deepEqual(result.results, expected);
    assert.ok(result.metering.fuel > 0 && result.metering.memoryBytes === 65536);
    const reload = await runIsolated({ ...input, actions: [
      { op: "restore", text: save }, { op: "snapshot" },
    ] }, host());
    assert.deepEqual(reload.results, [save]);
  }
});

test("oracle: only authority-signed exact builds with approved pins, status, effects and ABI reach execution", async () => {
  const input = await fixture();
  await refused("admission", { ...input, record: input.record + " " });
  await refused("artifact", { ...input, bytes: buildSyntheticRocWasmBytes({ score: 2 }) });
  await refused("review", await fixture(original, { route: "uploaded" }));
  await refused("review", await fixture(original, { route: "reviewed" }));
  await refused("provenance", await fixture(original, { source: null }));
  await refused("revoked", input, host({}, { status: () => "hidden" }));
  await refused("imports", await fixture(buildSyntheticRocWasmBytes({}, { importTable: true })));
  await refused("abi", await fixture(buildSyntheticRocWasmBytes({}, { version: 2 })));
  await refused("capability", input, host({}, { grants: new Set() }));
  await refused("capability", await fixture(original, { priv: { ...priv, askedFor: [{ op: "http" }] } }));
  const pinned = await fixture(original, { libraries: [{ id: "priv", sha256: hash }] });
  await refused("library", pinned, host({}, { pins: new Map([["priv", sha("moved")]]) }));
  assert.equal((await runIsolated(pinned, host({}, { pins: new Map([["priv", hash]]) }))).ok, true);
});

test("oracle: fixed vector immediates cannot hide a loop or authorize other SIMD", async () => {
  const vector = [0xfd,0x0c, ...Array(4).fill([3,0x40,0x0c,0]).flat()];
  const body = (...ops) => buildSyntheticRocWasmBytes({}, {
    initBody: [1,1,0x7b, ...vector, 0x21,1, ...ops, 0x41,1,0x0b],
  });
  const copy = [
    0x41,0, 0x20,1, 0xfd,0x0b,4,0, // store
    0x41,0, 0xfd,0,4,0, 0x20,1, 0xfd,0xae,1, // load and i32x4.add
    0xfd,0x1b,3, 0x1a, // extract and drop
  ];
  const run = await runIsolated(await fixture(body(...copy)), host());
  assert.equal(run.ok, true, run.reason);
  await refused("fuel", await fixture(body(...copy, 3,0x40,0x0c,0,0x0b)),
    host({}, { budget: { fuel: 1000 } }));
  await refused("profile", await fixture(body(0x20,1, 0xfd,0x4d, 0x1a))); // v128.not
});

test("oracle: the compiler weight limit includes every generated control block", () => {
  // 4096 declared i32 locals. Each nop ends a metered block, as does the final end.
  const limit = Math.floor(12_000_000 / 4097);
  const body = (nops, ...ops) => buildSyntheticRocWasmBytes({}, {
    initBody: [1,0x80,0x20,0x7f, ...Array(nops).fill(1), ...ops, 0x41,1,0x0b],
  });
  for (const [blocks, ops] of [
    [0, []],
    [2, [0x41,0,0x41,0,0x41,0,0xfc,11,0]], // memory.fill
    [3, [0x41,0,0x40,0,0x1a]], // memory.grow and drop
  ]) {
    const nops = limit - blocks - 1;
    assert.doesNotThrow(() => instrument(body(nops, ...ops), 1));
    assert.throws(() => instrument(body(nops + 1, ...ops), 1), { code: "size" });
  }
});

test("oracle: guest loop pays each back edge and the watchdog works independently of fuel", async () => {
  // local decls, loop void, br 0, end, unreachable, end
  const spin = await fixture(buildSyntheticRocWasmBytes({}, { initBody: [0,3,0x40,0x0c,0,0x0b,0,0x0b] }));
  const gas = await refused("fuel", spin, host({}, { budget: { fuel: 1000 } }));
  assert.equal(gas.metering.fuel, 1000);
  const live = host({}, { budget: { timeMs: 1200, fuel: 10_000_000_000 } });
  const timeout = await refused("time", spin, live);
  assert.ok(timeout.metering.fuel > 0, "guest ABI ran before the deadline");
  assert.equal(await live.exitCode, 1, "watchdog terminated a running worker");
  assert.ok(timeout.metering.elapsedMs < 5000);
  const controller = new AbortController();
  controller.abort();
  await refused("cancelled", spin, host({}, { signal: controller.signal }));
});

test("oracle: size, linear memory, input and output fail separately, even if telemetry fails", async () => {
  const grow = await fixture(buildSyntheticRocWasmBytes({}, { initBody: [0,0x41,1,0x40,0,0x0b] }));
  await refused("memory", grow, host({}, { budget: { pages: 1 } }));
  assert.equal((await runIsolated(grow, host({}, { budget: { pages: 2 } }))).metering.memoryBytes, 131072);
  const input = await fixture();
  await refused("size", input, host({}, { budget: { moduleBytes: original.length - 1 } }));
  await refused("input", { ...input, actions: [{ op: "input", text: "é", participant: 1 }] },
    host({}, { budget: { inputBytes: 1 } }));
  await refused("outputBytes", input, host({}, { budget: { outputBytes: 1 }, observe() { throw Error(); } }));
});

test("oracle: explicit graph.get, verified offline replay, no access via can-ask and bounded host work", async () => {
  const blob = encode("a pinned graph object"), ref = digest(blob), scope = { op: "graph.get", ref };
  const wants = JSON.stringify({ requests: [{ id: "r1", cap: "graph.get", args: { ref } }] });
  const bytes = buildSyntheticRocWasmBytes({}, { wants });
  const input = { ...await fixture(bytes, { priv: { ...priv, askedFor: [scope] } }),
    actions: [{ op: "effects" }, { op: "snapshot" }] };
  const grants = new Set([ref]);
  const online = await runIsolated(input, host({ blob }, { grants }));
  assert.equal(online.ok, true, online.reason);
  assert.deepEqual(online.events, [{ id: "r1", ref, bytes: blob }]);
  assert.equal(online.metering.bandwidthBytes, blob.length);
  assert.equal(JSON.stringify(online.metering).includes(ref), false);
  const offline = await runIsolated({ ...input, replay: online.events }, host({}, { grants }));
  assert.deepEqual(offline.results, online.results);
  assert.equal(offline.metering.bandwidthBytes, 0);
  await refused("replay", { ...input, replay: [] }, host({ blob }, { grants }));
  await refused("bad_content", input, host({ blob: encode("wrong") }, { grants }));
  await refused("capability", await fixture(bytes, {
    priv: { askedFor: [], canAskFor: [scope], noAdditional: false },
  }), host({ blob }, { grants }));
  await refused("bandwidthBytes", input, host({ blob }, { grants, budget: { bandwidthBytes: blob.length - 1 } }));
  await refused("unavailable", input, host({ blob, ignoreRange: true }, { grants }));
  await refused("bad_range", input, host({ blob, truncate: true }, { grants }));
  await refused("capability", await fixture(bytes, {
    priv: { ...priv, askedFor: [{ ...scope, conditions: { maxBytes: 1 } }] },
  }), host({ blob }, { grants }));
  await refused("effects", input, host({ blob }, { grants, budget: { effects: 0 } }));
  const live = host({ hang: true }, { grants, budget: { timeMs: 1200 } });
  const hung = await refused("time", input, live);
  assert.equal(hung.metering.effects, 1);
  assert.equal(await live.exitCode, 1, "watchdog terminated pending I/O");
});

test("oracle: malformed wants and subscriptions are refused before execution continues", async () => {
  for (const wants of ["{", "null", "[]", "1", "true", '"empty"', '{"subscribe":{}}', '{"requests":null}']) {
    await refused("wants", await fixture(buildSyntheticRocWasmBytes({}, { wants })));
  }
  for (const name of ["time.tick", "time.tick:", "time.tick:0", "time.tick:-1"]) {
    const wants = JSON.stringify({ subscribe: [name] });
    await refused("capability", await fixture(buildSyntheticRocWasmBytes({}, { wants })));
  }
});

test("oracle: only a subscribed host tick can advance time and replay receives identical explicit inputs", async () => {
  const input = await fixture();
  const tick = { op: "tick", interval: 50, now: 1234 };
  const actions = [tick, { op: "records" }];
  const plain = await WebWasmApp.instantiate(original, input.seed);
  plain.sendHostEvent({ cap: "time.tick", interval: tick.interval, now: tick.now });
  const run = await runIsolated({ ...input, actions }, host());
  assert.deepEqual(run.results, [plain.recordsRaw()]);
  assert.equal(run.metering.effects, 1);
  const replay = await runIsolated({ ...input, actions, replay: run.events }, host());
  assert.deepEqual(replay.results, run.results);
  assert.equal(replay.metering.fuel, run.metering.fuel);
  await refused("capability", { ...input, actions: [{ ...tick, interval: 1 }] });
  await refused("input", { ...input, actions: [tick, { ...tick, now: tick.now - 1 }] });
  await refused("effects", { ...input, actions }, host({}, { budget: { effects: 0 } }));
});
