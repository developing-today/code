import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { createCacheSummary, cacheMembership, SMALL_EXACT, SYNC_EXACT, MAX_SUMMARY_BYTES } from "../graph/cache-summary.mjs";

const encode = value => new TextEncoder().encode(value);
const id = value => digest(encode(String(value)));
const scope = { upstream: "publisher", tier: "public", session: "fresh-3" };
const authority = { scope, entitled: () => true, classify: () => "public" };
const refused = code => e => e.code === code;
const header = wire => JSON.parse(new TextDecoder().decode(
  wire.subarray(4, 4 + new DataView(wire.buffer, wire.byteOffset).getUint32(0))));
const items = n => Array.from({ length: n }, (_, i) => id("object " + i));

test("oracle: 10k payloads plus a verified release fit the entire wire budget without a false negative", async t => {
  const held = items(10_000);
  const sets = [{ kind: "release", id: id("release") }];
  const auth = { ...authority, resolveSet: () => held.slice(0, 16) };
  const wire = await createCacheSummary({ ...auth, held, sets });
  assert.ok(wire.byteLength <= 16 * 1024);
  const meta = header(wire);
  assert.equal(meta.sets.length, 1);
  assert.equal(meta.mode, "bloom");
  assert.equal(meta.count, held.length - 16);
  const has = await cacheMembership(wire, auth);
  assert.equal(held.filter(hash => !has(hash)).length, 0);
  let positives = 0;
  for (let n = 0; n < 10_000; n++) if (has(id("unheld " + n))) positives++;
  assert.ok(positives > 0 && positives < 300, "roughly one percent false positives");
  t.diagnostic(JSON.stringify({ held: held.length, wireBytes: wire.byteLength, probes: 10_000, positives }));
  await assert.rejects(cacheMembership(wire, { ...auth, maxBytes: wire.length - 1 }), refused("cache-budget"));
  const unchanged = await createCacheSummary({ ...auth, held: [...held, held[0]], sets, maxBytes: wire.length });
  assert.deepEqual(unchanged, wire);
  await assert.rejects(createCacheSummary({ ...auth, held, sets, maxBytes: wire.length - 1 }), refused("cache-budget"));
});

test("model: boundaries, duplicates and every bit-field size retain all eligible entries", async () => {
  for (const n of [0, 1, 63, 64, 65, 66, 67, 68, 69, 70, 128, 511, 1024]) {
    const held = items(n);
    const wire = await createCacheSummary({ ...authority, held: held.concat(held).reverse() });
    assert.deepEqual(wire, await createCacheSummary({ ...authority, held }));
    assert.equal(header(wire).mode, n <= SMALL_EXACT ? "exact" : "bloom");
    const has = await cacheMembership(wire, authority);
    wire.fill(0);
    assert.ok(held.every(has));
    assert.equal(has("not a graph ID"), false);
    if (n <= SMALL_EXACT) assert.equal(has(id("other")), false);
  }
});

test("oracle: a declaration is constant size and both sides must resolve its complete verified membership", async () => {
  const held = items(500);
  for (const kind of ["offline", "bundle", "release"]) {
    const set = { kind, id: id(kind) };
    const auth = { ...authority, resolveSet: async (request, context) => {
      assert.deepEqual(request, set);
      assert.deepEqual(context, scope);
      return held;
    } };
    const wire = await createCacheSummary({ ...auth, held, sets: [set, set] });
    const meta = header(wire);
    assert.equal(meta.sets.length, 1);
    assert.equal(meta.count, 0);
    assert.ok(wire.length < 512);
    const has = await cacheMembership(wire, { ...auth, resolveSet: () => [...held].reverse() });
    assert.ok(held.every(has));
    assert.equal(has(id("outside")), false);
    const partial = await createCacheSummary({ ...auth, held: held.slice(1), sets: [set] });
    assert.equal(header(partial).sets.length, 0);
    assert.equal(header(partial).count, 499);
    await assert.rejects(createCacheSummary({ ...auth, held, sets: [{ ...set, members: held }] }),
      refused("cache-summary"));
    for (const resolveSet of [undefined, () => [], () => held.slice(1), () => [...held, id("injected")]])
      await assert.rejects(cacheMembership(wire, { ...auth, resolveSet }), refused("cache-summary"));
  }
});

