import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { Worker } from "node:worker_threads";
import { createLaunchPolicy, DEFAULT_WINDOW_MS, verifiedLaunch, verifyDecision } from "../player/isolation/launch.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const day = 86_400_000;
const keys = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const issuer = await keys(), wallet = await keys();
const tick = { op: "time.tick" };
const read = { op: "graph.get", ref: "content/raw-blake3-256." + "a".repeat(64) };
const later = { op: "graph.get", ref: "content/raw-blake3-256." + "b".repeat(64) };
const blank = buildSyntheticRocWasmBytes({}, { wants: "{}" });
const changed = buildSyntheticRocWasmBytes({ changed: true }, { wants: "{}" });
const zones = (askedFor = [tick], canAskFor = [], noAdditional = false) =>
  ({ askedFor, canAskFor, noAdditional });
async function signed(priv = zones(), overrides = {}, bytes = blank) {
  const record = JSON.stringify({
    schema: "id.roc.admission/v1", route: "reviewed", approval: "a".repeat(64),
    app: "checklist", publisher: "peer", buildSha256: createHash("sha256").update(bytes).digest("hex"),
    abi: "id.roc-web-wasm/v1", expires: Date.now() + 120_000, libraries: [], priv, ...overrides,
  });
  const signature = await crypto.subtle.sign("Ed25519", issuer.privateKey, new TextEncoder().encode(record));
  return { record, signature: new Uint8Array(signature), bytes };
}

function setup(decide, options = {}) {
  const runs = [], journal = [], prompts = [];
  const clock = { now: Date.now() };
  const host = {
    authority: issuer.publicKey, grants: new Set([tick.op, read.ref, later.ref]),
    pins: new Map(), status: () => "active",
    createWorker() {
      const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData: {} });
      const bridge = {
        terminate: () => thread.terminate(),
        postMessage(payload, transfer) {
          runs.push(payload.admission.allowed);
          thread.postMessage(payload, transfer);
        },
      };
      thread.on("message", data => bridge.onmessage({ data }));
      thread.on("error", error => bridge.onerror(error));
      return bridge;
    },
  };
  const policy = createLaunchPolicy({
    user: "u1", keys: wallet, now: () => clock.now,
    append(receipt) { journal.push(receipt); return true; },
    prompt(model, signal) { prompts.push(model); return decide(model, signal); },
    ...options,
  });
  return { policy, clock, runs, journal, prompts, host, open: input => policy.open(input, host) };
}

test("oracle: only the signed launch selection reaches Wasm, carrying across builds by publisher and scope", async () => {
  const h = setup(m => ({ selected: [m.added[0]] }));
  const first = await signed(zones([tick, read], [later]), { explanation: "For status" });
  const { priv } = await verifiedLaunch(first, h.host);
  assert.ok(Object.isFrozen(priv.askedFor[0]));
  assert.ok((await h.open(first)).ok);
  assert.deepEqual(h.prompts[0].added, [read.ref, tick.op]);
  assert.equal(h.prompts[0].laterCount, 1);
  assert.equal(h.prompts[0].explanation, "For status");
  const receipt = h.journal[0], event = JSON.parse(receipt.record);
  assert.equal(event.decision, "narrow");
  assert.deepEqual(event.selected, [read.ref]);
  assert.equal(event.expires, h.clock.now + 30 * day);
  assert.equal(await verifyDecision(wallet.publicKey, receipt), true);
  assert.equal(await verifyDecision(issuer.publicKey, receipt), false);
  assert.equal(await verifyDecision(wallet.publicKey, { ...receipt, record: receipt.record + " " }), false);
  const [grant] = h.policy.list();
  grant.selected.push(tick.op);
  assert.equal(grant.uses, 1);

  const next = await signed(zones([read, tick], [later]), {}, changed);
  assert.ok((await h.open(next)).ok);
  assert.equal(h.prompts.length, 1);
  assert.deepEqual(h.runs, [[read.ref], [read.ref]]);
  assert.equal(h.policy.list()[0].uses, 2);
  const update = await signed(zones([tick], [later], true));
  assert.ok((await h.open(update)).ok);
  const diff = h.prompts[1];
  assert.equal(diff.reason, "changed");
  assert.equal(diff.laterCount, 0);
  assert.deepEqual(diff.added, [tick.op]);
  assert.deepEqual(diff.removed, [read.ref]);
  assert.deepEqual(diff.retained, []);
  assert.equal(JSON.parse(h.journal[1].record).previous, grant.id);
  assert.deepEqual(h.runs[2], [tick.op]);
  assert.ok((await h.open(await signed(zones([tick], [later], true), { publisher: "other" }))).ok);
  assert.equal(h.prompts[2].reason, "first");
  assert.equal(await h.policy.revoke("peer", "checklist"), true);
  assert.equal(JSON.parse(h.journal.at(-1).record).decision, "revoke");
  assert.deepEqual(h.policy.list().map(g => g.publisher), ["other"]);
  await h.open(update);
  assert.equal(h.prompts[3].reason, "first");
});

