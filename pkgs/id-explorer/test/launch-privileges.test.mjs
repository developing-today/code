import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { Worker } from "node:worker_threads";
import { createLaunchPolicy, DEFAULT_WINDOW_MS, verifiedLaunch, verifyDecision } from "../player/isolation/launch.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";
import { walletLifetimeEligible } from "../player/isolation/launch-ledger.mjs";
import { standingJournal } from "../player/isolation/standing-journal.mjs";
import { catalogDb } from "./catalog-db.mjs";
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

function device(t) {
  const db = catalogDb(), withdrawn = new Set();
  t.after(db.close);
  let at = Date.now();
  function open({ user = "u1", keys = wallet, provider = "home", duration = "default",
    active = (_, __, id) => !withdrawn.has(id), append, select = [tick.op], uses, launchBlocks, windowMs } = {}) {
    const session = new AbortController();
    t.after(() => session.abort());
    const journal = standingJournal({ storage: db, user, keys, provider, active, signal: session.signal });
    const test = setup(() => ({ selected: select, duration, uses }), { user, keys, journal, launchBlocks, windowMs,
      ...(append ? { append } : {}), now: () => at });
    return { ...test, close: () => session.abort() };
  }
  const row = () => db.sql.exec("SELECT * FROM wallet_launch_heads WHERE user='u1'").toArray()[0];
  return { db, open, row, withdrawn, advance: ms => { at += ms; } };
}

test("standing grant restoration verifies the signed narrowed selection and successful usage across sessions", async t => {
  const d = device(t), first = d.open();
  assert.ok((await first.open(await signed(zones([read, tick], [later])))).ok);
  const [grant] = first.policy.list();
  first.close();
  assert.deepEqual(first.policy.list(), []);
  const saved = JSON.parse(d.row().proof);
  assert.ok(await verifyDecision(wallet.publicKey, { record: saved.record,
    signature: Buffer.from(saved.signature, "hex") }));
  assert.equal(JSON.parse(saved.record).id, grant.id);
  d.advance(3600);
  const next = d.open();
  const updated = await signed(zones([tick, read], [later]), {}, changed);
  assert.equal((await next.open(updated)).grant, "standing");
  assert.deepEqual(next.prompts, []);
  assert.deepEqual(next.runs, [[tick.op]]);
  const [restored] = next.policy.list();
  assert.equal(restored.id, grant.id);
  assert.equal(restored.uses, 2);
  assert.equal(restored.lastUsed, grant.lastUsed + 3600);
  assert.equal(restored.expires, grant.expires);
  assert.ok((await next.open(await signed(zones([read, tick], [])))).ok);
  assert.equal(next.prompts[0].reason, "changed");
  assert.deepEqual(next.prompts[0].retained, [tick.op]);
  assert.deepEqual(next.prompts[0].added, [read.ref]);
});

test("only a bounded successful use can be restored, including after a run-only replacement", async t => {
  const d = device(t), input = await signed();
  for (const duration of ["once", "until-revoked"]) {
    const session = d.open({ duration });
    assert.ok((await session.open(input)).ok);
    assert.equal(session.prompts.length, 1);
    assert.equal(JSON.parse(JSON.parse(d.row().proof).record).proof, undefined);
    session.close();
  }
  const failed = d.open();
  failed.host.budget = { fuel: 1 };
  assert.equal((await failed.open(input)).ok, false);
  assert.deepEqual(failed.policy.list(), []);
  const granted = d.open({ duration: day });
  assert.ok((await granted.open(input)).ok);
  assert.equal(granted.prompts.length, 1);
  d.advance(day);
  const expired = d.open({ duration: "once" });
  assert.equal((await expired.open(input)).grant, "once");
  assert.equal(expired.prompts[0].reason, "expired");
  assert.equal((await expired.open(input)).grant, "once");
  assert.equal(expired.prompts.length, 2);
  const renewal = d.open();
  assert.ok((await renewal.open(input)).ok);
  assert.equal(renewal.prompts.length, 1);
  d.advance(120_000);
  const stale = d.open({ windowMs: 60_000 });
  assert.ok((await stale.open(input)).ok);
  assert.equal(stale.prompts[0].reason, "stale");
});

