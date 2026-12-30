import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { namespaceArea, attenuates, permits, DEFAULT_GRANT_MS, MAX_DELEGATION_DEPTH } from "../src/meadowcap.mjs";

const namespace = digest(Uint8Array.of(1)), other = digest(Uint8Array.of(2));
const alice = "u-" + "a".repeat(64), bob = "u-" + "b".repeat(64), carol = "u-" + "c".repeat(64);
const start = 1000;
const input = { namespace, prefix: "art", role: "publish", recipient: alice, start };
const grant = changes => namespaceArea({ ...input, ...changes });
const request = { namespace, path: "art/hero", operation: "publish", at: start, recipient: alice };

test("canonical areas have explicit finite expiry, recipient and role-specific remaining depth", () => {
  assert.equal(DEFAULT_GRANT_MS, 2_592_000_000);
  for (const [role, depth] of [["publish", 0], ["manage-delegates", 1], ["admin", 2]]) {
    const area = namespaceArea({ recipient: alice, prefix: "art", namespace, start, role });
    assert.ok(Object.isFrozen(area));
    assert.deepEqual(Object.keys(area), ["namespace", "prefix", "role", "recipient", "start", "end", "depth"]);
    assert.deepEqual(area, { ...input, role, depth, end: start + DEFAULT_GRANT_MS });
    assert.deepEqual(namespaceArea(JSON.parse(JSON.stringify(area))), area);
  }
  const area = grant({ end: start + 2 });
  assert.ok(!permits(area, { ...request, at: start - 1 }));
  assert.ok(permits(area, request));
  assert.ok(permits(area, { ...request, at: start + 1 }));
  assert.ok(!permits(area, { ...request, at: area.end }));
  for (const change of [{ recipient: bob }, { recipient: null }, { namespace: other }, { namespace: alice },
    { at: 1000.5 }, { at: "1000" }, { at: NaN }, { at: -0 }, { permission: "admin" }])
    assert.equal(permits(area, { ...request, ...change }), false);
});

test("binding boundaries are complete graph path segments without decoding or traversal", () => {
  const area = grant(), all = grant({ prefix: "" });
  const maximal = [...Array(6).fill("z".repeat(64)), "x".repeat(55)].join("/");
  assert.equal(maximal.length, 445);
  assert.ok(permits(all, { ...request, path: maximal }));
  assert.ok(permits(area, { ...request, path: "art" }));
  assert.ok(permits(area, { ...request, path: "art/level-1/blue_v1.0" }));
  for (const path of ["artist", "artwork/hero", "art.x", "art-x/hero", "other/art", ""])
    assert.equal(permits(area, { ...request, path }), false);
  assert.equal(permits(all, { ...request, path: "" }), false);
  for (const path of ["/", "art/", "/art", "art//hero", "art/./hero", "art/../hero", "art/%2e%2e/hero",
    "art%2Fhero", "art\\hero", "art/hero?x", "art/hero#fragment", "art/*", "Art/hero", "art/é",
    "art/hero\n", "art/hero\0", "art/a/b/c/d/e/f/g/h", "a".repeat(65), maximal + "x", null, ["art"]]) {
    assert.equal(permits(all, { ...request, path }), false);
    assert.throws(() => grant({ prefix: path }), { code: "scope" });
  }
});