test("oracle: recency slides on successful use, explicit expiration does not, and one-off never carries", async () => {
  const input = await signed();
  const durations = ["until-revoked", "once", day, "default"];
  const h = setup(() => ({ selected: [tick.op], duration: durations.shift() }));
  assert.equal(DEFAULT_WINDOW_MS, 30 * day);
  await h.open(input);
  assert.equal(h.policy.list()[0].expires, null);
  h.clock.now += DEFAULT_WINDOW_MS - 1;
  await h.open(input);
  h.clock.now += 2;
  await h.open(input);
  assert.equal(h.prompts.length, 1);
  h.clock.now += DEFAULT_WINDOW_MS;
  assert.equal((await h.open(input)).grant, "once");
  assert.deepEqual(h.policy.list(), []);
  assert.equal(h.prompts[1].reason, "stale");
  assert.deepEqual(h.prompts[1].retained, [tick.op]);
  await h.open(input);
  assert.equal(h.policy.list()[0].expires, h.clock.now + day);
  h.clock.now += day;
  assert.deepEqual(h.policy.list(), []);
  await h.open(input);
  assert.equal(h.prompts.length, 4);
  assert.equal(h.policy.list()[0].expires, h.clock.now + DEFAULT_WINDOW_MS);
});

test("oracle: denial permits app-self work only, and an undelegated tick fails closed", async () => {
  const h = setup(() => null);
  const first = await h.open(await signed());
  assert.ok(first.ok);
  assert.equal(first.grant, "no-grant");
  const requiresTick = await signed(zones(), {}, buildSyntheticRocWasmBytes());
  const denied = await h.open(requiresTick);
  assert.equal(denied.ok, false);
  assert.equal(denied.grant, "no-grant");
  assert.equal(denied.reason, "capability");
  assert.deepEqual(h.runs, [[], []]);
  assert.equal(JSON.parse(h.journal[0].record).decision, "deny");
  assert.deepEqual(h.policy.list(), []);
  const self = setup(() => assert.fail("no launch request"));
  assert.ok((await self.open(await signed(zones([], [later])))).ok);
  assert.deepEqual(self.journal, []);
});

test("oracle: invalid release, scope or artifact never obtains a trusted prompt", async () => {
  const h = setup(() => assert.fail("unexpected prompt"));
  const input = await signed();
  await assert.rejects(h.open({ ...input, record: input.record + " " }), /admission/);
  await assert.rejects(h.open({ ...input, bytes: changed }), /artifact/);
  await assert.rejects(h.open(await signed(zones([{ op: "http" }]))), /capability/);
  await assert.rejects(h.open(await signed(zones([tick], [tick]))), /duplicate-scope/);
  const libraries = [{ id: "net", sha256: "f".repeat(64) }];
  await assert.rejects(h.open(await signed(zones(), { libraries })), /library/);
  h.host.status = () => "hidden";
  await assert.rejects(h.open(input), /revoked/);
  assert.deepEqual(h.prompts, []);
  assert.deepEqual(h.runs, []);
});

test("oracle: outside requests, lost authority and storage failures never start a worker", async () => {
  const input = await signed(zones([tick], [later]));
  const allow = () => ({ selected: [tick.op] });
  const outside = setup(() => ({ selected: [later.ref] }));
  await assert.rejects(outside.open(input), /outside-request/);
  const stale = setup(() => { stale.host.status = () => "hidden"; return allow(); });
  await assert.rejects(stale.open(input), /revoked/);
  const lowered = setup(() => { lowered.host.grants.clear(); return allow(); });
  await assert.rejects(lowered.open(input), /policy-changed/);
  const lost = setup(allow, { append: () => false });
  await assert.rejects(lost.open(input), /decision-storage/);
  const controller = new AbortController();
  const pending = setup(() => { controller.abort(); return new Promise(() => {}); });
  pending.host.releaseSignal = controller.signal;
  await assert.rejects(pending.open(input), /revoked/);
  for (const h of [outside, stale, lowered, lost, pending]) {
    assert.deepEqual(h.policy.list(), []);
    assert.deepEqual(h.runs, []);
  }
});

test("oracle: loss of the host ceiling during final status vetoes execution and does not count as use", async () => {
  const h = setup(() => ({ selected: [tick.op] }));
  h.host.status = async () => {
    if (h.journal.length) h.host.grants.clear();
    return "active";
  };
  const result = await h.open(await signed());
  assert.equal(result.ok, false);
  assert.equal(result.reason, "revoked");
  assert.deepEqual(h.runs, []);
  assert.equal(h.policy.list()[0].uses, 0);
});

test("model: all intersections of exact host grants and requests exclude later-only privileges", async () => {
  const scopes = [read, tick];
  const subsets = [[], [read], [tick], scopes];
  const keysOf = set => set.map(scope => scope.ref ?? scope.op);
  for (const requested of subsets) {
    const input = await signed(zones(requested, [later]));
    for (const ceiling of subsets) {
      const h = setup(m => ({ selected: m.added }));
      h.host.grants = new Set(keysOf([...ceiling, later]));
      const expected = keysOf(requested.filter(scope => ceiling.includes(scope)));
      const result = await h.open(input);
      assert.equal(result.ok, true, result.reason);
      assert.deepEqual(h.prompts[0]?.added ?? [], expected);
      assert.deepEqual(h.runs, [expected]);
    }
  }
});
