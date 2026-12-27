import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { canReadNamespace, claimDecision, RESERVED_NAMESPACES, reservedNamespace } from "../src/namespace-policy.mjs";

const actor = "u-" + "1".repeat(64), other = "u-" + "2".repeat(64);
const now = 1000;
const name = Object.freeze({ raw: "Garden", normalized: "garden", skeleton: "garden" });
const reference = digest(new TextEncoder().encode("trusted proof fixture"));
const stamp = ({ normalized, skeleton } = name) => ({
  actor, owner: actor, normalized, skeleton, standing: "good", issued: now - 10, expires: now + 10,
  classification: "public", ceiling: "public", minAgeMs: 500, minActivity: 3, gate: "standard", verification: null,
});
const proof = ({ normalized, skeleton } = name) => ({
  actor, normalized, skeleton, kind: "organization", reference, issued: now - 1, expires: now + 1,
});
const noCollision = () => false;
const decide = (changes, established = noCollision) =>
  claimDecision(name, actor, { ...stamp(), ...changes }, established, now);

test("a fresh, owner-bound good-standing snapshot is required before a collision query", () => {
  const result = decide({ issued: now });
  assert.deepEqual(result, { claimClass: "standard", classification: "public", verification: null });
  assert.ok(Object.isFrozen(result));
  let calls = 0;
  const observe = () => { calls++; return false; };
  for (const row of [
    undefined, null, Promise.resolve(stamp()), {}, { ...stamp(), issued: now + 1 },
    { ...stamp(), expires: now }, { ...stamp(), issued: -1 }, { ...stamp(), expires: Infinity },
    { ...stamp(), owner: other }, { ...stamp(), actor: other }, { ...stamp(), standing: "suspended" },
    { ...stamp(), standing: true }, { ...stamp(), skeleton: "different" }, { ...stamp(), normalized: "other" },
    { ...stamp(), gate: "unknown" }, { ...stamp(), minAgeMs: -1 }, { ...stamp(), minActivity: 0.5 },
  ]) assert.throws(() => claimDecision(name, actor, row, observe, now));
  for (const field of Object.keys(stamp())) {
    const row = stamp();
    delete row[field];
    assert.throws(() => claimDecision(name, actor, row, observe, now));
  }
  for (const guest of ["u-" + "0".repeat(64), "guest", null, ""])
    assert.throws(() => claimDecision(name, guest, stamp(), observe, now), { code: "forbidden" });
  assert.throws(() => claimDecision(name, actor, stamp(), observe), { code: "evidence" });
  assert.equal(calls, 0);
});

test("public, internal and private stamps respect reader ceilings and sensitive namespaces never qualify", () => {
  const levels = ["public", "internal", "private", "sensitive"];
  for (const classification of [...levels, "unlisted", null]) {
    for (const ceiling of [...levels, "unknown", undefined]) {
      const allowed = ["public", "internal", "private"].includes(classification) &&
        levels.indexOf(classification) <= levels.indexOf(ceiling);
      assert.equal(canReadNamespace(classification, ceiling), allowed);
      const get = () => decide({ classification, ceiling });
      if (allowed) assert.equal(get().classification, classification);
      else assert.throws(get);
    }
  }
});

test("the shared canonical list and primary spellings stay unavailable even to verified users", () => {
  assert.ok(Object.isFrozen(RESERVED_NAMESPACES));
  assert.equal(new Set(RESERVED_NAMESPACES).size, RESERVED_NAMESPACES.length);
  for (const key of ["qotd", "system", "id", "developing.today", "admin", "api", "www"])
    assert.ok(RESERVED_NAMESPACES.includes(key));
  for (const key of [...RESERVED_NAMESPACES, actor, other, "u-" + "0".repeat(64), reference]) {
    assert.ok(reservedNamespace(key));
    const subject = { raw: key.toUpperCase(), normalized: key, skeleton: key };
    const evidence = { ...stamp(subject), verification: proof(subject) };
    assert.throws(() => claimDecision(subject, actor, evidence, noCollision, now), { code: "reserved" });
  }
  assert.equal(reservedNamespace("qotd-notes"), false);
  for (const [gate, code] of [["blocked", "forbidden"], ["reserved", "reserved"], ["auction", "auction"]])
    assert.throws(() => decide({ gate, verification: proof() }), { code });
  assert.equal(decide({}).claimClass, "standard");
});

test("both age and activity determine establishment, and only matching verification clears a collision", () => {
  const established = (age, activity) => (minAgeMs, minActivity) => {
    assert.deepEqual([minAgeMs, minActivity], [500, 3]);
    return age >= minAgeMs && activity >= minActivity;
  };
  assert.equal(decide({}, established(499, 3)).claimClass, "standard");
  assert.equal(decide({}, established(500, 2)).claimClass, "standard");
  assert.throws(() => decide({}, established(500, 3)), { code: "verification" });
  assert.throws(() => decide({ gate: "verified" }), { code: "verification" });
  for (const kind of ["organization", "project", "public-identity"]) {
    const verified = decide({ gate: "verified", verification: { ...proof(), kind } }, established(500, 3));
    assert.deepEqual(verified, { claimClass: "verified", verification: reference, classification: "public" });
  }
  for (const changes of [
    { normalized: "other" }, { actor: other }, { skeleton: "other" }, { kind: "self" },
    { reference: "not-an-id" }, { expires: now }, { issued: now + 1 }, { reference: null },
  ]) {
    const verification = { ...proof(), ...changes };
    assert.throws(() => decide({ gate: "verified", verification }), { code: "verification" });
    assert.throws(() => decide({ verification }, established(501, 4)), { code: "verification" });
  }
});

test("the transaction rejects async decisions, malformed fields and mutable verification evidence", () => {
  for (const bad of [null, 0, "false", Promise.resolve(false)])
    assert.throws(() => decide({}, () => bad), { code: "evidence" });
  const source = stamp();
  Object.defineProperty(source, "standing", { get() { assert.fail("executed input getter"); } });
  assert.throws(() => claimDecision(name, actor, source, noCollision, now), { code: "evidence" });
  const evidence = { ...stamp(), verification: proof() };
  const decision = claimDecision(name, actor, evidence, () => {
    evidence.verification.reference = "changed";
    evidence.classification = "sensitive";
    return true;
  }, now);
  assert.equal(decision.verification, reference);
  assert.equal(decision.classification, "public");
  for (const invalid of [{ raw: "é".repeat(129) }, { normalized: "x".repeat(257) },
    { raw: "\ud800" }, { skeleton: "" }, { skeleton: "x".repeat(2049) }]) {
    assert.throws(() => claimDecision({ ...name, ...invalid }, actor, stamp(), noCollision, now), { code: "name" });
  }
});

test("standard names have no per-account count gate", () => {
  for (let i = 0; i < 1024; i++) {
    const key = "garden-" + i;
    const subject = { raw: key, normalized: key, skeleton: key };
    const result = claimDecision(subject, actor, stamp(subject), noCollision, now);
    assert.equal(result.claimClass, "standard");
  }
});