test("provider changes, scoped withdrawal, fresh status and a new permanent refusal can never widen approval", async t => {
  const d = device(t), input = await signed();
  assert.ok((await d.open().open(input)).ok);
  const moved = d.open({ provider: "other" });
  assert.ok((await moved.open(input)).ok);
  assert.equal(moved.prompts[0].reason, "changed");
  const [granted] = moved.policy.list();
  d.withdrawn.add(granted.id);
  const revoked = d.open({ provider: "other" });
  d.advance(1000);
  assert.ok((await revoked.open(input)).ok);
  assert.equal(revoked.prompts[0].reason, "withdrawn");
  const hidden = d.open({ provider: "other" });
  hidden.host.status = () => "suspended";
  await assert.rejects(hidden.open(input), /revoked/);
  assert.deepEqual(hidden.runs, []);
  const denied = d.open({ provider: "other", launchBlocks: () => new Set([tick.op]) });
  assert.equal((await denied.open(input)).grant, "no-grant");
  assert.deepEqual(denied.runs, [[]]);
  assert.deepEqual(denied.prompts, []);
  assert.equal(JSON.parse(JSON.parse(d.row().proof).record).status, "withdrawn");
  const other = d.open({ user: "other", keys: await keys() });
  assert.ok((await other.open(input)).ok);
  assert.equal(other.prompts[0].reason, "first");
});

test("explicit withdrawal retires a positive proof before logging, even if the append fails", async t => {
  const d = device(t), input = await signed();
  const first = d.open({ append: receipt => JSON.parse(receipt.record).decision !== "revoke" });
  assert.ok((await first.open(input)).ok);
  const grant = first.policy.list()[0], original = d.row();
  const pending = first.policy.revoke("peer", "checklist", grant.id);
  assert.equal(d.row().proof, "");
  await assert.rejects(pending, /decision-storage/);
  assert.throws(() => d.db.sql.exec("UPDATE wallet_launch_heads SET proof=?, revision=?",
    original.proof, original.revision), /stale wallet head/);
  const next = d.open();
  assert.ok((await next.open(input)).ok);
  assert.equal(next.prompts[0].reason, "withdrawn");
  assert.equal(await first.policy.revoke("peer", "checklist", grant.id), false);
});

test("a withdrawal racing a restored worker stops delivery and the older session cannot resurrect the grant", async t => {
  const d = device(t), input = await signed(), first = d.open();
  assert.ok((await first.open(input)).ok);
  const id = first.policy.list()[0].id;
  const other = d.open();
  let stop;
  const create = other.host.createWorker;
  other.host.createWorker = () => {
    const bridge = create();
    const post = bridge.postMessage;
    bridge.postMessage = (...args) => {
      post(...args);
      stop = first.policy.revoke("peer", "checklist", id);
    };
    return bridge;
  };
  const interrupted = await other.open(input);
  assert.equal(interrupted.reason, "revoked");
  assert.equal(await stop, true);
  assert.equal(interrupted.results, undefined);
  assert.deepEqual(other.policy.list(), []);
  const fresh = d.open();
  assert.ok((await fresh.open(input)).ok);
  assert.equal(fresh.prompts[0].reason, "withdrawn");
});

test("a damaged head, changed wallet key or unauthenticated journal cannot restore authority", async t => {
  const d = device(t), input = await signed();
  assert.ok((await d.open().open(input)).ok);
  const foreign = d.open({ keys: await keys() });
  await assert.rejects(foreign.open(input), /standing-unavailable/);
  assert.deepEqual(foreign.runs, []);
  assert.throws(() => setup(() => null, { journal: { open() {} } }), /standing-unavailable/);
  d.db.sql.exec("UPDATE wallet_launch_heads SET revision=revision+1");
  const stale = d.open();
  await assert.rejects(stale.open(input), /standing-unavailable/);
  assert.deepEqual(stale.runs, []);
});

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

