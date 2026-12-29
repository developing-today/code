import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  RunSession, exportRunJson, reimportRunBundle, sha256HexSync, validateRawInputPayload, verifyRunTranscript,
} from "../web/live-session.mjs";
import { WebWasmApp } from "../web/runtime.mjs";

// Use the committed, import-free Roc Lounge build (`../../roc-world/ABI.md`
// `plaza_*` ABI v1 + capability protocol). Its `plaza_*` entry points share
// the same calling convention as the `web_*` operations (`../ABI.md`) used
// in this test.
const bytes = readFileSync(new URL("../../lounge/lounge.wasm", import.meta.url));
const wasm = new WebAssembly.Module(bytes);
const build = sha256HexSync(bytes);
function lounge(seed = 0n) {
  const { exports } = new WebAssembly.Instance(wasm, {});
  const ex = Object.fromEntries(Object.entries(exports).map(([k, v]) => [k.replace(/^plaza_/, "web_"), v]));
  return new WebWasmApp(ex, ex.web_init(seed), { buildSha256: build, seed });
}
function recording(guest, options = {}) {
  let now = 100;
  const run = new RunSession({ appId: "lounge", guest, clock: () => now++, ...options });
  run.start();
  return run;
}
const join = { cap: "players", event: "joined", participant: { name: "P1" } };
const verify = bundle => verifyRunTranscript(bundle, {
  createGuest: lounge, expectedBuildSha256: build, requireEffects: true, yieldAsync: false, yieldStride: 1,
});

test("Roc Lounge reproduces out-of-order replies without ambient services", async t => {
  // Oracle: actual terminal Wasm records and snapshot, exactly one live
  // write and read before export, zero calls during accelerated replay.
  assert.deepEqual(WebAssembly.Module.imports(wasm), []);
  const run = recording(lounge(), { consent: { replicate: true } });
  run.hostEvent(join);
  const [chat] = run.issueEffects(r => r.cap === "chat.say");
  const write = t.mock.fn(() => ({ posted: true }));
  const read = t.mock.fn(() => ({ now: 456 }));
  const receipt = write(chat.request.args);
  run.tick({ interval: 5000 });
  const [clock] = run.issueEffects(r => r.cap === "time.now");
  clock.resolve(read());
  chat.resolve(receipt);
  assert.throws(() => chat.cancel(), /duplicate/);
  run.end();
  const before = run.exportBundle();
  const { bundle } = reimportRunBundle(exportRunJson(before));
  assert.equal(bundle.header.consent.replicate, true);
  const marks = bundle.frames.flatMap(f => f.payload.effect ? [f.payload.effect] : []);
  assert.deepEqual(marks.map(m => [m.op, m.stream, m.tick, m.order]), [
    ["issue", "chat.say", 0, 0], ["issue", "time.now", 1, 0],
    ["resolve", "time.now", 1, 1], ["resolve", "chat.say", 1, 2],
  ]);
  const deny = () => { throw new Error("ambient service used"); };
  const spies = [[Date, "now"], [Math, "random"], [globalThis, "setTimeout"], [globalThis, "fetch"],
    [crypto, "getRandomValues"], [crypto, "randomUUID"]].map(([obj, name]) => t.mock.method(obj, name, deny));
  const result = await verify(bundle);
  for (const spy of spies) {
    spy.mock.restore();
    assert.equal(spy.mock.callCount(), 0);
  }
  assert.equal(result.verified, true, result.error);
  assert.deepEqual(result.records, { joins: 1, denied: 0, last_now: 456 });
  assert.deepEqual(result.records, before.summary.records);
  assert.equal(result.finalStateHash, before.summary.finalStateHash);
  assert.equal(write.mock.callCount(), 1);
  assert.equal(read.mock.callCount(), 1);
});

