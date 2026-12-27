import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { applyDormancy, dormantList, initializeDormancy } from "../src/namespace-dormancy.mjs";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { catalogRoot } from "../src/namespace-state.mjs";
import { initializeTransfers } from "../src/namespace-transfer.mjs";
import { catalogDb } from "./catalog-db.mjs";

const id = n => digest(Uint8Array.of(n));
const [owner, user, other, admin] = [..."abcd"].map(s => "u-" + s.repeat(64));
const day = 86_400_000, start = Date.UTC(2024, 1, 29, 13);
const refused = op => assert.throws(op, { code: "dormancy" });

async function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const clock = { now: start, active: start };
  t.mock.method(Date, "now", () => clock.now);
  const authority = new NamespaceAuthority(storage), { sql, atomic } = authority;
  for (const actor of [owner, user, other, admin]) await authority.primary(actor);
  const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const pin = Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex");
  const trust = {
    lastActive: who => who === owner ? clock.active : null,
    ceiling: () => "private", key: actor => actor === owner ? pin : null, exists: () => true,
  };
  const claims = new NamedClaims(authority, {
    normalize: raw => ({ raw, normalized: raw, skeleton: raw }),
    evidence: (actor, normalized, skeleton) => ({
      actor, owner: actor, normalized, skeleton, standing: "good", gate: "standard", verification: null,
      issued: clock.now, expires: clock.now + day, classification: normalized === "hidden" ? "private" : "public",
      ceiling: "private", minAgeMs: 0, minActivity: 1,
    }),
  });
  const studio = await claims.claim(owner, "studio"), ns = studio.genesis.id;
  const lookup = key => catalogRoot(sql, key);
  initializeTransfers(sql);
  initializeDormancy(sql);
  sql("CREATE TABLE journal(id TEXT PRIMARY KEY, command TEXT, now INTEGER)");
  function record(key) {
    const row = sql("SELECT * FROM journal WHERE id=?", key)[0];
    return row && { id: key, event: JSON.parse(row.command), now: row.now };
  }
  // Match the host's synchronous transaction. Actor signature and receipt
  // verification are covered by control integration. Keep the real trusted
  // claim, activity, spelling, era and signed publication projections.
  function run(actor, operation, data = {}, namespace = ns, overrides = {}) {
    const root = lookup(namespace), now = clock.now;
    const event = { schema: "id.namespace.control/v1", actor, namespace, era: root.era,
      at: now, nonce: crypto.randomUUID(), operation, data };
    const command = graphRecord({ schema: "id.test.dormancy/v1", event }).id;
    return atomic(() => {
      sql("INSERT INTO journal VALUES(?,?,?)", command, JSON.stringify(event), now);
      return applyDormancy({
        id: command, root, sql, now, event, trust, record, lookup, operator: actor === admin,
        acts: principal => principal === actor, freeze: key => lookup(key).freeze,
        move(key, recipient, reason) {
          sql("INSERT INTO namespace_eras(namespace,prior,owner,era,reason,started) VALUES(?,?,?,?,?,?)",
            key, root.owner, recipient, command, reason, now);
        },
        ...overrides,
      });
    });
  }
  async function bind(fields = { operation: "publish", path: "notes", version: "", target: id(9) }) {
    const delegates = new NamespaceDelegates(authority, trust);
    const action = await signNamespaceAction(pair.privateKey, {
      schema: "id.namespace.action/v1", actor: owner, namespace: ns, owner, era: lookup(ns).era,
      grant: null, at: clock.now, nonce: crypto.randomUUID(), ...fields,
    });
    return delegates.commit(action);
  }
  return {
    sql, clock, run, lookup, trust, claims, studio, ns, bind, authority,
    list: (ceiling = "private", operator = true, options) =>
      dormantList(sql, ceiling, operator, trust, clock.now, options),
  };
}