test("later-only replacements and changed terms are read-only diffs across wallet opens", async t => {
  const d = device(t), first = d.open();
  assert.ok((await first.open(await signed(zones([tick], [read])))).ok);
  assert.equal(first.prompts[0].laterChanges, undefined);
  first.close();
  const next = d.open();
  const narrower = { ...later, namespace: "team-*", path: "shared/**", maxUses: 2 };
  const replacement = await signed(zones([tick], [narrower]), {}, changed);
  assert.ok((await next.open(replacement)).ok);
  assert.ok((await next.open(replacement)).ok);
  assert.equal(next.prompts.length, 1);
  const diff = next.prompts[0];
  assert.equal(diff.reason, "changed");
  assert.equal(diff.laterCount, first.prompts[0].laterCount);
  assert.deepEqual(diff.laterChanges, { added: [later.ref], removed: [read.ref], restrictionChanged: false });
  assert.ok(Object.isFrozen(diff.laterChanges.added));
  assert.deepEqual(diff.added, []);
  assert.deepEqual(diff.removed, []);
  assert.deepEqual(diff.retained, [tick.op]);
  assert.ok((await next.open(await signed(zones([tick], [{ ...narrower, maxUses: 3 }])))).ok);
  const terms = next.prompts[1];
  assert.deepEqual(terms.laterChanges, { added: [later.ref], removed: [later.ref], restrictionChanged: false });
  assert.match(terms.previousLimits[later.ref], /team-.*shared.*2 uses/);
  assert.match(terms.limits[later.ref], /team-.*shared.*3 uses/);
  assert.deepEqual(next.runs, [[tick.op], [tick.op], [tick.op]]);
  assert.ok(next.journal.every(receipt => JSON.parse(receipt.record).selected.join() === tick.op));
});

