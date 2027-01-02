import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { Worker } from "node:worker_threads";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { loadBootPack, publishBootPack, serveBootPack } from "../graph/boot.mjs";
import { storeChunkedObject } from "../graph/chunks.mjs";
import { graphPageSnapshot } from "../player/graph-pages.mjs";
import { createPullSource, pullResponse, webPull } from "../graph/read-pull.mjs";
import { MAX_ANSWER } from "../player/graph-read.mjs";
import { READ_WINDOW } from "../player/graph-stream.mjs";
import { createRunMeter } from "../player/run-metering.mjs";
import { instrument } from "../player/isolation/instrument.mjs";
import { captureDemo, verifyDemo } from "../player/isolation/release-demo.mjs";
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
    0x41,0, 0x41,0, 0xfd,0x09,2,0xa8,0x1f, // load32_splat offset=4008
    0xfd,0x58,0,0xff,0x12,3, // store8_lane offset=2431, lane byte resembles loop
  ];
  // Each form consumes its own exact operands. Compare the fuel delta
  // to the number of opcodes, independent of immediate or LEB width.
  const v = [0x20,1];
  const pairs = [0x0e,0x73,0x77,0x8e,0x97,0x23,0x24,0x25,0x28,0x2c,0x37,0x38,0x3a,0x3b,0x4f,0x51,0x66,0x79,0x86,0xb1,0xb5,0xce,0xd1,0xd5,0xd6,0xd7,0xd8,0xd9];
  const unary = [0x63,0xc0,0xc1,0xc4,0x4d,0x53,0x64,0x83,0x84,0x89,0xa3,0xa4,0xa7,0xa9,0xc7,0xc9];
  const shifts = [0x6b,0x6c,0x6d,0x8b,0x8c,0x8d,0xac,0xcb,0xcc,0xcd];
  const code = op => op < 128 ? [0xfd,op] : [0xfd,op,1];
  const forms = [
    [3, [0x41,1, 0xfd,0x0f, 0x1a]],
    [3, [0x41,0, ...v, 0xfd,0x5b,3,0x80,1,1]],
    [3, [0x41,1, 0xfd,0x10, 0x1a]],
    [3, [0x41,0, 0xfd,0x07,0,0x8c,1, 0x1a]],
    // Roc also emits load16_splat and load16_lane. Treat the offset,
    // alignment and lane as immediate bytes, even when they look like ops.
    [3, [0x41,0, 0xfd,0x08,1,0x83,3, 0x1a]],
    [4, [0x41,0, ...v, 0xfd,0x55,1,0x83,3,3, 0x1a]],
    // Bomber Arena emits load64_splat. Both the alignment and last
    // offset byte resemble loop opcodes, but neither consumes fuel.
    [3, [0x41,0, 0xfd,0x0a,3,0x83,3, 0x1a]],
    [4, [...v, 0x41,1, 0xfd,0x1a,3, 0x1a]],
    [4, [0x41,0, ...v, 0xfd,0x54,0,0x80,1,0x0c, 0x1a]],
    [4, [0x41,0, ...v, 0xfd,0x57,3,0x80,1,1, 0x1a]],
    [3, [0x41,0, ...v, 0xfd,0x59,1,0x80,1,3]],
    ...pairs.map(op => [4, [...v, ...v, ...code(op), 0x1a]]),
    ...unary.map(op => [3, [...v, ...code(op), 0x1a]]),
    ...shifts.map(op => [4, [...v, 0x41,1, ...code(op), 0x1a]]),
  ];
  const extra = forms.flatMap(([, bytes]) => bytes);
  const base = await runIsolated(await fixture(body(...copy)), host());
  assert.ok(base.ok, base.reason);
  const run = await runIsolated(await fixture(body(...copy, ...extra)), host());
  assert.ok(run.ok, run.reason);
  assert.equal(run.metering.fuel - base.metering.fuel, forms.reduce((n, [cost]) => n + cost, 0));
  await refused("fuel", await fixture(body(...copy, ...extra, 3,0x40,0x0c,0,0x0b)),
    host({}, { budget: { fuel: 1000 } }));
  // Unobserved load8x8_s and i32x4.gt_u remain outside this profile.
  await refused("profile", await fixture(body(0x41,0, 0xfd,0x01,1,0, 0x1a)));
  await refused("profile", await fixture(body(...v, ...v, ...code(0x3c), 0x1a)));
  // v128.not is emitted by a shipped module. Keep the negative
  // boundary on unobserved, well-typed integer and float operations.
  for (const op of [0x60, 0xe0]) // i8x16.abs, f32x4.abs
    await refused("profile", await fixture(body(...v, ...code(op), 0x1a)));
});

test("oracle: the compiler weight limit includes every generated control block", () => {
  // Exactly 4096 locals. Independent block count includes the injected
  // grow check. Nops and bulk debits must not add any control frames.
  const limit = Math.floor(12_000_000 / 4097);
  const body = (blocks, ...ops) => buildSyntheticRocWasmBytes({}, {
    initBody: [1,0x80,0x20,0x7f, ...Array(blocks).fill([2,0x40,0x0b]).flat(),
      ...Array(limit + 1).fill(1), ...ops, 0x41,1,0x0b],
  });
  for (const [extra, ops] of [
    [0, []],
    [0, [0x41,0,0x41,0,0x41,0,0xfc,11,0]], // memory.fill
    [1, [0x41,0,0x40,0,0x1a]], // memory.grow and drop
    [2, [0x41,0,0x40,0,0x1a, 0x41,0,0x40,0,0x1a]],
  ]) {
    const blocks = limit - extra;
    assert.ok(WebAssembly.validate(instrument(body(blocks, ...ops), 1)));
    assert.throws(() => instrument(body(blocks + 1, ...ops), 1), { code: "size" });
  }
});