test("missing, extra, unrecordable and mismatched evidence fails closed", async () => {
  // Oracle: one clock request at tick 1 with one matching result.
  const run = recording(lounge());
  run.tick();
  const [call] = run.issueEffects(() => true);
  call.resolve({ now: 42 });
  run.end();
  const source = run.exportBundle();
  assert.deepEqual(source.header.consent, { privateArchive: true, publicGraph: true });
  assert.deepEqual(recording(lounge(), { consent: { publicGraph: false } }).exportBundle().header.consent, { privateArchive: true, publicGraph: false });
  assert.deepEqual(recording(lounge(), { consent: { privateArchive: false } }).exportBundle().header.consent, { privateArchive: false, publicGraph: false });
  assert.deepEqual(recording(lounge(), { appId: "pool" }).exportBundle().header.consent, { privateArchive: true, publicGraph: false });
  assert.throws(() => recording(lounge(), { consent: { replicate: "yes" } }), /replicate/);
  for (const field of ["privateArchive", "publicGraph"]) {
    for (const bad of [0, "false", null, "", "true"]) {
      assert.throws(
        () => recording(lounge(), { consent: { [field]: bad } }),
        new RegExp(`Invalid consent\\.${field}`),
      );
    }
  }
  for (const badConsent of [null, "yes", 0, false, []]) {
    assert.throws(() => recording(lounge(), { consent: badConsent }), /Header consent must be a plain object/);
  }
  assert.equal((await verify(source)).verified, true);
  for (const alter of [
    frames => { frames[2].payload.effect.request.args = { extra: true }; },
    frames => { frames[2].payload.effect.id = "other"; },
    frames => { frames[2].payload.effect.tick = 0; },
    frames => { frames[3].payload.effect.order = 0; },
    frames => { frames[3].payload.effect.op = "cancel"; },
    frames => { frames[3].payload.effect.stream = "chat.say"; },
    frames => { frames[3].payload.event.id = "other"; },
    frames => { delete frames[3].payload.event.value; },
    frames => { delete frames[3].payload.effect; },
    frames => { frames[2].payload = {}; },
    frames => { frames[3].kind = "checkpoint"; frames[3].payload = {}; },
    frames => { frames[3].payload = structuredClone(frames[2].payload); },
    frames => { frames[0].payload.bootstrap = [{ hostEvent: frames[3].payload.event }]; },
  ]) {
    const copy = structuredClone(source);
    alter(copy.frames);
    const result = await verify(copy);
    assert.equal(result.status, "effect_mismatch", String(alter));
    assert.equal(result.verified, false);
  }
  for (const allowed of [false, true]) {
    const pending = recording(lounge());
    pending.hostEvent(join);
    const handles = pending.issueEffects(() => allowed);
    assert.equal(handles.length, Number(allowed));
    pending.end();
    assert.equal((await verify(pending.exportBundle())).status, "effect_mismatch");
    if (allowed) assert.throws(() => handles[0].resolve({}), /Stale/);
    else assert.doesNotMatch(JSON.stringify(pending.frames), /Welcome/);
  }
});

// Independent queue model. New requests appear together. Successful,
// cancelled and rejected calls all deliver a single guest-native packet.
function batch() {
  const requests = ["http.fetch", "rng", "storage.put", "leaderboard"].map((cap, i) => ({
    cap, id: "r" + i, args: { slot: i },
  }));
  const log = [];
  return {
    update() {},
    wants: () => ({ requests }),
    sendHostEvent(event) {
      if (event.cap !== "result") return;
      const i = requests.findIndex(r => r.id === event.id);
      assert.notEqual(i, -1);
      requests.splice(i, 1);
      log.push(event);
    },
    snapshot: () => log,
    records: () => log,
  };
}
test("generated parallel delivery schedules agree with the outstanding-call model", async () => {
  for (let seed = 0; seed < 96; seed++) {
    const session = recording(batch());
    const calls = session.issueEffects(() => true);
    const expected = [];
    let order = seed;
    while (calls.length) {
      const index = order % calls.length;
      order = Math.floor(order / calls.length);
      const [call] = calls.splice(index, 1);
      const id = call.request.id;
      const op = (seed + calls.length) % 3;
      if (order % 2) session.tick();
      if (op === 0) call.cancel();
      if (op === 1) call.reject({ code: "denied" });
      if (op === 2) call.resolve({ slot: id });
      expected.push({ cap: "result", id, ok: op === 2,
        value: op === 0 ? { cancelled: true } : op === 1 ? { code: "denied" } : { slot: id } });
    }
    session.end();
    const result = await verifyRunTranscript(session.exportBundle(), {
      createGuest: batch, requireEffects: true, yieldAsync: false,
    });
    assert.equal(result.verified, true, result.error);
    assert.deepEqual(result.records, expected);
  }
});

test("only a recorded alarm can fire once, without scheduling a real timer", async () => {
  // Oracle: an alarm acknowledged for id A allows exactly one firing of A.
  function alarm() {
    const requests = [{ cap: "schedule.at", id: "r1", args: { id: "A", at: 102 } }];
    let count = 0;
    return {
      update() {},
      wants: () => ({ requests }),
      sendHostEvent(event) {
        if (event.cap === "result") requests.pop();
        if (event.cap === "schedule") count++;
      },
      snapshot: () => String(count),
      records: () => ({ count }),
    };
  }
  const run = recording(alarm());
  run.issueEffects(() => true)[0].resolve({ id: "A", fires_at: 102 });
  const event = { cap: "schedule", event: "fired", id: "A" };
  run.hostEvent(event);
  run.checkpoint();
  const play = () => verifyRunTranscript(run.exportBundle(), { createGuest: alarm, requireEffects: true });
  assert.equal((await play()).status, "incomplete");
  run.hostEvent(event);
  run.end();
  assert.equal((await play()).status, "effect_mismatch");
});