test("changes to the additional-access restriction cannot grant a later scope", async () => {
  const h = setup(model => ({ selected: model.noAdditional ? [tick.op] : [...model.added, ...model.retained] }));
  for (const blocked of [false, true, false])
    assert.ok((await h.open(await signed(zones([tick], [later], blocked)))).ok);
  assert.deepEqual(h.prompts.map(prompt => prompt.laterCount), [1, 0, 1]);
  for (const diff of h.prompts.slice(1)) {
    assert.deepEqual(diff.laterChanges, { added: [], removed: [], restrictionChanged: true });
    assert.deepEqual(diff.retained, [tick.op]);
  }
  assert.deepEqual(h.runs, [[tick.op], [tick.op], [tick.op]]);

  const forged = setup(model => ({ selected: model.laterChanges?.added ?? [tick.op] }));
  assert.ok((await forged.open(await signed(zones([tick], [read])))).ok);
  await assert.rejects(forged.open(await signed(zones([tick], [later]))), /outside-request/);
  assert.equal(forged.journal.length, 1);
  assert.deepEqual(forged.runs, [[tick.op]]);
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
  assert.equal(h.prompts[2].previousOnce, true);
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

test("oracle: standing grants notify on successful launches, supersession and revocation only within the session", async () => {
  const h = setup(m => ({ selected: [...m.added, ...m.retained] }));
  const snapshots = [];
  const remove = h.policy.subscribe(() => snapshots.push(h.policy.list()));
  h.policy.subscribe(() => { throw Error("display failure"); });
  const input = await signed();
  assert.ok((await h.open(input)).ok);
  const [[created], [used]] = snapshots;
  assert.equal(created.uses, 0);
  assert.equal(created.lastUsed, null);
  assert.equal(created.expiresInMs, DEFAULT_WINDOW_MS);
  assert.equal(used.uses, 1);
  assert.equal(used.lastUsed, h.clock.now);
  h.clock.now += day;
  await h.open(input);
  assert.equal(snapshots.at(-1)[0].uses, 2);
  assert.equal(snapshots.at(-1)[0].expiresInMs, DEFAULT_WINDOW_MS - day);
  h.host.budget = { outputBytes: 0 };
  assert.equal((await h.open(input)).reason, "outputBytes");
  assert.equal(snapshots.length, 3);
  delete h.host.budget;
  await h.open(await signed(zones([read], [], true)));
  const [replacement] = h.policy.list();
  assert.equal(replacement.noAdditional, true);
  assert.notEqual(replacement.id, used.id);
  assert.equal(await h.policy.revoke("peer", "checklist", used.id), false);
  assert.deepEqual(h.policy.list(), [replacement]);
  const revocation = h.policy.revoke("peer", "checklist", replacement.id);
  assert.deepEqual(h.policy.list(), [], "withdrawal precedes storage");
  assert.equal(await revocation, true);
  assert.deepEqual(snapshots.at(-1), []);
  const event = JSON.parse(h.journal.at(-1).record);
  assert.equal(event.previous, replacement.id);
  assert.equal(event.decision, "revoke");
  assert.ok(await verifyDecision(wallet.publicKey, h.journal.at(-1)));
  remove();
  const seen = snapshots.length;
  await h.open(input);
  assert.equal(snapshots.length, seen);
});

test("oracle: stale controls never withdraw denied, one-off or expired selections", async () => {
  for (const duration of ["denied", "once", day]) {
    const h = setup(() => duration === "denied" ? null : { selected: [tick.op], duration });
    await h.open(await signed());
    const id = createHash("sha256").update(h.journal[0].record).digest("hex");
    if (duration === day) {
      assert.equal(h.policy.list()[0].id, id);
      h.clock.now += day;
    }
    assert.deepEqual(h.policy.list(), []);
    assert.equal(await h.policy.revoke("peer", "checklist", id), false);
    assert.equal(h.journal.length, 1);
  }
});

test("oracle: revoking a listed decision stops an in-flight worker and its outstanding graph authorization", async () => {
  const h = setup(() => ({ selected: [read.ref] }));
  const bytes = buildSyntheticRocWasmBytes({}, { wants: JSON.stringify({
    requests: [{ id: "wait", cap: "graph.get", args: { ref: read.ref } }],
  }) });
  const request = await signed(zones([read]), {}, bytes);
  let enter, halted = false;
  const reached = new Promise(resolve => { enter = resolve; });
  h.host.publicGraph = { policy: "read-test", resolve: (_, signal) => new Promise(resolve => {
    signal.addEventListener("abort", () => { halted = true; resolve(null); }, { once: true });
    enter();
  }) };
  const run = h.open({ ...request, actions: [{ op: "effects" }] });
  assert.equal(await Promise.race([reached.then(() => true), run.then(() => false)]), true);
  const [grant] = h.policy.list();
  assert.equal(grant.uses, 0);
  assert.equal(await h.policy.revoke(grant.publisher, grant.app, "wrong-id"), false);
  assert.equal(halted, false);
  assert.equal(await h.policy.revoke(grant.publisher, grant.app, grant.id), true);
  assert.equal((await run).reason, "revoked");
  assert.equal(halted, true);
  assert.deepEqual(h.policy.list(), []);
});

test("oracle: failed revocation storage never reinstates local authority", async () => {
  const h = setup(() => ({ selected: [tick.op] }), {
    append: receipt => JSON.parse(receipt.record).decision !== "revoke",
  });
  const input = await signed();
  await h.open(input);
  const [grant] = h.policy.list();
  await assert.rejects(h.policy.revoke(grant.publisher, grant.app, grant.id), /decision-storage/);
  assert.deepEqual(h.policy.list(), []);
  await h.open(input);
  assert.equal(h.prompts.length, 2);
});

test("a changed signed scope replaces its old limits in the grant diff and requires a new grant", async () => {
  const h = setup(model => ({ selected: model.added }));
  const scoped = { ...read, namespace: "team-*", path: "media/thumb*/**", maxUses: 2 };
  const reader = { namespace: "team-one", path: "media/thumbs/a" };
  h.host.publicGraph = { policy: "live", resolve() {}, scopeFor: () => reader };
  const first = await signed(zones([scoped]));
  assert.ok((await h.open(first)).ok);
  assert.ok((await h.open(first)).ok);
  assert.equal(h.prompts.length, 1);
  assert.match(h.policy.list()[0].limits[read.ref], /team-\*.*media\/thumb\*.*2 uses/);
  const next = await signed(zones([{ ...scoped, maxUses: 3 }]));
  assert.ok((await h.open(next)).ok);
  const changed = h.prompts.at(-1);
  assert.equal(changed.reason, "changed");
  assert.deepEqual(changed.added, [read.ref]);
  assert.deepEqual(changed.removed, [read.ref]);
  assert.deepEqual(changed.retained, []);
  assert.match(changed.previousLimits[read.ref], /2 uses/);
  assert.match(changed.limits[read.ref], /3 uses/);
  assert.equal(JSON.parse(h.journal.at(-1).record).declared.bounds[read.ref].maxUses, 3);
  reader.path = "other/file";
  const denied = setup(() => assert.fail("off-path permission offered"));
  denied.host.publicGraph = h.host.publicGraph;
  assert.equal((await denied.open(next)).grant, "no-grant");
  assert.deepEqual(denied.runs, [[]]);
});

test("the isolated worker charges each clock delivery against its signed launch bound", async () => {
  const bytes = buildSyntheticRocWasmBytes({}, { wants: JSON.stringify({ subscribe: ["time.tick:50"] }) });
  const h = setup(model => ({ selected: model.added }));
  const action = { op: "tick", interval: 50, now: 100 };
  const item = await signed(zones([{ ...tick, maxUses: 1 }]), {}, bytes);
  assert.ok((await h.open({ ...item, actions: [action] })).ok);
  const failed = await h.open({ ...item, actions: [action, action] });
  assert.equal(failed.reason, "capability");
  assert.equal(failed.results, undefined);
  assert.equal(h.policy.list()[0].uses, 1);
});

test("the final reply cannot deliver or cache bytes after an exact launch grant is revoked", async () => {
  for (const scope of [tick, read, { ...read, namespace: "album", path: "shared/**" }]) {
    const { host } = setup(() => assert.fail());
    const make = host.createWorker;
    let replied = false, cached = false;
    host.publicGraph = { policy: "live", resolve: () => ({ visibility: "public" }),
      scopeFor: () => ({ namespace: "album", path: "shared/image" }) };
    host.acceptRelease = () => { cached = true; return true; };
    host.createWorker = () => {
      const worker = make();
      const send = worker.postMessage;
      worker.postMessage = (...args) => {
        const deliver = worker.onmessage;
        worker.onmessage = event => {
          deliver(event);
          if (event.data.ok) {
            replied = true;
            host.grants.clear();
          }
        };
        send(...args);
      };
      return worker;
    };
    const result = await runIsolated({ ...await signed(zones([scope])), actions: [{ op: "view" }] }, host);
    assert.equal(replied, true);
    assert.equal(cached, false);
    assert.equal(result.reason, "capability");
    assert.equal(result.results, undefined);
  }
});

test("a narrowed use limit remains signed and effective after opening a new wallet session", async t => {
  const bytes = buildSyntheticRocWasmBytes({}, { wants: JSON.stringify({ subscribe: ["time.tick:50"] }) });
  const input = await signed(zones([{ ...tick, maxUses: 3 }]), {}, bytes);
  const action = { op: "tick", interval: 50, now: 100 };
  for (const uses of [{ [tick.op]: 4 }, { [tick.op]: 0 }, { [tick.op]: 0.5 }, { [read.ref]: 1 }, []]) {
    const bad = setup(() => ({ selected: [tick.op], uses }));
    await assert.rejects(bad.open(input), /outside-request/);
    assert.deepEqual(bad.runs, []);
  }
  const d = device(t), first = d.open({ uses: { [tick.op]: 1 } });
  assert.ok((await first.open({ ...input, actions: [action] })).ok);
  const event = JSON.parse(first.journal[0].record);
  assert.equal(event.decision, "narrow");
  assert.deepEqual(event.limited, { [tick.op]: 1 });
  assert.equal(event.declared.bounds[tick.op].maxUses, 3);
  first.close();
  const second = d.open();
  assert.ok((await second.open({ ...input, actions: [action] })).ok);
  assert.match(second.policy.list()[0].limits[tick.op], /At most 1 use per run/);
  const blocked = await second.open({ ...input, actions: [action, action] });
  assert.equal(blocked.reason, "capability");
  assert.deepEqual(second.prompts, []);
});

test("live and saved views drop scopes at their own deadlines without changing the signed grant", async t => {
  const d = device(t), first = d.open({ select: [tick.op, read.ref] });
  const early = Date.now() + day, late = early + day;
  const input = await signed(zones([{ ...tick, expires: early }, { ...read, expires: late }],
    [{ ...later, expires: early - 1000 }]));
  assert.ok((await first.open(input)).ok);
  const [full] = first.policy.list();
  const stored = d.row(), other = d.open();
  assert.equal(full.activeUntil, late);
  assert.equal(full.refreshInMs, early - full.lastUsed);
  assert.equal(full.expires, full.lastUsed + DEFAULT_WINDOW_MS);
  assert.deepEqual(Object.keys(full.limits), [read.ref, tick.op]);
  assert.deepEqual((await other.policy.saved()).grants, [full]);
  d.advance(early - full.lastUsed);
  const [partial] = first.policy.list();
  assert.equal(partial.id, full.id);
  assert.deepEqual(partial.selected, [read.ref]);
  assert.deepEqual(Object.keys(partial.limits), [read.ref]);
  assert.equal(partial.activeUntil, late);
  assert.equal(partial.refreshInMs, day);
  assert.deepEqual((await other.policy.saved()).grants, [partial]);
  d.advance(day);
  assert.deepEqual(first.policy.list(), []);
  assert.deepEqual((await other.policy.saved()).grants, []);
  assert.deepEqual(d.row(), stored);
  assert.deepEqual(other.prompts, []);
});

test("a remaining open-ended scope can still revoke the exact original decision", async () => {
  const h = setup(m => ({ selected: m.added, duration: "until-revoked" }));
  assert.ok((await h.open(await signed(zones([{ ...tick, expires: h.clock.now + day }, read])))).ok);
  const [full] = h.policy.list();
  assert.equal(full.refreshInMs, day);
  assert.equal(full.expires, null);
  assert.equal(full.activeUntil, undefined);
  h.clock.now += day;
  const [partial] = h.policy.list();
  assert.deepEqual(partial.selected, [read.ref]);
  assert.equal(partial.refreshInMs, undefined);
  assert.equal(partial.expiresInMs, null);
  assert.ok(await h.policy.revoke(partial.publisher, partial.app, partial.id));
  const revoked = JSON.parse(h.journal.at(-1).record);
  assert.equal(revoked.previous, full.id);
  assert.deepEqual(revoked.selected, [read.ref, tick.op]);
});

test("a newly opened wallet reviews and revokes a saved scope without relaunching the app", async t => {
  const d = device(t), first = d.open({ uses: { "time.tick": 2 } });
  const input = await signed(zones([{ op: "time.tick", maxUses: 5 }]));
  assert.ok((await first.open(input)).ok);
  const [active] = first.policy.list();
  assert.deepEqual((await first.policy.saved()).grants, []);
  d.advance(2000);
  const next = d.open();
  const original = d.row();
  const { grants, next: cursor } = await next.policy.saved();
  assert.equal(cursor, null);
  assert.deepEqual(grants, [{ ...active, expiresInMs: active.expiresInMs - 2000 }]);
  assert.deepEqual(next.policy.list(), []);
  assert.deepEqual(next.prompts, []);
  assert.deepEqual(next.runs, []);
  assert.deepEqual(d.row(), original);
  assert.equal(await next.policy.revokeSaved("peer", "checklist", active.id), true);
  assert.deepEqual(first.policy.list(), []);
  assert.deepEqual((await next.policy.saved()).grants, []);
  assert.equal(await next.policy.revokeSaved("peer", "checklist", active.id), false);
  const [receipt] = next.journal;
  assert.ok(await verifyDecision(wallet.publicKey, receipt));
  assert.equal(JSON.parse(receipt.record).previous, active.id);
  assert.equal(JSON.parse(receipt.record).decision, "revoke");
  const head = JSON.parse(d.row().proof);
  assert.ok(await verifyDecision(wallet.publicKey, { record: head.record, signature: Buffer.from(head.signature, "hex") }));
  assert.equal(JSON.parse(head.record).status, "withdrawn");
  const later = d.open();
  assert.ok((await later.open(input)).ok);
  assert.equal(later.prompts[0].reason, "withdrawn");
});

test("wallet review keeps account and provider boundaries and cannot remove a replacement", async t => {
  const d = device(t), first = d.open(), reader = d.open();
  await first.open(await signed());
  const [prior] = (await reader.policy.saved()).grants;
  first.close();
  for (const foreign of [d.open({ provider: "elsewhere" }), d.open({ user: "u2" })]) {
    assert.deepEqual((await foreign.policy.saved()).grants, []);
    assert.equal(await foreign.policy.revokeSaved("peer", "checklist", prior.id), false);
  }
  d.advance(1000);
  const changed = d.open({ select: [read.ref] });
  await changed.open(await signed(zones([read])));
  assert.equal(await reader.policy.revokeSaved("peer", "checklist", prior.id), false);
  const [replacement] = (await reader.policy.saved()).grants;
  assert.deepEqual(replacement.selected, [read.ref]);
  assert.notEqual(prior.id, replacement.id);
  assert.deepEqual(reader.journal, []);
  d.withdrawn.add(replacement.id);
  assert.deepEqual((await reader.policy.saved()).grants, []);
  d.withdrawn.clear();
  d.advance(DEFAULT_WINDOW_MS);
  assert.deepEqual((await reader.policy.saved()).grants, []);
  reader.close();
  await assert.rejects(reader.policy.saved(), /standing-unavailable/);
});

test("review scans bounded pages and refuses a foreign cursor or damaged approval", async t => {
  const d = device(t), first = d.open(), reader = d.open();
  for (let i = 0; i < 9; ++i) assert.ok((await first.open(await signed(zones(), { app: "app-" + i }))).ok);
  first.close();
  const page = await reader.policy.saved();
  assert.equal(page.grants.length, 8);
  assert.ok(page.next);
  assert.equal(JSON.stringify(page.next), "{}");
  await assert.rejects(d.open().policy.saved(page.next), /standing-unavailable/);
  const last = await reader.policy.saved(page.next);
  assert.deepEqual(last.grants.map(item => item.app), ["app-8"]);
  assert.equal(last.next, null);
  d.db.sql.exec("UPDATE wallet_launch_heads SET revision=revision+1,proof='{}' WHERE app='app-1'");
  await assert.rejects(reader.policy.saved(), /standing-unavailable/);
  await assert.rejects(reader.policy.revokeSaved("peer", "app-1", page.grants[1].id), /standing-unavailable/);
  assert.deepEqual(reader.runs, []);
});

// Browser-facing view only. The private journal and cursor stay in Node.
test("a fresh wallet page can withdraw a signed grant without running its app",
  { skip: !process.env.CHROME_BIN, timeout: 60000 }, async t => {
    const { chromium } = await import("playwright-core");
    const { build } = await import("esbuild");
    const script = (await build({ entryPoints: ["player/isolation/grant-view.mjs"],
      bundle: true, format: "esm", write: false })).outputFiles[0].contents;
    const d = device(t), first = d.open(), current = d.open();
    for (let i = 0; i < 9; ++i)
      assert.ok((await first.open(await signed(zones(), { app: "store-" + i }))).ok);
    first.close();
    const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
    t.after(() => browser.close());
    const page = await browser.newPage({ viewport: { width: 390, height: 820 }, hasTouch: true });
    await page.route("**/*", route => {
      const url = route.request().url();
      if (url === "https://wallet.test/") return route.fulfill({ contentType: "text/html",
        body: '<!doctype html><meta name="viewport" content="width=device-width"><main></main>' });
      if (url === "https://wallet.test/grants.mjs")
        return route.fulfill({ contentType: "text/javascript", body: Buffer.from(script) });
      return route.abort();
    });
    let cursor;
    await page.exposeFunction("reviewPage", async more => {
      const result = await current.policy.saved(more ? cursor : null);
      cursor = result.next;
      return { grants: result.grants, next: !!cursor };
    });
    await page.exposeFunction("withdrawGrant", current.policy.revokeSaved);
    await page.goto("https://wallet.test/");
    await page.evaluate(async () => {
      const { showLaunchGrants } = await import("./grants.mjs");
      const region = document.querySelector("main");
      const controller = window.walletSession = new AbortController();
      const policy = { list: () => [], subscribe() {}, saved: window.reviewPage, revokeSaved: window.withdrawGrant };
      showLaunchGrants(region, policy, controller.signal);
    });
    const more = page.getByRole("button", { name: "Next saved permissions" });
    await more.waitFor();
    assert.equal(await page.locator("article").count(), 8);
    await more.tap();
    const button = page.getByRole("button", { name: "Revoke access for store-8 by peer" });
    await button.waitFor();
    assert.equal(await page.locator("article").count(), 1);
    assert.match(await page.locator("article").innerText(), /Receive clock ticks/);
    await button.evaluate(element => element.click());
    assert.equal(current.journal.length, 0);
    await button.tap();
    await page.getByText("Grant revoked.", { exact: true }).waitFor();
    const event = JSON.parse(current.journal[0].record);
    assert.equal(event.app, "store-8");
    assert.equal(event.decision, "revoke");
    assert.deepEqual(current.runs, []);
    await page.evaluate(() => window.walletSession.abort());
    assert.equal(await page.locator("main").innerText(), "");
  });

test("a host without a verified app binding cannot persist an open-ended wallet selection", async t => {
  const d = device(t), session = d.open({ duration: "wallet-until-revoked" });
  await assert.rejects(session.open(await signed()), /outside-request/);
  assert.equal(session.prompts[0].walletLifetime, false);
  assert.equal(session.journal.length, 0);
  assert.equal(d.row(), undefined);
  assert.deepEqual(session.runs, []);
});

test("only nonempty broker-backed clock and public read selections offer wallet lifetime", () => {
  // Oracle is the cross product of recipient availability with all
  // subsets of a representative admission, including both currency ops.
  const keys = [tick.op, read.ref, later.ref, "currency.charge/test", "currency.balance.read/test"];
  for (let mask = 0; mask < 32; mask++) {
    const asked = keys.filter((_, i) => mask & (1 << i));
    for (const recipient of [undefined, { app: "broker" }]) {
      const expected = !!recipient && mask > 0 && mask < 8;
      assert.equal(walletLifetimeEligible({ recipient, asked }), expected);
      assert.equal(walletLifetimeEligible({ recipient, asked: [...asked].reverse() }), expected);
    }
  }
});