test("90 days from signed creation, one recorded follow-up and no time-based ownership change", async t => {
  const { clock, run, list, ns, sql, lookup, claims, studio, authority } = await fixture(t);
  clock.now += 90 * day - 1;
  refused(() => run(admin, "detect"));
  clock.now++;
  const primary = (await authority.primary(owner)).genesis.id;
  refused(() => run(admin, "detect", {}, primary));
  refused(() => run(other, "detect"));
  refused(() => run(admin, "detect", { unusedDays: 0 }));
  refused(() => run(user, "request-claim"));
  const { detection, reason, since, noticeAt } = run(admin, "detect");
  assert.equal(since, start + 90 * day);
  assert.equal(reason, "unused");
  assert.equal(noticeAt, Date.UTC(2025, 4, 29, 13));
  refused(() => run(admin, "detect"));
  refused(() => run(admin, "notice", { detection }));
  assert.equal(list()[0].detection, detection);
  clock.now = noticeAt;
  refused(() => run(owner, "notice", { detection }));
  run(admin, "notice", { detection });
  refused(() => run(admin, "notice", { detection }));
  clock.now += 10000 * day;
  initializeDormancy(sql);
  assert.equal(list().length, 1);
  assert.equal(lookup(ns).owner, owner);
  assert.deepEqual((await claims.resolve("studio", "public")).claim, studio.claim);
  assert.deepEqual(sql("SELECT * FROM namespace_eras"), []);
  assert.deepEqual(sql("SELECT recipient,reason FROM namespace_dormancy_notices ORDER BY created"),
    [{ recipient: owner, reason: "detect" }, { recipient: owner, reason: "notice" }]);
  assert.throws(() => sql("DELETE FROM namespace_dormancy"), /immutable/);
});

test("a request needs explicit approval against the signed request, current era, authority and freeze", async t => {
  const { clock, run, list, ns, sql, lookup, trust, claims, studio } = await fixture(t);
  clock.now += 90 * day;
  run(admin, "detect");
  refused(() => run(owner, "request-claim"));
  refused(() => run(user, "request-claim", { recipient: other }));
  const { request } = run(user, "request-claim");
  refused(() => run(user, "request-claim"));
  const second = run(other, "request-claim");
  refused(() => run(user, "approve-claim", { request }));
  refused(() => run(owner, "approve-claim", { request: id(1) }));
  refused(() => run(owner, "approve-claim", { request, recipient: other }));
  refused(() => run(owner, "approve-claim", { request }, ns, { record: () => null }));
  for (const level of ["control", "full"]) {
    sql("INSERT OR REPLACE INTO namespace_freeze VALUES(?,?)", ns, level);
    refused(() => run(admin, "approve-claim", { request }));
    assert.deepEqual(list(), []);
  }
  sql("DELETE FROM namespace_freeze");
  trust.ceiling = actor => actor === user ? null : "private";
  refused(() => run(owner, "approve-claim", { request }));
  trust.ceiling = () => "private";
  refused(() => run(owner, "approve-claim", { request }, ns, { move: () => false }));
  assert.equal(lookup(ns).owner, owner);
  assert.deepEqual(sql("SELECT * FROM namespace_dormancy_approvals"), []);
  const result = run(owner, "approve-claim", { request });
  assert.equal(result.to, user);
  assert.equal(result.from, owner);
  assert.equal(result.era, lookup(ns).era);
  assert.equal(lookup(ns).owner, user);
  assert.deepEqual(list(), []);
  assert.deepEqual((await claims.resolve(ns, "public")).claim, studio.claim);
  assert.deepEqual(sql("SELECT reason FROM namespace_eras"), [{ reason: "reclaim" }]);
  // Even another detection in a new era cannot revive a competing claim.
  run(admin, "detect");
  refused(() => run(admin, "approve-claim", { request: second.request }));
  refused(() => run(admin, "approve-claim", { request }));
});

test("used content needs a trusted activity signal and calendar inactivity, then fresh approval", async t => {
  const { clock, claims, ns, run, trust, list, lookup } = await fixture(t);
  assert.ok(claims.recordActivity(ns, id(11)));
  clock.now = Date.UTC(2026, 1, 28, 13) - 1;
  refused(() => run(admin, "detect"));
  clock.now++;
  const signal = trust.lastActive;
  for (const value of [undefined, null, -1, clock.now + 1, Promise.resolve(start)]) {
    trust.lastActive = () => value;
    refused(() => run(admin, "detect"));
  }
  delete trust.lastActive;
  refused(() => run(admin, "detect"));
  trust.lastActive = signal;
  const result = run(admin, "detect");
  assert.equal(result.reason, "inactive");
  assert.equal(result.since, clock.now);
  const { request } = run(user, "request-claim");
  clock.active = clock.now;
  assert.deepEqual(list(), []);
  refused(() => run(admin, "approve-claim", { request }));
  // A later independent inactivity period requires a new detection.
  clock.now = Date.UTC(2028, 1, 28, 13);
  refused(() => run(admin, "approve-claim", { request }));
  run(admin, "detect");
  const pending = run(user, "request-claim");
  assert.ok(claims.recordActivity(ns, id(12)));
  assert.deepEqual(list(), []);
  refused(() => run(admin, "approve-claim", { request: pending.request }));
  assert.equal(lookup(ns).owner, owner);
});