test("oracle: private and account inventories do not change any public summary byte", async () => {
  const hidden = id("private"), account = id("account");
  const secret = { kind: "offline", id: id("private install") };
  const mixed = { kind: "bundle", id: id("mixed install") };
  const publicOnly = items(300);
  const auth = {
    ...authority, entitled: s => s.tier === "public" && s.upstream === "publisher",
    classify: (hash, context) => {
      assert.deepEqual(context, scope);
      if (hash === hidden || hash === secret.id) return "private";
      return hash === account ? "account" : "public";
    },
    resolveSet(set) {
      assert.deepEqual(set, mixed, "private set is invisible before resolution");
      return [publicOnly[0], hidden];
    },
  };
  for (const held of [publicOnly.slice(0, 1), publicOnly]) {
    const plain = await createCacheSummary({ ...auth, held });
    assert.deepEqual(await createCacheSummary({ ...auth, held: [hidden, ...held, account],
      sets: [secret, mixed] }), plain);
    for (const changed of [{ session: "other" }, { upstream: "other" }, { tier: "private" }])
      await assert.rejects(cacheMembership(plain, { ...authority, scope: { ...scope, ...changed } }), refused("forbidden"));
  }
  for (const tier of ["private", "account"])
    await assert.rejects(createCacheSummary({ ...auth, scope: { ...scope, tier }, held: [hidden] }), refused("forbidden"));
  const personal = { scope: { ...scope, tier: "account", upstream: "my-host" },
    entitled: s => s.upstream === "my-host", classify: hash => hash === account ? "account" : "private" };
  const wire = await createCacheSummary({ ...personal, held: [hidden, account] });
  const has = await cacheMembership(wire, personal);
  assert.equal(has(account), true);
  assert.equal(has(hidden), false);
  await assert.rejects(cacheMembership(wire, { ...personal, classify: () => "private" }), refused("forbidden"));
  let active = true;
  await assert.rejects(createCacheSummary({ ...personal, held: [account], entitled: () => active,
    classify: async () => { active = false; return "account"; } }), refused("forbidden"));
});

test("oracle: exact sync requires both hosts to opt in and all size and integrity bounds apply", async () => {
  const held = items(SYNC_EXACT), sync = { ...authority, fullSync: true };
  const wire = await createCacheSummary({ ...sync, held });
  assert.equal(header(wire).mode, "exact");
  const has = await cacheMembership(wire, sync);
  assert.ok(held.every(has));
  assert.equal(has(id("absent")), false);
  await assert.rejects(cacheMembership(wire, authority), refused("cache-budget"));
  await assert.rejects(createCacheSummary({ ...sync, held: items(SYNC_EXACT + 1) }), refused("cache-budget"));
  await assert.rejects(createCacheSummary({ ...authority, held: items(14_000) }), refused("cache-budget"));
  await assert.rejects(createCacheSummary({ ...sync, held: ["private-path"] }), refused("cache-summary"));
  await assert.rejects(cacheMembership(new Uint8Array(MAX_SUMMARY_BYTES + 1), sync), refused("cache-budget"));
  for (const i of [0, 6, wire.length - 33, wire.length - 1]) {
    const changed = wire.slice();
    changed[i] ^= 1;
    await assert.rejects(cacheMembership(changed, sync), refused("cache-summary"));
  }
});

test("oracle: even an internally consistent set claim cannot substitute membership for the server's record", async () => {
  const held = items(8);
  const set = { id: id("app release"), kind: "release" };
  const wire = await createCacheSummary({ ...authority, held, sets: [set], resolveSet: () => held });
  const forged = header(wire);
  const replacement = [id("different object")];
  forged.sets[0].root = digest(encode(JSON.stringify(replacement)));
  wire.set(encode(JSON.stringify(forged)), 4);
  wire.set(Buffer.from(digest(wire.subarray(0, -32)).slice(-64), "hex"), wire.length - 32);
  let resolutions = 0;
  await assert.rejects(cacheMembership(wire, { ...authority, resolveSet: request => {
    resolutions++;
    assert.deepEqual(request, set);
    return held;
  } }), refused("cache-summary"));
  assert.equal(resolutions, 1);
});