test("roles distinguish exercising a right from issuing a narrower grant", () => {
  const admin = grant({ prefix: "", role: "admin" });
  const manage = grant({ role: "manage-delegates", recipient: bob });
  const publish = grant({ prefix: "art/hero", recipient: carol });
  assert.ok(permits(admin, { ...request, operation: "admin", path: "" }));
  assert.ok(permits(admin, { ...request, operation: "manage-delegates", path: manage.prefix }));
  assert.ok(permits(admin, request));
  assert.ok(attenuates(admin, manage));
  assert.ok(permits(manage, { ...request, recipient: bob, operation: "manage-delegates" }));
  assert.equal(permits(manage, { ...request, recipient: alice, operation: "manage-delegates" }), false);
  assert.equal(permits(manage, { ...request, recipient: bob }), false);
  assert.ok(attenuates(manage, publish));
  assert.ok(permits(publish, { ...request, recipient: carol }));
  assert.equal(permits(publish, { ...request, recipient: carol, operation: "manage-delegates" }), false);
  assert.equal(attenuates(publish, grant({ recipient: bob })), false);
  for (const role of ["admin", "manage-delegates"])
    assert.equal(attenuates(manage, grant({ role, recipient: carol, depth: 0 })), false);
  for (const operation of ["ownership", "transfer", "change-owner", "revoke-owner", "*", "constructor"]) {
    assert.equal(permits(admin, { ...request, operation }), false);
    assert.equal(attenuates(admin, { ...publish, role: operation }), false);
    assert.throws(() => grant({ role: operation }), { code: "scope" });
  }
});

test("attenuation never expands namespace, segment prefix, time or delegation depth", () => {
  const parent = grant({ role: "admin", end: 5000, depth: 3 });
  const child = grant({ role: "admin", recipient: bob, prefix: "art/hero", start: 1500, end: 4500, depth: 2 });
  assert.ok(attenuates(parent, child));
  assert.ok(attenuates(parent, { ...child, prefix: "art", start, end: parent.end }));
  for (const change of [{ namespace: other }, { prefix: "" }, { prefix: "artist" }, { prefix: "art/../other" },
    { start: 999 }, { end: 5001 }, { depth: 3 }, { depth: 4 }, { depth: -1 }, { recipient: "*" }])
    assert.equal(attenuates(parent, { ...child, ...change }), false);
  assert.equal(attenuates(child, parent), false);
  assert.equal(attenuates({ ...parent, depth: 0 }, { ...child, role: "publish", depth: 0 }), false);
  assert.equal(MAX_DELEGATION_DEPTH, 64);
  let current = grant({ role: "admin", depth: MAX_DELEGATION_DEPTH });
  for (let depth = MAX_DELEGATION_DEPTH - 1; depth >= 0; depth--) {
    const next = grant({ role: "admin", depth, recipient: depth % 2 ? bob : alice });
    assert.ok(attenuates(current, next));
    current = next;
  }
  assert.equal(attenuates(current, grant()), false);
});

test("only creation fills defaults, and an untrusted serialization cannot add standing rights", () => {
  for (const changes of [
    { start: -1 }, { start: Number.MAX_SAFE_INTEGER }, { end: start }, { end: null }, { end: Infinity },
    { end: undefined }, { end: 1234.5 }, { depth: -0 }, { depth: 1 }, { depth: 0.5 },
    { role: "admin", depth: 65 }, { recipient: "u-" + "0".repeat(64) }, { recipient: "*" },
    { namespace: alice }, { namespace: "content/raw-blake3-256." + "A".repeat(64) },
    { untilRevoked: true }, { [Symbol("scope")]: true },
  ]) assert.throws(() => grant(changes), { code: "scope" });
  const parent = grant({ role: "admin" });
  for (const field of Object.keys(parent)) {
    const missing = { ...parent };
    delete missing[field];
    assert.equal(permits(missing, request), false);
    assert.equal(attenuates(missing, grant({ recipient: bob })), false);
    assert.equal(attenuates(parent, missing), false);
  }
  let calls = 0;
  const inputWithGetter = Object.defineProperty({ ...parent }, "prefix", {
    enumerable: true, get() { calls++; return ""; },
  });
  assert.throws(() => namespaceArea(inputWithGetter), { code: "scope" });
  assert.equal(permits(inputWithGetter, request), false);
  assert.equal(permits(Object.create(parent), request), false);
  assert.equal(permits(Object.defineProperty({ ...parent }, "role", { enumerable: false }), request), false);
  assert.equal(calls, 0);
});