test("receipt bytes survive import without granting trust", () => {
  // Oracle: untrusted receipt object only, never a top-level verified claim.
  const run = recording(lounge());
  run.end();
  const source = run.exportBundle();
  source.summary.receipt = { signature: "untrusted", body: { score: 102 } };
  const { bundle } = reimportRunBundle(exportRunJson(source));
  assert.deepEqual(bundle.summary.receipt, source.summary.receipt);
  assert.notEqual(bundle.summary.trust, "verified");
  source.summary.receipt.signature = "x".repeat(65536);
  assert.throws(() => exportRunJson(source), /oversized receipt/);
});

test("rejected frames leave the current lifecycle, sequence and real guest intact", () => {
  const guest = lounge();
  const run = new RunSession({ appId: "lounge", guest, clock: () => 100, checkpointStride: 1 });
  const bad = { playerId: { toString() { throw Error("bad player"); } }, nowMs: 200 };
  const rejected = attempt => {
    const before = run.exportBundle(), snapshot = guest.snapshot();
    assert.throws(attempt, /bad player|too complex|too large|byte cap/i);
    assert.deepEqual(run.exportBundle(), before);
    assert.equal(guest.snapshot(), snapshot);
  };
  rejected(() => run.start(bad));
  assert.equal(run.start().seq, 1);
  rejected(() => run.pause(bad));
  rejected(() => run.input("1", bad));
  rejected(() => run.tick({ ...bad, now: 200 }));
  rejected(() => run.input("1", { actorType: "x".repeat(1048577) }));
  let nested = {};
  for (let n = 0; n < 30; n++) nested = { nested };
  rejected(() => run.input(nested));
  assert.equal(run.pause({ nowMs: 101 }).seq, 2);
  rejected(() => run.nextTick({ ...bad, now: 200 }));
  rejected(() => run.resume(bad));
  assert.equal(run.resume({ nowMs: 102 }).seq, 3);
  rejected(() => run.end(bad));
  const input = run.input("1", { nowMs: 103 });
  assert.equal(input.seq, 4);
  assert.equal(input.stateHash, sha256HexSync(guest.snapshot()));
  assert.equal(run.end({ nowMs: 104 }).seq, 5);
  assert.doesNotThrow(() => exportRunJson(run.exportBundle()));
});

test("a rejected oversized input never reaches the guest or consumes a sequence", () => {
  const guest = lounge(), run = recording(guest, { maxFrameBytes: 1024 });
  const before = guest.snapshot();
  assert.throws(() => run.input("1", { aiMode: "a".repeat(1024) }), /byte cap/);
  assert.equal(guest.snapshot(), before);
  assert.equal(run.summary.updates, 0);
  assert.equal(run.summary.truncated, true);
  assert.equal(run.input("1").seq, 2);
});

test("offline codecs reject matching nonnumeric scores in both summary record paths", () => {
  for (const score of [true, "999"]) {
    for (const records of [{ score }, { app_result: { score } }]) {
      const run = recording(lounge(), { getRecords: () => ({ app_result: { score } }) });
      run.end();
      const bundle = run.exportBundle();
      bundle.summary.records = records;
      assert.throws(() => exportRunJson(bundle), /Invalid summary records score/);
    }
  }
});

test("a null nowMs uses the recorder clock exactly like an omitted one", () => {
  // Oracle: the same calls with nowMs omitted. A lagging clock after an
  // explicit later timestamp clamps rather than failing as non-monotonic.
  const recorded = [];
  for (const nowMs of [undefined, null]) {
    let now = 100;
    const run = new RunSession({ appId: "lounge", guest: lounge(), clock: () => now });
    run.start({ nowMs });
    run.input("hello", { nowMs: 5000 });
    now = 200;
    run.input("again", { nowMs });
    const { header, frames } = run.exportBundle();
    recorded.push({ startedAt: header.startedAt, frames });
  }
  assert.equal(recorded[0].startedAt, 100);
  assert.deepEqual(recorded[1], recorded[0]);
  assert.deepEqual(recorded[1].frames.slice(-1).map(f => [f.nowMs, f.dtMs]), [[5000, 0]]);
});

test("the standalone raw input check rejects values the wire codecs reject", () => {
  for (const value of [1n, () => 1, Symbol("s"), { nested: 2n }, [() => 3]]) {
    assert.throws(() => validateRawInputPayload({ __idRunRaw: "value", value }), /plain JSON/);
  }
  assert.throws(() => validateRawInputPayload({ __idRunRaw: "object", value: { fn: () => 1 } }), /plain JSON/);
  validateRawInputPayload({ __idRunRaw: "value", value: [1, "two", { three: null }] });
  validateRawInputPayload({ __idRunRaw: "object", value: { n: 1 }, actorType: "ai" });
});