test("only bound paths count as publications, new bindings invalidate a listed request and history survives approval", async t => {
  const { clock, bind, ns, run, list, trust, authority, lookup } = await fixture(t);
  await bind({ operation: "grant", area: { namespace: ns, prefix: "docs", role: "publish", recipient: user, start } });
  clock.now += 90 * day;
  assert.equal(run(admin, "detect").reason, "unused");
  const { request } = run(user, "request-claim");
  const first = await bind();
  assert.deepEqual(list(), []);
  refused(() => run(admin, "approve-claim", { request }));
  refused(() => run(admin, "detect"));
  clock.now = Date.UTC(2026, 1, 28, 13);
  assert.equal(run(admin, "detect").reason, "inactive");
  const pending = run(user, "request-claim");
  const second = await bind();
  refused(() => run(owner, "approve-claim", { request: pending.request }));
  run(admin, "detect");
  run(admin, "approve-claim", { request: run(user, "request-claim").request });
  assert.equal(lookup(ns).owner, user);
  const history = new NamespaceDelegates(authority, trust).history(ns, "notes", "public");
  assert.deepEqual(history.map(row => row.id), [second.id, first.id]);
});

test("operator pages enforce ceilings, spelling, era and cursor bounds even for an entirely filtered page", async t => {
  const { clock, claims, ns, sql, run, list, trust } = await fixture(t);
  const hidden = (await claims.claim(owner, "hidden")).genesis.id;
  clock.now += 90 * day;
  run(admin, "detect", {}, hidden);
  run(admin, "detect");
  assert.deepEqual(list("private", false), []);
  assert.deepEqual(list("public"), []);
  assert.deepEqual(list("unknown"), []);
  assert.deepEqual(list().map(row => row.namespace), [hidden, ns]);
  assert.deepEqual(list("internal").map(row => row.namespace), [ns]);
  for (const limit of [0, 101, 2.5]) refused(() => list("private", true, { limit }));
  refused(() => list("private", true, { after: -1 }));
  let after;
  const page = () => list("internal", true, { limit: 1, after, onCursor: next => { after = next; } });
  assert.deepEqual(page(), []);
  assert.ok(after > 0);
  assert.equal(page()[0].namespace, ns);
  assert.equal(after, null);
  trust.ceiling = actor => actor === user ? "internal" : "private";
  refused(() => run(user, "request-claim", {}, hidden));
  const { request } = run(user, "request-claim");
  sql("UPDATE namespace_spelling SET normalized='new-name' WHERE id=?", ns);
  refused(() => run(admin, "approve-claim", { request }));
  sql("DELETE FROM namespace_spelling WHERE id=?", hidden);
  refused(() => run(other, "request-claim", {}, hidden));
  assert.deepEqual(list(), []);
});

test("trusted timer changes require a current detection and still cannot move ownership", async t => {
  const { clock, run, ns, list, lookup, trust, claims } = await fixture(t);
  const timers = { unusedDays: 1, inactiveMonths: 1, noticeMonths: 1 };
  trust.dormancyPolicy = () => timers;
  clock.now = start + day;
  const initial = run(admin, "detect");
  assert.equal(initial.noticeAt, Date.UTC(2024, 3, 1, 13));
  const { request } = run(user, "request-claim");
  timers.unusedDays = 2;
  assert.deepEqual(list(), []);
  clock.now += day;
  refused(() => run(admin, "approve-claim", { request }));
  run(admin, "detect");
  claims.recordActivity(ns, id(30));
  clock.now = Date.UTC(2024, 2, 29, 13);
  assert.equal(run(admin, "detect").since, clock.now);
  assert.equal(list().length, 1);
  assert.equal(lookup(ns).owner, owner);
  for (const value of [0, -1, 0.5, "1"]) {
    timers.noticeMonths = value;
    refused(() => run(admin, "detect"));
  }
  trust.dormancyPolicy = async () => timers;
  refused(() => run(admin, "detect"));
});