test("oracle: fuel reaches zero exactly and an unpaid bulk write never executes", async () => {
  // Pay four instructions plus three bytes, then const and end.
  const wasm = buildSyntheticRocWasmBytes({}, {
    initBody: [0, 0x41,0,0x41,37,0x41,3,0xfc,11,0, 0x41,1,0x0b],
  });
  const { instance: { exports: ex } } = await WebAssembly.instantiate(instrument(wasm, 1));
  const target = new Uint8Array(ex.memory.buffer, 0, 3);
  target.fill(19);
  ex._id_fuel.value = 6n;
  assert.throws(() => ex.web_init(0n), WebAssembly.RuntimeError);
  assert.equal(ex._id_fuel.value, -1n);
  assert.deepEqual([...target], [19,19,19]);
  ex._id_fuel.value = 9n;
  assert.equal(ex.web_init(0n), 1);
  assert.equal(ex._id_fuel.value, 0n);
  assert.deepEqual([...target], [37,37,37]);
  // A trap authored by the guest with ample fuel remains a guest fault.
  const guest = await fixture(buildSyntheticRocWasmBytes({}, {
    initBody: [0,0x41,1,0x41,0,0x6e,0x0b],
  }));
  await refused("guest", guest);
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

async function rangeFixture(size = 384 << 10) {
  const content = new Uint8Array(size).fill(83);
  // Distinct payloads on either side of the CDC boundary.
  content.fill(105, 256 << 10);
  const nodes = new Map(), chunks = new Map(), sizes = [];
  const store = {
    putNode(id, file, data) { nodes.set(id, data); },
    getNode: id => nodes.get(id),
    putChunk(hash, data) { sizes.push(data.length); chunks.set(hash, data); },
    getChunk: hash => chunks.get(hash),
    getFragment: (hash, offset, n) => chunks.get(hash).slice(offset, offset + n),
  };
  const maxObjectBytes = content.length;
  const { id: ref, file } = await storeChunkedObject([content], store, { maxBytes: maxObjectBytes });
  if (size) assert.ok(sizes.length > 1 && sizes[0] > MAX_ANSWER);
  const source = createPullSource({ authorize: id => id === ref, lookup: () => ({ store, file }), maxObjectBytes });
  const scope = { op: "graph.get", ref }, grants = new Set([ref]);
  const range = { ref, start: 0, end: content.length };
  const budget = { source: "worker-read", timeMs: 15000, inputBytes: 1 << 20, effects: 32 };
  const publicGraph = { policy: "viewer-v1", pull: source,
    resolve: ({ app, publisher, object }) => app === "fixture" && publisher === "probe" && object === ref
      ? { visibility: "public", file } : null };
  const input = async (args = [range], rounds = 1, scopes = [scope]) => {
    const requests = args.map((item, i) => ({ id: "read" + i, cap: "graph.get", args: item }));
    const bytes = buildSyntheticRocWasmBytes({}, { wants: JSON.stringify({ requests }), reuseInput: true });
    return { ...await fixture(bytes, { priv: { ...priv, askedFor: scopes } }),
      actions: [...Array.from({ length: rounds }, () => ({ op: "effects" })), { op: "records" }] };
  };
  const policy = (graph = {}, limits = {}, extra = {}) => host({}, {
    grants, budget: { ...budget, ...limits }, publicGraph: { ...publicGraph, ...graph }, ...extra,
  });
  return { content, sizes, file, source, ref, range, input, policy, scope, budget, publicGraph };
}

test("empty scalar reads check existence, identity and policy over HTTP, locally and offline", async () => {
  const blob = new Uint8Array(), row = bootFile("empty", blob);
  for (const ref of [row.object, row.file.hash]) {
    const wants = JSON.stringify({ requests: [{ id: "r1", cap: "graph.get", args: { ref } }] });
    const input = { ...await fixture(buildSyntheticRocWasmBytes({}, { wants }),
      { priv: { ...priv, askedFor: [{ op: "graph.get", ref }] } }), actions: [{ op: "effects" }, { op: "snapshot" }] };
    const grants = new Set([ref]);
    const graph = { policy: "empty-v1", resolve: () => ({ visibility: "public", file: row.file }) };
    const run = (worker, extra = {}, request = input) =>
      runIsolated(request, host(worker, { grants, publicGraph: { ...graph, ...extra } }));
    const live = await run({ blob });
    assert.ok(live.ok, live.reason);
    const { scalar, ...event } = live.events[0];
    assert.deepEqual(event, { id: "r1", ref, bytes: blob });
    assert.ok(scalar && live.journalRef);
    assert.equal(live.metering.bandwidthBytes, 0);
    assert.equal(live.metering.effects, 1);
    assert.deepEqual((await run({ blob, undeclared: true })).events, live.events);
    assert.equal((await run({ blob: encode("wrong"), undeclared: true })).reason, "bad_range");
    const local = await run({ hang: true }, { local: () => blob });
    assert.deepEqual(local.events, live.events);
    const request = { ...input, replay: live.events };
    const offline = { replayRef: live.journalRef, local: assert.fail };
    const played = await run({ hang: true }, offline, request);
    assert.deepEqual(played.results, live.results);
    assert.deepEqual(played.events, live.events);
    assert.equal((await run({}, { ...offline, resolve: () => null }, request)).reason, "capability");
    assert.equal((await run({ missing: true })).events[0].error, "not_found");
    assert.equal((await run({ blob, unsatisfied: true })).events[0].error, "unavailable");
    assert.equal((await run({ blob: encode("wrong") })).reason, "bad_range");
    assert.equal((await run({ blob: encode("wrong"), declaredEmpty: true })).reason, "bad_range");
  }
});

test("equal range endpoints deliver one verified empty frame and replay without transport", async () => {
  for (const size of [0, 384 << 10]) {
    const { ref, file, source, input, policy } = await rangeFixture(size);
    for (const offset of size ? [0, 7, size] : [0]) {
      const request = await input([{ ref, start: offset, end: offset }]);
      const calls = [];
      const live = await runIsolated(request, policy({ pull: (query, signal) => {
        calls.push(query.kind);
        return source(query, signal);
      } }));
      assert.ok(live.ok, live.reason);
      assert.deepEqual(calls, ["manifest"]);
      assert.equal(live.events.length, 1);
      const entry = live.events[0];
      assert.equal(entry.offset, offset);
      assert.equal(entry.binding.object, ref);
      assert.equal(entry.binding.content, file.hash);
      assert.equal(entry.binding.start, offset);
      assert.equal(entry.binding.end, offset);
      assert.deepEqual(entry.bytes, new Uint8Array());
      assert.equal(live.metering.verifiedChunks, 0);
      assert.equal(live.metering.effects, 1);
      const replay = { ...request, replay: live.events };
      const offline = { pull: assert.fail, replayRef: live.journalRef };
      const played = await runIsolated(replay, policy(offline, { bandwidthBytes: 0 }));
      assert.deepEqual(played.results, live.results);
      assert.deepEqual(played.events, live.events);
      await refused("capability", replay, policy({ ...offline, resolve: () => null }));
      await refused("replay", { ...replay, replay: [] }, policy(offline));
      await refused("replay", { ...replay, replay: [...live.events, entry] }, policy(offline));
    }
    await refused("bad_range", await input([{ ref, start: size + 1, end: size + 1 }]), policy());
    await refused("bad_content", await input([{ ref, start: 0, end: 0 }]), policy({
      async pull(query, signal) {
        const frame = await source(query, signal);
        frame.bytes[0] ^= 1;
        return frame;
      },
    }));
  }
});

test("oracle: a Roc Worker consumes exact verified frames, including after interruption and offline", async t => {
  const { content, sizes, file, source, ref, range, input, policy, budget } = await rangeFixture();
  const expected = [];
  let offset = 0;
  for (const size of sizes) {
    const end = offset + size;
    while (offset < end) {
      const bytes = content.slice(offset, Math.min(end, offset + MAX_ANSWER));
      expected.push({ cap: "result", id: "read0", ok: true, value: {
        object: ref, ref: file.hash, offset, size: bytes.length, done: offset + bytes.length === content.length,
        encoding: "base64", data: Buffer.from(bytes).toString("base64"),
      } });
      offset += bytes.length;
    }
  }
  const request = await input([range], expected.length);
  // Independent oracle: run the guest directly on events built from the
  // original bytes. Its accumulator includes every byte of every event.
  const plain = await WebWasmApp.instantiate(request.bytes, request.seed);
  for (const event of expected) plain.sendHostEvent(event);
  const oracle = plain.recordsRaw();
  const meter = createRunMeter({ appId: "fixture", buildSha256: sha(request.bytes),
    variantHash: hash, cache: "cold", source: budget.source });
  let lost = 0, calls = 0;
  const web = webPull("https://id.test/internal/read", async (url, options) => {
    calls++;
    const q = new URL(url).searchParams;
    if (!lost && q.get("kind") === "chunk" && Number(q.get("offset")) > 0) {
      lost = Number(q.get("count"));
      throw Error("interrupted");
    }
    return pullResponse(new Request(url, options), source);
  });
  const online = await runIsolated(request, policy({ pull: web }, {}, { observe: meter.observe }));
  assert.equal(online.ok, true, online.reason);
  assert.deepEqual(online.results, [oracle]);
  assert.deepEqual(new Uint8Array(Buffer.concat(online.events.map(e => e.bytes))), content);
  assert.deepEqual(online.events.map(e => e.offset), expected.map(e => e.value.offset));
  assert.ok(online.events.every(e => e.binding.object === ref && e.binding.content === file.hash));
  const m = online.metering;
  assert.ok(lost > 0);
  assert.equal(m.retries, 1);
  assert.equal(m.pulls, calls);
  assert.equal(m.effects, expected.length);
  assert.equal(m.verifiedChunks, sizes.length);
  assert.equal(m.bandwidthBytes, m.dataBytes + m.metadataBytes + lost);
  assert.equal(meter.read().receipts[0].verifiedChunks, sizes.length);
  assert.equal(JSON.stringify(meter.read()).includes(ref), false);
  const native = await runIsolated(request, policy());
  assert.deepEqual(native.results, online.results);
  assert.deepEqual(native.events, online.events);
  const playback = { ...request, replay: online.events };
  const retained = { pull: undefined, replayRef: online.journalRef };
  const offline = await runIsolated(playback, policy(retained));
  assert.deepEqual(offline.results, [oracle]);
  assert.deepEqual(offline.events, online.events);
  assert.equal(offline.metering.pulls, 0);
  assert.equal(offline.metering.bandwidthBytes, 0);
  await refused("replay", playback, policy());
  await refused("replay", playback, policy({ ...retained, policy: "different-viewer" }));
  await refused("capability", playback, policy({ ...retained, resolve: () => ({ visibility: "private", file }) }));
  const corrupt = structuredClone(online.events);
  corrupt[1].bytes[0] ^= 1;
  await refused("replay", { ...request, replay: corrupt }, policy(retained));
  corrupt[1].ref = digest(corrupt[1].bytes);
  const forged = await refused("replay", { ...request, replay: corrupt }, policy(retained));
  assert.equal(forged.metering.inputBytes, 0);
  t.diagnostic(JSON.stringify({ payload: content.length, frames: expected.length, ...m }));
});

test("oracle: dropping the entire range journal and the effect step cannot satisfy a retained pin", async t => {
  const { input, policy, ref } = await rangeFixture();
  const request = await input([{ ref, start: 1, end: 4 }]);
  const live = await runIsolated(request, policy());
  assert.ok(live.ok && live.journalRef && live.events.length === 1);
  const pull = t.mock.fn(assert.fail), resolve = t.mock.fn(assert.fail);
  const truncated = { ...request, actions: [{ op: "records" }], replay: [] };
  const pinned = { pull, resolve, replayRef: live.journalRef };
  const result = await refused("replay", truncated, policy(pinned));
  assert.equal(result.metering.bandwidthBytes, 0);
  // Preflight refusals happen before a worker reports transfer counters.
  const openPermissions = t.mock.fn(assert.fail);
  await refused("replay", request, policy(pinned, {}, { openPermissions }));
  await refused("replay", truncated, policy({ ...pinned, replayRef: "bad-pin" }));
  assert.equal(openPermissions.mock.callCount(), 0);
  assert.equal(pull.mock.callCount(), 0);
  assert.equal(resolve.mock.callCount(), 0);
});

test("oracle: a short range never releases a bad fragment or reads outside the grant", async () => {
  const { ref, sizes, source, input, policy, file, range } = await rangeFixture();
  const request = await input([{ ref, start: 2, end: 9 }]);
  const result = await runIsolated(request, policy());
  assert.equal(result.ok, true, result.reason);
  assert.equal(result.events[0].bytes.length, 7);
  assert.equal(result.metering.dataBytes, sizes[0]);
  assert.equal(result.metering.verifiedChunks, 1);
  const bad = await refused("bad_content", request, policy({ async pull(q, signal) {
    const frame = await source(q, signal);
    if (q.kind === "chunk" && q.offset > 0) frame.bytes[0] ^= 1;
    return frame;
  } }));
  assert.equal(bad.metering.inputBytes, 0);
  assert.equal(bad.metering.verifiedChunks, 0);
  let active = true;
  const revoked = await refused("capability", request, policy({
    resolve: () => ({ visibility: active ? "public" : "secret", file }),
    async pull(q, signal) {
      const frame = await source(q, signal);
      if (q.kind === "chunk" && q.offset + q.count === frame.length) active = false;
      return frame;
    },
  }));
  assert.equal(revoked.metering.inputBytes, 0);
  await refused("capability", request, host({}, { grants: new Set([ref]) }));
  await refused("capability", request, policy({}, {}, { grants: new Set() }));
  await refused("capability", await input([range], 1, []), policy());
  await refused("capability", await input([{ ...range, endpoint: "https://other.invalid" }]), policy());
  await refused("bad_range", request, policy({}, { maxObjectBytes: file.size - 1 }));
  await refused("maxOpen", await input([range, range]), policy({}, { maxOpen: 1 }));
  await refused("inFlightBytes", request, policy({}, { inFlightBytes: READ_WINDOW - 1 }));
  await refused("bandwidthBytes", request, policy({}, { bandwidthBytes: sizes[0] - 1 }));
  await refused("effects", await input([range], 2), policy({}, { effects: 1 }));
  await refused("outputBytes", await input(), policy({}, { outputBytes: MAX_ANSWER - 1 }));
  await refused("inputBytes", await input(), policy({}, { inputBytes: MAX_ANSWER }));
});

test("oracle: scalar and streamed requests share transfer limits and replay in guest order", async () => {
  const { ref, input, budget, publicGraph, scope } = await rangeFixture();
  const blob = encode("scalar first"), scalar = digest(blob);
  const request = await input([{ ref: scalar }, { ref, start: 3, end: 19 }], 1,
    [{ op: "graph.get", ref: scalar }, scope]);
  const mixed = (limits = {}, offline = {}) => host({ blob }, {
    grants: new Set([ref, scalar]), budget: { ...budget, ...limits },
    publicGraph: { ...publicGraph, ...offline,
      resolve: context => context.object === scalar ? { visibility: "public" } : publicGraph.resolve(context) },
  });
  const online = await runIsolated(request, mixed());
  assert.equal(online.ok, true, online.reason);
  const { dataBytes, metadataBytes, bandwidthBytes } = online.metering;
  assert.equal(bandwidthBytes, blob.length + dataBytes + metadataBytes);
  assert.deepEqual(online.events[0], { id: "read0", ref: scalar, bytes: blob });
  assert.equal(online.events[1].binding.object, ref);
  await refused("bandwidthBytes", request, mixed({ bandwidthBytes: bandwidthBytes - 1 }));
  const offline = await runIsolated({ ...request, replay: online.events },
    mixed({ bandwidthBytes: 0 }, { pull: undefined, replayRef: online.journalRef }));
  assert.deepEqual(offline.results, online.results);
  assert.equal(offline.metering.bandwidthBytes, 0);
});

test("oracle: an aborted Worker withdraws the host's outstanding pull", async () => {
  const { input, policy } = await rangeFixture();
  const release = new AbortController();
  let aborted = false;
  const blocked = policy({ pull: (_, signal) => new Promise((_, reject) => {
    signal.addEventListener("abort", () => { aborted = true; reject(Error("cancelled")); }, { once: true });
    release.abort();
  }) }, {}, { releaseSignal: release.signal });
  const result = await refused("revoked", await input(), blocked);
  assert.equal(aborted, true);
  assert.equal(result.metering.partial, true);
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

test("oracle: a retained demo needs a pinned graph ID, the exact release and fresh admission on every pass", async () => {
  const plan = { seed: "13", actions: [{ op: "input", participant: 1, text: "<span>go</span>" },
    { op: "touch", participant: 2, text: "left" }] };
  const offline = buildSyntheticRocWasmBytes({}, { wants: "{}" });
  await assert.rejects(captureDemo(await fixture(), host(), plan), /capability/);
  for (const route of ["service-roc", "reviewed", "first-party"]) {
    const approval = { route, approval: hash };
    const input = await fixture(offline, approval);
    const demo = await captureDemo(input, host(), plan);
    assert.equal(digest(demo.object.bytes), demo.object.file.hash);
    assert.equal(demo.summary.touchCommands, 1);
    assert.equal(JSON.stringify(demo.summary).includes("<span>"), false);
    const { id, bytes } = demo.object;
    const renewed = await fixture(offline, { ...approval, expires: Date.now() + 45_000 });
    const verified = await verifyDemo(renewed, host(), id, bytes);
    assert.deepEqual(verified.summary, demo.summary);
    assert.ok(verified.summary.started && verified.summary.restored && verified.summary.replayed);
    assert.equal(verified.metering.length, 3);
    for (const receipt of verified.metering) {
      assert.equal(receipt.bandwidthBytes, 0);
      assert.ok(receipt.fuel > 0 && receipt.outcome === "complete");
    }
    const corrupt = bytes.slice();
    corrupt[corrupt.length - 1] ^= 1;
    await assert.rejects(verifyDemo(input, host(), id, corrupt), /demo-identity/);
    for (const changed of [{ publisher: "other" }, { app: "elsewhere" },
      { libraries: [{ id: "priv", sha256: hash }] },
      route === "service-roc" ? { build: sha("moved") } : { approval: sha("moved") }]) {
      const moved = await fixture(offline, { ...approval, ...changed });
      await assert.rejects(verifyDemo(moved, host(), id, bytes), /demo-release/);
    }
    await assert.rejects(verifyDemo({ ...input, signature: new Uint8Array(64) }, host(), id, bytes), /admission/);
    await assert.rejects(verifyDemo({ ...input, bytes: Uint8Array.of(0) }, host(), id, bytes), /artifact/);
    let calls = 0;
    await assert.rejects(verifyDemo(input, host({}, { status: () => ++calls < 3 ? "active" : "hidden" }),
      id, bytes), /revoked/);
    assert.equal(calls, 3);
  }
});

test("oracle: authored offline demos cannot inject restores, network effects or an unbounded seed", async () => {
  const input = await fixture();
  const actions = [{ op: "input", participant: 1, text: "left" }];
  for (const seed of [-1, "00", "18446744073709551616", "1.2"]) {
    assert.throws(() => captureDemo(input, host(), { seed, actions }), /demo-input/);
  }
  for (const op of ["effects", "restore", "tick", "snapshot", "view"]) {
    assert.throws(() => captureDemo(input, host(), { seed: "1", actions: [{ ...actions[0], op }] }), /demo-input/);
  }
  assert.throws(() => captureDemo(input, host(), { seed: "1", actions: [] }), /demo-input/);
  await assert.rejects(verifyDemo(input, host(), "bad", new Uint8Array(262145)), /demo-size/);
  await assert.rejects(captureDemo(input, host({}, { budget: { fuel: 1 } }), { seed: "1", actions }), /fuel/);
});

function bootContext(resources, extra = {}) {
  const signer = { role: "publisher", actor: "release", issued: Date.now(), key: key.privateKey };
  const trust = { ...signer, key: key.publicKey };
  return { signer, trust, authorize: () => "public",
    resolve: ref => resources.find(row => row.object === ref || row.file.hash === ref)?.file,
    read: hash => resources.find(row => row.file.hash === hash)?.bytes, ...extra };
}

function bootFile(label, bytes) {
  const file = { kind: "file", format: "bytes", label, hash: digest(bytes), size: bytes.length, sources: [] };
  return { file, object: descriptor(file), bytes };
}

async function publishScalar(extra = {}) {
  const blob = encode("observed"), first = bootFile("first", blob), ref = first.file.hash;
  const second = bootFile("second", encode("listed"));
  const wants = JSON.stringify({ requests: [{ id: "r1", cap: "graph.get", args: { ref } }] });
  const release = await fixture(buildSyntheticRocWasmBytes({}, { wants }),
    { priv: { ...priv, askedFor: [{ op: "graph.get", ref }] } });
  const policy = host({ blob }, { grants: new Set([ref]) });
  const options = bootContext([first, second], { release, host: policy, authorRefs: [ref, first.object, second.object],
    ...extra });
  const pack = await publishBootPack(options);
  const server = { ...options, ...pack, variant: pack.plan.variant };
  const client = { ...server, store: new Map(), request: missing => serveBootPack(missing, server) };
  return { first, second, ref, release, policy, server, client };
}

test("boot publication watches the admitted Worker and keeps late reads live", async () => {
  const { first, second, ref, release, server, client } = await publishScalar();
  assert.equal(server.evidence.trace.find(row => row.ref === ref).observed, true);
  assert.equal(server.evidence.trace.find(row => row.ref === ref).listed, true);
  assert.equal(server.evidence.trace.find(row => row.ref === second.object).observed, false);
  assert.equal(server.evidence.completeClosure, false);
  assert.equal(server.bundle.manifest.items.length, 2);
  assert.ok(server.bundle.manifest.items.every(row => row.codec === "brotli"));
  const cold = await loadBootPack(client);
  assert.equal(cold.transfer.requests, 1);
  assert.equal(cold.transfer.bootPackBytes, server.bundle.bytes.length);
  assert.deepEqual(client.store.get(ref), first.bytes);
  const warm = await loadBootPack({ ...client, request: assert.fail });
  assert.equal(warm.transfer.requests, 0);
  assert.equal(warm.transfer.cacheHits, 2);
  const local = await loadBootPack({ ...client, store: new Map(), local: server.read, request: assert.fail });
  assert.deepEqual(local.transfer, warm.transfer);
  client.store.get(ref).fill(0);
  const partial = await loadBootPack({ ...client, request(ids) {
    assert.deepEqual(ids, [first.object]);
    return client.request(ids);
  } });
  assert.equal(partial.transfer.cacheHits, 1);
  assert.equal(partial.transfer.requests, 1);
  assert.ok(partial.transfer.bootPackBytes < cold.transfer.bootPackBytes);

  const input = { ...release, actions: [{ op: "effects" }, { op: "view" }] };
  const graph = { policy: "fixture", resolve: () => ({ visibility: "public" }), local: id => client.store.get(id) };
  const run = (publicGraph, worker = {}, request = input) =>
    runIsolated(request, host(worker, { publicGraph, grants: new Set([ref]) }));
  const packed = await run(graph);
  assert.equal(packed.ok, true, packed.reason);
  assert.equal(packed.metering.bandwidthBytes, 0);
  assert.equal(packed.metering.effects, 1);
  assert.deepEqual(packed.events[0].bytes, first.bytes);
  const late = await run({ ...graph, local: () => undefined }, { blob: first.bytes });
  assert.equal(late.metering.bandwidthBytes, first.bytes.length);
  assert.deepEqual(late.results, packed.results);
  assert.equal((await run({ ...graph, local: () => second.bytes })).reason, "bad_content");
  assert.equal((await run({ ...graph, resolve: () => null })).reason, "capability");
  const replay = await run({ ...graph, local: assert.fail }, {}, { ...input, replay: packed.events });
  assert.deepEqual(replay.results, packed.results);
});

test("boot extraction enforces exact missing set, source, signature, live classification and total budget", async () => {
  const { server, client, first, second, ref } = await publishScalar();
  const rejected = async (overrides, code) => {
    await assert.rejects(loadBootPack({ ...client, ...overrides }), { code });
    assert.equal(client.store.size, 0);
  };
  await rejected({ variant: { ...client.variant, appId: "moved" } }, "release");
  await rejected({ plan: { ...client.plan, rows: [] } }, "release");
  await rejected({ authorize: () => "scoped", request: assert.fail }, "forbidden");
  await rejected({ budget: { outputBytes: first.bytes.length }, request: assert.fail }, "budget");
  await rejected({ request: () => serveBootPack([first.object], server) }, "response");
  await rejected({ request: async ids => {
    const reply = await client.request(ids);
    const bytes = new Uint8Array(await reply.arrayBuffer());
    bytes[bytes.length - 1] ^= 1;
    return new Response(bytes, { headers: reply.headers });
  } }, "content");
  await rejected({ request: async ids => {
    const reply = await client.request(ids);
    const receipt = JSON.parse(reply.headers.get("x-id-bundle-receipt"));
    receipt.record.issued++;
    reply.headers.set("x-id-bundle-receipt", JSON.stringify(receipt));
    return reply;
  } }, "signature");
  let allowed = true;
  await rejected({ authorize: () => allowed ? "public" : false,
    request(ids) { allowed = false; return client.request(ids); } }, "forbidden");
  await assert.rejects(serveBootPack([ref], server), { code: "membership" });
  client.store.set(ref, first.bytes);
  await assert.rejects(loadBootPack({ ...client, request: () => serveBootPack([first.object], server) }),
    { code: "membership" });
  assert.equal(client.store.has(second.object), false);
  await loadBootPack(client);
  await assert.rejects(loadBootPack({ ...client, authorize: () => false }), { code: "forbidden" });
  await assert.rejects(publishScalar({ authorize: () => false, read: assert.fail }), { code: "forbidden" });
  await assert.rejects(publishScalar({ resolve: () => second.file }), { code: "descriptor" });
  await assert.rejects(publishScalar({ host: host({}, { grants: new Set() }) }), { code: "capability" });
  const privatePack = await publishScalar({ scope: "account", authorize: () => "scoped" });
  await assert.rejects(loadBootPack({ ...privatePack.client, scope: "other" }), { code: "forbidden" });
  await loadBootPack(privatePack.client);
});

test("boot range observation pins the complete chunked object, never a slice or chunk hash", async () => {
  const { content, ref, file, input, policy } = await rangeFixture();
  const release = await input([{ ref, start: 2, end: 22 }]);
  const options = bootContext([{ object: ref, file, bytes: content }]);
  const pack = await publishBootPack({ ...options, release, host: policy() });
  assert.deepEqual(pack.evidence.trace.map(item => [item.object, item.content]), [[ref, file.hash]]);
  const server = { ...options, ...pack, variant: pack.plan.variant };
  const store = new Map();
  await loadBootPack({ ...server, store, request: ids => serveBootPack(ids, server) });
  assert.deepEqual(store.get(file.hash), content);
  assert.ok(store.size > 3);
  assert.equal((await loadBootPack({ ...server, store, request: assert.fail })).transfer.requests, 0);
  const empty = await publishBootPack({ ...options, host: host(), release: await fixture() });
  assert.equal(empty.bundle, null);
  assert.equal((await loadBootPack({ ...options, ...empty, variant: empty.plan.variant, store,
    request: assert.fail })).transfer.requests, 0);
});

test("a scalar descriptor binds identity, content, classification and exact replay", async () => {
  const bytes = encode("a signed reference"), row = bootFile("message", bytes);
  const ref = row.object;
  const wants = JSON.stringify({ requests: [{ id: "r1", cap: "graph.get", args: { ref } }] });
  const release = await fixture(buildSyntheticRocWasmBytes({}, { wants }),
    { priv: { ...priv, askedFor: [{ op: "graph.get", ref }] } });
  const input = { ...release, actions: [{ op: "effects" }, { op: "view" }] };
  const graph = { policy: "scoped", resolve: () => ({ visibility: "public", file: row.file }) };
  const run = (extra = {}, worker = {}, request = input) => runIsolated(request,
    host(worker, { publicGraph: { ...graph, ...extra }, grants: new Set([ref]) }));
  const cold = await run({}, { blob: bytes });
  assert.equal(cold.ok, true, cold.reason);
  assert.equal(cold.events.length, 1);
  const { scalar, ...entry } = cold.events[0];
  assert.deepEqual(entry, { id: "r1", ref, bytes });
  assert.ok(scalar && cold.journalRef);
  const local = id => {
    assert.equal(id, row.file.hash);
    return bytes;
  };
  const held = await run({ local });
  assert.equal(held.metering.bandwidthBytes, 0);
  assert.deepEqual(held.results, cold.results);
  const replay = await run({ local: assert.fail, replayRef: cold.journalRef }, {}, { ...input, replay: cold.events });
  assert.deepEqual(replay.results, cold.results);
  const pack = await publishBootPack({ ...bootContext([row]), release,
    host: host({ blob: bytes }, { grants: new Set([ref]), publicGraph: graph }) });
  assert.equal(pack.evidence.trace[0].content, row.file.hash);
  assert.equal(pack.plan.rows[0].object, ref);
  for (const visibility of ["private", "internal", "secret", undefined]) {
    const denied = await run({ resolve: () => ({ visibility, file: row.file }), local: assert.fail });
    assert.equal(denied.reason, "capability");
  }
  const other = { ...row.file, label: "substitute" };
  assert.equal((await run({ resolve: () => ({ visibility: "public", file: other }), local })).reason, "bad_content");
  let reads = 0;
  const revoked = await run({ resolve: () => ++reads === 1 ? graph.resolve() : null, local });
  assert.equal(revoked.reason, "capability");
});

test("pinned scalar refusals replay offline with the same outcome and current authority", async () => {
  for (const error of ["bad_content", "not_found", "unavailable", "result_too_large"]) {
    const bytes = error === "result_too_large" ? new Uint8Array(MAX_ANSWER + 1) : encode("known");
    const row = bootFile("sample", bytes), ref = row.object;
    const wants = JSON.stringify({ requests: [{ id: "r1", cap: "graph.get", args: { ref } }] });
    const release = await fixture(buildSyntheticRocWasmBytes({}, { wants }),
      { priv: { ...priv, askedFor: [{ op: "graph.get", ref }] } });
    const input = { ...release, actions: [{ op: "effects" }, { op: "snapshot" }] };
    const graph = { policy: "host", resolve: () => ({ visibility: "public", file: row.file }) };
    const grants = new Set([ref]);
    const worker = error === "bad_content" ? { blob: encode("wrong") } : { missing: error === "not_found" };
    const result = await runIsolated(input, host(worker, { publicGraph: graph, grants }));
    assert.equal(result.ok, true, result.reason);
    const [entry] = result.events;
    assert.equal(entry.error, error);
    assert.equal(entry.bytes.length, 0);
    assert.ok(entry.scalar && result.journalRef);
    const replay = (event = entry, options = {}) => runIsolated({ ...input, replay: [event] },
      host({ hang: true }, { grants, publicGraph: { ...graph, local: assert.fail,
        replayRef: result.journalRef, ...options } }));
    const offline = await replay();
    assert.deepEqual(offline.results, result.results);
    assert.equal(offline.metering.bandwidthBytes, 0);
    assert.equal((await replay({ ...entry, error: error === "not_found" ? "bad_content" : "not_found" })).reason, "replay");
    assert.equal((await replay(entry, { policy: "other" })).reason, "replay");
    assert.equal((await replay(entry, { resolve: () => null })).reason, "capability");
  }
});

test("isolated pages pin ordered public results and recheck every ID on offline replay", async () => {
  const ids = ["first", "second", "third"].map(s => digest(encode(s)));
  for (const query of ["links:" + digest(encode("anchor")), "names:help", "search:help"]) {
    const snapshot = graphPageSnapshot(query, ids, 4), ref = snapshot.ref;
    const args = { ref, query, limit: 2, cursor: null };
    const wants = JSON.stringify({ requests: [{ id: "p1", cap: "graph.get", args }] });
    const release = await fixture(buildSyntheticRocWasmBytes({}, { wants }),
      { priv: { ...priv, askedFor: [{ op: "graph.get", ref }] } });
    const grants = new Set([ref]), revoked = new Set();
    const pages = { maxPageSize: 2, resolve: () => snapshot,
      visible: (_, id) => grants.has(ref) && (ref === id || ids.includes(id)) };
    const graph = { policy: "public-pages", pages, resolve: ({ object }) =>
      ({ visibility: revoked.has(object) ? "private" : "public" }) };
    const input = { ...release, actions: [{ op: "effects" }, { op: "snapshot" }] };
    const run = (request = input, options = {}, budget = {}) => runIsolated(request,
      host({}, { grants, publicGraph: { ...graph, ...options }, budget }));
    const live = await run();
    assert.equal(live.ok, true, live.reason);
    assert.equal(live.events.length, 1);
    const [entry] = live.events;
    assert.equal(entry.binding.snapshot, ref);
    assert.equal(entry.binding.query, query);
    assert.deepEqual(JSON.parse(new TextDecoder().decode(entry.bytes)), { items: ids.slice(0, 2), next: "2" });
    assert.equal(live.metering.bandwidthBytes, entry.bytes.length);
    const offline = { ...input, replay: live.events };
    const pin = { replayRef: live.journalRef };
    assert.equal((await run(input, pin)).reason, "replay");
    const truncated = await run({ ...input, actions: [], replay: [] }, pin, { bandwidthBytes: 0 });
    assert.equal(truncated.reason, "replay");
    const again = await run(offline, pin, { bandwidthBytes: 0 });
    assert.equal(again.ok, true, again.reason);
    assert.equal(again.metering.bandwidthBytes, 0);
    assert.deepEqual(again.events, live.events);
    assert.deepEqual(again.results, live.results);
    assert.equal((await run(offline, { ...pin, policy: "changed" })).reason, "replay");
    assert.equal((await run(input, { pages: { ...pages, maxPageSize: 1 } })).reason, "capability");
    assert.equal((await run(input, {}, { maxObjectBytes: 1 })).reason, "maxObjectBytes");
    assert.equal((await run(input, {}, { bandwidthBytes: 1 })).reason, "bandwidthBytes");
    const wrong = { ...entry, bytes: encode(JSON.stringify({ items: ids.slice(1), next: "2" })) };
    assert.equal((await run({ ...offline, replay: [wrong] }, pin)).reason, "replay");
    revoked.add(ids[1]);
    assert.equal((await run(input)).reason, "capability");
    assert.equal((await run(offline, pin)).reason, "capability");
    revoked.clear();
    grants.clear();
    assert.equal((await run(offline, pin)).reason, "capability");
  }
});

test("recorded first-party ticks need current, explicit clock authority on every pass", async () => {
  const release = await fixture(original, { route: "first-party", approval: hash });
  const policy = host({}, { recordedDemoClock: true });
  const beat = { op: "tick", interval: 50, now: 50 };
  const tape = { seed: "0", clock: "recorded", actions: [beat] };
  const { object, summary } = await captureDemo(release, policy, tape);
  assert.ok(summary.replayed && summary.restored);
  assert.equal(summary.touchCommands, 0);
  const proof = await verifyDemo(release, policy, object.id, object.bytes);
  assert.equal(proof.object.id, object.id);
  assert.ok(proof.metering.every(r => r.bandwidthBytes === 0));
  assert.throws(() => captureDemo(release, policy, { ...tape, clock: undefined }), /demo-input/);
  for (const change of [{ interval: -1 }, { now: 51 }, { participant: 0 }, { op: "effects" }])
    assert.throws(() => captureDemo(release, policy, { ...tape, actions: [{ ...beat, ...change }] }), /demo-input/);
  await assert.rejects(captureDemo(release, policy, {
    ...tape, actions: [{ op: "tick", interval: 10, now: 10 }],
  }), /capability/);
  await assert.rejects(captureDemo(release, { ...policy, budget: { effects: 0 } }, tape), /effects/);
  await assert.rejects(captureDemo(await fixture(), policy, tape), /capability/);
  const notAsked = await fixture(original, { route: "first-party", approval: hash,
    priv: { askedFor: [], canAskFor: [tick], noAdditional: false } });
  await assert.rejects(captureDemo(notAsked, policy, tape), /capability/);
  for (const h of [host(), { ...policy, grants: new Set() }])
    await assert.rejects(verifyDemo(release, h, object.id, object.bytes), /capability/);
  const grants = new Set(["time.tick"]);
  const withdrawn = { ...policy, grants, observe() { grants.clear(); } };
  await assert.rejects(verifyDemo(release, withdrawn, object.id, object.bytes), /capability|revoked/);
});

test("oracle: Roc stack metadata is checked in the original index space and never re-exported", async () => {
  const stack = [["__stack_pointer", 3, 0], ["__stack_low", 3, 2], ["__stack_high", 3, 3]];
  const guest = stackExports => buildSyntheticRocWasmBytes({}, { stackExports });
  const bytes = guest(stack);
  const rewritten = instrument(bytes, 1);
  const names = module => WebAssembly.Module.exports(new WebAssembly.Module(module)).map(e => e.name);
  assert.deepEqual(names(rewritten), names(instrument(original, 1)));
  assert.deepEqual(names(bytes).slice(-3), stack.map(e => e[0]));
  const app = await WebWasmApp.instantiate(bytes, 13n);
  const result = await runIsolated({ ...await fixture(bytes), actions: [{ op: "view" }] }, host());
  assert.equal(result.ok, true, result.reason);
  assert.deepEqual(result.results, [app.view()]);
  for (const invalid of [
    stack.slice(1), [...stack, ["unrelated", 3, 1]],
    [stack[0], ["__stack_low", 3, 1], stack[2]],
    [["__stack_pointer", 0, 2], stack[1], stack[2]],
  ]) {
    const input = guest(invalid);
    assert.equal(WebAssembly.validate(input), true);
    assert.throws(() => instrument(input, 1), error => error.code === "abi");
  }
});
